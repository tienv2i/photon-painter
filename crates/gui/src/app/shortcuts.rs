use super::*;

#[inline]
fn non_repeating_key_pressed(i: &egui::InputState, key: Key) -> bool {
    i.events.iter().any(|ev| {
        matches!(
            ev,
            egui::Event::Key {
                key: k,
                pressed: true,
                repeat: false,
                ..
            } if *k == key
        )
    })
}

impl PainterGuiApp {
    pub(super) fn handle_shortcuts(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        if self.plugins.open()
            || self.pref_open
            || self.about_open
            || self.shortcuts_open
            || self.crash_log_open
            || self.new_doc_open
            || self.color_picker_open
            || self.active_filter_dialog.is_some()
            || self.active_liquify_dialog.is_some()
            || self.active_canvas_size_dialog.is_some()
            || self.active_image_size_dialog.is_some()
            || self.active_selection_modify_dialog.is_some()
            || self.active_gradient_editor.is_some()
            || self.active_gradient_manager.is_some()
            || self.active_brush_style_dialog.is_some()
            || self.active_brush_manager_dialog.is_some()
            || ctx.egui_wants_keyboard_input()
        {
            return;
        }
        let input = ctx.input(|i| i.clone());
        let i = &input;
        if self.vector_width_undo.is_some() && !i.pointer.any_down() {
            self.flush_vector_width_undo(state);
        }
        {
            // Active Free Transform modal shortcuts (Enter = Apply, Esc = Cancel)
            if self.free_transform.is_some() {
                if i.key_pressed(Key::Enter) {
                    self.commit_free_transform();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.cancel_free_transform();
                    return;
                }
                if !i.modifiers.command
                    && !i.modifiers.alt
                    && (i.key_pressed(Key::ArrowLeft)
                        || i.key_pressed(Key::ArrowRight)
                        || i.key_pressed(Key::ArrowUp)
                        || i.key_pressed(Key::ArrowDown))
                {
                    let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                    let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                        (-step, 0.0)
                    } else if i.key_pressed(Key::ArrowRight) {
                        (step, 0.0)
                    } else if i.key_pressed(Key::ArrowUp) {
                        (0.0, -step)
                    } else {
                        (0.0, step)
                    };
                    if let Some(ft) = self.free_transform.as_mut() {
                        ft.translate_by(dx, dy);
                    }
                    self.update_free_transform_preview();
                    return;
                }
                if !i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift {
                    let next_mode = if i.key_pressed(Key::Num1) {
                        Some(TransformMode::Free)
                    } else if i.key_pressed(Key::Num2) {
                        Some(TransformMode::Skew)
                    } else if i.key_pressed(Key::Num3) {
                        Some(TransformMode::Distort)
                    } else if i.key_pressed(Key::Num4) {
                        Some(TransformMode::Perspective)
                    } else if i.key_pressed(Key::Num5) {
                        Some(TransformMode::Warp)
                    } else {
                        None
                    };
                    if let Some(m) = next_mode
                        && let Some(ft) = self.free_transform.as_mut()
                    {
                        ft.set_mode(m);
                        self.update_free_transform_preview();
                        return;
                    }
                }
                if i.modifiers.alt && !i.modifiers.command {
                    let mut changed = false;
                    if let Some(ft) = self.free_transform.as_mut() {
                        if i.key_pressed(Key::H) {
                            ft.session.transform.flip_h = !ft.session.transform.flip_h;
                            changed = true;
                        } else if i.key_pressed(Key::V) {
                            ft.session.transform.flip_v = !ft.session.transform.flip_v;
                            changed = true;
                        } else if i.key_pressed(Key::R) {
                            ft.rotate_by(std::f32::consts::FRAC_PI_2);
                            changed = true;
                        }
                    }
                    if changed {
                        self.update_free_transform_preview();
                        return;
                    }
                }
            }
            // Active Crop Tool shortcuts (Enter = Apply, Esc = Clear crop rect)
            if state.active_tool == ToolId::Crop && self.crop_tool.rect.is_some() {
                if i.key_pressed(Key::Enter) {
                    if let Some(rect) = self.crop_tool.rect {
                        self.apply_document_crop(ctx, state, rect, "Crop");
                    }
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.crop_tool.clear();
                    return;
                }
            }
            // Active Gradient Live Preview shortcuts (Enter = Apply, Esc = Cancel)
            if state.active_tool == ToolId::Gradient && self.gradient_tool.live_draft.is_some() {
                if i.key_pressed(Key::Enter) {
                    self.commit_gradient_live_draft(state);
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.cancel_gradient_live_draft();
                    return;
                }
            }

            // Active Transform Selection shortcuts (Enter = Commit, Esc = Cancel)
            if self.selection_transform.is_some() {
                if i.key_pressed(Key::Enter) {
                    self.commit_selection_transform();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.cancel_selection_transform();
                    return;
                }
            }

            // Active Pen Tool Draw Curve shortcuts (Enter = Commit, Backspace = Pop node, Esc = Cancel)
            if state.active_tool == ToolId::Pen
                && self.pen_tool.mode == PenToolMode::DrawCurve
                && !self.pen_tool.draft_nodes.is_empty()
            {
                if i.key_pressed(Key::Enter) {
                    if let Some(doc) = state.active_document() {
                        let closed =
                            self.pen_tool.draft_nodes.len() >= 3 && self.pen_tool.fill_enabled;
                        self.commit_pen_draft(doc, state, closed, s);
                    }
                    return;
                }
                if i.key_pressed(Key::Backspace) {
                    self.pen_tool.draft_nodes.pop();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.pen_tool.clear_draft();
                    return;
                }
            }

            // Active Polygonal / Magnetic / Bézier Lasso shortcuts (Enter = Commit, Backspace = Undo vertex, Esc = Cancel)
            if state.active_tool == ToolId::Lasso {
                if matches!(
                    self.lasso_mode,
                    LassoToolMode::Polygonal | LassoToolMode::Magnetic
                ) && !self.polygonal_lasso_points.is_empty()
                {
                    if i.key_pressed(Key::Enter) {
                        self.commit_polygonal_lasso(state);
                        return;
                    }
                    if i.key_pressed(Key::Backspace) {
                        self.polygonal_lasso_points.pop();
                        return;
                    }
                    if i.key_pressed(Key::Escape) {
                        self.polygonal_lasso_points.clear();
                        self.magnetic_edge_map = None;
                        return;
                    }
                } else if self.lasso_mode == LassoToolMode::Bezier
                    && !self.bezier_sel_nodes.is_empty()
                {
                    if i.key_pressed(Key::Enter) {
                        self.commit_bezier_selection(state);
                        return;
                    }
                    if i.key_pressed(Key::Backspace) {
                        self.bezier_sel_nodes.pop();
                        return;
                    }
                    if i.key_pressed(Key::Escape) {
                        self.bezier_sel_nodes.clear();
                        self.bezier_sel_dragging = false;
                        return;
                    }
                }
            }

            let ctrl = i.modifiers.command || i.modifiers.ctrl;

            // SelectShape (`A`) object-level shortcuts across active / selected Vector layers.
            if state.active_tool == ToolId::SelectShape
                && let Some(doc) = state.active_document()
                && (self.check_vector_edit_target(doc).is_ok()
                    || self.select_shape_tool.has_objects())
            {
                self.sync_select_shape_scope(doc);
                if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                    if i.key_pressed(Key::Escape) {
                        if self.select_shape_tool.selected_segment.is_some()
                            || !self.select_shape_tool.selected_nodes.is_empty()
                        {
                            self.select_shape_tool.selected_segment = None;
                            self.select_shape_tool.selected_nodes.clear();
                            return;
                        }
                        if self.select_shape_tool.has_objects() {
                            self.delete_selected_vector_shapes(state, s);
                            return;
                        }
                    } else if !ctrl
                        && !i.modifiers.alt
                        && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
                    {
                        if self.select_shape_tool.selected_segment.is_some() {
                            self.apply_direct_select_inspector_action(
                                state,
                                DirectSelectInspectorAction::BreakSegment,
                            );
                            return;
                        }
                        if !self.select_shape_tool.selected_nodes.is_empty() {
                            self.apply_direct_select_inspector_action(
                                state,
                                DirectSelectInspectorAction::DeleteNodes,
                            );
                            return;
                        }
                    } else if !ctrl
                        && !i.modifiers.alt
                        && (i.key_pressed(Key::ArrowLeft)
                            || i.key_pressed(Key::ArrowRight)
                            || i.key_pressed(Key::ArrowUp)
                            || i.key_pressed(Key::ArrowDown))
                        && !self.select_shape_tool.selected_nodes.is_empty()
                    {
                        let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                        let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                            (-step, 0.0)
                        } else if i.key_pressed(Key::ArrowRight) {
                            (step, 0.0)
                        } else if i.key_pressed(Key::ArrowUp) {
                            (0.0, -step)
                        } else {
                            (0.0, step)
                        };
                        self.nudge_selected_direct_nodes(state, dx, dy);
                        return;
                    }
                } else if i.key_pressed(Key::Escape) {
                    if self.select_shape_tool.has_objects() {
                        self.select_shape_tool.selected_objects.clear();
                        self.select_shape_tool.selected_ids.clear();
                        self.select_shape_tool.custom_pivot = None;
                        self.sync_move_targets_from_select_shape();
                        return;
                    }
                } else if ctrl && !i.modifiers.shift && i.key_pressed(Key::A) {
                    self.select_all_vector_shapes(state);
                    return;
                } else if ctrl && !i.modifiers.shift && i.key_pressed(Key::D) {
                    self.duplicate_selected_vector_shapes(state, s);
                    return;
                } else if !ctrl
                    && !i.modifiers.alt
                    && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
                {
                    if self.select_shape_tool.has_objects() {
                        self.delete_selected_vector_shapes(state, s);
                        return;
                    }
                } else if !ctrl
                    && !i.modifiers.alt
                    && (i.key_pressed(Key::ArrowLeft)
                        || i.key_pressed(Key::ArrowRight)
                        || i.key_pressed(Key::ArrowUp)
                        || i.key_pressed(Key::ArrowDown))
                    && self.select_shape_tool.has_objects()
                {
                    let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                    let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                        (-step, 0.0)
                    } else if i.key_pressed(Key::ArrowRight) {
                        (step, 0.0)
                    } else if i.key_pressed(Key::ArrowUp) {
                        (0.0, -step)
                    } else {
                        (0.0, step)
                    };
                    self.nudge_selected_vector_shapes(state, dx, dy);
                    return;
                }
            }

            // Move Tool (`V`): Enter commits an active floating pixel selection cleanly.
            if state.active_tool == ToolId::Move
                && self.free_transform.is_none()
                && self.move_tool.floating_selection.is_some()
                && !ctrl
                && !i.modifiers.alt
                && i.key_pressed(Key::Enter)
            {
                self.commit_move_floating_selection();
                return;
            }

            // Move Tool (`V`): Arrow-key nudge (1 px, Shift = 10 px) across all selected layers
            // (or non-destructively on the active floating pixel selection).
            if state.active_tool == ToolId::Move
                && self.free_transform.is_none()
                && !ctrl
                && !i.modifiers.alt
                && (i.key_pressed(Key::ArrowLeft)
                    || i.key_pressed(Key::ArrowRight)
                    || i.key_pressed(Key::ArrowUp)
                    || i.key_pressed(Key::ArrowDown))
                && let Some(doc) = state.active_document()
            {
                let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                    (-step, 0.0)
                } else if i.key_pressed(Key::ArrowRight) {
                    (step, 0.0)
                } else if i.key_pressed(Key::ArrowUp) {
                    (0.0, -step)
                } else {
                    (0.0, step)
                };
                let active_is_paint = doc
                    .layers
                    .iter()
                    .find(|l| l.id == doc.active_layer_id)
                    .is_some_and(|l| {
                        l.kind == LayerNodeKind::Paint
                            && !Self::is_layer_effectively_locked_in(&doc.layers, l)
                    });
                if active_is_paint && self.has_active_selection(doc.id) {
                    let lid = doc.active_layer_id;
                    let reuse = self
                        .move_tool
                        .floating_selection
                        .as_ref()
                        .is_some_and(|s| s.doc_id() == doc.id && s.layer_id() == lid);
                    if !reuse {
                        self.commit_move_floating_selection();
                        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                        let buf = &self
                            .layer_pixels
                            .entry(lid)
                            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                            .2;
                        let sel_ref = self.selections_by_doc.get(&doc.id);
                        self.move_tool.floating_selection = FloatingTransformSession::begin(
                            doc.id, lid, doc.width, doc.height, buf, sel_ref,
                        );
                    }
                    if let Some(sess) = self.move_tool.floating_selection.as_mut() {
                        sess.transform.center_x += dx;
                        sess.transform.center_y += dy;
                        let dirty = if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                            let sel = self.selections_by_doc.get_mut(&doc.id);
                            Some(sess.render_preview_incremental(buf, sel))
                        } else {
                            None
                        };
                        if let Some(dirty) = dirty {
                            self.update_layer_texture_partial(lid, dirty);
                            self.invalidate_quick_mask_texture(doc.id);
                        }
                    }
                    return;
                }
                self.sync_move_tool_scope(doc);
                let roots: Vec<u64> = if self.move_tool.selected_layer_ids.is_empty() {
                    vec![doc.active_layer_id]
                } else {
                    self.move_tool.selected_layer_ids.clone()
                };
                let pairs: Vec<(u64, f32, f32)> =
                    roots.into_iter().map(|id| (id, dx, dy)).collect();
                let label = if pairs.len() >= 2 {
                    "Nudge Layers"
                } else {
                    "Nudge Layer"
                };
                self.offset_root_layers_with_undo(doc, &pairs, label);
                return;
            }

            if non_repeating_key_pressed(i, Key::F11) {
                self.toggle_fullscreen(ctx);
                return;
            }
            if non_repeating_key_pressed(i, Key::F1) {
                self.shortcuts_dialog_state.request_auto_fit();
                self.shortcuts_open = true;
                return;
            }
            if !ctrl && !i.modifiers.alt && non_repeating_key_pressed(i, Key::Tab) {
                self.canvas_only_mode = !self.canvas_only_mode;
                return;
            }
            if i.modifiers.shift
                && !ctrl
                && !i.modifiers.alt
                && non_repeating_key_pressed(i, Key::F5)
            {
                self.open_edit_fill_dialog(state);
                return;
            }
            if i.modifiers.alt && !ctrl && non_repeating_key_pressed(i, Key::Backspace) {
                self.fill_active_with_color(state, state.fg_color, s.menu_fill_fg, s);
                return;
            }
            if ctrl && !i.modifiers.alt && non_repeating_key_pressed(i, Key::Backspace) {
                self.fill_active_with_color(state, state.bg_color, s.menu_fill_bg, s);
                return;
            }
            if ctrl && i.modifiers.alt && non_repeating_key_pressed(i, Key::N) {
                self.new_document_from_clipboard(ctx, s);
                return;
            }
            if ctrl && i.modifiers.shift && non_repeating_key_pressed(i, Key::N) {
                self.dispatch(AppCommand::AddLayer { name: None });
                return;
            }
            if ctrl && i.modifiers.alt && non_repeating_key_pressed(i, Key::J) {
                self.selection_to_new_layer(state, s);
                return;
            }
            if ctrl && i.modifiers.shift && non_repeating_key_pressed(i, Key::X) {
                self.open_liquify_dialog(state, s);
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::Num2) {
                self.reset_channel_view();
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::Num3) {
                self.channel_solo = Some(0);
                self.active_channel_idx = 1;
                self.active_saved_channel_id = None;
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::Num4) {
                self.channel_solo = Some(1);
                self.active_channel_idx = 2;
                self.active_saved_channel_id = None;
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::Num5) {
                self.channel_solo = Some(2);
                self.active_channel_idx = 3;
                self.active_saved_channel_id = None;
                return;
            }
            // egui-winit translates Ctrl+C / Ctrl+X / Ctrl+V into Event::Copy / Cut / Paste /
            // PasteImage on every OS auto-repeat without emitting Event::Key; debounce while held.
            let ev_copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let ev_cut = i.events.iter().any(|e| matches!(e, egui::Event::Cut));
            let ev_paste = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)));

            // Clear clipboard repeat guard once C/X/V is released, or once Ctrl is released and no
            // clipboard event is firing on the frame.
            if (!ctrl && !ev_copy && !ev_cut && !ev_paste)
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: Key::C | Key::X | Key::V,
                            pressed: false,
                            ..
                        }
                    )
                })
            {
                self.held_clipboard_shortcut = None;
            }

            let cut_key = ctrl
                && !i.modifiers.shift
                && !i.modifiers.alt
                && non_repeating_key_pressed(i, Key::X);
            if cut_key
                || (ev_cut && self.held_clipboard_shortcut != Some(ClipboardShortcutKind::Cut))
            {
                self.held_clipboard_shortcut = Some(ClipboardShortcutKind::Cut);
                self.cut_active(state, s);
                return;
            }
            let copy_key = non_repeating_key_pressed(i, Key::C);
            if ctrl
                && i.modifiers.shift
                && (copy_key
                    || (ev_copy
                        && self.held_clipboard_shortcut != Some(ClipboardShortcutKind::Copy)))
            {
                self.held_clipboard_shortcut = Some(ClipboardShortcutKind::Copy);
                self.copy_active(state, true, s);
                return;
            }
            if (ctrl && !i.modifiers.alt && copy_key)
                || (ev_copy && self.held_clipboard_shortcut != Some(ClipboardShortcutKind::Copy))
            {
                self.held_clipboard_shortcut = Some(ClipboardShortcutKind::Copy);
                self.copy_active(state, false, s);
                return;
            }
            let paste_key = non_repeating_key_pressed(i, Key::V);
            if ctrl
                && i.modifiers.shift
                && (paste_key
                    || (ev_paste
                        && self.held_clipboard_shortcut != Some(ClipboardShortcutKind::Paste)))
            {
                self.held_clipboard_shortcut = Some(ClipboardShortcutKind::Paste);
                self.paste_from_clipboard(state, true, s);
                return;
            }
            if (ctrl && !i.modifiers.alt && paste_key)
                || (ev_paste && self.held_clipboard_shortcut != Some(ClipboardShortcutKind::Paste))
            {
                self.held_clipboard_shortcut = Some(ClipboardShortcutKind::Paste);
                self.paste_from_clipboard(state, false, s);
                return;
            }
            if ctrl && i.modifiers.alt && non_repeating_key_pressed(i, Key::I) {
                self.open_image_size_dialog(state);
                return;
            }
            if ctrl && i.modifiers.alt && non_repeating_key_pressed(i, Key::B) {
                self.make_blend_from_selection(state);
                return;
            }
            if ctrl && i.modifiers.alt && non_repeating_key_pressed(i, Key::C) {
                self.open_canvas_size_dialog(state);
                return;
            }
            if ctrl && i.modifiers.shift && i.modifiers.alt && non_repeating_key_pressed(i, Key::D)
            {
                self.open_transform_each_dialog(state, s);
                return;
            }
            if ctrl && i.modifiers.shift && non_repeating_key_pressed(i, Key::T) {
                self.apply_transform_again(state, s);
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::T) {
                self.begin_free_transform(state, s);
                return;
            }
            if ctrl
                && (non_repeating_key_pressed(i, Key::K)
                    || non_repeating_key_pressed(i, Key::Comma))
            {
                self.open_preferences(state);
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::N) {
                self.open_new_document(state);
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::O) {
                self.trigger_open_dialog(ctx);
                return;
            }
            if ctrl && i.modifiers.shift && non_repeating_key_pressed(i, Key::S) {
                if let Some(doc) = state.active_document() {
                    self.trigger_save_ora_dialog(ctx, doc);
                }
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::S) {
                if let Some(doc) = state.active_document() {
                    if let Some(p) = doc.file_path.as_deref() {
                        self.save_document_to_ora(doc, Path::new(p));
                    } else {
                        self.trigger_save_ora_dialog(ctx, doc);
                    }
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::Z) || ctrl && i.key_pressed(Key::Y) {
                self.redo_active_doc(state);
                return;
            }
            if ctrl && i.key_pressed(Key::Z) {
                self.undo_active_doc(state);
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::J) {
                if let Some(doc) = state.active_document() {
                    self.duplicate_layer_with_pixels(doc.active_layer_id);
                }
                return;
            }
            if ctrl && i.modifiers.alt && non_repeating_key_pressed(i, Key::E) {
                self.merge_visible_layers(state);
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::E) && !i.modifiers.shift {
                if let Some(doc) = state.active_document() {
                    if doc.effective_selected_layer_ids().len() >= 2 {
                        self.merge_selected_layers(state, "Merge Layers");
                    } else {
                        self.merge_layer_down_with_pixels(state, doc.active_layer_id);
                    }
                }
                return;
            }
            if ctrl && non_repeating_key_pressed(i, Key::G) {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::GroupSelectedLayer {
                        id: doc.active_layer_id,
                        clipping: i.modifiers.shift,
                    });
                }
                return;
            }
            if ctrl && i.modifiers.shift && non_repeating_key_pressed(i, Key::E) {
                if let Some(doc) = state.active_document() {
                    self.trigger_export_dialog(ctx, doc);
                }
                return;
            }
            if ctrl
                && !i.modifiers.shift
                && !i.modifiers.alt
                && non_repeating_key_pressed(i, Key::Q)
            {
                let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                self.request_close_documents(ctx, state, ids, true);
                return;
            }
            if ctrl && i.modifiers.alt && non_repeating_key_pressed(i, Key::W) {
                let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                self.request_close_documents(ctx, state, ids, false);
                return;
            }
            if ctrl
                && non_repeating_key_pressed(i, Key::W)
                && let Some(id) = state.active_doc_id
            {
                self.request_close_documents(ctx, state, vec![id], false);
                return;
            }
            // Krita + universal Ctrl zoom / rotation / selection shortcuts
            if ctrl && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                self.step_active_zoom(ctx, state, true);
                return;
            }
            if ctrl && i.key_pressed(Key::Minus) {
                self.step_active_zoom(ctx, state, false);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::Num0) {
                self.reset_active_view(ctx, state);
                return;
            }
            if ctrl && i.key_pressed(Key::Num0) {
                self.fit_active_doc(ctx, state);
                return;
            }
            if ctrl && i.key_pressed(Key::Num1) {
                self.set_active_zoom_pct(ctx, state, 100.0);
                return;
            }
            if ctrl && i.key_pressed(Key::OpenBracket) {
                self.rotate_active_by(state, -15.0);
                return;
            }
            if ctrl && i.key_pressed(Key::CloseBracket) {
                self.rotate_active_by(state, 15.0);
                return;
            }
            if ctrl && i.key_pressed(Key::A) {
                if i.modifiers.shift {
                    self.deselect_active(state);
                } else {
                    self.select_all_active(state);
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::D) {
                self.reselect_active(state);
                return;
            }
            if ctrl && i.key_pressed(Key::D) {
                self.deselect_active(state);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::I) {
                self.invert_selection_active(state);
                return;
            }
            if ctrl && i.key_pressed(Key::I) {
                self.apply_one_click_filter(state, s, s.menu_invert, &InvertFilter);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::U) {
                self.apply_one_click_filter(state, s, s.menu_desaturate, &DesaturateFilter);
                return;
            }
            if ctrl && i.key_pressed(Key::U) {
                self.open_filter_dialog(state, s, FilterDialogKind::Hsl);
                return;
            }
            if ctrl && i.key_pressed(Key::L) {
                self.open_filter_dialog(state, s, FilterDialogKind::Levels);
                return;
            }
            if ctrl && i.key_pressed(Key::M) {
                self.open_filter_dialog(state, s, FilterDialogKind::Curves);
                return;
            }
            if ctrl && i.key_pressed(Key::R) {
                self.dispatch(AppCommand::ToggleRulers);
                return;
            }
            if ctrl && i.key_pressed(Key::Quote) {
                self.dispatch(AppCommand::ToggleGrid);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::Semicolon) {
                self.dispatch(AppCommand::ToggleSnap);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::Semicolon) {
                self.dispatch(AppCommand::ToggleLockGuides);
                return;
            }
            if ctrl && i.key_pressed(Key::Semicolon) {
                self.dispatch(AppCommand::ToggleGuides);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::H) {
                self.dispatch(AppCommand::ToggleExtras);
                return;
            }
            if ctrl && i.key_pressed(Key::H) {
                self.show_selection_edges = !self.show_selection_edges;
                return;
            }
            if ctrl {
                return;
            }

            if i.modifiers.shift && i.key_pressed(Key::F6) {
                self.open_selection_modify_dialog(state, SelectionModifyKind::Feather);
                return;
            }

            if i.key_pressed(Key::F2) {
                if let Some(doc) = state.active_document()
                    && let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                {
                    if let Some(item) = self.vector_layers.get(&layer.id).and_then(|items| {
                        let ids = self.selected_shape_ids_in_layer(layer.id, state.active_tool);
                        items
                            .iter()
                            .find(|item| ids.contains(&item.id) && item.is_editable())
                    }) {
                        self.renaming_shape = Some((layer.id, item.id));
                        self.renaming_layer_buf = item.display_name();
                        if !layer.expanded {
                            self.dispatch(AppCommand::ToggleGroupExpanded { id: layer.id });
                        }
                        return;
                    }
                    self.renaming_layer_id = Some(layer.id);
                    self.renaming_layer_buf = layer.name.clone();
                }
                return;
            }
            if !ctrl
                && !i.modifiers.alt
                && (non_repeating_key_pressed(i, Key::Delete)
                    || non_repeating_key_pressed(i, Key::Backspace))
            {
                if state.active_tool == ToolId::Move
                    && let Some(doc) = state.active_document()
                {
                    let mut deltas = Vec::new();
                    for layer in &doc.layers {
                        let selected = self.selected_shape_ids_in_layer(layer.id, ToolId::Move);
                        if selected.is_empty()
                            || Self::is_layer_effectively_locked_in(&doc.layers, layer)
                        {
                            continue;
                        }
                        let before = self.snapshot_vector_items(layer.id);
                        let mut after = before.clone();
                        after.retain(|item| !item.is_editable() || !selected.contains(&item.id));
                        if before != after {
                            self.commit_vector_items(doc, layer.id, after.clone(), None, None);
                            deltas.push(UndoDelta::VectorLayerPatch {
                                doc_id: doc.id,
                                layer_id: layer.id,
                                before,
                                after,
                            });
                        }
                    }
                    if !deltas.is_empty() {
                        self.push_history(HistoryTransaction {
                            doc_id: doc.id,
                            label: "Delete Vector Shapes".into(),
                            deltas,
                        });
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                        self.move_tool.set_single_layer(doc.active_layer_id);
                        return;
                    }
                }
                if state.active_tool == ToolId::Pen
                    && self.pen_tool.mode == PenToolMode::EditNodes
                    && let Some(doc) = state.active_document()
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                    && let Some(node_idx) = self.pen_tool.selected_node_idx
                {
                    let item_idx = self
                        .pen_tool
                        .selected_item_idx
                        .filter(|&idx| self.vector_layers.get(&lid).is_some_and(|v| idx < v.len()))
                        .or_else(|| {
                            self.vector_layers
                                .get(&lid)
                                .and_then(|v| v.len().checked_sub(1))
                        });
                    if let Some(i_idx) = item_idx
                        && self
                            .vector_layers
                            .get(&lid)
                            .and_then(|v| v.get(i_idx))
                            .is_some_and(|it| {
                                it.is_editable() && it.nodes.len() > 2 && node_idx < it.nodes.len()
                            })
                    {
                        let before = self.snapshot_vector_items(lid);
                        if let Some(items) = self.vector_layers.get_mut(&lid)
                            && let Some(item) = items.get_mut(i_idx)
                        {
                            item.nodes.remove(node_idx);
                            let next_sel = node_idx.min(item.nodes.len().saturating_sub(1));
                            self.pen_tool.selected_node_idx = Some(next_sel);
                        }
                        self.pen_tool.node_menu = None;
                        self.rerender_vector_layer(
                            doc,
                            lid,
                            Some(before),
                            Some("Delete Vector Node"),
                        );
                        return;
                    }
                }
                self.clear_active_layer_pixels(state, s);
                return;
            }
            let preset = ui_shortcut_preset(state);
            // Single-key canvas zoom (+ / = / -) shared in both presets
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                self.step_active_zoom(ctx, state, true);
                return;
            }
            if i.key_pressed(Key::Minus) {
                self.step_active_zoom(ctx, state, false);
                return;
            }
            // Preset-aware View & Marquee shortcuts (no M conflict; Esc never silently resets rotation)
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ViewZoom100,
                i,
            ) {
                self.set_active_zoom_pct(ctx, state, 100.0);
                return;
            }
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ViewZoomFit,
                i,
            ) {
                self.fit_active_doc(ctx, state);
                return;
            }
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ViewZoomFill,
                i,
            ) {
                self.fill_active_doc(ctx, state);
                return;
            }
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ViewRotateLeft,
                i,
            ) {
                self.rotate_active_by(state, -15.0);
                return;
            }
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ViewRotateReset,
                i,
            ) {
                self.set_active_rotation(state, 0.0);
                return;
            }
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ViewRotateRight,
                i,
            ) {
                self.rotate_active_by(state, 15.0);
                return;
            }
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ToolMarquee,
                i,
            ) {
                if state.active_tool == ToolId::MarqueeRect {
                    self.marquee_ellipse_mode = !self.marquee_ellipse_mode;
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::MarqueeRect,
                });
                return;
            }
            if shortcut_triggered(
                preset,
                ShortcutContext::Global,
                ShortcutAction::ViewMirror,
                i,
            ) {
                self.toggle_active_mirror_x(state);
                return;
            }

            // Selection nudge (Arrow = 1px, Shift+Arrow = 10px) when a selection tool & selection are active
            let nudge_sel = matches!(
                state.active_tool,
                ToolId::MarqueeRect | ToolId::Lasso | ToolId::MagicWand
            ) && state
                .active_doc_id
                .is_some_and(|id| self.has_active_selection(id));
            if nudge_sel {
                let step = if i.modifiers.shift { 10 } else { 1 };
                if i.key_pressed(Key::ArrowLeft) {
                    self.nudge_selection(state, -step, 0);
                    return;
                }
                if i.key_pressed(Key::ArrowRight) {
                    self.nudge_selection(state, step, 0);
                    return;
                }
                if i.key_pressed(Key::ArrowUp) {
                    self.nudge_selection(state, 0, -step);
                    return;
                }
                if i.key_pressed(Key::ArrowDown) {
                    self.nudge_selection(state, 0, step);
                    return;
                }
            }

            // Krita keyboard panning (Arrows, Home/End, PageUp/PageDown)
            let pan_step = if i.modifiers.shift { 192.0 } else { 64.0 };
            if i.key_pressed(Key::ArrowLeft) {
                self.pan_active_by(state, pan_step, 0.0);
                return;
            }
            if i.key_pressed(Key::ArrowRight) {
                self.pan_active_by(state, -pan_step, 0.0);
                return;
            }
            if i.key_pressed(Key::ArrowUp) {
                self.pan_active_by(state, 0.0, pan_step);
                return;
            }
            if i.key_pressed(Key::ArrowDown) {
                self.pan_active_by(state, 0.0, -pan_step);
                return;
            }
            if i.key_pressed(Key::Home) {
                self.scroll_active_corner(state, true);
                return;
            }
            if i.key_pressed(Key::End) {
                self.scroll_active_corner(state, false);
                return;
            }
            if i.key_pressed(Key::PageUp) {
                if i.modifiers.shift {
                    self.scroll_active_page(state, -1.0, 0.0);
                } else {
                    self.scroll_active_page(state, 0.0, -1.0);
                }
                return;
            }
            if i.key_pressed(Key::PageDown) {
                if i.modifiers.shift {
                    self.scroll_active_page(state, 1.0, 0.0);
                } else {
                    self.scroll_active_page(state, 0.0, 1.0);
                }
                return;
            }

            // Layer navigation & alpha lock (Alt+[ / Alt+] select layer below/above, / toggle alpha lock)
            if i.modifiers.alt && i.key_pressed(Key::OpenBracket) {
                if let Some(doc) = state.active_document()
                    && let Some(idx) = doc.layers.iter().position(|l| l.id == doc.active_layer_id)
                    && idx > 0
                {
                    let target_id = doc.layers[idx - 1].id;
                    self.dispatch(AppCommand::SelectLayer { id: target_id });
                }
                return;
            }
            if i.modifiers.alt && i.key_pressed(Key::CloseBracket) {
                if let Some(doc) = state.active_document()
                    && let Some(idx) = doc.layers.iter().position(|l| l.id == doc.active_layer_id)
                    && idx + 1 < doc.layers.len()
                {
                    let target_id = doc.layers[idx + 1].id;
                    self.dispatch(AppCommand::SelectLayer { id: target_id });
                }
                return;
            }
            if !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::Slash) {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::ToggleLayerAlphaLock {
                        id: doc.active_layer_id,
                    });
                }
                return;
            }

            // Krita / Patchy proportional brush size ([ / ]) & hardness (Shift+[ / Shift+])
            if i.key_pressed(Key::OpenBracket) {
                if i.modifiers.shift {
                    let next = state.brush_hardness.saturating_sub(10);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: None,
                        hardness: Some(next),
                        opacity: None,
                        flow: None,
                    });
                } else {
                    let next = proportional_brush_size(state.brush_size, false);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: Some(next),
                        hardness: None,
                        opacity: None,
                        flow: None,
                    });
                }
                return;
            }
            if i.key_pressed(Key::CloseBracket) {
                if i.modifiers.shift {
                    let next = (state.brush_hardness + 10).min(100);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: None,
                        hardness: Some(next),
                        opacity: None,
                        flow: None,
                    });
                } else {
                    let next = proportional_brush_size(state.brush_size, true);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: Some(next),
                        hardness: None,
                        opacity: None,
                        flow: None,
                    });
                }
                return;
            }
            if i.key_pressed(Key::I) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Eyedropper,
                });
                return;
            }
            if i.key_pressed(Key::O) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Dodge,
                });
                return;
            }

            // Krita tool & color shortcuts
            if i.key_pressed(Key::X) {
                self.dispatch(AppCommand::SwapColors);
            } else if i.key_pressed(Key::D) {
                self.dispatch(AppCommand::ResetColors);
            } else if i.key_pressed(Key::B) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Brush,
                });
            } else if i.key_pressed(Key::E) {
                // Krita signature: `E` toggles Eraser Mode while keeping the active brush tip!
                self.dispatch(AppCommand::ToggleEraserMode);
            } else if i.key_pressed(Key::Q) {
                self.dispatch(AppCommand::ToggleQuickMask);
            } else if i.key_pressed(Key::F) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Fill });
            } else if i.key_pressed(Key::G) {
                self.dispatch(AppCommand::SelectTool {
                    tool: if i.modifiers.shift {
                        ToolId::Gradient
                    } else {
                        ToolId::Fill
                    },
                });
            } else if i.key_pressed(Key::P) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Pen });
            } else if i.key_pressed(Key::A) {
                if i.modifiers.shift {
                    self.select_shape_tool.mode = match self.select_shape_tool.mode {
                        PathSelectMode::PathSelection => PathSelectMode::DirectSelection,
                        PathSelectMode::DirectSelection => PathSelectMode::PathSelection,
                    };
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::SelectShape,
                });
            } else if i.key_pressed(Key::T) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Text });
            } else if i.key_pressed(Key::V) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
            } else if i.key_pressed(Key::C) {
                self.activate_crop_tool(state);
            } else if i.key_pressed(Key::L) {
                if i.modifiers.shift {
                    self.lasso_mode = self.lasso_mode.next();
                    self.polygonal_lasso_points.clear();
                    self.bezier_sel_nodes.clear();
                    self.magnetic_edge_map = None;
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Lasso,
                });
            } else if i.key_pressed(Key::W) {
                if i.modifiers.shift {
                    self.magic_wand_mode = self.magic_wand_mode.next();
                    self.wand_contiguous = self.magic_wand_mode != MagicWandToolMode::SimilarColor;
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::MagicWand,
                });
            } else if i.key_pressed(Key::S) {
                if i.modifiers.shift {
                    self.clone_tool.mode = match self.clone_tool.mode {
                        CloneToolMode::CloneStamp => CloneToolMode::PatternStamp,
                        CloneToolMode::PatternStamp => CloneToolMode::SpotHealing,
                        CloneToolMode::SpotHealing => CloneToolMode::CloneStamp,
                    };
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Clone,
                });
            } else if i.key_pressed(Key::R) {
                self.dispatch(AppCommand::SelectTool {
                    tool: if i.modifiers.shift {
                        ToolId::Blur
                    } else {
                        ToolId::RotateView
                    },
                });
            } else if i.key_pressed(Key::U) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Shape,
                });
            } else if i.key_pressed(Key::H) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Hand });
            } else if i.key_pressed(Key::Z) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Zoom });
            }
        }
    }
}
