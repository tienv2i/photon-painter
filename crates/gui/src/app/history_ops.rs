use super::*;

impl PainterGuiApp {
    pub(super) fn push_history(&mut self, tx: HistoryTransaction) {
        // Keep unbounded TiledSurfaces synchronized with every canvas PixelPatch / Geometry commit.
        for delta in &tx.deltas {
            match delta {
                UndoDelta::PixelPatch(entry) => {
                    self.sync_canvas_rect_to_surface(entry.layer_id, entry.rect);
                }
                UndoDelta::DocumentGeometry { layers, .. } => {
                    for (lid, _, _) in layers {
                        self.layer_surfaces.remove(lid);
                    }
                }
                _ => {}
            }
        }
        push_history_transaction(&mut self.undo_stack, &mut self.redo_stack, tx);
    }

    pub(super) fn push_pixel_undo(&mut self, label: impl Into<String>, entry: PixelPatchUndo) {
        let doc_id = entry.doc_id;
        self.push_history(HistoryTransaction {
            doc_id,
            label: label.into(),
            deltas: vec![UndoDelta::PixelPatch(entry)],
        });
    }

    pub(super) fn push_selection_undo(
        &mut self,
        doc_id: u64,
        label: impl Into<String>,
        width: u32,
        height: u32,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    ) {
        if before == after {
            return;
        }
        self.push_history(HistoryTransaction {
            doc_id,
            label: label.into(),
            deltas: vec![UndoDelta::SelectionPatch {
                doc_id,
                before,
                after,
                width,
                height,
            }],
        });
    }

    pub(super) fn has_active_selection(&self, doc_id: u64) -> bool {
        self.selections_by_doc
            .get(&doc_id)
            .is_some_and(|s| !s.is_empty())
    }

    pub(super) fn canvas_texture_options(filter: egui::TextureFilter) -> TextureOptions {
        TextureOptions {
            magnification: filter,
            minification: egui::TextureFilter::Linear,
            ..Default::default()
        }
    }

    pub(super) fn invalidate_quick_mask_texture(&mut self, doc_id: u64) {
        self.quick_mask_textures.remove(&doc_id);
        self.quick_mask_texture_filters.remove(&doc_id);
    }

    pub(super) fn update_quick_mask_texture_partial(&mut self, doc_id: u64, dirty: PixelRect) {
        if let Some(tex) = self.quick_mask_textures.get_mut(&doc_id)
            && let Some(sel) = self.selections_by_doc.get(&doc_id)
        {
            let w = sel.width() as usize;
            let raw = sel.raw_mask();
            let pw = dirty.width() as usize;
            let ph = dirty.height() as usize;
            let mut rgba = vec![0u8; pw * ph * 4];
            for ly in 0..ph {
                let sy = (dirty.y0 as usize) + ly;
                for lx in 0..pw {
                    let sx = (dirty.x0 as usize) + lx;
                    let m = raw[sy * w + sx];
                    let alpha = (((255u16 - m as u16) * 110) / 255) as u8;
                    let off = (ly * pw + lx) * 4;
                    rgba[off] = 220;
                    rgba[off + 1] = 40;
                    rgba[off + 2] = 40;
                    rgba[off + 3] = alpha;
                }
            }
            let img = ColorImage::from_rgba_unmultiplied([pw, ph], &rgba);
            let filter = self.canvas_tex_filter;
            tex.set_partial(
                [dirty.x0 as usize, dirty.y0 as usize],
                img,
                Self::canvas_texture_options(filter),
            );
            self.quick_mask_texture_filters.insert(doc_id, filter);
        } else {
            self.quick_mask_textures.remove(&doc_id);
            self.quick_mask_texture_filters.remove(&doc_id);
        }
    }

    pub(super) fn apply_selection_snapshot(
        &mut self,
        doc_id: u64,
        width: u32,
        height: u32,
        raw: Option<&[u8]>,
    ) {
        match raw {
            Some(bytes) if bytes.len() == (width as usize) * (height as usize) => {
                let sel = self
                    .selections_by_doc
                    .entry(doc_id)
                    .or_insert_with(|| SelectionMask::new_empty(width, height));
                if sel.width() != width || sel.height() != height {
                    *sel = SelectionMask::new_empty(width, height);
                }
                sel.raw_mask_mut().copy_from_slice(bytes);
                sel.rebuild_cache();
            }
            _ => {
                self.selections_by_doc.remove(&doc_id);
            }
        }
        self.invalidate_quick_mask_texture(doc_id);
    }

    /// Ensure `layer_id` has an allocated GPU texture before starting an interactive stroke so
    /// the very first `update_layer_texture_partial` uploads only the dirty rect instead of
    /// deferring a full-layer upload to the render pass.
    pub(super) fn ensure_layer_texture(&mut self, ctx: &Context, layer_id: u64) {
        if self.layer_textures.contains_key(&layer_id) {
            return;
        }
        if let Some((w, h, rgba)) = self.layer_pixels.get(&layer_id) {
            if *w == 0 || *h == 0 || *w > self.max_texture_side || *h > self.max_texture_side {
                return;
            }
            let img = ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], rgba);
            let filter = self.canvas_tex_filter;
            let tex = ctx.load_texture(
                format!("layer-tex-{layer_id}"),
                img,
                Self::canvas_texture_options(filter),
            );
            self.layer_textures.insert(layer_id, tex);
            self.layer_texture_filters.insert(layer_id, filter);
        }
    }

    pub(super) fn update_layer_texture_partial(&mut self, layer_id: u64, dirty: PixelRect) {
        // The CPU buffer changed inside `dirty`, so record an incremental dirty-rect update.
        self.bump_layer_thumb_rev(layer_id);
        if let Some(doc_id) = self.doc_id_for_layer(layer_id) {
            self.note_doc_pixels_changed_in_rect(doc_id, dirty);
        }
        if let Some(tex) = self.layer_textures.get_mut(&layer_id)
            && let Some((w, _h, rgba)) = self.layer_pixels.get(&layer_id)
        {
            let patch = extract_rgba_patch(rgba, *w, dirty);
            let img = ColorImage::from_rgba_unmultiplied(
                [dirty.width() as usize, dirty.height() as usize],
                &patch,
            );
            let filter = self.canvas_tex_filter;
            tex.set_partial(
                [dirty.x0 as usize, dirty.y0 as usize],
                img,
                Self::canvas_texture_options(filter),
            );
            self.layer_texture_filters.insert(layer_id, filter);
        }
    }

    /// Which document owns `layer_id`, used to invalidate per-document caches.
    pub(super) fn doc_id_for_layer(&self, layer_id: u64) -> Option<u64> {
        self.host
            .core
            .latest_snapshot()
            .documents
            .iter()
            .find(|doc| doc.layers.iter().any(|layer| layer.id == layer_id))
            .map(|doc| doc.id)
    }

    pub(super) fn reupload_layer_texture_full(&mut self, layer_id: u64) {
        self.bump_layer_thumb_rev(layer_id);
        if let Some(doc_id) = self.doc_id_for_layer(layer_id) {
            self.note_doc_pixels_changed(doc_id);
        }
        if let Some((w, h, rgba)) = self.layer_pixels.get(&layer_id) {
            let dims = [*w as usize, *h as usize];
            // Never hand egui_glow a texture it would assert on.
            if *w > self.max_texture_side || *h > self.max_texture_side {
                self.layer_textures.remove(&layer_id);
                self.layer_texture_filters.remove(&layer_id);
                return;
            }
            if let Some(tex) = self.layer_textures.get_mut(&layer_id) {
                if tex.size() == dims {
                    let img = ColorImage::from_rgba_unmultiplied(dims, rgba);
                    let filter = self.canvas_tex_filter;
                    tex.set(img, Self::canvas_texture_options(filter));
                    self.layer_texture_filters.insert(layer_id, filter);
                } else {
                    self.layer_textures.remove(&layer_id);
                    self.layer_texture_filters.remove(&layer_id);
                }
            }
        }
    }

    pub(super) fn undo_active_doc(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
            return;
        }
        if self.cancel_move_floating_selection() {
            self.status_notice = Some("Move Selection undone".to_owned());
            return;
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(pos) = self.undo_stack.iter().rposition(|e| e.doc_id == doc.id) {
            let tx = self.undo_stack.remove(pos);
            let mut dirty_layers: Vec<(u64, PixelRect)> = Vec::new();
            let mut sel_restores: Vec<(u64, u32, u32, Option<Vec<u8>>)> = Vec::new();
            let mut vector_restores: Vec<(u64, Vec<VectorShapeItem>)> = Vec::new();
            for delta in tx.deltas.iter().rev() {
                match delta {
                    UndoDelta::LayerStack { before, .. } => {
                        self.restore_layer_stack(doc, before);
                    }
                    UndoDelta::RasterizedLayer { before, .. } => {
                        self.restore_rasterized_layer(doc, before);
                    }
                    UndoDelta::LayerMaskEffect {
                        layer_id, before, ..
                    } => {
                        self.dispatch(AppCommand::SetLayerMaskEffect {
                            id: *layer_id,
                            effect: *before,
                        });
                    }
                    UndoDelta::LayerStyle {
                        layer_id,
                        before_opacity,
                        before_fill,
                        before_blend,
                        before_style,
                        ..
                    } => {
                        self.dispatch(AppCommand::SetLayerStyle {
                            id: *layer_id,
                            style: before_style.clone(),
                            opacity_pct: Some(*before_opacity),
                            fill_pct: Some(*before_fill),
                            blend_mode: Some(*before_blend),
                        });
                    }
                    UndoDelta::AddedLayerSubtree {
                        root_id,
                        previous_active_id,
                        content,
                        ..
                    } => {
                        self.dispatch(AppCommand::RemoveLayer { id: *root_id });
                        self.dispatch(AppCommand::SelectLayer {
                            id: *previous_active_id,
                        });
                        for entry in content {
                            self.layer_pixels.remove(&entry.layer.id);
                            self.layer_surfaces.remove(&entry.layer.id);
                            self.vector_layers.remove(&entry.layer.id);
                            self.layer_textures.remove(&entry.layer.id);
                        }
                    }
                    UndoDelta::PixelPatch(entry) => {
                        if let Some((w, _h, rgba)) = self.layer_pixels.get_mut(&entry.layer_id) {
                            apply_rgba_patch(rgba, *w, entry.rect, &entry.before);
                            dirty_layers.push((entry.layer_id, entry.rect));
                        }
                        self.sync_canvas_rect_to_surface(entry.layer_id, entry.rect);
                    }
                    UndoDelta::SelectionPatch {
                        doc_id,
                        before,
                        width,
                        height,
                        ..
                    } => {
                        sel_restores.push((*doc_id, *width, *height, before.clone()));
                    }
                    UndoDelta::DocumentGeometry {
                        doc_id,
                        before_width,
                        before_height,
                        before_bg_rgba,
                        layers,
                        selection_before,
                        ..
                    } => {
                        self.dispatch(AppCommand::ResizeDocument {
                            width: *before_width,
                            height: *before_height,
                            background_rgba: Some(*before_bg_rgba),
                        });
                        for (lid, before_rgba, _) in layers {
                            self.layer_pixels
                                .insert(*lid, (*before_width, *before_height, before_rgba.clone()));
                            self.layer_surfaces.remove(lid);
                            self.layer_textures.remove(lid);
                        }
                        sel_restores.push((
                            *doc_id,
                            *before_width,
                            *before_height,
                            selection_before.clone(),
                        ));
                    }
                    UndoDelta::VectorLayerPatch {
                        layer_id, before, ..
                    } => {
                        vector_restores.push((*layer_id, before.clone()));
                    }
                    UndoDelta::LayerOffset {
                        doc_id,
                        layer_id,
                        before_offset,
                        ..
                    } => {
                        if let Some(surface) = self.layer_surfaces.get_mut(layer_id) {
                            surface.set_offset(before_offset.0, before_offset.1);
                        }
                        if let Some((w, h)) = self
                            .host
                            .core
                            .latest_snapshot()
                            .documents
                            .iter()
                            .find(|d| d.id == *doc_id)
                            .map(|d| (d.width, d.height))
                        {
                            self.project_layer_surface_to_canvas(*layer_id, w, h);
                        }
                    }
                    UndoDelta::LayerSurfaceSnapshot {
                        doc_id,
                        layer_id,
                        before,
                        ..
                    } => {
                        self.layer_surfaces.insert(*layer_id, before.clone());
                        if let Some((w, h)) = self
                            .host
                            .core
                            .latest_snapshot()
                            .documents
                            .iter()
                            .find(|d| d.id == *doc_id)
                            .map(|d| (d.width, d.height))
                        {
                            self.project_layer_surface_to_canvas(*layer_id, w, h);
                        }
                    }
                }
            }
            let label = tx.label.clone();
            self.redo_stack.push(tx);
            for (lid, rect) in dirty_layers {
                self.update_layer_texture_partial(lid, rect);
            }
            for (lid, snapshot) in vector_restores {
                if let Some(current) = self.host.core.latest_snapshot().active_document() {
                    self.restore_vector_layer_snapshot(
                        lid,
                        current.width,
                        current.height,
                        snapshot,
                    );
                }
            }
            for (did, w, h, snap) in sel_restores {
                self.apply_selection_snapshot(did, w, h, snap.as_deref());
            }
            self.status_notice = Some(format!("Undo: {label}"));
        }
    }

    pub(super) fn redo_active_doc(&mut self, state: &AppState) {
        self.commit_move_floating_selection();
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(pos) = self.redo_stack.iter().rposition(|e| e.doc_id == doc.id) {
            let tx = self.redo_stack.remove(pos);
            let mut dirty_layers: Vec<(u64, PixelRect)> = Vec::new();
            let mut sel_restores: Vec<(u64, u32, u32, Option<Vec<u8>>)> = Vec::new();
            let mut vector_restores: Vec<(u64, Vec<VectorShapeItem>)> = Vec::new();
            for delta in &tx.deltas {
                match delta {
                    UndoDelta::LayerStack { after, .. } => {
                        self.restore_layer_stack(doc, after);
                    }
                    UndoDelta::RasterizedLayer { after, .. } => {
                        self.restore_rasterized_layer(doc, after);
                    }
                    UndoDelta::LayerMaskEffect {
                        layer_id, after, ..
                    } => {
                        self.dispatch(AppCommand::SetLayerMaskEffect {
                            id: *layer_id,
                            effect: *after,
                        });
                    }
                    UndoDelta::LayerStyle {
                        layer_id,
                        after_opacity,
                        after_fill,
                        after_blend,
                        after_style,
                        ..
                    } => {
                        self.dispatch(AppCommand::SetLayerStyle {
                            id: *layer_id,
                            style: after_style.clone(),
                            opacity_pct: Some(*after_opacity),
                            fill_pct: Some(*after_fill),
                            blend_mode: Some(*after_blend),
                        });
                    }
                    UndoDelta::AddedLayerSubtree {
                        doc_id,
                        index,
                        root_id,
                        content,
                        ..
                    } => {
                        self.dispatch(AppCommand::RestoreLayerSubtree {
                            doc_id: *doc_id,
                            index: *index,
                            active_layer_id: *root_id,
                            layers: content.iter().map(|entry| entry.layer.clone()).collect(),
                        });
                        for entry in content {
                            if let Some(items) = &entry.vector_items {
                                self.restore_vector_layer_snapshot(
                                    entry.layer.id,
                                    doc.width,
                                    doc.height,
                                    items.clone(),
                                );
                            } else if let Some(pixels) = &entry.pixels {
                                self.layer_pixels.insert(entry.layer.id, pixels.clone());
                            }
                        }
                    }
                    UndoDelta::PixelPatch(entry) => {
                        if let Some((w, _h, rgba)) = self.layer_pixels.get_mut(&entry.layer_id) {
                            apply_rgba_patch(rgba, *w, entry.rect, &entry.after);
                            dirty_layers.push((entry.layer_id, entry.rect));
                        }
                        self.sync_canvas_rect_to_surface(entry.layer_id, entry.rect);
                    }
                    UndoDelta::SelectionPatch {
                        doc_id,
                        after,
                        width,
                        height,
                        ..
                    } => {
                        sel_restores.push((*doc_id, *width, *height, after.clone()));
                    }
                    UndoDelta::DocumentGeometry {
                        doc_id,
                        after_width,
                        after_height,
                        after_bg_rgba,
                        layers,
                        selection_after,
                        ..
                    } => {
                        self.dispatch(AppCommand::ResizeDocument {
                            width: *after_width,
                            height: *after_height,
                            background_rgba: Some(*after_bg_rgba),
                        });
                        for (lid, _, after_rgba) in layers {
                            self.layer_pixels
                                .insert(*lid, (*after_width, *after_height, after_rgba.clone()));
                            self.layer_surfaces.remove(lid);
                            self.layer_textures.remove(lid);
                        }
                        sel_restores.push((
                            *doc_id,
                            *after_width,
                            *after_height,
                            selection_after.clone(),
                        ));
                    }
                    UndoDelta::VectorLayerPatch {
                        layer_id, after, ..
                    } => {
                        vector_restores.push((*layer_id, after.clone()));
                    }
                    UndoDelta::LayerOffset {
                        doc_id,
                        layer_id,
                        after_offset,
                        ..
                    } => {
                        if let Some(surface) = self.layer_surfaces.get_mut(layer_id) {
                            surface.set_offset(after_offset.0, after_offset.1);
                        }
                        if let Some((w, h)) = self
                            .host
                            .core
                            .latest_snapshot()
                            .documents
                            .iter()
                            .find(|d| d.id == *doc_id)
                            .map(|d| (d.width, d.height))
                        {
                            self.project_layer_surface_to_canvas(*layer_id, w, h);
                        }
                    }
                    UndoDelta::LayerSurfaceSnapshot {
                        doc_id,
                        layer_id,
                        after,
                        ..
                    } => {
                        self.layer_surfaces.insert(*layer_id, after.clone());
                        if let Some((w, h)) = self
                            .host
                            .core
                            .latest_snapshot()
                            .documents
                            .iter()
                            .find(|d| d.id == *doc_id)
                            .map(|d| (d.width, d.height))
                        {
                            self.project_layer_surface_to_canvas(*layer_id, w, h);
                        }
                    }
                }
            }
            let label = tx.label.clone();
            self.undo_stack.push(tx);
            for (lid, rect) in dirty_layers {
                self.update_layer_texture_partial(lid, rect);
            }
            for (lid, snapshot) in vector_restores {
                if let Some(current) = self.host.core.latest_snapshot().active_document() {
                    self.restore_vector_layer_snapshot(
                        lid,
                        current.width,
                        current.height,
                        snapshot,
                    );
                }
            }
            for (did, w, h, snap) in sel_restores {
                self.apply_selection_snapshot(did, w, h, snap.as_deref());
            }
            self.status_notice = Some(format!("Redo: {label}"));
        }
    }
}
