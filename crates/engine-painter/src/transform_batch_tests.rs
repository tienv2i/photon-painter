//! Headless unit tests for Phase 1–4: [`TransformOperation`] history, multi-layer affine
//! application, `Repeat Last Transform`, `Transform Each`, and `Step and Repeat`.

use photon_painter_engine_core::registry::Install;
use photon_painter_engine_core::{CommandInvocation, Session};
use photon_painter_engine_ui::Rgba8;
use serde_json::json;

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::geom::{PixelRect, PixelSize};
use crate::mask::LayerMask;
use crate::surface::TiledSurface;
use crate::tools::PainterState;
use crate::transform::{
    TransformAnchor, TransformOperation, apply_affine_to_layer_node, collect_top_selected_layer_ids,
    compute_layer_bounds,
};

fn test_session() -> Result<Session, Box<dyn std::error::Error>> {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    let mut s = Session::from_install(install);
    s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })))?;
    Ok(s)
}

#[test]
fn transform_history_records_commit_and_move_and_survives_selection_change() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "A" })))?;
    let id_a = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("no layer A")?;
    s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "B" })))?;
    let id_b = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("no layer B")?;

    // Paint a solid box on A and commit a transform.
    s.execute(CommandInvocation::new("painter.layer.select", json!({ "id": id_a })))?;
    {
        let slot = s.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or("no doc")?;
        if let Some(layer) = doc.layer_mut(id_a) {
            layer.kind =
                LayerKind::Raster(TiledSurface::solid_rect(PixelRect::new(20, 20, 60, 60), Rgba8::rgb(220, 40, 40)));
        }
    }
    s.execute(CommandInvocation::new("painter.transform.begin", json!({})))?;
    s.execute(CommandInvocation::new(
        "painter.transform.update",
        json!({ "tx": 15.0, "ty": -10.0, "rotation_deg": 30.0, "scale_x": 1.25, "scale_y": 1.25 }),
    ))?;
    s.execute(CommandInvocation::new("painter.transform.commit", json!({})))?;

    let op = s.slot::<PainterState>()?.last_transform_op.ok_or("history not recorded")?;
    assert!((op.tx - 15.0).abs() < 1e-6);
    assert!((op.ty + 10.0).abs() < 1e-6);
    assert!((op.rotation_deg - 30.0).abs() < 1e-6);
    assert!(!op.with_copy);

    // Switching active layer must NOT wipe transform history.
    s.execute(CommandInvocation::new("painter.layer.select", json!({ "id": id_b })))?;
    assert_eq!(s.slot::<PainterState>()?.last_transform_op, Some(op));

    // Duplicate-move records translation with `with_copy == true`.
    s.execute(CommandInvocation::new("painter.layer.select", json!({ "id": id_a })))?;
    s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({ "duplicate": true })))?;
    s.execute(CommandInvocation::new("painter.layer.moveStep", json!({ "dx": 25.0, "dy": 5.0, "absolute": true })))?;
    s.execute(CommandInvocation::new("painter.layer.moveEnd", json!({})))?;
    let mv_op = s.slot::<PainterState>()?.last_transform_op.ok_or("move history missing")?;
    assert!((mv_op.tx - 25.0).abs() < 1e-6);
    assert!((mv_op.ty - 5.0).abs() < 1e-6);
    assert!(mv_op.with_copy);
    Ok(())
}

#[test]
fn apply_affine_handles_vector_live_shape_mask_and_group() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 20.0, "y0": 20.0, "x1": 60.0, "y1": 60.0 }),
    ))?;
    let vec_id = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("no shape")?;

    // Attach a linked mask with a white box matching the shape.
    {
        let slot = s.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or("no doc")?;
        let mut mask = LayerMask::hide_all();
        for y in 20..60 {
            for x in 20..60 {
                mask.write_raw_byte(x, y, 255);
            }
        }
        if let Some(layer) = doc.layer_mut(vec_id) {
            layer.mask = Some(mask);
        }
    }

    // Group the vector layer and test recursive affine + top-selection deduplication.
    s.execute(CommandInvocation::new("painter.layer.group", json!({ "ids": [vec_id], "name": "Grp" })))?;
    let doc_size = PixelSize::new(200, 200);
    {
        let slot = s.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or("no doc")?;
        let grp_id = doc.active_layer_id.ok_or("no group")?;
        doc.move_layer_selection = vec![grp_id, vec_id];
        assert_eq!(collect_top_selected_layer_ids(doc), vec![grp_id]);

        // Axis-aligned translation keeps live_shape intact and moves linked mask.
        let grp_bounds = doc.layer(grp_id).and_then(compute_layer_bounds).ok_or("no grp bounds")?;
        let pivot = TransformAnchor::Center.point_in_bounds(grp_bounds);
        let translate_op = TransformOperation::from_translation(30.0, 10.0, false);
        let params = translate_op.to_params(pivot);
        if let Some(grp) = doc.layer_mut(grp_id) {
            apply_affine_to_layer_node(grp, &params, grp_bounds, doc_size, 72, false);
        }
        let vlayer = doc.layer(vec_id).ok_or("vec missing")?;
        let LayerKind::Vector(ref vd) = vlayer.kind else {
            return Err("expected vector layer".into());
        };
        assert!(vd.live_shape.is_some(), "axis-aligned translate should preserve live_shape");
        let nb = compute_layer_bounds(vlayer).ok_or("no new bounds")?;
        assert!((nb[0] - 50.0).abs() < 1.0 && (nb[1] - 30.0).abs() < 1.0);
        let m = vlayer.mask.as_ref().ok_or("mask missing")?;
        assert_eq!(m.raw_byte_at(70, 50), 255);

        // Rotation preserves VectorPath but clears live_shape.
        let rot_op = TransformOperation { rotation_deg: 45.0, ..TransformOperation::identity() };
        let grp_bounds2 = doc.layer(grp_id).and_then(compute_layer_bounds).ok_or("no grp bounds 2")?;
        let rot_params = rot_op.to_params(TransformAnchor::Center.point_in_bounds(grp_bounds2));
        if let Some(grp) = doc.layer_mut(grp_id) {
            apply_affine_to_layer_node(grp, &rot_params, grp_bounds2, doc_size, 72, false);
        }
        let vlayer2 = doc.layer(vec_id).ok_or("vec missing 2")?;
        let LayerKind::Vector(ref vd2) = vlayer2.kind else {
            return Err("expected vector layer 2".into());
        };
        assert!(vd2.live_shape.is_none(), "rotation must clear axis-aligned live_shape");
        assert!(!vd2.path.subpaths.is_empty());
    }
    Ok(())
}

#[test]
fn transform_operation_step_n_validates_and_scales_progressively() -> Result<(), Box<dyn std::error::Error>> {
    let op = TransformOperation {
        tx: 10.0,
        ty: -5.0,
        scale_x: 0.9,
        scale_y: 0.9,
        rotation_deg: 15.0,
        ..TransformOperation::identity()
    };
    let s3 = op.step_n(3)?;
    assert!((s3.tx - 30.0).abs() < 1e-6);
    assert!((s3.ty + 15.0).abs() < 1e-6);
    assert!((s3.rotation_deg - 45.0).abs() < 1e-6);
    assert!((s3.scale_x - 0.729).abs() < 1e-6);

    let bad = TransformOperation { tx: f64::NAN, ..TransformOperation::identity() };
    assert!(bad.validate().is_err());
    Ok(())
}
