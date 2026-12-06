//! Reusable plugin canvas studio: image + mask brush canvas on the left, manifest-driven
//! settings sidebar on the right.
//!
//! The host only transports the image and the user-painted Gray8 mask to the plugin; it has no
//! knowledge of what the plugin does with them. Live preview is requested at most every
//! [`PREVIEW_MIN_INTERVAL`] seconds after the last edit.
use crate::{
    button::{ButtonVariant, sharp_button, sharp_icon_button},
    canvas_view::CanvasViewState,
    chrome::{sharp_scrubber, sharp_section_frame},
    dialog::{SharpDialogSpec, SharpDialogState, sharp_checkbox, sharp_modal_dialog_with_controls},
    icons::PainterIcon,
    plugin_ui::{PluginDialogView, fields},
    theme::sharp_palette,
};
use std::cell::Cell;

use egui::{
    Color32, ColorImage, Context, CornerRadius, Pos2, Rect, Sense, Stroke as StrokeStyle,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use painter_plugin_api::JobProgress;

/// Minimum delay between an edit and the debounced live preview request.
pub const PREVIEW_MIN_INTERVAL: f64 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskTool {
    Brush,
    Eraser,
    Rect,
}

#[derive(Clone, Debug)]
struct MaskSnapshot {
    pixels: Vec<u8>,
    edited: bool,
}

pub struct PluginCanvasState {
    pub window: SharpDialogState,
    pub content: CanvasContent,
}

/// Everything except the dialog geometry: the mask canvas, its transform and the settings.
pub struct CanvasContent {
    pub values: painter_plugin_api::Settings,
    pub view: CanvasViewState,
    pub mask: Vec<u8>,
    pub tool: MaskTool,
    pub brush_radius: f32,
    pub brush_soft: bool,
    pub show_result: bool,
    texture: Option<TextureHandle>,
    texture_key: Option<(u32, u32, u64, usize)>,
    image_width: u32,
    image_height: u32,
    mask_texture: Option<TextureHandle>,
    mask_key: Option<u64>,
    result_texture: Option<TextureHandle>,
    result_key: Option<(u32, u32, u64, usize)>,
    view_rect: Rect,
    /// Last rendered dialog rect; the host uses it to hide the frozen workspace canvas.
    window_rect: Rect,
    mask_edited: bool,
    dirty_at: Option<f64>,
    last_request: Option<f64>,
    rect_drag: Option<Pos2>,
    stroke_last: Option<Pos2>,
    undo: Vec<MaskSnapshot>,
    redo: Vec<MaskSnapshot>,
}

impl PluginCanvasState {
    pub fn new(values: painter_plugin_api::Settings, width: u32, height: u32) -> Self {
        Self {
            window: SharpDialogState::new(Vec2::new(980.0, 640.0), Vec2::new(620.0, 400.0))
                .with_viewport_height(),
            content: CanvasContent::new(values, width, height),
        }
    }

    pub fn ensure_size(&mut self, width: u32, height: u32) {
        self.content.ensure_size(width, height);
    }

    /// Mask bytes to hand to the plugin, or `None` when the user did not paint anything.
    pub fn mask_for_plugin(&self) -> Option<&[u8]> {
        self.content.mask_for_plugin()
    }

    pub fn has_mask(&self) -> bool {
        self.content.has_mask()
    }

    pub fn invalidate_result(&mut self) {
        self.content.invalidate_result();
    }

    /// Screen rect covered by the studio window on the last frame (for occlusion).
    pub fn window_rect(&self) -> Rect {
        self.content.window_rect
    }
}

impl CanvasContent {
    fn new(values: painter_plugin_api::Settings, width: u32, height: u32) -> Self {
        Self {
            values,
            view: CanvasViewState::default(),
            mask: vec![0; width as usize * height as usize],
            tool: MaskTool::Brush,
            brush_radius: 24.0,
            brush_soft: true,
            show_result: true,
            texture: None,
            texture_key: None,
            image_width: width,
            image_height: height,
            mask_texture: None,
            mask_key: None,
            result_texture: None,
            result_key: None,
            view_rect: Rect::NOTHING,
            window_rect: Rect::NOTHING,
            mask_edited: false,
            dirty_at: None,
            last_request: None,
            rect_drag: None,
            stroke_last: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Ensure the mask buffer matches the current document dimensions (clears on resize).
    pub fn ensure_size(&mut self, width: u32, height: u32) {
        self.image_width = width;
        self.image_height = height;
        let count = width as usize * height as usize;
        if self.mask.len() != count {
            self.mask = vec![0; count];
            self.mask_key = None;
            self.mask_edited = false;
            self.undo.clear();
            self.redo.clear();
            self.dirty_at = None;
        }
    }

    /// Mask bytes to hand to the plugin, or `None` when the user did not paint anything.
    pub fn mask_for_plugin(&self) -> Option<&[u8]> {
        self.mask_edited.then_some(self.mask.as_slice())
    }

    pub fn has_mask(&self) -> bool {
        self.mask_edited
    }

    pub fn invalidate_result(&mut self) {
        self.dirty_at = Some(f64::NEG_INFINITY);
    }

    fn push_undo(&mut self) {
        if self.undo.len() >= 32 {
            self.undo.remove(0);
        }
        self.undo.push(MaskSnapshot {
            pixels: self.mask.clone(),
            edited: self.mask_edited,
        });
        self.redo.clear();
    }

    fn mark_edited(&mut self, now: f64) {
        self.mask_edited = true;
        self.mask_key = None;
        self.dirty_at = Some(now);
    }
}

/// Raw input gathered from the canvas widget before mutating the mask.
#[derive(Default)]
struct CanvasInput {
    strokes: Vec<MaskStroke>,
    rect: Option<Rect>,
    undo: bool,
    redo: bool,
    clear: bool,
}

pub struct PluginCanvasOutcome {
    pub accept: bool,
    pub cancel: bool,
    pub preview: bool,
    pub changed: bool,
}

/// Render the studio dialog and return what the shell should do next.
pub fn show_plugin_canvas_dialog(
    ctx: &Context,
    state: &mut PluginCanvasState,
    view: PluginDialogView<'_>,
    image: &[u8],
    result: Option<&[u8]>,
    l: &crate::plugin_ui::PluginLabels,
) -> PluginCanvasOutcome {
    show_studio(ctx, state, view, image, result, l)
}

fn show_studio(
    ctx: &Context,
    state: &mut PluginCanvasState,
    view: PluginDialogView<'_>,
    image: &[u8],
    result: Option<&[u8]>,
    l: &crate::plugin_ui::PluginLabels,
) -> PluginCanvasOutcome {
    let now = ctx.input(|i| i.time);
    let shortcut = |key: egui::Key, shift: bool| {
        ctx.input(|i| i.key_pressed(key) && i.modifiers.command && i.modifiers.shift == shift)
    };
    let undo_key = shortcut(egui::Key::Z, false);
    let redo_key = shortcut(egui::Key::Z, true) || shortcut(egui::Key::Y, false);
    let mut outcome = PluginCanvasOutcome {
        accept: false,
        cancel: false,
        preview: false,
        changed: false,
    };
    let spec = SharpDialogSpec {
        id: "plugin_canvas_studio",
        title: view.title,
        ok_label: l.apply,
        cancel_label: l.cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };
    let mut requested = false;
    let canvas_input = Cell::new(CanvasInput {
        strokes: Vec::new(),
        rect: None,
        undo: false,
        redo: false,
        clear: false,
    });
    let clear = Cell::new(false);
    let window = &mut state.window;
    let state = &mut state.content;
    let accepted = {
        let result = sharp_modal_dialog_with_controls(
            ctx,
            window,
            &spec,
            view.busy,
            |ui| {
                let full = Vec2::new(ui.available_width(), ui.available_height());
                let sidebar_w = (full.x * 0.4).min(264.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let left_w = (full.x - sidebar_w - 10.0).max(0.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_w, full.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(left_w);
                            let mut input = canvas(ui, state, image, result, view.busy);
                            let previous = canvas_input.take();
                            input.undo |= previous.undo;
                            input.redo |= previous.redo;
                            canvas_input.set(input);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        Vec2::new(sidebar_w, full.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(sidebar_w);
                            sidebar(ui, state, &view, l, &mut requested);
                        },
                    );
                });
            },
            |ui| {
                if sharp_button(
                    ui,
                    l.mask_clear,
                    Some(PainterIcon::Trash),
                    ButtonVariant::Secondary,
                    Vec2::new(96.0, 26.0),
                )
                .on_hover_text(l.mask_clear)
                .clicked()
                {
                    clear.set(true);
                }
            },
        );
        state.window_rect = ctx
            .memory(|memory| memory.area_rect(egui::Id::unique((spec.id, "window"))))
            .unwrap_or(Rect::NOTHING);
        if result.cancel {
            outcome.cancel = true;
            return outcome;
        }
        result.ok
    };
    let clear_requested = clear.get();
    let mut canvas_input = canvas_input.into_inner();
    canvas_input.undo |= undo_key;
    canvas_input.redo |= redo_key;
    if !canvas_input.strokes.is_empty() || canvas_input.rect.is_some() {
        state.push_undo();
    } else if canvas_input.undo {
        if let Some(snapshot) = state.undo.pop() {
            state.redo.push(MaskSnapshot {
                pixels: std::mem::take(&mut state.mask),
                edited: state.mask_edited,
            });
            state.mask = snapshot.pixels;
            state.mask_edited = snapshot.edited;
            state.mask_key = None;
            state.dirty_at = Some(now);
            outcome.changed = true;
        }
    } else if canvas_input.redo {
        if let Some(snapshot) = state.redo.pop() {
            state.undo.push(MaskSnapshot {
                pixels: std::mem::take(&mut state.mask),
                edited: state.mask_edited,
            });
            state.mask = snapshot.pixels;
            state.mask_edited = snapshot.edited;
            state.mask_key = None;
            state.dirty_at = Some(now);
            outcome.changed = true;
        }
    } else if clear_requested && state.mask_edited {
        state.push_undo();
        state.mask.fill(0);
        state.mask_edited = false;
        state.mask_key = None;
        state.dirty_at = Some(now);
        outcome.changed = true;
    }
    let (w, h) = (state.image_width, state.image_height);
    for stroke in &canvas_input.strokes {
        rasterize_stroke(
            &mut state.mask,
            w,
            h,
            stroke,
            state.tool,
            state.brush_radius,
            state.brush_soft,
        );
        state.mark_edited(now);
        outcome.changed = true;
    }
    if let Some(rect) = canvas_input.rect {
        rasterize_rect(&mut state.mask, w, h, rect);
        state.mark_edited(now);
        outcome.changed = true;
    }
    // Debounced live preview: at most one request per PREVIEW_MIN_INTERVAL, never mid-job.
    if !view.busy
        && let Some(dirty_at) = state.dirty_at
    {
        let since_edit = now - dirty_at;
        let since_request = state.last_request.map_or(f64::INFINITY, |last| now - last);
        if since_edit >= PREVIEW_MIN_INTERVAL && since_request >= PREVIEW_MIN_INTERVAL {
            requested = true;
            state.dirty_at = None;
            state.last_request = Some(now);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (PREVIEW_MIN_INTERVAL - since_edit).max(0.01),
            ));
        }
    }
    outcome.preview = requested;
    outcome.accept = accepted;
    if accepted {
        state.last_request = Some(now);
    }
    outcome
}

fn sidebar(
    ui: &mut Ui,
    state: &mut CanvasContent,
    view: &PluginDialogView<'_>,
    l: &crate::plugin_ui::PluginLabels,
    requested: &mut bool,
) {
    let palette = sharp_palette(ui.ctx());
    if let Some(status) = view.status {
        ui.colored_label(
            if view.busy {
                palette.text_muted
            } else {
                palette.danger
            },
            status,
        );
    }
    sharp_section_frame(ui, |ui| {
        if let Some(progress) = view.progress {
            show_progress(ui, progress, l);
        } else {
            let label = if view.busy { l.running } else { l.ready };
            ui.colored_label(palette.text_muted, label);
        }
    });
    if !view.fields.is_empty() {
        sharp_section_frame(ui, |ui| {
            if fields(ui, &mut state.values, view) {
                state.invalidate_result();
            }
        });
    }
    sharp_section_frame(ui, |ui| {
        let mut show = state.show_result;
        if sharp_checkbox(ui, &mut show, l.toggle_preview)
            .on_hover_text(l.toggle_preview)
            .changed()
        {
            state.show_result = show;
        }
        let mut soft = state.brush_soft;
        if sharp_checkbox(ui, &mut soft, l.mask_soft)
            .on_hover_text(l.mask_soft)
            .changed()
        {
            state.brush_soft = soft;
        }
        let mut radius = state.brush_radius;
        if sharp_scrubber(
            ui,
            l.mask_brush_size,
            &mut radius,
            1.0..=256.0,
            "px",
            ui.available_width(),
        ) {
            state.brush_radius = radius;
        }
        let enabled = !view.busy;
        let pressed = ui
            .add_enabled_ui(enabled, |ui| {
                sharp_button(
                    ui,
                    l.preview,
                    None,
                    ButtonVariant::Secondary,
                    Vec2::new(ui.available_width(), 26.0),
                )
                .on_hover_text(l.preview)
                .clicked()
            })
            .inner;
        if pressed {
            *requested = true;
        }
    });
}

fn show_progress(ui: &mut Ui, progress: JobProgress, l: &crate::plugin_ui::PluginLabels) {
    let palette = sharp_palette(ui.ctx());
    let label = match progress {
        JobProgress::Downloading { .. } => l.downloading,
        JobProgress::Loading => l.loading,
        JobProgress::Processing => l.running,
    };
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().color(palette.accent));
        ui.label(label);
    });
}

fn canvas(
    ui: &mut Ui,
    state: &mut CanvasContent,
    image: &[u8],
    result: Option<&[u8]>,
    busy: bool,
) -> CanvasInput {
    let palette = sharp_palette(ui.ctx());
    let (width, height) = (state.image_width, state.image_height);
    let mut input = CanvasInput {
        strokes: Vec::new(),
        rect: None,
        undo: false,
        redo: false,
        clear: false,
    };
    ui.horizontal(|ui| {
        let size = Vec2::splat(24.0);
        if sharp_icon_button(
            ui,
            PainterIcon::Brush,
            size,
            state.tool == MaskTool::Brush,
            "B",
        )
        .clicked()
        {
            state.tool = MaskTool::Brush;
        }
        if sharp_icon_button(
            ui,
            PainterIcon::Eraser,
            size,
            state.tool == MaskTool::Eraser,
            "E",
        )
        .clicked()
        {
            state.tool = MaskTool::Eraser;
        }
        if sharp_icon_button(
            ui,
            PainterIcon::MarqueeRect,
            size,
            state.tool == MaskTool::Rect,
            "R",
        )
        .clicked()
        {
            state.tool = MaskTool::Rect;
        }
        crate::chrome::toolbar_divider(ui);
        if sharp_icon_button(ui, PainterIcon::Undo, size, false, "Ctrl+Z").clicked() {
            input.undo = true;
        }
        if sharp_icon_button(ui, PainterIcon::Redo, size, false, "Ctrl+Shift+Z").clicked() {
            input.redo = true;
        }
        if sharp_icon_button(ui, PainterIcon::Trash, size, false, "Clear mask").clicked() {
            input.clear = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if sharp_icon_button(ui, PainterIcon::FitView, size, false, "Fit").clicked() {
                let view_rect = state.view_rect;
                if view_rect.is_positive() {
                    state.view.fit_to_view(
                        view_rect,
                        Vec2::new(width as f32, height as f32),
                        ui.ctx().pixels_per_point(),
                    );
                }
            }
            if sharp_icon_button(ui, PainterIcon::ZoomIn, size, false, "Zoom in").clicked() {
                zoom_step(ui, state, width, height, true);
            }
            if sharp_icon_button(ui, PainterIcon::ZoomOut, size, false, "Zoom out").clicked() {
                zoom_step(ui, state, width, height, false);
            }
            ui.colored_label(
                palette.text_muted,
                crate::canvas_view::format_zoom_pct(
                    state.view.view_zoom_pct(ui.ctx().pixels_per_point()),
                ),
            );
        });
    });

    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    if !ui.is_rect_visible(rect) {
        return input;
    }
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, palette.bg_canvas);
    let doc_size = Vec2::new(width as f32, height as f32);
    let ppp = ui.ctx().pixels_per_point();
    if !state.view.initialized {
        state
            .view
            .fit_to_view_without_enlarging(rect, doc_size, ppp);
    } else if state.view_rect.is_positive() {
        // The camera stores its pan in screen coordinates. Move it with the
        // viewport while preserving the user's zoom and pan within the dialog.
        state.view.pan += rect.center() - state.view_rect.center();
    }
    state.view_rect = rect;
    let pointer = response
        .hover_pos()
        .or_else(|| ui.ctx().pointer_latest_pos());
    let zoom_factor = if response.hovered() {
        ui.ctx().input(|i| i.smooth_scroll_delta.y)
    } else {
        0.0
    };
    if zoom_factor.abs() > 0.01
        && let Some(at) = pointer
    {
        state.view.zoom_at_widget_point(
            at,
            (zoom_factor as f64 * 0.0025).exp(),
            ppp,
            rect,
            doc_size,
        );
    }
    let pan_drag = response.dragged_by(egui::PointerButton::Middle)
        || (response.dragged() && ui.ctx().input(|i| i.key_down(egui::Key::Space)));
    if pan_drag {
        state.view.pan += response.drag_delta();
    }
    let tf = state.view.transform(doc_size);
    let corners = tf.map_document_rect(Rect::from_min_size(Pos2::ZERO, doc_size));
    let painter = ui.painter_at(rect);
    let screen = Rect::from_points(&corners);
    if let Some(texture) = image_texture(ui.ctx(), state, image, width, height) {
        painter.add(egui::Shape::image(
            texture.id(),
            screen,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        ));
    }
    if state.show_result
        && let Some(result) = result
        && let Some(texture) = result_texture(ui.ctx(), state, result, width, height)
    {
        painter.add(egui::Shape::image(
            texture.id(),
            screen,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        ));
    }
    if let Some(texture) = mask_texture(ui.ctx(), state, width, height) {
        painter.add(egui::Shape::image(
            texture.id(),
            screen,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        ));
    }
    painter.rect_stroke(
        screen,
        CornerRadius::ZERO,
        StrokeStyle::new(1.0, palette.border_strong),
        StrokeKind::Outside,
    );

    // Mask painting. Strokes are recorded in document coordinates and rasterized after the frame.
    let space_down = ui.ctx().input(|i| i.key_down(egui::Key::Space));
    if !busy
        && !space_down
        && !pan_drag
        && let Some(pos) = response.interact_pointer_pos()
        && response.hovered()
    {
        let doc_pt = tf.map_to_document(pos);
        match state.tool {
            MaskTool::Rect => {
                if response.drag_started() || response.clicked() {
                    state.rect_drag = Some(doc_pt);
                }
                if let Some(start) = state.rect_drag {
                    let current = if response.dragged() || response.clicked() {
                        Some(doc_pt)
                    } else {
                        None
                    };
                    if let Some(end) = current {
                        let rect = Rect::from_two_pos(start, end);
                        let preview = Rect::from_points(&tf.map_document_rect(rect));
                        painter.rect_filled(
                            preview,
                            CornerRadius::ZERO,
                            palette.accent.gamma_multiply(0.25),
                        );
                        painter.rect_stroke(
                            preview,
                            CornerRadius::ZERO,
                            StrokeStyle::new(1.0, palette.accent),
                            StrokeKind::Inside,
                        );
                        if response.drag_stopped() || response.clicked() {
                            input.rect = Some(rect);
                            state.rect_drag = None;
                        }
                    }
                }
            }
            MaskTool::Brush | MaskTool::Eraser => {
                if response.dragged() || response.clicked() {
                    let last = state.stroke_last.unwrap_or(doc_pt);
                    input.strokes.push(MaskStroke {
                        from: last,
                        to: doc_pt,
                    });
                    state.stroke_last = Some(doc_pt);
                    let radius = state.brush_radius * tf.zoom() as f32;
                    let color = if state.tool == MaskTool::Eraser {
                        palette.bg_elevated
                    } else {
                        palette.accent
                    };
                    painter.circle_stroke(pos, radius.max(1.0), StrokeStyle::new(1.0, color));
                }
                if response.drag_stopped() || !response.is_pointer_button_down_on() {
                    state.stroke_last = None;
                }
            }
        }
    } else {
        state.stroke_last = None;
    }
    if let Some(hover) = pointer.filter(|p| rect.contains(*p))
        && (state.tool != MaskTool::Rect)
    {
        let radius = state.brush_radius * tf.zoom() as f32;
        ui.painter().circle_stroke(
            hover,
            radius.max(1.0),
            StrokeStyle::new(1.0, palette.text_primary),
        );
    }
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        StrokeStyle::new(1.0, palette.border),
        StrokeKind::Inside,
    );
    input
}

fn zoom_step(ui: &Ui, state: &mut CanvasContent, width: u32, height: u32, zoom_in: bool) {
    let rect = state.view_rect;
    if !rect.is_positive() {
        return;
    }
    let doc_size = Vec2::new(width as f32, height as f32);
    let ppp = ui.ctx().pixels_per_point();
    let current = state.view.view_zoom_pct(ppp);
    let next = crate::canvas_view::next_zoom_ladder_step(current, zoom_in);
    state.view.set_view_zoom_centered(next, ppp, rect, doc_size);
}

fn image_texture<'a>(
    ctx: &Context,
    state: &'a mut CanvasContent,
    rgba: &'a [u8],
    width: u32,
    height: u32,
) -> Option<&'a TextureHandle> {
    let key = (width, height, rgba.as_ptr() as u64, rgba.len());
    if state.texture_key != Some(key) || state.texture.is_none() {
        let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba);
        state.texture =
            Some(ctx.load_texture("plugin_canvas_image", image, TextureOptions::LINEAR));
        state.texture_key = Some(key);
    }
    state.texture.as_ref()
}

fn result_texture<'a>(
    ctx: &Context,
    state: &'a mut CanvasContent,
    rgba: &'a [u8],
    width: u32,
    height: u32,
) -> Option<&'a TextureHandle> {
    let key = (width, height, rgba.as_ptr() as u64, rgba.len());
    if state.result_key != Some(key) || state.result_texture.is_none() {
        let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba);
        state.result_texture =
            Some(ctx.load_texture("plugin_canvas_result", image, TextureOptions::LINEAR));
        state.result_key = Some(key);
    }
    state.result_texture.as_ref()
}

fn mask_texture<'a>(
    ctx: &Context,
    state: &'a mut CanvasContent,
    width: u32,
    height: u32,
) -> Option<&'a TextureHandle> {
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        state.mask.hash(&mut hasher);
        hasher.finish()
    };
    if state.mask_key != Some(key) || state.mask_texture.is_none() {
        let mut pixels = Vec::with_capacity(state.mask.len() * 4);
        for &value in &state.mask {
            pixels.extend_from_slice(&[255, 48, 48, value / 2]);
        }
        let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &pixels);
        state.mask_texture =
            Some(ctx.load_texture("plugin_canvas_mask", image, TextureOptions::LINEAR));
        state.mask_key = Some(key);
    }
    state.mask_texture.as_ref()
}

/// One brush dab segment in document space.
struct MaskStroke {
    from: Pos2,
    to: Pos2,
}

fn rasterize_stroke(
    mask: &mut [u8],
    width: u32,
    height: u32,
    stroke: &MaskStroke,
    tool: MaskTool,
    radius: f32,
    soft: bool,
) {
    let value = if tool == MaskTool::Eraser { 0 } else { 255 };
    let (dx, dy) = (stroke.to.x - stroke.from.x, stroke.to.y - stroke.from.y);
    let steps = (dx.hypot(dy) / (radius * 0.25).max(1.0)).ceil().max(1.0);
    for step in 0..=steps as usize {
        let t = step as f32 / steps;
        let center = Pos2::new(stroke.from.x + dx * t, stroke.from.y + dy * t);
        stamp(
            mask,
            width,
            height,
            center,
            radius,
            value,
            soft && tool != MaskTool::Eraser,
        );
    }
}

fn rasterize_rect(mask: &mut [u8], width: u32, height: u32, rect: Rect) {
    let x0 = rect.min.x.floor().max(0.0) as usize;
    let y0 = rect.min.y.floor().max(0.0) as usize;
    let x1 = (rect.max.x.ceil().max(0.0) as usize).min(width as usize);
    let y1 = (rect.max.y.ceil().max(0.0) as usize).min(height as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let index = y * width as usize + x;
            if index < mask.len() {
                mask[index] = 255;
            }
        }
    }
}

fn stamp(
    mask: &mut [u8],
    width: u32,
    height: u32,
    center: Pos2,
    radius: f32,
    value: u8,
    soft: bool,
) {
    let radius = radius.max(0.5);
    let x0 = (center.x - radius).floor().max(0.0) as usize;
    let y0 = (center.y - radius).floor().max(0.0) as usize;
    let x1 = ((center.x + radius).ceil().max(0.0) as usize).min(width as usize);
    let y1 = ((center.y + radius).ceil().max(0.0) as usize).min(height as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - center.x;
            let dy = y as f32 + 0.5 - center.y;
            let distance = dx.hypot(dy);
            if distance > radius {
                continue;
            }
            let coverage = if soft {
                let inner = radius * 0.6;
                if distance <= inner {
                    1.0
                } else {
                    ((radius - distance) / (radius - inner).max(1e-3)).clamp(0.0, 1.0)
                }
            } else {
                1.0
            };
            let index = y * width as usize + x;
            if index >= mask.len() {
                continue;
            }
            let current = f32::from(mask[index]);
            let target = f32::from(value) * coverage;
            let next = match value {
                0 => current * (1.0 - coverage),
                _ => current.max(target),
            };
            mask[index] = next.round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_tracks_dialog_movement_at_current_zoom_and_pan() {
        let ctx = egui::Context::default();
        let mut state = CanvasContent::new(Default::default(), 4, 4);
        let image = [255; 4 * 4 * 4];
        let render = |state: &mut CanvasContent, inset| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.add_space(inset);
                    canvas(ui, state, &image, None, false);
                });
            });
            output.textures_delta.clear();
        };
        render(&mut state, 10.0);
        state.view.zoom = 2.0;
        state.view.pan += Vec2::new(20.0, -15.0);
        let previous_rect = state.view_rect;
        let previous_pan = state.view.pan;
        render(&mut state, 110.0);
        assert_ne!(state.view_rect.center(), previous_rect.center());
        assert_eq!(
            state.view.pan - state.view_rect.center(),
            previous_pan - previous_rect.center()
        );
        assert_eq!(state.view.zoom, 2.0);
    }

    #[test]
    fn brush_stroke_marks_mask() {
        let mut mask = vec![0u8; 64 * 64];
        rasterize_stroke(
            &mut mask,
            64,
            64,
            &MaskStroke {
                from: Pos2::new(10.0, 10.0),
                to: Pos2::new(40.0, 10.0),
            },
            MaskTool::Brush,
            4.0,
            false,
        );
        assert_eq!(mask[10 * 64 + 25], 255);
        assert_eq!(mask[50 * 64 + 50], 0);
    }

    #[test]
    fn rect_fill_is_clipped() {
        let mut mask = vec![0u8; 32 * 32];
        rasterize_rect(
            &mut mask,
            32,
            32,
            Rect::from_min_max(Pos2::new(-5.0, 4.0), Pos2::new(8.0, 9.0)),
        );
        assert_eq!(mask[5 * 32], 255);
        assert_eq!(mask[5 * 32 + 7], 255);
        assert_eq!(mask[5 * 32 + 9], 0);
        assert_eq!(mask[0], 0);
    }

    #[test]
    fn eraser_clears_mask() {
        let mut mask = vec![255u8; 16 * 16];
        rasterize_stroke(
            &mut mask,
            16,
            16,
            &MaskStroke {
                from: Pos2::new(8.0, 8.0),
                to: Pos2::new(8.0, 8.0),
            },
            MaskTool::Eraser,
            3.0,
            false,
        );
        assert_eq!(mask[8 * 16 + 8], 0);
        assert_eq!(mask[0], 255);
    }

    #[test]
    fn mask_is_only_sent_after_editing() {
        let mut state = PluginCanvasState::new(Default::default(), 4, 4);
        assert!(state.mask_for_plugin().is_none());
        state.content.mark_edited(0.0);
        assert_eq!(state.mask_for_plugin().map(<[u8]>::len), Some(16));
    }
}
