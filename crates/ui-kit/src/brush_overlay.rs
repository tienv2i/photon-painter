//! Pure-data brush and tool cursor preview specifications (`L4`, zero GUI).

/// Optional center sign rendered inside a brush ring (e.g. Quick Selection `+` / `-`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushCursorSign {
    #[default]
    None,
    Plus,
    Minus,
}

/// GPU-rendered tool cursor glyph for non-brush canvas tools (`L4`, zero GUI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolCursorGlyph {
    PrecisionCrosshair,
    ArrowFilled,
    ArrowHollow,
    Eyedropper,
    FillBucket,
    Gradient,
    Lasso,
    Wand,
    Marquee,
    Crop,
    Pen,
    CurvaturePen,
    ConvertPoint,
    AddAnchor,
    DeleteAnchor,
    Width,
    CloneTarget,
    RotateView,
}

/// Contextual micro-badge rendered beside a GPU tool cursor (`L4`, zero GUI).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToolCursorBadge {
    #[default]
    None,
    Plus,
    Minus,
    Multiply,
    CloseLoop,
    NewPath,
    Cusp,
    Node,
    Segment,
}

/// Pure-data specification for a custom GPU tool cursor rendered over `InteractiveImageStage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ToolCursorSpec {
    pub glyph: ToolCursorGlyph,
    pub badge: ToolCursorBadge,
}

impl ToolCursorSpec {
    /// Creates a new tool cursor specification with the given glyph and contextual badge.
    pub const fn new(glyph: ToolCursorGlyph, badge: ToolCursorBadge) -> Self {
        Self { glyph, badge }
    }

    /// Returns a copy with `badge` updated.
    pub const fn with_badge(mut self, badge: ToolCursorBadge) -> Self {
        self.badge = badge;
        self
    }
}

/// Real-time brush/eraser tip preview outline rendered over `InteractiveImageStage`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushCursorSpec {
    /// Brush tip diameter in document pixels.
    pub diameter_px: f32,
    /// Brush tip angle in degrees.
    pub angle_deg: f32,
    /// Elliptical roundness (`0.1..=1.0`, where `1.0` is circular).
    pub roundness: f32,
    /// `true` when the active tip is a rotated rectangle (`BrushTipShape::Square`).
    pub is_square: bool,
    /// Optional center `+` / `-` sign rendered inside the ring.
    pub center_sign: BrushCursorSign,
}

impl BrushCursorSpec {
    /// Returns a copy with `center_sign` updated.
    pub const fn with_sign(mut self, sign: BrushCursorSign) -> Self {
        self.center_sign = sign;
        self
    }

    /// Returns screen-space `(rx, ry)` radii scaled by `px_per_doc_px`, clamped to a visible minimum.
    pub fn screen_radii(self, px_per_doc_px: f32) -> (f32, f32) {
        let scale = if px_per_doc_px.is_finite() { px_per_doc_px.max(0.01) } else { 1.0 };
        let diam = if self.diameter_px.is_finite() { self.diameter_px.clamp(1.0, 1000.0) } else { 24.0 };
        let round = if self.roundness.is_finite() { self.roundness.clamp(0.1, 1.0) } else { 1.0 };
        let rx = (diam * 0.5 * scale).max(1.5);
        let ry = (rx * round).max(1.0);
        (rx, ry)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{BrushCursorSign, BrushCursorSpec, ToolCursorBadge, ToolCursorGlyph, ToolCursorSpec};

    #[test]
    fn screen_radii_scale_with_zoom_and_roundness() {
        let spec = BrushCursorSpec {
            diameter_px: 40.0,
            angle_deg: 30.0,
            roundness: 0.5,
            is_square: false,
            center_sign: BrushCursorSign::None,
        };
        let (rx, ry) = spec.screen_radii(2.0);
        assert!((rx - 40.0).abs() < 1e-4);
        assert!((ry - 20.0).abs() < 1e-4);
        assert_eq!(spec.with_sign(BrushCursorSign::Plus).center_sign, BrushCursorSign::Plus);
    }

    #[test]
    fn tool_cursor_spec_constructs_and_updates_badge() {
        assert_eq!(ToolCursorBadge::default(), ToolCursorBadge::None);
        let spec = ToolCursorSpec::new(ToolCursorGlyph::Pen, ToolCursorBadge::CloseLoop);
        assert_eq!(spec.glyph, ToolCursorGlyph::Pen);
        assert_eq!(spec.badge, ToolCursorBadge::CloseLoop);
        let updated = spec.with_badge(ToolCursorBadge::NewPath);
        assert_eq!(updated.glyph, ToolCursorGlyph::Pen);
        assert_eq!(updated.badge, ToolCursorBadge::NewPath);
    }

    #[test]
    fn tool_cursor_glyphs_and_badges_are_distinct() {
        let glyphs = [
            ToolCursorGlyph::PrecisionCrosshair,
            ToolCursorGlyph::ArrowFilled,
            ToolCursorGlyph::ArrowHollow,
            ToolCursorGlyph::Eyedropper,
            ToolCursorGlyph::FillBucket,
            ToolCursorGlyph::Gradient,
            ToolCursorGlyph::Lasso,
            ToolCursorGlyph::Wand,
            ToolCursorGlyph::Marquee,
            ToolCursorGlyph::Crop,
            ToolCursorGlyph::Pen,
            ToolCursorGlyph::CurvaturePen,
            ToolCursorGlyph::ConvertPoint,
            ToolCursorGlyph::AddAnchor,
            ToolCursorGlyph::DeleteAnchor,
            ToolCursorGlyph::Width,
            ToolCursorGlyph::CloneTarget,
            ToolCursorGlyph::RotateView,
        ];
        let glyph_set: HashSet<ToolCursorGlyph> = glyphs.into_iter().collect();
        assert_eq!(glyph_set.len(), 18);

        let badges = [
            ToolCursorBadge::None,
            ToolCursorBadge::Plus,
            ToolCursorBadge::Minus,
            ToolCursorBadge::Multiply,
            ToolCursorBadge::CloseLoop,
            ToolCursorBadge::NewPath,
            ToolCursorBadge::Cusp,
            ToolCursorBadge::Node,
            ToolCursorBadge::Segment,
        ];
        let badge_set: HashSet<ToolCursorBadge> = badges.into_iter().collect();
        assert_eq!(badge_set.len(), 9);
    }
}
