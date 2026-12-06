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
        let mut crop_layer_to_canvas_id: Option<u64> = None;
        let mut clear_layer_req = false;
        let mut select_layer_alpha_req: Option<(u64, SelectionOp)> = None;
        let mut open_picker_target: Option<ColorPickTarget> = None;
        let cursor_pos = self.cursor_canvas_pos;

        let resized = dock_sidebar_right(
            ui,
            state.right_sidebar_width as f32,
            232.0,
            520.0,
            |ui| {
                // =================================================================
                // Section 1 (Top, Expanded): Color | Swatches  (Patchy clone)
                // =================================================================
                let color_tabs = [
                    PanelTabSpec {
                        id: "color",
                        label: s.panel_color,
                        icon: PainterIcon::Palette,
                    },
                    PanelTabSpec {
                        id: "swatches",
                        label: s.panel_swatches,
                        icon: PainterIcon::Grid,
                    },
                ];
                let cur_color_tab = color_tab;
                let cur_color_view = color_view;
                let mut add_fg_swatch = false;
                dock_panel_with_header_action(
                    ui,
                    "panel_color_group",
                    &color_tabs,
                    &mut color_tab,
                    &mut color_collapsed,
                    show_titles,
                    |ui| {
                        if cur_color_tab == 0 {
                            let gear_resp = sharp_icon_button(
                                ui,
                                PainterIcon::Settings,
                                Vec2::splat(22.0),
                                false,
                                s.panel_color,
                            );
                            egui::Popup::menu(&gear_resp)
                                .frame(sharp_popup_frame(ui.ctx()))
                                .show(|ui| {
                                    ui.set_width(164.0);
                                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                                    for (mode, lbl) in [
                                        (ColorPanelView::HueCube, s.color_view_cube),
                                        (ColorPanelView::RgbSliders, s.color_view_rgb),
                                        (ColorPanelView::HsbSliders, s.color_view_hsb),
                                        (ColorPanelView::CmykSliders, s.color_view_cmyk),
                                    ] {
                                        if sharp_menu_selectable_item(ui, lbl, color_view == mode) {
                                            color_view = mode;
                                            ui.close();
                                        }
                                    }
                                });
                        } else if sharp_icon_button(
                            ui,
                            PainterIcon::Plus,
                            Vec2::splat(22.0),
                            false,
                            s.swatch_add_fg,
                        )
                        .clicked()
                        {
                            add_fg_swatch = true;
                        }
                    },
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            // Patchy ColorDockPanel: Left 42×44 Color Well + Right compact picker/sliders
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.push_id("color_panel_well", |ui| {
                                    let well = fg_bg_swatch_pair(
                                        ui,
                                        "color_panel_well",
                                        state.fg_color,
                                        state.bg_color,
                                        false,
                                        s.fg_swatch_tip,
                                        s.bg_swatch_tip,
                                        s.fg_bg_swap,
                                        s.fg_bg_reset,
                                    );
                                    if well.clicked_fg {
                                        open_picker_target = Some(ColorPickTarget::Foreground);
                                    } else if well.clicked_bg {
                                        open_picker_target = Some(ColorPickTarget::Background);
                                    } else if well.swapped {
                                        pending_cmds.push(AppCommand::SwapColors);
                                    } else if well.reset {
                                        pending_cmds.push(AppCommand::ResetColors);
                                    }
                                });

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    match cur_color_view {
                                        ColorPanelView::HueCube => {
                                            if let Some(pick) =
                                                color_cube_picker(ui, state.fg_color, 86.0)
                                            {
                                                match pick.target {
                                                    ColorPickTarget::Foreground => pending_cmds
                                                        .push(AppCommand::SetForegroundColor {
                                                            rgb: pick.rgb,
                                                        }),
                                                    ColorPickTarget::Background => pending_cmds
                                                        .push(AppCommand::SetBackgroundColor {
                                                            rgb: pick.rgb,
                                                        }),
                                                }
                                            }
                                        }
                                        ColorPanelView::RgbSliders => {
                                            let mut r = state.fg_color[0] as f32;
                                            let mut g = state.fg_color[1] as f32;
                                            let mut b = state.fg_color[2] as f32;
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "R",
                                                &mut r,
                                                255.0,
                                                "",
                                                Color32::from_rgb(0, g as u8, b as u8),
                                                Color32::from_rgb(255, g as u8, b as u8),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "G",
                                                &mut g,
                                                255.0,
                                                "",
                                                Color32::from_rgb(r as u8, 0, b as u8),
                                                Color32::from_rgb(r as u8, 255, b as u8),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "B",
                                                &mut b,
                                                255.0,
                                                "",
                                                Color32::from_rgb(r as u8, g as u8, 0),
                                                Color32::from_rgb(r as u8, g as u8, 255),
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetForegroundColor {
                                                    rgb: [r as u8, g as u8, b as u8],
                                                });
                                            }
                                        }
                                        ColorPanelView::HsbSliders => {
                                            let (h, sat, val) = rgb_to_hsv(state.fg_color);
                                            let mut h_deg = (h * 360.0).round();
                                            let mut s_pct = (sat * 100.0).round();
                                            let mut b_pct = (val * 100.0).round();
                                            let pure = hsv_to_rgb(h, 1.0, 1.0);
                                            let gray = hsv_to_rgb(h, 0.0, val);
                                            let full_s = hsv_to_rgb(h, 1.0, val);
                                            let full_v = hsv_to_rgb(h, sat, 1.0);
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "H",
                                                &mut h_deg,
                                                359.0,
                                                "°",
                                                Color32::from_rgb(255, 48, 48),
                                                Color32::from_rgb(pure[0], pure[1], pure[2]),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "S",
                                                &mut s_pct,
                                                100.0,
                                                "%",
                                                Color32::from_rgb(gray[0], gray[1], gray[2]),
                                                Color32::from_rgb(full_s[0], full_s[1], full_s[2]),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "B",
                                                &mut b_pct,
                                                100.0,
                                                "%",
                                                Color32::BLACK,
                                                Color32::from_rgb(full_v[0], full_v[1], full_v[2]),
                                            );
                                            if ch {
                                                let rgb = hsv_to_rgb(
                                                    (h_deg / 360.0).clamp(0.0, 1.0),
                                                    (s_pct / 100.0).clamp(0.0, 1.0),
                                                    (b_pct / 100.0).clamp(0.0, 1.0),
                                                );
                                                pending_cmds
                                                    .push(AppCommand::SetForegroundColor { rgb });
                                            }
                                        }
                                        ColorPanelView::CmykSliders => {
                                            let [mut c, mut m, mut y, mut k] =
                                                rgb_to_cmyk(state.fg_color);
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "C",
                                                &mut c,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(0, 180, 230),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "M",
                                                &mut m,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(230, 0, 140),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "Y",
                                                &mut y,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(245, 220, 0),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "K",
                                                &mut k,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::BLACK,
                                            );
                                            if ch {
                                                let rgb = cmyk_to_rgb(c, m, y, k);
                                                pending_cmds
                                                    .push(AppCommand::SetForegroundColor { rgb });
                                            }
                                        }
                                    }
                                });
                            });

                            // Compact Hex + RGB readout bar
                            ui.add_space(4.0);
                            let row_w = ui.available_width();
                            let hex_w = 62.0;
                            let rgb_w = ((row_w - 14.0 - hex_w - 16.0) / 3.0).clamp(36.0, 58.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label("#");
                                let resp = sharp_text_input(
                                    ui,
                                    &mut self.hex_input,
                                    "RRGGBB",
                                    Vec2::new(hex_w, 22.0),
                                );
                                if resp.changed()
                                    && let Some(parsed) = parse_hex_rgb(&self.hex_input)
                                {
                                    pending_cmds
                                        .push(AppCommand::SetForegroundColor { rgb: parsed });
                                }
                                let mut r = state.fg_color[0] as f32;
                                let mut g = state.fg_color[1] as f32;
                                let mut b = state.fg_color[2] as f32;
                                let mut ch = false;
                                ch |= sharp_scrubber(ui, "R", &mut r, 0.0..=255.0, "", rgb_w);
                                ch |= sharp_scrubber(ui, "G", &mut g, 0.0..=255.0, "", rgb_w);
                                ch |= sharp_scrubber(ui, "B", &mut b, 0.0..=255.0, "", rgb_w);
                                if ch {
                                    pending_cmds.push(AppCommand::SetForegroundColor {
                                        rgb: [r as u8, g as u8, b as u8],
                                    });
                                }
                            });
                        }
                        _ => {
                            // Swatches: LMB sets FG, RMB or Alt+LMB sets BG
                            let p = sharp_palette(ui.ctx());
                            let avail_w = ui.available_width().max(20.0);
                            let cell = 20.0;
                            let gap = 2.0;
                            let cols = ((avail_w + gap) / (cell + gap)).floor().max(1.0) as usize;
                            let alt_down = ui.ctx().input(|i| i.modifiers.alt);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                                for row in self.custom_swatches.chunks(cols) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::splat(gap);
                                        for &rgb in row {
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::splat(cell),
                                                Sense::click(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                CornerRadius::ZERO,
                                                Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                            );
                                            let is_fg = rgb == state.fg_color;
                                            let is_bg = rgb == state.bg_color;
                                            let stroke_col = if is_fg || resp.hovered() {
                                                p.accent
                                            } else if is_bg {
                                                p.text_primary
                                            } else {
                                                p.border_strong
                                            };
                                            ui.painter().rect_stroke(
                                                rect,
                                                CornerRadius::ZERO,
                                                Stroke::new(
                                                    if is_fg { 1.5 } else { 1.0 },
                                                    stroke_col,
                                                ),
                                                StrokeKind::Inside,
                                            );
                                            if resp.secondary_clicked()
                                                || (resp.clicked() && alt_down)
                                            {
                                                pending_cmds
                                                    .push(AppCommand::SetBackgroundColor { rgb });
                                            } else if resp.clicked() {
                                                pending_cmds
                                                    .push(AppCommand::SetForegroundColor { rgb });
                                            }
                                        }
                                    });
                                }
                            });
                        }
                    },
                );
                if add_fg_swatch && !self.custom_swatches.contains(&state.fg_color) {
                    self.custom_swatches.push(state.fg_color);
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
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            sharp_text_input(
                                ui,
                                &mut self.layer_filter,
                                s.layer_filter_hint,
                                Vec2::new(ui.available_width(), 22.0),
                            );
                            ui.add_space(4.0);

                            if let Some(doc) = state.active_document() {
                                if let Some(active_layer) =
                                    doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                                    && !self.render_selected_shape_controls(
                                        ui,
                                        state.active_tool,
                                        doc,
                                        active_layer,
                                        s,
                                    )
                                {
                                    let mut blend = active_layer.blend_mode;
                                    let mut opacity = active_layer.opacity_pct as f32;
                                    let mut fill = active_layer.fill_pct as f32;
                                    let lid = active_layer.id;
                                    let row_w = ui.available_width();
                                    let blend_w = (row_w * 0.36).clamp(72.0, 108.0);
                                    let rem_w = (row_w - blend_w - 8.0).max(80.0);
                                    let op_w = (rem_w * 0.54).floor();
                                    let fill_w = (rem_w - op_w - 4.0).floor().max(36.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let modes = BlendMode::ALL.map(|mode| (mode, mode.label()));
                                        if sharp_dropdown_tipped(
                                            ui,
                                            "layer_blend_mode",
                                            &mut blend,
                                            &modes,
                                            blend_w,
                                            s.layer_blend_mode,
                                        ) {
                                            pending_cmds.push(AppCommand::SetLayerBlendMode {
                                                id: lid,
                                                blend_mode: blend,
                                            });
                                        }
                                        if sharp_value_toggle_button(
                                            ui,
                                            if op_w >= 82.0 { s.layer_opacity } else { "Op" },
                                            opacity,
                                            0.0..=100.0,
                                            "%",
                                            self.layer_slider_drawer == LayerSliderDrawer::Opacity,
                                            op_w,
                                        ) {
                                            self.layer_slider_drawer = if self.layer_slider_drawer
                                                == LayerSliderDrawer::Opacity
                                            {
                                                LayerSliderDrawer::None
                                            } else {
                                                LayerSliderDrawer::Opacity
                                            };
                                        }
                                        if sharp_value_toggle_button(
                                            ui,
                                            if fill_w >= 68.0 { s.layer_fill } else { "Fl" },
                                            fill,
                                            0.0..=100.0,
                                            "%",
                                            self.layer_slider_drawer == LayerSliderDrawer::Fill,
                                            fill_w,
                                        ) {
                                            self.layer_slider_drawer = if self.layer_slider_drawer
                                                == LayerSliderDrawer::Fill
                                            {
                                                LayerSliderDrawer::None
                                            } else {
                                                LayerSliderDrawer::Fill
                                            };
                                        }
                                    });
                                    ui.add_space(4.0);

                                    // Inline slider + numeric input row (no floating popover)
                                    match self.layer_slider_drawer {
                                        LayerSliderDrawer::Opacity => {
                                            let (ch, close) = sharp_inline_slider_row(
                                                ui,
                                                "layer_opacity_inline",
                                                &mut opacity,
                                                0.0..=100.0,
                                                "%",
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetLayerOpacity {
                                                    id: lid,
                                                    opacity_pct: opacity.round() as u8,
                                                });
                                            }
                                            if close {
                                                self.layer_slider_drawer = LayerSliderDrawer::None;
                                            }
                                            ui.add_space(4.0);
                                        }
                                        LayerSliderDrawer::Fill => {
                                            let (ch, close) = sharp_inline_slider_row(
                                                ui,
                                                "layer_fill_inline",
                                                &mut fill,
                                                0.0..=100.0,
                                                "%",
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetLayerFill {
                                                    id: lid,
                                                    fill_pct: fill.round() as u8,
                                                });
                                            }
                                            if close {
                                                self.layer_slider_drawer = LayerSliderDrawer::None;
                                            }
                                            ui.add_space(4.0);
                                        }
                                        LayerSliderDrawer::None => {}
                                    }
                                }

                                if let Some(layer) = doc
                                    .layers
                                    .iter()
                                    .find(|layer| layer.id == doc.active_layer_id)
                                    && let Some(effect) = layer.mask_effect.or_else(|| {
                                        painter_protocol::LayerMaskEffect::for_kind(layer.kind)
                                    })
                                {
                                    use painter_protocol::LayerMaskEffect;
                                    use painter_ui_components::chrome::{
                                        MaskEffectControls, layer_mask_controls,
                                    };
                                    let mut values = match effect {
                                        LayerMaskEffect::GaussianBlur { radius } => {
                                            MaskEffectControls::Blur {
                                                radius: f32::from(radius),
                                            }
                                        }
                                        LayerMaskEffect::Transform {
                                            x,
                                            y,
                                            scale_pct,
                                            rotation_deg,
                                        } => MaskEffectControls::Transform {
                                            values: [
                                                x as f32,
                                                y as f32,
                                                f32::from(scale_pct),
                                                f32::from(rotation_deg),
                                            ],
                                            max_offset: [doc.width as f32, doc.height as f32],
                                        },
                                    };
                                    if ui
                                        .add_enabled_ui(!layer.locked, |ui| {
                                            layer_mask_controls(ui, &mut values, s)
                                        })
                                        .inner
                                    {
                                        let effect = match values {
                                            MaskEffectControls::Blur { radius } => {
                                                LayerMaskEffect::GaussianBlur {
                                                    radius: radius.round() as u16,
                                                }
                                            }
                                            MaskEffectControls::Transform {
                                                values: [x, y, scale, rotation],
                                                ..
                                            } => LayerMaskEffect::Transform {
                                                x: x.round() as i32,
                                                y: y.round() as i32,
                                                scale_pct: scale.round() as u16,
                                                rotation_deg: rotation.round() as i16,
                                            },
                                        };
                                        pending_cmds.push(AppCommand::SetLayerMaskEffect {
                                            id: layer.id,
                                            effect,
                                        });
                                    }
                                    ui.add_space(4.0);
                                }

                                let bg_row_h = 30.0;
                                let bottom_fixed_h = bg_row_h + toolbar_h;
                                let list_max_h = (ui.available_height() - bottom_fixed_h).max(36.0);
                                let q = self.layer_filter.trim().to_ascii_lowercase();
                                let visible_tree = compute_visible_layer_tree(&doc.layers);
                                egui::ScrollArea::vertical()
                                    .id_salt("layers_list_scroll")
                                    .max_height(list_max_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for (idx, depth) in visible_tree {
                                            let layer = &doc.layers[idx];
                                            if !q.is_empty()
                                                && !layer.name.to_ascii_lowercase().contains(&q)
                                            {
                                                continue;
                                            }
                                            let is_renaming =
                                                self.renaming_layer_id == Some(layer.id);
                                            let thumb_fill = layer.fill_rgba.map(|[r, g, b, a]| {
                                                Color32::from_rgba_unmultiplied(r, g, b, a)
                                            });
                                            let spec = KritaLayerRowSpec {
                                                id: layer.id,
                                                name: &layer.name,
                                                kind_icon: map_layer_kind_icon(layer.kind),
                                                depth,
                                                can_expand: layer.kind.is_group() || layer.kind == LayerNodeKind::Vector,
                                                vector_child: false,
                                                expanded: layer.expanded,
                                                visible: layer.visible,
                                                locked: layer.locked,
                                                alpha_locked: layer.alpha_locked,
                                                inherit_alpha: layer.inherit_alpha,
                                                selected: layer.id == doc.active_layer_id && self.selected_shape_ids_in_layer(layer.id, state.active_tool).is_empty(),
                                                multi_selected: doc.selected_layer_ids.contains(&layer.id),
                                                color_label: layer.color_label.rgb(),
                                                thumb_fill,
                                                alpha_lock_tip: s.layer_alpha_lock_tip,
                                                inherit_alpha_tip: s.layer_inherit_alpha_tip,
                                            };
                                            let (out, row_resp, commit_rename) = krita_layer_row(
                                                ui,
                                                &spec,
                                                if is_renaming {
                                                    Some(&mut self.renaming_layer_buf)
                                                } else {
                                                    None
                                                },
                                            );
                                            if commit_rename {
                                                let new_name = self.renaming_layer_buf.clone();
                                                self.renaming_layer_id = None;
                                                pending_cmds.push(AppCommand::RenameLayer {
                                                    id: layer.id,
                                                    name: new_name,
                                                });
                                            }
                                            if out.double_clicked {
                                                self.renaming_layer_id = Some(layer.id);
                                                self.renaming_layer_buf = layer.name.clone();
                                            }
                                            if layer.style.as_ref().is_some_and(LayerStyleConfig::has_fx) {
                                                let badge_rect = Rect::from_min_size(
                                                    Pos2::new(row_resp.rect.right() - 26.0, row_resp.rect.center().y - 7.5),
                                                    Vec2::new(20.0, 15.0),
                                                );
                                                let badge_resp = ui
                                                    .interact(
                                                        badge_rect,
                                                        ui.scope_id().with(("fx_badge", layer.id)),
                                                        Sense::click(),
                                                    )
                                                    .on_hover_text(s.ls_blending_options);
                                                let pal = sharp_palette(ui.ctx());
                                                ui.painter().rect_filled(
                                                    badge_rect,
                                                    CornerRadius::same(2),
                                                    if badge_resp.hovered() {
                                                        pal.accent
                                                    } else {
                                                        pal.bg_elevated
                                                    },
                                                );
                                                ui.painter().rect_stroke(
                                                    badge_rect,
                                                    CornerRadius::same(2),
                                                    Stroke::new(1.0, pal.accent),
                                                    StrokeKind::Inside,
                                                );
                                                let g = ui.painter().layout_no_wrap(
                                                    "fx".to_owned(),
                                                    egui::FontId::proportional(9.5),
                                                    if badge_resp.hovered() {
                                                        Color32::WHITE
                                                    } else {
                                                        pal.accent
                                                    },
                                                );
                                                ui.painter().galley(
                                                    Pos2::new(
                                                        badge_rect.center().x - g.size().x * 0.5,
                                                        badge_rect.center().y - g.size().y * 0.5,
                                                    ),
                                                    g,
                                                    pal.accent,
                                                );
                                                if badge_resp.clicked() {
                                                    self.pending_open_layer_style = Some(layer.id);
                                                }
                                            }
                                            if out.selected {
                                                let (cmd_down, shift_down, alt_down) =
                                                    ui.input(|i| {
                                                        (
                                                            i.modifiers.command || i.modifiers.ctrl,
                                                            i.modifiers.shift,
                                                            i.modifiers.alt,
                                                        )
                                                    });
                                                if cmd_down && out.thumb_clicked {
                                                    let op = if shift_down && alt_down {
                                                        SelectionOp::Intersect
                                                    } else if shift_down {
                                                        SelectionOp::Add
                                                    } else if alt_down {
                                                        SelectionOp::Subtract
                                                    } else {
                                                        SelectionOp::Replace
                                                    };
                                                    select_layer_alpha_req = Some((layer.id, op));
                                                } else if cmd_down {
                                                    self.select_shape_tool.clear();
                                                    pending_cmds.push(
                                                        AppCommand::ToggleLayerSelection {
                                                            id: layer.id,
                                                        },
                                                    );
                                                } else if shift_down {
                                                    self.select_shape_tool.clear();
                                                    pending_cmds.push(
                                                        AppCommand::SelectLayerRange {
                                                            to_id: layer.id,
                                                        },
                                                    );
                                                } else {
                                                    self.select_shape_tool.clear();
                                                    self.move_tool.set_targets(vec![MoveTarget::Layer(layer.id)]);
                                                    pending_cmds.push(AppCommand::SelectLayer {
                                                        id: layer.id,
                                                    });
                                                }
                                            }
                                            if out.toggle_expand {
                                                pending_cmds.push(AppCommand::ToggleGroupExpanded {
                                                    id: layer.id,
                                                });
                                            }
                                            if out.toggle_visible {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerVisibility {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_alpha_lock {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerAlphaLock {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_inherit_alpha {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerInheritAlpha {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_lock {
                                                pending_cmds.push(AppCommand::ToggleLayerLock {
                                                    id: layer.id,
                                                });
                                            }

                                            // Krita Right-Click Context Menu on Layer Row
                                            egui::Popup::context_menu(&row_resp)
                                                .frame(sharp_popup_frame(ui.ctx()))
                                                .show(|ui| {
                                                ui.set_width(224.0);
                                                ui.set_max_width(224.0);
                                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                                ui.add_space(4.0);
                                                if layer.kind == LayerNodeKind::Vector
                                                    && sharp_menu_item(ui, s.export_vector_svg, None)
                                                {
                                                    self.vector_export_target = Some((doc.id, layer.id));
                                                    self.vector_export_dialog.save_file(ui.ctx(), s.export_vector_svg, None,
                                                        Some(format!("{}.svg", painter_protocol::sanitized_document_name(&layer.name))),
                                                        vec![FileFilterSpec::new("SVG (.svg)", &["svg"])]);
                                                    ui.close();
                                                }
                                                if !layer.kind.is_mask() {
                                                    if sharp_menu_item(ui, s.ls_blending_options, None) {
                                                        self.pending_open_layer_style = Some(layer.id);
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(ui, s.ls_copy_style, None) {
                                                        self.copied_layer_style = Some((
                                                            layer.opacity_pct,
                                                            layer.fill_pct,
                                                            layer.blend_mode,
                                                            layer.style.clone(),
                                                        ));
                                                        self.status_notice =
                                                            Some(s.ls_copy_style.to_owned());
                                                        ui.close();
                                                    }
                                                    if let Some((op, fill, bm, st)) =
                                                        self.copied_layer_style.clone()
                                                        && sharp_menu_item(ui, s.ls_paste_style, None)
                                                    {
                                                        let before_op = layer.opacity_pct;
                                                        let before_fill = layer.fill_pct;
                                                        let before_bm = layer.blend_mode;
                                                        let before_st = layer.style.clone();
                                                        pending_cmds.push(
                                                            AppCommand::SetLayerStyle {
                                                                id: layer.id,
                                                                opacity_pct: Some(op),
                                                                fill_pct: Some(fill),
                                                                blend_mode: Some(bm),
                                                                style: st.clone(),
                                                            },
                                                        );
                                                        self.push_history(HistoryTransaction {
                                                            doc_id: doc.id,
                                                            label: "Paste Layer Style".to_owned(),
                                                            deltas: vec![UndoDelta::LayerStyle {
                                                                layer_id: layer.id,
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
                                                        self.status_notice =
                                                            Some(s.ls_paste_style.to_owned());
                                                        ui.close();
                                                    }
                                                    if layer.style.is_some()
                                                        && sharp_menu_item(ui, s.ls_clear_style, None)
                                                    {
                                                        let before_op = layer.opacity_pct;
                                                        let before_fill = layer.fill_pct;
                                                        let before_bm = layer.blend_mode;
                                                        let before_st = layer.style.clone();
                                                        pending_cmds.push(
                                                            AppCommand::SetLayerStyle {
                                                                id: layer.id,
                                                                opacity_pct: Some(before_op),
                                                                fill_pct: Some(100),
                                                                blend_mode: Some(before_bm),
                                                                style: None,
                                                            },
                                                        );
                                                        self.push_history(HistoryTransaction {
                                                            doc_id: doc.id,
                                                            label: "Clear Layer Style".to_owned(),
                                                            deltas: vec![UndoDelta::LayerStyle {
                                                                layer_id: layer.id,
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
                                                        self.status_notice =
                                                            Some(s.ls_clear_style.to_owned());
                                                        ui.close();
                                                    }
                                                    sharp_menu_separator(ui);
                                                    for kind in [LayerNodeKind::FilterMask, LayerNodeKind::TransformMask] {
                                                        let label = match kind {
                                                            LayerNodeKind::FilterMask => s.layer_kind_effect_filter_mask,
                                                            _ => s.layer_kind_effect_transform_mask,
                                                        };
                                                        if sharp_menu_item(ui, label, None) {
                                                            pending_cmds.push(AppCommand::AddLayerOfKind { kind, name: None, parent_id: Some(layer.id) });
                                                            ui.close();
                                                        }
                                                    }
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_duplicate,
                                                    Some("Ctrl+J"),
                                                ) {
                                                    duplicate_layer_id = Some(layer.id);
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_merge_down,
                                                    Some("Ctrl+E"),
                                                ) {
                                                    merge_down_layer_id = Some(layer.id);
                                                    ui.close();
                                                }
                                                if layer.kind == LayerNodeKind::Paint
                                                    && !layer.locked
                                                    && sharp_menu_item(
                                                        ui,
                                                        s.menu_crop_layer_to_canvas,
                                                        None,
                                                    )
                                                {
                                                    crop_layer_to_canvas_id = Some(layer.id);
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_group,
                                                    Some("Ctrl+G"),
                                                ) {
                                                    pending_cmds.push(
                                                        AppCommand::GroupSelectedLayer {
                                                            id: layer.id,
                                                            clipping: false,
                                                        },
                                                    );
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_clipping_group,
                                                    Some("Ctrl+Shift+G"),
                                                ) {
                                                    pending_cmds.push(
                                                        AppCommand::GroupSelectedLayer {
                                                            id: layer.id,
                                                            clipping: true,
                                                        },
                                                    );
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_rename,
                                                    Some("F2"),
                                                ) {
                                                    self.renaming_layer_id = Some(layer.id);
                                                    self.renaming_layer_buf = layer.name.clone();
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.layer_ctx_move_up, None) {
                                                    pending_cmds.push(AppCommand::MoveLayerOrder {
                                                        id: layer.id,
                                                        up: true,
                                                    });
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.layer_ctx_move_down, None)
                                                {
                                                    pending_cmds.push(AppCommand::MoveLayerOrder {
                                                        id: layer.id,
                                                        up: false,
                                                    });
                                                    ui.close();
                                                }
                                                if layer.kind.is_raster_paintable()
                                                    && sharp_menu_item(
                                                        ui,
                                                        s.layer_ctx_clear,
                                                        Some("Del"),
                                                    )
                                                {
                                                    pending_cmds.push(AppCommand::SelectLayer {
                                                        id: layer.id,
                                                    });
                                                    clear_layer_req = true;
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                // Krita 8-Color Label Palette Strip
                                                egui::Frame::NONE
                                                    .inner_margin(Margin::symmetric(10, 6))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            egui::RichText::new(
                                                                s.layer_ctx_color_label,
                                                            )
                                                            .small()
                                                            .color(p.text_muted),
                                                        );
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 4.0;
                                                            for lbl in LayerColorLabel::ALL {
                                                                let (r, lr) = ui
                                                                    .allocate_exact_size(
                                                                        Vec2::splat(16.0),
                                                                        Sense::click(),
                                                                    );
                                                                let fill = match lbl.rgb() {
                                                                    Some([cr, cg, cb]) => {
                                                                        Color32::from_rgb(
                                                                            cr, cg, cb,
                                                                        )
                                                                    }
                                                                    None => p.bg_app,
                                                                };
                                                                ui.painter().rect_filled(
                                                                    r,
                                                                    CornerRadius::ZERO,
                                                                    fill,
                                                                );
                                                                ui.painter().rect_stroke(
                                                                    r,
                                                                    CornerRadius::ZERO,
                                                                    Stroke::new(
                                                                        if layer.color_label == lbl
                                                                        {
                                                                            1.5
                                                                        } else {
                                                                            1.0
                                                                        },
                                                                        if layer.color_label == lbl
                                                                            || lr.hovered()
                                                                        {
                                                                            p.accent
                                                                        } else {
                                                                            p.border_strong
                                                                        },
                                                                    ),
                                                                    StrokeKind::Inside,
                                                                );
                                                                if lr.clicked() {
                                                                    pending_cmds.push(
                                                                        AppCommand::SetLayerColorLabel {
                                                                            id: layer.id,
                                                                            label: lbl,
                                                                        },
                                                                    );
                                                                    ui.close();
                                                                }
                                                            }
                                                        });
                                                    });
                                                sharp_menu_separator(ui);
                                                if sharp_menu_item(ui, s.delete_layer, None) {
                                                    pending_cmds.push(AppCommand::RemoveLayer {
                                                        id: layer.id,
                                                    });
                                                    ui.close();
                                                }
                                                ui.add_space(4.0);
                                            });
                                            if layer.kind == LayerNodeKind::Vector && layer.expanded {
                                                self.render_vector_layer_children(ui, state, doc, layer, depth, s);
                                            }
                                        }
                                    });

                                // Spring spacer: pins locked Background row + tool footer cleanly at bottom
                                vertical_spring_reserved(ui, bottom_fixed_h, 0.0);

                                // Locked bottom Background row (click to pick Transparent / White / Black / Custom / Convert)
                                let bg_rgba = doc.background_rgba;
                                let bg_tag = if bg_rgba[3] == 0 {
                                    s.new_doc_bg_transparent.to_owned()
                                } else if bg_rgba == [255, 255, 255, 255] {
                                    s.new_doc_bg_white.to_owned()
                                } else if bg_rgba == [0, 0, 0, 255] {
                                    s.new_doc_bg_black.to_owned()
                                } else {
                                    format!(
                                        "#{:02X}{:02X}{:02X}",
                                        bg_rgba[0], bg_rgba[1], bg_rgba[2]
                                    )
                                };
                                let bg_resp =
                                    background_layer_row(ui, s.bg_layer_label, &bg_tag, bg_rgba);
                                if bg_resp.clicked() && bg_rgba[3] > 0 {
                                    self.bg_hex_input = format!(
                                        "{:02X}{:02X}{:02X}",
                                        bg_rgba[0], bg_rgba[1], bg_rgba[2]
                                    );
                                }
                                egui::Popup::menu(&bg_resp)
                                    .id(ui.scope_id().with("bg_layer_popup"))
                                    .frame(sharp_popup_frame(ui.ctx()))
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        ui.set_width(224.0);
                                        ui.set_max_width(224.0);
                                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_transparent,
                                            bg_rgba[3] == 0,
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [0, 0, 0, 0],
                                            });
                                            ui.close();
                                        }
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_white,
                                            bg_rgba == [255, 255, 255, 255],
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [255, 255, 255, 255],
                                            });
                                            ui.close();
                                        }
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_black,
                                            bg_rgba == [0, 0, 0, 255],
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [0, 0, 0, 255],
                                            });
                                            ui.close();
                                        }
                                        let fg_rgba = [
                                            state.fg_color[0],
                                            state.fg_color[1],
                                            state.fg_color[2],
                                            255,
                                        ];
                                        if sharp_menu_item(ui, s.bg_use_fg, None) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: fg_rgba,
                                            });
                                            ui.close();
                                        }
                                        sharp_menu_separator(ui);
                                        egui::Frame::NONE
                                            .inner_margin(Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);
                                                ui.label(
                                                    egui::RichText::new(s.bg_custom_color)
                                                        .small()
                                                        .color(p.text_secondary),
                                                );
                                                let cur_rgb = if bg_rgba[3] == 0 {
                                                    [255, 255, 255]
                                                } else {
                                                    [bg_rgba[0], bg_rgba[1], bg_rgba[2]]
                                                };
                                                if let Some(pick) =
                                                    color_cube_picker(ui, cur_rgb, 76.0)
                                                {
                                                    self.bg_hex_input = format!(
                                                        "{:02X}{:02X}{:02X}",
                                                        pick.rgb[0], pick.rgb[1], pick.rgb[2]
                                                    );
                                                    pending_cmds.push(
                                                        AppCommand::SetDocumentBackground {
                                                            rgba: [
                                                                pick.rgb[0],
                                                                pick.rgb[1],
                                                                pick.rgb[2],
                                                                255,
                                                            ],
                                                        },
                                                    );
                                                }
                                                ui.horizontal(|ui| {
                                                    ui.label("#");
                                                    let resp = sharp_text_input(
                                                        ui,
                                                        &mut self.bg_hex_input,
                                                        "RRGGBB",
                                                        Vec2::new(72.0, 22.0),
                                                    );
                                                    if resp.changed()
                                                        && let Some(rgb) =
                                                            parse_hex_rgb(&self.bg_hex_input)
                                                    {
                                                        pending_cmds.push(
                                                            AppCommand::SetDocumentBackground {
                                                                rgba: [rgb[0], rgb[1], rgb[2], 255],
                                                            },
                                                        );
                                                    }
                                                });
                                            });
                                        sharp_menu_separator(ui);
                                        if sharp_menu_item(ui, s.bg_clone_to_layer, None) {
                                            clone_bg_to_layer = true;
                                            ui.close();
                                        }
                                        ui.add_space(4.0);
                                    });

                                let div_y = ui.cursor().top();
                                ui.painter().line_segment(
                                    [
                                        Pos2::new(ui.max_rect().left(), div_y),
                                        Pos2::new(ui.max_rect().right(), div_y),
                                    ],
                                    Stroke::new(1.0, p.border),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Plus,
                                        Vec2::splat(24.0),
                                        false,
                                        s.new_layer,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayer { name: None });
                                    }
                                    // Krita "+" kind picker dropdown (Paint / Vector / Group / Fill / Clone / Filter / File / Mask)
                                    let kind_btn = sharp_icon_button(
                                        ui,
                                        PainterIcon::ChevronDown,
                                        Vec2::new(16.0, 24.0),
                                        false,
                                        s.new_layer,
                                    );
                                    egui::Popup::menu(&kind_btn)
                                        .frame(sharp_popup_frame(ui.ctx()))
                                        .show(|ui| {
                                            ui.set_width(224.0);
                                            ui.set_max_width(224.0);
                                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                                            for (kind, lbl) in [
                                                (LayerNodeKind::Paint, s.layer_kind_paint),
                                                (LayerNodeKind::Vector, s.layer_kind_vector),
                                                (LayerNodeKind::Group, s.layer_kind_group),
                                                (LayerNodeKind::Fill, s.layer_kind_fill),
                                                (LayerNodeKind::Clone, s.layer_kind_clone),
                                                (LayerNodeKind::Filter, s.layer_kind_filter),
                                                (LayerNodeKind::File, s.layer_kind_file),
                                                (
                                                    LayerNodeKind::TransparencyMask,
                                                    s.layer_kind_trans_mask,
                                                ),
                                                (
                                                    LayerNodeKind::FilterMask,
                                                    s.layer_kind_effect_filter_mask,
                                                ),
                                                (
                                                    LayerNodeKind::TransformMask,
                                                    s.layer_kind_effect_transform_mask,
                                                ),
                                            ] {
                                                if sharp_menu_item(ui, lbl, None) {
                                                    pending_cmds.push(AppCommand::AddLayerOfKind {
                                                        kind,
                                                        name: None,
                                                        parent_id: None,
                                                    });
                                                    ui.close();
                                                }
                                            }
                                            ui.add_space(4.0);
                                        });
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Folder,
                                        Vec2::splat(24.0),
                                        false,
                                        s.layer_kind_group,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayerOfKind {
                                            kind: LayerNodeKind::Group,
                                            name: None,
                                            parent_id: None,
                                        });
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Mask,
                                        Vec2::splat(24.0),
                                        false,
                                        s.layer_kind_trans_mask,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayerOfKind {
                                            kind: LayerNodeKind::TransparencyMask,
                                            name: None,
                                            parent_id: Some(doc.active_layer_id),
                                        });
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Trash,
                                        Vec2::splat(24.0),
                                        false,
                                        s.delete_layer,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::RemoveLayer {
                                            id: doc.active_layer_id,
                                        });
                                    }
                                });
                            }
                        }
                        1 => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            let ctrl_down =
                                ui.ctx().input(|i| i.modifiers.command || i.modifiers.ctrl);
                            let shift_down = ui.ctx().input(|i| i.modifiers.shift);
                            let alt_down = ui.ctx().input(|i| i.modifiers.alt);
                            let sel_op_mod = if shift_down && alt_down {
                                SelectionOp::Intersect
                            } else if shift_down {
                                SelectionOp::Add
                            } else if alt_down {
                                SelectionOp::Subtract
                            } else {
                                SelectionOp::Replace
                            };
                            let mut pending_load_sel: Option<(
                                Option<usize>,
                                Option<u64>,
                                SelectionOp,
                            )> = None;
                            let mut pending_save_sel = false;
                            let mut pending_new_alpha = false;
                            let mut pending_new_layer = false;
                            let mut pending_delete_saved = false;
                            let mut pending_duplicate_chan: Option<(Option<usize>, Option<u64>)> =
                                None;
                            let mut pending_invert_saved: Option<u64> = None;
                            let mut pending_fill_saved: Option<(u64, u8)> = None;
                            let mut pending_reset_rgb = false;

                            let channels: [(&str, Color32, Option<usize>); 5] = [
                                ("RGB  (Ctrl+2)", p.text_secondary, None),
                                ("Red  (Ctrl+3)", Color32::from_rgb(220, 68, 68), Some(0)),
                                ("Green  (Ctrl+4)", Color32::from_rgb(68, 196, 98), Some(1)),
                                ("Blue  (Ctrl+5)", Color32::from_rgb(76, 136, 236), Some(2)),
                                ("Alpha", Color32::from_gray(190), Some(3)),
                            ];
                            let list_max_h = (ui.available_height() - toolbar_h).max(36.0);
                            egui::ScrollArea::vertical()
                                .id_salt("channels_list_scroll")
                                .max_height(list_max_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (row_idx, (name, tint, idx_opt)) in
                                        channels.iter().enumerate()
                                    {
                                        let visible = match (self.channel_solo, idx_opt) {
                                            (Some(solo), Some(i)) => solo == *i,
                                            (Some(_), None) => false,
                                            (None, Some(i)) => self.channel_visible[*i],
                                            (None, None) => {
                                                self.channel_visible[0]
                                                    && self.channel_visible[1]
                                                    && self.channel_visible[2]
                                            }
                                        };
                                        let locked = match idx_opt {
                                            Some(i) => self.channel_locked[*i],
                                            None => {
                                                self.channel_locked[0]
                                                    && self.channel_locked[1]
                                                    && self.channel_locked[2]
                                            }
                                        };
                                        let is_selected = self.active_saved_channel_id.is_none()
                                            && self.active_channel_idx == row_idx;
                                        let (out, row_resp) = layer_row_tinted_resp(
                                            ui,
                                            "channel",
                                            row_idx as u64,
                                            name,
                                            Some(*tint),
                                            visible,
                                            locked,
                                            is_selected,
                                        );
                                        egui::Popup::context_menu(&row_resp)
                                            .frame(sharp_popup_frame(ui.ctx()))
                                            .show(|ui| {
                                                ui.set_min_width(185.0);
                                                if sharp_menu_item(ui, s.chan_load_selection, None)
                                                {
                                                    pending_load_sel = Some((
                                                        *idx_opt,
                                                        None,
                                                        SelectionOp::Replace,
                                                    ));
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.chan_add_selection, None) {
                                                    pending_load_sel =
                                                        Some((*idx_opt, None, SelectionOp::Add));
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.chan_sub_selection, None) {
                                                    pending_load_sel = Some((
                                                        *idx_opt,
                                                        None,
                                                        SelectionOp::Subtract,
                                                    ));
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.chan_intersect_selection,
                                                    None,
                                                ) {
                                                    pending_load_sel = Some((
                                                        *idx_opt,
                                                        None,
                                                        SelectionOp::Intersect,
                                                    ));
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                if let Some(i) = idx_opt
                                                    && sharp_menu_item(ui, s.chan_solo, None)
                                                {
                                                    self.active_saved_channel_id = None;
                                                    self.active_channel_idx = row_idx;
                                                    self.channel_solo = Some(*i);
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.chan_reset_rgb, None) {
                                                    pending_reset_rgb = true;
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                if sharp_menu_item(ui, s.chan_duplicate, None) {
                                                    pending_duplicate_chan = Some((*idx_opt, None));
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.chan_new_layer, None) {
                                                    self.active_saved_channel_id = None;
                                                    self.active_channel_idx = row_idx;
                                                    pending_new_layer = true;
                                                    ui.close();
                                                }
                                            });
                                        if out.selected {
                                            if ctrl_down {
                                                pending_load_sel =
                                                    Some((*idx_opt, None, sel_op_mod));
                                            } else {
                                                self.active_saved_channel_id = None;
                                                self.active_channel_idx = row_idx;
                                                match idx_opt {
                                                    None => {
                                                        self.channel_solo = None;
                                                        self.channel_visible = [true; 4];
                                                    }
                                                    Some(i) => {
                                                        self.channel_solo = Some(*i);
                                                    }
                                                }
                                            }
                                        }
                                        if out.toggle_visible {
                                            self.channel_solo = None;
                                            match idx_opt {
                                                Some(i) => {
                                                    self.channel_visible[*i] =
                                                        !self.channel_visible[*i];
                                                }
                                                None => {
                                                    let next = !visible;
                                                    self.channel_visible[0] = next;
                                                    self.channel_visible[1] = next;
                                                    self.channel_visible[2] = next;
                                                }
                                            }
                                        }
                                        if out.toggle_lock {
                                            match idx_opt {
                                                Some(i) => {
                                                    self.channel_locked[*i] =
                                                        !self.channel_locked[*i];
                                                }
                                                None => {
                                                    let next = !locked;
                                                    self.channel_locked[0] = next;
                                                    self.channel_locked[1] = next;
                                                    self.channel_locked[2] = next;
                                                }
                                            }
                                        }
                                    }

                                    // Saved Alpha Channels for active document
                                    if let Some(doc_id) = state.active_doc_id
                                        && let Some(saved_list) =
                                            self.saved_channels_by_doc.get_mut(&doc_id)
                                        && !saved_list.is_empty()
                                    {
                                        ui.add_space(4.0);
                                        for ch in saved_list.iter_mut() {
                                            let is_sel =
                                                self.active_saved_channel_id == Some(ch.id);
                                            let (out, row_resp) = layer_row_tinted_resp(
                                                ui,
                                                "saved_channel",
                                                ch.id,
                                                &ch.name,
                                                Some(Color32::from_rgb(
                                                    ch.overlay_color[0],
                                                    ch.overlay_color[1],
                                                    ch.overlay_color[2],
                                                )),
                                                ch.visible,
                                                false,
                                                is_sel,
                                            );
                                            egui::Popup::context_menu(&row_resp)
                                                .frame(sharp_popup_frame(ui.ctx()))
                                                .show(|ui| {
                                                    ui.set_min_width(185.0);
                                                    if sharp_menu_item(
                                                        ui,
                                                        s.chan_load_selection,
                                                        None,
                                                    ) {
                                                        pending_load_sel = Some((
                                                            None,
                                                            Some(ch.id),
                                                            SelectionOp::Replace,
                                                        ));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(
                                                        ui,
                                                        s.chan_add_selection,
                                                        None,
                                                    ) {
                                                        pending_load_sel = Some((
                                                            None,
                                                            Some(ch.id),
                                                            SelectionOp::Add,
                                                        ));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(
                                                        ui,
                                                        s.chan_sub_selection,
                                                        None,
                                                    ) {
                                                        pending_load_sel = Some((
                                                            None,
                                                            Some(ch.id),
                                                            SelectionOp::Subtract,
                                                        ));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(
                                                        ui,
                                                        s.chan_intersect_selection,
                                                        None,
                                                    ) {
                                                        pending_load_sel = Some((
                                                            None,
                                                            Some(ch.id),
                                                            SelectionOp::Intersect,
                                                        ));
                                                        ui.close();
                                                    }
                                                    sharp_menu_separator(ui);
                                                    if sharp_menu_item(ui, s.chan_duplicate, None) {
                                                        pending_duplicate_chan =
                                                            Some((None, Some(ch.id)));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(ui, s.chan_invert, None) {
                                                        pending_invert_saved = Some(ch.id);
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(ui, s.chan_fill_white, None)
                                                    {
                                                        pending_fill_saved = Some((ch.id, 255));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(ui, s.chan_clear_black, None)
                                                    {
                                                        pending_fill_saved = Some((ch.id, 0));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(ui, s.chan_new_layer, None) {
                                                        self.active_saved_channel_id = Some(ch.id);
                                                        pending_new_layer = true;
                                                        ui.close();
                                                    }
                                                    sharp_menu_separator(ui);
                                                    if sharp_menu_item(ui, s.chan_delete, None) {
                                                        self.active_saved_channel_id = Some(ch.id);
                                                        pending_delete_saved = true;
                                                        ui.close();
                                                    }
                                                });
                                            if out.selected {
                                                if ctrl_down {
                                                    pending_load_sel =
                                                        Some((None, Some(ch.id), sel_op_mod));
                                                } else {
                                                    self.active_saved_channel_id = Some(ch.id);
                                                }
                                            }
                                            if out.toggle_visible {
                                                ch.visible = !ch.visible;
                                            }
                                        }
                                    }
                                });

                            vertical_spring_reserved(ui, toolbar_h, 0.0);
                            let div_y = ui.cursor().top();
                            ui.painter().line_segment(
                                [
                                    Pos2::new(ui.max_rect().left(), div_y),
                                    Pos2::new(ui.max_rect().right(), div_y),
                                ],
                                Stroke::new(1.0, p.border),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let active_ch_opt = match self.active_channel_idx {
                                    1 => Some(0),
                                    2 => Some(1),
                                    3 => Some(2),
                                    4 => Some(3),
                                    _ => None,
                                };
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::MarqueeRect,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_load_selection,
                                )
                                .clicked()
                                {
                                    pending_load_sel = Some((
                                        active_ch_opt,
                                        self.active_saved_channel_id,
                                        SelectionOp::Replace,
                                    ));
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Mask,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_save_selection,
                                )
                                .clicked()
                                {
                                    pending_save_sel = true;
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Plus,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_new_alpha,
                                )
                                .clicked()
                                {
                                    pending_new_alpha = true;
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::NewFile,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_duplicate,
                                )
                                .clicked()
                                {
                                    pending_duplicate_chan =
                                        Some((active_ch_opt, self.active_saved_channel_id));
                                }
                                ui.add_enabled_ui(self.active_saved_channel_id.is_some(), |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::SwapColors,
                                        Vec2::splat(24.0),
                                        false,
                                        s.chan_invert,
                                    )
                                    .clicked()
                                    {
                                        pending_invert_saved = self.active_saved_channel_id;
                                    }
                                });
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Layers,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_new_layer,
                                )
                                .clicked()
                                {
                                    pending_new_layer = true;
                                }
                                let is_filtered_rgb = self.channel_solo.is_some()
                                    || self.channel_visible.iter().any(|&v| !v);
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Eye,
                                    Vec2::splat(24.0),
                                    is_filtered_rgb,
                                    s.chan_reset_rgb,
                                )
                                .clicked()
                                {
                                    pending_reset_rgb = true;
                                }
                                ui.add_enabled_ui(self.active_saved_channel_id.is_some(), |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Trash,
                                        Vec2::splat(24.0),
                                        false,
                                        s.chan_delete,
                                    )
                                    .clicked()
                                    {
                                        pending_delete_saved = true;
                                    }
                                });
                            });

                            if pending_reset_rgb {
                                self.reset_channel_view();
                                self.active_saved_channel_id = None;
                                self.active_channel_idx = 0;
                            }
                            if let Some((ch_opt, sid, op)) = pending_load_sel {
                                self.load_channel_as_selection(state, ch_opt, sid, op);
                            }
                            if pending_save_sel {
                                self.save_selection_as_channel(state);
                            }
                            if pending_new_alpha {
                                self.new_empty_alpha_channel(state);
                            }
                            if let Some((ch_opt, sid)) = pending_duplicate_chan {
                                self.duplicate_channel_as_saved(state, ch_opt, sid);
                            }
                            if let Some(sid) = pending_invert_saved {
                                self.invert_saved_channel(state, sid);
                            }
                            if let Some((sid, val)) = pending_fill_saved {
                                self.fill_saved_channel(state, sid, val);
                            }
                            if pending_new_layer {
                                self.new_layer_from_active_channel(state);
                            }
                            if pending_delete_saved {
                                self.delete_active_saved_channel(state);
                            }
                        }
                        _ => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            let list_max_h = (ui.available_height() - toolbar_h).max(36.0);
                            let multi_mod = ui.input(|i| i.modifiers.command || i.modifiers.shift);

                            // Collect all vector paths across Vector layers in the active document.
                            let mut path_entries: Vec<(
                                u64,
                                u64,
                                String,
                                Option<Color32>,
                                bool,
                                bool,
                            )> = Vec::new();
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
                                            path_entries.push((
                                                layer.id,
                                                it.id,
                                                it.display_name(),
                                                tint,
                                                it.visible,
                                                it.locked,
                                            ));
                                        }
                                    }
                                }
                            }

                            let active_lid = state.active_document().map(|d| d.active_layer_id);
                            let mut pending_select: Option<(u64, u64, bool)> = None;
                            let mut pending_toggle_vis: Option<(u64, u64)> = None;
                            let mut pending_toggle_lock: Option<(u64, u64)> = None;
                            let mut pending_fill: Option<Option<(u64, u64)>> = None;
                            let mut pending_stroke_brush: Option<Option<(u64, u64)>> = None;
                            let mut pending_stroke_pressure: Option<Option<(u64, u64)>> = None;
                            let mut pending_to_sel: Option<Option<(u64, u64)>> = None;
                            let mut pending_sel_to_path = false;
                            let mut pending_new_vec_layer = false;
                            let mut pending_dup: Option<Option<(u64, u64)>> = None;
                            let mut pending_del: Option<Option<(u64, u64)>> = None;

                            egui::ScrollArea::vertical()
                                .id_salt("paths_list_scroll")
                                .max_height(list_max_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    if path_entries.is_empty() {
                                        ui.add_space(10.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.add_space(6.0);
                                            ui.label(
                                                egui::RichText::new(s.path_empty_hint)
                                                    .small()
                                                    .color(p.text_muted),
                                            );
                                        });
                                    } else {
                                        for (vlid, item_id, name, tint, visible, locked) in
                                            &path_entries
                                        {
                                            let is_sel = active_lid == Some(*vlid)
                                                && self
                                                    .select_shape_tool
                                                    .selected_ids
                                                    .contains(item_id);
                                            let (out, row_resp) = layer_row_tinted_resp(
                                                ui, "vec_path", *item_id, name, *tint, *visible,
                                                *locked, is_sel,
                                            );
                                            egui::Popup::context_menu(&row_resp)
                                                .frame(sharp_popup_frame(ui.ctx()))
                                                .show(|ui| {
                                                    ui.set_min_width(200.0);
                                                    if sharp_menu_item(ui, s.menu_fill_path, None) {
                                                        pending_fill =
                                                            Some(Some((*vlid, *item_id)));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(
                                                        ui,
                                                        s.menu_stroke_path_brush,
                                                        None,
                                                    ) {
                                                        pending_stroke_brush =
                                                            Some(Some((*vlid, *item_id)));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(
                                                        ui,
                                                        s.menu_stroke_path_pressure,
                                                        None,
                                                    ) {
                                                        pending_stroke_pressure =
                                                            Some(Some((*vlid, *item_id)));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(
                                                        ui,
                                                        s.menu_path_to_selection,
                                                        None,
                                                    ) {
                                                        pending_to_sel =
                                                            Some(Some((*vlid, *item_id)));
                                                        ui.close();
                                                    }
                                                    sharp_menu_separator(ui);
                                                    if sharp_menu_item(ui, s.path_duplicate, None) {
                                                        pending_dup = Some(Some((*vlid, *item_id)));
                                                        ui.close();
                                                    }
                                                    if sharp_menu_item(ui, s.path_delete, None) {
                                                        pending_del = Some(Some((*vlid, *item_id)));
                                                        ui.close();
                                                    }
                                                });
                                            if out.selected {
                                                pending_select = Some((*vlid, *item_id, multi_mod));
                                            }
                                            if out.toggle_visible {
                                                pending_toggle_vis = Some((*vlid, *item_id));
                                            }
                                            if out.toggle_lock {
                                                pending_toggle_lock = Some((*vlid, *item_id));
                                            }
                                        }
                                    }
                                });

                            vertical_spring_reserved(ui, toolbar_h, 0.0);
                            let div_y = ui.cursor().top();
                            ui.painter().line_segment(
                                [
                                    Pos2::new(ui.max_rect().left(), div_y),
                                    Pos2::new(ui.max_rect().right(), div_y),
                                ],
                                Stroke::new(1.0, p.border),
                            );
                            ui.add_space(4.0);
                            let has_vector_target = state
                                .active_document()
                                .and_then(|d| self.active_vector_target_items(d))
                                .is_some();
                            let has_selection = state
                                .active_doc_id
                                .is_some_and(|did| self.has_active_selection(did));
                            ui.horizontal(|ui| {
                                ui.add_enabled_ui(has_vector_target, |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::FillBucket,
                                        Vec2::splat(24.0),
                                        false,
                                        s.menu_fill_path,
                                    )
                                    .clicked()
                                    {
                                        pending_fill = Some(None);
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Brush,
                                        Vec2::splat(24.0),
                                        false,
                                        s.menu_stroke_path_brush,
                                    )
                                    .clicked()
                                    {
                                        pending_stroke_brush = Some(None);
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::PenTool,
                                        Vec2::splat(24.0),
                                        false,
                                        s.menu_stroke_path_pressure,
                                    )
                                    .clicked()
                                    {
                                        pending_stroke_pressure = Some(None);
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::MarqueeRect,
                                        Vec2::splat(24.0),
                                        false,
                                        s.menu_path_to_selection,
                                    )
                                    .clicked()
                                    {
                                        pending_to_sel = Some(None);
                                    }
                                });
                                ui.add_enabled_ui(has_selection, |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Lasso,
                                        Vec2::splat(24.0),
                                        false,
                                        s.menu_selection_to_path,
                                    )
                                    .clicked()
                                    {
                                        pending_sel_to_path = true;
                                    }
                                });
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Plus,
                                    Vec2::splat(24.0),
                                    false,
                                    s.path_new_vector_layer,
                                )
                                .clicked()
                                {
                                    pending_new_vec_layer = true;
                                }
                                ui.add_enabled_ui(has_vector_target, |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::NewFile,
                                        Vec2::splat(24.0),
                                        false,
                                        s.path_duplicate,
                                    )
                                    .clicked()
                                    {
                                        pending_dup = Some(None);
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Trash,
                                        Vec2::splat(24.0),
                                        false,
                                        s.path_delete,
                                    )
                                    .clicked()
                                    {
                                        pending_del = Some(None);
                                    }
                                });
                            });

                            if let Some((vlid, item_id, toggle)) = pending_select {
                                if active_lid != Some(vlid) {
                                    self.dispatch(AppCommand::SelectLayer { id: vlid });
                                    self.select_shape_tool.selected_ids = vec![item_id];
                                } else if toggle {
                                    if let Some(pos) = self
                                        .select_shape_tool
                                        .selected_ids
                                        .iter()
                                        .position(|&x| x == item_id)
                                    {
                                        self.select_shape_tool.selected_ids.remove(pos);
                                    } else {
                                        self.select_shape_tool.selected_ids.push(item_id);
                                    }
                                } else {
                                    self.select_shape_tool.selected_ids = vec![item_id];
                                }
                            }
                            if let Some((vlid, item_id)) = pending_toggle_vis
                                && let Some(doc) = state.active_document()
                            {
                                let before = self.snapshot_vector_items(vlid);
                                let mut after = before.clone();
                                if let Some(it) = after.iter_mut().find(|x| x.id == item_id) {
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
                            if let Some((vlid, item_id)) = pending_toggle_lock
                                && let Some(doc) = state.active_document()
                            {
                                let before = self.snapshot_vector_items(vlid);
                                let mut after = before.clone();
                                if let Some(it) = after.iter_mut().find(|x| x.id == item_id) {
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
                            let select_target = |app: &mut Self, target: Option<(u64, u64)>| {
                                if let Some((vlid, item_id)) = target {
                                    app.dispatch(AppCommand::SelectLayer { id: vlid });
                                    app.select_shape_tool.selected_ids = vec![item_id];
                                }
                                app.host.core.latest_snapshot()
                            };
                            if let Some(target) = pending_fill {
                                let st = select_target(self, target);
                                self.fill_active_path(&st);
                            }
                            if let Some(target) = pending_stroke_brush {
                                let st = select_target(self, target);
                                self.stroke_active_path(&st, true, false);
                            }
                            if let Some(target) = pending_stroke_pressure {
                                let st = select_target(self, target);
                                self.stroke_active_path(&st, true, true);
                            }
                            if let Some(target) = pending_to_sel {
                                let st = select_target(self, target);
                                self.path_to_selection(&st);
                            }
                            if pending_sel_to_path {
                                self.selection_to_path(state);
                            }
                            if pending_new_vec_layer {
                                self.dispatch(AppCommand::AddLayerOfKind {
                                    kind: LayerNodeKind::Vector,
                                    name: None,
                                    parent_id: None,
                                });
                            }
                            if let Some(target) = pending_dup {
                                let st = select_target(self, target);
                                self.duplicate_active_vector_paths(&st);
                            }
                            if let Some(target) = pending_del {
                                let st = select_target(self, target);
                                self.delete_active_vector_paths(&st);
                            }
                        }
                    },
                );

                // =================================================================
                // Section 3 (Bottom, Collapsed by default): Properties | Info | History
                // =================================================================
                let bottom_tabs = [
                    PanelTabSpec {
                        id: "props",
                        label: s.panel_properties,
                        icon: PainterIcon::Sliders,
                    },
                    PanelTabSpec {
                        id: "info",
                        label: s.panel_info,
                        icon: PainterIcon::Info,
                    },
                    PanelTabSpec {
                        id: "history",
                        label: s.panel_history,
                        icon: PainterIcon::History,
                    },
                ];
                let measured_bottom_h = dock_panel(
                    ui,
                    "panel_bottom_group",
                    &bottom_tabs,
                    &mut bottom_tab,
                    &mut bottom_collapsed,
                    show_titles,
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            if let Some(doc) = state.active_document() {
                                ui.label(format!("Document: {}", doc.title));
                                ui.label(format!("Size: {} × {} px", doc.width, doc.height));
                                ui.label(format!(
                                    "{} DPI · {} · {}",
                                    doc.dpi,
                                    doc.color_space_tag(),
                                    doc.color_profile.label()
                                ));
                                ui.label(format!(
                                    "RAM: {}{}",
                                    format_bytes_human(doc.estimated_layer_bytes()),
                                    s.new_doc_per_layer
                                ));
                            } else {
                                ui.label(s.home_tab);
                            }
                        }
                        1 => {
                            if let Some(doc) = state.active_document() {
                                ui.label(format!(
                                    "{} × {} px ({} DPI)",
                                    doc.width, doc.height, doc.dpi
                                ));
                            }
                            ui.label(format!(
                                "FG: #{:02X}{:02X}{:02X}   BG: #{:02X}{:02X}{:02X}",
                                state.fg_color[0],
                                state.fg_color[1],
                                state.fg_color[2],
                                state.bg_color[0],
                                state.bg_color[1],
                                state.bg_color[2]
                            ));
                            if let Some(pos) = cursor_pos {
                                ui.label(format!(
                                    "{}: {:.0}, {:.0}",
                                    s.status_cursor, pos.x, pos.y
                                ));
                            }
                        }
                        _ => {
                            for entry in state.history_entries.iter().rev().take(10) {
                                ui.label(entry);
                            }
                        }
                    },
                );
                if prev_bottom_h.is_none_or(|prev| (prev - measured_bottom_h).abs() > 1.0) {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(bottom_h_id, measured_bottom_h));
                    ui.ctx().request_repaint();
                }
            },
        );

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
        if let Some(lid) = duplicate_layer_id {
            self.duplicate_layer_with_pixels(lid);
        }
        if let Some(lid) = merge_down_layer_id {
            self.merge_layer_down_with_pixels(state, lid);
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
        if clone_bg_to_layer && let Some(doc) = state.active_document() {
            let bg = doc.background_rgba;
            let (w, h) = (doc.width, doc.height);
            self.dispatch(AppCommand::CloneBackgroundToLayer);
            let next_state = self.host.core.latest_snapshot();
            if let Some(updated_doc) = next_state.active_document() {
                let new_lid = updated_doc.active_layer_id;
                let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
                if bg[3] > 0 {
                    for px in buf.as_chunks_mut::<4>().0 {
                        *px = bg;
                    }
                }
                self.layer_pixels.insert(new_lid, (w, h, buf));
                self.layer_textures.remove(&new_lid);
            }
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
        status_bar_strip(ui, |ui| {
            let p = sharp_palette(&ctx);
            if let Some(doc) = state.active_document() {
                let ppp = ctx.pixels_per_point();
                let (view_zoom, view_angle, view_mirrored) = self
                    .views_by_doc
                    .get(&doc.id)
                    .map(|v| (v.view_zoom_pct(ppp), v.angle_deg, v.mirrored_x))
                    .unwrap_or((doc.zoom_pct as f64, 0.0, false));
                let zout = status_zoom_control(ui, view_zoom, s.fit_canvas);
                if let Some(pct) = zout.set_zoom_pct {
                    self.set_active_zoom_pct(&ctx, state, pct);
                }
                if zout.fit_screen {
                    self.fit_active_doc(&ctx, state);
                }
                if self.is_channel_view_filtered() {
                    toolbar_divider(ui);
                    let chip = format!("{}: {}", s.chan_viewing, self.channel_view_summary());
                    if sharp_button(
                        ui,
                        &chip,
                        None,
                        ButtonVariant::Primary,
                        Vec2::new(112.0, 18.0),
                    )
                    .clicked()
                    {
                        self.reset_channel_view();
                    }
                }
                if view_angle.abs() > 0.05 {
                    toolbar_divider(ui);
                    ui.label(
                        egui::RichText::new(format!("{view_angle:.1}°")).color(p.accent_hover),
                    );
                }
                if view_mirrored {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new("Mirrored").color(p.accent_hover));
                }
                toolbar_divider(ui);
                ui.label(
                    egui::RichText::new(format!(
                        "{} × {} px · {} DPI · {}",
                        doc.width,
                        doc.height,
                        doc.dpi,
                        doc.color_space_tag()
                    ))
                    .color(p.text_secondary),
                );
                if let Some(pos) = self.cursor_canvas_pos {
                    toolbar_divider(ui);
                    ui.label(
                        egui::RichText::new(format!("X: {:.0}  Y: {:.0}", pos.x, pos.y))
                            .color(p.text_secondary),
                    );
                }
                if state.quick_mask {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(s.quick_mask_active).color(p.danger));
                }
                if !self.show_selection_edges && self.has_active_selection(doc.id) {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(s.sel_edges_hidden).color(p.accent_hover));
                }
                if let Some(notice) = &self.status_notice {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(notice).color(p.accent_hover));
                }
            } else {
                ui.label(
                    egui::RichText::new(self.status_notice.as_deref().unwrap_or(s.status_ready))
                        .color(p.text_secondary),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let channel = if self.is_dev { "DEV" } else { "PROD" };
                ui.label(
                    egui::RichText::new(format!(
                        "{desktop_label} · {}: {:.0}% · {channel}",
                        s.status_scale,
                        effective_scale * 100.0
                    ))
                    .color(p.text_muted),
                );
            });
        });
    }
}
