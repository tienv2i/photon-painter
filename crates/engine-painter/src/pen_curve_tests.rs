//! Headless `Session` tests for Wave 1 of the Pen / Curve / Shape studio plan.

use photon_painter_engine_core::registry::Install;
use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use serde_json::json;

use crate::doc::PainterDocumentSlot;
use crate::tools::PainterState;

fn failed(msg: &str) -> EngineError {
    EngineError::Failed(msg.to_string())
}

fn session() -> Session {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    Session::from_install(install)
}

fn new_doc(s: &mut Session) -> Result<()> {
    s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })))?;
    s.execute(CommandInvocation::new(
        "painter.shape.set",
        json!({ "fill_enabled": true, "stroke_enabled": true, "add_to_active": false }),
    ))?;
    Ok(())
}

fn vector_subpath(s: &Session, layer_id: u64) -> Result<(bool, usize, Vec<crate::shapes::VectorKnot>)> {
    let docs = s.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| failed("missing document"))?;
    let layer = doc.layer(layer_id).ok_or_else(|| failed("missing layer"))?;
    let crate::LayerKind::Vector(data) = &layer.kind else {
        return Err(failed("not a vector layer"));
    };
    let sub = data.path.subpaths.first().ok_or_else(|| failed("no subpath"))?;
    Ok((sub.closed, sub.knots.len(), sub.knots.clone()))
}

#[test]
fn finish_open_path_defaults_to_open_and_keeps_stroke() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.pen.begin", json!({ "x": 20.0, "y": 20.0 })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 100.0, "y": 30.0 })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 140.0, "y": 90.0 })))?;
    let out = s.execute(CommandInvocation::new("painter.pen.finishOpen", json!({})))?;
    let layer_id = out.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    let (closed, count, _) = vector_subpath(&s, layer_id)?;
    assert!(!closed, "Enter/Finish Open Path must commit an open subpath");
    assert_eq!(count, 3);
    let docs = s.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| failed("missing document"))?;
    let layer = doc.layer(layer_id).ok_or_else(|| failed("missing layer"))?;
    let crate::LayerKind::Vector(data) = &layer.kind else {
        return Err(failed("not vector"));
    };
    assert!(data.stroke.is_some_and(|st| st.enabled), "open path needs a visible stroke");
    assert!(data.fill_color.is_none(), "open paths must not be filled");
    Ok(())
}

#[test]
fn shift_enter_closes_path_and_fills_it() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.pen.begin", json!({ "x": 20.0, "y": 20.0 })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 100.0, "y": 30.0 })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 140.0, "y": 90.0 })))?;
    let out = s.execute(CommandInvocation::new("painter.pen.close", json!({ "closed": true })))?;
    let layer_id = out.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    let (closed, _, _) = vector_subpath(&s, layer_id)?;
    assert!(closed);
    let docs = s.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| failed("missing document"))?;
    let layer = doc.layer(layer_id).ok_or_else(|| failed("missing layer"))?;
    let crate::LayerKind::Vector(data) = &layer.kind else {
        return Err(failed("not vector"));
    };
    assert!(data.fill_color.is_some(), "closed path should fill");
    Ok(())
}

#[test]
fn resume_open_path_endpoint_continues_in_place() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.pen.begin", json!({ "x": 20.0, "y": 20.0 })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 100.0, "y": 30.0 })))?;
    let first = s.execute(CommandInvocation::new("painter.pen.finishOpen", json!({})))?;
    let layer_id = first.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    let resumed = s.execute(CommandInvocation::new(
        "painter.pen.resumeEndpoint",
        json!({ "x": 100.0, "y": 30.0, "tolerance": 8.0 }),
    ))?;
    assert_eq!(resumed.data["resumed"], json!(true));
    assert_eq!(resumed.data["layer_id"], json!(layer_id));
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 160.0, "y": 70.0 })))?;
    let out = s.execute(CommandInvocation::new("painter.pen.finishOpen", json!({})))?;
    assert_eq!(out.data["layer_id"], json!(layer_id));
    assert_eq!(out.data["resumed"], json!(true));
    let (closed, count, knots) = vector_subpath(&s, layer_id)?;
    assert!(!closed);
    assert_eq!(count, 3, "resumed path should replace its subpath instead of adding another");
    assert_eq!(knots.last().map(|k| k.anchor), Some([160.0, 70.0]));
    let docs = s.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| failed("missing document"))?;
    let crate::LayerKind::Vector(data) = &doc.layer(layer_id).ok_or_else(|| failed("missing layer"))?.kind else {
        return Err(failed("not vector"));
    };
    assert_eq!(data.path.subpaths.len(), 1);
    Ok(())
}

#[test]
fn alt_handle_break_and_shift_angle_snap_work_headlessly() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.pen.begin", json!({ "x": 20.0, "y": 20.0 })))?;
    let snapped =
        s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 100.0, "y": 22.0, "snap_deg": 45.0 })))?;
    assert_eq!(snapped.data["points"], json!(2));
    let smooth = s.execute(CommandInvocation::new(
        "painter.pen.dragHandle",
        json!({ "x": 100.0, "y": 80.0, "snap_deg": 45.0 }),
    ))?;
    assert_eq!(smooth.data["smooth"], json!(true));
    let snapped = smooth.data["out_ctrl"].as_array().ok_or_else(|| failed("missing out_ctrl"))?;
    assert!((snapped[0].as_f64().unwrap_or(0.0) - 100.025).abs() < 0.01, "x should snap to 90 degrees");
    assert!((snapped[1].as_f64().unwrap_or(0.0) - 80.0).abs() < 0.01, "y should snap to 90 degrees");
    let corner = s.execute(CommandInvocation::new(
        "painter.pen.dragHandle",
        json!({ "x": 120.0, "y": 85.0, "break_smooth": true }),
    ))?;
    assert_eq!(corner.data["smooth"], json!(false));
    assert!((corner.data["in_ctrl"].as_array().and_then(|a| a[1].as_f64()).unwrap_or(0.0) - -40.0).abs() < 0.01);
    let collapsed =
        s.execute(CommandInvocation::new("painter.pen.dragHandle", json!({ "x": 0.0, "y": 0.0, "collapse": true })))?;
    let collapsed_out = collapsed.data["out_ctrl"].as_array().ok_or_else(|| failed("missing out_ctrl"))?;
    assert!((collapsed_out[0].as_f64().unwrap_or(0.0) - 100.025).abs() < 0.01);
    assert!((collapsed_out[1].as_f64().unwrap_or(0.0) - 20.0).abs() < 0.01);
    let knot = s.slot::<PainterState>()?.active_pen.as_ref().and_then(|p| p.knots.last()).cloned();
    let knot = knot.ok_or_else(|| failed("missing live knot"))?;
    assert_eq!(knot.in_ctrl, knot.anchor);
    Ok(())
}

#[test]
fn curvature_pen_commits_smooth_spline_open_and_closed() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "curvature_pen" })))?;
    assert_eq!(s.slot::<PainterState>()?.active_tool, crate::PainterTool::CurvaturePen);
    s.execute(CommandInvocation::new("painter.pen.begin", json!({ "x": 20.0, "y": 100.0, "smooth": true })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 70.0, "y": 30.0, "smooth": true })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 120.0, "y": 100.0, "smooth": true })))?;
    let out = s.execute(CommandInvocation::new("painter.pen.finishOpen", json!({ "curve": true })))?;
    let layer_id = out.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    let (closed, count, knots) = vector_subpath(&s, layer_id)?;
    assert!(!closed);
    assert_eq!(count, 3);
    assert!(knots.iter().all(|k| k.smooth), "curvature spline anchors must be smooth");
    assert!(knots[0].out_ctrl[1] < 100.0, "first tangent should bend toward the next anchor");

    s.execute(CommandInvocation::new("painter.pen.begin", json!({ "x": 20.0, "y": 20.0, "smooth": true })))?;
    s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 80.0, "y": 60.0, "smooth": true })))?;
    let toggle = s.execute(CommandInvocation::new("painter.pen.toggleSmooth", json!({ "knot_idx": 0 })))?;
    assert_eq!(toggle.data["smooth"], json!(false));
    let closed_out =
        s.execute(CommandInvocation::new("painter.pen.close", json!({ "closed": true, "curve": true })))?;
    let layer_id2 = closed_out.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    let (closed2, _, knots2) = vector_subpath(&s, layer_id2)?;
    assert!(closed2);
    assert!(!knots2[0].smooth, "double-clicked corner must stay sharp after curvature commit");
    assert_eq!(knots2[0].in_ctrl, knots2[0].anchor);
    assert!(knots2[1].smooth, "untouched curvature anchor stays smooth");
    Ok(())
}

#[test]
fn de_casteljau_insert_anchor_preserves_shape_headlessly() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.pen.begin", json!({ "x": 0.0, "y": 0.0 })))?;
    s.execute(CommandInvocation::new(
        "painter.pen.addPoint",
        json!({ "x": 100.0, "y": 0.0, "in_ctrl": [70.0, 60.0] }),
    ))?;
    let out = s.execute(CommandInvocation::new("painter.pen.finishOpen", json!({})))?;
    let layer_id = out.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    let (_, before, old_knots) = vector_subpath(&s, layer_id)?;
    let inserted = s.execute(CommandInvocation::new(
        "painter.path.insertAnchorOnSegment",
        json!({ "subpath_idx": 0, "segment_idx": 0, "t": 0.5 }),
    ))?;
    assert_eq!(inserted.data["knot_idx"], json!(1));
    let (_, after, knots) = vector_subpath(&s, layer_id)?;
    assert_eq!(after, before + 1);
    let midpoint = crate::curve_math::cubic_point(
        old_knots[0].anchor,
        old_knots[0].out_ctrl,
        old_knots[1].in_ctrl,
        old_knots[1].anchor,
        0.5,
    );
    assert_eq!(knots[1].anchor, midpoint);
    assert_eq!(knots[0].out_ctrl, old_knots[0].anchor);
    Ok(())
}

#[test]
fn wave3_live_shape_regeneration_convert_to_path_and_undo_redo() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    let created = s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "polygon", "x0": 20.0, "y0": 20.0, "x1": 100.0, "y1": 100.0, "sides": 5 }),
    ))?;
    assert_eq!(created.data["live_shape"], json!(true));
    let layer_id = created.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    assert_eq!(vector_subpath(&s, layer_id)?.1, 5);

    s.execute(CommandInvocation::new("painter.shape.updateLive", json!({ "sides": 8 })))?;
    assert_eq!(vector_subpath(&s, layer_id)?.1, 8);

    s.undo()?;
    assert_eq!(vector_subpath(&s, layer_id)?.1, 5);
    s.redo()?;
    assert_eq!(vector_subpath(&s, layer_id)?.1, 8);

    let conv = s.execute(CommandInvocation::new("painter.shape.convertToPath", json!({})))?;
    assert_eq!(conv.data["converted"], json!(true));
    // Updating live params after convertToPath no longer regenerates the polygon knot count.
    s.execute(CommandInvocation::new("painter.shape.updateLive", json!({ "sides": 3 })))?;
    assert_eq!(vector_subpath(&s, layer_id)?.1, 8);
    Ok(())
}

#[test]
fn wave3_stroke_styles_alignment_dash_arrowhead_and_swap_fill_stroke() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    let rect_inside = s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({
            "kind": "rectangle",
            "x0": 20.0,
            "y0": 20.0,
            "x1": 80.0,
            "y1": 80.0,
            "fill_enabled": false,
            "stroke_enabled": true,
            "stroke_width": 8.0,
            "stroke_align": "inside",
            "stroke_join": "miter",
            "stroke_dash": "solid",
        }),
    ))?;
    let inside_id = rect_inside.data["layer_id"].as_u64().ok_or_else(|| failed("missing id"))?;
    let (inside_px, outside_px) = {
        let docs = s.slot::<PainterDocumentSlot>()?;
        let doc = docs.active_doc().ok_or_else(|| failed("no doc"))?;
        let crate::LayerKind::Vector(ref data) = doc.layer(inside_id).ok_or_else(|| failed("no layer"))?.kind else {
            return Err(failed("not vector"));
        };
        (data.cache.read_pixel(24, 50)[3], data.cache.read_pixel(16, 50)[3])
    };
    assert!(inside_px > 200, "inside-aligned stroke must cover interior border pixels");
    assert_eq!(outside_px, 0, "inside-aligned stroke must not bleed outside rectangle");

    // Dashed line with Both arrowheads produces non-empty stroke pixels including arrow tips.
    let line_out = s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({
            "kind": "line",
            "x0": 20.0,
            "y0": 100.0,
            "x1": 120.0,
            "y1": 100.0,
            "stroke_enabled": true,
            "stroke_width": 4.0,
            "stroke_cap": "square",
            "stroke_dash": "dashed",
            "arrowhead": "both",
        }),
    ))?;
    let line_id = line_out.data["layer_id"].as_u64().ok_or_else(|| failed("missing id"))?;
    let has_arrow_wing = {
        let docs = s.slot::<PainterDocumentSlot>()?;
        let doc = docs.active_doc().ok_or_else(|| failed("no doc"))?;
        let crate::LayerKind::Vector(ref data) = doc.layer(line_id).ok_or_else(|| failed("no layer"))?.kind else {
            return Err(failed("not vector"));
        };
        data.cache.read_pixel(112, 96)[3] > 0 && data.cache.read_pixel(28, 96)[3] > 0
    };
    assert!(has_arrow_wing, "both arrowheads must rasterize wings near both line endpoints");

    // Swap fill & stroke toggles enabled state and updates active vector layer.
    let swap = s.execute(CommandInvocation::new("painter.shape.swapFillStroke", json!({})))?;
    assert_eq!(swap.data["updated_layer"], json!(true));
    Ok(())
}

#[test]
fn shape_and_pen_auto_mode_float_on_raster_and_create_vector_on_vector_layer() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    let raster_id = {
        let docs = s.slot::<PainterDocumentSlot>()?;
        docs.active_doc().and_then(|d| d.active_layer_id).ok_or_else(|| failed("no active layer"))?
    };

    // 1. Shape on Raster layer creates 1 Vector Layer (never auto-floats).
    let shape_res = s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({
            "kind": "rectangle",
            "x0": 10.0,
            "y0": 10.0,
            "x1": 40.0,
            "y1": 40.0,
            "fill_enabled": true,
            "fill_color": [255, 0, 0, 255],
            "stroke_enabled": false,
        }),
    ))?;
    assert_eq!(shape_res.data["floated"], json!(false));
    assert_ne!(shape_res.data["layer_id"], json!(raster_id));
    assert!(s.slot::<crate::tools::PainterState>()?.active_float.is_none());

    // 2. Subsequent Grid, Pen, and VectorBrush all reuse the active Vector Layer without spawning extra top-level layers.
    let top_after_shape = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len());
    assert_eq!(top_after_shape, 2);

    let grid_res = s.execute(CommandInvocation::new(
        "painter.shape.createGrid",
        json!({ "x0": 50.0, "y0": 10.0, "x1": 90.0, "y1": 50.0, "cols": 2, "rows": 2 }),
    ))?;
    assert_eq!(grid_res.data["floated"], json!(false));

    let pen_res = s.execute(CommandInvocation::new(
        "painter.pen.close",
        json!({ "points": [[60.0, 60.0], [90.0, 60.0], [90.0, 90.0]], "closed": true }),
    ))?;
    assert_eq!(pen_res.data["floated"], json!(false));

    s.execute(CommandInvocation::new(
        "painter.vectorBrush.commit",
        json!({ "points": [[10.0, 80.0], [30.0, 85.0], [50.0, 80.0]] }),
    ))?;

    let docs = s.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| failed("no doc"))?;
    assert_eq!(doc.layers.len(), 2, "Shape + Grid + Pen + VectorBrush must reuse 1 Vector Layer");
    let crate::LayerKind::Group { children, vector_layer: true, .. } = &doc.layers[1].kind else {
        return Err(failed("expected top-level Vector Layer container"));
    };
    assert_eq!(children.len(), 4, "all 4 vector objects must live inside the same Vector Layer");
    Ok(())
}

#[test]
fn standalone_vector_layer_upgrades_in_place_without_extra_top_level_layer() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    // Insert a standalone top-level LayerKind::Vector (like an imported SVG leaf) and select it.
    let standalone_id = {
        let slot = s.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| failed("no doc"))?;
        let id = doc.alloc_layer_id();
        let bounds = crate::geom::PixelRect::from_size(doc.size);
        let sub = crate::shapes::build_shape_subpath(crate::shapes::ShapeBuildSpec {
            kind: crate::shapes::ShapeKind::Rectangle,
            x0: 10.0,
            y0: 10.0,
            x1: 30.0,
            y1: 30.0,
            corner_radius: 0.0,
            corner_radii: None,
            vertex_radii: None,
            sides: 5,
            star_ratio: 0.5,
            op: crate::vector::PathOp::Combine,
        });
        let path = crate::shapes::VectorPath {
            subpaths: vec![sub],
            fill_rule: crate::vector::FillRule::NonZero,
            inverted: false,
        };
        let data = crate::shapes::VectorLayerData::new(
            path,
            Some(photon_painter_engine_ui::Rgba8::rgb(255, 0, 0)),
            None,
            bounds,
        );
        doc.layers.push(crate::doc::LayerNode::new(id, "Standalone Vector", crate::LayerKind::Vector(data)));
        doc.active_layer_id = Some(id);
        id
    };

    // Creating a new shape while standalone Vector is active upgrades it in-place into 1 Vector Layer container.
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "ellipse", "x0": 40.0, "y0": 40.0, "x1": 80.0, "y1": 80.0, "fill_color": [0, 255, 0, 255] }),
    ))?;

    let docs = s.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| failed("no doc"))?;
    assert_eq!(doc.layers.len(), 2, "must not add an extra top-level Vector Layer");
    let crate::LayerKind::Group { children, vector_layer: true, .. } = &doc.layers[1].kind else {
        return Err(failed("standalone vector layer must upgrade in place to Vector Layer container"));
    };
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].id, standalone_id);
    Ok(())
}

#[test]
fn curvature_pen_curve_mode_command_and_bspline_commit_work() -> Result<()> {
    let mut s = session();
    new_doc(&mut s)?;
    assert_eq!(s.slot::<PainterState>()?.curvature_mode, crate::curve_math::CurveMode::Centripetal);

    let set = s.execute(CommandInvocation::new("painter.pen.setCurveMode", json!({ "mode": "b_spline" })))?;
    assert_eq!(set.data["mode"], json!("b_spline"));
    assert_eq!(s.slot::<PainterState>()?.curvature_mode, crate::curve_math::CurveMode::BSpline);

    assert!(s.execute(CommandInvocation::new("painter.pen.setCurveMode", json!({ "mode": "unknown" }))).is_err());

    let out = s.execute(CommandInvocation::new(
        "painter.pen.close",
        json!({
            "points": [[0.0, 0.0], [30.0, 80.0], [70.0, 80.0], [100.0, 0.0], [130.0, 60.0]],
            "closed": false,
            "curve": true,
        }),
    ))?;
    let layer_id = out.data["layer_id"].as_u64().ok_or_else(|| failed("missing layer id"))?;
    let (closed, count, knots) = vector_subpath(&s, layer_id)?;
    assert!(!closed);
    // 5 B-spline control points => 2 cubic spans => 3 Bézier knots with clamped endpoints.
    assert_eq!(count, 3);
    assert_eq!(knots[0].anchor, [0.0, 0.0]);
    assert_eq!(knots[2].anchor, [130.0, 60.0]);
    Ok(())
}
