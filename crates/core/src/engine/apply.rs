//! Unified Target Resolution & Edit Guardrails for Paint, Filter, and Selection operations.
//!
//! Zero GUI dependencies: resolves which raster layers (or the `SelectionMask`) an operation
//! should affect, and returns structured `EditBlockReason` errors when an edit is disallowed.

use std::collections::HashMap;

use painter_protocol::{DocumentTab, LayerItem, LayerNodeKind};

/// Target scope for a pixel or filter operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyTarget {
    ActiveLayer,
    AllLayers,
    SelectionMask,
}

/// User-selected apply options for an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplyOptions {
    pub target: ApplyTarget,
    pub clip_to_selection: bool,
}

/// Broad category of editing operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    PixelPaint,
    PixelFilter,
    SelectionEdit,
}

/// Structured reason why an edit operation cannot proceed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditBlockReason {
    NoDocument,
    NoActiveLayer,
    LayerLocked,
    LayerHidden,
    NonRasterLayer,
    GroupNotPaintable,
    NoActiveSelection,
    NoEditableLayers,
}

/// Resolved execution targets for an operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTargets {
    pub layer_ids: Vec<u64>,
    pub target_selection_mask: bool,
    pub effective_clip: bool,
    pub skipped_non_raster: usize,
    pub skipped_locked_or_hidden: usize,
}

/// Default apply options based on current selection and Quick Mask state.
pub fn default_apply_options(has_selection: bool, quick_mask: bool) -> ApplyOptions {
    if quick_mask {
        ApplyOptions {
            target: ApplyTarget::SelectionMask,
            clip_to_selection: false,
        }
    } else {
        ApplyOptions {
            target: ApplyTarget::ActiveLayer,
            clip_to_selection: has_selection,
        }
    }
}

/// Inspect a layer and its ancestor chain for visibility and lock state.
/// Returns `(is_hidden, is_locked)`.
fn ancestor_hidden_or_locked(
    layer: &LayerItem,
    by_id: &HashMap<u64, &LayerItem>,
    max_depth: usize,
) -> (bool, bool) {
    let mut hidden = false;
    let mut locked = false;
    let mut current = Some(layer);
    let mut steps = 0;
    while let Some(node) = current {
        if !node.visible {
            hidden = true;
        }
        if node.locked {
            locked = true;
        }
        steps += 1;
        if steps > max_depth {
            break;
        }
        current = node.parent_id.and_then(|pid| by_id.get(&pid).copied());
    }
    (hidden, locked)
}

/// Returns `true` if `candidate` is a strict descendant of `ancestor_id`.
fn is_descendant_of(
    candidate: &LayerItem,
    ancestor_id: u64,
    by_id: &HashMap<u64, &LayerItem>,
    max_depth: usize,
) -> bool {
    let mut parent_id = candidate.parent_id;
    let mut steps = 0;
    while let Some(pid) = parent_id {
        if pid == ancestor_id {
            return true;
        }
        steps += 1;
        if steps > max_depth {
            break;
        }
        parent_id = by_id.get(&pid).and_then(|p| p.parent_id);
    }
    false
}

/// Resolve which layers (or the selection mask) should receive an edit operation.
pub fn resolve_apply_targets(
    doc: &DocumentTab,
    options: ApplyOptions,
    op: OperationKind,
    has_selection: bool,
    quick_mask: bool,
) -> Result<ResolvedTargets, EditBlockReason> {
    if options.target == ApplyTarget::SelectionMask
        || (quick_mask && op == OperationKind::PixelPaint)
    {
        if op == OperationKind::PixelFilter && !has_selection {
            return Err(EditBlockReason::NoActiveSelection);
        }
        return Ok(ResolvedTargets {
            layer_ids: Vec::new(),
            target_selection_mask: true,
            effective_clip: false,
            skipped_non_raster: 0,
            skipped_locked_or_hidden: 0,
        });
    }

    let by_id: HashMap<u64, &LayerItem> = doc.layers.iter().map(|l| (l.id, l)).collect();
    let max_depth = doc.layers.len() + 1;
    let effective_clip = options.clip_to_selection && has_selection;

    match options.target {
        ApplyTarget::SelectionMask => unreachable!("handled above"),
        ApplyTarget::ActiveLayer => {
            let Some(&active) = by_id.get(&doc.active_layer_id) else {
                return Err(EditBlockReason::NoActiveLayer);
            };
            let (hidden, locked) = ancestor_hidden_or_locked(active, &by_id, max_depth);
            if hidden {
                return Err(EditBlockReason::LayerHidden);
            }
            if locked {
                return Err(EditBlockReason::LayerLocked);
            }
            match active.kind {
                LayerNodeKind::Paint => Ok(ResolvedTargets {
                    layer_ids: vec![active.id],
                    target_selection_mask: false,
                    effective_clip,
                    skipped_non_raster: 0,
                    skipped_locked_or_hidden: 0,
                }),
                LayerNodeKind::Group => {
                    if op == OperationKind::PixelPaint {
                        return Err(EditBlockReason::GroupNotPaintable);
                    }
                    let mut layer_ids = Vec::new();
                    let mut skipped_non_raster = 0usize;
                    let mut skipped_locked_or_hidden = 0usize;
                    for layer in &doc.layers {
                        if !is_descendant_of(layer, active.id, &by_id, max_depth) {
                            continue;
                        }
                        match layer.kind {
                            LayerNodeKind::Paint => {
                                let (h, l) = ancestor_hidden_or_locked(layer, &by_id, max_depth);
                                if h || l {
                                    skipped_locked_or_hidden += 1;
                                } else {
                                    layer_ids.push(layer.id);
                                }
                            }
                            LayerNodeKind::Group => {}
                            _ => {
                                skipped_non_raster += 1;
                            }
                        }
                    }
                    if layer_ids.is_empty() {
                        return Err(EditBlockReason::NoEditableLayers);
                    }
                    Ok(ResolvedTargets {
                        layer_ids,
                        target_selection_mask: false,
                        effective_clip,
                        skipped_non_raster,
                        skipped_locked_or_hidden,
                    })
                }
                _ => Err(EditBlockReason::NonRasterLayer),
            }
        }
        ApplyTarget::AllLayers => {
            let mut layer_ids = Vec::new();
            let mut skipped_non_raster = 0usize;
            let mut skipped_locked_or_hidden = 0usize;
            for layer in &doc.layers {
                match layer.kind {
                    LayerNodeKind::Paint => {
                        let (h, l) = ancestor_hidden_or_locked(layer, &by_id, max_depth);
                        if h || l {
                            skipped_locked_or_hidden += 1;
                        } else {
                            layer_ids.push(layer.id);
                        }
                    }
                    LayerNodeKind::Group => {}
                    _ => {
                        skipped_non_raster += 1;
                    }
                }
            }
            if layer_ids.is_empty() {
                return Err(EditBlockReason::NoEditableLayers);
            }
            Ok(ResolvedTargets {
                layer_ids,
                target_selection_mask: false,
                effective_clip,
                skipped_non_raster,
                skipped_locked_or_hidden,
            })
        }
    }
}
