//! Pure Tier 2 `Select > Modify` Dialog (`SelectionModifyDialogState -> SelectionModifyOutcome`).
//!
//! 0% `painter-core`, 0% `fw-*`, pure UI dialog state & outcomes.

use egui::{Context, Vec2};

use crate::chrome::sharp_scrubber;
use crate::dialog::{SharpDialogSpec, SharpDialogState, sharp_modal_dialog};
use crate::i18n::Strings;
use crate::intent::UiSelectionModifyKind;

#[derive(Debug, Clone)]
pub struct SelectionModifyDialogState {
    pub kind: UiSelectionModifyKind,
    pub radius_px: f32,
    pub dialog: SharpDialogState,
}

#[derive(Debug, Clone, Default)]
pub struct SelectionModifyOutcome {
    pub open: bool,
    pub applied: bool,
    pub cancel: bool,
}

impl SelectionModifyDialogState {
    pub fn open(kind: UiSelectionModifyKind) -> Self {
        let default_radius = match kind {
            UiSelectionModifyKind::Feather => 5.0,
            UiSelectionModifyKind::Expand
            | UiSelectionModifyKind::Contract
            | UiSelectionModifyKind::Border
            | UiSelectionModifyKind::Smooth => 4.0,
        };
        Self {
            kind,
            radius_px: default_radius,
            dialog: SharpDialogState::new(Vec2::new(340.0, 140.0), Vec2::new(280.0, 120.0)),
        }
    }

    pub fn title<'a>(&self, s: &'a Strings) -> &'a str {
        match self.kind {
            UiSelectionModifyKind::Feather => s.menu_sel_feather,
            UiSelectionModifyKind::Expand => s.menu_sel_expand,
            UiSelectionModifyKind::Contract => s.menu_sel_contract,
            UiSelectionModifyKind::Border => s.menu_sel_border,
            UiSelectionModifyKind::Smooth => s.menu_sel_smooth,
        }
    }
}

/// Show the pure Tier 2 `Select > Modify` modal dialog (`Feather`, `Expand`, `Contract`, `Border`, `Smooth`).
pub fn show_selection_modify_dialog(
    ctx: &Context,
    state: &mut SelectionModifyDialogState,
    s: &Strings,
) -> SelectionModifyOutcome {
    let spec = SharpDialogSpec {
        id: "selection_modify_dialog",
        title: state.title(s),
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };
    let range = match state.kind {
        UiSelectionModifyKind::Feather => 0.5..=64.0,
        UiSelectionModifyKind::Expand
        | UiSelectionModifyKind::Contract
        | UiSelectionModifyKind::Border
        | UiSelectionModifyKind::Smooth => 1.0..=128.0,
    };
    let out = sharp_modal_dialog(ctx, &mut state.dialog, &spec, None, |ui| {
        ui.add_space(6.0);
        let width = ui.available_width().max(180.0);
        sharp_scrubber(
            ui,
            s.sel_radius_px,
            &mut state.radius_px,
            range.clone(),
            " px",
            width,
        );
        ui.add_space(4.0);
    });
    if out.ok {
        SelectionModifyOutcome {
            open: false,
            applied: true,
            cancel: false,
        }
    } else if out.cancel {
        SelectionModifyOutcome {
            open: false,
            applied: false,
            cancel: true,
        }
    } else {
        SelectionModifyOutcome {
            open: true,
            applied: false,
            cancel: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLocale;

    #[test]
    fn selection_modify_dialog_renders_all_kinds_cleanly() {
        let ctx = egui::Context::default();
        for kind in [
            UiSelectionModifyKind::Feather,
            UiSelectionModifyKind::Expand,
            UiSelectionModifyKind::Contract,
            UiSelectionModifyKind::Border,
            UiSelectionModifyKind::Smooth,
        ] {
            let mut state = SelectionModifyDialogState::open(kind);
            for loc in [UiLocale::En, UiLocale::Vi] {
                let s = Strings::for_locale(loc);
                let mut out = ctx.run_ui(egui::RawInput::default(), |_| {
                    let res = show_selection_modify_dialog(&ctx, &mut state, &s);
                    assert!(res.open);
                    assert!(!res.applied);
                });
                out.textures_delta.clear();
            }
        }
    }
}
