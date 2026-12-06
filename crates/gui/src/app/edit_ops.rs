use super::*;

impl PainterGuiApp {
    pub(super) fn copy_active(&mut self, state: &AppState, merged: bool, s: &Strings) -> bool {
        self.commit_move_floating_selection();
        if !merged && self.copy_selected_vector_objects(state) {
            return true;
        }
        let Some(doc) = state.active_document() else {
            return false;
        };
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty());
        let target_lid = if state.active_tool == ToolId::Move {
            self.move_tool
                .selected_targets
                .iter()
                .find_map(|t| match *t {
                    MoveTarget::Layer(lid) => Some(lid),
                    MoveTarget::VectorObject { .. } => None,
                })
                .unwrap_or(doc.active_layer_id)
        } else {
            doc.active_layer_id
        };
        let src_buf = if merged {
            self.composite_doc_buffer(doc)
        } else {
            self.snapshot_layer_pixels(doc, target_lid)
        };
        if let Some(clip) = copy_region_rgba(&src_buf, doc.width, doc.height, sel) {
            self.clipboard.set_image(clip);
            self.last_clipboard_is_vector = false;
            self.status_notice = Some(if merged {
                s.menu_copy_merged.to_owned()
            } else {
                s.menu_copy.to_owned()
            });
            true
        } else {
            self.status_notice = Some("Nothing to copy in selected area".to_owned());
            false
        }
    }

    pub(super) fn cut_active(&mut self, state: &AppState, s: &Strings) {
        if self.cut_selected_vector_objects(state, s) {
            return;
        }
        if self.copy_active(state, false, s) {
            self.clear_active_layer_pixels(state, s);
        }
    }

    pub(super) fn paste_from_clipboard(
        &mut self,
        state: &AppState,
        into_selection: bool,
        s: &Strings,
    ) {
        self.commit_move_floating_selection();
        // If a Floating Paste / Free Transform is already active, commit it first so repeated
        // Ctrl+V acts as a smooth "stamp & place next" workflow without losing prior placement.
        if self.free_transform.is_some() {
            self.commit_free_transform();
        }
        if self.last_clipboard_is_vector && self.clipboard.has_external_image_update() {
            self.last_clipboard_is_vector = false;
        }
        if self.last_clipboard_is_vector
            && !self.vector_clipboard.is_empty()
            && self.paste_vector_shapes_ex(state, into_selection)
        {
            if !into_selection
                && let Some(doc) = state.active_document()
                && self.selections_by_doc.remove(&doc.id).is_some()
            {
                self.invalidate_quick_mask_texture(doc.id);
            }
            if state.active_tool != ToolId::Move {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
            }
            return;
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(clip) = self.clipboard.get_image() else {
            self.status_notice = Some(s.clipboard_empty.to_owned());
            return;
        };

        let has_sel = self.has_active_selection(doc.id);
        let can_paint_active = resolve_apply_targets(
            doc,
            default_apply_options(has_sel, false),
            OperationKind::PixelPaint,
            has_sel,
            false,
        );

        let (work_doc, target_lid) = match can_paint_active {
            Ok(_) => (doc.clone(), doc.active_layer_id),
            Err(reason) if into_selection => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
            Err(_) => {
                // Active layer is non-raster (Vector/Group) or locked: auto-create a Paint layer
                // so Ctrl+V still opens an interactive Floating Paste frame smoothly.
                self.dispatch(AppCommand::AddLayer {
                    name: Some("Pasted Layer".to_owned()),
                });
                let updated = self.host.core.latest_snapshot();
                let Some(udoc) = updated.active_document().cloned() else {
                    return;
                };
                let new_lid = udoc.active_layer_id;
                (udoc, new_lid)
            }
        };

        let byte_len = (work_doc.width as usize) * (work_doc.height as usize) * 4;
        let buf = &self
            .layer_pixels
            .entry(target_lid)
            .or_insert_with(|| (work_doc.width, work_doc.height, vec![0u8; byte_len]))
            .2;
        let sel_ref = self.selections_by_doc.get(&work_doc.id);
        let (ox, oy) = if into_selection {
            if let Some(b) = sel_ref.and_then(|m| m.bounds()) {
                (
                    b.x0 as i32 + (b.width() as i32 - clip.width as i32) / 2,
                    b.y0 as i32 + (b.height() as i32 - clip.height as i32) / 2,
                )
            } else {
                (clip.origin_x, clip.origin_y)
            }
        } else {
            // Standard Paste (Ctrl+V): always center on the image
            (
                (work_doc.width as i32 - clip.width as i32) / 2,
                (work_doc.height as i32 - clip.height as i32) / 2,
            )
        };

        let clip_mask = if into_selection { sel_ref } else { None };
        let label = if into_selection {
            s.menu_paste_into_selection
        } else {
            s.menu_paste
        };
        if let Some(sess) = FloatingTransformSession::from_pasted_rgba(
            work_doc.id,
            target_lid,
            work_doc.width,
            work_doc.height,
            buf,
            &clip.rgba,
            clip.width,
            clip.height,
            ox,
            oy,
            clip_mask,
        ) {
            // Release any prior selection and switch to Move tool so focus shifts cleanly to the
            // newly pasted floating object (except Paste Into Selection, which keeps its clip mask).
            if !into_selection && self.selections_by_doc.remove(&work_doc.id).is_some() {
                self.invalidate_quick_mask_texture(work_doc.id);
            }
            self.select_shape_tool.selected_ids.clear();
            self.select_shape_tool.selected_nodes.clear();
            self.move_tool
                .set_targets(vec![MoveTarget::Layer(target_lid)]);
            if state.active_tool != ToolId::Move {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
            }
            self.free_transform = Some(FreeTransformState::new_pasted(sess, label));
            self.update_free_transform_preview();
            self.status_notice = Some(if into_selection {
                "Floating Paste Into Selection — drag/scale/rotate, Enter to apply, Esc to cancel"
                    .to_owned()
            } else {
                "Floating Paste — drag/scale/rotate, Enter to apply, To Layer to promote, Esc to cancel"
                    .to_owned()
            });
        }
    }

    pub(super) fn new_document_from_clipboard(&mut self, ctx: &Context, s: &Strings) {
        let Some(clip) = self.clipboard.get_image() else {
            self.status_notice = Some(s.clipboard_empty.to_owned());
            return;
        };
        let layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Clipboard", None);
        self.dispatch(AppCommand::OpenDocument {
            title: "Clipboard".to_owned(),
            width: clip.width,
            height: clip.height,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0, 0, 0, 0]),
            layers: vec![layer],
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(doc) = updated.active_document() {
            let lid = doc.active_layer_id;
            self.layer_pixels
                .insert(lid, (clip.width, clip.height, clip.rgba));
            self.reupload_layer_texture_full(lid);
            self.fit_doc_to_size(ctx, doc.id, clip.width, clip.height);
        }
    }

    pub(super) fn open_define_pattern_dialog(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let composite = self.composite_doc_buffer(doc);
        let sel = self.selections_by_doc.get(&doc.id);
        let id = format!(
            "user_pat_{}",
            REQ_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let next_idx = self.patterns.iter().filter(|p| !p.builtin).count() + 1;
        let default_name = format!("Pattern {next_idx}");
        if let Some(tile) = PatternTile::define_from_rgba(
            id,
            default_name.clone(),
            &composite,
            doc.width,
            doc.height,
            sel,
            256,
        ) {
            let dlg = DefinePatternDialogState::open(default_name, tile.width, tile.height);
            self.active_define_pattern_dialog = Some((dlg, tile, None));
        } else {
            self.status_notice = Some("Cannot define pattern from an empty region".to_owned());
        }
    }

    pub(super) fn open_edit_fill_dialog(&mut self, state: &AppState) {
        if state.active_document().is_none() {
            return;
        }
        let default_pat_id = self
            .patterns
            .first()
            .map(|p| p.id.clone())
            .unwrap_or_default();
        self.active_edit_fill_dialog =
            Some(EditFillDialogState::open(state.fg_color, default_pat_id));
    }

    pub(super) fn open_stroke_selection_dialog(&mut self, state: &AppState, s: &Strings) {
        self.commit_move_floating_selection();
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        if !has_sel {
            self.status_notice = Some("Stroke Selection requires an active selection".to_owned());
            return;
        }
        if let Err(reason) = resolve_apply_targets(
            doc,
            default_apply_options(true, false),
            OperationKind::PixelPaint,
            true,
            false,
        ) {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }
        let lid = doc.active_layer_id;
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let buf = &self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
            .2;
        let Some(mut sess) =
            StrokeSelectionPreviewSession::begin(doc.id, lid, doc.width, doc.height, buf)
        else {
            return;
        };
        let default_pat_id = self
            .patterns
            .first()
            .map(|p| p.id.clone())
            .unwrap_or_default();
        let dlg = StrokeSelectionDialogState::open(state.fg_color, state.bg_color, default_pat_id);
        self.refresh_stroke_selection_preview(state, &dlg, &mut sess);
        self.active_stroke_selection_dialog = Some((dlg, sess));
    }

    pub(super) fn build_stroke_selection_params(
        state: &AppState,
        dlg: &StrokeSelectionDialogState,
        alpha_locked: bool,
    ) -> StrokeSelectionParams {
        let blend_from_idx = |idx: usize| -> BlendMode {
            BlendMode::ALL
                .get(idx)
                .copied()
                .unwrap_or(BlendMode::Normal)
        };
        StrokeSelectionParams {
            stroke_enabled: dlg.stroke_enabled,
            draw_mode: match dlg.draw_mode {
                UiStrokeDrawMode::Line => StrokeDrawMode::Line,
                UiStrokeDrawMode::CurrentBrush => StrokeDrawMode::CurrentBrush,
            },
            position: match dlg.position {
                UiStrokePosition::Inside => StrokePosition::Inside,
                UiStrokePosition::Center => StrokePosition::Center,
                UiStrokePosition::Outside => StrokePosition::Outside,
            },
            line_width: dlg.line_width.clamp(1.0, 200.0),
            color_source: match dlg.color_source {
                UiStrokeColorSource::Foreground => StrokeColorSource::Foreground,
                UiStrokeColorSource::Background => StrokeColorSource::Background,
                UiStrokeColorSource::Custom => StrokeColorSource::Color(dlg.custom_stroke_color),
            },
            fg_color: state.fg_color,
            bg_color: state.bg_color,
            anti_alias: dlg.anti_alias,
            opacity: (dlg.stroke_opacity / 100.0).clamp(0.0, 1.0),
            blend_mode: blend_from_idx(dlg.stroke_blend_mode_idx),
            fill_enabled: dlg.fill_enabled,
            fill_mode: match dlg.fill_mode {
                UiStrokeFillMode::Foreground => StrokeFillMode::Foreground,
                UiStrokeFillMode::Background => StrokeFillMode::Background,
                UiStrokeFillMode::Custom => StrokeFillMode::Color(dlg.custom_fill_color),
                UiStrokeFillMode::Pattern => StrokeFillMode::Pattern,
            },
            fill_opacity: (dlg.fill_opacity / 100.0).clamp(0.0, 1.0),
            fill_blend_mode: blend_from_idx(dlg.fill_blend_mode_idx),
            alpha_locked,
        }
    }

    pub(super) fn refresh_stroke_selection_preview(
        &mut self,
        state: &AppState,
        dlg: &StrokeSelectionDialogState,
        sess: &mut StrokeSelectionPreviewSession,
    ) {
        let doc_id = sess.doc_id();
        let lid = sess.layer_id();
        if !dlg.preview {
            let dirty = if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                sess.restore(buf)
            } else {
                None
            };
            if let Some(d) = dirty {
                self.update_layer_texture_partial(lid, d);
            }
            return;
        }
        let alpha_locked = state
            .documents
            .iter()
            .find(|d| d.id == doc_id)
            .and_then(|d| d.layers.iter().find(|l| l.id == lid))
            .is_some_and(|l| l.alpha_locked);
        let params = Self::build_stroke_selection_params(state, dlg, alpha_locked);
        let pattern = if params.fill_enabled && params.fill_mode == StrokeFillMode::Pattern {
            self.patterns
                .iter()
                .find(|p| p.id == dlg.selected_pattern_id)
                .cloned()
        } else {
            None
        };
        let brush_params =
            if params.stroke_enabled && params.draw_mode == StrokeDrawMode::CurrentBrush {
                let mut bp = self.build_active_brush_params(state, alpha_locked, false);
                bp.opacity = params.opacity;
                bp.blend_mode = params.blend_mode;
                Some(bp)
            } else {
                None
            };
        let dirty = if let (Some((_, _, buf)), Some(sel)) = (
            self.layer_pixels.get_mut(&lid),
            self.selections_by_doc.get(&doc_id),
        ) {
            sess.apply_preview(buf, sel, &params, pattern.as_ref(), brush_params.as_ref())
        } else {
            None
        };
        if let Some(d) = dirty {
            self.update_layer_texture_partial(lid, d);
        }
    }

    pub(super) fn open_color_range_dialog(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.commit_move_floating_selection();
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .cloned()
            .unwrap_or_else(|| SelectionMask::new_empty(doc.width, doc.height));
        self.color_range_before = Some((doc.id, before));
        self.color_range_sample_center = [doc.width as f32 * 0.5, doc.height as f32 * 0.5];
        self.color_range_dialog.open_with_color(state.fg_color);
        self.refresh_color_range_preview(state);
    }

    pub(super) fn refresh_color_range_preview(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if !self.color_range_dialog.preview {
            if let Some((did, ref before)) = self.color_range_before
                && did == doc.id
            {
                self.selections_by_doc.insert(doc.id, before.clone());
            }
            return;
        }
        let rgba = self.composite_doc_buffer(doc);
        let params = ColorRangeParams {
            target_rgb: self.color_range_dialog.target_rgb,
            fuzziness: self.color_range_dialog.fuzziness.round().clamp(0.0, 200.0) as u8,
            invert: self.color_range_dialog.invert,
            localized: self.color_range_dialog.localized,
            sample_center: self.color_range_sample_center,
            range_radius: self.color_range_dialog.range_radius,
        };
        let mask = build_color_range_mask(&rgba, doc.width, doc.height, &params);
        self.selections_by_doc.insert(doc.id, mask);
        self.color_range_dialog.dirty = false;
    }

    pub(super) fn begin_selection_transform(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.commit_move_floating_selection();
        let Some(mask) = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .cloned()
        else {
            return;
        };
        let Some(bounds) = mask.bounds() else {
            return;
        };
        let xform = Transform2D {
            center_x: bounds.x0 as f32 + bounds.width() as f32 * 0.5,
            center_y: bounds.y0 as f32 + bounds.height() as f32 * 0.5,
            scale_x: 1.0,
            scale_y: 1.0,
            angle_rad: 0.0,
            flip_h: false,
            flip_v: false,
        };
        self.selection_transform = Some(SelectionTransformSession {
            doc_id: doc.id,
            orig_mask: mask,
            xform,
            drag_mode: TransformDragMode::None,
            drag_start_doc: Pos2::ZERO,
            drag_start_xform: xform,
        });
        self.status_notice =
            Some("Transform Selection: drag handles, Enter to apply, Esc to cancel".to_owned());
    }

    pub(super) fn apply_selection_transform_preview(&mut self) {
        let Some(sess) = self.selection_transform.as_ref() else {
            return;
        };
        let next = transform_selection_mask(&sess.orig_mask, &sess.xform, ResampleFilter::Bilinear);
        self.selections_by_doc.insert(sess.doc_id, next);
    }

    pub(super) fn commit_selection_transform(&mut self) {
        let Some(sess) = self.selection_transform.take() else {
            return;
        };
        let w = sess.orig_mask.width();
        let h = sess.orig_mask.height();
        let before = (!sess.orig_mask.is_empty()).then(|| sess.orig_mask.raw_mask().to_vec());
        let next = transform_selection_mask(&sess.orig_mask, &sess.xform, ResampleFilter::Bilinear);
        let after = (!next.is_empty()).then(|| next.raw_mask().to_vec());
        self.selections_by_doc.insert(sess.doc_id, next);
        if before != after {
            self.push_selection_undo(sess.doc_id, "Transform Selection", w, h, before, after);
        }
        self.status_notice = Some("Transform Selection applied".to_owned());
    }

    pub(super) fn cancel_selection_transform(&mut self) {
        if let Some(sess) = self.selection_transform.take() {
            self.selections_by_doc.insert(sess.doc_id, sess.orig_mask);
        }
    }

    pub(super) fn apply_edit_fill_from_dialog(
        &mut self,
        state: &AppState,
        dlg: &EditFillDialogState,
        s: &Strings,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        if let Err(reason) = resolve_apply_targets(
            doc,
            default_apply_options(has_sel, state.quick_mask),
            OperationKind::PixelPaint,
            has_sel,
            state.quick_mask,
        ) {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }

        let content = match dlg.content {
            UiEditFillContent::Foreground => EditFillContent::Foreground,
            UiEditFillContent::Background => EditFillContent::Background,
            UiEditFillContent::Color => EditFillContent::Color(dlg.custom_color),
            UiEditFillContent::ContentAware => {
                if !has_sel {
                    self.status_notice =
                        Some("Content-Aware Fill requires an active selection".to_owned());
                    return;
                }
                EditFillContent::ContentAware
            }
            UiEditFillContent::Pattern => EditFillContent::Pattern,
            UiEditFillContent::Black => EditFillContent::Black,
            UiEditFillContent::Gray50 => EditFillContent::Gray50,
            UiEditFillContent::White => EditFillContent::White,
        };
        let pattern = if content == EditFillContent::Pattern {
            self.patterns
                .iter()
                .find(|p| p.id == dlg.selected_pattern_id)
                .cloned()
        } else {
            None
        };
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
        let params = EditFillParams {
            content,
            fg_color: state.fg_color,
            bg_color: state.bg_color,
            blend_mode: crate::brush_bridge::to_proto_blend(dlg.blend_mode),
            opacity: dlg.opacity_pct as f32 / 100.0,
            preserve_transparency: dlg.preserve_transparency || alpha_locked,
            pattern_scale_pct: dlg.pattern_scale_pct,
            pattern_offset_x: dlg.pattern_offset_x,
            pattern_offset_y: dlg.pattern_offset_y,
        };
        if let Some(undo) = apply_edit_fill_rgba(
            doc.id,
            lid,
            buf,
            doc.width,
            doc.height,
            sel_ref,
            pattern.as_ref(),
            params,
        ) {
            let dirty = undo.rect;
            self.update_layer_texture_partial(lid, dirty);
            let label = match content {
                EditFillContent::Pattern => "Pattern Fill",
                EditFillContent::ContentAware => "Content-Aware Fill",
                _ => "Fill",
            };
            self.push_pixel_undo(label, undo);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    pub(super) fn fill_active_with_color(
        &mut self,
        state: &AppState,
        rgb: [u8; 3],
        label: &str,
        s: &Strings,
    ) {
        self.commit_move_floating_selection();
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        match resolve_apply_targets(
            doc,
            default_apply_options(has_sel, state.quick_mask),
            OperationKind::PixelPaint,
            has_sel,
            state.quick_mask,
        ) {
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
            }
            Ok(_) => {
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
                if let Some(undo) = fill_solid_rgba(
                    doc.id,
                    lid,
                    buf,
                    doc.width,
                    doc.height,
                    [rgb[0], rgb[1], rgb[2], 255],
                    sel_ref,
                    alpha_locked,
                ) {
                    let dirty = undo.rect;
                    self.update_layer_texture_partial(lid, dirty);
                    self.push_pixel_undo(label, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
        }
    }

    pub(super) fn selection_to_new_layer(&mut self, state: &AppState, s: &Strings) {
        self.commit_move_floating_selection();
        let Some(doc) = state.active_document() else {
            return;
        };
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty());
        let src_buf = self.snapshot_layer_pixels(doc, doc.active_layer_id);
        let Some(clip) = copy_region_rgba(&src_buf, doc.width, doc.height, sel) else {
            return;
        };
        self.dispatch(AppCommand::AddLayer {
            name: Some("Layer via Copy".to_owned()),
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let new_lid = udoc.active_layer_id;
            let byte_len = (udoc.width as usize) * (udoc.height as usize) * 4;
            let buf = &mut self
                .layer_pixels
                .entry(new_lid)
                .or_insert_with(|| (udoc.width, udoc.height, vec![0u8; byte_len]))
                .2;
            if let Some(undo) = paste_rgba_onto_layer(
                udoc.id,
                new_lid,
                buf,
                udoc.width,
                udoc.height,
                &clip,
                clip.origin_x,
                clip.origin_y,
                None,
                false,
            ) {
                let dirty = undo.rect;
                self.update_layer_texture_partial(new_lid, dirty);
                self.push_pixel_undo(s.menu_sel_to_new_layer, undo);
                self.dispatch(AppCommand::MarkDirty { id: udoc.id });
            }
        }
    }

    pub(super) fn trim_transparent_pixels(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let comp = self.composite_doc_buffer(doc);
        if let Some(bounds) = non_transparent_bounds(&comp, doc.width, doc.height) {
            if bounds.x0 == 0 && bounds.y0 == 0 && bounds.x1 == doc.width && bounds.y1 == doc.height
            {
                return;
            }
            self.apply_document_crop(ctx, state, bounds, s.menu_trim_transparent);
        }
    }

    pub(super) fn duplicate_active_document(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let old_buffers: Vec<(u64, Vec<u8>)> = doc
            .layers
            .iter()
            .map(|l| (l.id, self.snapshot_layer_pixels(doc, l.id)))
            .collect();
        let new_layers = doc.layers.clone();
        self.dispatch(AppCommand::OpenDocument {
            title: format!("{} Copy", doc.title),
            width: doc.width,
            height: doc.height,
            dpi: doc.dpi,
            file_path: None,
            import_path: None,
            background_rgba: Some(doc.background_rgba),
            layers: new_layers,
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(new_doc) = updated.active_document() {
            for (new_l, (_, buf)) in new_doc.layers.iter().zip(old_buffers) {
                self.layer_pixels
                    .insert(new_l.id, (new_doc.width, new_doc.height, buf));
                self.reupload_layer_texture_full(new_l.id);
            }
        }
    }

    pub(super) fn revert_active_document(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(path_str) = doc
            .file_path
            .as_deref()
            .or(doc.import_path.as_deref())
            .map(str::to_owned)
        else {
            return;
        };
        let doc_id = doc.id;
        self.dispatch(AppCommand::CloseDocument { id: doc_id });
        self.open_path_into_workspace(Path::new(&path_str));
    }
}
