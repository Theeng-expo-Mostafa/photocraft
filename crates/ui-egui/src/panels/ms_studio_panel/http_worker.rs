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

    pub(crate) fn send(&self, request: WorkerRequest) {
        if let Err(err) = self.tx.send(request) {
            log::warn!("MS Studio Panel worker channel closed: {err}");
        }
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

    use super::super::models::{BrainData, ChatPreset, HealthStatus, WorkerEvent, WorkerRequest};

    const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
    const READ_TIMEOUT_SHORT: Duration = Duration::from_secs(8);
    const READ_TIMEOUT_LONG: Duration = Duration::from_secs(60);
    const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
    const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024;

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
        }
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
                let ok = val.get("ok").and_then(Value::as_bool).unwrap_or(true);
                let reply = val.get("reply").and_then(Value::as_str).or_else(|| val.get("error").and_then(Value::as_str)).unwrap_or("").to_owned();
                let tool_trace = extract_tool_trace(&val);
                let preflight_note = val.get("preflightSummary").and_then(Value::as_str).map(str::to_owned);
                WorkerEvent::ChatReply { ok, reply, tool_trace, preflight_note }
            }
            Err(err) => WorkerEvent::ChatReply { ok: false, reply: err, tool_trace: Vec::new(), preflight_note: None },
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

    fn analyze_reference(stop: &Shutdown, studio_url: &str, file_path: &str) -> WorkerEvent {
        let path = Path::new(file_path.trim());
        let meta = match std::fs::metadata(path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => {
                return WorkerEvent::ReferenceAnalyzed { ok: false, summary: "Reference path is not a file".to_owned(), raw_data: None, swatches: Vec::new() };
            }
            Err(err) => {
                return WorkerEvent::ReferenceAnalyzed { ok: false, summary: format!("Cannot read file: {err}"), raw_data: None, swatches: Vec::new() };
            }
        };
        if meta.len() > MAX_IMAGE_BYTES {
            return WorkerEvent::ReferenceAnalyzed {
                ok: false,
                summary: "Reference image exceeds 12 MB limit".to_owned(),
                raw_data: None,
                swatches: Vec::new(),
            };
        }
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(err) => {
                return WorkerEvent::ReferenceAnalyzed { ok: false, summary: format!("Read failed: {err}"), raw_data: None, swatches: Vec::new() };
            }
        };
        let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("reference.png");
        let payload = json!({
            "filename": filename,
            "dataBase64": base64::engine::general_purpose::STANDARD.encode(bytes),
            "nColors": 5,
            "runOcr": true
        });
        match http_json(stop, "POST", studio_url, "/api/reference/analyze", Some(&payload), READ_TIMEOUT_LONG) {
            Ok(val) => {
                let data = val.get("data").cloned();
                let swatches = extract_swatches(data.as_ref());
                let summary = if swatches.is_empty() { format!("Analyzed {filename}") } else { format!("Analyzed {filename}: {}", swatches.join(" ")) };
                WorkerEvent::ReferenceAnalyzed { ok: val.get("ok").and_then(Value::as_bool).unwrap_or(true), summary, raw_data: data, swatches }
            }
            Err(err) => WorkerEvent::ReferenceAnalyzed { ok: false, summary: err, raw_data: None, swatches: Vec::new() },
        }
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
                let content = val.get("content").and_then(Value::as_str).unwrap_or("").to_owned();
                WorkerEvent::DesignLoaded { project_slug: slug, ok: true, content, error: None }
            }
            Err(err) => WorkerEvent::DesignLoaded { project_slug: slug, ok: false, content: String::new(), error: Some(err) },
        }
    }

    fn save_design_md(stop: &Shutdown, studio_url: &str, project_slug: &str, content: &str) -> WorkerEvent {
        let slug = sanitize_slug(project_slug);
        let path = format!("/api/projects/{slug}/design");
        let payload = json!({ "content": content });
        match http_json(stop, "PUT", studio_url, &path, Some(&payload), READ_TIMEOUT_SHORT) {
            Ok(_) => WorkerEvent::DesignSaved { ok: true, message: format!("Saved DESIGN.md ({slug})") },
            Err(err) => WorkerEvent::DesignSaved { ok: false, message: err },
        }
    }

    fn save_taste(stop: &Shutdown, studio_url: &str, payload: &Value) -> WorkerEvent {
        match http_json(stop, "POST", studio_url, "/api/taste/learn", Some(payload), READ_TIMEOUT_LONG) {
            Ok(val) => {
                let ok = val.get("ok").and_then(Value::as_bool).unwrap_or(true);
                let message = if ok {
                    "Saved taste, recipe, and semantic memory".to_owned()
                } else {
                    val.get("error").and_then(Value::as_str).unwrap_or("Taste save failed").to_owned()
                };
                WorkerEvent::TasteSaved { ok, message }
            }
            Err(err) => WorkerEvent::TasteSaved { ok: false, message: err },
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
            Some((h, p)) => (h.to_owned(), p.parse::<u16>().map_err(|_| format!("Invalid port in {base_url}"))?),
            None => (host_port.to_owned(), 80),
        };
        if host.is_empty() {
            return Err(format!("Missing host in {base_url}"));
        }
        Ok((host, port, prefix))
    }

    fn http_json(stop: &Shutdown, method: &str, base_url: &str, path: &str, body: Option<&Value>, timeout: Duration) -> Result<Value, String> {
        if stop.cancelled() {
            return Err("Worker stopped".to_owned());
        }
        let (host, port, prefix) = parse_base_url(base_url)?;
        let full_path = format!("{prefix}{path}");
        let mut addrs = (host.as_str(), port).to_socket_addrs().map_err(|e| format!("DNS error: {e}"))?;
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
        let mut req = format!("{method} {full_path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nAccept: application/json\r\n");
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
        let parsed: Value = serde_json::from_slice(&resp_body).map_err(|e| format!("Invalid JSON ({status}): {e}"))?;
        if !(200..300).contains(&status) {
            let msg = parsed.get("error").and_then(Value::as_str).unwrap_or("Request failed");
            return Err(format!("HTTP {status}: {msg}"));
        }
        Ok(parsed)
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
    }
}

#[cfg(not(target_arch = "wasm32"))]
use native::handle_request;

#[cfg(target_arch = "wasm32")]
fn handle_request(_request: WorkerRequest) -> WorkerEvent {
    WorkerEvent::SyncComplete { studio_online: false, control_online: false, health: None, brain: None, presets: None, error: Some("Desktop only".to_owned()) }
}
