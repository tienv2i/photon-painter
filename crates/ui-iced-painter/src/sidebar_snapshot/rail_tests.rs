use super::{PainterState, PainterTool, RetouchState, build_tool_rail};

#[test]
fn rail_follows_krita_toolbox_order_and_active_flyout() {
    let mut ws = PainterState::default();
    ws.active_tool = PainterTool::VectorBrush;
    for two in [false, true] {
        ws.tool_rail_two_columns = two;
        let rail = build_tool_rail(&ws, &RetouchState::default(), &str::to_owned);
        assert_eq!(rail.two_columns, two);
        assert_eq!(rail.sections.iter().map(|s| s.slots.len()).collect::<Vec<_>>(), [4, 9, 3, 3, 3]);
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
                "lasso",
                "quick_select",
            ]
        );
        let brush = &rail.sections[1].slots[0];
        assert!(brush.active);
        assert_eq!(brush.group_items.len(), 2);
    }
}
