use super::*;

impl PainterGuiApp {
    pub(super) fn merge_visible_layers(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        // Hidden and zero-opacity top-level subtrees contribute nothing to the composite, so keep
        // them instead of silently discarding content the user cannot currently see.
        let is_visible_root = |layer: &LayerItem| {
            layer.parent_id.is_none()
                && is_merge_raster_kind(layer.kind)
                && layer.visible
                && layer.opacity_pct > 0
        };
        let Some(top_visible_id) = doc
            .layers
            .iter()
            .find(|layer| is_visible_root(layer))
            .map(|layer| layer.id)
        else {
            return;
        };
        let pixels = self.layer_effect_composite(doc);
        let mut merged_layers: Vec<LayerItem> = Vec::with_capacity(doc.layers.len());
        let mut merged_inserted = false;
        for root in doc
            .layers
            .iter()
            .filter(|layer| layer.parent_id.is_none() && !layer.kind.is_mask())
        {
            if is_visible_root(root) {
                if !merged_inserted {
                    // Reuse the topmost visible root id; its subtree is removed below, so no
                    // surviving layer can collide with it.
                    merged_layers.push(LayerItem::new_of_kind(
                        top_visible_id,
                        LayerNodeKind::Paint,
                        "Merged Visible",
                        None,
                    ));
                    merged_inserted = true;
                }
                continue;
            }
            let ids = painter_protocol::layer_subtree_ids(&doc.layers, root.id);
            merged_layers.extend(
                doc.layers
                    .iter()
                    .filter(|layer| ids.contains(&layer.id))
                    .cloned(),
            );
        }
        let layer = merged_layers
            .iter()
            .find(|layer| layer.id == top_visible_id)
            .cloned()
            .expect("merged visible layer inserted");
        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: merged_layers,
            active_layer_id: layer.id,
            content: vec![AddedLayerContent {
                layer,
                pixels: Some((doc.width, doc.height, pixels)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Merge Visible".into(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    pub(super) fn snapshot_layer_stack(&self, doc: &DocumentTab) -> LayerStackSnapshot {
        LayerStackSnapshot {
            layers: doc.layers.clone(),
            active_layer_id: doc.active_layer_id,
            content: doc
                .layers
                .iter()
                .map(|layer| AddedLayerContent {
                    layer: layer.clone(),
                    pixels: self.layer_pixels.get(&layer.id).cloned(),
                    vector_items: self.vector_layers.get(&layer.id).cloned(),
                })
                .collect(),
        }
    }

    pub(super) fn replace_layers(
        &mut self,
        doc: &DocumentTab,
        layers: Vec<LayerItem>,
        active_layer_id: u64,
        content: &[AddedLayerContent],
    ) -> bool {
        self.dispatch(AppCommand::ReplaceLayerStack {
            doc_id: doc.id,
            layers: layers.clone(),
            active_layer_id,
        });
        let current = self.host.core.latest_snapshot();
        if !current.active_document().is_some_and(|active| {
            active.id == doc.id
                && active.layers == layers
                && active.active_layer_id == active_layer_id
        }) {
            return false;
        }
        for layer in &doc.layers {
            if !layers.iter().any(|existing| existing.id == layer.id) {
                self.layer_pixels.remove(&layer.id);
                self.vector_layers.remove(&layer.id);
                self.layer_textures.remove(&layer.id);
                self.layer_texture_filters.remove(&layer.id);
            }
        }
        for entry in content {
            let id = entry.layer.id;
            self.layer_pixels.remove(&id);
            self.layer_textures.remove(&id);
            self.layer_texture_filters.remove(&id);
            self.vector_layers.remove(&id);
            if let Some(items) = &entry.vector_items {
                self.restore_vector_layer_snapshot(id, doc.width, doc.height, items.clone());
            } else if let Some(pixels) = &entry.pixels {
                self.layer_pixels.insert(id, pixels.clone());
                self.reupload_layer_texture_full(id);
            }
        }
        self.select_shape_tool.clear();
        self.pen_tool.clear_draft();
        self.text_tool.clear_draft();
        self.move_tool.set_single_layer(active_layer_id);
        self.eyedropper_tool.cached_composite = None;
        true
    }

    pub(super) fn restore_layer_stack(
        &mut self,
        doc: &DocumentTab,
        stack: &LayerStackSnapshot,
    ) -> bool {
        self.replace_layers(
            doc,
            stack.layers.clone(),
            stack.active_layer_id,
            &stack.content,
        )
    }

    pub(super) fn restore_rasterized_layer(
        &mut self,
        doc: &DocumentTab,
        content: &AddedLayerContent,
    ) -> bool {
        let id = content.layer.id;
        let mut layers = doc.layers.clone();
        let Some(layer) = layers.iter_mut().find(|layer| layer.id == id) else {
            return false;
        };
        layer.kind = content.layer.kind;
        self.replace_layers(doc, layers, id, std::slice::from_ref(content))
    }

    pub(super) fn flatten_image(&mut self, doc: &DocumentTab, label: &str, layer_name: &str) {
        let pixels = self.layer_effect_composite(doc);
        let id = doc.active_layer_id;
        let mut layer = LayerItem::new_of_kind(id, LayerNodeKind::Paint, layer_name, None);
        // The flattened result is opaque raster; refresh mask/effect badges from the new stack.
        layer.has_mask = false;
        layer.mask_effect = None;
        layer.clone_source_id = None;
        layer.fill_rgba = None;
        layer.inherit_alpha = false;
        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: vec![layer.clone()],
            active_layer_id: id,
            content: vec![AddedLayerContent {
                layer,
                pixels: Some((doc.width, doc.height, pixels)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    pub(super) fn rasterizable_layer(doc: &DocumentTab) -> Option<&LayerItem> {
        doc.layers.iter().find(|layer| {
            layer.id == doc.active_layer_id
                && layer.kind == LayerNodeKind::Vector
                && is_layer_effectively_visible(&doc.layers, layer)
                && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
        })
    }

    pub(super) fn rasterize_layer(&mut self, doc: &DocumentTab, label: &str) {
        let Some(layer) = Self::rasterizable_layer(doc) else {
            return;
        };
        let id = layer.id;
        let items = self.snapshot_vector_items(id);
        let pixels = render_vector_layer_rgba_with_text(
            &items,
            doc.width,
            doc.height,
            rasterize_vector_text_item,
        );
        let before = AddedLayerContent {
            layer: layer.clone(),
            pixels: None,
            vector_items: Some(items),
        };
        let mut paint = layer.clone();
        paint.kind = LayerNodeKind::Paint;
        let after = AddedLayerContent {
            layer: paint,
            pixels: Some((doc.width, doc.height, pixels)),
            vector_items: None,
        };
        if self.restore_rasterized_layer(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::RasterizedLayer {
                    before: Box::new(before),
                    after: Box::new(after),
                }],
            });
        }
    }

    /// Composite 2 or more multi-selected layers (bottom-to-top) into the bottom-most selected
    /// layer in one atomic undoable transaction. Falls back to `Merge Down` when < 2 layers are
    /// selected. Rejects if any selected layer is effectively locked.
    pub(super) fn merge_selected_layers(&mut self, state: &AppState, label: &str) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let selected_ids = doc.effective_selected_layer_ids();
        if selected_ids.len() < 2 {
            self.merge_layer_down_with_pixels(state, doc.active_layer_id);
            return;
        }
        let selected_set: std::collections::BTreeSet<u64> = selected_ids.iter().copied().collect();
        // Exclude children whose ancestor is already in the selection so subtrees aren't doubled.
        let top_selected: Vec<u64> = selected_ids
            .iter()
            .copied()
            .filter(|&id| {
                let mut cur = doc
                    .layers
                    .iter()
                    .find(|l| l.id == id)
                    .and_then(|l| l.parent_id);
                while let Some(pid) = cur {
                    if selected_set.contains(&pid) {
                        return false;
                    }
                    cur = doc
                        .layers
                        .iter()
                        .find(|l| l.id == pid)
                        .and_then(|l| l.parent_id);
                }
                true
            })
            .collect();
        if top_selected.len() < 2 {
            self.merge_layer_down_with_pixels(state, doc.active_layer_id);
            return;
        }
        // Reject if any selected layer is effectively locked.
        for &id in &top_selected {
            if let Some(layer) = doc.layers.iter().find(|l| l.id == id)
                && Self::is_layer_effectively_locked_in(&doc.layers, layer)
            {
                return;
            }
        }
        // Target is the bottom-most selected layer (largest index in `doc.layers`).
        let Some(&target_id) = top_selected.last() else {
            return;
        };
        let Some(target_layer) = doc.layers.iter().find(|l| l.id == target_id) else {
            return;
        };
        // Collect all subtree IDs belonging to any selected root.
        let mut all_removed_ids = std::collections::BTreeSet::new();
        for &id in &top_selected {
            for sid in painter_protocol::layer_subtree_ids(&doc.layers, id) {
                all_removed_ids.insert(sid);
            }
        }
        // Fast path: when EVERY selected layer is a plain Vector layer (no masks/fx),
        // merge them non-destructively into a single editable Vector layer!
        let all_pure_vectors = top_selected.iter().all(|&id| {
            doc.layers
                .iter()
                .find(|l| l.id == id)
                .is_some_and(|l| self.is_pure_mergeable_vector_layer(doc, l))
        });
        if all_pure_vectors {
            // `top_selected` is ordered top-to-bottom (matching `doc.layers`); reverse for
            // bottom-to-top VectorShapeItem stacking order.
            let bottom_to_top: Vec<u64> = top_selected.iter().copied().rev().collect();
            let merged_items = self.combine_vector_layers_items(doc, &bottom_to_top, target_id);
            let merged_pixels = render_vector_layer_rgba_with_text(
                &merged_items,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            );
            let mut merged_layer = LayerItem {
                kind: LayerNodeKind::Vector,
                mask_effect: None,
                clone_source_id: None,
                fill_rgba: None,
                has_mask: false,
                ..target_layer.clone()
            };
            merged_layer.visible = true;
            let mut new_layers: Vec<LayerItem> = Vec::with_capacity(doc.layers.len());
            for layer in &doc.layers {
                if layer.id == target_id {
                    new_layers.push(merged_layer.clone());
                } else if !all_removed_ids.contains(&layer.id) {
                    new_layers.push(layer.clone());
                }
            }
            let before = self.snapshot_layer_stack(doc);
            let after = LayerStackSnapshot {
                layers: new_layers,
                active_layer_id: target_id,
                content: vec![AddedLayerContent {
                    layer: merged_layer,
                    pixels: Some((doc.width, doc.height, merged_pixels)),
                    vector_items: Some(merged_items),
                }],
            };
            if self.restore_layer_stack(doc, &after) {
                self.push_history(HistoryTransaction {
                    doc_id: doc.id,
                    label: label.into(),
                    deltas: vec![UndoDelta::LayerStack { before, after }],
                });
            }
            return;
        }

        // Build a temporary layer slice containing only the selected layers (and their subtrees),
        // with top-selected roots detached to `parent_id = None` so `composite_with_layer_effects`
        // composites exactly the selected layers in their exact bottom-to-top stack order.
        let top_selected_set: std::collections::BTreeSet<u64> =
            top_selected.iter().copied().collect();
        let subset_layers: Vec<LayerItem> = doc
            .layers
            .iter()
            .filter(|l| all_removed_ids.contains(&l.id))
            .cloned()
            .map(|mut l| {
                if top_selected_set.contains(&l.id) {
                    l.parent_id = None;
                }
                l
            })
            .collect();
        // Rasterize any Vector layers in the selection into a temporary map so they composite cleanly.
        let mut temp_vector_pixels: HashMap<u64, Vec<u8>> = HashMap::new();
        for layer in &subset_layers {
            if layer.kind == LayerNodeKind::Vector {
                let items = self.snapshot_vector_items(layer.id);
                let rgba = render_vector_layer_rgba_with_text(
                    &items,
                    doc.width,
                    doc.height,
                    rasterize_vector_text_item,
                );
                temp_vector_pixels.insert(layer.id, rgba);
            }
        }
        let merged_pixels = painter_core::engine::layer_effects::composite_with_layer_effects(
            doc.width,
            doc.height,
            &subset_layers,
            |id| {
                if let Some(vec_rgba) = temp_vector_pixels.get(&id) {
                    return Some(vec_rgba.as_slice());
                }
                self.layer_pixels
                    .get(&id)
                    .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                    .map(|(_, _, pixels)| pixels.as_slice())
            },
        );

        let mut merged_layer = LayerItem::new_of_kind(
            target_id,
            LayerNodeKind::Paint,
            &target_layer.name,
            target_layer.parent_id,
        );
        merged_layer.visible = true;
        merged_layer.color_label = target_layer.color_label;

        let mut new_layers: Vec<LayerItem> = Vec::with_capacity(doc.layers.len());
        for layer in &doc.layers {
            if layer.id == target_id {
                new_layers.push(merged_layer.clone());
            } else if !all_removed_ids.contains(&layer.id) {
                new_layers.push(layer.clone());
            }
        }
        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: new_layers,
            active_layer_id: target_id,
            content: vec![AddedLayerContent {
                layer: merged_layer,
                pixels: Some((doc.width, doc.height, merged_pixels)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    /// Returns `(vector_layer_id, selected_text_item_ids)` when the active visible, unlocked
    /// Vector layer has at least one selected Text object (or a single Text object if none are
    /// explicitly selected).
    pub(super) fn selected_text_items_on_active_layer(
        &self,
        doc: &DocumentTab,
    ) -> Option<(u64, Vec<u64>)> {
        let layer = Self::rasterizable_layer(doc)?;
        let items = self.vector_layers.get(&layer.id)?;
        let sel_ids = self.select_shape_tool.selected_ids_for_layer(layer.id);
        let sel_ids: Vec<u64> = if !sel_ids.is_empty() {
            items
                .iter()
                .filter(|it| it.is_text() && sel_ids.contains(&it.id))
                .map(|it| it.id)
                .collect()
        } else {
            items
                .iter()
                .filter(|it| it.is_text())
                .map(|it| it.id)
                .collect()
        };
        if sel_ids.is_empty() {
            None
        } else {
            Some((layer.id, sel_ids))
        }
    }

    /// Object-level `Rasterize Text`: rasterizes the selected Text object(s) on the active Vector
    /// layer into a new Paint layer placed immediately above the Vector layer, removing those Text
    /// objects from the Vector layer in one atomic undoable transaction while keeping all other
    /// vector shapes intact.
    pub(super) fn rasterize_selected_text_objects(&mut self, doc: &DocumentTab, label: &str) {
        let Some((vector_layer_id, text_ids)) = self.selected_text_items_on_active_layer(doc)
        else {
            return;
        };
        let Some(vector_idx) = doc.layers.iter().position(|l| l.id == vector_layer_id) else {
            return;
        };
        let vector_layer = doc.layers[vector_idx].clone();
        let all_items = self.snapshot_vector_items(vector_layer_id);
        let text_id_set: std::collections::BTreeSet<u64> = text_ids.iter().copied().collect();
        let mut text_items = Vec::new();
        let mut remaining_items = Vec::new();
        for item in all_items {
            if text_id_set.contains(&item.id) {
                text_items.push(item);
            } else {
                remaining_items.push(item);
            }
        }
        if text_items.is_empty() {
            return;
        }
        let pixels = render_vector_layer_rgba_with_text(
            &text_items,
            doc.width,
            doc.height,
            rasterize_vector_text_item,
        );
        let new_id = doc.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        let new_name = if text_items.len() == 1 {
            text_items[0].display_name()
        } else {
            format!("{} (Text)", vector_layer.name)
        };
        let mut paint_layer = LayerItem::new_of_kind(
            new_id,
            LayerNodeKind::Paint,
            &new_name,
            vector_layer.parent_id,
        );
        paint_layer.opacity_pct = vector_layer.opacity_pct;
        paint_layer.blend_mode = vector_layer.blend_mode;

        let mut new_layers = doc.layers.clone();
        new_layers.insert(vector_idx, paint_layer.clone());

        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: new_layers,
            active_layer_id: new_id,
            content: vec![
                AddedLayerContent {
                    layer: paint_layer,
                    pixels: Some((doc.width, doc.height, pixels)),
                    vector_items: None,
                },
                AddedLayerContent {
                    layer: vector_layer,
                    pixels: None,
                    vector_items: Some(remaining_items),
                },
            ],
        };
        if self.restore_layer_stack(doc, &after) {
            self.select_shape_tool.clear();
            self.rerender_vector_layer(doc, vector_layer_id, None, None);
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    pub(super) fn cancel_text_draft(&mut self, doc: &DocumentTab) {
        let prev_edit = self.text_tool.editing_target;
        self.text_tool.clear_draft();
        if let Some((lid, _)) = prev_edit {
            self.rerender_vector_layer(doc, lid, None, None);
        }
    }

    pub(super) fn commit_text_draft(&mut self, doc: &DocumentTab, state: &AppState, s: &Strings) {
        if self.text_tool.anchor_doc.is_none() {
            self.cancel_text_draft(doc);
            return;
        }

        // Case 1: Updating an existing live Text Object on a Vector Layer in place.
        if let Some((lid, item_id)) = self.text_tool.editing_target {
            let updated =
                self.text_tool
                    .build_vector_text_item(item_id, state.fg_color, state.bg_color);
            let before = self.snapshot_vector_items(lid);
            let mut after = before.clone();
            if let Some(mut new_item) = updated {
                if let Some(slot) = after.iter_mut().find(|it| it.id == item_id) {
                    new_item.name.clone_from(&slot.name);
                    new_item.visible = slot.visible;
                    new_item.locked = slot.locked;
                    new_item.opacity_pct = slot.opacity_pct;
                    new_item.blend_mode = slot.blend_mode;
                    *slot = new_item;
                } else {
                    after.push(new_item);
                }
                self.select_shape_tool
                    .set_single_object(doc.id, lid, item_id);
            } else {
                // Empty text deletes the Text Object cleanly (undoable).
                after.retain(|it| it.id != item_id);
                self.select_shape_tool
                    .selected_objects
                    .retain(|&(slid, iid)| !(slid == lid && iid == item_id));
                self.select_shape_tool.sync_legacy_ids();
            }
            self.text_tool.clear_draft();
            self.commit_vector_items(doc, lid, after, Some(before), Some(s.tool_text));
            return;
        }

        // Case 2: Creating a brand-new live Text Object on a Vector Layer.
        let new_id = self.alloc_vector_item_id();
        let Some(new_item) =
            self.text_tool
                .build_vector_text_item(new_id, state.fg_color, state.bg_color)
        else {
            self.text_tool.clear_draft();
            return;
        };

        // Reuse the active Vector Layer if editable; otherwise auto-create a new Vector Layer
        // named after the text snippet (Krita-style unified Vector Layer workflow).
        let (target_doc, target_lid) = if let Ok(lid) = self.check_vector_edit_target(doc) {
            (doc.clone(), lid)
        } else {
            let first_line = self
                .text_tool
                .content
                .lines()
                .next()
                .unwrap_or("Text")
                .trim();
            let snippet: String = first_line.chars().take(24).collect();
            let layer_name = if snippet.is_empty() {
                "Text".to_owned()
            } else {
                format!("Text: {snippet}")
            };
            self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some(layer_name),
                parent_id: None,
            });
            let next_state = self.host.core.latest_snapshot();
            let Some(next_doc) = next_state.active_document().cloned() else {
                self.text_tool.clear_draft();
                return;
            };
            let lid = next_doc.active_layer_id;
            (next_doc, lid)
        };

        let before = self.snapshot_vector_items(target_lid);
        let mut after = before.clone();
        after.push(new_item);
        self.text_tool.clear_draft();
        self.commit_vector_items(
            &target_doc,
            target_lid,
            after,
            Some(before),
            Some(s.tool_text),
        );
        self.select_shape_tool
            .set_single_object(target_doc.id, target_lid, new_id);
    }

    // -----------------------------------------------------------------------

    pub(super) fn duplicate_layer_with_pixels(&mut self, layer_id: u64) -> Option<u64> {
        use painter_core::engine::history::AddedLayerContent;

        let state = self.host.core.latest_snapshot();
        let doc = state.active_document()?;
        let index = doc.layers.iter().position(|layer| layer.id == layer_id)?;
        let sources = painter_protocol::layer_subtree_ids(&doc.layers, layer_id);
        self.dispatch(AppCommand::DuplicateLayer { id: layer_id });
        let state = self.host.core.latest_snapshot();
        let next = state.active_document()?;
        let root_id = next.active_layer_id;
        if next.layers.len() != doc.layers.len() + sources.len() {
            return None;
        }
        let mut content = Vec::with_capacity(sources.len());
        let end = index + sources.len();
        for (source, copy) in sources.into_iter().zip(&next.layers[index..end]) {
            let pixels = self.layer_pixels.get(&source).cloned();
            let mut vector_items = self.vector_layers.get(&source).cloned();
            if let Some(items) = &mut vector_items {
                for item in items {
                    item.id = self.alloc_vector_item_id();
                }
            }
            if let Some(items) = &vector_items {
                self.restore_vector_layer_snapshot(copy.id, next.width, next.height, items.clone());
            } else {
                if let Some(surface) = self.layer_surfaces.get(&source).cloned() {
                    self.layer_surfaces.insert(copy.id, surface);
                }
                if let Some(pixels) = &pixels {
                    self.layer_pixels.insert(copy.id, pixels.clone());
                }
            }
            content.push(AddedLayerContent {
                layer: copy.clone(),
                pixels,
                vector_items,
            });
        }
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: "Duplicate Layer".into(),
            deltas: vec![UndoDelta::AddedLayerSubtree {
                doc_id: doc.id,
                index,
                root_id,
                previous_active_id: doc.active_layer_id,
                content,
            }],
        });
        self.select_shape_tool.clear();
        self.move_tool.set_single_layer(root_id);
        Some(root_id)
    }

    /// Merge the source layer into the layer directly below it in the same parent.
    ///
    /// The target's masks/effects are baked into its pixels (so they do not mask or blur the
    /// incoming source), while its opacity/fill/blend stay on the merged layer to preserve how it
    /// interacts with the layers below. The source subtree is rasterized with its own opacity,
    /// masks and effects, then blended into the target using the source blend mode. The result is
    /// a plain Paint layer and the whole operation is a single undo step.
    pub(super) fn merge_layer_down_with_pixels(&mut self, state: &AppState, layer_id: u64) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(pos) = doc.layers.iter().position(|l| l.id == layer_id) else {
            return;
        };
        let source = &doc.layers[pos];
        if source.kind.is_mask() {
            return;
        }
        let parent = source.parent_id;
        let Some(below_pos) = ((pos + 1)..doc.layers.len())
            .find(|&idx| doc.layers[idx].parent_id == parent && !doc.layers[idx].kind.is_mask())
        else {
            return;
        };
        let target = &doc.layers[below_pos];
        if !is_merge_raster_kind(source.kind) || !is_merge_raster_kind(target.kind) {
            return;
        }
        if Self::is_layer_effectively_locked_in(&doc.layers, source)
            || Self::is_layer_effectively_locked_in(&doc.layers, target)
        {
            return;
        }
        let source_ids = painter_protocol::layer_subtree_ids(&doc.layers, layer_id);
        let target_ids = painter_protocol::layer_subtree_ids(&doc.layers, target.id);

        let before = self.snapshot_layer_stack(doc);

        // Non-destructive Vector + Vector merge: preserve LayerNodeKind::Vector and combine all paths!
        if self.is_pure_mergeable_vector_layer(doc, source)
            && self.is_pure_mergeable_vector_layer(doc, target)
        {
            let merged_items =
                self.combine_vector_layers_items(doc, &[target.id, source.id], target.id);
            let merged_pixels = render_vector_layer_rgba_with_text(
                &merged_items,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            );
            let insert_at = doc.layers[..below_pos]
                .iter()
                .filter(|layer| !source_ids.contains(&layer.id) && !target_ids.contains(&layer.id))
                .count();
            let mut merged_layers: Vec<LayerItem> = doc
                .layers
                .iter()
                .filter(|layer| !source_ids.contains(&layer.id) && !target_ids.contains(&layer.id))
                .cloned()
                .collect();
            let merged_layer = LayerItem {
                kind: LayerNodeKind::Vector,
                mask_effect: None,
                clone_source_id: None,
                fill_rgba: None,
                has_mask: false,
                ..target.clone()
            };
            let merged_id = merged_layer.id;
            merged_layers.insert(insert_at.min(merged_layers.len()), merged_layer.clone());
            let after = LayerStackSnapshot {
                layers: merged_layers,
                active_layer_id: merged_id,
                content: vec![AddedLayerContent {
                    layer: merged_layer,
                    pixels: Some((doc.width, doc.height, merged_pixels)),
                    vector_items: Some(merged_items),
                }],
            };
            if self.restore_layer_stack(doc, &after) {
                self.push_history(HistoryTransaction {
                    doc_id: doc.id,
                    label: format!("Merge Down: {}", source.name),
                    deltas: vec![UndoDelta::LayerStack { before, after }],
                });
            }
            return;
        }

        // Bake the target subtree's masks/effects at neutral opacity/blend; the merged layer keeps
        // the target's opacity/blend metadata.
        let target_pixels = self.render_isolated_subtree(doc, target.id, &target_ids, true);
        // Render the source subtree isolated with its own opacity, masks and effects. Its blend
        // mode is applied against the target rather than against transparency.
        let source_pixels = self.render_isolated_subtree(doc, layer_id, &source_ids, false);

        let clip_alpha = source.inherit_alpha.then_some(target_pixels.as_slice());
        let merged_pixels = composite_layers_below_with_source(
            &target_pixels,
            &source_pixels,
            clip_alpha,
            source.blend_mode,
        );

        let insert_at = doc.layers[..below_pos]
            .iter()
            .filter(|layer| !source_ids.contains(&layer.id) && !target_ids.contains(&layer.id))
            .count();
        let mut merged_layers: Vec<LayerItem> = doc
            .layers
            .iter()
            .filter(|layer| !source_ids.contains(&layer.id) && !target_ids.contains(&layer.id))
            .cloned()
            .collect();
        let merged_layer = LayerItem {
            kind: LayerNodeKind::Paint,
            mask_effect: None,
            clone_source_id: None,
            fill_rgba: None,
            has_mask: false,
            ..target.clone()
        };
        let merged_id = merged_layer.id;
        merged_layers.insert(insert_at.min(merged_layers.len()), merged_layer.clone());
        let after = LayerStackSnapshot {
            layers: merged_layers,
            active_layer_id: merged_id,
            content: vec![AddedLayerContent {
                layer: merged_layer,
                pixels: Some((doc.width, doc.height, merged_pixels)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: format!("Merge Down: {}", source.name),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    /// True when `layer` is a standalone Vector layer with no child masks or live layer styles,
    /// so merging it with another Vector layer can stay 100% non-destructive Vector.
    fn is_pure_mergeable_vector_layer(&self, doc: &DocumentTab, layer: &LayerItem) -> bool {
        layer.kind == LayerNodeKind::Vector
            && !layer.has_mask
            && !painter_core::engine::has_live_layer_effects(std::slice::from_ref(layer))
            && painter_protocol::layer_subtree_ids(&doc.layers, layer.id).len() == 1
    }

    /// Combine `VectorShapeItem`s from `ordered_layer_ids_bottom_to_top` into one deduplicated list
    /// while preserving non-target layer visibility & opacity on each merged item.
    fn combine_vector_layers_items(
        &mut self,
        doc: &DocumentTab,
        ordered_layer_ids_bottom_to_top: &[u64],
        target_id: u64,
    ) -> Vec<VectorShapeItem> {
        let mut out = Vec::new();
        let mut used_ids = std::collections::BTreeSet::new();
        for &lid in ordered_layer_ids_bottom_to_top {
            let layer_meta = doc.layers.iter().find(|l| l.id == lid);
            let layer_vis = layer_meta.is_none_or(|l| l.visible);
            let layer_op = layer_meta.map_or(100, |l| l.opacity_pct);
            for mut item in self.snapshot_vector_items(lid) {
                if lid != target_id {
                    item.visible = item.visible && layer_vis;
                    item.opacity_pct = ((u16::from(item.opacity_pct) * u16::from(layer_op) + 50)
                        / 100)
                        .min(100) as u8;
                }
                if !used_ids.insert(item.id) {
                    item.id = self.alloc_vector_item_id();
                    used_ids.insert(item.id);
                }
                out.push(item);
            }
        }
        out
    }

    /// Move/reparent `layer_id` (and its subtree) into `new_parent_id` (`None` = Root) at the
    /// specified position with one atomic `UndoDelta::LayerStack` entry.
    pub(super) fn reparent_layer_with_undo(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        new_parent_id: Option<u64>,
        insert_before_id: Option<u64>,
        insert_at_bottom: bool,
    ) {
        let before = self.snapshot_layer_stack(doc);
        self.dispatch(AppCommand::ReparentLayer {
            id: layer_id,
            new_parent_id,
            insert_before_id,
            insert_at_bottom,
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let after = self.snapshot_layer_stack(udoc);
            if after.layers != before.layers {
                self.push_history(HistoryTransaction {
                    doc_id: udoc.id,
                    label: "Move Layer".to_owned(),
                    deltas: vec![UndoDelta::LayerStack { before, after }],
                });
            }
        }
    }

    /// Composite a layer subtree in isolation, lifting its root to the top level and optionally
    /// neutralizing the root's opacity/fill/blend so callers can bake only masks/effects.
    pub(super) fn render_isolated_subtree(
        &self,
        doc: &DocumentTab,
        root_id: u64,
        ids: &[u64],
        neutralize_root: bool,
    ) -> Vec<u8> {
        let mut stack: Vec<LayerItem> = doc
            .layers
            .iter()
            .filter(|layer| ids.contains(&layer.id))
            .cloned()
            .collect();
        for layer in &mut stack {
            if layer.parent_id.is_some_and(|pid| !ids.contains(&pid)) {
                layer.parent_id = None;
            }
            if neutralize_root && layer.id == root_id {
                layer.opacity_pct = 100;
                layer.fill_pct = 100;
                layer.blend_mode = BlendMode::Normal;
                layer.inherit_alpha = false;
            }
        }
        painter_core::engine::layer_effects::composite_with_layer_effects(
            doc.width,
            doc.height,
            &stack,
            |id| {
                self.layer_pixels
                    .get(&id)
                    .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                    .map(|(_, _, pixels)| pixels.as_slice())
            },
        )
    }
}
