use super::*;

impl PainterGuiApp {
    pub(super) fn reset_active_view(&mut self, ctx: &Context, state: &AppState) {
        self.set_active_rotation(state, 0.0);
        if let Some(id) = state.active_doc_id
            && let Some(v) = self.views_by_doc.get_mut(&id)
        {
            v.mirrored_x = false;
        }
        self.fit_active_doc(ctx, state);
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &Context) {
        self.is_fullscreen = !self.is_fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
    }

    pub(super) fn activate_crop_tool(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            self.crop_tool.doc_id = Some(doc.id);
            let sel_bounds = self.selections_by_doc.get(&doc.id).and_then(|m| m.bounds());
            self.crop_tool.rect = sel_bounds;
            self.crop_tool.drag_handle = CropHandle::None;
        }
        self.dispatch(AppCommand::SelectTool { tool: ToolId::Crop });
    }

    pub(super) fn open_liquify_dialog(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        match resolve_apply_targets(
            doc,
            default_apply_options(has_sel, false),
            OperationKind::PixelPaint,
            has_sel,
            false,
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
                let src = self.snapshot_layer_pixels(doc, lid);
                let sel_ref = self.selections_by_doc.get(&doc.id);
                self.active_liquify_dialog = Some(LiquifyDialog::open(
                    doc.id,
                    lid,
                    alpha_locked,
                    &src,
                    doc.width,
                    doc.height,
                    sel_ref,
                ));
            }
        }
    }

    pub(super) fn render_liquify_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_liquify_dialog.take() else {
            return;
        };
        match dlg.show(ctx, s) {
            LiquifyOutcome::Open => {
                self.active_liquify_dialog = Some(dlg);
            }
            LiquifyOutcome::Cancel => {}
            LiquifyOutcome::Apply => {
                if let Some(doc) = state.documents.iter().find(|d| d.id == dlg.doc_id) {
                    let lid = dlg.layer_id;
                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                    let buf = &mut self
                        .layer_pixels
                        .entry(lid)
                        .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                        .2;
                    let sel_ref = self.selections_by_doc.get(&doc.id);
                    if let Some(undo) = dlg.apply_to_full_layer(buf, sel_ref) {
                        self.reupload_layer_texture_full(lid);
                        self.push_pixel_undo(s.menu_liquify, undo);
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                }
            }
        }
    }

    pub(super) fn is_channel_view_filtered(&self) -> bool {
        self.channel_solo.is_some() || !self.channel_visible.iter().all(|&v| v)
    }

    pub(super) fn channel_view_summary(&self) -> String {
        if let Some(ch) = self.channel_solo {
            return match ch {
                0 => "Red",
                1 => "Green",
                2 => "Blue",
                _ => "Alpha",
            }
            .to_owned();
        }
        let mut names = Vec::new();
        for (i, n) in ["R", "G", "B", "A"].iter().enumerate() {
            if self.channel_visible[i] {
                names.push(*n);
            }
        }
        if names.is_empty() {
            "None".to_owned()
        } else {
            names.join("+")
        }
    }

    pub(super) fn reset_channel_view(&mut self) {
        self.channel_solo = None;
        self.channel_visible = [true; 4];
        self.active_channel_idx = 0;
        self.active_saved_channel_id = None;
    }

    pub(super) fn load_channel_as_selection(
        &mut self,
        state: &AppState,
        channel_opt: Option<usize>,
        saved_id: Option<u64>,
        op: SelectionOp,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let incoming = if let Some(sid) = saved_id {
            let Some(ch) = self
                .saved_channels_by_doc
                .get(&doc.id)
                .and_then(|v| v.iter().find(|c| c.id == sid))
            else {
                return;
            };
            ch.mask.clone()
        } else {
            let comp = self.composite_doc_buffer(doc);
            extract_channel_mask(&comp, channel_opt)
        };
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.combine_mask(&incoming, op);
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Load Channel as Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    pub(super) fn save_selection_as_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let mask = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec())
            .unwrap_or_else(|| vec![0u8; (doc.width as usize) * (doc.height as usize)]);
        let id = self.next_saved_channel_id;
        self.next_saved_channel_id += 1;
        let list = self.saved_channels_by_doc.entry(doc.id).or_default();
        let name = format!("Alpha {}", list.len() + 1);
        list.push(SavedChannel::new(id, name, doc.width, doc.height, mask));
        self.active_saved_channel_id = Some(id);
    }

    pub(super) fn new_empty_alpha_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let id = self.next_saved_channel_id;
        self.next_saved_channel_id += 1;
        let list = self.saved_channels_by_doc.entry(doc.id).or_default();
        let name = format!("Alpha {}", list.len() + 1);
        list.push(SavedChannel::new(
            id,
            name,
            doc.width,
            doc.height,
            vec![0u8; (doc.width as usize) * (doc.height as usize)],
        ));
        self.active_saved_channel_id = Some(id);
    }

    pub(super) fn new_layer_from_active_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let (name, mask) = if let Some(sid) = self.active_saved_channel_id
            && let Some(ch) = self
                .saved_channels_by_doc
                .get(&doc.id)
                .and_then(|v| v.iter().find(|c| c.id == sid))
        {
            (format!("{} Channel", ch.name), ch.mask.clone())
        } else {
            let (lbl, ch_opt) = match self.active_channel_idx {
                1 => ("Red", Some(0)),
                2 => ("Green", Some(1)),
                3 => ("Blue", Some(2)),
                4 => ("Alpha", Some(3)),
                _ => ("RGB", None),
            };
            let comp = self.composite_doc_buffer(doc);
            (
                format!("{lbl} Channel"),
                extract_channel_mask(&comp, ch_opt),
            )
        };
        let rgba = channel_mask_to_grayscale_rgba(&mask);
        self.dispatch(AppCommand::AddLayer { name: Some(name) });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let new_lid = udoc.active_layer_id;
            self.layer_pixels
                .insert(new_lid, (udoc.width, udoc.height, rgba));
            self.reupload_layer_texture_full(new_lid);
            self.reset_channel_view();
            self.dispatch(AppCommand::MarkDirty { id: udoc.id });
        }
    }

    pub(super) fn delete_active_saved_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(sid) = self.active_saved_channel_id.take() else {
            return;
        };
        if let Some(list) = self.saved_channels_by_doc.get_mut(&doc.id) {
            list.retain(|c| c.id != sid);
        }
    }

    pub(super) fn duplicate_channel_as_saved(
        &mut self,
        state: &AppState,
        channel_opt: Option<usize>,
        saved_id: Option<u64>,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let (name, mask) = if let Some(sid) = saved_id
            && let Some(ch) = self
                .saved_channels_by_doc
                .get(&doc.id)
                .and_then(|v| v.iter().find(|c| c.id == sid))
        {
            (format!("{} Copy", ch.name), ch.mask.clone())
        } else {
            let lbl = match channel_opt {
                Some(0) => "Red",
                Some(1) => "Green",
                Some(2) => "Blue",
                Some(3) => "Alpha",
                _ => "RGB",
            };
            let comp = self.composite_doc_buffer(doc);
            (
                format!("{lbl} Copy"),
                extract_channel_mask(&comp, channel_opt),
            )
        };
        let id = self.next_saved_channel_id;
        self.next_saved_channel_id += 1;
        let list = self.saved_channels_by_doc.entry(doc.id).or_default();
        list.push(SavedChannel::new(id, name, doc.width, doc.height, mask));
        self.active_saved_channel_id = Some(id);
    }

    pub(super) fn invert_saved_channel(&mut self, state: &AppState, saved_id: u64) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(list) = self.saved_channels_by_doc.get_mut(&doc.id)
            && let Some(ch) = list.iter_mut().find(|c| c.id == saved_id)
        {
            for b in &mut ch.mask {
                *b = 255u8.saturating_sub(*b);
            }
        }
    }

    pub(super) fn fill_saved_channel(&mut self, state: &AppState, saved_id: u64, value: u8) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(list) = self.saved_channels_by_doc.get_mut(&doc.id)
            && let Some(ch) = list.iter_mut().find(|c| c.id == saved_id)
        {
            ch.mask.fill(value);
        }
    }

    pub(super) fn nudge_selection(&mut self, state: &AppState, dx: i32, dy: i32) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if !self.has_active_selection(doc.id) {
            return;
        }
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
            sel.translate(dx, dy);
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(
                doc.id,
                "Move Selection",
                doc.width,
                doc.height,
                before,
                after,
            );
        }
    }

    pub(super) fn active_doc_size(state: &AppState) -> Option<(u64, Vec2)> {
        state
            .active_document()
            .map(|d| (d.id, Vec2::new(d.width as f32, d.height as f32)))
    }

    pub(super) fn sync_core_zoom_pct(&self, view_pct: f64) {
        self.dispatch(AppCommand::SetZoom {
            zoom_pct: view_pct.round().clamp(1.0, 12800.0) as u32,
        });
    }

    pub(super) fn step_active_zoom(&mut self, ctx: &Context, state: &AppState, zoom_in: bool) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let pct = {
                let view = self.views_by_doc.entry(id).or_default();
                let next = next_zoom_ladder_step(view.view_zoom_pct(ppp), zoom_in);
                view.set_view_zoom_centered(next, ppp, vp, doc_size);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(pct);
        }
    }

    pub(super) fn set_active_zoom_pct(&mut self, ctx: &Context, state: &AppState, pct: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let out_pct = {
                let view = self.views_by_doc.entry(id).or_default();
                view.set_view_zoom_centered(pct, ppp, vp, doc_size);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(out_pct);
        }
    }

    pub(super) fn fit_active_doc(&mut self, ctx: &Context, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            self.fit_doc_to_size(ctx, id, doc_size.x as u32, doc_size.y as u32);
        }
    }

    pub(super) fn fit_doc_to_size(&mut self, ctx: &Context, doc_id: u64, width: u32, height: u32) {
        let ppp = ctx.pixels_per_point();
        let vp = self.last_viewport_rect;
        let doc_size = Vec2::new(width.max(1) as f32, height.max(1) as f32);
        let pct = {
            let view = self.views_by_doc.entry(doc_id).or_default();
            view.fit_to_view(vp, doc_size, ppp);
            view.view_zoom_pct(ppp)
        };
        self.sync_core_zoom_pct(pct);
    }

    pub(super) fn fill_active_doc(&mut self, ctx: &Context, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let pct = {
                let view = self.views_by_doc.entry(id).or_default();
                view.fill_to_view(vp, doc_size, ppp);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(pct);
        }
    }

    pub(super) fn set_active_rotation(&mut self, state: &AppState, angle_deg: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let next_cdeg = {
                let view = self.views_by_doc.entry(id).or_default();
                view.set_rotation_about_center(angle_deg, vp, doc_size);
                (view.angle_deg * 100.0).round() as i32
            };
            self.dispatch_view_ui_transform(Some(next_cdeg), None);
        }
    }

    pub(super) fn rotate_active_by(&mut self, state: &AppState, delta_deg: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let next_cdeg = {
                let view = self.views_by_doc.entry(id).or_default();
                let next = view.angle_deg + delta_deg;
                view.set_rotation_about_center(next, vp, doc_size);
                (view.angle_deg * 100.0).round() as i32
            };
            self.dispatch_view_ui_transform(Some(next_cdeg), None);
        }
    }

    pub(super) fn scroll_active_page(&mut self, state: &AppState, dx: f32, dy: f32) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.scroll_page(dx, dy, vp, doc_size);
        }
    }

    pub(super) fn toggle_active_mirror_x(&mut self, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let mirrored = {
                let view = self.views_by_doc.entry(id).or_default();
                view.toggle_mirror_x(vp, doc_size);
                view.mirrored_x
            };
            self.dispatch_view_ui_transform(None, Some(mirrored));
        }
    }

    fn dispatch_view_ui_transform(&self, rotation_cdeg: Option<i32>, mirror_view: Option<bool>) {
        self.dispatch(AppCommand::SetWorkspaceUi {
            active_dialog: None,
            show_tool_rail: None,
            show_toolbar: None,
            show_right_sidebar: None,
            show_statusbar: None,
            canvas_only_mode: None,
            pan_x_px: None,
            pan_y_px: None,
            rotation_cdeg,
            mirror_view,
        });
    }

    pub(super) fn pan_active_by(&mut self, state: &AppState, dx: f32, dy: f32) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.pan.x += dx;
            view.pan.y += dy;
            view.constrain_pan(vp, doc_size);
        }
    }

    pub(super) fn scroll_active_corner(&mut self, state: &AppState, top_left: bool) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.scroll_to_corner(top_left, vp, doc_size);
        }
    }
}
