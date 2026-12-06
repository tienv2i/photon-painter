//! Tier 2 Studio Utility & Confirmation Dialogs (`Shortcuts`, `Crash Log`, `Unsaved Close`, `About`)
//! built strictly with `sharp_modal_dialog`, `sharp_section_frame`, `sharp_button`, and `sharp_palette`
//! (`0%` `painter-core` / `fw-*` dependencies).

use std::path::{Path, PathBuf};

use egui::{Context, CornerRadius, Frame, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::button::{ButtonVariant, sharp_button, sharp_icon_button};
use crate::chrome::sharp_section_frame;
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, sharp_modal_dialog, sharp_modal_dialog_with_left_footer,
};
use crate::i18n::Strings;
use crate::icons::{PainterIcon, paint_svg_icon};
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
            ui.add_space(4.0);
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
            ui.add_space(4.0);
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
    out.ok || out.cancel
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFileRow<'a> {
    pub path: &'a Path,
    pub exists: bool,
}

#[derive(Debug, Clone)]
pub struct HomeScreenProps<'a> {
    pub version: &'a str,
    pub recent_files: &'a [RecentFileRow<'a>],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomeScreenAction {
    NewDocument,
    NewFromClipboard,
    OpenDialog,
    OpenRecent(PathBuf),
    RemoveRecent(PathBuf),
    ClearRecent,
}

/// Studio Home / Welcome Screen rendered inside the central panel when no document is active.
pub fn render_studio_home_screen(
    ui: &mut Ui,
    props: &HomeScreenProps<'_>,
    s: &Strings,
) -> Vec<HomeScreenAction> {
    render_studio_home_screen_inner(ui, props, s, None)
}

#[cfg(test)]
#[derive(Default)]
struct HomeScreenTestRects {
    block: Option<Rect>,
    new_doc: Option<Rect>,
    from_clipboard: Option<Rect>,
    open_file: Option<Rect>,
    clear_recent: Option<Rect>,
    recent_rows: Vec<Rect>,
    remove_buttons: Vec<Rect>,
}

#[cfg(not(test))]
struct HomeScreenTestRects;

fn render_studio_home_screen_inner(
    ui: &mut Ui,
    props: &HomeScreenProps<'_>,
    s: &Strings,
    #[allow(unused_mut)] mut test_rects: Option<&mut HomeScreenTestRects>,
) -> Vec<HomeScreenAction> {
    #[cfg(not(test))]
    let _ = &test_rects;
    let mut actions = Vec::new();
    let p = sharp_palette(ui.ctx());
    let avail = ui.available_rect_before_wrap();
    ui.allocate_rect(avail, Sense::hover());

    let block_w = (avail.width() - 48.0)
        .clamp(280.0, 620.0)
        .min(avail.width().max(240.0));
    let recent_count = props.recent_files.len().min(6);
    let recent_box_h = if recent_count == 0 {
        120.0
    } else {
        recent_count as f32 * 26.0 + (recent_count.saturating_sub(1) as f32) * 4.0 + 10.0
    };
    let buttons_h = if block_w >= 404.0 { 32.0 } else { 70.0 };
    let desired_h = 48.0 + 16.0 + buttons_h + 20.0 + 22.0 + 6.0 + recent_box_h;
    let block_h = desired_h.min((avail.height() - 16.0).max(desired_h.min(220.0)));
    let block_rect = Rect::from_center_size(avail.center(), Vec2::new(block_w, block_h));
    #[cfg(test)]
    if let Some(tr) = test_rects.as_deref_mut() {
        tr.block = Some(block_rect);
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(block_rect), |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);
            ui.horizontal(|ui| {
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                ui.painter()
                    .rect_filled(logo_rect, CornerRadius::ZERO, p.bg_elevated);
                ui.painter().rect_stroke(
                    logo_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, p.accent),
                    StrokeKind::Inside,
                );
                paint_svg_icon(
                    ui.painter(),
                    logo_rect.shrink(10.0),
                    PainterIcon::Brush,
                    p.accent,
                );
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Photon Painter")
                                .size(22.0)
                                .color(p.text_primary),
                        );
                        if !props.version.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format!("v{}", props.version))
                                    .small()
                                    .monospace()
                                    .color(p.text_muted),
                            );
                        }
                    });
                    ui.label(egui::RichText::new(s.home_tagline).color(p.text_secondary));
                });
            });

            ui.add_space(16.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                let new_resp = sharp_button(
                    ui,
                    s.home_new_doc,
                    Some(PainterIcon::NewFile),
                    ButtonVariant::Primary,
                    Vec2::new(132.0, 32.0),
                )
                .on_hover_text(s.home_new_doc);
                #[cfg(test)]
                if let Some(tr) = test_rects.as_deref_mut() {
                    tr.new_doc = Some(new_resp.rect);
                }
                if new_resp.clicked() {
                    actions.push(HomeScreenAction::NewDocument);
                }
                let clip_resp = sharp_button(
                    ui,
                    s.home_from_clipboard,
                    Some(PainterIcon::Layers),
                    ButtonVariant::Secondary,
                    Vec2::new(132.0, 32.0),
                )
                .on_hover_text(s.home_from_clipboard);
                #[cfg(test)]
                if let Some(tr) = test_rects.as_deref_mut() {
                    tr.from_clipboard = Some(clip_resp.rect);
                }
                if clip_resp.clicked() {
                    actions.push(HomeScreenAction::NewFromClipboard);
                }
                let open_resp = sharp_button(
                    ui,
                    s.home_open,
                    Some(PainterIcon::OpenFile),
                    ButtonVariant::Secondary,
                    Vec2::new(120.0, 32.0),
                )
                .on_hover_text(s.home_open);
                #[cfg(test)]
                if let Some(tr) = test_rects.as_deref_mut() {
                    tr.open_file = Some(open_resp.rect);
                }
                if open_resp.clicked() {
                    actions.push(HomeScreenAction::OpenDialog);
                }
            });

            ui.add_space(20.0);
            ui.allocate_ui_with_layout(
                Vec2::new(block_w, 22.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(egui::RichText::new(s.home_recent).color(p.text_primary));
                    if !props.recent_files.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let clear_resp = sharp_button(
                                ui,
                                s.menu_clear_recent,
                                Some(PainterIcon::Trash),
                                ButtonVariant::Ghost,
                                Vec2::new(0.0, 22.0),
                            )
                            .on_hover_text(s.menu_clear_recent);
                            #[cfg(test)]
                            if let Some(tr) = test_rects.as_deref_mut() {
                                tr.clear_recent = Some(clear_resp.rect);
                            }
                            if clear_resp.clicked() {
                                actions.push(HomeScreenAction::ClearRecent);
                            }
                        });
                    }
                },
            );
            ui.add_space(6.0);

            if props.recent_files.is_empty() {
                let (box_rect, _) =
                    ui.allocate_exact_size(Vec2::new(block_w, 120.0), Sense::hover());
                ui.painter()
                    .rect_filled(box_rect, CornerRadius::ZERO, p.bg_surface);
                ui.painter().rect_stroke(
                    box_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, p.border),
                    StrokeKind::Inside,
                );
                let galley = ui.painter().layout(
                    s.home_no_recent.to_owned(),
                    egui::TextStyle::Body.resolve(ui.style()),
                    p.text_muted,
                    (box_rect.width() - 24.0).max(120.0),
                );
                ui.painter()
                    .with_clip_rect(box_rect.shrink2(Vec2::new(8.0, 4.0)))
                    .galley(
                        Pos2::new(
                            box_rect.center().x - galley.size().x * 0.5,
                            box_rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        p.text_muted,
                    );
            } else {
                let inner_w = (block_w - 8.0).max(160.0);
                let row_w = (block_w - 16.0).max(152.0);
                Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for (idx, row) in props.recent_files.iter().take(6).enumerate() {
                            let name = row
                                .path
                                .file_name()
                                .unwrap_or(row.path.as_os_str())
                                .to_string_lossy();
                            let full = row.path.to_string_lossy();
                            ui.push_id(idx, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                                    let main_w = if row.exists {
                                        row_w
                                    } else {
                                        (row_w - 26.0).max(80.0)
                                    };
                                    let (r_rect, r_resp) = ui.allocate_exact_size(
                                        Vec2::new(main_w, 26.0),
                                        Sense::click(),
                                    );
                                    if r_resp.hovered() {
                                        ui.painter().rect_filled(
                                            r_rect,
                                            CornerRadius::ZERO,
                                            p.bg_hover,
                                        );
                                    }
                                    let icon_rect = Rect::from_center_size(
                                        Pos2::new(r_rect.left() + 15.0, r_rect.center().y),
                                        Vec2::splat(14.0),
                                    );
                                    if row.exists {
                                        paint_svg_icon(
                                            ui.painter(),
                                            icon_rect,
                                            PainterIcon::OpenFile,
                                            p.text_secondary,
                                        );
                                    } else {
                                        paint_svg_icon(
                                            ui.painter(),
                                            icon_rect,
                                            PainterIcon::CancelCircle,
                                            p.danger,
                                        );
                                    }

                                    let text_left = r_rect.left() + 28.0;
                                    let clip_rect = Rect::from_min_max(
                                        Pos2::new(text_left, r_rect.top()),
                                        Pos2::new(
                                            (r_rect.right() - 8.0).max(text_left),
                                            r_rect.bottom(),
                                        ),
                                    );
                                    let text_color = if row.exists {
                                        p.text_primary
                                    } else {
                                        p.text_muted
                                    };
                                    let g1 = ui.painter().layout_no_wrap(
                                        name.into_owned(),
                                        egui::TextStyle::Body.resolve(ui.style()),
                                        text_color,
                                    );
                                    let name_w = g1.size().x;
                                    ui.painter().with_clip_rect(clip_rect).galley(
                                        Pos2::new(text_left, r_rect.center().y - g1.size().y * 0.5),
                                        g1,
                                        text_color,
                                    );

                                    if !row.exists {
                                        let badge = ui.painter().layout_no_wrap(
                                            format!("({})", s.recent_missing),
                                            egui::TextStyle::Small.resolve(ui.style()),
                                            p.danger,
                                        );
                                        ui.painter().with_clip_rect(clip_rect).galley(
                                            Pos2::new(
                                                text_left + name_w + 8.0,
                                                r_rect.center().y - badge.size().y * 0.5,
                                            ),
                                            badge,
                                            p.danger,
                                        );
                                    }

                                    let tooltip = if row.exists {
                                        full.into_owned()
                                    } else {
                                        format!("{} — {}", s.recent_missing, full)
                                    };
                                    #[cfg(test)]
                                    if let Some(tr) = test_rects.as_deref_mut() {
                                        tr.recent_rows.push(r_rect);
                                    }
                                    if r_resp.on_hover_text(tooltip).clicked() {
                                        actions.push(HomeScreenAction::OpenRecent(
                                            row.path.to_path_buf(),
                                        ));
                                    }

                                    if !row.exists {
                                        let rm_resp = sharp_icon_button(
                                            ui,
                                            PainterIcon::Close,
                                            Vec2::new(22.0, 26.0),
                                            false,
                                            s.new_doc_delete_preset,
                                        );
                                        #[cfg(test)]
                                        if let Some(tr) = test_rects.as_deref_mut() {
                                            tr.remove_buttons.push(rm_resp.rect);
                                        }
                                        if rm_resp.clicked() {
                                            actions.push(HomeScreenAction::RemoveRecent(
                                                row.path.to_path_buf(),
                                            ));
                                        }
                                    }
                                });
                            });
                        }
                    });
            }
        });
    });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLocale;

    fn run_home_frame(
        ctx: &Context,
        props: &HomeScreenProps<'_>,
        locale: UiLocale,
        events: Vec<egui::Event>,
    ) -> Vec<HomeScreenAction> {
        let s = Strings::for_locale(locale);
        let mut emitted = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                emitted = render_studio_home_screen(ui, props, &s);
            });
        });
        out.textures_delta.clear();
        emitted
    }

    fn click_events(pos: Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn home_screen_renders_empty_recent_in_en_and_vi() {
        let ctx = Context::default();
        let props = HomeScreenProps {
            version: "0.4.0",
            recent_files: &[],
        };
        for loc in [UiLocale::En, UiLocale::Vi] {
            let actions = run_home_frame(&ctx, &props, loc, vec![]);
            assert!(actions.is_empty());
        }
    }

    #[test]
    fn home_screen_renders_populated_valid_and_missing_recent_in_en_and_vi() {
        let ctx = Context::default();
        let recents = [
            RecentFileRow {
                path: Path::new("/tmp/studio_valid.ora"),
                exists: true,
            },
            RecentFileRow {
                path: Path::new("/tmp/studio_missing.png"),
                exists: false,
            },
        ];
        let props = HomeScreenProps {
            version: "0.4.0",
            recent_files: &recents,
        };
        for loc in [UiLocale::En, UiLocale::Vi] {
            let actions = run_home_frame(&ctx, &props, loc, vec![]);
            assert!(actions.is_empty());
        }
    }

    #[test]
    fn home_screen_emits_primary_and_recent_actions_on_click() {
        let ctx = Context::default();
        let valid_path = Path::new("/tmp/valid_canvas.ora");
        let missing_path = Path::new("/tmp/missing_canvas.png");
        let recents = [
            RecentFileRow {
                path: valid_path,
                exists: true,
            },
            RecentFileRow {
                path: missing_path,
                exists: false,
            },
        ];
        let props = HomeScreenProps {
            version: "0.4.0",
            recent_files: &recents,
        };

        // Prime layout pass with Frame::NONE (matching GUI canvas_view.rs) and record exact widget rects.
        let s = Strings::for_locale(UiLocale::En);
        let mut rects = HomeScreenTestRects::default();
        let raw0 = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        };
        let mut out0 = ctx.run_ui(raw0, |ui| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ui, |ui| {
                    let _ = render_studio_home_screen_inner(ui, &props, &s, Some(&mut rects));
                });
        });
        out0.textures_delta.clear();

        let block_rect = rects.block.expect("block rect");
        let new_btn_pos = rects.new_doc.expect("new_doc rect").center();
        let clipboard_btn_pos = rects.from_clipboard.expect("from_clipboard rect").center();
        let open_btn_pos = rects.open_file.expect("open_file rect").center();
        let clear_btn_pos = rects.clear_recent.expect("clear_recent rect").center();
        let valid_row_pos = rects.recent_rows[0].center();
        let remove_btn_pos = rects.remove_buttons[0].center();
        assert!(block_rect.contains(remove_btn_pos));

        let click_at = |pos: Pos2| -> Vec<HomeScreenAction> {
            let mut emitted = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events: click_events(pos),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        emitted = render_studio_home_screen(ui, &props, &s);
                    });
            });
            out.textures_delta.clear();
            emitted
        };

        assert_eq!(click_at(new_btn_pos), vec![HomeScreenAction::NewDocument]);
        assert_eq!(
            click_at(clipboard_btn_pos),
            vec![HomeScreenAction::NewFromClipboard]
        );
        assert_eq!(click_at(open_btn_pos), vec![HomeScreenAction::OpenDialog]);
        assert_eq!(click_at(clear_btn_pos), vec![HomeScreenAction::ClearRecent]);
        assert_eq!(
            click_at(valid_row_pos),
            vec![HomeScreenAction::OpenRecent(valid_path.to_path_buf())]
        );
        assert_eq!(
            click_at(remove_btn_pos),
            vec![HomeScreenAction::RemoveRecent(missing_path.to_path_buf())]
        );
    }
}
