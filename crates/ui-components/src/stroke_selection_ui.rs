//! Tier 2 `Edit -> Stroke Selection...` Modal Dialog
//! (`0%` `painter-core` / `fw-*` dependencies, strictly following `docs/UI_GUIDELINES.md`).

use egui::{Ui, Vec2};

use crate::button::{ButtonVariant, sharp_button};
use crate::chrome::{
    color_cube_picker, sharp_dropdown_tipped, sharp_scrubber, sharp_toggle_section,
};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox,
    sharp_modal_dialog_with_left_footer_enabled,
};
use crate::pattern_fill_ui::UiPatternEntry;

/// Drawing engine mode for the selection stroke pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiStrokeDrawMode {
    #[default]
    Line,
    CurrentBrush,
}

impl UiStrokeDrawMode {
    pub const ALL: [Self; 2] = [Self::Line, Self::CurrentBrush];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::CurrentBrush => "Current Brush",
        }
    }
}

/// Stroke placement relative to the selection boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiStrokePosition {
    Inside,
    #[default]
    Center,
    Outside,
}

impl UiStrokePosition {
    pub const ALL: [Self; 3] = [Self::Inside, Self::Center, Self::Outside];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Inside => "Inside",
            Self::Center => "Center",
            Self::Outside => "Outside",
        }
    }
}

/// Color source for the stroke pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiStrokeColorSource {
    #[default]
    Foreground,
    Background,
    Custom,
}

impl UiStrokeColorSource {
    pub const ALL: [Self; 3] = [Self::Foreground, Self::Background, Self::Custom];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Foreground => "Foreground",
            Self::Background => "Background",
            Self::Custom => "Custom",
        }
    }
}

/// Fill source for the interior selection fill pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiStrokeFillMode {
    #[default]
    Foreground,
    Background,
    Custom,
    Pattern,
}

impl UiStrokeFillMode {
    pub const ALL: [Self; 4] = [
        Self::Foreground,
        Self::Background,
        Self::Custom,
        Self::Pattern,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Foreground => "Foreground",
            Self::Background => "Background",
            Self::Custom => "Custom",
            Self::Pattern => "Pattern",
        }
    }
}

/// Tier 2 persistent state for the `Stroke Selection` modal dialog.
#[derive(Debug, Clone)]
pub struct StrokeSelectionDialogState {
    pub dialog: SharpDialogState,
    pub stroke_enabled: bool,
    pub draw_mode: UiStrokeDrawMode,
    pub position: UiStrokePosition,
    pub line_width: f32,
    pub color_source: UiStrokeColorSource,
    pub custom_stroke_color: [u8; 3],
    pub anti_alias: bool,
    pub stroke_opacity: f32,
    pub stroke_blend_mode_idx: usize,
    pub fill_enabled: bool,
    pub fill_mode: UiStrokeFillMode,
    pub custom_fill_color: [u8; 3],
    pub selected_pattern_id: String,
    pub fill_opacity: f32,
    pub fill_blend_mode_idx: usize,
    pub preview: bool,
}

impl StrokeSelectionDialogState {
    /// Open a fresh `Stroke Selection` dialog initialized with the current FG/BG colors and default pattern.
    pub fn open(fg: [u8; 3], bg: [u8; 3], default_pattern_id: String) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(380.0, 440.0), Vec2::new(340.0, 260.0));
        dialog.request_auto_fit();
        Self {
            dialog,
            stroke_enabled: true,
            draw_mode: UiStrokeDrawMode::Line,
            position: UiStrokePosition::Center,
            line_width: 4.0,
            color_source: UiStrokeColorSource::Foreground,
            custom_stroke_color: fg,
            anti_alias: true,
            stroke_opacity: 100.0,
            stroke_blend_mode_idx: 0,
            fill_enabled: false,
            fill_mode: UiStrokeFillMode::Foreground,
            custom_fill_color: bg,
            selected_pattern_id: default_pattern_id,
            fill_opacity: 100.0,
            fill_blend_mode_idx: 0,
            preview: true,
        }
    }

    /// Restore default stroke and fill parameters using the provided FG/BG colors.
    pub fn reset(&mut self, fg: [u8; 3], bg: [u8; 3]) {
        self.stroke_enabled = true;
        self.draw_mode = UiStrokeDrawMode::Line;
        self.position = UiStrokePosition::Center;
        self.line_width = 4.0;
        self.color_source = UiStrokeColorSource::Foreground;
        self.custom_stroke_color = fg;
        self.anti_alias = true;
        self.stroke_opacity = 100.0;
        self.stroke_blend_mode_idx = 0;
        self.fill_enabled = false;
        self.fill_mode = UiStrokeFillMode::Foreground;
        self.custom_fill_color = bg;
        self.fill_opacity = 100.0;
        self.fill_blend_mode_idx = 0;
        self.preview = true;
        self.dialog.request_auto_fit();
    }
}

/// Outcome returned each frame by [`show_stroke_selection_dialog`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StrokeSelectionOutcome {
    pub changed: bool,
    pub apply: bool,
    pub cancel: bool,
    pub reset: bool,
}

fn blend_mode_setting_row(
    ui: &mut Ui,
    id_salt: &str,
    idx: &mut usize,
    blend_mode_labels: &[&str],
    tooltip: &str,
) -> bool {
    if !blend_mode_labels.is_empty() && *idx >= blend_mode_labels.len() {
        *idx = 0;
    }
    let opts: Vec<(usize, &str)> = blend_mode_labels.iter().copied().enumerate().collect();
    let mut changed = false;
    setting_row(ui, "Blend Mode", |ui| {
        let w = ui.available_width().max(110.0);
        if sharp_dropdown_tipped(ui, id_salt, idx, &opts, w, tooltip) {
            changed = true;
        }
    });
    changed
}

/// Tier 2 `Edit -> Stroke Selection...` modal dialog with unobstructed canvas preview (`dim_backdrop: false`),
/// toggleable `Stroke` and `Fill` sections, and live-preview / reset footer controls.
pub fn show_stroke_selection_dialog(
    ctx: &egui::Context,
    dlg: &mut StrokeSelectionDialogState,
    patterns: &[UiPatternEntry],
    blend_mode_labels: &[&str],
) -> StrokeSelectionOutcome {
    let mut out = StrokeSelectionOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_stroke_selection_dialog",
        title: "Stroke Selection",
        ok_label: "Apply",
        cancel_label: "Cancel",
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };

    let can_apply = dlg.stroke_enabled || dlg.fill_enabled;
    let mut needs_refit = false;
    let mut preview_toggled = false;
    let mut reset_clicked = false;

    let modal_out = sharp_modal_dialog_with_left_footer_enabled(
        ctx,
        &mut dlg.dialog,
        &spec,
        can_apply,
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

            // 1. Stroke Section
            if sharp_toggle_section(ui, "Stroke", &mut dlg.stroke_enabled, |ui| {
                let draw_opts: Vec<(UiStrokeDrawMode, &str)> = UiStrokeDrawMode::ALL
                    .iter()
                    .map(|&m| (m, m.label()))
                    .collect();
                setting_row(ui, "Draw Mode", |ui| {
                    let w = ui.available_width().max(110.0);
                    if sharp_dropdown_tipped(
                        ui,
                        "stroke_sel_draw_mode_dd",
                        &mut dlg.draw_mode,
                        &draw_opts,
                        w,
                        "Render stroke as a crisp geometric line or along the active brush tip",
                    ) {
                        out.changed = true;
                        needs_refit = true;
                    }
                });

                let pos_opts: Vec<(UiStrokePosition, &str)> = UiStrokePosition::ALL
                    .iter()
                    .map(|&p| (p, p.label()))
                    .collect();
                setting_row(ui, "Position", |ui| {
                    let w = ui.available_width().max(110.0);
                    if sharp_dropdown_tipped(
                        ui,
                        "stroke_sel_position_dd",
                        &mut dlg.position,
                        &pos_opts,
                        w,
                        "Stroke alignment relative to the selection boundary",
                    ) {
                        out.changed = true;
                    }
                });

                if dlg.draw_mode == UiStrokeDrawMode::Line {
                    setting_row(ui, "Size", |ui| {
                        let w = ui.available_width().max(80.0);
                        if sharp_scrubber(ui, "", &mut dlg.line_width, 1.0..=200.0, " px", w) {
                            out.changed = true;
                        }
                    });
                }

                let color_opts: Vec<(UiStrokeColorSource, &str)> = UiStrokeColorSource::ALL
                    .iter()
                    .map(|&c| (c, c.label()))
                    .collect();
                setting_row(ui, "Color", |ui| {
                    let w = ui.available_width().max(110.0);
                    if sharp_dropdown_tipped(
                        ui,
                        "stroke_sel_color_src_dd",
                        &mut dlg.color_source,
                        &color_opts,
                        w,
                        "Color source for the stroke pass",
                    ) {
                        out.changed = true;
                        needs_refit = true;
                    }
                });

                if dlg.color_source == UiStrokeColorSource::Custom {
                    ui.push_id("stroke_custom_color", |ui| {
                        if let Some(pick) = color_cube_picker(ui, dlg.custom_stroke_color, 108.0) {
                            dlg.custom_stroke_color = pick.rgb;
                            out.changed = true;
                        }
                    });
                }

                setting_row(ui, "Anti-alias", |ui| {
                    if sharp_checkbox(ui, &mut dlg.anti_alias, "Smooth edges")
                        .on_hover_text("Smooth jagged edges along the selection stroke")
                        .changed()
                    {
                        out.changed = true;
                    }
                });

                setting_row(ui, "Opacity", |ui| {
                    let w = ui.available_width().max(80.0);
                    if sharp_scrubber(ui, "", &mut dlg.stroke_opacity, 0.0..=100.0, "%", w) {
                        out.changed = true;
                    }
                });

                if blend_mode_setting_row(
                    ui,
                    "stroke_sel_stroke_blend_dd",
                    &mut dlg.stroke_blend_mode_idx,
                    blend_mode_labels,
                    "Compositing blend mode for the stroke pass",
                ) {
                    out.changed = true;
                }
            }) {
                out.changed = true;
            }

            // 2. Fill Section
            if sharp_toggle_section(ui, "Fill", &mut dlg.fill_enabled, |ui| {
                let fill_opts: Vec<(UiStrokeFillMode, &str)> = UiStrokeFillMode::ALL
                    .iter()
                    .map(|&m| (m, m.label()))
                    .collect();
                setting_row(ui, "Source", |ui| {
                    let w = ui.available_width().max(110.0);
                    if sharp_dropdown_tipped(
                        ui,
                        "stroke_sel_fill_mode_dd",
                        &mut dlg.fill_mode,
                        &fill_opts,
                        w,
                        "Fill contents inside the selection boundary",
                    ) {
                        out.changed = true;
                        needs_refit = true;
                    }
                });

                match dlg.fill_mode {
                    UiStrokeFillMode::Custom => {
                        ui.push_id("fill_custom_color", |ui| {
                            if let Some(pick) = color_cube_picker(ui, dlg.custom_fill_color, 108.0)
                            {
                                dlg.custom_fill_color = pick.rgb;
                                out.changed = true;
                            }
                        });
                    }
                    UiStrokeFillMode::Pattern => {
                        if !patterns.iter().any(|pt| pt.id == dlg.selected_pattern_id)
                            && let Some(first) = patterns.first()
                        {
                            dlg.selected_pattern_id = first.id.clone();
                        }
                        let pat_opts: Vec<(usize, &str)> = patterns
                            .iter()
                            .enumerate()
                            .map(|(i, pt)| (i, pt.name.as_str()))
                            .collect();
                        let mut pat_idx = patterns
                            .iter()
                            .position(|pt| pt.id == dlg.selected_pattern_id)
                            .unwrap_or(0);
                        setting_row(ui, "Pattern", |ui| {
                            let w = ui.available_width().max(110.0);
                            if sharp_dropdown_tipped(
                                ui,
                                "stroke_sel_fill_pattern_dd",
                                &mut pat_idx,
                                &pat_opts,
                                w,
                                "Pattern tile used to fill the selection interior",
                            ) && let Some(chosen) = patterns.get(pat_idx)
                            {
                                dlg.selected_pattern_id = chosen.id.clone();
                                out.changed = true;
                            }
                        });
                    }
                    UiStrokeFillMode::Foreground | UiStrokeFillMode::Background => {}
                }

                setting_row(ui, "Opacity", |ui| {
                    let w = ui.available_width().max(80.0);
                    if sharp_scrubber(ui, "", &mut dlg.fill_opacity, 0.0..=100.0, "%", w) {
                        out.changed = true;
                    }
                });

                if blend_mode_setting_row(
                    ui,
                    "stroke_sel_fill_blend_dd",
                    &mut dlg.fill_blend_mode_idx,
                    blend_mode_labels,
                    "Compositing blend mode for the interior fill pass",
                ) {
                    out.changed = true;
                }
            }) {
                out.changed = true;
            }
        },
        |ui| {
            if sharp_checkbox(ui, &mut dlg.preview, "Preview")
                .on_hover_text("Toggle live preview on the active canvas")
                .changed()
            {
                preview_toggled = true;
            }
            ui.add_space(4.0);
            if sharp_button(
                ui,
                "Reset",
                None,
                ButtonVariant::Secondary,
                Vec2::new(72.0, 26.0),
            )
            .on_hover_text("Restore default Stroke & Fill settings")
            .clicked()
            {
                reset_clicked = true;
            }
        },
    );

    if preview_toggled {
        out.changed = true;
    }
    if reset_clicked {
        out.reset = true;
        needs_refit = true;
    }
    if needs_refit {
        dlg.dialog.request_auto_fit();
    }
    if modal_out.ok && can_apply {
        out.apply = true;
    } else if modal_out.cancel {
        out.cancel = true;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_and_reset_restore_defaults() {
        let mut dlg =
            StrokeSelectionDialogState::open([10, 20, 30], [200, 210, 220], "pat_1".into());
        assert!(dlg.stroke_enabled);
        assert!(!dlg.fill_enabled);
        assert_eq!(dlg.draw_mode, UiStrokeDrawMode::Line);
        assert_eq!(dlg.position, UiStrokePosition::Center);
        assert_eq!(dlg.line_width, 4.0);
        assert_eq!(dlg.custom_stroke_color, [10, 20, 30]);
        assert_eq!(dlg.custom_fill_color, [200, 210, 220]);
        assert!(dlg.preview);

        dlg.stroke_enabled = false;
        dlg.fill_enabled = true;
        dlg.draw_mode = UiStrokeDrawMode::CurrentBrush;
        dlg.line_width = 32.0;
        dlg.stroke_opacity = 50.0;
        dlg.fill_mode = UiStrokeFillMode::Pattern;
        dlg.preview = false;

        dlg.reset([1, 2, 3], [4, 5, 6]);
        assert!(dlg.stroke_enabled);
        assert!(!dlg.fill_enabled);
        assert_eq!(dlg.draw_mode, UiStrokeDrawMode::Line);
        assert_eq!(dlg.line_width, 4.0);
        assert_eq!(dlg.stroke_opacity, 100.0);
        assert_eq!(dlg.fill_mode, UiStrokeFillMode::Foreground);
        assert_eq!(dlg.custom_stroke_color, [1, 2, 3]);
        assert_eq!(dlg.custom_fill_color, [4, 5, 6]);
        assert_eq!(dlg.selected_pattern_id, "pat_1");
        assert!(dlg.preview);
    }

    #[test]
    fn renders_custom_and_pattern_sections_without_panicking() {
        let ctx = egui::Context::default();
        let mut dlg = StrokeSelectionDialogState::open([255, 0, 0], [0, 0, 255], "p1".into());
        dlg.color_source = UiStrokeColorSource::Custom;
        dlg.fill_enabled = true;
        dlg.fill_mode = UiStrokeFillMode::Pattern;
        let patterns = vec![UiPatternEntry {
            id: "p1".into(),
            name: "Checker".into(),
            width: 16,
            height: 16,
            builtin: true,
            preview_tex: None,
        }];
        let blends = ["Normal", "Multiply", "Screen"];
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1024.0, 768.0),
            )),
            ..Default::default()
        };
        let mut out_opt = None;
        let mut output = ctx.run_ui(raw, |_| {
            out_opt = Some(show_stroke_selection_dialog(
                &ctx, &mut dlg, &patterns, &blends,
            ));
        });
        output.textures_delta.clear();
        let out = out_opt.expect("dialog rendered");
        assert!(!out.apply);
        assert!(!out.cancel);
    }
}
