//! Transactional Undo / Redo History for Pixel Patches and Selection Masks.
//!
//! Zero GUI dependencies: groups multi-layer filter commits, brush strokes, and selection edits
//! into atomic `HistoryTransaction` records capped at `MAX_HISTORY_TRANSACTIONS`.

use crate::engine::surface::PixelPatchUndo;
use crate::engine::tiled_surface::TiledSurface;
use crate::engine::vector::VectorShapeItem;

/// Maximum number of transactions retained in the undo stack.
pub const MAX_HISTORY_TRANSACTIONS: usize = 64;

#[derive(Debug, Clone)]
pub struct AddedLayerContent {
    pub layer: painter_protocol::LayerItem,
    pub pixels: Option<(u32, u32, Vec<u8>)>,
    pub vector_items: Option<Vec<VectorShapeItem>>,
}

#[derive(Debug, Clone)]
pub struct LayerStackSnapshot {
    pub layers: Vec<painter_protocol::LayerItem>,
    pub active_layer_id: u64,
    /// Content for layers replaced by the operation. Other layers keep their buffers.
    pub content: Vec<AddedLayerContent>,
}

/// A single reversible change within a `HistoryTransaction`.
#[derive(Debug, Clone)]
pub enum UndoDelta {
    PixelPatch(PixelPatchUndo),
    LayerStack {
        before: LayerStackSnapshot,
        after: LayerStackSnapshot,
    },
    RasterizedLayer {
        before: Box<AddedLayerContent>,
        after: Box<AddedLayerContent>,
    },
    AddedLayerSubtree {
        doc_id: u64,
        index: usize,
        root_id: u64,
        previous_active_id: u64,
        content: Vec<AddedLayerContent>,
    },
    LayerMaskEffect {
        layer_id: u64,
        before: painter_protocol::LayerMaskEffect,
        after: painter_protocol::LayerMaskEffect,
    },
    LayerStyle {
        layer_id: u64,
        before_opacity: u8,
        before_fill: u8,
        before_blend: painter_protocol::BlendMode,
        before_style: Option<painter_protocol::LayerStyleConfig>,
        after_opacity: u8,
        after_fill: u8,
        after_blend: painter_protocol::BlendMode,
        after_style: Option<painter_protocol::LayerStyleConfig>,
    },
    SelectionPatch {
        doc_id: u64,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
        width: u32,
        height: u32,
    },
    DocumentGeometry {
        doc_id: u64,
        before_width: u32,
        before_height: u32,
        before_bg_rgba: [u8; 4],
        after_width: u32,
        after_height: u32,
        after_bg_rgba: [u8; 4],
        /// `(layer_id, before_rgba, after_rgba)` for every affected Paint layer.
        layers: Vec<(u64, Vec<u8>, Vec<u8>)>,
        selection_before: Option<Vec<u8>>,
        selection_after: Option<Vec<u8>>,
    },
    /// Full `Vec<VectorShapeItem>` snapshot swap for a Vector Layer so geometry (not just
    /// pixels) stays authoritative across Undo/Redo.
    VectorLayerPatch {
        doc_id: u64,
        layer_id: u64,
        before: Vec<VectorShapeItem>,
        after: Vec<VectorShapeItem>,
    },
    /// O(1) lossless translation delta for an unbounded Paint layer (`TiledSurface`).
    LayerOffset {
        doc_id: u64,
        layer_id: u64,
        before_offset: (i32, i32),
        after_offset: (i32, i32),
    },
    /// Full `TiledSurface` snapshot swap (e.g. `Layer → Crop Layer to Canvas`) so trimming
    /// out-of-bounds pixels is 100% Undoable/Redoable.
    LayerSurfaceSnapshot {
        doc_id: u64,
        layer_id: u64,
        before: TiledSurface,
        after: TiledSurface,
    },
}

/// Atomic group of `UndoDelta` entries committed as a single user action.
#[derive(Debug, Clone)]
pub struct HistoryTransaction {
    pub doc_id: u64,
    pub label: String,
    pub deltas: Vec<UndoDelta>,
}

impl HistoryTransaction {
    pub fn is_empty(&self) -> bool {
        self.deltas.is_empty()
    }
}

/// Push a non-empty `HistoryTransaction` onto `undo_stack`, clearing `redo_stack`
/// and capping `undo_stack` at `MAX_HISTORY_TRANSACTIONS`.
pub fn push_history_transaction(
    undo_stack: &mut Vec<HistoryTransaction>,
    redo_stack: &mut Vec<HistoryTransaction>,
    tx: HistoryTransaction,
) {
    if tx.is_empty() {
        return;
    }
    redo_stack.clear();
    undo_stack.push(tx);
    if undo_stack.len() > MAX_HISTORY_TRANSACTIONS {
        let excess = undo_stack.len() - MAX_HISTORY_TRANSACTIONS;
        undo_stack.drain(..excess);
    }
}
