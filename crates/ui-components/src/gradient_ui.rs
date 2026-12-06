//! Tier 2: Gradient Ramp Editor, Krita Quick Brush/Color HUDs, and Vector Node Overlay
//! (0% `fw-*`, 0% `painter-core` dependencies).

use std::hash::{DefaultHasher, Hasher};

use egui::{
    Color32, CornerRadius, FontId, Mesh, Painter, PointerButton, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, epaint::Vertex,
};

use crate::button::{ButtonVariant, sharp_button, sharp_icon_button};
use crate::canvas_view::CanvasViewTransform;
use crate::chrome::{
    color_cube_picker, sharp_popup_frame, sharp_scrubber, sharp_section_frame, sharp_text_input,
};
use crate::color_picker::parse_picker_hex;
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox, sharp_modal_dialog,
};
use crate::i18n::Strings;
use crate::icons::{PainterIcon, paint_svg_icon};
use crate::options_toolbar_ui::{MeasureUnitUi, compute_measure_metrics};
use crate::size_ui::{TransformRotateHud, paint_transform_overlay_ex};
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UiGradientStop {
    pub pos: f32,
    pub color: [u8; 3],
    pub alpha: f32,
}

/// User-saved custom gradient preset persisted in `gradient_presets.json`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UserGradientPreset {
    pub name: String,
    pub stops: Vec<UiGradientStop>,
}

/// Which preset an active gradient ramp currently tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientPresetRef {
    BuiltIn(usize),
    Custom(usize),
    Detached,
}

/// Read-only view of a built-in gradient preset passed into Tier 2 pickers/dialogs.
#[derive(Debug, Clone)]
pub struct GradientPresetEntry {
    pub name: String,
    pub stops: Vec<UiGradientStop>,
}

/// Tier 2 read-only Gradient Preset Dropdown (`168×22px`) for the options toolbar.
/// Opens a padded `sharp_popup_frame` listing Built-in (read-only lock icon) and Custom presets.
/// Returns `Some(GradientPresetRef)` when the user selects a preset.
pub fn gradient_preset_dropdown(
    ui: &mut Ui,
    active_stops: &[UiGradientStop],
    active_label: &str,
    active_preset: GradientPresetRef,
    reverse: bool,
    builtins: &[GradientPresetEntry],
    customs: &[UserGradientPreset],
) -> Option<GradientPresetRef> {
    let p = sharp_palette(ui.ctx());
    let (dd_rect, dd_resp) = ui.allocate_exact_size(Vec2::new(168.0, 22.0), Sense::click());
    {
        let painter = ui.painter();
        let bg_col = if dd_resp.hovered() {
            p.bg_hover
        } else {
            p.bg_surface
        };
        let border_col = if dd_resp.hovered() {
            p.accent
        } else {
            p.border_strong
        };
        painter.rect_filled(dd_rect, CornerRadius::ZERO, bg_col);
        painter.rect_stroke(
            dd_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border_col),
            StrokeKind::Inside,
        );
        let swatch_rect = Rect::from_min_size(
            Pos2::new(dd_rect.left() + 4.0, dd_rect.top() + 4.0),
            Vec2::new(42.0, 14.0),
        );
        paint_gradient_swatch(
            painter,
            swatch_rect,
            active_stops,
            reverse,
            Stroke::new(1.0, p.border),
        );
        let text_rect = Rect::from_min_max(
            Pos2::new(swatch_rect.right() + 7.0, dd_rect.top()),
            Pos2::new(dd_rect.right() - 18.0, dd_rect.bottom()),
        );
        let galley = painter.layout_no_wrap(
            active_label.to_owned(),
            egui::TextStyle::Small.resolve(ui.style()),
            p.text_primary,
        );
        painter.with_clip_rect(text_rect).galley(
            Pos2::new(text_rect.left(), dd_rect.center().y - galley.size().y * 0.5),
            galley,
            p.text_primary,
        );
        let chev_rect = Rect::from_center_size(
            Pos2::new(dd_rect.right() - 9.0, dd_rect.center().y),
            Vec2::splat(10.0),
        );
        paint_svg_icon(
            painter,
            chev_rect,
            PainterIcon::ChevronDown,
            p.text_secondary,
        );
    }

    let dd_resp = dd_resp.on_hover_text("Gradient Presets");
    let mut picked: Option<GradientPresetRef> = None;
    egui::Popup::menu(&dd_resp)
        .frame(sharp_popup_frame(ui.ctx()))
        .show(|ui| {
            let p = sharp_palette(ui.ctx());
            ui.set_min_width(212.0);
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            ui.label(
                egui::RichText::new("Built-in")
                    .small()
                    .color(p.text_secondary),
            );
            for (idx, b) in builtins.iter().enumerate() {
                let active = active_preset == GradientPresetRef::BuiltIn(idx);
                if render_preset_list_row(ui, &b.stops, &b.name, active, true, 212.0) {
                    picked = Some(GradientPresetRef::BuiltIn(idx));
                    ui.close();
                }
            }
            if !customs.is_empty() {
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new("Custom")
                        .small()
                        .color(p.text_secondary),
                );
                for (idx, c) in customs.iter().enumerate() {
                    let active = active_preset == GradientPresetRef::Custom(idx);
                    if render_preset_list_row(ui, &c.stops, &c.name, active, false, 212.0) {
                        picked = Some(GradientPresetRef::Custom(idx));
                        ui.close();
                    }
                }
            }
        });
    picked
}

fn render_preset_list_row(
    ui: &mut Ui,
    stops: &[UiGradientStop],
    name: &str,
    active: bool,
    read_only: bool,
    width: f32,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let painter = ui.painter();
    let fill = if active {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    let sw_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.top() + 5.0),
        Vec2::new(50.0, 14.0),
    );
    paint_gradient_swatch(
        painter,
        sw_rect,
        stops,
        false,
        Stroke::new(1.0, if active { p.accent } else { p.border }),
    );
    let text_right = if read_only {
        rect.right() - 22.0
    } else {
        rect.right() - 6.0
    };
    let text_rect = Rect::from_min_max(
        Pos2::new(sw_rect.right() + 8.0, rect.top()),
        Pos2::new(text_right, rect.bottom()),
    );
    let galley = painter.layout_no_wrap(
        name.to_owned(),
        egui::TextStyle::Small.resolve(ui.style()),
        p.text_primary,
    );
    painter.with_clip_rect(text_rect).galley(
        Pos2::new(text_rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_primary,
    );
    if read_only {
        let lock_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 12.0, rect.center().y),
            Vec2::splat(10.0),
        );
        paint_svg_icon(painter, lock_rect, PainterIcon::Lock, p.text_secondary);
    }
    resp.clicked()
}

/// Tier 2 state for the Studio 2-Column `Gradient Editor` modal dialog (Pattern C).
pub struct GradientEditorDialogState {
    pub dialog: SharpDialogState,
    pub stops: Vec<UiGradientStop>,
    pub selected_stop: usize,
    pub source_preset: GradientPresetRef,
    pub reverse: bool,
    pub save_as_name: String,
    pub hex_buf: String,
    pub dirty_stops: bool,
}

impl GradientEditorDialogState {
    pub fn open(
        stops: Vec<UiGradientStop>,
        selected_stop: usize,
        source_preset: GradientPresetRef,
        reverse: bool,
        default_name: String,
    ) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(560.0, 388.0), Vec2::new(500.0, 356.0));
        dialog.request_auto_fit();
        let sel = selected_stop.min(stops.len().saturating_sub(1));
        let rgb = stops.get(sel).map(|s| s.color).unwrap_or([0, 0, 0]);
        Self {
            dialog,
            stops,
            selected_stop: sel,
            source_preset,
            reverse,
            save_as_name: default_name,
            hex_buf: format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
            dirty_stops: false,
        }
    }

    pub fn set_selected_stop_color(&mut self, rgb: [u8; 3]) {
        if let Some(st) = self.stops.get_mut(self.selected_stop) {
            st.color = rgb;
            self.dirty_stops = true;
            sync_stop_hex(&self.stops, self.selected_stop, &mut self.hex_buf);
        }
    }
}

fn sync_stop_hex(stops: &[UiGradientStop], selected_stop: usize, hex_buf: &mut String) {
    if let Some(st) = stops.get(selected_stop) {
        *hex_buf = format!("#{:02X}{:02X}{:02X}", st.color[0], st.color[1], st.color[2]);
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GradientEditorOutcome {
    pub applied: bool,
    pub cancelled: bool,
    pub presets_changed: bool,
    pub open_color_picker: Option<[u8; 3]>,
}

/// Tier 2 Studio 2-Column `Gradient Editor` modal dialog (`dim_backdrop: false`).
/// Uses native `color_cube_picker`, `setting_row`, `sharp_scrubber`, `sharp_text_input`,
/// icon-first actions with tooltips, and strict Read-only protection on Built-in presets.
pub fn show_gradient_editor_dialog(
    ctx: &egui::Context,
    dlg: &mut GradientEditorDialogState,
    custom_presets: &mut Vec<UserGradientPreset>,
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    s: &Strings,
) -> GradientEditorOutcome {
    let mut out = GradientEditorOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_gradient_editor_dialog",
        title: "Gradient Editor",
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };

    let modal_out = sharp_modal_dialog(ctx, &mut dlg.dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        let total_w = ui.available_width();

        // 1. Top Section: Full-width Multi-Stop Ramp Editor + Compact Icon Bar
        let mut add_stop = false;
        let mut delete_stop = false;
        let mut distribute_stops = false;
        let prev_selected = dlg.selected_stop;

        sharp_section_frame(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            if gradient_ramp_editor(
                ui,
                "grad_editor_l2_ramp",
                &mut dlg.stops,
                &mut dlg.selected_stop,
            ) {
                dlg.dirty_stops = true;
            }
            let stop_count = dlg.stops.len();
            ui.horizontal(|ui| {
                if sharp_icon_button(
                    ui,
                    PainterIcon::Plus,
                    Vec2::new(24.0, 22.0),
                    false,
                    "Add Stop (or click anywhere on the gradient bar)",
                )
                .clicked()
                {
                    add_stop = true;
                }
                ui.add_enabled_ui(stop_count > 2, |ui| {
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Trash,
                        Vec2::new(24.0, 22.0),
                        false,
                        "Delete Selected Stop (or right-click stop marker)",
                    )
                    .clicked()
                    {
                        delete_stop = true;
                    }
                });
                if sharp_icon_button(
                    ui,
                    PainterIcon::AlignCenterH,
                    Vec2::new(24.0, 22.0),
                    false,
                    "Distribute Stops Evenly (0% to 100%)",
                )
                .clicked()
                {
                    distribute_stops = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    sharp_checkbox(ui, &mut dlg.reverse, s.grad_reverse)
                        .on_hover_text("Reverse gradient direction");
                });
            });
        });

        if dlg.selected_stop != prev_selected {
            sync_stop_hex(&dlg.stops, dlg.selected_stop, &mut dlg.hex_buf);
        }
        if add_stop && !dlg.stops.is_empty() {
            let cur = dlg.selected_stop.min(dlg.stops.len() - 1);
            let next_pos = if cur + 1 < dlg.stops.len() {
                (dlg.stops[cur].pos + dlg.stops[cur + 1].pos) * 0.5
            } else if cur > 0 {
                (dlg.stops[cur - 1].pos + dlg.stops[cur].pos) * 0.5
            } else {
                0.5
            };
            let (col, alpha) = sample_gradient(&dlg.stops, next_pos);
            dlg.stops.push(UiGradientStop {
                pos: next_pos,
                color: col,
                alpha,
            });
            let last_idx = dlg.stops.len() - 1;
            dlg.selected_stop = sort_gradient_stops(&mut dlg.stops, last_idx);
            sync_stop_hex(&dlg.stops, dlg.selected_stop, &mut dlg.hex_buf);
            dlg.dirty_stops = true;
        }
        if delete_stop && dlg.stops.len() > 2 {
            let rm = dlg.selected_stop.min(dlg.stops.len() - 1);
            dlg.stops.remove(rm);
            dlg.selected_stop = rm.min(dlg.stops.len() - 1);
            sync_stop_hex(&dlg.stops, dlg.selected_stop, &mut dlg.hex_buf);
            dlg.dirty_stops = true;
        }
        if distribute_stops && dlg.stops.len() >= 2 {
            let last = (dlg.stops.len() - 1) as f32;
            for (i, st) in dlg.stops.iter_mut().enumerate() {
                st.pos = i as f32 / last;
            }
            dlg.dirty_stops = true;
        }

        // 2. Bottom 2-Column Studio Layout (Left: Native Color Cube, Right: Stop & Preset Form)
        let gutter = 10.0;
        let left_w = 224.0_f32.min((total_w * 0.44).floor());
        let right_w = (total_w - left_w - gutter).max(200.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gutter;

            // Left Column: App's native SV+Hue color_cube_picker + Hex + FG/BG
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    sharp_section_frame(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        let cur_rgb = dlg
                            .stops
                            .get(dlg.selected_stop)
                            .map(|st| st.color)
                            .unwrap_or([0, 0, 0]);
                        if let Some(pick) = color_cube_picker(ui, cur_rgb, 132.0)
                            && let Some(st) = dlg.stops.get_mut(dlg.selected_stop)
                        {
                            st.color = pick.rgb;
                            sync_stop_hex(&dlg.stops, dlg.selected_stop, &mut dlg.hex_buf);
                            dlg.dirty_stops = true;
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (sw_rect, sw_resp) =
                                ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            ui.painter().rect_filled(
                                sw_rect,
                                CornerRadius::ZERO,
                                Color32::from_rgb(cur_rgb[0], cur_rgb[1], cur_rgb[2]),
                            );
                            ui.painter().rect_stroke(
                                sw_rect,
                                CornerRadius::ZERO,
                                Stroke::new(
                                    1.0,
                                    if sw_resp.hovered() {
                                        p.accent
                                    } else {
                                        p.border_strong
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            if sw_resp
                                .on_hover_text("Open Color Picker (Square / Wheel / Sliders / Palette / Screen Picker)")
                                .clicked()
                            {
                                out.open_color_picker = Some(cur_rgb);
                            }
                            let hex_w = (ui.available_width() - 68.0).max(64.0);
                            let hex_resp = sharp_text_input(
                                ui,
                                &mut dlg.hex_buf,
                                "#RRGGBB",
                                Vec2::new(hex_w, 22.0),
                            )
                            .on_hover_text("Hex color (#RRGGBB)");
                            if hex_resp.changed()
                                && let Some(parsed) = parse_picker_hex(&dlg.hex_buf)
                                && let Some(st) = dlg.stops.get_mut(dlg.selected_stop)
                            {
                                st.color = parsed;
                                dlg.dirty_stops = true;
                            }
                            if sharp_button(
                                ui,
                                "FG",
                                None,
                                ButtonVariant::Secondary,
                                Vec2::new(30.0, 22.0),
                            )
                            .on_hover_text("Use Foreground Color")
                            .clicked()
                                && let Some(st) = dlg.stops.get_mut(dlg.selected_stop)
                            {
                                st.color = fg_color;
                                sync_stop_hex(&dlg.stops, dlg.selected_stop, &mut dlg.hex_buf);
                                dlg.dirty_stops = true;
                            }
                            if sharp_button(
                                ui,
                                "BG",
                                None,
                                ButtonVariant::Secondary,
                                Vec2::new(30.0, 22.0),
                            )
                            .on_hover_text("Use Background Color")
                            .clicked()
                                && let Some(st) = dlg.stops.get_mut(dlg.selected_stop)
                            {
                                st.color = bg_color;
                                sync_stop_hex(&dlg.stops, dlg.selected_stop, &mut dlg.hex_buf);
                                dlg.dirty_stops = true;
                            }
                        });
                    });
                },
            );

            // Right Column: Stop Position/Alpha + Preset Save As / Update
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    sharp_section_frame(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);
                        let mut resort = false;
                        if let Some(st) = dlg.stops.get_mut(dlg.selected_stop) {
                            setting_row(ui, "Position", |ui| {
                                let mut pos_pct = (st.pos * 100.0).round();
                                let w = ui.available_width().max(80.0);
                                if sharp_scrubber(ui, "", &mut pos_pct, 0.0..=100.0, "%", w) {
                                    st.pos = (pos_pct / 100.0).clamp(0.0, 1.0);
                                    resort = true;
                                    dlg.dirty_stops = true;
                                }
                            });
                            setting_row(ui, s.grad_stop_alpha, |ui| {
                                let mut alpha_pct = (st.alpha * 100.0).round();
                                let w = ui.available_width().max(80.0);
                                if sharp_scrubber(ui, "", &mut alpha_pct, 0.0..=100.0, "%", w) {
                                    st.alpha = (alpha_pct / 100.0).clamp(0.0, 1.0);
                                    dlg.dirty_stops = true;
                                }
                            });
                        }
                        if resort {
                            dlg.selected_stop =
                                sort_gradient_stops(&mut dlg.stops, dlg.selected_stop);
                        }

                        ui.separator();

                        let is_builtin = matches!(dlg.source_preset, GradientPresetRef::BuiltIn(_));
                        setting_row(ui, "Preset", |ui| {
                            let w = ui.available_width().max(80.0);
                            sharp_text_input(
                                ui,
                                &mut dlg.save_as_name,
                                "Preset name...",
                                Vec2::new(w, 24.0),
                            )
                            .on_hover_text("Name for saving as a custom preset");
                        });

                        let btn_w = ((ui.available_width() - 6.0) * 0.5).max(80.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if sharp_button(
                                ui,
                                "Save As",
                                Some(PainterIcon::Save),
                                ButtonVariant::Secondary,
                                Vec2::new(btn_w, 24.0),
                            )
                            .on_hover_text("Save as a new custom preset")
                            .clicked()
                            {
                                let trimmed = dlg.save_as_name.trim();
                                let name = if trimmed.is_empty() {
                                    format!("Custom {}", custom_presets.len() + 1)
                                } else {
                                    trimmed.to_owned()
                                };
                                custom_presets.push(UserGradientPreset {
                                    name,
                                    stops: dlg.stops.clone(),
                                });
                                dlg.source_preset =
                                    GradientPresetRef::Custom(custom_presets.len() - 1);
                                dlg.dirty_stops = false;
                                out.presets_changed = true;
                            }

                            let can_update =
                                matches!(dlg.source_preset, GradientPresetRef::Custom(_));
                            ui.add_enabled_ui(can_update, |ui| {
                                let tip = if is_builtin {
                                    "Built-in presets are read-only — use Save As"
                                } else {
                                    "Overwrite this custom preset"
                                };
                                if sharp_button(
                                    ui,
                                    "Update",
                                    Some(if is_builtin {
                                        PainterIcon::Lock
                                    } else {
                                        PainterIcon::Check
                                    }),
                                    ButtonVariant::Secondary,
                                    Vec2::new(btn_w, 24.0),
                                )
                                .on_hover_text(tip)
                                .clicked()
                                    && let GradientPresetRef::Custom(idx) = dlg.source_preset
                                    && let Some(preset) = custom_presets.get_mut(idx)
                                {
                                    preset.stops = dlg.stops.clone();
                                    dlg.dirty_stops = false;
                                    out.presets_changed = true;
                                }
                            });
                        });
                    });
                },
            );
        });
    });

    if modal_out.ok {
        out.applied = true;
    } else if modal_out.cancel {
        out.cancelled = true;
    }
    out
}

/// Tier 2 state for the Master–Detail `Manage Gradient Presets` modal dialog (Pattern D).
pub struct GradientManagerDialogState {
    pub dialog: SharpDialogState,
    pub search_query: String,
    pub selected: GradientPresetRef,
    pub renaming: bool,
    pub rename_buf: String,
}

impl GradientManagerDialogState {
    pub fn open(active: GradientPresetRef) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(540.0, 412.0), Vec2::new(480.0, 360.0));
        dialog.request_auto_fit();
        let selected = match active {
            GradientPresetRef::Detached => GradientPresetRef::BuiltIn(0),
            other => other,
        };
        Self {
            dialog,
            search_query: String::new(),
            selected,
            renaming: false,
            rename_buf: String::new(),
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GradientManagerOutcome {
    pub closed: bool,
    pub use_preset: Option<GradientPresetRef>,
    pub edit_custom: Option<usize>,
    pub presets_changed: bool,
}

/// Tier 2 Master–Detail `Manage Gradient Presets` modal dialog (Pattern D).
/// Left: Search + clean scrollable list (`[Swatch] Name` + `Lock`).
/// Right: Large preview + uniform full-width actions (Built-in strictly Read-only).
pub fn show_gradient_manager_dialog(
    ctx: &egui::Context,
    mgr: &mut GradientManagerDialogState,
    builtins: &[GradientPresetEntry],
    custom_presets: &mut Vec<UserGradientPreset>,
    active_stops: &[UiGradientStop],
    s: &Strings,
) -> GradientManagerOutcome {
    let mut out = GradientManagerOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_gradient_manager_dialog",
        title: "Gradient Presets",
        ok_label: "Close",
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };

    // Clamp selected custom index if list shrank
    if let GradientPresetRef::Custom(idx) = mgr.selected
        && idx >= custom_presets.len()
    {
        mgr.selected = if custom_presets.is_empty() {
            GradientPresetRef::BuiltIn(0)
        } else {
            GradientPresetRef::Custom(custom_presets.len() - 1)
        };
        mgr.renaming = false;
    }

    let modal_out = sharp_modal_dialog(ctx, &mut mgr.dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        let total_w = ui.available_width();
        let gutter = 10.0;
        let detail_w = 192.0_f32;
        let master_w = (total_w - detail_w - gutter).max(200.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gutter;

            // Left Column (Master): Search + Clean Scrollable List
            ui.allocate_ui_with_layout(
                Vec2::new(master_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let search_w = (ui.available_width() - 28.0).max(80.0);
                        sharp_text_input(
                            ui,
                            &mut mgr.search_query,
                            "Search...",
                            Vec2::new(search_w, 24.0),
                        );
                        if sharp_icon_button(
                            ui,
                            PainterIcon::Plus,
                            Vec2::new(24.0, 24.0),
                            false,
                            "Save active gradient as a new custom preset",
                        )
                        .clicked()
                        {
                            let name = format!("Custom {}", custom_presets.len() + 1);
                            custom_presets.push(UserGradientPreset {
                                name,
                                stops: active_stops.to_vec(),
                            });
                            mgr.selected = GradientPresetRef::Custom(custom_presets.len() - 1);
                            mgr.renaming = false;
                            out.presets_changed = true;
                        }
                    });

                    let q = mgr.search_query.trim().to_lowercase();
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(egui::Margin::same(4))
                        .corner_radius(CornerRadius::ZERO)
                        .show(ui, |ui| {
                            let list_w = ui.available_width();
                            egui::ScrollArea::vertical()
                                .id_salt("grad_mgr_master_list")
                                .max_height(272.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                    let row_w = ui.available_width().min(list_w);
                                    ui.label(
                                        egui::RichText::new("Built-in")
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                    for (idx, b) in builtins.iter().enumerate() {
                                        if !q.is_empty() && !b.name.to_lowercase().contains(&q) {
                                            continue;
                                        }
                                        let sel = mgr.selected == GradientPresetRef::BuiltIn(idx);
                                        if render_preset_list_row(
                                            ui, &b.stops, &b.name, sel, true, row_w,
                                        ) {
                                            mgr.selected = GradientPresetRef::BuiltIn(idx);
                                            mgr.renaming = false;
                                        }
                                    }
                                    if !custom_presets.is_empty() {
                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(2.0);
                                        ui.label(
                                            egui::RichText::new("Custom")
                                                .small()
                                                .color(p.text_secondary),
                                        );
                                        for (idx, c) in custom_presets.iter().enumerate() {
                                            if !q.is_empty() && !c.name.to_lowercase().contains(&q)
                                            {
                                                continue;
                                            }
                                            let sel =
                                                mgr.selected == GradientPresetRef::Custom(idx);
                                            if render_preset_list_row(
                                                ui, &c.stops, &c.name, sel, false, row_w,
                                            ) {
                                                mgr.selected = GradientPresetRef::Custom(idx);
                                                mgr.renaming = false;
                                            }
                                        }
                                    }
                                });
                        });
                },
            );

            // Right Column (Detail): Large Preview + Uniform Full-Width Actions
            ui.allocate_ui_with_layout(
                Vec2::new(detail_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    sharp_section_frame(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        let inner_w = ui.available_width();
                        let (sel_name, sel_stops, is_builtin) = match mgr.selected {
                            GradientPresetRef::BuiltIn(idx) => {
                                if let Some(b) = builtins.get(idx) {
                                    (b.name.clone(), b.stops.clone(), true)
                                } else {
                                    (String::new(), Vec::new(), true)
                                }
                            }
                            GradientPresetRef::Custom(idx) => {
                                if let Some(c) = custom_presets.get(idx) {
                                    (c.name.clone(), c.stops.clone(), false)
                                } else {
                                    (String::new(), Vec::new(), false)
                                }
                            }
                            GradientPresetRef::Detached => (String::new(), Vec::new(), true),
                        };

                        // Large preview swatch
                        let (prev_rect, _) =
                            ui.allocate_exact_size(Vec2::new(inner_w, 42.0), Sense::hover());
                        paint_gradient_swatch(
                            ui.painter(),
                            prev_rect,
                            &sel_stops,
                            false,
                            Stroke::new(1.0, p.border_strong),
                        );

                        // Title or inline rename input
                        if mgr.renaming
                            && let GradientPresetRef::Custom(idx) = mgr.selected
                        {
                            let mut commit = false;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let inp_w = (inner_w - 28.0).max(60.0);
                                let te = sharp_text_input(
                                    ui,
                                    &mut mgr.rename_buf,
                                    "Name...",
                                    Vec2::new(inp_w, 24.0),
                                );
                                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    commit = true;
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Check,
                                    Vec2::new(24.0, 24.0),
                                    false,
                                    "Confirm Rename",
                                )
                                .clicked()
                                {
                                    commit = true;
                                }
                            });
                            if commit {
                                let trimmed = mgr.rename_buf.trim();
                                if !trimmed.is_empty()
                                    && let Some(c) = custom_presets.get_mut(idx)
                                {
                                    c.name = trimmed.to_owned();
                                    out.presets_changed = true;
                                }
                                mgr.renaming = false;
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if is_builtin {
                                    let (lk, lk_resp) =
                                        ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                                    paint_svg_icon(
                                        ui.painter(),
                                        lk,
                                        PainterIcon::Lock,
                                        p.text_secondary,
                                    );
                                    lk_resp.on_hover_text("Built-in preset (Read-only)");
                                }
                                ui.label(
                                    egui::RichText::new(&sel_name)
                                        .strong()
                                        .color(p.text_primary),
                                );
                            });
                        }

                        ui.label(
                            egui::RichText::new(format!("{} stops", sel_stops.len()))
                                .small()
                                .color(p.text_secondary),
                        );
                        ui.separator();

                        // Uniform full-width action buttons
                        if sharp_button(
                            ui,
                            "Use",
                            Some(PainterIcon::Check),
                            ButtonVariant::Primary,
                            Vec2::new(inner_w, 24.0),
                        )
                        .on_hover_text("Apply this preset to Gradient Tool")
                        .clicked()
                        {
                            out.use_preset = Some(mgr.selected);
                        }

                        if sharp_button(
                            ui,
                            "Duplicate",
                            Some(PainterIcon::Plus),
                            ButtonVariant::Secondary,
                            Vec2::new(inner_w, 24.0),
                        )
                        .on_hover_text("Create an editable custom copy")
                        .clicked()
                            && !sel_stops.is_empty()
                        {
                            custom_presets.push(UserGradientPreset {
                                name: format!("{sel_name} Copy"),
                                stops: sel_stops.clone(),
                            });
                            mgr.selected = GradientPresetRef::Custom(custom_presets.len() - 1);
                            mgr.renaming = false;
                            out.presets_changed = true;
                        }

                        if let GradientPresetRef::Custom(idx) = mgr.selected {
                            if sharp_button(
                                ui,
                                "Edit",
                                Some(PainterIcon::Sliders),
                                ButtonVariant::Secondary,
                                Vec2::new(inner_w, 24.0),
                            )
                            .on_hover_text("Open in Gradient Editor")
                            .clicked()
                            {
                                out.use_preset = Some(GradientPresetRef::Custom(idx));
                                out.edit_custom = Some(idx);
                            }

                            if sharp_button(
                                ui,
                                "Rename",
                                None,
                                ButtonVariant::Secondary,
                                Vec2::new(inner_w, 24.0),
                            )
                            .on_hover_text("Rename this custom preset")
                            .clicked()
                            {
                                mgr.renaming = true;
                                mgr.rename_buf = sel_name.clone();
                            }

                            let half_w = ((inner_w - 4.0) * 0.5).max(40.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.add_enabled_ui(idx > 0, |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::ChevronUp,
                                        Vec2::new(half_w, 24.0),
                                        false,
                                        "Move Up",
                                    )
                                    .clicked()
                                    {
                                        custom_presets.swap(idx, idx - 1);
                                        mgr.selected = GradientPresetRef::Custom(idx - 1);
                                        out.presets_changed = true;
                                    }
                                });
                                ui.add_enabled_ui(idx + 1 < custom_presets.len(), |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::ChevronDown,
                                        Vec2::new(half_w, 24.0),
                                        false,
                                        "Move Down",
                                    )
                                    .clicked()
                                    {
                                        custom_presets.swap(idx, idx + 1);
                                        mgr.selected = GradientPresetRef::Custom(idx + 1);
                                        out.presets_changed = true;
                                    }
                                });
                            });

                            if sharp_button(
                                ui,
                                "Delete",
                                Some(PainterIcon::Trash),
                                ButtonVariant::Danger,
                                Vec2::new(inner_w, 24.0),
                            )
                            .on_hover_text("Delete this custom preset")
                            .clicked()
                            {
                                custom_presets.remove(idx);
                                mgr.renaming = false;
                                out.presets_changed = true;
                            }
                        }
                    });
                },
            );
        });
    });

    if modal_out.ok || modal_out.cancel {
        out.closed = true;
    }
    out
}

const RAMP_BAR_HEIGHT: f32 = 22.0;
const RAMP_MARKER_STRIP_HEIGHT: f32 = 14.0;
const RAMP_SAMPLE_STRIPS: usize = 64;
const STOP_HIT_RADIUS_PX: f32 = 9.0;

/// Sample multi-stop gradient `(rgb, alpha)` at normalized position `t` in `0.0..=1.0`.
pub fn sample_gradient(stops: &[UiGradientStop], t: f32) -> ([u8; 3], f32) {
    if stops.is_empty() {
        return ([0, 0, 0], 1.0);
    }
    let t = t.clamp(0.0, 1.0);
    let mut left: Option<UiGradientStop> = None;
    let mut right: Option<UiGradientStop> = None;

    for &s in stops {
        if s.pos <= t && left.is_none_or(|cur| s.pos >= cur.pos) {
            left = Some(s);
        }
        if s.pos >= t && right.is_none_or(|cur| s.pos <= cur.pos) {
            right = Some(s);
        }
    }

    match (left, right) {
        (None, Some(r)) => (r.color, r.alpha.clamp(0.0, 1.0)),
        (Some(l), None) => (l.color, l.alpha.clamp(0.0, 1.0)),
        (Some(l), Some(r)) => {
            let span = r.pos - l.pos;
            if span <= 1e-6 {
                return (l.color, l.alpha.clamp(0.0, 1.0));
            }
            let f = ((t - l.pos) / span).clamp(0.0, 1.0);
            let lerp_u8 = |a: u8, b: u8| -> u8 {
                (a as f32 + (b as f32 - a as f32) * f)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let rgb = [
                lerp_u8(l.color[0], r.color[0]),
                lerp_u8(l.color[1], r.color[1]),
                lerp_u8(l.color[2], r.color[2]),
            ];
            let alpha = (l.alpha + (r.alpha - l.alpha) * f).clamp(0.0, 1.0);
            (rgb, alpha)
        }
        (None, None) => ([0, 0, 0], 1.0),
    }
}

/// Sort `stops` by ascending `pos`, returning the new index of `tracked_idx`.
pub fn sort_gradient_stops(stops: &mut Vec<UiGradientStop>, tracked_idx: usize) -> usize {
    sort_stops_tracking(stops, tracked_idx)
}

/// Paint a sharp multi-stop gradient swatch over a transparency checkerboard.
pub fn paint_gradient_swatch(
    painter: &Painter,
    rect: Rect,
    stops: &[UiGradientStop],
    reverse: bool,
    border: Stroke,
) {
    let inner = rect.shrink(1.0);
    paint_checkerboard(painter, inner);
    if !stops.is_empty() {
        let inner_w = inner.width().max(1.0);
        let steps = (inner_w.ceil() as usize).clamp(24, RAMP_SAMPLE_STRIPS);
        for i in 0..steps {
            let mut t = (i as f32 + 0.5) / steps as f32;
            if reverse {
                t = 1.0 - t;
            }
            let (rgb, alpha) = sample_gradient(stops, t);
            let x0 = inner.left() + (i as f32 / steps as f32) * inner_w;
            let x1 = inner.left() + ((i + 1) as f32 / steps as f32) * inner_w;
            let strip =
                Rect::from_min_max(Pos2::new(x0, inner.top()), Pos2::new(x1, inner.bottom()));
            let col = Color32::from_rgba_unmultiplied(
                rgb[0],
                rgb[1],
                rgb[2],
                (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            );
            painter.rect_filled(strip, CornerRadius::ZERO, col);
        }
    }
    painter.rect_stroke(rect, CornerRadius::ZERO, border, StrokeKind::Inside);
}

/// Clickable sharp gradient preview button (for toolbar trigger or preset thumbnail grid).
pub fn gradient_swatch_button(
    ui: &mut Ui,
    stops: &[UiGradientStop],
    reverse: bool,
    size: Vec2,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let p = sharp_palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let border = if active {
        Stroke::new(1.5, p.accent)
    } else if resp.hovered() {
        Stroke::new(1.0, p.accent_hover)
    } else {
        Stroke::new(1.0, p.border_strong)
    };
    paint_gradient_swatch(ui.painter(), rect, stops, reverse, border);
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

fn sort_stops_tracking(stops: &mut Vec<UiGradientStop>, tracked_idx: usize) -> usize {
    if stops.is_empty() {
        return 0;
    }
    let mut indexed: Vec<(usize, UiGradientStop)> = stops.iter().copied().enumerate().collect();
    indexed.sort_by(|a, b| a.1.pos.total_cmp(&b.1.pos).then_with(|| a.0.cmp(&b.0)));
    let mut new_tracked = 0;
    stops.clear();
    for (new_i, (orig_i, stop)) in indexed.into_iter().enumerate() {
        if orig_i == tracked_idx {
            new_tracked = new_i;
        }
        stops.push(stop);
    }
    new_tracked
}

fn insert_gradient_stop(stops: &mut Vec<UiGradientStop>, pos: f32) -> usize {
    let pos = pos.clamp(0.0, 1.0);
    let (color, alpha) = sample_gradient(stops, pos);
    stops.push(UiGradientStop { pos, color, alpha });
    let inserted_orig_idx = stops.len() - 1;
    sort_stops_tracking(stops, inserted_orig_idx)
}

fn nearest_stop_idx(
    stops: &[UiGradientStop],
    bar_inner: Rect,
    ptr_x: f32,
    max_dist: f32,
) -> Option<usize> {
    let w = bar_inner.width().max(1.0);
    stops
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let sx = bar_inner.left() + s.pos.clamp(0.0, 1.0) * w;
            let d = (sx - ptr_x).abs();
            (d <= max_dist).then_some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn paint_checkerboard(painter: &Painter, rect: Rect) {
    let clipped = painter.with_clip_rect(rect);
    let cell = 5.0_f32;
    let light = Color32::from_gray(196);
    let dark = Color32::from_gray(136);
    clipped.rect_filled(rect, CornerRadius::ZERO, light);
    let cols = (rect.width() / cell).ceil() as usize;
    let rows = (rect.height() / cell).ceil() as usize;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                let cr = Rect::from_min_size(
                    Pos2::new(rect.left() + c as f32 * cell, rect.top() + r as f32 * cell),
                    Vec2::splat(cell),
                );
                clipped.rect_filled(cr, CornerRadius::ZERO, dark);
            }
        }
    }
}

fn paint_stop_marker(painter: &Painter, x: f32, top_y: f32, fill: Color32, border: Stroke) {
    // Sharp 9x11 pentagonal marker pointing up toward the ramp bar
    let half_w = 4.5_f32;
    let shoulder_y = top_y + 4.0;
    let bottom_y = top_y + 11.0;
    let pts = vec![
        Pos2::new(x, top_y),
        Pos2::new(x + half_w, shoulder_y),
        Pos2::new(x + half_w, bottom_y),
        Pos2::new(x - half_w, bottom_y),
        Pos2::new(x - half_w, shoulder_y),
    ];
    painter.add(Shape::convex_polygon(pts, fill, border));
}

/// Interactive multi-stop gradient ramp bar with click-to-insert and draggable/removable stop markers.
///
/// Returns `true` if `stops` was modified (stop added, moved, or deleted).
pub fn gradient_ramp_editor(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    stops: &mut Vec<UiGradientStop>,
    selected_idx: &mut usize,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;

    if !stops.is_empty() {
        *selected_idx = (*selected_idx).min(stops.len() - 1);
    } else {
        *selected_idx = 0;
    }

    let width = if ui.layout().main_dir().is_horizontal() {
        ui.available_width().clamp(120.0, 220.0)
    } else {
        ui.available_width().max(120.0)
    };

    let mut hasher = DefaultHasher::new();
    id_salt.hash(&mut hasher);
    let drag_state_id = ui.scope_id().with(hasher.finish()).with("grad_drag_idx");

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
        ui.set_width(width);

        // 1. Horizontal ramp bar (22px)
        let (bar_rect, bar_resp) =
            ui.allocate_exact_size(Vec2::new(width, RAMP_BAR_HEIGHT), Sense::click());
        let bar_inner = bar_rect.shrink(1.0);

        if bar_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if bar_resp.clicked()
            && let Some(ptr) = bar_resp.interact_pointer_pos()
        {
            let pos = ((ptr.x - bar_inner.left()) / bar_inner.width().max(1.0)).clamp(0.0, 1.0);
            *selected_idx = insert_gradient_stop(stops, pos);
            changed = true;
        }

        {
            let painter = ui.painter();
            paint_checkerboard(painter, bar_inner);
            if !stops.is_empty() {
                let inner_w = bar_inner.width().max(1.0);
                for i in 0..RAMP_SAMPLE_STRIPS {
                    let t = (i as f32 + 0.5) / RAMP_SAMPLE_STRIPS as f32;
                    let (rgb, alpha) = sample_gradient(stops, t);
                    let x0 = bar_inner.left() + (i as f32 / RAMP_SAMPLE_STRIPS as f32) * inner_w;
                    let x1 =
                        bar_inner.left() + ((i + 1) as f32 / RAMP_SAMPLE_STRIPS as f32) * inner_w;
                    let strip = Rect::from_min_max(
                        Pos2::new(x0, bar_inner.top()),
                        Pos2::new(x1, bar_inner.bottom()),
                    );
                    let col = Color32::from_rgba_unmultiplied(
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
                    );
                    painter.rect_filled(strip, CornerRadius::ZERO, col);
                }
            }
            painter.rect_stroke(
                bar_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
        }

        // 2. Stop marker strip (14px)
        let (strip_rect, strip_resp) = ui.allocate_exact_size(
            Vec2::new(width, RAMP_MARKER_STRIP_HEIGHT),
            Sense::click_and_drag(),
        );

        let mut active_drag = ui
            .data_mut(|d| d.get_temp::<Option<usize>>(drag_state_id))
            .flatten();

        if strip_resp.secondary_clicked()
            && stops.len() > 2
            && let Some(ptr) = strip_resp.interact_pointer_pos()
            && let Some(rm_idx) = nearest_stop_idx(stops, bar_inner, ptr.x, STOP_HIT_RADIUS_PX)
        {
            stops.remove(rm_idx);
            if *selected_idx >= stops.len() {
                *selected_idx = stops.len() - 1;
            } else if rm_idx < *selected_idx {
                *selected_idx -= 1;
            }
            active_drag = None;
            changed = true;
        }

        let primary_down = ui.input(|i| i.pointer.primary_down());
        if primary_down
            && active_drag.is_none()
            && (strip_resp.is_pointer_button_down_on()
                || strip_resp.clicked_by(PointerButton::Primary))
            && let Some(ptr) = strip_resp.interact_pointer_pos()
            && let Some(hit_idx) = nearest_stop_idx(stops, bar_inner, ptr.x, STOP_HIT_RADIUS_PX)
        {
            *selected_idx = hit_idx;
            active_drag = Some(hit_idx);
        }

        if primary_down
            && let Some(drag_idx) = active_drag
            && drag_idx < stops.len()
            && strip_resp.dragged_by(PointerButton::Primary)
            && let Some(ptr) = strip_resp.interact_pointer_pos()
        {
            let new_pos = ((ptr.x - bar_inner.left()) / bar_inner.width().max(1.0)).clamp(0.0, 1.0);
            if (stops[drag_idx].pos - new_pos).abs() > 1e-5 {
                stops[drag_idx].pos = new_pos;
                let new_idx = sort_stops_tracking(stops, drag_idx);
                *selected_idx = new_idx;
                active_drag = Some(new_idx);
                changed = true;
            }
        }

        if active_drag.is_some()
            || strip_resp
                .hover_pos()
                .and_then(|pos| nearest_stop_idx(stops, bar_inner, pos.x, STOP_HIT_RADIUS_PX))
                .is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        if !primary_down {
            active_drag = None;
        }
        ui.data_mut(|d| d.insert_temp(drag_state_id, active_drag));

        // Paint markers (draw unselected first, selected last so it stays crisp on top)
        let painter = ui.painter();
        let marker_top = strip_rect.top() + 1.5;
        let inner_w = bar_inner.width().max(1.0);
        for (i, stop) in stops.iter().enumerate() {
            if i == *selected_idx {
                continue;
            }
            let x = bar_inner.left() + stop.pos.clamp(0.0, 1.0) * inner_w;
            let fill = Color32::from_rgb(stop.color[0], stop.color[1], stop.color[2]);
            paint_stop_marker(
                painter,
                x,
                marker_top,
                fill,
                Stroke::new(1.0, p.border_strong),
            );
        }
        if let Some(stop) = stops.get(*selected_idx) {
            let x = bar_inner.left() + stop.pos.clamp(0.0, 1.0) * inner_w;
            let fill = Color32::from_rgb(stop.color[0], stop.color[1], stop.color[2]);
            paint_stop_marker(painter, x, marker_top, fill, Stroke::new(1.5, p.accent));
        }
    });

    changed
}

fn paint_semicircle_band(
    painter: &Painter,
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    start_angle: f32,
    end_angle: f32,
    color: Color32,
) {
    const SEGS: usize = 32;
    let mut mesh = Mesh::default();
    let uv = Pos2::ZERO;
    for i in 0..=SEGS {
        let t = i as f32 / SEGS as f32;
        let angle = start_angle + (end_angle - start_angle) * t;
        let (sa, ca) = angle.sin_cos();
        let inner_pos = Pos2::new(center.x + ca * inner_r, center.y + sa * inner_r);
        let outer_pos = Pos2::new(center.x + ca * outer_r, center.y + sa * outer_r);
        mesh.vertices.push(Vertex {
            pos: inner_pos,
            uv,
            color,
        });
        mesh.vertices.push(Vertex {
            pos: outer_pos,
            uv,
            color,
        });
    }
    for i in 0..SEGS {
        let base = (i * 2) as u32;
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paint Krita/Photoshop-style 2-half eyedropper comparison ring around `center`.
///
/// Top semicircle shows `sampled_rgb`; bottom semicircle shows `current_fg_rgb`.
pub fn paint_eyedropper_ring(
    painter: &Painter,
    center: Pos2,
    sampled_rgb: [u8; 3],
    current_fg_rgb: [u8; 3],
) {
    let inner_r = 22.0_f32;
    let outer_r = 32.0_f32;

    let sampled_col = Color32::from_rgb(sampled_rgb[0], sampled_rgb[1], sampled_rgb[2]);
    let fg_col = Color32::from_rgb(current_fg_rgb[0], current_fg_rgb[1], current_fg_rgb[2]);

    // Top half (angle PI..TAU in screen coords where -Y is up)
    paint_semicircle_band(
        painter,
        center,
        inner_r,
        outer_r,
        std::f32::consts::PI,
        std::f32::consts::TAU,
        sampled_col,
    );
    // Bottom half (angle 0..PI)
    paint_semicircle_band(
        painter,
        center,
        inner_r,
        outer_r,
        0.0,
        std::f32::consts::PI,
        fg_col,
    );

    // Crisp 1px dark + light outer & inner strokes
    let dark = Color32::from_rgba_unmultiplied(0, 0, 0, 220);
    let light = Color32::from_rgba_unmultiplied(255, 255, 255, 220);
    painter.circle_stroke(center, outer_r + 0.5, Stroke::new(1.0, dark));
    painter.circle_stroke(center, outer_r - 0.5, Stroke::new(1.0, light));
    painter.circle_stroke(center, inner_r - 0.5, Stroke::new(1.0, dark));
    painter.circle_stroke(center, inner_r + 0.5, Stroke::new(1.0, light));

    // Tiny 1px crosshair at center
    let arm = 4.0_f32;
    painter.line_segment(
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        Stroke::new(2.0, dark),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
        Stroke::new(2.0, dark),
    );
    painter.line_segment(
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        Stroke::new(1.0, Color32::WHITE),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
        Stroke::new(1.0, Color32::WHITE),
    );
}

/// Paint Krita-style Shift+Drag live brush size HUD circle and sharp pixel-size badge.
pub fn paint_brush_size_hud(
    painter: &Painter,
    center: Pos2,
    radius_screen_px: f32,
    size_doc_px: f32,
) {
    let r = radius_screen_px.max(2.0);
    painter.circle_stroke(
        center,
        r + 0.5,
        Stroke::new(1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 220)),
    );
    painter.circle_stroke(center, r, Stroke::new(1.0, Color32::WHITE));

    let label = format!("{size_doc_px:.0} px");
    let galley = painter.layout_no_wrap(label, FontId::proportional(11.0), Color32::WHITE);
    let badge_size = galley.size() + Vec2::new(10.0, 6.0);
    let badge_rect = Rect::from_center_size(
        Pos2::new(center.x, center.y - r - badge_size.y * 0.5 - 6.0),
        badge_size,
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(22, 24, 28, 232),
    );
    painter.rect_stroke(
        badge_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_rgb(84, 90, 102)),
        StrokeKind::Inside,
    );
    painter.galley(
        badge_rect.center() - galley.size() * 0.5,
        galley,
        Color32::WHITE,
    );
}

/// Paint Bezier vector path nodes & tangent handles in screen space.
///
/// `nodes[i]` is `([pos, handle_in, handle_out], smooth)`.
pub fn paint_vector_nodes_overlay(
    painter: &Painter,
    nodes: &[([Pos2; 3], bool)],
    closed: bool,
    selected_node: Option<usize>,
) {
    if nodes.is_empty() {
        return;
    }
    let accent = Color32::from_rgb(64, 156, 255);
    let guide_col = Color32::from_rgba_unmultiplied(64, 156, 255, 130);
    let handle_stroke = Color32::from_rgba_unmultiplied(255, 255, 255, 220);

    if nodes.len() >= 2 {
        let pts: Vec<Pos2> = nodes.iter().map(|([pos, _, _], _)| *pos).collect();
        if closed && nodes.len() >= 3 {
            painter.add(Shape::closed_line(pts, Stroke::new(1.0, guide_col)));
        } else {
            painter.add(Shape::line(pts, Stroke::new(1.0, guide_col)));
        }
    }

    for (i, &([pos, handle_in, handle_out], _smooth)) in nodes.iter().enumerate() {
        for handle in [handle_in, handle_out] {
            if pos.distance(handle) > 1.5 {
                painter.line_segment([pos, handle], Stroke::new(1.0, accent));
                painter.circle_filled(handle, 3.5, accent);
                painter.circle_stroke(handle, 3.5, Stroke::new(1.0, handle_stroke));
            }
        }

        let node_rect = Rect::from_center_size(pos, Vec2::splat(7.0));
        if Some(i) == selected_node {
            painter.rect_filled(node_rect, CornerRadius::ZERO, accent);
            painter.rect_stroke(
                node_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, Color32::WHITE),
                StrokeKind::Inside,
            );
        } else {
            painter.rect_filled(node_rect, CornerRadius::ZERO, Color32::WHITE);
            painter.rect_stroke(
                node_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, accent),
                StrokeKind::Inside,
            );
        }
    }
}

/// Symmetry axis overlay display mode (Tier 2 DTO).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiSymmetryOverlayMode {
    #[default]
    None,
    Horizontal,
    Vertical,
    Quad,
    Radial,
}

/// Pure symmetry overlay configuration in document coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiSymmetryOverlayConfig {
    pub mode: UiSymmetryOverlayMode,
    pub center_doc: [f32; 2],
    pub show_axis: bool,
    pub radial_segments: u8,
}

/// Pure Bezier anchor node + tangent handles in document coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiVectorOverlayNode {
    pub pos: [f32; 2],
    pub h_in: [f32; 2],
    pub h_out: [f32; 2],
    pub smooth: bool,
}

/// Pure Live Corner Widget descriptor in document coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiCornerWidgetOverlay {
    pub vertex_doc: [f32; 2],
    pub inward_dir: [f32; 2],
    pub current_radius: f32,
}

/// Pre-flattened path preview entry for [`UiVectorEditOverlayProps`].
#[derive(Debug, Clone)]
pub struct UiVectorEditPathPreview {
    pub poly_doc: Vec<[f32; 2]>,
    pub closed: bool,
    pub is_active: bool,
}

/// Pure props for rendering the Vector Edit canvas overlay.
pub struct UiVectorEditOverlayProps<'a> {
    pub paths: &'a [UiVectorEditPathPreview],
    pub active_nodes: &'a [UiVectorOverlayNode],
    pub active_closed: bool,
    pub selected_node_idx: Option<usize>,
    pub accent: Color32,
}

/// Node & tangent-handle state for [`UiDirectSelectOverlayProps`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiDirectSelectNodeOverlay {
    pub node: UiVectorOverlayNode,
    pub is_selected: bool,
    pub is_hovered: bool,
    pub show_handles: bool,
    pub handle_in_hovered: bool,
    pub handle_out_hovered: bool,
}

/// Live corner widget state for [`UiDirectSelectOverlayProps`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiDirectSelectCornerOverlay {
    pub widget: UiCornerWidgetOverlay,
    pub hovered: bool,
    pub active_hud_radius: Option<f32>,
}

/// Pure props for rendering the Direct Selection overlay.
pub struct UiDirectSelectOverlayProps<'a> {
    pub path_polylines_doc: &'a [Vec<[f32; 2]>],
    pub blend_keyframe_polylines_doc: &'a [Vec<[f32; 2]>],
    pub selected_segment_poly_doc: Option<&'a [[f32; 2]]>,
    pub hovered_segment_poly_doc: Option<&'a [[f32; 2]]>,
    pub nodes: &'a [UiDirectSelectNodeOverlay],
    pub corner_widgets: &'a [UiDirectSelectCornerOverlay],
    pub marquee_doc: Option<[f32; 4]>,
    pub accent: Color32,
}

/// Selected shape preview + optional Live Blend spine anchor points in document coordinates.
#[derive(Debug, Clone)]
pub struct UiSelectShapeItemPreview {
    pub poly_doc: Vec<[f32; 2]>,
    pub closed: bool,
    pub spine_anchors_doc: Vec<[f32; 2]>,
}

/// Pure props for rendering the SelectShape (object-level) overlay.
pub struct UiSelectShapeOverlayProps<'a> {
    pub selected_items: &'a [UiSelectShapeItemPreview],
    pub obb_corners_doc: Option<[[f32; 2]; 4]>,
    pub custom_pivot_doc: Option<[f32; 2]>,
    pub rotate_hud: Option<TransformRotateHud>,
    pub marquee_rect_doc: Option<[f32; 4]>,
    pub accent: Color32,
}

fn paint_dashed_segment(painter: &Painter, a: Pos2, b: Pos2, dash: f32, gap: f32, stroke: Stroke) {
    let delta = b - a;
    let len = delta.length();
    if len <= 1e-3 {
        return;
    }
    let dir = delta / len;
    let mut t = 0.0_f32;
    while t < len {
        let t1 = (t + dash).min(len);
        painter.line_segment([a + dir * t, a + dir * t1], stroke);
        t = t1 + gap;
    }
}

fn map_overlay_nodes_to_screen(
    tf: &CanvasViewTransform,
    nodes: &[UiVectorOverlayNode],
) -> Vec<([Pos2; 3], bool)> {
    nodes
        .iter()
        .map(|n| {
            (
                [
                    tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1])),
                    tf.map_to_widget(Pos2::new(n.h_in[0], n.h_in[1])),
                    tf.map_to_widget(Pos2::new(n.h_out[0], n.h_out[1])),
                ],
                n.smooth,
            )
        })
        .collect()
}

/// Compute screen-space position of a [`UiCornerWidgetOverlay`] along its inward bisector at
/// `max(14px_screen, current_radius_screen)`.
pub fn corner_widget_screen_pos_ui(tf: &CanvasViewTransform, w: &UiCornerWidgetOverlay) -> Pos2 {
    let v_scr = tf.map_to_widget(Pos2::new(w.vertex_doc[0], w.vertex_doc[1]));
    let tip_scr = tf.map_to_widget(Pos2::new(
        w.vertex_doc[0] + w.inward_dir[0],
        w.vertex_doc[1] + w.inward_dir[1],
    ));
    let dir_scr = (tip_scr - v_scr).normalized();
    let dist_scr = (w.current_radius * tf.zoom() as f32).max(14.0);
    v_scr + dir_scr * dist_scr
}

/// Paint crisp `start -> end` gradient vector overlay on canvas.
pub fn paint_gradient_drag_preview_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    start: [f32; 2],
    end: [f32; 2],
) {
    let a = tf.map_to_widget(Pos2::new(start[0], start[1]));
    let b = tf.map_to_widget(Pos2::new(end[0], end[1]));
    painter.line_segment(
        [a, b],
        Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 200)),
    );
    painter.line_segment([a, b], Stroke::new(1.2, Color32::WHITE));

    painter.circle_filled(a, 4.0, Color32::WHITE);
    painter.circle_stroke(a, 4.0, Stroke::new(1.5, Color32::BLACK));
    let end_rect = Rect::from_center_size(b, Vec2::splat(7.0));
    painter.rect_filled(end_rect, CornerRadius::ZERO, Color32::WHITE);
    painter.rect_stroke(
        end_rect,
        CornerRadius::ZERO,
        Stroke::new(1.5, Color32::BLACK),
        StrokeKind::Outside,
    );
}

/// Paint Measure / Ruler tool overlay on canvas with endpoints, horizontal angle reference,
/// and a sharp dark-background distance/angle badge near the midpoint.
pub fn paint_measure_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    start: [f32; 2],
    end: [f32; 2],
    dpi: f32,
    unit: MeasureUnitUi,
    accent: Color32,
) {
    let a = tf.map_to_widget(Pos2::new(start[0], start[1]));
    let b = tf.map_to_widget(Pos2::new(end[0], end[1]));
    let halo = Color32::from_rgba_unmultiplied(0, 0, 0, 200);

    // Horizontal reference tick from `a` (24px) so angle is visually clear
    let ref_end = a + Vec2::new(24.0, 0.0);
    painter.line_segment(
        [a, ref_end],
        Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
    );
    painter.line_segment(
        [a, ref_end],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 170)),
    );

    // Primary measurement segment
    painter.line_segment([a, b], Stroke::new(2.5, halo));
    painter.line_segment([a, b], Stroke::new(1.25, accent));

    // Crisp 6px crosshairs at `a` and `b`
    let arm = 6.0_f32;
    let halo_stroke = Stroke::new(2.5, halo);
    let fg_stroke = Stroke::new(1.25, accent);
    for pt in [a, b] {
        let h = [Pos2::new(pt.x - arm, pt.y), Pos2::new(pt.x + arm, pt.y)];
        let v = [Pos2::new(pt.x, pt.y - arm), Pos2::new(pt.x, pt.y + arm)];
        painter.line_segment(h, halo_stroke);
        painter.line_segment(v, halo_stroke);
        painter.line_segment(h, fg_stroke);
        painter.line_segment(v, fg_stroke);
    }

    // Sharp dark-background badge near midpoint
    let m = compute_measure_metrics(start, end, dpi, unit);
    let badge_text = format!("{:.1} {} ({:.1}°)", m.dist, m.unit_str, m.angle_deg);
    let galley = painter.layout_no_wrap(badge_text, FontId::monospace(11.0), Color32::WHITE);
    let pad = Vec2::new(6.0, 3.0);
    let badge_size = galley.size() + pad * 2.0;
    let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let badge_rect = Rect::from_center_size(
        Pos2::new(mid.x, mid.y - badge_size.y * 0.5 - 8.0),
        badge_size,
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(16, 18, 22, 225),
    );
    painter.rect_stroke(
        badge_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, accent),
        StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            badge_rect.left() + pad.x,
            badge_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        Color32::WHITE,
    );
}

/// Paint Symmetry axis guide lines (`Vertical`, `Horizontal`, `Quad`, or N-fold `Radial`)
/// and a crisp 8×8 center diamond marker at `cfg.center_doc`.
pub fn paint_symmetry_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    doc_w: u32,
    doc_h: u32,
    cfg: &UiSymmetryOverlayConfig,
    accent: Color32,
) {
    if !cfg.show_axis || cfg.mode == UiSymmetryOverlayMode::None {
        return;
    }
    let w = doc_w as f32;
    let h = doc_h as f32;
    let [cx, cy] = cfg.center_doc;
    let halo_stroke = Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 170));
    let line_stroke = Stroke::new(1.25, accent);
    let draw_guide = |doc_p0: Pos2, doc_p1: Pos2| {
        let p0 = tf.map_to_widget(doc_p0);
        let p1 = tf.map_to_widget(doc_p1);
        paint_dashed_segment(painter, p0, p1, 6.0, 4.0, halo_stroke);
        paint_dashed_segment(painter, p0, p1, 6.0, 4.0, line_stroke);
    };

    match cfg.mode {
        UiSymmetryOverlayMode::None => return,
        UiSymmetryOverlayMode::Vertical => {
            draw_guide(Pos2::new(cx, 0.0), Pos2::new(cx, h));
        }
        UiSymmetryOverlayMode::Horizontal => {
            draw_guide(Pos2::new(0.0, cy), Pos2::new(w, cy));
        }
        UiSymmetryOverlayMode::Quad => {
            draw_guide(Pos2::new(cx, 0.0), Pos2::new(cx, h));
            draw_guide(Pos2::new(0.0, cy), Pos2::new(w, cy));
        }
        UiSymmetryOverlayMode::Radial => {
            let n = cfg.radial_segments.clamp(2, 16);
            let radius = w.max(h);
            let origin = Pos2::new(cx, cy);
            for k in 0..n {
                let angle = f32::from(k) * std::f32::consts::TAU / f32::from(n);
                let (sin_a, cos_a) = angle.sin_cos();
                draw_guide(origin, Pos2::new(cx + radius * cos_a, cy + radius * sin_a));
            }
        }
    }

    // Crisp 8×8 diamond center marker at center_doc
    let center = tf.map_to_widget(Pos2::new(cx, cy));
    let r = 4.0_f32;
    let diamond = vec![
        Pos2::new(center.x, center.y - r),
        Pos2::new(center.x + r, center.y),
        Pos2::new(center.x, center.y + r),
        Pos2::new(center.x - r, center.y),
    ];
    painter.add(Shape::convex_polygon(
        diamond,
        Color32::from_rgba_unmultiplied(16, 18, 22, 220),
        Stroke::new(1.5, accent),
    ));
}

/// Paint a pre-flattened vector path preview polyline in screen space.
pub fn paint_vector_item_preview_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    poly_doc: &[[f32; 2]],
    closed: bool,
    accent: Color32,
) {
    if poly_doc.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = poly_doc
        .iter()
        .map(|&[x, y]| tf.map_to_widget(Pos2::new(x, y)))
        .collect();
    let halo = Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 180));
    let fg = Stroke::new(1.2, accent);
    if closed && pts.len() >= 3 {
        painter.add(Shape::closed_line(pts.clone(), halo));
        painter.add(Shape::closed_line(pts, fg));
    } else {
        painter.add(Shape::line(pts.clone(), halo));
        painter.add(Shape::line(pts, fg));
    }
}

/// Paint live Pen tool draft curve + nodes + rubber-band segment to cursor.
pub fn paint_pen_draft_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    flattened_curve_doc: &[[f32; 2]],
    nodes: &[UiVectorOverlayNode],
    cursor_doc: Option<[f32; 2]>,
    accent: Color32,
) {
    if nodes.is_empty() {
        return;
    }
    if nodes.len() >= 2 {
        paint_vector_item_preview_overlay(painter, tf, flattened_curve_doc, false, accent);
    }
    if let (Some(last), Some(cur)) = (nodes.last(), cursor_doc) {
        let a = tf.map_to_widget(Pos2::new(last.pos[0], last.pos[1]));
        let b = tf.map_to_widget(Pos2::new(cur[0], cur[1]));
        painter.line_segment(
            [a, b],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
        );
    }
    let screen_nodes = map_overlay_nodes_to_screen(tf, nodes);
    paint_vector_nodes_overlay(
        painter,
        &screen_nodes,
        false,
        Some(nodes.len().saturating_sub(1)),
    );
}

/// Paint vector edit overlay for pre-flattened paths and the active item's nodes/handles.
pub fn paint_vector_edit_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    props: UiVectorEditOverlayProps<'_>,
) {
    for path in props.paths {
        let col = if path.is_active {
            props.accent
        } else {
            Color32::from_rgba_unmultiplied(
                props.accent.r(),
                props.accent.g(),
                props.accent.b(),
                100,
            )
        };
        paint_vector_item_preview_overlay(painter, tf, &path.poly_doc, path.closed, col);
    }
    if !props.active_nodes.is_empty() {
        let screen_nodes = map_overlay_nodes_to_screen(tf, props.active_nodes);
        paint_vector_nodes_overlay(
            painter,
            &screen_nodes,
            props.active_closed,
            props.selected_node_idx,
        );
    }
}

fn paint_poly_segment_strokes(
    painter: &Painter,
    tf: &CanvasViewTransform,
    poly_doc: &[[f32; 2]],
    strokes: &[Stroke],
) {
    for seg in poly_doc.windows(2) {
        let a = tf.map_to_widget(Pos2::new(seg[0][0], seg[0][1]));
        let b = tf.map_to_widget(Pos2::new(seg[1][0], seg[1][1]));
        for &stroke in strokes {
            painter.line_segment([a, b], stroke);
        }
    }
}

fn paint_direct_handle(
    painter: &Painter,
    anchor_screen: Pos2,
    handle_screen: Pos2,
    hovered: bool,
    handle_line: Stroke,
) {
    let r = if hovered { 6.5 } else { 5.0 };
    painter.line_segment([anchor_screen, handle_screen], handle_line);
    painter.circle_filled(
        handle_screen,
        r,
        if hovered {
            Color32::from_rgb(56, 189, 248)
        } else {
            Color32::WHITE
        },
    );
    painter.circle_stroke(
        handle_screen,
        r,
        Stroke::new(1.5, Color32::from_rgb(14, 116, 144)),
    );
}

/// Paint the `Direct Selection` multi-node, Bézier handle & Live Corner Widget overlay from
/// pre-flattened polylines and node/widget DTOs.
pub fn paint_direct_select_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    props: UiDirectSelectOverlayProps<'_>,
) {
    let accent = props.accent;
    let path_stroke = Stroke::new(
        1.25,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 210),
    );
    let kf_stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120),
    );
    let sel_halo = Stroke::new(4.5, Color32::from_rgba_unmultiplied(255, 255, 255, 210));
    let sel_stroke = Stroke::new(2.5, accent);
    let hover_seg_stroke = Stroke::new(2.5, Color32::from_rgb(56, 189, 248));
    let handle_line = Stroke::new(1.25, Color32::from_rgb(56, 189, 248));
    let halo_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 170));

    for poly in props.path_polylines_doc {
        paint_poly_segment_strokes(painter, tf, poly, &[path_stroke]);
    }
    for kf_poly in props.blend_keyframe_polylines_doc {
        paint_poly_segment_strokes(painter, tf, kf_poly, &[kf_stroke]);
    }
    if let Some(sel_poly) = props.selected_segment_poly_doc {
        paint_poly_segment_strokes(painter, tf, sel_poly, &[sel_halo, sel_stroke]);
    }
    if let Some(hover_poly) = props.hovered_segment_poly_doc {
        paint_poly_segment_strokes(painter, tf, hover_poly, &[hover_seg_stroke]);
    }

    for entry in props.nodes {
        let n = &entry.node;
        let pos = tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1]));
        if entry.show_handles {
            if n.h_in != n.pos {
                let hi = tf.map_to_widget(Pos2::new(n.h_in[0], n.h_in[1]));
                paint_direct_handle(painter, pos, hi, entry.handle_in_hovered, handle_line);
            }
            if n.h_out != n.pos {
                let ho = tf.map_to_widget(Pos2::new(n.h_out[0], n.h_out[1]));
                paint_direct_handle(painter, pos, ho, entry.handle_out_hovered, handle_line);
            }
        }

        // High-visibility anchor square (8x8 unselected, 10x10 selected/hovered) with dark halo
        let (sz, fill, border) = if entry.is_selected {
            (10.0, accent, Stroke::new(1.5, Color32::WHITE))
        } else if entry.is_hovered {
            (
                10.0,
                Color32::from_rgb(56, 189, 248),
                Stroke::new(1.5, Color32::WHITE),
            )
        } else {
            (8.0, Color32::WHITE, Stroke::new(1.5, accent))
        };
        let rect = Rect::from_center_size(pos, Vec2::splat(sz));
        painter.rect_stroke(
            rect.expand(1.0),
            CornerRadius::ZERO,
            halo_stroke,
            StrokeKind::Outside,
        );
        painter.rect_filled(rect, CornerRadius::ZERO, fill);
        painter.rect_stroke(rect, CornerRadius::ZERO, border, StrokeKind::Inside);
    }

    if !props.corner_widgets.is_empty() {
        let p = sharp_palette(painter.ctx());
        let dark_halo = Color32::from_rgba_unmultiplied(0, 0, 0, 175);
        for cw in props.corner_widgets {
            let pos = corner_widget_screen_pos_ui(tf, &cw.widget);
            let is_active = cw.active_hud_radius.is_some();
            let r = if cw.hovered || is_active { 6.0 } else { 5.0 };
            let ring_col = if is_active || cw.hovered {
                Color32::from_rgb(56, 189, 248)
            } else {
                accent
            };
            painter.circle_filled(pos, r + 1.0, dark_halo);
            painter.circle_filled(pos, r, Color32::WHITE);
            painter.circle_stroke(pos, r, Stroke::new(1.5, ring_col));
            painter.circle_filled(pos, 1.8, ring_col);

            if let Some(rad) = cw.active_hud_radius {
                let v_scr =
                    tf.map_to_widget(Pos2::new(cw.widget.vertex_doc[0], cw.widget.vertex_doc[1]));
                painter.line_segment([v_scr, pos], Stroke::new(1.2, ring_col));
                let label = format!("R: {rad:.1}px");
                let galley =
                    painter.layout_no_wrap(label, FontId::proportional(11.0), p.text_primary);
                let pad_x = 6.0;
                let pad_y = 3.0;
                let bsize = Vec2::new(galley.size().x + pad_x * 2.0, galley.size().y + pad_y * 2.0);
                let brect = Rect::from_min_size(pos + Vec2::new(12.0, -bsize.y - 8.0), bsize);
                painter.rect_filled(brect, CornerRadius::same(2), p.bg_surface);
                painter.rect_stroke(
                    brect,
                    CornerRadius::same(2),
                    Stroke::new(1.0, p.accent),
                    StrokeKind::Inside,
                );
                painter.galley(
                    Pos2::new(
                        brect.left() + pad_x,
                        brect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    p.text_primary,
                );
            }
        }
    }

    if let Some([x0, y0, x1, y1]) = props.marquee_doc {
        let a = tf.map_to_widget(Pos2::new(x0, y0));
        let b = tf.map_to_widget(Pos2::new(x1, y1));
        let rect = Rect::from_two_pos(a, b);
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, accent),
            StrokeKind::Inside,
        );
    }
}

/// Paint the `SelectShape` (object-level) overlay: selected path previews, optional Live Blend
/// spine anchors, oriented bounding box (OBB) with transform handles/pivot/rotation HUD, and
/// dashed marquee rectangle.
pub fn paint_select_shape_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    props: UiSelectShapeOverlayProps<'_>,
) {
    let dark = Color32::from_rgba_unmultiplied(0, 0, 0, 190);
    let to_screen = |p: [f32; 2]| tf.map_to_widget(Pos2::new(p[0], p[1]));

    for item in props.selected_items {
        paint_vector_item_preview_overlay(painter, tf, &item.poly_doc, item.closed, props.accent);
        for &anchor in &item.spine_anchors_doc {
            let p = to_screen(anchor);
            painter.circle_filled(p, 3.5, Color32::WHITE);
            painter.circle_stroke(p, 3.5, Stroke::new(1.25, props.accent));
        }
    }

    if let Some(obb_corners) = props.obb_corners_doc {
        let screen_corners = obb_corners.map(to_screen);
        let pivot_doc = props.custom_pivot_doc.unwrap_or([
            (obb_corners[0][0] + obb_corners[1][0] + obb_corners[2][0] + obb_corners[3][0]) * 0.25,
            (obb_corners[0][1] + obb_corners[1][1] + obb_corners[2][1] + obb_corners[3][1]) * 0.25,
        ]);
        let pivot_screen = to_screen(pivot_doc);
        paint_transform_overlay_ex(painter, screen_corners, pivot_screen, props.rotate_hud);
    }

    if let Some([ax, ay, bx, by]) = props.marquee_rect_doc {
        let (x0, x1) = (ax.min(bx), ax.max(bx));
        let (y0, y1) = (ay.min(by), ay.max(by));
        let c0 = to_screen([x0, y0]);
        let c1 = to_screen([x1, y0]);
        let c2 = to_screen([x1, y1]);
        let c3 = to_screen([x0, y1]);
        let edges = [(c0, c1), (c1, c2), (c2, c3), (c3, c0)];
        for (a, b) in edges {
            paint_dashed_segment(painter, a, b, 6.0, 4.0, Stroke::new(1.0, dark));
            paint_dashed_segment(painter, a, b, 6.0, 4.0, Stroke::new(1.0, props.accent));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_stop_interpolation_samples_rgb_and_alpha() {
        let stops = vec![
            UiGradientStop {
                pos: 0.0,
                color: [0, 0, 0],
                alpha: 1.0,
            },
            UiGradientStop {
                pos: 0.5,
                color: [200, 100, 0],
                alpha: 0.5,
            },
            UiGradientStop {
                pos: 1.0,
                color: [255, 200, 100],
                alpha: 0.0,
            },
        ];

        assert_eq!(sample_gradient(&stops, -0.2), ([0, 0, 0], 1.0));
        assert_eq!(sample_gradient(&stops, 1.5), ([255, 200, 100], 0.0));

        let (rgb_mid1, a_mid1) = sample_gradient(&stops, 0.25);
        assert_eq!(rgb_mid1, [100, 50, 0]);
        assert!((a_mid1 - 0.75).abs() < 1e-5);

        let (rgb_mid2, a_mid2) = sample_gradient(&stops, 0.75);
        assert_eq!(rgb_mid2, [228, 150, 50]);
        assert!((a_mid2 - 0.25).abs() < 1e-5);
    }

    #[test]
    fn gradient_stop_insertion_and_sorting_tracks_indices() {
        let mut stops = vec![
            UiGradientStop {
                pos: 1.0,
                color: [255, 255, 255],
                alpha: 0.0,
            },
            UiGradientStop {
                pos: 0.0,
                color: [0, 0, 0],
                alpha: 1.0,
            },
        ];

        let inserted_idx = insert_gradient_stop(&mut stops, 0.5);
        assert_eq!(inserted_idx, 1);
        assert_eq!(stops.len(), 3);
        assert!((stops[0].pos - 0.0).abs() < 1e-6);
        assert!((stops[1].pos - 0.5).abs() < 1e-6);
        assert!((stops[2].pos - 1.0).abs() < 1e-6);
        assert_eq!(stops[1].color, [128, 128, 128]);
        assert!((stops[1].alpha - 0.5).abs() < 1e-5);

        // Move middle stop past the end stop and verify tracked index updates after sort
        stops[1].pos = 0.25;
        let idx_after_left = sort_stops_tracking(&mut stops, 1);
        assert_eq!(idx_after_left, 1);

        stops[0].pos = 0.8;
        let idx_after_right = sort_stops_tracking(&mut stops, 0);
        assert_eq!(idx_after_right, 1);
        assert!((stops[0].pos - 0.25).abs() < 1e-6);
        assert!((stops[1].pos - 0.8).abs() < 1e-6);
        assert!((stops[2].pos - 1.0).abs() < 1e-6);
    }

    #[test]
    fn canvas_overlays_render_without_panicking() {
        let ctx = egui::Context::default();
        let tf = CanvasViewTransform::new(1.0, Pos2::new(40.0, 40.0), 0.0, Vec2::new(800.0, 600.0));
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        };
        let accent = Color32::from_rgb(64, 156, 255);
        let poly = vec![[10.0, 10.0], [100.0, 10.0], [100.0, 80.0], [10.0, 80.0]];
        let nodes = vec![
            UiVectorOverlayNode {
                pos: [10.0, 10.0],
                h_in: [10.0, 10.0],
                h_out: [30.0, 10.0],
                smooth: true,
            },
            UiVectorOverlayNode {
                pos: [100.0, 80.0],
                h_in: [80.0, 80.0],
                h_out: [100.0, 80.0],
                smooth: false,
            },
        ];
        let mut output = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            paint_gradient_drag_preview_overlay(painter, &tf, [10.0, 20.0], [120.0, 90.0]);
            paint_measure_overlay_ui(
                painter,
                &tf,
                [10.0, 20.0],
                [130.0, 60.0],
                72.0,
                MeasureUnitUi::Px,
                accent,
            );
            for mode in [
                UiSymmetryOverlayMode::None,
                UiSymmetryOverlayMode::Vertical,
                UiSymmetryOverlayMode::Horizontal,
                UiSymmetryOverlayMode::Quad,
                UiSymmetryOverlayMode::Radial,
            ] {
                paint_symmetry_overlay_ui(
                    painter,
                    &tf,
                    800,
                    600,
                    &UiSymmetryOverlayConfig {
                        mode,
                        center_doc: [400.0, 300.0],
                        show_axis: mode != UiSymmetryOverlayMode::None,
                        radial_segments: 6,
                    },
                    accent,
                );
            }
            paint_vector_item_preview_overlay(painter, &tf, &poly, true, accent);
            paint_pen_draft_overlay_ui(painter, &tf, &poly, &nodes, Some([150.0, 100.0]), accent);
            let edit_paths = [UiVectorEditPathPreview {
                poly_doc: poly.clone(),
                closed: true,
                is_active: true,
            }];
            paint_vector_edit_overlay_ui(
                painter,
                &tf,
                UiVectorEditOverlayProps {
                    paths: &edit_paths,
                    active_nodes: &nodes,
                    active_closed: true,
                    selected_node_idx: Some(0),
                    accent,
                },
            );
            let ds_nodes = [
                UiDirectSelectNodeOverlay {
                    node: nodes[0],
                    is_selected: true,
                    is_hovered: false,
                    show_handles: true,
                    handle_in_hovered: false,
                    handle_out_hovered: true,
                },
                UiDirectSelectNodeOverlay {
                    node: nodes[1],
                    is_selected: false,
                    is_hovered: true,
                    show_handles: true,
                    handle_in_hovered: false,
                    handle_out_hovered: false,
                },
            ];
            let corners = [UiDirectSelectCornerOverlay {
                widget: UiCornerWidgetOverlay {
                    vertex_doc: [10.0, 10.0],
                    inward_dir: [0.707, 0.707],
                    current_radius: 12.0,
                },
                hovered: true,
                active_hud_radius: Some(12.0),
            }];
            let polys = vec![poly.clone()];
            let seg = vec![[10.0, 10.0], [100.0, 10.0]];
            paint_direct_select_overlay_ui(
                painter,
                &tf,
                UiDirectSelectOverlayProps {
                    path_polylines_doc: &polys,
                    blend_keyframe_polylines_doc: &polys,
                    selected_segment_poly_doc: Some(&seg),
                    hovered_segment_poly_doc: Some(&seg),
                    nodes: &ds_nodes,
                    corner_widgets: &corners,
                    marquee_doc: Some([5.0, 5.0, 110.0, 90.0]),
                    accent,
                },
            );
            let selected_items = [UiSelectShapeItemPreview {
                poly_doc: poly.clone(),
                closed: true,
                spine_anchors_doc: vec![[10.0, 10.0], [100.0, 80.0]],
            }];
            paint_select_shape_overlay_ui(
                painter,
                &tf,
                UiSelectShapeOverlayProps {
                    selected_items: &selected_items,
                    obb_corners_doc: Some([
                        [10.0, 10.0],
                        [100.0, 10.0],
                        [100.0, 80.0],
                        [10.0, 80.0],
                    ]),
                    custom_pivot_doc: Some([55.0, 45.0]),
                    rotate_hud: Some(TransformRotateHud {
                        pivot_screen: Pos2::new(200.0, 200.0),
                        pointer_screen: Pos2::new(240.0, 180.0),
                        angle_deg: 15.0,
                        snapped: true,
                    }),
                    marquee_rect_doc: Some([0.0, 0.0, 150.0, 120.0]),
                    accent,
                },
            );
        });
        let shape_count = output.shapes.len();
        output.textures_delta.clear();
        assert!(shape_count > 0);
    }
}
