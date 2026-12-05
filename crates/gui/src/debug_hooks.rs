//! GUI Automation & Debug Hooks Bridge (`fw-observe::DebugRouter` + `comp-egui-viewport`).
//!
//! Connects the live `eframe`/`egui` render loop to `photon-framework`'s automation-agent
//! IPC contract:
//! - `CaptureScreenshot`: requests an `egui` framebuffer screenshot and writes PNG to `screenshot_dir`
//! - `CaptureUiTree`: builds a structured `UiTreeReport` with semantic nodes for chrome, tools, docs, layers, dialogs
//! - `PerformAction`: dispatches semantic GUI actions (`open_dialog`, `select_tool`, `copy`, `paste`, `undo`, `redo`, etc.)
//! - `ResizeWindow` & `WindowControl`: multi-frame Wayland/X11/Windows-safe window controller

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use comp_egui_viewport::{
    RawScreenshotFrame, WindowCommandController, WindowCommandOutcome, WindowCommandSpec,
    WindowControlKind, WindowGeometrySnapshot, WindowResizeSpec, WindowResizeUnit,
    request_viewport_screenshot,
};
use egui::Context;
use fw_observe::{
    GuiActionRequest, GuiDebugCommand, GuiDebugReceiver, RectBounds, ResizeUnit,
    ScreenshotArtifact, ScreenshotRequest, SemanticNode, UiTreeReport, WindowControlAction,
    WindowControlRequest, WindowGeometryReport, WindowResizeRequest,
};
use fw_protocol::ProtocolError;
use tokio::sync::oneshot;

const MIN_INNER_SIZE_PT: [f32; 2] = [760.0, 520.0];

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct PendingWindowCmd {
    request_id: String,
    reply: oneshot::Sender<Result<WindowGeometryReport, ProtocolError>>,
}

/// Snapshot of high-level GUI state passed into `GuiDebugBridge::poll` to build `UiTreeReport`.
pub struct UiTreeContext<'a> {
    pub rendered_revision: u64,
    pub active_tool: &'a str,
    pub active_doc_title: Option<&'a str>,
    pub active_doc_size: Option<(u32, u32)>,
    pub doc_count: usize,
    pub active_layer_name: Option<&'a str>,
    pub has_selection: bool,
    pub channel_view: String,
    pub canvas_only_mode: bool,
    pub open_dialog: Option<&'a str>,
    pub viewport_rect: egui::Rect,
}

/// Bridge owned by `PainterGuiApp` that drains `GuiDebugReceiver` every UI frame.
pub struct GuiDebugBridge {
    rx: Option<GuiDebugReceiver>,
    screenshot_dir: PathBuf,
    frame_id: u64,
    window_ctl: WindowCommandController,
    pending_win: Option<PendingWindowCmd>,
}

impl GuiDebugBridge {
    pub fn new(rx: Option<GuiDebugReceiver>, screenshot_dir: PathBuf) -> Self {
        Self {
            rx,
            screenshot_dir,
            frame_id: 0,
            window_ctl: WindowCommandController::new(),
            pending_win: None,
        }
    }

    #[allow(dead_code)]
    pub fn frame_id(&self) -> u64 {
        self.frame_id
    }

    /// Poll incoming debug commands, advance window control & screenshot capture,
    /// and return any `GuiActionRequest`s for `PainterGuiApp` to execute.
    pub fn poll(
        &mut self,
        ctx: &Context,
        tree_ctx: &UiTreeContext<'_>,
        mut perform_action: impl FnMut(&GuiActionRequest) -> Result<bool, ProtocolError>,
    ) {
        self.frame_id = self.frame_id.saturating_add(1);

        // 1. Step multi-frame window control / resize state machine
        if let Some(outcome) = self.window_ctl.step(ctx)
            && let Some(pending) = self.pending_win.take()
        {
            let res = match outcome {
                WindowCommandOutcome::Completed(snap) => {
                    Ok(geometry_report(&pending.request_id, &snap))
                }
                WindowCommandOutcome::Failed { code, message } => {
                    Err(ProtocolError::new(code, message))
                }
            };
            let _ = pending.reply.send(res);
        }

        // 2. Drain newly queued GuiDebugCommands
        let mut drained = Vec::new();
        if let Some(rx) = self.rx.as_mut() {
            while let Ok(cmd) = rx.try_recv() {
                drained.push(cmd);
            }
        }

        for cmd in drained {
            match cmd {
                GuiDebugCommand::CaptureScreenshot { request, reply } => {
                    let dir = self.screenshot_dir.clone();
                    let frame_id = self.frame_id;
                    let rendered_revision = tree_ctx.rendered_revision;
                    let started_at = Instant::now();
                    request_viewport_screenshot(ctx, move |raw: RawScreenshotFrame| {
                        let res = save_screenshot_artifact(
                            &dir,
                            &request,
                            &raw,
                            frame_id,
                            rendered_revision,
                            started_at.elapsed().as_secs_f64() * 1000.0,
                        );
                        let _ = reply.send(res);
                    });
                }
                GuiDebugCommand::CaptureUiTree { reply } => {
                    let report = build_ui_tree(ctx, self.frame_id, tree_ctx);
                    let _ = reply.send(Ok(report));
                }
                GuiDebugCommand::PerformAction { request, reply } => {
                    let res = perform_action(&request);
                    let _ = reply.send(res);
                    ctx.request_repaint();
                }
                GuiDebugCommand::ResizeWindow { request, reply } => {
                    self.enqueue_resize(ctx, request, reply);
                }
                GuiDebugCommand::WindowControl { request, reply } => {
                    self.enqueue_window_control(ctx, request, reply);
                }
            }
        }
    }

    fn enqueue_resize(
        &mut self,
        ctx: &Context,
        req: WindowResizeRequest,
        reply: oneshot::Sender<Result<WindowGeometryReport, ProtocolError>>,
    ) {
        let unit = match req.unit {
            ResizeUnit::Px => WindowResizeUnit::PhysicalPx,
            ResizeUnit::Pt => WindowResizeUnit::LogicalPt,
        };
        let spec = WindowCommandSpec::Resize(WindowResizeSpec {
            width: req.width,
            height: req.height,
            unit,
            unmaximize: req.unmaximize,
            allow_below_min: req.allow_below_min,
            min_inner_size_pt: MIN_INNER_SIZE_PT,
            timeout: Duration::from_millis(req.timeout_ms.clamp(100, 30_000)),
        });
        if let Some(outcome) = self.window_ctl.enqueue(spec) {
            let res = match outcome {
                WindowCommandOutcome::Completed(snap) => {
                    Ok(geometry_report(&req.request_id, &snap))
                }
                WindowCommandOutcome::Failed { code, message } => {
                    Err(ProtocolError::new(code, message))
                }
            };
            let _ = reply.send(res);
        } else {
            self.pending_win = Some(PendingWindowCmd {
                request_id: req.request_id,
                reply,
            });
            ctx.request_repaint();
        }
    }

    fn enqueue_window_control(
        &mut self,
        ctx: &Context,
        req: WindowControlRequest,
        reply: oneshot::Sender<Result<WindowGeometryReport, ProtocolError>>,
    ) {
        let kind = match req.action {
            WindowControlAction::WakeUp => WindowControlKind::WakeUp,
            WindowControlAction::Restore => WindowControlKind::Restore,
            WindowControlAction::Unmaximize => WindowControlKind::Unmaximize,
            WindowControlAction::Maximize => WindowControlKind::Maximize,
            WindowControlAction::Minimize => WindowControlKind::Minimize,
        };
        let spec = WindowCommandSpec::Control {
            kind,
            timeout: Duration::from_millis(req.timeout_ms.clamp(100, 30_000)),
        };
        if let Some(outcome) = self.window_ctl.enqueue(spec) {
            let res = match outcome {
                WindowCommandOutcome::Completed(snap) => {
                    Ok(geometry_report(&req.request_id, &snap))
                }
                WindowCommandOutcome::Failed { code, message } => {
                    Err(ProtocolError::new(code, message))
                }
            };
            let _ = reply.send(res);
        } else {
            self.pending_win = Some(PendingWindowCmd {
                request_id: req.request_id,
                reply,
            });
            ctx.request_repaint();
        }
    }
}

fn geometry_report(request_id: &str, snap: &WindowGeometrySnapshot) -> WindowGeometryReport {
    WindowGeometryReport {
        request_id: request_id.to_owned(),
        window_id: "main".to_owned(),
        width_px: snap.width_px,
        height_px: snap.height_px,
        width_pt: snap.width_pt,
        height_pt: snap.height_pt,
        pixels_per_point: snap.pixels_per_point,
        visible: snap.visible,
        minimized: snap.minimized,
        maximized: snap.maximized,
        fullscreen: snap.fullscreen,
        focused: snap.focused,
        elapsed_ms: snap.elapsed_ms,
    }
}

fn save_screenshot_artifact(
    screenshot_dir: &Path,
    req: &ScreenshotRequest,
    raw: &RawScreenshotFrame,
    frame_id: u64,
    rendered_revision: u64,
    capture_latency_ms: f64,
) -> Result<ScreenshotArtifact, ProtocolError> {
    std::fs::create_dir_all(screenshot_dir)
        .map_err(|e| ProtocolError::new("internal_error", format!("create screenshot dir: {e}")))?;
    let safe_id: String = req
        .request_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let filename = format!("shot-{safe_id}-{}.png", now_ms());
    let path = screenshot_dir.join(filename);
    let buf: image::RgbaImage =
        image::ImageBuffer::from_raw(raw.width, raw.height, raw.rgba8.clone()).ok_or_else(
            || ProtocolError::new("internal_error", "invalid screenshot buffer dimensions"),
        )?;
    buf.save_with_format(&path, image::ImageFormat::Png)
        .map_err(|e| ProtocolError::new("internal_error", format!("write screenshot png: {e}")))?;
    let byte_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Ok(ScreenshotArtifact {
        request_id: req.request_id.clone(),
        window_id: "main".to_owned(),
        captured_at_ms: now_ms(),
        width: raw.width,
        height: raw.height,
        encoding: "png".to_owned(),
        artifact_path: path.to_string_lossy().into_owned(),
        byte_len,
        frame_id,
        rendered_revision: Some(rendered_revision),
        rendered_generation: Some(0),
        capture_latency_ms,
        scope_note: "egui framebuffer capture".to_owned(),
    })
}

fn build_ui_tree(ctx: &Context, frame_id: u64, t: &UiTreeContext<'_>) -> UiTreeReport {
    let rect = ctx.content_rect();
    let ppp = ctx.pixels_per_point();
    let w_px = (rect.width() * ppp).round().max(1.0) as u32;
    let h_px = (rect.height() * ppp).round().max(1.0) as u32;

    let mut nodes = vec![
        SemanticNode {
            id: "window.main".to_owned(),
            role: "window".to_owned(),
            label: "Photon Painter".to_owned(),
            bounds: Some(RectBounds {
                x: rect.min.x,
                y: rect.min.y,
                width: rect.width(),
                height: rect.height(),
            }),
            enabled: true,
            selected: true,
            visible: true,
            value: Some(format!("docs={}", t.doc_count)),
        },
        SemanticNode {
            id: "tool.active".to_owned(),
            role: "tool".to_owned(),
            label: t.active_tool.to_owned(),
            bounds: None,
            enabled: true,
            selected: true,
            visible: !t.canvas_only_mode,
            value: Some(t.active_tool.to_owned()),
        },
        SemanticNode {
            id: "canvas.viewport".to_owned(),
            role: "canvas".to_owned(),
            label: t.active_doc_title.unwrap_or("Home").to_owned(),
            bounds: Some(RectBounds {
                x: t.viewport_rect.min.x,
                y: t.viewport_rect.min.y,
                width: t.viewport_rect.width(),
                height: t.viewport_rect.height(),
            }),
            enabled: true,
            selected: t.active_doc_title.is_some(),
            visible: true,
            value: t
                .active_doc_size
                .map(|(w, h)| format!("{w}x{h} sel={} ch={}", t.has_selection, t.channel_view)),
        },
    ];

    if let Some(layer_name) = t.active_layer_name {
        nodes.push(SemanticNode {
            id: "layer.active".to_owned(),
            role: "layer".to_owned(),
            label: layer_name.to_owned(),
            bounds: None,
            enabled: true,
            selected: true,
            visible: !t.canvas_only_mode,
            value: None,
        });
    }

    if let Some(dlg) = t.open_dialog {
        nodes.push(SemanticNode {
            id: format!("dialog.{dlg}"),
            role: "dialog".to_owned(),
            label: dlg.to_owned(),
            bounds: None,
            enabled: true,
            selected: true,
            visible: true,
            value: None,
        });
    }

    UiTreeReport {
        window_id: "main".to_owned(),
        captured_at_ms: now_ms(),
        frame_id,
        rendered_revision: t.rendered_revision,
        rendered_generation: 0,
        window_size: [w_px, h_px],
        pixels_per_point: ppp,
        scope_note: "Photon Painter semantic studio tree".to_owned(),
        nodes,
    }
}
