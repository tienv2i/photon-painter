//! Tier 2 Illustrator-style **Blend Options** modal dialog (`0%` `painter-core` / `fw-*`).
//!
//! Configures Spacing (`Smooth Color`, `Specified Steps`, `Specified Distance`),
//! Orientation (`Align to Page`, `Align to Path`), and Live Preview.

use egui::{Context, Vec2};

use crate::button::sharp_segmented_control;
use crate::chrome::{sharp_dropdown_tipped, sharp_scrubber, sharp_section_frame};
use crate::dialog::{SharpDialogSpec, SharpDialogState, setting_row, sharp_modal_dialog};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiBlendSpacingKind {
    SmoothColor,
    #[default]
    SpecifiedSteps,
    SpecifiedDistance,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiBlendOrientation {
    #[default]
    AlignToPage,
    AlignToPath,
}

#[derive(Debug, Clone)]
pub struct BlendOptionsDialogState {
    pub open: bool,
    pub spacing_kind: UiBlendSpacingKind,
    pub steps: u32,
    pub distance_px: f32,
    pub orientation: UiBlendOrientation,
    pub preview: bool,
    pub dialog: SharpDialogState,
}

impl Default for BlendOptionsDialogState {
    fn default() -> Self {
        Self {
            open: false,
            spacing_kind: UiBlendSpacingKind::SpecifiedSteps,
            steps: 8,
            distance_px: 16.0,
            orientation: UiBlendOrientation::AlignToPage,
            preview: true,
            dialog: SharpDialogState::new(Vec2::new(360.0, 232.0), Vec2::new(320.0, 210.0)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BlendOptionsOutcome {
    pub changed: bool,
    pub applied: bool,
    pub cancelled: bool,
}

pub fn show_blend_options_dialog(
    ctx: &Context,
    state: &mut BlendOptionsDialogState,
) -> BlendOptionsOutcome {
    let mut out = BlendOptionsOutcome::default();
    if !state.open {
        return out;
    }

    let spec = SharpDialogSpec {
        id: "blend_options_dialog",
        title: "Blend Options",
        ok_label: "OK",
        cancel_label: "Cancel",
        reset_label: None,
        live_preview_label: Some("Preview"),
        dim_backdrop: false,
    };

    let dlg_out = sharp_modal_dialog(
        ctx,
        &mut state.dialog,
        &spec,
        Some(&mut state.preview),
        |ui| {
            sharp_section_frame(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                setting_row(ui, "Spacing", |ui| {
                    let prev = state.spacing_kind;
                    let opts = [
                        (UiBlendSpacingKind::SmoothColor, "Smooth Color"),
                        (UiBlendSpacingKind::SpecifiedSteps, "Specified Steps"),
                        (UiBlendSpacingKind::SpecifiedDistance, "Specified Distance"),
                    ];
                    let w = ui.available_width().max(120.0);
                    sharp_dropdown_tipped(
                        ui,
                        "blend_spacing_kind_dd",
                        &mut state.spacing_kind,
                        &opts,
                        w,
                        "How intermediate steps are distributed along the Blend Spine",
                    );
                    if state.spacing_kind != prev {
                        out.changed = true;
                    }
                });

                match state.spacing_kind {
                    UiBlendSpacingKind::SmoothColor => {}
                    UiBlendSpacingKind::SpecifiedSteps => {
                        setting_row(ui, "Steps", |ui| {
                            let mut v = state.steps as f32;
                            let w = ui.available_width().max(100.0);
                            if sharp_scrubber(ui, "", &mut v, 1.0..=256.0, "", w) {
                                state.steps = v.round().clamp(1.0, 256.0) as u32;
                                out.changed = true;
                            }
                        });
                    }
                    UiBlendSpacingKind::SpecifiedDistance => {
                        setting_row(ui, "Distance", |ui| {
                            let w = ui.available_width().max(100.0);
                            if sharp_scrubber(ui, "", &mut state.distance_px, 1.0..=500.0, " px", w)
                            {
                                state.distance_px = state.distance_px.clamp(1.0, 500.0);
                                out.changed = true;
                            }
                        });
                    }
                }

                setting_row(ui, "Orientation", |ui| {
                    let opts = [
                        (UiBlendOrientation::AlignToPage, "Align to Page"),
                        (UiBlendOrientation::AlignToPath, "Align to Path"),
                    ];
                    if sharp_segmented_control(ui, &mut state.orientation, &opts, 24.0) {
                        out.changed = true;
                    }
                });
            });
        },
    );

    if dlg_out.live_preview_toggled {
        out.changed = true;
    }

    if dlg_out.ok {
        state.open = false;
        out.applied = true;
    } else if dlg_out.cancel {
        state.open = false;
        out.cancelled = true;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_options_dialog_renders_without_panicking() {
        let ctx = Context::default();
        let mut state = BlendOptionsDialogState {
            open: true,
            ..Default::default()
        };
        let mut full = ctx.run_ui(egui::RawInput::default(), |ctx| {
            let out = show_blend_options_dialog(ctx, &mut state);
            assert!(!out.applied && !out.cancelled);
        });
        full.textures_delta.clear();
    }
}
