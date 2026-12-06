use super::*;

impl PainterGuiApp {
    pub(super) fn render_menubar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let ctx = ui.ctx().clone();
        menubar_strip(ui, |ui| {
            sharp_menu(ui, s.menu_file, |ui| {
                if sharp_menu_item(ui, s.new_document, Some("Ctrl+N")) {
                    self.open_new_document(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_new_from_clipboard, Some("Ctrl+Alt+N")) {
                    self.new_document_from_clipboard(&ctx, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.open_file, Some("Ctrl+O")) {
                    self.trigger_open_dialog(&ctx);
                    ui.close();
                }
                ui.add_enabled_ui(state.active_document().is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_file_place_image, None) {
                        self.trigger_place_image_dialog(&ctx);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_file_import_svg, None) {
                        self.trigger_import_svg_dialog(&ctx);
                        ui.close();
                    }
                });
                sharp_menu(ui, s.menu_open_recent, |ui| {
                    if self.recent_files.is_empty() {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = sharp_menu_item(ui, s.recent_empty, None);
                        });
                    } else {
                        let recents = self.recent_files.clone();
                        for path in recents {
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy();
                            if painter_ui_components::chrome::sharp_menu_item_response(
                                ui, &name, None,
                            )
                            .on_hover_text(path.to_string_lossy())
                            .clicked()
                            {
                                self.open_recent_file(&path, s);
                                ui.close();
                            }
                        }
                        sharp_menu_separator(ui);
                        if sharp_menu_item(ui, s.menu_clear_recent, None) {
                            self.recent_files.clear();
                            self.persist_recent_files();
                            ui.close();
                        }
                    }
                });
                sharp_menu_separator(ui);
                let has_disk_path = state
                    .active_document()
                    .is_some_and(|d| d.file_path.is_some() || d.import_path.is_some());
                ui.add_enabled_ui(has_disk_path, |ui| {
                    if sharp_menu_item(ui, s.menu_revert, None) {
                        self.revert_active_document(state);
                        ui.close();
                    }
                });
                if sharp_menu_item(ui, s.close_tab, Some("Ctrl+W")) {
                    if let Some(id) = state.active_doc_id {
                        self.request_close_documents(&ctx, state, vec![id], false);
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_close_all, Some("Ctrl+Alt+W")) {
                    let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                    self.request_close_documents(&ctx, state, ids, false);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.save, Some("Ctrl+S")) {
                    if let Some(doc) = state.active_document() {
                        if let Some(p) = doc.file_path.as_deref() {
                            self.save_document_to_ora(doc, Path::new(p));
                        } else {
                            self.trigger_save_ora_dialog(&ctx, doc);
                        }
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.save_as, Some("Ctrl+Shift+S")) {
                    if let Some(doc) = state.active_document() {
                        self.trigger_save_ora_dialog(&ctx, doc);
                    }
                    ui.close();
                }
                if let Some(doc) = state.active_document()
                    && let Some(imp) = doc.import_path.as_deref()
                {
                    let fname = Path::new(imp)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    let lbl = format!("{} {fname}", s.overwrite_file);
                    if sharp_menu_item(ui, &lbl, None) {
                        self.export_document_to_raster(doc, Path::new(imp), true);
                        ui.close();
                    }
                }
                if sharp_menu_item(ui, s.export, Some("Ctrl+Shift+E")) {
                    if let Some(doc) = state.active_document() {
                        self.trigger_export_dialog(&ctx, doc);
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.quit, Some("Ctrl+Q")) {
                    let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                    self.request_close_documents(&ctx, state, ids, true);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_edit, |ui| {
                let active_doc_id = state.active_doc_id;
                let can_undo = self.free_transform.is_some()
                    || self.move_tool.floating_selection.is_some()
                    || active_doc_id
                        .is_some_and(|did| self.undo_stack.iter().any(|e| e.doc_id == did));
                let can_redo = active_doc_id
                    .is_some_and(|did| self.redo_stack.iter().any(|e| e.doc_id == did));
                let has_sel = active_doc_id.is_some_and(|did| self.has_active_selection(did));
                ui.add_enabled_ui(can_undo, |ui| {
                    if sharp_menu_item(ui, s.undo, Some("Ctrl+Z")) {
                        self.undo_active_doc(state);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(can_redo, |ui| {
                    if sharp_menu_item(ui, s.redo, Some("Ctrl+Y")) {
                        self.redo_active_doc(state);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_cut, Some("Ctrl+X")) {
                    self.cut_active(state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_copy, Some("Ctrl+C")) {
                    self.copy_active(state, false, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_copy_merged, Some("Ctrl+Shift+C")) {
                    self.copy_active(state, true, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_paste, Some("Ctrl+V")) {
                    self.paste_from_clipboard(state, false, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_paste_in_place, Some("Ctrl+Shift+Alt+V")) {
                    if self.last_clipboard_is_vector && !self.vector_clipboard.is_empty() {
                        self.paste_vector_shapes_ex(state, true);
                    } else {
                        self.paste_from_clipboard(state, false, s);
                    }
                    ui.close();
                }
                ui.add_enabled_ui(has_sel, |ui| {
                    if sharp_menu_item(ui, s.menu_paste_into_selection, Some("Ctrl+Shift+V")) {
                        self.paste_from_clipboard(state, true, s);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_clear, Some("Del")) {
                    self.clear_active_layer_pixels(state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_edit_fill, Some("Shift+F5")) {
                    self.open_edit_fill_dialog(state);
                    ui.close();
                }
                ui.add_enabled_ui(has_sel, |ui| {
                    if sharp_menu_item(ui, s.menu_stroke_selection, None) {
                        self.open_stroke_selection_dialog(state, s);
                        ui.close();
                    }
                });
                if sharp_menu_item(ui, s.menu_fill_fg, Some("Alt+Bksp")) {
                    self.fill_active_with_color(state, state.fg_color, s.menu_fill_fg, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_fill_bg, Some("Ctrl+Bksp")) {
                    self.fill_active_with_color(state, state.bg_color, s.menu_fill_bg, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_define_pattern, None) {
                    self.open_define_pattern_dialog(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_free_transform, Some("Ctrl+T")) {
                    self.begin_free_transform(state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_transform_each, Some("Ctrl+Alt+Shift+D")) {
                    self.open_transform_each_dialog(state, s);
                    ui.close();
                }
                ui.add_enabled_ui(self.last_transform_each.is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_transform_again, Some("Ctrl+Shift+T")) {
                        self.apply_transform_again(state, s);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.preferences, Some("Ctrl+K")) {
                    self.open_preferences(state);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_image, |ui| {
                if sharp_menu_item(ui, s.menu_image_size, Some("Ctrl+Alt+I")) {
                    self.open_image_size_dialog(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_canvas_size, Some("Ctrl+Alt+C")) {
                    self.open_canvas_size_dialog(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                let has_sel_crop = state
                    .active_doc_id
                    .is_some_and(|did| self.has_active_selection(did));
                ui.add_enabled_ui(has_sel_crop, |ui| {
                    if sharp_menu_item(ui, s.menu_crop_to_selection, None) {
                        self.crop_to_selection(&ctx, state, s);
                        ui.close();
                    }
                });
                if sharp_menu_item(ui, s.menu_trim_transparent, None) {
                    self.trim_transparent_pixels(&ctx, state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_duplicate_image, None) {
                    self.duplicate_active_document(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_image_rotation, |ui| {
                    if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate90Cw,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate90Ccw,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_180, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate180,
                        );
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_flip_horizontal, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::FlipHorizontal,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_flip_vertical, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::FlipVertical,
                        );
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_layer, |ui| {
                if sharp_menu_item(ui, s.new_layer, Some("Ctrl+Shift+N")) {
                    self.dispatch(AppCommand::AddLayer { name: None });
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_new_vector_layer, None) {
                    self.dispatch(AppCommand::AddLayerOfKind {
                        kind: LayerNodeKind::Vector,
                        name: None,
                        parent_id: None,
                    });
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_new_fill_layer, None) {
                    self.dispatch(AppCommand::AddLayerOfKind {
                        kind: LayerNodeKind::Fill,
                        name: None,
                        parent_id: None,
                    });
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_new_group, Some("Ctrl+G")) {
                    if let Some(doc) = state.active_document() {
                        self.dispatch(AppCommand::GroupSelectedLayer {
                            id: doc.active_layer_id,
                            clipping: false,
                        });
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                let active_parent_id = state.active_document().map(|d| d.active_layer_id);
                ui.add_enabled_ui(active_parent_id.is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_add_transparency_mask, None)
                        && let Some(pid) = active_parent_id
                    {
                        self.dispatch(AppCommand::AddLayerOfKind {
                            kind: LayerNodeKind::TransparencyMask,
                            name: None,
                            parent_id: Some(pid),
                        });
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_add_filter_mask, None)
                        && let Some(pid) = active_parent_id
                    {
                        self.dispatch(AppCommand::AddLayerOfKind {
                            kind: LayerNodeKind::FilterMask,
                            name: None,
                            parent_id: Some(pid),
                        });
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_add_transform_mask, None)
                        && let Some(pid) = active_parent_id
                    {
                        self.dispatch(AppCommand::AddLayerOfKind {
                            kind: LayerNodeKind::TransformMask,
                            name: None,
                            parent_id: Some(pid),
                        });
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                let layer_count = state.active_document().map(|d| d.layers.len()).unwrap_or(0);
                ui.add_enabled_ui(layer_count > 1, |ui| {
                    if sharp_menu_item(ui, s.menu_layer_move_up, None)
                        && let Some(doc) = state.active_document()
                    {
                        self.dispatch(AppCommand::MoveLayerOrder {
                            id: doc.active_layer_id,
                            up: true,
                        });
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_layer_move_down, None)
                        && let Some(doc) = state.active_document()
                    {
                        self.dispatch(AppCommand::MoveLayerOrder {
                            id: doc.active_layer_id,
                            up: false,
                        });
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.ls_blending_options, None) {
                    if let Some(doc) = state.active_document() {
                        self.pending_open_layer_style = Some(doc.active_layer_id);
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_duplicate_layer, Some("Ctrl+J")) {
                    if let Some(doc) = state.active_document() {
                        self.duplicate_layer_with_pixels(doc.active_layer_id);
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_rename_layer, Some("F2")) {
                    if let Some(doc) = state.active_document()
                        && let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                    {
                        self.renaming_layer_id = Some(layer.id);
                        self.renaming_layer_buf = layer.name.clone();
                    }
                    ui.close();
                }
                let can_delete_layer = state.active_document().is_some_and(|d| d.layers.len() > 1);
                ui.add_enabled_ui(can_delete_layer, |ui| {
                    if sharp_menu_item(ui, s.delete_layer, None) {
                        if let Some(doc) = state.active_document() {
                            self.dispatch(AppCommand::RemoveLayer {
                                id: doc.active_layer_id,
                            });
                        }
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                let selected_layer_count = state
                    .active_document()
                    .map_or(0, |d| d.effective_selected_layer_ids().len());
                ui.add_enabled_ui(selected_layer_count >= 2, |ui| {
                    if sharp_menu_item(ui, s.menu_merge_layers, Some("Ctrl+E")) {
                        self.merge_selected_layers(state, s.menu_merge_layers);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(can_delete_layer, |ui| {
                    if sharp_menu_item(
                        ui,
                        s.menu_merge_down,
                        if selected_layer_count < 2 {
                            Some("Ctrl+E")
                        } else {
                            None
                        },
                    ) {
                        if let Some(doc) = state.active_document() {
                            self.merge_layer_down_with_pixels(state, doc.active_layer_id);
                        }
                        ui.close();
                    }
                });
                if sharp_menu_item(ui, s.menu_merge_visible, Some("Ctrl+Alt+E")) {
                    self.merge_visible_layers(state);
                    ui.close();
                }
                let doc = state.active_document();
                ui.add_enabled_ui(doc.is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_flatten_image, None)
                        && let Some(doc) = doc
                    {
                        self.flatten_image(doc, s.menu_flatten_image, s.flattened_layer);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(doc.and_then(Self::rasterizable_layer).is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_rasterize_layer, None)
                        && let Some(doc) = doc
                    {
                        self.rasterize_layer(doc, s.menu_rasterize_layer);
                        ui.close();
                    }
                });
                let can_crop_layer = doc.is_some_and(|d| {
                    d.layers
                        .iter()
                        .find(|l| l.id == d.active_layer_id)
                        .is_some_and(|l| {
                            l.kind == LayerNodeKind::Paint
                                && !Self::is_layer_effectively_locked_in(&d.layers, l)
                        })
                });
                ui.add_enabled_ui(can_crop_layer, |ui| {
                    if sharp_menu_item(ui, s.menu_crop_layer_to_canvas, None)
                        && let Some(doc) = doc
                    {
                        self.crop_layer_to_canvas(
                            state,
                            doc.active_layer_id,
                            s.menu_crop_layer_to_canvas,
                        );
                        ui.close();
                    }
                });
                let can_rasterize_text = doc
                    .and_then(|d| self.selected_text_items_on_active_layer(d))
                    .is_some();
                ui.add_enabled_ui(can_rasterize_text, |ui| {
                    if sharp_menu_item(ui, s.menu_rasterize_text, None)
                        && let Some(doc) = doc
                    {
                        self.rasterize_selected_text_objects(doc, s.menu_rasterize_text);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                let active_layer = state
                    .active_document()
                    .and_then(|d| d.layers.iter().find(|l| l.id == d.active_layer_id));
                if sharp_menu_selectable_item(
                    ui,
                    s.menu_toggle_visibility,
                    active_layer.is_some_and(|l| l.visible),
                ) {
                    if let Some(l) = active_layer {
                        self.dispatch(AppCommand::ToggleLayerVisibility { id: l.id });
                    }
                    ui.close();
                }
                if sharp_menu_selectable_item(
                    ui,
                    s.menu_toggle_lock,
                    active_layer.is_some_and(|l| l.locked),
                ) {
                    if let Some(l) = active_layer {
                        self.dispatch(AppCommand::ToggleLayerLock { id: l.id });
                    }
                    ui.close();
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_toggle_alpha_lock,
                    active_layer.is_some_and(|l| l.alpha_locked),
                    Some("/"),
                ) {
                    if let Some(l) = active_layer {
                        self.dispatch(AppCommand::ToggleLayerAlphaLock { id: l.id });
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_layer_transform, |ui| {
                    if sharp_menu_item(ui, s.menu_flip_horizontal, None) {
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipHorizontal,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_flip_vertical, None) {
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipVertical,
                        );
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate90Cw);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate90Ccw);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_180, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate180);
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_select, |ui| {
                let has_sel = state
                    .active_doc_id
                    .is_some_and(|did| self.has_active_selection(did));
                let has_last_deselected = state
                    .active_doc_id
                    .is_some_and(|did| self.last_deselected_by_doc.contains_key(&did));
                if sharp_menu_item(ui, s.sel_select_all, Some("Ctrl+A")) {
                    self.select_all_active(state);
                    ui.close();
                }
                ui.add_enabled_ui(has_sel, |ui| {
                    if sharp_menu_item(ui, s.sel_deselect, Some("Ctrl+D")) {
                        self.deselect_active(state);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(has_last_deselected, |ui| {
                    if sharp_menu_item(ui, s.menu_reselect, Some("Ctrl+Shift+D")) {
                        self.reselect_active(state);
                        ui.close();
                    }
                });
                if sharp_menu_item(ui, s.sel_invert, Some("Ctrl+Shift+I")) {
                    self.invert_selection_active(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_sel_from_layer_alpha, None) {
                    if let Some(doc) = state.active_document() {
                        self.select_from_layer_alpha(
                            state,
                            doc.active_layer_id,
                            SelectionOp::Replace,
                        );
                    }
                    ui.close();
                }
                ui.add_enabled_ui(has_sel, |ui| {
                    if sharp_menu_item(ui, s.menu_sel_to_new_layer, Some("Ctrl+Alt+J")) {
                        self.selection_to_new_layer(state, s);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.chan_save_selection, None) {
                        self.save_selection_as_channel(state);
                        ui.close();
                    }
                });
                if sharp_menu_item(ui, s.chan_load_selection, None) {
                    let ch_opt = match self.active_channel_idx {
                        1 => Some(0),
                        2 => Some(1),
                        3 => Some(2),
                        4 => Some(3),
                        _ => None,
                    };
                    self.load_channel_as_selection(
                        state,
                        ch_opt,
                        self.active_saved_channel_id,
                        SelectionOp::Replace,
                    );
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_select_modify, |ui| {
                    if sharp_menu_item(ui, s.menu_sel_feather, Some("Shift+F6")) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Feather);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_expand, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Expand);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_contract, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Contract);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_border, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Border);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_smooth, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Smooth);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                ui.add_enabled_ui(state.active_document().is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_select_color_range, None) {
                        self.open_color_range_dialog(state);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(has_sel, |ui| {
                    if sharp_menu_item(ui, s.menu_select_transform, None) {
                        self.begin_selection_transform(state);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_sel_show_edges,
                    self.show_selection_edges,
                    Some("Ctrl+H"),
                ) {
                    self.show_selection_edges = !self.show_selection_edges;
                    ui.close();
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.opt_quick_mask,
                    state.quick_mask,
                    Some("Q"),
                ) {
                    self.dispatch(AppCommand::ToggleQuickMask);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_path, |ui| {
                let has_path = state
                    .active_document()
                    .and_then(|d| self.active_vector_target_items(d))
                    .is_some();
                let has_sel = state
                    .active_doc_id
                    .is_some_and(|did| self.has_active_selection(did));

                let has_closed_pair = state
                    .active_document()
                    .and_then(|d| self.active_vector_target_items(d))
                    .is_some_and(|(lid, ids)| {
                        self.vector_layers
                            .get(&lid)
                            .map(|items| {
                                items
                                    .iter()
                                    .filter(|it| {
                                        ids.contains(&it.id)
                                            && it.closed
                                            && !it.is_text()
                                            && it.nodes.len() >= 3
                                    })
                                    .count()
                                    >= 2
                            })
                            .unwrap_or(false)
                    });
                let has_selected_text = state
                    .active_document()
                    .and_then(|d| self.selected_text_items_on_active_layer(d))
                    .is_some();

                ui.add_enabled_ui(has_path, |ui| {
                    if sharp_menu_item(ui, s.menu_path_to_selection, None) {
                        self.path_to_selection(state);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(has_sel, |ui| {
                    if sharp_menu_item(ui, s.menu_selection_to_path, None) {
                        self.selection_to_path(state);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                ui.add_enabled_ui(has_path, |ui| {
                    if sharp_menu_item(ui, s.menu_fill_path, None) {
                        self.fill_active_path(state);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_stroke_path, None) {
                        self.stroke_active_path(state, false, false);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_stroke_path_brush, None) {
                        self.stroke_active_path(state, true, false);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_stroke_path_pressure, None) {
                        self.stroke_active_path(state, true, true);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_path_close, None) {
                        self.mutate_active_vector_paths(state, "Close Path", |it| {
                            set_vector_path_closed(it, true)
                        });
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_open, None) {
                        self.mutate_active_vector_paths(state, "Open Path", |it| {
                            set_vector_path_closed(it, false)
                        });
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_reverse, None) {
                        self.mutate_active_vector_paths(state, "Reverse Path", reverse_vector_path);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_simplify, None) {
                        self.mutate_active_vector_paths(state, "Simplify Path", |it| {
                            simplify_vector_path(it, 2.0)
                        });
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_subdivide, None) {
                        self.mutate_active_vector_paths(
                            state,
                            "Subdivide Path",
                            subdivide_vector_path,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_smooth_nodes, None) {
                        self.mutate_active_vector_paths(state, "Smooth Nodes", |it| {
                            set_vector_path_nodes_smooth(it, true)
                        });
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_corner_nodes, None) {
                        self.mutate_active_vector_paths(state, "Corner Nodes", |it| {
                            set_vector_path_nodes_smooth(it, false)
                        });
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_path_expand_stroke, None) {
                        self.apply_expand_or_offset_vector_paths(state, None, "Expand Stroke");
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_offset_out, None) {
                        self.apply_expand_or_offset_vector_paths(
                            state,
                            Some(8),
                            "Offset Path (+8 px)",
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_offset_in, None) {
                        self.apply_expand_or_offset_vector_paths(
                            state,
                            Some(-8),
                            "Offset Path (-8 px)",
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_join, None) {
                        self.apply_join_selected_vector_paths(state);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_cut_node, None) {
                        self.apply_cut_selected_vector_node(state);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    sharp_menu(ui, "Blend", |ui| {
                        if sharp_menu_item(ui, "Make Blend", Some("Ctrl+Alt+B")) {
                            self.make_blend_from_selection(state);
                            ui.close();
                        }
                        if sharp_menu_item(ui, "Blend Options...", None) {
                            self.open_blend_options_dialog(state);
                            ui.close();
                        }
                        sharp_menu_separator(ui);
                        if sharp_menu_item(ui, "Replace Spine", None) {
                            self.replace_selected_blend_spine(state);
                            ui.close();
                        }
                        if sharp_menu_item(ui, "Reverse Spine", None) {
                            self.reverse_selected_blend_spine(state);
                            ui.close();
                        }
                        if sharp_menu_item(ui, "Reverse Front to Back", None) {
                            self.reverse_selected_blend_stack(state);
                            ui.close();
                        }
                        sharp_menu_separator(ui);
                        if sharp_menu_item(ui, "Expand Blend", None) {
                            self.expand_selected_blend(state);
                            ui.close();
                        }
                        if sharp_menu_item(ui, "Release Blend", None) {
                            self.release_selected_blend(state);
                            ui.close();
                        }
                    });
                    sharp_menu_separator(ui);
                    ui.add_enabled_ui(has_closed_pair, |ui| {
                        sharp_menu(ui, s.menu_path_boolean, |ui| {
                            if sharp_menu_item(ui, s.menu_path_union, None) {
                                self.apply_boolean_vector_paths(
                                    state,
                                    BooleanPathOp::Union,
                                    "Path Union",
                                );
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.menu_path_subtract, None) {
                                self.apply_boolean_vector_paths(
                                    state,
                                    BooleanPathOp::Subtract,
                                    "Path Subtract",
                                );
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.menu_path_intersect, None) {
                                self.apply_boolean_vector_paths(
                                    state,
                                    BooleanPathOp::Intersect,
                                    "Path Intersect",
                                );
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.menu_path_exclude, None) {
                                self.apply_boolean_vector_paths(
                                    state,
                                    BooleanPathOp::Exclude,
                                    "Path Exclude",
                                );
                                ui.close();
                            }
                        });
                    });
                    ui.add_enabled_ui(has_selected_text, |ui| {
                        if sharp_menu_item(ui, s.menu_path_convert_text, None) {
                            self.convert_selected_text_to_path(state);
                            ui.close();
                        }
                    });
                    sharp_menu_separator(ui);
                    sharp_menu(ui, s.menu_path_order, |ui| {
                        if sharp_menu_item(ui, s.menu_path_bring_front, None) {
                            self.reorder_active_vector_paths(state, PathOrderOp::BringToFront);
                            ui.close();
                        }
                        if sharp_menu_item(ui, s.menu_path_bring_forward, None) {
                            self.reorder_active_vector_paths(state, PathOrderOp::BringForward);
                            ui.close();
                        }
                        if sharp_menu_item(ui, s.menu_path_send_backward, None) {
                            self.reorder_active_vector_paths(state, PathOrderOp::SendBackward);
                            ui.close();
                        }
                        if sharp_menu_item(ui, s.menu_path_send_back, None) {
                            self.reorder_active_vector_paths(state, PathOrderOp::SendToBack);
                            ui.close();
                        }
                    });
                    if sharp_menu_item(ui, s.menu_path_duplicate, None) {
                        self.duplicate_active_vector_paths(state);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_path_delete, None) {
                        self.delete_active_vector_paths(state);
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_filter, |ui| {
                sharp_menu(ui, s.menu_adjust, |ui| {
                    if sharp_menu_item(ui, s.menu_auto_contrast, None) {
                        self.apply_one_click_filter(
                            state,
                            s,
                            s.menu_auto_contrast,
                            &AutoContrastFilter,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_auto_levels, None) {
                        self.apply_one_click_filter(
                            state,
                            s,
                            s.menu_auto_levels,
                            &AutoLevelsFilter,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_auto_color, None) {
                        self.apply_one_click_filter(state, s, s.menu_auto_color, &AutoColorFilter);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_brightness_contrast, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::BrightnessContrast);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_hsl, Some("Ctrl+U")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Hsl);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_levels, Some("Ctrl+L")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Levels);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_curves, Some("Ctrl+M")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Curves);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_color_balance, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::ColorBalance);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_threshold, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Threshold);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_posterize, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Posterize);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_gradient_map, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::GradientMap);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_invert, Some("Ctrl+I")) {
                        self.apply_one_click_filter(state, s, s.menu_invert, &InvertFilter);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_desaturate, Some("Ctrl+Shift+U")) {
                        self.apply_one_click_filter(state, s, s.menu_desaturate, &DesaturateFilter);
                        ui.close();
                    }
                });
                sharp_menu(ui, s.menu_blur, |ui| {
                    if sharp_menu_item(ui, s.menu_gaussian_blur, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::GaussianBlur);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_motion_blur, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::MotionBlur);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_box_blur, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::BoxBlur);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_surface_blur, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::SurfaceBlur);
                        ui.close();
                    }
                });
                sharp_menu(ui, s.menu_enhance, |ui| {
                    if sharp_menu_item(ui, s.menu_sharpen, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Sharpen);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_unsharp_mask, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::UnsharpMask);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_high_pass, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::HighPass);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_add_noise, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::AddNoise);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_liquify, Some("Ctrl+Shift+X")) {
                    self.open_liquify_dialog(state, s);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_view, |ui| {
                if sharp_menu_item(ui, s.zoom_in, Some("+")) {
                    self.step_active_zoom(&ctx, state, true);
                    ui.close();
                }
                if sharp_menu_item(ui, s.zoom_out, Some("-")) {
                    self.step_active_zoom(&ctx, state, false);
                    ui.close();
                }
                if sharp_menu_item(ui, s.actual_size, Some("1")) {
                    self.set_active_zoom_pct(&ctx, state, 100.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.fit_canvas, Some("2")) {
                    self.fit_active_doc(&ctx, state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.fill_canvas, Some("3")) {
                    self.fill_active_doc(&ctx, state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_reset_view, Some("Ctrl+Alt+0")) {
                    self.reset_active_view(&ctx, state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.rotate_left, Some("4")) {
                    self.rotate_active_by(state, -15.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.rotate_right, Some("6")) {
                    self.rotate_active_by(state, 15.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.reset_rotation, Some("5")) {
                    self.set_active_rotation(state, 0.0);
                    ui.close();
                }
                let mirrored = state
                    .active_doc_id
                    .and_then(|id| self.views_by_doc.get(&id))
                    .is_some_and(|v| v.mirrored_x);
                let mirror_shortcut =
                    shortcut_label(ui_shortcut_preset(state), ShortcutAction::ViewMirror);
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_mirror_view,
                    mirrored,
                    Some(mirror_shortcut),
                ) {
                    self.toggle_active_mirror_x(state);
                    ui.close();
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_fullscreen,
                    self.is_fullscreen,
                    Some("F11"),
                ) {
                    self.toggle_fullscreen(&ctx);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_extras,
                    state.show_extras,
                    Some("Ctrl+Shift+H"),
                ) {
                    self.dispatch(AppCommand::ToggleExtras);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_rulers,
                    state.show_rulers,
                    Some("Ctrl+R"),
                ) {
                    self.dispatch(AppCommand::ToggleRulers);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_grid,
                    state.show_grid,
                    Some("Ctrl+'"),
                ) {
                    self.dispatch(AppCommand::ToggleGrid);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_guides,
                    state.show_guides,
                    Some("Ctrl+;"),
                ) {
                    self.dispatch(AppCommand::ToggleGuides);
                }
                if sharp_menu_selectable_item(ui, s.show_pixel_grid, state.show_pixel_grid) {
                    self.dispatch(AppCommand::TogglePixelGrid);
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_snap,
                    state.snap_config.enabled,
                    Some("Ctrl+Shift+;"),
                ) {
                    self.dispatch(AppCommand::ToggleSnap);
                }
                if sharp_menu_selectable_item(
                    ui,
                    s.menu_smart_guides,
                    state.snap_config.show_smart_guides,
                ) {
                    self.dispatch(AppCommand::ToggleSmartGuides);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_lock_guides,
                    state.guides_locked,
                    Some("Ctrl+Alt+;"),
                ) {
                    self.dispatch(AppCommand::ToggleLockGuides);
                }
                if sharp_menu_item(ui, s.menu_new_guide, None) {
                    self.active_new_guide_dialog = Some(NewGuideDialogState::open());
                    ui.close();
                }
                let has_guides = state
                    .active_document()
                    .is_some_and(|d| !d.guides.is_empty());
                if ui
                    .add_enabled_ui(has_guides, |ui| {
                        sharp_menu_item(ui, s.menu_clear_guides, None)
                    })
                    .inner
                {
                    self.dispatch(AppCommand::ClearGuides);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_grid_snap_settings, None) {
                    self.active_grid_snap_dialog = Some(GridSnapDialogState::open(
                        ui_grid_from_proto(state.grid_config),
                        ui_snap_from_proto(state.snap_config),
                    ));
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.theme, |ui| {
                    for (mode, lbl) in [
                        (ThemePref::System, s.theme_system),
                        (ThemePref::Dark, s.theme_dark),
                        (ThemePref::Light, s.theme_light),
                    ] {
                        if sharp_menu_selectable_item(ui, lbl, state.preferences.theme == mode) {
                            let mut next = state.preferences.clone();
                            next.theme = mode;
                            self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                            ui.close();
                        }
                    }
                });
                sharp_menu(ui, s.language, |ui| {
                    for loc in Locale::ALL {
                        if sharp_menu_selectable_item(
                            ui,
                            loc.native_label(),
                            state.preferences.locale == loc,
                        ) {
                            let mut next = state.preferences.clone();
                            next.locale = loc;
                            self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                            ui.close();
                        }
                    }
                });
            });

            sharp_menu(ui, s.menu_window, |ui| {
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_canvas_only,
                    self.canvas_only_mode,
                    Some("Tab"),
                ) {
                    self.canvas_only_mode = !self.canvas_only_mode;
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item(ui, s.menu_panel_tool_rail, self.show_tool_rail) {
                    self.show_tool_rail = !self.show_tool_rail;
                }
                if sharp_menu_selectable_item(ui, s.menu_panel_toolbar, self.show_toolbar) {
                    self.show_toolbar = !self.show_toolbar;
                }
                if sharp_menu_selectable_item(ui, s.menu_panel_sidebar, self.show_right_sidebar) {
                    self.show_right_sidebar = !self.show_right_sidebar;
                }
                if sharp_menu_selectable_item(ui, s.menu_panel_statusbar, self.show_statusbar) {
                    self.show_statusbar = !self.show_statusbar;
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item(
                    ui,
                    s.menu_tool_rail_two_cols,
                    state.preferences.tool_rail_two_columns,
                ) {
                    let mut next = state.preferences.clone();
                    next.tool_rail_two_columns = !next.tool_rail_two_columns;
                    self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                }
                if sharp_menu_selectable_item(
                    ui,
                    s.show_panel_titles,
                    state.preferences.show_panel_titles,
                ) {
                    let mut next = state.preferences.clone();
                    next.show_panel_titles = !next.show_panel_titles;
                    self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.reset_workspace, None) {
                    self.canvas_only_mode = false;
                    self.show_tool_rail = true;
                    self.show_toolbar = true;
                    self.show_right_sidebar = true;
                    self.show_statusbar = true;
                    self.color_panel_tab = 0;
                    self.color_panel_collapsed = false;
                    self.layers_group_tab = 0;
                    self.layers_panel_collapsed = false;
                    self.bottom_panel_tab = 0;
                    self.bottom_panel_collapsed = true;
                    self.dispatch(AppCommand::SetRightSidebarWidth { width: 280 });
                    ui.close();
                }
                if !state.documents.is_empty() {
                    sharp_menu_separator(ui);
                    for doc in &state.documents {
                        let is_act = state.active_doc_id == Some(doc.id);
                        if sharp_menu_selectable_item(ui, &doc.title, is_act) {
                            self.dispatch(AppCommand::SelectDocument { id: Some(doc.id) });
                            ui.close();
                        }
                    }
                }
            });

            self.render_plugin_menu(ui, state);
            sharp_menu(ui, s.menu_help, |ui| {
                if sharp_menu_item(ui, s.menu_shortcuts, Some("F1")) {
                    self.shortcuts_dialog_state.request_auto_fit();
                    self.shortcuts_open = true;
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_crash_log, None) {
                    self.crash_log_dialog_state.request_auto_fit();
                    self.crash_log_open = true;
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.about, None) {
                    self.about_dialog_state.request_auto_fit();
                    self.about_open = true;
                    ui.close();
                }
            });
        });
    }
}
