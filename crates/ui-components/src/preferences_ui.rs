//! Pure Tier 2 Preferences Modal Dialog (`PreferencesDraft -> PreferencesDialogOutcome`).
//!
//! 0% `painter-core`, 0% `fw-*`, zero persistence side effects.

use egui::{Context, RichText};

use crate::button::sharp_segmented_control;
use crate::chrome::{sharp_dropdown, sharp_scrubber};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox, sharp_modal_dialog,
};
use crate::fonts::EmbeddedFont;
use crate::i18n::{Strings, UiLocale};
use crate::intent::UiThemeChoice;
use crate::shortcuts::UiShortcutPreset;
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiPrefTab {
    #[default]
    Appearance,
    Workspace,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiAntiAliasingChoice {
    Off,
    #[default]
    Smooth,
    HighQuality,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreferencesDraft {
    pub theme: UiThemeChoice,
    pub locale: UiLocale,
    pub font: EmbeddedFont,
    pub ui_scale_pct: Option<u16>,
    pub font_scale_pct: u16,
    pub anti_aliasing: UiAntiAliasingChoice,
    pub tool_rail_two_columns: bool,
    pub show_panel_titles: bool,
    pub shortcut_preset: UiShortcutPreset,
}

#[derive(Debug, Clone, Default)]
pub struct PreferencesDialogOutcome {
    pub open: bool,
    pub ok: bool,
    pub cancel: bool,
    pub reset: bool,
}

/// Show the pure Tier 2 Studio Preferences dialog.
pub fn show_preferences_dialog(
    ctx: &Context,
    dialog_state: &mut SharpDialogState,
    tab: &mut UiPrefTab,
    draft: &mut PreferencesDraft,
    live_preview: &mut bool,
    s: &Strings,
) -> PreferencesDialogOutcome {
    let spec = SharpDialogSpec {
        id: "preferences_dialog",
        title: s.pref_title,
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: Some(s.dialog_reset),
        live_preview_label: Some(s.dialog_live_preview),
        dim_backdrop: true,
    };

    let prev_tab = *tab;
    let outcome = sharp_modal_dialog(ctx, dialog_state, &spec, Some(live_preview), |ui| {
        sharp_segmented_control(
            ui,
            tab,
            &[
                (UiPrefTab::Appearance, s.pref_tab_appearance),
                (UiPrefTab::Workspace, s.pref_tab_workspace),
            ],
            26.0,
        );
        ui.add_space(10.0);

        match *tab {
            UiPrefTab::Appearance => {
                setting_row(ui, s.pref_theme, |ui| {
                    sharp_segmented_control(
                        ui,
                        &mut draft.theme,
                        &[
                            (UiThemeChoice::System, s.theme_system),
                            (UiThemeChoice::Dark, s.theme_dark),
                            (UiThemeChoice::Light, s.theme_light),
                        ],
                        24.0,
                    );
                });
                ui.add_space(6.0);

                setting_row(ui, s.pref_language, |ui| {
                    sharp_segmented_control(
                        ui,
                        &mut draft.locale,
                        &[
                            (UiLocale::En, UiLocale::En.label()),
                            (UiLocale::Vi, UiLocale::Vi.label()),
                        ],
                        24.0,
                    );
                });
                ui.add_space(6.0);

                setting_row(ui, s.pref_font, |ui| {
                    let w = ui.available_width();
                    let font_opts: Vec<(EmbeddedFont, &str)> =
                        EmbeddedFont::ALL.iter().map(|&f| (f, f.label())).collect();
                    sharp_dropdown(ui, "pref_font_dropdown", &mut draft.font, &font_opts, w);
                });
                ui.add_space(6.0);

                setting_row(ui, s.pref_ui_scale, |ui| {
                    if let Some(pct) = &mut draft.ui_scale_pct {
                        let mut v = *pct as f32;
                        if sharp_scrubber(ui, "", &mut v, 75.0..=200.0, "%", 110.0) {
                            *pct = v.round() as u16;
                        }
                        ui.add_space(8.0);
                    }
                    let mut use_system = draft.ui_scale_pct.is_none();
                    if sharp_checkbox(ui, &mut use_system, s.pref_ui_scale_system).changed() {
                        draft.ui_scale_pct = if use_system { None } else { Some(100) };
                    }
                });
                ui.add_space(6.0);

                setting_row(ui, s.pref_font_scale, |ui| {
                    let w = ui.available_width();
                    let mut v = draft.font_scale_pct as f32;
                    if sharp_scrubber(ui, "", &mut v, 80.0..=150.0, "%", w) {
                        draft.font_scale_pct = v.round() as u16;
                    }
                });
                ui.add_space(6.0);

                setting_row(ui, s.pref_anti_aliasing, |ui| {
                    sharp_segmented_control(
                        ui,
                        &mut draft.anti_aliasing,
                        &[
                            (UiAntiAliasingChoice::Off, s.pref_aa_off),
                            (UiAntiAliasingChoice::Smooth, s.pref_aa_smooth),
                            (UiAntiAliasingChoice::HighQuality, s.pref_aa_hq),
                        ],
                        24.0,
                    );
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(s.pref_platform_hint).color(sharp_palette(ui.ctx()).text_muted),
                );
            }
            UiPrefTab::Workspace => {
                setting_row(ui, s.pref_tool_rail_cols, |ui| {
                    sharp_segmented_control(
                        ui,
                        &mut draft.tool_rail_two_columns,
                        &[(false, s.pref_one_col), (true, s.pref_two_cols)],
                        24.0,
                    );
                });
                ui.add_space(6.0);

                setting_row(ui, s.pref_show_panel_titles, |ui| {
                    sharp_checkbox(ui, &mut draft.show_panel_titles, "");
                });
                ui.add_space(6.0);

                setting_row(ui, s.pref_shortcut_preset, |ui| {
                    sharp_segmented_control(
                        ui,
                        &mut draft.shortcut_preset,
                        &[
                            (UiShortcutPreset::Photoshop, "Photoshop"),
                            (UiShortcutPreset::Krita, "Krita"),
                        ],
                        24.0,
                    );
                });
            }
        }
    });

    if *tab != prev_tab {
        dialog_state.request_auto_fit();
    }

    if outcome.ok {
        PreferencesDialogOutcome {
            open: false,
            ok: true,
            cancel: false,
            reset: outcome.reset,
        }
    } else if outcome.cancel {
        PreferencesDialogOutcome {
            open: false,
            ok: false,
            cancel: true,
            reset: false,
        }
    } else {
        PreferencesDialogOutcome {
            open: true,
            ok: false,
            cancel: false,
            reset: outcome.reset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Vec2;

    #[test]
    fn preferences_dialog_renders_both_tabs_cleanly() {
        let ctx = Context::default();
        let mut dialog_state =
            SharpDialogState::new(Vec2::new(500.0, 420.0), Vec2::new(400.0, 320.0));
        let mut draft = PreferencesDraft {
            theme: UiThemeChoice::Dark,
            locale: UiLocale::En,
            font: EmbeddedFont::NotoSans,
            ui_scale_pct: Some(100),
            font_scale_pct: 100,
            anti_aliasing: UiAntiAliasingChoice::Smooth,
            tool_rail_two_columns: false,
            show_panel_titles: true,
            shortcut_preset: UiShortcutPreset::Photoshop,
        };
        let mut live_preview = true;
        for tab_val in [UiPrefTab::Appearance, UiPrefTab::Workspace] {
            let mut tab = tab_val;
            for loc in [UiLocale::En, UiLocale::Vi] {
                let s = Strings::for_locale(loc);
                let mut out = ctx.run_ui(egui::RawInput::default(), |_| {
                    let res = show_preferences_dialog(
                        &ctx,
                        &mut dialog_state,
                        &mut tab,
                        &mut draft,
                        &mut live_preview,
                        &s,
                    );
                    assert!(res.open);
                });
                out.textures_delta.clear();
            }
        }
    }
}
