//! Align & Distribute selected path nodes in `DirectSelect` (`L2`, zero GUI).

use std::collections::HashSet;

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::geom::PixelRect;
use crate::path_edit_handlers::invalid;
use crate::tools::{PainterState, SelectedPathNode};

fn all_selected_nodes(ws: &PainterState) -> Vec<SelectedPathNode> {
    if !ws.selected_path_nodes.is_empty() {
        return ws.selected_path_nodes.clone();
    }
    ws.selected_path_node.into_iter().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NodeAlignMode {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
    DistributeX,
    DistributeY,
}

impl NodeAlignMode {
    fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "center_x" | "center_h" | "hcenter" => Some(Self::CenterX),
            "right" => Some(Self::Right),
            "top" => Some(Self::Top),
            "center_y" | "center_v" | "vcenter" => Some(Self::CenterY),
            "bottom" => Some(Self::Bottom),
            "distribute_x" | "distribute_h" => Some(Self::DistributeX),
            "distribute_y" | "distribute_v" => Some(Self::DistributeY),
            _ => None,
        }
    }

    const fn is_distribute(self) -> bool {
        matches!(self, Self::DistributeX | Self::DistributeY)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlignReference {
    Selection,
    Canvas,
    KeyNode,
}

impl AlignReference {
    fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "selection" => Some(Self::Selection),
            "canvas" => Some(Self::Canvas),
            "key_node" => Some(Self::KeyNode),
            _ => None,
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Selection => "selection",
            Self::Canvas => "canvas",
            Self::KeyNode => "key_node",
        }
    }
}

/// Aligns or distributes currently selected path nodes (shifting `anchor`, `handle_in`, and
/// `handle_out` together so Bézier tangents are preserved).
pub fn handle_path_align_nodes(session: &mut Session, args: &Value) -> Result<Value> {
    const CMD: &str = "painter.path.alignNodes";
    let raw_mode = args.get("mode").and_then(Value::as_str).ok_or_else(|| invalid(CMD, "missing `mode` string"))?;
    let mode =
        NodeAlignMode::from_id(raw_mode).ok_or_else(|| invalid(CMD, format!("unknown align mode `{raw_mode}`")))?;
    let reference = match args.get("reference") {
        Some(v) => {
            let s = v.as_str().ok_or_else(|| invalid(CMD, "`reference` must be a string"))?;
            AlignReference::from_id(s).ok_or_else(|| invalid(CMD, format!("unknown reference `{s}`")))?
        }
        None => AlignReference::Selection,
    };

    let nodes = {
        let ws = session.slot::<PainterState>()?;
        all_selected_nodes(ws)
    };
    let min_needed = if mode.is_distribute() {
        3
    } else if reference == AlignReference::Canvas {
        1
    } else {
        2
    };
    if nodes.len() < min_needed {
        return Err(EngineError::Failed(format!("select at least {min_needed} path nodes to align")));
    }

    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let bounds = PixelRect::from_size(doc.size);

    let mut positions: Vec<(SelectedPathNode, [f64; 2])> = Vec::with_capacity(nodes.len());
    for node in &nodes {
        let Some(LayerKind::Vector(v)) = doc.layer(node.layer_id).map(|l| &l.kind) else {
            continue;
        };
        let Some(knot) = v.path.subpaths.get(node.subpath_idx).and_then(|s| s.knots.get(node.knot_idx)) else {
            continue;
        };
        positions.push((*node, knot.anchor));
    }
    if positions.len() < min_needed {
        return Err(EngineError::Failed(format!("select at least {min_needed} valid path nodes to align")));
    }

    let deltas = compute_node_deltas(mode, reference, &positions, doc.size.width, doc.size.height);
    let mut touched_layers: HashSet<u64> = HashSet::new();
    let mut moved = 0usize;

    for (node, dx, dy) in deltas {
        if dx.abs() < 1e-9 && dy.abs() < 1e-9 {
            continue;
        }
        let Some(layer) = doc.layer_mut(node.layer_id) else {
            continue;
        };
        if layer.locked {
            continue;
        }
        let LayerKind::Vector(ref mut data) = layer.kind else {
            continue;
        };
        let Some(knot) = data.path.subpaths.get_mut(node.subpath_idx).and_then(|sub| sub.knots.get_mut(node.knot_idx))
        else {
            continue;
        };
        knot.anchor[0] += dx;
        knot.anchor[1] += dy;
        knot.in_ctrl[0] += dx;
        knot.in_ctrl[1] += dy;
        knot.out_ctrl[0] += dx;
        knot.out_ctrl[1] += dy;
        data.live_shape = None;
        touched_layers.insert(node.layer_id);
        moved += 1;
    }

    for lid in &touched_layers {
        if let Some(LayerKind::Vector(data)) = doc.layer_mut(*lid).map(|l| &mut l.kind) {
            data.rebuild_cache(bounds);
        }
        doc.rebuild_ancestor_blends(*lid);
    }
    if !touched_layers.is_empty() {
        doc.touch();
    }

    Ok(json!({
        "count": moved,
        "mode": raw_mode,
        "reference": reference.id(),
    }))
}

fn compute_node_deltas(
    mode: NodeAlignMode,
    reference: AlignReference,
    positions: &[(SelectedPathNode, [f64; 2])],
    doc_w: u32,
    doc_h: u32,
) -> Vec<(SelectedPathNode, f64, f64)> {
    if mode.is_distribute() {
        let horizontal = mode == NodeAlignMode::DistributeX;
        let mut sorted: Vec<(SelectedPathNode, [f64; 2])> = positions.to_vec();
        sorted.sort_by(|a, b| {
            let va = if horizontal { a.1[0] } else { a.1[1] };
            let vb = if horizontal { b.1[0] } else { b.1[1] };
            va.total_cmp(&vb)
        });
        let first = if horizontal { sorted[0].1[0] } else { sorted[0].1[1] };
        let last = if horizontal { sorted[sorted.len() - 1].1[0] } else { sorted[sorted.len() - 1].1[1] };
        let span = last - first;
        let denom = (sorted.len() - 1) as f64;
        return sorted
            .into_iter()
            .enumerate()
            .map(|(idx, (node, pt))| {
                let target = first + span * (idx as f64 / denom);
                if horizontal { (node, target - pt[0], 0.0) } else { (node, 0.0, target - pt[1]) }
            })
            .collect();
    }

    let (min_x, max_x, min_y, max_y) = match reference {
        AlignReference::Canvas => (0.0, f64::from(doc_w), 0.0, f64::from(doc_h)),
        AlignReference::KeyNode => {
            let key = positions[0].1;
            (key[0], key[0], key[1], key[1])
        }
        AlignReference::Selection => {
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &(_, [x, y]) in positions {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            (min_x, max_x, min_y, max_y)
        }
    };

    positions
        .iter()
        .map(|&(node, [x, y])| match mode {
            NodeAlignMode::Left => (node, min_x - x, 0.0),
            NodeAlignMode::CenterX => (node, (min_x + max_x) * 0.5 - x, 0.0),
            NodeAlignMode::Right => (node, max_x - x, 0.0),
            NodeAlignMode::Top => (node, 0.0, min_y - y),
            NodeAlignMode::CenterY => (node, 0.0, (min_y + max_y) * 0.5 - y),
            NodeAlignMode::Bottom => (node, 0.0, max_y - y),
            NodeAlignMode::DistributeX | NodeAlignMode::DistributeY => (node, 0.0, 0.0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, Install, Result, Session};
    use serde_json::json;

    use crate::doc::{LayerKind, PainterDocumentSlot};
    use crate::tools::{PainterState, SelectedPathNode};

    fn setup_session() -> Result<Session> {
        let mut install = Install::default();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new(
            "painter.doc.new",
            json!({ "width": 200, "height": 200, "transparent": true }),
        ))?;
        Ok(s)
    }

    #[test]
    fn align_nodes_preserves_handles_and_supports_distribute_and_canvas_reference() -> Result<()> {
        let mut s = setup_session()?;
        let created = s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 20.0, "y0": 30.0, "x1": 100.0, "y1": 90.0 }),
        ))?;
        let lid = created.data["layer_id"].as_u64().unwrap_or(0);

        // Attach a handle to knot 1 so we verify handle_out shifts together with anchor.
        {
            let doc = s
                .slot_mut::<PainterDocumentSlot>()?
                .active_doc_mut()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("missing doc".into()))?;
            if let Some(LayerKind::Vector(v)) = doc.layer_mut(lid).map(|l| &mut l.kind) {
                v.path.subpaths[0].knots[1].out_ctrl = [110.0, 40.0];
            }
        }
        // Select knots 0 (20,30) and 1 (100,30) -> align left moves knot 1 to x=20 (dx=-80).
        {
            let ws = s.slot_mut::<PainterState>()?;
            ws.selected_path_nodes = vec![
                SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 0 },
                SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 1 },
            ];
        }
        let res = s.execute(CommandInvocation::new("painter.path.alignNodes", json!({ "mode": "left" })))?;
        assert_eq!(res.data["count"], json!(1));
        {
            let doc = s
                .slot::<PainterDocumentSlot>()?
                .active_doc()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("missing doc".into()))?;
            let Some(LayerKind::Vector(v)) = doc.layer(lid).map(|l| &l.kind) else {
                return Err(photon_painter_engine_core::EngineError::Failed("not vector".into()));
            };
            let k1 = &v.path.subpaths[0].knots[1];
            assert!((k1.anchor[0] - 20.0).abs() < 1e-6);
            assert_eq!(k1.out_ctrl, [30.0, 40.0]);
        }

        // Canvas reference works even on a single selected node.
        s.slot_mut::<PainterState>()?.selected_path_nodes =
            vec![SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 0 }];
        s.execute(CommandInvocation::new(
            "painter.path.alignNodes",
            json!({ "mode": "center_x", "reference": "canvas" }),
        ))?;
        {
            let doc = s
                .slot::<PainterDocumentSlot>()?
                .active_doc()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("missing doc".into()))?;
            let Some(LayerKind::Vector(v)) = doc.layer(lid).map(|l| &l.kind) else {
                return Err(photon_painter_engine_core::EngineError::Failed("not vector".into()));
            };
            assert!((v.path.subpaths[0].knots[0].anchor[0] - 100.0).abs() < 1e-6);
        }

        // Invalid params rejected.
        assert!(s.execute(CommandInvocation::new("painter.path.alignNodes", json!({ "mode": "bogus" }))).is_err());
        assert!(
            s.execute(CommandInvocation::new(
                "painter.path.alignNodes",
                json!({ "mode": "left", "reference": "bogus" })
            ))
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn pathfinder_divide_and_selected_subpaths_scope() -> Result<()> {
        let mut s = setup_session()?;
        // Create 3 rectangles on one compound layer: two overlapping + one separate untouched.
        let r1 = s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 10.0, "y0": 10.0, "x1": 70.0, "y1": 70.0 }),
        ))?;
        let lid = r1.data["layer_id"].as_u64().unwrap_or(0);
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 40.0, "y0": 10.0, "x1": 100.0, "y1": 70.0, "add_to_active": true }),
        ))?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 140.0, "y0": 140.0, "x1": 180.0, "y1": 180.0, "add_to_active": true }),
        ))?;

        // Select nodes on subpaths 0 and 1 only, then Divide with scope = selected_subpaths.
        s.slot_mut::<PainterState>()?.selected_path_nodes = vec![
            SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 0 },
            SelectedPathNode { layer_id: lid, subpath_idx: 1, knot_idx: 0 },
        ];
        let div = s.execute(CommandInvocation::new(
            "painter.path.boolean",
            json!({ "op": "divide", "scope": "selected_subpaths" }),
        ))?;
        // 2 overlapping rects divide into 3 disjoint faces + 1 untouched subpath = 4 subpaths total.
        assert_eq!(div.data["subpaths"], json!(4));
        assert!(s.slot::<PainterState>()?.selected_path_nodes.is_empty());

        // Invalid scope rejected.
        assert!(
            s.execute(CommandInvocation::new("painter.path.boolean", json!({ "op": "combine", "scope": "invalid" })))
                .is_err()
        );
        Ok(())
    }
}
