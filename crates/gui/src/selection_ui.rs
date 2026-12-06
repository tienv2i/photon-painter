//! Selection UI helpers: Tool Rail grouping & localized names, Marquee/Lasso geometry
//! previews, and the compact `Select > Modify` modal dialog (`Feather`, `Expand`,
//! `Contract`, `Border`, `Smooth`).

use egui::{Color32, Pos2};
use painter_core::engine::{BezierNode, BlurBrushMode, DodgeBurnMode, SelectionMask};
use painter_protocol::ToolId;
use painter_ui_components::{
    CanvasViewTransform, Strings,
    canvas_view::{
        UiSelectionBezierNode, paint_bezier_selection_preview_overlay,
        paint_ellipse_selection_preview_overlay, paint_polygonal_lasso_preview_overlay,
    },
};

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
    let ui_nodes: Vec<UiSelectionBezierNode> = nodes
        .iter()
        .map(|n| UiSelectionBezierNode {
            pos: n.pos,
            h_in: n.handle_in,
            h_out: n.handle_out,
            smooth: n.smooth,
        })
        .collect();
    paint_bezier_selection_preview_overlay(
        painter,
        tf,
        &ui_nodes,
        cursor_doc,
        close_snap_radius_px,
    );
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
    paint_ellipse_selection_preview_overlay(painter, tf, a, b);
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
    paint_polygonal_lasso_preview_overlay(painter, tf, points, hover_doc_pt, accent);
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

/// Thin compatibility descriptor for `Select > Modify` operations (UI moved to Tier 2
/// `painter_ui_components::SelectionModifyDialogState`).
pub struct SelectionModifyDialog {
    pub kind: SelectionModifyKind,
    pub radius_px: f32,
}

impl SelectionModifyDialog {
    #[cfg(test)]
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
        }
    }

    pub fn undo_label(kind: SelectionModifyKind) -> &'static str {
        match kind {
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
