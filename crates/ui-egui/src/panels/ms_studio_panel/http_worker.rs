//! Non-blocking background HTTP/1.1 worker for MS Studio Panel (`http://127.0.0.1:8080`).
//!
//! Uses only `std::net::TcpStream` and `std::sync::mpsc` so zero external HTTP crate
//! dependencies are needed, keeping compile times and memory footprint minimal.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use super::models::{WorkerEvent, WorkerRequest};

/// Handle owned by `MsStudioState` to send requests and drain finished events each frame.
pub(crate) struct HttpWorker {
    tx: Sender<WorkerRequest>,
    rx: Receiver<WorkerEvent>,
}

impl HttpWorker {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn spawn(ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<WorkerRequest>();
        let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
        let spawned = std::thread::Builder::new().name("ms-studio-http".to_owned()).spawn(move || {
            while let Ok(request) = req_rx.recv() {
                let event = handle_request(request);
                if evt_tx.send(event).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        if let Err(err) = spawned {
            log::warn!("failed to spawn MS Studio Panel HTTP worker: {err}");
        }
        Self { tx: req_tx, rx: evt_rx }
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
    use std::io::{Read, Write};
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

    pub(super) fn handle_request(request: WorkerRequest) -> WorkerEvent {
        match request {
            WorkerRequest::SyncAll { studio_url, control_port } => sync_all(&studio_url, control_port),
            WorkerRequest::SendChat { studio_url, payload } => send_chat(&studio_url, &payload),
            WorkerRequest::CallMcp { studio_url, label, tool, args } => call_mcp(&studio_url, &label, &tool, &args),
            WorkerRequest::AnalyzeReference { studio_url, file_path } => analyze_reference(&studio_url, &file_path),
            WorkerRequest::LoadDesignMd { studio_url, project_slug } => load_design_md(&studio_url, &project_slug),
            WorkerRequest::SaveDesignMd { studio_url, project_slug, content } => save_design_md(&studio_url, &project_slug, &content),
            WorkerRequest::SaveTaste { studio_url, payload } => save_taste(&studio_url, &payload),
        }
    }

    fn sync_all(studio_url: &str, control_port: u16) -> WorkerEvent {
        let control_online = probe_tcp("127.0.0.1", control_port);
        let health_res = http_json("GET", studio_url, "/api/health", None, READ_TIMEOUT_SHORT);
        let Ok(health_val) = health_res else {
            return WorkerEvent::SyncComplete { studio_online: false, control_online, health: None, brain: None, presets: None, error: health_res.err() };
        };
        let health = serde_json::from_value::<HealthStatus>(health_val).ok();
        let brain = http_json("GET", studio_url, "/api/brain", None, READ_TIMEOUT_SHORT).ok().and_then(|v| serde_json::from_value::<BrainData>(v).ok());
        let presets = http_json("GET", studio_url, "/api/chat/presets", None, READ_TIMEOUT_SHORT)
            .ok()
            .and_then(|v| v.get("presets").cloned())
            .and_then(|v| serde_json::from_value::<Vec<ChatPreset>>(v).ok());
        WorkerEvent::SyncComplete { studio_online: true, control_online, health, brain, presets, error: None }
    }

    fn send_chat(studio_url: &str, payload: &Value) -> WorkerEvent {
        match http_json("POST", studio_url, "/api/chat", Some(payload), READ_TIMEOUT_LONG) {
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

    fn call_mcp(studio_url: &str, label: &str, tool: &str, args: &Value) -> WorkerEvent {
        let body = json!({ "tool": tool, "args": args });
        match http_json("POST", studio_url, "/api/mcp/call", Some(&body), READ_TIMEOUT_LONG) {
            Ok(val) => {
                let ok = val.get("ok").and_then(Value::as_bool).unwrap_or(true);
                let summary = if ok { format!("Done: {label}") } else { val.get("error").and_then(Value::as_str).unwrap_or("MCP call failed").to_owned() };
                WorkerEvent::McpResult { label: label.to_owned(), ok, summary }
            }
            Err(err) => WorkerEvent::McpResult { label: label.to_owned(), ok: false, summary: err },
        }
    }

    fn analyze_reference(studio_url: &str, file_path: &str) -> WorkerEvent {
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
        match http_json("POST", studio_url, "/api/reference/analyze", Some(&payload), READ_TIMEOUT_LONG) {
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

    fn load_design_md(studio_url: &str, project_slug: &str) -> WorkerEvent {
        let slug = sanitize_slug(project_slug);
        let path = format!("/api/projects/{slug}/design");
        match http_json("GET", studio_url, &path, None, READ_TIMEOUT_SHORT) {
            Ok(val) => {
                let content = val.get("content").and_then(Value::as_str).unwrap_or("").to_owned();
                WorkerEvent::DesignLoaded { project_slug: slug, ok: true, content, error: None }
            }
            Err(err) => WorkerEvent::DesignLoaded { project_slug: slug, ok: false, content: String::new(), error: Some(err) },
        }
    }

    fn save_design_md(studio_url: &str, project_slug: &str, content: &str) -> WorkerEvent {
        let slug = sanitize_slug(project_slug);
        let path = format!("/api/projects/{slug}/design");
        let payload = json!({ "content": content });
        match http_json("PUT", studio_url, &path, Some(&payload), READ_TIMEOUT_SHORT) {
            Ok(_) => WorkerEvent::DesignSaved { ok: true, message: format!("Saved DESIGN.md ({slug})") },
            Err(err) => WorkerEvent::DesignSaved { ok: false, message: err },
        }
    }

    fn save_taste(studio_url: &str, payload: &Value) -> WorkerEvent {
        match http_json("POST", studio_url, "/api/taste/learn", Some(payload), READ_TIMEOUT_LONG) {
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

    fn http_json(method: &str, base_url: &str, path: &str, body: Option<&Value>, timeout: Duration) -> Result<Value, String> {
        let (host, port, prefix) = parse_base_url(base_url)?;
        let full_path = format!("{prefix}{path}");
        let mut addrs = (host.as_str(), port).to_socket_addrs().map_err(|e| format!("DNS error: {e}"))?;
        let addr = addrs.next().ok_or_else(|| "No address resolved".to_owned())?;
        let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| format!("Offline ({host}:{port}): {e}"))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));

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
        let mut raw = Vec::new();
        stream.take(MAX_RESPONSE_BYTES as u64).read_to_end(&mut raw).map_err(|e| format!("Read error: {e}"))?;
        let (status, resp_body) = parse_http_response(&raw)?;
        let parsed: Value = serde_json::from_slice(&resp_body).map_err(|e| format!("Invalid JSON ({status}): {e}"))?;
        if !(200..300).contains(&status) {
            let msg = parsed.get("error").and_then(Value::as_str).unwrap_or("Request failed");
            return Err(format!("HTTP {status}: {msg}"));
        }
        Ok(parsed)
    }

    pub(super) fn parse_http_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
        let Some(sep) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
            return Err("Malformed HTTP response".to_owned());
        };
        let head = String::from_utf8_lossy(&raw[..sep]);
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status = status_line.split_whitespace().nth(1).and_then(|s| s.parse::<u16>().ok()).ok_or_else(|| "Missing HTTP status".to_owned())?;
        let is_chunked = lines.any(|line| line.to_ascii_lowercase().starts_with("transfer-encoding:") && line.to_ascii_lowercase().contains("chunked"));
        let body = &raw[sep + 4..];
        if is_chunked { Ok((status, decode_chunked(body))) } else { Ok((status, body.to_vec())) }
    }

    pub(super) fn decode_chunked(mut input: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(line_end) = input.windows(2).position(|w| w == b"\r\n") {
            let size_text = String::from_utf8_lossy(&input[..line_end]);
            let size_hex = size_text.split(';').next().unwrap_or("").trim();
            let Ok(size) = usize::from_str_radix(size_hex, 16) else {
                break;
            };
            if size == 0 {
                break;
            }
            let start = line_end + 2;
            if start + size > input.len() {
                out.extend_from_slice(&input[start..]);
                break;
            }
            out.extend_from_slice(&input[start..start + size]);
            input = input.get(start + size + 2..).unwrap_or(&[]);
        }
        out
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
        fn parses_chunked_http_response() {
            let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n{\"ok\":tru\r\n2\r\ne}\r\n0\r\n\r\n";
            let (status, body) = parse_http_response(raw).unwrap();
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
