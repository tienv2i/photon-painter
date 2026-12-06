//! Unified Move Tool (`V`) state, contextual Options Bar (Auto-Select Layer/Group,
//! Show Transform Controls, Align & Distribute, Free Transform), and canvas overlays
//! modeled after Patchy / Photoshop's Move tool.

use egui::{Color32, Painter, Pos2};
use painter_core::engine::{FloatingTransformSession, RectF, VectorShapeItem};
use painter_ui_components::{
    CanvasViewTransform,
    canvas_view::{paint_move_hover_outline_overlay, paint_move_marquee_overlay_ui},
};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MoveAutoSelectTarget {
    /// Select individual Vector/Text objects or whole Raster layers across layers (transparent areas pass through).
    #[default]
    Object,
    /// Select entire clicked layer (moves all items on a Vector layer together).
    Layer,
    /// Climb to outermost ancestor Group.
    Group,
}

/// Unified selectable object for the Move Tool (`V`):
/// - A whole Raster/Paint layer (when no pixel selection is active)
/// - An individual Vector/Text object inside a Vector layer
/// - A whole Layer or Group (under `Layer` / `Group` auto-select modes)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoveTarget {
    Layer(u64),
    VectorObject { layer_id: u64, item_id: u64 },
}

impl MoveTarget {
    pub const fn layer_id(self) -> u64 {
        match self {
            Self::Layer(id) | Self::VectorObject { layer_id: id, .. } => id,
        }
    }
}

/// Active multi-target Move drag session supporting simultaneous Paint layers (via
/// `FloatingTransformSession`) and Vector/Text layers or individual Vector objects
/// (`(layer_id, before_all_items, selected_item_ids)` — empty `selected_item_ids` moves all items).
pub struct MultiLayerMoveDrag {
    pub doc_id: u64,
    pub start_doc: Pos2,
    pub paint_sessions: Vec<(FloatingTransformSession, (f32, f32))>,
    /// Unbounded Paint layers translated losslessly via `TiledSurface` offset:
    /// `(layer_id, start_offset, start_bounds_doc)`.
    pub unbounded_paint_layers: Vec<(u64, (i32, i32), [f32; 4])>,
    pub vector_layers: Vec<(u64, Vec<VectorShapeItem>, Vec<u64>)>,
    /// Precomputed sibling layer bounds for Smart Guides (cached once on drag start).
    pub cached_sibling_rects: Vec<RectF>,
    /// Last applied integer pixel delta for paint sessions to avoid redundant redraws.
    pub last_paint_offset: Option<(i32, i32)>,
    /// True once pointer moved past drag threshold (prevents bare click from emitting no-op undo).
    pub moved: bool,
}

pub struct MoveToolState {
    #[allow(dead_code)]
    pub auto_select: bool,
    pub auto_select_target: MoveAutoSelectTarget,
    pub align_to_canvas: bool,
    /// Document scope for `selected_targets` / `selected_layer_ids`.
    pub active_doc_id: Option<u64>,
    /// Unified cross-layer selection of Raster layers and individual Vector/Text objects.
    pub selected_targets: Vec<MoveTarget>,
    /// Distinct layer IDs derived from `selected_targets` (keeps Align/Distribute/Layer panel synced).
    pub selected_layer_ids: Vec<u64>,
    /// Hovered `(target, doc_bounds)` previewed when moving cursor over canvas.
    pub hover_outline: Option<(MoveTarget, [f32; 4])>,
    /// Active rubber-band multi-object selection `(doc_id, anchor_doc, current_doc, additive)`.
    pub marquee_drag: Option<(u64, Pos2, Pos2, bool)>,
    /// Right-click popup listing all visible objects/layers under the pointer `(screen_pos, [(target, label)])`.
    pub context_menu: Option<(Pos2, Vec<(MoveTarget, String)>)>,
    /// When clicking a target that is already part of a multi-selection, delay collapsing
    /// the selection until mouse-up if the user did not drag (Patchy/Photoshop behavior).
    pub pending_collapse_target: Option<MoveTarget>,
    /// Active multi-target drag session (Paint layers + individual Vector objects together).
    pub multi_drag: Option<MultiLayerMoveDrag>,
    /// Persistent non-destructive floating pixel selection session for the Move Tool (`V`).
    /// Kept alive across repeated drags / nudges until the user deselects, switches tools/layers,
    /// starts Free Transform, or commits explicitly.
    pub floating_selection: Option<FloatingTransformSession>,
}

impl Default for MoveToolState {
    fn default() -> Self {
        Self {
            auto_select: false,
            auto_select_target: MoveAutoSelectTarget::Object,
            align_to_canvas: false,
            active_doc_id: None,
            selected_targets: Vec::new(),
            selected_layer_ids: Vec::new(),
            hover_outline: None,
            marquee_drag: None,
            context_menu: None,
            pending_collapse_target: None,
            multi_drag: None,
            floating_selection: None,
        }
    }
}

impl MoveToolState {
    pub fn clear_transient(&mut self) {
        self.hover_outline = None;
        self.marquee_drag = None;
        self.context_menu = None;
        self.pending_collapse_target = None;
        self.multi_drag = None;
    }

    pub fn sync_layer_ids_from_targets(&mut self) {
        self.selected_layer_ids.clear();
        for t in &self.selected_targets {
            let lid = t.layer_id();
            if !self.selected_layer_ids.contains(&lid) {
                self.selected_layer_ids.push(lid);
            }
        }
    }

    pub fn set_targets(&mut self, targets: Vec<MoveTarget>) {
        self.selected_targets = targets;
        self.sync_layer_ids_from_targets();
    }

    pub fn set_single_layer(&mut self, layer_id: u64) {
        self.set_targets(vec![MoveTarget::Layer(layer_id)]);
    }

    pub fn sync_doc(&mut self, doc_id: u64, active_layer_id: u64, valid_ids: &[u64]) {
        if self.active_doc_id != Some(doc_id) {
            self.active_doc_id = Some(doc_id);
            self.set_single_layer(active_layer_id);
            self.hover_outline = None;
            self.marquee_drag = None;
            self.context_menu = None;
            self.pending_collapse_target = None;
            return;
        }
        self.selected_targets
            .retain(|t| valid_ids.contains(&t.layer_id()));
        if self.selected_targets.is_empty() && valid_ids.contains(&active_layer_id) {
            self.selected_targets
                .push(MoveTarget::Layer(active_layer_id));
        }
        self.sync_layer_ids_from_targets();
    }
}

/// Paint the Move Tool hover outline around the layer/group that clicking will pick.
pub fn paint_move_hover_outline(
    painter: &Painter,
    tf: &CanvasViewTransform,
    bounds: [f32; 4],
    accent: Color32,
) {
    paint_move_hover_outline_overlay(painter, tf, bounds, accent);
}

/// Paint the Move Tool rubber-band marquee selection rectangle + live outlines on matching layers.
pub fn paint_move_marquee_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    a_doc: Pos2,
    b_doc: Pos2,
    preview_bounds: &[[f32; 4]],
    accent: Color32,
) {
    paint_move_marquee_overlay_ui(painter, tf, a_doc, b_doc, preview_bounds, accent);
}
