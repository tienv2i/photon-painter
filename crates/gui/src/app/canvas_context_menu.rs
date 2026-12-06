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
use painter_ui_components::intent::{
    UiBlendPathOp, UiPathBooleanOp, UiSelectionModifyKind, UiTransformMode,
};
use painter_ui_components::menubar::{
    CanvasContextMenuAction, CanvasContextMenuKind as UiCanvasContextMenuKind,
    CanvasContextMenuOutcome, CanvasContextMenuProps, CanvasContextMoveHitItem, UiGuideOrientation,
    render_canvas_context_menu as render_tier2_canvas_context_menu,
};
use painter_ui_components::{QuickBrushPresetItem, sharp_popup_frame};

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

        let custom_ids: Vec<String> = if matches!(menu.kind, CanvasContextMenuKind::QuickBrush) {
            (0..self.custom_brush_presets.len())
                .map(|i| format!("custom:{i}"))
                .collect()
        } else {
            Vec::new()
        };
        let mut brush_presets: Vec<QuickBrushPresetItem<'_>> = Vec::new();
        if matches!(menu.kind, CanvasContextMenuKind::QuickBrush) {
            brush_presets.extend(BUILTIN_BRUSH_PRESETS.iter().enumerate().map(|(idx, bp)| {
                QuickBrushPresetItem {
                    id: bp.id,
                    name: bp.name,
                    active: self.active_brush_preset == BrushPresetRef::BuiltIn(idx),
                }
            }));
            for (idx, cp) in self.custom_brush_presets.iter().enumerate() {
                brush_presets.push(QuickBrushPresetItem {
                    id: custom_ids[idx].as_str(),
                    name: cp.name.as_str(),
                    active: self.active_brush_preset == BrushPresetRef::Custom(idx),
                });
            }
        }

        let ui_kind = self.to_ui_context_menu_kind(&menu.kind);
        let free_transform_mode = match self
            .free_transform
            .as_ref()
            .map_or(TransformMode::Free, |ft| ft.mode)
        {
            TransformMode::Free => UiTransformMode::Free,
            TransformMode::Skew => UiTransformMode::Skew,
            TransformMode::Distort => UiTransformMode::Distort,
            TransformMode::Perspective => UiTransformMode::Perspective,
            TransformMode::Warp => UiTransformMode::Warp,
        };
        let props = CanvasContextMenuProps {
            kind: &ui_kind,
            free_transform_mode,
            pen_draft_node_count: self.pen_tool.draft_nodes.len(),
            poly_lasso_point_count: self.polygonal_lasso_points.len(),
            show_guides: state.show_guides,
            guides_locked: state.guides_locked,
            has_guides: !doc.guides.is_empty(),
            brush_size_px: state.brush_size as f32,
            brush_hardness_pct: state.brush_hardness as f32,
            brush_opacity_pct: state.brush_opacity as f32,
            brush_flow_pct: state.brush_flow as f32,
            brush_presets: &brush_presets,
            can_reselect: self.last_deselected_by_doc.contains_key(&doc.id),
            has_copied_layer_style: self.copied_layer_style.is_some(),
            can_delete_active_layer: doc.layers.len() > 1,
            has_last_transform_each: self.last_transform_each.is_some(),
            eyedropper_sample_radius: self.eyedropper_tool.sample_radius,
            eyedropper_sample_all_layers: self.eyedropper_tool.sample_all_layers,
            view_mirrored: self.views_by_doc.get(&doc.id).is_some_and(|v| v.mirrored_x),
        };

        let mut outcome = CanvasContextMenuOutcome::default();
        let area_resp = egui::Area::new(egui::Id::unique("unified_canvas_context_menu"))
            .fixed_pos(menu.anchor_screen)
            .constrain(true)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                sharp_popup_frame(ctx).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    outcome = render_tier2_canvas_context_menu(ui, &props, s);
                });
            });

        for action in outcome.actions {
            self.dispatch_canvas_context_menu_action(ctx, doc, state, s, &menu.kind, action);
        }

        let clicked_outside = !just_opened_secondary
            && ctx.input(|i| i.pointer.any_click())
            && !area_resp
                .response
                .rect
                .contains(ctx.input(|i| i.pointer.interact_pos().unwrap_or(Pos2::ZERO)));
        if outcome.close_menu || clicked_outside {
            self.canvas_context_menu = None;
        }
    }

    fn to_ui_context_menu_kind(&self, kind: &CanvasContextMenuKind) -> UiCanvasContextMenuKind {
        let map_orient = |orient: GuideOrientation| match orient {
            GuideOrientation::Vertical => UiGuideOrientation::Vertical,
            GuideOrientation::Horizontal => UiGuideOrientation::Horizontal,
        };
        match kind {
            CanvasContextMenuKind::FreeTransform => UiCanvasContextMenuKind::FreeTransform,
            CanvasContextMenuKind::SelectionTransform => {
                UiCanvasContextMenuKind::SelectionTransform
            }
            CanvasContextMenuKind::Crop => UiCanvasContextMenuKind::Crop,
            CanvasContextMenuKind::GradientPreview => UiCanvasContextMenuKind::GradientPreview,
            CanvasContextMenuKind::TextEdit => UiCanvasContextMenuKind::TextEdit,
            CanvasContextMenuKind::PenDraft => UiCanvasContextMenuKind::PenDraft,
            CanvasContextMenuKind::PolyLassoDraft => UiCanvasContextMenuKind::PolyLassoDraft,
            CanvasContextMenuKind::Guide {
                guide_id,
                orientation,
                pos_px,
            } => UiCanvasContextMenuKind::Guide {
                guide_id: *guide_id,
                orientation: map_orient(*orientation),
                pos_px: *pos_px,
            },
            CanvasContextMenuKind::Ruler { orientation } => UiCanvasContextMenuKind::Ruler {
                orientation: map_orient(*orientation),
            },
            CanvasContextMenuKind::QuickBrush => UiCanvasContextMenuKind::QuickBrush,
            CanvasContextMenuKind::Selection { has_selection } => {
                UiCanvasContextMenuKind::Selection {
                    has_selection: *has_selection,
                }
            }
            CanvasContextMenuKind::Move { hits } => UiCanvasContextMenuKind::Move {
                hits: hits
                    .iter()
                    .map(|(target, label)| CanvasContextMoveHitItem {
                        label: label.clone(),
                        selected: self.move_tool.selected_targets.contains(target),
                    })
                    .collect(),
            },
            CanvasContextMenuKind::SelectShape {
                hit_text_item,
                selected_count,
                has_two_closed,
            } => UiCanvasContextMenuKind::SelectShape {
                has_hit_text_item: hit_text_item.is_some(),
                selected_count: *selected_count,
                has_two_closed: *has_two_closed,
            },
            CanvasContextMenuKind::DirectSelectNode {
                item_idx,
                node_idx,
                can_delete,
            } => UiCanvasContextMenuKind::DirectSelectNode {
                item_idx: *item_idx,
                node_idx: *node_idx,
                can_delete: *can_delete,
            },
            CanvasContextMenuKind::DirectSelectSegment {
                item_idx,
                seg_idx,
                is_closed,
                click_doc,
            } => UiCanvasContextMenuKind::DirectSelectSegment {
                item_idx: *item_idx,
                seg_idx: *seg_idx,
                is_closed: *is_closed,
                click_doc: *click_doc,
            },
            CanvasContextMenuKind::DirectSelectCorner {
                item_id,
                corner_idx,
                current_radius,
            } => UiCanvasContextMenuKind::DirectSelectCorner {
                item_id: *item_id,
                corner_idx: *corner_idx,
                current_radius: *current_radius,
            },
            CanvasContextMenuKind::Eyedropper { sampled_hex } => {
                UiCanvasContextMenuKind::Eyedropper {
                    sampled_hex: sampled_hex.clone(),
                }
            }
            CanvasContextMenuKind::ViewNav => UiCanvasContextMenuKind::ViewNav,
        }
    }

    fn dispatch_canvas_context_menu_action(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
        state: &AppState,
        s: &Strings,
        kind: &CanvasContextMenuKind,
        action: CanvasContextMenuAction,
    ) {
        let map_orient = |orient: UiGuideOrientation| match orient {
            UiGuideOrientation::Vertical => GuideOrientation::Vertical,
            UiGuideOrientation::Horizontal => GuideOrientation::Horizontal,
        };
        match action {
            // Free Transform
            CanvasContextMenuAction::SetFreeTransformMode(ui_mode) => {
                let mode = match ui_mode {
                    UiTransformMode::Free => TransformMode::Free,
                    UiTransformMode::Skew => TransformMode::Skew,
                    UiTransformMode::Distort => TransformMode::Distort,
                    UiTransformMode::Perspective => TransformMode::Perspective,
                    UiTransformMode::Warp => TransformMode::Warp,
                };
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.set_mode(mode);
                }
                self.update_free_transform_preview();
            }
            CanvasContextMenuAction::FreeTransformRotate90Cw => {
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.rotate_by(std::f32::consts::FRAC_PI_2);
                }
                self.update_free_transform_preview();
            }
            CanvasContextMenuAction::FreeTransformRotate90Ccw => {
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.rotate_by(-std::f32::consts::FRAC_PI_2);
                }
                self.update_free_transform_preview();
            }
            CanvasContextMenuAction::FreeTransformRotate180 => {
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.rotate_by(std::f32::consts::PI);
                }
                self.update_free_transform_preview();
            }
            CanvasContextMenuAction::FreeTransformFlipHorizontal => {
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.session.transform.scale_x = -ft.session.transform.scale_x;
                }
                self.update_free_transform_preview();
            }
            CanvasContextMenuAction::FreeTransformFlipVertical => {
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.session.transform.scale_y = -ft.session.transform.scale_y;
                }
                self.update_free_transform_preview();
            }
            CanvasContextMenuAction::FreeTransformResetPivot => {
                if let Some(ft) = self.free_transform.as_mut() {
                    ft.reset_pivot_to_center();
                }
            }
            CanvasContextMenuAction::FreeTransformCommit => self.commit_free_transform(),
            CanvasContextMenuAction::FreeTransformCancel => self.cancel_free_transform(),

            // Selection Transform
            CanvasContextMenuAction::SelectionTransformRotate90Cw => {
                if let Some(st) = self.selection_transform.as_mut() {
                    st.xform.angle_rad += std::f32::consts::FRAC_PI_2;
                }
                self.apply_selection_transform_preview();
            }
            CanvasContextMenuAction::SelectionTransformRotate90Ccw => {
                if let Some(st) = self.selection_transform.as_mut() {
                    st.xform.angle_rad -= std::f32::consts::FRAC_PI_2;
                }
                self.apply_selection_transform_preview();
            }
            CanvasContextMenuAction::SelectionTransformFlipHorizontal => {
                if let Some(st) = self.selection_transform.as_mut() {
                    st.xform.scale_x = -st.xform.scale_x;
                }
                self.apply_selection_transform_preview();
            }
            CanvasContextMenuAction::SelectionTransformFlipVertical => {
                if let Some(st) = self.selection_transform.as_mut() {
                    st.xform.scale_y = -st.xform.scale_y;
                }
                self.apply_selection_transform_preview();
            }
            CanvasContextMenuAction::SelectionTransformCommit => self.commit_selection_transform(),
            CanvasContextMenuAction::SelectionTransformCancel => self.cancel_selection_transform(),

            // Crop
            CanvasContextMenuAction::CropCommit => {
                if let Some(rect) = self.crop_tool.rect {
                    self.apply_document_crop(ctx, state, rect, "Crop");
                }
            }
            CanvasContextMenuAction::CropSwapWidthHeight => {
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
            }
            CanvasContextMenuAction::CropReset => {
                self.crop_tool.rect = Some(PixelRect {
                    x0: 0,
                    y0: 0,
                    x1: doc.width,
                    y1: doc.height,
                });
            }
            CanvasContextMenuAction::CropCancel => self.crop_tool.clear(),

            // Gradient Preview
            CanvasContextMenuAction::GradientReverse => {
                self.gradient_tool.reverse = !self.gradient_tool.reverse;
                self.update_gradient_live_preview(state);
            }
            CanvasContextMenuAction::GradientSwapEndpoints => {
                if let Some(draft) = self.gradient_tool.live_draft.as_mut() {
                    std::mem::swap(&mut draft.start, &mut draft.end);
                }
                self.update_gradient_live_preview(state);
            }
            CanvasContextMenuAction::GradientCommit => self.commit_gradient_live_draft(state),
            CanvasContextMenuAction::GradientCancel => self.cancel_gradient_live_draft(),

            // Text Edit
            CanvasContextMenuAction::TextCommit => self.commit_text_draft(doc, state, s),
            CanvasContextMenuAction::TextCancel => self.text_tool.clear_draft(),

            // Pen Draft
            CanvasContextMenuAction::PenDraftCloseAndFinish => {
                self.commit_pen_draft(doc, state, true, s);
            }
            CanvasContextMenuAction::PenDraftFinishOpen => {
                self.commit_pen_draft(doc, state, false, s);
            }
            CanvasContextMenuAction::PenDraftUndoLastPoint => {
                self.pen_tool.draft_nodes.pop();
            }
            CanvasContextMenuAction::PenDraftCancel => self.pen_tool.clear_draft(),

            // Polygonal Lasso Draft
            CanvasContextMenuAction::PolyLassoCommit => self.commit_polygonal_lasso(state),
            CanvasContextMenuAction::PolyLassoUndoLastPoint => {
                self.polygonal_lasso_points.pop();
            }
            CanvasContextMenuAction::PolyLassoCancel => self.polygonal_lasso_points.clear(),

            // Guides & Rulers
            CanvasContextMenuAction::GuideCenter {
                guide_id,
                orientation,
            } => {
                let center_px = match map_orient(orientation) {
                    GuideOrientation::Vertical => doc.width as f32 * 0.5,
                    GuideOrientation::Horizontal => doc.height as f32 * 0.5,
                };
                self.dispatch(AppCommand::MoveGuide {
                    id: guide_id,
                    pos_px: center_px.round(),
                });
            }
            CanvasContextMenuAction::GuideFlip {
                guide_id,
                orientation,
                pos_px,
            } => {
                let new_orient = match map_orient(orientation) {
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
            }
            CanvasContextMenuAction::GuideDelete { guide_id } => {
                self.dispatch(AppCommand::RemoveGuide { id: guide_id });
            }
            CanvasContextMenuAction::ToggleLockGuides => {
                self.dispatch(AppCommand::ToggleLockGuides);
            }
            CanvasContextMenuAction::ToggleGuides => {
                self.dispatch(AppCommand::ToggleGuides);
            }
            CanvasContextMenuAction::ClearGuides => {
                self.dispatch(AppCommand::ClearGuides);
            }
            CanvasContextMenuAction::OpenNewGuideDialog => {
                self.active_new_guide_dialog = Some(NewGuideDialogState::open());
            }
            CanvasContextMenuAction::ToggleRulers => {
                self.dispatch(AppCommand::ToggleRulers);
            }

            // Quick Brush
            CanvasContextMenuAction::SetBrushOptions {
                size_px,
                hardness_pct,
                opacity_pct,
                flow_pct,
            } => {
                self.dispatch(AppCommand::SetBrushOptions {
                    size: size_px.map(|v| v.round().clamp(1.0, 500.0) as u16),
                    hardness: hardness_pct.map(|v| v.round().clamp(0.0, 100.0) as u8),
                    opacity: opacity_pct.map(|v| v.round().clamp(1.0, 100.0) as u8),
                    flow: flow_pct.map(|v| v.round().clamp(1.0, 100.0) as u8),
                });
            }
            CanvasContextMenuAction::SelectBrushPreset(pid) => {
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
            }

            // Selection
            CanvasContextMenuAction::SelectionDeselect => self.deselect_active(state),
            CanvasContextMenuAction::SelectionInvert => self.invert_selection_active(state),
            CanvasContextMenuAction::SelectionModify(kind) => {
                let core_kind = match kind {
                    UiSelectionModifyKind::Feather => SelectionModifyKind::Feather,
                    UiSelectionModifyKind::Expand => SelectionModifyKind::Expand,
                    UiSelectionModifyKind::Contract => SelectionModifyKind::Contract,
                    UiSelectionModifyKind::Border => SelectionModifyKind::Border,
                    UiSelectionModifyKind::Smooth => SelectionModifyKind::Smooth,
                };
                self.open_selection_modify_dialog(state, core_kind);
            }
            CanvasContextMenuAction::SelectionBeginTransform => {
                self.begin_selection_transform(state);
            }
            CanvasContextMenuAction::SelectionToPath => self.selection_to_path(state),
            CanvasContextMenuAction::SelectionOpenFillDialog => self.open_edit_fill_dialog(state),
            CanvasContextMenuAction::SelectionOpenStrokeDialog => {
                self.open_stroke_selection_dialog(state, s);
            }
            CanvasContextMenuAction::SelectionToNewLayer => self.selection_to_new_layer(state, s),
            CanvasContextMenuAction::SelectionClearPixels => {
                self.clear_active_layer_pixels(state, s);
            }
            CanvasContextMenuAction::SelectionSelectAll => self.select_all_active(state),
            CanvasContextMenuAction::SelectionReselect => self.reselect_active(state),
            CanvasContextMenuAction::SelectionOpenColorRangeDialog => {
                self.open_color_range_dialog(state);
            }
            CanvasContextMenuAction::SelectionFromLayerAlpha => {
                self.select_from_layer_alpha(state, doc.active_layer_id, SelectionOp::Replace);
            }

            // Move
            CanvasContextMenuAction::MoveSelectHit(idx) => {
                if let CanvasContextMenuKind::Move { hits } = kind
                    && let Some((target, _)) = hits.get(idx)
                {
                    self.move_tool.set_targets(vec![*target]);
                    self.dispatch(AppCommand::SelectLayer {
                        id: target.layer_id(),
                    });
                }
            }
            CanvasContextMenuAction::MoveSelectAllHits => {
                if let CanvasContextMenuKind::Move { hits } = kind
                    && !hits.is_empty()
                {
                    self.move_tool
                        .set_targets(hits.iter().map(|(t, _)| *t).collect());
                    self.dispatch(AppCommand::SelectLayer {
                        id: hits[0].0.layer_id(),
                    });
                }
            }
            CanvasContextMenuAction::MoveBeginFreeTransform => {
                self.begin_free_transform(state, s);
            }
            CanvasContextMenuAction::OpenTransformEachDialog => {
                self.open_transform_each_dialog(state, s);
            }
            CanvasContextMenuAction::MoveDuplicateActiveLayer => {
                self.dispatch(AppCommand::DuplicateLayer {
                    id: doc.active_layer_id,
                });
            }
            CanvasContextMenuAction::MoveOpenLayerStyleDialog => {
                self.open_layer_style_dialog(state, doc.active_layer_id);
            }
            CanvasContextMenuAction::MoveCopyLayerStyle => {
                if let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) {
                    self.copied_layer_style = Some((
                        layer.opacity_pct,
                        layer.fill_pct,
                        layer.blend_mode,
                        layer.style.clone(),
                    ));
                }
            }
            CanvasContextMenuAction::MovePasteLayerStyle => {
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
            }
            CanvasContextMenuAction::MoveDeleteActiveLayer => {
                self.dispatch(AppCommand::RemoveLayer {
                    id: doc.active_layer_id,
                });
            }

            // SelectShape
            CanvasContextMenuAction::SelectShapeConvertTextToPath => {
                self.convert_selected_text_to_path(state);
            }
            CanvasContextMenuAction::SelectShapeRasterizeText => {
                self.rasterize_selected_text_objects(doc, "Rasterize Text");
            }
            CanvasContextMenuAction::SelectShapeTransformAgain => {
                self.apply_transform_again(state, s);
            }
            CanvasContextMenuAction::SelectShapeBoolean(op) => {
                let (core_op, label) = match op {
                    UiPathBooleanOp::Union => (BooleanPathOp::Union, "Unite Paths"),
                    UiPathBooleanOp::Subtract => (BooleanPathOp::Subtract, "Subtract Paths"),
                    UiPathBooleanOp::Intersect => (BooleanPathOp::Intersect, "Intersect Paths"),
                    UiPathBooleanOp::Exclude => (BooleanPathOp::Exclude, "Exclude Paths"),
                };
                self.apply_boolean_vector_paths(state, core_op, label);
            }
            CanvasContextMenuAction::SelectShapeExpandStroke => {
                self.apply_expand_or_offset_vector_paths(state, None, "Expand Stroke");
            }
            CanvasContextMenuAction::SelectShapeOffsetOut => {
                self.apply_expand_or_offset_vector_paths(state, Some(8), "Offset Path (+8 px)");
            }
            CanvasContextMenuAction::SelectShapeJoin => {
                self.apply_join_selected_vector_paths(state);
            }
            CanvasContextMenuAction::SelectShapeBlendOp(op) => match op {
                UiBlendPathOp::Make => self.make_blend_from_selection(state),
                UiBlendPathOp::OpenOptions => self.open_blend_options_dialog(state),
                UiBlendPathOp::ReplaceSpine => self.replace_selected_blend_spine(state),
                UiBlendPathOp::ReverseSpine => self.reverse_selected_blend_spine(state),
                UiBlendPathOp::ReverseStack => self.reverse_selected_blend_stack(state),
                UiBlendPathOp::Expand => self.expand_selected_blend(state),
                UiBlendPathOp::Release => self.release_selected_blend(state),
            },
            CanvasContextMenuAction::SelectShapeToSelection => {
                self.vector_shapes_to_selection(state);
            }
            CanvasContextMenuAction::SelectShapeDuplicate => {
                self.duplicate_selected_vector_shapes(state, s);
            }
            CanvasContextMenuAction::SelectShapeDelete => {
                self.delete_selected_vector_shapes(state, s);
            }

            // Direct Selection: Node
            CanvasContextMenuAction::DirectNodeToggleSmooth { item_idx, node_idx } => {
                if let Ok(lid) = self.check_vector_edit_target(doc) {
                    let before = self.snapshot_vector_items(lid);
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && let Some(item) = items.get_mut(item_idx)
                    {
                        toggle_node_smooth(item, node_idx);
                    }
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Toggle Smooth Node"));
                }
            }
            CanvasContextMenuAction::DirectNodeCusp { item_idx, node_idx } => {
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
            }
            CanvasContextMenuAction::DirectNodeSplitSegment { item_idx, node_idx } => {
                if let Ok(lid) = self.check_vector_edit_target(doc) {
                    let before = self.snapshot_vector_items(lid);
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && let Some(item) = items.get_mut(item_idx)
                    {
                        split_segment_at_midpoint(item, node_idx);
                    }
                    self.rerender_vector_layer(
                        doc,
                        lid,
                        Some(before),
                        Some("Split Vector Segment"),
                    );
                }
            }
            CanvasContextMenuAction::DirectNodeCutPath { item_idx, node_idx } => {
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
            }
            CanvasContextMenuAction::DirectNodeDelete { item_idx, node_idx } => {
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
            }

            // Direct Selection: Segment
            CanvasContextMenuAction::DirectSegmentSplit {
                item_idx,
                seg_idx,
                click_doc,
            } => {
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
                    self.rerender_vector_layer(
                        doc,
                        lid,
                        Some(before),
                        Some("Split Vector Segment"),
                    );
                }
            }
            CanvasContextMenuAction::DirectSegmentToLine { item_idx, seg_idx } => {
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
            }
            CanvasContextMenuAction::DirectSegmentToCurve { item_idx, seg_idx } => {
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
            }
            CanvasContextMenuAction::DirectSegmentDetach { item_idx, seg_idx } => {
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
            }
            CanvasContextMenuAction::DirectSegmentBreak { item_idx, seg_idx } => {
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
            }
            CanvasContextMenuAction::DirectSegmentToggleClosed { item_idx } => {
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
            }

            // Direct Selection: Corner
            CanvasContextMenuAction::DirectCornerReset {
                item_id,
                corner_idx,
            } => {
                if let Ok(lid) = self.check_vector_edit_target(doc) {
                    let before = self.snapshot_vector_items(lid);
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && let Some(item) = items.iter_mut().find(|it| it.id == item_id)
                    {
                        item.set_live_corner_radius(Some(corner_idx), 0.0);
                    }
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Reset Corner Radius"));
                }
            }
            CanvasContextMenuAction::DirectCornerApplyAll {
                item_id,
                current_radius,
            } => {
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
            }

            // Eyedropper
            CanvasContextMenuAction::EyedropperCopyHex(hex) => {
                ctx.copy_text(hex);
            }
            CanvasContextMenuAction::EyedropperSetSampleRadius(radius) => {
                self.eyedropper_tool.sample_radius = radius;
            }
            CanvasContextMenuAction::EyedropperToggleSampleAllLayers => {
                self.eyedropper_tool.sample_all_layers = !self.eyedropper_tool.sample_all_layers;
            }

            // View Navigation
            CanvasContextMenuAction::ViewFitCanvas => {
                let ppp = ctx.pixels_per_point();
                let vp = self.last_viewport_rect;
                let doc_size = Vec2::new(doc.width as f32, doc.height as f32);
                if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                    v.fit_to_view(vp, doc_size, ppp);
                    let pct = v.view_zoom_pct(ppp);
                    self.sync_core_zoom_pct(pct);
                }
            }
            CanvasContextMenuAction::ViewActualSize => {
                let ppp = ctx.pixels_per_point();
                let vp = self.last_viewport_rect;
                let doc_size = Vec2::new(doc.width as f32, doc.height as f32);
                if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                    v.set_view_zoom_centered(100.0, ppp, vp, doc_size);
                    self.sync_core_zoom_pct(100.0);
                }
            }
            CanvasContextMenuAction::ViewZoom200 => {
                let ppp = ctx.pixels_per_point();
                let vp = self.last_viewport_rect;
                let doc_size = Vec2::new(doc.width as f32, doc.height as f32);
                if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                    v.set_view_zoom_centered(200.0, ppp, vp, doc_size);
                    self.sync_core_zoom_pct(200.0);
                }
            }
            CanvasContextMenuAction::ViewResetRotation => {
                if let Some(v) = self.views_by_doc.get_mut(&doc.id) {
                    v.angle_deg = 0.0;
                }
            }
            CanvasContextMenuAction::ViewToggleMirror => {
                self.toggle_active_mirror_x(state);
            }
        }
    }
}
