//! Pure UI-Kit view-models for direct on-canvas inline text editing & Full Text Editor (`L4`, zero GUI).

use photon_painter_engine_ui::Rgba8;

/// Interaction mode for direct on-canvas text editing (`L4` view-model mirror of `InlineTextMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InlineTextOverlayMode {
    #[default]
    Edit,
    Move,
}

/// Hit-test classification for pointer interactions against an active on-canvas text frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineTextHitRegion {
    /// Inside the text bounding box (places caret / drags text selection in `Edit` mode).
    Inside,
    /// On the frame border / move ring (drags to reposition text in either mode).
    Border,
    /// Outside the frame and border ring.
    Outside,
}

/// View-model describing an active on-canvas direct text editing session.
#[derive(Clone, Debug, PartialEq)]
pub struct InlineTextOverlaySpec {
    pub layer_id: u64,
    pub origin_doc: [f64; 2],
    /// Tight doc-space bounding box `[min_x, min_y, max_x, max_y]` measured from glyph outlines.
    pub bounds_doc: [f64; 4],
    /// Doc-space vertical caret segment `[x0, y0, x1, y1]` for the active cursor.
    pub caret_doc: [f64; 4],
    /// Doc-space selection highlight rectangles `[x0, y0, x1, y1]`.
    pub selection_rects_doc: Vec<[f64; 4]>,
    /// Live GPU-only translation offset `[dx, dy]` in doc pixels while dragging to move.
    pub drag_offset_doc: [f64; 2],
    pub mode: InlineTextOverlayMode,
    /// When `true`, hides frame, handles, selection tint, and caret for clean canvas preview.
    pub preview_clean: bool,
    /// Blink visibility of the caret in `Edit` mode.
    pub caret_visible: bool,
    pub font_size_pt: f32,
    pub line_height_mul: f32,
    pub tracking: f32,
    pub color: Rgba8,
    pub placeholder: String,
    pub commit_label: String,
    pub cancel_label: String,
    pub hint_label: String,
}

impl InlineTextOverlaySpec {
    /// Returns `bounds_doc` shifted by the live `drag_offset_doc`.
    pub fn effective_bounds_doc(&self) -> [f64; 4] {
        let [dx, dy] = self.drag_offset_doc;
        [self.bounds_doc[0] + dx, self.bounds_doc[1] + dy, self.bounds_doc[2] + dx, self.bounds_doc[3] + dy]
    }

    /// Returns `caret_doc` shifted by the live `drag_offset_doc`.
    pub fn effective_caret_doc(&self) -> [f64; 4] {
        let [dx, dy] = self.drag_offset_doc;
        [self.caret_doc[0] + dx, self.caret_doc[1] + dy, self.caret_doc[2] + dx, self.caret_doc[3] + dy]
    }

    /// Classifies `(doc_x, doc_y)` relative to the effective text frame with a border grab ring.
    pub fn hit_test_region(&self, doc_x: f64, doc_y: f64, border_margin_doc: f64) -> InlineTextHitRegion {
        let [x0, y0, x1, y1] = self.effective_bounds_doc();
        let pad = border_margin_doc.max(4.0);
        let inside_outer = doc_x >= x0 - pad && doc_x <= x1 + pad && doc_y >= y0 - pad && doc_y <= y1 + pad;
        if !inside_outer {
            return InlineTextHitRegion::Outside;
        }
        let inner_inset = (pad * 0.35).min((x1 - x0) * 0.25).min((y1 - y0) * 0.25);
        let inside_inner = doc_x >= x0 + inner_inset
            && doc_x <= x1 - inner_inset
            && doc_y >= y0 + inner_inset
            && doc_y <= y1 - inner_inset;
        if inside_inner { InlineTextHitRegion::Inside } else { InlineTextHitRegion::Border }
    }
}

/// View-model for the Full Text Editor dialog (`L4`, zero GUI).
#[derive(Clone, Debug, PartialEq)]
pub struct FullTextEditorSpec {
    pub title: String,
    pub placeholder: String,
    pub family: String,
    pub families: Vec<String>,
    pub fonts_loading: bool,
    pub fonts_loading_label: String,
    pub size_pt: f32,
    pub line_height_mul: f32,
    pub tracking: f32,
    pub align_id: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub color: Rgba8,
    pub origin_x: f64,
    pub origin_y: f64,
    pub live_preview: bool,
    pub line_count: usize,
    pub char_count: usize,
    pub family_label: String,
    pub size_label: String,
    pub leading_label: String,
    pub tracking_label: String,
    pub align_label: String,
    pub align_left_label: String,
    pub align_center_label: String,
    pub align_right_label: String,
    pub bold_label: String,
    pub italic_label: String,
    pub underline_label: String,
    pub strike_label: String,
    pub color_label: String,
    pub x_label: String,
    pub y_label: String,
    pub live_preview_label: String,
    pub lines_label: String,
    pub chars_label: String,
    pub reset_label: String,
    pub cancel_label: String,
    pub apply_label: String,
    pub on_label: String,
    pub off_label: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec() -> InlineTextOverlaySpec {
        InlineTextOverlaySpec {
            layer_id: 1,
            origin_doc: [100.0, 80.0],
            bounds_doc: [100.0, 80.0, 220.0, 120.0],
            caret_doc: [150.0, 80.0, 150.0, 110.0],
            selection_rects_doc: Vec::new(),
            drag_offset_doc: [10.0, -5.0],
            mode: InlineTextOverlayMode::Edit,
            preview_clean: false,
            caret_visible: true,
            font_size_pt: 24.0,
            line_height_mul: 1.2,
            tracking: 0.0,
            color: Rgba8::rgb(0, 0, 0),
            placeholder: String::new(),
            commit_label: "Apply".to_string(),
            cancel_label: "Cancel".to_string(),
            hint_label: String::new(),
        }
    }

    #[test]
    fn effective_bounds_and_hit_test_respect_drag_offset() {
        let spec = sample_spec();
        assert_eq!(spec.effective_bounds_doc(), [110.0, 75.0, 230.0, 115.0]);
        assert_eq!(spec.effective_caret_doc(), [160.0, 75.0, 160.0, 105.0]);
        assert_eq!(spec.hit_test_region(160.0, 95.0, 10.0), InlineTextHitRegion::Inside);
        assert_eq!(spec.hit_test_region(105.0, 95.0, 10.0), InlineTextHitRegion::Border);
        assert_eq!(spec.hit_test_region(50.0, 50.0, 10.0), InlineTextHitRegion::Outside);
    }
}
