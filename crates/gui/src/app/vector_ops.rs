use super::*;

impl PainterGuiApp {
    pub(super) fn check_shape_or_pen_target(
        &self,
        doc: &DocumentTab,
    ) -> Result<LayerNodeKind, EditBlockReason> {
        let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) else {
            return if self.vector_draw_target == VectorDrawTarget::VectorLayer {
                Ok(LayerNodeKind::Vector)
            } else {
                Err(EditBlockReason::NoActiveLayer)
            };
        };
        let is_editable_vector = layer.kind == LayerNodeKind::Vector
            && is_layer_effectively_visible(&doc.layers, layer)
            && !layer.locked;
        if is_editable_vector {
            return Ok(LayerNodeKind::Vector);
        }
        // When Vector Layer mode is active, drawing on any non-Vector (or locked/hidden) layer
        // will automatically create a fresh Vector layer above it on commit.
        if self.vector_draw_target == VectorDrawTarget::VectorLayer {
            return Ok(LayerNodeKind::Vector);
        }
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return Err(EditBlockReason::LayerHidden);
        }
        if layer.locked {
            return Err(EditBlockReason::LayerLocked);
        }
        match layer.kind {
            LayerNodeKind::Paint | LayerNodeKind::Vector => Ok(layer.kind),
            kind if kind.is_group() => Err(EditBlockReason::GroupNotPaintable),
            _ => Err(EditBlockReason::NonRasterLayer),
        }
    }

    pub(super) fn check_vector_edit_target(
        &self,
        doc: &DocumentTab,
    ) -> Result<u64, EditBlockReason> {
        let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) else {
            return Err(EditBlockReason::NoActiveLayer);
        };
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return Err(EditBlockReason::LayerHidden);
        }
        if layer.locked {
            return Err(EditBlockReason::LayerLocked);
        }
        if layer.kind == LayerNodeKind::Vector {
            Ok(layer.id)
        } else if layer.kind.is_group() {
            Err(EditBlockReason::GroupNotPaintable)
        } else {
            Err(EditBlockReason::NonRasterLayer)
        }
    }

    pub(super) fn snapshot_layer_pixels(&self, doc: &DocumentTab, layer_id: u64) -> Vec<u8> {
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        self.layer_pixels
            .get(&layer_id)
            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| vec![0u8; byte_len])
    }

    /// Re-render a Vector Layer after its `VectorShapeItem`s changed and commit a
    /// `UndoDelta::VectorLayerPatch` so Undo/Redo restores the geometry itself (not just pixels).
    pub(super) fn rerender_vector_layer(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        before_items: Option<Vec<VectorShapeItem>>,
        undo_label: Option<&str>,
    ) {
        self.vector_live_edit_cache = None;
        let after_items = self
            .vector_layers
            .get(&layer_id)
            .cloned()
            .unwrap_or_default();
        let editing_hidden_id = self
            .text_tool
            .editing_target
            .and_then(|(lid, iid)| (lid == layer_id).then_some(iid));
        let rendered = if let Some(hidden_id) = editing_hidden_id {
            let visible_items: Vec<VectorShapeItem> = after_items
                .iter()
                .filter(|it| it.id != hidden_id)
                .cloned()
                .collect();
            render_vector_layer_rgba_with_text(
                &visible_items,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            )
        } else {
            render_vector_layer_rgba_with_text(
                &after_items,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            )
        };
        self.layer_pixels
            .insert(layer_id, (doc.width, doc.height, rendered));
        self.reupload_layer_texture_full(layer_id);

        if let (Some(before), Some(label)) = (before_items, undo_label)
            && before != after_items
        {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id,
                    before,
                    after: after_items,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    pub(super) fn snapshot_vector_items(&self, layer_id: u64) -> Vec<VectorShapeItem> {
        self.vector_layers
            .get(&layer_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Restore a Vector Layer from an `UndoDelta::VectorLayerPatch` snapshot: swap the
    /// authoritative geometry, re-render the RGBA layer, reupload the GPU texture, and drop any
    /// Pen node-edit selection that no longer references a valid shape/node.
    pub(super) fn restore_vector_layer_snapshot(
        &mut self,
        layer_id: u64,
        w: u32,
        h: u32,
        items: Vec<VectorShapeItem>,
    ) {
        self.vector_layers.insert(layer_id, items.clone());
        let rendered = render_vector_layer_rgba_with_text(&items, w, h, rasterize_vector_text_item);
        self.layer_pixels.insert(layer_id, (w, h, rendered));
        self.reupload_layer_texture_full(layer_id);

        // Drop stale Pen node-edit selections against the restored snapshot.
        if self
            .pen_tool
            .selected_item_idx
            .is_some_and(|idx| idx >= items.len())
        {
            self.pen_tool.selected_item_idx = None;
            self.pen_tool.selected_node_idx = None;
            self.pen_tool.node_menu = None;
            self.pen_tool.drag_target = PenNodeDragTarget::None;
            self.pen_tool.drag_before_items = None;
        } else if let (Some(idx), Some(node_idx)) = (
            self.pen_tool.selected_item_idx,
            self.pen_tool.selected_node_idx,
        ) && items
            .get(idx)
            .is_some_and(|item| node_idx >= item.nodes.len())
        {
            self.pen_tool.selected_node_idx = None;
        }

        // Drop stale object-level (SelectShape) selections against the restored snapshot.
        if self.select_shape_tool.active_layer_id == Some(layer_id) {
            let live_ids: Vec<u64> = items.iter().map(|item| item.id).collect();
            self.select_shape_tool.prune(&live_ids);
        }
    }

    /// Keep the object-level selection scoped to the active document/layer; switching either
    /// clears the selection so ids never leak across documents or layers.
    pub(super) fn pick_vector_on_canvas(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
    ) -> Option<(u64, usize)> {
        for layer in &doc.layers {
            if layer.kind == LayerNodeKind::Vector
                && layer.opacity_pct > 0
                && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
                && is_layer_effectively_visible(&doc.layers, layer)
                && let Some(items) = self.vector_layers.get(&layer.id)
                && let Some(index) = hit_test_vector_item(tf, items, pointer, 9.0)
            {
                return Some((layer.id, index));
            }
        }
        None
    }

    pub(super) fn reveal_vector_layer(&self, doc: &DocumentTab, layer_id: u64) {
        let mut next = Some(layer_id);
        for _ in 0..doc.layers.len() {
            let Some(layer) = doc.layers.iter().find(|layer| Some(layer.id) == next) else {
                break;
            };
            if !layer.expanded && (layer.kind.is_group() || layer.kind == LayerNodeKind::Vector) {
                self.dispatch(AppCommand::ToggleGroupExpanded { id: layer.id });
            }
            next = layer.parent_id;
        }
    }

    pub(super) fn activate_canvas_vector_layer(&mut self, doc: &DocumentTab, layer_id: u64) {
        if doc.active_layer_id != layer_id {
            self.dispatch(AppCommand::SelectLayer { id: layer_id });
        }
        self.select_shape_tool.active_doc_id = Some(doc.id);
        self.select_shape_tool.active_layer_id = Some(layer_id);
        self.select_shape_tool.sync_legacy_ids();
        self.reveal_vector_layer(doc, layer_id);
    }

    /// Build a collision-free temporary slice `(items, ids)` of all selected vector objects across
    /// all Vector layers for unified OBB, bounds, and overlay rendering.
    pub(super) fn collect_selected_vector_items_for_bounds(
        &self,
    ) -> (Vec<VectorShapeItem>, Vec<u64>) {
        let mut items = Vec::with_capacity(self.select_shape_tool.selected_objects.len());
        let mut ids = Vec::with_capacity(self.select_shape_tool.selected_objects.len());
        for (idx, &(lid, iid)) in self.select_shape_tool.selected_objects.iter().enumerate() {
            if let Some(list) = self.vector_layers.get(&lid)
                && let Some(it) = list.iter().find(|it| it.id == iid && it.is_editable())
            {
                let mut cloned = it.clone();
                let uid = (idx as u64) + 1;
                cloned.id = uid;
                items.push(cloned);
                ids.push(uid);
            }
        }
        (items, ids)
    }

    /// Sync `MoveToolState.selected_targets` with `select_shape_tool.selected_objects`.
    pub(super) fn sync_move_targets_from_select_shape(&mut self) {
        if self.select_shape_tool.selected_objects.is_empty() {
            return;
        }
        self.move_tool.set_targets(
            self.select_shape_tool
                .selected_objects
                .iter()
                .map(|&(layer_id, item_id)| MoveTarget::VectorObject { layer_id, item_id })
                .collect(),
        );
    }

    pub(super) fn selected_shape_ids_in_layer(&self, layer_id: u64, tool: ToolId) -> Vec<u64> {
        if tool == ToolId::Move {
            self.move_tool
                .selected_targets
                .iter()
                .filter_map(|target| match *target {
                    MoveTarget::VectorObject {
                        layer_id: lid,
                        item_id,
                    } if lid == layer_id => Some(item_id),
                    _ => None,
                })
                .collect()
        } else {
            let mut ids = self.select_shape_tool.selected_ids_for_layer(layer_id);
            if self.select_shape_tool.active_layer_id == Some(layer_id)
                && self.select_shape_tool.mode == PathSelectMode::DirectSelection
            {
                for &(id, _) in &self.select_shape_tool.selected_nodes {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            ids
        }
    }

    pub(super) fn promote_vector_shape(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        index: usize,
        raster: bool,
    ) {
        use painter_core::engine::history::AddedLayerContent;

        let before = self.snapshot_vector_items(layer_id);
        let Some(item) = before.get(index).cloned().filter(|item| item.is_editable()) else {
            return;
        };
        self.dispatch(AppCommand::SelectLayer { id: layer_id });
        self.dispatch(AppCommand::AddLayerOfKind {
            kind: if raster {
                LayerNodeKind::Paint
            } else {
                LayerNodeKind::Vector
            },
            name: Some(item.display_name()),
            parent_id: None,
        });
        let state = self.host.core.latest_snapshot();
        let Some(next) = state.active_document() else {
            return;
        };
        let root_id = next.active_layer_id;
        let Some(layer_index) = next
            .layers
            .iter()
            .position(|layer| layer.id == root_id && layer.id != layer_id)
        else {
            return;
        };
        let mut after = before.clone();
        after.remove(index);
        let (pixels, vector_items) = if raster {
            let pixels = render_vector_layer_rgba_with_text(
                std::slice::from_ref(&item),
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            );
            let pixels = (doc.width, doc.height, pixels);
            self.layer_pixels.insert(root_id, pixels.clone());
            (Some(pixels), None)
        } else {
            self.restore_vector_layer_snapshot(root_id, doc.width, doc.height, vec![item.clone()]);
            (None, Some(vec![item]))
        };
        self.commit_vector_items(doc, layer_id, after.clone(), None, None);
        let mut deltas = vec![UndoDelta::AddedLayerSubtree {
            doc_id: doc.id,
            index: layer_index,
            root_id,
            previous_active_id: doc.active_layer_id,
            content: vec![AddedLayerContent {
                layer: next.layers[layer_index].clone(),
                pixels,
                vector_items,
            }],
        }];
        if before != after {
            deltas.push(UndoDelta::VectorLayerPatch {
                doc_id: doc.id,
                layer_id,
                before,
                after,
            });
        }
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: if raster {
                "Convert to Paint Layer"
            } else {
                "Extract to Vector Layer"
            }
            .into(),
            deltas,
        });
        self.select_shape_tool.clear();
        self.move_tool.set_single_layer(root_id);
    }

    pub(super) fn sync_select_shape_scope(&mut self, doc: &DocumentTab) {
        if self.select_shape_tool.active_doc_id != Some(doc.id) {
            self.select_shape_tool.active_doc_id = Some(doc.id);
            self.select_shape_tool.active_layer_id = Some(doc.active_layer_id);
            self.select_shape_tool.clear();
            self.select_shape_drag = None;
            return;
        }
        if self.select_shape_tool.active_layer_id != Some(doc.active_layer_id) {
            self.select_shape_tool.active_layer_id = Some(doc.active_layer_id);
            self.select_shape_tool.selected_nodes.clear();
            self.select_shape_tool.selected_segment = None;
            self.select_shape_tool.clear_direct_drag();
        }
        self.select_shape_tool
            .selected_objects
            .retain(|&(lid, iid)| {
                doc.layers
                    .iter()
                    .any(|l| l.id == lid && l.kind == LayerNodeKind::Vector)
                    && self.vector_layers.get(&lid).is_some_and(|items| {
                        items.iter().any(|it| it.id == iid && it.is_editable())
                    })
            });
        self.select_shape_tool.sync_legacy_ids();
    }

    /// Apply a rebuilt `Vec<VectorShapeItem>` to `layer_id` with a live re-render and a single
    /// `UndoDelta::VectorLayerPatch` transaction when `before` is supplied and differs.
    pub(super) fn commit_vector_items(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        after_items: Vec<VectorShapeItem>,
        before_items: Option<Vec<VectorShapeItem>>,
        undo_label: Option<&str>,
    ) {
        self.vector_layers.insert(layer_id, after_items);
        self.rerender_vector_layer(doc, layer_id, before_items, undo_label);
    }

    /// Live preview during a SelectShape / DirectSelection / CornerWidget drag: uses
    /// [`VectorLiveEditCache`] (static backdrop below the lowest active item + dirty-rect partial
    /// GPU upload) so 2K–4K vector layers stay smooth at 60fps+ without touching history.
    pub(super) fn preview_vector_items_fast(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        items: Vec<VectorShapeItem>,
        active_ids: &[u64],
    ) {
        let w = doc.width;
        let h = doc.height;
        if w == 0 || h == 0 || active_ids.is_empty() || self.text_tool.editing_target.is_some() {
            self.vector_layers.insert(layer_id, items);
            self.rerender_vector_layer(doc, layer_id, None, None);
            return;
        }
        let Some(split_idx) = items.iter().position(|it| active_ids.contains(&it.id)) else {
            self.vector_layers.insert(layer_id, items);
            self.rerender_vector_layer(doc, layer_id, None, None);
            return;
        };

        let compute_dirty = |list: &[VectorShapeItem], ids: &[u64]| -> Option<PixelRect> {
            let b = combined_vector_bounds(list, ids)?;
            PixelRect::from_clamped(
                b[0].floor() as i32 - 4,
                b[1].floor() as i32 - 4,
                b[2].ceil() as i32 + 4,
                b[3].ceil() as i32 + 4,
                w,
                h,
            )
        };

        let new_dirty = compute_dirty(&items, active_ids);
        let cache_valid = self.vector_live_edit_cache.as_ref().is_some_and(|c| {
            c.layer_id == layer_id
                && c.width == w
                && c.height == h
                && c.split_idx == split_idx
                && c.active_ids == active_ids
        });

        let upload_rect = if cache_valid {
            let cache = self.vector_live_edit_cache.as_mut().unwrap();
            let restore_rect = match (cache.prev_dirty, new_dirty) {
                (Some(a), Some(b)) => Some(a.union(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            if let Some(rect) = restore_rect {
                let expected = (w as usize) * (h as usize) * 4;
                let entry = self
                    .layer_pixels
                    .entry(layer_id)
                    .or_insert_with(|| (w, h, cache.below_backdrop.clone()));
                if entry.0 != w || entry.1 != h || entry.2.len() != expected {
                    entry.0 = w;
                    entry.1 = h;
                    entry.2 = cache.below_backdrop.clone();
                } else {
                    let row_bytes = (rect.width() as usize) * 4;
                    let stride = (w as usize) * 4;
                    for y in rect.y0..rect.y1 {
                        let off = (y as usize) * stride + (rect.x0 as usize) * 4;
                        entry.2[off..off + row_bytes]
                            .copy_from_slice(&cache.below_backdrop[off..off + row_bytes]);
                    }
                }
                let upper = &items[split_idx..];
                render_vector_items_onto_rgba_with_text(
                    &mut entry.2,
                    upper,
                    w,
                    h,
                    rasterize_vector_text_item,
                );
            }
            cache.prev_dirty = new_dirty;
            restore_rect
        } else {
            let below_backdrop = render_vector_layer_rgba_with_text(
                &items[..split_idx],
                w,
                h,
                rasterize_vector_text_item,
            );
            let mut full_buf = below_backdrop.clone();
            render_vector_items_onto_rgba_with_text(
                &mut full_buf,
                &items[split_idx..],
                w,
                h,
                rasterize_vector_text_item,
            );
            self.layer_pixels.insert(layer_id, (w, h, full_buf));
            self.vector_live_edit_cache = Some(VectorLiveEditCache {
                layer_id,
                width: w,
                height: h,
                split_idx,
                active_ids: active_ids.to_vec(),
                below_backdrop,
                prev_dirty: new_dirty,
            });
            Some(PixelRect {
                x0: 0,
                y0: 0,
                x1: w,
                y1: h,
            })
        };

        self.vector_layers.insert(layer_id, items);
        if let Some(dirty) = upload_rect {
            self.update_layer_texture_partial(layer_id, dirty);
        }
    }

    /// Delete every shape in `selected_objects` across all Vector layers as one Undo transaction.
    pub(super) fn delete_selected_vector_shapes(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_objects.is_empty() {
            return;
        }
        let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(lid, iid) in &self.select_shape_tool.selected_objects {
            by_layer.entry(lid).or_default().push(iid);
        }
        let mut deltas = Vec::new();
        let mut blocked = false;
        for (lid, ids) in by_layer {
            if doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .is_none_or(|l| Self::is_layer_effectively_locked_in(&doc.layers, l))
            {
                blocked = true;
                continue;
            }
            let before = self.snapshot_vector_items(lid);
            let after: Vec<VectorShapeItem> = before
                .iter()
                .filter(|item| !ids.contains(&item.id) || !item.is_editable())
                .cloned()
                .collect();
            if before != after {
                self.vector_layers.insert(lid, after.clone());
                self.rerender_vector_layer(doc, lid, None, None);
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if deltas.is_empty() && blocked {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NonRasterLayer).to_owned());
            return;
        }
        self.select_shape_tool.selected_objects.clear();
        self.select_shape_tool.selected_ids.clear();
        self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
        self.select_shape_drag = None;
        self.pen_tool.selected_item_idx = None;
        self.pen_tool.selected_node_idx = None;
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Delete Vector Shapes".to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    /// Ctrl+A on a Vector Layer with SelectShape active: select every shape on the active layer.
    pub(super) fn select_all_vector_shapes(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.check_vector_edit_target(doc).is_err() {
            return;
        }
        let lid = doc.active_layer_id;
        let objs: Vec<(u64, u64)> = self
            .vector_layers
            .get(&lid)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.is_editable())
                    .map(|item| (lid, item.id))
                    .collect()
            })
            .unwrap_or_default();
        self.select_shape_tool.set_objects(doc.id, lid, objs);
        self.sync_move_targets_from_select_shape();
    }

    /// Ctrl+D: duplicate the selected shapes (+12, +12), select the copies, one Undo transaction.
    pub(super) fn duplicate_selected_vector_shapes(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_objects.is_empty() {
            return;
        }
        let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(lid, iid) in &self.select_shape_tool.selected_objects {
            by_layer.entry(lid).or_default().push(iid);
        }
        let mut deltas = Vec::new();
        let mut new_objs = Vec::new();
        let mut blocked = false;
        for (lid, ids) in by_layer {
            if doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .is_none_or(|l| Self::is_layer_effectively_locked_in(&doc.layers, l))
            {
                blocked = true;
                continue;
            }
            let before = self.snapshot_vector_items(lid);
            let mut copies: Vec<VectorShapeItem> = Vec::new();
            for item in before
                .iter()
                .filter(|item| item.is_editable() && ids.contains(&item.id))
            {
                let id = self.alloc_vector_item_id();
                let mut dup = item.clone();
                dup.id = id;
                translate_vector_item(&mut dup, 12.0, 12.0);
                new_objs.push((lid, id));
                copies.push(dup);
            }
            if !copies.is_empty() {
                let mut after = before.clone();
                after.extend(copies);
                self.vector_layers.insert(lid, after.clone());
                self.rerender_vector_layer(doc, lid, None, None);
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if deltas.is_empty() && blocked {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NonRasterLayer).to_owned());
            return;
        }
        if !new_objs.is_empty() {
            self.select_shape_tool
                .set_objects(doc.id, doc.active_layer_id, new_objs);
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Duplicate Vector Shapes".to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    /// Arrow-key nudge (1 px, or 10 px with Shift) of every selected shape, one Undo transaction.
    pub(super) fn nudge_selected_vector_shapes(&mut self, state: &AppState, dx: f32, dy: f32) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_objects.is_empty() {
            return;
        }
        let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(lid, iid) in &self.select_shape_tool.selected_objects {
            by_layer.entry(lid).or_default().push(iid);
        }
        let mut deltas = Vec::new();
        for (lid, ids) in by_layer {
            if doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .is_none_or(|l| Self::is_layer_effectively_locked_in(&doc.layers, l))
            {
                continue;
            }
            let before = self.snapshot_vector_items(lid);
            let mut after = before.clone();
            for item in after
                .iter_mut()
                .filter(|item| item.is_editable() && ids.contains(&item.id))
            {
                translate_vector_item(item, dx, dy);
            }
            if before != after {
                self.vector_layers.insert(lid, after.clone());
                self.rerender_vector_layer(doc, lid, None, None);
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Nudge Vector Shapes".to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    /// Apply an Inspector action (Fill / Stroke / Width / Arrange / Duplicate / Delete /
    /// To Selection) to every selected shape as one undoable Vector Layer patch.
    pub(super) fn apply_direct_select_inspector_action(
        &mut self,
        state: &AppState,
        action: DirectSelectInspectorAction,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        if self.select_shape_tool.selected_nodes.is_empty()
            && self.select_shape_tool.selected_segment.is_none()
        {
            return;
        }
        let before = self.snapshot_vector_items(lid);
        let mut items = before.clone();
        let selected = self.select_shape_tool.selected_nodes.clone();
        let selected_seg = self.select_shape_tool.selected_segment;
        let mut changed = false;
        let label = match action {
            DirectSelectInspectorAction::ToggleSmooth => {
                for (iid, nidx) in &selected {
                    if let Some(item) = items.iter_mut().find(|it| it.id == *iid) {
                        toggle_node_smooth(item, *nidx);
                        changed = true;
                    }
                }
                "Toggle Node Smooth"
            }
            DirectSelectInspectorAction::SetNodeCorner => {
                for (iid, nidx) in &selected {
                    if let Some(item) = items.iter_mut().find(|it| it.id == *iid) {
                        changed |= set_vector_node_kind(item, *nidx, VectorNodeKind::Corner);
                    }
                }
                "Convert Node to Corner"
            }
            DirectSelectInspectorAction::SetNodeCusp => {
                for (iid, nidx) in &selected {
                    if let Some(item) = items.iter_mut().find(|it| it.id == *iid) {
                        changed |= set_vector_node_kind(item, *nidx, VectorNodeKind::Cusp);
                    }
                }
                "Break Node Corner (Cusp)"
            }
            DirectSelectInspectorAction::SetNodeSmooth => {
                for (iid, nidx) in &selected {
                    if let Some(item) = items.iter_mut().find(|it| it.id == *iid) {
                        changed |= set_vector_node_kind(item, *nidx, VectorNodeKind::Smooth);
                    }
                }
                "Convert Node to Smooth"
            }
            DirectSelectInspectorAction::CutAtNode => {
                if let Some(&(iid, nidx)) = selected.first()
                    && let Some(pos) = items.iter().position(|it| it.id == iid)
                {
                    let mut next_id = self.next_vector_item_id;
                    let pieces = cut_vector_path_at_node(&items[pos], nidx, &mut next_id);
                    if !pieces.is_empty() {
                        self.next_vector_item_id = next_id;
                        let new_sel = if pieces.len() == 2 {
                            vec![(pieces[1].id, 0)]
                        } else {
                            vec![(pieces[0].id, 0)]
                        };
                        items.splice(pos..=pos, pieces);
                        self.select_shape_tool.selected_segment = None;
                        self.select_shape_tool.selected_nodes = new_sel;
                        changed = true;
                    }
                }
                "Cut Path at Node"
            }
            DirectSelectInspectorAction::SplitSegment => {
                let target = selected_seg
                    .map(|(iid, seg_idx, _)| (iid, seg_idx))
                    .or_else(|| selected.first().copied());
                if let Some((iid, nidx)) = target
                    && let Some(item) = items.iter_mut().find(|it| it.id == iid)
                {
                    let seg_count = if item.closed {
                        item.nodes.len()
                    } else {
                        item.nodes.len().saturating_sub(1)
                    };
                    if nidx < seg_count {
                        split_segment_at_midpoint(item, nidx);
                        self.select_shape_tool.selected_segment = None;
                        self.select_shape_tool.selected_nodes = vec![(iid, nidx + 1)];
                        changed = true;
                    }
                }
                "Split Path Segment"
            }
            DirectSelectInspectorAction::SegmentToLine => {
                if let Some((iid, seg_idx, _)) = selected_seg
                    && let Some(item) = items.iter_mut().find(|it| it.id == iid)
                {
                    changed = convert_segment_to_line(item, seg_idx);
                }
                "Convert Segment to Line"
            }
            DirectSelectInspectorAction::SegmentToCurve => {
                if let Some((iid, seg_idx, _)) = selected_seg
                    && let Some(item) = items.iter_mut().find(|it| it.id == iid)
                {
                    changed = convert_segment_to_curve(item, seg_idx);
                }
                "Convert Segment to Curve"
            }
            DirectSelectInspectorAction::BreakSegment => {
                if let Some((iid, seg_idx, _)) = selected_seg
                    && let Some(pos) = items.iter().position(|it| it.id == iid)
                    && let Some(pieces) =
                        break_vector_segment(&items[pos], seg_idx, &mut self.next_vector_item_id)
                {
                    items.splice(pos..=pos, pieces);
                    self.select_shape_tool.selected_segment = None;
                    self.select_shape_tool.selected_nodes.clear();
                    changed = true;
                }
                "Break Segment"
            }
            DirectSelectInspectorAction::DetachSegment => {
                if let Some((iid, seg_idx, _)) = selected_seg
                    && let Some(item) = items.iter().find(|it| it.id == iid)
                {
                    let new_id = self.alloc_vector_item_id();
                    if let Some(detached) = detach_vector_segment(item, seg_idx, new_id) {
                        items.push(detached);
                        self.select_shape_tool.selected_segment = Some((new_id, 0, 1));
                        self.select_shape_tool.selected_nodes = vec![(new_id, 0), (new_id, 1)];
                        changed = true;
                    }
                }
                "Detach Segment"
            }
            DirectSelectInspectorAction::JoinEndpoints => {
                if selected.len() == 2 {
                    changed = join_endpoints_with_segment(&mut items, selected[0], selected[1]);
                    if changed {
                        self.select_shape_tool.selected_segment = None;
                        self.select_shape_tool.selected_nodes.clear();
                    }
                }
                "Join Endpoints"
            }
            DirectSelectInspectorAction::ToggleClosed => {
                let mut touched_ids = Vec::new();
                for &(iid, _) in &selected {
                    if !touched_ids.contains(&iid) {
                        touched_ids.push(iid);
                    }
                }
                for iid in touched_ids {
                    if let Some(item) = items.iter_mut().find(|it| it.id == iid)
                        && item.nodes.len() >= 3
                    {
                        item.closed = !item.closed;
                        changed = true;
                    }
                }
                "Toggle Path Closed"
            }
            DirectSelectInspectorAction::DeleteNodes => {
                let mut sorted = selected.clone();
                // Remove highest node index first within each item so indices stay valid
                sorted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
                for (iid, nidx) in sorted {
                    if let Some(item) = items.iter_mut().find(|it| it.id == iid)
                        && nidx < item.nodes.len()
                    {
                        item.nodes.remove(nidx);
                        changed = true;
                    }
                }
                items.retain(|it| it.is_text() || it.nodes.len() >= 2);
                self.select_shape_tool.selected_nodes.clear();
                "Delete Anchor Node(s)"
            }
        };
        if changed {
            self.vector_layers.insert(lid, items);
            self.rerender_vector_layer(doc, lid, Some(before), Some(label));
        }
    }

    pub(super) fn nudge_selected_direct_nodes(&mut self, state: &AppState, dx: f32, dy: f32) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        if self.select_shape_tool.selected_nodes.is_empty() {
            return;
        }
        let before = self.snapshot_vector_items(lid);
        let mut items = before.clone();
        let mut moved = false;
        for &(iid, nidx) in &self.select_shape_tool.selected_nodes {
            if let Some(item) = items.iter_mut().find(|it| it.id == iid)
                && let Some(node) = item.nodes.get_mut(nidx)
            {
                node.pos[0] += dx;
                node.pos[1] += dy;
                node.handle_in[0] += dx;
                node.handle_in[1] += dy;
                node.handle_out[0] += dx;
                node.handle_out[1] += dy;
                moved = true;
            }
        }
        if moved {
            self.vector_layers.insert(lid, items);
            self.rerender_vector_layer(doc, lid, Some(before), Some("Nudge Anchor Node(s)"));
        }
    }

    pub(super) fn finish_direct_select_drag(&mut self, doc: &DocumentTab) {
        let mode = self.select_shape_tool.direct_drag_mode;
        let before_opt = self.select_shape_tool.direct_drag_before.take();
        let marquee_opt = self.select_shape_tool.direct_marquee.take();
        let additive = self.select_shape_tool.direct_marquee_additive;
        self.select_shape_tool.clear_direct_drag();

        match mode {
            DirectSelectDragMode::MarqueeNodes => {
                if let Some([x0, y0, x1, y1]) = marquee_opt
                    && ((x1 - x0).abs() >= 3.0 || (y1 - y0).abs() >= 3.0)
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                    && let Some(items) = self.vector_layers.get(&lid)
                {
                    let (min_x, max_x) = (x0.min(x1), x0.max(x1));
                    let (min_y, max_y) = (y0.min(y1), y0.max(y1));
                    if !additive {
                        self.select_shape_tool.selected_nodes.clear();
                    }
                    for item in items {
                        if item.is_text() {
                            continue;
                        }
                        for (nidx, node) in item.nodes.iter().enumerate() {
                            if node.pos[0] >= min_x
                                && node.pos[0] <= max_x
                                && node.pos[1] >= min_y
                                && node.pos[1] <= max_y
                            {
                                let key = (item.id, nidx);
                                if !self.select_shape_tool.selected_nodes.contains(&key) {
                                    self.select_shape_tool.selected_nodes.push(key);
                                }
                            }
                        }
                    }
                }
            }
            DirectSelectDragMode::MoveNodes
            | DirectSelectDragMode::HandleIn
            | DirectSelectDragMode::HandleOut
            | DirectSelectDragMode::BendSegment
            | DirectSelectDragMode::CornerRadius
            | DirectSelectDragMode::ConvertPullHandles => {
                if let Some(before) = before_opt
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                {
                    let after = self.snapshot_vector_items(lid);
                    if before != after {
                        let label = match mode {
                            DirectSelectDragMode::CornerRadius => "Edit Corner Radius",
                            DirectSelectDragMode::BendSegment => "Bend Curve Segment",
                            DirectSelectDragMode::ConvertPullHandles => "Convert Anchor Point",
                            _ => "Edit Path Nodes",
                        };
                        self.rerender_vector_layer(doc, lid, Some(before), Some(label));
                    }
                }
            }
            DirectSelectDragMode::None => {}
        }
    }

    pub(super) fn apply_select_shape_inspector_action(
        &mut self,
        state: &AppState,
        s: &Strings,
        action: SelectShapeInspectorAction,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_objects.is_empty() {
            return;
        }
        let lid = doc.active_layer_id;
        if !matches!(action, SelectShapeInspectorAction::SetStrokeWidth(_)) {
            // Commit any in-flight Stroke Width scrub first so it cannot be folded into a
            // different undo transaction (e.g. a delete committed in the same interaction).
            self.flush_vector_width_undo(state);
        }
        match action {
            SelectShapeInspectorAction::Duplicate => {
                self.duplicate_selected_vector_shapes(state, s)
            }
            SelectShapeInspectorAction::Delete => self.delete_selected_vector_shapes(state, s),
            SelectShapeInspectorAction::ToSelection => self.vector_shapes_to_selection(state),
            SelectShapeInspectorAction::TransformEach => {
                self.open_transform_each_dialog(state, s);
            }
            SelectShapeInspectorAction::SetStrokeWidth(width) => {
                self.apply_selected_vector_stroke_width(doc, lid, width);
            }
            SelectShapeInspectorAction::SetStrokeDashPreset(preset) => {
                let pat = match preset {
                    1 => vec![10.0, 6.0],
                    2 => vec![2.0, 6.0],
                    _ => Vec::new(),
                };
                self.apply_selected_vector_style(doc, lid, "Vector Stroke Dash", |item| {
                    item.stroke_dash = pat.clone();
                });
            }
            SelectShapeInspectorAction::SetStrokeAlign(align) => {
                self.apply_selected_vector_style(doc, lid, "Vector Stroke Align", |item| {
                    item.stroke_align = align;
                });
            }
            SelectShapeInspectorAction::SetFillRule(rule) => {
                self.apply_selected_vector_style(doc, lid, "Vector Fill Rule", |item| {
                    item.fill_rule = rule;
                });
            }
            SelectShapeInspectorAction::SetFill(fill) => {
                self.apply_selected_vector_style(doc, lid, "Vector Fill", |item| {
                    item.fill = fill;
                    item.fill_gradient = None;
                });
            }
            SelectShapeInspectorAction::ToggleGradientFill(start, end) => {
                self.apply_selected_vector_style(doc, lid, "Vector Gradient Fill", |item| {
                    if item.fill_gradient.is_some() {
                        item.fill_gradient = None;
                    } else {
                        item.fill_gradient = Some(painter_core::engine::VectorGradientFill {
                            start_color: start,
                            end_color: end,
                            angle_deg: 0.0,
                            radial: false,
                        });
                    }
                });
            }
            SelectShapeInspectorAction::SetStroke(stroke) => {
                self.apply_selected_vector_style(doc, lid, "Vector Stroke", |item| {
                    item.stroke = stroke;
                    if stroke.is_some() && item.stroke_width <= 0.0 {
                        item.stroke_width = 2.0;
                    }
                });
            }
            SelectShapeInspectorAction::BringToFront
            | SelectShapeInspectorAction::Raise
            | SelectShapeInspectorAction::Lower
            | SelectShapeInspectorAction::SendToBack => {
                self.arrange_selected_vector_shapes(doc, lid, action);
            }
        }
    }

    /// Rebuild all selected shapes across every layer with `apply` and commit one Undo transaction.
    pub(super) fn apply_selected_vector_style(
        &mut self,
        doc: &DocumentTab,
        _layer_id: u64,
        label: &str,
        mut apply: impl FnMut(&mut VectorShapeItem),
    ) {
        let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(lid, iid) in &self.select_shape_tool.selected_objects {
            by_layer.entry(lid).or_default().push(iid);
        }
        let mut deltas = Vec::new();
        for (lid, ids) in by_layer {
            if doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .is_none_or(|l| Self::is_layer_effectively_locked_in(&doc.layers, l))
            {
                continue;
            }
            let before = self.snapshot_vector_items(lid);
            let mut after = before.clone();
            for item in after
                .iter_mut()
                .filter(|item| item.is_editable() && ids.contains(&item.id))
            {
                apply(item);
            }
            if before != after {
                self.vector_layers.insert(lid, after.clone());
                self.rerender_vector_layer(doc, lid, None, None);
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    /// Inspector Z-order reordering; applies per Vector layer for all selected objects.
    pub(super) fn arrange_selected_vector_shapes(
        &mut self,
        doc: &DocumentTab,
        _layer_id: u64,
        action: SelectShapeInspectorAction,
    ) {
        let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(lid, iid) in &self.select_shape_tool.selected_objects {
            by_layer.entry(lid).or_default().push(iid);
        }
        let mut deltas = Vec::new();
        for (lid, selected) in by_layer {
            let before = self.snapshot_vector_items(lid);
            let mut after = before.clone();
            match action {
                SelectShapeInspectorAction::BringToFront => {
                    let (chosen, rest): (Vec<VectorShapeItem>, Vec<VectorShapeItem>) = after
                        .into_iter()
                        .partition(|item| selected.contains(&item.id));
                    after = rest;
                    after.extend(chosen);
                }
                SelectShapeInspectorAction::SendToBack => {
                    let (chosen, rest): (Vec<VectorShapeItem>, Vec<VectorShapeItem>) = after
                        .into_iter()
                        .partition(|item| selected.contains(&item.id));
                    after = chosen;
                    after.extend(rest);
                }
                SelectShapeInspectorAction::Raise => {
                    for i in (0..after.len().saturating_sub(1)).rev() {
                        if selected.contains(&after[i].id) && !selected.contains(&after[i + 1].id) {
                            after.swap(i, i + 1);
                        }
                    }
                }
                SelectShapeInspectorAction::Lower => {
                    for i in 1..after.len() {
                        if selected.contains(&after[i].id) && !selected.contains(&after[i - 1].id) {
                            after.swap(i - 1, i);
                        }
                    }
                }
                _ => {}
            }
            if before != after {
                self.vector_layers.insert(lid, after.clone());
                self.rerender_vector_layer(doc, lid, None, None);
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Arrange Vector Shapes".to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    /// Live Stroke Width edit; coalesced into one undo entry via [`Self::flush_vector_width_undo`].
    pub(super) fn apply_selected_vector_stroke_width(
        &mut self,
        doc: &DocumentTab,
        _layer_id: u64,
        width: f32,
    ) {
        let width = width.clamp(1.0, 64.0);
        let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(lid, iid) in &self.select_shape_tool.selected_objects {
            by_layer.entry(lid).or_default().push(iid);
        }
        if by_layer.is_empty() {
            return;
        }
        if self
            .vector_width_undo
            .as_ref()
            .is_none_or(|(doc_id, _)| *doc_id != doc.id)
        {
            let before_all: Vec<(u64, Vec<VectorShapeItem>)> = by_layer
                .keys()
                .map(|&lid| (lid, self.snapshot_vector_items(lid)))
                .collect();
            self.vector_width_undo = Some((doc.id, before_all));
        }
        let fg = self.host.core.latest_snapshot().fg_color;
        for (lid, selected) in by_layer {
            let mut after = self.snapshot_vector_items(lid);
            for item in after
                .iter_mut()
                .filter(|item| item.is_editable() && selected.contains(&item.id))
            {
                item.stroke_width = width;
                if item.stroke.is_none() {
                    item.stroke = Some([fg[0], fg[1], fg[2], 255]);
                }
            }
            self.preview_vector_items_fast(doc, lid, after, &selected);
        }
    }

    /// Commit an in-flight Stroke Width scrub as a single Undo transaction once the pointer is up.
    pub(super) fn flush_vector_width_undo(&mut self, state: &AppState) {
        let Some((doc_id, before_list)) = self.vector_width_undo.take() else {
            return;
        };
        let Some(doc) = state.active_document().filter(|doc| doc.id == doc_id) else {
            return;
        };
        let mut deltas = Vec::new();
        for (lid, before) in before_list {
            let after = self.snapshot_vector_items(lid);
            if before != after {
                self.rerender_vector_layer(doc, lid, None, None);
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Vector Stroke Width".to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    /// "To Selection": rasterize all selected shapes across layers into the pixel `SelectionMask`.
    pub(super) fn vector_shapes_to_selection(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let mut picked = Vec::new();
        for &(lid, iid) in &self.select_shape_tool.selected_objects {
            if let Some(items) = self.vector_layers.get(&lid)
                && let Some(item) = items.iter().find(|it| it.id == iid && it.is_editable())
            {
                picked.push(item.clone());
            }
        }
        if picked.is_empty() {
            return;
        }
        let mask = rasterize_vector_items_to_selection_mask_with_text(
            &picked,
            doc.width,
            doc.height,
            rasterize_vector_text_item,
        );
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|mask| mask.raw_mask().to_vec());
        let after = Some(mask.raw_mask().to_vec());
        self.selections_by_doc.insert(doc.id, mask);
        self.last_deselected_by_doc.remove(&doc.id);
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Vector Shapes to Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    /// Ctrl+C on a Vector Layer: snapshot the selected shapes into the internal clipboards.
    /// Copy selected vector paths/objects from Path Selection, Direct Selection, or Move Tool
    /// (including cross-layer `MoveTarget::VectorObject` selections) into the internal vector clipboard.
    /// Returns `true` if vector objects were copied.
    pub(super) fn copy_selected_vector_objects(&mut self, state: &AppState) -> bool {
        let Some(doc) = state.active_document() else {
            return false;
        };
        let mut collected: Vec<VectorShapeItem> = Vec::new();
        match state.active_tool {
            ToolId::SelectShape => {
                self.sync_select_shape_scope(doc);
                for &(lid, iid) in &self.select_shape_tool.selected_objects {
                    if let Some(list) = self.vector_layers.get(&lid)
                        && let Some(it) = list.iter().find(|it| it.id == iid && it.is_editable())
                    {
                        collected.push(it.clone());
                    }
                }
            }
            ToolId::Move => {
                for &t in &self.move_tool.selected_targets {
                    match t {
                        MoveTarget::VectorObject { layer_id, item_id } => {
                            if let Some(it) = self
                                .vector_layers
                                .get(&layer_id)
                                .and_then(|list| list.iter().find(|i| i.id == item_id))
                            {
                                collected.push(it.clone());
                            }
                        }
                        MoveTarget::Layer(layer_id) => {
                            if doc
                                .layers
                                .iter()
                                .find(|l| l.id == layer_id)
                                .is_some_and(|l| l.kind == LayerNodeKind::Vector)
                                && let Some(list) = self.vector_layers.get(&layer_id)
                            {
                                collected.extend(list.iter().cloned());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if collected.is_empty() {
            return false;
        }
        self.store_copied_vector_objects(collected);
        true
    }

    pub(super) fn store_copied_vector_objects(&mut self, collected: Vec<VectorShapeItem>) {
        let count = collected.len();
        // Also publish a tightly-cropped raster preview of the copied vector objects to the OS
        // clipboard: (1) guarantees egui-winit emits Event::PasteImage on Ctrl+V even if OS
        // clipboard was empty, and (2) lets users paste copied vector shapes into external apps.
        let ids: Vec<u64> = collected.iter().map(|it| it.id).collect();
        if let Some([min_x, min_y, max_x, max_y]) = combined_vector_bounds(&collected, &ids) {
            let ox = min_x.floor() as i32;
            let oy = min_y.floor() as i32;
            let pw = ((max_x.ceil() as i32) - ox).clamp(1, 4096) as u32;
            let ph = ((max_y.ceil() as i32) - oy).clamp(1, 4096) as u32;
            let shifted: Vec<VectorShapeItem> = collected
                .iter()
                .map(|it| {
                    let mut c = it.clone();
                    translate_vector_item(&mut c, -(ox as f32), -(oy as f32));
                    c
                })
                .collect();
            let rgba =
                render_vector_layer_rgba_with_text(&shifted, pw, ph, rasterize_vector_text_item);
            self.clipboard
                .set_image(painter_core::engine::ClipboardImage {
                    width: pw,
                    height: ph,
                    origin_x: ox,
                    origin_y: oy,
                    rgba,
                });
        }
        self.vector_clipboard = collected;
        self.last_clipboard_is_vector = true;
        self.vector_paste_step = 0;
        self.status_notice = Some(format!("Copied {count} vector object(s)"));
    }

    /// Cut selected vector objects/paths (supports both `SelectShape` and cross-layer `MoveTool`
    /// `MoveTarget::VectorObject` selections) as a single Undo transaction.
    pub(super) fn cut_selected_vector_objects(&mut self, state: &AppState, s: &Strings) -> bool {
        let Some(doc) = state.active_document() else {
            return false;
        };
        if !self.copy_selected_vector_objects(state) {
            return false;
        }
        if state.active_tool == ToolId::SelectShape {
            if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                let direct_ids =
                    self.selected_shape_ids_in_layer(doc.active_layer_id, ToolId::SelectShape);
                let direct_objs: Vec<(u64, u64)> = direct_ids
                    .into_iter()
                    .map(|id| (doc.active_layer_id, id))
                    .collect();
                self.select_shape_tool
                    .set_objects(doc.id, doc.active_layer_id, direct_objs);
                self.select_shape_tool.selected_nodes.clear();
            }
            self.delete_selected_vector_shapes(state, s);
            return true;
        }
        if state.active_tool == ToolId::Move {
            let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
            for &t in &self.move_tool.selected_targets {
                match t {
                    MoveTarget::VectorObject { layer_id, item_id } => {
                        by_layer.entry(layer_id).or_default().push(item_id);
                    }
                    MoveTarget::Layer(layer_id) => {
                        if doc
                            .layers
                            .iter()
                            .find(|l| l.id == layer_id)
                            .is_some_and(|l| l.kind == LayerNodeKind::Vector)
                            && let Some(list) = self.vector_layers.get(&layer_id)
                        {
                            by_layer
                                .entry(layer_id)
                                .or_default()
                                .extend(list.iter().map(|i| i.id));
                        }
                    }
                }
            }
            if by_layer.is_empty() {
                return false;
            }
            let mut deltas = Vec::new();
            for (lid, rem_ids) in by_layer {
                if doc
                    .layers
                    .iter()
                    .find(|layer| layer.id == lid)
                    .is_some_and(|layer| Self::is_layer_effectively_locked_in(&doc.layers, layer))
                {
                    continue;
                }
                let before = self.snapshot_vector_items(lid);
                let after: Vec<VectorShapeItem> = before
                    .iter()
                    .filter(|it| !it.is_editable() || !rem_ids.contains(&it.id))
                    .cloned()
                    .collect();
                if before != after {
                    self.vector_layers.insert(lid, after.clone());
                    let rendered = render_vector_layer_rgba_with_text(
                        &after,
                        doc.width,
                        doc.height,
                        rasterize_vector_text_item,
                    );
                    self.layer_pixels
                        .insert(lid, (doc.width, doc.height, rendered));
                    self.reupload_layer_texture_full(lid);
                    deltas.push(UndoDelta::VectorLayerPatch {
                        doc_id: doc.id,
                        layer_id: lid,
                        before,
                        after,
                    });
                }
            }
            self.move_tool
                .selected_targets
                .retain(|t| !matches!(t, MoveTarget::VectorObject { .. }));
            self.move_tool.sync_layer_ids_from_targets();
            if !deltas.is_empty() {
                self.push_history(HistoryTransaction {
                    doc_id: doc.id,
                    label: "Cut Vector Object(s)".to_owned(),
                    deltas,
                });
                self.dispatch(AppCommand::MarkDirty { id: doc.id });
            }
            return true;
        }
        false
    }

    /// Paste internal vector clipboard onto a newly created Vector layer, centered on the document
    /// for `Ctrl+V` (or preserving exact coordinates for `Ctrl+Shift+V` Paste in Place), and
    /// immediately select the pasted objects.
    pub(super) fn paste_vector_shapes_ex(
        &mut self,
        state: &AppState,
        paste_in_place: bool,
    ) -> bool {
        if state.active_document().is_none() || self.vector_clipboard.is_empty() {
            return false;
        }
        let (work_doc, lid) = {
            self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some("Pasted Vector".to_owned()),
                parent_id: None,
            });
            let snap = self.host.core.latest_snapshot();
            let Some(udoc) = snap.active_document().cloned() else {
                return false;
            };
            let new_lid = udoc.active_layer_id;
            (udoc, new_lid)
        };

        let before = self.snapshot_vector_items(lid);
        let clipboard = self.vector_clipboard.clone();
        let (dx, dy) = if paste_in_place {
            (0.0, 0.0)
        } else {
            let clip_ids: Vec<u64> = clipboard.iter().map(|it| it.id).collect();
            if let Some([min_x, min_y, max_x, max_y]) =
                combined_vector_bounds(&clipboard, &clip_ids)
            {
                let cx = (min_x + max_x) * 0.5;
                let cy = (min_y + max_y) * 0.5;
                (
                    work_doc.width as f32 * 0.5 - cx,
                    work_doc.height as f32 * 0.5 - cy,
                )
            } else {
                (0.0, 0.0)
            }
        };

        let mut after = before.clone();
        let mut new_ids = Vec::with_capacity(clipboard.len());
        for source in clipboard {
            let id = self.alloc_vector_item_id();
            let mut copy = source;
            copy.id = id;
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                translate_vector_item(&mut copy, dx, dy);
            }
            new_ids.push(id);
            after.push(copy);
        }
        let objs: Vec<(u64, u64)> = new_ids.iter().map(|&id| (lid, id)).collect();
        self.select_shape_tool.set_objects(work_doc.id, lid, objs);
        self.select_shape_tool.selected_nodes.clear();
        self.move_tool.set_targets(
            new_ids
                .iter()
                .map(|&item_id| MoveTarget::VectorObject {
                    layer_id: lid,
                    item_id,
                })
                .collect(),
        );
        self.commit_vector_items(
            &work_doc,
            lid,
            after,
            Some(before),
            Some("Paste Vector Object(s)"),
        );
        self.status_notice = Some(format!("Pasted {} vector object(s)", new_ids.len()));
        true
    }

    /// Live marquee selection across all visible, unlocked Vector layers.
    pub(super) fn apply_select_shape_marquee(
        &mut self,
        doc: &DocumentTab,
        rect: [f32; 4],
        additive: bool,
    ) {
        let mut hits: Vec<(u64, u64)> = Vec::new();
        for layer in &doc.layers {
            if layer.kind == LayerNodeKind::Vector
                && layer.opacity_pct > 0
                && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
                && is_layer_effectively_visible(&doc.layers, layer)
                && let Some(items) = self.vector_layers.get(&layer.id)
            {
                for item in items {
                    if item_intersects_rect(item, rect) {
                        hits.push((layer.id, item.id));
                    }
                }
            }
        }
        if additive {
            for pair in hits {
                if !self.select_shape_tool.selected_objects.contains(&pair) {
                    self.select_shape_tool.selected_objects.push(pair);
                }
            }
            self.select_shape_tool.sync_legacy_ids();
        } else {
            let active_lid = hits
                .first()
                .map(|&(lid, _)| lid)
                .unwrap_or(doc.active_layer_id);
            self.select_shape_tool.set_objects(doc.id, active_lid, hits);
        }
    }

    /// Commit (or cancel) the in-flight SelectShape/vector-Move drag at mouse-up.
    pub(super) fn finish_select_shape_drag(&mut self, state: &AppState, s: &Strings) {
        let Some(sess) = self.select_shape_drag.take() else {
            self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
            return;
        };
        self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
        let Some(doc) = state.active_document().filter(|doc| doc.id == sess.doc_id) else {
            return;
        };
        match sess.mode {
            SelectShapeDragMode::MarqueeSelect => {
                // Rubber-band selection is applied live; re-apply once with the final
                // pointer position so the drop-frame movement is not lost.
                if let Some(cur) = self.cursor_canvas_pos {
                    let rect = [
                        sess.start_doc[0].min(cur.x),
                        sess.start_doc[1].min(cur.y),
                        sess.start_doc[0].max(cur.x),
                        sess.start_doc[1].max(cur.y),
                    ];
                    self.apply_select_shape_marquee(doc, rect, sess.additive);
                }
                self.sync_move_targets_from_select_shape();
            }
            SelectShapeDragMode::Move
            | SelectShapeDragMode::Scale
            | SelectShapeDragMode::Rotate => {
                let moved_dist = (sess.last_doc[0] - sess.start_doc[0])
                    .hypot(sess.last_doc[1] - sess.start_doc[1]);
                if let Some((c_lid, c_id)) = sess.pending_collapse
                    && !sess.cloned
                    && moved_dist < 2.0
                {
                    // Bare click on an item inside a multi-selection collapses to that single item.
                    for (lid, before) in &sess.before_by_layer {
                        let cur = self.snapshot_vector_items(*lid);
                        if cur != *before {
                            self.vector_layers.insert(*lid, before.clone());
                            self.rerender_vector_layer(doc, *lid, None, None);
                        }
                    }
                    self.select_shape_tool
                        .set_single_object(doc.id, c_lid, c_id);
                    self.activate_canvas_vector_layer(doc, c_lid);
                    self.sync_move_targets_from_select_shape();
                    return;
                }
                let mut deltas = Vec::new();
                for (lid, before) in sess.before_by_layer {
                    let after = self.snapshot_vector_items(lid);
                    if after != before {
                        self.rerender_vector_layer(doc, lid, None, None);
                        deltas.push(UndoDelta::VectorLayerPatch {
                            doc_id: doc.id,
                            layer_id: lid,
                            before,
                            after,
                        });
                    }
                }
                if !deltas.is_empty() {
                    let label = if sess.cloned {
                        "Clone Vector Shapes"
                    } else {
                        match sess.mode {
                            SelectShapeDragMode::Move => "Move Vector Shapes",
                            SelectShapeDragMode::Scale => "Scale Vector Shapes",
                            SelectShapeDragMode::Rotate => "Rotate Vector Shapes",
                            _ => "Transform Vector Shapes",
                        }
                    };
                    self.push_history(HistoryTransaction {
                        doc_id: doc.id,
                        label: label.to_owned(),
                        deltas,
                    });
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            SelectShapeDragMode::None | SelectShapeDragMode::MovePivot => {}
        }
        let _ = s;
    }

    /// Hover cursor for the SelectShape tool over Vector Layers.
    pub(super) fn select_shape_hover_cursor(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        dragging: bool,
    ) -> egui::CursorIcon {
        use egui::CursorIcon;
        let (sel_items, sel_uids) = self.collect_selected_vector_items_for_bounds();
        let screen_corners_opt = if !sel_uids.is_empty()
            && let Some((obb_corners, _)) = combined_vector_obb(&sel_items, &sel_uids)
        {
            let sc = obb_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
            let pivot_doc = self.select_shape_tool.custom_pivot.unwrap_or([
                (obb_corners[0][0] + obb_corners[1][0] + obb_corners[2][0] + obb_corners[3][0])
                    * 0.25,
                (obb_corners[0][1] + obb_corners[1][1] + obb_corners[2][1] + obb_corners[3][1])
                    * 0.25,
            ]);
            let pv = tf.map_to_widget(Pos2::new(pivot_doc[0], pivot_doc[1]));
            Some((sc, pv))
        } else {
            None
        };
        if let Some(sess) = self.select_shape_drag.as_ref() {
            if sess.mode == SelectShapeDragMode::MovePivot {
                return CursorIcon::Crosshair;
            }
            if let (Some(h), Some((sc, _))) = (sess.obb_handle, screen_corners_opt) {
                return cursor_for_transform_mode_oriented(h, sc);
            }
            return CursorIcon::Grabbing;
        }
        if let Some((sc, pv)) = screen_corners_opt {
            let hit = hit_test_transform_handle_with_pivot(pointer, sc, Some(pv), false);
            if !matches!(hit, TransformDragMode::None | TransformDragMode::Translate) {
                return cursor_for_transform_mode_oriented(hit, sc);
            }
        }
        if self.pick_vector_on_canvas(doc, tf, pointer).is_some() {
            return if dragging {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            };
        }
        CursorIcon::Default
    }

    fn snapshot_selected_vector_layers(
        &self,
        fallback_lid: u64,
    ) -> Vec<(u64, Vec<VectorShapeItem>)> {
        let mut lids: Vec<u64> = Vec::new();
        for &(lid, _) in &self.select_shape_tool.selected_objects {
            if !lids.contains(&lid) {
                lids.push(lid);
            }
        }
        if lids.is_empty() {
            lids.push(fallback_lid);
        }
        lids.into_iter()
            .map(|lid| (lid, self.snapshot_vector_items(lid)))
            .collect()
    }

    /// Begin a SelectShape drag (scale / rotate / pivot / move / clone-drag / marquee) on mouse-down.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin_select_shape_drag(
        &mut self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: [f32; 2],
        shift_down: bool,
        ctrl_down: bool,
        alt_down: bool,
        s: &Strings,
    ) {
        self.sync_select_shape_scope(doc);
        let fallback_lid = doc.active_layer_id;

        // 1. OBB transform handles & pivot reticle win over shape bodies (across all selected layers).
        let (sel_items, sel_uids) = self.collect_selected_vector_items_for_bounds();
        if !sel_uids.is_empty()
            && let Some((obb_corners, obb_angle)) = combined_vector_obb(&sel_items, &sel_uids)
        {
            let screen_corners = obb_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
            let obb_center = [
                (obb_corners[0][0] + obb_corners[1][0] + obb_corners[2][0] + obb_corners[3][0])
                    * 0.25,
                (obb_corners[0][1] + obb_corners[1][1] + obb_corners[2][1] + obb_corners[3][1])
                    * 0.25,
            ];
            let pivot_doc = self.select_shape_tool.custom_pivot.unwrap_or(obb_center);
            let pivot_screen = tf.map_to_widget(Pos2::new(pivot_doc[0], pivot_doc[1]));
            let hit = hit_test_transform_handle_with_pivot(
                pointer,
                screen_corners,
                Some(pivot_screen),
                false,
            );
            let aabb_bounds = combined_vector_bounds(&sel_items, &sel_uids).unwrap_or([0.0; 4]);
            let before_by_layer = self.snapshot_selected_vector_layers(fallback_lid);
            match hit {
                TransformDragMode::MovePivot => {
                    if alt_down {
                        self.select_shape_tool.custom_pivot = None;
                        return;
                    }
                    self.select_shape_tool.drag_mode = SelectShapeDragMode::MovePivot;
                    self.select_shape_drag = Some(SelectShapeDragSession {
                        mode: SelectShapeDragMode::MovePivot,
                        doc_id: doc.id,
                        start_doc: doc_pt,
                        last_doc: doc_pt,
                        before_by_layer: before_by_layer.clone(),
                        drag_origin_by_layer: before_by_layer,
                        cloned: false,
                        pending_collapse: None,
                        start_bounds: aabb_bounds,
                        start_obb_angle: obb_angle,
                        pivot: pivot_doc,
                        start_pivot_custom: self.select_shape_tool.custom_pivot,
                        start_angle: 0.0,
                        scale_axis: (true, true),
                        obb_handle: Some(hit),
                        live_angle_deg: 0.0,
                        live_snapped: false,
                        live_pointer_screen: Some(pointer),
                        additive: false,
                        marquee: None,
                    });
                    return;
                }
                TransformDragMode::Rotate => {
                    self.select_shape_tool.drag_mode = SelectShapeDragMode::Rotate;
                    self.select_shape_drag = Some(SelectShapeDragSession {
                        mode: SelectShapeDragMode::Rotate,
                        doc_id: doc.id,
                        start_doc: doc_pt,
                        last_doc: doc_pt,
                        before_by_layer: before_by_layer.clone(),
                        drag_origin_by_layer: before_by_layer,
                        cloned: false,
                        pending_collapse: None,
                        start_bounds: aabb_bounds,
                        start_obb_angle: obb_angle,
                        pivot: pivot_doc,
                        start_pivot_custom: self.select_shape_tool.custom_pivot,
                        start_angle: (doc_pt[1] - pivot_doc[1]).atan2(doc_pt[0] - pivot_doc[0]),
                        scale_axis: (true, true),
                        obb_handle: Some(hit),
                        live_angle_deg: 0.0,
                        live_snapped: shift_down,
                        live_pointer_screen: Some(pointer),
                        additive: shift_down,
                        marquee: None,
                    });
                    return;
                }
                TransformDragMode::ScaleCorner(idx) => {
                    let scale_pivot = if alt_down {
                        pivot_doc
                    } else {
                        obb_corners[(idx + 2) % 4]
                    };
                    self.select_shape_tool.drag_mode = SelectShapeDragMode::Scale;
                    self.select_shape_drag = Some(SelectShapeDragSession {
                        mode: SelectShapeDragMode::Scale,
                        doc_id: doc.id,
                        start_doc: doc_pt,
                        last_doc: doc_pt,
                        before_by_layer: before_by_layer.clone(),
                        drag_origin_by_layer: before_by_layer,
                        cloned: false,
                        pending_collapse: None,
                        start_bounds: aabb_bounds,
                        start_obb_angle: obb_angle,
                        pivot: scale_pivot,
                        start_pivot_custom: self.select_shape_tool.custom_pivot,
                        start_angle: 0.0,
                        scale_axis: (true, true),
                        obb_handle: Some(hit),
                        live_angle_deg: 0.0,
                        live_snapped: false,
                        live_pointer_screen: None,
                        additive: shift_down,
                        marquee: None,
                    });
                    return;
                }
                TransformDragMode::ScaleEdge(edge) => {
                    let opp_edge = (edge + 2) % 4;
                    let ea = obb_corners[opp_edge];
                    let eb = obb_corners[(opp_edge + 1) % 4];
                    let opp_mid = [(ea[0] + eb[0]) * 0.5, (ea[1] + eb[1]) * 0.5];
                    let scale_pivot = if alt_down { pivot_doc } else { opp_mid };
                    let scale_axis = if edge == 0 || edge == 2 {
                        (false, true)
                    } else {
                        (true, false)
                    };
                    self.select_shape_tool.drag_mode = SelectShapeDragMode::Scale;
                    self.select_shape_drag = Some(SelectShapeDragSession {
                        mode: SelectShapeDragMode::Scale,
                        doc_id: doc.id,
                        start_doc: doc_pt,
                        last_doc: doc_pt,
                        before_by_layer: before_by_layer.clone(),
                        drag_origin_by_layer: before_by_layer,
                        cloned: false,
                        pending_collapse: None,
                        start_bounds: aabb_bounds,
                        start_obb_angle: obb_angle,
                        pivot: scale_pivot,
                        start_pivot_custom: self.select_shape_tool.custom_pivot,
                        start_angle: 0.0,
                        scale_axis,
                        obb_handle: Some(hit),
                        live_angle_deg: 0.0,
                        live_snapped: false,
                        live_pointer_screen: None,
                        additive: shift_down,
                        marquee: None,
                    });
                    return;
                }
                TransformDragMode::Translate | TransformDragMode::None => {}
            }
        }

        // 2. Shape body across ALL visible, unlocked Vector layers (topmost first).
        if let Some((lid, idx)) = self.pick_vector_on_canvas(doc, tf, pointer) {
            let Some(hit_id) = self
                .vector_layers
                .get(&lid)
                .and_then(|v| v.get(idx))
                .map(|it| it.id)
            else {
                return;
            };
            self.activate_canvas_vector_layer(doc, lid);
            let key = (lid, hit_id);
            let mut pending_collapse = None;
            let clone_drag = ctrl_down || alt_down;

            if shift_down {
                let added = self.select_shape_tool.toggle_object(doc.id, lid, hit_id);
                self.sync_move_targets_from_select_shape();
                if !added {
                    return;
                }
            } else if self.select_shape_tool.selected_objects.contains(&key) {
                if !clone_drag && self.select_shape_tool.selected_objects.len() > 1 {
                    pending_collapse = Some(key);
                }
            } else {
                self.select_shape_tool
                    .set_single_object(doc.id, lid, hit_id);
                self.sync_move_targets_from_select_shape();
            }

            let before_by_layer = self.snapshot_selected_vector_layers(lid);
            let (drag_origin_by_layer, cloned) = if clone_drag {
                let mut new_objs = Vec::new();
                let mut origin_by_layer = Vec::with_capacity(before_by_layer.len());
                for (layer_id, layer_before) in &before_by_layer {
                    let src_ids = self.select_shape_tool.selected_ids_for_layer(*layer_id);
                    let mut working = layer_before.clone();
                    for item in layer_before
                        .iter()
                        .filter(|it| it.is_editable() && src_ids.contains(&it.id))
                    {
                        let new_id = self.alloc_vector_item_id();
                        let mut dup = item.clone();
                        dup.id = new_id;
                        new_objs.push((*layer_id, new_id));
                        working.push(dup);
                    }
                    self.vector_layers.insert(*layer_id, working.clone());
                    origin_by_layer.push((*layer_id, working));
                }
                if !new_objs.is_empty() {
                    self.select_shape_tool.set_objects(doc.id, lid, new_objs);
                    self.sync_move_targets_from_select_shape();
                    (origin_by_layer, true)
                } else {
                    (before_by_layer.clone(), false)
                }
            } else {
                (before_by_layer.clone(), false)
            };

            let (b_items, b_uids) = self.collect_selected_vector_items_for_bounds();
            let move_bounds = combined_vector_bounds(&b_items, &b_uids).unwrap_or([0.0; 4]);
            self.select_shape_tool.drag_mode = SelectShapeDragMode::Move;
            self.select_shape_drag = Some(SelectShapeDragSession {
                mode: SelectShapeDragMode::Move,
                doc_id: doc.id,
                start_doc: doc_pt,
                last_doc: doc_pt,
                before_by_layer,
                drag_origin_by_layer,
                cloned,
                pending_collapse,
                start_bounds: move_bounds,
                start_obb_angle: 0.0,
                pivot: [0.0, 0.0],
                start_pivot_custom: self.select_shape_tool.custom_pivot,
                start_angle: 0.0,
                scale_axis: (true, true),
                obb_handle: None,
                live_angle_deg: 0.0,
                live_snapped: false,
                live_pointer_screen: None,
                additive: false,
                marquee: None,
            });
            return;
        }

        // 3. Empty canvas: rubber-band marquee select (Shift/Ctrl adds across Vector layers).
        let any_vector = doc.layers.iter().any(|l| {
            l.kind == LayerNodeKind::Vector
                && !Self::is_layer_effectively_locked_in(&doc.layers, l)
                && is_layer_effectively_visible(&doc.layers, l)
        });
        if !any_vector {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NonRasterLayer).to_owned());
            return;
        }
        let additive_marquee = shift_down || ctrl_down;
        if !additive_marquee {
            self.select_shape_tool.selected_objects.clear();
            self.select_shape_tool.selected_ids.clear();
            self.select_shape_tool.custom_pivot = None;
        }
        self.select_shape_tool.drag_mode = SelectShapeDragMode::MarqueeSelect;
        self.select_shape_drag = Some(SelectShapeDragSession {
            mode: SelectShapeDragMode::MarqueeSelect,
            doc_id: doc.id,
            start_doc: doc_pt,
            last_doc: doc_pt,
            before_by_layer: Vec::new(),
            drag_origin_by_layer: Vec::new(),
            cloned: false,
            pending_collapse: None,
            start_bounds: [0.0; 4],
            start_obb_angle: 0.0,
            pivot: [0.0, 0.0],
            start_pivot_custom: None,
            start_angle: 0.0,
            scale_axis: (true, true),
            obb_handle: None,
            live_angle_deg: 0.0,
            live_snapped: false,
            live_pointer_screen: None,
            additive: additive_marquee,
            marquee: Some([doc_pt[0], doc_pt[1], doc_pt[0], doc_pt[1]]),
        });
    }

    /// Begin a Ctrl/Alt+Drag clone of selected vector objects from Move Tool (`V`).
    pub(super) fn begin_vector_objects_clone_drag(
        &mut self,
        doc: &DocumentTab,
        targets: &[(u64, u64)],
        doc_pt: [f32; 2],
    ) {
        let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(lid, iid) in targets {
            by_layer.entry(lid).or_default().push(iid);
        }
        let mut before_by_layer = Vec::new();
        let mut drag_origin_by_layer = Vec::new();
        let mut new_objs = Vec::new();
        for (lid, item_ids) in by_layer {
            let items_snapshot = self.snapshot_vector_items(lid);
            let mut working = items_snapshot.clone();
            for item in items_snapshot
                .iter()
                .filter(|it| it.is_editable() && item_ids.contains(&it.id))
            {
                let new_id = self.alloc_vector_item_id();
                let mut dup = item.clone();
                dup.id = new_id;
                new_objs.push((lid, new_id));
                working.push(dup);
            }
            self.vector_layers.insert(lid, working.clone());
            before_by_layer.push((lid, items_snapshot));
            drag_origin_by_layer.push((lid, working));
        }
        if new_objs.is_empty() {
            return;
        }
        let primary_lid = new_objs[0].0;
        self.select_shape_tool
            .set_objects(doc.id, primary_lid, new_objs);
        self.sync_move_targets_from_select_shape();

        let (b_items, b_uids) = self.collect_selected_vector_items_for_bounds();
        let move_bounds = combined_vector_bounds(&b_items, &b_uids).unwrap_or([0.0; 4]);
        self.select_shape_tool.drag_mode = SelectShapeDragMode::Move;
        self.select_shape_drag = Some(SelectShapeDragSession {
            mode: SelectShapeDragMode::Move,
            doc_id: doc.id,
            start_doc: doc_pt,
            last_doc: doc_pt,
            before_by_layer,
            drag_origin_by_layer,
            cloned: true,
            pending_collapse: None,
            start_bounds: move_bounds,
            start_obb_angle: 0.0,
            pivot: [0.0, 0.0],
            start_pivot_custom: None,
            start_angle: 0.0,
            scale_axis: (true, true),
            obb_handle: None,
            live_angle_deg: 0.0,
            live_snapped: false,
            live_pointer_screen: None,
            additive: false,
            marquee: None,
        });
    }

    /// Apply one frame of an in-flight SelectShape drag (scale / rotate / pivot / move / marquee).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update_select_shape_drag(
        &mut self,
        state: &AppState,
        doc: &DocumentTab,
        zoom: f32,
        doc_pt: [f32; 2],
        pointer_screen: Pos2,
        shift_down: bool,
    ) {
        let Some(sess) = self.select_shape_drag.as_mut() else {
            return;
        };
        sess.last_doc = doc_pt;
        let mode = sess.mode;
        let pivot = sess.pivot;
        let start_doc = sess.start_doc;
        let start_bounds = sess.start_bounds;
        let start_obb_angle = sess.start_obb_angle;
        let start_pivot_custom = sess.start_pivot_custom;
        let start_angle = sess.start_angle;
        let scale_axis = sess.scale_axis;
        let additive = sess.additive;
        let drag_origin_by_layer = sess.drag_origin_by_layer.clone();

        if mode == SelectShapeDragMode::MovePivot {
            self.select_shape_tool.custom_pivot = Some(doc_pt);
            return;
        }
        if mode == SelectShapeDragMode::MarqueeSelect {
            let rect = [
                start_doc[0].min(doc_pt[0]),
                start_doc[1].min(doc_pt[1]),
                start_doc[0].max(doc_pt[0]),
                start_doc[1].max(doc_pt[1]),
            ];
            if let Some(sess_mut) = self.select_shape_drag.as_mut() {
                sess_mut.marquee = Some(rect);
            }
            self.apply_select_shape_marquee(doc, rect, additive);
            return;
        }
        if mode == SelectShapeDragMode::None {
            return;
        }

        // Compute snapped translation once for all selected vector items (with Smart Guides!)
        let (snapped_move_dx, snapped_move_dy) = if mode == SelectShapeDragMode::Move {
            let mut raw_dx = doc_pt[0] - start_doc[0];
            let mut raw_dy = doc_pt[1] - start_doc[1];
            if shift_down {
                if raw_dx.abs() >= raw_dy.abs() {
                    raw_dy = 0.0;
                } else {
                    raw_dx = 0.0;
                }
            }
            let moving_rect = RectF::from_min_max(
                start_bounds[0],
                start_bounds[1],
                start_bounds[2],
                start_bounds[3],
            );
            let mut siblings: Vec<RectF> = Vec::new();
            let mut active_lids: Vec<u64> = Vec::new();
            for (lid, items) in &drag_origin_by_layer {
                active_lids.push(*lid);
                let sel_for_lid = self.select_shape_tool.selected_ids_for_layer(*lid);
                for it in items.iter().filter(|it| !sel_for_lid.contains(&it.id)) {
                    if let Some(b) = it.bounds() {
                        siblings.push(RectF::from_min_max(b[0], b[1], b[2], b[3]));
                    }
                }
            }
            siblings.extend(self.collect_sibling_layer_rects(doc, &active_lids));
            let sctx = SnapContext {
                doc_width: doc.width as f32,
                doc_height: doc.height as f32,
                zoom,
                show_grid: state.show_grid && state.show_extras,
                show_guides: state.show_guides && state.show_extras,
                grid: state.grid_config,
                snap: state.snap_config,
                guides: &doc.guides,
                sibling_rects: &siblings,
            };
            let res = snap_rect_translation(moving_rect, raw_dx, raw_dy, &sctx);
            self.active_smart_guides = res.smart_guides;
            if let Some(p0) = start_pivot_custom {
                self.select_shape_tool.custom_pivot = Some([p0[0] + res.dx, p0[1] + res.dy]);
            }
            (res.dx, res.dy)
        } else {
            self.active_smart_guides.clear();
            (0.0, 0.0)
        };

        // Precompute rotation angle for HUD when rotating
        let rotate_angle_opt = if mode == SelectShapeDragMode::Rotate {
            let mut angle = (doc_pt[1] - pivot[1]).atan2(doc_pt[0] - pivot[0]) - start_angle;
            if shift_down {
                let step = std::f32::consts::PI / 12.0; // 15°
                angle = (angle / step).round() * step;
            }
            if let Some(sess_mut) = self.select_shape_drag.as_mut() {
                sess_mut.live_angle_deg = (start_obb_angle + angle).to_degrees();
                sess_mut.live_snapped = shift_down;
                sess_mut.live_pointer_screen = Some(pointer_screen);
            }
            Some(angle)
        } else {
            None
        };

        // Derive the transformed item set from the drag-start snapshot per layer (idempotent per frame).
        let (sin_neg, cos_neg) = (-start_obb_angle).sin_cos();
        let to_obb_local = |p: [f32; 2]| -> [f32; 2] {
            let dx = p[0] - pivot[0];
            let dy = p[1] - pivot[1];
            [dx * cos_neg - dy * sin_neg, dx * sin_neg + dy * cos_neg]
        };

        let multi_layer = drag_origin_by_layer.len() > 1;
        for (lid, origin_items) in drag_origin_by_layer {
            let sel_for_lid = self.select_shape_tool.selected_ids_for_layer(lid);
            let mut computed = origin_items;
            for item in computed.iter_mut() {
                if !sel_for_lid.contains(&item.id) {
                    continue;
                }
                match mode {
                    SelectShapeDragMode::Move => {
                        translate_vector_item(item, snapped_move_dx, snapped_move_dy);
                    }
                    SelectShapeDragMode::Scale => {
                        let s_loc = to_obb_local(start_doc);
                        let c_loc = to_obb_local(doc_pt);
                        let mut sx = c_loc[0] / s_loc[0];
                        let mut sy = c_loc[1] / s_loc[1];
                        if !sx.is_finite() || sx.abs() < 0.01 {
                            sx = 0.01;
                        }
                        if !sy.is_finite() || sy.abs() < 0.01 {
                            sy = 0.01;
                        }
                        if shift_down {
                            let w = (start_bounds[2] - start_bounds[0]).abs();
                            let h = (start_bounds[3] - start_bounds[1]).abs();
                            let uniform = if !scale_axis.0 {
                                sy
                            } else if !scale_axis.1 || w >= h {
                                sx
                            } else {
                                sy
                            };
                            sx = uniform;
                            sy = uniform;
                        } else {
                            if !scale_axis.0 {
                                sx = 1.0;
                            }
                            if !scale_axis.1 {
                                sy = 1.0;
                            }
                        }
                        scale_vector_item_oriented(item, pivot, start_obb_angle, sx, sy);
                    }
                    SelectShapeDragMode::Rotate => {
                        if let Some(angle) = rotate_angle_opt {
                            rotate_vector_item(item, pivot, angle);
                        }
                    }
                    SelectShapeDragMode::MarqueeSelect
                    | SelectShapeDragMode::MovePivot
                    | SelectShapeDragMode::None => {}
                }
            }
            if multi_layer {
                self.vector_layers.insert(lid, computed);
                self.rerender_vector_layer(doc, lid, None, None);
            } else {
                self.preview_vector_items_fast(doc, lid, computed, &sel_for_lid);
            }
        }
    }

    pub(super) fn commit_vector_or_paint_item(
        &mut self,
        doc: &DocumentTab,
        item: VectorShapeItem,
        label: &str,
        s: &Strings,
    ) {
        match self.check_shape_or_pen_target(doc) {
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
            }
            Ok(LayerNodeKind::Vector) => {
                let active_is_editable_vector = doc
                    .layers
                    .iter()
                    .find(|l| l.id == doc.active_layer_id)
                    .is_some_and(|l| {
                        l.kind == LayerNodeKind::Vector
                            && is_layer_effectively_visible(&doc.layers, l)
                            && !l.locked
                    });
                if active_is_editable_vector {
                    let lid = doc.active_layer_id;
                    let before = self.snapshot_vector_items(lid);
                    let items = self.vector_layers.entry(lid).or_default();
                    items.push(item);
                    let new_idx = items.len().saturating_sub(1);
                    let new_id = items[new_idx].id;
                    self.pen_tool.selected_item_idx = Some(new_idx);
                    self.pen_tool.selected_node_idx = None;
                    // Keep the object-level selection in sync with the freshly committed shape.
                    self.select_shape_tool
                        .set_single_object(doc.id, lid, new_id);
                    self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
                    self.rerender_vector_layer(doc, lid, Some(before), Some(label));
                } else {
                    // Auto-create a fresh Vector Layer right above the active layer in 1 atomic undo step.
                    let new_lid = doc.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
                    let vec_count = doc
                        .layers
                        .iter()
                        .filter(|l| l.kind == LayerNodeKind::Vector)
                        .count()
                        + 1;
                    let insert_idx = doc
                        .layers
                        .iter()
                        .position(|l| l.id == doc.active_layer_id)
                        .unwrap_or(0);
                    let parent_id = doc.layers.get(insert_idx).and_then(|l| l.parent_id);
                    let vec_layer = LayerItem::new_of_kind(
                        new_lid,
                        LayerNodeKind::Vector,
                        format!("Vector Layer {vec_count}"),
                        parent_id,
                    );
                    let new_item_id = item.id;
                    let new_items = vec![item];
                    let mut new_layers = doc.layers.clone();
                    new_layers.insert(insert_idx, vec_layer.clone());

                    let before = self.snapshot_layer_stack(doc);
                    let after = LayerStackSnapshot {
                        layers: new_layers,
                        active_layer_id: new_lid,
                        content: vec![AddedLayerContent {
                            layer: vec_layer,
                            pixels: None,
                            vector_items: Some(new_items),
                        }],
                    };
                    if self.restore_layer_stack(doc, &after) {
                        self.pen_tool.selected_item_idx = Some(0);
                        self.pen_tool.selected_node_idx = None;
                        self.select_shape_tool
                            .set_single_object(doc.id, new_lid, new_item_id);
                        self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
                        self.push_history(HistoryTransaction {
                            doc_id: doc.id,
                            label: label.to_owned(),
                            deltas: vec![UndoDelta::LayerStack { before, after }],
                        });
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                }
            }
            Ok(LayerNodeKind::Paint) => {
                let lid = doc.active_layer_id;
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                let buf = &mut self
                    .layer_pixels
                    .entry(lid)
                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                    .2;
                let sel_ref = self.selections_by_doc.get(&doc.id);
                if let Some(undo) = rasterize_vector_item_rgba(
                    doc.id,
                    lid,
                    &item,
                    buf,
                    doc.width,
                    doc.height,
                    sel_ref,
                    alpha_locked,
                ) {
                    let dirty = undo.rect;
                    self.update_layer_texture_partial(lid, dirty);
                    self.push_pixel_undo(label, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            Ok(_) => {}
        }
    }

    /// Resolve all vector item IDs on `layer_id` that should move when `item_id` is dragged:
    /// if `item_id` belongs to the current multi-selection on `layer_id`, move all selected IDs.
    pub(super) fn resolve_dragged_vector_ids(&self, layer_id: u64, item_id: u64) -> Vec<u64> {
        let sel_in_layer = self.select_shape_tool.selected_ids_for_layer(layer_id);
        if sel_in_layer.contains(&item_id) && !sel_in_layer.is_empty() {
            return sel_in_layer;
        }
        vec![item_id]
    }

    /// Move (or reorder within the same layer) `item_ids` from `src_layer_id` to `dst_layer_id`
    /// in one atomic undoable transaction (`UndoDelta::VectorLayerPatch`).
    pub(super) fn move_vector_objects_to_layer(
        &mut self,
        doc: &DocumentTab,
        src_layer_id: u64,
        item_ids: &[u64],
        dst_layer_id: u64,
        insert_at: Option<usize>,
    ) {
        if item_ids.is_empty() {
            return;
        }
        let Some(src_layer) = doc.layers.iter().find(|l| l.id == src_layer_id) else {
            return;
        };
        let Some(dst_layer) = doc.layers.iter().find(|l| l.id == dst_layer_id) else {
            return;
        };
        if src_layer.kind != LayerNodeKind::Vector
            || dst_layer.kind != LayerNodeKind::Vector
            || Self::is_layer_effectively_locked_in(&doc.layers, src_layer)
            || Self::is_layer_effectively_locked_in(&doc.layers, dst_layer)
        {
            return;
        }

        let src_before = self.snapshot_vector_items(src_layer_id);
        let id_set: std::collections::BTreeSet<u64> = item_ids.iter().copied().collect();

        if src_layer_id == dst_layer_id {
            let raw_idx = insert_at.unwrap_or(src_before.len());
            let mut moved = Vec::new();
            let mut remaining = Vec::with_capacity(src_before.len());
            let mut removed_before = 0usize;
            for (idx, item) in src_before.iter().enumerate() {
                if id_set.contains(&item.id) && item.is_editable() {
                    if idx < raw_idx {
                        removed_before += 1;
                    }
                    moved.push(item.clone());
                } else {
                    remaining.push(item.clone());
                }
            }
            if moved.is_empty() {
                return;
            }
            let clamped = raw_idx.saturating_sub(removed_before).min(remaining.len());
            remaining.splice(clamped..clamped, moved);
            if remaining != src_before {
                self.commit_vector_items(
                    doc,
                    src_layer_id,
                    remaining,
                    Some(src_before),
                    Some("Reorder Vector Object(s)"),
                );
            }
            return;
        }

        let dst_before = self.snapshot_vector_items(dst_layer_id);
        let mut moved = Vec::new();
        let mut src_after = Vec::with_capacity(src_before.len());
        for item in &src_before {
            if id_set.contains(&item.id) && item.is_editable() {
                moved.push(item.clone());
            } else {
                src_after.push(item.clone());
            }
        }
        if moved.is_empty() {
            return;
        }

        let mut existing_dst_ids: std::collections::BTreeSet<u64> =
            dst_before.iter().map(|it| it.id).collect();
        let mut new_selected_ids = Vec::with_capacity(moved.len());
        for item in &mut moved {
            if !existing_dst_ids.insert(item.id) {
                item.id = self.alloc_vector_item_id();
                existing_dst_ids.insert(item.id);
            }
            new_selected_ids.push(item.id);
        }

        let mut dst_after = dst_before.clone();
        let clamped = insert_at.unwrap_or(dst_after.len()).min(dst_after.len());
        dst_after.splice(clamped..clamped, moved);

        self.vector_layers.insert(src_layer_id, src_after.clone());
        self.vector_layers.insert(dst_layer_id, dst_after.clone());
        self.rerender_vector_layer(doc, src_layer_id, None, None);
        self.rerender_vector_layer(doc, dst_layer_id, None, None);

        self.dispatch(AppCommand::SelectLayer { id: dst_layer_id });
        let moved_pairs: Vec<(u64, u64)> = new_selected_ids
            .iter()
            .map(|&item_id| (dst_layer_id, item_id))
            .collect();
        self.select_shape_tool
            .set_objects(doc.id, dst_layer_id, moved_pairs);
        self.select_shape_tool.selected_nodes.clear();
        self.select_shape_tool.selected_segment = None;
        self.select_shape_tool.custom_pivot = None;
        self.move_tool.set_targets(
            new_selected_ids
                .into_iter()
                .map(|item_id| MoveTarget::VectorObject {
                    layer_id: dst_layer_id,
                    item_id,
                })
                .collect(),
        );

        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: "Move Vector Object(s) to Layer".to_owned(),
            deltas: vec![
                UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: src_layer_id,
                    before: src_before,
                    after: src_after,
                },
                UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: dst_layer_id,
                    before: dst_before,
                    after: dst_after,
                },
            ],
        });
        self.dispatch(AppCommand::MarkDirty { id: doc.id });
    }
}
