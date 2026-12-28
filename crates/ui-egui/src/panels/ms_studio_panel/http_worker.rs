//! Non-blocking background HTTP/1.1 worker for MS Studio Panel (`http://127.0.0.1:8080`).
//!
//! Uses only `std::net::TcpStream` and `std::sync::mpsc` so zero external HTTP crate
//! dependencies are needed, keeping compile times and memory footprint minimal.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use super::models::{WorkerEvent, WorkerRequest};

/// Handle owned by `MsStudioState` to send requests and drain finished events each frame.
pub(crate) struct HttpWorker {
    #[cfg(not(target_arch = "wasm32"))]
    shutdown: std::sync::Arc<native::Shutdown>,
    tx: Sender<WorkerRequest>,
    rx: Receiver<WorkerEvent>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for HttpWorker {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

impl HttpWorker {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn spawn(ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<WorkerRequest>();
        let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
        let shutdown = std::sync::Arc::new(native::Shutdown::default());
        let stop = shutdown.clone();
        let spawned = std::thread::Builder::new().name("ms-studio-http".to_owned()).spawn(move || {
            while let Ok(request) = req_rx.recv() {
                if stop.cancelled() {
                    break;
                }
                let event = handle_request(&stop, request);
                if evt_tx.send(event).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        if let Err(err) = spawned {
            log::warn!("failed to spawn MS Studio Panel HTTP worker: {err}");
        }
        Self { shutdown, tx: req_tx, rx: evt_rx }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn spawn(_ctx: egui::Context) -> Self {
        let (tx, _req_rx) = mpsc::channel();
        let (_evt_tx, rx) = mpsc::channel();
        Self { tx, rx }
    }

    pub(crate) fn send(&self, request: WorkerRequest) -> bool {
        self.tx.send(request).is_ok()
    }

    pub(crate) fn drain(&self) -> Vec<WorkerEvent> {
        let mut events = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        events
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::path::Path;
    use std::time::Duration;

    use base64::Engine as _;
    use serde_json::{Value, json};

    use super::super::models::{
        AssetItem, BrainData, ChatPreset, ExtensionAction, ExtensionActionKind, ExtensionStatus, HealthStatus, WorkerEvent, WorkerRequest,
    };

    const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
    const READ_TIMEOUT_SHORT: Duration = Duration::from_secs(8);
    const READ_TIMEOUT_LONG: Duration = Duration::from_secs(60);
    const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
    const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024;
    const UPGRADE_NOTICE: &str = "الميزة جاهزة — حدّث الخادم الخلفي لتفعيلها";

    // Interrupt active socket I/O without joining a blocking thread on the UI.
    #[derive(Default)]
    pub(super) struct Shutdown {
        cancelled: std::sync::atomic::AtomicBool,
        active: std::sync::Mutex<std::sync::Weak<TcpStream>>,
    }

    impl Shutdown {
        pub(super) fn cancelled(&self) -> bool {
            self.cancelled.load(std::sync::atomic::Ordering::Acquire)
        }

        pub(super) fn cancel(&self) {
            self.cancelled.store(true, std::sync::atomic::Ordering::Release);
            if let Ok(active) = self.active.lock()
                && let Some(stream) = active.upgrade()
            {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    pub(super) fn handle_request(stop: &Shutdown, request: WorkerRequest) -> WorkerEvent {
        match request {
            WorkerRequest::SyncAll { studio_url, control_port } => sync_all(stop, &studio_url, control_port),
            WorkerRequest::SendChat { studio_url, payload } => send_chat(stop, &studio_url, &payload),
            WorkerRequest::CallMcp { studio_url, label, tool, args } => call_mcp(stop, &studio_url, &label, &tool, &args),
            WorkerRequest::AnalyzeReference { studio_url, file_path } => analyze_reference(stop, &studio_url, &file_path),
            WorkerRequest::LoadDesignMd { studio_url, project_slug } => load_design_md(stop, &studio_url, &project_slug),
            WorkerRequest::SaveDesignMd { studio_url, project_slug, content } => save_design_md(stop, &studio_url, &project_slug, &content),
            WorkerRequest::SaveTaste { studio_url, payload } => save_taste(stop, &studio_url, &payload),
            WorkerRequest::Extension { studio_url, action } => extension_action(stop, &studio_url, action),
        }
    }

    fn extension_result(action: ExtensionActionKind, status: ExtensionStatus, data: Option<Value>, message: &str) -> WorkerEvent {
        WorkerEvent::ExtensionResult { action, status, data, message: message.to_owned() }
    }

    fn extension_action(stop: &Shutdown, base: &str, action: ExtensionAction) -> WorkerEvent {
        let kind = action.kind();
        let result = match action {
            ExtensionAction::SearchAssets { query, category } => {
                let path = format!("/api/assets/search?q={}&category={}", url_component(&query), url_component(&category));
                http_json(stop, "GET", base, &path, None, READ_TIMEOUT_SHORT)
            }
            ExtensionAction::InsertAsset { asset, remove_background } => {
                let body = json!({ "asset": asset, "assetId": asset.id, "removeBackground": remove_background });
                http_json(stop, "POST", base, "/api/assets/insert", Some(&body), READ_TIMEOUT_LONG)
            }
            ExtensionAction::RemoveObject { payload } => http_json(stop, "POST", base, "/api/tools/remove-object", Some(&payload), READ_TIMEOUT_LONG),
            ExtensionAction::RunSubjectCutout => {
                let body = json!({ "tool": "run_recipe", "args": { "recipe_name": "subject_cutout_offline" } });
                http_json(stop, "POST", base, "/api/mcp/call", Some(&body), READ_TIMEOUT_LONG)
            }
            ExtensionAction::ListMcpServers => match http_json(stop, "GET", base, "/api/mcp/servers", None, READ_TIMEOUT_SHORT) {
                Err(err) if err.starts_with("Backend upgrade required") => {
                    let servers = http_json(stop, "GET", base, "/api/health", None, READ_TIMEOUT_SHORT)
                        .ok()
                        .and_then(|mut health| health.get_mut("mcpServers").map(Value::take));
                    return extension_result(kind, ExtensionStatus::BackendUpgradeRequired, servers, UPGRADE_NOTICE);
                }
                result => result,
            },
            ExtensionAction::AddMcpServer { server } => {
                let endpoint = "/api/mcp/servers";
                if server.transport == "http" {
                    let body = json!({ "id": server.id, "label": server.label, "transport": "http", "url": server.url, "enabled": true });
                    http_json(stop, "GET", base, endpoint, None, READ_TIMEOUT_SHORT)
                        .and_then(|_| http_json(stop, "POST", base, endpoint, Some(&body), READ_TIMEOUT_LONG))
                } else {
                    let body = json!({ "id": server.id, "label": server.label, "transport": "stdio", "command": server.command, "args": server.args, "enabled": true });
                    http_json(stop, "POST", base, endpoint, Some(&body), READ_TIMEOUT_LONG)
                }
            }
            ExtensionAction::DeleteMcpServer { id } => {
                http_json(stop, "DELETE", base, &format!("/api/mcp/servers/{}", url_component(&id)), None, READ_TIMEOUT_LONG)
            }
            ExtensionAction::ToggleMcpServer { id, enabled } => {
                let endpoint = "/api/mcp/servers";
                let body = json!({ "id": id, "enabled": enabled });
                http_json(stop, "GET", base, endpoint, None, READ_TIMEOUT_SHORT)
                    .and_then(|_| http_json(stop, "POST", base, endpoint, Some(&body), READ_TIMEOUT_LONG))
            }
            ExtensionAction::TestClaudeAgent { profile, base_url } => {
                let body = json!({ "profile": profile, "baseUrl": base_url });
                http_json(stop, "POST", base, "/api/claude-agent/test", Some(&body), READ_TIMEOUT_LONG)
                    .and_then(checked_extension_response)
                    .map(|_| Value::Null)
            }
            ExtensionAction::SaveSecrets { secrets } => {
                let mut body = serde_json::Map::new();
                if let Some(v) = secrets.anthropic_auth_token {
                    body.insert("ANTHROPIC_AUTH_TOKEN".into(), v.into());
                }
                if let Some(v) = secrets.decision_model {
                    body.insert("DECISION_MODEL".into(), v.into());
                }
                if let Some(v) = secrets.gemini_api_key {
                    body.insert("GEMINI_API_KEY".into(), v.into());
                }
                if let Some(v) = secrets.pexels_api_key {
                    body.insert("PEXELS_API_KEY".into(), v.into());
                }
                if let Some(v) = secrets.pixabay_api_key {
                    body.insert("PIXABAY_API_KEY".into(), v.into());
                }
                // The credential endpoint accepts only local connections and does not expose a response body.
                match parse_base_url(base) {
                    Ok((host, _, _)) if host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback()) => {
                        http_json(stop, "POST", base, "/api/settings/secrets", Some(&Value::Object(body)), READ_TIMEOUT_LONG)
                            .and_then(checked_extension_response)
                            .map(|_| Value::Null)
                    }
                    _ => return extension_result(kind, ExtensionStatus::TransportError, None, "حفظ المفاتيح متاح عبر خادم محلي فقط"),
                }
            }
        };
        match result.and_then(checked_extension_response) {
            Ok(data) => extension_result(kind, ExtensionStatus::Ok, Some(data), "تم تنفيذ الطلب"),
            Err(err) if err.starts_with("Backend upgrade required") => extension_result(kind, ExtensionStatus::BackendUpgradeRequired, None, UPGRADE_NOTICE),
            Err(err) if err.starts_with("Offline") || err.starts_with("DNS error") || err.starts_with("No address") || err == "Worker stopped" => {
                extension_result(kind, ExtensionStatus::TransportError, None, "تعذّر الاتصال بالخادم")
            }
            Err(_) => extension_result(kind, ExtensionStatus::HttpError, None, "فشل الطلب. راجع حالة الخادم"),
        }
    }

    fn checked_extension_response(data: Value) -> Result<Value, String> {
        if data.get("ok").and_then(Value::as_bool) == Some(false) || data.get("isError").and_then(Value::as_bool) == Some(true) {
            Err("Backend operation failed".to_owned())
        } else {
            Ok(data)
        }
    }

    fn url_component(s: &str) -> String {
        let mut out = String::new();
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }

    fn sync_all(stop: &Shutdown, studio_url: &str, control_port: u16) -> WorkerEvent {
        let control_online = probe_tcp("127.0.0.1", control_port);
        let health_res = http_json(stop, "GET", studio_url, "/api/health", None, READ_TIMEOUT_SHORT);
        let Ok(health_val) = health_res else {
            return WorkerEvent::SyncComplete { studio_online: false, control_online, health: None, brain: None, presets: None, error: health_res.err() };
        };
        let health = serde_json::from_value::<HealthStatus>(health_val).ok();
        let brain = http_json(stop, "GET", studio_url, "/api/brain", None, READ_TIMEOUT_SHORT).ok().and_then(|v| serde_json::from_value::<BrainData>(v).ok());
        let presets = http_json(stop, "GET", studio_url, "/api/chat/presets", None, READ_TIMEOUT_SHORT)
            .ok()
            .and_then(|v| v.get("presets").cloned())
            .and_then(|v| serde_json::from_value::<Vec<ChatPreset>>(v).ok());
        WorkerEvent::SyncComplete { studio_online: true, control_online, health, brain, presets, error: None }
    }

    fn send_chat(stop: &Shutdown, studio_url: &str, payload: &Value) -> WorkerEvent {
        match http_json(stop, "POST", studio_url, "/api/chat", Some(payload), READ_TIMEOUT_LONG) {
            Ok(val) => {
                let reply = val.get("reply").and_then(Value::as_str).or_else(|| val.get("error").and_then(Value::as_str)).unwrap_or("Invalid chat response").to_owned();
                let ok = val["ok"].as_bool() == Some(true) && val["reply"].as_str().is_some_and(|text| !text.trim().is_empty());
                let tool_trace = extract_tool_trace(&val);
                let preflight_note = val.get("preflightSummary").and_then(Value::as_str).map(str::to_owned);
                let route = val.get("router").or_else(|| val.get("routing"));
                let router = route
                    .and_then(|route| route.as_str().or_else(|| route.get("provider").and_then(Value::as_str)))
                    .or_else(|| val.get("engine").and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_owned();
                let assets = val
                    .get("assets")
                    .or_else(|| route.and_then(|route| route.get("assets")))
                    .and_then(|assets| serde_json::from_value::<Vec<AssetItem>>(assets.clone()).ok())
                    .unwrap_or_default();
                WorkerEvent::ChatReply { ok, reply, tool_trace, router, assets, preflight_note }
            }
            Err(err) => {
                WorkerEvent::ChatReply { ok: false, reply: err, tool_trace: Vec::new(), router: String::new(), assets: Vec::new(), preflight_note: None }
            }
        }
    }

    fn extract_tool_trace(val: &Value) -> Vec<String> {
        let Some(arr) = val.get("toolTrace").and_then(Value::as_array) else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|item| {
                let name = item.get("tool").or_else(|| item.get("name")).and_then(Value::as_str)?;
                let ok = item.get("ok").and_then(Value::as_bool).unwrap_or(true);
                Some(if ok { format!("OK: {name}") } else { format!("ERR: {name}") })
            })
            .collect()
    }

    fn call_mcp(stop: &Shutdown, studio_url: &str, label: &str, tool: &str, args: &Value) -> WorkerEvent {
        let body = json!({ "tool": tool, "args": args });
        match http_json(stop, "POST", studio_url, "/api/mcp/call", Some(&body), READ_TIMEOUT_LONG) {
            Ok(val) => {
                let ok = val.get("ok").and_then(Value::as_bool).unwrap_or(true);
                let summary = if ok { format!("Done: {label}") } else { val.get("error").and_then(Value::as_str).unwrap_or("MCP call failed").to_owned() };
                WorkerEvent::McpResult { label: label.to_owned(), ok, summary }
            }
            Err(err) => WorkerEvent::McpResult { label: label.to_owned(), ok: false, summary: err },
        }
    }

    fn failed_reference(summary: String) -> WorkerEvent {
        WorkerEvent::ReferenceAnalyzed { ok: false, summary, raw_data: None, swatches: Vec::new() }
    }

    fn analyze_reference(stop: &Shutdown, studio_url: &str, file_path: &str) -> WorkerEvent {
        let path = Path::new(file_path.trim());
        let suffix = path.extension().and_then(|value| value.to_str()).unwrap_or("").to_ascii_lowercase();
        if !["png", "jpg", "jpeg", "webp", "bmp", "gif"].contains(&suffix.as_str()) || !path.is_file() {
            return failed_reference("Choose a supported local image file".to_owned());
        }
        let bytes = match photocraft_format::read_file_limited(path, MAX_IMAGE_BYTES) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            Ok(_) => return failed_reference("Reference image is empty".to_owned()),
            Err(error) => return failed_reference(format!("Could not read reference (12 MiB limit): {error}")),
        };
        let filename = path.file_name().and_then(|name| name.to_str()).unwrap_or("reference.png");
        let payload = json!({ "filename": filename, "dataBase64": base64::engine::general_purpose::STANDARD.encode(bytes), "nColors": 5, "runOcr": true });
        match http_json(stop, "POST", studio_url, "/api/reference/analyze", Some(&payload), READ_TIMEOUT_LONG) {
            Ok(response) => decode_reference_response(filename, response),
            Err(error) => failed_reference(error),
        }
    }

    fn decode_reference_response(filename: &str, response: Value) -> WorkerEvent {
        let Some(data) = response.get("data").filter(|data| data.is_object()) else {
            return failed_reference("Reference analysis returned no structured data".to_owned());
        };
        if response["ok"].as_bool() != Some(true) || data["ok"].as_bool() != Some(true)
            || !data["width"].as_u64().is_some_and(|width| width > 0)
            || !data["height"].as_u64().is_some_and(|height| height > 0) {
            return failed_reference("Reference analysis failed or returned invalid dimensions".to_owned());
        }
        let swatches = extract_swatches(Some(data));
        WorkerEvent::ReferenceAnalyzed { ok: true, summary: format!("Analyzed {filename}"), raw_data: Some(data.clone()), swatches }
    }

    fn extract_swatches(data: Option<&Value>) -> Vec<String> {
        let Some(data) = data else { return Vec::new() };
        let mut out = Vec::new();
        if let Some(arr) = data.get("dominant_colors").or_else(|| data.get("palette")).and_then(Value::as_array) {
            for item in arr.iter().take(5) {
                if let Some(hex) = item.as_str() {
                    out.push(hex.to_owned());
                } else if let Some(hex) = item.get("hex").and_then(Value::as_str) {
                    out.push(hex.to_owned());
                }
            }
        }
        out
    }

    fn load_design_md(stop: &Shutdown, studio_url: &str, project_slug: &str) -> WorkerEvent {
        let slug = sanitize_slug(project_slug);
        let path = format!("/api/projects/{slug}/design");
        match http_json(stop, "GET", studio_url, &path, None, READ_TIMEOUT_SHORT) {
            Ok(val) => {
                match val.get("content").and_then(Value::as_str) {
                    Some(content) if val["ok"].as_bool() == Some(true) && val["slug"].as_str() == Some(slug.as_str()) =>
                        WorkerEvent::DesignLoaded { project_slug: slug, ok: true, content: content.to_owned(), error: None },
                    _ => WorkerEvent::DesignLoaded { project_slug: slug, ok: false, content: String::new(), error: Some("Invalid DESIGN.md response".to_owned()) },
                }
            }
            Err(err) => WorkerEvent::DesignLoaded { project_slug: slug, ok: false, content: String::new(), error: Some(err) },
        }
    }

    fn save_design_md(stop: &Shutdown, studio_url: &str, project_slug: &str, content: &str) -> WorkerEvent {
        let slug = sanitize_slug(project_slug);
        let path = format!("/api/projects/{slug}/design");
        let payload = json!({ "content": content });
        match http_json(stop, "PUT", studio_url, &path, Some(&payload), READ_TIMEOUT_SHORT) {
            Ok(value) if value["ok"].as_bool() == Some(true) && value["slug"].as_str() == Some(slug.as_str()) =>
                WorkerEvent::DesignSaved { ok: true, message: format!("Saved DESIGN.md ({slug})") },
            Ok(_) => WorkerEvent::DesignSaved { ok: false, message: "DESIGN.md save not confirmed".to_owned() },
            Err(err) => WorkerEvent::DesignSaved { ok: false, message: err },
        }
    }

    fn save_taste(stop: &Shutdown, studio_url: &str, payload: &Value) -> WorkerEvent {
        match http_json(stop, "POST", studio_url, "/api/taste/learn", Some(payload), READ_TIMEOUT_LONG) {
            Ok(response) => {
                let ok = response["ok"].as_bool() == Some(true) && response["tasteSaved"].as_bool() == Some(true);
                let message = response["message"].as_str().or_else(|| response["error"].as_str())
                    .unwrap_or("Taste save not confirmed; update the companion Studio backend").to_owned();
                WorkerEvent::TasteSaved { ok, message }
            }
            Err(error) => WorkerEvent::TasteSaved { ok: false, message: error },
        }
    }

    fn sanitize_slug(raw: &str) -> String {
        let filtered: String = raw.trim().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        if filtered.is_empty() { "default".to_owned() } else { filtered }
    }

    fn probe_tcp(host: &str, port: u16) -> bool {
        let Ok(mut addrs) = (host, port).to_socket_addrs() else {
            return false;
        };
        let Some(addr) = addrs.next() else {
            return false;
        };
        TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok()
    }

    pub(super) fn parse_base_url(base_url: &str) -> Result<(String, u16, String), String> {
        let trimmed = base_url.trim().trim_end_matches('/');
        if trimmed.starts_with("https://") {
            return Err("Native panel HTTP worker supports local http:// URLs only".to_owned());
        }
        let without_scheme = trimmed.strip_prefix("http://").unwrap_or(trimmed);
        let (host_port, prefix) = match without_scheme.find('/') {
            Some(idx) => (&without_scheme[..idx], without_scheme[idx..].to_owned()),
            None => (without_scheme, String::new()),
        };
        let (host, port) = match host_port.rsplit_once(':') {
            Some((h, p)) => (h.to_owned(), p.parse::<u16>().map_err(|_| "Invalid backend port".to_owned())?),
            None => (host_port.to_owned(), 80),
        };
        let host = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(&host);
        if host.is_empty() || port == 0 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':')) {
            return Err("Invalid backend host or port".to_owned());
        }
        if prefix.bytes().any(|b| b.is_ascii_control() || b == b' ') {
            return Err("Invalid backend path".to_owned());
        }
        Ok((host.to_owned(), port, prefix))
    }

    fn http_json(stop: &Shutdown, method: &str, base_url: &str, path: &str, body: Option<&Value>, timeout: Duration) -> Result<Value, String> {
        if stop.cancelled() {
            return Err("Worker stopped".to_owned());
        }
        let (host, port, prefix) = parse_base_url(base_url)?;
        let full_path = format!("{prefix}{path}");
        let connect_host = if host.eq_ignore_ascii_case("localhost") { "127.0.0.1" } else { &host };
        let mut addrs = (connect_host, port).to_socket_addrs().map_err(|e| format!("DNS error: {e}"))?;
        let addr = addrs.next().ok_or_else(|| "No address resolved".to_owned())?;
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| format!("Offline ({host}:{port}): {e}"))?;
        let socket = std::sync::Arc::new(stream);
        {
            let mut active = stop.active.lock().map_err(|_| "Worker lock poisoned")?;
            if stop.cancelled() {
                return Err("Worker stopped".to_owned());
            }
            *active = std::sync::Arc::downgrade(&socket);
        }
        let mut stream = socket.as_ref();
        stream.set_read_timeout(Some(timeout)).map_err(|e| format!("Cannot set read timeout: {e}"))?;
        stream.set_write_timeout(Some(timeout)).map_err(|e| format!("Cannot set write timeout: {e}"))?;

        let payload = match body {
            Some(v) => serde_json::to_vec(v).map_err(|e| format!("JSON encode error: {e}"))?,
            None => Vec::new(),
        };
        let authority = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
        let mut req = format!("{method} {full_path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\nAccept: application/json\r\n");
        if body.is_some() {
            req.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", payload.len()));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).map_err(|e| format!("Write error: {e}"))?;
        if !payload.is_empty() {
            stream.write_all(&payload).map_err(|e| format!("Body write error: {e}"))?;
        }
        let mut reader = BufReader::new(stream).take((MAX_RESPONSE_BYTES + 1) as u64);
        let (status, resp_body) = parse_http_response(&mut reader).map_err(|e| format!("Read error: {e}"))?;
        if reader.limit() == 0 {
            return Err("Response too large".to_owned());
        }
        decode_http_result(status, &resp_body)
    }

    fn decode_http_result(status: u16, body: &[u8]) -> Result<Value, String> {
        if !(200..300).contains(&status) {
            return if status == 404 { Err("Backend upgrade required (HTTP 404)".to_owned()) } else { Err(format!("HTTP {status}: request failed")) };
        }
        if body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(body).map_err(|_| format!("Invalid JSON response (HTTP {status})"))
    }

    fn read_line(input: &mut impl BufRead) -> std::io::Result<String> {
        let mut line = Vec::new();
        input.read_until(b'\n', &mut line)?;
        let line = line.strip_suffix(b"\r\n").ok_or(std::io::ErrorKind::InvalidData)?;
        Ok(String::from_utf8_lossy(line).into_owned())
    }

    fn parse_http_response(mut input: impl BufRead) -> std::io::Result<(u16, Vec<u8>)> {
        use std::io::ErrorKind::InvalidData;
        let status = read_line(&mut input)?.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or(InvalidData)?;
        let mut chunked = false;
        let mut length = None;
        loop {
            let line = read_line(&mut input)?;
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':').ok_or(InvalidData)?;
            if name.eq_ignore_ascii_case("transfer-encoding") {
                if !value.trim().eq_ignore_ascii_case("chunked") {
                    return Err(InvalidData.into());
                }
                chunked = true;
            } else if name.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse::<usize>().map_err(|_| InvalidData)?);
            }
        }
        // Read complete frames as bytes. A UTF-8 character can span two chunks.
        let mut body = Vec::new();
        if chunked {
            loop {
                let line = read_line(&mut input)?;
                let hex = line.split(';').next().unwrap_or_default().trim();
                if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(InvalidData.into());
                }
                let size = usize::from_str_radix(hex, 16).map_err(|_| InvalidData)?;
                if size == 0 {
                    while !read_line(&mut input)?.is_empty() {}
                    break;
                }
                let start = body.len();
                if size > MAX_RESPONSE_BYTES - start {
                    return Err(InvalidData.into());
                }
                body.resize(start + size, 0);
                input.read_exact(&mut body[start..])?;
                if !read_line(&mut input)?.is_empty() {
                    return Err(InvalidData.into());
                }
            }
        } else if let Some(size) = length {
            if size > MAX_RESPONSE_BYTES {
                return Err(InvalidData.into());
            }
            body.resize(size, 0);
            input.read_exact(&mut body)?;
        } else {
            input.read_to_end(&mut body)?;
            if body.len() > MAX_RESPONSE_BYTES {
                return Err(InvalidData.into());
            }
        }
        Ok((status, body))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reference_only_accepts_verified_analysis() {
            for response in [
                json!({"ok": false, "data": {"ok": true, "width": 20, "height": 10}}),
                json!({"ok": true, "data": {"ok": false, "width": 20, "height": 10}}),
                json!({"ok": true, "data": {"ok": true, "width": 0, "height": 10}}),
                json!({"ok": true, "data": {"ok": true}}),
            ] {
                let event = decode_reference_response("reference.png", response);
                assert!(matches!(event, WorkerEvent::ReferenceAnalyzed {ok: false, raw_data: None, ..}));
            }
            let event = decode_reference_response("reference.png", json!({"ok": true, "data": {"ok": true, "width": 20, "height": 10, "dominant_colors": [{"hex": "#112233"}]}}));
            assert!(matches!(event, WorkerEvent::ReferenceAnalyzed {ok: true, raw_data: Some(_), swatches, ..} if swatches == ["#112233"]));
        }

        #[test]
        fn parses_local_base_url() {
            assert_eq!(parse_base_url("http://127.0.0.1:8080/").unwrap(), ("127.0.0.1".to_owned(), 8080, String::new()));
            assert_eq!(parse_base_url("127.0.0.1:4096/api").unwrap(), ("127.0.0.1".to_owned(), 4096, "/api".to_owned()));
        }

        #[test]
        fn reassembles_split_utf8_before_json_decoding() {
            let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n2;x=y\r\n\"\xd8\r\n2\r\n\xa7\"\r\n0\r\nX-Test: ok\r\n\r\n";
            let (_, body) = parse_http_response(raw.as_slice()).unwrap();
            assert_eq!(serde_json::from_slice::<String>(&body).unwrap(), "\u{627}");
        }

        #[test]
        fn rejects_incomplete_or_overflowing_chunks() {
            for data in ["2\r\n{}\r\n", "3\r\n{}", "2\r\n{}xx0\r\n\r\n", "ffffffffffffffff\r\n{}"] {
                let raw = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{data}");
                assert!(parse_http_response(raw.as_bytes()).is_err());
            }
        }

        #[test]
        fn parses_chunked_http_response() {
            let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n{\"ok\":tru\r\n2\r\ne}\r\n0\r\n\r\n";
            let (status, body) = parse_http_response(raw.as_slice()).unwrap();
            assert_eq!(status, 200);
            assert_eq!(body, br#"{"ok":true}"#);
        }

        #[test]
        fn empty_success_response_is_supported_by_http_json() {
            let (status, body) = parse_http_response(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n".as_slice()).unwrap();
            assert_eq!(status, 204);
            assert!(body.is_empty());
            assert_eq!(decode_http_result(status, &body).unwrap(), Value::Null);
        }

        #[test]
        fn legacy_server_listing_returns_data_with_upgrade_status() {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                for (path, status, body) in [
                    ("/api/mcp/servers", "404 Not Found", "<html>Missing</html>"),
                    ("/api/health", "200 OK", r#"{"mcpServers":[{"id":"photocraft","enabled":true,"connected":true}]}"#),
                ] {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream.set_read_timeout(Some(READ_TIMEOUT_SHORT)).unwrap();
                    let mut req = BufReader::new(&stream);
                    assert_eq!(read_line(&mut req).unwrap(), format!("GET {path} HTTP/1.1"));
                    while !read_line(&mut req).unwrap().is_empty() {}
                    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
                }
            });
            let event = extension_action(&Shutdown::default(), &base, ExtensionAction::ListMcpServers);
            server.join().unwrap();
            let WorkerEvent::ExtensionResult { status, data: Some(data), .. } = event else {
                panic!("expected the legacy list with its upgrade status");
            };
            assert_eq!(status, ExtensionStatus::BackendUpgradeRequired);
            let servers: Vec<super::super::super::models::McpServerConfig> = serde_json::from_value(data).unwrap();
            assert_eq!(servers[0].id, "photocraft");
            assert!(servers[0].enabled);
        }

        #[test]
        fn refuses_to_send_credentials_to_a_non_loopback_backend() {
            let action = ExtensionAction::SaveSecrets { secrets: super::super::super::models::SecretSettings::default() };
            let event = extension_action(&Shutdown::default(), "http://192.0.2.1", action);
            assert!(matches!(event, WorkerEvent::ExtensionResult { status: ExtensionStatus::TransportError, data: None, .. }));
        }

        #[test]
        fn html_not_found_is_classified_without_json_parsing() {
            let (status, body) = parse_http_response(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot found".as_slice()).unwrap();
            assert_eq!(status, 404);
            assert_eq!(body, b"not found");
            assert!(decode_http_result(status, &body).unwrap_err().contains("Backend upgrade required"));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
use native::handle_request;

#[cfg(target_arch = "wasm32")]
fn handle_request(_request: WorkerRequest) -> WorkerEvent {
    WorkerEvent::SyncComplete { studio_online: false, control_online: false, health: None, brain: None, presets: None, error: Some("Desktop only".to_owned()) }
}
