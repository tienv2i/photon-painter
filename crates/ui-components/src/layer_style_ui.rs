//! Tier 2 Studio 2-Column `Layer Style / Blending Options (fx)` dialog (`State + Outcome`, 0% `painter-core` / `fw-*`).

use egui::{
    Color32, Context, CornerRadius, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::button::{ButtonVariant, sharp_button};
use crate::chrome::{color_cube_picker, sharp_dropdown, sharp_scrubber, sharp_titled_section};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox,
    sharp_modal_dialog_with_left_footer,
};
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::theme::sharp_palette;

/// Active section in the left column of the Layer Style Studio dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LayerStyleTab {
    #[default]
    BlendingOptions,
    DropShadow,
    InnerShadow,
    OuterGlow,
    InnerGlow,
    Stroke,
    ColorOverlay,
    GradientOverlay,
    BevelEmboss,
}

/// Pure UI BlendMode mirror (matches `painter_protocol::BlendMode::ALL` by index 0..18).
pub const LAYER_BLEND_MODE_LABELS: [&str; 18] = [
    "Normal",
    "Darken",
    "Multiply",
    "Color Burn",
    "Linear Burn",
    "Lighten",
    "Screen",
    "Color Dodge",
    "Linear Dodge (Add)",
    "Overlay",
    "Soft Light",
    "Hard Light",
    "Difference",
    "Exclusion",
    "Hue",
    "Saturation",
    "Color",
    "Luminosity",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiBlendIfRange {
    pub black_min: u8,
    pub black_max: u8,
    pub white_min: u8,
    pub white_max: u8,
}

impl Default for UiBlendIfRange {
    fn default() -> Self {
        Self {
            black_min: 0,
            black_max: 0,
            white_min: 255,
            white_max: 255,
        }
    }
}

/// Pure UI state for the Studio 2-Column `Layer Style / Blending Options` dialog.
#[derive(Debug, Clone)]
pub struct LayerStyleDialogState {
    pub open: bool,
    pub dialog: SharpDialogState,
    pub tab: LayerStyleTab,
    pub live_preview: bool,
    // General Blending
    pub blend_mode_idx: usize,
    pub opacity_pct: f32,
    pub fill_pct: f32,
    pub channel_r: bool,
    pub channel_g: bool,
    pub channel_b: bool,
    pub blend_if_this: UiBlendIfRange,
    pub blend_if_under: UiBlendIfRange,
    // Drop Shadow
    pub ds_enabled: bool,
    pub ds_color: [u8; 3],
    pub ds_opacity_pct: f32,
    pub ds_angle_deg: f32,
    pub ds_distance_px: f32,
    pub ds_size_px: f32,
    pub ds_blend_idx: usize,
    // Inner Shadow
    pub is_enabled: bool,
    pub is_color: [u8; 3],
    pub is_opacity_pct: f32,
    pub is_angle_deg: f32,
    pub is_distance_px: f32,
    pub is_size_px: f32,
    pub is_blend_idx: usize,
    // Outer Glow
    pub og_enabled: bool,
    pub og_color: [u8; 3],
    pub og_opacity_pct: f32,
    pub og_size_px: f32,
    pub og_blend_idx: usize,
    // Inner Glow
    pub ig_enabled: bool,
    pub ig_color: [u8; 3],
    pub ig_opacity_pct: f32,
    pub ig_size_px: f32,
    pub ig_blend_idx: usize,
    // Stroke
    pub st_enabled: bool,
    pub st_color: [u8; 3],
    pub st_opacity_pct: f32,
    pub st_size_px: f32,
    /// `0` = Outside, `1` = Inside, `2` = Center
    pub st_position_idx: usize,
    pub st_blend_idx: usize,
    // Color Overlay
    pub co_enabled: bool,
    pub co_color: [u8; 3],
    pub co_opacity_pct: f32,
    pub co_blend_idx: usize,
    // Gradient Overlay
    pub go_enabled: bool,
    pub go_start_color: [u8; 3],
    pub go_end_color: [u8; 3],
    pub go_opacity_pct: f32,
    pub go_angle_deg: f32,
    pub go_scale_pct: f32,
    pub go_reverse: bool,
    pub go_blend_idx: usize,
    // Bevel & Emboss
    pub be_enabled: bool,
    pub be_depth_pct: f32,
    pub be_size_px: f32,
    pub be_angle_deg: f32,
    pub be_highlight_color: [u8; 3],
    pub be_highlight_opacity_pct: f32,
    pub be_shadow_color: [u8; 3],
    pub be_shadow_opacity_pct: f32,
    pub be_inner: bool,
    /// Selected built-in style preset index (`0` = Custom / none).
    pub preset_idx: usize,
}

impl Default for LayerStyleDialogState {
    fn default() -> Self {
        Self {
            open: false,
            dialog: SharpDialogState::new(Vec2::new(620.0, 480.0), Vec2::new(520.0, 400.0)),
            tab: LayerStyleTab::BlendingOptions,
            live_preview: true,
            blend_mode_idx: 0,
            opacity_pct: 100.0,
            fill_pct: 100.0,
            channel_r: true,
            channel_g: true,
            channel_b: true,
            blend_if_this: UiBlendIfRange::default(),
            blend_if_under: UiBlendIfRange::default(),
            ds_enabled: false,
            ds_color: [0, 0, 0],
            ds_opacity_pct: 65.0,
            ds_angle_deg: 120.0,
            ds_distance_px: 8.0,
            ds_size_px: 10.0,
            ds_blend_idx: 2, // Multiply
            is_enabled: false,
            is_color: [0, 0, 0],
            is_opacity_pct: 60.0,
            is_angle_deg: 120.0,
            is_distance_px: 6.0,
            is_size_px: 8.0,
            is_blend_idx: 2, // Multiply
            og_enabled: false,
            og_color: [255, 240, 160],
            og_opacity_pct: 75.0,
            og_size_px: 12.0,
            og_blend_idx: 6, // Screen
            ig_enabled: false,
            ig_color: [255, 250, 210],
            ig_opacity_pct: 65.0,
            ig_size_px: 10.0,
            ig_blend_idx: 6, // Screen
            st_enabled: false,
            st_color: [0, 0, 0],
            st_opacity_pct: 100.0,
            st_size_px: 3.0,
            st_position_idx: 0,
            st_blend_idx: 0,
            co_enabled: false,
            co_color: [230, 57, 70],
            co_opacity_pct: 100.0,
            co_blend_idx: 0,
            go_enabled: false,
            go_start_color: [30, 120, 240],
            go_end_color: [235, 65, 130],
            go_opacity_pct: 100.0,
            go_angle_deg: 90.0,
            go_scale_pct: 100.0,
            go_reverse: false,
            go_blend_idx: 0,
            be_enabled: false,
            be_depth_pct: 100.0,
            be_size_px: 6.0,
            be_angle_deg: 120.0,
            be_highlight_color: [255, 255, 255],
            be_highlight_opacity_pct: 75.0,
            be_shadow_color: [0, 0, 0],
            be_shadow_opacity_pct: 65.0,
            be_inner: true,
            preset_idx: 0,
        }
    }
}

impl LayerStyleDialogState {
    pub fn apply_builtin_preset(&mut self, idx: usize) {
        self.reset_values();
        self.preset_idx = idx;
        match idx {
            1 => {
                // Soft Drop Shadow
                self.ds_enabled = true;
                self.ds_color = [0, 0, 0];
                self.ds_opacity_pct = 55.0;
                self.ds_angle_deg = 120.0;
                self.ds_distance_px = 8.0;
                self.ds_size_px = 14.0;
                self.tab = LayerStyleTab::DropShadow;
            }
            2 => {
                // Neon Glow
                self.og_enabled = true;
                self.og_color = [64, 224, 255];
                self.og_opacity_pct = 90.0;
                self.og_size_px = 18.0;
                self.og_blend_idx = 6; // Screen
                self.ig_enabled = true;
                self.ig_color = [220, 250, 255];
                self.ig_opacity_pct = 75.0;
                self.ig_size_px = 6.0;
                self.tab = LayerStyleTab::OuterGlow;
            }
            3 => {
                // Sticker Outline
                self.st_enabled = true;
                self.st_color = [255, 255, 255];
                self.st_opacity_pct = 100.0;
                self.st_size_px = 6.0;
                self.st_position_idx = 0; // Outside
                self.ds_enabled = true;
                self.ds_opacity_pct = 45.0;
                self.ds_distance_px = 4.0;
                self.ds_size_px = 8.0;
                self.tab = LayerStyleTab::Stroke;
            }
            4 => {
                // Sunset Gradient
                self.go_enabled = true;
                self.go_start_color = [255, 136, 48];
                self.go_end_color = [214, 48, 128];
                self.go_angle_deg = 45.0;
                self.go_opacity_pct = 100.0;
                self.tab = LayerStyleTab::GradientOverlay;
            }
            5 => {
                // Glossy Bevel
                self.be_enabled = true;
                self.be_depth_pct = 140.0;
                self.be_size_px = 8.0;
                self.be_angle_deg = 120.0;
                self.be_highlight_opacity_pct = 85.0;
                self.be_shadow_opacity_pct = 65.0;
                self.ds_enabled = true;
                self.ds_opacity_pct = 40.0;
                self.ds_distance_px = 5.0;
                self.ds_size_px = 8.0;
                self.tab = LayerStyleTab::BevelEmboss;
            }
            _ => {}
        }
    }

    pub fn reset_values(&mut self) {
        let open = self.open;
        let dialog = self.dialog.clone();
        let live_preview = self.live_preview;
        *self = Self::default();
        self.open = open;
        self.dialog = dialog;
        self.live_preview = live_preview;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayerStyleOutcome {
    pub preview_changed: bool,
    pub apply: bool,
    pub cancel: bool,
}

fn blend_mode_dropdown(ui: &mut Ui, id_salt: &str, idx: &mut usize) -> bool {
    let opts: Vec<(usize, &str)> = LAYER_BLEND_MODE_LABELS
        .iter()
        .enumerate()
        .map(|(i, &l)| (i, l))
        .collect();
    let prev = *idx;
    let w = ui.available_width().max(120.0);
    sharp_dropdown(ui, id_salt, idx, &opts, w);
    *idx != prev
}

fn inline_color_picker(ui: &mut Ui, rgb: &mut [u8; 3]) -> bool {
    if let Some(res) = color_cube_picker(ui, *rgb, 112.0) {
        *rgb = res.rgb;
        true
    } else {
        false
    }
}

/// Interactive Photoshop-style `Blend If` dual split slider (`0..=255`).
/// Drag normally to move a black/white pair together; hold `Alt` + drag to split into a smooth ramp.
fn blend_if_slider(ui: &mut Ui, id_salt: &str, label: &str, range: &mut UiBlendIfRange) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .size(11.0)
                .color(p.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let txt = format!(
                "{}/{}  —  {}/{}",
                range.black_min, range.black_max, range.white_min, range.white_max
            );
            ui.label(egui::RichText::new(txt).size(10.5).color(p.text_muted));
        });
    });

    let avail_w = ui.available_width().max(140.0);
    let bar_h = 14.0;
    let total_h = bar_h + 12.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, total_h), Sense::click_and_drag());
    let bar_rect = Rect::from_min_size(rect.min, Vec2::new(avail_w, bar_h));
    let painter = ui.painter();

    // Draw smooth grayscale ramp 0 -> 255
    let steps = 32;
    let step_w = bar_rect.width() / steps as f32;
    for i in 0..steps {
        let g = ((i as f32 + 0.5) / steps as f32 * 255.0).round() as u8;
        let seg = Rect::from_min_size(
            Pos2::new(bar_rect.left() + i as f32 * step_w, bar_rect.top()),
            Vec2::new(step_w + 0.5, bar_h),
        );
        painter.rect_filled(seg, CornerRadius::ZERO, Color32::from_gray(g));
    }
    painter.rect_stroke(
        bar_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    let val_to_x = |v: u8| bar_rect.left() + (f32::from(v) / 255.0) * bar_rect.width();
    let x_to_val = |x: f32| -> u8 {
        (((x - bar_rect.left()) / bar_rect.width().max(1.0)).clamp(0.0, 1.0) * 255.0).round() as u8
    };

    // Handle active drag stored in egui memory
    let drag_id = ui.scope_id().with(("blend_if_drag", id_salt));
    let mut active_knob: Option<u8> = ui.ctx().data(|d| d.get_temp(drag_id));
    if resp.drag_started()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let knobs = [
            (0u8, val_to_x(range.black_min)),
            (1u8, val_to_x(range.black_max)),
            (2u8, val_to_x(range.white_min)),
            (3u8, val_to_x(range.white_max)),
        ];
        active_knob = knobs
            .into_iter()
            .min_by(|a, b| (pos.x - a.1).abs().total_cmp(&(pos.x - b.1).abs()))
            .map(|(k, _)| k);
        ui.ctx().data_mut(|d| d.insert_temp(drag_id, active_knob));
    }
    if resp.dragged()
        && let (Some(k), Some(pos)) = (active_knob, resp.interact_pointer_pos())
    {
        let alt = ui.ctx().input(|i| i.modifiers.alt);
        let v = x_to_val(pos.x);
        let prev = *range;
        match k {
            0 => {
                if alt || range.black_min != range.black_max {
                    range.black_min = v.min(range.black_max);
                } else {
                    let clamped = v.min(range.white_min);
                    range.black_min = clamped;
                    range.black_max = clamped;
                }
            }
            1 => {
                if alt || range.black_min != range.black_max {
                    range.black_max = v.clamp(range.black_min, range.white_min);
                } else {
                    let clamped = v.min(range.white_min);
                    range.black_min = clamped;
                    range.black_max = clamped;
                }
            }
            2 => {
                if alt || range.white_min != range.white_max {
                    range.white_min = v.clamp(range.black_max, range.white_max);
                } else {
                    let clamped = v.max(range.black_max);
                    range.white_min = clamped;
                    range.white_max = clamped;
                }
            }
            _ => {
                if alt || range.white_min != range.white_max {
                    range.white_max = v.max(range.white_min);
                } else {
                    let clamped = v.max(range.black_max);
                    range.white_min = clamped;
                    range.white_max = clamped;
                }
            }
        }
        changed = *range != prev;
    }
    if resp.drag_stopped() {
        ui.ctx().data_mut(|d| d.remove::<Option<u8>>(drag_id));
    }

    // Paint triangular markers along bottom edge
    let y_tip = bar_rect.bottom();
    let y_base = rect.bottom() - 1.0;
    let draw_knob = |x: f32, fill: Color32, is_split_left: Option<bool>| {
        let pts = match is_split_left {
            None => vec![
                Pos2::new(x, y_tip),
                Pos2::new(x - 5.0, y_base),
                Pos2::new(x + 5.0, y_base),
            ],
            Some(true) => vec![
                Pos2::new(x, y_tip),
                Pos2::new(x - 5.0, y_base),
                Pos2::new(x, y_base),
            ],
            Some(false) => vec![
                Pos2::new(x, y_tip),
                Pos2::new(x, y_base),
                Pos2::new(x + 5.0, y_base),
            ],
        };
        painter.add(egui::Shape::convex_polygon(
            pts,
            fill,
            Stroke::new(1.0, p.accent),
        ));
    };

    if range.black_min == range.black_max {
        draw_knob(val_to_x(range.black_min), Color32::from_gray(24), None);
    } else {
        draw_knob(
            val_to_x(range.black_min),
            Color32::from_gray(24),
            Some(true),
        );
        draw_knob(
            val_to_x(range.black_max),
            Color32::from_gray(24),
            Some(false),
        );
    }
    if range.white_min == range.white_max {
        draw_knob(val_to_x(range.white_max), Color32::from_gray(240), None);
    } else {
        draw_knob(
            val_to_x(range.white_min),
            Color32::from_gray(240),
            Some(true),
        );
        draw_knob(
            val_to_x(range.white_max),
            Color32::from_gray(240),
            Some(false),
        );
    }

    let _ = resp.on_hover_text("Drag to adjust; hold Alt+Drag to split into smooth transition");
    changed
}

/// Render the Tier 2 Studio 2-Column `Layer Style / Blending Options (fx)` dialog.
pub fn show_layer_style_dialog(
    ctx: &Context,
    state: &mut LayerStyleDialogState,
    s: &Strings,
) -> LayerStyleOutcome {
    let mut out = LayerStyleOutcome::default();
    if !state.open {
        return out;
    }
    let spec = SharpDialogSpec {
        id: "layer_style_dialog",
        title: s.ls_title,
        ok_label: s.apply_action,
        cancel_label: s.dialog_cancel,
        reset_label: Some(s.btn_reset),
        live_preview_label: None,
        dim_backdrop: false,
    };

    let mut changed = false;
    let mut footer_changed = false;
    let mut reset_clicked = false;
    let mut apply_preset_idx: Option<usize> = None;

    let dlg_out = sharp_modal_dialog_with_left_footer(
        ctx,
        &mut state.dialog,
        &spec,
        |ui| {
            let p = sharp_palette(ui.ctx());
            let avail_w = ui.available_width();
            let left_w = 176.0;
            let gutter_w = 10.0;
            let right_w = (avail_w - left_w - gutter_w).max(220.0);

            ui.horizontal_top(|ui| {
                // Left column: section list with fx checkboxes
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let rows: [(LayerStyleTab, &str, Option<bool>); 9] = [
                            (LayerStyleTab::BlendingOptions, s.ls_blending_options, None),
                            (
                                LayerStyleTab::DropShadow,
                                s.ls_drop_shadow,
                                Some(state.ds_enabled),
                            ),
                            (
                                LayerStyleTab::InnerShadow,
                                s.ls_inner_shadow,
                                Some(state.is_enabled),
                            ),
                            (
                                LayerStyleTab::OuterGlow,
                                s.ls_outer_glow,
                                Some(state.og_enabled),
                            ),
                            (
                                LayerStyleTab::InnerGlow,
                                s.ls_inner_glow,
                                Some(state.ig_enabled),
                            ),
                            (LayerStyleTab::Stroke, s.ls_stroke, Some(state.st_enabled)),
                            (
                                LayerStyleTab::ColorOverlay,
                                s.ls_color_overlay,
                                Some(state.co_enabled),
                            ),
                            (
                                LayerStyleTab::GradientOverlay,
                                s.ls_gradient_overlay,
                                Some(state.go_enabled),
                            ),
                            (
                                LayerStyleTab::BevelEmboss,
                                s.ls_bevel_emboss,
                                Some(state.be_enabled),
                            ),
                        ];
                        for (tab, label, chk) in rows {
                            let selected = state.tab == tab;
                            let (row_rect, row_resp) =
                                ui.allocate_exact_size(Vec2::new(left_w, 28.0), Sense::click());
                            let fill = if selected {
                                p.bg_selected
                            } else if row_resp.hovered() {
                                p.bg_hover
                            } else {
                                p.bg_elevated
                            };
                            let border = if selected { p.accent } else { p.border };
                            ui.painter()
                                .rect_filled(row_rect, CornerRadius::same(2), fill);
                            ui.painter().rect_stroke(
                                row_rect,
                                CornerRadius::same(2),
                                Stroke::new(1.0, border),
                                StrokeKind::Inside,
                            );
                            if row_resp.clicked() {
                                state.tab = tab;
                            }
                            let mut text_left = row_rect.left() + 8.0;
                            if chk.is_some() {
                                let cb_rect = Rect::from_min_size(
                                    Pos2::new(row_rect.left() + 6.0, row_rect.top() + 6.0),
                                    Vec2::splat(16.0),
                                );
                                let mut val = chk.unwrap_or(false);
                                let cb_resp = ui.interact(
                                    cb_rect,
                                    ui.scope_id().with(("ls_chk", label)),
                                    Sense::click(),
                                );
                                if cb_resp.clicked() {
                                    val = !val;
                                    match tab {
                                        LayerStyleTab::DropShadow => state.ds_enabled = val,
                                        LayerStyleTab::InnerShadow => state.is_enabled = val,
                                        LayerStyleTab::OuterGlow => state.og_enabled = val,
                                        LayerStyleTab::InnerGlow => state.ig_enabled = val,
                                        LayerStyleTab::Stroke => state.st_enabled = val,
                                        LayerStyleTab::ColorOverlay => state.co_enabled = val,
                                        LayerStyleTab::GradientOverlay => state.go_enabled = val,
                                        LayerStyleTab::BevelEmboss => state.be_enabled = val,
                                        LayerStyleTab::BlendingOptions => {}
                                    }
                                    state.tab = tab;
                                    changed = true;
                                }
                                ui.painter().rect_filled(
                                    cb_rect,
                                    CornerRadius::same(2),
                                    if val { p.accent } else { p.bg_surface },
                                );
                                ui.painter().rect_stroke(
                                    cb_rect,
                                    CornerRadius::same(2),
                                    Stroke::new(1.0, if val { p.accent } else { p.border_strong }),
                                    StrokeKind::Inside,
                                );
                                if val {
                                    crate::icons::paint_svg_icon(
                                        ui.painter(),
                                        cb_rect.shrink(3.0),
                                        PainterIcon::Check,
                                        Color32::WHITE,
                                    );
                                }
                                text_left = cb_rect.right() + 6.0;
                            }
                            let galley = ui.painter().layout_no_wrap(
                                label.to_owned(),
                                egui::FontId::proportional(11.5),
                                if selected {
                                    p.text_primary
                                } else {
                                    p.text_secondary
                                },
                            );
                            ui.painter().galley(
                                Pos2::new(text_left, row_rect.center().y - galley.size().y * 0.5),
                                galley,
                                p.text_primary,
                            );
                            ui.add_space(4.0);
                        }
                    },
                );

                ui.add_space(gutter_w);

                // Right column: scrollable inspector form
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ScrollArea::vertical()
                            .id_salt("ls_right_scroll")
                            .max_height(360.0)
                            .show(ui, |ui| match state.tab {
                                LayerStyleTab::BlendingOptions => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_blending_options,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_main_blend",
                                                    &mut state.blend_mode_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_fill_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.fill_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_channels, |ui| {
                                                ui.with_layout(
                                                    egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if sharp_checkbox(
                                                            ui,
                                                            &mut state.channel_r,
                                                            "R",
                                                        )
                                                        .changed()
                                                        {
                                                            changed = true;
                                                        }
                                                        ui.add_space(8.0);
                                                        if sharp_checkbox(
                                                            ui,
                                                            &mut state.channel_g,
                                                            "G",
                                                        )
                                                        .changed()
                                                        {
                                                            changed = true;
                                                        }
                                                        ui.add_space(8.0);
                                                        if sharp_checkbox(
                                                            ui,
                                                            &mut state.channel_b,
                                                            "B",
                                                        )
                                                        .changed()
                                                        {
                                                            changed = true;
                                                        }
                                                    },
                                                );
                                            });
                                        },
                                    );
                                    ui.add_space(8.0);
                                    sharp_titled_section(
                                        ui,
                                        s.ls_blend_if,
                                        Some(PainterIcon::Sliders),
                                        |ui| {
                                            if blend_if_slider(
                                                ui,
                                                "this_layer",
                                                s.ls_this_layer,
                                                &mut state.blend_if_this,
                                            ) {
                                                changed = true;
                                            }
                                            ui.add_space(6.0);
                                            if blend_if_slider(
                                                ui,
                                                "under_layer",
                                                s.ls_underlying_layer,
                                                &mut state.blend_if_under,
                                            ) {
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::DropShadow => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_drop_shadow,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.ds_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_ds_blend",
                                                    &mut state.ds_blend_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.ds_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.te_angle, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.ds_angle_deg,
                                                    -180.0..=180.0,
                                                    "°",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_distance, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.ds_distance_px,
                                                    0.0..=200.0,
                                                    "px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_size, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.ds_size_px,
                                                    0.0..=128.0,
                                                    "px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            ui.add_space(4.0);
                                            if inline_color_picker(ui, &mut state.ds_color) {
                                                state.ds_enabled = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::InnerShadow => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_inner_shadow,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.is_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_is_blend",
                                                    &mut state.is_blend_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.is_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.te_angle, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.is_angle_deg,
                                                    -180.0..=180.0,
                                                    "°",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_distance, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.is_distance_px,
                                                    0.0..=200.0,
                                                    "px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_size, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.is_size_px,
                                                    0.0..=128.0,
                                                    "px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            ui.add_space(4.0);
                                            if inline_color_picker(ui, &mut state.is_color) {
                                                state.is_enabled = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::InnerGlow => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_inner_glow,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.ig_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_ig_blend",
                                                    &mut state.ig_blend_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.ig_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_size, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.ig_size_px,
                                                    1.0..=128.0,
                                                    "px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            ui.add_space(4.0);
                                            if inline_color_picker(ui, &mut state.ig_color) {
                                                state.ig_enabled = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::OuterGlow => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_outer_glow,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.og_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_og_blend",
                                                    &mut state.og_blend_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.og_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_size, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.og_size_px,
                                                    1.0..=128.0,
                                                    "px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            ui.add_space(4.0);
                                            if inline_color_picker(ui, &mut state.og_color) {
                                                state.og_enabled = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::Stroke => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_stroke,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.st_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.ls_size, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.st_size_px,
                                                    1.0..=64.0,
                                                    "px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_position, |ui| {
                                                let w = ui.available_width();
                                                let prev = state.st_position_idx;
                                                sharp_dropdown(
                                                    ui,
                                                    "ls_st_pos",
                                                    &mut state.st_position_idx,
                                                    &[(0, "Outside"), (1, "Inside"), (2, "Center")],
                                                    w,
                                                );
                                                if state.st_position_idx != prev {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_st_blend",
                                                    &mut state.st_blend_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.st_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            ui.add_space(4.0);
                                            if inline_color_picker(ui, &mut state.st_color) {
                                                state.st_enabled = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::ColorOverlay => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_color_overlay,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.co_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_co_blend",
                                                    &mut state.co_blend_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.co_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            ui.add_space(4.0);
                                            if inline_color_picker(ui, &mut state.co_color) {
                                                state.co_enabled = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::GradientOverlay => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_gradient_overlay,
                                        Some(PainterIcon::Gradient),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.go_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.layer_blend_mode, |ui| {
                                                if blend_mode_dropdown(
                                                    ui,
                                                    "ls_go_blend",
                                                    &mut state.go_blend_idx,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.layer_opacity, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.go_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.te_angle, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.go_angle_deg,
                                                    -180.0..=180.0,
                                                    "°",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_scale, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.go_scale_pct,
                                                    10.0..=200.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.go_reverse,
                                                s.ls_reverse,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            ui.add_space(4.0);
                                            ui.label(
                                                egui::RichText::new(s.ls_start_color)
                                                    .size(11.0)
                                                    .color(p.text_secondary),
                                            );
                                            if inline_color_picker(ui, &mut state.go_start_color) {
                                                state.go_enabled = true;
                                                changed = true;
                                            }
                                            ui.add_space(4.0);
                                            ui.label(
                                                egui::RichText::new(s.ls_end_color)
                                                    .size(11.0)
                                                    .color(p.text_secondary),
                                            );
                                            if inline_color_picker(ui, &mut state.go_end_color) {
                                                state.go_enabled = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                }
                                LayerStyleTab::BevelEmboss => {
                                    sharp_titled_section(
                                        ui,
                                        s.ls_bevel_emboss,
                                        Some(PainterIcon::Layers),
                                        |ui| {
                                            if sharp_checkbox(
                                                ui,
                                                &mut state.be_enabled,
                                                s.ls_enabled,
                                            )
                                            .changed()
                                            {
                                                changed = true;
                                            }
                                            setting_row(ui, s.ls_position, |ui| {
                                                let mut mode_idx = usize::from(!state.be_inner);
                                                let opts = [
                                                    (0usize, s.ls_inner_bevel),
                                                    (1usize, s.ls_outer_bevel),
                                                ];
                                                let w = ui.available_width().max(120.0);
                                                sharp_dropdown(
                                                    ui,
                                                    "ls_be_mode",
                                                    &mut mode_idx,
                                                    &opts,
                                                    w,
                                                );
                                                let next_inner = mode_idx == 0;
                                                if next_inner != state.be_inner {
                                                    state.be_inner = next_inner;
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_depth, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.be_depth_pct,
                                                    1.0..=500.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_size, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.be_size_px,
                                                    1.0..=64.0,
                                                    " px",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.te_angle, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.be_angle_deg,
                                                    -180.0..=180.0,
                                                    "°",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_highlight, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.be_highlight_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                            setting_row(ui, s.ls_shadow, |ui| {
                                                let w = ui.available_width();
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut state.be_shadow_opacity_pct,
                                                    0.0..=100.0,
                                                    "%",
                                                    w,
                                                ) {
                                                    changed = true;
                                                }
                                            });
                                        },
                                    );
                                }
                            });
                    },
                );
            });
        },
        |ui| {
            if sharp_checkbox(ui, &mut state.live_preview, s.dialog_live_preview).changed() {
                footer_changed = true;
            }
            ui.add_space(6.0);
            if sharp_button(
                ui,
                s.btn_reset,
                None,
                ButtonVariant::Secondary,
                Vec2::new(56.0, 26.0),
            )
            .clicked()
            {
                reset_clicked = true;
            }
            ui.add_space(6.0);
            let prev_preset = state.preset_idx;
            let presets = [
                (0usize, s.ls_presets),
                (1usize, "Soft Shadow"),
                (2usize, "Neon Glow"),
                (3usize, "Sticker Outline"),
                (4usize, "Sunset Gradient"),
                (5usize, "Glossy Bevel"),
            ];
            sharp_dropdown(ui, "ls_presets_dd", &mut state.preset_idx, &presets, 132.0);
            if state.preset_idx != prev_preset && state.preset_idx > 0 {
                apply_preset_idx = Some(state.preset_idx);
                footer_changed = true;
            }
        },
    );

    changed |= footer_changed;
    if let Some(pidx) = apply_preset_idx {
        state.apply_builtin_preset(pidx);
        changed = true;
    }
    if dlg_out.reset || reset_clicked {
        state.reset_values();
        changed = true;
    }
    if dlg_out.ok {
        out.apply = true;
    } else if dlg_out.cancel {
        out.cancel = true;
    }
    out.preview_changed = changed;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_style_dialog_renders_all_tabs_without_panicking() {
        let mut st = LayerStyleDialogState {
            open: true,
            ..Default::default()
        };
        let ctx = Context::default();
        let s = Strings::EN;
        for tab in [
            LayerStyleTab::BlendingOptions,
            LayerStyleTab::DropShadow,
            LayerStyleTab::InnerShadow,
            LayerStyleTab::OuterGlow,
            LayerStyleTab::InnerGlow,
            LayerStyleTab::Stroke,
            LayerStyleTab::ColorOverlay,
            LayerStyleTab::GradientOverlay,
            LayerStyleTab::BevelEmboss,
        ] {
            st.tab = tab;
            let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
                let out = show_layer_style_dialog(ui.ctx(), &mut st, &s);
                assert!(!out.apply && !out.cancel);
            });
            full.textures_delta.clear();
        }
    }
}
