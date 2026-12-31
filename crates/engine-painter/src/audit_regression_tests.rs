//! Headless regression tests for the 9 audit bugs (close/save, undo/dirty, autosave, and shape geometry).

use std::fs;

use photon_painter_engine_core::{CommandInvocation, EngineError, Install, Result, Session};
use serde_json::json;

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::live_corners::live_polygon_vertices;
use crate::tools::PainterState;

fn boot_painter() -> Session {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    Session::from_install(install)
}

fn unique_tmp_dir(tag: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("photon_painter_audit_{tag}_{}_{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn bug1_ctrl_w_save_does_not_close_other_unsaved_tab() -> Result<()> {
    let dir = unique_tmp_dir("bug1");
    let path_b = dir.join("tab_b.pcz");
    let mut session = boot_painter();

    // Tab A: unsaved & dirty.
    let doc_a = session
        .execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32, "title": "TabA" })))?
        .data["doc_id"]
        .as_u64()
        .ok_or_else(|| EngineError::Failed("missing doc_a".into()))?;
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 2.0, "y0": 2.0, "x1": 16.0, "y1": 16.0 }),
    ))?;

    // Tab B: saved to disk, then edited again so it is dirty with an existing file path.
    let doc_b = session
        .execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32, "title": "TabB" })))?
        .data["doc_id"]
        .as_u64()
        .ok_or_else(|| EngineError::Failed("missing doc_b".into()))?;
    session.execute(CommandInvocation::new("painter.doc.export", json!({ "path": path_b.to_string_lossy() })))?;
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "ellipse", "x0": 4.0, "y0": 4.0, "x1": 24.0, "y1": 24.0 }),
    ))?;

    // Ctrl+W on active Tab B (no explicit id) -> prompts -> user chooses Save.
    let close_out = session.execute(CommandInvocation::new("painter.doc.close", json!({})))?;
    assert_eq!(close_out.data["prompted"], json!(true));
    let resolve_out =
        session.execute(CommandInvocation::new("painter.doc.unsavedResolve", json!({ "action": "save" })))?;
    assert_eq!(resolve_out.data["resolved"], json!(true));
    assert_eq!(resolve_out.data["closed"], json!(1));

    let slot = session.slot::<PainterDocumentSlot>()?;
    assert_eq!(slot.documents.len(), 1, "Tab A must remain open when closing Tab B");
    assert_eq!(slot.documents[0].id, doc_a);
    assert!(slot.documents[0].dirty, "Tab A must remain dirty");
    assert!(!slot.documents.iter().any(|d| d.id == doc_b));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn bug2_undo_after_save_as_does_not_overwrite_original_file() -> Result<()> {
    let dir = unique_tmp_dir("bug2");
    let orig_path = dir.join("original.pcz");
    let copy_path = dir.join("copy.pcz");
    let mut session = boot_painter();

    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })))?;
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 2.0, "y0": 2.0, "x1": 12.0, "y1": 12.0 }),
    ))?;
    session.execute(CommandInvocation::new("painter.doc.export", json!({ "path": orig_path.to_string_lossy() })))?;
    let orig_bytes_before = fs::read(&orig_path).map_err(|e| EngineError::Failed(e.to_string()))?;

    // Make a second edit, then Save As to `copy.pcz`.
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "ellipse", "x0": 14.0, "y0": 14.0, "x1": 28.0, "y1": 28.0 }),
    ))?;
    session.execute(CommandInvocation::new("painter.doc.export", json!({ "path": copy_path.to_string_lossy() })))?;

    // Undo after Save As must keep `file_path` bound to `copy.pcz`, NOT revert to `original.pcz`.
    session.undo()?;
    {
        let doc = session
            .slot::<PainterDocumentSlot>()?
            .active_doc()
            .ok_or_else(|| EngineError::Failed("missing active doc".into()))?;
        assert_eq!(doc.file_path.as_deref(), Some(copy_path.to_string_lossy().as_ref()));
    }

    // Subsequent Ctrl+S must write to `copy.pcz` and leave `original.pcz` untouched.
    let save_out = session.execute(CommandInvocation::new("painter.doc.save", json!({})))?;
    assert_eq!(save_out.data["path"].as_str(), Some(copy_path.to_string_lossy().as_ref()));
    let orig_bytes_after = fs::read(&orig_path).map_err(|e| EngineError::Failed(e.to_string()))?;
    assert_eq!(orig_bytes_before, orig_bytes_after, "original.pcz must not be overwritten");

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn bug3_new_session_does_not_delete_previous_session_autosave() -> Result<()> {
    let dir = unique_tmp_dir("bug3");
    let dir_str = dir.to_string_lossy().into_owned();

    // Session 1 creates doc_1, edits it, autosaves, and "crashes" without closing.
    let mut s1 = boot_painter();
    s1.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })))?;
    s1.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 4.0, "y0": 4.0, "x1": 20.0, "y1": 20.0 }),
    ))?;
    let s1_saved = s1.execute(CommandInvocation::new("painter.doc.autosave", json!({ "dir": dir_str })))?;
    assert_eq!(s1_saved.data["saved_count"], json!(1));
    let s1_path = s1_saved.data["paths"][0].as_str().ok_or_else(|| EngineError::Failed("missing path".into()))?;

    // Session 2 starts fresh (also gets doc_id = 1), autosaves, then saves & closes its own doc_1.
    let mut s2 = boot_painter();
    s2.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })))?;
    s2.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "ellipse", "x0": 2.0, "y0": 2.0, "x1": 18.0, "y1": 18.0 }),
    ))?;
    let s2_saved = s2.execute(CommandInvocation::new("painter.doc.autosave", json!({ "dir": dir_str })))?;
    assert_eq!(s2_saved.data["saved_count"], json!(1));
    let s2_path = s2_saved.data["paths"][0].as_str().ok_or_else(|| EngineError::Failed("missing path".into()))?;
    assert_ne!(s1_path, s2_path, "distinct sessions must not collide on the same autosave filename");

    s2.execute(CommandInvocation::new("painter.doc.close", json!({ "force": true })))?;

    // Session 1's autosave must still exist and be listed for recovery, while Session 2's is cleaned up.
    assert!(std::path::Path::new(s1_path).exists(), "previous session autosave must survive");
    assert!(!std::path::Path::new(s2_path).exists(), "closed session 2 autosave must be removed");
    let listed = s2.execute(CommandInvocation::new("painter.doc.listRecovery", json!({ "dir": dir_str })))?;
    assert_eq!(listed.data["count"], json!(1));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn bug4_undo_after_save_marks_dirty_and_prompts_on_close() -> Result<()> {
    let dir = unique_tmp_dir("bug4");
    let path = dir.join("saved.pcz");
    let mut session = boot_painter();

    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })))?;
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 2.0, "y0": 2.0, "x1": 20.0, "y1": 20.0 }),
    ))?;
    session.execute(CommandInvocation::new("painter.doc.export", json!({ "path": path.to_string_lossy() })))?;
    assert_eq!(session.slot::<PainterDocumentSlot>()?.active_doc().map(|d| d.dirty), Some(false));

    // Undo makes in-memory content differ from the saved file -> must be dirty and prompt on close.
    session.undo()?;
    assert_eq!(session.slot::<PainterDocumentSlot>()?.active_doc().map(|d| d.dirty), Some(true));
    let close_out = session.execute(CommandInvocation::new("painter.doc.close", json!({})))?;
    assert_eq!(close_out.data["prompted"], json!(true));
    assert_eq!(close_out.data["closed"], json!(false));

    // Cancel close, Redo back to the saved state -> clean again -> closes without prompt.
    session.execute(CommandInvocation::new("painter.doc.unsavedCancel", json!({})))?;
    session.redo()?;
    assert_eq!(session.slot::<PainterDocumentSlot>()?.active_doc().map(|d| d.dirty), Some(false));
    let close_clean = session.execute(CommandInvocation::new("painter.doc.close", json!({})))?;
    assert_eq!(close_clean.data["closed"], json!(true));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn bug5_save_on_close_lossy_ora_prompts_save_as_and_preserves_vector() -> Result<()> {
    let dir = unique_tmp_dir("bug5");
    let ora_path = dir.join("artwork.ora");
    let pcz_path = dir.join("artwork.pcz");
    let mut session = boot_painter();

    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 48, "height": 48 })))?;
    session.execute(CommandInvocation::new("painter.doc.export", json!({ "path": ora_path.to_string_lossy() })))?;
    let ora_before = fs::read(&ora_path).map_err(|e| EngineError::Failed(e.to_string()))?;

    // Add an editable vector layer -> saving to ORA would flatten it.
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "star", "x0": 4.0, "y0": 4.0, "x1": 44.0, "y1": 44.0, "sides": 5, "star_ratio": 0.4 }),
    ))?;

    let close_out = session.execute(CommandInvocation::new("painter.doc.close", json!({})))?;
    assert_eq!(close_out.data["prompted"], json!(true));
    let resolve_out =
        session.execute(CommandInvocation::new("painter.doc.unsavedResolve", json!({ "action": "save" })))?;
    assert_eq!(resolve_out.data["resolved"], json!(false));
    assert_eq!(resolve_out.data["needs_save_path"], json!(true));

    // Document must still be open with editable vector layer, and ORA untouched.
    assert_eq!(fs::read(&ora_path).map_err(|e| EngineError::Failed(e.to_string()))?, ora_before);
    {
        let doc = session
            .slot::<PainterDocumentSlot>()?
            .active_doc()
            .ok_or_else(|| EngineError::Failed("doc should remain open".into()))?;
        assert!(doc.layers.iter().any(|l| matches!(l.kind, LayerKind::Vector(_))));
    }

    // Saving as lossless .pcz then completing unsavedResolve closes cleanly and keeps vector editable.
    session.execute(CommandInvocation::new(
        "painter.doc.export",
        json!({ "path": pcz_path.to_string_lossy(), "mark_saved": true }),
    ))?;
    let done = session.execute(CommandInvocation::new("painter.doc.unsavedResolve", json!({ "action": "save" })))?;
    assert_eq!(done.data["resolved"], json!(true));
    assert!(session.slot::<PainterDocumentSlot>()?.documents.is_empty());

    session.execute(CommandInvocation::new("painter.doc.open", json!({ "path": pcz_path.to_string_lossy() })))?;
    let reopened = session
        .slot::<PainterDocumentSlot>()?
        .active_doc()
        .ok_or_else(|| EngineError::Failed("missing reopened doc".into()))?;
    assert!(reopened.layers.iter().any(|l| matches!(l.kind, LayerKind::Vector(_))));

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn bug7_save_on_close_clears_autosave_snapshot() -> Result<()> {
    let dir = unique_tmp_dir("bug7");
    let autosave_dir = dir.join("autosave");
    let doc_path = dir.join("work.pcz");
    let mut session = boot_painter();

    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })))?;
    session.execute(CommandInvocation::new("painter.doc.export", json!({ "path": doc_path.to_string_lossy() })))?;
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "rectangle", "x0": 4.0, "y0": 4.0, "x1": 24.0, "y1": 24.0 }),
    ))?;

    let saved = session
        .execute(CommandInvocation::new("painter.doc.autosave", json!({ "dir": autosave_dir.to_string_lossy() })))?;
    assert_eq!(saved.data["saved_count"], json!(1));

    session.execute(CommandInvocation::new("painter.doc.close", json!({})))?;
    let res = session.execute(CommandInvocation::new("painter.doc.unsavedResolve", json!({ "action": "save" })))?;
    assert_eq!(res.data["resolved"], json!(true));

    let listed = session.execute(CommandInvocation::new(
        "painter.doc.listRecovery",
        json!({ "dir": autosave_dir.to_string_lossy() }),
    ))?;
    assert_eq!(listed.data["count"], json!(0), "autosave must be removed after save-and-close");

    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn bug8_invalid_geometry_params_reject_without_mutating_shape() -> Result<()> {
    let mut session = boot_painter();
    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 128, "height": 128 })))?;
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({
            "kind": "star",
            "x0": 10.0, "y0": 10.0, "x1": 110.0, "y1": 110.0,
            "sides": 5, "star_ratio": 0.45, "corner_radius": 6.0
        }),
    ))?;

    let snapshot_vector = |s: &Session| -> Result<crate::shapes::VectorLayerData> {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let layer = doc.active_layer().ok_or_else(|| EngineError::Failed("no layer".into()))?;
        match &layer.kind {
            LayerKind::Vector(v) => Ok(v.clone()),
            _ => Err(EngineError::Failed("not vector".into())),
        }
    };

    let before_vec = snapshot_vector(&session)?;
    let before_sides = session.slot::<PainterState>()?.shape_sides;
    let before_ratio = session.slot::<PainterState>()?.shape_star_inner_ratio;

    let invalid_updates = [
        json!({ "sides": 2 }),
        json!({ "sides": 65 }),
        json!({ "sides": -3 }),
        json!({ "star_ratio": 0.05 }),
        json!({ "star_inner_ratio": 1.2 }),
        json!({ "corner_radius": -4.0 }),
        json!({ "inner_corner_radius": -1.0 }),
        json!({ "corner_radii": [1.0, 2.0] }),
        json!({ "stroke_width": -2.0 }),
        json!({ "kind": "hexagon_bogus" }),
    ];

    for bad in invalid_updates {
        let err = session.execute(CommandInvocation::new("painter.shape.updateLive", bad.clone()));
        assert!(
            matches!(err, Err(EngineError::InvalidParams { .. })),
            "expected InvalidParams for updateLive({bad}), got {err:?}"
        );
        assert_eq!(snapshot_vector(&session)?, before_vec, "shape must remain unchanged on invalid {bad}");
        assert_eq!(session.slot::<PainterState>()?.shape_sides, before_sides);
        assert!((session.slot::<PainterState>()?.shape_star_inner_ratio - before_ratio).abs() < 1e-6);
    }

    // Invalid create must also fail without adding a layer.
    let layers_before = session.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len());
    for bad_create in [
        json!({ "kind": "star", "x0": 0.0, "y0": 0.0, "x1": 50.0, "y1": 50.0, "sides": 2 }),
        json!({ "kind": "star", "x0": 0.0, "y0": 0.0, "x1": 50.0, "y1": 50.0, "star_ratio": 0.05 }),
        json!({ "kind": "rounded_rect", "x0": 0.0, "y0": 0.0, "x1": 50.0, "y1": 50.0, "corner_radius": -5.0 }),
        json!({ "kind": "bogus", "x0": 0.0, "y0": 0.0, "x1": 50.0, "y1": 50.0 }),
    ] {
        let err = session.execute(CommandInvocation::new("painter.shape.create", bad_create.clone()));
        assert!(matches!(err, Err(EngineError::InvalidParams { .. })), "expected InvalidParams for {bad_create}");
    }
    assert_eq!(session.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len()), layers_before);
    Ok(())
}

#[test]
fn bug9_star_radius_and_ratio_consistent_between_command_and_geometry() -> Result<()> {
    let mut session = boot_painter();
    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 256, "height": 256 })))?;

    // `painter.shape.set` must report the effective star corner_radius, inner_corner_radius, and star_ratio.
    let set_out = session.execute(CommandInvocation::new(
        "painter.shape.set",
        json!({ "kind": "star", "corner_radius": 12.0, "inner_corner_radius": 4.0, "star_ratio": 0.1 }),
    ))?;
    assert_eq!(set_out.data["corner_radius"].as_f64(), Some(12.0));
    assert_eq!(set_out.data["inner_corner_radius"].as_f64(), Some(4.0));
    assert!((set_out.data["star_ratio"].as_f64().unwrap_or(0.0) - 0.1).abs() < 1e-5);
    assert!((set_out.data["star_inner_ratio"].as_f64().unwrap_or(0.0) - 0.1).abs() < 1e-5);

    // Create a 200x200 star centered at (100, 100) with outer radius 100 and star_ratio = 0.1.
    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({
            "kind": "star",
            "x0": 0.0, "y0": 0.0, "x1": 200.0, "y1": 200.0,
            "sides": 5, "star_ratio": 0.1, "corner_radius": 0.0, "inner_corner_radius": 0.0
        }),
    ))?;

    let measure_inner_ratio = |s: &Session| -> Result<(f64, f64)> {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let layer = doc.active_layer().ok_or_else(|| EngineError::Failed("no layer".into()))?;
        let LayerKind::Vector(v) = &layer.kind else {
            return Err(EngineError::Failed("not vector".into()));
        };
        let sub = v.path.subpaths.first().ok_or_else(|| EngineError::Failed("no subpath".into()))?;
        let live = v.live_shape.as_ref().ok_or_else(|| EngineError::Failed("no live shape".into()))?;
        let inner = sub.knots[1].anchor;
        let actual_r = (inner[0] - 100.0).hypot(inner[1] - 100.0) / 100.0;
        let poly = live_polygon_vertices(live);
        let poly_r = (poly[1].0 - 100.0).hypot(poly[1].1 - 100.0) / 100.0;
        Ok((actual_r, poly_r))
    };

    let (actual_low, poly_low) = measure_inner_ratio(&session)?;
    assert!((actual_low - 0.1).abs() < 1e-4, "expected inner ratio 0.1, got {actual_low}");
    assert!((poly_low - 0.1).abs() < 1e-4, "expected live_polygon_vertices ratio 0.1, got {poly_low}");

    // Update live to upper bound 0.95 via `star_ratio` alias.
    session.execute(CommandInvocation::new("painter.shape.updateLive", json!({ "star_ratio": 0.95 })))?;
    let (actual_high, poly_high) = measure_inner_ratio(&session)?;
    assert!((actual_high - 0.95).abs() < 1e-4, "expected inner ratio 0.95, got {actual_high}");
    assert!((poly_high - 0.95).abs() < 1e-4, "expected live_polygon_vertices ratio 0.95, got {poly_high}");

    Ok(())
}

#[test]
fn integral_float_params_accepted_for_shape_sides_grid_and_warp_mesh() -> Result<()> {
    let mut session = boot_painter();
    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 128, "height": 128 })))?;

    // Polygon/Star sides from float scrubbers (e.g. `6.0` / `8.0`) must succeed; fractional values must fail.
    let set_poly =
        session.execute(CommandInvocation::new("painter.shape.set", json!({ "kind": "polygon", "sides": 6.0 })))?;
    assert_eq!(set_poly.data["sides"].as_u64(), Some(6));
    assert_eq!(session.slot::<PainterState>()?.shape_sides, 6);

    session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "kind": "star", "x0": 10.0, "y0": 10.0, "x1": 110.0, "y1": 110.0, "sides": 7.0 }),
    ))?;
    session.execute(CommandInvocation::new("painter.shape.updateLive", json!({ "sides": 9.0 })))?;
    assert_eq!(session.slot::<PainterState>()?.shape_sides, 9);
    assert!(matches!(
        session.execute(CommandInvocation::new("painter.shape.set", json!({ "sides": 5.5 }))),
        Err(EngineError::InvalidParams { .. })
    ));

    // Grid cols/rows from float scrubbers must succeed; fractional values must fail.
    let grid = session
        .execute(CommandInvocation::new("painter.view.grid", json!({ "link": false, "cols": 8.0, "rows": 5.0 })))?;
    assert_eq!(grid.data["cols"].as_u64(), Some(8));
    assert_eq!(grid.data["rows"].as_u64(), Some(5));
    assert!(matches!(
        session.execute(CommandInvocation::new("painter.view.grid", json!({ "cols": 4.5 }))),
        Err(EngineError::InvalidParams { .. })
    ));

    // Free Transform warp_cols/warp_rows from float scrubbers must succeed; fractional values must fail.
    session.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "warp" })))?;
    session
        .execute(CommandInvocation::new("painter.transform.update", json!({ "warp_cols": 4.0, "warp_rows": 5.0 })))?;
    let mesh_dims = session
        .slot::<PainterState>()?
        .active_transform
        .as_ref()
        .and_then(|t| t.params.warp_mesh.as_ref())
        .map(|m| (m.cols(), m.rows()));
    assert_eq!(mesh_dims, Some((4, 5)));
    assert!(matches!(
        session.execute(CommandInvocation::new("painter.transform.update", json!({ "warp_cols": 2.5 }))),
        Err(EngineError::InvalidParams { .. })
    ));
    session.execute(CommandInvocation::new("painter.transform.cancel", json!({})))?;
    Ok(())
}
