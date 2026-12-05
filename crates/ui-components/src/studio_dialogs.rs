//! Tier 2 Studio Utility & Confirmation Dialogs (`Shortcuts`, `Crash Log`, `Unsaved Close`, `About`)
//! built strictly with `sharp_modal_dialog`, `sharp_section_frame`, `sharp_button`, and `sharp_palette`
//! (`0%` `painter-core` / `fw-*` dependencies).

use egui::{Context, Vec2};

use crate::button::{ButtonVariant, sharp_button};
use crate::chrome::sharp_section_frame;
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, sharp_modal_dialog, sharp_modal_dialog_with_left_footer,
};
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::theme::sharp_palette;

/// Keyboard Shortcuts reference dialog (`F1`). Returns `true` when closed.
pub fn show_shortcuts_dialog(
    ctx: &Context,
    state: &mut SharpDialogState,
    groups: &[(&str, &[(&str, &str)])],
    s: &Strings,
) -> bool {
    let p = sharp_palette(ctx);
    let spec = SharpDialogSpec {
        id: "painter_shortcuts_dialog",
        title: s.menu_shortcuts,
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };
    let outcome = sharp_modal_dialog(ctx, state, &spec, None, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);
        for (title, rows) in groups {
            sharp_section_frame(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
                ui.label(egui::RichText::new(*title).strong().color(p.accent_hover));
                ui.add_space(2.0);
                for (key, desc) in *rows {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(186.0, 18.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    egui::RichText::new(*key).monospace().color(p.text_primary),
                                );
                            },
                        );
                        ui.label(egui::RichText::new(*desc).color(p.text_secondary));
                    });
                }
            });
        }
    });
    outcome.ok || outcome.cancel
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CrashLogOutcome {
    pub closed: bool,
    pub copy: bool,
    pub clear: bool,
}

/// Crash Log viewer modal dialog.
pub fn show_crash_log_dialog(
    ctx: &Context,
    state: &mut SharpDialogState,
    file_path_display: &str,
    log_tail: &str,
    s: &Strings,
) -> CrashLogOutcome {
    let mut out = CrashLogOutcome::default();
    let p = sharp_palette(ctx);
    let spec = SharpDialogSpec {
        id: "painter_crash_log_dialog",
        title: "Crash Log",
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };
    let modal_out = sharp_modal_dialog(ctx, state, &spec, None, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);
        sharp_section_frame(ui, |ui| {
            ui.label(
                egui::RichText::new(file_path_display)
                    .small()
                    .monospace()
                    .color(p.text_secondary),
            );
            ui.add_space(4.0);
            let mut text_view = if log_tail.is_empty() {
                "No crash entries recorded.".to_owned()
            } else {
                log_tail.to_owned()
            };
            egui::ScrollArea::vertical()
                .id_salt("crash_log_scroll")
                .max_height(290.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text_view)
                            .code_editor()
                            .desired_width(f32::INFINITY)
                            .interactive(false),
                    );
                });
        });

        ui.horizontal(|ui| {
            if sharp_button(
                ui,
                s.menu_copy,
                None,
                ButtonVariant::Secondary,
                Vec2::new(92.0, 24.0),
            )
            .on_hover_text("Copy crash log to clipboard")
            .clicked()
            {
                out.copy = true;
            }
            if sharp_button(
                ui,
                s.menu_clear,
                Some(PainterIcon::Trash),
                ButtonVariant::Danger,
                Vec2::new(92.0, 24.0),
            )
            .on_hover_text("Clear crash log file")
            .clicked()
            {
                out.clear = true;
            }
        });
    });
    if modal_out.ok || modal_out.cancel {
        out.closed = true;
    }
    out
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsavedCloseOutcome {
    pub save: bool,
    pub discard: bool,
    pub discard_all: bool,
    pub cancel: bool,
}

/// Unsaved changes confirmation modal dialog (`Don't Save` uses `ButtonVariant::Danger`).
pub fn show_unsaved_close_dialog(
    ctx: &Context,
    state: &mut SharpDialogState,
    doc_title: &str,
    dirty_remaining: usize,
    s: &Strings,
) -> UnsavedCloseOutcome {
    let mut out = UnsavedCloseOutcome::default();
    let p = sharp_palette(ctx);
    let spec = SharpDialogSpec {
        id: "unsaved_close_modal",
        title: s.unsaved_title,
        ok_label: s.unsaved_save,
        cancel_label: s.unsaved_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };

    let modal_out = sharp_modal_dialog_with_left_footer(
        ctx,
        state,
        &spec,
        |ui| {
            sharp_section_frame(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} \"{}\" {}",
                        s.unsaved_prompt_prefix, doc_title, s.unsaved_prompt_suffix
                    ))
                    .color(p.text_primary),
                );
                if dirty_remaining > 1 {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!("(+{} more)", dirty_remaining - 1))
                            .small()
                            .color(p.text_secondary),
                    );
                }
            });
        },
        |ui| {
            if sharp_button(
                ui,
                s.unsaved_discard,
                None,
                ButtonVariant::Danger,
                Vec2::new(88.0, 26.0),
            )
            .on_hover_text("Close without saving changes")
            .clicked()
            {
                out.discard = true;
            }
            if dirty_remaining >= 2
                && sharp_button(
                    ui,
                    s.unsaved_discard_all,
                    None,
                    ButtonVariant::Danger,
                    Vec2::new(96.0, 26.0),
                )
                .on_hover_text("Close all unsaved documents without saving")
                .clicked()
            {
                out.discard_all = true;
            }
        },
    );

    out.save = modal_out.ok;
    out.cancel = modal_out.cancel;
    out
}

/// About Photon Painter modal dialog. Returns `true` when closed.
pub fn show_about_dialog(
    ctx: &Context,
    state: &mut SharpDialogState,
    version: &str,
    s: &Strings,
) -> bool {
    let p = sharp_palette(ctx);
    let spec = SharpDialogSpec {
        id: "about_dialog",
        title: s.about,
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };
    let out = sharp_modal_dialog(ctx, state, &spec, None, |ui| {
        sharp_section_frame(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            ui.label(
                egui::RichText::new("Photon Painter")
                    .size(18.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui.label(
                egui::RichText::new(format!("Version {version}"))
                    .small()
                    .color(p.text_secondary),
            );
            ui.separator();
            ui.label(egui::RichText::new(s.home_tagline).color(p.text_primary));
            ui.label(
                egui::RichText::new(
                    "Built on Photon Framework (Rust / egui / OpenGL glow) with Rhai Code Mode MCP.",
                )
                .small()
                .color(p.text_secondary),
            );
        });
    });
    out.ok || out.cancel
}
