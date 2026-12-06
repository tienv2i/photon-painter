use super::*;

impl PainterGuiApp {
    pub(super) fn apply_builtin_preset(&self, preset_id: &str) {
        if let Some(p) = find_builtin_preset(preset_id) {
            self.dispatch(AppCommand::ApplyBrushPreset {
                preset_id: p.id.to_owned(),
                tip_shape: p.tip_shape,
                size: p.size,
                hardness: p.hardness,
                opacity: p.opacity,
                flow: p.flow,
                spacing_pct: p.spacing_pct,
                roundness_pct: p.roundness_pct,
                angle_deg: p.angle_deg,
                smoothing_mode: p.smoothing_mode,
                smoothing_pct: p.smoothing_pct,
                eraser_mode: p.eraser_mode,
            });
        }
    }

    pub(super) fn clear_active_layer_pixels(&mut self, state: &AppState, s: &Strings) {
        self.commit_move_floating_selection();
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = default_apply_options(has_sel, state.quick_mask);
        let resolved = match resolve_apply_targets(
            doc,
            opts,
            OperationKind::PixelPaint,
            has_sel,
            state.quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
        };
        if resolved.target_selection_mask {
            self.deselect_active(state);
            return;
        }
        let Some(&lid) = resolved.layer_ids.first() else {
            return;
        };
        let alpha_locked = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .is_some_and(|l| l.alpha_locked);
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let entry = self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]));
        let before_full = entry.2.clone();
        let sel_ref = if resolved.effective_clip {
            self.selections_by_doc.get(&doc.id)
        } else {
            None
        };
        if let Some(dirty) =
            clear_surface_pixels(&mut entry.2, doc.width, doc.height, sel_ref, alpha_locked)
        {
            let before = extract_rgba_patch(&before_full, doc.width, dirty);
            let after = extract_rgba_patch(&entry.2, doc.width, dirty);
            self.update_layer_texture_partial(lid, dirty);
            self.push_pixel_undo(
                "Clear",
                PixelPatchUndo {
                    doc_id: doc.id,
                    layer_id: lid,
                    rect: dirty,
                    before,
                    after,
                },
            );
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    pub(super) fn apply_one_click_filter(
        &mut self,
        state: &AppState,
        s: &Strings,
        label: &str,
        filter: &dyn PixelFilter,
    ) {
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let mut opts = default_apply_options(has_sel, state.quick_mask);
        if opts.target == ApplyTarget::SelectionMask && !filter.supports_mask() {
            opts.target = ApplyTarget::ActiveLayer;
        }
        let resolved = match resolve_apply_targets(
            doc,
            opts,
            OperationKind::PixelFilter,
            has_sel,
            state.quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
        };
        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        let roi = if resolved.effective_clip {
            self.selections_by_doc
                .get(&doc.id)
                .and_then(|m| m.bounds())
                .unwrap_or(full_rect)
        } else {
            full_rect
        };

        if resolved.target_selection_mask {
            if !filter.supports_mask() {
                return;
            }
            let Some(sel) = self.selections_by_doc.get_mut(&doc.id) else {
                self.status_notice =
                    Some(block_reason_message(s, EditBlockReason::NoActiveSelection).to_owned());
                return;
            };
            let sess =
                FilterPreviewSession::begin_selection(doc.id, doc.width, doc.height, roi, sel);
            let mut empty_layers = HashMap::new();
            let _ = sess.apply_preview(filter, &mut empty_layers, Some(sel));
            let tx = sess.commit_transaction(label, &empty_layers, Some(sel));
            self.invalidate_quick_mask_texture(doc.id);
            if !tx.is_empty() {
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc.id });
            }
            self.status_notice = Some(label.to_owned());
            return;
        }

        let targets: Vec<(u64, bool)> = resolved
            .layer_ids
            .iter()
            .map(|&lid| {
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                (lid, alpha_locked)
            })
            .collect();
        let sel_opt = self.selections_by_doc.get_mut(&doc.id);
        let (dirty, tx) = with_borrowed_layer_buffers(
            &mut self.layer_pixels,
            &resolved.layer_ids,
            doc.width,
            doc.height,
            |bufs| {
                let sess = FilterPreviewSession::begin_layers(
                    doc.id,
                    doc.width,
                    doc.height,
                    roi,
                    resolved.effective_clip,
                    &targets,
                    bufs,
                );
                let dirty = sess.apply_preview(filter, bufs, sel_opt);
                let tx = sess.commit_transaction(label, bufs, None);
                (dirty, tx)
            },
        );
        for (lid, rect) in dirty {
            self.update_layer_texture_partial(lid, rect);
        }
        if !tx.is_empty() {
            self.push_history(tx);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
        self.status_notice = Some(label.to_owned());
    }

    pub(super) fn restore_filter_dialog_session(
        &mut self,
        dialog: &mut ActiveFilterDialog,
        doc_w: u32,
        doc_h: u32,
    ) {
        let Some(sess) = dialog.session.as_ref() else {
            return;
        };
        if sess.is_targeting_selection() {
            let mut empty = HashMap::new();
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let _ = sess.restore_all(&mut empty, sel);
            self.invalidate_quick_mask_texture(dialog.doc_id);
        } else {
            let dirty = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc_w,
                doc_h,
                |bufs| sess.restore_all(bufs, None),
            );
            for (lid, rect) in dirty {
                self.update_layer_texture_partial(lid, rect);
            }
        }
    }

    pub(super) fn apply_filter_dialog_preview(
        &mut self,
        dialog: &ActiveFilterDialog,
        doc_w: u32,
        doc_h: u32,
    ) {
        let Some(sess) = dialog.session.as_ref() else {
            return;
        };
        let filter = dialog.params.as_filter();
        if sess.is_targeting_selection() {
            let mut empty = HashMap::new();
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let _ = sess.apply_preview(filter, &mut empty, sel);
            self.invalidate_quick_mask_texture(dialog.doc_id);
        } else {
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let dirty = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc_w,
                doc_h,
                |bufs| sess.apply_preview(filter, bufs, sel),
            );
            for (lid, rect) in dirty {
                self.update_layer_texture_partial(lid, rect);
            }
        }
    }

    pub(super) fn rebuild_filter_dialog_session(
        &mut self,
        dialog: &mut ActiveFilterDialog,
        doc: &DocumentTab,
        quick_mask: bool,
        s: &Strings,
    ) {
        self.restore_filter_dialog_session(dialog, doc.width, doc.height);
        dialog.session = None;
        dialog.target_layer_ids.clear();

        let has_sel = self.has_active_selection(doc.id);
        if !dialog.kind.supports_selection_mask()
            && dialog.apply_options.target == ApplyTarget::SelectionMask
        {
            dialog.apply_options.target = ApplyTarget::ActiveLayer;
        }
        let resolved = match resolve_apply_targets(
            doc,
            dialog.apply_options,
            OperationKind::PixelFilter,
            has_sel,
            quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                dialog.block_reason = Some(reason);
                dialog.target_summary = block_reason_message(s, reason).to_owned();
                dialog.histogram = Histogram256::default();
                return;
            }
        };

        dialog.block_reason = None;
        dialog.target_summary = format_target_summary(doc, &resolved, s);

        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        let roi = if resolved.effective_clip {
            self.selections_by_doc
                .get(&doc.id)
                .and_then(|m| m.bounds())
                .unwrap_or(full_rect)
        } else {
            full_rect
        };

        if resolved.target_selection_mask {
            if let Some(sel) = self.selections_by_doc.get(&doc.id) {
                dialog.histogram = compute_histogram_mask(sel, roi);
                dialog.session = Some(FilterPreviewSession::begin_selection(
                    doc.id, doc.width, doc.height, roi, sel,
                ));
            }
        } else {
            dialog.target_layer_ids = resolved.layer_ids.clone();
            let targets: Vec<(u64, bool)> = resolved
                .layer_ids
                .iter()
                .map(|&lid| {
                    let alpha_locked = doc
                        .layers
                        .iter()
                        .find(|l| l.id == lid)
                        .is_some_and(|l| l.alpha_locked);
                    (lid, alpha_locked)
                })
                .collect();
            let primary_lid = resolved.layer_ids.first().copied();
            let sel_ref = if resolved.effective_clip {
                self.selections_by_doc.get(&doc.id)
            } else {
                None
            };
            let (sess, hist) = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc.width,
                doc.height,
                |bufs| {
                    let hist = primary_lid
                        .and_then(|lid| bufs.get(&lid))
                        .map(|rgba| {
                            compute_histogram_rgba(rgba, doc.width, doc.height, roi, sel_ref)
                        })
                        .unwrap_or_default();
                    let sess = FilterPreviewSession::begin_layers(
                        doc.id,
                        doc.width,
                        doc.height,
                        roi,
                        resolved.effective_clip,
                        &targets,
                        bufs,
                    );
                    (sess, hist)
                },
            );
            dialog.histogram = hist;
            dialog.session = Some(sess);
        }

        if dialog.live_preview {
            self.apply_filter_dialog_preview(dialog, doc.width, doc.height);
        }
    }

    pub(super) fn open_filter_dialog(
        &mut self,
        state: &AppState,
        s: &Strings,
        kind: FilterDialogKind,
    ) {
        if let Some(mut prev) = self.active_filter_dialog.take()
            && let Some(prev_doc) = state.documents.iter().find(|d| d.id == prev.doc_id)
        {
            self.restore_filter_dialog_session(&mut prev, prev_doc.width, prev_doc.height);
        }
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = default_apply_options(has_sel, state.quick_mask);
        let mut dialog =
            ActiveFilterDialog::new(doc.id, kind, opts, state.preferences.live_preview_default);
        self.rebuild_filter_dialog_session(&mut dialog, doc, state.quick_mask, s);
        self.active_filter_dialog = Some(dialog);
    }

    pub(super) fn render_active_filter_dialog(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
    ) {
        let Some(mut dialog) = self.active_filter_dialog.take() else {
            return;
        };
        let Some(doc) = state.active_document() else {
            if let Some(prev_doc) = state.documents.iter().find(|d| d.id == dialog.doc_id) {
                self.restore_filter_dialog_session(&mut dialog, prev_doc.width, prev_doc.height);
            }
            return;
        };
        if doc.id != dialog.doc_id {
            if let Some(prev_doc) = state.documents.iter().find(|d| d.id == dialog.doc_id) {
                self.restore_filter_dialog_session(&mut dialog, prev_doc.width, prev_doc.height);
            }
            return;
        }

        let has_sel = self.has_active_selection(doc.id);
        let spec = SharpDialogSpec {
            id: dialog.kind.dialog_id(),
            title: dialog.kind.title(s),
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };

        let mut target_changed = false;
        let mut params_changed = false;
        let out = {
            let ActiveFilterDialog {
                kind,
                params,
                dialog_state,
                live_preview,
                apply_options,
                histogram,
                block_reason,
                target_summary,
                ..
            } = &mut dialog;
            sharp_modal_dialog(ctx, dialog_state, &spec, Some(live_preview), |ui| {
                let (tc, pc) = render_filter_dialog_body(
                    ui,
                    *kind,
                    apply_options,
                    params,
                    histogram,
                    block_reason.is_some(),
                    target_summary,
                    has_sel,
                    s,
                );
                target_changed = tc;
                params_changed = pc;
            })
        };

        if out.cancel {
            self.restore_filter_dialog_session(&mut dialog, doc.width, doc.height);
            return;
        }

        if out.ok {
            if dialog.block_reason.is_none() {
                if !dialog.live_preview {
                    self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
                }
                if let Some(sess) = dialog.session.as_ref() {
                    let label = dialog.kind.title(s);
                    let tx = if sess.is_targeting_selection() {
                        let empty = HashMap::new();
                        let sel = self.selections_by_doc.get(&doc.id);
                        sess.commit_transaction(label, &empty, sel)
                    } else {
                        with_borrowed_layer_buffers(
                            &mut self.layer_pixels,
                            &dialog.target_layer_ids,
                            doc.width,
                            doc.height,
                            |bufs| sess.commit_transaction(label, bufs, None),
                        )
                    };
                    if !tx.is_empty() {
                        self.push_history(tx);
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                    self.status_notice = Some(label.to_owned());
                }
            }
            return;
        }

        if target_changed {
            self.rebuild_filter_dialog_session(&mut dialog, doc, state.quick_mask, s);
        } else if out.reset {
            dialog.params.reset_to_identity();
            if dialog.live_preview {
                self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
            }
        } else if out.live_preview_toggled {
            if dialog.live_preview {
                self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
            } else {
                self.restore_filter_dialog_session(&mut dialog, doc.width, doc.height);
            }
        } else if params_changed && dialog.live_preview {
            self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
        }

        self.active_filter_dialog = Some(dialog);
    }
}
