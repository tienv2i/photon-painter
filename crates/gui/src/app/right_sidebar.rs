use super::*;

impl PainterGuiApp {
    pub(super) fn render_right_sidebar(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        prefs: &PreferencesState,
        s: &Strings,
    ) {
        if state.fg_color != self.last_fg_for_hex {
            self.hex_input = format!(
                "{:02X}{:02X}{:02X}",
                state.fg_color[0], state.fg_color[1], state.fg_color[2]
            );
            self.last_fg_for_hex = state.fg_color;
        }

        let show_titles = prefs.show_panel_titles;
        let mut color_tab = self.color_panel_tab;
        let mut color_collapsed = self.color_panel_collapsed;
        let mut color_view = self.color_panel_view;
        let mut layers_tab = self.layers_group_tab;
        let mut layers_collapsed = self.layers_panel_collapsed;
        let mut bottom_tab = self.bottom_panel_tab;
        let mut bottom_collapsed = self.bottom_panel_collapsed;
        let mut pending_cmds: Vec<AppCommand> = Vec::new();
        let mut clone_bg_to_layer = false;
        let mut duplicate_layer_id: Option<u64> = None;
        let mut merge_down_layer_id: Option<u64> = None;
        let mut merge_visible_req = false;
        let mut flatten_image_req = false;
        let mut rasterize_layer_id: Option<u64> = None;
        let mut rasterize_text_layer_id: Option<u64> = None;
        let mut crop_layer_to_canvas_id: Option<u64> = None;
        let mut pending_reparent: Option<(u64, Option<u64>, Option<u64>, bool)> = None;
        let mut pending_vector_move: Option<(u64, Vec<u64>, u64, Option<usize>)> = None;
        let mut clear_layer_req = false;
        let mut select_layer_alpha_req: Option<(u64, SelectionOp)> = None;
        let mut open_picker_target: Option<ColorPickTarget> = None;
        let cursor_pos = self.cursor_canvas_pos;

        let resized =
            dock_sidebar_right(ui, state.right_sidebar_width as f32, 232.0, 520.0, |ui| {
                // =================================================================
                // Section 1 (Top, Expanded): Color | Swatches (Pure Tier 2)
                // =================================================================
                let color_props = ColorPanelProps {
                    fg_color: state.fg_color,
                    bg_color: state.bg_color,
                    custom_swatches: &self.custom_swatches,
                    show_titles,
                };
                for intent in render_studio_color_panel(
                    ui,
                    &color_props,
                    ColorPanelState {
                        active_tab: &mut color_tab,
                        collapsed: &mut color_collapsed,
                        view_mode: &mut color_view,
                        hex_input: &mut self.hex_input,
                    },
                    s,
                ) {
                    match intent {
                        UiIntent::SetFgColor(rgb) => {
                            pending_cmds.push(AppCommand::SetForegroundColor { rgb });
                        }
                        UiIntent::SetBgColor(rgb) => {
                            pending_cmds.push(AppCommand::SetBackgroundColor { rgb });
                        }
                        UiIntent::SwapColors => pending_cmds.push(AppCommand::SwapColors),
                        UiIntent::ResetColors => pending_cmds.push(AppCommand::ResetColors),
                        UiIntent::OpenColorPickerTarget { foreground } => {
                            open_picker_target = Some(if foreground {
                                ColorPickTarget::Foreground
                            } else {
                                ColorPickTarget::Background
                            });
                        }
                        UiIntent::AddFgToSwatches
                            if !self.custom_swatches.contains(&state.fg_color) =>
                        {
                            self.custom_swatches.push(state.fg_color);
                        }
                        _ => {}
                    }
                }

                // =================================================================
                // Section 2 (Middle, Flex-Fill): Layers | Channels | Paths
                // =================================================================
                let bottom_h_id = egui::Id::unique("painter_sidebar_bottom_h");
                let prev_bottom_h = ui.ctx().data(|d| d.get_temp::<f32>(bottom_h_id));
                let reserve_below = if bottom_collapsed {
                    25.0
                } else {
                    prev_bottom_h.unwrap_or(116.0).max(25.0)
                };

                let layer_tabs = [
                    PanelTabSpec {
                        id: "layers",
                        label: s.panel_layers,
                        icon: PainterIcon::Layers,
                    },
                    PanelTabSpec {
                        id: "channels",
                        label: s.panel_channels,
                        icon: PainterIcon::Sliders,
                    },
                    PanelTabSpec {
                        id: "paths",
                        label: s.panel_paths,
                        icon: PainterIcon::PenTool,
                    },
                ];
                dock_panel_flex(
                    ui,
                    "panel_layers_group",
                    &layer_tabs,
                    &mut layers_tab,
                    &mut layers_collapsed,
                    show_titles,
                    reserve_below,
                    120.0,
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            use painter_ui_components::sidebar::{
                                ActiveLayerQuickProps, LayerHierarchyItem, LayerSelectionOp,
                                LayerTreeRowProps, LayersDocProps, LayersTabAction,
                                LayersTabLabels, LayersTabProps, SelectedShapeQuickProps,
                                UiLayerDragPayload, UiLayerSliderDrawer, UiVectorChildMenuAction,
                                VectorChildRowProps, render_layers_tab,
                            };

                            struct RawVectorChild {
                                id: u64,
                                source_index: usize,
                                name: String,
                                kind_icon: PainterIcon,
                                visible: bool,
                                locked: bool,
                                editable: bool,
                                selected: bool,
                                is_renaming: bool,
                            }

                            let mut raw_vec_children: Vec<Vec<RawVectorChild>> = Vec::new();
                            let mut visible_indices_depths: Vec<(usize, usize)> = Vec::new();
                            let mut all_layers_meta: Vec<LayerHierarchyItem<'_>> = Vec::new();
                            let mut selected_shape: Option<SelectedShapeQuickProps> = None;
                            let mut active_layer_quick: Option<ActiveLayerQuickProps> = None;

                            if let Some(doc) = state.active_document() {
                                if let Some(active_layer) =
                                    doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                                {
                                    let sel_ids = self.selected_shape_ids_in_layer(
                                        active_layer.id,
                                        state.active_tool,
                                    );
                                    if !sel_ids.is_empty()
                                        && let Some(shape) = self
                                            .vector_layers
                                            .get(&active_layer.id)
                                            .and_then(|items| {
                                                items.iter().find(|item| {
                                                    sel_ids.contains(&item.id) && item.is_editable()
                                                })
                                            })
                                    {
                                        selected_shape = Some(SelectedShapeQuickProps {
                                            shape_id: shape.id,
                                            blend_mode: map_to_ui_blend(shape.blend_mode),
                                            opacity_pct: shape.opacity_pct,
                                            enabled: !Self::is_layer_effectively_locked_in(
                                                &doc.layers,
                                                active_layer,
                                            ) && is_layer_effectively_visible(
                                                &doc.layers,
                                                active_layer,
                                            ),
                                        });
                                    }

                                    let mask_effect = active_layer
                                        .mask_effect
                                        .or_else(|| {
                                            painter_protocol::LayerMaskEffect::for_kind(
                                                active_layer.kind,
                                            )
                                        })
                                        .map(map_to_ui_mask_effect);

                                    active_layer_quick = Some(ActiveLayerQuickProps {
                                        id: active_layer.id,
                                        blend_mode: map_to_ui_blend(active_layer.blend_mode),
                                        opacity_pct: active_layer.opacity_pct,
                                        fill_pct: active_layer.fill_pct,
                                        locked: active_layer.locked,
                                        mask_effect,
                                        mask_max_offset: [doc.width as f32, doc.height as f32],
                                    });
                                }

                                all_layers_meta = doc
                                    .layers
                                    .iter()
                                    .map(|l| LayerHierarchyItem {
                                        id: l.id,
                                        name: &l.name,
                                        kind: map_to_ui_kind(l.kind),
                                        parent_id: l.parent_id,
                                        effectively_locked: Self::is_layer_effectively_locked_in(
                                            &doc.layers,
                                            l,
                                        ),
                                    })
                                    .collect();

                                visible_indices_depths = compute_visible_layer_tree(&doc.layers);
                                raw_vec_children.reserve(visible_indices_depths.len());
                                for &(idx, _depth) in &visible_indices_depths {
                                    let layer = &doc.layers[idx];
                                    if layer.kind == LayerNodeKind::Vector && layer.expanded {
                                        let sel = self.selected_shape_ids_in_layer(
                                            layer.id,
                                            state.active_tool,
                                        );
                                        let children = self
                                            .vector_layers
                                            .get(&layer.id)
                                            .map(|items| {
                                                items
                                                    .iter()
                                                    .enumerate()
                                                    .rev()
                                                    .map(|(source_index, item)| RawVectorChild {
                                                        id: item.id,
                                                        source_index,
                                                        name: item.display_name(),
                                                        kind_icon: if item.is_text() {
                                                            PainterIcon::TextTool
                                                        } else if item.shape_kind.is_some() {
                                                            PainterIcon::ShapeTool
                                                        } else {
                                                            PainterIcon::PenTool
                                                        },
                                                        visible: item.visible,
                                                        locked: item.locked,
                                                        editable: item.is_editable(),
                                                        selected: sel.contains(&item.id),
                                                        is_renaming: self.renaming_shape
                                                            == Some((layer.id, item.id)),
                                                    })
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        raw_vec_children.push(children);
                                    } else {
                                        raw_vec_children.push(Vec::new());
                                    }
                                }
                            }

                            let vec_child_slices: Vec<Vec<VectorChildRowProps<'_>>> =
                                raw_vec_children
                                    .iter()
                                    .map(|list| {
                                        list.iter()
                                            .map(|c| VectorChildRowProps {
                                                id: c.id,
                                                source_index: c.source_index,
                                                name: c.name.as_str(),
                                                kind_icon: c.kind_icon,
                                                visible: c.visible,
                                                locked: c.locked,
                                                editable: c.editable,
                                                selected: c.selected,
                                                is_renaming: c.is_renaming,
                                            })
                                            .collect()
                                    })
                                    .collect();

                            if let Some(doc) = state.active_document() {
                                self.sync_layer_thumbnail_textures(
                                    ui.ctx(),
                                    doc,
                                    &visible_indices_depths,
                                );
                            }

                            let visible_rows: Vec<LayerTreeRowProps<'_>> = if let Some(doc) =
                                state.active_document()
                            {
                                visible_indices_depths
                                    .iter()
                                    .enumerate()
                                    .map(|(row_i, &(idx, depth))| {
                                        let layer = &doc.layers[idx];
                                        let thumb_fill = layer.fill_rgba.map(|[r, g, b, a]| {
                                            Color32::from_rgba_unmultiplied(r, g, b, a)
                                        });
                                        let vector_children_editable =
                                            !Self::is_layer_effectively_locked_in(
                                                &doc.layers,
                                                layer,
                                            ) && is_layer_effectively_visible(&doc.layers, layer);
                                        let has_text = layer.kind == LayerNodeKind::Vector
                                            && self.vector_layers.get(&layer.id).is_some_and(
                                                |items| items.iter().any(VectorShapeItem::is_text),
                                            );
                                        LayerTreeRowProps {
                                            id: layer.id,
                                            name: &layer.name,
                                            kind: map_to_ui_kind(layer.kind),
                                            depth,
                                            parent_id: layer.parent_id,
                                            can_expand: layer.kind.is_group()
                                                || layer.kind == LayerNodeKind::Vector,
                                            expanded: layer.expanded,
                                            visible: layer.visible,
                                            locked: layer.locked,
                                            effectively_locked:
                                                Self::is_layer_effectively_locked_in(
                                                    &doc.layers,
                                                    layer,
                                                ),
                                            alpha_locked: layer.alpha_locked,
                                            inherit_alpha: layer.inherit_alpha,
                                            selected: layer.id == doc.active_layer_id
                                                && self
                                                    .selected_shape_ids_in_layer(
                                                        layer.id,
                                                        state.active_tool,
                                                    )
                                                    .is_empty(),
                                            multi_selected: doc
                                                .selected_layer_ids
                                                .contains(&layer.id),
                                            color_label: map_to_ui_color_label(layer.color_label),
                                            thumb_fill,
                                            thumb_tex: self
                                                .layer_thumb_textures
                                                .get(&layer.id)
                                                .map(|c| (c.texture.id(), c.dims)),
                                            has_fx: layer
                                                .style
                                                .as_ref()
                                                .is_some_and(LayerStyleConfig::has_fx),
                                            has_any_style: layer.style.is_some(),
                                            has_text,
                                            is_renaming: self.renaming_layer_id == Some(layer.id),
                                            vector_children_editable,
                                            vector_children: &vec_child_slices[row_i],
                                        }
                                    })
                                    .collect()
                            } else {
                                Vec::new()
                            };

                            let doc_props = state.active_document().map(|doc| LayersDocProps {
                                active_layer_id: doc.active_layer_id,
                                background_rgba: doc.background_rgba,
                                fg_color: state.fg_color,
                                selected_shape,
                                active_layer: active_layer_quick,
                                visible_layers: &visible_rows,
                                all_layers: &all_layers_meta,
                                has_copied_layer_style: self.copied_layer_style.is_some(),
                            });

                            let props = LayersTabProps {
                                filter_text: &self.layer_filter,
                                slider_drawer: match self.layer_slider_drawer {
                                    LayerSliderDrawer::None => UiLayerSliderDrawer::None,
                                    LayerSliderDrawer::Opacity => UiLayerSliderDrawer::Opacity,
                                    LayerSliderDrawer::Fill => UiLayerSliderDrawer::Fill,
                                },
                                renaming_buf: &self.renaming_layer_buf,
                                bg_hex_input: &self.bg_hex_input,
                                drag_payload: self.layers_drag_payload.map(|p| match p {
                                    LayerDragPayload::Layer(id) => UiLayerDragPayload::Layer(id),
                                    LayerDragPayload::VectorItem { layer_id, item_id } => {
                                        UiLayerDragPayload::VectorItem { layer_id, item_id }
                                    }
                                }),
                                doc: doc_props,
                                labels: LayersTabLabels::default(),
                            };

                            let outcome = render_layers_tab(ui, &props, s);

                            for action in outcome.actions {
                                match action {
                                    LayersTabAction::SetFilterText(text) => {
                                        self.layer_filter = text;
                                    }
                                    LayersTabAction::SetSelectedShapeBlendMode(bm) => {
                                        if let Some(doc) = state.active_document() {
                                            let lid = doc.active_layer_id;
                                            let sel = self.selected_shape_ids_in_layer(
                                                lid,
                                                state.active_tool,
                                            );
                                            let before = self.snapshot_vector_items(lid);
                                            let mut after = before.clone();
                                            let proto_bm = map_from_ui_blend(bm);
                                            for item in after.iter_mut().filter(|item| {
                                                sel.contains(&item.id) && item.is_editable()
                                            }) {
                                                item.blend_mode = proto_bm;
                                            }
                                            self.commit_vector_items(
                                                doc,
                                                lid,
                                                after,
                                                Some(before),
                                                Some("Edit Vector Shape"),
                                            );
                                        }
                                    }
                                    LayersTabAction::SetSelectedShapeOpacity(op) => {
                                        if let Some(doc) = state.active_document() {
                                            let lid = doc.active_layer_id;
                                            let sel = self.selected_shape_ids_in_layer(
                                                lid,
                                                state.active_tool,
                                            );
                                            let before = self.snapshot_vector_items(lid);
                                            let mut after = before.clone();
                                            for item in after.iter_mut().filter(|item| {
                                                sel.contains(&item.id) && item.is_editable()
                                            }) {
                                                item.opacity_pct = op;
                                            }
                                            self.commit_vector_items(
                                                doc,
                                                lid,
                                                after,
                                                Some(before),
                                                Some("Edit Vector Shape"),
                                            );
                                        }
                                    }
                                    LayersTabAction::SetLayerBlendMode { id, blend_mode } => {
                                        pending_cmds.push(AppCommand::SetLayerBlendMode {
                                            id,
                                            blend_mode: map_from_ui_blend(blend_mode),
                                        });
                                    }
                                    LayersTabAction::SetSliderDrawer(drawer) => {
                                        self.layer_slider_drawer = match drawer {
                                            UiLayerSliderDrawer::None => LayerSliderDrawer::None,
                                            UiLayerSliderDrawer::Opacity => {
                                                LayerSliderDrawer::Opacity
                                            }
                                            UiLayerSliderDrawer::Fill => LayerSliderDrawer::Fill,
                                        };
                                    }
                                    LayersTabAction::SetLayerOpacity { id, opacity_pct } => {
                                        pending_cmds
                                            .push(AppCommand::SetLayerOpacity { id, opacity_pct });
                                    }
                                    LayersTabAction::SetLayerFill { id, fill_pct } => {
                                        pending_cmds
                                            .push(AppCommand::SetLayerFill { id, fill_pct });
                                    }
                                    LayersTabAction::SetLayerMaskEffect { id, effect } => {
                                        pending_cmds.push(AppCommand::SetLayerMaskEffect {
                                            id,
                                            effect: map_from_ui_mask_effect(effect),
                                        });
                                    }
                                    LayersTabAction::StartDrag(payload) => {
                                        self.layers_drag_payload = Some(match payload {
                                            UiLayerDragPayload::Layer(id) => {
                                                LayerDragPayload::Layer(id)
                                            }
                                            UiLayerDragPayload::VectorItem {
                                                layer_id,
                                                item_id,
                                            } => LayerDragPayload::VectorItem { layer_id, item_id },
                                        });
                                    }
                                    LayersTabAction::MoveVectorItemsToLayer {
                                        src_layer_id,
                                        src_item_id,
                                        dst_layer_id,
                                        insert_at,
                                    } => {
                                        let ids = self
                                            .resolve_dragged_vector_ids(src_layer_id, src_item_id);
                                        pending_vector_move =
                                            Some((src_layer_id, ids, dst_layer_id, insert_at));
                                        if insert_at.is_some() {
                                            self.layers_drag_payload = None;
                                        }
                                    }
                                    LayersTabAction::ReparentLayer {
                                        id,
                                        new_parent_id,
                                        insert_before_id,
                                        insert_at_bottom,
                                    } => {
                                        pending_reparent = Some((
                                            id,
                                            new_parent_id,
                                            insert_before_id,
                                            insert_at_bottom,
                                        ));
                                    }
                                    LayersTabAction::UpdateRenameBuf(buf) => {
                                        self.renaming_layer_buf = buf;
                                    }
                                    LayersTabAction::CommitRenameLayer { id, name } => {
                                        self.renaming_layer_id = None;
                                        self.renaming_layer_buf = name.clone();
                                        pending_cmds.push(AppCommand::RenameLayer { id, name });
                                    }
                                    LayersTabAction::BeginRenameLayer { id, current_name } => {
                                        self.renaming_layer_id = Some(id);
                                        self.renaming_layer_buf = current_name;
                                    }
                                    LayersTabAction::OpenLayerStyle(id) => {
                                        self.pending_open_layer_style = Some(id);
                                    }
                                    LayersTabAction::SelectLayerAlpha { id, op } => {
                                        let sel_op = match op {
                                            LayerSelectionOp::Replace => SelectionOp::Replace,
                                            LayerSelectionOp::Add => SelectionOp::Add,
                                            LayerSelectionOp::Subtract => SelectionOp::Subtract,
                                            LayerSelectionOp::Intersect => SelectionOp::Intersect,
                                        };
                                        select_layer_alpha_req = Some((id, sel_op));
                                    }
                                    LayersTabAction::ToggleLayerSelection(id) => {
                                        self.select_shape_tool.clear();
                                        pending_cmds.push(AppCommand::ToggleLayerSelection { id });
                                    }
                                    LayersTabAction::SelectLayerRange { to_id } => {
                                        self.select_shape_tool.clear();
                                        pending_cmds.push(AppCommand::SelectLayerRange { to_id });
                                    }
                                    LayersTabAction::SelectLayer(id) => {
                                        self.select_shape_tool.clear();
                                        self.move_tool.set_targets(vec![MoveTarget::Layer(id)]);
                                        pending_cmds.push(AppCommand::SelectLayer { id });
                                    }
                                    LayersTabAction::ToggleGroupExpanded(id) => {
                                        pending_cmds.push(AppCommand::ToggleGroupExpanded { id });
                                    }
                                    LayersTabAction::ToggleLayerVisibility(id) => {
                                        pending_cmds.push(AppCommand::ToggleLayerVisibility { id });
                                    }
                                    LayersTabAction::ToggleLayerAlphaLock(id) => {
                                        pending_cmds.push(AppCommand::ToggleLayerAlphaLock { id });
                                    }
                                    LayersTabAction::ToggleLayerInheritAlpha(id) => {
                                        pending_cmds
                                            .push(AppCommand::ToggleLayerInheritAlpha { id });
                                    }
                                    LayersTabAction::ToggleLayerLock(id) => {
                                        pending_cmds.push(AppCommand::ToggleLayerLock { id });
                                    }
                                    LayersTabAction::ExportVectorSvg(id) => {
                                        if let Some(doc) = state.active_document()
                                            && let Some(layer) =
                                                doc.layers.iter().find(|l| l.id == id)
                                        {
                                            self.vector_export_target = Some((doc.id, id));
                                            self.vector_export_dialog.save_file(
                                                ui.ctx(),
                                                s.export_vector_svg,
                                                None,
                                                Some(format!(
                                                    "{}.svg",
                                                    painter_protocol::sanitized_document_name(
                                                        &layer.name
                                                    )
                                                )),
                                                vec![FileFilterSpec::new("SVG (.svg)", &["svg"])],
                                            );
                                        }
                                    }
                                    LayersTabAction::CopyLayerStyle(id) => {
                                        if let Some(doc) = state.active_document()
                                            && let Some(layer) =
                                                doc.layers.iter().find(|l| l.id == id)
                                        {
                                            self.copied_layer_style = Some((
                                                layer.opacity_pct,
                                                layer.fill_pct,
                                                layer.blend_mode,
                                                layer.style.clone(),
                                            ));
                                            self.status_notice = Some(s.ls_copy_style.to_owned());
                                        }
                                    }
                                    LayersTabAction::PasteLayerStyle(id) => {
                                        if let Some(doc) = state.active_document()
                                            && let Some(layer) =
                                                doc.layers.iter().find(|l| l.id == id)
                                            && let Some((op, fill, bm, st)) =
                                                self.copied_layer_style.clone()
                                        {
                                            let before_op = layer.opacity_pct;
                                            let before_fill = layer.fill_pct;
                                            let before_bm = layer.blend_mode;
                                            let before_st = layer.style.clone();
                                            pending_cmds.push(AppCommand::SetLayerStyle {
                                                id,
                                                opacity_pct: Some(op),
                                                fill_pct: Some(fill),
                                                blend_mode: Some(bm),
                                                style: st.clone(),
                                            });
                                            self.push_history(HistoryTransaction {
                                                doc_id: doc.id,
                                                label: "Paste Layer Style".to_owned(),
                                                deltas: vec![UndoDelta::LayerStyle {
                                                    layer_id: id,
                                                    before_opacity: before_op,
                                                    before_fill,
                                                    before_blend: before_bm,
                                                    before_style: before_st,
                                                    after_opacity: op,
                                                    after_fill: fill,
                                                    after_blend: bm,
                                                    after_style: st,
                                                }],
                                            });
                                            self.status_notice = Some(s.ls_paste_style.to_owned());
                                        }
                                    }
                                    LayersTabAction::ClearLayerStyle(id) => {
                                        if let Some(doc) = state.active_document()
                                            && let Some(layer) =
                                                doc.layers.iter().find(|l| l.id == id)
                                        {
                                            let before_op = layer.opacity_pct;
                                            let before_fill = layer.fill_pct;
                                            let before_bm = layer.blend_mode;
                                            let before_st = layer.style.clone();
                                            pending_cmds.push(AppCommand::SetLayerStyle {
                                                id,
                                                opacity_pct: Some(before_op),
                                                fill_pct: Some(100),
                                                blend_mode: Some(before_bm),
                                                style: None,
                                            });
                                            self.push_history(HistoryTransaction {
                                                doc_id: doc.id,
                                                label: "Clear Layer Style".to_owned(),
                                                deltas: vec![UndoDelta::LayerStyle {
                                                    layer_id: id,
                                                    before_opacity: before_op,
                                                    before_fill,
                                                    before_blend: before_bm,
                                                    before_style: before_st,
                                                    after_opacity: before_op,
                                                    after_fill: 100,
                                                    after_blend: before_bm,
                                                    after_style: None,
                                                }],
                                            });
                                            self.status_notice = Some(s.ls_clear_style.to_owned());
                                        }
                                    }
                                    LayersTabAction::AddDefaultLayer => {
                                        pending_cmds.push(AppCommand::AddLayer { name: None });
                                    }
                                    LayersTabAction::AddLayerOfKind { kind, parent_id } => {
                                        pending_cmds.push(AppCommand::AddLayerOfKind {
                                            kind: map_from_ui_kind(kind),
                                            name: None,
                                            parent_id,
                                        });
                                    }
                                    LayersTabAction::DuplicateLayer(id) => {
                                        duplicate_layer_id = Some(id);
                                    }
                                    LayersTabAction::MergeLayerDown(id) => {
                                        merge_down_layer_id = Some(id);
                                    }
                                    LayersTabAction::MergeVisible => {
                                        merge_visible_req = true;
                                    }
                                    LayersTabAction::FlattenImage => {
                                        flatten_image_req = true;
                                    }
                                    LayersTabAction::RasterizeLayer(id) => {
                                        pending_cmds.push(AppCommand::SelectLayer { id });
                                        rasterize_layer_id = Some(id);
                                    }
                                    LayersTabAction::RasterizeLayerText(id) => {
                                        pending_cmds.push(AppCommand::SelectLayer { id });
                                        rasterize_text_layer_id = Some(id);
                                    }
                                    LayersTabAction::CropLayerToCanvas(id) => {
                                        crop_layer_to_canvas_id = Some(id);
                                    }
                                    LayersTabAction::GroupSelectedLayer { id, clipping } => {
                                        pending_cmds
                                            .push(AppCommand::GroupSelectedLayer { id, clipping });
                                    }
                                    LayersTabAction::MoveLayerOrder { id, up } => {
                                        pending_cmds.push(AppCommand::MoveLayerOrder { id, up });
                                    }
                                    LayersTabAction::ClearLayer(id) => {
                                        pending_cmds.push(AppCommand::SelectLayer { id });
                                        clear_layer_req = true;
                                    }
                                    LayersTabAction::SetLayerColorLabel { id, label } => {
                                        pending_cmds.push(AppCommand::SetLayerColorLabel {
                                            id,
                                            label: map_from_ui_color_label(label),
                                        });
                                    }
                                    LayersTabAction::RemoveLayer(id) => {
                                        pending_cmds.push(AppCommand::RemoveLayer { id });
                                    }
                                    LayersTabAction::SetBgHexInput(hex) => {
                                        self.bg_hex_input = hex;
                                    }
                                    LayersTabAction::SetDocumentBackground(rgba) => {
                                        pending_cmds
                                            .push(AppCommand::SetDocumentBackground { rgba });
                                    }
                                    LayersTabAction::CloneBackgroundToLayer => {
                                        clone_bg_to_layer = true;
                                    }
                                    LayersTabAction::BeginRenameVectorChild {
                                        layer_id,
                                        item_id,
                                        current_name,
                                    } => {
                                        self.renaming_shape = Some((layer_id, item_id));
                                        self.renaming_layer_buf = current_name;
                                    }
                                    LayersTabAction::CommitRenameVectorChild {
                                        layer_id,
                                        source_index,
                                        name,
                                        ..
                                    } => {
                                        if let Some(doc) = state.active_document() {
                                            let before = self.snapshot_vector_items(layer_id);
                                            let mut after = before.clone();
                                            let new_name = name.trim();
                                            if let Some(it) = after.get_mut(source_index)
                                                && !it.locked
                                                && !new_name.is_empty()
                                            {
                                                it.name = new_name.to_owned();
                                            }
                                            self.renaming_shape = None;
                                            if before != after {
                                                self.apply_vector_child_edit(
                                                    doc, layer_id, before, after,
                                                );
                                            }
                                        }
                                    }
                                    LayersTabAction::ToggleVectorChildVisibility {
                                        layer_id,
                                        source_index,
                                    } => {
                                        if let Some(doc) = state.active_document() {
                                            let before = self.snapshot_vector_items(layer_id);
                                            let mut after = before.clone();
                                            if let Some(it) = after.get_mut(source_index) {
                                                it.visible = !it.visible;
                                                self.apply_vector_child_edit(
                                                    doc, layer_id, before, after,
                                                );
                                            }
                                        }
                                    }
                                    LayersTabAction::ToggleVectorChildLock {
                                        layer_id,
                                        source_index,
                                    } => {
                                        if let Some(doc) = state.active_document() {
                                            let before = self.snapshot_vector_items(layer_id);
                                            let mut after = before.clone();
                                            if let Some(it) = after.get_mut(source_index) {
                                                it.locked = !it.locked;
                                                self.apply_vector_child_edit(
                                                    doc, layer_id, before, after,
                                                );
                                            }
                                        }
                                    }
                                    LayersTabAction::SelectVectorChild {
                                        layer_id,
                                        item_id,
                                        shift,
                                        cmd_or_ctrl,
                                    } => {
                                        if let Some(doc) = state.active_document() {
                                            let before = self.snapshot_vector_items(layer_id);
                                            let selected = self.selected_shape_ids_in_layer(
                                                layer_id,
                                                state.active_tool,
                                            );
                                            if shift {
                                                let index = before
                                                    .iter()
                                                    .position(|it| it.id == item_id)
                                                    .unwrap_or(0);
                                                let anchor = selected
                                                    .last()
                                                    .and_then(|id| {
                                                        before.iter().position(|it| it.id == *id)
                                                    })
                                                    .unwrap_or(index);
                                                let range_objs: Vec<(u64, u64)> = before
                                                    [index.min(anchor)..=index.max(anchor)]
                                                    .iter()
                                                    .filter(|it| it.is_editable())
                                                    .map(|it| (layer_id, it.id))
                                                    .collect();
                                                let mut merged: Vec<(u64, u64)> = self
                                                    .select_shape_tool
                                                    .selected_objects
                                                    .iter()
                                                    .copied()
                                                    .filter(|&(ol, _)| ol != layer_id)
                                                    .collect();
                                                merged.extend(range_objs);
                                                self.select_shape_tool
                                                    .set_objects(doc.id, layer_id, merged);
                                            } else if cmd_or_ctrl {
                                                self.select_shape_tool
                                                    .toggle_object(doc.id, layer_id, item_id);
                                            } else {
                                                self.select_shape_tool
                                                    .set_single_object(doc.id, layer_id, item_id);
                                            }
                                            self.dispatch(AppCommand::SelectLayer { id: layer_id });
                                            if !matches!(
                                                state.active_tool,
                                                ToolId::SelectShape | ToolId::Move
                                            ) {
                                                self.dispatch(AppCommand::SelectTool {
                                                    tool: ToolId::Move,
                                                });
                                            }
                                            self.select_shape_tool.selected_nodes.clear();
                                            self.sync_move_targets_from_select_shape();
                                        }
                                    }
                                    LayersTabAction::VectorChildMenu {
                                        layer_id,
                                        item_id,
                                        source_index,
                                        action,
                                    } => {
                                        if let Some(doc) = state.active_document() {
                                            let before = self.snapshot_vector_items(layer_id);
                                            let mut after = before.clone();
                                            if let Some(item) = before.get(source_index).cloned() {
                                                let name = item.display_name();
                                                match action {
                                                    UiVectorChildMenuAction::Rename => {
                                                        self.renaming_shape =
                                                            Some((layer_id, item_id));
                                                        self.renaming_layer_buf = name;
                                                    }
                                                    UiVectorChildMenuAction::Duplicate => {
                                                        let mut copy = item;
                                                        copy.id = self.alloc_vector_item_id();
                                                        copy.name = format!("{name} Copy");
                                                        after.insert(source_index + 1, copy);
                                                        self.apply_vector_child_edit(
                                                            doc, layer_id, before, after,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Delete => {
                                                        after.remove(source_index);
                                                        self.apply_vector_child_edit(
                                                            doc, layer_id, before, after,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Front => {
                                                        let it = after.remove(source_index);
                                                        after.push(it);
                                                        self.apply_vector_child_edit(
                                                            doc, layer_id, before, after,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Back => {
                                                        let it = after.remove(source_index);
                                                        after.insert(0, it);
                                                        self.apply_vector_child_edit(
                                                            doc, layer_id, before, after,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Up => {
                                                        let next = (source_index + 1)
                                                            .min(after.len().saturating_sub(1));
                                                        after.swap(source_index, next);
                                                        self.apply_vector_child_edit(
                                                            doc, layer_id, before, after,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Down => {
                                                        after.swap(
                                                            source_index,
                                                            source_index.saturating_sub(1),
                                                        );
                                                        self.apply_vector_child_edit(
                                                            doc, layer_id, before, after,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Extract => {
                                                        self.promote_vector_shape(
                                                            doc,
                                                            layer_id,
                                                            source_index,
                                                            false,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Rasterize => {
                                                        self.promote_vector_shape(
                                                            doc,
                                                            layer_id,
                                                            source_index,
                                                            true,
                                                        );
                                                    }
                                                    UiVectorChildMenuAction::Copy => {
                                                        self.store_copied_vector_objects(vec![
                                                            item,
                                                        ]);
                                                    }
                                                    UiVectorChildMenuAction::MoveToLayer(
                                                        dst_lid,
                                                    ) => {
                                                        let selected = self
                                                            .selected_shape_ids_in_layer(
                                                                layer_id,
                                                                state.active_tool,
                                                            );
                                                        let ids_to_move = if selected
                                                            .contains(&item_id)
                                                            && !selected.is_empty()
                                                        {
                                                            selected
                                                        } else {
                                                            vec![item_id]
                                                        };
                                                        self.move_vector_objects_to_layer(
                                                            doc,
                                                            layer_id,
                                                            &ids_to_move,
                                                            dst_lid,
                                                            None,
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        1 => {
                            use painter_ui_components::sidebar::{
                                ChannelSelectionOp, ChannelsTabAction, ChannelsTabProps,
                                SavedChannelItem, render_channels_tab,
                            };

                            let saved_items: Vec<SavedChannelItem<'_>> = state
                                .active_doc_id
                                .and_then(|doc_id| self.saved_channels_by_doc.get(&doc_id))
                                .map(|list| {
                                    list.iter()
                                        .map(|ch| SavedChannelItem {
                                            id: ch.id,
                                            name: ch.name.as_str(),
                                            overlay_color: ch.overlay_color,
                                            visible: ch.visible,
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            let props = ChannelsTabProps {
                                channel_visible: self.channel_visible,
                                channel_locked: self.channel_locked,
                                channel_solo: self.channel_solo,
                                active_channel_idx: self.active_channel_idx,
                                active_saved_channel_id: self.active_saved_channel_id,
                                saved_channels: &saved_items,
                            };
                            let outcome = render_channels_tab(ui, &props, s);

                            let map_sel_op = |op: ChannelSelectionOp| match op {
                                ChannelSelectionOp::Replace => SelectionOp::Replace,
                                ChannelSelectionOp::Add => SelectionOp::Add,
                                ChannelSelectionOp::Subtract => SelectionOp::Subtract,
                                ChannelSelectionOp::Intersect => SelectionOp::Intersect,
                            };

                            for action in outcome.actions {
                                match action {
                                    ChannelsTabAction::ActivateBuiltinChannel {
                                        row_idx,
                                        channel,
                                    } => {
                                        self.active_saved_channel_id = None;
                                        self.active_channel_idx = row_idx;
                                        match channel {
                                            None => {
                                                self.channel_solo = None;
                                                self.channel_visible = [true; 4];
                                            }
                                            Some(i) => {
                                                self.channel_solo = Some(i);
                                            }
                                        }
                                    }
                                    ChannelsTabAction::SoloBuiltinChannel { row_idx, channel } => {
                                        self.active_saved_channel_id = None;
                                        self.active_channel_idx = row_idx;
                                        self.channel_solo = Some(channel);
                                    }
                                    ChannelsTabAction::ToggleBuiltinVisibility {
                                        channel,
                                        currently_visible,
                                    } => {
                                        self.channel_solo = None;
                                        match channel {
                                            Some(i) => {
                                                self.channel_visible[i] = !self.channel_visible[i];
                                            }
                                            None => {
                                                let next = !currently_visible;
                                                self.channel_visible[0] = next;
                                                self.channel_visible[1] = next;
                                                self.channel_visible[2] = next;
                                            }
                                        }
                                    }
                                    ChannelsTabAction::ToggleBuiltinLock {
                                        channel,
                                        currently_locked,
                                    } => match channel {
                                        Some(i) => {
                                            self.channel_locked[i] = !self.channel_locked[i];
                                        }
                                        None => {
                                            let next = !currently_locked;
                                            self.channel_locked[0] = next;
                                            self.channel_locked[1] = next;
                                            self.channel_locked[2] = next;
                                        }
                                    },
                                    ChannelsTabAction::SelectBuiltinForAction(row_idx) => {
                                        self.active_saved_channel_id = None;
                                        self.active_channel_idx = row_idx;
                                    }
                                    ChannelsTabAction::SelectSavedChannel(id) => {
                                        self.active_saved_channel_id = Some(id);
                                    }
                                    ChannelsTabAction::ToggleSavedChannelVisibility(id) => {
                                        if let Some(doc_id) = state.active_doc_id
                                            && let Some(list) =
                                                self.saved_channels_by_doc.get_mut(&doc_id)
                                            && let Some(ch) = list.iter_mut().find(|c| c.id == id)
                                        {
                                            ch.visible = !ch.visible;
                                        }
                                    }
                                    ChannelsTabAction::LoadSelection {
                                        channel,
                                        saved_id,
                                        op,
                                    } => {
                                        self.load_channel_as_selection(
                                            state,
                                            channel,
                                            saved_id,
                                            map_sel_op(op),
                                        );
                                    }
                                    ChannelsTabAction::SaveSelectionAsChannel => {
                                        self.save_selection_as_channel(state);
                                    }
                                    ChannelsTabAction::NewEmptyAlphaChannel => {
                                        self.new_empty_alpha_channel(state);
                                    }
                                    ChannelsTabAction::DuplicateChannel { channel, saved_id } => {
                                        self.duplicate_channel_as_saved(state, channel, saved_id);
                                    }
                                    ChannelsTabAction::InvertSavedChannel(id) => {
                                        self.invert_saved_channel(state, id);
                                    }
                                    ChannelsTabAction::FillSavedChannel { id, value } => {
                                        self.fill_saved_channel(state, id, value);
                                    }
                                    ChannelsTabAction::NewLayerFromActiveChannel => {
                                        self.new_layer_from_active_channel(state);
                                    }
                                    ChannelsTabAction::ResetRgbView => {
                                        self.reset_channel_view();
                                        self.active_saved_channel_id = None;
                                        self.active_channel_idx = 0;
                                    }
                                    ChannelsTabAction::DeleteActiveSavedChannel => {
                                        self.delete_active_saved_channel(state);
                                    }
                                }
                            }
                        }
                        _ => {
                            use painter_ui_components::sidebar::{
                                PathRowItem, PathsTabAction, PathsTabProps, render_paths_tab,
                            };

                            struct RawPathEntry {
                                layer_id: u64,
                                item_id: u64,
                                name: String,
                                tint: Option<Color32>,
                                visible: bool,
                                locked: bool,
                                selected: bool,
                            }

                            let mut raw_entries: Vec<RawPathEntry> = Vec::new();
                            if let Some(doc) = state.active_document() {
                                for layer in &doc.layers {
                                    if layer.kind != LayerNodeKind::Vector {
                                        continue;
                                    }
                                    if let Some(items) = self.vector_layers.get(&layer.id) {
                                        for it in items.iter().rev() {
                                            let tint = it
                                                .fill
                                                .or(it.stroke)
                                                .map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                                            let selected = self
                                                .select_shape_tool
                                                .selected_objects
                                                .contains(&(layer.id, it.id));
                                            raw_entries.push(RawPathEntry {
                                                layer_id: layer.id,
                                                item_id: it.id,
                                                name: it.display_name(),
                                                tint,
                                                visible: it.visible,
                                                locked: it.locked,
                                                selected,
                                            });
                                        }
                                    }
                                }
                            }
                            let path_items: Vec<PathRowItem<'_>> = raw_entries
                                .iter()
                                .map(|entry| PathRowItem {
                                    layer_id: entry.layer_id,
                                    item_id: entry.item_id,
                                    name: entry.name.as_str(),
                                    tint: entry.tint,
                                    visible: entry.visible,
                                    locked: entry.locked,
                                    selected: entry.selected,
                                })
                                .collect();
                            let has_vector_target = state
                                .active_document()
                                .and_then(|d| self.active_vector_target_items(d))
                                .is_some();
                            let has_selection = state
                                .active_doc_id
                                .is_some_and(|did| self.has_active_selection(did));
                            let props = PathsTabProps {
                                entries: &path_items,
                                has_vector_target,
                                has_selection,
                            };
                            let outcome = render_paths_tab(ui, &props, s);

                            let active_lid = state.active_document().map(|d| d.active_layer_id);
                            let select_target = |app: &mut Self, target: Option<(u64, u64)>| {
                                if let Some((vlid, item_id)) = target {
                                    let doc_id = app
                                        .host
                                        .core
                                        .latest_snapshot()
                                        .active_document()
                                        .map(|d| d.id)
                                        .unwrap_or(0);
                                    app.dispatch(AppCommand::SelectLayer { id: vlid });
                                    app.select_shape_tool
                                        .set_single_object(doc_id, vlid, item_id);
                                }
                                app.host.core.latest_snapshot()
                            };

                            for action in outcome.actions {
                                match action {
                                    PathsTabAction::SelectPath {
                                        layer_id: vlid,
                                        item_id,
                                        toggle_multi,
                                    } => {
                                        let cur_doc_id =
                                            state.active_document().map(|d| d.id).unwrap_or(0);
                                        if active_lid != Some(vlid) {
                                            self.dispatch(AppCommand::SelectLayer { id: vlid });
                                        }
                                        if toggle_multi {
                                            self.select_shape_tool
                                                .toggle_object(cur_doc_id, vlid, item_id);
                                        } else {
                                            self.select_shape_tool
                                                .set_single_object(cur_doc_id, vlid, item_id);
                                        }
                                        self.sync_move_targets_from_select_shape();
                                    }
                                    PathsTabAction::ToggleVisibility {
                                        layer_id: vlid,
                                        item_id,
                                    } => {
                                        if let Some(doc) = state.active_document() {
                                            let before = self.snapshot_vector_items(vlid);
                                            let mut after = before.clone();
                                            if let Some(it) =
                                                after.iter_mut().find(|x| x.id == item_id)
                                            {
                                                it.visible = !it.visible;
                                                self.vector_layers.insert(vlid, after.clone());
                                                self.rerender_vector_layer(doc, vlid, None, None);
                                                self.push_history(HistoryTransaction {
                                                    doc_id: doc.id,
                                                    label: "Toggle Path Visibility".to_owned(),
                                                    deltas: vec![UndoDelta::VectorLayerPatch {
                                                        doc_id: doc.id,
                                                        layer_id: vlid,
                                                        before,
                                                        after,
                                                    }],
                                                });
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        }
                                    }
                                    PathsTabAction::ToggleLock {
                                        layer_id: vlid,
                                        item_id,
                                    } => {
                                        if let Some(doc) = state.active_document() {
                                            let before = self.snapshot_vector_items(vlid);
                                            let mut after = before.clone();
                                            if let Some(it) =
                                                after.iter_mut().find(|x| x.id == item_id)
                                            {
                                                it.locked = !it.locked;
                                                self.vector_layers.insert(vlid, after.clone());
                                                self.push_history(HistoryTransaction {
                                                    doc_id: doc.id,
                                                    label: "Toggle Path Lock".to_owned(),
                                                    deltas: vec![UndoDelta::VectorLayerPatch {
                                                        doc_id: doc.id,
                                                        layer_id: vlid,
                                                        before,
                                                        after,
                                                    }],
                                                });
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        }
                                    }
                                    PathsTabAction::FillPath(target) => {
                                        let st = select_target(self, target);
                                        self.fill_active_path(&st);
                                    }
                                    PathsTabAction::StrokePathBrush(target) => {
                                        let st = select_target(self, target);
                                        self.stroke_active_path(&st, true, false);
                                    }
                                    PathsTabAction::StrokePathPressure(target) => {
                                        let st = select_target(self, target);
                                        self.stroke_active_path(&st, true, true);
                                    }
                                    PathsTabAction::PathToSelection(target) => {
                                        let st = select_target(self, target);
                                        self.path_to_selection(&st);
                                    }
                                    PathsTabAction::SelectionToPath => {
                                        self.selection_to_path(state);
                                    }
                                    PathsTabAction::NewVectorLayer => {
                                        self.dispatch(AppCommand::AddLayerOfKind {
                                            kind: LayerNodeKind::Vector,
                                            name: None,
                                            parent_id: None,
                                        });
                                    }
                                    PathsTabAction::DuplicatePath(target) => {
                                        let st = select_target(self, target);
                                        self.duplicate_active_vector_paths(&st);
                                    }
                                    PathsTabAction::DeletePath(target) => {
                                        let st = select_target(self, target);
                                        self.delete_active_vector_paths(&st);
                                    }
                                }
                            }
                        }
                    },
                );

                // =================================================================
                // Section 3 (Bottom, Collapsed by default): Properties | Info | History
                // =================================================================
                let bottom_props = BottomPanelProps {
                    active_doc: state.active_document().map(|doc| BottomDocInfo {
                        title: &doc.title,
                        width: doc.width,
                        height: doc.height,
                        dpi: doc.dpi,
                        color_space_tag: doc.color_space_tag(),
                        color_profile_label: doc.color_profile.label(),
                        estimated_layer_bytes: doc.estimated_layer_bytes(),
                    }),
                    fg_color: state.fg_color,
                    bg_color: state.bg_color,
                    cursor_pos: cursor_pos.map(|p| [p.x, p.y]),
                    history_entries: &state.history_entries,
                    show_titles,
                };
                let measured_bottom_h = render_studio_bottom_panel(
                    ui,
                    &bottom_props,
                    &mut bottom_tab,
                    &mut bottom_collapsed,
                    s,
                );
                if prev_bottom_h.is_none_or(|prev| (prev - measured_bottom_h).abs() > 1.0) {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(bottom_h_id, measured_bottom_h));
                    ui.ctx().request_repaint();
                }
            });

        self.color_panel_tab = color_tab;
        self.color_panel_collapsed = color_collapsed;
        self.color_panel_view = color_view;
        self.layers_group_tab = layers_tab;
        self.layers_panel_collapsed = layers_collapsed;
        self.bottom_panel_tab = bottom_tab;
        self.bottom_panel_collapsed = bottom_collapsed;
        let is_mask_drag = ui.input(|input| input.pointer.primary_down());
        for cmd in pending_cmds {
            if let AppCommand::SetLayerMaskEffect { id, effect } = cmd
                && let Some(doc) = state.active_document()
                && let Some(layer) = doc.layers.iter().find(|layer| layer.id == id)
                && let Some(before) = layer
                    .mask_effect
                    .or_else(|| painter_protocol::LayerMaskEffect::for_kind(layer.kind))
                && before != effect
            {
                if self.dragging_mask_effect == Some(id)
                    && let Some(tx) = self.undo_stack.last_mut().filter(|tx| tx.doc_id == doc.id)
                    && let [
                        UndoDelta::LayerMaskEffect {
                            layer_id, after, ..
                        },
                    ] = tx.deltas.as_mut_slice()
                    && *layer_id == id
                {
                    *after = effect;
                } else {
                    self.push_history(HistoryTransaction {
                        doc_id: doc.id,
                        label: "Edit Layer Mask".into(),
                        deltas: vec![UndoDelta::LayerMaskEffect {
                            layer_id: id,
                            before,
                            after: effect,
                        }],
                    });
                }
                self.dragging_mask_effect = is_mask_drag.then_some(id);
            }
            self.dispatch(cmd);
        }
        if !is_mask_drag {
            self.dragging_mask_effect = None;
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.layers_drag_payload = None;
        }
        if let Some((lid, new_parent_id, insert_before_id, insert_at_bottom)) = pending_reparent
            && let Some(doc) = state.active_document()
        {
            self.reparent_layer_with_undo(
                doc,
                lid,
                new_parent_id,
                insert_before_id,
                insert_at_bottom,
            );
        }
        if let Some((src_lid, item_ids, dst_lid, insert_at)) = pending_vector_move
            && let Some(doc) = state.active_document()
        {
            self.move_vector_objects_to_layer(doc, src_lid, &item_ids, dst_lid, insert_at);
        }
        if let Some(lid) = duplicate_layer_id {
            self.duplicate_layer_with_pixels(lid);
        }
        if let Some(lid) = merge_down_layer_id {
            self.merge_layer_down_with_pixels(state, lid);
        }
        if let Some(lid) = rasterize_layer_id {
            let latest = self.host.core.latest_snapshot();
            if let Some(doc) = latest.active_document()
                && let Some(target) = doc.layers.iter().find(|l| l.id == lid)
            {
                if target.kind == LayerNodeKind::Vector {
                    self.rasterize_layer(doc, s.menu_rasterize_layer);
                } else if !target.kind.is_raster_paintable()
                    && !target.kind.is_mask()
                    && is_layer_effectively_visible(&doc.layers, target)
                    && !Self::is_layer_effectively_locked_in(&doc.layers, target)
                {
                    self.rasterize_non_vector_layer(doc, target, s.menu_rasterize_layer);
                }
            }
        }
        if let Some(lid) = rasterize_text_layer_id {
            let latest = self.host.core.latest_snapshot();
            if let Some(doc) = latest.active_document()
                && doc.active_layer_id == lid
            {
                if self.selected_text_items_on_active_layer(doc).is_none() {
                    self.select_shape_tool.clear();
                }
                self.rasterize_selected_text_objects(doc, s.menu_rasterize_text);
            }
        }
        if merge_visible_req {
            let latest = self.host.core.latest_snapshot();
            self.merge_visible_layers(&latest);
        }
        if flatten_image_req {
            let latest = self.host.core.latest_snapshot();
            if let Some(doc) = latest.active_document() {
                self.flatten_image(doc, s.menu_flatten_image, s.flattened_layer);
            }
        }
        if let Some(lid) = crop_layer_to_canvas_id {
            self.crop_layer_to_canvas(state, lid, s.menu_crop_layer_to_canvas);
        }
        if clear_layer_req {
            let latest = self.host.core.latest_snapshot();
            self.clear_active_layer_pixels(&latest, s);
        }
        if let Some((lid, op)) = select_layer_alpha_req {
            self.select_from_layer_alpha(state, lid, op);
        }
        if let Some(target) = open_picker_target {
            self.open_color_picker(target, state);
        }
        if clone_bg_to_layer && state.active_document().is_some() {
            self.dispatch(AppCommand::CloneBackgroundToLayer);
            let next_state = self.host.core.latest_snapshot();
            self.sync_layer_buffers_from_core(&next_state);
        }

        if let Some(new_w) = resized {
            self.dispatch(AppCommand::SetRightSidebarWidth {
                width: new_w.round() as u16,
            });
        }
    }

    pub(super) fn render_status_bar(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        s: &Strings,
        desktop_label: &str,
        effective_scale: f32,
    ) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let channel_chip = self
            .is_channel_view_filtered()
            .then(|| format!("{}: {}", s.chan_viewing, self.channel_view_summary()));
        let color_tag = state
            .active_document()
            .map(DocumentTab::color_space_tag)
            .unwrap_or_default();
        let active_doc = state.active_document().map(|doc| {
            let (view_zoom, view_angle, view_mirrored) = self
                .views_by_doc
                .get(&doc.id)
                .map(|v| (v.view_zoom_pct(ppp), v.angle_deg, v.mirrored_x))
                .unwrap_or((doc.zoom_pct as f64, 0.0, false));
            StatusBarDocProps {
                width: doc.width,
                height: doc.height,
                dpi: doc.dpi,
                color_space_tag: &color_tag,
                view_zoom_pct: view_zoom,
                view_angle_deg: view_angle,
                view_mirrored,
                has_active_selection: self.has_active_selection(doc.id),
            }
        });
        let props = StatusBarProps {
            active_doc,
            channel_filter_chip: channel_chip,
            cursor_canvas_pos: self.cursor_canvas_pos.map(|p| [p.x, p.y]),
            quick_mask: state.quick_mask,
            show_selection_edges: self.show_selection_edges,
            status_notice: self.status_notice.as_deref(),
            desktop_label,
            effective_scale,
            is_dev: self.is_dev,
        };
        let intents = render_studio_status_bar(ui, &props, s);
        for intent in intents {
            match intent {
                UiIntent::SetZoomPct(pct) => self.set_active_zoom_pct(&ctx, state, pct),
                UiIntent::ZoomFit => self.fit_active_doc(&ctx, state),
                UiIntent::ResetChannelView => self.reset_channel_view(),
                _ => {}
            }
        }
    }

    fn apply_vector_child_edit(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        before: Vec<VectorShapeItem>,
        after: Vec<VectorShapeItem>,
    ) {
        let editable: Vec<_> = after
            .iter()
            .filter(|item| item.is_editable())
            .map(|item| item.id)
            .collect();
        let prev_active = self.select_shape_tool.active_layer_id;
        self.select_shape_tool.active_layer_id = Some(layer_id);
        self.select_shape_tool.prune(&editable);
        self.select_shape_tool.active_layer_id = prev_active;
        self.select_shape_tool.sync_legacy_ids();
        self.move_tool.selected_targets.retain(|target| {
            !matches!(
                *target,
                MoveTarget::VectorObject {
                    layer_id: lid,
                    item_id
                } if lid == layer_id && !editable.contains(&item_id)
            )
        });
        self.move_tool.sync_layer_ids_from_targets();
        self.commit_vector_items(
            doc,
            layer_id,
            after,
            Some(before),
            Some("Edit Vector Shape"),
        );
    }
}

fn map_to_ui_blend(mode: BlendMode) -> painter_ui_components::sidebar::UiLayerBlendMode {
    use painter_ui_components::sidebar::UiLayerBlendMode as U;
    match mode {
        BlendMode::Normal => U::Normal,
        BlendMode::Darken => U::Darken,
        BlendMode::Multiply => U::Multiply,
        BlendMode::ColorBurn => U::ColorBurn,
        BlendMode::LinearBurn => U::LinearBurn,
        BlendMode::Lighten => U::Lighten,
        BlendMode::Screen => U::Screen,
        BlendMode::ColorDodge => U::ColorDodge,
        BlendMode::LinearDodge => U::LinearDodge,
        BlendMode::Overlay => U::Overlay,
        BlendMode::SoftLight => U::SoftLight,
        BlendMode::HardLight => U::HardLight,
        BlendMode::Difference => U::Difference,
        BlendMode::Exclusion => U::Exclusion,
        BlendMode::Hue => U::Hue,
        BlendMode::Saturation => U::Saturation,
        BlendMode::Color => U::Color,
        BlendMode::Luminosity => U::Luminosity,
    }
}

fn map_from_ui_blend(mode: painter_ui_components::sidebar::UiLayerBlendMode) -> BlendMode {
    use painter_ui_components::sidebar::UiLayerBlendMode as U;
    match mode {
        U::Normal => BlendMode::Normal,
        U::Darken => BlendMode::Darken,
        U::Multiply => BlendMode::Multiply,
        U::ColorBurn => BlendMode::ColorBurn,
        U::LinearBurn => BlendMode::LinearBurn,
        U::Lighten => BlendMode::Lighten,
        U::Screen => BlendMode::Screen,
        U::ColorDodge => BlendMode::ColorDodge,
        U::LinearDodge => BlendMode::LinearDodge,
        U::Overlay => BlendMode::Overlay,
        U::SoftLight => BlendMode::SoftLight,
        U::HardLight => BlendMode::HardLight,
        U::Difference => BlendMode::Difference,
        U::Exclusion => BlendMode::Exclusion,
        U::Hue => BlendMode::Hue,
        U::Saturation => BlendMode::Saturation,
        U::Color => BlendMode::Color,
        U::Luminosity => BlendMode::Luminosity,
    }
}

fn map_to_ui_kind(kind: LayerNodeKind) -> painter_ui_components::sidebar::UiLayerNodeKind {
    use painter_ui_components::sidebar::UiLayerNodeKind as U;
    match kind {
        LayerNodeKind::Paint => U::Paint,
        LayerNodeKind::Vector => U::Vector,
        LayerNodeKind::Group => U::Group,
        LayerNodeKind::Fill => U::Fill,
        LayerNodeKind::Clone => U::Clone,
        LayerNodeKind::Filter => U::Filter,
        LayerNodeKind::File => U::File,
        LayerNodeKind::TransparencyMask => U::TransparencyMask,
        LayerNodeKind::FilterMask => U::FilterMask,
        LayerNodeKind::TransformMask => U::TransformMask,
        LayerNodeKind::SelectionMask => U::SelectionMask,
    }
}

fn map_from_ui_kind(kind: painter_ui_components::sidebar::UiLayerNodeKind) -> LayerNodeKind {
    use painter_ui_components::sidebar::UiLayerNodeKind as U;
    match kind {
        U::Paint => LayerNodeKind::Paint,
        U::Vector => LayerNodeKind::Vector,
        U::Group => LayerNodeKind::Group,
        U::Fill => LayerNodeKind::Fill,
        U::Clone => LayerNodeKind::Clone,
        U::Filter => LayerNodeKind::Filter,
        U::File => LayerNodeKind::File,
        U::TransparencyMask => LayerNodeKind::TransparencyMask,
        U::FilterMask => LayerNodeKind::FilterMask,
        U::TransformMask => LayerNodeKind::TransformMask,
        U::SelectionMask => LayerNodeKind::SelectionMask,
    }
}

fn map_to_ui_color_label(
    label: LayerColorLabel,
) -> painter_ui_components::sidebar::UiLayerColorLabel {
    use painter_ui_components::sidebar::UiLayerColorLabel as U;
    match label {
        LayerColorLabel::None => U::None,
        LayerColorLabel::Blue => U::Blue,
        LayerColorLabel::Green => U::Green,
        LayerColorLabel::Yellow => U::Yellow,
        LayerColorLabel::Orange => U::Orange,
        LayerColorLabel::Brown => U::Brown,
        LayerColorLabel::Red => U::Red,
        LayerColorLabel::Purple => U::Purple,
        LayerColorLabel::Gray => U::Gray,
    }
}

fn map_from_ui_color_label(
    label: painter_ui_components::sidebar::UiLayerColorLabel,
) -> LayerColorLabel {
    use painter_ui_components::sidebar::UiLayerColorLabel as U;
    match label {
        U::None => LayerColorLabel::None,
        U::Blue => LayerColorLabel::Blue,
        U::Green => LayerColorLabel::Green,
        U::Yellow => LayerColorLabel::Yellow,
        U::Orange => LayerColorLabel::Orange,
        U::Brown => LayerColorLabel::Brown,
        U::Red => LayerColorLabel::Red,
        U::Purple => LayerColorLabel::Purple,
        U::Gray => LayerColorLabel::Gray,
    }
}

fn map_to_ui_mask_effect(
    effect: painter_protocol::LayerMaskEffect,
) -> painter_ui_components::sidebar::UiLayerMaskEffect {
    use painter_protocol::LayerMaskEffect as P;
    use painter_ui_components::sidebar::UiLayerMaskEffect as U;
    match effect {
        P::GaussianBlur { radius } => U::GaussianBlur { radius },
        P::Transform {
            x,
            y,
            scale_pct,
            rotation_deg,
        } => U::Transform {
            x,
            y,
            scale_pct,
            rotation_deg,
        },
    }
}

fn map_from_ui_mask_effect(
    effect: painter_ui_components::sidebar::UiLayerMaskEffect,
) -> painter_protocol::LayerMaskEffect {
    use painter_protocol::LayerMaskEffect as P;
    use painter_ui_components::sidebar::UiLayerMaskEffect as U;
    match effect {
        U::GaussianBlur { radius } => P::GaussianBlur { radius },
        U::Transform {
            x,
            y,
            scale_pct,
            rotation_deg,
        } => P::Transform {
            x,
            y,
            scale_pct,
            rotation_deg,
        },
    }
}

impl PainterGuiApp {
    fn rasterize_non_vector_layer(&mut self, doc: &DocumentTab, target: &LayerItem, label: &str) {
        let subtree_ids = painter_protocol::layer_subtree_ids(&doc.layers, target.id);
        let mut temp_vector_pixels: HashMap<u64, Vec<u8>> = HashMap::new();
        let mut subset_layers: Vec<LayerItem> = Vec::with_capacity(subtree_ids.len());
        for layer in &doc.layers {
            if !subtree_ids.contains(&layer.id) {
                continue;
            }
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
            let mut copy = layer.clone();
            if copy.id == target.id {
                copy.parent_id = None;
                copy.visible = true;
                copy.opacity_pct = 100;
                copy.fill_pct = 100;
                copy.blend_mode = BlendMode::Normal;
                copy.inherit_alpha = false;
            }
            subset_layers.push(copy);
        }
        let clone_sources: HashMap<u64, u64> = subset_layers
            .iter()
            .filter_map(|l| {
                (l.kind == LayerNodeKind::Clone)
                    .then_some((l.id, l.clone_source_id.unwrap_or(l.id)))
            })
            .collect();
        let pixels = painter_core::engine::layer_effects::composite_with_layer_effects(
            doc.width,
            doc.height,
            &subset_layers,
            |id| {
                if let Some(vec_rgba) = temp_vector_pixels.get(&id) {
                    return Some(vec_rgba.as_slice());
                }
                let src_id = clone_sources.get(&id).copied().unwrap_or(id);
                self.layer_pixels
                    .get(&src_id)
                    .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                    .map(|(_, _, pixels)| pixels.as_slice())
            },
        );
        let mut raster_layer = LayerItem::new_of_kind(
            target.id,
            LayerNodeKind::Paint,
            &target.name,
            target.parent_id,
        );
        raster_layer.visible = target.visible;
        raster_layer.opacity_pct = target.opacity_pct;
        raster_layer.fill_pct = target.fill_pct;
        raster_layer.blend_mode = target.blend_mode;
        raster_layer.inherit_alpha = target.inherit_alpha;
        raster_layer.color_label = target.color_label;
        raster_layer.style = target.style.clone();

        let mut new_layers: Vec<LayerItem> = Vec::with_capacity(doc.layers.len());
        for layer in &doc.layers {
            if layer.id == target.id {
                new_layers.push(raster_layer.clone());
            } else if !subtree_ids.contains(&layer.id) {
                new_layers.push(layer.clone());
            }
        }
        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: new_layers,
            active_layer_id: target.id,
            content: vec![AddedLayerContent {
                layer: raster_layer,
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

    fn group_subtree_thumb_rev(&self, doc: &DocumentTab, root_id: u64) -> u64 {
        let mut sub_ids = std::collections::HashSet::from([root_id]);
        loop {
            let prev = sub_ids.len();
            for l in &doc.layers {
                if let Some(pid) = l.parent_id
                    && sub_ids.contains(&pid)
                {
                    sub_ids.insert(l.id);
                }
            }
            if sub_ids.len() == prev {
                break;
            }
        }
        let mut acc = 0u64;
        for l in &doc.layers {
            if sub_ids.contains(&l.id) {
                let r = self
                    .layer_thumb_local_revs
                    .get(&l.clone_source_id.unwrap_or(l.id))
                    .copied()
                    .unwrap_or(0);
                acc = acc.wrapping_mul(1_099_511_628_211) ^ r ^ l.id;
            }
        }
        acc
    }

    fn sync_layer_thumbnail_textures(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
        visible_indices_depths: &[(usize, usize)],
    ) {
        let doc_full_rev = self
            .doc_thumb_full_revisions
            .get(&doc.id)
            .copied()
            .unwrap_or(0);
        let style_key = Self::doc_style_key(doc);
        for &(idx, _depth) in visible_indices_depths {
            let Some(layer) = doc.layers.get(idx) else {
                continue;
            };
            let local_rev = if layer.kind.is_group() {
                self.group_subtree_thumb_rev(doc, layer.id)
            } else {
                self.layer_thumb_local_revs
                    .get(&layer.clone_source_id.unwrap_or(layer.id))
                    .copied()
                    .unwrap_or(0)
            };
            let style_rev = if layer.kind.is_group()
                || layer.kind == LayerNodeKind::Fill
                || layer.kind == LayerNodeKind::Clone
            {
                style_key
            } else {
                0
            };
            let cache_key = (doc_full_rev, style_rev, local_rev, doc.width, doc.height);
            if self
                .layer_thumb_textures
                .get(&layer.id)
                .is_some_and(|c| c.key == cache_key)
            {
                continue;
            }
            let Ok((tw, th, rgba)) =
                painter_core::render_layer_thumbnail_with(doc, layer.id, 48, |id| {
                    self.layer_pixels
                        .get(&id)
                        .map(|(w, h, buf)| (*w, *h, buf.as_slice()))
                })
            else {
                continue;
            };
            if tw == 0 || th == 0 || rgba.len() != (tw as usize) * (th as usize) * 4 {
                continue;
            }
            let img = ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &rgba);
            if let Some(entry) = self.layer_thumb_textures.get_mut(&layer.id) {
                entry.texture.set(img, egui::TextureOptions::LINEAR);
                entry.key = cache_key;
                entry.dims = [tw, th];
            } else {
                let texture = ctx.load_texture(
                    format!("layer-thumb-{}", layer.id),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                self.layer_thumb_textures.insert(
                    layer.id,
                    CachedLayerThumb {
                        key: cache_key,
                        dims: [tw, th],
                        texture,
                    },
                );
            }
        }
    }
}
