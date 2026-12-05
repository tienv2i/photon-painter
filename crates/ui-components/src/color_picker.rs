//! Tier 2: Deep clone of Patchy's `PatchyColorPicker` modal dialog.
//!
//! Layout (`640×460` default, `min 560×420`, zero corner radius):
//! - Left column (`226px`): Palette selector (`Basic Colors` 8×6 / `Document Swatches`),
//!   scrollable 8-column `24×24px` swatch grid, 16-slot `Custom Colors` (`8×2`) + `Add Custom Color`.
//! - Right column (flexible): 3 mode tabs (`Square`, `Wheel`, `Sliders`) sharing one HSV+RGB state,
//!   plus a persistent footer with `New / Original` preview, `HSV / RGB / CMYK` controls, and `HTML: #RRGGBB`.
//! - Supports live preview (`live_rgb`), `OK` / `Cancel` rollback, and Patchy's `Alt` / Right-click
//!   background pick when editing Foreground Color.

use egui::{
    Color32, ColorImage, Context, CornerRadius, Frame, Id, Margin, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::button::{ButtonVariant, sharp_button, sharp_segmented_control};
use crate::chrome::{
    ColorPickTarget, color_channel_slider, color_cube_picker, hsv_to_rgb, rgb_to_hsv,
    sharp_dropdown, sharp_scrubber, sharp_text_input,
};
use crate::dialog::{SharpDialogSpec, SharpDialogState, sharp_modal_dialog};
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::theme::sharp_palette;

/// Exact 8×6 Basic Colors palette from Patchy (`src/ui/color_panel.cpp::basic_colors`).
pub const PATCHY_BASIC_COLORS: [[u8; 3]; 48] = [
    // Row 1: Grayscale ramp
    [0, 0, 0],
    [48, 48, 48],
    [96, 96, 96],
    [128, 128, 128],
    [160, 160, 160],
    [192, 192, 192],
    [224, 224, 224],
    [255, 255, 255],
    // Row 2: Pure hues
    [255, 0, 0],
    [255, 128, 0],
    [255, 255, 0],
    [0, 255, 0],
    [96, 255, 255],
    [0, 0, 255],
    [128, 0, 128],
    [255, 18, 254],
    // Row 3: Pastel
    [246, 175, 149],
    [254, 206, 163],
    [255, 244, 177],
    [165, 211, 177],
    [164, 215, 220],
    [167, 178, 222],
    [193, 165, 208],
    [232, 177, 209],
    // Row 4: Light
    [232, 79, 56],
    [243, 153, 63],
    [255, 234, 66],
    [25, 167, 94],
    [1, 172, 183],
    [63, 106, 178],
    [138, 75, 153],
    [210, 80, 151],
    // Row 5: Medium
    [192, 14, 15],
    [210, 81, 32],
    [220, 195, 1],
    [1, 130, 54],
    [0, 133, 141],
    [2, 67, 139],
    [98, 27, 113],
    [172, 4, 109],
    // Row 6: Dark
    [121, 14, 0],
    [126, 69, 0],
    [133, 121, 0],
    [0, 83, 32],
    [0, 83, 86],
    [2, 40, 86],
    [63, 10, 69],
    [109, 1, 67],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPickerTab {
    Square,
    Wheel,
    Sliders,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPickerPalette {
    Basic,
    DocumentSwatches,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WheelDragPart {
    Ring,
    Square,
}

#[derive(Debug, Clone)]
pub struct ColorPickerDialogState {
    pub dialog: SharpDialogState,
    pub initial_rgb: [u8; 3],
    pub current_rgb: [u8; 3],
    pub hue: f32,
    pub sat: f32,
    pub val: f32,
    pub tab: ColorPickerTab,
    pub palette: ColorPickerPalette,
    pub custom_colors: [[u8; 3]; 16],
    pub selected_custom: Option<usize>,
    pub hex_input: String,
    pub allow_background_pick: bool,
    wheel_drag: Option<(WheelDragPart, ColorPickTarget)>,
}

impl Default for ColorPickerDialogState {
    fn default() -> Self {
        let initial = [0x22, 0x24, 0x2a];
        let (h, s, v) = rgb_to_hsv(initial);
        Self {
            dialog: SharpDialogState::new(Vec2::new(648.0, 468.0), Vec2::new(560.0, 420.0)),
            initial_rgb: initial,
            current_rgb: initial,
            hue: h,
            sat: s,
            val: v,
            tab: ColorPickerTab::Square,
            palette: ColorPickerPalette::Basic,
            custom_colors: [[255, 255, 255]; 16],
            selected_custom: None,
            hex_input: format!("{:02X}{:02X}{:02X}", initial[0], initial[1], initial[2]),
            allow_background_pick: true,
            wheel_drag: None,
        }
    }
}

impl ColorPickerDialogState {
    pub fn open(&mut self, initial: [u8; 3], allow_background_pick: bool) {
        self.initial_rgb = initial;
        self.set_rgb(initial);
        self.allow_background_pick = allow_background_pick;
        self.wheel_drag = None;
        self.dialog.request_auto_fit();
    }

    pub fn set_rgb(&mut self, rgb: [u8; 3]) {
        let (h, s, v) = rgb_to_hsv(rgb);
        // Preserve hue on grayscale / black like Patchy
        if s > 0.001 && v > 0.001 {
            self.hue = h;
        }
        if v > 0.001 {
            self.sat = s;
        }
        self.val = v;
        self.current_rgb = rgb;
        self.hex_input = format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    }

    fn set_hsv(&mut self, h: f32, s: f32, v: f32) {
        self.hue = h.rem_euclid(1.0);
        self.sat = s.clamp(0.0, 1.0);
        self.val = v.clamp(0.0, 1.0);
        let rgb = hsv_to_rgb(self.hue, self.sat, self.val);
        self.current_rgb = rgb;
        self.hex_input = format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ColorPickerOutcome {
    pub live_rgb: Option<[u8; 3]>,
    pub background_pick: Option<[u8; 3]>,
    pub pick_screen_color: bool,
    pub pick_screen_for_bg: bool,
    pub accepted: Option<[u8; 3]>,
    pub cancelled: bool,
}

/// Show Patchy's 2-column Color Picker modal dialog.
pub fn show_color_picker_dialog(
    ctx: &Context,
    open: &mut bool,
    title: &str,
    state: &mut ColorPickerDialogState,
    document_swatches: &[[u8; 3]],
    s: &Strings,
) -> ColorPickerOutcome {
    let mut out = ColorPickerOutcome::default();
    if !*open {
        return out;
    }

    let before_rgb = state.current_rgb;
    let mut bg_pick: Option<[u8; 3]> = None;
    let mut dialog_state = std::mem::replace(
        &mut state.dialog,
        SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
    );

    let dlg = sharp_modal_dialog(
        ctx,
        &mut dialog_state,
        &SharpDialogSpec {
            id: "patchy_color_picker_dialog",
            title,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: None,
            live_preview_label: None,
            dim_backdrop: true,
        },
        None,
        |ui| {
            let p = sharp_palette(ui.ctx());
            let total_w = ui.available_width().floor();
            let grid_w = 220.0; // 8 * 24px + 7 * 4px = 220px exact
            let left_w = 232.0; // 220px grid + 12px scrollbar gutter
            let gap = 12.0;
            let right_w = (total_w - left_w - gap).max(240.0).floor();

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // =============================================================
                // Left Column: Palette Swatches + 16 Custom Colors
                // =============================================================
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    ui.set_max_width(left_w);
                    ui.spacing_mut().item_spacing.y = 6.0;

                    sharp_dropdown(
                        ui,
                        "picker_palette_dd",
                        &mut state.palette,
                        &[
                            (ColorPickerPalette::Basic, s.picker_palette_basic),
                            (
                                ColorPickerPalette::DocumentSwatches,
                                s.picker_palette_swatches,
                            ),
                        ],
                        grid_w,
                    );

                    let swatches: &[[u8; 3]] = match state.palette {
                        ColorPickerPalette::Basic => &PATCHY_BASIC_COLORS,
                        ColorPickerPalette::DocumentSwatches => document_swatches,
                    };

                    let alt_down = ui.ctx().input(|i| i.modifiers.alt);
                    egui::ScrollArea::vertical()
                        .id_salt("picker_swatch_scroll")
                        .max_height(142.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(grid_w);
                            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                            let cell = 24.0;
                            for row in swatches.chunks(8) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for &rgb in row {
                                        let (r, resp) = ui
                                            .allocate_exact_size(Vec2::splat(cell), Sense::click());
                                        ui.painter().rect_filled(
                                            r,
                                            CornerRadius::ZERO,
                                            Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                        );
                                        let is_cur = rgb == state.current_rgb;
                                        ui.painter().rect_stroke(
                                            r,
                                            CornerRadius::ZERO,
                                            Stroke::new(
                                                if is_cur { 1.5 } else { 1.0 },
                                                if is_cur || resp.hovered() {
                                                    p.accent
                                                } else {
                                                    p.border_strong
                                                },
                                            ),
                                            StrokeKind::Inside,
                                        );
                                        if state.allow_background_pick
                                            && (resp.secondary_clicked()
                                                || (resp.clicked() && alt_down))
                                        {
                                            bg_pick = Some(rgb);
                                        } else if resp.clicked() {
                                            state.set_rgb(rgb);
                                        }
                                    }
                                });
                            }
                        });

                    if sharp_button(
                        ui,
                        s.picker_pick_screen,
                        Some(PainterIcon::Eyedropper),
                        ButtonVariant::Secondary,
                        Vec2::new(grid_w, 24.0),
                    )
                    .clicked()
                    {
                        out.pick_screen_color = true;
                        out.pick_screen_for_bg = state.allow_background_pick && alt_down;
                    }

                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(s.picker_custom_colors)
                            .small()
                            .color(p.text_secondary),
                    );

                    // 8×2 Custom Colors rows (exact 220px width)
                    ui.vertical(|ui| {
                        ui.set_width(grid_w);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for row_idx in 0..2 {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for col_idx in 0..8 {
                                    let i = row_idx * 8 + col_idx;
                                    let rgb = state.custom_colors[i];
                                    let (r, resp) =
                                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::ZERO,
                                        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                    );
                                    let selected = state.selected_custom == Some(i);
                                    ui.painter().rect_stroke(
                                        r,
                                        CornerRadius::ZERO,
                                        Stroke::new(
                                            if selected { 1.5 } else { 1.0 },
                                            if selected || resp.hovered() {
                                                p.accent
                                            } else {
                                                p.border_strong
                                            },
                                        ),
                                        StrokeKind::Inside,
                                    );
                                    if state.allow_background_pick
                                        && (resp.secondary_clicked()
                                            || (resp.clicked() && alt_down))
                                    {
                                        bg_pick = Some(rgb);
                                    } else if resp.clicked() {
                                        state.selected_custom = Some(i);
                                        state.set_rgb(rgb);
                                    }
                                }
                            });
                        }
                    });

                    if sharp_button(
                        ui,
                        s.picker_add_custom,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(grid_w, 24.0),
                    )
                    .clicked()
                    {
                        if let Some(slot) = state.selected_custom {
                            state.custom_colors[slot] = state.current_rgb;
                        } else {
                            // Shift right and insert at slot 0 like Patchy
                            for i in (1..16).rev() {
                                state.custom_colors[i] = state.custom_colors[i - 1];
                            }
                            state.custom_colors[0] = state.current_rgb;
                            state.selected_custom = Some(0);
                        }
                    }
                });

                // =============================================================
                // Right Column: Square / Wheel / Sliders Tabs + Numeric Footer
                // =============================================================
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    ui.set_max_width(right_w);
                    ui.spacing_mut().item_spacing.y = 8.0;

                    sharp_segmented_control(
                        ui,
                        &mut state.tab,
                        &[
                            (ColorPickerTab::Square, s.picker_tab_square),
                            (ColorPickerTab::Wheel, s.picker_tab_wheel),
                            (ColorPickerTab::Sliders, s.picker_tab_sliders),
                        ],
                        24.0,
                    );

                    // Active Picker View (fixed comfortable height = 166px)
                    let view_h = 166.0;
                    Frame::NONE
                        .fill(p.bg_surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(Margin::symmetric(8, 8))
                        .show(ui, |ui| {
                            let inner_w = (right_w - 18.0).max(180.0).floor();
                            ui.set_width(inner_w);
                            ui.set_max_width(inner_w);
                            ui.set_min_height(view_h - 18.0);
                            match state.tab {
                                ColorPickerTab::Square => {
                                    if let Some(pick) =
                                        color_cube_picker(ui, state.current_rgb, 150.0)
                                    {
                                        if pick.target == ColorPickTarget::Background
                                            && state.allow_background_pick
                                        {
                                            bg_pick = Some(pick.rgb);
                                        } else {
                                            state.set_rgb(pick.rgb);
                                        }
                                    }
                                }
                                ColorPickerTab::Wheel => {
                                    if let Some(pick) = render_color_wheel(
                                        ui,
                                        state.hue,
                                        state.sat,
                                        state.val,
                                        150.0,
                                        state.allow_background_pick,
                                        &mut state.wheel_drag,
                                    ) {
                                        match pick {
                                            WheelPick::FgHsv(h, sv_s, sv_v) => {
                                                state.set_hsv(h, sv_s, sv_v);
                                            }
                                            WheelPick::BgRgb(rgb) => {
                                                bg_pick = Some(rgb);
                                            }
                                        }
                                    }
                                }
                                ColorPickerTab::Sliders => {
                                    ui.spacing_mut().item_spacing.y = 5.0;
                                    let mut h_deg = (state.hue * 360.0).round();
                                    let mut s_pct = (state.sat * 100.0).round();
                                    let mut v_pct = (state.val * 100.0).round();
                                    let pure = hsv_to_rgb(state.hue, 1.0, 1.0);
                                    let gray = hsv_to_rgb(state.hue, 0.0, state.val);
                                    let full_s = hsv_to_rgb(state.hue, 1.0, state.val);
                                    let full_v = hsv_to_rgb(state.hue, state.sat, 1.0);
                                    let mut hsv_ch = false;
                                    hsv_ch |= color_channel_slider(
                                        ui,
                                        "H",
                                        &mut h_deg,
                                        359.0,
                                        "°",
                                        Color32::from_rgb(255, 48, 48),
                                        Color32::from_rgb(pure[0], pure[1], pure[2]),
                                    );
                                    hsv_ch |= color_channel_slider(
                                        ui,
                                        "S",
                                        &mut s_pct,
                                        100.0,
                                        "%",
                                        Color32::from_rgb(gray[0], gray[1], gray[2]),
                                        Color32::from_rgb(full_s[0], full_s[1], full_s[2]),
                                    );
                                    hsv_ch |= color_channel_slider(
                                        ui,
                                        "V",
                                        &mut v_pct,
                                        100.0,
                                        "%",
                                        Color32::BLACK,
                                        Color32::from_rgb(full_v[0], full_v[1], full_v[2]),
                                    );
                                    if hsv_ch {
                                        state.set_hsv(h_deg / 360.0, s_pct / 100.0, v_pct / 100.0);
                                    }

                                    ui.add_space(4.0);
                                    let mut r = state.current_rgb[0] as f32;
                                    let mut g = state.current_rgb[1] as f32;
                                    let mut b = state.current_rgb[2] as f32;
                                    let mut rgb_ch = false;
                                    rgb_ch |= color_channel_slider(
                                        ui,
                                        "R",
                                        &mut r,
                                        255.0,
                                        "",
                                        Color32::from_rgb(0, g as u8, b as u8),
                                        Color32::from_rgb(255, g as u8, b as u8),
                                    );
                                    rgb_ch |= color_channel_slider(
                                        ui,
                                        "G",
                                        &mut g,
                                        255.0,
                                        "",
                                        Color32::from_rgb(r as u8, 0, b as u8),
                                        Color32::from_rgb(r as u8, 255, b as u8),
                                    );
                                    rgb_ch |= color_channel_slider(
                                        ui,
                                        "B",
                                        &mut b,
                                        255.0,
                                        "",
                                        Color32::from_rgb(r as u8, g as u8, 0),
                                        Color32::from_rgb(r as u8, g as u8, 255),
                                    );
                                    if rgb_ch {
                                        state.set_rgb([r as u8, g as u8, b as u8]);
                                    }
                                }
                            }
                        });

                    // Shared Footer: New/Original Preview + HSV | RGB | CMYK + HTML
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        // New / Original stacked preview
                        let preview_w = 56.0;
                        ui.vertical(|ui| {
                            ui.set_width(preview_w);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                egui::RichText::new(s.picker_new_label)
                                    .small()
                                    .color(p.text_muted),
                            );
                            let (pr, _) =
                                ui.allocate_exact_size(Vec2::new(preview_w, 60.0), Sense::hover());
                            let top_r = Rect::from_min_max(
                                pr.left_top(),
                                Pos2::new(pr.right(), pr.center().y),
                            );
                            let bot_r = Rect::from_min_max(
                                Pos2::new(pr.left(), pr.center().y),
                                pr.right_bottom(),
                            );
                            let [cr, cg, cb] = state.current_rgb;
                            let [ir, ig, ib] = state.initial_rgb;
                            ui.painter().rect_filled(
                                top_r,
                                CornerRadius::ZERO,
                                Color32::from_rgb(cr, cg, cb),
                            );
                            ui.painter().rect_filled(
                                bot_r,
                                CornerRadius::ZERO,
                                Color32::from_rgb(ir, ig, ib),
                            );
                            ui.painter().rect_stroke(
                                pr,
                                CornerRadius::ZERO,
                                Stroke::new(1.0, p.border_strong),
                                StrokeKind::Inside,
                            );
                            let bot_resp = ui
                                .interact(
                                    bot_r,
                                    ui.scope_id().with("picker_orig_reset"),
                                    Sense::click(),
                                )
                                .on_hover_text(s.picker_orig_label);
                            if bot_resp.clicked() {
                                state.set_rgb(state.initial_rgb);
                            }
                            ui.label(
                                egui::RichText::new(s.picker_orig_label)
                                    .small()
                                    .color(p.text_muted),
                            );
                        });

                        // 3 compact numeric blocks: HSV | RGB | CMYK
                        let blocks_w = (right_w - preview_w - 8.0).max(180.0);
                        let col_w = ((blocks_w - 12.0) / 3.0).floor().max(56.0);
                        ui.vertical(|ui| {
                            ui.set_width(blocks_w);
                            ui.spacing_mut().item_spacing.y = 6.0;

                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;

                                // HSV
                                ui.vertical(|ui| {
                                    ui.set_width(col_w);
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    let mut h = (state.hue * 360.0).round();
                                    let mut sat = (state.sat * 100.0).round();
                                    let mut val = (state.val * 100.0).round();
                                    let mut ch = false;
                                    ch |= sharp_scrubber(ui, "H", &mut h, 0.0..=359.0, "°", col_w);
                                    ch |=
                                        sharp_scrubber(ui, "S", &mut sat, 0.0..=100.0, "%", col_w);
                                    ch |=
                                        sharp_scrubber(ui, "V", &mut val, 0.0..=100.0, "%", col_w);
                                    if ch {
                                        state.set_hsv(h / 360.0, sat / 100.0, val / 100.0);
                                    }
                                });

                                // RGB
                                ui.vertical(|ui| {
                                    ui.set_width(col_w);
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    let mut r = state.current_rgb[0] as f32;
                                    let mut g = state.current_rgb[1] as f32;
                                    let mut b = state.current_rgb[2] as f32;
                                    let mut ch = false;
                                    ch |= sharp_scrubber(ui, "R", &mut r, 0.0..=255.0, "", col_w);
                                    ch |= sharp_scrubber(ui, "G", &mut g, 0.0..=255.0, "", col_w);
                                    ch |= sharp_scrubber(ui, "B", &mut b, 0.0..=255.0, "", col_w);
                                    if ch {
                                        state.set_rgb([r as u8, g as u8, b as u8]);
                                    }
                                });

                                // CMYK
                                ui.vertical(|ui| {
                                    ui.set_width(col_w);
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    let [mut c, mut m, mut y, mut k] =
                                        picker_rgb_to_cmyk(state.current_rgb);
                                    let mut ch = false;
                                    ch |= sharp_scrubber(ui, "C", &mut c, 0.0..=100.0, "%", col_w);
                                    ch |= sharp_scrubber(ui, "M", &mut m, 0.0..=100.0, "%", col_w);
                                    ch |= sharp_scrubber(ui, "Y", &mut y, 0.0..=100.0, "%", col_w);
                                    ch |= sharp_scrubber(ui, "K", &mut k, 0.0..=100.0, "%", col_w);
                                    if ch {
                                        state.set_rgb(picker_cmyk_to_rgb(c, m, y, k));
                                    }
                                });
                            });

                            // HTML Hex row
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    egui::RichText::new(s.picker_html_label)
                                        .small()
                                        .color(p.text_secondary),
                                );
                                ui.label("#");
                                let hex_resp = sharp_text_input(
                                    ui,
                                    &mut state.hex_input,
                                    "RRGGBB",
                                    Vec2::new(84.0, 22.0),
                                );
                                if hex_resp.changed()
                                    && let Some(parsed) = parse_picker_hex(&state.hex_input)
                                {
                                    state.current_rgb = parsed;
                                    let (h, sv_s, sv_v) = rgb_to_hsv(parsed);
                                    if sv_s > 0.001 && sv_v > 0.001 {
                                        state.hue = h;
                                    }
                                    if sv_v > 0.001 {
                                        state.sat = sv_s;
                                    }
                                    state.val = sv_v;
                                }
                            });
                        });
                    });
                });
            });
        },
    );
    state.dialog = dialog_state;

    if state.current_rgb != before_rgb {
        out.live_rgb = Some(state.current_rgb);
    }
    out.background_pick = bg_pick;

    if dlg.ok {
        out.accepted = Some(state.current_rgb);
        *open = false;
    } else if dlg.cancel {
        out.cancelled = true;
        *open = false;
    }
    out
}

enum WheelPick {
    FgHsv(f32, f32, f32),
    BgRgb([u8; 3]),
}

fn render_color_wheel(
    ui: &mut Ui,
    hue: f32,
    sat: f32,
    val: f32,
    size: f32,
    allow_bg_pick: bool,
    drag_state: &mut Option<(WheelDragPart, ColorPickTarget)>,
) -> Option<WheelPick> {
    let p = sharp_palette(ui.ctx());
    let mut result = None;

    let avail_w = ui.available_width();
    let (outer, _) = ui.allocate_exact_size(Vec2::new(avail_w, size), Sense::hover());
    let wheel_rect = Rect::from_center_size(outer.center(), Vec2::splat(size));
    let center = wheel_rect.center();
    let outer_r = size * 0.5;
    let ring_w = 18.0;
    let inner_r = (outer_r - ring_w).max(20.0);
    let sq_half = (inner_r * std::f32::consts::FRAC_1_SQRT_2 - 2.0).max(16.0);
    let sq_rect = Rect::from_center_size(center, Vec2::splat(sq_half * 2.0));

    // Cached Hue Ring texture
    let ring_tex = get_or_build_wheel_ring_texture(ui.ctx());
    ui.painter().image(
        ring_tex.id(),
        wheel_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    // Inner SV square (using a cached 64×64 texture per hue degree)
    let hue_deg = (hue * 360.0).round() as u16 % 360;
    let sv_tex = get_or_build_wheel_sv_texture(ui.ctx(), hue_deg);
    ui.painter().image(
        sv_tex.id(),
        sq_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    ui.painter().rect_stroke(
        sq_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    // Interaction
    let resp = ui.interact(
        wheel_rect,
        ui.scope_id().with("patchy_color_wheel"),
        Sense::click_and_drag(),
    );
    let alt_down = ui.ctx().input(|i| i.modifiers.alt);
    let secondary_down = ui.ctx().input(|i| i.pointer.secondary_down());

    let pressed = resp.clicked()
        || resp.secondary_clicked()
        || resp.drag_started()
        || resp.drag_started_by(egui::PointerButton::Secondary);
    if pressed && let Some(pos) = resp.interact_pointer_pos() {
        let target = if allow_bg_pick && (alt_down || secondary_down || resp.secondary_clicked()) {
            ColorPickTarget::Background
        } else {
            ColorPickTarget::Foreground
        };
        let dist = pos.distance(center);
        if sq_rect.contains(pos) {
            *drag_state = Some((WheelDragPart::Square, target));
        } else if dist >= inner_r - 2.0 && dist <= outer_r + 2.0 {
            *drag_state = Some((WheelDragPart::Ring, target));
        } else {
            *drag_state = None;
        }
    }

    let active = pressed || resp.dragged() || resp.dragged_by(egui::PointerButton::Secondary);
    if active
        && let Some((part, target)) = *drag_state
        && let Some(pos) = resp.interact_pointer_pos()
    {
        match part {
            WheelDragPart::Ring => {
                let ang = (pos.y - center.y).atan2(pos.x - center.x);
                let next_h = (ang / std::f32::consts::TAU).rem_euclid(1.0);
                result = Some(match target {
                    ColorPickTarget::Foreground => WheelPick::FgHsv(next_h, sat, val),
                    ColorPickTarget::Background => WheelPick::BgRgb(hsv_to_rgb(next_h, 1.0, 1.0)),
                });
            }
            WheelDragPart::Square => {
                let next_s = ((pos.x - sq_rect.left()) / sq_rect.width()).clamp(0.0, 1.0);
                let next_v = (1.0 - (pos.y - sq_rect.top()) / sq_rect.height()).clamp(0.0, 1.0);
                result = Some(match target {
                    ColorPickTarget::Foreground => WheelPick::FgHsv(hue, next_s, next_v),
                    ColorPickTarget::Background => {
                        WheelPick::BgRgb(hsv_to_rgb(hue, next_s, next_v))
                    }
                });
            }
        }
    }
    if resp.drag_stopped() {
        *drag_state = None;
    }

    // Hue ring marker
    let ang = hue * std::f32::consts::TAU;
    let mid_r = (inner_r + outer_r) * 0.5;
    let ring_pt = Pos2::new(center.x + ang.cos() * mid_r, center.y + ang.sin() * mid_r);
    ui.painter()
        .circle_stroke(ring_pt, 5.5, Stroke::new(2.0, Color32::BLACK));
    ui.painter()
        .circle_stroke(ring_pt, 4.5, Stroke::new(1.5, Color32::WHITE));

    // SV square crosshair
    let sv_pt = Pos2::new(
        sq_rect.left() + sat.clamp(0.0, 1.0) * sq_rect.width(),
        sq_rect.top() + (1.0 - val.clamp(0.0, 1.0)) * sq_rect.height(),
    );
    let mark = Rect::from_center_size(sv_pt, Vec2::splat(8.0));
    ui.painter().rect_stroke(
        mark,
        CornerRadius::ZERO,
        Stroke::new(2.0, Color32::BLACK),
        StrokeKind::Outside,
    );
    ui.painter().rect_stroke(
        mark,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::WHITE),
        StrokeKind::Inside,
    );

    result
}

fn get_or_build_wheel_ring_texture(ctx: &Context) -> TextureHandle {
    let key = Id::unique("patchy_wheel_ring_tex_v1");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let sz = 192usize;
    let mut pixels = vec![Color32::TRANSPARENT; sz * sz];
    let half = sz as f32 * 0.5;
    let outer_r = half - 1.0;
    let inner_r = outer_r - (18.0 / 150.0) * sz as f32;
    for y in 0..sz {
        for x in 0..sz {
            let dx = x as f32 + 0.5 - half;
            let dy = y as f32 + 0.5 - half;
            let r = (dx * dx + dy * dy).sqrt();
            if r >= inner_r - 1.0 && r <= outer_r + 1.0 {
                let alpha_in = (r - (inner_r - 1.0)).clamp(0.0, 1.0);
                let alpha_out = ((outer_r + 1.0) - r).clamp(0.0, 1.0);
                let a = (alpha_in.min(alpha_out) * 255.0).round() as u8;
                let h = (dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0);
                let [cr, cg, cb] = hsv_to_rgb(h, 1.0, 1.0);
                pixels[y * sz + x] = Color32::from_rgba_unmultiplied(cr, cg, cb, a);
            }
        }
    }
    let img = ColorImage {
        size: [sz, sz],
        source_size: Vec2::splat(sz as f32),
        pixels,
    };
    let tex = ctx.load_texture("patchy-wheel-ring", img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn get_or_build_wheel_sv_texture(ctx: &Context, hue_deg: u16) -> TextureHandle {
    let key = Id::unique(("patchy_wheel_sv_tex", hue_deg));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let w = 64usize;
    let h = 64usize;
    let mut pixels = Vec::with_capacity(w * h);
    let hue = hue_deg as f32 / 360.0;
    for y in 0..h {
        let v = 1.0 - y as f32 / (h - 1) as f32;
        for x in 0..w {
            let s = x as f32 / (w - 1) as f32;
            let [r, g, b] = hsv_to_rgb(hue, s, v);
            pixels.push(Color32::from_rgb(r, g, b));
        }
    }
    let img = ColorImage {
        size: [w, h],
        source_size: Vec2::new(w as f32, h as f32),
        pixels,
    };
    let tex = ctx.load_texture(
        format!("patchy-wheel-sv-{hue_deg}"),
        img,
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn picker_rgb_to_cmyk(rgb: [u8; 3]) -> [f32; 4] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 0.9999 {
        return [0.0, 0.0, 0.0, 100.0];
    }
    let inv = 1.0 - k;
    [
        ((1.0 - r - k) / inv * 100.0).round().clamp(0.0, 100.0),
        ((1.0 - g - k) / inv * 100.0).round().clamp(0.0, 100.0),
        ((1.0 - b - k) / inv * 100.0).round().clamp(0.0, 100.0),
        (k * 100.0).round().clamp(0.0, 100.0),
    ]
}

fn picker_cmyk_to_rgb(c_pct: f32, m_pct: f32, y_pct: f32, k_pct: f32) -> [u8; 3] {
    let c = (c_pct / 100.0).clamp(0.0, 1.0);
    let m = (m_pct / 100.0).clamp(0.0, 1.0);
    let y = (y_pct / 100.0).clamp(0.0, 1.0);
    let k = (k_pct / 100.0).clamp(0.0, 1.0);
    [
        ((1.0 - c) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((1.0 - m) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((1.0 - y) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

pub fn parse_picker_hex(raw: &str) -> Option<[u8; 3]> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() == 3 {
        let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
        return Some([r, g, b]);
    }
    if s.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        return Some([r, g, b]);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_hex_and_cmyk_round_trip() {
        assert_eq!(parse_picker_hex("#F80"), Some([0xFF, 0x88, 0x00]));
        assert_eq!(parse_picker_hex("22242A"), Some([0x22, 0x24, 0x2A]));
        assert_eq!(parse_picker_hex("invalid"), None);

        let rgb = [63, 106, 178];
        let [c, m, y, k] = picker_rgb_to_cmyk(rgb);
        let back = picker_cmyk_to_rgb(c, m, y, k);
        assert!((back[0] as i16 - rgb[0] as i16).abs() <= 2);
        assert!((back[1] as i16 - rgb[1] as i16).abs() <= 2);
        assert!((back[2] as i16 - rgb[2] as i16).abs() <= 2);
    }
}
