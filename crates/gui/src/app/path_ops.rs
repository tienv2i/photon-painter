use super::*;

impl PainterGuiApp {
    pub(super) fn commit_pen_draft(
        &mut self,
        doc: &DocumentTab,
        state: &AppState,
        closed: bool,
        s: &Strings,
    ) {
        let id = self.alloc_vector_item_id();
        if let Some(item) =
            self.pen_tool
                .build_draft_item(id, closed, state.fg_color, state.bg_color)
        {
            self.pen_tool.clear_draft();
            self.commit_vector_or_paint_item(doc, item, "Pen Path", s);
        } else {
            self.pen_tool.clear_draft();
        }
    }

    pub(super) fn active_vector_target_items(&self, doc: &DocumentTab) -> Option<(u64, Vec<u64>)> {
        let layer = doc.layers.iter().find(|l| l.id == doc.active_layer_id)?;
        if layer.kind != LayerNodeKind::Vector
            || Self::is_layer_effectively_locked_in(&doc.layers, layer)
        {
            return None;
        }
        let items = self.vector_layers.get(&layer.id)?;
        if items.is_empty() {
            return None;
        }
        let selected: Vec<u64> = if !self.select_shape_tool.selected_ids.is_empty() {
            self.select_shape_tool
                .selected_ids
                .iter()
                .copied()
                .filter(|id| items.iter().any(|it| it.id == *id && it.is_editable()))
                .collect()
        } else {
            items
                .iter()
                .filter(|it| it.is_editable())
                .map(|it| it.id)
                .collect()
        };
        if selected.is_empty() {
            None
        } else {
            Some((layer.id, selected))
        }
    }

    pub(super) fn path_to_selection(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            self.status_notice = Some("Select a Vector layer with paths first".to_owned());
            return;
        };
        let Some(items) = self.vector_layers.get(&lid) else {
            return;
        };
        let subset: Vec<VectorShapeItem> = items
            .iter()
            .filter(|it| target_ids.contains(&it.id))
            .cloned()
            .collect();
        let new_mask = rasterize_vector_items_to_selection_mask_with_text(
            &subset,
            doc.width,
            doc.height,
            rasterize_vector_text_item,
        );
        if new_mask.is_empty() {
            self.status_notice = Some("Selected path has no fillable area".to_owned());
            return;
        }
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|s| s.raw_mask().to_vec());
        let after = Some(new_mask.raw_mask().to_vec());
        self.selections_by_doc.insert(doc.id, new_mask);
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Path to Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
        self.status_notice = Some("Selection created from path".to_owned());
    }

    pub(super) fn selection_to_path(&mut self, state: &AppState) {
        self.commit_move_floating_selection();
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(sel) = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .cloned()
        else {
            self.status_notice = Some("No active selection to convert to path".to_owned());
            return;
        };
        let mut next_id = self.next_vector_item_id;
        let items = selection_to_vector_paths(&sel, 1.5, state.fg_color, None, || {
            let id = next_id;
            next_id = next_id.saturating_add(1);
            id
        });
        self.next_vector_item_id = next_id;
        if items.is_empty() {
            self.status_notice = Some("Could not trace path from selection".to_owned());
            return;
        }
        self.dispatch(AppCommand::AddLayerOfKind {
            kind: LayerNodeKind::Vector,
            name: Some("Selection Path".to_owned()),
            parent_id: None,
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let new_lid = udoc.active_layer_id;
            let sel_ids: Vec<u64> = items.iter().map(|it| it.id).collect();
            self.vector_layers.insert(new_lid, items.clone());
            self.select_shape_tool.selected_ids = sel_ids;
            self.rerender_vector_layer(udoc, new_lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: udoc.id,
                label: "Selection to Path".to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: udoc.id,
                    layer_id: new_lid,
                    before: Vec::new(),
                    after: items,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: udoc.id });
            self.status_notice = Some("Path created from selection".to_owned());
        }
    }

    pub(super) fn find_or_create_paint_target_for_path(
        &mut self,
        doc: &DocumentTab,
    ) -> Option<(u64, bool)> {
        if let Some(pos) = doc.layers.iter().position(|l| l.id == doc.active_layer_id)
            && let Some(paint) = doc.layers[pos + 1..].iter().find(|l| {
                l.kind == LayerNodeKind::Paint
                    && is_layer_effectively_visible(&doc.layers, l)
                    && !Self::is_layer_effectively_locked_in(&doc.layers, l)
            })
        {
            return Some((paint.id, paint.alpha_locked));
        }
        self.dispatch(AppCommand::AddLayer {
            name: Some("Path Raster".to_owned()),
        });
        let updated = self.host.core.latest_snapshot();
        updated
            .active_document()
            .map(|udoc| (udoc.active_layer_id, false))
    }

    pub(super) fn fill_active_path(&mut self, state: &AppState) {
        let Some(doc) = state.active_document().cloned() else {
            return;
        };
        let Some((vlid, target_ids)) = self.active_vector_target_items(&doc) else {
            self.status_notice = Some("Select a Vector layer with paths first".to_owned());
            return;
        };
        let subset: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&vlid)
            .map(|items| {
                items
                    .iter()
                    .filter(|it| target_ids.contains(&it.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if subset.is_empty() {
            return;
        }
        let Some((paint_lid, alpha_locked)) = self.find_or_create_paint_target_for_path(&doc)
        else {
            return;
        };
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let params = EditFillParams {
            content: EditFillContent::Foreground,
            fg_color: state.fg_color,
            bg_color: state.bg_color,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            preserve_transparency: alpha_locked,
            pattern_scale_pct: 100.0,
            pattern_offset_x: 0,
            pattern_offset_y: 0,
        };
        let undo_opt = {
            let buf = &mut self
                .layer_pixels
                .entry(paint_lid)
                .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                .2;
            fill_vector_paths_onto_rgba(
                doc.id,
                paint_lid,
                buf,
                doc.width,
                doc.height,
                &subset,
                &params,
                None,
                alpha_locked,
            )
        };
        if let Some(undo) = undo_opt {
            self.update_layer_texture_partial(paint_lid, undo.rect);
            self.push_pixel_undo("Fill Path", undo);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some("Fill Path applied".to_owned());
        }
    }

    pub(super) fn stroke_active_path(
        &mut self,
        state: &AppState,
        use_current_brush: bool,
        simulate_pressure: bool,
    ) {
        let Some(doc) = state.active_document().cloned() else {
            return;
        };
        let Some((vlid, target_ids)) = self.active_vector_target_items(&doc) else {
            self.status_notice = Some("Select a Vector layer with paths first".to_owned());
            return;
        };
        let subset: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&vlid)
            .map(|items| {
                items
                    .iter()
                    .filter(|it| target_ids.contains(&it.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if subset.is_empty() {
            return;
        }
        let Some((paint_lid, alpha_locked)) = self.find_or_create_paint_target_for_path(&doc)
        else {
            return;
        };
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let brush_params = if use_current_brush {
            let mut bp = self.build_active_brush_params(state, alpha_locked, false);
            if simulate_pressure {
                bp.style.shape_dynamics_enabled = true;
                bp.style.start_taper_pct = bp.style.start_taper_pct.max(30);
                bp.style.end_taper_pct = bp.style.end_taper_pct.max(30);
            }
            bp
        } else {
            let mut bp = self.build_active_brush_params(state, alpha_locked, false);
            bp.tip_shape = painter_protocol::BrushTipShape::Round;
            bp.hardness = 1.0;
            bp.opacity = 1.0;
            bp.flow = 1.0;
            bp.spacing = 0.08;
            bp.size = subset
                .first()
                .map(|it| it.stroke_width.max(1.0))
                .unwrap_or(2.0);
            bp.blend_mode = BlendMode::Normal;
            bp.style = BrushStyleConfig::default();
            bp.custom_tip = None;
            bp.art_ribbon = None;
            bp.roundness = 1.0;
            bp.angle_deg = 0.0;
            bp
        };
        let undo_opt = {
            let buf = &mut self
                .layer_pixels
                .entry(paint_lid)
                .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                .2;
            let sel_clip = self
                .selections_by_doc
                .get(&doc.id)
                .filter(|m| !m.is_empty());
            stroke_vector_paths_onto_rgba(
                doc.id,
                paint_lid,
                buf,
                doc.width,
                doc.height,
                &subset,
                &brush_params,
                sel_clip,
            )
        };
        if let Some(undo) = undo_opt {
            self.update_layer_texture_partial(paint_lid, undo.rect);
            self.push_pixel_undo(
                if use_current_brush {
                    "Stroke Path with Brush"
                } else {
                    "Stroke Path"
                },
                undo,
            );
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some("Stroke Path applied".to_owned());
        }
    }

    pub(super) fn mutate_active_vector_paths(
        &mut self,
        state: &AppState,
        label: &str,
        mut f: impl FnMut(&mut VectorShapeItem) -> bool,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let mut after = before.clone();
        let mut changed = false;
        for it in &mut after {
            if target_ids.contains(&it.id) && f(it) {
                changed = true;
            }
        }
        if changed {
            self.vector_layers.insert(lid, after.clone());
            self.rerender_vector_layer(doc, lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some(label.to_owned());
        }
    }

    pub(super) fn apply_expand_or_offset_vector_paths(
        &mut self,
        state: &AppState,
        offset_px: Option<i32>,
        label: &str,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let mut after: Vec<VectorShapeItem> = Vec::with_capacity(before.len());
        let mut new_selected: Vec<u64> = Vec::new();
        let mut changed = false;
        let mut next_id = self.next_vector_item_id;
        for it in &before {
            if !target_ids.contains(&it.id) || it.is_text() {
                after.push(it.clone());
                continue;
            }
            let generated = match offset_px {
                None => painter_core::engine::expand_vector_stroke(
                    it,
                    &mut next_id,
                    doc.width,
                    doc.height,
                ),
                Some(px) => painter_core::engine::offset_vector_path(
                    it,
                    &mut next_id,
                    px,
                    doc.width,
                    doc.height,
                ),
            };
            if generated.is_empty() {
                after.push(it.clone());
            } else {
                changed = true;
                for g in generated {
                    new_selected.push(g.id);
                    after.push(g);
                }
            }
        }
        if changed {
            self.next_vector_item_id = next_id;
            self.vector_layers.insert(lid, after.clone());
            self.select_shape_tool.selected_ids = new_selected;
            self.rerender_vector_layer(doc, lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some(label.to_owned());
        }
    }

    pub(super) fn apply_join_selected_vector_paths(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            return;
        };
        if target_ids.len() < 2 {
            self.status_notice = Some("Select 2 open paths to join".to_owned());
            return;
        }
        let before = self.snapshot_vector_items(lid);
        let open_selected: Vec<&VectorShapeItem> = before
            .iter()
            .filter(|it| target_ids.contains(&it.id) && !it.closed && !it.is_text())
            .collect();
        if open_selected.len() < 2 {
            self.status_notice = Some("Select at least 2 open paths to join".to_owned());
            return;
        }
        let mut merged = open_selected[0].clone();
        let consumed: Vec<u64> = open_selected.iter().map(|it| it.id).collect();
        for next in &open_selected[1..] {
            let id = self.alloc_vector_item_id();
            if let Some(j) = painter_core::engine::join_vector_paths(&merged, next, id) {
                merged = j;
            }
        }
        let new_id = merged.id;
        let mut after: Vec<VectorShapeItem> = before
            .iter()
            .filter(|it| !consumed.contains(&it.id))
            .cloned()
            .collect();
        after.push(merged);
        self.vector_layers.insert(lid, after.clone());
        self.select_shape_tool.selected_ids = vec![new_id];
        self.rerender_vector_layer(doc, lid, None, None);
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: "Join Open Paths".to_owned(),
            deltas: vec![UndoDelta::VectorLayerPatch {
                doc_id: doc.id,
                layer_id: lid,
                before,
                after,
            }],
        });
        self.dispatch(AppCommand::MarkDirty { id: doc.id });
        self.status_notice = Some("Joined open paths".to_owned());
    }

    pub(super) fn apply_cut_selected_vector_node(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        let Some(&(item_id, node_idx)) = self.select_shape_tool.selected_nodes.first() else {
            self.status_notice =
                Some("Select an anchor node in Direct Selection to cut".to_owned());
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let mut after = Vec::with_capacity(before.len() + 1);
        let mut new_ids = Vec::new();
        let mut next_id = self.next_vector_item_id;
        let mut changed = false;
        for it in &before {
            if it.id == item_id && !it.is_text() {
                let parts =
                    painter_core::engine::cut_vector_path_at_node(it, node_idx, &mut next_id);
                if parts.is_empty() {
                    after.push(it.clone());
                } else {
                    changed = true;
                    for p in parts {
                        new_ids.push(p.id);
                        after.push(p);
                    }
                }
            } else {
                after.push(it.clone());
            }
        }
        if changed {
            self.next_vector_item_id = next_id;
            self.vector_layers.insert(lid, after.clone());
            self.select_shape_tool.selected_ids = new_ids;
            self.select_shape_tool.selected_nodes.clear();
            self.rerender_vector_layer(doc, lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Cut Path at Node".to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some("Cut path at selected node".to_owned());
        }
    }

    pub(super) fn apply_boolean_vector_paths(
        &mut self,
        state: &AppState,
        op: BooleanPathOp,
        label: &str,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let closed_targets: Vec<VectorShapeItem> = before
            .iter()
            .filter(|it| {
                target_ids.contains(&it.id) && it.closed && !it.is_text() && it.nodes.len() >= 3
            })
            .cloned()
            .collect();
        if closed_targets.len() < 2 {
            self.status_notice =
                Some("Select at least 2 closed paths for Boolean operation".to_owned());
            return;
        }
        let target_set: std::collections::BTreeSet<u64> =
            closed_targets.iter().map(|it| it.id).collect();
        let insert_pos = before
            .iter()
            .position(|it| target_set.contains(&it.id))
            .unwrap_or(before.len());
        let mut next_id = self.next_vector_item_id;
        let result_paths =
            boolean_vector_paths(&closed_targets, op, &mut next_id, doc.width, doc.height);
        self.next_vector_item_id = next_id;

        let new_ids: Vec<u64> = result_paths.iter().map(|it| it.id).collect();
        let mut after: Vec<VectorShapeItem> = before
            .iter()
            .filter(|it| !target_set.contains(&it.id))
            .cloned()
            .collect();
        let pos = insert_pos.min(after.len());
        for (offset, item) in result_paths.into_iter().enumerate() {
            after.insert(pos + offset, item);
        }
        self.vector_layers.insert(lid, after.clone());
        self.select_shape_tool.active_doc_id = Some(doc.id);
        self.select_shape_tool.active_layer_id = Some(lid);
        self.select_shape_tool.selected_ids = new_ids;
        self.rerender_vector_layer(doc, lid, None, None);
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: label.to_owned(),
            deltas: vec![UndoDelta::VectorLayerPatch {
                doc_id: doc.id,
                layer_id: lid,
                before,
                after,
            }],
        });
        self.dispatch(AppCommand::MarkDirty { id: doc.id });
        self.status_notice = Some(label.to_owned());
    }

    pub(super) fn convert_selected_text_to_path(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, text_ids)) = self.selected_text_items_on_active_layer(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let text_set: std::collections::BTreeSet<u64> = text_ids.into_iter().collect();
        let mut after = Vec::with_capacity(before.len());
        let mut new_ids = Vec::new();
        let mut converted_any = false;
        let mut next_id = self.next_vector_item_id;
        for item in &before {
            if text_set.contains(&item.id)
                && item.is_text()
                && let Some(bmp) = rasterize_vector_text_item(item)
            {
                let paths = rasterized_text_to_vector_paths(item, &bmp, &mut next_id);
                if !paths.is_empty() {
                    converted_any = true;
                    for p in paths {
                        new_ids.push(p.id);
                        after.push(p);
                    }
                    continue;
                }
            }
            after.push(item.clone());
        }
        self.next_vector_item_id = next_id;
        if converted_any {
            self.vector_layers.insert(lid, after.clone());
            self.select_shape_tool.active_doc_id = Some(doc.id);
            self.select_shape_tool.active_layer_id = Some(lid);
            self.select_shape_tool.selected_ids = new_ids;
            self.rerender_vector_layer(doc, lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Convert Text to Path".to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some("Converted Text to editable Path".to_owned());
        }
    }

    pub(super) fn reorder_active_vector_paths(&mut self, state: &AppState, op: PathOrderOp) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let mut after = before.clone();
        if reorder_vector_items(&mut after, &target_ids, op) {
            self.vector_layers.insert(lid, after.clone());
            self.rerender_vector_layer(doc, lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Reorder Path".to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    pub(super) fn duplicate_active_vector_paths(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let mut after = before.clone();
        let mut new_ids = Vec::new();
        for it in &before {
            if target_ids.contains(&it.id) {
                let mut dup = it.clone();
                dup.id = self.alloc_vector_item_id();
                translate_vector_item(&mut dup, 12.0, 12.0);
                new_ids.push(dup.id);
                after.push(dup);
            }
        }
        if !new_ids.is_empty() {
            self.vector_layers.insert(lid, after.clone());
            self.select_shape_tool.selected_ids = new_ids;
            self.rerender_vector_layer(doc, lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Duplicate Path".to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    pub(super) fn delete_active_vector_paths(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some((lid, target_ids)) = self.active_vector_target_items(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let mut after = before.clone();
        after.retain(|it| !target_ids.contains(&it.id));
        if after.len() != before.len() {
            self.vector_layers.insert(lid, after.clone());
            self.select_shape_tool.selected_ids.clear();
            self.rerender_vector_layer(doc, lid, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Delete Path".to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }
}
