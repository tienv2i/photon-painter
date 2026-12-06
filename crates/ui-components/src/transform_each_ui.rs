//! Tier 2 `Transform Each & Clone` modal dialog (`State + Outcome`, 0% `painter-core` / `fw-*`).

use egui::{Context, Vec2};

use crate::button::{ButtonVariant, sharp_button, sharp_icon_button};
use crate::chrome::{sharp_scrubber, sharp_titled_section};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox,
    sharp_modal_dialog_with_left_footer,
};
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::size_ui::{UiAnchor3x3, anchor_3x3_grid};

/// Pure UI state for the `Transform Each & Clone` dialog.
#[derive(Debug, Clone)]
pub struct TransformEachDialogState {
    pub open: bool,
    pub dialog: SharpDialogState,
    pub scale_x_pct: f32,
    pub scale_y_pct: f32,
    pub aspect_lock: bool,
    pub move_x: f32,
    pub move_y: f32,
    pub angle_deg: f32,
    pub skew_x_deg: f32,
    pub skew_y_deg: f32,
    pub reflect_x: bool,
    pub reflect_y: bool,
    pub anchor: UiAnchor3x3,
    pub per_object_origin: bool,
    pub copies: u32,
    pub random: bool,
    pub random_seed: u64,
    pub scale_stroke: bool,
    pub live_preview: bool,
}

impl Default for TransformEachDialogState {
    fn default() -> Self {
        Self {
            open: false,
            dialog: SharpDialogState::new(Vec2::new(430.0, 560.0), Vec2::new(360.0, 420.0)),
            scale_x_pct: 100.0,
            scale_y_pct: 100.0,
            aspect_lock: true,
            move_x: 0.0,
            move_y: 0.0,
            angle_deg: 0.0,
            skew_x_deg: 0.0,
            skew_y_deg: 0.0,
            reflect_x: false,
            reflect_y: false,
            anchor: UiAnchor3x3::Center,
            per_object_origin: true,
            copies: 0,
            random: false,
            random_seed: 1,
            scale_stroke: true,
            live_preview: true,
        }
    }
}

impl TransformEachDialogState {
    pub fn reset_values(&mut self) {
        self.scale_x_pct = 100.0;
        self.scale_y_pct = 100.0;
        self.aspect_lock = true;
        self.move_x = 0.0;
        self.move_y = 0.0;
        self.angle_deg = 0.0;
        self.skew_x_deg = 0.0;
        self.skew_y_deg = 0.0;
        self.reflect_x = false;
        self.reflect_y = false;
        self.anchor = UiAnchor3x3::Center;
        self.per_object_origin = true;
        self.copies = 0;
        self.random = false;
        self.random_seed = 1;
        self.scale_stroke = true;
    }
}

/// Outcome returned each frame by [`show_transform_each_dialog`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransformEachOutcome {
    pub preview_changed: bool,
    pub apply: bool,
    pub copy_once: bool,
    pub cancel: bool,
}

/// Render the Tier 2 `Transform Each & Clone` modal dialog with `dim_backdrop: false` so Live
/// Preview on the canvas stays true-color.
pub fn show_transform_each_dialog(
    ctx: &Context,
    state: &mut TransformEachDialogState,
    s: &Strings,
) -> TransformEachOutcome {
    let mut out = TransformEachOutcome::default();
    if !state.open {
        return out;
    }

    let spec = SharpDialogSpec {
        id: "transform_each_dialog",
        title: s.te_title,
        ok_label: s.apply_action,
        cancel_label: s.dialog_cancel,
        reset_label: Some(s.btn_reset),
        live_preview_label: None,
        dim_backdrop: false,
    };

    let mut changed = false;
    let mut footer_changed = false;
    let mut copy_once_clicked = false;
    let mut reset_clicked = false;
    let dlg_out = sharp_modal_dialog_with_left_footer(
        ctx,
        &mut state.dialog,
        &spec,
        |ui| {
            sharp_titled_section(
                ui,
                s.te_section_scale_move,
                Some(PainterIcon::Transform),
                |ui| {
                    setting_row(ui, s.te_scale_h, |ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let w = (ui.available_width() - 28.0).max(80.0);
                            if sharp_scrubber(ui, "", &mut state.scale_x_pct, 1.0..=1000.0, "%", w)
                            {
                                if state.aspect_lock {
                                    state.scale_y_pct = state.scale_x_pct;
                                }
                                changed = true;
                            }
                            if sharp_icon_button(
                                ui,
                                PainterIcon::LinkChain,
                                Vec2::new(22.0, 22.0),
                                state.aspect_lock,
                                s.tip_transform_aspect,
                            )
                            .clicked()
                            {
                                state.aspect_lock = !state.aspect_lock;
                                if state.aspect_lock {
                                    state.scale_y_pct = state.scale_x_pct;
                                    changed = true;
                                }
                            }
                        });
                    });
                    setting_row(ui, s.te_scale_v, |ui| {
                        let w = ui.available_width();
                        if sharp_scrubber(ui, "", &mut state.scale_y_pct, 1.0..=1000.0, "%", w) {
                            if state.aspect_lock {
                                state.scale_x_pct = state.scale_y_pct;
                            }
                            changed = true;
                        }
                    });
                    setting_row(ui, s.te_move_h, |ui| {
                        let w = ui.available_width();
                        if sharp_scrubber(ui, "", &mut state.move_x, -4096.0..=4096.0, "px", w) {
                            changed = true;
                        }
                    });
                    setting_row(ui, s.te_move_v, |ui| {
                        let w = ui.available_width();
                        if sharp_scrubber(ui, "", &mut state.move_y, -4096.0..=4096.0, "px", w) {
                            changed = true;
                        }
                    });
                },
            );

            ui.add_space(8.0);
            sharp_titled_section(
                ui,
                s.te_section_rotate_skew,
                Some(PainterIcon::RotateClockwise),
                |ui| {
                    setting_row(ui, s.te_angle, |ui| {
                        let w = ui.available_width();
                        if sharp_scrubber(ui, "", &mut state.angle_deg, -360.0..=360.0, "°", w) {
                            changed = true;
                        }
                    });
                    setting_row(ui, s.te_skew_x, |ui| {
                        let w = ui.available_width();
                        if sharp_scrubber(ui, "", &mut state.skew_x_deg, -80.0..=80.0, "°", w) {
                            changed = true;
                        }
                    });
                    setting_row(ui, s.te_skew_y, |ui| {
                        let w = ui.available_width();
                        if sharp_scrubber(ui, "", &mut state.skew_y_deg, -80.0..=80.0, "°", w) {
                            changed = true;
                        }
                    });
                    setting_row(ui, "", |ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if sharp_checkbox(ui, &mut state.reflect_x, s.te_reflect_x).changed() {
                                changed = true;
                            }
                            ui.add_space(12.0);
                            if sharp_checkbox(ui, &mut state.reflect_y, s.te_reflect_y).changed() {
                                changed = true;
                            }
                        });
                    });
                },
            );

            ui.add_space(8.0);
            sharp_titled_section(ui, s.te_section_options, Some(PainterIcon::Layers), |ui| {
                if anchor_3x3_grid(ui, s.size_anchor, &mut state.anchor) {
                    changed = true;
                }
                ui.add_space(4.0);
                setting_row(ui, s.te_copies, |ui| {
                    let w = ui.available_width();
                    let mut c_f = state.copies as f32;
                    if sharp_scrubber(ui, "", &mut c_f, 0.0..=100.0, "", w) {
                        state.copies = c_f.round().clamp(0.0, 100.0) as u32;
                        changed = true;
                    }
                });
                setting_row(ui, "", |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if sharp_checkbox(ui, &mut state.per_object_origin, s.te_per_object)
                            .changed()
                        {
                            changed = true;
                        }
                        ui.add_space(10.0);
                        if sharp_checkbox(ui, &mut state.scale_stroke, s.te_scale_stroke).changed()
                        {
                            changed = true;
                        }
                    });
                });
                setting_row(ui, s.te_random, |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if sharp_checkbox(ui, &mut state.random, "").changed() {
                            changed = true;
                        }
                        if state.random {
                            ui.add_space(6.0);
                            let mut seed_f = (state.random_seed % 9999) as f32;
                            let w = (ui.available_width() - 28.0).max(60.0);
                            if sharp_scrubber(ui, s.te_seed, &mut seed_f, 1.0..=9999.0, "", w) {
                                state.random_seed = seed_f.round().clamp(1.0, 9999.0) as u64;
                                changed = true;
                            }
                            if sharp_icon_button(
                                ui,
                                PainterIcon::RotateClockwise,
                                Vec2::new(22.0, 22.0),
                                false,
                                s.te_seed,
                            )
                            .clicked()
                            {
                                state.random_seed = (state
                                    .random_seed
                                    .wrapping_mul(1664525)
                                    .wrapping_add(1013904223)
                                    % 9998)
                                    + 1;
                                changed = true;
                            }
                        }
                    });
                });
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
            ui.add_space(4.0);
            if sharp_button(
                ui,
                s.te_copy_once,
                Some(PainterIcon::Layers),
                ButtonVariant::Secondary,
                Vec2::new(92.0, 26.0),
            )
            .on_hover_text(s.te_copy_once)
            .clicked()
            {
                copy_once_clicked = true;
            }
        },
    );

    changed |= footer_changed;
    if dlg_out.reset || reset_clicked {
        state.reset_values();
        changed = true;
    }
    if copy_once_clicked {
        out.copy_once = true;
    } else if dlg_out.ok {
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
    fn transform_each_dialog_renders_and_resets_cleanly() {
        let mut st = TransformEachDialogState {
            open: true,
            copies: 5,
            angle_deg: 30.0,
            ..Default::default()
        };
        let ctx = Context::default();
        let s = Strings::EN;
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            let out = show_transform_each_dialog(ui.ctx(), &mut st, &s);
            assert!(!out.apply);
            assert!(!out.cancel);
        });
        full.textures_delta.clear();
        st.reset_values();
        assert_eq!(st.copies, 0);
        assert!((st.angle_deg - 0.0).abs() < 1e-6);
        assert_eq!(st.anchor, UiAnchor3x3::Center);
    }
}
