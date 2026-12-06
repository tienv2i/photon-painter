//! Reusable plugin canvas studio: image + mask brush canvas on the left, manifest-driven
//! settings sidebar on the right.
//!
//! The host only transports the image and the user-painted Gray8 mask to the plugin; it has no
//! knowledge of what the plugin does with them. Live preview is requested at most every
//! [`PREVIEW_MIN_INTERVAL`] seconds after the last edit.
use crate::{
    button::{ButtonVariant, sharp_button, sharp_icon_button},
    canvas_view::CanvasViewState,
    chrome::{sharp_scrubber, sharp_section_frame, sharp_titled_section},
    dialog::{SharpDialogSpec, SharpDialogState, sharp_checkbox, sharp_modal_dialog_with_controls},
    icons::PainterIcon,
    plugin_ui::{PluginDialogView, PluginLabels, render_fields_slice},
    theme::sharp_palette,
};
use std::cell::Cell;

use egui::{
    Color32, ColorImage, Context, CornerRadius, Pos2, Rect, ScrollArea, Sense,
    Stroke as StrokeStyle, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use painter_plugin_api::{DialogToolbarAction, HistogramData, JobProgress, OverlayPrimitive};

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
    pub split_view: bool,
    pub split_ratio: f32,
    pub show_clipping: bool,
    split_dragging: bool,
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
            split_view: false,
            split_ratio: 0.5,
            show_clipping: false,
            split_dragging: false,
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

    /// Upload a dirty sub-rectangle `[x0, y0, x1, y1]` directly to the GPU result texture
    /// via `TextureHandle::set_partial` without re-uploading the full preview image.
    pub fn apply_dirty_result_patch(
        &mut self,
        ctx: &Context,
        dirty: [u32; 4],
        patch_rgba: &[u8],
        full_w: u32,
        full_h: u32,
    ) {
        let x0 = dirty[0].min(full_w);
        let y0 = dirty[1].min(full_h);
        let x1 = dirty[2].min(full_w);
        let y1 = dirty[3].min(full_h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let dw = (x1 - x0) as usize;
        let dh = (y1 - y0) as usize;
        if patch_rgba.len() != dw * dh * 4 {
            return;
        }
        let patch_img = ColorImage::from_rgba_unmultiplied([dw, dh], patch_rgba);
        if let Some(tex) = self.result_texture.as_mut()
            && tex.size() == [full_w as usize, full_h as usize]
        {
            tex.set_partial(
                [x0 as usize, y0 as usize],
                patch_img,
                TextureOptions::LINEAR,
            );
        } else {
            let mut full = ColorImage::new(
                [full_w as usize, full_h as usize],
                vec![Color32::TRANSPARENT; full_w as usize * full_h as usize],
            );
            for row in 0..dh {
                let dst_start = (y0 as usize + row) * full_w as usize + x0 as usize;
                let src_start = row * dw;
                full.pixels[dst_start..dst_start + dw]
                    .copy_from_slice(&patch_img.pixels[src_start..src_start + dw]);
            }
            self.result_texture =
                Some(ctx.load_texture("plugin_canvas_result", full, TextureOptions::LINEAR));
        }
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
    settings_changed: bool,
    toolbar_action: Option<String>,
}

pub struct PluginCanvasOutcome {
    pub accept: bool,
    pub cancel: bool,
    pub preview: bool,
    pub changed: bool,
    pub reset: bool,
    pub toolbar_action: Option<String>,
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
    l: &PluginLabels,
) -> PluginCanvasOutcome {
    let now = ctx.input(|i| i.time);
    let shortcut = |key: egui::Key, shift: bool| {
        ctx.input(|i| i.key_pressed(key) && i.modifiers.command && i.modifiers.shift == shift)
    };
    let undo_key = shortcut(egui::Key::Z, false);
    let redo_key = shortcut(egui::Key::Z, true) || shortcut(egui::Key::Y, false);
    if !ctx.egui_wants_keyboard_input() {
        ctx.input(|i| {
            if !i.modifiers.command && !i.modifiers.alt {
                if i.key_pressed(egui::Key::B) {
                    state.content.tool = MaskTool::Brush;
                } else if i.key_pressed(egui::Key::E) {
                    state.content.tool = MaskTool::Eraser;
                } else if i.key_pressed(egui::Key::R) {
                    state.content.tool = MaskTool::Rect;
                } else if i.key_pressed(egui::Key::J) {
                    state.content.show_clipping = !state.content.show_clipping;
                } else if i.key_pressed(egui::Key::OpenBracket) {
                    state.content.brush_radius =
                        (state.content.brush_radius * 0.85).clamp(1.0, 200.0);
                } else if i.key_pressed(egui::Key::CloseBracket) {
                    state.content.brush_radius =
                        (state.content.brush_radius * 1.18 + 1.0).clamp(1.0, 200.0);
                }
            }
        });
    }
    let mut outcome = PluginCanvasOutcome {
        accept: false,
        cancel: false,
        preview: false,
        changed: false,
        reset: false,
        toolbar_action: None,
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
    let requested = Cell::new(false);
    let reset_clicked = Cell::new(false);
    let settings_changed = Cell::new(false);
    let show_result_cell = Cell::new(state.content.show_result);
    let canvas_input = Cell::new(CanvasInput::default());
    let window = &mut state.window;
    let state = &mut state.content;
    let accepted = {
        let dialog_res = sharp_modal_dialog_with_controls(
            ctx,
            window,
            &spec,
            view.busy,
            |ui| {
                let full = Vec2::new(ui.available_width(), ui.available_height());
                let gap = 8.0;
                let right_w = (full.x * 0.30).clamp(210.0, 264.0);
                let left_w = view
                    .left_sidebar
                    .as_ref()
                    .map_or(0.0, |ls| ls.width.clamp(140.0, 260.0));
                let total_gaps = if left_w > 0.0 { gap * 2.0 } else { gap };
                let center_w = (full.x - right_w - left_w - total_gaps).max(200.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if let Some(left) = &view.left_sidebar {
                        ui.allocate_ui_with_layout(
                            Vec2::new(left_w, full.y),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_min_width(left_w);
                                ui.set_max_width(left_w);
                                ScrollArea::vertical()
                                    .id_salt("plugin_canvas_left_sidebar")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let mut changed = false;
                                        if let Some(title) = left.title {
                                            sharp_titled_section(ui, title, None, |ui| {
                                                changed = render_fields_slice(
                                                    ui,
                                                    &mut state.values,
                                                    left.fields,
                                                    view.busy,
                                                    view.vi,
                                                );
                                            });
                                        } else {
                                            sharp_section_frame(ui, |ui| {
                                                changed = render_fields_slice(
                                                    ui,
                                                    &mut state.values,
                                                    left.fields,
                                                    view.busy,
                                                    view.vi,
                                                );
                                            });
                                        }
                                        if changed {
                                            state.invalidate_result();
                                            settings_changed.set(true);
                                        }
                                    });
                            },
                        );
                    }

                    ui.allocate_ui_with_layout(
                        Vec2::new(center_w, full.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(center_w);
                            ui.set_max_width(center_w);
                            let mut input = canvas(ui, state, image, result, &view, l);
                            let previous = canvas_input.take();
                            input.undo |= previous.undo;
                            input.redo |= previous.redo;
                            input.clear |= previous.clear;
                            input.settings_changed |= previous.settings_changed;
                            if input.toolbar_action.is_none() {
                                input.toolbar_action = previous.toolbar_action;
                            }
                            canvas_input.set(input);
                        },
                    );

                    ui.allocate_ui_with_layout(
                        Vec2::new(right_w, full.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(right_w);
                            ui.set_max_width(right_w);
                            ScrollArea::vertical()
                                .id_salt("plugin_canvas_right_sidebar")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    if sidebar(ui, state, &view, l) {
                                        settings_changed.set(true);
                                    }
                                });
                        },
                    );
                });
            },
            |ui| {
                if ui
                    .add_enabled_ui(!view.busy, |ui| {
                        sharp_button(
                            ui,
                            l.reset,
                            None,
                            ButtonVariant::Secondary,
                            Vec2::new(68.0, 26.0),
                        )
                        .on_hover_text(l.reset)
                        .clicked()
                    })
                    .inner
                {
                    reset_clicked.set(true);
                }
                ui.add_space(4.0);
                let mut show = show_result_cell.get();
                if sharp_checkbox(ui, &mut show, l.toggle_preview)
                    .on_hover_text(l.toggle_preview)
                    .changed()
                {
                    show_result_cell.set(show);
                }
                ui.add_space(4.0);
                if ui
                    .add_enabled_ui(!view.busy, |ui| {
                        sharp_button(
                            ui,
                            l.preview,
                            None,
                            ButtonVariant::Secondary,
                            Vec2::new(76.0, 26.0),
                        )
                        .on_hover_text(l.preview)
                        .clicked()
                    })
                    .inner
                {
                    requested.set(true);
                }
            },
        );
        state.window_rect = ctx
            .memory(|memory| memory.area_rect(egui::Id::unique((spec.id, "window"))))
            .unwrap_or(Rect::NOTHING);
        if dialog_res.cancel {
            outcome.cancel = true;
            return outcome;
        }
        dialog_res.ok
    };
    state.show_result = show_result_cell.get();
    let mut canvas_input = canvas_input.into_inner();
    let clear_requested = canvas_input.clear;
    canvas_input.undo |= undo_key;
    canvas_input.redo |= redo_key;
    if canvas_input.settings_changed || settings_changed.get() {
        outcome.changed = true;
    }
    if reset_clicked.get() {
        outcome.reset = true;
        outcome.changed = true;
        state.invalidate_result();
    }
    if let Some(action_id) = canvas_input.toolbar_action.take() {
        outcome.toolbar_action = Some(action_id);
        requested.set(true);
    }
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
    let mut preview_now = requested.get();
    if !view.busy
        && let Some(dirty_at) = state.dirty_at
    {
        let since_edit = now - dirty_at;
        let since_request = state.last_request.map_or(f64::INFINITY, |last| now - last);
        if since_edit >= PREVIEW_MIN_INTERVAL && since_request >= PREVIEW_MIN_INTERVAL {
            preview_now = true;
            state.dirty_at = None;
            state.last_request = Some(now);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (PREVIEW_MIN_INTERVAL - since_edit).max(0.01),
            ));
        }
    }
    outcome.preview = preview_now;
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
    l: &PluginLabels,
) -> bool {
    let palette = sharp_palette(ui.ctx());
    let mut changed = false;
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
    if let Some(hist) = view.histogram {
        sharp_section_frame(ui, |ui| {
            paint_plugin_histogram(ui, hist);
        });
        ui.add_space(4.0);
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
        ui.add_space(4.0);
        sharp_section_frame(ui, |ui| {
            if render_fields_slice(ui, &mut state.values, view.fields, view.busy, view.vi) {
                state.invalidate_result();
                changed = true;
            }
        });
    }
    changed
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

fn resolve_plugin_toolbar_icon(name: &str) -> Option<PainterIcon> {
    match name {
        "wand" | "magic_wand" => Some(PainterIcon::MagicWand),
        "brush" => Some(PainterIcon::Brush),
        "eraser" => Some(PainterIcon::Eraser),
        "rect" | "marquee" => Some(PainterIcon::MarqueeRect),
        "crop" => Some(PainterIcon::Crop),
        "layers" => Some(PainterIcon::Layers),
        "sliders" | "adjust" => Some(PainterIcon::Sliders),
        "eye" | "preview" => Some(PainterIcon::Eye),
        "eye_off" => Some(PainterIcon::EyeOff),
        "refresh" | "reset" => Some(PainterIcon::RotateClockwise),
        "split" | "compare" | "mirror" => Some(PainterIcon::FlipHorizontal),
        "trash" | "clear" => Some(PainterIcon::Trash),
        "search" => Some(PainterIcon::Search),
        "check" => Some(PainterIcon::Check),
        "mask" => Some(PainterIcon::Mask),
        "palette" => Some(PainterIcon::Palette),
        "settings" => Some(PainterIcon::Settings),
        "info" => Some(PainterIcon::Info),
        _ => None,
    }
}

fn render_plugin_toolbar_actions(
    ui: &mut Ui,
    state: &mut CanvasContent,
    actions: &[DialogToolbarAction],
    busy: bool,
    vi: bool,
    input: &mut CanvasInput,
) {
    if actions.is_empty() {
        return;
    }
    crate::chrome::toolbar_divider(ui);
    let icon_size = Vec2::new(24.0, 22.0);
    ui.add_enabled_ui(!busy, |ui| {
        for action in actions {
            let label = action.label.localized(vi);
            let active = action
                .toggle_field
                .as_deref()
                .and_then(|id| state.values.get(id))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let clicked =
                if let Some(icon) = action.icon.as_deref().and_then(resolve_plugin_toolbar_icon) {
                    sharp_icon_button(ui, icon, icon_size, active, label).clicked()
                } else {
                    let variant = if active {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    };
                    sharp_button(ui, label, None, variant, Vec2::new(0.0, 22.0))
                        .on_hover_text(label)
                        .clicked()
                };
            if clicked {
                if let Some(field_id) = &action.toggle_field {
                    state.values.insert(field_id.clone(), (!active).into());
                    state.invalidate_result();
                    input.settings_changed = true;
                } else {
                    input.toolbar_action = Some(action.id.clone());
                }
            }
        }
    });
}

fn canvas(
    ui: &mut Ui,
    state: &mut CanvasContent,
    image: &[u8],
    result: Option<&[u8]>,
    view: &PluginDialogView<'_>,
    l: &PluginLabels,
) -> CanvasInput {
    let busy = view.busy;
    let palette = sharp_palette(ui.ctx());
    let (width, height) = (state.image_width, state.image_height);
    let mut input = CanvasInput::default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let size = Vec2::new(24.0, 22.0);
        if sharp_icon_button(
            ui,
            PainterIcon::Brush,
            size,
            state.tool == MaskTool::Brush,
            l.mask_brush_tip,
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
            l.mask_eraser_tip,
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
            l.mask_rect_tip,
        )
        .clicked()
        {
            state.tool = MaskTool::Rect;
        }
        crate::chrome::toolbar_divider(ui);
        let mut radius = state.brush_radius;
        if sharp_scrubber(ui, l.mask_brush_size, &mut radius, 1.0..=200.0, "px", 92.0) {
            state.brush_radius = radius;
        }
        let soft_variant = if state.brush_soft {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        };
        if sharp_button(
            ui,
            l.mask_soft_short,
            None,
            soft_variant,
            Vec2::new(44.0, 22.0),
        )
        .on_hover_text(l.mask_soft)
        .clicked()
        {
            state.brush_soft = !state.brush_soft;
        }
        crate::chrome::toolbar_divider(ui);
        if sharp_icon_button(ui, PainterIcon::Undo, size, false, "Ctrl+Z").clicked() {
            input.undo = true;
        }
        if sharp_icon_button(ui, PainterIcon::Redo, size, false, "Ctrl+Shift+Z").clicked() {
            input.redo = true;
        }
        if sharp_icon_button(ui, PainterIcon::Trash, size, false, l.mask_clear).clicked() {
            input.clear = true;
        }
        render_plugin_toolbar_actions(ui, state, view.toolbar_actions, busy, view.vi, &mut input);

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if sharp_icon_button(ui, PainterIcon::FitView, size, false, l.fit_view).clicked() {
                let view_rect = state.view_rect;
                if view_rect.is_positive() {
                    state.view.fit_to_view(
                        view_rect,
                        Vec2::new(width as f32, height as f32),
                        ui.ctx().pixels_per_point(),
                    );
                }
            }
            if sharp_icon_button(ui, PainterIcon::ZoomIn, size, false, l.zoom_in).clicked() {
                zoom_step(ui, state, width, height, true);
            }
            if sharp_icon_button(ui, PainterIcon::ZoomOut, size, false, l.zoom_out).clicked() {
                zoom_step(ui, state, width, height, false);
            }
            ui.colored_label(
                palette.text_muted,
                crate::canvas_view::format_zoom_pct(
                    state.view.view_zoom_pct(ui.ctx().pixels_per_point()),
                ),
            );
            crate::chrome::toolbar_divider(ui);
            if sharp_icon_button(
                ui,
                PainterIcon::Eye,
                size,
                state.show_clipping,
                l.clipping_tip,
            )
            .clicked()
            {
                state.show_clipping = !state.show_clipping;
            }
            if sharp_icon_button(
                ui,
                PainterIcon::FlipHorizontal,
                size,
                state.split_view,
                l.before_after_tip,
            )
            .clicked()
            {
                state.split_view = !state.split_view;
            }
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
    let hold_original = !ui.ctx().egui_wants_keyboard_input()
        && ui.ctx().input(|i| i.key_down(egui::Key::Backslash));

    // Handle draggable Split-View divider before mask painting so dragging it does not paint.
    let split_active = !hold_original && state.show_result && state.split_view && result.is_some();
    let split_x = screen.left() + screen.width() * state.split_ratio;
    if split_active {
        if response.drag_started()
            && let Some(pos) = response.interact_pointer_pos()
            && (pos.x - split_x).abs() <= 10.0
            && screen.y_range().contains(pos.y)
        {
            state.split_dragging = true;
        }
        if state.split_dragging {
            if let Some(pos) = response.interact_pointer_pos().or(pointer)
                && screen.width() > 1.0
            {
                state.split_ratio = ((pos.x - screen.left()) / screen.width()).clamp(0.05, 0.95);
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if response.drag_stopped() || !response.is_pointer_button_down_on() {
                state.split_dragging = false;
            }
        } else if let Some(pos) = pointer
            && (pos.x - split_x).abs() <= 8.0
            && screen.y_range().contains(pos.y)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    } else {
        state.split_dragging = false;
    }

    if let Some(texture) = image_texture(ui.ctx(), state, image, width, height) {
        painter.add(egui::Shape::image(
            texture.id(),
            screen,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        ));
    }
    let split_view = state.split_view;
    let split_ratio = state.split_ratio;
    if !hold_original
        && state.show_result
        && let Some(result) = result
        && let Some(texture) = result_texture(ui.ctx(), state, result, width, height)
    {
        if split_view {
            let cur_split_x = screen.left() + screen.width() * split_ratio;
            let right_clip = rect.intersect(Rect::from_min_max(
                Pos2::new(cur_split_x, screen.top()),
                screen.right_bottom(),
            ));
            let split_painter = painter.with_clip_rect(right_clip);
            split_painter.add(egui::Shape::image(
                texture.id(),
                screen,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            ));
            painter.line_segment(
                [
                    Pos2::new(cur_split_x, screen.top()),
                    Pos2::new(cur_split_x, screen.bottom()),
                ],
                StrokeStyle::new(2.0, palette.accent),
            );
            let handle = Rect::from_center_size(
                Pos2::new(cur_split_x, screen.center().y),
                Vec2::new(10.0, 28.0),
            );
            painter.rect_filled(handle, CornerRadius::same(2), palette.accent);
        } else {
            painter.add(egui::Shape::image(
                texture.id(),
                screen,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            ));
        }
    }
    if !hold_original && let Some(texture) = mask_texture(ui.ctx(), state, width, height) {
        painter.add(egui::Shape::image(
            texture.id(),
            screen,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        ));
    }
    if !hold_original
        && state.show_clipping
        && let Some(active_rgba) = result.filter(|_| state.show_result).or(Some(image))
    {
        paint_clipping_overlay(&painter, screen, active_rgba, width, height);
    }
    if !hold_original && !view.overlays.is_empty() {
        paint_plugin_overlays(&painter, &tf, view.overlays, ui.style(), &palette);
    }
    painter.rect_stroke(
        screen,
        CornerRadius::ZERO,
        StrokeStyle::new(1.0, palette.border_strong),
        StrokeKind::Outside,
    );
    if hold_original {
        let badge_pos = Pos2::new(rect.left() + 8.0, rect.top() + 8.0);
        let galley = painter.layout_no_wrap(
            l.original_badge.to_owned(),
            egui::TextStyle::Small.resolve(ui.style()),
            palette.text_primary,
        );
        let badge_rect = Rect::from_min_size(badge_pos, galley.size() + Vec2::new(12.0, 6.0));
        painter.rect_filled(badge_rect, CornerRadius::ZERO, palette.bg_elevated);
        painter.rect_stroke(
            badge_rect,
            CornerRadius::ZERO,
            StrokeStyle::new(1.0, palette.border_strong),
            StrokeKind::Inside,
        );
        painter.galley(
            badge_pos + Vec2::new(6.0, 3.0),
            galley,
            palette.text_primary,
        );
    }

    // Mask painting. Strokes are recorded in document coordinates and rasterized after the frame.
    let space_down = ui.ctx().input(|i| i.key_down(egui::Key::Space));
    if !busy && !space_down && !pan_drag && !state.split_dragging {
        match state.tool {
            MaskTool::Rect => {
                if state.rect_drag.is_none()
                    && (response.drag_started()
                        || response.clicked()
                        || response.is_pointer_button_down_on())
                {
                    let origin = ui
                        .ctx()
                        .input(|i| i.pointer.press_origin())
                        .or_else(|| response.interact_pointer_pos());
                    if let Some(pos) = origin
                        && rect.contains(pos)
                    {
                        state.rect_drag = Some(tf.map_to_document(pos));
                    }
                }
                if let Some(start) = state.rect_drag {
                    if response.dragged() || response.drag_stopped() || response.clicked() {
                        if let Some(pos) = response.interact_pointer_pos().or(pointer) {
                            let end = tf.map_to_document(pos);
                            let mask_rect = Rect::from_two_pos(start, end);
                            let preview = Rect::from_points(&tf.map_document_rect(mask_rect));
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
                                input.rect = Some(mask_rect);
                                state.rect_drag = None;
                            }
                        } else if response.drag_stopped() {
                            state.rect_drag = None;
                        }
                    } else if !response.is_pointer_button_down_on() {
                        state.rect_drag = None;
                    }
                }
            }
            MaskTool::Brush | MaskTool::Eraser => {
                if let Some(pos) = response.interact_pointer_pos()
                    && response.hovered()
                    && (response.dragged() || response.clicked())
                {
                    let doc_pt = tf.map_to_document(pos);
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
        state.rect_drag = None;
    }
    if let Some(hover) = pointer.filter(|p| rect.contains(*p))
        && (state.tool != MaskTool::Rect)
        && !state.split_dragging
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

/// Paint a compact 256-bin R/G/B/Luma live histogram (Level 3 Camera Raw / HDR studio).
fn paint_plugin_histogram(ui: &mut Ui, hist: &HistogramData) {
    let p = sharp_palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.bg_app);

    let max_bin = hist
        .luma
        .iter()
        .chain(hist.r.iter())
        .chain(hist.g.iter())
        .chain(hist.b.iter())
        .copied()
        .max()
        .unwrap_or(1)
        .max(1) as f32;

    let draw_channel = |bins: &[u32], color: Color32| {
        if bins.is_empty() {
            return;
        }
        let n = bins.len().min(256);
        let step_x = rect.width() / n as f32;
        for (i, &count) in bins.iter().take(n).enumerate() {
            let norm = (count as f32 / max_bin).clamp(0.0, 1.0);
            let h = norm * (rect.height() - 4.0);
            if h <= 0.5 {
                continue;
            }
            let x = rect.left() + i as f32 * step_x;
            painter.line_segment(
                [
                    Pos2::new(x, rect.bottom() - 1.0),
                    Pos2::new(x, rect.bottom() - 1.0 - h),
                ],
                StrokeStyle::new(step_x.max(1.0), color),
            );
        }
    };

    draw_channel(&hist.r, Color32::from_rgba_unmultiplied(235, 75, 75, 110));
    draw_channel(&hist.g, Color32::from_rgba_unmultiplied(75, 220, 110, 110));
    draw_channel(&hist.b, Color32::from_rgba_unmultiplied(80, 145, 245, 110));
    draw_channel(
        &hist.luma,
        Color32::from_rgba_unmultiplied(220, 220, 220, 150),
    );

    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        StrokeStyle::new(1.0, p.border),
        StrokeKind::Inside,
    );
}

/// Highlight clipped highlights (`>= 253`, red) and crushed shadows (`<= 2`, blue) on preview.
fn paint_clipping_overlay(
    painter: &egui::Painter,
    screen: Rect,
    rgba: &[u8],
    width: u32,
    height: u32,
) {
    if width == 0 || height == 0 || rgba.len() < width as usize * height as usize * 4 {
        return;
    }
    let step_x = (width / 96).max(1);
    let step_y = (height / 96).max(1);
    let cell_w = (screen.width() / (width as f32 / step_x as f32)).max(1.5);
    let cell_h = (screen.height() / (height as f32 / step_y as f32)).max(1.5);
    let hi_col = Color32::from_rgba_unmultiplied(255, 48, 48, 170);
    let lo_col = Color32::from_rgba_unmultiplied(48, 120, 255, 170);
    for y in (0..height).step_by(step_y as usize) {
        for x in (0..width).step_by(step_x as usize) {
            let off = (y as usize * width as usize + x as usize) * 4;
            let (r, g, b, a) = (rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]);
            if a < 16 {
                continue;
            }
            let col = if r >= 253 && g >= 253 && b >= 253 {
                Some(hi_col)
            } else if r <= 2 && g <= 2 && b <= 2 {
                Some(lo_col)
            } else {
                None
            };
            if let Some(c) = col {
                let sx = screen.left() + (x as f32 / width as f32) * screen.width();
                let sy = screen.top() + (y as f32 / height as f32) * screen.height();
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(sx, sy), Vec2::new(cell_w, cell_h)),
                    CornerRadius::ZERO,
                    c,
                );
            }
        }
    }
}

/// Render Level 2 declarative [`OverlayPrimitive`]s projected through [`CanvasViewTransform`].
pub fn paint_plugin_overlays(
    painter: &egui::Painter,
    tf: &crate::canvas_view::CanvasViewTransform,
    overlays: &[OverlayPrimitive],
    style: &egui::Style,
    palette: &comp_egui_kit::PaletteTokens,
) {
    let zoom = tf.zoom() as f32;
    for prim in overlays {
        match prim {
            OverlayPrimitive::Circle {
                x,
                y,
                radius,
                color,
                filled,
                stroke_width,
            } => {
                let center = tf.map_to_widget(Pos2::new(*x, *y));
                let r = (*radius * zoom).max(2.0);
                let col = Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]);
                if *filled {
                    painter.circle_filled(center, r, col);
                } else {
                    let sw = if *stroke_width > 0.0 {
                        *stroke_width
                    } else {
                        1.5
                    };
                    painter.circle_stroke(center, r, StrokeStyle::new(sw, col));
                }
            }
            OverlayPrimitive::Polyline {
                points,
                color,
                closed,
                stroke_width,
            } => {
                if points.len() < 2 {
                    continue;
                }
                let col = Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]);
                let sw = if *stroke_width > 0.0 {
                    *stroke_width
                } else {
                    1.5
                };
                let mapped: Vec<Pos2> = points
                    .iter()
                    .map(|p| tf.map_to_widget(Pos2::new(p[0], p[1])))
                    .collect();
                for pair in mapped.windows(2) {
                    painter.line_segment([pair[0], pair[1]], StrokeStyle::new(sw, col));
                }
                if *closed && mapped.len() >= 3 {
                    painter.line_segment(
                        [*mapped.last().unwrap(), mapped[0]],
                        StrokeStyle::new(sw, col),
                    );
                }
            }
            OverlayPrimitive::Handle {
                x,
                y,
                active,
                color,
                ..
            } => {
                let center = tf.map_to_widget(Pos2::new(*x, *y));
                let fill = if *active {
                    palette.accent
                } else if color[3] > 0 {
                    Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3])
                } else {
                    palette.bg_elevated
                };
                painter.circle_filled(center, 5.0, fill);
                painter.circle_stroke(
                    center,
                    5.0,
                    StrokeStyle::new(1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 200)),
                );
                painter.circle_stroke(center, 3.8, StrokeStyle::new(1.0, Color32::WHITE));
            }
            OverlayPrimitive::Badge { x, y, text } => {
                let anchor = tf.map_to_widget(Pos2::new(*x, *y)) + Vec2::new(8.0, -18.0);
                let galley = painter.layout_no_wrap(
                    text.clone(),
                    egui::TextStyle::Small.resolve(style),
                    palette.text_primary,
                );
                let rect = Rect::from_min_size(anchor, galley.size() + Vec2::new(10.0, 4.0));
                painter.rect_filled(rect, CornerRadius::ZERO, palette.bg_elevated);
                painter.rect_stroke(
                    rect,
                    CornerRadius::ZERO,
                    StrokeStyle::new(1.0, palette.border_strong),
                    StrokeKind::Inside,
                );
                painter.galley(anchor + Vec2::new(5.0, 2.0), galley, palette.text_primary);
            }
        }
    }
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
        let l = PluginLabels::for_locale(false);
        let view = PluginDialogView {
            title: "Test",
            width: 4,
            height: 4,
            fields: &[],
            left_sidebar: None,
            toolbar_actions: &[],
            overlays: &[],
            histogram: None,
            action: true,
            busy: false,
            status: None,
            progress: None,
            vi: false,
        };
        let render = |state: &mut CanvasContent, inset| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.add_space(inset);
                    canvas(ui, state, &image, None, &view, &l);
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
    fn rect_tool_drag_and_release_commits_mask() {
        let ctx = egui::Context::default();
        let mut state = CanvasContent::new(Default::default(), 64, 64);
        state.tool = MaskTool::Rect;
        let image = vec![255u8; 64 * 64 * 4];
        let l = PluginLabels::for_locale(false);
        let view = PluginDialogView {
            title: "Rect Test",
            width: 64,
            height: 64,
            fields: &[],
            left_sidebar: None,
            toolbar_actions: &[],
            overlays: &[],
            histogram: None,
            action: true,
            busy: false,
            status: None,
            progress: None,
            vi: false,
        };
        let run_frame = |state: &mut CanvasContent, events: Vec<egui::Event>| -> CanvasInput {
            let mut out_input = CanvasInput::default();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    out_input = canvas(ui, state, &image, None, &view, &l);
                });
            });
            output.textures_delta.clear();
            out_input
        };

        // Frame 1: initialize view_rect
        let _ = run_frame(&mut state, vec![]);
        let center = state.view_rect.center();
        let p0 = center - Vec2::new(12.0, 12.0);
        let p1 = center + Vec2::new(12.0, 12.0);

        // Frame 2: press at p0
        let _ = run_frame(
            &mut state,
            vec![
                egui::Event::PointerMoved(p0),
                egui::Event::PointerButton {
                    pos: p0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        // Frame 3: drag to p1
        let mid = run_frame(&mut state, vec![egui::Event::PointerMoved(p1)]);
        assert!(mid.rect.is_none());
        // Frame 4: release at p1 — must commit the dragged rectangle
        let released = run_frame(
            &mut state,
            vec![
                egui::Event::PointerMoved(p1),
                egui::Event::PointerButton {
                    pos: p1,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let committed = released
            .rect
            .expect("MaskTool::Rect release must commit rectangle");
        assert!(committed.width() > 4.0 && committed.height() > 4.0);
    }

    #[test]
    fn canvas_studio_renders_left_sidebar_and_toolbar_actions() {
        use painter_plugin_api::{DialogToolbarAction, Setting, SettingKind, Text};

        let ctx = egui::Context::default();
        let mut state = PluginCanvasState::new(Default::default(), 32, 32);
        let image = vec![128u8; 32 * 32 * 4];
        let l = PluginLabels::for_locale(false);
        let left_fields = vec![
            Setting {
                id: "auto_detect".into(),
                label: Text {
                    en: "Auto Detect".into(),
                    vi: None,
                },
                tooltip: None,
                section: Some("Basic".into()),
                kind: SettingKind::Bool { default: true },
            },
            Setting {
                id: "temp".into(),
                label: Text {
                    en: "Temp".into(),
                    vi: None,
                },
                tooltip: None,
                section: Some("Basic".into()),
                kind: SettingKind::Float {
                    min: -100.0,
                    max: 100.0,
                    default: 0.0,
                    step: Some(1.0),
                    unit: Some("K".into()),
                    gradient: Some([[64, 140, 255], [255, 196, 64]]),
                },
            },
            Setting {
                id: "tone_curve".into(),
                label: Text {
                    en: "Tone Curve".into(),
                    vi: None,
                },
                tooltip: None,
                section: Some("Tone".into()),
                kind: SettingKind::Curve {
                    default: vec![[0.0, 0.0], [0.5, 0.55], [1.0, 1.0]],
                },
            },
            Setting {
                id: "shadows_wheel".into(),
                label: Text {
                    en: "Shadows".into(),
                    vi: None,
                },
                tooltip: None,
                section: Some("Color Grading".into()),
                kind: SettingKind::ColorWheel {
                    default: [210.0, 0.25, 0.0],
                },
            },
        ];
        let hist = HistogramData {
            r: vec![10, 40, 80, 20],
            g: vec![15, 50, 70, 25],
            b: vec![20, 30, 60, 35],
            luma: vec![15, 45, 75, 25],
        };
        let actions = vec![DialogToolbarAction {
            id: "invert_mask".into(),
            label: Text {
                en: "Invert".into(),
                vi: None,
            },
            icon: Some("wand".into()),
            toggle_field: None,
        }];
        let view = PluginDialogView {
            title: "Studio 3-Col",
            width: 32,
            height: 32,
            fields: &[],
            left_sidebar: Some(crate::plugin_ui::PluginSidebarView {
                title: Some("Presets"),
                width: 180.0,
                fields: &left_fields,
            }),
            toolbar_actions: &actions,
            overlays: &[
                OverlayPrimitive::Circle {
                    x: 16.0,
                    y: 16.0,
                    radius: 6.0,
                    color: [255, 128, 0, 255],
                    filled: false,
                    stroke_width: 1.5,
                },
                OverlayPrimitive::Handle {
                    id: "pin-0".into(),
                    x: 10.0,
                    y: 10.0,
                    active: true,
                    color: [0, 200, 255, 255],
                },
                OverlayPrimitive::Badge {
                    x: 10.0,
                    y: 10.0,
                    text: "Pin 1".into(),
                },
            ],
            histogram: Some(&hist),
            action: true,
            busy: false,
            status: None,
            progress: None,
            vi: false,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 720.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |_| {
            state
                .content
                .apply_dirty_result_patch(&ctx, [4, 4, 8, 8], &[200u8; 4 * 4 * 4], 32, 32);
            let outcome =
                show_plugin_canvas_dialog(&ctx, &mut state, view, &image, Some(&image), &l);
            assert!(!outcome.cancel);
        });
        output.textures_delta.clear();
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
