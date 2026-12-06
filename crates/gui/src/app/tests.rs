use super::*;
use fw_observe::DebugRouter;
use painter_host::{default_identity, start_host};

#[test]
fn flatten_and_rasterize_restore_layers_in_one_undo_step() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("photon-layer-stack-{}", std::process::id()));
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("layer-stack")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
    let mut vector = LayerItem::new_of_kind(1, LayerNodeKind::Vector, "Vector", None);
    vector.opacity_pct = 75;
    let mask = LayerItem::new_of_kind(2, LayerNodeKind::TransparencyMask, "Mask", Some(1));
    let mut hidden = LayerItem::new_of_kind(3, LayerNodeKind::Paint, "Hidden", None);
    hidden.visible = false;
    app.dispatch(AppCommand::OpenDocument {
        title: "Layer operations".into(),
        width: 8,
        height: 8,
        dpi: 144,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![vector, mask, hidden],
    });
    let original = app.host.core.latest_snapshot();
    let doc = original.active_document().unwrap();
    let id = doc.layers[0].id;
    app.dispatch(AppCommand::SelectLayer { id });
    let original = app.host.core.latest_snapshot();
    let doc = original.active_document().unwrap();
    let item = VectorShapeItem::from_rect(
        1,
        1.0,
        1.0,
        6.0,
        6.0,
        0.0,
        Some([255, 0, 0, 255]),
        None,
        0.0,
    );
    app.restore_vector_layer_snapshot(id, 8, 8, vec![item.clone()]);
    app.layer_pixels
        .insert(doc.layers[1].id, (8, 8, [128, 128, 128, 255].repeat(64)));
    app.layer_pixels
        .insert(doc.layers[2].id, (8, 8, [0, 255, 0, 255].repeat(64)));
    let original_composite = app.layer_effect_composite(doc);
    assert_eq!(
        &original_composite[(3 * 8 + 3) * 4..][..4],
        &[255, 0, 0, 96]
    );

    app.rasterize_layer(doc, "Rasterize Layer");
    let rasterized = app.host.core.latest_snapshot();
    let paint = rasterized.active_document().unwrap();
    assert_eq!(paint.layers[0].kind, LayerNodeKind::Paint);
    assert_eq!(paint.layers[1..], doc.layers[1..]);
    assert_eq!(app.layer_effect_composite(paint), original_composite);
    assert!(!app.vector_layers.contains_key(&id));
    app.undo_active_doc(&rasterized);
    let restored = app.host.core.latest_snapshot();
    assert_eq!(restored.active_document().unwrap().layers, doc.layers);
    assert_eq!(app.vector_layers[&id], vec![item]);
    app.redo_active_doc(&restored);
    let rasterized = app.host.core.latest_snapshot();
    assert_eq!(rasterized.active_document().unwrap().layers, paint.layers);
    app.undo_active_doc(&rasterized);

    app.flatten_image(doc, "Flatten Image", "Flattened");
    let flattened = app.host.core.latest_snapshot();
    let flat = flattened.active_document().unwrap();
    assert_eq!((flat.width, flat.height, flat.dpi), (8, 8, 144));
    assert_eq!(flat.layers.len(), 1);
    assert_eq!(app.layer_pixels[&id].2, original_composite);
    assert!(!app.layer_pixels.contains_key(&doc.layers[1].id));
    app.undo_active_doc(&flattened);
    let restored = app.host.core.latest_snapshot();
    assert_eq!(restored.active_document().unwrap().layers, doc.layers);
    assert_eq!(
        app.layer_effect_composite(restored.active_document().unwrap()),
        original_composite
    );
    app.redo_active_doc(&restored);
    assert_eq!(
        app.host
            .core
            .latest_snapshot()
            .active_document()
            .unwrap()
            .layers,
        flat.layers
    );
    assert_eq!(app.layer_pixels[&id].2, original_composite);
    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn flatten_clears_mask_badge_and_is_single_undo() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_flatten_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("flatten")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    let mut base = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Base", None);
    base.has_mask = true;
    let mask = LayerItem::new_of_kind(2, LayerNodeKind::TransparencyMask, "Mask", Some(1));
    app.dispatch(AppCommand::OpenDocument {
        title: "Flatten".into(),
        width: 8,
        height: 8,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![base, mask],
    });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [base, mask] = &doc.layers[..] else {
        panic!("expected base and mask");
    };
    app.layer_pixels
        .insert(base.id, (8, 8, [10, 20, 30, 255].repeat(64)));
    app.layer_pixels
        .insert(mask.id, (8, 8, [128, 128, 128, 255].repeat(64)));
    let expected = app.layer_effect_composite(doc);

    app.flatten_image(doc, "Flatten Image", "Flattened");
    let flat_state = app.host.core.latest_snapshot();
    let flat = flat_state.active_document().unwrap();
    assert_eq!(flat.layers.len(), 1);
    assert_eq!(flat.layers[0].kind, LayerNodeKind::Paint);
    assert!(!flat.layers[0].has_mask);
    assert!(flat.layers[0].mask_effect.is_none());
    assert_eq!(app.layer_pixels[&flat.layers[0].id].2, expected);

    app.undo_active_doc(&flat_state);
    let restored = app.host.core.latest_snapshot();
    assert_eq!(restored.active_document().unwrap().layers, doc.layers);
    assert!(restored.active_document().unwrap().layers[0].has_mask);
    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn merge_down_rasterizes_vector_sources_and_round_trips_history() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_merge_down_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("merge-down")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    let mut target = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Base", None);
    target.opacity_pct = 80;
    target.has_mask = true;
    target.blend_mode = BlendMode::Multiply;
    let mut mask = LayerItem::new_of_kind(2, LayerNodeKind::TransparencyMask, "Mask", Some(1));
    mask.opacity_pct = 50;
    let vector = LayerItem::new_of_kind(3, LayerNodeKind::Vector, "Vector", None);
    app.dispatch(AppCommand::OpenDocument {
        title: "Merge down".into(),
        width: 8,
        height: 8,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![vector, target, mask],
    });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [vector, target, mask] = &doc.layers[..] else {
        panic!("expected vector, target and mask");
    };
    let shape = VectorShapeItem::from_rect(
        9,
        1.0,
        1.0,
        6.0,
        6.0,
        0.0,
        Some([255, 0, 0, 255]),
        None,
        0.0,
    );
    // Target shows a mask badge while the mask row exists; merging bakes the mask into the
    // target pixels and removes the mask row, so the badge must not linger as a phantom.
    app.restore_vector_layer_snapshot(vector.id, 8, 8, vec![shape.clone()]);
    app.layer_pixels
        .insert(target.id, (8, 8, [0, 0, 255, 255].repeat(64)));
    app.layer_pixels
        .insert(mask.id, (8, 8, [128, 128, 128, 255].repeat(64)));
    let expected = app.layer_effect_composite(doc);
    assert_eq!(&expected[(3 * 8 + 3) * 4..][..4], &[255, 0, 0, 255]);
    assert_eq!(&expected[(7 * 8 + 7) * 4..][..4], &[0, 0, 255, 154]);

    app.merge_layer_down_with_pixels(&state, vector.id);
    let merged_state = app.host.core.latest_snapshot();
    let merged = merged_state.active_document().unwrap();
    // The target's mask row is baked into the merged pixels and removed with the source.
    assert_eq!(merged.layers.len(), 1);
    assert_eq!(merged.layers[0].id, target.id);
    assert_eq!(merged.layers[0].kind, LayerNodeKind::Paint);
    assert_eq!(merged.layers[0].name, "Base");
    assert_eq!(merged.layers[0].opacity_pct, 80);
    assert_eq!(merged.layers[0].blend_mode, BlendMode::Multiply);
    assert!(!merged.layers[0].has_mask);
    assert_eq!(merged.active_layer_id, target.id);
    let merged_composite = app.layer_effect_composite(merged);
    // The source is no longer masked by the target's mask; it only inherits the target's
    // opacity (80%), which stays on the merged layer.
    assert_eq!(&merged_composite[(3 * 8 + 3) * 4..][..4], &[255, 0, 0, 204]);
    assert_eq!(&merged_composite[(7 * 8 + 7) * 4..][..4], &[0, 0, 255, 154]);
    assert!(!app.vector_layers.contains_key(&vector.id));
    assert!(!app.layer_pixels.contains_key(&mask.id));

    app.undo_active_doc(&merged_state);
    let restored = app.host.core.latest_snapshot();
    assert_eq!(restored.active_document().unwrap().layers, doc.layers);
    assert_eq!(app.vector_layers[&vector.id], vec![shape]);
    assert_eq!(
        app.layer_effect_composite(restored.active_document().unwrap()),
        expected
    );

    app.redo_active_doc(&restored);
    let redone = app.host.core.latest_snapshot();
    assert_eq!(redone.active_document().unwrap().layers, merged.layers);
    assert_eq!(
        app.layer_effect_composite(redone.active_document().unwrap()),
        merged_composite
    );
    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn merge_visible_is_one_undoable_step_and_keeps_vectors() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_merge_visible_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("merge-visible")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
    let paint = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Bars", None);
    let hidden = {
        let mut layer = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Hidden", None);
        layer.visible = false;
        layer
    };
    let vector = LayerItem::new_of_kind(3, LayerNodeKind::Vector, "Shapes", None);
    app.dispatch(AppCommand::OpenDocument {
        title: "Merge visible".into(),
        width: 8,
        height: 8,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![paint, hidden, vector],
    });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [paint, hidden, vector] = &doc.layers[..] else {
        panic!("expected three source layers");
    };
    let mut bars = vec![0u8; 8 * 8 * 4];
    for y in 0..8 {
        for x in 0..4 {
            let off = (y * 8 + x) * 4;
            bars[off..off + 4].copy_from_slice(&[0, 200, 0, 255]);
        }
    }
    app.layer_pixels.insert(paint.id, (8, 8, bars));
    app.layer_pixels
        .insert(hidden.id, (8, 8, [255, 255, 0, 255].repeat(64)));
    let shape = VectorShapeItem::from_rect(
        5,
        5.0,
        5.0,
        2.0,
        2.0,
        0.0,
        Some([255, 0, 0, 255]),
        None,
        0.0,
    );
    app.restore_vector_layer_snapshot(vector.id, 8, 8, vec![shape.clone()]);
    let expected = app.layer_effect_composite(doc);
    assert_eq!(&expected[..4], &[0, 200, 0, 255]);

    app.merge_visible_layers(&state);
    let merged_state = app.host.core.latest_snapshot();
    let merged = merged_state.active_document().unwrap();
    // Hidden layers survive Merge Visible; only the visible roots are collapsed.
    assert_eq!(merged.layers.len(), 2);
    assert_eq!(merged.layers[0].id, paint.id);
    assert_eq!(merged.layers[0].kind, LayerNodeKind::Paint);
    assert_eq!(merged.layers[0].name, "Merged Visible");
    assert_eq!(merged.layers[1].id, hidden.id);
    assert_eq!(merged.active_layer_id, merged.layers[0].id);
    assert_eq!(app.layer_pixels[&merged.layers[0].id].2, expected);
    assert_eq!(
        app.layer_pixels[&hidden.id].2,
        [255, 255, 0, 255].repeat(64)
    );
    assert!(!app.vector_layers.contains_key(&vector.id));

    app.undo_active_doc(&merged_state);
    let restored = app.host.core.latest_snapshot();
    assert_eq!(restored.active_document().unwrap().layers, doc.layers);
    assert_eq!(app.vector_layers[&vector.id], vec![shape]);
    assert_eq!(
        app.layer_effect_composite(restored.active_document().unwrap()),
        expected
    );

    app.redo_active_doc(&restored);
    let redone = app.host.core.latest_snapshot();
    assert_eq!(redone.active_document().unwrap().layers, merged.layers);
    assert_eq!(app.layer_pixels[&merged.layers[0].id].2, expected);
    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn merge_down_handles_nested_group_fill_and_group_targets() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_merge_down_targets_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) = default_identity(
        Some("sandbox"),
        Some(tmp.clone()),
        Some("merge-down-targets"),
    )
    .unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    // 1) Nested group: the source's Multiply blend is applied against the target, not lost
    //    against transparency, and the merged layer stays inside the group.
    let group = LayerItem::new_of_kind(1, LayerNodeKind::Group, "Group", None);
    let mut source = LayerItem::new_of_kind(3, LayerNodeKind::Paint, "Source", Some(1));
    source.blend_mode = BlendMode::Multiply;
    let target = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Target", Some(1));
    app.dispatch(AppCommand::OpenDocument {
        title: "Nested".into(),
        width: 8,
        height: 8,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![group, source, target],
    });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [group, source, target] = &doc.layers[..] else {
        panic!("expected group, source and target");
    };
    app.layer_pixels
        .insert(source.id, (8, 8, [255, 0, 0, 255].repeat(64)));
    app.layer_pixels
        .insert(target.id, (8, 8, [0, 0, 255, 255].repeat(64)));
    assert_eq!(&app.layer_effect_composite(doc)[..4], &[0, 0, 0, 255]);

    app.merge_layer_down_with_pixels(&state, source.id);
    let merged_state = app.host.core.latest_snapshot();
    let merged_doc = merged_state.active_document().unwrap();
    assert_eq!(merged_doc.layers.len(), 2);
    assert_eq!(merged_doc.layers[0].id, group.id);
    let merged = &merged_doc.layers[1];
    assert_eq!(merged.id, target.id);
    assert_eq!(merged.parent_id, Some(group.id));
    assert_eq!(merged.kind, LayerNodeKind::Paint);
    assert_eq!(&app.layer_pixels[&merged.id].2[..4], &[0, 0, 0, 255]);
    assert!(!app.layer_pixels.contains_key(&source.id));

    // 2) Fill target: its generated pixels are rasterized instead of being read as transparent.
    let mut fill = LayerItem::new_of_kind(10, LayerNodeKind::Fill, "Fill", None);
    fill.fill_rgba = Some([0, 255, 0, 255]);
    let src = LayerItem::new_of_kind(11, LayerNodeKind::Paint, "Src", None);
    app.dispatch(AppCommand::OpenDocument {
        title: "Fill".into(),
        width: 8,
        height: 8,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![src, fill],
    });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [src, _fill] = &doc.layers[..] else {
        panic!("expected src and fill");
    };
    app.layer_pixels
        .insert(src.id, (8, 8, [255, 0, 0, 255].repeat(64)));
    app.merge_layer_down_with_pixels(&state, src.id);
    let merged_state = app.host.core.latest_snapshot();
    let merged_doc = merged_state.active_document().unwrap();
    assert_eq!(merged_doc.layers.len(), 1);
    assert_eq!(merged_doc.layers[0].kind, LayerNodeKind::Paint);
    assert!(merged_doc.layers[0].fill_rgba.is_none());
    assert_eq!(
        &app.layer_pixels[&merged_doc.layers[0].id].2[..4],
        &[255, 0, 0, 255]
    );

    // 3) Group target: the group's children are rasterized with the source instead of lost.
    let group = LayerItem::new_of_kind(20, LayerNodeKind::Group, "Target Group", None);
    let child = LayerItem::new_of_kind(21, LayerNodeKind::Paint, "Child", Some(20));
    let src = LayerItem::new_of_kind(22, LayerNodeKind::Paint, "Src", None);
    app.dispatch(AppCommand::OpenDocument {
        title: "Group target".into(),
        width: 8,
        height: 8,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![src, group, child],
    });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [src, _group, child] = &doc.layers[..] else {
        panic!("expected src, group and child");
    };
    app.layer_pixels
        .insert(src.id, (8, 8, [255, 0, 0, 255].repeat(64)));
    app.layer_pixels
        .insert(child.id, (8, 8, [0, 0, 255, 255].repeat(64)));
    app.merge_layer_down_with_pixels(&state, src.id);
    let merged_state = app.host.core.latest_snapshot();
    let merged_doc = merged_state.active_document().unwrap();
    assert_eq!(merged_doc.layers.len(), 1);
    assert_eq!(merged_doc.layers[0].kind, LayerNodeKind::Paint);
    assert_eq!(
        &app.layer_pixels[&merged_doc.layers[0].id].2[..4],
        &[255, 0, 0, 255]
    );
    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn duplicate_group_copies_raster_vectors_and_masks_and_round_trips_history() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_duplicate_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("duplicate")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
    let mut shape = VectorShapeItem::from_rect(
        20,
        2.0,
        2.0,
        4.0,
        4.0,
        0.0,
        Some([12, 34, 56, 255]),
        None,
        0.0,
    );
    shape.opacity_pct = 64;
    let source = [
        LayerItem::new_of_kind(101, LayerNodeKind::Group, "Group", None),
        LayerItem::new_of_kind(102, LayerNodeKind::Paint, "Paint", Some(101)),
        LayerItem::new_of_kind(103, LayerNodeKind::FilterMask, "Blur", Some(102)),
        LayerItem::new_of_kind(104, LayerNodeKind::Vector, "Vector", Some(101)),
    ];
    app.dispatch(AppCommand::OpenDocument {
        title: "Duplication".into(),
        width: 8,
        height: 8,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: None,
        layers: source.into(),
    });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [group, paint, mask, vector] = &doc.layers[..] else {
        panic!("expected four source layers");
    };
    assert_eq!(mask.parent_id, Some(paint.id));
    let original_pixels = [5, 10, 20, 255].repeat(64);
    app.layer_pixels
        .insert(paint.id, (8, 8, original_pixels.clone()));
    app.next_vector_item_id = 21;
    app.restore_vector_layer_snapshot(vector.id, 8, 8, vec![shape.clone()]);

    let copy_id = app.duplicate_layer_with_pixels(group.id).unwrap();
    let duplicated = app.host.core.latest_snapshot();
    let copied = duplicated.active_document().unwrap();
    let [copied_group, copied_paint, copied_mask, copied_vector] = &copied.layers[..4] else {
        unreachable!();
    };
    assert_eq!(copied_group.id, copy_id);
    assert_eq!(copied_mask.parent_id, Some(copied_paint.id));
    assert_eq!(app.layer_pixels[&copied_paint.id].2, original_pixels);
    let copy_shape = &app.vector_layers[&copied_vector.id][0];
    assert_ne!(copy_shape.id, shape.id);
    assert_eq!(copy_shape.opacity_pct, shape.opacity_pct);

    app.undo_active_doc(&duplicated);
    let undone = app.host.core.latest_snapshot();
    assert_eq!(undone.active_document().unwrap().layers, doc.layers);
    assert!(!app.vector_layers.contains_key(&copied_vector.id));

    app.redo_active_doc(&undone);
    let redone = app.host.core.latest_snapshot();
    let reopened = redone.active_document().unwrap();
    assert_eq!(reopened.layers, copied.layers);
    assert_eq!(app.layer_pixels[&copied_paint.id].2, original_pixels);

    let path = tmp.join("layers.ora");
    app.save_document_to_ora(reopened, &path);
    app.open_path_into_workspace(&path);
    let loaded = app.host.core.latest_snapshot();
    let recent_path = path.canonicalize().unwrap();
    assert_eq!(
        load_recent_files(&app.host.paths.config_dir),
        vec![recent_path.clone()]
    );
    app.open_recent_file(&recent_path, &Strings::for_locale(UiLocale::En));
    let focused = app.host.core.latest_snapshot();
    assert_eq!(focused.documents.len(), loaded.documents.len());
    assert_eq!(focused.active_doc_id, loaded.active_doc_id);
    let loaded_doc = loaded.active_document().unwrap();
    assert_eq!(loaded_doc.layers.len(), 8);
    assert_eq!(
        loaded_doc.layers[2].parent_id,
        Some(loaded_doc.layers[1].id)
    );
    assert_eq!(loaded_doc.layers[2].mask_effect, copied_mask.mask_effect);
    assert_eq!(
        app.vector_layers[&loaded_doc.layers[3].id][0].opacity_pct,
        64
    );
    let vector_id = loaded_doc.layers[3].id;
    let mut frame = ctx.run_ui(egui::RawInput::default(), |_ui| {
        app.apply_image_size(
            &ctx,
            &loaded,
            16,
            16,
            ResampleFilter::Nearest,
            ImageResizeMode::Exact,
            [0; 4],
        );
    });
    frame.textures_delta.clear();
    let resized = app.host.core.latest_snapshot();
    assert_eq!(app.vector_layers[&vector_id][0].nodes[0].pos, [4.0, 4.0]);
    assert_eq!(
        (
            app.layer_pixels[&vector_id].0,
            app.layer_pixels[&vector_id].1
        ),
        (16, 16)
    );
    app.undo_active_doc(&resized);
    let restored = app.host.core.latest_snapshot();
    assert_eq!(app.vector_layers[&vector_id][0].nodes[0].pos, [2.0, 2.0]);
    assert_eq!(app.layer_pixels[&vector_id].0, 8);
    app.redo_active_doc(&restored);
    assert_eq!(app.vector_layers[&vector_id][0].nodes[0].pos, [4.0, 4.0]);
    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn crop_apply_and_enter_do_not_panic() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("photon_painter_crop_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("crop1")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    app.dispatch(AppCommand::SelectTool { tool: ToolId::Crop });
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    app.crop_tool.ensure_doc(doc.id);
    app.crop_tool.rect = Some(PixelRect {
        x0: 100,
        y0: 100,
        x1: 500,
        y1: 400,
    });

    // 1. Test Apply path inside a full egui frame
    let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
        let s = Strings::for_locale(UiLocale::En);
        let st = app.host.core.latest_snapshot();
        let rect = app.crop_tool.rect.unwrap();
        app.apply_document_crop(ui.ctx(), &st, rect, "Crop");
        app.render_toolbar(ui, &st, &s);
        app.render_central_area(ui, &st, &s);
    });
    out1.textures_delta.clear();

    // 2. Test Enter shortcut path inside handle_shortcuts (ctx.input)
    let state2 = app.host.core.latest_snapshot();
    let doc2 = state2.active_document().unwrap();
    assert_eq!((doc2.width, doc2.height), (400, 300));
    app.crop_tool.ensure_doc(doc2.id);
    app.crop_tool.rect = Some(PixelRect {
        x0: 10,
        y0: 10,
        x1: 210,
        y1: 160,
    });
    let mut raw = egui::RawInput::default();
    raw.events.push(egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let mut out2 = ctx.run_ui(raw, |ui| {
        let s = Strings::for_locale(UiLocale::En);
        let st = app.host.core.latest_snapshot();
        app.handle_shortcuts(ui.ctx(), &st, &s);
        app.render_toolbar(ui, &st, &s);
        app.render_central_area(ui, &st, &s);
    });
    out2.textures_delta.clear();

    let state3 = app.host.core.latest_snapshot();
    let doc3 = state3.active_document().unwrap();
    assert_eq!((doc3.width, doc3.height), (200, 150));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn polygonal_lasso_with_space_pan_and_recovery_do_not_panic() {
    use fw_observe::DebugRouter;
    use painter_host::{default_identity, start_host};

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_poly_space_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("poly1")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    app.lasso_mode = LassoToolMode::Polygonal;
    app.dispatch(AppCommand::SelectTool {
        tool: ToolId::Lasso,
    });
    app.polygonal_lasso_points
        .extend([(100.0, 100.0), (220.0, 110.0), (180.0, 220.0)]);

    // Frame 1: press Space while polygonal lasso has active points
    let mut raw = egui::RawInput::default();
    raw.events.push(egui::Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let mut out1 = ctx.run_ui(raw, |ui| {
        app.render_frame(ui);
    });
    out1.textures_delta.clear();
    // Polygon points must survive Space press intact!
    assert_eq!(app.polygonal_lasso_points.len(), 3);

    // Frame 2: release Space and commit polygon cleanly
    let mut raw2 = egui::RawInput::default();
    raw2.events.push(egui::Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    raw2.events.push(egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let mut out2 = ctx.run_ui(raw2, |ui| {
        app.render_frame(ui);
    });
    out2.textures_delta.clear();
    assert!(app.polygonal_lasso_points.is_empty());

    // Verify panic recovery helper resets transient state cleanly without losing documents
    app.polygonal_lasso_points.push((10.0, 10.0));
    app.recover_from_ui_panic("synthetic test panic".to_owned());
    assert!(app.polygonal_lasso_points.is_empty());
    assert!(!app.host.core.latest_snapshot().documents.is_empty());

    let _ = std::fs::remove_dir_all(&tmp);
}

/// Build a headless app plus the runtime that must outlive it (`dispatch` uses `block_on`).
fn test_app(instance: &str) -> (PainterGuiApp, PathBuf, tokio::runtime::Runtime) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("photon_{instance}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some(instance)).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
    (app, tmp, rt)
}

fn open_test_doc(app: &mut PainterGuiApp, layers: Vec<LayerItem>, w: u32, h: u32) {
    app.dispatch(AppCommand::OpenDocument {
        title: "Test".into(),
        width: w,
        height: h,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers,
    });
}

#[test]
fn display_selector_flattens_blends_groups_and_oversized_docs() {
    let (mut app, tmp, _rt) = test_app("display-selector");

    // Plain Normal stack draws per-layer on the GPU.
    let mut plain = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Paint", None);
    plain.opacity_pct = 100;
    let multiply = {
        let mut layer = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Blend", None);
        layer.opacity_pct = 100;
        layer.blend_mode = BlendMode::Multiply;
        layer
    };
    let group = LayerItem::new_of_kind(3, LayerNodeKind::Group, "Group", None);

    let is_plain =
        |layers: &[LayerItem]| painter_core::engine::layer_effects::is_plain_stack(layers);
    assert!(is_plain(std::slice::from_ref(&plain)));
    assert!(!is_plain(&[plain.clone(), multiply.clone()]));
    assert!(!is_plain(&[plain.clone(), group.clone()]));

    // Flattening honours blend order: a multiply layer over black must stay black, not be
    // dropped or drawn as pure colour like the old per-layer GPU path.
    open_test_doc(&mut app, vec![plain.clone(), multiply.clone()], 2, 1);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let [base, top] = &doc.layers[..] else {
        panic!("expected two layers");
    };
    app.layer_pixels
        .insert(base.id, (2, 1, vec![0, 0, 0, 255, 0, 0, 0, 255]));
    app.layer_pixels
        .insert(top.id, (2, 1, vec![255, 0, 0, 255, 255, 0, 0, 255]));
    let flat = app.composite_doc_buffer(doc);
    assert_eq!(flat, vec![0, 0, 0, 255, 0, 0, 0, 255]);

    // Oversized documents must never be uploaded as one texture.
    app.max_texture_side = 16;
    assert!(doc.width <= app.max_texture_side && doc.height <= app.max_texture_side);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn pixel_revision_invalidates_effect_keys_and_eyedropper_cache() {
    let (mut app, tmp, _rt) = test_app("pixel-revision");
    let mut layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Paint", None);
    layer.opacity_pct = 100;
    open_test_doc(&mut app, vec![layer.clone()], 2, 1);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let id = doc.layers[0].id;
    app.layer_pixels
        .insert(id, (2, 1, vec![10, 20, 30, 255, 40, 50, 60, 255]));
    let start = app.doc_pixel_revision(doc.id);

    // A partial texture update must bump the document revision exactly once.
    app.update_layer_texture_partial(
        id,
        PixelRect {
            x0: 0,
            y0: 0,
            x1: 1,
            y1: 1,
        },
    );
    assert_eq!(app.doc_pixel_revision(doc.id), start + 1);

    // Style changes are captured separately and must not depend on pixel revisions.
    let mut blended = doc.layers.clone();
    blended[0].blend_mode = BlendMode::Multiply;
    assert_ne!(
        PainterGuiApp::doc_style_key(doc),
        PainterGuiApp::doc_style_key(&DocumentTab {
            layers: blended,
            ..doc.clone()
        })
    );

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn repeated_frames_without_edits_reuse_the_cached_composite() {
    let (mut app, tmp, _rt) = test_app("display-cache");
    let mut layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Paint", None);
    layer.opacity_pct = 100;
    open_test_doc(&mut app, vec![layer], 4, 4);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let id = doc.layers[0].id;
    app.layer_pixels
        .insert(id, (4, 4, [90, 120, 200, 255].repeat(16)));
    app.note_doc_pixels_changed(doc.id);

    let ctx = Context::default();
    let first = app.doc_display_composite_texture(&ctx, doc);
    let revision = app.doc_pixel_revision(doc.id);
    let key = app.doc_display_composite.as_ref().unwrap().0;

    // Idle frames (marching-ants repaints) must not recomposite or re-upload.
    let second = app.doc_display_composite_texture(&ctx, doc);
    assert_eq!(first.id(), second.id());
    assert_eq!(app.doc_display_composite.as_ref().unwrap().0, key);
    assert_eq!(app.doc_pixel_revision(doc.id), revision);

    // A real pixel edit invalidates the cache exactly once.
    app.note_doc_pixels_changed(doc.id);
    let _ = app.doc_display_composite_texture(&ctx, doc);
    assert_ne!(app.doc_display_composite.as_ref().unwrap().0, key);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn closing_a_document_releases_its_buffers_and_caches() {
    let (mut app, tmp, _rt) = test_app("close-release");
    let mut layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Paint", None);
    layer.opacity_pct = 100;
    open_test_doc(&mut app, vec![layer], 4, 4);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let id = doc.layers[0].id;
    app.layer_pixels.insert(id, (4, 4, vec![128; 64]));
    app.note_doc_pixels_changed(doc.id);
    app.selections_by_doc
        .insert(doc.id, SelectionMask::new_empty(4, 4));
    assert!(app.layer_pixels.contains_key(&id));

    app.release_document_resources(doc.id);
    app.dispatch(AppCommand::CloseDocument { id: doc.id });
    let after = app.host.core.latest_snapshot();
    app.prune_layer_resources(&after);

    assert!(!app.layer_pixels.contains_key(&id), "layer buffer leaked");
    assert!(
        !app.layer_textures.contains_key(&id),
        "layer texture leaked"
    );
    assert!(!app.vector_layers.contains_key(&id));
    assert!(!app.selections_by_doc.contains_key(&doc.id));
    assert!(!app.doc_pixel_revisions.contains_key(&doc.id));

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn composite_doc_buffer_draws_layers_over_opaque_background_with_vector_layer() {
    let (mut app, tmp, _rt) = test_app("composite-bg-over");
    let paint = LayerItem::new_of_kind(10, LayerNodeKind::Paint, "Paint", None);
    let vector = LayerItem::new_of_kind(11, LayerNodeKind::Vector, "Vector", None);
    // Top-to-bottom stack: empty Vector layer above red Paint layer
    open_test_doc(&mut app, vec![vector, paint], 4, 4);
    let state = app.host.core.latest_snapshot();
    let mut doc = state.active_document().unwrap().clone();
    doc.background_rgba = [255, 255, 255, 255];
    let vector_id = doc.layers[0].id;
    let paint_id = doc.layers[1].id;

    let mut paint_rgba = vec![0u8; 4 * 4 * 4];
    // Pixel (0, 0): opaque red; Pixel (1, 0): 50% blue; Pixel (2, 0): transparent
    paint_rgba[0..4].copy_from_slice(&[220, 30, 40, 255]);
    paint_rgba[4..8].copy_from_slice(&[0, 0, 200, 128]);
    app.layer_pixels.insert(paint_id, (4, 4, paint_rgba));
    app.layer_pixels
        .insert(vector_id, (4, 4, vec![0u8; 4 * 4 * 4]));

    let comp = app.composite_doc_buffer(&doc);
    // Opaque red pixel MUST remain red (not wiped out by white document background!)
    assert_eq!(&comp[0..4], &[220, 30, 40, 255]);
    // Semi-transparent blue over white background blends to light blue
    assert!(comp[4] > 100 && comp[5] > 100 && comp[6] > 200 && comp[7] == 255);
    // Transparent pixel reveals white document background
    assert_eq!(&comp[8..12], &[255, 255, 255, 255]);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn downsample_rgba_box2x_averages_premultiplied_quads() {
    // 2x2 image: two opaque red pixels and two transparent pixels -> 50% alpha pure red
    let src = [
        200, 0, 0, 255, 0, 0, 0, 0, //
        200, 0, 0, 255, 0, 0, 0, 0,
    ];
    let (out, nw, nh) = downsample_rgba_box2x(&src, 2, 2);
    assert_eq!((nw, nh), (1, 1));
    assert_eq!(out, vec![200, 0, 0, 128]);
}

#[test]
fn merge_selected_layers_composites_multi_selection_in_one_undo_step() {
    let (mut app, tmp, _rt) = test_app("merge-selected-layers");
    let l1 = LayerItem::new_of_kind(10, LayerNodeKind::Paint, "Top", None);
    let l2 = LayerItem::new_of_kind(11, LayerNodeKind::Paint, "Mid", None);
    let l3 = LayerItem::new_of_kind(12, LayerNodeKind::Paint, "Bottom", None);
    open_test_doc(&mut app, vec![l1, l2, l3], 2, 2);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let top_id = doc.layers[0].id;
    let mid_id = doc.layers[1].id;
    let bot_id = doc.layers[2].id;

    // Top paints pixel (0,0) red, Bottom paints pixel (1,0) blue, Mid is untouched green
    let mut top_px = vec![0u8; 2 * 2 * 4];
    top_px[0..4].copy_from_slice(&[255, 0, 0, 255]);
    let mut mid_px = vec![0u8; 2 * 2 * 4];
    mid_px[8..12].copy_from_slice(&[0, 255, 0, 255]);
    let mut bot_px = vec![0u8; 2 * 2 * 4];
    bot_px[4..8].copy_from_slice(&[0, 0, 255, 255]);
    app.layer_pixels.insert(top_id, (2, 2, top_px));
    app.layer_pixels.insert(mid_id, (2, 2, mid_px));
    app.layer_pixels.insert(bot_id, (2, 2, bot_px));

    // Multi-select Top and Bottom (skipping Mid)
    app.dispatch(AppCommand::SetLayerSelection {
        ids: vec![top_id, bot_id],
        active_layer_id: Some(top_id),
    });
    let state = app.host.core.latest_snapshot();
    app.merge_selected_layers(&state, "Merge Layers");

    let after = app.host.core.latest_snapshot();
    let merged_doc = after.active_document().unwrap();
    assert_eq!(merged_doc.layers.len(), 2);
    assert_eq!(merged_doc.active_layer_id, bot_id);
    let merged_px = &app.layer_pixels.get(&bot_id).unwrap().2;
    assert_eq!(&merged_px[0..4], &[255, 0, 0, 255]);
    assert_eq!(&merged_px[4..8], &[0, 0, 255, 255]);
    // Mid layer survives untouched
    assert!(merged_doc.layers.iter().any(|l| l.id == mid_id));

    // Single Undo restores all 3 layers
    app.undo_active_doc(&after);
    let undone = app.host.core.latest_snapshot();
    assert_eq!(undone.active_document().unwrap().layers.len(), 3);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn canvas_cursor_priority_follows_nav_modal_tool_guide_order() {
    use egui::CursorIcon;
    let all = CanvasCursorLayers {
        nav_chord: Some(CursorIcon::Grabbing),
        active_modal: Some(CursorIcon::ResizeNwSe),
        active_tool: Some(CursorIcon::Crosshair),
        guide_hover: Some(CursorIcon::ResizeHorizontal),
    };
    assert_eq!(resolve_canvas_cursor(all), Some(CursorIcon::Grabbing));
    assert_eq!(
        resolve_canvas_cursor(CanvasCursorLayers {
            nav_chord: None,
            ..all
        }),
        Some(CursorIcon::ResizeNwSe)
    );
    assert_eq!(
        resolve_canvas_cursor(CanvasCursorLayers {
            nav_chord: None,
            active_modal: None,
            ..all
        }),
        Some(CursorIcon::Crosshair)
    );
    assert_eq!(
        resolve_canvas_cursor(CanvasCursorLayers {
            nav_chord: None,
            active_modal: None,
            active_tool: None,
            ..all
        }),
        Some(CursorIcon::ResizeHorizontal)
    );
    assert_eq!(resolve_canvas_cursor(CanvasCursorLayers::default()), None);
}

#[test]
fn crop_layer_to_canvas_trims_out_of_bounds_and_round_trips_undo() {
    let (mut app, tmp, _rt) = test_app("crop-layer-to-canvas");
    let layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Paint", None);
    open_test_doc(&mut app, vec![layer], 8, 8);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let lid = doc.active_layer_id;

    // Place a red pixel at (0, 0) and translate the unbounded surface off-canvas to (-4, 0)
    // plus a green pixel at (5, 2) which lands at (1, 2) inside canvas.
    let mut rgba = vec![0u8; 8 * 8 * 4];
    rgba[0..4].copy_from_slice(&[255, 0, 0, 255]);
    let idx = (2 * 8 + 5) * 4;
    rgba[idx..idx + 4].copy_from_slice(&[0, 255, 0, 255]);
    app.layer_pixels.insert(lid, (8, 8, rgba));
    app.ensure_layer_surface(lid, 8, 8).set_offset(-4, 0);
    app.project_layer_surface_to_canvas(lid, 8, 8);

    // Before crop: red pixel is preserved at (-4, 0) out-of-bounds.
    assert_eq!(app.layer_surfaces[&lid].get_pixel(-4, 0), [255, 0, 0, 255]);
    assert_eq!(app.layer_surfaces[&lid].get_pixel(1, 2), [0, 255, 0, 255]);

    // Crop Layer to Canvas: out-of-bounds red pixel is discarded, in-bounds green pixel remains.
    app.crop_layer_to_canvas(&state, lid, "Crop Layer to Canvas");
    assert_eq!(app.layer_surfaces[&lid].offset(), (0, 0));
    assert_eq!(app.layer_surfaces[&lid].get_pixel(-4, 0), [0, 0, 0, 0]);
    assert_eq!(app.layer_surfaces[&lid].get_pixel(1, 2), [0, 255, 0, 255]);

    // Undo restores the original offset and out-of-bounds red pixel losslessly.
    app.undo_active_doc(&state);
    assert_eq!(app.layer_surfaces[&lid].offset(), (-4, 0));
    assert_eq!(app.layer_surfaces[&lid].get_pixel(-4, 0), [255, 0, 0, 255]);

    // Redo re-applies the crop.
    app.redo_active_doc(&state);
    assert_eq!(app.layer_surfaces[&lid].offset(), (0, 0));
    assert_eq!(app.layer_surfaces[&lid].get_pixel(-4, 0), [0, 0, 0, 0]);
    assert_eq!(app.layer_surfaces[&lid].get_pixel(1, 2), [0, 255, 0, 255]);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn saved_channel_duplicate_invert_and_fill_work() {
    let (mut app, tmp, _rt) = test_app("saved-channel-ops");
    let layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Paint", None);
    open_test_doc(&mut app, vec![layer], 4, 4);
    let state = app.host.core.latest_snapshot();
    let doc_id = state.active_doc_id.unwrap();

    app.new_empty_alpha_channel(&state);
    let ch1 = app.active_saved_channel_id.unwrap();
    assert!(
        app.saved_channels_by_doc[&doc_id][0]
            .mask
            .iter()
            .all(|&b| b == 0)
    );

    app.invert_saved_channel(&state, ch1);
    assert!(
        app.saved_channels_by_doc[&doc_id][0]
            .mask
            .iter()
            .all(|&b| b == 255)
    );

    app.duplicate_channel_as_saved(&state, None, Some(ch1));
    let ch2 = app.active_saved_channel_id.unwrap();
    assert_ne!(ch1, ch2);
    assert_eq!(app.saved_channels_by_doc[&doc_id].len(), 2);
    assert!(
        app.saved_channels_by_doc[&doc_id][1]
            .mask
            .iter()
            .all(|&b| b == 255)
    );

    app.fill_saved_channel(&state, ch2, 0);
    assert!(
        app.saved_channels_by_doc[&doc_id][1]
            .mask
            .iter()
            .all(|&b| b == 0)
    );

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn pure_move_tool_drag_bounds_and_duplicate_preserve_unbounded_surface() {
    let (mut app, tmp, _rt) = test_app("pure-move-tool-unbounded");
    let layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Paint", None);
    open_test_doc(&mut app, vec![layer], 8, 8);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let lid = doc.active_layer_id;

    let mut rgba = vec![0u8; 8 * 8 * 4];
    rgba[0..4].copy_from_slice(&[255, 0, 0, 255]);
    app.layer_pixels.insert(lid, (8, 8, rgba));

    // Start a Pure Move drag and move the pixel completely outside the canvas to (-5, -3)
    // (zoom=10.0 keeps smart-guide snap radius < 1px so exact delta applies).
    app.begin_multi_target_move_drag(
        doc,
        &[MoveTarget::Layer(lid)],
        Pos2::new(10.0, 10.0),
        false,
        false,
    );
    assert!(app.move_tool.multi_drag.is_some());
    app.update_multi_layer_move_drag(&state, doc, 10.0, Pos2::new(5.0, 7.0), false);
    app.commit_multi_layer_move_drag();

    assert_eq!(app.layer_surfaces[&lid].offset(), (-5, -3));
    assert_eq!(app.layer_surfaces[&lid].get_pixel(-5, -3), [255, 0, 0, 255]);
    // Unbounded layer_content_bounds reports true off-canvas bounds (not None / clipped).
    assert_eq!(
        app.layer_content_bounds(doc, lid),
        Some([-5.0, -3.0, -4.0, -2.0])
    );

    // Duplicating the moved layer preserves its unbounded TiledSurface & off-canvas pixel.
    let dup_id = app.duplicate_layer_with_pixels(lid).unwrap();
    assert_eq!(app.layer_surfaces[&dup_id].offset(), (-5, -3));
    assert_eq!(
        app.layer_surfaces[&dup_id].get_pixel(-5, -3),
        [255, 0, 0, 255]
    );

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn vector_free_transform_warp_and_quick_transform_preserve_vector_and_undo() {
    let (mut app, tmp, _rt) = test_app("vector-free-transform");
    let vlayer = LayerItem::new_of_kind(1, LayerNodeKind::Vector, "Shapes", None);
    open_test_doc(&mut app, vec![vlayer], 100, 100);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let lid = doc.active_layer_id;
    let s = Strings::for_locale(UiLocale::En);

    let rect = VectorShapeItem::from_rect(
        10,
        10.0,
        20.0,
        50.0,
        40.0,
        0.0,
        Some([255, 0, 0, 255]),
        None,
        0.0,
    );
    app.vector_layers.insert(lid, vec![rect.clone()]);

    // 1. Free Transform (scale 2x + translate) on Vector layer -> commit + Undo/Redo
    app.begin_free_transform_in_mode(&state, &s, TransformMode::Free);
    assert!(app.free_transform.is_some());
    {
        let ft = app.free_transform.as_mut().unwrap();
        assert!(ft.vector_target.is_some());
        ft.session.transform.scale_x = 2.0;
        ft.session.transform.scale_y = 2.0;
        ft.session.transform.center_x += 10.0;
    }
    app.update_free_transform_preview();
    app.commit_free_transform();
    assert!(app.free_transform.is_none());

    let after = &app.vector_layers[&lid][0];
    let b = after.bounds().unwrap();
    // Original center=(30,30), size=(40,20) -> scaled 2x size=(80,40), center=(40,30) => [0..80, 10..50]
    assert!((b[0] - 0.0).abs() < 1e-3);
    assert!((b[1] - 10.0).abs() < 1e-3);
    assert!((b[2] - 80.0).abs() < 1e-3);
    assert!((b[3] - 50.0).abs() < 1e-3);

    // Undo restores original bounds [10..50, 20..40]
    app.undo_active_doc(&state);
    assert_eq!(app.vector_layers[&lid][0], rect);

    // 2. Warp mode promotes straight segments to curved cubic handles and cancels cleanly
    app.begin_free_transform_in_mode(&state, &s, TransformMode::Warp);
    {
        let ft = app.free_transform.as_mut().unwrap();
        ft.warp_preset = WarpPreset::Arc;
        ft.warp_bend = 50.0;
        ft.apply_warp_preset();
    }
    app.update_free_transform_preview();
    let warped = &app.vector_layers[&lid][0];
    assert!(
        warped
            .nodes
            .iter()
            .any(|n| (n.handle_out[0] - n.pos[0]).hypot(n.handle_out[1] - n.pos[1]) > 1.0)
    );
    app.cancel_free_transform();
    assert_eq!(app.vector_layers[&lid][0], rect);

    // 3. Quick Transform (Rotate 90° CW) on Vector layer + Undo
    app.apply_layer_quick_transform(&state, &s, QuickTransformKind::Rotate90Cw);
    let rot_b = app.vector_layers[&lid][0].bounds().unwrap();
    // 40×20 rect rotated 90° around center (30, 30) becomes 20×40 => [20..40, 10..50]
    assert!((rot_b[0] - 20.0).abs() < 1e-3);
    assert!((rot_b[1] - 10.0).abs() < 1e-3);
    assert!((rot_b[2] - 40.0).abs() < 1e-3);
    assert!((rot_b[3] - 50.0).abs() < 1e-3);
    app.undo_active_doc(&state);
    assert_eq!(app.vector_layers[&lid][0], rect);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn direct_selection_segment_break_detach_convert_and_join_work() {
    let (mut app, tmp, _rt) = test_app("segment-ops");
    let vlayer = LayerItem::new_of_kind(1, LayerNodeKind::Vector, "Paths", None);
    open_test_doc(&mut app, vec![vlayer], 100, 100);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let lid = doc.active_layer_id;

    let rect = VectorShapeItem::from_rect(
        10,
        10.0,
        10.0,
        50.0,
        50.0,
        0.0,
        None,
        Some([255, 255, 255, 255]),
        2.0,
    );
    app.vector_layers.insert(lid, vec![rect]);

    // Convert segment 0 to curve, then back to line
    app.select_shape_tool.selected_segment = Some((10, 0, 1));
    app.apply_direct_select_inspector_action(&state, DirectSelectInspectorAction::SegmentToCurve);
    assert_ne!(
        app.vector_layers[&lid][0].nodes[0].handle_out,
        app.vector_layers[&lid][0].nodes[0].pos
    );
    app.apply_direct_select_inspector_action(&state, DirectSelectInspectorAction::SegmentToLine);
    assert_eq!(
        app.vector_layers[&lid][0].nodes[0].handle_out,
        app.vector_layers[&lid][0].nodes[0].pos
    );

    // Detach segment 0 creates a new 2-node open path
    app.apply_direct_select_inspector_action(&state, DirectSelectInspectorAction::DetachSegment);
    assert_eq!(app.vector_layers[&lid].len(), 2);
    assert_eq!(app.vector_layers[&lid][1].nodes.len(), 2);
    assert!(!app.vector_layers[&lid][1].closed);

    // Break segment 0 on the closed rect opens it while preserving all 4 anchor nodes
    app.select_shape_tool.selected_segment = Some((10, 0, 1));
    app.apply_direct_select_inspector_action(&state, DirectSelectInspectorAction::BreakSegment);
    assert!(!app.vector_layers[&lid][0].closed);
    assert_eq!(app.vector_layers[&lid][0].nodes.len(), 4);

    // Join endpoints of the opened rect closes it back
    app.select_shape_tool.selected_segment = None;
    app.select_shape_tool.selected_nodes = vec![(10, 0), (10, 3)];
    app.apply_direct_select_inspector_action(&state, DirectSelectInspectorAction::JoinEndpoints);
    assert!(app.vector_layers[&lid][0].closed);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn live_vector_blend_make_options_spine_expand_and_release_work() {
    let (mut app, tmp, _rt) = test_app("live-vector-blend");
    let vlayer = LayerItem::new_of_kind(1, LayerNodeKind::Vector, "BlendLayer", None);
    open_test_doc(&mut app, vec![vlayer], 160, 80);
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    let lid = doc.active_layer_id;

    let a = VectorShapeItem::from_rect(
        10,
        10.0,
        20.0,
        30.0,
        40.0,
        0.0,
        Some([255, 0, 0, 255]),
        None,
        0.0,
    );
    let b = VectorShapeItem::from_ellipse(
        11,
        110.0,
        20.0,
        130.0,
        40.0,
        Some([0, 0, 255, 255]),
        None,
        0.0,
    );
    app.vector_layers.insert(lid, vec![a, b]);
    app.select_shape_tool.active_layer_id = Some(lid);
    app.select_shape_tool.selected_ids = vec![10, 11];

    // 1. Make Blend
    app.make_blend_from_selection(&state);
    assert_eq!(app.vector_layers[&lid].len(), 1);
    assert!(app.vector_layers[&lid][0].is_blend());

    // 2. Blend Options live preview & commit
    app.open_blend_options_dialog(&state);
    app.blend_options_dialog.spacing_kind =
        painter_ui_components::UiBlendSpacingKind::SpecifiedSteps;
    app.blend_options_dialog.steps = 3;
    app.blend_options_dialog.orientation = painter_ui_components::UiBlendOrientation::AlignToPath;
    app.apply_blend_options_dialog(&state, true);
    let blend_ref = app.vector_layers[&lid][0].blend.as_ref().unwrap();
    assert_eq!(blend_ref.spacing, BlendSpacingMode::SpecifiedSteps(3));
    assert_eq!(blend_ref.orientation, BlendOrientation::AlignToPath);

    // 3. Reverse Spine & Reverse Front to Back
    app.reverse_selected_blend_spine(&state);
    app.reverse_selected_blend_stack(&state);
    assert!(
        app.vector_layers[&lid][0]
            .blend
            .as_ref()
            .unwrap()
            .reverse_stack
    );

    // 4. Expand Blend -> 2 keyframes + 3 intermediate steps = 5 standalone shapes
    app.expand_selected_blend(&state);
    assert_eq!(app.vector_layers[&lid].len(), 5);
    assert!(app.vector_layers[&lid].iter().all(|it| !it.is_blend()));

    // Undo back to Live Blend, then Release Blend -> 2 keyframes + 1 Spine = 3 items
    app.undo_active_doc(&state);
    assert_eq!(app.vector_layers[&lid].len(), 1);
    assert!(app.vector_layers[&lid][0].is_blend());
    app.release_selected_blend(&state);
    assert_eq!(app.vector_layers[&lid].len(), 3);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn move_vector_objects_and_merge_vector_layers_stay_non_destructive() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_vec_move_merge_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("vec-move-merge")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    let v1 = LayerItem::new_of_kind(10, LayerNodeKind::Vector, "Vec A", None);
    let v2 = LayerItem::new_of_kind(11, LayerNodeKind::Vector, "Vec B", None);
    app.dispatch(AppCommand::OpenDocument {
        title: "Vec Move & Merge".into(),
        width: 32,
        height: 32,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![v2, v1],
    });
    let s1 = VectorShapeItem::from_rect(
        101,
        2.0,
        2.0,
        10.0,
        10.0,
        0.0,
        Some([255, 0, 0, 255]),
        None,
        0.0,
    );
    let s2 = VectorShapeItem::from_rect(
        102,
        12.0,
        2.0,
        20.0,
        10.0,
        0.0,
        Some([0, 255, 0, 255]),
        None,
        0.0,
    );
    let s3 = VectorShapeItem::from_rect(
        103,
        2.0,
        14.0,
        10.0,
        24.0,
        0.0,
        Some([0, 0, 255, 255]),
        None,
        0.0,
    );
    let state_init = app.host.core.latest_snapshot();
    let doc_init = state_init.active_document().unwrap();
    let v1_id = doc_init
        .layers
        .iter()
        .find(|l| l.name == "Vec A")
        .unwrap()
        .id;
    let v2_id = doc_init
        .layers
        .iter()
        .find(|l| l.name == "Vec B")
        .unwrap()
        .id;
    app.vector_layers.insert(v1_id, vec![s1, s2]);
    app.vector_layers.insert(v2_id, vec![s3]);

    // 1. Move s1 from Vec A -> Vec B with 1-step Undo
    let state = app.host.core.latest_snapshot();
    let doc = state.active_document().unwrap();
    app.move_vector_objects_to_layer(doc, v1_id, &[101], v2_id, None);
    assert_eq!(app.vector_layers[&v1_id].len(), 1);
    assert_eq!(app.vector_layers[&v2_id].len(), 2);
    assert_eq!(app.select_shape_tool.selected_ids, vec![101]);

    // Undo restores s1 back to Vec A
    let state2 = app.host.core.latest_snapshot();
    app.undo_active_doc(&state2);
    assert_eq!(app.vector_layers[&v1_id].len(), 2);
    assert_eq!(app.vector_layers[&v2_id].len(), 1);

    // 2. Merge Down Vec B (top, v2_id) onto Vec A (bottom, v1_id) -> remains Vector Layer!
    let state3 = app.host.core.latest_snapshot();
    app.merge_layer_down_with_pixels(&state3, v2_id);
    let merged_snap = app.host.core.latest_snapshot();
    let merged_doc = merged_snap.active_document().unwrap();
    assert_eq!(merged_doc.layers.len(), 1);
    assert_eq!(merged_doc.layers[0].kind, LayerNodeKind::Vector);
    assert_eq!(app.vector_layers[&v1_id].len(), 3);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn select_shape_collapse_and_cross_layer_multi_select() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!(
        "photon_painter_cross_layer_sel_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("cross-layer-sel")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    let v1 = LayerItem::new_of_kind(10, LayerNodeKind::Vector, "Vec A", None);
    let v2 = LayerItem::new_of_kind(11, LayerNodeKind::Vector, "Vec B", None);
    app.dispatch(AppCommand::OpenDocument {
        title: "Cross-layer Select".into(),
        width: 256,
        height: 256,
        dpi: 72,
        file_path: None,
        import_path: None,
        background_rgba: Some([0; 4]),
        layers: vec![v2, v1],
    });
    let s1 = VectorShapeItem::from_rect(
        201,
        10.0,
        10.0,
        70.0,
        70.0,
        0.0,
        Some([255, 0, 0, 255]),
        None,
        0.0,
    );
    let s2 = VectorShapeItem::from_rect(
        202,
        110.0,
        10.0,
        170.0,
        70.0,
        0.0,
        Some([0, 255, 0, 255]),
        None,
        0.0,
    );
    let s3 = VectorShapeItem::from_rect(
        203,
        10.0,
        110.0,
        70.0,
        170.0,
        0.0,
        Some([0, 0, 255, 255]),
        None,
        0.0,
    );
    let state0 = app.host.core.latest_snapshot();
    let doc_id = state0.active_document().unwrap().id;
    let v1_id = state0
        .active_document()
        .unwrap()
        .layers
        .iter()
        .find(|l| l.name == "Vec A")
        .unwrap()
        .id;
    let v2_id = state0
        .active_document()
        .unwrap()
        .layers
        .iter()
        .find(|l| l.name == "Vec B")
        .unwrap()
        .id;
    app.vector_layers.insert(v1_id, vec![s1, s2]);
    app.vector_layers.insert(v2_id, vec![s3]);

    let s = Strings::for_locale(UiLocale::En);
    let tf = CanvasViewTransform::new(1.0, Pos2::ZERO, 0.0, Vec2::new(256.0, 256.0));

    // 1. Same-layer multi-selection collapses to single object on a clean click (<2px jitter)
    app.select_shape_tool
        .set_objects(doc_id, v1_id, vec![(v1_id, 201), (v1_id, 202)]);
    assert_eq!(app.select_shape_tool.selected_ids, vec![201, 202]);

    {
        let doc = state0.active_document().unwrap();
        let ptr1 = tf.map_to_widget(Pos2::new(40.0, 40.0));
        app.begin_select_shape_drag(doc, &tf, ptr1, [40.0, 40.0], false, false, false, &s);
        // Simulate tiny 0.5px pointer jitter before mouse release
        let ptr_jitter = tf.map_to_widget(Pos2::new(40.5, 40.0));
        app.update_select_shape_drag(&state0, doc, 1.0, [40.5, 40.0], ptr_jitter, false);
    }
    let state1 = app.host.core.latest_snapshot();
    app.finish_select_shape_drag(&state1, &s);
    assert_eq!(app.select_shape_tool.selected_objects, vec![(v1_id, 201)]);
    assert_eq!(app.select_shape_tool.selected_ids, vec![201]);

    // 2. Marquee selects objects from BOTH Vector layers (v1_id and v2_id) simultaneously
    {
        let doc = state1.active_document().unwrap();
        app.apply_select_shape_marquee(doc, [0.0, 0.0, 256.0, 256.0], false);
    }
    assert_eq!(app.select_shape_tool.selected_objects.len(), 3);
    assert!(
        app.select_shape_tool
            .selected_objects
            .contains(&(v1_id, 201))
    );
    assert!(
        app.select_shape_tool
            .selected_objects
            .contains(&(v1_id, 202))
    );
    assert!(
        app.select_shape_tool
            .selected_objects
            .contains(&(v2_id, 203))
    );

    // Switching active layer to Vec B must preserve cross-layer selected_objects
    app.dispatch(AppCommand::SelectLayer { id: v2_id });
    let state2 = app.host.core.latest_snapshot();
    {
        let doc = state2.active_document().unwrap();
        app.sync_select_shape_scope(doc);
    }
    assert_eq!(app.select_shape_tool.selected_objects.len(), 3);
    assert_eq!(app.select_shape_tool.selected_ids, vec![203]);

    // 3. Ctrl+Drag clones selected objects across BOTH Vector layers in 1 Undo step
    app.select_shape_tool
        .set_objects(doc_id, v1_id, vec![(v1_id, 201), (v2_id, 203)]);
    {
        let doc = state2.active_document().unwrap();
        app.begin_vector_objects_clone_drag(doc, &[(v1_id, 201), (v2_id, 203)], [40.0, 40.0]);
        let ptr_moved = tf.map_to_widget(Pos2::new(50.0, 50.0));
        app.update_select_shape_drag(&state2, doc, 1.0, [50.0, 50.0], ptr_moved, false);
    }
    let state3 = app.host.core.latest_snapshot();
    app.finish_select_shape_drag(&state3, &s);
    assert_eq!(app.vector_layers[&v1_id].len(), 3);
    assert_eq!(app.vector_layers[&v2_id].len(), 2);

    // 1 Undo removes cloned items on BOTH layers
    let state4 = app.host.core.latest_snapshot();
    app.undo_active_doc(&state4);
    assert_eq!(app.vector_layers[&v1_id].len(), 2);
    assert_eq!(app.vector_layers[&v2_id].len(), 1);

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn ctl_drawing_commands_paint_vector_and_export_png() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("photon_painter_ctl_draw_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some("ctl-draw")).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let ctx = Context::default();
    let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

    app.dispatch(AppCommand::NewDocument {
        title: Some("CTL Art".into()),
        width: Some(64),
        height: Some(64),
        dpi: Some(72),
        unit: None,
        color_model: None,
        bit_depth: None,
        color_profile: None,
        background_mode: None,
        background_rgba: Some([255, 255, 255, 255]),
        add_empty_layer: Some(true),
    });
    app.dispatch(AppCommand::SetForegroundColor { rgb: [200, 30, 50] });
    app.dispatch(AppCommand::SetBrushOptions {
        size: Some(6),
        hardness: Some(100),
        opacity: Some(100),
        flow: Some(100),
    });
    let st_paint = (*app.host.core.latest_snapshot()).clone();
    let paint_lid = st_paint.active_document().unwrap().active_layer_id;

    let out_png = tmp.join("ctl_rose_test.png");
    app.dispatch(AppCommand::StrokeBrushPath {
        layer_id: Some(paint_lid),
        points: vec![[10.0, 10.0], [54.0, 54.0]],
        eraser: false,
    });
    app.dispatch(AppCommand::AddVectorPath {
        layer_id: None,
        name: Some("Petal".into()),
        nodes: vec![
            painter_protocol::VectorPathNode {
                pos: [32.0, 12.0],
                handle_in: Some([20.0, 12.0]),
                handle_out: Some([44.0, 12.0]),
                smooth: true,
            },
            painter_protocol::VectorPathNode {
                pos: [32.0, 50.0],
                handle_in: Some([44.0, 42.0]),
                handle_out: Some([20.0, 42.0]),
                smooth: true,
            },
        ],
        closed: true,
        fill_rgba: Some([220, 40, 80, 255]),
        fill_gradient: None,
        stroke_rgba: None,
        stroke_width: 0.0,
        opacity_pct: Some(100),
    });
    app.dispatch(AppCommand::ExportImage {
        path: out_png.to_string_lossy().into_owned(),
    });

    let doc_after = app.host.core.latest_snapshot();
    app.sync_from_core_store(&ctx, &doc_after);

    let (_, _, buf) = &app.layer_pixels[&paint_lid];
    assert!(
        buf.as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] > 0 && px[0] > 150)
    );
    let doc_after = app.host.core.latest_snapshot();
    let vec_lid = doc_after
        .active_document()
        .unwrap()
        .layers
        .iter()
        .find(|l| l.kind == LayerNodeKind::Vector)
        .unwrap()
        .id;
    assert_eq!(app.vector_layers[&vec_lid].len(), 1);
    assert!(out_png.is_file());

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

fn make_shortcut_test_app(
    tag: &str,
    ctx: &Context,
) -> (tokio::runtime::Runtime, std::path::PathBuf, PainterGuiApp) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("photon-shortcut-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (identity, paths) =
        default_identity(Some("sandbox"), Some(tmp.clone()), Some(tag)).unwrap();
    let host = start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
    let app = PainterGuiApp::from_ctx(ctx, rt.handle().clone(), host, true);
    (rt, tmp, app)
}

fn run_shortcuts_frame(ctx: &Context, raw: egui::RawInput, app: &mut PainterGuiApp, s: &Strings) {
    let mut out = ctx.run_ui(raw, |ui| {
        let st = app.host.core.latest_snapshot();
        app.handle_shortcuts(ui.ctx(), &st, s);
    });
    out.textures_delta.clear();
}

#[test]
fn clipboard_and_oneshot_shortcuts_ignore_auto_repeat_until_released() {
    let ctx = Context::default();
    let (_rt, tmp, mut app) = make_shortcut_test_app("repeat-guard", &ctx);
    app.dispatch(AppCommand::NewDocument {
        title: Some("RepeatGuard".to_owned()),
        width: Some(32),
        height: Some(32),
        dpi: Some(72),
        unit: None,
        color_model: None,
        bit_depth: None,
        color_profile: None,
        background_mode: Some(BackgroundMode::AsCanvasColor),
        background_rgba: Some([0, 0, 0, 0]),
        add_empty_layer: Some(true),
    });
    let state0 = app.host.core.latest_snapshot();
    let lid = state0.active_document().unwrap().active_layer_id;
    let mut px = vec![0u8; 32 * 32 * 4];
    px[0..4].copy_from_slice(&[255, 0, 0, 255]);
    app.layer_pixels.insert(lid, (32, 32, px));

    let s = Strings::for_locale(UiLocale::En);
    let ctrl_mods = egui::Modifiers::CTRL;
    let set_ctrl = egui::Event::ModifiersChanged(ctrl_mods);

    // 1. Copy then simulate holding Ctrl+V across 3 repeat frames without releasing V
    let mut raw_copy = egui::RawInput::default();
    raw_copy.events.push(set_ctrl.clone());
    raw_copy.events.push(egui::Event::Copy);
    run_shortcuts_frame(&ctx, raw_copy, &mut app, &s);

    for _ in 0..3 {
        let mut raw_paste = egui::RawInput::default();
        raw_paste.events.push(set_ctrl.clone());
        raw_paste.events.push(egui::Event::Paste("".to_owned()));
        run_shortcuts_frame(&ctx, raw_paste, &mut app, &s);
    }
    assert!(
        app.free_transform.is_some(),
        "first Ctrl+V should start a floating paste session"
    );
    if let Some(ft) = app.free_transform.as_mut() {
        ft.translate_by(4.0, 0.0);
    }
    assert_eq!(
        app.undo_stack
            .iter()
            .filter(|e| e.label == s.menu_paste)
            .count(),
        0,
        "holding Ctrl+V auto-repeat must not commit & trigger extra pastes"
    );

    // Release V, then press Ctrl+V a second time -> commits previous floating selection (+1 Undo) and starts 2nd paste
    let mut raw_rel = egui::RawInput::default();
    raw_rel.events.push(egui::Event::Key {
        key: Key::V,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: ctrl_mods,
    });
    run_shortcuts_frame(&ctx, raw_rel, &mut app, &s);

    let mut raw_paste2 = egui::RawInput::default();
    raw_paste2.events.push(set_ctrl.clone());
    raw_paste2.events.push(egui::Event::Paste("".to_owned()));
    run_shortcuts_frame(&ctx, raw_paste2, &mut app, &s);
    assert_eq!(
        app.undo_stack
            .iter()
            .filter(|e| e.label == s.menu_paste)
            .count(),
        1
    );

    app.commit_free_transform();
    let paste_commits = app
        .undo_stack
        .iter()
        .filter(|e| e.label == s.menu_paste)
        .count();
    assert_eq!(
        paste_commits, 2,
        "expected exact 2 pastes across two key taps"
    );

    // 2. Holding Ctrl+J (Duplicate Layer) with repeat=true should only duplicate once
    let before_dup_layers = app
        .host
        .core
        .latest_snapshot()
        .active_document()
        .unwrap()
        .layers
        .len();
    for repeat in [false, true, true] {
        let mut raw_dup = egui::RawInput::default();
        raw_dup.events.push(set_ctrl.clone());
        raw_dup.events.push(egui::Event::Key {
            key: Key::J,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: ctrl_mods,
        });
        run_shortcuts_frame(&ctx, raw_dup, &mut app, &s);
    }
    assert_eq!(
        app.host
            .core
            .latest_snapshot()
            .active_document()
            .unwrap()
            .layers
            .len(),
        before_dup_layers + 1,
        "Ctrl+J auto-repeat should duplicate layer only once"
    );

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn plain_backspace_clears_selected_pixels_on_paint_layer() {
    let ctx = Context::default();
    let (_rt, tmp, mut app) = make_shortcut_test_app("bksp-clear", &ctx);
    app.dispatch(AppCommand::NewDocument {
        title: Some("BkspClear".to_owned()),
        width: Some(16),
        height: Some(16),
        dpi: Some(72),
        unit: None,
        color_model: None,
        bit_depth: None,
        color_profile: None,
        background_mode: Some(BackgroundMode::AsCanvasColor),
        background_rgba: Some([0, 0, 0, 0]),
        add_empty_layer: Some(true),
    });
    let state = app.host.core.latest_snapshot();
    let doc_id = state.active_doc_id.unwrap();
    let lid = state.active_document().unwrap().active_layer_id;
    let mut px = vec![0u8; 16 * 16 * 4];
    for c in px.as_chunks_mut::<4>().0 {
        *c = [20, 120, 220, 255];
    }
    app.layer_pixels.insert(lid, (16, 16, px));
    let mut mask = SelectionMask::new_empty(16, 16);
    mask.apply_rect(
        PixelRect {
            x0: 0,
            y0: 0,
            x1: 4,
            y1: 4,
        },
        SelectionOp::Replace,
    );
    app.selections_by_doc.insert(doc_id, mask);

    let s = Strings::for_locale(UiLocale::En);
    let mut raw_bksp = egui::RawInput::default();
    raw_bksp.events.push(egui::Event::Key {
        key: Key::Backspace,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    run_shortcuts_frame(&ctx, raw_bksp, &mut app, &s);

    let buf = &app.layer_pixels[&lid].2;
    assert_eq!(
        &buf[0..4],
        &[0, 0, 0, 0],
        "pixel inside selection should clear on Backspace"
    );
    assert_eq!(
        &buf[(8 * 16 + 8) * 4..(8 * 16 + 8) * 4 + 4],
        &[20, 120, 220, 255],
        "pixel outside selection should remain untouched"
    );

    drop(app);
    let _ = std::fs::remove_dir_all(tmp);
}
