//! Vector Path & Compound Object operations (`L2`, zero GUI).
//!
//! Covers fill rule, open/close path, true geometric Boolean ops (`combine`/`subtract`/`intersect`/`exclude`),
//! `breakApart`, and `combineLayers` (supporting both root and grouped vector layers).

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::{LayerKind, LayerNode, PainterDocument, PainterDocumentSlot};
use crate::geom::PixelRect;
use crate::shapes::{VectorLayerData, VectorPath, VectorSubpath};
use crate::tools::{PainterState, SelectedPathNode};
use crate::vector::{FillRule, PathOp};
use crate::vector_boolean::{BOOLEAN_FLATTEN_TOL, divide_polygon_groups, fold_boolean_groups, subpaths_to_polygons};

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

fn collect_doc_vector_order_rec(layers: &[LayerNode], out: &mut Vec<u64>) {
    for layer in layers {
        match &layer.kind {
            LayerKind::Vector(_) => out.push(layer.id),
            LayerKind::Group { children, .. } => collect_doc_vector_order_rec(children, out),
            _ => {}
        }
    }
}

fn find_sibling_below_vector_rec(layers: &[LayerNode], target_id: u64) -> Option<u64> {
    if let Some(pos) = layers.iter().position(|l| l.id == target_id) {
        if pos > 0 && matches!(layers[pos - 1].kind, LayerKind::Vector(_)) {
            return Some(layers[pos - 1].id);
        }
        return None;
    }
    for layer in layers {
        if let LayerKind::Group { children, .. } = &layer.kind
            && let Some(found) = find_sibling_below_vector_rec(children, target_id)
        {
            return Some(found);
        }
    }
    None
}

pub(crate) fn remove_layers_by_ids_rec(layers: &mut Vec<LayerNode>, remove_ids: &[u64]) {
    layers.retain(|l| !remove_ids.contains(&l.id));
    for layer in layers.iter_mut() {
        if let LayerKind::Group { children, .. } = &mut layer.kind {
            remove_layers_by_ids_rec(children, remove_ids);
        }
    }
}

fn splice_layer_in_tree_rec(layers: &mut Vec<LayerNode>, target_id: u64, replacement: Vec<LayerNode>) -> bool {
    if let Some(pos) = layers.iter().position(|l| l.id == target_id) {
        layers.splice(pos..=pos, replacement);
        return true;
    }
    for layer in layers.iter_mut() {
        if let LayerKind::Group { children, .. } = &mut layer.kind
            && splice_layer_in_tree_rec(children, target_id, replacement.clone())
        {
            return true;
        }
    }
    false
}

/// Collects target vector layer IDs in bottom-to-top document order (works at root and inside groups).
pub(crate) fn collect_target_vector_ids(doc: &PainterDocument) -> Vec<u64> {
    vector_targets(doc, true)
}

fn vector_targets(doc: &PainterDocument, include_below: bool) -> Vec<u64> {
    let mut ids: Vec<_> = doc
        .move_layer_ids()
        .iter()
        .copied()
        .filter(|&id| doc.layer(id).is_some_and(|l| matches!(l.kind, LayerKind::Vector(_))))
        .collect();
    if !include_below && ids.len() != doc.move_layer_ids().len() {
        return Vec::new();
    }
    if include_below
        && ids.len() == 1
        && let Some(active) = ids.first().copied()
        && let Some(below) = find_sibling_below_vector_rec(&doc.layers, active)
    {
        ids.insert(0, below);
    }
    let mut order = Vec::new();
    collect_doc_vector_order_rec(&doc.layers, &mut order);
    ids.sort_by_key(|id| order.iter().position(|x| x == id).unwrap_or(usize::MAX));
    ids
}

pub fn selected_path_actions(doc: &PainterDocument) -> (bool, bool) {
    let ids = vector_targets(doc, false);
    if ids.iter().any(|&id| doc.layer_locked_in_tree(id)) {
        return (false, false);
    }
    let multiple = ids.len() >= 2;
    (
        multiple
            || ids
                .first()
                .and_then(|&id| doc.layer(id))
                .is_some_and(|l| matches!(&l.kind, LayerKind::Vector(v) if v.path.subpaths.len()>=2)),
        multiple,
    )
}

fn include_below(args: &Value, cmd: &str) -> Result<bool> {
    args.get("include_below")
        .map_or(Ok(true), |v| v.as_bool().ok_or_else(|| invalid(cmd, "include_below must be boolean")))
}

/// Returns true if `painter.path.boolean` or `painter.path.blend` has >=2 target vector layers or subpaths.
pub fn can_boolean_vectors(doc: &PainterDocument) -> bool {
    let ids = collect_target_vector_ids(doc);
    if ids.len() >= 2 {
        return true;
    }
    ids.first()
        .and_then(|&id| doc.layer(id))
        .is_some_and(|l| matches!(&l.kind, LayerKind::Vector(v) if v.path.subpaths.len() >= 2))
}

/// Returns true if `painter.path.combineLayers` has >=2 target vector layers.
pub fn can_combine_vector_layers(doc: &PainterDocument) -> bool {
    collect_target_vector_ids(doc).len() >= 2
}

fn resolve_break_apart_target_id(doc: &PainterDocument) -> Option<u64> {
    let active = doc.active_layer()?;
    if active.locked {
        return None;
    }
    match &active.kind {
        LayerKind::Vector(v) if v.path.subpaths.len() >= 2 => Some(active.id),
        LayerKind::Group { children, vector_layer: true, .. } => children.iter().rev().find_map(|c| {
            (!c.locked && matches!(&c.kind, LayerKind::Vector(v) if v.path.subpaths.len() >= 2)).then_some(c.id)
        }),
        _ => None,
    }
}

/// Returns true if `painter.path.breakApart` can split the active vector object (>=2 subpaths).
pub fn can_break_apart_vector(doc: &PainterDocument) -> bool {
    resolve_break_apart_target_id(doc).is_some()
}

pub fn handle_path_set_fill_rule(session: &mut Session, args: &Value) -> Result<Value> {
    let raw = args
        .get("rule")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("painter.path.setFillRule", "missing `rule` (`non_zero` | `even_odd`)"))?;
    let rule = match raw.trim().to_ascii_lowercase().as_str() {
        "non_zero" | "nonzero" => FillRule::NonZero,
        "even_odd" | "evenodd" => FillRule::EvenOdd,
        _ => return Err(invalid("painter.path.setFillRule", format!("unknown fill rule `{raw}`"))),
    };
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
    let bounds = PixelRect::from_size(doc.size);
    let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
    let LayerKind::Vector(ref mut data) = layer.kind else {
        return Err(EngineError::Failed(format!("layer `{}` is not a vector layer", layer.name)));
    };
    data.path.fill_rule = rule;
    data.rebuild_cache(bounds);
    doc.touch();
    let rule_str = match rule {
        FillRule::NonZero => "non_zero",
        FillRule::EvenOdd => "even_odd",
    };
    Ok(json!({ "layer_id": lid, "rule": rule_str }))
}

pub fn handle_path_toggle_closed(session: &mut Session, _args: &Value) -> Result<Value> {
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
    let bounds = PixelRect::from_size(doc.size);
    let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
    let LayerKind::Vector(ref mut data) = layer.kind else {
        return Err(EngineError::Failed(format!("layer `{}` is not a vector layer", layer.name)));
    };
    if data.path.subpaths.is_empty() {
        return Err(EngineError::Failed("vector layer has no subpaths".to_string()));
    }
    let next_closed = !data.path.subpaths.iter().all(|s| s.closed);
    for sub in &mut data.path.subpaths {
        sub.closed = next_closed;
    }
    data.live_shape = None;
    data.rebuild_cache(bounds);
    doc.touch();
    Ok(json!({ "layer_id": lid, "closed": next_closed }))
}

type PolygonGroup = (Vec<Vec<(f64, f64)>>, FillRule);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BooleanAction {
    Op(PathOp),
    Divide,
}

impl BooleanAction {
    fn from_key(raw: &str) -> Option<Self> {
        if raw.trim().eq_ignore_ascii_case("divide") {
            return Some(Self::Divide);
        }
        PathOp::from_key(raw).map(Self::Op)
    }

    fn apply(self, groups: &[PolygonGroup]) -> Vec<VectorSubpath> {
        match self {
            Self::Op(op) => fold_boolean_groups(groups, op),
            Self::Divide => divide_polygon_groups(groups),
        }
    }
}

fn apply_boolean_selected_subpaths(
    doc: &mut PainterDocument,
    action: BooleanAction,
    nodes: &[SelectedPathNode],
) -> Result<(u64, usize)> {
    let mut layer_ids: Vec<u64> = Vec::new();
    for node in nodes {
        if doc.layer(node.layer_id).is_some_and(|l| matches!(l.kind, LayerKind::Vector(_)))
            && !layer_ids.contains(&node.layer_id)
        {
            layer_ids.push(node.layer_id);
        }
    }
    if layer_ids.len() >= 2 {
        return apply_geometric_boolean_ids(doc, action, &layer_ids);
    }
    let Some(&lid) = layer_ids.first() else {
        return apply_geometric_boolean(doc, action);
    };
    let mut sub_indices: Vec<usize> = Vec::new();
    for node in nodes {
        if node.layer_id == lid && !sub_indices.contains(&node.subpath_idx) {
            sub_indices.push(node.subpath_idx);
        }
    }
    sub_indices.sort_unstable();
    if sub_indices.len() < 2 {
        return apply_geometric_boolean(doc, action);
    }
    let bounds = PixelRect::from_size(doc.size);
    let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("vector layer not found".to_string()))?;
    let LayerKind::Vector(ref mut data) = layer.kind else {
        return Err(EngineError::Failed("layer is not a vector layer".to_string()));
    };
    let valid_indices: Vec<usize> = sub_indices.into_iter().filter(|&i| i < data.path.subpaths.len()).collect();
    if valid_indices.len() < 2 {
        return Err(EngineError::Failed("need at least 2 selected subpaths".to_string()));
    }
    let rule = data.path.fill_rule;
    let groups: Vec<_> = valid_indices
        .iter()
        .map(|&idx| (subpaths_to_polygons(std::slice::from_ref(&data.path.subpaths[idx]), BOOLEAN_FLATTEN_TOL), rule))
        .collect();
    let result_subs = action.apply(&groups);
    let mut next_subs = Vec::with_capacity(data.path.subpaths.len() - valid_indices.len() + result_subs.len());
    let first_idx = valid_indices[0];
    for (idx, sub) in data.path.subpaths.iter().enumerate() {
        if idx == first_idx {
            next_subs.extend(result_subs.iter().cloned());
        }
        if !valid_indices.contains(&idx) {
            next_subs.push(sub.clone());
        }
    }
    let count = next_subs.len();
    data.path = VectorPath { subpaths: next_subs, fill_rule: FillRule::NonZero, inverted: false };
    data.live_shape = None;
    data.rebuild_cache(bounds);
    doc.touch();
    Ok((lid, count))
}

fn apply_geometric_boolean(doc: &mut PainterDocument, action: BooleanAction) -> Result<(u64, usize)> {
    let ids = collect_target_vector_ids(doc);
    apply_geometric_boolean_ids(doc, action, &ids)
}

fn apply_geometric_boolean_ids(doc: &mut PainterDocument, action: BooleanAction, ids: &[u64]) -> Result<(u64, usize)> {
    if ids.iter().any(|&id| doc.layer_locked_in_tree(id)) {
        return Err(EngineError::Failed("locked vector".into()));
    }
    if ids.is_empty() {
        return Err(EngineError::Failed("no vector layer selected".to_string()));
    }
    let bounds = PixelRect::from_size(doc.size);

    if ids.len() == 1 {
        let lid = ids[0];
        let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("vector layer not found".to_string()))?;
        let LayerKind::Vector(ref mut data) = layer.kind else {
            return Err(EngineError::Failed("layer is not a vector layer".to_string()));
        };
        if data.path.subpaths.len() < 2 {
            return Err(EngineError::Failed("need at least 2 vector layers or subpaths".to_string()));
        }
        let rule = data.path.fill_rule;
        let groups: Vec<_> = data
            .path
            .subpaths
            .iter()
            .map(|sub| (subpaths_to_polygons(std::slice::from_ref(sub), BOOLEAN_FLATTEN_TOL), rule))
            .collect();
        let result_subs = action.apply(&groups);
        let count = result_subs.len();
        data.path = VectorPath { subpaths: result_subs, fill_rule: FillRule::NonZero, inverted: false };
        data.live_shape = None;
        data.rebuild_cache(bounds);
        doc.touch();
        return Ok((lid, count));
    }

    let base_id = ids[0];
    let mut groups = Vec::with_capacity(ids.len());
    let mut fill_color = None;
    let mut stroke = None;
    let mut brush_stroke = None;
    for (idx, &id) in ids.iter().enumerate() {
        if let Some(LayerKind::Vector(v)) = doc.layer(id).map(|l| &l.kind) {
            if idx == 0 {
                fill_color = v.fill_color;
                stroke = v.stroke;
                brush_stroke = v.brush_stroke;
            }
            groups.push((subpaths_to_polygons(&v.path.subpaths, BOOLEAN_FLATTEN_TOL), v.path.fill_rule));
        }
    }
    let result_subs = action.apply(&groups);
    let sub_count = result_subs.len();
    let remove_ids: Vec<u64> = ids[1..].to_vec();
    remove_layers_by_ids_rec(&mut doc.layers, &remove_ids);
    if let Some(base_layer) = doc.layer_mut(base_id) {
        let path = VectorPath { subpaths: result_subs, fill_rule: FillRule::NonZero, inverted: false };
        let mut data = VectorLayerData::new(path, fill_color, stroke, bounds);
        data.brush_stroke = brush_stroke;
        if brush_stroke.is_some() {
            data.rebuild_cache(bounds);
        }
        base_layer.kind = LayerKind::Vector(data);
    }
    doc.active_layer_id = Some(base_id);
    doc.move_layer_selection.clear();
    doc.touch();
    Ok((base_id, sub_count))
}

fn combine_vector_layers_compound(doc: &mut PainterDocument, below: bool) -> Result<(u64, usize)> {
    let ids = vector_targets(doc, below);
    if ids.iter().any(|&id| doc.layer_locked_in_tree(id)) {
        return Err(EngineError::Failed("locked vector".into()));
    }
    if ids.len() < 2 {
        return Err(EngineError::Failed("need at least 2 vector layers to combine".to_string()));
    }
    let bounds = PixelRect::from_size(doc.size);
    let base_id = ids[0];
    let mut combined_subs = Vec::new();
    let mut fill_color = None;
    let mut stroke = None;
    let mut brush_stroke = None;
    let mut fill_rule = FillRule::NonZero;
    for (idx, &id) in ids.iter().enumerate() {
        if let Some(LayerKind::Vector(v)) = doc.layer(id).map(|l| &l.kind) {
            if idx == 0 {
                fill_color = v.fill_color;
                stroke = v.stroke;
                brush_stroke = v.brush_stroke;
                fill_rule = v.path.fill_rule;
            }
            combined_subs.extend(v.path.subpaths.iter().cloned());
        }
    }
    let sub_count = combined_subs.len();
    let remove_ids: Vec<u64> = ids[1..].to_vec();
    remove_layers_by_ids_rec(&mut doc.layers, &remove_ids);
    if let Some(base_layer) = doc.layer_mut(base_id) {
        let path = VectorPath { subpaths: combined_subs, fill_rule, inverted: false };
        let mut data = VectorLayerData::new(path, fill_color, stroke, bounds);
        data.brush_stroke = brush_stroke;
        if brush_stroke.is_some() {
            data.rebuild_cache(bounds);
        }
        base_layer.kind = LayerKind::Vector(data);
    }
    doc.active_layer_id = Some(base_id);
    doc.move_layer_selection.clear();
    doc.touch();
    Ok((base_id, sub_count))
}

pub fn handle_path_boolean(session: &mut Session, args: &Value) -> Result<Value> {
    let raw = args.get("op").and_then(Value::as_str).ok_or_else(|| {
        invalid("painter.path.boolean", "missing `op` (`combine` | `subtract` | `intersect` | `exclude` | `divide`)")
    })?;
    let action = BooleanAction::from_key(raw)
        .ok_or_else(|| invalid("painter.path.boolean", format!("unknown boolean op `{raw}`")))?;
    let below = include_below(args, "painter.path.boolean")?;
    let selected_only = match args.get("scope") {
        None => false,
        Some(v) => match v.as_str() {
            Some("all") => false,
            Some("selected_subpaths") => true,
            _ => {
                return Err(invalid("painter.path.boolean", "`scope` must be `all` or `selected_subpaths`"));
            }
        },
    };
    let nodes = if selected_only {
        session
            .slot::<PainterState>()
            .map(|ws| {
                if !ws.selected_path_nodes.is_empty() {
                    ws.selected_path_nodes.clone()
                } else {
                    ws.selected_path_node.into_iter().collect()
                }
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let (layer_id, subpath_count) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        if selected_only && !below {
            let selected: std::collections::HashSet<_> = nodes.iter().map(|n| (n.layer_id, n.subpath_idx)).collect();
            if selected.len() < 2
                || nodes
                    .iter()
                    .any(|n| !doc.move_layer_ids().contains(&n.layer_id) || doc.layer_locked_in_tree(n.layer_id))
            {
                return Err(EngineError::Failed("select two editable subpaths".into()));
            }
        }
        if selected_only && !nodes.is_empty() {
            apply_boolean_selected_subpaths(doc, action, &nodes)?
        } else {
            let ids = vector_targets(doc, below);
            apply_geometric_boolean_ids(doc, action, &ids)?
        }
    };
    if let Ok(ws) = session.slot_mut::<PainterState>() {
        ws.selected_path_nodes.clear();
        ws.selected_path_node = None;
    }
    Ok(json!({ "layer_id": layer_id, "op": raw, "subpaths": subpath_count }))
}

pub fn handle_path_combine_layers(session: &mut Session, args: &Value) -> Result<Value> {
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let (layer_id, subpath_count) =
        combine_vector_layers_compound(doc, include_below(args, "painter.path.combineLayers")?)?;
    Ok(json!({ "layer_id": layer_id, "subpaths": subpath_count }))
}

pub fn handle_path_break_apart(session: &mut Session, _args: &Value) -> Result<Value> {
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let lid = resolve_break_apart_target_id(doc)
        .ok_or_else(|| EngineError::Failed("vector layer must have at least 2 subpaths to break apart".to_string()))?;
    let bounds = PixelRect::from_size(doc.size);
    let (base_name, fill_color, stroke, brush_stroke, fill_rule, subpaths) = {
        let layer = doc.layer(lid).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
        let LayerKind::Vector(v) = &layer.kind else {
            return Err(EngineError::Failed(format!("layer `{}` is not a vector layer", layer.name)));
        };
        if v.path.subpaths.len() < 2 {
            return Err(EngineError::Failed("vector layer must have at least 2 subpaths to break apart".to_string()));
        }
        (layer.name.clone(), v.fill_color, v.stroke, v.brush_stroke, v.path.fill_rule, v.path.subpaths.clone())
    };
    let created_count = subpaths.len();
    let mut new_layers = Vec::with_capacity(created_count);
    for (idx, mut sub) in subpaths.into_iter().enumerate() {
        sub.op = PathOp::Combine;
        let path = VectorPath { subpaths: vec![sub], fill_rule, inverted: false };
        let mut data = VectorLayerData::new(path, fill_color, stroke, bounds);
        data.brush_stroke = brush_stroke;
        if brush_stroke.is_some() {
            data.rebuild_cache(bounds);
        }
        let id = if idx == 0 { lid } else { doc.alloc_layer_id() };
        let name = if idx == 0 { base_name.clone() } else { format!("{base_name} ({})", idx + 1) };
        new_layers.push(LayerNode::new(id, name, LayerKind::Vector(data)));
    }
    let last_id = new_layers.last().map_or(lid, |l| l.id);
    if !splice_layer_in_tree_rec(&mut doc.layers, lid, new_layers) {
        return Err(EngineError::Failed("active layer not found in layer tree".to_string()));
    }
    doc.active_layer_id = Some(last_id);
    doc.move_layer_selection = vec![last_id];
    doc.touch();
    Ok(json!({ "count": created_count, "active_layer_id": last_id }))
}
