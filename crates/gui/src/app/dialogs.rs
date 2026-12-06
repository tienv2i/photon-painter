use super::*;

impl PainterGuiApp {
    pub(super) fn render_preferences_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.pref_open {
            return;
        }
        let spec = SharpDialogSpec {
            id: "preferences_dialog",
            title: s.pref_title,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: true,
        };

        let mut tab = self.pref_tab;
        let mut draft = self.pref_draft.clone();
        let mut live_preview = self.pref_live_preview;

        let outcome = sharp_modal_dialog(
            ctx,
            &mut self.pref_dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                // Tab Switcher
                let prev_tab = tab;
                sharp_segmented_control(
                    ui,
                    &mut tab,
                    &[
                        (PrefTab::Appearance, s.pref_tab_appearance),
                        (PrefTab::Workspace, s.pref_tab_workspace),
                    ],
                    26.0,
                );
                if tab != prev_tab {
                    // Caller triggers height auto-fit after closure
                }
                ui.add_space(10.0);

                match tab {
                    PrefTab::Appearance => {
                        setting_row(ui, s.pref_theme, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.theme,
                                &[
                                    (ThemePref::System, s.theme_system),
                                    (ThemePref::Dark, s.theme_dark),
                                    (ThemePref::Light, s.theme_light),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_language, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.locale,
                                &[
                                    (Locale::En, Locale::En.native_label()),
                                    (Locale::Vi, Locale::Vi.native_label()),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_font, |ui| {
                            let w = ui.available_width();
                            sharp_dropdown(
                                ui,
                                "pref_font_dropdown",
                                &mut draft.font,
                                &[
                                    (FontPreset::NotoSans, FontPreset::NotoSans.label()),
                                    (FontPreset::Roboto, FontPreset::Roboto.label()),
                                    (
                                        FontPreset::RobotoCondensed,
                                        FontPreset::RobotoCondensed.label(),
                                    ),
                                    (FontPreset::NotoSerif, FontPreset::NotoSerif.label()),
                                    (
                                        FontPreset::NotoSerifDisplay,
                                        FontPreset::NotoSerifDisplay.label(),
                                    ),
                                    (
                                        FontPreset::LiberationSerif,
                                        FontPreset::LiberationSerif.label(),
                                    ),
                                    (FontPreset::NotoSansMono, FontPreset::NotoSansMono.label()),
                                ],
                                w,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_ui_scale, |ui| {
                            if let Some(pct) = &mut draft.ui_scale_pct {
                                let mut v = *pct as f32;
                                if sharp_scrubber(ui, "", &mut v, 75.0..=200.0, "%", 110.0) {
                                    *pct = v.round() as u16;
                                }
                                ui.add_space(8.0);
                            }
                            let mut use_system = draft.ui_scale_pct.is_none();
                            if sharp_checkbox(ui, &mut use_system, s.pref_ui_scale_system).changed()
                            {
                                draft.ui_scale_pct = if use_system { None } else { Some(100) };
                            }
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_font_scale, |ui| {
                            let w = ui.available_width();
                            let mut v = draft.font_scale_pct as f32;
                            if sharp_scrubber(ui, "", &mut v, 80.0..=150.0, "%", w) {
                                draft.font_scale_pct = v.round() as u16;
                            }
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_anti_aliasing, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.anti_aliasing,
                                &[
                                    (AntiAliasingPref::Off, s.pref_aa_off),
                                    (AntiAliasingPref::Smooth, s.pref_aa_smooth),
                                    (AntiAliasingPref::HighQuality, s.pref_aa_hq),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(s.pref_platform_hint)
                                .color(sharp_palette(ui.ctx()).text_muted),
                        );
                    }
                    PrefTab::Workspace => {
                        setting_row(ui, s.pref_tool_rail_cols, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.tool_rail_two_columns,
                                &[(false, s.pref_one_col), (true, s.pref_two_cols)],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_show_panel_titles, |ui| {
                            sharp_checkbox(ui, &mut draft.show_panel_titles, "");
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_shortcut_preset, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.shortcut_preset,
                                &[
                                    (ShortcutPreset::Photoshop, "Photoshop"),
                                    (ShortcutPreset::Krita, "Krita"),
                                ],
                                24.0,
                            );
                        });
                    }
                }
            },
        );

        if tab != self.pref_tab {
            self.pref_tab = tab;
            self.pref_dialog_state.request_auto_fit();
        }
        self.pref_draft = draft;
        self.pref_live_preview = live_preview;

        if outcome.reset {
            self.pref_draft = PreferencesState::default();
        } else if outcome.ok {
            self.pref_draft.live_preview_default = self.pref_live_preview;
            self.dispatch(AppCommand::UpdatePreferences {
                preferences: self.pref_draft.clone(),
            });
            self.pref_open = false;
        } else if outcome.cancel {
            self.pref_open = false;
        }
    }

    pub(super) fn render_new_document_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.new_doc_open {
            return;
        }
        let outcome = show_new_document_dialog(
            ctx,
            &mut self.new_doc_state,
            &mut self.new_doc_persistence,
            s,
        );
        if outcome.persistence_dirty {
            save_new_doc_persistence(&self.host.paths.config_dir, &self.new_doc_persistence);
        }
        if let Some(draft) = outcome.create {
            self.dispatch_new_document_draft(&draft);
            self.new_doc_open = false;
        } else if outcome.cancel {
            self.new_doc_open = false;
        }
    }

    pub(super) fn render_color_picker_dialog(&mut self, ctx: &Context, s: &Strings) {
        if let Some(pick) = self.screen_color_pick.poll()
            && let Some(rgb) = pick.rgb
        {
            if let Some(custom_target) = self.custom_color_target {
                self.color_picker_state.set_rgb(rgb);
                match custom_target {
                    SizeDialogColorTarget::CanvasSize => {
                        if let Some(dlg) = self.active_canvas_size_dialog.as_mut() {
                            dlg.custom_rgb = rgb;
                        }
                    }
                    SizeDialogColorTarget::ImageSize => {
                        if let Some(dlg) = self.active_image_size_dialog.as_mut() {
                            dlg.custom_rgb = rgb;
                        }
                    }
                    SizeDialogColorTarget::GradientStop => {
                        if let Some(dlg) = self.active_gradient_editor.as_mut() {
                            dlg.set_selected_stop_color(rgb);
                        }
                    }
                }
            } else if pick.for_background {
                self.dispatch(AppCommand::SetBackgroundColor { rgb });
            } else {
                self.color_picker_state.set_rgb(rgb);
                match self.color_picker_target {
                    ColorPickTarget::Foreground => {
                        self.dispatch(AppCommand::SetForegroundColor { rgb });
                    }
                    ColorPickTarget::Background => {
                        self.dispatch(AppCommand::SetBackgroundColor { rgb });
                    }
                }
            }
        }

        if !self.color_picker_open {
            self.custom_color_target = None;
            return;
        }
        let title = match self.custom_color_target {
            Some(SizeDialogColorTarget::GradientStop) => "Gradient Stop Color",
            Some(_) => s.size_background,
            None => match self.color_picker_target {
                ColorPickTarget::Foreground => s.picker_fg_title,
                ColorPickTarget::Background => s.picker_bg_title,
            },
        };
        let mut open = self.color_picker_open;
        let out = show_color_picker_dialog(
            ctx,
            &mut open,
            title,
            &mut self.color_picker_state,
            &self.custom_swatches,
            s,
        );
        self.color_picker_open = open;

        if out.pick_screen_color && !self.screen_color_pick.is_busy() {
            self.screen_color_pick.trigger(ctx, out.pick_screen_for_bg);
        }

        if let Some(custom_target) = self.custom_color_target {
            let apply_custom = |this: &mut Self, rgb: [u8; 3]| match custom_target {
                SizeDialogColorTarget::CanvasSize => {
                    if let Some(dlg) = this.active_canvas_size_dialog.as_mut() {
                        dlg.custom_rgb = rgb;
                    }
                }
                SizeDialogColorTarget::ImageSize => {
                    if let Some(dlg) = this.active_image_size_dialog.as_mut() {
                        dlg.custom_rgb = rgb;
                    }
                }
                SizeDialogColorTarget::GradientStop => {
                    if let Some(dlg) = this.active_gradient_editor.as_mut() {
                        dlg.set_selected_stop_color(rgb);
                    }
                }
            };
            if out.cancelled {
                let init = self.color_picker_state.initial_rgb;
                apply_custom(self, init);
                self.custom_color_target = None;
            } else if let Some(rgb) = out.accepted {
                apply_custom(self, rgb);
                self.custom_color_target = None;
            } else if let Some(rgb) = out.live_rgb {
                apply_custom(self, rgb);
            }
            if !self.color_picker_open {
                self.custom_color_target = None;
            }
            return;
        }

        let apply_target = |this: &Self, rgb: [u8; 3]| match this.color_picker_target {
            ColorPickTarget::Foreground => this.dispatch(AppCommand::SetForegroundColor { rgb }),
            ColorPickTarget::Background => this.dispatch(AppCommand::SetBackgroundColor { rgb }),
        };

        if let Some(bg) = out.background_pick {
            self.dispatch(AppCommand::SetBackgroundColor { rgb: bg });
        }
        if out.cancelled {
            apply_target(self, self.color_picker_state.initial_rgb);
        } else if let Some(rgb) = out.accepted.or(out.live_rgb) {
            apply_target(self, rgb);
        }
    }

    pub(super) fn params_from_transform_each_ui(&self) -> TransformEachParams {
        let d = &self.transform_each_dialog;
        TransformEachParams {
            scale_x_pct: d.scale_x_pct,
            scale_y_pct: d.scale_y_pct,
            aspect_lock: d.aspect_lock,
            move_x: d.move_x,
            move_y: d.move_y,
            angle_deg: d.angle_deg,
            skew_x_deg: d.skew_x_deg,
            skew_y_deg: d.skew_y_deg,
            reflect_x: d.reflect_x,
            reflect_y: d.reflect_y,
            anchor: d.anchor.factors(),
            per_object_origin: d.per_object_origin,
            copies: d.copies,
            random: d.random,
            random_seed: d.random_seed,
            scale_stroke: d.scale_stroke,
        }
    }

    pub(super) fn open_transform_each_dialog(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if self.free_transform.is_some() {
            self.commit_free_transform();
        }
        let lid = doc.active_layer_id;
        let Some(layer) = doc.layers.iter().find(|l| l.id == lid) else {
            return;
        };
        if layer.locked || !layer.visible {
            self.status_notice = Some(s.menu_transform_each.to_owned());
            return;
        }
        match layer.kind {
            LayerNodeKind::Vector => {
                let items = self.snapshot_vector_items(lid);
                if items.is_empty() {
                    return;
                }
                let sel_ids = self.select_shape_tool.selected_ids.clone();
                self.transform_each_session = Some(TransformEachLiveSession {
                    doc_id: doc.id,
                    layer_id: lid,
                    is_vector: true,
                    orig_vector_items: items,
                    orig_selected_ids: sel_ids,
                    orig_raster_rgba: Vec::new(),
                    width: doc.width,
                    height: doc.height,
                });
            }
            LayerNodeKind::Paint => {
                let Some((w, h, rgba)) = self.layer_pixels.get(&lid) else {
                    return;
                };
                self.transform_each_session = Some(TransformEachLiveSession {
                    doc_id: doc.id,
                    layer_id: lid,
                    is_vector: false,
                    orig_vector_items: Vec::new(),
                    orig_selected_ids: Vec::new(),
                    orig_raster_rgba: rgba.clone(),
                    width: *w,
                    height: *h,
                });
            }
            _ => return,
        }
        self.transform_each_dialog.open = true;
        self.transform_each_dialog.dialog.request_auto_fit();
        self.refresh_transform_each_preview(state);
    }

    pub(super) fn refresh_transform_each_preview(&mut self, state: &AppState) {
        let Some(sess) = self.transform_each_session.as_ref() else {
            return;
        };
        let Some(doc) = state.active_document().filter(|d| d.id == sess.doc_id) else {
            return;
        };
        let lid = sess.layer_id;
        let is_vector = sess.is_vector;
        let params = self.params_from_transform_each_ui();
        let show_preview = self.transform_each_dialog.live_preview && !params.is_identity();

        if is_vector {
            let orig_items = sess.orig_vector_items.clone();
            let orig_sel = sess.orig_selected_ids.clone();
            let preview_items = if show_preview {
                let mut temp_id = self.next_vector_item_id;
                let (items, _) =
                    apply_transform_each_vector(&orig_items, &orig_sel, &params, || {
                        let id = temp_id;
                        temp_id += 1;
                        id
                    });
                items
            } else {
                orig_items
            };
            self.vector_layers.insert(lid, preview_items);
            self.rerender_vector_layer(doc, lid, None, None);
        } else {
            let orig_rgba = sess.orig_raster_rgba.clone();
            let w = sess.width;
            let h = sess.height;
            let next_rgba = if show_preview {
                let sel_ref = self.selections_by_doc.get(&doc.id);
                apply_transform_each_raster(&orig_rgba, w, h, sel_ref, &params)
                    .map(|(buf, _)| buf)
                    .unwrap_or(orig_rgba)
            } else {
                orig_rgba
            };
            self.layer_pixels.insert(lid, (w, h, next_rgba));
            self.reupload_layer_texture_full(lid);
        }
    }

    pub(super) fn commit_transform_each(&mut self, state: &AppState, force_copy_once: bool) {
        let Some(sess) = self.transform_each_session.take() else {
            self.transform_each_dialog.open = false;
            return;
        };
        self.transform_each_dialog.open = false;
        let Some(doc) = state.active_document().filter(|d| d.id == sess.doc_id) else {
            return;
        };
        let mut params = self.params_from_transform_each_ui();
        if force_copy_once {
            params.copies = 1;
        }
        if params.is_identity() {
            // Restore original cleanly without pushing an empty history entry
            if sess.is_vector {
                self.vector_layers
                    .insert(sess.layer_id, sess.orig_vector_items);
                self.rerender_vector_layer(doc, sess.layer_id, None, None);
            } else {
                self.layer_pixels.insert(
                    sess.layer_id,
                    (sess.width, sess.height, sess.orig_raster_rgba),
                );
                self.reupload_layer_texture_full(sess.layer_id);
            }
            return;
        }
        self.last_transform_each = Some(params.clone());

        if sess.is_vector {
            let (after_items, new_sel) = apply_transform_each_vector(
                &sess.orig_vector_items,
                &sess.orig_selected_ids,
                &params,
                || self.alloc_vector_item_id(),
            );
            self.select_shape_tool.selected_ids = new_sel;
            self.commit_vector_items(
                doc,
                sess.layer_id,
                after_items,
                Some(sess.orig_vector_items),
                Some("Transform Each"),
            );
        } else {
            let sel_ref = self.selections_by_doc.get(&doc.id);
            if let Some((after_rgba, dirty)) = apply_transform_each_raster(
                &sess.orig_raster_rgba,
                sess.width,
                sess.height,
                sel_ref,
                &params,
            ) {
                let before_patch = extract_rgba_patch(&sess.orig_raster_rgba, sess.width, dirty);
                let after_patch = extract_rgba_patch(&after_rgba, sess.width, dirty);
                self.layer_pixels
                    .insert(sess.layer_id, (sess.width, sess.height, after_rgba));
                self.update_layer_texture_partial(sess.layer_id, dirty);
                let tx = HistoryTransaction {
                    doc_id: doc.id,
                    label: "Transform Each".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                        doc_id: doc.id,
                        layer_id: sess.layer_id,
                        rect: dirty,
                        before: before_patch,
                        after: after_patch,
                    })],
                };
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc.id });
            }
        }
    }

    pub(super) fn cancel_transform_each(&mut self, state: &AppState) {
        self.transform_each_dialog.open = false;
        let Some(sess) = self.transform_each_session.take() else {
            return;
        };
        let Some(doc) = state.active_document().filter(|d| d.id == sess.doc_id) else {
            return;
        };
        if sess.is_vector {
            self.vector_layers
                .insert(sess.layer_id, sess.orig_vector_items);
            self.rerender_vector_layer(doc, sess.layer_id, None, None);
        } else {
            self.layer_pixels.insert(
                sess.layer_id,
                (sess.width, sess.height, sess.orig_raster_rgba),
            );
            self.reupload_layer_texture_full(sess.layer_id);
        }
    }

    pub(super) fn apply_transform_again(&mut self, state: &AppState, s: &Strings) {
        let Some(params) = self.last_transform_each.clone() else {
            return;
        };
        let Some(doc) = state.active_document() else {
            return;
        };
        let lid = doc.active_layer_id;
        let Some(layer) = doc.layers.iter().find(|l| l.id == lid) else {
            return;
        };
        if layer.locked || !layer.visible {
            return;
        }
        match layer.kind {
            LayerNodeKind::Vector => {
                let before = self.snapshot_vector_items(lid);
                let sel = self.select_shape_tool.selected_ids.clone();
                let (after, new_sel) = apply_transform_each_vector(&before, &sel, &params, || {
                    self.alloc_vector_item_id()
                });
                self.select_shape_tool.selected_ids = new_sel;
                self.commit_vector_items(doc, lid, after, Some(before), Some("Transform Again"));
                self.status_notice = Some(s.menu_transform_again.to_owned());
            }
            LayerNodeKind::Paint => {
                let Some((w, h, orig_rgba)) = self.layer_pixels.get(&lid).cloned() else {
                    return;
                };
                let sel_ref = self.selections_by_doc.get(&doc.id);
                if let Some((after_rgba, dirty)) =
                    apply_transform_each_raster(&orig_rgba, w, h, sel_ref, &params)
                {
                    let before_patch = extract_rgba_patch(&orig_rgba, w, dirty);
                    let after_patch = extract_rgba_patch(&after_rgba, w, dirty);
                    self.layer_pixels.insert(lid, (w, h, after_rgba));
                    self.update_layer_texture_partial(lid, dirty);
                    let tx = HistoryTransaction {
                        doc_id: doc.id,
                        label: "Transform Again".to_owned(),
                        deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                            doc_id: doc.id,
                            layer_id: lid,
                            rect: dirty,
                            before: before_patch,
                            after: after_patch,
                        })],
                    };
                    self.push_history(tx);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    self.status_notice = Some(s.menu_transform_again.to_owned());
                }
            }
            _ => {}
        }
    }

    pub(super) fn blend_mode_to_idx(mode: BlendMode) -> usize {
        BlendMode::ALL.iter().position(|&m| m == mode).unwrap_or(0)
    }

    pub(super) fn blend_mode_from_idx(idx: usize) -> BlendMode {
        BlendMode::ALL
            .get(idx)
            .copied()
            .unwrap_or(BlendMode::Normal)
    }

    pub(super) fn open_layer_style_dialog(&mut self, state: &AppState, layer_id: u64) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(layer) = doc.layers.iter().find(|l| l.id == layer_id) else {
            return;
        };
        if layer.kind.is_mask() {
            return;
        }
        let st = layer.style.clone().unwrap_or_default();
        self.layer_style_session = Some(LayerStyleLiveSession {
            doc_id: doc.id,
            layer_id,
            orig_opacity: layer.opacity_pct,
            orig_fill: layer.fill_pct,
            orig_blend: layer.blend_mode,
            orig_style: layer.style.clone(),
        });
        let d = &mut self.layer_style_dialog;
        d.blend_mode_idx = Self::blend_mode_to_idx(layer.blend_mode);
        d.opacity_pct = f32::from(layer.opacity_pct);
        d.fill_pct = f32::from(layer.fill_pct);
        d.channel_r = st.channel_r;
        d.channel_g = st.channel_g;
        d.channel_b = st.channel_b;
        d.blend_if_this = UiBlendIfRange {
            black_min: st.blend_if_this.black_min,
            black_max: st.blend_if_this.black_max,
            white_min: st.blend_if_this.white_min,
            white_max: st.blend_if_this.white_max,
        };
        d.blend_if_under = UiBlendIfRange {
            black_min: st.blend_if_under.black_min,
            black_max: st.blend_if_under.black_max,
            white_min: st.blend_if_under.white_min,
            white_max: st.blend_if_under.white_max,
        };
        d.ds_enabled = st.drop_shadow.enabled;
        d.ds_color = st.drop_shadow.color;
        d.ds_opacity_pct = f32::from(st.drop_shadow.opacity_pct);
        d.ds_angle_deg = f32::from(st.drop_shadow.angle_deg);
        d.ds_distance_px = f32::from(st.drop_shadow.distance_px);
        d.ds_size_px = f32::from(st.drop_shadow.size_px);
        d.ds_blend_idx = Self::blend_mode_to_idx(st.drop_shadow.blend_mode);
        d.is_enabled = st.inner_shadow.enabled;
        d.is_color = st.inner_shadow.color;
        d.is_opacity_pct = f32::from(st.inner_shadow.opacity_pct);
        d.is_angle_deg = f32::from(st.inner_shadow.angle_deg);
        d.is_distance_px = f32::from(st.inner_shadow.distance_px);
        d.is_size_px = f32::from(st.inner_shadow.size_px);
        d.is_blend_idx = Self::blend_mode_to_idx(st.inner_shadow.blend_mode);
        d.og_enabled = st.outer_glow.enabled;
        d.og_color = st.outer_glow.color;
        d.og_opacity_pct = f32::from(st.outer_glow.opacity_pct);
        d.og_size_px = f32::from(st.outer_glow.size_px);
        d.og_blend_idx = Self::blend_mode_to_idx(st.outer_glow.blend_mode);
        d.ig_enabled = st.inner_glow.enabled;
        d.ig_color = st.inner_glow.color;
        d.ig_opacity_pct = f32::from(st.inner_glow.opacity_pct);
        d.ig_size_px = f32::from(st.inner_glow.size_px);
        d.ig_blend_idx = Self::blend_mode_to_idx(st.inner_glow.blend_mode);
        d.st_enabled = st.stroke.enabled;
        d.st_color = st.stroke.color;
        d.st_opacity_pct = f32::from(st.stroke.opacity_pct);
        d.st_size_px = f32::from(st.stroke.size_px);
        d.st_position_idx = match st.stroke.position {
            StrokeStylePosition::Outside => 0,
            StrokeStylePosition::Inside => 1,
            StrokeStylePosition::Center => 2,
        };
        d.st_blend_idx = Self::blend_mode_to_idx(st.stroke.blend_mode);
        d.co_enabled = st.color_overlay.enabled;
        d.co_color = st.color_overlay.color;
        d.co_opacity_pct = f32::from(st.color_overlay.opacity_pct);
        d.co_blend_idx = Self::blend_mode_to_idx(st.color_overlay.blend_mode);
        d.go_enabled = st.gradient_overlay.enabled;
        d.go_start_color = st.gradient_overlay.start_color;
        d.go_end_color = st.gradient_overlay.end_color;
        d.go_opacity_pct = f32::from(st.gradient_overlay.opacity_pct);
        d.go_angle_deg = f32::from(st.gradient_overlay.angle_deg);
        d.go_scale_pct = f32::from(st.gradient_overlay.scale_pct);
        d.go_reverse = st.gradient_overlay.reverse;
        d.go_blend_idx = Self::blend_mode_to_idx(st.gradient_overlay.blend_mode);
        d.be_enabled = st.bevel_emboss.enabled;
        d.be_depth_pct = f32::from(st.bevel_emboss.depth_pct);
        d.be_size_px = f32::from(st.bevel_emboss.size_px);
        d.be_angle_deg = f32::from(st.bevel_emboss.angle_deg);
        d.be_highlight_color = st.bevel_emboss.highlight_color;
        d.be_highlight_opacity_pct = f32::from(st.bevel_emboss.highlight_opacity_pct);
        d.be_shadow_color = st.bevel_emboss.shadow_color;
        d.be_shadow_opacity_pct = f32::from(st.bevel_emboss.shadow_opacity_pct);
        d.be_inner = st.bevel_emboss.inner;
        d.preset_idx = 0;
        d.open = true;
        d.dialog.request_auto_fit();
    }

    pub(super) fn layer_style_from_ui(&self) -> (u8, u8, BlendMode, Option<LayerStyleConfig>) {
        let d = &self.layer_style_dialog;
        let style = LayerStyleConfig {
            channel_r: d.channel_r,
            channel_g: d.channel_g,
            channel_b: d.channel_b,
            blend_if_this: BlendIfRange {
                black_min: d.blend_if_this.black_min,
                black_max: d.blend_if_this.black_max,
                white_min: d.blend_if_this.white_min,
                white_max: d.blend_if_this.white_max,
            },
            blend_if_under: BlendIfRange {
                black_min: d.blend_if_under.black_min,
                black_max: d.blend_if_under.black_max,
                white_min: d.blend_if_under.white_min,
                white_max: d.blend_if_under.white_max,
            },
            drop_shadow: DropShadowStyle {
                enabled: d.ds_enabled,
                color: d.ds_color,
                opacity_pct: d.ds_opacity_pct.round().clamp(0.0, 100.0) as u8,
                angle_deg: d.ds_angle_deg.round().clamp(-180.0, 180.0) as i16,
                distance_px: d.ds_distance_px.round().clamp(0.0, 200.0) as u16,
                size_px: d.ds_size_px.round().clamp(0.0, 128.0) as u16,
                blend_mode: Self::blend_mode_from_idx(d.ds_blend_idx),
            },
            inner_shadow: InnerShadowStyle {
                enabled: d.is_enabled,
                color: d.is_color,
                opacity_pct: d.is_opacity_pct.round().clamp(0.0, 100.0) as u8,
                angle_deg: d.is_angle_deg.round().clamp(-180.0, 180.0) as i16,
                distance_px: d.is_distance_px.round().clamp(0.0, 200.0) as u16,
                size_px: d.is_size_px.round().clamp(0.0, 128.0) as u16,
                blend_mode: Self::blend_mode_from_idx(d.is_blend_idx),
            },
            outer_glow: OuterGlowStyle {
                enabled: d.og_enabled,
                color: d.og_color,
                opacity_pct: d.og_opacity_pct.round().clamp(0.0, 100.0) as u8,
                size_px: d.og_size_px.round().clamp(0.0, 128.0) as u16,
                blend_mode: Self::blend_mode_from_idx(d.og_blend_idx),
            },
            inner_glow: InnerGlowStyle {
                enabled: d.ig_enabled,
                color: d.ig_color,
                opacity_pct: d.ig_opacity_pct.round().clamp(0.0, 100.0) as u8,
                size_px: d.ig_size_px.round().clamp(0.0, 128.0) as u16,
                blend_mode: Self::blend_mode_from_idx(d.ig_blend_idx),
            },
            stroke: StrokeStyle {
                enabled: d.st_enabled,
                color: d.st_color,
                opacity_pct: d.st_opacity_pct.round().clamp(0.0, 100.0) as u8,
                size_px: d.st_size_px.round().clamp(1.0, 64.0) as u16,
                position: match d.st_position_idx {
                    1 => StrokeStylePosition::Inside,
                    2 => StrokeStylePosition::Center,
                    _ => StrokeStylePosition::Outside,
                },
                blend_mode: Self::blend_mode_from_idx(d.st_blend_idx),
            },
            color_overlay: ColorOverlayStyle {
                enabled: d.co_enabled,
                color: d.co_color,
                opacity_pct: d.co_opacity_pct.round().clamp(0.0, 100.0) as u8,
                blend_mode: Self::blend_mode_from_idx(d.co_blend_idx),
            },
            gradient_overlay: GradientOverlayStyle {
                enabled: d.go_enabled,
                start_color: d.go_start_color,
                end_color: d.go_end_color,
                opacity_pct: d.go_opacity_pct.round().clamp(0.0, 100.0) as u8,
                angle_deg: d.go_angle_deg.round().clamp(-180.0, 180.0) as i16,
                scale_pct: d.go_scale_pct.round().clamp(10.0, 200.0) as u16,
                reverse: d.go_reverse,
                blend_mode: Self::blend_mode_from_idx(d.go_blend_idx),
            },
            bevel_emboss: BevelEmbossStyle {
                enabled: d.be_enabled,
                depth_pct: d.be_depth_pct.round().clamp(1.0, 500.0) as u16,
                size_px: d.be_size_px.round().clamp(1.0, 64.0) as u16,
                angle_deg: d.be_angle_deg.round().clamp(-180.0, 180.0) as i16,
                highlight_color: d.be_highlight_color,
                highlight_opacity_pct: d.be_highlight_opacity_pct.round().clamp(0.0, 100.0) as u8,
                shadow_color: d.be_shadow_color,
                shadow_opacity_pct: d.be_shadow_opacity_pct.round().clamp(0.0, 100.0) as u8,
                inner: d.be_inner,
            },
        };
        let opt = style.has_any_effect().then_some(style);
        (
            d.opacity_pct.round().clamp(0.0, 100.0) as u8,
            d.fill_pct.round().clamp(0.0, 100.0) as u8,
            Self::blend_mode_from_idx(d.blend_mode_idx),
            opt,
        )
    }

    pub(super) fn render_layer_style_dialog(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
    ) {
        if let Some(lid) = self.pending_open_layer_style.take() {
            self.open_layer_style_dialog(state, lid);
        }
        if !self.layer_style_dialog.open {
            return;
        }
        let out = show_layer_style_dialog(ctx, &mut self.layer_style_dialog, s);
        if out.apply {
            self.layer_style_dialog.open = false;
            if let Some(sess) = self.layer_style_session.take() {
                let (op, fl, bm, style) = self.layer_style_from_ui();
                self.dispatch(AppCommand::SetLayerStyle {
                    id: sess.layer_id,
                    style: style.clone(),
                    opacity_pct: Some(op),
                    fill_pct: Some(fl),
                    blend_mode: Some(bm),
                });
                if op != sess.orig_opacity
                    || fl != sess.orig_fill
                    || bm != sess.orig_blend
                    || style != sess.orig_style
                {
                    self.push_history(HistoryTransaction {
                        doc_id: sess.doc_id,
                        label: "Layer Style".to_owned(),
                        deltas: vec![UndoDelta::LayerStyle {
                            layer_id: sess.layer_id,
                            before_opacity: sess.orig_opacity,
                            before_fill: sess.orig_fill,
                            before_blend: sess.orig_blend,
                            before_style: sess.orig_style,
                            after_opacity: op,
                            after_fill: fl,
                            after_blend: bm,
                            after_style: style,
                        }],
                    });
                }
            }
        } else if out.cancel {
            self.layer_style_dialog.open = false;
            if let Some(sess) = self.layer_style_session.take() {
                self.dispatch(AppCommand::SetLayerStyle {
                    id: sess.layer_id,
                    style: sess.orig_style,
                    opacity_pct: Some(sess.orig_opacity),
                    fill_pct: Some(sess.orig_fill),
                    blend_mode: Some(sess.orig_blend),
                });
            }
        } else if out.preview_changed
            && let Some(sess) = self.layer_style_session.as_ref()
        {
            if self.layer_style_dialog.live_preview {
                let (op, fl, bm, style) = self.layer_style_from_ui();
                self.dispatch(AppCommand::SetLayerStyle {
                    id: sess.layer_id,
                    style,
                    opacity_pct: Some(op),
                    fill_pct: Some(fl),
                    blend_mode: Some(bm),
                });
            } else {
                self.dispatch(AppCommand::SetLayerStyle {
                    id: sess.layer_id,
                    style: sess.orig_style.clone(),
                    opacity_pct: Some(sess.orig_opacity),
                    fill_pct: Some(sess.orig_fill),
                    blend_mode: Some(sess.orig_blend),
                });
            }
        }
    }

    pub(super) fn render_transform_each_dialog(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
    ) {
        if !self.transform_each_dialog.open {
            return;
        }
        let out = show_transform_each_dialog(ctx, &mut self.transform_each_dialog, s);
        if out.copy_once {
            self.commit_transform_each(state, true);
        } else if out.apply {
            self.commit_transform_each(state, false);
        } else if out.cancel {
            self.cancel_transform_each(state);
        } else if out.preview_changed {
            self.refresh_transform_each_preview(state);
        }
    }

    pub(super) fn render_blend_options_dialog(&mut self, ctx: &Context, state: &AppState) {
        if !self.blend_options_dialog.open {
            return;
        }
        let out = show_blend_options_dialog(ctx, &mut self.blend_options_dialog);
        if out.applied {
            self.apply_blend_options_dialog(state, true);
        } else if out.cancelled {
            self.cancel_blend_options_dialog(state);
        } else if out.changed {
            self.apply_blend_options_dialog(state, false);
        }
    }

    pub(super) fn render_shortcuts_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        if !self.shortcuts_open {
            return;
        }
        let preset = ui_shortcut_preset(state);
        let mirror_key = shortcut_label(preset, ShortcutAction::ViewMirror);
        let marquee_key = shortcut_label(preset, ShortcutAction::ToolMarquee);
        let view_rot_label = match preset {
            UiShortcutPreset::Photoshop => "Shift+4 / Shift+5 / Shift+6",
            UiShortcutPreset::Krita => "4 / 5 / 6",
        };
        let view_zoom_label = match preset {
            UiShortcutPreset::Photoshop => "Ctrl+1 / Ctrl+0 / Ctrl+Alt+0",
            UiShortcutPreset::Krita => "1 / 2 / 3 / Ctrl+Alt+0",
        };
        let groups: &[(&str, &[(&str, &str)])] = &[
            (
                s.menu_file,
                &[
                    ("Ctrl+N", s.new_document),
                    ("Ctrl+Alt+N", s.menu_new_from_clipboard),
                    ("Ctrl+O", s.open_file),
                    ("Ctrl+S / Ctrl+Shift+S", s.save),
                    ("Ctrl+Shift+E", s.export),
                    ("Ctrl+W / Ctrl+Alt+W", s.close_tab),
                    ("Ctrl+Q", s.quit),
                ],
            ),
            (
                s.menu_edit,
                &[
                    ("Ctrl+Z / Ctrl+Y", s.undo),
                    ("Ctrl+X / Ctrl+C / Ctrl+V", s.menu_paste),
                    ("Ctrl+Shift+C", s.menu_copy_merged),
                    ("Ctrl+Shift+V", s.menu_paste_into_selection),
                    (
                        "Alt+Bksp / Ctrl+Bksp / Shift+F5",
                        "Fill FG / BG / Fill Dialog",
                    ),
                    ("Ctrl+T", s.menu_free_transform),
                    (
                        "1-5 / Alt+H,V,R / Enter / Esc",
                        "Transform Mode / Flip / Commit",
                    ),
                    ("Del", s.menu_clear),
                    ("Ctrl+K", s.preferences),
                ],
            ),
            (
                s.menu_layer,
                &[
                    ("Ctrl+Shift+N", s.new_layer),
                    ("Ctrl+J / Ctrl+G", s.menu_duplicate_layer),
                    ("Ctrl+E / Ctrl+Alt+E", s.menu_merge_down),
                    ("Alt+[ / Alt+]", "Select Layer Below / Above"),
                    ("/", s.menu_toggle_alpha_lock),
                    ("F2", s.menu_rename_layer),
                ],
            ),
            (
                s.menu_select,
                &[
                    ("Ctrl+A / Ctrl+D", s.sel_select_all),
                    ("Ctrl+Shift+D / Ctrl+Shift+I", s.menu_reselect),
                    ("Ctrl+Alt+J", s.menu_sel_to_new_layer),
                    ("Shift+F6", s.menu_sel_feather),
                    ("Ctrl+H / Q", s.menu_sel_show_edges),
                    ("Arrows / Shift+Arrows", "Nudge 1px / 10px"),
                ],
            ),
            (
                s.menu_filter,
                &[
                    ("Ctrl+U / Ctrl+L / Ctrl+M", s.menu_hsl),
                    ("Ctrl+I / Ctrl+Shift+U", s.menu_invert),
                    ("Ctrl+Shift+X", s.menu_liquify),
                ],
            ),
            (
                s.menu_view,
                &[
                    ("+ / - / Ctrl+0 / Ctrl+1", s.zoom_in),
                    (view_zoom_label, s.fit_canvas),
                    (view_rot_label, s.tool_rotate_view),
                    (mirror_key, s.menu_mirror_view),
                    ("Ctrl+R / Ctrl+' / Ctrl+;", s.show_rulers),
                    ("Ctrl+Shift+; / Ctrl+Alt+;", "Snap / Lock Guides"),
                    ("Ctrl+Shift+H", s.show_extras),
                    ("Space+Drag / Tab / F11", s.menu_canvas_only),
                ],
            ),
            (
                "Tools",
                &[
                    ("V / L / W / C", s.tool_move),
                    (marquee_key, s.tool_marquee_rect),
                    ("I / B / E / G / Shift+G", s.tool_brush),
                    ("S / Shift+R / O", s.tool_clone),
                    ("A / P / T / U", s.tool_select_shape),
                    ("H / R / Z", s.tool_hand),
                    ("[ / ] / Shift+[ / Shift+]", "Brush Size / Hardness"),
                    ("X / D", "Swap / Reset FG & BG Colors"),
                ],
            ),
        ];
        if show_shortcuts_dialog(ctx, &mut self.shortcuts_dialog_state, groups, s) {
            self.shortcuts_open = false;
        }
    }

    pub(super) fn render_crash_log_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.crash_log_open {
            return;
        }
        let log_path = crash::crash_log_path();
        let tail = crash::read_crash_log_tail(32 * 1024);
        let path_str = format!("File: {}", log_path.display());
        let out = show_crash_log_dialog(ctx, &mut self.crash_log_dialog_state, &path_str, &tail, s);
        if out.copy {
            ctx.copy_text(tail);
        }
        if out.clear {
            crash::clear_crash_log();
            self.last_recovered_panic = None;
        }
        if out.closed {
            self.crash_log_open = false;
        }
    }

    pub(super) fn request_close_documents(
        &mut self,
        ctx: &Context,
        state: &AppState,
        ids: Vec<u64>,
        quit_after: bool,
    ) {
        self.unsaved_dialog_state.request_auto_fit();
        self.pending_close_queue = ids;
        self.pending_close_quit = quit_after;
        self.pending_save_then_close_doc_id = None;
        self.advance_pending_close_queue(ctx, state);
    }

    pub(super) fn advance_pending_close_queue(&mut self, ctx: &Context, state: &AppState) {
        while let Some(id) = self.pending_close_queue.first().copied() {
            let Some(doc) = state.documents.iter().find(|d| d.id == id) else {
                self.pending_close_queue.remove(0);
                continue;
            };
            if !doc.dirty {
                self.pending_close_queue.remove(0);
                self.release_document_resources(id);
                self.dispatch(AppCommand::CloseDocument { id });
                continue;
            }
            // Dirty document — stop and let `render_unsaved_close_dialog` prompt the user.
            break;
        }
        if self.pending_close_queue.is_empty() && self.pending_close_quit {
            self.pending_close_quit = false;
            self.confirmed_quit = true;
            let _ = self.host.quit_tx.send(true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn render_tab_context_menu(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some((target_id, menu_pos)) = self.tab_context_menu else {
            return;
        };
        let Some(target_idx) = state.documents.iter().position(|d| d.id == target_id) else {
            self.tab_context_menu = None;
            return;
        };

        let has_others = state.documents.len() > 1;
        let has_right = target_idx + 1 < state.documents.len();
        let has_saved = state.documents.iter().any(|d| !d.dirty);

        let mut close_menu = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut ids_to_close: Option<Vec<u64>> = None;

        let area_resp = egui::Area::new(egui::Id::unique("doc_tab_ctx_menu"))
            .fixed_pos(menu_pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(184.0);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if sharp_menu_item(ui, s.close_tab, Some("Ctrl+W")) {
                        ids_to_close = Some(vec![target_id]);
                        close_menu = true;
                    }
                    ui.add_enabled_ui(has_others, |ui| {
                        if sharp_menu_item(ui, s.tab_close_others, None) {
                            ids_to_close = Some(
                                state
                                    .documents
                                    .iter()
                                    .filter(|d| d.id != target_id)
                                    .map(|d| d.id)
                                    .collect(),
                            );
                            close_menu = true;
                        }
                    });
                    ui.add_enabled_ui(has_right, |ui| {
                        if sharp_menu_item(ui, s.tab_close_right, None) {
                            ids_to_close = Some(
                                state.documents[target_idx + 1..]
                                    .iter()
                                    .map(|d| d.id)
                                    .collect(),
                            );
                            close_menu = true;
                        }
                    });
                    sharp_menu_separator(ui);
                    ui.add_enabled_ui(has_saved, |ui| {
                        if sharp_menu_item(ui, s.tab_close_saved, None) {
                            ids_to_close = Some(
                                state
                                    .documents
                                    .iter()
                                    .filter(|d| !d.dirty)
                                    .map(|d| d.id)
                                    .collect(),
                            );
                            close_menu = true;
                        }
                    });
                    if sharp_menu_item(ui, s.menu_close_all, Some("Ctrl+Alt+W")) {
                        ids_to_close = Some(state.documents.iter().map(|d| d.id).collect());
                        close_menu = true;
                    }
                });
            });

        if !close_menu
            && ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !area_resp.response.rect.contains(p))
        {
            close_menu = true;
        }

        if close_menu {
            self.tab_context_menu = None;
        }
        if let Some(ids) = ids_to_close
            && !ids.is_empty()
        {
            self.request_close_documents(ctx, state, ids, false);
        }
    }

    pub(super) fn render_unsaved_close_dialog(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
    ) {
        if self.pending_save_then_close_doc_id.is_some() {
            return;
        }
        let Some(doc_id) = self.pending_close_queue.first().copied() else {
            return;
        };
        let Some(doc) = state.documents.iter().find(|d| d.id == doc_id && d.dirty) else {
            self.advance_pending_close_queue(ctx, state);
            return;
        };

        let dirty_remaining = self
            .pending_close_queue
            .iter()
            .filter(|&&id| state.documents.iter().any(|d| d.id == id && d.dirty))
            .count();

        let out = show_unsaved_close_dialog(
            ctx,
            &mut self.unsaved_dialog_state,
            &doc.title,
            dirty_remaining,
            s,
        );

        let action_cancel = out.cancel;
        let action_save = out.save;
        let action_discard = out.discard;
        let action_discard_all = out.discard_all;

        if action_cancel {
            self.pending_close_queue.clear();
            self.pending_close_quit = false;
            self.pending_save_then_close_doc_id = None;
        } else if action_discard_all {
            let ids = std::mem::take(&mut self.pending_close_queue);
            for id in ids {
                self.release_document_resources(id);
                self.dispatch(AppCommand::CloseDocument { id });
            }
            if self.pending_close_quit {
                self.pending_close_quit = false;
                self.confirmed_quit = true;
                let _ = self.host.quit_tx.send(true);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if action_discard {
            self.pending_close_queue.remove(0);
            self.release_document_resources(doc_id);
            self.dispatch(AppCommand::CloseDocument { id: doc_id });
            self.advance_pending_close_queue(ctx, state);
        } else if action_save {
            if let Some(p) = doc.file_path.as_deref() {
                self.save_document_to_ora(doc, Path::new(p));
                self.pending_close_queue.remove(0);
                self.release_document_resources(doc_id);
                self.dispatch(AppCommand::CloseDocument { id: doc_id });
                self.advance_pending_close_queue(ctx, state);
            } else {
                self.pending_save_then_close_doc_id = Some(doc_id);
                self.trigger_save_ora_dialog(ctx, doc);
            }
        }
    }

    pub(super) fn render_about_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.about_open {
            return;
        }
        if show_about_dialog(
            ctx,
            &mut self.about_dialog_state,
            env!("CARGO_PKG_VERSION"),
            s,
        ) {
            self.about_open = false;
        }
    }
}
