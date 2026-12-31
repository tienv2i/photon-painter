//! Krita Edit Shapes Tool (`KoPathTool`) parity commands (`L2`, zero GUI):
//! `segmentToLine`, `segmentToCurve`, `mergeNodes`, and `convertToPath`.

use std::collections::{BTreeMap, BTreeSet};

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::path_edit_handlers::{active_vector_layer, selected_nodes};
use crate::path_topology_ops::{commit_vector_mutation, reverse_knots};
use crate::shapes::VectorSubpath;
use crate::tools::SelectedPathNode;

fn collect_selected_segments(sub: &VectorSubpath, selected_indices: &BTreeSet<usize>) -> Vec<(usize, usize)> {
    let n = sub.knots.len();
    if n < 2 || selected_indices.is_empty() {
        return Vec::new();
    }
    let seg_count = if sub.closed { n } else { n - 1 };
    let mut out = Vec::new();
    for ki in 0..seg_count {
        let next = (ki + 1) % n;
        if selected_indices.contains(&ki) && selected_indices.contains(&next) {
            out.push((ki, next));
        }
    }
    // Single-node convenience: if only 1 node is selected, act on its outgoing segment.
    if out.is_empty()
        && selected_indices.len() == 1
        && let Some(&ki) = selected_indices.iter().next()
        && ki < seg_count
    {
        out.push((ki, (ki + 1) % n));
    }
    out
}

fn convert_selected_segments(session: &mut Session, to_curve: bool) -> Result<Value> {
    let (_, layer_id, mut data) = active_vector_layer(session)?;
    let nodes = selected_nodes(session, layer_id);
    if nodes.is_empty() {
        return Ok(json!({ "updated": 0 }));
    }
    let mut by_sub: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for n in &nodes {
        by_sub.entry(n.subpath_idx).or_default().insert(n.knot_idx);
    }
    let mut updated = 0usize;
    for (si, indices) in by_sub {
        let Some(sub) = data.path.subpaths.get_mut(si) else {
            continue;
        };
        let segs = collect_selected_segments(sub, &indices);
        for (a_idx, b_idx) in segs {
            let a = sub.knots[a_idx].anchor;
            let b = sub.knots[b_idx].anchor;
            if to_curve {
                let p1 = [a[0] + (b[0] - a[0]) / 3.0, a[1] + (b[1] - a[1]) / 3.0];
                let p2 = [a[0] + (b[0] - a[0]) * (2.0 / 3.0), a[1] + (b[1] - a[1]) * (2.0 / 3.0)];
                sub.knots[a_idx].out_ctrl = p1;
                sub.knots[b_idx].in_ctrl = p2;
            } else {
                sub.knots[a_idx].out_ctrl = a;
                sub.knots[a_idx].smooth = false;
                sub.knots[a_idx].symmetric = false;
                sub.knots[b_idx].in_ctrl = b;
                sub.knots[b_idx].smooth = false;
                sub.knots[b_idx].symmetric = false;
            }
            updated += 1;
        }
    }
    if updated == 0 {
        return Ok(json!({ "updated": 0 }));
    }
    commit_vector_mutation(session, layer_id, data, nodes)?;
    Ok(json!({ "updated": updated, "kind": if to_curve { "curve" } else { "line" } }))
}

/// Converts segments between selected nodes into straight lines (`painter.path.segmentToLine`).
pub fn handle_path_segment_to_line(session: &mut Session, _args: &Value) -> Result<Value> {
    convert_selected_segments(session, false)
}

/// Converts segments between selected nodes into cubic Bézier curves (`painter.path.segmentToCurve`).
pub fn handle_path_segment_to_curve(session: &mut Session, _args: &Value) -> Result<Value> {
    convert_selected_segments(session, true)
}

/// Merges two selected open endpoints into a single midpoint node preserving both outer handles
/// (`painter.path.mergeNodes`, Krita `KoPathTool::mergePoints` parity).
pub fn handle_path_merge_nodes(session: &mut Session, _args: &Value) -> Result<Value> {
    let (_, layer_id, mut data) = active_vector_layer(session)?;
    let nodes = selected_nodes(session, layer_id);
    if nodes.len() != 2 {
        return Ok(json!({ "merged": false }));
    }
    let a = nodes[0];
    let b = nodes[1];

    if a.subpath_idx == b.subpath_idx {
        let Some(sub) = data.path.subpaths.get_mut(a.subpath_idx) else {
            return Ok(json!({ "merged": false }));
        };
        let n = sub.knots.len();
        if sub.closed || n < 3 {
            return Ok(json!({ "merged": false }));
        }
        let is_endpoints = (a.knot_idx == 0 && b.knot_idx + 1 == n) || (b.knot_idx == 0 && a.knot_idx + 1 == n);
        if !is_endpoints {
            return Ok(json!({ "merged": false }));
        }
        let first = sub.knots[0];
        let last = sub.knots[n - 1];
        let mid = [(first.anchor[0] + last.anchor[0]) * 0.5, (first.anchor[1] + last.anchor[1]) * 0.5];
        let df = [mid[0] - first.anchor[0], mid[1] - first.anchor[1]];
        let dl = [mid[0] - last.anchor[0], mid[1] - last.anchor[1]];
        sub.knots[0].anchor = mid;
        sub.knots[0].out_ctrl = [first.out_ctrl[0] + df[0], first.out_ctrl[1] + df[1]];
        sub.knots[0].in_ctrl = [last.in_ctrl[0] + dl[0], last.in_ctrl[1] + dl[1]];
        sub.knots[0].smooth = false;
        sub.knots[0].symmetric = false;
        sub.knots.pop();
        sub.closed = true;
        commit_vector_mutation(
            session,
            layer_id,
            data,
            vec![SelectedPathNode { layer_id, subpath_idx: a.subpath_idx, knot_idx: 0 }],
        )?;
        return Ok(json!({ "merged": true, "closed": true }));
    }

    let (lo, hi) = if a.subpath_idx < b.subpath_idx { (a, b) } else { (b, a) };
    let (Some(sub_lo), Some(sub_hi)) = (data.path.subpaths.get(lo.subpath_idx), data.path.subpaths.get(hi.subpath_idx))
    else {
        return Ok(json!({ "merged": false }));
    };
    if sub_lo.closed || sub_hi.closed || sub_lo.knots.is_empty() || sub_hi.knots.is_empty() {
        return Ok(json!({ "merged": false }));
    }
    let lo_is_end = lo.knot_idx == 0 || lo.knot_idx + 1 == sub_lo.knots.len();
    let hi_is_end = hi.knot_idx == 0 || hi.knot_idx + 1 == sub_hi.knots.len();
    if !lo_is_end || !hi_is_end {
        return Ok(json!({ "merged": false }));
    }
    let mut knots_a = sub_lo.knots.clone();
    let mut knots_b = sub_hi.knots.clone();
    let op = sub_lo.op;
    if lo.knot_idx == 0 {
        reverse_knots(&mut knots_a);
    }
    if hi.knot_idx + 1 == knots_b.len() {
        reverse_knots(&mut knots_b);
    }
    let merge_idx = knots_a.len() - 1;
    let tail_a = knots_a[merge_idx];
    let head_b = knots_b[0];
    let mid = [(tail_a.anchor[0] + head_b.anchor[0]) * 0.5, (tail_a.anchor[1] + head_b.anchor[1]) * 0.5];
    let da = [mid[0] - tail_a.anchor[0], mid[1] - tail_a.anchor[1]];
    let db = [mid[0] - head_b.anchor[0], mid[1] - head_b.anchor[1]];
    knots_a[merge_idx].anchor = mid;
    knots_a[merge_idx].in_ctrl = [tail_a.in_ctrl[0] + da[0], tail_a.in_ctrl[1] + da[1]];
    knots_a[merge_idx].out_ctrl = [head_b.out_ctrl[0] + db[0], head_b.out_ctrl[1] + db[1]];
    knots_a[merge_idx].smooth = false;
    knots_a[merge_idx].symmetric = false;
    knots_a.extend_from_slice(&knots_b[1..]);
    data.path.subpaths[lo.subpath_idx] = VectorSubpath { knots: knots_a, closed: false, op };
    data.path.subpaths.remove(hi.subpath_idx);
    let subpaths = data.path.subpaths.len();
    commit_vector_mutation(
        session,
        layer_id,
        data,
        vec![SelectedPathNode { layer_id, subpath_idx: lo.subpath_idx, knot_idx: merge_idx }],
    )?;
    Ok(json!({ "merged": true, "closed": false, "subpaths": subpaths }))
}

/// Converts the active parametric `live_shape` vector layer into a free Bézier path, or converts
/// an active `Text` layer into an editable vector path (`painter.path.convertToPath`).
pub fn handle_path_convert_to_path(session: &mut Session, args: &Value) -> Result<Value> {
    let target = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let layer = doc.active_layer().ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
        match &layer.kind {
            LayerKind::Vector(v) if v.live_shape.is_some() => Some((layer.id, Some(v.clone()))),
            LayerKind::Text(_) => Some((layer.id, None)),
            _ => None,
        }
    };
    let Some((layer_id, live_vec)) = target else {
        return Ok(json!({ "converted": false }));
    };
    let Some(mut data) = live_vec else {
        return crate::vector_handlers::handle_text_to_path(session, args);
    };
    data.live_shape = None;
    commit_vector_mutation(session, layer_id, data, Vec::new())?;
    Ok(json!({ "converted": true, "from": "live_shape", "layer_id": layer_id }))
}

/// Resets accumulated linear transformations (rotation, mirror, scale, skew) on the active
/// unlocked vector shape layer around its current bounding-box center (`painter.shape.resetTransform`).
pub fn handle_shape_reset_transform(session: &mut Session, _args: &Value) -> Result<Value> {
    let (doc_id, layer_id, rev, dirty, reset) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
        let doc_bounds = crate::geom::PixelRect::from_size(doc.size);
        let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
        let LayerKind::Vector(vec_data) = &mut layer.kind else {
            return Err(EngineError::Failed(format!("layer `{}` is not a vector layer", layer.name)));
        };
        let reset = vec_data.reset_transform(doc_bounds);
        if reset {
            doc.rebuild_ancestor_blends(lid);
            doc.touch();
        }
        (doc.id, lid, doc.revision, doc_bounds, reset)
    };
    if reset {
        session.slot_mut::<crate::tools::PainterState>()?.record_dirty(doc_id, rev, Some(dirty));
    }
    Ok(json!({ "layer_id": layer_id, "reset": reset }))
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, EngineError, Install, Result, Session};
    use serde_json::json;

    use crate::doc::{LayerKind, PainterDocumentSlot};
    use crate::shapes::{VectorKnot, VectorLayerData, VectorPath, VectorSubpath};
    use crate::tools::{PainterState, SelectedPathNode};
    use crate::vector::{FillRule, PathOp};

    fn setup_session() -> Result<Session> {
        let mut install = Install::default();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })))?;
        Ok(s)
    }

    fn knot(x: f64, y: f64) -> VectorKnot {
        VectorKnot {
            anchor: [x, y],
            in_ctrl: [x, y],
            out_ctrl: [x, y],
            smooth: false,
            symmetric: false,
            width_scale: 1.0,
        }
    }

    #[test]
    fn segment_to_curve_and_back_to_line_roundtrip() -> Result<()> {
        let mut s = setup_session()?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rect", "x0": 20, "y0": 20, "x1": 110, "y1": 80 }),
        ))?;
        let lid = s
            .slot::<PainterDocumentSlot>()?
            .active_doc()
            .and_then(|d| d.active_layer_id)
            .ok_or_else(|| EngineError::Failed("missing layer".into()))?;
        {
            let ws = s.slot_mut::<PainterState>()?;
            ws.selected_path_nodes = vec![
                SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 0 },
                SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 1 },
            ];
            ws.selected_path_node = ws.selected_path_nodes.first().copied();
        }
        let curved = s.execute(CommandInvocation::new("painter.path.segmentToCurve", json!({})))?;
        assert_eq!(curved.data["updated"], json!(1));
        {
            let doc =
                s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
            let Some(LayerKind::Vector(v)) = doc.layer(lid).map(|l| &l.kind) else {
                return Err(EngineError::Failed("expected vector".into()));
            };
            let k0 = v.path.subpaths[0].knots[0];
            assert!((k0.out_ctrl[0] - 50.0).abs() < 1e-4, "expected 1/3 handle x=50, got {}", k0.out_ctrl[0]);
        }
        let lined = s.execute(CommandInvocation::new("painter.path.segmentToLine", json!({})))?;
        assert_eq!(lined.data["updated"], json!(1));
        {
            let doc =
                s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
            let Some(LayerKind::Vector(v)) = doc.layer(lid).map(|l| &l.kind) else {
                return Err(EngineError::Failed("expected vector".into()));
            };
            let k0 = v.path.subpaths[0].knots[0];
            assert_eq!(k0.out_ctrl, k0.anchor);
        }
        Ok(())
    }

    #[test]
    fn merge_nodes_collapses_two_open_endpoints_to_midpoint() -> Result<()> {
        let mut s = setup_session()?;
        let sub_a =
            VectorSubpath { knots: vec![knot(10.0, 10.0), knot(40.0, 10.0)], closed: false, op: PathOp::Combine };
        let sub_b =
            VectorSubpath { knots: vec![knot(60.0, 10.0), knot(90.0, 10.0)], closed: false, op: PathOp::Combine };
        let lid = {
            let doc = s
                .slot_mut::<PainterDocumentSlot>()?
                .active_doc_mut()
                .ok_or_else(|| EngineError::Failed("no doc".into()))?;
            let id = doc.alloc_layer_id();
            let v = VectorLayerData::new(
                VectorPath { subpaths: vec![sub_a, sub_b], fill_rule: FillRule::NonZero, inverted: false },
                None,
                None,
                crate::geom::PixelRect::from_size(doc.size),
            );
            doc.layers.push(crate::doc::LayerNode::new(id, "Open", LayerKind::Vector(v)));
            doc.active_layer_id = Some(id);
            id
        };
        {
            let ws = s.slot_mut::<PainterState>()?;
            ws.selected_path_nodes = vec![
                SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 1 },
                SelectedPathNode { layer_id: lid, subpath_idx: 1, knot_idx: 0 },
            ];
            ws.selected_path_node = ws.selected_path_nodes.first().copied();
        }
        let res = s.execute(CommandInvocation::new("painter.path.mergeNodes", json!({})))?;
        assert_eq!(res.data["merged"], json!(true));
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let Some(LayerKind::Vector(v)) = doc.layer(lid).map(|l| &l.kind) else {
            return Err(EngineError::Failed("expected vector".into()));
        };
        assert_eq!(v.path.subpaths.len(), 1);
        assert_eq!(v.path.subpaths[0].knots.len(), 3);
        assert_eq!(v.path.subpaths[0].knots[1].anchor, [50.0, 10.0]);
        Ok(())
    }

    #[test]
    fn convert_to_path_bakes_live_shape_and_converts_text() -> Result<()> {
        let mut s = setup_session()?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rounded_rect", "x0": 10, "y0": 10, "x1": 90, "y1": 70 }),
        ))?;
        let res = s.execute(CommandInvocation::new("painter.path.convertToPath", json!({})))?;
        assert_eq!(res.data["converted"], json!(true));
        assert_eq!(res.data["from"], json!("live_shape"));
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        assert!(matches!(doc.active_layer().map(|l| &l.kind), Some(LayerKind::Vector(v)) if v.live_shape.is_none()));

        s.execute(CommandInvocation::new("painter.text.create", json!({ "text": "Krita", "x": 20, "y": 50 })))?;
        let txt_res = s.execute(CommandInvocation::new("painter.path.convertToPath", json!({})))?;
        assert!(txt_res.data.is_object());
        let doc2 = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        assert!(matches!(doc2.active_layer().map(|l| &l.kind), Some(LayerKind::Vector(_))));
        Ok(())
    }

    #[test]
    fn reset_transform_restores_rotated_and_mirrored_vector_shape() -> Result<()> {
        let mut s = setup_session()?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 20, "y0": 30, "x1": 100, "y1": 70 }),
        ))?;
        let before = {
            let doc =
                s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
            let Some(LayerKind::Vector(v)) = doc.active_layer().map(|l| &l.kind) else {
                return Err(EngineError::Failed("expected vector".into()));
            };
            assert!(v.cumulative_linear.is_none());
            v.path.subpaths[0].knots.iter().map(|k| k.anchor).collect::<Vec<_>>()
        };

        s.execute(CommandInvocation::new("painter.transform.each", json!({ "rotation_deg": 90.0 })))?;
        s.execute(CommandInvocation::new("painter.transform.each", json!({ "flip_h": true })))?;
        {
            let doc =
                s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
            let Some(LayerKind::Vector(v)) = doc.active_layer().map(|l| &l.kind) else {
                return Err(EngineError::Failed("expected vector".into()));
            };
            assert!(v.cumulative_linear.is_some());
        }

        let res = s.execute(CommandInvocation::new("painter.shape.resetTransform", json!({})))?;
        assert_eq!(res.data["reset"], json!(true));
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let Some(LayerKind::Vector(v)) = doc.active_layer().map(|l| &l.kind) else {
            return Err(EngineError::Failed("expected vector".into()));
        };
        assert!(v.cumulative_linear.is_none());
        for (got, exp) in v.path.subpaths[0].knots.iter().map(|k| k.anchor).zip(before.iter()) {
            assert!((got[0] - exp[0]).abs() < 1e-4 && (got[1] - exp[1]).abs() < 1e-4);
        }
        Ok(())
    }

    #[test]
    fn vector_cut_copy_and_paste_at_cursor_preserve_vector_layer() -> Result<()> {
        let mut s = setup_session()?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 10, "y0": 10, "x1": 50, "y1": 50 }),
        ))?;
        s.execute(CommandInvocation::new("painter.edit.copy", json!({})))?;
        let pasted = s.execute(CommandInvocation::new("painter.edit.paste", json!({ "x": 140.0, "y": 150.0 })))?;
        assert_eq!(pasted.data["kind"], json!("vector"));
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let Some(LayerKind::Vector(v)) = doc.active_layer().map(|l| &l.kind) else {
            return Err(EngineError::Failed("expected pasted vector".into()));
        };
        let bounds =
            crate::transform::compute_vector_bounds(v).ok_or_else(|| EngineError::Failed("no bounds".into()))?;
        let cx = (bounds[0] + bounds[2]) * 0.5;
        let cy = (bounds[1] + bounds[3]) * 0.5;
        assert!((cx - 140.0).abs() < 1e-3 && (cy - 150.0).abs() < 1e-3);

        let before_layers = doc.layers.len();
        s.execute(CommandInvocation::new("painter.edit.cut", json!({})))?;
        let doc2 = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        assert_eq!(doc2.layers.len(), before_layers - 1);
        Ok(())
    }
}
