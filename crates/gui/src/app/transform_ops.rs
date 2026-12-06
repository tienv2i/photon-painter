use super::*;

impl PainterGuiApp {
    // =========================================================================
    // Wave 1: Image Size, Canvas Size, Crop, Quick Transforms & Free Transform
    // =========================================================================

    pub(super) fn open_canvas_size_dialog(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        self.active_image_size_dialog = None;
        let Some(doc) = state.active_document() else {
            return;
        };
        self.active_canvas_size_dialog = Some(CanvasSizeDialog::new(
            doc.id,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            state.preferences.live_preview_default,
        ));
    }

    pub(super) fn open_image_size_dialog(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        self.active_canvas_size_dialog = None;
        let Some(doc) = state.active_document() else {
            return;
        };
        self.active_image_size_dialog = Some(ImageSizeDialog::new(
            doc.id,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            state.preferences.live_preview_default,
        ));
    }

    pub(super) fn read_or_zero_layer_buf(&self, layer_id: u64, w: u32, h: u32) -> Vec<u8> {
        let expected = (w as usize) * (h as usize) * 4;
        if let Some((lw, lh, buf)) = self.layer_pixels.get(&layer_id)
            && *lw == w
            && *lh == h
            && buf.len() == expected
        {
            buf.clone()
        } else {
            vec![0u8; expected]
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn commit_document_geometry_change(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
        label: impl Into<String>,
        after_width: u32,
        after_height: u32,
        after_bg_rgba: [u8; 4],
        layers: Vec<(u64, Vec<u8>, Vec<u8>)>,
        selection_before: Option<Vec<u8>>,
        selection_after: Option<Vec<u8>>,
        transform_vector: Option<impl Fn(&mut VectorShapeItem)>,
    ) {
        self.dispatch(AppCommand::ResizeDocument {
            width: after_width,
            height: after_height,
            background_rgba: Some(after_bg_rgba),
        });
        for (lid, _, after_rgba) in &layers {
            self.layer_pixels
                .insert(*lid, (after_width, after_height, after_rgba.clone()));
            self.layer_textures.remove(lid);
        }
        self.apply_selection_snapshot(
            doc.id,
            after_width,
            after_height,
            selection_after.as_deref(),
        );
        self.crop_tool.clear();
        let lbl = label.into();
        let mut deltas = vec![UndoDelta::DocumentGeometry {
            doc_id: doc.id,
            before_width: doc.width,
            before_height: doc.height,
            before_bg_rgba: doc.background_rgba,
            after_width,
            after_height,
            after_bg_rgba,
            layers,
            selection_before,
            selection_after,
        }];
        if let Some(transform_vector) = transform_vector {
            for layer in doc
                .layers
                .iter()
                .filter(|layer| layer.kind == LayerNodeKind::Vector)
            {
                let before = self.snapshot_vector_items(layer.id);
                let mut after = before.clone();
                after.iter_mut().for_each(&transform_vector);
                self.restore_vector_layer_snapshot(
                    layer.id,
                    after_width,
                    after_height,
                    after.clone(),
                );
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: layer.id,
                    before,
                    after,
                });
            }
        }
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: lbl.clone(),
            deltas,
        });
        self.fit_doc_to_size(ctx, doc.id, after_width, after_height);
        self.status_notice = Some(format!("{lbl} ({after_width}×{after_height})"));
    }

    pub(super) fn apply_canvas_size(
        &mut self,
        ctx: &Context,
        state: &AppState,
        dst_w: u32,
        dst_h: u32,
        anchor: UiAnchor3x3,
        after_bg: [u8; 4],
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if dst_w == doc.width && dst_h == doc.height && after_bg == doc.background_rgba {
            return;
        }
        let (ax, ay) = anchor.factors();
        let (ox, oy) = canvas_anchor_offset(doc.width, doc.height, dst_w, dst_h, ax, ay);
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let after = resize_canvas_rgba(
                &before,
                doc.width,
                doc.height,
                dst_w,
                dst_h,
                ox,
                oy,
                [0, 0, 0, 0],
            );
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| resize_canvas_mask(raw, doc.width, doc.height, dst_w, dst_h, ox, oy));

        self.commit_document_geometry_change(
            ctx,
            doc,
            "Canvas Size",
            dst_w,
            dst_h,
            after_bg,
            layers_undo,
            sel_before,
            sel_after,
            Some(|item: &mut VectorShapeItem| translate_vector_item(item, ox as f32, oy as f32)),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_image_size(
        &mut self,
        ctx: &Context,
        state: &AppState,
        dst_w: u32,
        dst_h: u32,
        filter: ResampleFilter,
        mode: ImageResizeMode,
        pad_bg: [u8; 4],
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let is_pad = mode == ImageResizeMode::PadFill;
        let after_bg = if is_pad { pad_bg } else { doc.background_rgba };
        if dst_w == doc.width && dst_h == doc.height && after_bg == doc.background_rgba {
            return;
        }
        let layer_pad = if is_pad { Some([0, 0, 0, 0]) } else { None };
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let after = resize_image_rgba(
                &before, doc.width, doc.height, dst_w, dst_h, filter, layer_pad,
            );
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| resize_image_mask(raw, doc.width, doc.height, dst_w, dst_h, filter, is_pad));

        let (fit_w, fit_h) = if is_pad {
            painter_core::engine::transform::fit_dimensions(doc.width, doc.height, dst_w, dst_h)
        } else {
            (dst_w, dst_h)
        };
        self.commit_document_geometry_change(
            ctx,
            doc,
            "Image Size",
            dst_w,
            dst_h,
            after_bg,
            layers_undo,
            sel_before,
            sel_after,
            Some(|item: &mut VectorShapeItem| {
                let sx = fit_w as f32 / doc.width as f32;
                let sy = fit_h as f32 / doc.height as f32;
                scale_vector_item(item, [0.0, 0.0], sx, sy);
                item.stroke_width *= (sx + sy) * 0.5;
                translate_vector_item(
                    item,
                    ((dst_w - fit_w) / 2) as f32,
                    ((dst_h - fit_h) / 2) as f32,
                );
            }),
        );
    }

    pub(super) fn apply_document_crop(
        &mut self,
        ctx: &Context,
        state: &AppState,
        rect: PixelRect,
        label: &str,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(clamped) = PixelRect::from_clamped(
            rect.x0 as i32,
            rect.y0 as i32,
            rect.x1 as i32,
            rect.y1 as i32,
            doc.width,
            doc.height,
        ) else {
            return;
        };
        let new_w = clamped.width();
        let new_h = clamped.height();
        let preserve_unbounded = !self.crop_tool.delete_cropped_pixels;
        let mut preserved_surfaces: Vec<(u64, painter_core::engine::TiledSurface)> = Vec::new();
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let after = if preserve_unbounded && layer.kind == LayerNodeKind::Paint {
                let mut surf = self
                    .layer_surfaces
                    .get(&layer.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        painter_core::engine::TiledSurface::from_flat_rgba(
                            doc.width, doc.height, &before,
                        )
                    });
                surf.translate(-(clamped.x0 as i32), -(clamped.y0 as i32));
                let projected = surf.to_flat_rgba(new_w, new_h);
                preserved_surfaces.push((layer.id, surf));
                projected
            } else {
                crop_rgba(&before, doc.width, doc.height, clamped).2
            };
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| crop_mask(raw, doc.width, doc.height, clamped).2);

        self.commit_document_geometry_change(
            ctx,
            doc,
            label,
            new_w,
            new_h,
            doc.background_rgba,
            layers_undo,
            sel_before,
            sel_after,
            Some(|item: &mut VectorShapeItem| {
                translate_vector_item(item, -(clamped.x0 as f32), -(clamped.y0 as f32))
            }),
        );
        for (lid, surf) in preserved_surfaces {
            self.layer_surfaces.insert(lid, surf);
        }
    }

    pub(super) fn crop_to_selection(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(bounds) = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .and_then(|m| m.bounds())
        else {
            self.status_notice = Some(s.block_no_active_selection.to_owned());
            return;
        };
        self.apply_document_crop(ctx, state, bounds, s.menu_crop_to_selection);
    }

    pub(super) fn apply_document_quick_transform(
        &mut self,
        ctx: &Context,
        state: &AppState,
        kind: QuickTransformKind,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let (new_w, new_h) = match kind {
            QuickTransformKind::Rotate90Cw | QuickTransformKind::Rotate90Ccw => {
                (doc.height, doc.width)
            }
            QuickTransformKind::Rotate180
            | QuickTransformKind::FlipHorizontal
            | QuickTransformKind::FlipVertical => (doc.width, doc.height),
        };
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let (_, _, after) = quick_transform_rgba(&before, doc.width, doc.height, kind);
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| quick_transform_mask(raw, doc.width, doc.height, kind).2);

        self.commit_document_geometry_change(
            ctx,
            doc,
            format!("Image {}", kind.label()),
            new_w,
            new_h,
            doc.background_rgba,
            layers_undo,
            sel_before,
            sel_after,
            None::<fn(&mut VectorShapeItem)>,
        );
    }

    /// Return the exclusive modal session currently owning canvas input.
    #[allow(dead_code)]
    pub(super) fn active_canvas_modal(&self) -> CanvasModalSession {
        if self.free_transform.is_some() {
            CanvasModalSession::FreeTransform
        } else if self.selection_transform.is_some() {
            CanvasModalSession::SelectionTransform
        } else if self.crop_tool.rect.is_some() {
            CanvasModalSession::Crop
        } else if !self.pen_tool.draft_nodes.is_empty() {
            CanvasModalSession::PenDraft
        } else if self.text_tool.anchor_doc.is_some() {
            CanvasModalSession::TextEdit
        } else if self.color_range_dialog.open {
            CanvasModalSession::ColorRange
        } else if self.active_guide_drag.is_some() {
            CanvasModalSession::GuideDrag
        } else if self.move_tool.floating_selection.is_some() {
            CanvasModalSession::FloatingSelection
        } else {
            CanvasModalSession::None
        }
    }

    /// Commit or cancel whichever exclusive [`CanvasModalSession`] is currently active.
    #[allow(dead_code)]
    pub(super) fn settle_active_session(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
        mode: SessionSettleMode,
    ) {
        match self.active_canvas_modal() {
            CanvasModalSession::None => {}
            CanvasModalSession::FreeTransform => match mode {
                SessionSettleMode::Commit => self.commit_free_transform(),
                SessionSettleMode::Cancel => self.cancel_free_transform(),
            },
            CanvasModalSession::SelectionTransform => match mode {
                SessionSettleMode::Commit => self.commit_selection_transform(),
                SessionSettleMode::Cancel => self.cancel_selection_transform(),
            },
            CanvasModalSession::Crop => match mode {
                SessionSettleMode::Commit => {
                    if let Some(rect) = self.crop_tool.rect {
                        self.apply_document_crop(ctx, state, rect, "Crop");
                    }
                }
                SessionSettleMode::Cancel => self.crop_tool.clear(),
            },
            CanvasModalSession::PenDraft => match mode {
                SessionSettleMode::Commit => {
                    if let Some(doc) = state.active_document() {
                        self.commit_pen_draft(doc, state, false, s);
                    }
                }
                SessionSettleMode::Cancel => self.pen_tool.clear_draft(),
            },
            CanvasModalSession::TextEdit => match mode {
                SessionSettleMode::Commit => {
                    if let Some(doc) = state.active_document() {
                        self.commit_text_draft(doc, state, s);
                    }
                }
                SessionSettleMode::Cancel => self.text_tool.clear_draft(),
            },
            CanvasModalSession::ColorRange => {
                self.color_range_dialog.open = false;
            }
            CanvasModalSession::GuideDrag => {
                self.active_guide_drag = None;
            }
            CanvasModalSession::FloatingSelection => {
                self.commit_move_floating_selection();
            }
        }
    }

    pub(super) fn apply_layer_quick_transform(
        &mut self,
        state: &AppState,
        s: &Strings,
        kind: QuickTransformKind,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(active) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
            && active.kind == LayerNodeKind::Vector
        {
            let lid = match self.check_vector_edit_target(doc) {
                Ok(id) => id,
                Err(reason) => {
                    self.status_notice = Some(block_reason_message(s, reason).to_owned());
                    return;
                }
            };
            let before = self.snapshot_vector_items(lid);
            let mut after = before.clone();
            let selected_ids: Vec<u64> = if self.select_shape_tool.active_layer_id == Some(lid) {
                self.select_shape_tool.selected_ids.clone()
            } else {
                Vec::new()
            };
            if quick_transform_vector_items(&mut after, &selected_ids, kind) {
                self.commit_vector_items(doc, lid, after, Some(before), Some(kind.label()));
                self.status_notice = Some(kind.label().to_owned());
            } else {
                self.status_notice = Some("Nothing to transform on active layer".to_owned());
            }
            return;
        }
        let has_sel = self.has_active_selection(doc.id);
        let opts = ApplyOptions {
            target: ApplyTarget::ActiveLayer,
            clip_to_selection: has_sel,
        };
        if let Err(reason) =
            resolve_apply_targets(doc, opts, OperationKind::PixelPaint, has_sel, false)
        {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }
        let lid = doc.active_layer_id;
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let buf = &mut self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
            .2;
        let sel_opt = self.selections_by_doc.get_mut(&doc.id);
        let tx =
            apply_quick_transform_to_layer(doc.id, lid, doc.width, doc.height, buf, sel_opt, kind);
        if let Some(tx) = tx {
            self.reupload_layer_texture_full(lid);
            self.invalidate_quick_mask_texture(doc.id);
            let lbl = tx.label.clone();
            self.push_history(tx);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some(lbl);
        } else {
            self.status_notice = Some("Nothing to transform on active layer".to_owned());
        }
    }

    pub(super) fn begin_free_transform(&mut self, state: &AppState, s: &Strings) {
        self.begin_free_transform_in_mode(state, s, TransformMode::Free);
    }

    pub(super) fn begin_free_transform_in_mode(
        &mut self,
        state: &AppState,
        s: &Strings,
        mode: TransformMode,
    ) {
        if let Some(ft) = self.free_transform.as_mut() {
            ft.set_mode(mode);
            self.update_free_transform_preview();
            return;
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(active) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
            && active.kind == LayerNodeKind::Vector
        {
            let lid = match self.check_vector_edit_target(doc) {
                Ok(id) => id,
                Err(reason) => {
                    self.status_notice = Some(block_reason_message(s, reason).to_owned());
                    return;
                }
            };
            let before = self.snapshot_vector_items(lid);
            let sel_ids: Vec<u64> = if self.select_shape_tool.active_layer_id == Some(lid)
                && !self.select_shape_tool.selected_ids.is_empty()
            {
                self.select_shape_tool.selected_ids.clone()
            } else {
                before
                    .iter()
                    .filter(|it| it.is_editable())
                    .map(|it| it.id)
                    .collect()
            };
            let target_ids: Vec<u64> = before
                .iter()
                .filter(|it| it.is_editable() && sel_ids.contains(&it.id))
                .map(|it| it.id)
                .collect();
            if let Some(bounds) = combined_vector_bounds(&before, &target_ids)
                && let Some(sess) = FloatingTransformSession::begin_bounds(
                    doc.id, lid, doc.width, doc.height, bounds,
                )
            {
                let mut ft = FreeTransformState::new_vector(sess, before, target_ids);
                if mode != TransformMode::Free {
                    ft.set_mode(mode);
                }
                self.free_transform = Some(ft);
                self.status_notice = Some(s.menu_free_transform.to_owned());
            } else {
                self.status_notice = Some("Active layer has no shapes to transform".to_owned());
            }
            return;
        }
        let has_sel = self.has_active_selection(doc.id);
        let opts = ApplyOptions {
            target: ApplyTarget::ActiveLayer,
            clip_to_selection: has_sel,
        };
        if let Err(reason) =
            resolve_apply_targets(doc, opts, OperationKind::PixelPaint, has_sel, false)
        {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }
        let lid = doc.active_layer_id;
        let reused_sess = if self
            .move_tool
            .floating_selection
            .as_ref()
            .is_some_and(|s| s.doc_id() == doc.id && s.layer_id() == lid)
        {
            self.move_tool.floating_selection.take()
        } else {
            self.commit_move_floating_selection();
            None
        };
        let sess_opt = reused_sess.or_else(|| {
            let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
            let buf = &self
                .layer_pixels
                .entry(lid)
                .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                .2;
            let sel_ref = self.selections_by_doc.get(&doc.id);
            FloatingTransformSession::begin(doc.id, lid, doc.width, doc.height, buf, sel_ref)
        });
        if let Some(sess) = sess_opt {
            let mut ft = FreeTransformState::new(sess);
            if mode != TransformMode::Free {
                ft.set_mode(mode);
            }
            self.free_transform = Some(ft);
            self.status_notice = Some(s.menu_free_transform.to_owned());
        } else {
            self.status_notice = Some("Active layer has no pixels to transform".to_owned());
        }
    }

    pub(super) fn update_free_transform_preview(&mut self) {
        let Some(ft) = self.free_transform.as_mut() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        if let Some((before, target_ids)) = ft.vector_target.as_ref() {
            let cw = ft.session.canvas_w();
            let ch = ft.session.canvas_h();
            let mut preview = before.clone();
            for item in &mut preview {
                if target_ids.contains(&item.id) {
                    transform_vector_item_with_session(item, &ft.session);
                }
            }
            self.vector_layers.insert(lid, preview.clone());
            let rendered =
                render_vector_layer_rgba_with_text(&preview, cw, ch, rasterize_vector_text_item);
            self.layer_pixels.insert(lid, (cw, ch, rendered));
            self.reupload_layer_texture_full(lid);
            return;
        }
        let has_sel = ft.session.has_selection();
        let dirty = if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            Some(ft.session.render_preview_incremental(buf, sel))
        } else {
            None
        };
        if let Some(dirty) = dirty {
            self.update_layer_texture_partial(lid, dirty);
            if has_sel {
                self.invalidate_quick_mask_texture(doc_id);
            }
        }
    }

    pub(super) fn commit_free_transform(&mut self) {
        let Some(mut ft) = self.free_transform.take() else {
            return;
        };
        ft.session.interactive_preview = false;
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        if let Some((before, target_ids)) = ft.vector_target {
            let cw = ft.session.canvas_w();
            let ch = ft.session.canvas_h();
            let mut after = before.clone();
            for item in &mut after {
                if target_ids.contains(&item.id) {
                    transform_vector_item_with_session(item, &ft.session);
                }
            }
            self.vector_layers.insert(lid, after.clone());
            let rendered =
                render_vector_layer_rgba_with_text(&after, cw, ch, rasterize_vector_text_item);
            self.layer_pixels.insert(lid, (cw, ch, rendered));
            self.reupload_layer_texture_full(lid);
            if before != after {
                self.push_history(HistoryTransaction {
                    doc_id,
                    label: ft.commit_label.clone(),
                    deltas: vec![UndoDelta::VectorLayerPatch {
                        doc_id,
                        layer_id: lid,
                        before,
                        after,
                    }],
                });
                self.dispatch(AppCommand::MarkDirty { id: doc_id });
            }
            self.status_notice = Some(format!("{} applied", ft.commit_label));
            return;
        }
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            let _ = ft.session.render_preview(buf, sel);
            let sel_ref = self.selections_by_doc.get(&doc_id);
            let tx = ft
                .session
                .commit_transaction(&ft.commit_label, buf, sel_ref);
            if !tx.is_empty() {
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc_id });
            }
        }
        self.reupload_layer_texture_full(lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }
        self.status_notice = Some(format!("{} applied", ft.commit_label));
    }

    pub(super) fn promote_free_transform_to_new_layer(&mut self) {
        let Some(ft) = self.free_transform.take() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let orig_lid = ft.session.layer_id();
        let cw = ft.session.canvas_w();
        let ch = ft.session.canvas_h();

        if let Some((before, target_ids)) = ft.vector_target {
            // Restore original vector layer untouched and place transformed copies on a new Vector layer.
            self.vector_layers.insert(orig_lid, before.clone());
            let orig_rendered =
                render_vector_layer_rgba_with_text(&before, cw, ch, rasterize_vector_text_item);
            self.layer_pixels.insert(orig_lid, (cw, ch, orig_rendered));
            self.reupload_layer_texture_full(orig_lid);

            let mut promoted: Vec<VectorShapeItem> = before
                .into_iter()
                .filter(|it| target_ids.contains(&it.id))
                .collect();
            for item in &mut promoted {
                item.id = self.alloc_vector_item_id();
                transform_vector_item_with_session(item, &ft.session);
            }
            self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some("Transformed Vector".to_owned()),
                parent_id: None,
            });
            let updated = self.host.core.latest_snapshot();
            if let Some(udoc) = updated.active_document() {
                let new_lid = udoc.active_layer_id;
                let rendered = render_vector_layer_rgba_with_text(
                    &promoted,
                    cw,
                    ch,
                    rasterize_vector_text_item,
                );
                self.vector_layers.insert(new_lid, promoted.clone());
                self.layer_pixels.insert(new_lid, (cw, ch, rendered));
                self.reupload_layer_texture_full(new_lid);
                self.push_history(HistoryTransaction {
                    doc_id,
                    label: format!("{} to New Layer", ft.commit_label),
                    deltas: vec![UndoDelta::VectorLayerPatch {
                        doc_id,
                        layer_id: new_lid,
                        before: Vec::new(),
                        after: promoted,
                    }],
                });
                self.dispatch(AppCommand::MarkDirty { id: doc_id });
            }
            self.status_notice = Some(format!("{} promoted to new layer", ft.commit_label));
            return;
        }

        // Render the transformed floating content onto an isolated transparent buffer first,
        // then restore the original layer untouched.
        let isolated = ft.session.render_transformed_isolated();
        if let Some((_, _, orig_buf)) = self.layer_pixels.get_mut(&orig_lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            ft.session.restore(orig_buf, sel);
        }
        self.reupload_layer_texture_full(orig_lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }

        let layer_name = if ft.is_pasted {
            "Pasted Layer"
        } else {
            "Transformed Layer"
        };
        self.dispatch(AppCommand::AddLayer {
            name: Some(layer_name.to_owned()),
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let new_lid = udoc.active_layer_id;
            let empty = vec![0u8; (cw as usize) * (ch as usize) * 4];
            if let Some(rect) = painter_core::engine::non_transparent_bounds(&isolated, cw, ch) {
                let before = extract_rgba_patch(&empty, cw, rect);
                let after = extract_rgba_patch(&isolated, cw, rect);
                self.push_pixel_undo(
                    format!("{} to New Layer", ft.commit_label),
                    PixelPatchUndo {
                        doc_id,
                        layer_id: new_lid,
                        rect,
                        before,
                        after,
                    },
                );
            }
            self.layer_pixels.insert(new_lid, (cw, ch, isolated));
            self.reupload_layer_texture_full(new_lid);
            self.dispatch(AppCommand::MarkDirty { id: doc_id });
        }
        self.status_notice = Some(format!("{} promoted to new layer", ft.commit_label));
    }

    pub(super) fn cancel_free_transform(&mut self) {
        let Some(ft) = self.free_transform.take() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        if let Some((before, _)) = ft.vector_target {
            let cw = ft.session.canvas_w();
            let ch = ft.session.canvas_h();
            self.vector_layers.insert(lid, before.clone());
            let rendered =
                render_vector_layer_rgba_with_text(&before, cw, ch, rasterize_vector_text_item);
            self.layer_pixels.insert(lid, (cw, ch, rendered));
            self.reupload_layer_texture_full(lid);
            self.status_notice = Some(format!("{} cancelled", ft.commit_label));
            return;
        }
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            ft.session.restore(buf, sel);
        }
        self.reupload_layer_texture_full(lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }
        self.status_notice = Some(format!("{} cancelled", ft.commit_label));
    }

    pub(super) fn update_gradient_live_preview(&mut self, state: &AppState) {
        let Some((doc_id, lid, quick_mask, start, end)) = self
            .gradient_tool
            .live_draft
            .as_ref()
            .map(|d| (d.doc_id, d.layer_id, d.quick_mask, d.start, d.end))
        else {
            return;
        };
        let Some(doc) = state.documents.iter().find(|d| d.id == doc_id) else {
            return;
        };
        let params = self.gradient_tool.to_gradient_params(start, end);
        let has_span = (end[0] - start[0]).hypot(end[1] - start[1]) >= 0.5;
        if quick_mask {
            let sel = self
                .selections_by_doc
                .entry(doc_id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            if let Some(d) = self.gradient_tool.live_draft.as_ref()
                && sel.raw_mask().len() == d.before_buf.len()
            {
                sel.raw_mask_mut().copy_from_slice(&d.before_buf);
                sel.rebuild_cache();
            }
            if has_span {
                render_gradient_mask(sel, &params);
            }
            self.invalidate_quick_mask_texture(doc_id);
        } else {
            let alpha_locked = doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .is_some_and(|l| l.alpha_locked);
            if let Some((w, h, buf)) = self.layer_pixels.get_mut(&lid) {
                if let Some(d) = self.gradient_tool.live_draft.as_ref()
                    && buf.len() == d.before_buf.len()
                {
                    buf.copy_from_slice(&d.before_buf);
                }
                if has_span {
                    let sel_ref = self.selections_by_doc.get(&doc_id);
                    let _ = render_gradient_rgba(
                        doc_id,
                        lid,
                        buf,
                        *w,
                        *h,
                        sel_ref,
                        alpha_locked,
                        &params,
                    );
                }
            }
            self.reupload_layer_texture_full(lid);
        }
    }

    pub(super) fn commit_gradient_live_draft(&mut self, state: &AppState) {
        self.gradient_tool.drag_handle = GradientHandleDrag::None;
        let Some(draft) = self.gradient_tool.live_draft.take() else {
            return;
        };
        let Some(doc) = state.documents.iter().find(|d| d.id == draft.doc_id) else {
            return;
        };
        let has_span = (draft.end[0] - draft.start[0]).hypot(draft.end[1] - draft.start[1]) >= 0.5;
        let params = self
            .gradient_tool
            .to_gradient_params(draft.start, draft.end);
        if draft.quick_mask {
            let before = if draft.before_sel_present {
                Some(draft.before_buf.clone())
            } else {
                None
            };
            if !has_span {
                if draft.before_sel_present {
                    if let Some(sel) = self.selections_by_doc.get_mut(&draft.doc_id)
                        && sel.raw_mask().len() == draft.before_buf.len()
                    {
                        sel.raw_mask_mut().copy_from_slice(&draft.before_buf);
                        sel.rebuild_cache();
                    }
                } else {
                    self.selections_by_doc.remove(&draft.doc_id);
                }
                self.invalidate_quick_mask_texture(draft.doc_id);
                return;
            }
            let sel = self
                .selections_by_doc
                .entry(draft.doc_id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            if sel.raw_mask().len() == draft.before_buf.len() {
                sel.raw_mask_mut().copy_from_slice(&draft.before_buf);
                sel.rebuild_cache();
            }
            render_gradient_mask(sel, &params);
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(draft.doc_id);
            self.push_selection_undo(
                draft.doc_id,
                "Gradient Quick Mask",
                doc.width,
                doc.height,
                before,
                after,
            );
        } else {
            let alpha_locked = doc
                .layers
                .iter()
                .find(|l| l.id == draft.layer_id)
                .is_some_and(|l| l.alpha_locked);
            let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
            let buf = &mut self
                .layer_pixels
                .entry(draft.layer_id)
                .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                .2;
            if buf.len() == draft.before_buf.len() {
                buf.copy_from_slice(&draft.before_buf);
            }
            if !has_span {
                self.reupload_layer_texture_full(draft.layer_id);
                return;
            }
            let sel_ref = self.selections_by_doc.get(&draft.doc_id);
            if let Some(undo) = render_gradient_rgba(
                draft.doc_id,
                draft.layer_id,
                buf,
                doc.width,
                doc.height,
                sel_ref,
                alpha_locked,
                &params,
            ) {
                let dirty = undo.rect;
                self.update_layer_texture_partial(draft.layer_id, dirty);
                self.push_pixel_undo("Gradient", undo);
                self.dispatch(AppCommand::MarkDirty { id: draft.doc_id });
            } else {
                self.reupload_layer_texture_full(draft.layer_id);
            }
        }
    }

    pub(super) fn cancel_gradient_live_draft(&mut self) {
        self.gradient_tool.drag_handle = GradientHandleDrag::None;
        let Some(draft) = self.gradient_tool.live_draft.take() else {
            return;
        };
        if draft.quick_mask {
            if draft.before_sel_present {
                if let Some(sel) = self.selections_by_doc.get_mut(&draft.doc_id)
                    && sel.raw_mask().len() == draft.before_buf.len()
                {
                    sel.raw_mask_mut().copy_from_slice(&draft.before_buf);
                    sel.rebuild_cache();
                }
            } else {
                self.selections_by_doc.remove(&draft.doc_id);
            }
            self.invalidate_quick_mask_texture(draft.doc_id);
        } else {
            if let Some((_, _, buf)) = self.layer_pixels.get_mut(&draft.layer_id)
                && buf.len() == draft.before_buf.len()
            {
                buf.copy_from_slice(&draft.before_buf);
            }
            self.reupload_layer_texture_full(draft.layer_id);
        }
        self.status_notice = Some("Gradient cancelled".to_owned());
    }

    pub(super) fn render_canvas_size_dialog(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
    ) {
        let Some(mut dlg) = self.active_canvas_size_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "canvas_size_dialog",
            title: s.menu_canvas_size,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };
        let mut open_picker = false;
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let mut live_preview = dlg.live_preview;
        let out = sharp_modal_dialog(
            ctx,
            &mut dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                open_picker = dlg.render_body(ui, s);
            },
        );
        dlg.dialog_state = dialog_state;
        dlg.live_preview = live_preview;
        if open_picker {
            let rgb = dlg.custom_rgb;
            self.active_canvas_size_dialog = Some(dlg);
            self.open_size_dialog_color_picker(SizeDialogColorTarget::CanvasSize, rgb);
            return;
        }
        if out.reset {
            dlg.reset();
            self.active_canvas_size_dialog = Some(dlg);
            return;
        }
        if out.ok {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let anchor = dlg.anchor;
            let bg = dlg.target_bg_rgba();
            self.apply_canvas_size(ctx, state, dst_w, dst_h, anchor, bg);
            return;
        }
        if out.cancel {
            return;
        }
        self.active_canvas_size_dialog = Some(dlg);
    }

    pub(super) fn render_image_size_dialog(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
    ) {
        let Some(mut dlg) = self.active_image_size_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "image_size_dialog",
            title: s.menu_image_size,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };
        let mut open_picker = false;
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let mut live_preview = dlg.live_preview;
        let out = sharp_modal_dialog(
            ctx,
            &mut dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                open_picker = dlg.render_body(ui, s);
            },
        );
        dlg.dialog_state = dialog_state;
        dlg.live_preview = live_preview;
        if open_picker {
            let rgb = dlg.custom_rgb;
            self.active_image_size_dialog = Some(dlg);
            self.open_size_dialog_color_picker(SizeDialogColorTarget::ImageSize, rgb);
            return;
        }
        if out.reset {
            dlg.reset();
            self.active_image_size_dialog = Some(dlg);
            return;
        }
        if out.ok {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let filter = dlg.filter;
            let mode = dlg.mode;
            let bg = dlg.target_bg_rgba();
            self.apply_image_size(ctx, state, dst_w, dst_h, filter, mode, bg);
            return;
        }
        if out.cancel {
            return;
        }
        self.active_image_size_dialog = Some(dlg);
    }

    pub(super) fn select_all_active(&mut self, state: &AppState) {
        self.commit_move_floating_selection();
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .map(|s| s.raw_mask().to_vec());
            let sel = self
                .selections_by_doc
                .entry(doc.id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            sel.select_all();
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(doc.id, "Select All", doc.width, doc.height, before, after);
        }
    }

    pub(super) fn deselect_active(&mut self, state: &AppState) {
        self.commit_move_floating_selection();
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .filter(|s| !s.is_empty())
                .map(|s| s.raw_mask().to_vec());
            if let Some(ref bytes) = before {
                self.last_deselected_by_doc.insert(doc.id, bytes.clone());
            }
            if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                sel.deselect();
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(doc.id, "Deselect", doc.width, doc.height, before, after);
            }
        }
    }

    pub(super) fn reselect_active(&mut self, state: &AppState) {
        self.commit_move_floating_selection();
        let Some(doc) = state.active_document() else {
            return;
        };
        let expected_len = (doc.width as usize) * (doc.height as usize);
        let Some(saved) = self
            .last_deselected_by_doc
            .get(&doc.id)
            .filter(|v| v.len() == expected_len)
            .cloned()
        else {
            return;
        };
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|s| s.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.raw_mask_mut().copy_from_slice(&saved);
        sel.rebuild_cache();
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(doc.id, "Reselect", doc.width, doc.height, before, after);
    }

    pub(super) fn select_from_layer_alpha(
        &mut self,
        state: &AppState,
        layer_id: u64,
        op: SelectionOp,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let is_paint = doc
            .layers
            .iter()
            .find(|l| l.id == layer_id)
            .is_some_and(|l| l.kind == LayerNodeKind::Paint);
        if !is_paint {
            return;
        }
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let sample_buf = self
            .layer_pixels
            .get(&layer_id)
            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| vec![0u8; byte_len]);
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.apply_layer_alpha(&sample_buf, op);
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Select from Layer Alpha",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    pub(super) fn commit_polygonal_lasso(&mut self, state: &AppState) {
        if self.polygonal_lasso_points.len() < 3 {
            self.polygonal_lasso_points.clear();
            return;
        }
        let Some(doc) = state.active_document() else {
            self.polygonal_lasso_points.clear();
            return;
        };
        let pts: Vec<(f32, f32)> = std::mem::take(&mut self.polygonal_lasso_points);
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.apply_polygon_ex(&pts, self.selection_anti_alias, self.polygonal_lasso_op);
        if self.selection_feather_px > 0.1 {
            sel.feather(self.selection_feather_px);
        }
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Polygonal Lasso Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
        self.magnetic_edge_map = None;
    }

    pub(super) fn commit_bezier_selection(&mut self, state: &AppState) {
        if self.bezier_sel_nodes.len() < 3 {
            self.bezier_sel_nodes.clear();
            self.bezier_sel_dragging = false;
            return;
        }
        let Some(doc) = state.active_document() else {
            self.bezier_sel_nodes.clear();
            self.bezier_sel_dragging = false;
            return;
        };
        let nodes = std::mem::take(&mut self.bezier_sel_nodes);
        self.bezier_sel_dragging = false;
        const STEPS: usize = 24;
        let mut pts: Vec<(f32, f32)> = Vec::with_capacity(nodes.len() * STEPS);
        for idx in 0..nodes.len() {
            let a = &nodes[idx];
            let b = &nodes[(idx + 1) % nodes.len()];
            let p0 = a.pos;
            let p1 = a.handle_out;
            let p2 = b.handle_in;
            let p3 = b.pos;
            for step in 0..STEPS {
                let t = step as f32 / STEPS as f32;
                let u = 1.0 - t;
                let x = u * u * u * p0[0]
                    + 3.0 * u * u * t * p1[0]
                    + 3.0 * u * t * t * p2[0]
                    + t * t * t * p3[0];
                let y = u * u * u * p0[1]
                    + 3.0 * u * u * t * p1[1]
                    + 3.0 * u * t * t * p2[1]
                    + t * t * t * p3[1];
                pts.push((x, y));
            }
        }
        if pts.len() < 3 {
            return;
        }
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.apply_polygon_ex(&pts, self.selection_anti_alias, self.bezier_sel_op);
        if self.selection_feather_px > 0.1 {
            sel.feather(self.selection_feather_px);
        }
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Bézier Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    pub(super) fn open_selection_modify_dialog(
        &mut self,
        state: &AppState,
        kind: SelectionModifyKind,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if !self.has_active_selection(doc.id) {
            return;
        }
        let ui_kind = match kind {
            SelectionModifyKind::Feather => UiSelectionModifyKind::Feather,
            SelectionModifyKind::Expand => UiSelectionModifyKind::Expand,
            SelectionModifyKind::Contract => UiSelectionModifyKind::Contract,
            SelectionModifyKind::Border => UiSelectionModifyKind::Border,
            SelectionModifyKind::Smooth => UiSelectionModifyKind::Smooth,
        };
        self.active_selection_modify_dialog = Some(SelectionModifyDialogState::open(ui_kind));
    }

    pub(super) fn render_selection_modify_dialog(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
    ) {
        let Some(mut dlg) = self.active_selection_modify_dialog.take() else {
            return;
        };
        let out = show_selection_modify_dialog(ctx, &mut dlg, s);
        if out.applied {
            let kind = match dlg.kind {
                UiSelectionModifyKind::Feather => SelectionModifyKind::Feather,
                UiSelectionModifyKind::Expand => SelectionModifyKind::Expand,
                UiSelectionModifyKind::Contract => SelectionModifyKind::Contract,
                UiSelectionModifyKind::Border => SelectionModifyKind::Border,
                UiSelectionModifyKind::Smooth => SelectionModifyKind::Smooth,
            };
            if let Some(doc) = state.active_document() {
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                    let helper = SelectionModifyDialog {
                        kind,
                        radius_px: dlg.radius_px,
                    };
                    helper.apply_to_mask(sel);
                    let after = Some(sel.raw_mask().to_vec());
                    self.invalidate_quick_mask_texture(doc.id);
                    self.push_selection_undo(
                        doc.id,
                        SelectionModifyDialog::undo_label(kind),
                        doc.width,
                        doc.height,
                        before,
                        after,
                    );
                }
            }
            return;
        }
        if out.open {
            self.active_selection_modify_dialog = Some(dlg);
        }
    }

    pub(super) fn invert_selection_active(&mut self, state: &AppState) {
        self.commit_move_floating_selection();
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .map(|s| s.raw_mask().to_vec());
            let sel = self
                .selections_by_doc
                .entry(doc.id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            sel.invert();
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(
                doc.id,
                "Invert Selection",
                doc.width,
                doc.height,
                before,
                after,
            );
        }
    }
}
