use super::{PainterState, PainterTool, RetouchState, build_layers_panel, build_tool_rail};
use photon_painter_engine::{CommandInvocation, IconId, Locale, PainterDocumentSlot, Session, UiState};
use photon_painter_ui_kit::LayerRowKind;
use serde_json::json;

#[test]
fn rail_follows_krita_toolbox_order_and_active_flyout() {
    let mut ws = PainterState::default();
    ws.active_tool = PainterTool::VectorBrush;
    for two in [false, true] {
        ws.tool_rail_two_columns = two;
        let rail = build_tool_rail(&ws, &RetouchState::default(), &str::to_owned);
        assert_eq!(rail.two_columns, two);
        assert_eq!(rail.sections.iter().map(|s| s.slots.len()).collect::<Vec<_>>(), [4, 9, 3, 3, 10]);
        let ids =
            rail.sections.iter().flat_map(|s| &s.slots).map(|slot| slot.active_item.id.as_str()).collect::<Vec<_>>();
        assert_eq!(
            ids,
            [
                "path_select",
                "type",
                "pen",
                "shape",
                "vector_brush",
                "eraser",
                "fill_bucket",
                "gradient",
                "eyedropper",
                "clone_stamp",
                "spot_healing",
                "blur",
                "dodge",
                "move.free_transform",
                "move",
                "crop",
                "zoom",
                "hand",
                "rotate_view",
                "marquee_rect",
                "marquee_rect",
                "lasso",
                "lasso",
                "lasso",
                "quick_select",
                "quick_select",
                "quick_select",
                "quick_select",
                "selection_brush",
            ]
        );
        let sel_sub_modes: Vec<Option<&str>> =
            rail.sections[4].slots.iter().map(|s| s.active_item.sub_mode.as_deref()).collect();
        assert_eq!(
            sel_sub_modes,
            [
                Some("rect"),
                Some("ellipse"),
                Some("freehand"),
                Some("polygonal"),
                Some("magnetic"),
                Some("quick_select"),
                Some("magic_wand"),
                Some("similar_color"),
                Some("object_selection"),
                None,
            ]
        );
        let brush = &rail.sections[1].slots[0];
        assert!(brush.active);
        assert_eq!(brush.group_items.len(), 2);
    }
}

#[test]
fn collapsed_group_with_selected_child_is_not_marked_selected_and_counts_descendants() {
    let mut session = Session::painter();
    assert!(session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 128, "height": 128 }))).is_ok());
    let l2 = session
        .execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Layer 2" })))
        .ok()
        .and_then(|v| v.data["layer_id"].as_u64())
        .unwrap_or(0);
    let l3 = session
        .execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Layer 3" })))
        .ok()
        .and_then(|v| v.data["layer_id"].as_u64())
        .unwrap_or(0);
    assert!(
        session.execute(CommandInvocation::new("painter.layer.select", json!({ "id": l2, "mode": "replace" }))).is_ok()
    );
    assert!(
        session.execute(CommandInvocation::new("painter.layer.select", json!({ "id": l3, "mode": "toggle" }))).is_ok()
    );
    let gid = session
        .execute(CommandInvocation::new("painter.layer.group", json!({ "name": "G1" })))
        .ok()
        .and_then(|v| v.data["group_id"].as_u64())
        .unwrap_or(0);
    assert!(
        session.execute(CommandInvocation::new("painter.layer.select", json!({ "id": l3, "mode": "replace" }))).is_ok()
    );
    assert!(
        session
            .execute(CommandInvocation::new("painter.layer.setExpanded", json!({ "id": gid, "expanded": false })))
            .is_ok()
    );

    let doc = session.slot::<PainterDocumentSlot>().ok().and_then(|s| s.active_doc());
    let ws = session.slot::<PainterState>().ok();
    let ui = session.slot::<UiState>().ok();
    assert!(doc.is_some() && ws.is_some() && ui.is_some());
    if let (Some(doc), Some(ws), Some(ui)) = (doc, ws, ui) {
        let panel = build_layers_panel(Some(doc), ws, &|k| ui.i18n.tr(Locale::En, k));
        let group_row = panel.rows.iter().find(|r| r.id == gid);
        assert!(group_row.is_some());
        if let Some(g) = group_row {
            assert!(!g.selected, "collapsed group must not appear directly selected");
            assert!(!g.active, "collapsed group active flag must remain false");
            assert!(!g.is_primary);
            assert_eq!(g.selected_descendants, 1);
            assert_eq!(g.child_count, 2);
            assert_eq!(g.kind, LayerRowKind::Group);
            assert_eq!(g.kind_icon, IconId::Folder);
        }
    }
}

fn exec_ok(session: &mut Session, cmd: &str, args: serde_json::Value) -> serde_json::Value {
    let res = session.execute(CommandInvocation::new(cmd, args));
    assert!(res.is_ok(), "{cmd} failed: {res:?}");
    res.map(|o| o.data).unwrap_or_default()
}

#[test]
fn nested_hierarchy_populates_tree_guides_and_inherited_visibility_and_lock() {
    let mut session = Session::painter();
    let _ = exec_ok(&mut session, "painter.doc.new", json!({ "width": 128, "height": 128 }));
    let g1_out = exec_ok(&mut session, "painter.layer.addGroup", json!({ "name": "Outer" }));
    let g1 = g1_out["group_id"].as_u64().or_else(|| g1_out["layer_id"].as_u64()).unwrap_or(0);
    let g2_out = exec_ok(&mut session, "painter.layer.addGroup", json!({ "name": "Inner" }));
    let g2 = g2_out["group_id"].as_u64().or_else(|| g2_out["layer_id"].as_u64()).unwrap_or(0);
    let leaf_a =
        exec_ok(&mut session, "painter.layer.add", json!({ "name": "Leaf A" }))["layer_id"].as_u64().unwrap_or(0);
    let leaf_b =
        exec_ok(&mut session, "painter.layer.add", json!({ "name": "Leaf B" }))["layer_id"].as_u64().unwrap_or(0);
    let _ = exec_ok(&mut session, "painter.layer.reorder", json!({ "id": g2, "parent_id": g1 }));
    let _ = exec_ok(&mut session, "painter.layer.reorder", json!({ "id": leaf_a, "parent_id": g2 }));
    let _ = exec_ok(&mut session, "painter.layer.reorder", json!({ "id": leaf_b, "parent_id": g2 }));
    let _ = exec_ok(&mut session, "painter.layer.setVisibility", json!({ "id": g1, "visible": false }));
    let _ = exec_ok(&mut session, "painter.layer.toggleLock", json!({ "id": g2 }));

    let doc = session.slot::<PainterDocumentSlot>().ok().and_then(|s| s.active_doc());
    let ws = session.slot::<PainterState>().ok();
    let ui = session.slot::<UiState>().ok();
    if let (Some(doc), Some(ws), Some(ui)) = (doc, ws, ui) {
        let panel = build_layers_panel(Some(doc), ws, &|k| ui.i18n.tr(Locale::Vi, k));
        let row_g2 = panel.rows.iter().find(|r| r.id == g2);
        let row_a = panel.rows.iter().find(|r| r.id == leaf_a);
        let row_b = panel.rows.iter().find(|r| r.id == leaf_b);
        assert!(row_g2.is_some() && row_a.is_some() && row_b.is_some());
        if let (Some(rg2), Some(ra), Some(rb)) = (row_g2, row_a, row_b) {
            assert_eq!((rg2.parent_id, rg2.depth, rg2.is_last_sibling), (Some(g1), 1, true));
            assert!(!rg2.effective_visible && rg2.effective_locked);

            assert_eq!((rb.parent_id, rb.depth, rb.is_last_sibling), (Some(g2), 2, false));
            assert_eq!(rb.ancestor_continues, vec![false]);
            assert_eq!(rb.path_label, "Outer / Inner / Leaf B");
            assert!(!rb.effective_visible && rb.effective_locked);
            assert_eq!(rb.kind_label, "Điểm ảnh");

            assert_eq!((ra.parent_id, ra.depth, ra.is_last_sibling), (Some(g2), 2, true));
            assert_eq!(ra.ancestor_continues, vec![false]);
        }
    }
}
