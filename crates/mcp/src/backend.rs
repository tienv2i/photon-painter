//! Command execution backends for `photon-painter-mcp` (`L4`, zero GUI).
//!
//! Supports both in-process headless [`Session`] execution and remote `--attach`
//! execution against a live GUI's `LiveControlServer` over TCP JSON-lines.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use photon_painter_engine::{CommandInfo, CommandInvocation, CommandSource, Session};
use serde_json::{Value, json};

/// Crop region in document pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Captured canvas PNG with original document and output dimensions.
#[derive(Clone, Debug)]
pub struct CanvasCapture {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub doc_width: u32,
    pub doc_height: u32,
    pub saved_path: Option<String>,
}

/// Domain-agnostic execution backend consumed by the MCP Code Mode server & Rhai sandbox.
pub trait McpBackend: Send + Sync {
    /// Lists all registered engine commands and their parameter schemas.
    fn list_commands(&self) -> Result<Vec<CommandInfo>, String>;

    /// Executes a single engine command by stable `id` with JSON `params`.
    fn execute_command(&self, id: &str, params: Value) -> Result<Value, String>;

    /// Captures a PNG screenshot from an attached live GUI window.
    /// Returns `(png_bytes, width, height, saved_path)`.
    fn capture_screenshot(&self, _path: Option<&str>, _timeout_ms: u64) -> Result<(Vec<u8>, u32, u32, String), String> {
        Err("`screenshot` with `source=\"window\"` requires an attached live GUI window (`photon-painter-cli --attach <addr|auto> mcp`); pass `source: \"canvas\"` to render the active document in any mode".to_string())
    }

    /// Renders the active document canvas (optionally cropped to `region` and resized to `max_dim`).
    fn capture_canvas(
        &self,
        path: Option<&str>,
        region: Option<CaptureRegion>,
        max_dim: Option<u32>,
    ) -> Result<CanvasCapture, String> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let tmp_export = std::env::temp_dir().join(format!("photon-painter-canvas-{nanos}.png"));
        let export_str = tmp_export.to_string_lossy().into_owned();
        let export_res = self.execute_command("painter.doc.export", json!({ "path": export_str }));
        if let Err(err) = export_res {
            let _ = std::fs::remove_file(&tmp_export);
            return Err(err);
        }
        let raw_bytes =
            std::fs::read(&tmp_export).map_err(|e| format!("failed to read exported canvas `{export_str}`: {e}"))?;
        let _ = std::fs::remove_file(&tmp_export);
        process_canvas_png(&raw_bytes, path, region, max_dim)
    }
}

fn process_canvas_png(
    raw_bytes: &[u8],
    save_path: Option<&str>,
    region: Option<CaptureRegion>,
    max_dim: Option<u32>,
) -> Result<CanvasCapture, String> {
    let mut img = image::load_from_memory_with_format(raw_bytes, image::ImageFormat::Png)
        .map_err(|e| format!("PNG decode failed: {e}"))?;
    let doc_width = img.width();
    let doc_height = img.height();

    if let Some(r) = region {
        let x = r.x.min(doc_width.saturating_sub(1));
        let y = r.y.min(doc_height.saturating_sub(1));
        let w = r.width.min(doc_width.saturating_sub(x)).max(1);
        let h = r.height.min(doc_height.saturating_sub(y)).max(1);
        img = img.crop_imm(x, y, w, h);
    }

    if let Some(limit) = max_dim {
        let limit = limit.clamp(64, 4096);
        if img.width() > limit || img.height() > limit {
            img = img.resize(limit, limit, image::imageops::FilterType::Triangle);
        }
    }

    let width = img.width();
    let height = img.height();
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| format!("PNG encode failed: {e}"))?;
    let bytes = out.into_inner();
    let saved_path = match save_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => {
            std::fs::write(p, &bytes).map_err(|e| format!("failed to write `{p}`: {e}"))?;
            Some(p.to_string())
        }
        None => None,
    };
    Ok(CanvasCapture { bytes, width, height, doc_width, doc_height, saved_path })
}

/// In-process headless backend wrapping a shared [`Session`].
#[derive(Clone)]
pub struct LocalSessionBackend {
    session: Arc<Mutex<Session>>,
}

impl LocalSessionBackend {
    pub fn new(session: Arc<Mutex<Session>>) -> Self {
        Self { session }
    }

    pub fn painter() -> Self {
        Self::new(Arc::new(Mutex::new(Session::painter())))
    }

    pub fn shared(&self) -> Arc<Mutex<Session>> {
        Arc::clone(&self.session)
    }
}

impl McpBackend for LocalSessionBackend {
    fn list_commands(&self) -> Result<Vec<CommandInfo>, String> {
        let guard = self.session.lock().map_err(|_| "session lock poisoned".to_string())?;
        Ok(guard.command_infos())
    }

    fn execute_command(&self, id: &str, params: Value) -> Result<Value, String> {
        let mut guard = self.session.lock().map_err(|_| "session lock poisoned".to_string())?;
        let out =
            guard.execute_from(CommandSource::Rpc, CommandInvocation::new(id, params)).map_err(|e| e.to_string())?;
        Ok(out.data)
    }
}

/// Remote TCP backend talking to a running GUI's `LiveControlServer` (`--attach <addr>`).
#[derive(Clone, Debug)]
pub struct RemoteTcpBackend {
    addr: String,
    timeout: Duration,
}

impl RemoteTcpBackend {
    pub fn new(addr: impl Into<String>) -> Self {
        Self { addr: addr.into(), timeout: Duration::from_secs(10) }
    }

    fn rpc_call(&self, method: &str, params: Value) -> Result<Value, String> {
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| format!("failed to connect to {}: {e}", self.addr))?;
        let _ = stream.set_read_timeout(Some(self.timeout));
        let _ = stream.set_write_timeout(Some(self.timeout));
        let req = json!({ "id": 1, "method": method, "params": params });
        let line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        stream.write_all(b"\n").map_err(|e| e.to_string())?;
        stream.flush().map_err(|e| e.to_string())?;

        let mut reader = BufReader::new(stream);
        let mut resp_line = String::new();
        reader.read_line(&mut resp_line).map_err(|e| e.to_string())?;
        let resp: Value = serde_json::from_str(resp_line.trim()).map_err(|e| format!("invalid RPC response: {e}"))?;
        if resp.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(resp.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let msg = resp.get("error").and_then(Value::as_str).unwrap_or("remote RPC error");
            Err(msg.to_string())
        }
    }
}

impl McpBackend for RemoteTcpBackend {
    fn list_commands(&self) -> Result<Vec<CommandInfo>, String> {
        let val = self.rpc_call("command.list", json!({}))?;
        serde_json::from_value(val).map_err(|e| format!("failed to parse command list: {e}"))
    }

    fn execute_command(&self, id: &str, params: Value) -> Result<Value, String> {
        let val = self.rpc_call("command.run", json!({ "command": id, "params": params }))?;
        Ok(val.get("data").cloned().unwrap_or(val))
    }

    fn capture_screenshot(&self, path: Option<&str>, timeout_ms: u64) -> Result<(Vec<u8>, u32, u32, String), String> {
        let (target_path, is_temp) = match path.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => (p.to_string(), false),
            None => {
                let nanos =
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
                let tmp = std::env::temp_dir().join(format!("photon-painter-mcp-{nanos}.png"));
                (tmp.to_string_lossy().into_owned(), true)
            }
        };
        let queued = self
            .rpc_call("command.run", json!({ "command": "ui.debug.screenshot", "params": { "path": target_path } }))?;
        let req_id = queued
            .get("data")
            .and_then(|d| d.get("id"))
            .and_then(Value::as_u64)
            .ok_or_else(|| "missing screenshot request id".to_string())?;
        let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms.clamp(200, 30_000));
        while std::time::Instant::now() < deadline {
            let snap = self.rpc_call("ui.snapshot", json!({}))?;
            if let Some(report) = snap.get("last_screenshot")
                && report.get("id").and_then(Value::as_u64) == Some(req_id)
            {
                if report.get("ok").and_then(Value::as_bool) != Some(true) {
                    let msg = report.get("error").and_then(Value::as_str).unwrap_or("screenshot capture failed");
                    return Err(msg.to_string());
                }
                let width = report.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
                let height = report.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
                let bytes = std::fs::read(&target_path)
                    .map_err(|e| format!("failed to read captured screenshot `{target_path}`: {e}"))?;
                if is_temp {
                    let _ = std::fs::remove_file(&target_path);
                }
                return Ok((bytes, width, height, target_path));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if is_temp {
            let _ = std::fs::remove_file(&target_path);
        }
        Err(format!("timed out after {timeout_ms} ms waiting for GUI screenshot"))
    }
}

/// Dynamic backend for `--attach auto mcp` that probes for a live GUI on each call
/// and seamlessly falls back to an in-process [`LocalSessionBackend`] when no GUI is open.
pub struct AutoAttachBackend {
    probe_addr: Box<dyn Fn() -> Option<String> + Send + Sync>,
    fallback: LocalSessionBackend,
}

impl AutoAttachBackend {
    pub fn new(probe_addr: impl Fn() -> Option<String> + Send + Sync + 'static, fallback: LocalSessionBackend) -> Self {
        Self { probe_addr: Box::new(probe_addr), fallback }
    }

    fn live_remote(&self) -> Option<RemoteTcpBackend> {
        (self.probe_addr)().map(RemoteTcpBackend::new)
    }
}

impl McpBackend for AutoAttachBackend {
    fn list_commands(&self) -> Result<Vec<CommandInfo>, String> {
        if let Some(remote) = self.live_remote() {
            match remote.list_commands() {
                Ok(cmds) => return Ok(cmds),
                Err(_) => return self.fallback.list_commands(),
            }
        }
        self.fallback.list_commands()
    }

    fn execute_command(&self, id: &str, params: Value) -> Result<Value, String> {
        if let Some(remote) = self.live_remote() {
            return remote.execute_command(id, params);
        }
        self.fallback.execute_command(id, params)
    }

    fn capture_screenshot(&self, path: Option<&str>, timeout_ms: u64) -> Result<(Vec<u8>, u32, u32, String), String> {
        if let Some(remote) = self.live_remote() {
            return remote.capture_screenshot(path, timeout_ms);
        }
        Err("no live photon-painter GUI window is currently running for `source=\"window\"`; open `photon-painter` (it will attach automatically) or pass `source: \"canvas\"` to render headlessly".to_string())
    }
}
