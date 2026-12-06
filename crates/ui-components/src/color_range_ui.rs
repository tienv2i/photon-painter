//! Tier 2 `Select -> Color Range...` Modal Dialog
//! (`0%` `painter-core` / `fw-*` dependencies, strictly following `docs/UI_GUIDELINES.md`).

use egui::{Color32, CornerRadius, Sense, Stroke, StrokeKind, Vec2};

use crate::button::{ButtonVariant, sharp_button};
use crate::chrome::{sharp_scrubber, sharp_titled_section};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox,
    sharp_modal_dialog_with_left_footer,
};
use crate::icons::PainterIcon;
use crate::theme::sharp_palette;

const DIALOG_STATE_ID: &str = "painter_color_range_dialog_state";

/// Persistent Tier 2 state for the `Color Range` modal dialog.
#[derive(Debug, Clone)]
pub struct ColorRangeDialogState {
    pub open: bool,
    pub target_rgb: [u8; 3],
    pub fuzziness: f32,
    pub localized: bool,
    pub range_radius: f32,
    pub invert: bool,
    pub preview: bool,
    pub dirty: bool,
}

impl Default for ColorRangeDialogState {
    fn default() -> Self {
        Self {
            open: false,
            target_rgb: [255, 255, 255],
            fuzziness: 40.0,
            localized: false,
            range_radius: 200.0,
            invert: false,
            preview: true,
            dirty: false,
        }
    }
}

impl ColorRangeDialogState {
    /// Open the dialog targeting `rgb` and mark the preview state dirty.
    pub fn open_with_color(&mut self, rgb: [u8; 3]) {
        self.open = true;
        self.target_rgb = rgb;
        self.dirty = true;
    }

    /// Restore default selection parameters while keeping the sampled target color.
    pub fn reset_defaults(&mut self) {
        self.fuzziness = 40.0;
        self.localized = false;
        self.range_radius = 200.0;
        self.invert = false;
        self.dirty = true;
    }
}

/// Outcome returned each frame by [`show_color_range_dialog`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ColorRangeDialogOutcome {
    pub apply: bool,
    pub cancel: bool,
    pub reset: bool,
    pub changed: bool,
}

/// Self-contained labels for [`show_color_range_dialog`].
#[derive(Debug, Clone, Copy)]
pub struct ColorRangeLabels<'a> {
    pub title: &'a str,
    pub fuzziness: &'a str,
    pub localized: &'a str,
    pub range: &'a str,
    pub invert: &'a str,
    pub sample_hint: &'a str,
    pub preview: &'a str,
    pub reset: &'a str,
    pub cancel: &'a str,
    pub apply: &'a str,
}

impl Default for ColorRangeLabels<'static> {
    fn default() -> Self {
        Self {
            title: "Color Range",
            fuzziness: "Fuzziness",
            localized: "Localized",
            range: "Range",
            invert: "Invert",
            sample_hint: "Click on the canvas to sample a target color",
            preview: "Preview",
            reset: "Reset",
            cancel: "Cancel",
            apply: "Apply",
        }
    }
}

/// Render the `Select -> Color Range...` sharp modal dialog (`dim_backdrop: false` for live
/// canvas preview and color sampling).
pub fn show_color_range_dialog(
    ctx: &egui::Context,
    state: &mut ColorRangeDialogState,
    labels: &ColorRangeLabels<'_>,
) -> ColorRangeDialogOutcome {
    let dialog_id = egui::Id::NULL.with(DIALOG_STATE_ID);
    if !state.open {
        ctx.data_mut(|d| d.remove::<SharpDialogState>(dialog_id));
        return ColorRangeDialogOutcome::default();
    }

    let mut dialog_state = ctx
        .data_mut(|d| d.get_temp::<SharpDialogState>(dialog_id))
        .unwrap_or_else(|| {
            let mut st = SharpDialogState::new(Vec2::new(340.0, 260.0), Vec2::new(320.0, 220.0));
            st.request_auto_fit();
            st
        });

    let spec = SharpDialogSpec {
        id: "painter_color_range_dialog",
        title: labels.title,
        ok_label: labels.apply,
        cancel_label: labels.cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };

    let mut outcome = ColorRangeDialogOutcome::default();
    let mut preview_toggled = false;
    let mut reset_clicked = false;

    let modal_out = sharp_modal_dialog_with_left_footer(
        ctx,
        &mut dialog_state,
        &spec,
        |ui| {
            let p = sharp_palette(ui.ctx());
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

            sharp_titled_section(ui, labels.title, Some(PainterIcon::Eyedropper), |ui| {
                let [r, g, b] = state.target_rgb;
                let hex = format!("#{r:02X}{g:02X}{b:02X}");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (swatch_rect, swatch_resp) =
                        ui.allocate_exact_size(Vec2::new(24.0, 18.0), Sense::hover());
                    ui.painter().rect_filled(
                        swatch_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(r, g, b),
                    );
                    ui.painter().rect_stroke(
                        swatch_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.border_strong),
                        StrokeKind::Inside,
                    );
                    let hex_resp =
                        ui.label(egui::RichText::new(hex).monospace().color(p.text_primary));
                    swatch_resp.on_hover_text(labels.sample_hint);
                    hex_resp.on_hover_text(labels.sample_hint);
                });

                setting_row(ui, labels.fuzziness, |ui| {
                    let w = ui.available_width().max(80.0);
                    if sharp_scrubber(ui, "", &mut state.fuzziness, 0.0..=200.0, "", w) {
                        outcome.changed = true;
                        state.dirty = true;
                    }
                });

                setting_row(ui, labels.localized, |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if sharp_checkbox(ui, &mut state.localized, "")
                            .on_hover_text(labels.localized)
                            .changed()
                        {
                            outcome.changed = true;
                            state.dirty = true;
                        }
                    });
                });

                ui.add_enabled_ui(state.localized, |ui| {
                    setting_row(ui, labels.range, |ui| {
                        let w = ui.available_width().max(80.0);
                        if sharp_scrubber(ui, "", &mut state.range_radius, 10.0..=2000.0, " px", w)
                        {
                            outcome.changed = true;
                            state.dirty = true;
                        }
                    });
                });

                setting_row(ui, labels.invert, |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if sharp_checkbox(ui, &mut state.invert, "")
                            .on_hover_text(labels.invert)
                            .changed()
                        {
                            outcome.changed = true;
                            state.dirty = true;
                        }
                    });
                });
            });
        },
        |ui| {
            if sharp_checkbox(ui, &mut state.preview, labels.preview)
                .on_hover_text(labels.preview)
                .changed()
            {
                preview_toggled = true;
            }
            ui.add_space(4.0);
            if sharp_button(
                ui,
                labels.reset,
                None,
                ButtonVariant::Secondary,
                Vec2::new(72.0, 26.0),
            )
            .on_hover_text(labels.reset)
            .clicked()
            {
                reset_clicked = true;
            }
        },
    );

    if preview_toggled {
        outcome.changed = true;
        state.dirty = true;
    }
    if reset_clicked {
        state.reset_defaults();
        dialog_state.request_auto_fit();
        outcome.reset = true;
        outcome.changed = true;
    }
    if modal_out.ok {
        outcome.apply = true;
        state.open = false;
    } else if modal_out.cancel {
        outcome.cancel = true;
        state.open = false;
    }

    ctx.data_mut(|d| {
        if state.open {
            d.insert_temp(dialog_id, dialog_state);
        } else {
            d.remove::<SharpDialogState>(dialog_id);
        }
    });

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_open_and_reset_defaults_behave_as_expected() {
        let mut state = ColorRangeDialogState::default();
        assert!(!state.open);
        assert_eq!(state.target_rgb, [255, 255, 255]);
        assert_eq!(state.fuzziness, 40.0);
        assert!(!state.localized);
        assert_eq!(state.range_radius, 200.0);
        assert!(!state.invert);
        assert!(state.preview);
        assert!(!state.dirty);

        state.open_with_color([18, 120, 240]);
        assert!(state.open);
        assert_eq!(state.target_rgb, [18, 120, 240]);
        assert!(state.dirty);

        state.fuzziness = 95.0;
        state.localized = true;
        state.range_radius = 450.0;
        state.invert = true;
        state.dirty = false;

        state.reset_defaults();
        assert_eq!(state.target_rgb, [18, 120, 240]);
        assert_eq!(state.fuzziness, 40.0);
        assert!(!state.localized);
        assert_eq!(state.range_radius, 200.0);
        assert!(!state.invert);
        assert!(state.dirty);
    }

    #[test]
    fn closed_dialog_returns_default_outcome() {
        let ctx = egui::Context::default();
        let mut state = ColorRangeDialogState::default();
        let labels = ColorRangeLabels::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(800.0, 600.0),
            )),
            ..Default::default()
        };
        let mut out_opt = None;
        let mut output = ctx.run_ui(raw, |_| {
            out_opt = Some(show_color_range_dialog(&ctx, &mut state, &labels));
        });
        output.textures_delta.clear();
        let out = out_opt.expect("outcome produced");
        assert!(!out.apply);
        assert!(!out.cancel);
        assert!(!out.reset);
        assert!(!out.changed);
    }

    #[test]
    fn renders_open_dialog_without_panicking() {
        let ctx = egui::Context::default();
        let labels = ColorRangeLabels::default();
        let mut state = ColorRangeDialogState::default();
        state.open_with_color([64, 128, 255]);

        for localized in [false, true] {
            state.localized = localized;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1024.0, 768.0),
                )),
                ..Default::default()
            };
            let mut out_opt = None;
            let mut output = ctx.run_ui(raw, |_| {
                out_opt = Some(show_color_range_dialog(&ctx, &mut state, &labels));
            });
            output.textures_delta.clear();
            let out = out_opt.expect("dialog rendered");
            assert!(!out.apply);
            assert!(!out.cancel);
        }
    }
}
