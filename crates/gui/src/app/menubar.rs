use super::*;
use painter_ui_components::{
    MenuBarDocItem, MenuBarProps, UiBlendPathOp, UiDocTransform, UiFilterKind, UiIntent,
    UiMaskKind, UiOneClickFilter, UiPanelKind, UiPathBooleanOp, UiPathMutation, UiPathOrderOp,
    UiSelectionModifyKind, UiThemeChoice, render_studio_menubar,
};

impl PainterGuiApp {
    pub(super) fn render_menubar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let ctx = ui.ctx().clone();
        let active_doc = state.active_document();
        let active_doc_id = state.active_doc_id;
        let can_undo = self.free_transform.is_some()
            || self.move_tool.floating_selection.is_some()
            || active_doc_id.is_some_and(|did| self.undo_stack.iter().any(|e| e.doc_id == did));
        let can_redo =
            active_doc_id.is_some_and(|did| self.redo_stack.iter().any(|e| e.doc_id == did));
        let has_selection = active_doc_id.is_some_and(|did| self.has_active_selection(did));
        let has_last_deselected =
            active_doc_id.is_some_and(|did| self.last_deselected_by_doc.contains_key(&did));

        let active_layer =
            active_doc.and_then(|d| d.layers.iter().find(|l| l.id == d.active_layer_id));
        let can_crop_layer = active_doc.is_some_and(|d| {
            d.layers
                .iter()
                .find(|l| l.id == d.active_layer_id)
                .is_some_and(|l| {
                    l.kind == LayerNodeKind::Paint
                        && !Self::is_layer_effectively_locked_in(&d.layers, l)
                })
        });
        let can_rasterize_text = active_doc
            .and_then(|d| self.selected_text_items_on_active_layer(d))
            .is_some();

        let has_active_path = active_doc
            .and_then(|d| self.active_vector_target_items(d))
            .is_some();
        let has_closed_path_pair = active_doc
            .and_then(|d| self.active_vector_target_items(d))
            .is_some_and(|(lid, ids)| {
                self.vector_layers.get(&lid).is_some_and(|items| {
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
            });

        let mirrored_view = active_doc_id
            .and_then(|id| self.views_by_doc.get(&id))
            .is_some_and(|v| v.mirrored_x);
        let mirror_shortcut = shortcut_label(ui_shortcut_preset(state), ShortcutAction::ViewMirror);
        let docs: Vec<MenuBarDocItem> = state
            .documents
            .iter()
            .map(|d| MenuBarDocItem {
                id: d.id,
                title: d.title.clone(),
                active: state.active_doc_id == Some(d.id),
            })
            .collect();
        let plugin_groups = self.plugin_menubar_groups(state);

        let props = MenuBarProps {
            has_active_doc: active_doc.is_some(),
            active_doc_has_disk_path: active_doc
                .is_some_and(|d| d.file_path.is_some() || d.import_path.is_some()),
            active_doc_file_path: active_doc.and_then(|d| d.file_path.as_deref()),
            active_doc_import_path: active_doc.and_then(|d| d.import_path.as_deref()),
            recent_files: &self.recent_files,
            documents: &docs,
            can_undo,
            can_redo,
            has_selection,
            has_last_deselected,
            can_transform_again: self.last_transform_each.is_some(),
            layer_count: active_doc.map_or(0, |d| d.layers.len()),
            selected_layer_count: active_doc.map_or(0, |d| d.effective_selected_layer_ids().len()),
            has_active_layer: active_layer.is_some(),
            active_layer_visible: active_layer.is_some_and(|l| l.visible),
            active_layer_locked: active_layer.is_some_and(|l| l.locked),
            active_layer_alpha_locked: active_layer.is_some_and(|l| l.alpha_locked),
            can_rasterize_layer: active_doc.and_then(Self::rasterizable_layer).is_some(),
            can_crop_layer,
            can_rasterize_text,
            has_active_path,
            has_closed_path_pair,
            has_selected_text: can_rasterize_text,
            show_selection_edges: self.show_selection_edges,
            quick_mask: state.quick_mask,
            mirrored_view,
            mirror_shortcut,
            is_fullscreen: self.is_fullscreen,
            show_extras: state.show_extras,
            show_rulers: state.show_rulers,
            show_grid: state.show_grid,
            show_guides: state.show_guides,
            show_pixel_grid: state.show_pixel_grid,
            snap_enabled: state.snap_config.enabled,
            smart_guides_enabled: state.snap_config.show_smart_guides,
            guides_locked: state.guides_locked,
            has_guides: active_doc.is_some_and(|d| !d.guides.is_empty()),
            theme: match state.preferences.theme {
                ThemePref::System => UiThemeChoice::System,
                ThemePref::Dark => UiThemeChoice::Dark,
                ThemePref::Light => UiThemeChoice::Light,
            },
            locale: map_locale(state.preferences.locale),
            canvas_only_mode: self.canvas_only_mode,
            show_tool_rail: self.show_tool_rail,
            show_toolbar: self.show_toolbar,
            show_right_sidebar: self.show_right_sidebar,
            show_statusbar: self.show_statusbar,
            tool_rail_two_columns: state.preferences.tool_rail_two_columns,
            show_panel_titles: state.preferences.show_panel_titles,
            plugin_groups: &plugin_groups,
        };

        let intents = render_studio_menubar(ui, &props, s);
        for intent in intents {
            self.handle_ui_intent(&ctx, state, s, intent);
        }
    }

    pub(super) fn handle_ui_intent(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
        intent: UiIntent,
    ) {
        match intent {
            // File
            UiIntent::OpenNewDocumentDialog => {
                self.open_new_document(state);
                self.dispatch_active_dialog(Some("new_document"));
            }
            UiIntent::NewDocumentFromClipboard => self.new_document_from_clipboard(ctx, s),
            UiIntent::TriggerOpenFileDialog => self.trigger_open_dialog(ctx),
            UiIntent::TriggerPlaceImageDialog => self.trigger_place_image_dialog(ctx),
            UiIntent::TriggerImportSvgDialog => self.trigger_import_svg_dialog(ctx),
            UiIntent::OpenRecentFile(path) => self.open_recent_file(&path, s),
            UiIntent::ClearRecentFiles => {
                self.recent_files.clear();
                self.persist_recent_files();
            }
            UiIntent::RevertActiveDocument => self.revert_active_document(state),
            UiIntent::RequestCloseDocument(id) => {
                self.request_close_documents(ctx, state, vec![id], false);
            }
            UiIntent::RequestCloseAllDocuments => {
                let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                self.request_close_documents(ctx, state, ids, false);
            }
            UiIntent::SaveActiveDocument => {
                if let Some(doc) = state.active_document() {
                    if let Some(p) = doc.file_path.as_deref() {
                        self.save_document_to_ora(doc, Path::new(p));
                    } else {
                        self.trigger_save_ora_dialog(ctx, doc);
                    }
                }
            }
            UiIntent::TriggerSaveAsDialog => {
                if let Some(doc) = state.active_document() {
                    self.trigger_save_ora_dialog(ctx, doc);
                }
            }
            UiIntent::OverwriteImportedRaster => {
                if let Some(doc) = state.active_document()
                    && let Some(imp) = doc.import_path.as_deref()
                {
                    self.export_document_to_raster(doc, Path::new(imp), true);
                }
            }
            UiIntent::TriggerExportDialog => {
                if let Some(doc) = state.active_document() {
                    self.trigger_export_dialog(ctx, doc);
                }
            }
            UiIntent::RequestQuit => {
                let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                self.request_close_documents(ctx, state, ids, true);
            }

            // Edit
            UiIntent::Undo => self.undo_active_doc(state),
            UiIntent::Redo => self.redo_active_doc(state),
            UiIntent::Cut => self.cut_active(state, s),
            UiIntent::Copy => {
                let _ = self.copy_active(state, false, s);
            }
            UiIntent::CopyMerged => {
                let _ = self.copy_active(state, true, s);
            }
            UiIntent::Paste => self.paste_from_clipboard(state, false, s),
            UiIntent::PasteInPlace => {
                if self.last_clipboard_is_vector && !self.vector_clipboard.is_empty() {
                    self.paste_vector_shapes_ex(state, true);
                } else {
                    self.paste_from_clipboard(state, false, s);
                }
            }
            UiIntent::PasteIntoSelection => self.paste_from_clipboard(state, true, s),
            UiIntent::ClearActiveLayer => self.clear_active_layer_pixels(state, s),
            UiIntent::OpenEditFillDialog => self.open_edit_fill_dialog(state),
            UiIntent::OpenStrokeSelectionDialog => self.open_stroke_selection_dialog(state, s),
            UiIntent::FillWithForeground => {
                self.fill_active_with_color(state, state.fg_color, s.menu_fill_fg, s);
            }
            UiIntent::FillWithBackground => {
                self.fill_active_with_color(state, state.bg_color, s.menu_fill_bg, s);
            }
            UiIntent::OpenDefinePatternDialog => self.open_define_pattern_dialog(state),
            UiIntent::BeginFreeTransform => self.begin_free_transform(state, s),
            UiIntent::OpenTransformEachDialog => self.open_transform_each_dialog(state, s),
            UiIntent::ApplyTransformAgain => self.apply_transform_again(state, s),
            UiIntent::OpenPreferencesDialog => {
                self.open_preferences(state);
                self.dispatch_active_dialog(Some("preferences"));
            }

            // Image
            UiIntent::OpenImageSizeDialog => self.open_image_size_dialog(state),
            UiIntent::OpenCanvasSizeDialog => self.open_canvas_size_dialog(state),
            UiIntent::CropToSelection => self.crop_to_selection(ctx, state, s),
            UiIntent::TrimTransparentPixels => self.trim_transparent_pixels(ctx, state, s),
            UiIntent::DuplicateActiveDocument => self.duplicate_active_document(state),
            UiIntent::TransformDocument(op) => {
                self.apply_document_quick_transform(ctx, state, map_quick_transform(op));
            }

            // Layer
            UiIntent::AddPaintLayer => self.dispatch(AppCommand::AddLayer { name: None }),
            UiIntent::AddVectorLayer => self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: None,
                parent_id: None,
            }),
            UiIntent::AddFillLayer => self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Fill,
                name: None,
                parent_id: None,
            }),
            UiIntent::GroupSelectedLayer => {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::GroupSelectedLayer {
                        id: doc.active_layer_id,
                        clipping: false,
                    });
                }
            }
            UiIntent::AddMaskToActiveLayer(mask_kind) => {
                if let Some(doc) = state.active_document() {
                    let kind = match mask_kind {
                        UiMaskKind::Transparency => LayerNodeKind::TransparencyMask,
                        UiMaskKind::Filter => LayerNodeKind::FilterMask,
                        UiMaskKind::Transform => LayerNodeKind::TransformMask,
                    };
                    self.dispatch(AppCommand::AddLayerOfKind {
                        kind,
                        name: None,
                        parent_id: Some(doc.active_layer_id),
                    });
                }
            }
            UiIntent::MoveActiveLayerOrder { up } => {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::MoveLayerOrder {
                        id: doc.active_layer_id,
                        up,
                    });
                }
            }
            UiIntent::OpenActiveLayerStyleDialog => {
                if let Some(doc) = state.active_document() {
                    self.pending_open_layer_style = Some(doc.active_layer_id);
                }
            }
            UiIntent::DuplicateActiveLayer => {
                if let Some(doc) = state.active_document() {
                    self.duplicate_layer_with_pixels(doc.active_layer_id);
                }
            }
            UiIntent::PromptRenameActiveLayer => {
                if let Some(doc) = state.active_document()
                    && let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                {
                    self.renaming_layer_id = Some(layer.id);
                    self.renaming_layer_buf = layer.name.clone();
                }
            }
            UiIntent::RemoveActiveLayer => {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::RemoveLayer {
                        id: doc.active_layer_id,
                    });
                }
            }
            UiIntent::MergeSelectedLayers => {
                self.merge_selected_layers(state, s.menu_merge_layers);
            }
            UiIntent::MergeDownActiveLayer => {
                if let Some(doc) = state.active_document() {
                    self.merge_layer_down_with_pixels(state, doc.active_layer_id);
                }
            }
            UiIntent::MergeVisibleLayers => self.merge_visible_layers(state),
            UiIntent::FlattenImage => {
                if let Some(doc) = state.active_document() {
                    self.flatten_image(doc, s.menu_flatten_image, s.flattened_layer);
                }
            }
            UiIntent::RasterizeActiveLayer => {
                if let Some(doc) = state.active_document() {
                    self.rasterize_layer(doc, s.menu_rasterize_layer);
                }
            }
            UiIntent::CropActiveLayerToCanvas => {
                if let Some(doc) = state.active_document() {
                    self.crop_layer_to_canvas(
                        state,
                        doc.active_layer_id,
                        s.menu_crop_layer_to_canvas,
                    );
                }
            }
            UiIntent::RasterizeSelectedText => {
                if let Some(doc) = state.active_document() {
                    self.rasterize_selected_text_objects(doc, s.menu_rasterize_text);
                }
            }
            UiIntent::ToggleActiveLayerVisibility => {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::ToggleLayerVisibility {
                        id: doc.active_layer_id,
                    });
                }
            }
            UiIntent::ToggleActiveLayerLock => {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::ToggleLayerLock {
                        id: doc.active_layer_id,
                    });
                }
            }
            UiIntent::ToggleActiveLayerAlphaLock => {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::ToggleLayerAlphaLock {
                        id: doc.active_layer_id,
                    });
                }
            }
            UiIntent::TransformActiveLayer(op) => {
                self.apply_layer_quick_transform(state, s, map_quick_transform(op));
            }

            // Select
            UiIntent::SelectAll => self.select_all_active(state),
            UiIntent::Deselect => self.deselect_active(state),
            UiIntent::Reselect => self.reselect_active(state),
            UiIntent::InvertSelection => self.invert_selection_active(state),
            UiIntent::SelectFromActiveLayerAlpha => {
                if let Some(doc) = state.active_document() {
                    self.select_from_layer_alpha(state, doc.active_layer_id, SelectionOp::Replace);
                }
            }
            UiIntent::SelectionToNewLayer => self.selection_to_new_layer(state, s),
            UiIntent::SaveSelectionAsChannel => self.save_selection_as_channel(state),
            UiIntent::LoadActiveChannelAsSelection => {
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
            }
            UiIntent::OpenSelectionModifyDialog(kind) => {
                let k = match kind {
                    UiSelectionModifyKind::Feather => SelectionModifyKind::Feather,
                    UiSelectionModifyKind::Expand => SelectionModifyKind::Expand,
                    UiSelectionModifyKind::Contract => SelectionModifyKind::Contract,
                    UiSelectionModifyKind::Border => SelectionModifyKind::Border,
                    UiSelectionModifyKind::Smooth => SelectionModifyKind::Smooth,
                };
                self.open_selection_modify_dialog(state, k);
            }
            UiIntent::OpenColorRangeDialog => self.open_color_range_dialog(state),
            UiIntent::BeginSelectionTransform => self.begin_selection_transform(state),
            UiIntent::ToggleShowSelectionEdges => {
                self.show_selection_edges = !self.show_selection_edges;
            }
            UiIntent::ToggleQuickMask => self.dispatch(AppCommand::ToggleQuickMask),

            // Path
            UiIntent::PathToSelection => self.path_to_selection(state),
            UiIntent::SelectionToPath => self.selection_to_path(state),
            UiIntent::FillActivePath => self.fill_active_path(state),
            UiIntent::StrokeActivePath {
                use_brush,
                simulate_pressure,
            } => self.stroke_active_path(state, use_brush, simulate_pressure),
            UiIntent::MutateActivePath(op) => match op {
                UiPathMutation::Close => {
                    self.mutate_active_vector_paths(state, "Close Path", |it| {
                        set_vector_path_closed(it, true)
                    });
                }
                UiPathMutation::Open => {
                    self.mutate_active_vector_paths(state, "Open Path", |it| {
                        set_vector_path_closed(it, false)
                    });
                }
                UiPathMutation::Reverse => {
                    self.mutate_active_vector_paths(state, "Reverse Path", reverse_vector_path);
                }
                UiPathMutation::Simplify => {
                    self.mutate_active_vector_paths(state, "Simplify Path", |it| {
                        simplify_vector_path(it, 2.0)
                    });
                }
                UiPathMutation::Subdivide => {
                    self.mutate_active_vector_paths(state, "Subdivide Path", subdivide_vector_path);
                }
                UiPathMutation::SmoothNodes => {
                    self.mutate_active_vector_paths(state, "Smooth Nodes", |it| {
                        set_vector_path_nodes_smooth(it, true)
                    });
                }
                UiPathMutation::CornerNodes => {
                    self.mutate_active_vector_paths(state, "Corner Nodes", |it| {
                        set_vector_path_nodes_smooth(it, false)
                    });
                }
                UiPathMutation::ExpandStroke => {
                    self.apply_expand_or_offset_vector_paths(state, None, "Expand Stroke");
                }
                UiPathMutation::OffsetOut => {
                    self.apply_expand_or_offset_vector_paths(state, Some(8), "Offset Path (+8 px)");
                }
                UiPathMutation::OffsetIn => {
                    self.apply_expand_or_offset_vector_paths(
                        state,
                        Some(-8),
                        "Offset Path (-8 px)",
                    );
                }
                UiPathMutation::Join => self.apply_join_selected_vector_paths(state),
                UiPathMutation::CutAtNode => self.apply_cut_selected_vector_node(state),
            },
            UiIntent::BlendPathOp(op) => match op {
                UiBlendPathOp::Make => self.make_blend_from_selection(state),
                UiBlendPathOp::OpenOptions => self.open_blend_options_dialog(state),
                UiBlendPathOp::ReplaceSpine => self.replace_selected_blend_spine(state),
                UiBlendPathOp::ReverseSpine => self.reverse_selected_blend_spine(state),
                UiBlendPathOp::ReverseStack => self.reverse_selected_blend_stack(state),
                UiBlendPathOp::Expand => self.expand_selected_blend(state),
                UiBlendPathOp::Release => self.release_selected_blend(state),
            },
            UiIntent::BooleanActivePaths(op) => {
                let (bop, lbl) = match op {
                    UiPathBooleanOp::Union => (BooleanPathOp::Union, "Path Union"),
                    UiPathBooleanOp::Subtract => (BooleanPathOp::Subtract, "Path Subtract"),
                    UiPathBooleanOp::Intersect => (BooleanPathOp::Intersect, "Path Intersect"),
                    UiPathBooleanOp::Exclude => (BooleanPathOp::Exclude, "Path Exclude"),
                };
                self.apply_boolean_vector_paths(state, bop, lbl);
            }
            UiIntent::ConvertTextToPath => self.convert_selected_text_to_path(state),
            UiIntent::ReorderActivePaths(op) => {
                let pop = match op {
                    UiPathOrderOp::BringToFront => PathOrderOp::BringToFront,
                    UiPathOrderOp::BringForward => PathOrderOp::BringForward,
                    UiPathOrderOp::SendBackward => PathOrderOp::SendBackward,
                    UiPathOrderOp::SendToBack => PathOrderOp::SendToBack,
                };
                self.reorder_active_vector_paths(state, pop);
            }
            UiIntent::DuplicateActivePaths => self.duplicate_active_vector_paths(state),
            UiIntent::DeleteActivePaths => self.delete_active_vector_paths(state),

            // Filter
            UiIntent::ApplyOneClickFilter(f) => match f {
                UiOneClickFilter::AutoContrast => {
                    self.apply_one_click_filter(
                        state,
                        s,
                        s.menu_auto_contrast,
                        &AutoContrastFilter,
                    );
                }
                UiOneClickFilter::AutoLevels => {
                    self.apply_one_click_filter(state, s, s.menu_auto_levels, &AutoLevelsFilter);
                }
                UiOneClickFilter::AutoColor => {
                    self.apply_one_click_filter(state, s, s.menu_auto_color, &AutoColorFilter);
                }
                UiOneClickFilter::Invert => {
                    self.apply_one_click_filter(state, s, s.menu_invert, &InvertFilter);
                }
                UiOneClickFilter::Desaturate => {
                    self.apply_one_click_filter(state, s, s.menu_desaturate, &DesaturateFilter);
                }
            },
            UiIntent::OpenFilterDialog(kind) => {
                let fk = match kind {
                    UiFilterKind::BrightnessContrast => FilterDialogKind::BrightnessContrast,
                    UiFilterKind::Hsl => FilterDialogKind::Hsl,
                    UiFilterKind::Levels => FilterDialogKind::Levels,
                    UiFilterKind::Curves => FilterDialogKind::Curves,
                    UiFilterKind::ColorBalance => FilterDialogKind::ColorBalance,
                    UiFilterKind::Threshold => FilterDialogKind::Threshold,
                    UiFilterKind::Posterize => FilterDialogKind::Posterize,
                    UiFilterKind::GradientMap => FilterDialogKind::GradientMap,
                    UiFilterKind::GaussianBlur => FilterDialogKind::GaussianBlur,
                    UiFilterKind::MotionBlur => FilterDialogKind::MotionBlur,
                    UiFilterKind::BoxBlur => FilterDialogKind::BoxBlur,
                    UiFilterKind::SurfaceBlur => FilterDialogKind::SurfaceBlur,
                    UiFilterKind::Sharpen => FilterDialogKind::Sharpen,
                    UiFilterKind::UnsharpMask => FilterDialogKind::UnsharpMask,
                    UiFilterKind::HighPass => FilterDialogKind::HighPass,
                    UiFilterKind::AddNoise => FilterDialogKind::AddNoise,
                };
                self.open_filter_dialog(state, s, fk);
            }
            UiIntent::OpenLiquifyDialog => self.open_liquify_dialog(state, s),

            // View
            UiIntent::ZoomIn => self.step_active_zoom(ctx, state, true),
            UiIntent::ZoomOut => self.step_active_zoom(ctx, state, false),
            UiIntent::ZoomActual => self.set_active_zoom_pct(ctx, state, 100.0),
            UiIntent::ZoomFit => self.fit_active_doc(ctx, state),
            UiIntent::ZoomFill => self.fill_active_doc(ctx, state),
            UiIntent::ResetView => self.reset_active_view(ctx, state),
            UiIntent::RotateViewByDeg(deg) => self.rotate_active_by(state, f64::from(deg)),
            UiIntent::ResetViewRotation => self.set_active_rotation(state, 0.0),
            UiIntent::ToggleMirrorView => self.toggle_active_mirror_x(state),
            UiIntent::ToggleFullscreen => self.toggle_fullscreen(ctx),
            UiIntent::ToggleExtras => self.dispatch(AppCommand::ToggleExtras),
            UiIntent::ToggleRulers => self.dispatch(AppCommand::ToggleRulers),
            UiIntent::ToggleGrid => self.dispatch(AppCommand::ToggleGrid),
            UiIntent::ToggleGuides => self.dispatch(AppCommand::ToggleGuides),
            UiIntent::TogglePixelGrid => self.dispatch(AppCommand::TogglePixelGrid),
            UiIntent::ToggleSnap => self.dispatch(AppCommand::ToggleSnap),
            UiIntent::ToggleSmartGuides => self.dispatch(AppCommand::ToggleSmartGuides),
            UiIntent::ToggleLockGuides => self.dispatch(AppCommand::ToggleLockGuides),
            UiIntent::OpenNewGuideDialog => {
                self.active_new_guide_dialog = Some(NewGuideDialogState::open());
            }
            UiIntent::ClearGuides => self.dispatch(AppCommand::ClearGuides),
            UiIntent::OpenGridSnapDialog => {
                self.active_grid_snap_dialog = Some(GridSnapDialogState::open(
                    ui_grid_from_proto(state.grid_config),
                    ui_snap_from_proto(state.snap_config),
                ));
            }
            UiIntent::SetTheme(theme) => {
                let mut next = state.preferences.clone();
                next.theme = match theme {
                    UiThemeChoice::System => ThemePref::System,
                    UiThemeChoice::Dark => ThemePref::Dark,
                    UiThemeChoice::Light => ThemePref::Light,
                };
                self.dispatch(AppCommand::UpdatePreferences { preferences: next });
            }
            UiIntent::SetLocale(loc) => {
                let mut next = state.preferences.clone();
                next.locale = match loc {
                    UiLocale::En => Locale::En,
                    UiLocale::Vi => Locale::Vi,
                };
                self.dispatch(AppCommand::UpdatePreferences { preferences: next });
            }

            // Window & Workspace (synchronized with Core WorkspaceUiState!)
            UiIntent::ToggleCanvasOnly => {
                self.canvas_only_mode = !self.canvas_only_mode;
                self.dispatch_workspace_ui_flags(
                    Some(self.canvas_only_mode),
                    None,
                    None,
                    None,
                    None,
                );
            }
            UiIntent::TogglePanel(panel) => {
                match panel {
                    UiPanelKind::ToolRail => self.show_tool_rail = !self.show_tool_rail,
                    UiPanelKind::Toolbar => self.show_toolbar = !self.show_toolbar,
                    UiPanelKind::RightSidebar => self.show_right_sidebar = !self.show_right_sidebar,
                    UiPanelKind::Statusbar => self.show_statusbar = !self.show_statusbar,
                }
                self.dispatch_workspace_ui_flags(
                    None,
                    Some(self.show_tool_rail),
                    Some(self.show_toolbar),
                    Some(self.show_right_sidebar),
                    Some(self.show_statusbar),
                );
            }
            UiIntent::ToggleToolRailTwoColumns => {
                let mut next = state.preferences.clone();
                next.tool_rail_two_columns = !next.tool_rail_two_columns;
                self.dispatch(AppCommand::UpdatePreferences { preferences: next });
            }
            UiIntent::ToggleShowPanelTitles => {
                let mut next = state.preferences.clone();
                next.show_panel_titles = !next.show_panel_titles;
                self.dispatch(AppCommand::UpdatePreferences { preferences: next });
            }
            UiIntent::ResetWorkspace => {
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
                self.dispatch_workspace_ui_flags(
                    Some(false),
                    Some(true),
                    Some(true),
                    Some(true),
                    Some(true),
                );
                self.dispatch(AppCommand::SetRightSidebarWidth { width: 280 });
            }
            UiIntent::SelectDocument(id) => {
                self.dispatch(AppCommand::SelectDocument { id: Some(id) });
            }

            // Plugins
            UiIntent::OpenPluginManager => self.open_plugin_manager(),
            UiIntent::TriggerPluginAction {
                plugin_id,
                action_id,
            } => {
                self.trigger_plugin_action(ctx, state, &plugin_id, &action_id);
            }

            // Help
            UiIntent::OpenShortcutsDialog => {
                self.shortcuts_dialog_state.request_auto_fit();
                self.shortcuts_open = true;
                self.dispatch_active_dialog(Some("shortcuts"));
            }
            UiIntent::OpenCrashLogDialog => {
                self.crash_log_dialog_state.request_auto_fit();
                self.crash_log_open = true;
                self.dispatch_active_dialog(Some("crash_log"));
            }
            UiIntent::OpenAboutDialog => {
                self.about_dialog_state.request_auto_fit();
                self.about_open = true;
                self.dispatch_active_dialog(Some("about"));
            }

            // Tool & Colors (reserved for ToolRail / StatusBar / Sidebar pure component wiring)
            UiIntent::SelectTool(_)
            | UiIntent::DoubleClickTool(_)
            | UiIntent::BeginTransformInMode(_)
            | UiIntent::SetMarqueeEllipseMode(_)
            | UiIntent::SetLassoMode(_)
            | UiIntent::SetMagicWandMode(_)
            | UiIntent::SetCloneMode(_)
            | UiIntent::SetBlurMode(_)
            | UiIntent::SetDodgeMode(_)
            | UiIntent::SetShapeKind(_)
            | UiIntent::SetPathSelectMode(_)
            | UiIntent::SetEditPathSubMode(_)
            | UiIntent::SetEyedropperSubMode(_)
            | UiIntent::OpenColorPickerTarget { .. }
            | UiIntent::SetZoomPct(_)
            | UiIntent::ResetChannelView
            | UiIntent::SetFgColor(_)
            | UiIntent::SetBgColor(_)
            | UiIntent::AddFgToSwatches
            | UiIntent::SwapColors
            | UiIntent::ResetColors => {}
        }
    }

    fn dispatch_workspace_ui_flags(
        &self,
        canvas_only_mode: Option<bool>,
        show_tool_rail: Option<bool>,
        show_toolbar: Option<bool>,
        show_right_sidebar: Option<bool>,
        show_statusbar: Option<bool>,
    ) {
        self.dispatch(AppCommand::SetWorkspaceUi {
            active_dialog: None,
            show_tool_rail,
            show_toolbar,
            show_right_sidebar,
            show_statusbar,
            canvas_only_mode,
            pan_x_px: None,
            pan_y_px: None,
            rotation_cdeg: None,
            mirror_view: None,
        });
    }

    pub(super) fn dispatch_active_dialog(&self, name: Option<&str>) {
        self.dispatch(AppCommand::SetWorkspaceUi {
            active_dialog: Some(name.map(str::to_owned)),
            show_tool_rail: None,
            show_toolbar: None,
            show_right_sidebar: None,
            show_statusbar: None,
            canvas_only_mode: None,
            pan_x_px: None,
            pan_y_px: None,
            rotation_cdeg: None,
            mirror_view: None,
        });
    }

    pub(super) fn clear_synced_active_dialog(&self, expected: &str) {
        if self
            .synced_ui_state
            .as_ref()
            .and_then(|u| u.active_dialog.as_deref())
            == Some(expected)
        {
            self.dispatch_active_dialog(None);
        }
    }
}

fn map_quick_transform(op: UiDocTransform) -> QuickTransformKind {
    match op {
        UiDocTransform::Rotate90Cw => QuickTransformKind::Rotate90Cw,
        UiDocTransform::Rotate90Ccw => QuickTransformKind::Rotate90Ccw,
        UiDocTransform::Rotate180 => QuickTransformKind::Rotate180,
        UiDocTransform::FlipHorizontal => QuickTransformKind::FlipHorizontal,
        UiDocTransform::FlipVertical => QuickTransformKind::FlipVertical,
    }
}
