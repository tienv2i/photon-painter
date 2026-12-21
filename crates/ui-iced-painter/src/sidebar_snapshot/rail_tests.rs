use super::{CanvasControlScheme, PainterState, PainterTool, RetouchState, build_tool_rail};

#[test]
fn rail_preserves_order_and_active_flyout_across_schemes() {
    let mut ws = PainterState::default();
    ws.active_tool = PainterTool::VectorBrush;
    for scheme in [CanvasControlScheme::Krita, CanvasControlScheme::Photoshop, CanvasControlScheme::Hybrid] {
        for two in [false, true] {
            ws.tool_rail_two_columns = two;
            let rail = build_tool_rail(&ws, &RetouchState::default(), scheme, &str::to_owned);
            assert_eq!(rail.two_columns, two);
            assert_eq!(rail.sections.iter().map(|s| s.slots.len()).collect::<Vec<_>>(), [2, 5, 8, 4, 3]);
            let ids = rail
                .sections
                .iter()
                .flat_map(|s| &s.slots)
                .map(|slot| slot.active_item.id.as_str())
                .collect::<Vec<_>>();
            assert_eq!(
                ids,
                [
                    "move",
                    "move.free_transform",
                    "marquee_rect",
                    "lasso",
                    "quick_select",
                    "crop",
                    "eyedropper",
                    "spot_healing",
                    "vector_brush",
                    "clone_stamp",
                    "eraser",
                    "gradient",
                    "fill_bucket",
                    "blur",
                    "dodge",
                    "pen",
                    "type",
                    "path_select",
                    "shape",
                    "hand",
                    "rotate_view",
                    "zoom"
                ]
            );
            let brush = &rail.sections[2].slots[1];
            assert!(brush.active);
            assert_eq!(brush.group_items.len(), 2);
        }
    }
}
