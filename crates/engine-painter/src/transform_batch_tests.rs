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

fn count_all_layers(nodes: &[crate::doc::LayerNode]) -> usize {
    nodes
        .iter()
        .map(|n| {
            1 + match &n.kind {
                LayerKind::Group { children, .. } => count_all_layers(children),
                _ => 0,
            }
        })
        .sum()
}

#[test]
fn repeat_transform_in_place_and_duplicate_undo_and_locked_guard() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 10.0, "y0": 10.0, "x1": 30.0, "y1": 30.0 }),
    ))?;
    let base_id = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("no shape")?;

    // Move by (20, 0) -> records history.
    s.execute(CommandInvocation::new("painter.layer.move", json!({ "dx": 20.0, "dy": 0.0 })))?;
    let b1 = s
        .slot::<PainterDocumentSlot>()?
        .active_doc()
        .and_then(|d| compute_layer_bounds(d.layer(base_id)?))
        .ok_or("b1")?;
    assert!((b1[0] - 30.0).abs() < 1.0);

    // Repeat in-place (duplicate: false) -> moves to x=50 without adding a layer.
    let count_before = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers));
    s.execute(CommandInvocation::new("painter.transform.repeat", json!({ "duplicate": false })))?;
    let count_after_inplace = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers));
    assert_eq!(count_before, count_after_inplace);
    let b2 = s
        .slot::<PainterDocumentSlot>()?
        .active_doc()
        .and_then(|d| compute_layer_bounds(d.layer(base_id)?))
        .ok_or("b2")?;
    assert!((b2[0] - 50.0).abs() < 1.0);

    // Duplicate & Repeat (duplicate: true) -> creates a new layer at x=70, selects it, and 1 Undo removes it.
    let out = s.execute(CommandInvocation::new("painter.transform.repeat", json!({ "duplicate": true })))?;
    assert_eq!(out.data["duplicate"], json!(true));
    let count_after_dup = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers));
    assert_eq!(count_after_dup, count_before + 1);
    let dup_id = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("no dup")?;
    assert_ne!(dup_id, base_id);
    let b3 = s
        .slot::<PainterDocumentSlot>()?
        .active_doc()
        .and_then(|d| compute_layer_bounds(d.layer(dup_id)?))
        .ok_or("b3")?;
    assert!((b3[0] - 70.0).abs() < 1.0);

    // Undo removes the duplicate cleanly in 1 step.
    s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)), count_before);

    // Locked layer guard: must fail and leave zero partial duplicates.
    s.execute(CommandInvocation::new("painter.layer.toggleLock", json!({ "id": base_id, "locked": true })))?;
    assert!(s.execute(CommandInvocation::new("painter.transform.repeat", json!({ "duplicate": true }))).is_err());
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)), count_before);
    Ok(())
}

#[test]
fn transform_each_uses_individual_pivots_dialog_and_single_undo() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 10.0, "y0": 20.0, "x1": 50.0, "y1": 40.0 }),
    ))?;
    let id1 = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("id1")?;
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 120.0, "y0": 100.0, "x1": 180.0, "y1": 120.0 }),
    ))?;
    let id2 = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("id2")?;

    {
        let doc = s.slot_mut::<PainterDocumentSlot>()?.active_doc_mut().ok_or("doc")?;
        doc.active_layer_id = Some(id1);
        doc.move_layer_selection = vec![id1, id2];
    }

    s.execute(CommandInvocation::new("painter.transform.each", json!({ "rotation_deg": 90.0, "anchor": "center" })))?;

    {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or("doc")?;
        let b1 = compute_layer_bounds(doc.layer(id1).ok_or("l1")?).ok_or("b1")?;
        let b2 = compute_layer_bounds(doc.layer(id2).ok_or("l2")?).ok_or("b2")?;
        let c1 = [(b1[0] + b1[2]) * 0.5, (b1[1] + b1[3]) * 0.5];
        let c2 = [(b2[0] + b2[2]) * 0.5, (b2[1] + b2[3]) * 0.5];
        assert!((c1[0] - 30.0).abs() < 1.0 && (c1[1] - 30.0).abs() < 1.0);
        assert!((c2[0] - 150.0).abs() < 1.0 && (c2[1] - 110.0).abs() < 1.0);
        assert!(((b1[2] - b1[0]) - 20.0).abs() < 1.0 && ((b1[3] - b1[1]) - 40.0).abs() < 1.0);
        assert!(((b2[2] - b2[0]) - 20.0).abs() < 1.0 && ((b2[3] - b2[1]) - 60.0).abs() < 1.0);
    }

    // Single Undo restores both objects at once.
    s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
    {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or("doc")?;
        let b1 = compute_layer_bounds(doc.layer(id1).ok_or("l1")?).ok_or("b1")?;
        let b2 = compute_layer_bounds(doc.layer(id2).ok_or("l2")?).ok_or("b2")?;
        assert!(((b1[2] - b1[0]) - 40.0).abs() < 1.0);
        assert!(((b2[2] - b2[0]) - 60.0).abs() < 1.0);
    }

    // Dialog open & confirm flow + invalid anchor validation.
    s.execute(CommandInvocation::new("painter.layer.select", json!({ "id": id1 })))?;
    assert!(s.execute(CommandInvocation::new("painter.transform.each", json!({ "anchor": "bogus" }))).is_err());
    let dlg = s.execute(CommandInvocation::new("painter.dialog.transform.each", json!({})))?;
    assert_eq!(dlg.data["kind"], json!("painter.transform.each"));
    s.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "tx", "value": 10.0 })))?;
    s.execute(CommandInvocation::new("ui.dialog.confirm", json!({})))?;
    let b1_after = s
        .slot::<PainterDocumentSlot>()?
        .active_doc()
        .and_then(|d| compute_layer_bounds(d.layer(id1)?))
        .ok_or("b1_after")?;
    assert!((b1_after[0] - 20.0).abs() < 1.0);
    Ok(())
}

#[test]
fn step_and_repeat_row_circle_spiral_validation_and_single_undo() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 90.0, "y0": 20.0, "x1": 110.0, "y1": 40.0 }),
    ))?;
    let base_id = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("base")?;
    let count_start = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers));

    // 1. Circle around custom pivot (100, 100): 3 copies at 90°, 180°, 270°.
    // Source center is (100, 30) -> radius 70 from (100, 100).
    // 90° CW -> (170, 100), 180° -> (100, 170), 270° -> (30, 100).
    let ring = s.execute(CommandInvocation::new(
        "painter.transform.stepRepeat",
        json!({
            "copies": 3,
            "rotation_deg": 90.0,
            "pivot_mode": "custom",
            "pivot_x": 100.0,
            "pivot_y": 100.0,
            "group_result": true,
        }),
    ))?;
    assert!(ring.data["group_id"].is_u64());
    let created = ring.data["created_ids"].as_array().ok_or("created_ids")?;
    assert_eq!(created.len(), 3);
    {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or("doc")?;
        let id_90 = created[0].as_u64().ok_or("id0")?;
        let id_180 = created[1].as_u64().ok_or("id1")?;
        let id_270 = created[2].as_u64().ok_or("id2")?;
        let center = |id| -> Result<[f64; 2], Box<dyn std::error::Error>> {
            let b = compute_layer_bounds(doc.layer(id).ok_or("layer")?).ok_or("bounds")?;
            Ok([(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5])
        };
        let c90 = center(id_90)?;
        let c180 = center(id_180)?;
        let c270 = center(id_270)?;
        assert!((c90[0] - 170.0).abs() < 1.5 && (c90[1] - 100.0).abs() < 1.5);
        assert!((c180[0] - 100.0).abs() < 1.5 && (c180[1] - 170.0).abs() < 1.5);
        assert!((c270[0] - 30.0).abs() < 1.5 && (c270[1] - 100.0).abs() < 1.5);
    }

    // Single Undo removes all 3 copies and their group cleanly.
    s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)), count_start);

    // 2. Spiral: custom pivot + rotation + progressive scale.
    s.execute(CommandInvocation::new("painter.layer.select", json!({ "id": base_id })))?;
    let spiral = s.execute(CommandInvocation::new(
        "painter.transform.stepRepeat",
        json!({
            "copies": 6,
            "rotation_deg": 30.0,
            "scale_x": 90.0,
            "scale_y": 90.0,
            "pivot_mode": "custom",
            "pivot_x": 100.0,
            "pivot_y": 100.0,
            "group_result": true,
        }),
    ))?;
    assert_eq!(spiral.data["created_ids"].as_array().map(Vec::len), Some(6));
    s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;

    // 3. Invalid params rejected without mutating document.
    s.execute(CommandInvocation::new("painter.layer.select", json!({ "id": base_id })))?;
    assert!(s.execute(CommandInvocation::new("painter.transform.stepRepeat", json!({ "copies": 0 }))).is_err());
    assert!(s.execute(CommandInvocation::new("painter.transform.stepRepeat", json!({ "copies": 250 }))).is_err());
    assert!(s.execute(CommandInvocation::new("painter.transform.stepRepeat", json!({ "pivot_mode": "bad" }))).is_err());
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)), count_start);

    // 4. Dialog open & confirm creates a row.
    let dlg = s.execute(CommandInvocation::new("painter.dialog.transform.stepRepeat", json!({})))?;
    assert_eq!(dlg.data["kind"], json!("painter.transform.stepRepeat"));
    s.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "copies", "value": 4.0 })))?;
    s.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "tx", "value": 25.0 })))?;
    s.execute(CommandInvocation::new("ui.dialog.confirm", json!({})))?;
    assert!(
        s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)) >= count_start + 4
    );
    Ok(())
}

fn active_layer_id(s: &Session) -> Result<u64, Box<dyn std::error::Error>> {
    Ok(s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).ok_or("no active layer")?)
}

fn layer_bounds_by_id(s: &Session, id: u64) -> Result<[f64; 4], Box<dyn std::error::Error>> {
    let slot = s.slot::<PainterDocumentSlot>()?;
    let doc = slot.active_doc().ok_or("no active doc")?;
    let layer = doc.layer(id).ok_or("layer not found")?;
    Ok(compute_layer_bounds(layer).ok_or("layer has no bounds")?)
}

#[test]
fn transform_each_apply_to_duplicate_live_preview_undo_and_smart_repeat() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rect", "x0": 20.0, "y0": 20.0, "x1": 60.0, "y1": 60.0, "fill_color": [200, 50, 50, 255] }),
    ))?;
    let base_id = active_layer_id(&s)?;
    let count_start = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers));

    // Open Transform Each dialog: verify 3 WidgetCard groups, preferred_width, live preview, Apply to Duplicate button, no duplicate field.
    let dlg = s.execute(CommandInvocation::new("painter.dialog.transform.each", json!({})))?;
    assert_eq!(dlg.data["preferred_width"], json!(540.0));
    assert_eq!(dlg.data["show_live_preview"], json!(true));
    assert_eq!(dlg.data["live_preview"], json!(true));
    assert_eq!(dlg.data["field_groups"].as_array().map(Vec::len), Some(3));
    let field_keys: Vec<&str> = dlg.data["field_specs"]
        .as_array()
        .map(|a| a.iter().filter_map(|f| f["key"].as_str()).collect())
        .unwrap_or_default();
    assert!(!field_keys.contains(&"duplicate"), "duplicate toggle must be replaced by Apply to Duplicate button");

    // Set tx=40 -> live preview moves base_id to x=60 without creating a new layer.
    s.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "tx", "value": 40.0 })))?;
    let preview_b = layer_bounds_by_id(&s, base_id)?;
    assert!((preview_b[0] - 60.0).abs() < 1.5, "live preview should move rect to x=60, got {preview_b:?}");

    // Press Apply to Duplicate #1 -> dialog stays open, base_id stays at x=20, copy1 created at x=60, live preview moves copy1 to x=100.
    s.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "apply_duplicate" })))?;
    let copy1_id = active_layer_id(&s)?;
    assert_ne!(copy1_id, base_id);
    assert!((layer_bounds_by_id(&s, base_id)?[0] - 20.0).abs() < 1.5, "base layer must remain untouched at x=20");
    assert!(
        (layer_bounds_by_id(&s, copy1_id)?[0] - 100.0).abs() < 1.5,
        "post-commit live preview should show next step at x=100"
    );

    // Press Apply to Duplicate #2 -> copy1 stays at x=60, copy2 created at x=100.
    s.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "apply_duplicate" })))?;
    let copy2_id = active_layer_id(&s)?;
    assert_ne!(copy2_id, copy1_id);
    assert!((layer_bounds_by_id(&s, copy1_id)?[0] - 60.0).abs() < 1.5, "copy1 must stay at x=60");

    // Cancel dialog -> discards only uncommitted preview on copy2, keeping both committed copies cleanly!
    s.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
    assert!((layer_bounds_by_id(&s, copy2_id)?[0] - 100.0).abs() < 1.5, "copy2 must settle at committed x=100");
    assert_eq!(
        s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)),
        count_start + 2
    );

    // Smart Repeat (omitting `duplicate`): inherits `with_copy = true` from Apply to Duplicate -> creates copy3 at x=140!
    let rep = s.execute(CommandInvocation::new("painter.transform.repeat", json!({})))?;
    assert_eq!(rep.data["duplicate"], json!(true));
    let copy3_id = active_layer_id(&s)?;
    assert_ne!(copy3_id, copy2_id);
    assert!((layer_bounds_by_id(&s, copy3_id)?[0] - 140.0).abs() < 1.5);

    // Explicit `duplicate: false` still overrides Smart Repeat and transforms in-place.
    let rep_in_place = s.execute(CommandInvocation::new("painter.transform.repeat", json!({ "duplicate": false })))?;
    assert_eq!(rep_in_place.data["duplicate"], json!(false));
    assert_eq!(active_layer_id(&s)?, copy3_id);
    assert!((layer_bounds_by_id(&s, copy3_id)?[0] - 180.0).abs() < 1.5);

    // Next Smart Repeat `{}` now inherits `with_copy = false` (in-place).
    let rep_again = s.execute(CommandInvocation::new("painter.transform.repeat", json!({})))?;
    assert_eq!(rep_again.data["duplicate"], json!(false));
    assert_eq!(active_layer_id(&s)?, copy3_id);

    // Undo unwinds cleanly step by step back to base.
    for _ in 0..5 {
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
    }
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)), count_start);
    assert!((layer_bounds_by_id(&s, base_id)?[0] - 20.0).abs() < 1.5);
    Ok(())
}

#[test]
fn step_repeat_dialog_dynamic_pivot_disable_and_cancel_rollback() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    s.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rect", "x0": 20.0, "y0": 20.0, "x1": 60.0, "y1": 60.0, "fill_color": [50, 120, 220, 255] }),
    ))?;
    let count_start = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers));

    let dlg = s.execute(CommandInvocation::new("painter.dialog.transform.stepRepeat", json!({})))?;
    assert_eq!(dlg.data["preferred_width"], json!(460.0));
    assert_eq!(dlg.data["field_groups"].as_array().map(Vec::len), Some(3));
    assert_eq!(dlg.data["live_preview"], json!(true));
    // Initial live preview created 5 copies.
    assert!(
        s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)) >= count_start + 5
    );

    // Initially pivot_mode = object_anchor -> pivot_x/y disabled, anchor enabled.
    let ui = s.slot::<photon_painter_engine_ui::UiState>()?;
    let d = ui.dialogs.last().ok_or("missing dialog")?;
    let is_disabled = |k: &str| d.field_specs.iter().find(|f| f.key == k).map(|f| f.disabled);
    assert_eq!(is_disabled("pivot_x"), Some(true));
    assert_eq!(is_disabled("pivot_y"), Some(true));
    assert_eq!(is_disabled("anchor"), Some(false));

    // Switch pivot_mode to custom -> pivot_x/y enabled, anchor disabled.
    s.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "pivot_mode", "value": "custom" })))?;
    let ui = s.slot::<photon_painter_engine_ui::UiState>()?;
    let d = ui.dialogs.last().ok_or("missing dialog")?;
    let is_disabled = |k: &str| d.field_specs.iter().find(|f| f.key == k).map(|f| f.disabled);
    assert_eq!(is_disabled("pivot_x"), Some(false));
    assert_eq!(is_disabled("pivot_y"), Some(false));
    assert_eq!(is_disabled("anchor"), Some(true));

    // Cancel rolls back live preview cleanly to original layer count.
    s.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| count_all_layers(&d.layers)), count_start);
    Ok(())
}

#[test]
fn layer_via_copy_cut_ctrl_j_and_selection_aware_transform_repeat() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = test_session()?;
    let base_id = active_layer_id(&s)?;
    // Fill base layer with red pixels across [0..100, 0..100].
    {
        let slot = s.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or("no doc")?;
        if let Some(layer) = doc.layer_mut(base_id) {
            layer.kind =
                LayerKind::Raster(TiledSurface::solid_rect(PixelRect::new(0, 0, 100, 100), Rgba8::rgb(220, 30, 30)));
        }
    }

    // 1. Select [10..30, 10..30] and run Ctrl+J (`painter.layer.duplicate`) -> delegates to Layer via Copy!
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 20, "height": 20 })))?;
    let dup_out = s.execute(CommandInvocation::new("painter.layer.duplicate", json!({})))?;
    assert_eq!(dup_out.data["cut"], json!(false));
    let copy_id = active_layer_id(&s)?;
    assert_ne!(copy_id, base_id);
    {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or("no doc")?;
        assert!(doc.selection.is_none(), "viaCopy must clear selection");
        let LayerKind::Raster(src) = &doc.layer(base_id).ok_or("missing base")?.kind else {
            return Err("expected raster".into());
        };
        assert_eq!(src.read_pixel(20, 20), [220, 30, 30, 255], "viaCopy must leave source intact");
        let LayerKind::Raster(copied) = &doc.layer(copy_id).ok_or("missing copy")?.kind else {
            return Err("expected raster".into());
        };
        assert_eq!(copied.read_pixel(20, 20), [220, 30, 30, 255]);
        assert_eq!(copied.read_pixel(5, 5), [0, 0, 0, 0]);
    }
    s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
    assert_eq!(active_layer_id(&s)?, base_id);

    // 2. `painter.layer.viaCut` clears selected region from source and puts pixels on new layer.
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 20, "height": 20 })))?;
    let cut_out = s.execute(CommandInvocation::new("painter.layer.viaCut", json!({})))?;
    assert_eq!(cut_out.data["cut"], json!(true));
    let cut_id = active_layer_id(&s)?;
    {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or("no doc")?;
        let LayerKind::Raster(src) = &doc.layer(base_id).ok_or("missing base")?.kind else {
            return Err("expected raster".into());
        };
        assert_eq!(src.read_pixel(20, 20), [0, 0, 0, 0], "viaCut must clear hole in source");
        let LayerKind::Raster(cut_surf) = &doc.layer(cut_id).ok_or("missing cut")?.kind else {
            return Err("expected raster".into());
        };
        assert_eq!(cut_surf.read_pixel(20, 20), [220, 30, 30, 255]);
    }
    s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;

    // 3. Selection-aware `painter.transform.each` (Apply to Duplicate) + Smart Repeat `{}` on selection!
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 20, "height": 20 })))?;
    s.execute(CommandInvocation::new("painter.transform.each", json!({ "tx": 40.0, "ty": 0.0, "duplicate": true })))?;
    let moved_id = active_layer_id(&s)?;
    assert_ne!(moved_id, base_id);
    assert!((layer_bounds_by_id(&s, moved_id)?[0] - 50.0).abs() < 1.5);
    // Smart Repeat `{}` repeats duplicate +40px -> new layer at x=90!
    let rep = s.execute(CommandInvocation::new("painter.transform.repeat", json!({})))?;
    assert_eq!(rep.data["duplicate"], json!(true));
    let rep_id = active_layer_id(&s)?;
    assert!((layer_bounds_by_id(&s, rep_id)?[0] - 90.0).abs() < 1.5);

    // 4. Selection-aware `painter.transform.stepRepeat` extracts only selected pixels for all copies.
    s.execute(CommandInvocation::new("painter.layer.select", json!({ "id": base_id })))?;
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 20, "height": 20 })))?;
    let sr = s.execute(CommandInvocation::new(
        "painter.transform.stepRepeat",
        json!({ "copies": 3, "tx": 25.0, "ty": 0.0, "group_result": false }),
    ))?;
    assert_eq!(sr.data["created_ids"].as_array().map(Vec::len), Some(3));
    let first_sr = sr.data["created_ids"][0].as_u64().ok_or("missing sr id")?;
    let b = layer_bounds_by_id(&s, first_sr)?;
    assert!((b[2] - b[0] - 20.0).abs() < 2.0, "stepRepeat on selection must copy only 20px width, got {b:?}");
    Ok(())
}
