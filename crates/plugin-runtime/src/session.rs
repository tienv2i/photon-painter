//! Level 2 Interactive Real-Time Canvas Session runtime.
//!
//! Manages stateful plugin sessions backed by a RAM-backed shared-memory proxy framebuffer
//! (`/dev/shm` when available, falling back to system tempfs), dirty-rect partial readback,
//! pointer-move event coalescing (backpressure), declarative overlays, and session undo/redo.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use painter_plugin_api::{
    CanvasEvent, HistogramData, OutputKind, OverlayPrimitive, Request, Response, Settings,
    pixel_count,
};

use crate::{Package, ProgressCallback, RasterInput, RasterOutput, Result, Runtime, Worker};

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// Tightly packed RGBA8 pixel patch for a dirty sub-rectangle `[x0, y0, x1, y1]` in proxy space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirtyFramePatch {
    pub dirty: [u32; 4],
    pub rgba: Vec<u8>,
}

/// Incremental frame update returned by an [`InteractiveSession`].
#[derive(Clone, Debug, PartialEq)]
pub struct SessionFrameUpdate {
    pub patch: Option<DirtyFramePatch>,
    pub overlays: Vec<OverlayPrimitive>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Level 3 bidirectional settings update emitted by Worker (e.g. Auto Tone / WB Eyedropper).
    pub settings_patch: Option<Settings>,
    /// Level 3 live 256-bin R/G/B/Luma histogram emitted by Worker.
    pub histogram: Option<HistogramData>,
}

/// Apply a Worker-emitted `settings_patch` onto the Host's active settings map.
pub fn apply_settings_patch(current: &mut Settings, patch: &Settings) {
    for (k, v) in patch {
        current.insert(k.clone(), v.clone());
    }
}

/// Coalesce high-frequency canvas events before sending to the worker:
/// - Adjacent `PointerMove` events with matching modifiers are merged into one batch.
/// - Adjacent `SettingChanged` events collapse to the newest settings snapshot (latest-wins).
pub fn coalesce_canvas_events(events: Vec<CanvasEvent>) -> Vec<CanvasEvent> {
    let mut out: Vec<CanvasEvent> = Vec::with_capacity(events.len());
    for event in events {
        match (out.last_mut(), event) {
            (
                Some(CanvasEvent::PointerMove {
                    points: prev_pts,
                    shift: ps,
                    alt: pa,
                    ctrl: pc,
                }),
                CanvasEvent::PointerMove {
                    points: mut next_pts,
                    shift: ns,
                    alt: na,
                    ctrl: nc,
                },
            ) if *ps == ns && *pa == na && *pc == nc => {
                prev_pts.append(&mut next_pts);
            }
            (
                Some(CanvasEvent::SettingChanged { settings: prev }),
                CanvasEvent::SettingChanged { settings: next },
            ) => {
                *prev = next;
            }
            (_, ev) => out.push(ev),
        }
    }
    out
}

/// Create a per-session directory in RAM-backed `/dev/shm` on Unix when available,
/// falling back to the standard system temp directory.
fn create_session_shm_dir() -> std::io::Result<tempfile::TempDir> {
    #[cfg(unix)]
    {
        let shm_root = Path::new("/dev/shm");
        if shm_root.is_dir()
            && let Ok(dir) = tempfile::Builder::new()
                .prefix("photon-plugin-session-")
                .tempdir_in(shm_root)
        {
            return Ok(dir);
        }
    }
    tempfile::Builder::new()
        .prefix("photon-plugin-session-")
        .tempdir()
}

/// Bilinear downsample of tightly packed RGBA8 into `(dst_w, dst_h)`.
fn downsample_rgba_bilinear(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    if src_w == dst_w && src_h == dst_h {
        return src.to_vec();
    }
    let mut dst = vec![0u8; dst_w as usize * dst_h as usize * 4];
    let sx = src_w as f32 / dst_w.max(1) as f32;
    let sy = src_h as f32 / dst_h.max(1) as f32;
    for y in 0..dst_h {
        let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (src_h - 1) as f32);
        let y0 = fy.floor() as u32;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f32;
        for x in 0..dst_w {
            let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (src_w - 1) as f32);
            let x0 = fx.floor() as u32;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f32;
            let i00 = (y0 as usize * src_w as usize + x0 as usize) * 4;
            let i10 = (y0 as usize * src_w as usize + x1 as usize) * 4;
            let i01 = (y1 as usize * src_w as usize + x0 as usize) * 4;
            let i11 = (y1 as usize * src_w as usize + x1 as usize) * 4;
            let out_i = (y as usize * dst_w as usize + x as usize) * 4;
            for c in 0..4 {
                let top = src[i00 + c] as f32 * (1.0 - wx) + src[i10 + c] as f32 * wx;
                let bot = src[i01 + c] as f32 * (1.0 - wx) + src[i11 + c] as f32 * wx;
                dst[out_i + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    dst
}

/// Read ONLY the dirty sub-rectangle `[x0, y0, x1, y1]` from the shared-memory RGBA8 buffer.
fn read_dirty_patch(
    shm_path: &Path,
    proxy_w: u32,
    proxy_h: u32,
    dirty: [u32; 4],
) -> Result<Option<DirtyFramePatch>> {
    let x0 = dirty[0].min(proxy_w);
    let y0 = dirty[1].min(proxy_h);
    let x1 = dirty[2].min(proxy_w);
    let y1 = dirty[3].min(proxy_h);
    if x1 <= x0 || y1 <= y0 {
        return Ok(None);
    }
    let dw = (x1 - x0) as usize;
    let dh = (y1 - y0) as usize;
    let row_bytes = dw * 4;
    let stride = proxy_w as u64 * 4;
    let mut file = std::fs::File::open(shm_path)?;
    let mut rgba = vec![0u8; row_bytes * dh];
    for row in 0..dh {
        let offset = (y0 as u64 + row as u64) * stride + x0 as u64 * 4;
        file.seek(SeekFrom::Start(offset))?;
        let start = row * row_bytes;
        file.read_exact(&mut rgba[start..start + row_bytes])?;
    }
    Ok(Some(DirtyFramePatch {
        dirty: [x0, y0, x1, y1],
        rgba,
    }))
}

/// Active Level 2 interactive session backed by a dedicated plugin worker process and
/// RAM-backed shared-memory proxy framebuffer.
pub struct InteractiveSession {
    session_id: String,
    worker: Worker,
    shm_dir: tempfile::TempDir,
    shm_path: PathBuf,
    full_width: u32,
    full_height: u32,
    proxy_w: u32,
    proxy_h: u32,
}

impl InteractiveSession {
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn full_size(&self) -> (u32, u32) {
        (self.full_width, self.full_height)
    }

    pub fn proxy_size(&self) -> (u32, u32) {
        (self.proxy_w, self.proxy_h)
    }

    pub fn shm_path(&self) -> &Path {
        &self.shm_path
    }

    /// Deliver one or more canvas events (auto-coalesced) and read only the dirty proxy patch.
    pub async fn send_events(&mut self, events: Vec<CanvasEvent>) -> Result<SessionFrameUpdate> {
        let events = coalesce_canvas_events(events);
        if events.is_empty() {
            return Ok(SessionFrameUpdate {
                patch: None,
                overlays: Vec::new(),
                can_undo: false,
                can_redo: false,
                settings_patch: None,
                histogram: None,
            });
        }
        let req = Request::SessionEvent {
            session_id: self.session_id.clone(),
            events,
        };
        self.handle_frame_response(req).await
    }

    /// Delegate `Ctrl+Z` undo inside the interactive session to the worker.
    pub async fn undo(&mut self) -> Result<SessionFrameUpdate> {
        let req = Request::SessionUndo {
            session_id: self.session_id.clone(),
        };
        self.handle_frame_response(req).await
    }

    /// Delegate `Ctrl+Shift+Z` redo inside the interactive session to the worker.
    pub async fn redo(&mut self) -> Result<SessionFrameUpdate> {
        let req = Request::SessionRedo {
            session_id: self.session_id.clone(),
        };
        self.handle_frame_response(req).await
    }

    async fn handle_frame_response(&mut self, request: Request) -> Result<SessionFrameUpdate> {
        match self.worker.exchange(request, &|_| {}).await? {
            Response::FrameReady {
                session_id,
                dirty,
                overlays,
                can_undo,
                can_redo,
                settings_patch,
                histogram,
            } if session_id == self.session_id => {
                let patch = match dirty {
                    Some(rect) => {
                        read_dirty_patch(&self.shm_path, self.proxy_w, self.proxy_h, rect)?
                    }
                    None => None,
                };
                Ok(SessionFrameUpdate {
                    patch,
                    overlays,
                    can_undo,
                    can_redo,
                    settings_patch,
                    histogram,
                })
            }
            _ => Err("Unexpected interactive session frame response".into()),
        }
    }

    /// Commit the session at full resolution and return the final [`RasterOutput`].
    pub async fn commit(
        mut self,
        output: OutputKind,
        progress: ProgressCallback<'_>,
    ) -> Result<RasterOutput> {
        let count =
            pixel_count(self.full_width, self.full_height).ok_or("Unsupported image dimensions")?;
        let output_path = self.shm_dir.path().join(match output {
            OutputKind::AlphaMask => "commit.gray",
            OutputKind::Rgba => "commit.rgba",
        });
        let req = Request::CommitSession {
            session_id: self.session_id.clone(),
            output: output_path.clone(),
        };
        if !matches!(
            self.worker.exchange(req, progress).await?,
            Response::Complete
        ) {
            return Err("Unexpected commit session response".into());
        }
        let expected = match output {
            OutputKind::AlphaMask => count,
            OutputKind::Rgba => count * 4,
        };
        let bytes = tokio::fs::read(&output_path).await?;
        if bytes.len() != expected {
            return Err("Plugin commit output has incorrect dimensions".into());
        }
        Ok(match output {
            OutputKind::AlphaMask => RasterOutput::AlphaMask(bytes),
            OutputKind::Rgba => RasterOutput::Rgba(bytes),
        })
    }

    /// Abort the session without producing output.
    pub async fn cancel(mut self) -> Result<()> {
        let req = Request::CancelSession {
            session_id: self.session_id.clone(),
        };
        let _ = self.worker.exchange(req, &|_| {}).await;
        Ok(())
    }
}

impl Runtime {
    /// Start a Level 2 stateful interactive canvas session backed by a RAM-backed proxy
    /// framebuffer (`max_proxy_edge` clamps the longest edge of the interactive preview).
    pub async fn begin_session(
        &self,
        package: &Package,
        action: String,
        settings: Settings,
        raster: RasterInput,
        max_proxy_edge: u32,
        progress: ProgressCallback<'_>,
    ) -> Result<(InteractiveSession, SessionFrameUpdate)> {
        let count =
            pixel_count(raster.width, raster.height).ok_or("Unsupported image dimensions")?;
        if raster.rgba.len() != count * 4 {
            return Err("Invalid raster buffer".into());
        }
        let max_dim = raster.width.max(raster.height).max(1);
        let limit = max_proxy_edge.max(1);
        let (proxy_w, proxy_h) = if max_dim > limit {
            let scale = limit as f64 / max_dim as f64;
            (
                ((raster.width as f64 * scale).round() as u32).max(1),
                ((raster.height as f64 * scale).round() as u32).max(1),
            )
        } else {
            (raster.width, raster.height)
        };

        let shm_dir = create_session_shm_dir()?;
        let input_path = shm_dir.path().join("source.rgba");
        let shm_path = shm_dir.path().join("preview.rgba");
        let proxy_rgba =
            downsample_rgba_bilinear(&raster.rgba, raster.width, raster.height, proxy_w, proxy_h);
        tokio::fs::write(&input_path, &raster.rgba).await?;
        tokio::fs::write(&shm_path, &proxy_rgba).await?;

        let session_id = format!("sess-{}", NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed));
        let mut worker = Worker::start(package).await?;
        let req = Request::BeginSession {
            session_id: session_id.clone(),
            action,
            settings,
            width: raster.width,
            height: raster.height,
            input: input_path,
            proxy_w,
            proxy_h,
            shm_path: shm_path.clone(),
        };
        let initial = match worker.exchange(req, progress).await? {
            Response::SessionStarted {
                session_id: resp_id,
                overlays,
                can_undo,
                can_redo,
                settings_patch,
                histogram,
            } if resp_id == session_id => SessionFrameUpdate {
                patch: Some(DirtyFramePatch {
                    dirty: [0, 0, proxy_w, proxy_h],
                    rgba: proxy_rgba,
                }),
                overlays,
                can_undo,
                can_redo,
                settings_patch,
                histogram,
            },
            _ => return Err("Unexpected BeginSession response from plugin worker".into()),
        };

        let session = InteractiveSession {
            session_id,
            worker,
            shm_dir,
            shm_path,
            full_width: raster.width,
            full_height: raster.height,
            proxy_w,
            proxy_h,
        };
        Ok((session, initial))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesce_pointer_move_events_merges_adjacent_batches() {
        let events = vec![
            CanvasEvent::PointerDown {
                x: 1.0,
                y: 2.0,
                pressure: 1.0,
                button: 0,
                shift: false,
                alt: false,
                ctrl: false,
            },
            CanvasEvent::PointerMove {
                points: vec![[3.0, 4.0, 0.8]],
                shift: false,
                alt: false,
                ctrl: false,
            },
            CanvasEvent::PointerMove {
                points: vec![[5.0, 6.0, 0.9], [7.0, 8.0, 1.0]],
                shift: false,
                alt: false,
                ctrl: false,
            },
            CanvasEvent::PointerMove {
                points: vec![[9.0, 10.0, 1.0]],
                shift: true,
                alt: false,
                ctrl: false,
            },
            CanvasEvent::PointerUp { x: 9.0, y: 10.0 },
        ];
        let merged = coalesce_canvas_events(events);
        assert_eq!(merged.len(), 4);
        match &merged[1] {
            CanvasEvent::PointerMove { points, shift, .. } => {
                assert!(!shift);
                assert_eq!(points.len(), 3);
                assert_eq!(points[0], [3.0, 4.0, 0.8]);
                assert_eq!(points[2], [7.0, 8.0, 1.0]);
            }
            other => panic!("expected merged PointerMove, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn interactive_session_shm_dirty_rect_and_undo_round_trip() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let script_path = dir.path().join("mock_session_worker.py");
        let script = r#"#!/usr/bin/env python3
import json, sys, os

shm_path = None
pw = ph = fw = fh = 0
src_path = None
history = []
redo_stack = []

def write_pixel(path, w, x, y, rgba):
    with open(path, "r+b") as f:
        f.seek((y * w + x) * 4)
        f.write(bytes(rgba))

for line in sys.stdin:
    req = json.loads(line)
    m = req["method"]
    if m == "hello":
        print(json.dumps({"status": "hello", "api_version": 1}), flush=True)
    elif m == "begin_session":
        shm_path = req["shm_path"]
        pw, ph = req["proxy_w"], req["proxy_h"]
        fw, fh = req["width"], req["height"]
        src_path = req["input"]
        print(json.dumps({
            "status": "session_started",
            "session_id": req["session_id"],
            "overlays": [{"kind": "circle", "x": 4.0, "y": 4.0, "radius": 2.0, "color": [255, 0, 0, 255]}],
            "can_undo": False,
            "can_redo": False,
        }), flush=True)
    elif m == "session_event":
        with open(shm_path, "rb") as f:
            history.append(f.read())
        redo_stack.clear()
        write_pixel(shm_path, pw, 2, 3, [10, 200, 30, 255])
        print(json.dumps({
            "status": "frame_ready",
            "session_id": req["session_id"],
            "dirty": [2, 3, 3, 4],
            "overlays": [{"kind": "handle", "id": "pin-1", "x": 2.0, "y": 3.0, "active": True, "color": [0, 255, 0, 255]}],
            "can_undo": True,
            "can_redo": False,
            "settings_patch": {"exposure": 0.75},
            "histogram": {"r": [1, 2], "g": [3, 4], "b": [5, 6], "luma": [2, 4]},
        }), flush=True)
    elif m == "session_undo":
        with open(shm_path, "rb") as f:
            redo_stack.append(f.read())
        prev = history.pop()
        with open(shm_path, "wb") as f:
            f.write(prev)
        print(json.dumps({
            "status": "frame_ready",
            "session_id": req["session_id"],
            "dirty": [2, 3, 3, 4],
            "overlays": [],
            "can_undo": len(history) > 0,
            "can_redo": True,
        }), flush=True)
    elif m == "session_redo":
        with open(shm_path, "rb") as f:
            history.append(f.read())
        nxt = redo_stack.pop()
        with open(shm_path, "wb") as f:
            f.write(nxt)
        print(json.dumps({
            "status": "frame_ready",
            "session_id": req["session_id"],
            "dirty": [2, 3, 3, 4],
            "overlays": [],
            "can_undo": True,
            "can_redo": len(redo_stack) > 0,
        }), flush=True)
    elif m == "commit_session":
        with open(shm_path, "rb") as f:
            data = f.read()
        with open(req["output"], "wb") as f:
            f.write(data)
        print(json.dumps({"status": "complete"}), flush=True)
    elif m == "cancel_session":
        print(json.dumps({"status": "complete"}), flush=True)
"#;
        std::fs::write(&script_path, script).unwrap();
        std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700)).unwrap();

        let manifest = painter_plugin_api::Manifest {
            id: "mock.interactive".into(),
            version: "0.1.0".into(),
            api_version: painter_plugin_api::API_VERSION,
            name: painter_plugin_api::Text {
                en: "Mock Interactive".into(),
                vi: None,
            },
            description: None,
            executable: PathBuf::from("mock_session_worker.py"),
            warm_up: false,
            settings: vec![],
            actions: vec![],
            settings_dialog: None,
        };
        let package = Package {
            root: dir.path().to_path_buf(),
            manifest,
        };
        let runtime = Runtime::default();
        let raster = RasterInput {
            width: 8,
            height: 8,
            rgba: vec![50u8; 8 * 8 * 4],
        };
        let (mut session, init) = runtime
            .begin_session(
                &package,
                "warp".into(),
                Settings::new(),
                raster,
                720,
                &|_| {},
            )
            .await
            .expect("begin_session should succeed");
        assert_eq!(session.proxy_size(), (8, 8));
        assert_eq!(init.overlays.len(), 1);
        assert!(!init.can_undo);

        let frame = session
            .send_events(vec![CanvasEvent::PointerMove {
                points: vec![[2.0, 3.0, 1.0]],
                shift: false,
                alt: false,
                ctrl: false,
            }])
            .await
            .expect("send_events should succeed");
        assert!(frame.can_undo);
        assert!(!frame.can_redo);
        assert_eq!(frame.overlays.len(), 1);
        assert_eq!(
            frame
                .settings_patch
                .as_ref()
                .and_then(|s| s.get("exposure"))
                .and_then(|v| v.as_f64()),
            Some(0.75)
        );
        assert_eq!(
            frame.histogram.as_ref().map(|h| h.luma.as_slice()),
            Some(&[2u32, 4][..])
        );
        let mut host_settings = Settings::new();
        apply_settings_patch(&mut host_settings, frame.settings_patch.as_ref().unwrap());
        assert_eq!(
            host_settings.get("exposure").and_then(|v| v.as_f64()),
            Some(0.75)
        );
        let patch = frame.patch.expect("dirty patch must be read from shm");
        assert_eq!(patch.dirty, [2, 3, 3, 4]);
        assert_eq!(patch.rgba, vec![10, 200, 30, 255]);

        let undone = session.undo().await.expect("undo should succeed");
        assert!(!undone.can_undo);
        assert!(undone.can_redo);
        assert_eq!(undone.patch.unwrap().rgba, vec![50, 50, 50, 50]);

        let redone = session.redo().await.expect("redo should succeed");
        assert!(redone.can_undo);
        assert!(!redone.can_redo);
        assert_eq!(redone.patch.unwrap().rgba, vec![10, 200, 30, 255]);

        let committed = session
            .commit(OutputKind::Rgba, &|_| {})
            .await
            .expect("commit should succeed");
        match committed {
            RasterOutput::Rgba(bytes) => {
                let off = (3 * 8 + 2) * 4;
                assert_eq!(&bytes[off..off + 4], &[10, 200, 30, 255]);
            }
            RasterOutput::AlphaMask(_) => panic!("expected Rgba output"),
        }
    }
}
