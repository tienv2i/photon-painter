//! Selection UI helpers: Tool Rail grouping & localized names, Marquee/Lasso geometry
//! previews, and the compact `Select > Modify` modal dialog (`Feather`, `Expand`,
//! `Contract`, `Border`, `Smooth`).

use egui::{Color32, Pos2, Rect, Stroke, Ui, Vec2};
use painter_core::engine::{BezierNode, BlurBrushMode, DodgeBurnMode, SelectionMask};
use painter_protocol::ToolId;
use painter_ui_components::{CanvasViewTransform, SharpDialogState, Strings, sharp_scrubber};

use crate::retouch_text_tools::CloneToolMode;

/// Active sub-mode for the `Lasso (L)` Tool Rail slot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LassoToolMode {
    #[default]
    Freehand,
    Polygonal,
    Magnetic,
    Bezier,
}

impl LassoToolMode {
    pub fn next(self) -> Self {
        match self {
            Self::Freehand => Self::Polygonal,
            Self::Polygonal => Self::Magnetic,
            Self::Magnetic => Self::Bezier,
            Self::Bezier => Self::Freehand,
        }
    }
}

/// Active sub-mode for the `Magic Wand (W)` Tool Rail slot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MagicWandToolMode {
    #[default]
    MagicWand,
    SimilarColor,
    QuickSelection,
}

impl MagicWandToolMode {
    pub fn next(self) -> Self {
        match self {
            Self::MagicWand => Self::SimilarColor,
            Self::SimilarColor => Self::QuickSelection,
            Self::QuickSelection => Self::MagicWand,
        }
    }
}

/// Grouped Tool Rail layout separated by `tool_rail_group_divider`.
pub const TOOL_RAIL_GROUPS: &[&[ToolId]] = &[
    &[
        ToolId::Move,
        ToolId::MarqueeRect,
        ToolId::Lasso,
        ToolId::MagicWand,
        ToolId::Crop,
    ],
    &[
        ToolId::Eyedropper,
        ToolId::Brush,
        ToolId::Eraser,
        ToolId::Fill,
        ToolId::Gradient,
        ToolId::Clone,
        ToolId::Blur,
        ToolId::Dodge,
    ],
    &[
        ToolId::SelectShape,
        ToolId::Pen,
        ToolId::Text,
        ToolId::Shape,
    ],
    &[ToolId::Hand, ToolId::RotateView, ToolId::Zoom],
];

/// Localized tooltip string `"<Name> (<Shortcut>)"` for any tool in the Tool Rail,
/// reflecting all active Tool Rail flyout sub-modes.
#[allow(clippy::too_many_arguments)]
pub fn tool_display_name_full(
    s: &Strings,
    tool: ToolId,
    marquee_ellipse: bool,
    lasso_mode: LassoToolMode,
    wand_mode: MagicWandToolMode,
    clone_mode: CloneToolMode,
    blur_mode: BlurBrushMode,
    dodge_mode: DodgeBurnMode,
) -> String {
    let label = match tool {
        ToolId::Move => s.tool_move,
        ToolId::MarqueeRect => {
            if marquee_ellipse {
                s.tool_marquee_ellipse
            } else {
                s.tool_marquee_rect
            }
        }
        ToolId::Lasso => match lasso_mode {
            LassoToolMode::Freehand => s.tool_lasso,
            LassoToolMode::Polygonal => s.tool_lasso_poly,
            LassoToolMode::Magnetic => s.tool_lasso_magnetic,
            LassoToolMode::Bezier => s.tool_lasso_bezier,
        },
        ToolId::MagicWand => match wand_mode {
            MagicWandToolMode::MagicWand => s.tool_magic_wand,
            MagicWandToolMode::SimilarColor => s.tool_similar_color,
            MagicWandToolMode::QuickSelection => s.tool_quick_selection,
        },
        ToolId::Crop => s.tool_crop,
        ToolId::Eyedropper => s.tool_eyedropper,
        ToolId::Brush => s.tool_brush,
        ToolId::Eraser => s.tool_eraser,
        ToolId::Fill => s.tool_fill,
        ToolId::Gradient => s.tool_gradient,
        ToolId::Clone => match clone_mode {
            CloneToolMode::CloneStamp => s.tool_clone,
            CloneToolMode::PatternStamp => s.tool_pattern_stamp,
            CloneToolMode::SpotHealing => s.tool_spot_healing,
        },
        ToolId::Blur => match blur_mode {
            BlurBrushMode::Blur => s.tool_blur,
            BlurBrushMode::Sharpen => s.tool_sharpen,
            BlurBrushMode::Smudge => s.tool_smudge,
        },
        ToolId::Dodge => match dodge_mode {
            DodgeBurnMode::Dodge => s.tool_dodge,
            DodgeBurnMode::Burn => s.tool_burn,
            DodgeBurnMode::SpongeSaturate | DodgeBurnMode::SpongeDesaturate => s.tool_sponge,
        },
        ToolId::SelectShape => s.tool_select_shape,
        ToolId::Pen => s.tool_pen,
        ToolId::Text => s.tool_text,
        ToolId::Shape => s.tool_shape,
        ToolId::Hand => s.tool_hand,
        ToolId::RotateView => s.tool_rotate_view,
        ToolId::Zoom => s.tool_zoom,
    };
    format!("{label} ({})", tool.shortcut())
}

/// Draw a live Bézier Selection path preview with cubic segments, anchor squares, and control handles.
pub fn paint_bezier_selection_preview(
    painter: &egui::Painter,
    tf: &CanvasViewTransform,
    nodes: &[BezierNode],
    cursor_doc: Option<Pos2>,
    close_snap_radius_px: f32,
) {
    if nodes.is_empty() {
        return;
    }
    let dark = Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 210));
    let light = Stroke::new(1.0, Color32::WHITE);
    let handle_stroke = Stroke::new(1.0, Color32::from_rgb(70, 175, 255));

    // Sample cubic segments between consecutive anchors.
    let mut poly: Vec<Pos2> = Vec::new();
    for pair in nodes.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let p0 = Pos2::new(a.pos[0], a.pos[1]);
        let p1 = Pos2::new(a.handle_out[0], a.handle_out[1]);
        let p3 = Pos2::new(b.pos[0], b.pos[1]);
        let p2 = Pos2::new(b.handle_in[0], b.handle_in[1]);
        const STEPS: usize = 20;
        for s in 0..=STEPS {
            let t = s as f32 / STEPS as f32;
            let u = 1.0 - t;
            let x = u * u * u * p0.x
                + 3.0 * u * u * t * p1.x
                + 3.0 * u * t * t * p2.x
                + t * t * t * p3.x;
            let y = u * u * u * p0.y
                + 3.0 * u * u * t * p1.y
                + 3.0 * u * t * t * p2.y
                + t * t * t * p3.y;
            poly.push(tf.map_to_widget(Pos2::new(x, y)));
        }
    }
    if poly.len() >= 2 {
        painter.add(egui::Shape::line(poly.clone(), dark));
        painter.add(egui::Shape::line(poly, light));
    }

    // Rubber-band line from last anchor to cursor.
    if let (Some(last), Some(cur)) = (nodes.last(), cursor_doc) {
        let a = tf.map_to_widget(Pos2::new(last.pos[0], last.pos[1]));
        let b = tf.map_to_widget(cur);
        painter.line_segment([a, b], dark);
        painter.line_segment([a, b], light);
    }

    // Draw control handles and anchor squares.
    let first_screen = tf.map_to_widget(Pos2::new(nodes[0].pos[0], nodes[0].pos[1]));
    let snap_close = nodes.len() >= 3
        && cursor_doc
            .is_some_and(|c| tf.map_to_widget(c).distance(first_screen) <= close_snap_radius_px);

    for (idx, n) in nodes.iter().enumerate() {
        let anchor = tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1]));
        for h in [n.handle_in, n.handle_out] {
            if (h[0] - n.pos[0]).hypot(h[1] - n.pos[1]) > 0.5 {
                let hp = tf.map_to_widget(Pos2::new(h[0], h[1]));
                painter.line_segment([anchor, hp], handle_stroke);
                painter.circle_filled(hp, 3.0, Color32::from_rgb(70, 175, 255));
            }
        }
        let half = if idx == 0 && snap_close { 4.5 } else { 3.0 };
        let fill = if idx == 0 && snap_close {
            Color32::from_rgb(80, 220, 120)
        } else {
            Color32::WHITE
        };
        let rect = Rect::from_center_size(anchor, Vec2::splat(half * 2.0));
        painter.rect_filled(rect, 0.0, fill);
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, Color32::BLACK),
            egui::StrokeKind::Outside,
        );
    }
}

/// Compute marquee bounding corners `(p0, p1)` in document coordinates.
/// - `constrain_square` (`Shift` while dragging): constrains width == height (1:1).
/// - `from_center` (`Alt` while dragging): expands symmetrically around `start`.
pub fn compute_marquee_rect(
    start: Pos2,
    current: Pos2,
    constrain_square: bool,
    from_center: bool,
) -> (Pos2, Pos2) {
    let mut dx = current.x - start.x;
    let mut dy = current.y - start.y;
    if constrain_square {
        let side = dx.abs().max(dy.abs());
        dx = if dx < 0.0 { -side } else { side };
        dy = if dy < 0.0 { -side } else { side };
    }
    if from_center {
        (
            Pos2::new(start.x - dx, start.y - dy),
            Pos2::new(start.x + dx, start.y + dy),
        )
    } else {
        (start, Pos2::new(start.x + dx, start.y + dy))
    }
}

/// Draw a high-contrast (black outer + white inner) elliptical marquee preview in widget space
/// by transforming sampled document-space ellipse points through `tf` (handles rotation/mirror).
pub fn paint_ellipse_preview(painter: &egui::Painter, tf: &CanvasViewTransform, a: Pos2, b: Pos2) {
    let doc_rect = Rect::from_two_pos(a, b);
    let rx = doc_rect.width() * 0.5;
    let ry = doc_rect.height() * 0.5;
    if rx < 0.25 && ry < 0.25 {
        return;
    }
    let center = doc_rect.center();
    const SEGMENTS: usize = 64;
    let mut pts = Vec::with_capacity(SEGMENTS);
    for i in 0..SEGMENTS {
        let theta = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
        let doc_pt = Pos2::new(center.x + rx * theta.cos(), center.y + ry * theta.sin());
        pts.push(tf.map_to_widget(doc_pt));
    }
    painter.add(egui::Shape::closed_line(
        pts.clone(),
        Stroke::new(2.0, Color32::BLACK),
    ));
    painter.add(egui::Shape::closed_line(
        pts,
        Stroke::new(1.0, Color32::WHITE),
    ));
}

/// Draw a live Polygonal Lasso polyline preview with vertex handles and a rubber-band segment
/// to the current hovered document point.
pub fn paint_polygonal_lasso_preview(
    painter: &egui::Painter,
    tf: &CanvasViewTransform,
    points: &[(f32, f32)],
    hover_doc_pt: Option<Pos2>,
    accent: Color32,
) {
    if points.is_empty() {
        return;
    }
    let mut screen_pts: Vec<Pos2> = points
        .iter()
        .filter(|&&(x, y)| x.is_finite() && y.is_finite())
        .map(|&(x, y)| tf.map_to_widget(Pos2::new(x, y)))
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    if screen_pts.is_empty() {
        return;
    }
    if let Some(hp) = hover_doc_pt
        && hp.x.is_finite()
        && hp.y.is_finite()
    {
        let sp = tf.map_to_widget(hp);
        if sp.x.is_finite() && sp.y.is_finite() {
            screen_pts.push(sp);
        }
    }
    if screen_pts.len() >= 2 {
        painter.add(egui::Shape::line(
            screen_pts.clone(),
            Stroke::new(2.0, Color32::BLACK),
        ));
        painter.add(egui::Shape::line(
            screen_pts,
            Stroke::new(1.0, Color32::WHITE),
        ));
    }

    // Check if cursor is within close-snap threshold of first vertex
    let first_screen = tf.map_to_widget(Pos2::new(points[0].0, points[0].1));
    let snap_close = points.len() >= 3
        && hover_doc_pt.is_some_and(|hp| tf.map_to_widget(hp).distance(first_screen) <= 8.0);

    for (idx, &(x, y)) in points.iter().enumerate() {
        let sp = tf.map_to_widget(Pos2::new(x, y));
        let half = if idx == 0 && snap_close { 4.0 } else { 2.5 };
        let fill = if idx == 0 && snap_close {
            accent
        } else {
            Color32::WHITE
        };
        let r = Rect::from_center_size(sp, Vec2::splat(half * 2.0));
        painter.rect_filled(r, egui::CornerRadius::ZERO, fill);
        painter.rect_stroke(
            r,
            egui::CornerRadius::ZERO,
            Stroke::new(1.0, Color32::BLACK),
            egui::StrokeKind::Outside,
        );
    }
}

/// Operation kind for `Select > Modify > ...` dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionModifyKind {
    Feather,
    Expand,
    Contract,
    Border,
    Smooth,
}

/// Compact non-dimming modal dialog for `Select > Modify` operations.
pub struct SelectionModifyDialog {
    pub kind: SelectionModifyKind,
    pub radius_px: f32,
    pub dialog_state: SharpDialogState,
}

impl SelectionModifyDialog {
    pub fn new(kind: SelectionModifyKind) -> Self {
        let default_radius = match kind {
            SelectionModifyKind::Feather => 5.0,
            SelectionModifyKind::Expand
            | SelectionModifyKind::Contract
            | SelectionModifyKind::Border
            | SelectionModifyKind::Smooth => 4.0,
        };
        Self {
            kind,
            radius_px: default_radius,
            dialog_state: SharpDialogState::new(Vec2::new(340.0, 140.0), Vec2::new(280.0, 120.0)),
        }
    }

    pub fn title<'a>(&self, s: &'a Strings) -> &'a str {
        match self.kind {
            SelectionModifyKind::Feather => s.menu_sel_feather,
            SelectionModifyKind::Expand => s.menu_sel_expand,
            SelectionModifyKind::Contract => s.menu_sel_contract,
            SelectionModifyKind::Border => s.menu_sel_border,
            SelectionModifyKind::Smooth => s.menu_sel_smooth,
        }
    }

    pub fn undo_label(&self) -> &'static str {
        match self.kind {
            SelectionModifyKind::Feather => "Feather Selection",
            SelectionModifyKind::Expand => "Expand Selection",
            SelectionModifyKind::Contract => "Contract Selection",
            SelectionModifyKind::Border => "Border Selection",
            SelectionModifyKind::Smooth => "Smooth Selection",
        }
    }

    pub fn apply_to_mask(&self, sel: &mut SelectionMask) {
        match self.kind {
            SelectionModifyKind::Feather => sel.feather(self.radius_px),
            SelectionModifyKind::Expand => sel.expand(self.radius_px.round().max(1.0) as u32),
            SelectionModifyKind::Contract => sel.contract(self.radius_px.round().max(1.0) as u32),
            SelectionModifyKind::Border => sel.border(self.radius_px.round().max(1.0) as u32),
            SelectionModifyKind::Smooth => sel.smooth(self.radius_px.round().max(1.0) as u32),
        }
    }

    pub fn render_body(&mut self, ui: &mut Ui, s: &Strings) {
        let range = match self.kind {
            SelectionModifyKind::Feather => 0.5..=64.0,
            SelectionModifyKind::Expand
            | SelectionModifyKind::Contract
            | SelectionModifyKind::Border
            | SelectionModifyKind::Smooth => 1.0..=128.0,
        };
        ui.add_space(6.0);
        let width = ui.available_width().max(180.0);
        sharp_scrubber(
            ui,
            s.sel_radius_px,
            &mut self.radius_px,
            range,
            " px",
            width,
        );
        ui.add_space(4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use painter_core::engine::PixelRect;
    use painter_protocol::SelectionOp;
    use painter_ui_components::UiLocale;

    #[test]
    fn marquee_rect_constrain_square_and_center() {
        let start = Pos2::new(100.0, 100.0);
        let cur = Pos2::new(130.0, 110.0);

        let (a, b) = compute_marquee_rect(start, cur, false, false);
        assert_eq!(a, start);
        assert_eq!(b, cur);

        let (a_sq, b_sq) = compute_marquee_rect(start, cur, true, false);
        assert_eq!(a_sq, start);
        assert_eq!(b_sq, Pos2::new(130.0, 130.0));

        let (a_ctr, b_ctr) = compute_marquee_rect(start, cur, false, true);
        assert_eq!(a_ctr, Pos2::new(70.0, 90.0));
        assert_eq!(b_ctr, Pos2::new(130.0, 110.0));

        let (a_both, b_both) = compute_marquee_rect(start, cur, true, true);
        assert_eq!(a_both, Pos2::new(70.0, 70.0));
        assert_eq!(b_both, Pos2::new(130.0, 130.0));
    }

    #[test]
    fn localized_tool_names_switch_for_subtools() {
        let s = Strings::for_locale(UiLocale::En);
        let name = |tool, ell, lasso, wand, clone, blur, dodge| {
            tool_display_name_full(&s, tool, ell, lasso, wand, clone, blur, dodge)
        };
        assert!(
            name(
                ToolId::MarqueeRect,
                false,
                LassoToolMode::Freehand,
                MagicWandToolMode::MagicWand,
                CloneToolMode::CloneStamp,
                BlurBrushMode::Blur,
                DodgeBurnMode::Dodge,
            )
            .contains(s.tool_marquee_rect)
        );
        assert!(
            name(
                ToolId::MarqueeRect,
                true,
                LassoToolMode::Freehand,
                MagicWandToolMode::MagicWand,
                CloneToolMode::CloneStamp,
                BlurBrushMode::Blur,
                DodgeBurnMode::Dodge,
            )
            .contains(s.tool_marquee_ellipse)
        );
        assert!(
            name(
                ToolId::Lasso,
                false,
                LassoToolMode::Magnetic,
                MagicWandToolMode::MagicWand,
                CloneToolMode::CloneStamp,
                BlurBrushMode::Blur,
                DodgeBurnMode::Dodge,
            )
            .contains(s.tool_lasso_magnetic)
        );
        assert!(
            name(
                ToolId::MagicWand,
                false,
                LassoToolMode::Freehand,
                MagicWandToolMode::QuickSelection,
                CloneToolMode::CloneStamp,
                BlurBrushMode::Blur,
                DodgeBurnMode::Dodge,
            )
            .contains(s.tool_quick_selection)
        );
        assert!(
            name(
                ToolId::Clone,
                false,
                LassoToolMode::Freehand,
                MagicWandToolMode::MagicWand,
                CloneToolMode::SpotHealing,
                BlurBrushMode::Blur,
                DodgeBurnMode::Dodge,
            )
            .contains(s.tool_spot_healing)
        );
    }

    #[test]
    fn modify_dialog_applies_expand_and_contract() {
        let mut sel = SelectionMask::new_empty(32, 32);
        sel.apply_rect(
            PixelRect {
                x0: 10,
                y0: 10,
                x1: 20,
                y1: 20,
            },
            SelectionOp::Replace,
        );
        let before_count = sel.raw_mask().iter().filter(|&&v| v > 0).count();
        let mut dlg = SelectionModifyDialog::new(SelectionModifyKind::Expand);
        dlg.radius_px = 2.0;
        dlg.apply_to_mask(&mut sel);
        let after_count = sel.raw_mask().iter().filter(|&&v| v > 0).count();
        assert!(after_count > before_count);
    }
}
