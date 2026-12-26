//! Headless regression tests for Wave 2 (Krita Move Tool standardization:
//! 3-mode `MoveMode`, atomic 1-step Undo selection extract move/nudge/cancel,
//! and direct X/Y positioning via `painter.layer.setPosition`).

use photon_painter_engine_core::{CommandInvocation, EngineError, Install, Result, Session};
use serde_json::json;

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::selection_handlers::layer_content_bounds;
use crate::tools::{MoveAutoTarget, MoveMode, PainterState};

fn boot_session() -> Session {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    Session::from_install(install)
}

fn setup_red_box_doc(s: &mut Session) -> Result<u64> {
    s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 100, "height": 100, "transparent": true })))?;
    let add = s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Paint" })))?;
    let layer_id = add.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing layer_id".into()))?;
    s.execute(CommandInvocation::new("painter.colors.set", json!({ "target": "fg", "color": [255, 0, 0, 255] })))?;
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 20, "height": 20 })))?;
    s.execute(CommandInvocation::new("painter.edit.fill", json!({})))?;
    Ok(layer_id)
}

#[test]
fn move_mode_id_roundtrip() {
    assert_eq!(MoveMode::CurrentLayer.id(), "current_layer");
    assert_eq!(MoveMode::ContentLayer.id(), "content_layer");
    assert_eq!(MoveMode::WholeGroup.id(), "whole_group");
    assert_eq!(MoveMode::from_id("current_layer"), Some(MoveMode::CurrentLayer));
    assert_eq!(MoveMode::from_id("current"), Some(MoveMode::CurrentLayer));
    assert_eq!(MoveMode::from_id("content_layer"), Some(MoveMode::ContentLayer));
    assert_eq!(MoveMode::from_id("content"), Some(MoveMode::ContentLayer));
    assert_eq!(MoveMode::from_id("layer"), Some(MoveMode::ContentLayer));
    assert_eq!(MoveMode::from_id("whole_group"), Some(MoveMode::WholeGroup));
    assert_eq!(MoveMode::from_id("group"), Some(MoveMode::WholeGroup));
    assert_eq!(MoveMode::from_id("bogus"), None);
}

#[test]
fn move_options_set_syncs_mode_and_legacy_flags() -> Result<()> {
    let mut s = boot_session();
    assert_eq!(s.slot::<PainterState>()?.move_mode, MoveMode::CurrentLayer);
    assert!(!s.slot::<PainterState>()?.move_auto_select);

    // Setting `mode` updates legacy `auto_select` and `target`.
    let out = s.execute(CommandInvocation::new("painter.move.options.set", json!({ "mode": "whole_group" })))?;
    assert_eq!(out.data["mode"], "whole_group");
    assert_eq!(out.data["auto_select"], true);
    assert_eq!(out.data["target"], "group");

    let out = s.execute(CommandInvocation::new("painter.move.options.set", json!({ "mode": "content_layer" })))?;
    assert_eq!(out.data["mode"], "content_layer");
    assert_eq!(out.data["auto_select"], true);
    assert_eq!(out.data["target"], "layer");

    let out = s.execute(CommandInvocation::new("painter.move.options.set", json!({ "mode": "current_layer" })))?;
    assert_eq!(out.data["mode"], "current_layer");
    assert_eq!(out.data["auto_select"], false);

    // Legacy `auto_select` + `target` keeps `move_mode` in sync.
    let out = s.execute(CommandInvocation::new(
        "painter.move.options.set",
        json!({ "auto_select": true, "target": "group" }),
    ))?;
    assert_eq!(out.data["mode"], "whole_group");
    assert_eq!(s.slot::<PainterState>()?.move_mode, MoveMode::WholeGroup);
    assert_eq!(s.slot::<PainterState>()?.move_auto_target, MoveAutoTarget::Group);

    let out = s.execute(CommandInvocation::new("painter.move.options.set", json!({ "auto_select": false })))?;
    assert_eq!(out.data["mode"], "current_layer");

    // Unknown mode fails with InvalidParams.
    let err = s.execute(CommandInvocation::new("painter.move.options.set", json!({ "mode": "invalid_mode" })));
    assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    Ok(())
}

#[test]
fn move_begin_extract_selection_cut_is_one_atomic_undo_and_cancel_leaves_no_stray_layer() -> Result<()> {
    let mut s = boot_session();
    let src_id = setup_red_box_doc(&mut s)?;
    // Select half of the red box: [10..20, 10..30]
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 10, "height": 20 })))?;

    // Invalid extract_selection rejected cleanly.
    let bad = s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({ "extract_selection": "invalid" })));
    assert!(matches!(bad, Err(EngineError::InvalidParams { .. })));

    let hist_before = s.history_entries().len();
    let layer_count_before = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len());

    // 1. Cancel after extract+step leaves zero stray layer and restores uncut pixels + selection.
    s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({ "extract_selection": "cut" })))?;
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len()), layer_count_before + 1);
    s.execute(CommandInvocation::new("painter.layer.moveStep", json!({ "dx": 30.0, "dy": 10.0, "absolute": true })))?;
    s.execute(CommandInvocation::new("painter.layer.moveCancel", json!({})))?;
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        assert_eq!(doc.layers.len(), layer_count_before);
        assert_eq!(doc.active_layer_id, Some(src_id));
        assert!(doc.selection.as_ref().is_some_and(|sel| !sel.is_empty()));
        let LayerKind::Raster(surf) = &doc.layer(src_id).ok_or_else(|| EngineError::Failed("src".into()))?.kind else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(surf.read_pixel(15, 15), [255, 0, 0, 255]);
    }
    assert_eq!(s.history_entries().len(), hist_before);

    // 2. Zero-distance moveEnd also cancels cleanly without leaving a stray layer.
    s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({ "extract_selection": "cut" })))?;
    assert!(s.execute(CommandInvocation::new("painter.layer.moveEnd", json!({}))).is_err());
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len()), layer_count_before);
    assert_eq!(s.history_entries().len(), hist_before);

    // 3. Full moveBegin(cut) -> moveStep -> moveEnd creates 1 atomic Undo entry.
    let begin = s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({ "extract_selection": "cut" })))?;
    let cut_id = begin.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing cut_id".into()))?;
    assert_ne!(cut_id, src_id);
    s.execute(CommandInvocation::new("painter.layer.moveStep", json!({ "dx": 40.0, "dy": 5.0, "absolute": true })))?;
    s.execute(CommandInvocation::new("painter.layer.moveEnd", json!({})))?;

    assert_eq!(s.history_entries().len(), hist_before + 1);
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        assert_eq!(doc.layers.len(), layer_count_before + 1);
        assert!(doc.selection.is_none());
        let LayerKind::Raster(src_surf) = &doc.layer(src_id).ok_or_else(|| EngineError::Failed("src".into()))?.kind
        else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(src_surf.read_pixel(15, 15), [0, 0, 0, 0], "cut pixels must be cleared from source");
        assert_eq!(src_surf.read_pixel(25, 15), [255, 0, 0, 255], "unselected pixels must remain on source");
        let LayerKind::Raster(cut_surf) = &doc.layer(cut_id).ok_or_else(|| EngineError::Failed("cut".into()))?.kind
        else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(cut_surf.read_pixel(55, 20), [255, 0, 0, 255], "cut pixels must be at translated position");
    }

    // Single Undo restores original uncut layer + original selection + removes extracted layer!
    s.undo()?;
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        assert_eq!(doc.layers.len(), layer_count_before);
        assert_eq!(doc.active_layer_id, Some(src_id));
        assert!(doc.selection.as_ref().is_some_and(|sel| !sel.is_empty()));
        let LayerKind::Raster(src_surf) = &doc.layer(src_id).ok_or_else(|| EngineError::Failed("src".into()))?.kind
        else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(src_surf.read_pixel(15, 15), [255, 0, 0, 255]);
    }
    Ok(())
}

#[test]
fn layer_move_nudge_with_extract_selection_cut_and_copy_is_one_atomic_undo() -> Result<()> {
    let mut s = boot_session();
    let src_id = setup_red_box_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 10, "height": 20 })))?;

    // Invalid extract_selection rejected cleanly.
    let bad = s.execute(CommandInvocation::new(
        "painter.layer.move",
        json!({ "dx": 5, "dy": 0, "extract_selection": "bogus" }),
    ));
    assert!(matches!(bad, Err(EngineError::InvalidParams { .. })));

    let hist_before = s.history_entries().len();
    let count_before = s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len());

    // 1. Cut + nudge in 1 atomic command.
    let out = s.execute(CommandInvocation::new(
        "painter.layer.move",
        json!({ "dx": 20, "dy": 0, "snap": false, "extract_selection": "cut" }),
    ))?;
    let cut_id = out.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing cut_id".into()))?;
    assert_ne!(cut_id, src_id);
    assert_eq!(s.history_entries().len(), hist_before + 1);
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        assert_eq!(doc.layers.len(), count_before + 1);
        let LayerKind::Raster(src_surf) = &doc.layer(src_id).ok_or_else(|| EngineError::Failed("src".into()))?.kind
        else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(src_surf.read_pixel(15, 15), [0, 0, 0, 0]);
        let LayerKind::Raster(cut_surf) = &doc.layer(cut_id).ok_or_else(|| EngineError::Failed("cut".into()))?.kind
        else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(cut_surf.read_pixel(35, 15), [255, 0, 0, 255]);
    }
    s.undo()?;
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len()), count_before);

    // 2. Copy + nudge in 1 atomic command leaves source intact and creates shifted copy.
    let out = s.execute(CommandInvocation::new(
        "painter.layer.move",
        json!({ "dx": 30, "dy": 10, "snap": false, "extract_selection": "copy" }),
    ))?;
    let copy_id = out.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing copy_id".into()))?;
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        let LayerKind::Raster(src_surf) = &doc.layer(src_id).ok_or_else(|| EngineError::Failed("src".into()))?.kind
        else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(src_surf.read_pixel(15, 15), [255, 0, 0, 255], "copy must preserve source pixels");
        let LayerKind::Raster(copy_surf) = &doc.layer(copy_id).ok_or_else(|| EngineError::Failed("copy".into()))?.kind
        else {
            return Err(EngineError::Failed("expected raster".into()));
        };
        assert_eq!(copy_surf.read_pixel(45, 25), [255, 0, 0, 255]);
    }
    s.undo()?;
    assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.layers.len()), count_before);
    Ok(())
}

#[test]
fn layer_set_position_moves_single_and_multi_selected_layers_and_undoes() -> Result<()> {
    let mut s = boot_session();
    let l1 = setup_red_box_doc(&mut s)?;
    s.execute(CommandInvocation::new("painter.select.deselect", json!({})))?;

    // Missing x and y -> InvalidParams.
    let bad = s.execute(CommandInvocation::new("painter.layer.setPosition", json!({})));
    assert!(matches!(bad, Err(EngineError::InvalidParams { .. })));

    // Move single layer from (10, 10) to (42, 27).
    let out = s.execute(CommandInvocation::new("painter.layer.setPosition", json!({ "x": 42, "y": 27 })))?;
    assert_eq!(out.data["layer_id"], l1);
    assert_eq!(out.data["x"], 42);
    assert_eq!(out.data["y"], 27);
    assert_eq!(out.data["dx"], 32);
    assert_eq!(out.data["dy"], 17);
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        let bbox = layer_content_bounds(doc.layer(l1).ok_or_else(|| EngineError::Failed("l1".into()))?, false)
            .ok_or_else(|| EngineError::Failed("bbox".into()))?;
        assert_eq!((bbox.x0, bbox.y0), (42, 27));
    }

    // Undo restores (10, 10).
    s.undo()?;
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        let bbox = layer_content_bounds(doc.layer(l1).ok_or_else(|| EngineError::Failed("l1".into()))?, false)
            .ok_or_else(|| EngineError::Failed("bbox".into()))?;
        assert_eq!((bbox.x0, bbox.y0), (10, 10));
    }

    // Add second layer at (30, 40) and multi-select both -> combined top-left is (10, 10).
    let add2 = s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Paint2" })))?;
    let l2 = add2.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("l2".into()))?;
    s.execute(CommandInvocation::new("painter.select.rect", json!({ "x": 30, "y": 40, "width": 10, "height": 10 })))?;
    s.execute(CommandInvocation::new("painter.edit.fill", json!({ "color": "#0000ff" })))?;
    s.execute(CommandInvocation::new("painter.select.deselect", json!({})))?;
    {
        let doc = s
            .slot_mut::<PainterDocumentSlot>()?
            .active_doc_mut()
            .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        doc.move_layer_selection = vec![l1, l2];
        doc.active_layer_id = Some(l1);
    }

    // Move combined selection to x = 25 (keep y unchanged at 10).
    let out = s.execute(CommandInvocation::new("painter.layer.setPosition", json!({ "x": 25 })))?;
    assert_eq!(out.data["x"], 25);
    assert_eq!(out.data["y"], 10);
    assert_eq!(out.data["dx"], 15);
    assert_eq!(out.data["dy"], 0);
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        let b1 = layer_content_bounds(doc.layer(l1).ok_or_else(|| EngineError::Failed("l1".into()))?, false)
            .ok_or_else(|| EngineError::Failed("b1".into()))?;
        let b2 = layer_content_bounds(doc.layer(l2).ok_or_else(|| EngineError::Failed("l2".into()))?, false)
            .ok_or_else(|| EngineError::Failed("b2".into()))?;
        assert_eq!((b1.x0, b1.y0), (25, 10));
        assert_eq!((b2.x0, b2.y0), (45, 40));
    }

    s.undo()?;
    {
        let doc =
            s.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        let b1 = layer_content_bounds(doc.layer(l1).ok_or_else(|| EngineError::Failed("l1".into()))?, false)
            .ok_or_else(|| EngineError::Failed("b1".into()))?;
        let b2 = layer_content_bounds(doc.layer(l2).ok_or_else(|| EngineError::Failed("l2".into()))?, false)
            .ok_or_else(|| EngineError::Failed("b2".into()))?;
        assert_eq!((b1.x0, b1.y0), (10, 10));
        assert_eq!((b2.x0, b2.y0), (30, 40));
    }
    Ok(())
}
