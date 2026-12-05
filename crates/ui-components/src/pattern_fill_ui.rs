//! Tier 2 `Edit -> Define Pattern...` and Photoshop-style `Edit -> Fill...` Modal Dialogs
//! (`0%` `painter-core` / `fw-*` dependencies, strictly following `docs/UI_GUIDELINES.md`).

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, TextureId, Ui, Vec2};

use crate::brush_studio::UiBrushBlendMode;
use crate::button::sharp_icon_button;
use crate::chrome::{
    color_cube_picker, sharp_dropdown_tipped, sharp_scrubber, sharp_section_frame, sharp_text_input,
};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox, sharp_modal_dialog,
};
use crate::i18n::Strings;
use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

/// Read-only or User-defined pattern entry rendered in the `Edit -> Fill` pattern picker.
#[derive(Debug, Clone)]
pub struct UiPatternEntry {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub builtin: bool,
    pub preview_tex: Option<TextureId>,
}

/// Contents selector for Photoshop-style `Edit -> Fill...`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiEditFillContent {
    #[default]
    Foreground,
    Background,
    Color,
    ContentAware,
    Pattern,
    Black,
    Gray50,
    White,
}

impl UiEditFillContent {
    pub const ALL: [Self; 8] = [
        Self::Foreground,
        Self::Background,
        Self::Color,
        Self::ContentAware,
        Self::Pattern,
        Self::Black,
        Self::Gray50,
        Self::White,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Foreground => "Foreground Color",
            Self::Background => "Background Color",
            Self::Color => "Color...",
            Self::ContentAware => "Content-Aware",
            Self::Pattern => "Pattern",
            Self::Black => "Black",
            Self::Gray50 => "50% Gray",
            Self::White => "White",
        }
    }
}

/// Tier 2 state for `Edit -> Define Pattern...` modal dialog (Pattern B).
pub struct DefinePatternDialogState {
    pub dialog: SharpDialogState,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

impl DefinePatternDialogState {
    pub fn open(default_name: String, width: u32, height: u32) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(340.0, 230.0), Vec2::new(300.0, 200.0));
        dialog.request_auto_fit();
        Self {
            dialog,
            name: default_name,
            width,
            height,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct DefinePatternOutcome {
    pub confirmed_name: Option<String>,
    pub cancelled: bool,
}

/// Tier 2 `Edit -> Define Pattern...` modal dialog.
pub fn show_define_pattern_dialog(
    ctx: &egui::Context,
    dlg: &mut DefinePatternDialogState,
    preview_tex: Option<TextureId>,
    s: &Strings,
) -> DefinePatternOutcome {
    let mut out = DefinePatternOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_define_pattern_dialog",
        title: "Define Pattern",
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };

    let modal_out = sharp_modal_dialog(ctx, &mut dlg.dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

        sharp_section_frame(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                paint_tile_preview_box(ui, 64.0, 64.0, preview_tex, dlg.width, dlg.height);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let w = ui.available_width().max(120.0);
                    ui.label(egui::RichText::new("Name").small().color(p.text_secondary));
                    sharp_text_input(ui, &mut dlg.name, "Pattern name...", Vec2::new(w, 24.0));
                    ui.label(
                        egui::RichText::new(format!("{} × {} px", dlg.width, dlg.height))
                            .small()
                            .color(p.text_muted),
                    );
                });
            });
        });
    });

    if modal_out.ok {
        let trimmed = dlg.name.trim();
        let final_name = if trimmed.is_empty() {
            "Pattern".to_owned()
        } else {
            trimmed.to_owned()
        };
        out.confirmed_name = Some(final_name);
    } else if modal_out.cancel {
        out.cancelled = true;
    }
    out
}

/// Tier 2 state for Photoshop-style `Edit -> Fill...` (`Shift+F5`) modal dialog (Pattern B).
pub struct EditFillDialogState {
    pub dialog: SharpDialogState,
    pub content: UiEditFillContent,
    pub custom_color: [u8; 3],
    pub selected_pattern_id: String,
    pub pattern_scale_pct: f32,
    pub pattern_offset_x: i32,
    pub pattern_offset_y: i32,
    pub blend_mode: UiBrushBlendMode,
    pub opacity_pct: u8,
    pub preserve_transparency: bool,
}

impl EditFillDialogState {
    pub fn open(default_color: [u8; 3], default_pattern_id: String) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(410.0, 410.0), Vec2::new(360.0, 320.0));
        dialog.request_auto_fit();
        Self {
            dialog,
            content: UiEditFillContent::Foreground,
            custom_color: default_color,
            selected_pattern_id: default_pattern_id,
            pattern_scale_pct: 100.0,
            pattern_offset_x: 0,
            pattern_offset_y: 0,
            blend_mode: UiBrushBlendMode::Normal,
            opacity_pct: 100,
            preserve_transparency: false,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct EditFillOutcome {
    pub applied: bool,
    pub cancelled: bool,
    pub delete_pattern_id: Option<String>,
}

/// Tier 2 Photoshop-style `Edit -> Fill...` modal dialog.
pub fn show_edit_fill_dialog(
    ctx: &egui::Context,
    dlg: &mut EditFillDialogState,
    patterns: &[UiPatternEntry],
    has_active_selection: bool,
    s: &Strings,
) -> EditFillOutcome {
    let mut out = EditFillOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_edit_fill_dialog",
        title: "Fill",
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };

    let mut needs_refit = false;
    let modal_out = sharp_modal_dialog(ctx, &mut dlg.dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

        // 1. Contents Section
        sharp_section_frame(ui, |ui| {
            ui.label(
                egui::RichText::new("Contents")
                    .small()
                    .color(p.text_secondary),
            );
            ui.add_space(2.0);
            let content_opts: Vec<(UiEditFillContent, &str)> = UiEditFillContent::ALL
                .iter()
                .map(|&c| (c, c.label()))
                .collect();
            setting_row(ui, "Use", |ui| {
                let w = ui.available_width().max(120.0);
                if sharp_dropdown_tipped(
                    ui,
                    "edit_fill_use_dd",
                    &mut dlg.content,
                    &content_opts,
                    w,
                    "Fill source: Foreground, Background, Custom Color, Content-Aware, Pattern, or Gray",
                ) {
                    needs_refit = true;
                }
            });

            match dlg.content {
                UiEditFillContent::Color => {
                    ui.add_space(4.0);
                    if let Some(pick) = color_cube_picker(ui, dlg.custom_color, 112.0) {
                        dlg.custom_color = pick.rgb;
                    }
                }
                UiEditFillContent::Pattern => {
                    ui.add_space(4.0);
                    if !patterns.iter().any(|pt| pt.id == dlg.selected_pattern_id)
                        && let Some(first) = patterns.first()
                    {
                        dlg.selected_pattern_id = first.id.clone();
                    }

                    // Active pattern header + delete button (disabled for built-in)
                    if let Some(active_pat) =
                        patterns.iter().find(|pt| pt.id == dlg.selected_pattern_id)
                    {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({}×{})",
                                    active_pat.name, active_pat.width, active_pat.height
                                ))
                                .small()
                                .color(p.text_primary),
                            );
                            if active_pat.builtin {
                                let (lr, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                paint_svg_icon(ui.painter(), lr, PainterIcon::Lock, p.text_muted);
                            } else if sharp_icon_button(
                                ui,
                                PainterIcon::Trash,
                                Vec2::new(20.0, 20.0),
                                false,
                                "Delete custom pattern",
                            )
                            .clicked()
                            {
                                out.delete_pattern_id = Some(active_pat.id.clone());
                            }
                        });
                    }

                    // Visual pattern tile grid
                    let grid_w = ui.available_width();
                    egui::ScrollArea::vertical()
                        .id_salt("edit_fill_pattern_grid")
                        .max_height(106.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let tile_sz = 40.0_f32;
                            let gap = 4.0_f32;
                            let cols = ((grid_w - 8.0) / (tile_sz + gap)).floor().max(3.0) as usize;
                            for chunk in patterns.chunks(cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    for pat in chunk {
                                        let selected = pat.id == dlg.selected_pattern_id;
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::splat(tile_sz),
                                            Sense::click(),
                                        );
                                        let inner = rect.shrink(1.0);
                                        ui.painter().rect_filled(
                                            inner,
                                            CornerRadius::ZERO,
                                            p.bg_canvas,
                                        );
                                        if let Some(tid) = pat.preview_tex {
                                            ui.painter().image(
                                                tid,
                                                inner,
                                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                Color32::WHITE,
                                            );
                                        }
                                        if pat.builtin {
                                            let badge = Rect::from_min_size(
                                                Pos2::new(inner.right() - 11.0, inner.top() + 1.0),
                                                Vec2::splat(10.0),
                                            );
                                            paint_svg_icon(
                                                ui.painter(),
                                                badge,
                                                PainterIcon::Lock,
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 190),
                                            );
                                        }
                                        let border = if selected {
                                            Stroke::new(2.0, p.accent)
                                        } else if resp.hovered() {
                                            Stroke::new(1.0, p.border_strong)
                                        } else {
                                            Stroke::new(1.0, p.border)
                                        };
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::ZERO,
                                            border,
                                            StrokeKind::Inside,
                                        );
                                        let tip = format!(
                                            "{} ({}×{} px){}",
                                            pat.name,
                                            pat.width,
                                            pat.height,
                                            if pat.builtin { " [Built-in]" } else { "" }
                                        );
                                        if resp.on_hover_text(tip).clicked() {
                                            dlg.selected_pattern_id = pat.id.clone();
                                        }
                                    }
                                });
                                ui.add_space(gap);
                            }
                        });

                    ui.add_space(4.0);
                    setting_row(ui, "Scale", |ui| {
                        let w = ui.available_width().max(80.0);
                        sharp_scrubber(ui, "", &mut dlg.pattern_scale_pct, 10.0..=400.0, "%", w);
                    });
                    setting_row(ui, "Offset", |ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let sw = ((ui.available_width() - 6.0) * 0.5).max(60.0);
                            let mut ox = dlg.pattern_offset_x as f32;
                            if sharp_scrubber(ui, "X:", &mut ox, -512.0..=512.0, " px", sw) {
                                dlg.pattern_offset_x = ox.round() as i32;
                            }
                            let mut oy = dlg.pattern_offset_y as f32;
                            if sharp_scrubber(ui, "Y:", &mut oy, -512.0..=512.0, " px", sw) {
                                dlg.pattern_offset_y = oy.round() as i32;
                            }
                        });
                    });
                }
                UiEditFillContent::ContentAware if !has_active_selection => {
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new("Requires an active selection to sample surroundings.")
                            .small()
                            .color(Color32::from_rgb(245, 158, 11)),
                    );
                }
                _ => {}
            }
        });

        // 2. Blending Section
        sharp_section_frame(ui, |ui| {
            ui.label(
                egui::RichText::new("Blending")
                    .small()
                    .color(p.text_secondary),
            );
            ui.add_space(2.0);
            let blend_opts: Vec<(UiBrushBlendMode, &str)> = UiBrushBlendMode::ALL
                .iter()
                .map(|&b| (b, b.label()))
                .collect();
            setting_row(ui, "Mode", |ui| {
                let w = ui.available_width().max(100.0);
                sharp_dropdown_tipped(
                    ui,
                    "edit_fill_blend_dd",
                    &mut dlg.blend_mode,
                    &blend_opts,
                    w,
                    "Blend mode for the fill operation",
                );
            });
            setting_row(ui, s.opt_opacity, |ui| {
                let mut op = dlg.opacity_pct as f32;
                let w = ui.available_width().max(80.0);
                if sharp_scrubber(ui, "", &mut op, 1.0..=100.0, "%", w) {
                    dlg.opacity_pct = op.round() as u8;
                }
            });
            setting_row(ui, "Alpha", |ui| {
                sharp_checkbox(ui, &mut dlg.preserve_transparency, "Preserve Transparency")
                    .on_hover_text(
                        "Only fill existing opaque pixels (keeps transparent areas untouched)",
                    );
            });
        });
    });

    if needs_refit {
        dlg.dialog.request_auto_fit();
    }
    if modal_out.ok {
        out.applied = true;
    } else if modal_out.cancel {
        out.cancelled = true;
    }
    out
}

fn paint_tile_preview_box(
    ui: &mut Ui,
    w: f32,
    h: f32,
    tex: Option<TextureId>,
    src_w: u32,
    src_h: u32,
) {
    let p = sharp_palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let inner = rect.shrink(1.0);
    let painter = ui.painter();
    let light = Color32::from_rgb(204, 204, 204);
    let dark = Color32::from_rgb(162, 162, 162);
    painter.rect_filled(inner, CornerRadius::ZERO, light);
    let clipped = painter.with_clip_rect(inner);
    let cell = 8.0_f32;
    let cols = (inner.width() / cell).ceil() as i32;
    let rows = (inner.height() / cell).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                let cr = Rect::from_min_size(
                    Pos2::new(
                        inner.left() + c as f32 * cell,
                        inner.top() + r as f32 * cell,
                    ),
                    Vec2::splat(cell),
                )
                .intersect(inner);
                if cr.is_positive() {
                    clipped.rect_filled(cr, CornerRadius::ZERO, dark);
                }
            }
        }
    }
    if let Some(tid) = tex
        && src_w > 0
        && src_h > 0
    {
        let aspect = src_w as f32 / src_h as f32;
        let (aw, ah) = if aspect >= 1.0 {
            (inner.width(), (inner.width() / aspect).max(4.0))
        } else {
            ((inner.height() * aspect).max(4.0), inner.height())
        };
        let img_rect = Rect::from_center_size(inner.center(), Vec2::new(aw, ah));
        clipped.image(
            tid,
            img_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );
}
