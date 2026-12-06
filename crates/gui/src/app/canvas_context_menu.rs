//! Unified 5-Tier Canvas Context Menu (`right-click` on Canvas & Rulers).
//!
//! Priority stack (highest to lowest):
//! 1. Active Modal Session (`FreeTransform`, `SelectionTransform`, `Crop`, `GradientPreview`,
//!    `TextEdit`, `PenDraft`, `PolyLassoDraft`).
//! 2. Guides & Rulers (Guide hit-test works even when `guides_locked == true`).
//! 3. Paint & Retouch tools (`QuickBrush` popover: Size, Hardness, Opacity, Flow + Presets).
//! 4. Selection tools (`MarqueeRect`, `Lasso`, `MagicWand`).
//! 5. Layout, Vector & View (`Move`, `SelectShape`, `DirectSelection`, `Pen`, `Eyedropper`, `ViewNav`).

use super::*;
use painter_core::engine::{BooleanPathOp, cut_vector_path_at_node};
use painter_ui_components::{
    QuickBrushPresetItem, sharp_popup_frame, show_quick_brush_popover_contents,
};

#[derive(Debug, Clone)]
pub(crate) struct CanvasContextMenu {
    pub anchor_screen: Pos2,
    pub doc_id: u64,
    pub tool_at_open: ToolId,
    pub kind: CanvasContextMenuKind,
}

#[derive(Debug, Clone)]
pub(crate) enum CanvasContextMenuKind {
    // Tier 1: Active Modal Sessions
    FreeTransform,
    SelectionTransform,
    Crop,
    GradientPreview,
    TextEdit,
    PenDraft,
    PolyLassoDraft,

    // Tier 2: Guides & Rulers
    Guide {
        guide_id: u64,
        orientation: GuideOrientation,
        pos_px: f32,
    },
    Ruler {
        orientation: GuideOrientation,
    },

    // Tier 3: Paint & Retouch Quick Brush Popover
    QuickBrush,

    // Tier 4: Selection Tools
    Selection {
        has_selection: bool,
    },

    // Tier 5: Layout, Vector & View
    Move {
        hits: Vec<(MoveTarget, String)>,
    },
    SelectShape {
        hit_text_item: Option<u64>,
        selected_count: usize,
        has_two_closed: bool,
    },
    DirectSelectNode {
        item_idx: usize,
        node_idx: usize,
        can_delete: bool,
    },
    DirectSelectSegment {
        item_idx: usize,
        seg_idx: usize,
        is_closed: bool,
        click_doc: [f32; 2],
    },
    DirectSelectCorner {
        item_id: u64,
        corner_idx: usize,
        current_radius: f32,
    },
    Eyedropper {
        sampled_hex: String,
    },
    ViewNav,
}

impl PainterGuiApp {
    /// Open a Tier 2 Ruler context menu when the user right-clicks the top or left ruler.
    pub(super) fn open_ruler_context_menu(
        &mut self,
        doc_id: u64,
        active_tool: ToolId,
        anchor_screen: Pos2,
        orientation: GuideOrientation,
    ) {
        self.canvas_context_menu = Some(CanvasContextMenu {
            anchor_screen,
            doc_id,
            tool_at_open: active_tool,
            kind: CanvasContextMenuKind::Ruler { orientation },
        });
    }

    /// Evaluate the 5-tier priority stack on canvas `secondary_clicked()` and open the matching menu.
    pub(super) fn open_canvas_context_menu(
        &mut self,
        doc: &DocumentTab,
        state: &AppState,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: Pos2,
    ) {
        let kind = self.resolve_canvas_context_menu_kind(doc, state, tf, pointer, doc_pt);
        self.canvas_context_menu = Some(CanvasContextMenu {
            anchor_screen: pointer,
            doc_id: doc.id,
            tool_at_open: state.active_tool,
            kind,
        });
    }

    pub(super) fn resolve_canvas_context_menu_kind(
        &mut self,
        doc: &DocumentTab,
        state: &AppState,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: Pos2,
    ) -> CanvasContextMenuKind {
        // Tier 1: Active Modal Sessions
        if self.free_transform.is_some() {
            return CanvasContextMenuKind::FreeTransform;
        }
        if self.selection_transform.is_some() {
            return CanvasContextMenuKind::SelectionTransform;
        }
        if state.active_tool == ToolId::Crop && self.crop_tool.rect.is_some() {
            return CanvasContextMenuKind::Crop;
        }
        if self.gradient_tool.live_draft.is_some() {
            return CanvasContextMenuKind::GradientPreview;
        }
        if self.text_tool.editing_target.is_some() {
            return CanvasContextMenuKind::TextEdit;
        }
        if !self.pen_tool.draft_nodes.is_empty() {
            return CanvasContextMenuKind::PenDraft;
        }
        if !self.polygonal_lasso_points.is_empty() {
            return CanvasContextMenuKind::PolyLassoDraft;
        }

        // Tier 2: Guide hit-test (active even when guides_locked == true)
        if state.show_extras
            && state.show_guides
            && let Some((gid, orient)) = Self::hit_test_guide(doc, tf, pointer)
        {
            let pos_px = doc
                .guides
                .iter()
                .find(|g| g.id == gid)
                .map_or(0.0, |g| g.pos_px());
            return CanvasContextMenuKind::Guide {
                guide_id: gid,
                orientation: orient,
                pos_px,
            };
        }

        // Tier 3: Paint & Retouch tools -> Quick Brush Popover
        if matches!(
            state.active_tool,
            ToolId::Brush | ToolId::Eraser | ToolId::Clone | ToolId::Blur | ToolId::Dodge
        ) {
            return CanvasContextMenuKind::QuickBrush;
        }

        // Tier 4: Selection tools
        if matches!(
            state.active_tool,
            ToolId::MarqueeRect | ToolId::Lasso | ToolId::MagicWand
        ) {
            let has_selection = self.has_active_selection(doc.id);
            return CanvasContextMenuKind::Selection { has_selection };
        }

        // Tier 5: Layout, Vector & View
        match state.active_tool {
            ToolId::Move => {
                self.sync_move_tool_scope(doc);
                let hits = self.hit_test_move_targets_at(doc, tf, pointer, doc_pt);
                CanvasContextMenuKind::Move { hits }
            }
            ToolId::SelectShape => {
                self.sync_select_shape_scope(doc);
                if let Ok(lid) = self.check_vector_edit_target(doc)
                    && let Some(items) = self.vector_layers.get(&lid)
                {
                    if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                        match hit_test_direct_select(
                            tf,
                            items,
                            &self.select_shape_tool.selected_nodes,
                            pointer,
                        ) {
                            DirectSelectHoverTarget::CornerWidget(item_id, corner_idx) => {
                                let current_radius = items
                                    .iter()
                                    .find(|it| it.id == item_id)
                                    .and_then(|it| {
                                        it.live_corner_widgets()
                                            .into_iter()
                                            .find(|w| w.corner_idx == corner_idx)
                                    })
                                    .map_or(0.0, |w| w.current_radius);
                                return CanvasContextMenuKind::DirectSelectCorner {
                                    item_id,
                                    corner_idx,
                                    current_radius,
                                };
                            }
                            DirectSelectHoverTarget::Anchor(item_id, n_idx) => {
                                if let Some(i_idx) = items.iter().position(|it| it.id == item_id) {
                                    let can_delete = items[i_idx].nodes.len() > 2;
                                    self.select_shape_tool.selected_nodes = vec![(item_id, n_idx)];
                                    if !self.select_shape_tool.selected_ids.contains(&item_id) {
                                        self.select_shape_tool.selected_ids = vec![item_id];
                                    }
                                    return CanvasContextMenuKind::DirectSelectNode {
                                        item_idx: i_idx,
                                        node_idx: n_idx,
                                        can_delete,
                                    };
                                }
                            }
                            DirectSelectHoverTarget::Segment(item_id, seg_idx, next_idx) => {
                                if let Some(i_idx) = items.iter().position(|it| it.id == item_id) {
                                    let is_closed = items[i_idx].closed;
                                    self.select_shape_tool.selected_segment =
                                        Some((item_id, seg_idx, next_idx));
                                    self.select_shape_tool.selected_nodes =
                                        vec![(item_id, seg_idx), (item_id, next_idx)];
                                    if !self.select_shape_tool.selected_ids.contains(&item_id) {
                                        self.select_shape_tool.selected_ids = vec![item_id];
                                    }
                                    return CanvasContextMenuKind::DirectSelectSegment {
                                        item_idx: i_idx,
                                        seg_idx,
                                        is_closed,
                                        click_doc: [doc_pt.x, doc_pt.y],
                                    };
                                }
                            }
                            _ => {}
                        }
                    } else if let Some(hit_idx) = hit_test_vector_item(tf, items, pointer, 8.0) {
                        let hit_id = items[hit_idx].id;
                        if !self.select_shape_tool.selected_ids.contains(&hit_id) {
                            // Preserve multi-selection if right-clicking an already-selected item.
                            self.select_shape_tool.selected_ids = vec![hit_id];
                        }
                    }

                    let selected_count = self.select_shape_tool.selected_ids.len();
                    let closed_count = items
                        .iter()
                        .filter(|it| {
                            self.select_shape_tool.selected_ids.contains(&it.id)
                                && it.closed
                                && it.text.is_none()
                        })
                        .count();
                    let hit_text_item = items
                        .iter()
                        .find(|it| {
                            self.select_shape_tool.selected_ids.contains(&it.id)
                                && it.text.is_some()
                        })
                        .map(|it| it.id);
                    return CanvasContextMenuKind::SelectShape {
                        hit_text_item,
                        selected_count,
                        has_two_closed: closed_count >= 2,
                    };
                }
                CanvasContextMenuKind::ViewNav
            }
            ToolId::Pen => {
                if let Ok(lid) = self.check_vector_edit_target(doc)
                    && let Some(items) = self.vector_layers.get(&lid)
                {
                    let active_item_idx = if items.is_empty() {
                        None
                    } else {
                        Some(
                            self.pen_tool
                                .selected_item_idx
                                .filter(|&i| i < items.len())
                                .unwrap_or(items.len() - 1),
                        )
                    };
                    if let Some(i_idx) = active_item_idx
                        && let Some(item) = items.get(i_idx)
                        && let PenNodeDragTarget::Anchor(n_idx) =
                            hit_test_vector_node_or_handle(tf, item, pointer, 9.0)
                    {
                        self.pen_tool.selected_item_idx = Some(i_idx);
                        self.pen_tool.selected_node_idx = Some(n_idx);
                        return CanvasContextMenuKind::DirectSelectNode {
                            item_idx: i_idx,
                            node_idx: n_idx,
                            can_delete: item.nodes.len() > 2,
                        };
                    }
                }
                CanvasContextMenuKind::ViewNav
            }
            ToolId::Eyedropper => {
                let rgb = self
                    .sample_canvas_color(doc, doc_pt, false)
                    .unwrap_or(state.fg_color);
                CanvasContextMenuKind::Eyedropper {
                    sampled_hex: format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
                }
            }
            _ => CanvasContextMenuKind::ViewNav,
        }
    }

    /// Render the active unified Canvas Context Menu (if any) and handle auto-dismissal.
    pub(super) fn render_canvas_context_menu(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        just_opened_secondary: bool,
    ) {
        let Some(menu) = self.canvas_context_menu.clone() else {
            return;
        };
        // Auto-dismiss on doc switch, tool switch, or Escape.
        if menu.doc_id != doc.id
            || menu.tool_at_open != state.active_tool
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.canvas_context_menu = None;
            return;
        }

        let mut close_menu = false;
        let area_resp = egui::Area::new(egui::Id::unique("unified_canvas_context_menu"))
            .fixed_pos(menu.anchor_screen)
            .constrain(true)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                sharp_popup_frame(ctx).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    match &menu.kind {
                        CanvasContextMenuKind::FreeTransform => {
                            self.render_ctx_free_transform(ui, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::SelectionTransform => {
                            self.render_ctx_selection_transform(ui, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::Crop => {
                            self.render_ctx_crop(ui, ctx, doc, state, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::GradientPreview => {
                            self.render_ctx_gradient_preview(ui, state, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::TextEdit => {
                            self.render_ctx_text_edit(ui, doc, state, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::PenDraft => {
                            self.render_ctx_pen_draft(ui, doc, state, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::PolyLassoDraft => {
                            self.render_ctx_poly_lasso_draft(ui, doc, state, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::Guide {
                            guide_id,
                            orientation,
                            pos_px,
                        } => {
                            self.render_ctx_guide(
                                ui,
                                doc,
                                state,
                                s,
                                *guide_id,
                                *orientation,
                                *pos_px,
                                &mut close_menu,
                            );
                        }
                        CanvasContextMenuKind::Ruler { orientation } => {
                            self.render_ctx_ruler(ui, doc, state, s, *orientation, &mut close_menu);
                        }
                        CanvasContextMenuKind::QuickBrush => {
                            self.render_ctx_quick_brush(ui, state, s, &mut close_menu);
                        }
                        CanvasContextMenuKind::Selection { has_selection } => {
                            self.render_ctx_selection(
                                ui,
                                doc,
                                state,
                                s,
                                *has_selection,
                                &mut close_menu,
                            );
                        }
                        CanvasContextMenuKind::Move { hits } => {
                            self.render_ctx_move(ui, doc, state, s, hits, &mut close_menu);
                        }
                        CanvasContextMenuKind::SelectShape {
                            hit_text_item,
                            selected_count,
                            has_two_closed,
                        } => {
                            self.render_ctx_select_shape(
                                ui,
                                doc,
                                state,
                                s,
                                *hit_text_item,
                                *selected_count,
                                *has_two_closed,
                                &mut close_menu,
                            );
                        }
                        CanvasContextMenuKind::DirectSelectNode {
                            item_idx,
                            node_idx,
                            can_delete,
                        } => {
                            self.render_ctx_direct_node(
                                ui,
                                doc,
                                s,
                                *item_idx,
                                *node_idx,
                                *can_delete,
                                &mut close_menu,
                            );
                        }
                        CanvasContextMenuKind::DirectSelectSegment {
                            item_idx,
                            seg_idx,
                            is_closed,
                            click_doc,
                        } => {
                            self.render_ctx_direct_segment(
                                ui,
                                doc,
                                s,
                                *item_idx,
                                *seg_idx,
                                *is_closed,
                                *click_doc,
                                &mut close_menu,
                            );
                        }
                        CanvasContextMenuKind::DirectSelectCorner {
                            item_id,
                            corner_idx,
                            current_radius,
                        } => {
                            self.render_ctx_direct_corner(
                                ui,
                                doc,
                                s,
                                *item_id,
                                *corner_idx,
                                *current_radius,
                                &mut close_menu,
                            );
                        }
                        CanvasContextMenuKind::Eyedropper { sampled_hex } => {
                            self.render_ctx_eyedropper(ui, ctx, s, sampled_hex, &mut close_menu);
                        }
                        CanvasContextMenuKind::ViewNav => {
                            self.render_ctx_view_nav(ui, doc, state, s, &mut close_menu);
                        }
                    }
                });
            });

        let clicked_outside = !just_opened_secondary
            && ctx.input(|i| i.pointer.any_click())
            && !area_resp
                .response
                .rect
                .contains(ctx.input(|i| i.pointer.interact_pos().unwrap_or(Pos2::ZERO)));
        if close_menu || clicked_outside {
            self.canvas_context_menu = None;
        }
    }

    fn render_ctx_free_transform(&mut self, ui: &mut Ui, s: &Strings, close: &mut bool) {
        ui.set_width(196.0);
        let cur_mode = self
            .free_transform
            .as_ref()
            .map_or(TransformMode::Free, |ft| ft.mode);
        for (mode, lbl) in [
            (TransformMode::Free, s.menu_free_transform),
            (TransformMode::Skew, "Skew"),
            (TransformMode::Distort, "Distort"),
            (TransformMode::Perspective, "Perspective"),
            (TransformMode::Warp, "Warp"),
        ] {
            if sharp_menu_selectable_item(ui, lbl, cur_mode == mode) {
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.set_mode(mode);
                }
                self.update_free_transform_preview();
                *close = true;
            }
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
            if let Some(ft) = self.free_transform.as_mut() {
                ft.rotate_by(std::f32::consts::FRAC_PI_2);
            }
            self.update_free_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
            if let Some(ft) = self.free_transform.as_mut() {
                ft.rotate_by(-std::f32::consts::FRAC_PI_2);
            }
            self.update_free_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_rotate_180, None) {
            if let Some(ft) = self.free_transform.as_mut() {
                ft.rotate_by(std::f32::consts::PI);
            }
            self.update_free_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_flip_horizontal, Some("Alt+H")) {
            if let Some(ft) = self.free_transform.as_mut() {
                ft.session.transform.scale_x = -ft.session.transform.scale_x;
            }
            self.update_free_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_flip_vertical, Some("Alt+V")) {
            if let Some(ft) = self.free_transform.as_mut() {
                ft.session.transform.scale_y = -ft.session.transform.scale_y;
            }
            self.update_free_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_reset_pivot, None) {
            if let Some(ft) = self.free_transform.as_mut() {
                ft.reset_pivot_to_center();
            }
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
            self.commit_free_transform();
            *close = true;
        }
        if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
            self.cancel_free_transform();
            *close = true;
        }
    }

    fn render_ctx_selection_transform(&mut self, ui: &mut Ui, s: &Strings, close: &mut bool) {
        ui.set_width(184.0);
        if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
            if let Some(st) = self.selection_transform.as_mut() {
                st.xform.angle_rad += std::f32::consts::FRAC_PI_2;
            }
            self.apply_selection_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
            if let Some(st) = self.selection_transform.as_mut() {
                st.xform.angle_rad -= std::f32::consts::FRAC_PI_2;
            }
            self.apply_selection_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_flip_horizontal, None) {
            if let Some(st) = self.selection_transform.as_mut() {
                st.xform.scale_x = -st.xform.scale_x;
            }
            self.apply_selection_transform_preview();
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_flip_vertical, None) {
            if let Some(st) = self.selection_transform.as_mut() {
                st.xform.scale_y = -st.xform.scale_y;
            }
            self.apply_selection_transform_preview();
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
            self.commit_selection_transform();
            *close = true;
        }
        if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
            self.cancel_selection_transform();
            *close = true;
        }
    }

    fn render_ctx_crop(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        close: &mut bool,
    ) {
        ui.set_width(184.0);
        if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
            if let Some(rect) = self.crop_tool.rect {
                self.apply_document_crop(ctx, state, rect, "Crop");
            }
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_swap_wh, None) {
            if let Some(r) = self.crop_tool.rect {
                let cx = (r.x0 + r.x1) as i64 / 2;
                let cy = (r.y0 + r.y1) as i64 / 2;
                let new_w = r.height().max(1) as i64;
                let new_h = r.width().max(1) as i64;
                let x0 = (cx - new_w / 2).clamp(0, doc.width as i64 - 1);
                let y0 = (cy - new_h / 2).clamp(0, doc.height as i64 - 1);
                let x1 = (x0 + new_w).clamp(x0 + 1, doc.width as i64);
                let y1 = (y0 + new_h).clamp(y0 + 1, doc.height as i64);
                self.crop_tool.rect = Some(PixelRect {
                    x0: x0 as u32,
                    y0: y0 as u32,
                    x1: x1 as u32,
                    y1: y1 as u32,
                });
            }
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_reset_crop, None) {
            self.crop_tool.rect = Some(PixelRect {
                x0: 0,
                y0: 0,
                x1: doc.width,
                y1: doc.height,
            });
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
            self.crop_tool.clear();
            *close = true;
        }
    }

    fn render_ctx_gradient_preview(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        s: &Strings,
        close: &mut bool,
    ) {
        ui.set_width(192.0);
        if sharp_menu_item(ui, s.ctx_reverse_gradient, None) {
            self.gradient_tool.reverse = !self.gradient_tool.reverse;
            self.update_gradient_live_preview(state);
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_swap_endpoints, None) {
            if let Some(draft) = self.gradient_tool.live_draft.as_mut() {
                std::mem::swap(&mut draft.start, &mut draft.end);
            }
            self.update_gradient_live_preview(state);
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
            self.commit_gradient_live_draft(state);
            *close = true;
        }
        if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
            self.cancel_gradient_live_draft();
            *close = true;
        }
    }

    fn render_ctx_text_edit(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        close: &mut bool,
    ) {
        ui.set_width(196.0);
        if sharp_menu_item(ui, s.dialog_ok, Some("Ctrl+Enter")) {
            self.commit_text_draft(doc, state, s);
            *close = true;
        }
        if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
            self.text_tool.clear_draft();
            *close = true;
        }
    }

    fn render_ctx_pen_draft(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        close: &mut bool,
    ) {
        ui.set_width(196.0);
        if self.pen_tool.draft_nodes.len() >= 3
            && sharp_menu_item(ui, s.ctx_close_finish_path, None)
        {
            self.commit_pen_draft(doc, state, true, s);
            *close = true;
        }
        if self.pen_tool.draft_nodes.len() >= 2
            && sharp_menu_item(ui, s.ctx_finish_open_path, Some("Enter"))
        {
            self.commit_pen_draft(doc, state, false, s);
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_undo_last_point, Some("Backspace")) {
            self.pen_tool.draft_nodes.pop();
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.ctx_cancel_draft, Some("Esc")) {
            self.pen_tool.clear_draft();
            *close = true;
        }
    }

    fn render_ctx_poly_lasso_draft(
        &mut self,
        ui: &mut Ui,
        _doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        close: &mut bool,
    ) {
        ui.set_width(196.0);
        if self.polygonal_lasso_points.len() >= 3
            && sharp_menu_item(ui, s.ctx_close_finish_path, Some("Enter"))
        {
            self.commit_polygonal_lasso(state);
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_undo_last_point, Some("Backspace")) {
            self.polygonal_lasso_points.pop();
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.ctx_cancel_draft, Some("Esc")) {
            self.polygonal_lasso_points.clear();
            *close = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ctx_guide(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        guide_id: u64,
        orientation: GuideOrientation,
        pos_px: f32,
        close: &mut bool,
    ) {
        let p = sharp_palette(ui.ctx());
        ui.set_width(204.0);
        let orient_lbl = match orientation {
            GuideOrientation::Vertical => s.ctx_guide_vertical,
            GuideOrientation::Horizontal => s.ctx_guide_horizontal,
        };
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!("{orient_lbl} — {:.0} px", pos_px))
                    .small()
                    .strong()
                    .color(p.text_secondary),
            );
        });
        ui.add_space(2.0);
        sharp_menu_separator(ui);

        let locked = state.guides_locked;
        if ui
            .add_enabled_ui(!locked, |ui| sharp_menu_item(ui, s.ctx_guide_center, None))
            .inner
        {
            let center_px = match orientation {
                GuideOrientation::Vertical => doc.width as f32 * 0.5,
                GuideOrientation::Horizontal => doc.height as f32 * 0.5,
            };
            self.dispatch(AppCommand::MoveGuide {
                id: guide_id,
                pos_px: center_px.round(),
            });
            *close = true;
        }
        if ui
            .add_enabled_ui(!locked, |ui| sharp_menu_item(ui, s.ctx_guide_flip, None))
            .inner
        {
            let new_orient = match orientation {
                GuideOrientation::Vertical => GuideOrientation::Horizontal,
                GuideOrientation::Horizontal => GuideOrientation::Vertical,
            };
            let new_pos = match new_orient {
                GuideOrientation::Vertical => pos_px.clamp(0.0, doc.width as f32),
                GuideOrientation::Horizontal => pos_px.clamp(0.0, doc.height as f32),
            };
            self.dispatch(AppCommand::RemoveGuide { id: guide_id });
            self.dispatch(AppCommand::AddGuide {
                orientation: new_orient,
                pos_px: new_pos.round(),
            });
            *close = true;
        }
        sharp_menu_separator(ui);
        let lock_lbl = if locked {
            s.ctx_unlock_guides
        } else {
            s.ctx_lock_guides
        };
        if sharp_menu_item(ui, lock_lbl, Some("Ctrl+Alt+;")) {
            self.dispatch(AppCommand::ToggleLockGuides);
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_hide_guides, Some("Ctrl+;")) {
            self.dispatch(AppCommand::ToggleGuides);
            *close = true;
        }
        sharp_menu_separator(ui);
        if ui
            .add_enabled_ui(!locked, |ui| sharp_menu_item(ui, s.ctx_guide_delete, None))
            .inner
        {
            self.dispatch(AppCommand::RemoveGuide { id: guide_id });
            *close = true;
        }
        if !doc.guides.is_empty() && sharp_menu_item(ui, s.menu_clear_guides, None) {
            self.dispatch(AppCommand::ClearGuides);
            *close = true;
        }
    }

    fn render_ctx_ruler(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        _orientation: GuideOrientation,
        close: &mut bool,
    ) {
        ui.set_width(196.0);
        if sharp_menu_item(ui, s.menu_new_guide, None) {
            self.active_new_guide_dialog = Some(NewGuideDialogState::open());
            *close = true;
        }
        if sharp_menu_selectable_item_shortcut(ui, s.show_guides, state.show_guides, Some("Ctrl+;"))
        {
            self.dispatch(AppCommand::ToggleGuides);
            *close = true;
        }
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_lock_guides,
            state.guides_locked,
            Some("Ctrl+Alt+;"),
        ) {
            self.dispatch(AppCommand::ToggleLockGuides);
            *close = true;
        }
        if !doc.guides.is_empty() && sharp_menu_item(ui, s.menu_clear_guides, None) {
            self.dispatch(AppCommand::ClearGuides);
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.ctx_hide_rulers, Some("Ctrl+R")) {
            self.dispatch(AppCommand::ToggleRulers);
            *close = true;
        }
    }

    fn render_ctx_quick_brush(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        s: &Strings,
        close: &mut bool,
    ) {
        let mut size_px = state.brush_size as f32;
        let mut hardness_pct = state.brush_hardness as f32;
        let mut opacity_pct = state.brush_opacity as f32;
        let mut flow_pct = state.brush_flow as f32;
        let mut presets: Vec<QuickBrushPresetItem<'_>> = BUILTIN_BRUSH_PRESETS
            .iter()
            .enumerate()
            .map(|(idx, bp)| QuickBrushPresetItem {
                id: bp.id,
                name: bp.name,
                active: self.active_brush_preset == BrushPresetRef::BuiltIn(idx),
            })
            .collect();
        let custom_ids: Vec<String> = (0..self.custom_brush_presets.len())
            .map(|i| format!("custom:{i}"))
            .collect();
        for (idx, cp) in self.custom_brush_presets.iter().enumerate() {
            presets.push(QuickBrushPresetItem {
                id: custom_ids[idx].as_str(),
                name: cp.name.as_str(),
                active: self.active_brush_preset == BrushPresetRef::Custom(idx),
            });
        }
        let out = show_quick_brush_popover_contents(
            ui,
            s.ctx_quick_brush,
            &mut size_px,
            &mut hardness_pct,
            &mut opacity_pct,
            &mut flow_pct,
            &presets,
            s,
        );
        if out.size_changed || out.hardness_changed || out.opacity_changed || out.flow_changed {
            self.dispatch(AppCommand::SetBrushOptions {
                size: out
                    .size_changed
                    .then(|| size_px.round().clamp(1.0, 500.0) as u16),
                hardness: out
                    .hardness_changed
                    .then(|| hardness_pct.round().clamp(0.0, 100.0) as u8),
                opacity: out
                    .opacity_changed
                    .then(|| opacity_pct.round().clamp(1.0, 100.0) as u8),
                flow: out
                    .flow_changed
                    .then(|| flow_pct.round().clamp(1.0, 100.0) as u8),
            });
        }
        if let Some(pid) = out.selected_preset {
            if let Some(rest) = pid.strip_prefix("custom:")
                && let Ok(idx) = rest.parse::<usize>()
                && let Some(cp) = self.custom_brush_presets.get(idx).cloned()
            {
                self.active_brush_preset = BrushPresetRef::Custom(idx);
                self.brush_style = style_config_from_ui_spec(&cp.spec);
                save_active_brush_style(&self.host.paths.config_dir, &self.brush_style);
                self.active_brush_custom_tip = custom_tip_from_ui(&cp.spec.custom_tip);
                self.active_art_ribbon = art_ribbon_from_ui(&cp.spec.art_ribbon_image);
            } else if let Some((idx, bp)) = BUILTIN_BRUSH_PRESETS
                .iter()
                .enumerate()
                .find(|(_, bp)| bp.id == pid)
            {
                self.active_brush_preset = BrushPresetRef::BuiltIn(idx);
                self.brush_style = bp.style_config();
                save_active_brush_style(&self.host.paths.config_dir, &self.brush_style);
                self.active_brush_custom_tip = None;
                self.active_art_ribbon = None;
                self.apply_builtin_preset(bp.id);
            }
            *close = true;
        }
    }

    fn render_ctx_selection(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        has_selection: bool,
        close: &mut bool,
    ) {
        ui.set_width(210.0);
        if has_selection {
            if sharp_menu_item(ui, s.sel_deselect, Some("Ctrl+D")) {
                self.deselect_active(state);
                *close = true;
            }
            if sharp_menu_item(ui, s.sel_invert, Some("Ctrl+Shift+I")) {
                self.invert_selection_active(state);
                *close = true;
            }
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.menu_sel_feather, Some("Shift+F6")) {
                self.open_selection_modify_dialog(state, SelectionModifyKind::Feather);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_sel_expand, None) {
                self.open_selection_modify_dialog(state, SelectionModifyKind::Expand);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_sel_contract, None) {
                self.open_selection_modify_dialog(state, SelectionModifyKind::Contract);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_select_transform, None) {
                self.begin_selection_transform(state);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_selection_to_path, None) {
                self.selection_to_path(state);
                *close = true;
            }
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.menu_edit_fill, Some("Shift+F5")) {
                self.open_edit_fill_dialog(state);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_stroke_selection, None) {
                self.open_stroke_selection_dialog(state, s);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_sel_to_new_layer, Some("Ctrl+J")) {
                self.selection_to_new_layer(state, s);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_clear, Some("Del")) {
                self.clear_active_layer_pixels(state, s);
                *close = true;
            }
        } else {
            if sharp_menu_item(ui, s.sel_select_all, Some("Ctrl+A")) {
                self.select_all_active(state);
                *close = true;
            }
            let can_reselect = self.last_deselected_by_doc.contains_key(&doc.id);
            if ui
                .add_enabled_ui(can_reselect, |ui| {
                    sharp_menu_item(ui, s.menu_reselect, Some("Ctrl+Shift+D"))
                })
                .inner
            {
                self.reselect_active(state);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_select_color_range, None) {
                self.open_color_range_dialog(state);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_sel_from_layer_alpha, None) {
                self.select_from_layer_alpha(state, doc.active_layer_id, SelectionOp::Replace);
                *close = true;
            }
        }
    }

    fn render_ctx_move(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        hits: &[(MoveTarget, String)],
        close: &mut bool,
    ) {
        ui.set_width(214.0);
        if !hits.is_empty() {
            for (target, label) in hits {
                let selected = self.move_tool.selected_targets.contains(target);
                if sharp_menu_selectable_item(ui, label, selected) {
                    self.move_tool.set_targets(vec![*target]);
                    self.dispatch(AppCommand::SelectLayer {
                        id: target.layer_id(),
                    });
                    *close = true;
                }
            }
            if hits.len() >= 2 && sharp_menu_item(ui, s.ctx_select_all_objects_here, None) {
                self.move_tool
                    .set_targets(hits.iter().map(|(t, _)| *t).collect());
                self.dispatch(AppCommand::SelectLayer {
                    id: hits[0].0.layer_id(),
                });
                *close = true;
            }
            sharp_menu_separator(ui);
        }
        if sharp_menu_item(ui, s.menu_free_transform, Some("Ctrl+T")) {
            self.begin_free_transform(state, s);
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_transform_each, Some("Ctrl+Alt+Shift+D")) {
            self.open_transform_each_dialog(state, s);
            *close = true;
        }
        if sharp_menu_item(ui, s.layer_ctx_duplicate, Some("Ctrl+J")) {
            self.dispatch(AppCommand::DuplicateLayer {
                id: doc.active_layer_id,
            });
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.ls_blending_options, None) {
            self.open_layer_style_dialog(state, doc.active_layer_id);
            *close = true;
        }
        if sharp_menu_item(ui, s.ls_copy_style, None) {
            if let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) {
                self.copied_layer_style = Some((
                    layer.opacity_pct,
                    layer.fill_pct,
                    layer.blend_mode,
                    layer.style.clone(),
                ));
            }
            *close = true;
        }
        if ui
            .add_enabled_ui(self.copied_layer_style.is_some(), |ui| {
                sharp_menu_item(ui, s.ls_paste_style, None)
            })
            .inner
        {
            if let Some((opacity_pct, fill_pct, blend_mode, style)) =
                self.copied_layer_style.clone()
            {
                self.dispatch(AppCommand::SetLayerStyle {
                    id: doc.active_layer_id,
                    style,
                    opacity_pct: Some(opacity_pct),
                    fill_pct: Some(fill_pct),
                    blend_mode: Some(blend_mode),
                });
            }
            *close = true;
        }
        if doc.layers.len() > 1 && sharp_menu_item(ui, s.delete_layer, None) {
            self.dispatch(AppCommand::RemoveLayer {
                id: doc.active_layer_id,
            });
            *close = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ctx_select_shape(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        hit_text_item: Option<u64>,
        selected_count: usize,
        has_two_closed: bool,
        close: &mut bool,
    ) {
        ui.set_width(216.0);
        if hit_text_item.is_some() {
            if sharp_menu_item(ui, s.menu_path_convert_text, None) {
                self.convert_selected_text_to_path(state);
                *close = true;
            }
            if sharp_menu_item(ui, s.ctx_rasterize_text, None) {
                self.rasterize_selected_text_objects(doc, "Rasterize Text");
                *close = true;
            }
            sharp_menu_separator(ui);
        }
        if sharp_menu_item(ui, s.menu_transform_each, Some("Ctrl+Alt+Shift+D")) {
            self.open_transform_each_dialog(state, s);
            *close = true;
        }
        if self.last_transform_each.is_some()
            && sharp_menu_item(ui, s.menu_transform_again, Some("Ctrl+Shift+T"))
        {
            self.apply_transform_again(state, s);
            *close = true;
        }
        if selected_count > 0 {
            sharp_menu_separator(ui);
            if has_two_closed {
                if sharp_menu_item(ui, s.menu_path_union, None) {
                    self.apply_boolean_vector_paths(state, BooleanPathOp::Union, "Unite Paths");
                    *close = true;
                }
                if sharp_menu_item(ui, s.menu_path_subtract, None) {
                    self.apply_boolean_vector_paths(
                        state,
                        BooleanPathOp::Subtract,
                        "Subtract Paths",
                    );
                    *close = true;
                }
                if sharp_menu_item(ui, s.menu_path_intersect, None) {
                    self.apply_boolean_vector_paths(
                        state,
                        BooleanPathOp::Intersect,
                        "Intersect Paths",
                    );
                    *close = true;
                }
                if sharp_menu_item(ui, s.menu_path_exclude, None) {
                    self.apply_boolean_vector_paths(state, BooleanPathOp::Exclude, "Exclude Paths");
                    *close = true;
                }
                sharp_menu_separator(ui);
            }
            if sharp_menu_item(ui, s.menu_path_expand_stroke, None) {
                self.apply_expand_or_offset_vector_paths(state, None, "Expand Stroke");
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_path_offset_out, None) {
                self.apply_expand_or_offset_vector_paths(state, Some(8), "Offset Path (+8 px)");
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_path_join, None) {
                self.apply_join_selected_vector_paths(state);
                *close = true;
            }
            sharp_menu(ui, "Blend", |ui| {
                if sharp_menu_item(ui, "Make Blend", Some("Ctrl+Alt+B")) {
                    self.make_blend_from_selection(state);
                    *close = true;
                }
                if sharp_menu_item(ui, "Blend Options...", None) {
                    self.open_blend_options_dialog(state);
                    *close = true;
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, "Replace Spine", None) {
                    self.replace_selected_blend_spine(state);
                    *close = true;
                }
                if sharp_menu_item(ui, "Reverse Spine", None) {
                    self.reverse_selected_blend_spine(state);
                    *close = true;
                }
                if sharp_menu_item(ui, "Reverse Front to Back", None) {
                    self.reverse_selected_blend_stack(state);
                    *close = true;
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, "Expand Blend", None) {
                    self.expand_selected_blend(state);
                    *close = true;
                }
                if sharp_menu_item(ui, "Release Blend", None) {
                    self.release_selected_blend(state);
                    *close = true;
                }
            });
            if sharp_menu_item(ui, s.menu_path_to_selection, None) {
                self.vector_shapes_to_selection(state);
                *close = true;
            }
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.menu_path_duplicate, Some("Ctrl+D")) {
                self.duplicate_selected_vector_shapes(state, s);
                *close = true;
            }
            if sharp_menu_item(ui, s.menu_path_delete, Some("Del")) {
                self.delete_selected_vector_shapes(state, s);
                *close = true;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ctx_direct_node(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        s: &Strings,
        item_idx: usize,
        node_idx: usize,
        can_delete: bool,
        close: &mut bool,
    ) {
        ui.set_width(196.0);
        if sharp_menu_item(ui, s.ctx_toggle_smooth_node, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                {
                    toggle_node_smooth(item, node_idx);
                }
                self.rerender_vector_layer(doc, lid, Some(before), Some("Toggle Smooth Node"));
            }
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_cusp_node, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                {
                    set_vector_node_kind(item, node_idx, VectorNodeKind::Cusp);
                }
                self.rerender_vector_layer(
                    doc,
                    lid,
                    Some(before),
                    Some("Break Node Corner (Cusp)"),
                );
            }
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_split_segment, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                {
                    split_segment_at_midpoint(item, node_idx);
                }
                self.rerender_vector_layer(doc, lid, Some(before), Some("Split Vector Segment"));
            }
            *close = true;
        }
        if sharp_menu_item(ui, s.menu_path_cut_node, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get(item_idx).cloned()
                {
                    let mut next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
                    let pieces = cut_vector_path_at_node(&item, node_idx, &mut next_id);
                    if !pieces.is_empty() {
                        items.splice(item_idx..=item_idx, pieces);
                        self.select_shape_tool.selected_nodes.clear();
                    }
                }
                self.rerender_vector_layer(doc, lid, Some(before), Some("Cut Path at Node"));
            }
            *close = true;
        }
        sharp_menu_separator(ui);
        if ui
            .add_enabled_ui(can_delete, |ui| {
                sharp_menu_item(ui, s.ctx_delete_node, Some("Del"))
            })
            .inner
        {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                    && node_idx < item.nodes.len()
                {
                    item.nodes.remove(node_idx);
                    item.live_shape = None;
                    let next_sel = node_idx.min(item.nodes.len().saturating_sub(1));
                    self.pen_tool.selected_node_idx = Some(next_sel);
                    self.select_shape_tool.selected_nodes.clear();
                }
                self.rerender_vector_layer(doc, lid, Some(before), Some("Delete Vector Node"));
            }
            *close = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ctx_direct_segment(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        s: &Strings,
        item_idx: usize,
        seg_idx: usize,
        _is_closed: bool,
        click_doc: [f32; 2],
        close: &mut bool,
    ) {
        ui.set_width(210.0);
        if sharp_menu_item(ui, s.ctx_split_segment, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                {
                    let t = closest_t_on_segment(item, seg_idx, click_doc);
                    split_segment_at_t(item, seg_idx, t);
                    self.select_shape_tool.selected_segment = None;
                    self.select_shape_tool.selected_nodes = vec![(item.id, seg_idx + 1)];
                }
                self.rerender_vector_layer(doc, lid, Some(before), Some("Split Vector Segment"));
            }
            *close = true;
        }
        if sharp_menu_item(ui, "Convert Segment to Line", None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                let mut changed = false;
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                {
                    changed = convert_segment_to_line(item, seg_idx);
                }
                if changed {
                    self.rerender_vector_layer(
                        doc,
                        lid,
                        Some(before),
                        Some("Convert Segment to Line"),
                    );
                }
            }
            *close = true;
        }
        if sharp_menu_item(ui, "Convert Segment to Curve", None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                let mut changed = false;
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                {
                    changed = convert_segment_to_curve(item, seg_idx);
                }
                if changed {
                    self.rerender_vector_layer(
                        doc,
                        lid,
                        Some(before),
                        Some("Convert Segment to Curve"),
                    );
                }
            }
            *close = true;
        }
        ui.separator();
        if sharp_menu_item(ui, "Detach Segment", None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                let new_id = self.alloc_vector_item_id();
                let detached = self
                    .vector_layers
                    .get(&lid)
                    .and_then(|items| items.get(item_idx))
                    .and_then(|item| detach_vector_segment(item, seg_idx, new_id));
                if let Some(seg) = detached {
                    if let Some(items) = self.vector_layers.get_mut(&lid) {
                        items.push(seg);
                    }
                    self.select_shape_tool.selected_segment = Some((new_id, 0, 1));
                    self.select_shape_tool.selected_nodes = vec![(new_id, 0), (new_id, 1)];
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Detach Segment"));
                }
            }
            *close = true;
        }
        if sharp_menu_item(ui, "Break / Delete Segment", Some("Del")) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                let pieces = self
                    .vector_layers
                    .get(&lid)
                    .and_then(|items| items.get(item_idx))
                    .and_then(|item| {
                        break_vector_segment(item, seg_idx, &mut self.next_vector_item_id)
                    });
                if let Some(pieces) = pieces {
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && item_idx < items.len()
                    {
                        items.splice(item_idx..=item_idx, pieces);
                    }
                    self.select_shape_tool.selected_segment = None;
                    self.select_shape_tool.selected_nodes.clear();
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Break Segment"));
                }
            }
            *close = true;
        }
        ui.separator();
        if sharp_menu_item(ui, s.ctx_toggle_closed_path, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.get_mut(item_idx)
                {
                    item.closed = !item.closed;
                    item.live_shape = None;
                }
                self.rerender_vector_layer(doc, lid, Some(before), Some("Toggle Path Closed"));
            }
            *close = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ctx_direct_corner(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        s: &Strings,
        item_id: u64,
        corner_idx: usize,
        current_radius: f32,
        close: &mut bool,
    ) {
        ui.set_width(216.0);
        if sharp_menu_item(ui, s.ctx_corner_reset, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.iter_mut().find(|it| it.id == item_id)
                {
                    item.set_live_corner_radius(Some(corner_idx), 0.0);
                }
                self.rerender_vector_layer(doc, lid, Some(before), Some("Reset Corner Radius"));
            }
            *close = true;
        }
        if sharp_menu_item(ui, s.ctx_corner_apply_all, None) {
            if let Ok(lid) = self.check_vector_edit_target(doc) {
                let before = self.snapshot_vector_items(lid);
                if let Some(items) = self.vector_layers.get_mut(&lid)
                    && let Some(item) = items.iter_mut().find(|it| it.id == item_id)
                {
                    item.set_live_corner_radius(None, current_radius);
                }
                self.rerender_vector_layer(
                    doc,
                    lid,
                    Some(before),
                    Some("Apply Corner Radius to All"),
                );
            }
            *close = true;
        }
    }

    fn render_ctx_eyedropper(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        s: &Strings,
        sampled_hex: &str,
        close: &mut bool,
    ) {
        ui.set_width(204.0);
        let copy_lbl = format!("{} ({})", s.ctx_copy_hex, sampled_hex);
        if sharp_menu_item(ui, &copy_lbl, None) {
            ctx.copy_text(sampled_hex.to_owned());
            *close = true;
        }
        sharp_menu_separator(ui);
        for (radius, lbl) in [
            (0u32, "1×1 Point"),
            (1u32, "3×3 Average"),
            (2u32, "5×5 Average"),
        ] {
            if sharp_menu_selectable_item(ui, lbl, self.eyedropper_tool.sample_radius == radius) {
                self.eyedropper_tool.sample_radius = radius;
                *close = true;
            }
        }
        sharp_menu_separator(ui);
        if sharp_menu_selectable_item(
            ui,
            s.ctx_sample_all_layers,
            self.eyedropper_tool.sample_all_layers,
        ) {
            self.eyedropper_tool.sample_all_layers = !self.eyedropper_tool.sample_all_layers;
            *close = true;
        }
    }

    fn render_ctx_view_nav(
        &mut self,
        ui: &mut Ui,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        close: &mut bool,
    ) {
        let ppp = ui.ctx().pixels_per_point();
        let vp = self.last_viewport_rect;
        let doc_size = Vec2::new(doc.width as f32, doc.height as f32);
        ui.set_width(196.0);
        if sharp_menu_item(ui, s.fit_canvas, Some("Ctrl+0")) {
            if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                v.fit_to_view(vp, doc_size, ppp);
                let pct = v.view_zoom_pct(ppp);
                self.sync_core_zoom_pct(pct);
            }
            *close = true;
        }
        if sharp_menu_item(ui, s.actual_size, Some("Ctrl+1")) {
            if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                v.set_view_zoom_centered(100.0, ppp, vp, doc_size);
                self.sync_core_zoom_pct(100.0);
            }
            *close = true;
        }
        if sharp_menu_item(ui, "200%", None) {
            if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                v.set_view_zoom_centered(200.0, ppp, vp, doc_size);
                self.sync_core_zoom_pct(200.0);
            }
            *close = true;
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.reset_rotation, Some("Ctrl+Shift+0")) {
            if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                v.angle_deg = 0.0;
            }
            *close = true;
        }
        let mirrored = self.views_by_doc.get(&doc.id).is_some_and(|v| v.mirrored_x);
        if sharp_menu_selectable_item(ui, s.menu_mirror_view, mirrored) {
            self.toggle_active_mirror_x(state);
            *close = true;
        }
    }
}
