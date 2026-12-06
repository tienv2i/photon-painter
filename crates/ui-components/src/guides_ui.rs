//! Tier 2 Grid, Guide Line, Snap & Smart Guide Overlays and Modal Dialogs
//! (`0%` `painter-core` / `fw-*` dependencies, strictly following `docs/UI_GUIDELINES.md`).

use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::button::sharp_segmented_control;
use crate::canvas_view::CanvasViewTransform;
use crate::chrome::{sharp_dropdown_tipped, sharp_scrubber, sharp_section_frame};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox, sharp_modal_dialog,
};
use crate::i18n::Strings;
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiGridStyle {
    #[default]
    Lines,
    Dashed,
    Dots,
}

impl UiGridStyle {
    pub const ALL: [Self; 3] = [Self::Lines, Self::Dashed, Self::Dots];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lines => "Lines",
            Self::Dashed => "Dashed",
            Self::Dots => "Dots",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiGridConfig {
    pub spacing_px: u16,
    pub subdivisions: u8,
    pub style: UiGridStyle,
    pub color_rgba: [u8; 4],
    pub sub_color_rgba: [u8; 4],
}

impl Default for UiGridConfig {
    fn default() -> Self {
        Self {
            spacing_px: 64,
            subdivisions: 4,
            style: UiGridStyle::Lines,
            color_rgba: [128, 134, 148, 96],
            sub_color_rgba: [128, 134, 148, 42],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiSnapConfig {
    pub enabled: bool,
    pub snap_to_grid: bool,
    pub snap_to_guides: bool,
    pub snap_to_document_bounds: bool,
    pub snap_to_layers: bool,
    pub show_smart_guides: bool,
    pub threshold_px: u8,
}

impl Default for UiSnapConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            snap_to_grid: true,
            snap_to_guides: true,
            snap_to_document_bounds: true,
            snap_to_layers: true,
            show_smart_guides: true,
            threshold_px: 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiGuideOrientation {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiGuideLine {
    pub id: u64,
    pub orientation: UiGuideOrientation,
    pub pos_px: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSmartGuideKind {
    AlignmentEdge,
    AlignmentCenter,
    DistanceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiSmartGuideSegment {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub kind: UiSmartGuideKind,
    pub label: Option<String>,
}

/// Paint configurable document Grid (Major + Subdivisions in Lines, Dashed, or Dots mode).
///
/// Only the visible viewport is iterated: at 30000 px with a 100 px grid the whole document would
/// emit 90000 dots per frame, while a typical viewport covers a few hundred.
pub fn paint_configurable_grid(
    painter: &Painter,
    tf: &CanvasViewTransform,
    doc_size: Vec2,
    cfg: &UiGridConfig,
) {
    let major = cfg.spacing_px.max(4) as f32;
    let sub_n = cfg.subdivisions.max(1);
    let zoom = tf.zoom() as f32;

    let major_col = Color32::from_rgba_unmultiplied(
        cfg.color_rgba[0],
        cfg.color_rgba[1],
        cfg.color_rgba[2],
        cfg.color_rgba[3],
    );
    let sub_col = Color32::from_rgba_unmultiplied(
        cfg.sub_color_rgba[0],
        cfg.sub_color_rgba[1],
        cfg.sub_color_rgba[2],
        cfg.sub_color_rgba[3],
    );

    // Avoid unreadable dense grids when zoomed far out
    if major * zoom < 4.0 {
        return;
    }

    // Visible document rectangle in document space (clamped to the document).
    let clip = painter.clip_rect().intersect(tf.document_widget_bounds());
    if clip.width() <= 0.0 || clip.height() <= 0.0 {
        return;
    }
    let doc_tl = tf.map_to_document(clip.left_top());
    let doc_br = tf.map_to_document(clip.right_bottom());
    let visible_x0 = doc_tl.x.min(doc_br.x).max(0.0);
    let visible_x1 = doc_tl.x.max(doc_br.x).min(doc_size.x);
    let visible_y0 = doc_tl.y.min(doc_br.y).max(0.0);
    let visible_y1 = doc_tl.y.max(doc_br.y).min(doc_size.y);
    if visible_x1 <= visible_x0 || visible_y1 <= visible_y0 {
        return;
    }

    /// First multiple of `step` strictly greater than `value`, plus the index of that multiple.
    fn first_multiple_after(value: f32, step: f32) -> (f32, u32) {
        let idx = (value / step).floor() as u32 + 1;
        (idx as f32 * step, idx)
    }

    match cfg.style {
        UiGridStyle::Lines => {
            if sub_n > 1 && (major / sub_n as f32) * zoom >= 6.0 {
                let step = major / sub_n as f32;
                let sub_stroke = Stroke::new(1.0, sub_col);
                let (mut gx, mut ix) = first_multiple_after(visible_x0, step);
                while gx < visible_x1 {
                    if !ix.is_multiple_of(sub_n as u32) {
                        painter.line_segment(
                            [
                                tf.map_to_widget(Pos2::new(gx, visible_y0)),
                                tf.map_to_widget(Pos2::new(gx, visible_y1)),
                            ],
                            sub_stroke,
                        );
                    }
                    gx += step;
                    ix += 1;
                }
                let (mut gy, mut iy) = first_multiple_after(visible_y0, step);
                while gy < visible_y1 {
                    if !iy.is_multiple_of(sub_n as u32) {
                        painter.line_segment(
                            [
                                tf.map_to_widget(Pos2::new(visible_x0, gy)),
                                tf.map_to_widget(Pos2::new(visible_x1, gy)),
                            ],
                            sub_stroke,
                        );
                    }
                    gy += step;
                    iy += 1;
                }
            }
            let major_stroke = Stroke::new(1.0, major_col);
            let (mut gx, _) = first_multiple_after(visible_x0, major);
            while gx < visible_x1 {
                painter.line_segment(
                    [
                        tf.map_to_widget(Pos2::new(gx, visible_y0)),
                        tf.map_to_widget(Pos2::new(gx, visible_y1)),
                    ],
                    major_stroke,
                );
                gx += major;
            }
            let (mut gy, _) = first_multiple_after(visible_y0, major);
            while gy < visible_y1 {
                painter.line_segment(
                    [
                        tf.map_to_widget(Pos2::new(visible_x0, gy)),
                        tf.map_to_widget(Pos2::new(visible_x1, gy)),
                    ],
                    major_stroke,
                );
                gy += major;
            }
        }
        UiGridStyle::Dashed => {
            let major_stroke = Stroke::new(1.0, major_col);
            let (mut gx, _) = first_multiple_after(visible_x0, major);
            while gx < visible_x1 {
                let a = tf.map_to_widget(Pos2::new(gx, visible_y0));
                let b = tf.map_to_widget(Pos2::new(gx, visible_y1));
                paint_dashed_segment(painter, a, b, 4.0, 4.0, major_stroke);
                gx += major;
            }
            let (mut gy, _) = first_multiple_after(visible_y0, major);
            while gy < visible_y1 {
                let a = tf.map_to_widget(Pos2::new(visible_x0, gy));
                let b = tf.map_to_widget(Pos2::new(visible_x1, gy));
                paint_dashed_segment(painter, a, b, 4.0, 4.0, major_stroke);
                gy += major;
            }
        }
        UiGridStyle::Dots => {
            let (mut gx, _) = first_multiple_after(visible_x0, major);
            while gx < visible_x1 {
                let (mut gy, _) = first_multiple_after(visible_y0, major);
                while gy < visible_y1 {
                    let pt = tf.map_to_widget(Pos2::new(gx, gy));
                    painter.rect_filled(
                        Rect::from_center_size(pt, Vec2::splat(2.0)),
                        CornerRadius::ZERO,
                        major_col,
                    );
                    gy += major;
                }
                gx += major;
            }
        }
    }
}

fn paint_dashed_segment(painter: &Painter, a: Pos2, b: Pos2, dash: f32, gap: f32, stroke: Stroke) {
    let delta = b - a;
    let len = delta.length();
    if len <= 1.0 {
        return;
    }
    let dir = delta / len;
    let step = (dash + gap).max(2.0);
    let mut t = 0.0_f32;
    while t < len {
        let t_end = (t + dash).min(len);
        painter.line_segment([a + dir * t, a + dir * t_end], stroke);
        t += step;
    }
}

/// Paint all per-document User Guide Lines + optional live drag preview guide with coordinate HUD.
#[allow(clippy::too_many_arguments)]
pub fn paint_user_guides(
    painter: &Painter,
    viewport_rect: Rect,
    tf: &CanvasViewTransform,
    doc_size: Vec2,
    guides: &[UiGuideLine],
    hovered_or_active_id: Option<u64>,
    preview_guide: Option<(UiGuideOrientation, f32)>,
    pointer_pos: Option<Pos2>,
    locked: bool,
) {
    let base_col = if locked {
        Color32::from_rgba_unmultiplied(56, 189, 248, 120)
    } else {
        Color32::from_rgba_unmultiplied(56, 189, 248, 210)
    };
    let active_col = Color32::from_rgb(125, 211, 252);

    let draw_line = |orient: UiGuideOrientation, pos_px: f32, col: Color32, width: f32| {
        let (a, b) = match orient {
            UiGuideOrientation::Vertical => (
                tf.map_to_widget(Pos2::new(pos_px, 0.0)),
                tf.map_to_widget(Pos2::new(pos_px, doc_size.y)),
            ),
            UiGuideOrientation::Horizontal => (
                tf.map_to_widget(Pos2::new(0.0, pos_px)),
                tf.map_to_widget(Pos2::new(doc_size.x, pos_px)),
            ),
        };
        // Extend across full viewport when axis-aligned so guides feel native like Photoshop
        if tf.axis_aligned() {
            match orient {
                UiGuideOrientation::Vertical => {
                    painter.line_segment(
                        [
                            Pos2::new(a.x.round() + 0.5, viewport_rect.top()),
                            Pos2::new(a.x.round() + 0.5, viewport_rect.bottom()),
                        ],
                        Stroke::new(width, col),
                    );
                }
                UiGuideOrientation::Horizontal => {
                    painter.line_segment(
                        [
                            Pos2::new(viewport_rect.left(), a.y.round() + 0.5),
                            Pos2::new(viewport_rect.right(), a.y.round() + 0.5),
                        ],
                        Stroke::new(width, col),
                    );
                }
            }
        } else {
            painter.line_segment([a, b], Stroke::new(width, col));
        }
    };

    for g in guides {
        let is_active = hovered_or_active_id == Some(g.id);
        draw_line(
            g.orientation,
            g.pos_px,
            if is_active { active_col } else { base_col },
            if is_active { 1.5 } else { 1.0 },
        );
    }

    if let Some((orient, pos_px)) = preview_guide {
        draw_line(orient, pos_px, active_col, 1.5);
        if let Some(pt) = pointer_pos {
            let label = match orient {
                UiGuideOrientation::Vertical => format!("X: {pos_px:.1} px"),
                UiGuideOrientation::Horizontal => format!("Y: {pos_px:.1} px"),
            };
            paint_hud_badge(
                painter,
                pt + Vec2::new(14.0, -14.0),
                &label,
                Color32::from_rgba_unmultiplied(14, 24, 38, 236),
                Color32::from_rgb(56, 189, 248),
            );
        }
    }
}

/// Paint Photoshop/Figma-style magenta Smart Guide lines & distance callout badges.
pub fn paint_smart_guides(
    painter: &Painter,
    tf: &CanvasViewTransform,
    segments: &[UiSmartGuideSegment],
) {
    let magenta = Color32::from_rgb(236, 72, 153);
    let stroke = Stroke::new(1.0, magenta);
    for seg in segments {
        let a = tf.map_to_widget(Pos2::new(seg.x0, seg.y0));
        let b = tf.map_to_widget(Pos2::new(seg.x1, seg.y1));
        painter.line_segment([a, b], stroke);

        if seg.kind == UiSmartGuideKind::DistanceSpan {
            let delta = b - a;
            let len = delta.length();
            if len >= 2.0 {
                let dir = delta / len;
                let perp = Vec2::new(-dir.y, dir.x) * 3.5;
                painter.line_segment([a - perp, a + perp], stroke);
                painter.line_segment([b - perp, b + perp], stroke);
            }
            if let Some(ref lbl) = seg.label {
                let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                paint_hud_badge(
                    painter,
                    mid,
                    lbl,
                    Color32::from_rgb(219, 39, 119),
                    Color32::from_rgb(244, 114, 182),
                );
            }
        }
    }
}

fn paint_hud_badge(painter: &Painter, center: Pos2, label: &str, bg: Color32, border: Color32) {
    let galley =
        painter.layout_no_wrap(label.to_owned(), FontId::proportional(10.5), Color32::WHITE);
    let size = galley.size() + Vec2::new(8.0, 4.0);
    let rect = Rect::from_center_size(center, size);
    painter.rect_filled(rect, CornerRadius::ZERO, bg);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, Color32::WHITE);
}

/// Tier 2 state for the `Grid & Snap Settings` modal dialog (Pattern B).
pub struct GridSnapDialogState {
    pub dialog: SharpDialogState,
    pub grid: UiGridConfig,
    pub snap: UiSnapConfig,
}

impl GridSnapDialogState {
    pub fn open(grid: UiGridConfig, snap: UiSnapConfig) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(380.0, 390.0), Vec2::new(340.0, 340.0));
        dialog.request_auto_fit();
        Self { dialog, grid, snap }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GridSnapDialogOutcome {
    pub applied: bool,
    pub cancelled: bool,
}

/// Tier 2 `Grid & Snap Settings` modal dialog (`dim_backdrop: false` for live visual context).
pub fn show_grid_snap_dialog(
    ctx: &egui::Context,
    dlg: &mut GridSnapDialogState,
    s: &Strings,
) -> GridSnapDialogOutcome {
    let mut out = GridSnapDialogOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_grid_snap_dialog",
        title: "Grid & Snap Settings",
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: Some("Reset"),
        live_preview_label: None,
        dim_backdrop: false,
    };

    let modal_out = sharp_modal_dialog(ctx, &mut dlg.dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

        sharp_section_frame(ui, |ui| {
            ui.label(egui::RichText::new("Grid").small().color(p.text_secondary));
            ui.add_space(2.0);
            setting_row(ui, "Spacing", |ui| {
                let mut v = dlg.grid.spacing_px as f32;
                let w = ui.available_width().max(80.0);
                if sharp_scrubber(ui, "", &mut v, 4.0..=512.0, " px", w) {
                    dlg.grid.spacing_px = v.round() as u16;
                }
            });
            setting_row(ui, "Subdivisions", |ui| {
                let mut v = dlg.grid.subdivisions as f32;
                let w = ui.available_width().max(80.0);
                if sharp_scrubber(ui, "", &mut v, 1.0..=16.0, "", w) {
                    dlg.grid.subdivisions = v.round() as u8;
                }
            });
            let style_opts: Vec<(UiGridStyle, &str)> = UiGridStyle::ALL
                .iter()
                .map(|&st| (st, st.label()))
                .collect();
            setting_row(ui, "Style", |ui| {
                let w = ui.available_width().max(100.0);
                sharp_dropdown_tipped(
                    ui,
                    "grid_style_dd",
                    &mut dlg.grid.style,
                    &style_opts,
                    w,
                    "Visual rendering style of document grid",
                );
            });
            setting_row(ui, "Opacity", |ui| {
                let mut pct = (dlg.grid.color_rgba[3] as f32 / 255.0 * 100.0).round();
                let w = ui.available_width().max(80.0);
                if sharp_scrubber(ui, "", &mut pct, 5.0..=100.0, "%", w) {
                    let a = (pct / 100.0 * 255.0).round().clamp(12.0, 255.0) as u8;
                    dlg.grid.color_rgba[3] = a;
                    dlg.grid.sub_color_rgba[3] = (a as f32 * 0.45).round() as u8;
                }
            });
        });

        sharp_section_frame(ui, |ui| {
            ui.label(
                egui::RichText::new("Snap & Smart Guides")
                    .small()
                    .color(p.text_secondary),
            );
            ui.add_space(2.0);
            setting_row(ui, "Master Snap", |ui| {
                sharp_checkbox(ui, &mut dlg.snap.enabled, "Enable Snap (Ctrl+Shift+;)");
            });
            ui.add_enabled_ui(dlg.snap.enabled, |ui| {
                setting_row(ui, "Snap Targets", |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        sharp_checkbox(ui, &mut dlg.snap.snap_to_guides, "Guides");
                        sharp_checkbox(ui, &mut dlg.snap.snap_to_grid, "Grid");
                    });
                });
                setting_row(ui, "", |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        sharp_checkbox(ui, &mut dlg.snap.snap_to_document_bounds, "Document");
                        sharp_checkbox(ui, &mut dlg.snap.snap_to_layers, "Layers");
                    });
                });
                setting_row(ui, "Smart Guides", |ui| {
                    sharp_checkbox(
                        ui,
                        &mut dlg.snap.show_smart_guides,
                        "Show Magenta Alignment & Distance",
                    );
                });
                setting_row(ui, "Threshold", |ui| {
                    let mut v = dlg.snap.threshold_px as f32;
                    let w = ui.available_width().max(80.0);
                    if sharp_scrubber(ui, "", &mut v, 2.0..=24.0, " px", w) {
                        dlg.snap.threshold_px = v.round() as u8;
                    }
                });
            });
        });
    });

    if modal_out.reset {
        dlg.grid = UiGridConfig::default();
        dlg.snap = UiSnapConfig::default();
    }
    if modal_out.ok {
        out.applied = true;
    } else if modal_out.cancel {
        out.cancelled = true;
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewGuideTab {
    Single,
    Layout,
}

/// Tier 2 state for the `New Guide / Guide Layout` modal dialog (Pattern B).
pub struct NewGuideDialogState {
    pub dialog: SharpDialogState,
    pub tab: NewGuideTab,
    // Single guide
    pub orientation: UiGuideOrientation,
    pub use_percent: bool,
    pub pos_value: f32,
    // Guide layout
    pub cols: u8,
    pub rows: u8,
    pub margin_px: f32,
    pub gutter_px: f32,
    pub clear_existing: bool,
}

impl NewGuideDialogState {
    pub fn open() -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(360.0, 290.0), Vec2::new(320.0, 250.0));
        dialog.request_auto_fit();
        Self {
            dialog,
            tab: NewGuideTab::Single,
            orientation: UiGuideOrientation::Vertical,
            use_percent: true,
            pos_value: 50.0,
            cols: 3,
            rows: 3,
            margin_px: 32.0,
            gutter_px: 16.0,
            clear_existing: false,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NewGuideDialogOutcome {
    pub add_single: Option<(UiGuideOrientation, f32, bool)>, // (orient, value, is_percent)
    pub apply_layout: Option<(u8, u8, f32, f32, bool)>,      // (cols, rows, margin, gutter, clear)
    pub cancelled: bool,
}

/// Tier 2 `New Guide / Guide Layout` modal dialog.
pub fn show_new_guide_dialog(
    ctx: &egui::Context,
    dlg: &mut NewGuideDialogState,
    doc_width: u32,
    doc_height: u32,
    s: &Strings,
) -> NewGuideDialogOutcome {
    let mut out = NewGuideDialogOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_new_guide_dialog",
        title: "New Guide / Layout",
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };

    let modal_out = sharp_modal_dialog(ctx, &mut dlg.dialog, &spec, None, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        let seg_w = ui.available_width();
        sharp_segmented_control(
            ui,
            &mut dlg.tab,
            &[
                (NewGuideTab::Single, "Single Guide"),
                (NewGuideTab::Layout, "Guide Layout"),
            ],
            seg_w,
        );

        sharp_section_frame(ui, |ui| match dlg.tab {
            NewGuideTab::Single => {
                setting_row(ui, "Orientation", |ui| {
                    let w = ui.available_width().max(120.0);
                    sharp_segmented_control(
                        ui,
                        &mut dlg.orientation,
                        &[
                            (UiGuideOrientation::Vertical, "Vertical"),
                            (UiGuideOrientation::Horizontal, "Horizontal"),
                        ],
                        w,
                    );
                });
                setting_row(ui, "Unit", |ui| {
                    let mut next_pct = dlg.use_percent;
                    let w = ui.available_width().max(120.0);
                    if sharp_segmented_control(
                        ui,
                        &mut next_pct,
                        &[(true, "Percent (%)"), (false, "Pixels (px)")],
                        w,
                    ) && next_pct != dlg.use_percent
                    {
                        let axis = if dlg.orientation == UiGuideOrientation::Vertical {
                            doc_width.max(1) as f32
                        } else {
                            doc_height.max(1) as f32
                        };
                        dlg.pos_value = if next_pct {
                            (dlg.pos_value / axis * 100.0).clamp(0.0, 100.0)
                        } else {
                            (dlg.pos_value * 0.01 * axis).clamp(0.0, axis)
                        };
                        dlg.use_percent = next_pct;
                    }
                });
                setting_row(ui, "Position", |ui| {
                    let w = ui.available_width().max(80.0);
                    let (range, suffix) = if dlg.use_percent {
                        (0.0..=100.0, "%")
                    } else {
                        let max_px = if dlg.orientation == UiGuideOrientation::Vertical {
                            doc_width.max(1) as f32
                        } else {
                            doc_height.max(1) as f32
                        };
                        (0.0..=max_px, " px")
                    };
                    sharp_scrubber(ui, "", &mut dlg.pos_value, range, suffix, w);
                });
            }
            NewGuideTab::Layout => {
                setting_row(ui, "Columns", |ui| {
                    let mut v = dlg.cols as f32;
                    let w = ui.available_width().max(80.0);
                    if sharp_scrubber(ui, "", &mut v, 0.0..=24.0, "", w) {
                        dlg.cols = v.round() as u8;
                    }
                });
                setting_row(ui, "Rows", |ui| {
                    let mut v = dlg.rows as f32;
                    let w = ui.available_width().max(80.0);
                    if sharp_scrubber(ui, "", &mut v, 0.0..=24.0, "", w) {
                        dlg.rows = v.round() as u8;
                    }
                });
                setting_row(ui, "Margin", |ui| {
                    let w = ui.available_width().max(80.0);
                    sharp_scrubber(ui, "", &mut dlg.margin_px, 0.0..=500.0, " px", w);
                });
                setting_row(ui, "Gutter", |ui| {
                    let w = ui.available_width().max(80.0);
                    sharp_scrubber(ui, "", &mut dlg.gutter_px, 0.0..=200.0, " px", w);
                });
                setting_row(ui, "Replace", |ui| {
                    sharp_checkbox(ui, &mut dlg.clear_existing, "Clear Existing Guides");
                });
            }
        });
    });

    if modal_out.ok {
        match dlg.tab {
            NewGuideTab::Single => {
                out.add_single = Some((dlg.orientation, dlg.pos_value, dlg.use_percent));
            }
            NewGuideTab::Layout => {
                out.apply_layout = Some((
                    dlg.cols,
                    dlg.rows,
                    dlg.margin_px,
                    dlg.gutter_px,
                    dlg.clear_existing,
                ));
            }
        }
    } else if modal_out.cancel {
        out.cancelled = true;
    }
    out
}
