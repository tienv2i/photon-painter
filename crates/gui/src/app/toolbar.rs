use super::*;

impl PainterGuiApp {
    pub(super) fn render_toolbar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let ctx = ui.ctx().clone();
        if self.vector_width_undo.is_some() && !ctx.input(|i| i.pointer.any_down()) {
            self.flush_vector_width_undo(state);
        }
        if state.active_tool != ToolId::Gradient && self.gradient_tool.live_draft.is_some() {
            self.commit_gradient_live_draft(state);
        }
        toolbar_strip(ui, |ui| {
            let p = sharp_palette(&ctx);

            // Free Transform (`Ctrl+T`) / Floating Paste (`Ctrl+V`) interactive options bar
            if self.free_transform.is_some() {
                let mut changed = false;
                let mut do_apply = false;
                let mut do_to_new_layer = false;
                let mut do_cancel = false;
                if let Some(ft) = self.free_transform.as_mut() {
                    // Move + 5 checkable transform-type mode buttons matching the Move toolbar.
                    // Clicking Move commits the active transform and returns to Pure Move mode.
                    let move_tip = format!("{} (V)", s.tool_move);
                    if sharp_icon_button(ui, PainterIcon::Move, ICON_BTN_SIZE, false, &move_tip)
                        .clicked()
                    {
                        do_apply = true;
                    }
                    let mode_specs = [
                        (
                            PainterIcon::Transform,
                            s.tip_transform_free,
                            TransformMode::Free,
                        ),
                        (
                            PainterIcon::TransformSkew,
                            s.tip_transform_skew,
                            TransformMode::Skew,
                        ),
                        (
                            PainterIcon::TransformDistort,
                            s.tip_transform_distort,
                            TransformMode::Distort,
                        ),
                        (
                            PainterIcon::TransformPerspective,
                            s.tip_transform_perspective,
                            TransformMode::Perspective,
                        ),
                        (
                            PainterIcon::TransformWarp,
                            s.tip_transform_warp,
                            TransformMode::Warp,
                        ),
                    ];
                    for (icon, tip, mode) in mode_specs {
                        if sharp_icon_button(ui, icon, ICON_BTN_SIZE, ft.mode == mode, tip)
                            .clicked()
                        {
                            ft.set_mode(mode);
                            changed = true;
                        }
                    }
                    toolbar_divider(ui);

                    if ft.mode == TransformMode::Warp {
                        let preset_opts: Vec<(WarpPreset, &str)> =
                            WarpPreset::ALL.iter().map(|&wp| (wp, wp.label())).collect();
                        let prev_preset = ft.warp_preset;
                        sharp_dropdown_tipped(
                            ui,
                            "warp_preset_dd",
                            &mut ft.warp_preset,
                            &preset_opts,
                            88.0,
                            s.tip_warp_preset,
                        );
                        if ft.warp_preset != prev_preset {
                            ft.apply_warp_preset();
                            changed = true;
                        }
                        if ft.warp_preset != WarpPreset::Custom {
                            ui.add_space(TOOLBAR_GAP);
                            if sharp_scrubber(
                                ui,
                                "Bend",
                                &mut ft.warp_bend,
                                -100.0..=100.0,
                                "%",
                                92.0,
                            ) {
                                ft.apply_warp_preset();
                                changed = true;
                            }
                        }
                        ui.add_space(TOOLBAR_GAP);
                        if sharp_button(
                            ui,
                            s.btn_reset,
                            None,
                            ButtonVariant::Secondary,
                            Vec2::new(54.0, 22.0),
                        )
                        .on_hover_text(s.tip_warp_reset)
                        .clicked()
                        {
                            ft.warp_preset = WarpPreset::Custom;
                            ft.warp_bend = 50.0;
                            ft.apply_warp_preset();
                            changed = true;
                        }
                    } else {
                        let (fw, fh) = ft.session.floating_size();
                        let base_w = fw.max(1) as f32;
                        let base_h = fh.max(1) as f32;
                        let cw = ft.session.canvas_w().max(1) as f32;
                        let ch = ft.session.canvas_h().max(1) as f32;

                        let mut cur_w = (base_w * ft.session.transform.scale_x).max(1.0);
                        let mut cur_h = (base_h * ft.session.transform.scale_y).max(1.0);
                        let mut cur_x = ft.session.transform.center_x - cur_w * 0.5;
                        let mut cur_y = ft.session.transform.center_y - cur_h * 0.5;
                        let mut ang = ft.session.transform.angle_rad.to_degrees();

                        if let Some(anchor) = compact_anchor_3x3(
                            ui,
                            "ft_pivot_anchor",
                            ft.pivot_anchor,
                            s.tip_transform_pivot,
                        ) {
                            ft.set_pivot_anchor(anchor);
                        }
                        ui.add_space(2.0);
                        let prev_x = cur_x;
                        if sharp_scrubber(ui, "X", &mut cur_x, -cw..=(cw * 2.0), "", 58.0) {
                            ft.translate_by(cur_x - prev_x, 0.0);
                            changed = true;
                        }
                        let prev_y = cur_y;
                        if sharp_scrubber(ui, "Y", &mut cur_y, -ch..=(ch * 2.0), "", 58.0) {
                            ft.translate_by(0.0, cur_y - prev_y);
                            changed = true;
                        }
                        if sharp_scrubber(ui, "W", &mut cur_w, 1.0..=(cw * 4.0), "", 62.0) {
                            let new_sx = (cur_w / base_w).clamp(0.02, 32.0);
                            if ft.aspect_lock {
                                let ratio = ft.session.transform.scale_y.max(1e-4)
                                    / ft.session.transform.scale_x.max(1e-4);
                                ft.session.transform.scale_y = (new_sx * ratio).clamp(0.02, 32.0);
                            }
                            ft.session.transform.scale_x = new_sx;
                            ft.session.custom_quad = None;
                            ft.sync_pivot_to_anchor();
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::LinkChain,
                            Vec2::new(22.0, 22.0),
                            ft.aspect_lock,
                            s.tip_transform_aspect,
                        )
                        .clicked()
                        {
                            ft.aspect_lock = !ft.aspect_lock;
                        }
                        if sharp_scrubber(ui, "H", &mut cur_h, 1.0..=(ch * 4.0), "", 62.0) {
                            let new_sy = (cur_h / base_h).clamp(0.02, 32.0);
                            if ft.aspect_lock {
                                let ratio = ft.session.transform.scale_x.max(1e-4)
                                    / ft.session.transform.scale_y.max(1e-4);
                                ft.session.transform.scale_x = (new_sy * ratio).clamp(0.02, 32.0);
                            }
                            ft.session.transform.scale_y = new_sy;
                            ft.session.custom_quad = None;
                            ft.sync_pivot_to_anchor();
                            changed = true;
                        }
                        let prev_ang = ang;
                        if sharp_scrubber(
                            ui,
                            s.transform_angle,
                            &mut ang,
                            -180.0..=180.0,
                            "°",
                            68.0,
                        ) {
                            ft.rotate_by((ang - prev_ang).to_radians());
                            changed = true;
                        }
                        toolbar_divider(ui);
                        if sharp_icon_button(
                            ui,
                            PainterIcon::FlipHorizontal,
                            ICON_BTN_SIZE,
                            ft.session.transform.flip_h,
                            s.tip_transform_flip_h,
                        )
                        .clicked()
                        {
                            ft.session.transform.flip_h = !ft.session.transform.flip_h;
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::FlipVertical,
                            ICON_BTN_SIZE,
                            ft.session.transform.flip_v,
                            s.tip_transform_flip_v,
                        )
                        .clicked()
                        {
                            ft.session.transform.flip_v = !ft.session.transform.flip_v;
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::RotateClockwise,
                            ICON_BTN_SIZE,
                            false,
                            s.tip_transform_rot90,
                        )
                        .clicked()
                        {
                            ft.rotate_by(std::f32::consts::FRAC_PI_2);
                            changed = true;
                        }
                    }

                    if ft.vector_target.is_none() {
                        toolbar_divider(ui);
                        let interp_opts: Vec<(ResampleFilter, &str)> = ResampleFilter::ALL
                            .iter()
                            .map(|&f| (f, f.label()))
                            .collect();
                        let prev_filter = ft.session.filter;
                        sharp_dropdown_tipped(
                            ui,
                            "transform_interp_dd",
                            &mut ft.session.filter,
                            &interp_opts,
                            116.0,
                            s.tip_transform_interp,
                        );
                        if ft.session.filter != prev_filter {
                            changed = true;
                        }
                    }
                    toolbar_divider(ui);
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Layers,
                        ICON_BTN_SIZE,
                        false,
                        s.tip_transform_to_layer,
                    )
                    .clicked()
                    {
                        do_to_new_layer = true;
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Check,
                        ICON_BTN_SIZE,
                        true,
                        s.tip_transform_apply,
                    )
                    .clicked()
                    {
                        do_apply = true;
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::CancelCircle,
                        ICON_BTN_SIZE,
                        false,
                        s.tip_transform_cancel,
                    )
                    .clicked()
                    {
                        do_cancel = true;
                    }
                }
                if changed {
                    self.update_free_transform_preview();
                }
                if do_to_new_layer {
                    self.promote_free_transform_to_new_layer();
                } else if do_apply {
                    self.commit_free_transform();
                } else if do_cancel {
                    self.cancel_free_transform();
                }
                return;
            }

            let tool_icon = match state.active_tool {
                ToolId::SelectShape
                    if self.select_shape_tool.mode == PathSelectMode::DirectSelection =>
                {
                    PainterIcon::DirectSelect
                }
                ToolId::Eyedropper
                    if self.eyedropper_tool.sub_mode == EyedropperSubMode::Measure =>
                {
                    PainterIcon::Ruler
                }
                other => map_tool_icon(other),
            };
            let tool_tip = if state.active_tool == ToolId::SelectShape
                && self.select_shape_tool.mode == PathSelectMode::DirectSelection
            {
                format!("{} (Shift+A)", s.tool_edit_path)
            } else {
                tool_display_name_full(
                    s,
                    state.active_tool,
                    self.marquee_ellipse_mode,
                    self.lasso_mode,
                    self.magic_wand_mode,
                    self.clone_tool.mode,
                    self.blur_tool.mode,
                    self.dodge_tool.mode,
                )
            };
            let (ic_rect, ic_resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            paint_svg_icon(ui.painter(), ic_rect.shrink(2.0), tool_icon, p.accent_hover);
            ic_resp.on_hover_text(tool_tip);
            toolbar_divider(ui);

            match state.active_tool {
                ToolId::Crop => {
                    let doc_dims = state.active_document().map(|d| (d.id, d.width, d.height));
                    if let Some((doc_id, dw, dh)) = doc_dims {
                        self.crop_tool.ensure_doc(doc_id);
                        let aspect_opts: Vec<(CropAspectMode, &str)> = CropAspectMode::ALL
                            .iter()
                            .map(|&m| (m, m.label(s)))
                            .collect();
                        if sharp_dropdown_tipped(
                            ui,
                            "crop_aspect_dd",
                            &mut self.crop_tool.aspect_mode,
                            &aspect_opts,
                            92.0,
                            "Crop aspect ratio constraint",
                        ) && let Some(r) = self.crop_tool.rect
                            && let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh)
                        {
                            let w = r.width() as f32;
                            let target_h =
                                (w / ratio).round().clamp(1.0, (dh - r.y0) as f32) as u32;
                            self.crop_tool.rect = Some(PixelRect {
                                x0: r.x0,
                                y0: r.y0,
                                x1: r.x1,
                                y1: (r.y0 + target_h).min(dh),
                            });
                        }
                        toolbar_divider(ui);
                        sharp_checkbox(
                            ui,
                            &mut self.crop_tool.delete_cropped_pixels,
                            "Delete Cropped",
                        )
                        .on_hover_text(
                            "When unchecked (default), Crop shrinks the canvas non-destructively and keeps out-of-bounds Paint layer pixels intact",
                        );
                        toolbar_divider(ui);
                        let cur = self.crop_tool.rect.unwrap_or(PixelRect {
                            x0: 0,
                            y0: 0,
                            x1: dw,
                            y1: dh,
                        });
                        let mut x = cur.x0 as f32;
                        let mut y = cur.y0 as f32;
                        let mut w = cur.width() as f32;
                        let mut h = cur.height() as f32;
                        let mut edited = false;
                        if sharp_scrubber(
                            ui,
                            "X",
                            &mut x,
                            0.0..=(dw.saturating_sub(1) as f32),
                            "",
                            64.0,
                        ) {
                            edited = true;
                        }
                        if sharp_scrubber(
                            ui,
                            "Y",
                            &mut y,
                            0.0..=(dh.saturating_sub(1) as f32),
                            "",
                            64.0,
                        ) {
                            edited = true;
                        }
                        if sharp_scrubber(ui, "W", &mut w, 1.0..=(dw as f32), "", 68.0) {
                            if let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh) {
                                h = (w / ratio).clamp(1.0, dh as f32);
                            }
                            edited = true;
                        }
                        if sharp_scrubber(ui, "H", &mut h, 1.0..=(dh as f32), "", 68.0) {
                            if let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh) {
                                w = (h * ratio).clamp(1.0, dw as f32);
                            }
                            edited = true;
                        }
                        if edited {
                            let nx0 = (x.round() as u32).min(dw.saturating_sub(1));
                            let ny0 = (y.round() as u32).min(dh.saturating_sub(1));
                            let nx1 = (nx0 + (w.round() as u32).max(1)).min(dw);
                            let ny1 = (ny0 + (h.round() as u32).max(1)).min(dh);
                            self.crop_tool.rect = Some(PixelRect {
                                x0: nx0,
                                y0: ny0,
                                x1: nx1,
                                y1: ny1,
                            });
                        }
                        toolbar_divider(ui);
                        let has_crop = self.crop_tool.rect.is_some();
                        ui.add_enabled_ui(has_crop, |ui| {
                            if sharp_icon_button(
                                ui,
                                PainterIcon::Check,
                                ICON_BTN_SIZE,
                                true,
                                "Apply Crop (Enter)",
                            )
                            .clicked()
                                && let Some(rect) = self.crop_tool.rect
                            {
                                self.apply_document_crop(&ctx, state, rect, "Crop");
                            }
                            if sharp_icon_button(
                                ui,
                                PainterIcon::CancelCircle,
                                ICON_BTN_SIZE,
                                false,
                                "Cancel Crop (Esc)",
                            )
                            .clicked()
                            {
                                self.crop_tool.clear();
                            }
                        });
                    }
                }
                ToolId::Move => {
                    let unit_count = if let Some(doc) = state.active_document() {
                        self.sync_move_tool_scope(doc);
                        self.move_alignment_units(doc).len()
                    } else {
                        0
                    };
                    match render_move_toolbar(ui, s, &mut self.move_tool, unit_count) {
                        MoveToolbarAction::None => {}
                        MoveToolbarAction::StartTransform(mode) => {
                            self.begin_free_transform_in_mode(state, s, mode);
                        }
                        MoveToolbarAction::FlipHorizontal => {
                            self.commit_move_floating_selection();
                            self.apply_layer_quick_transform(
                                state,
                                s,
                                QuickTransformKind::FlipHorizontal,
                            );
                        }
                        MoveToolbarAction::FlipVertical => {
                            self.commit_move_floating_selection();
                            self.apply_layer_quick_transform(
                                state,
                                s,
                                QuickTransformKind::FlipVertical,
                            );
                        }
                        MoveToolbarAction::Rotate90Cw => {
                            self.commit_move_floating_selection();
                            self.apply_layer_quick_transform(
                                state,
                                s,
                                QuickTransformKind::Rotate90Cw,
                            );
                        }
                        MoveToolbarAction::Align(edge) => {
                            self.commit_move_floating_selection();
                            if let Some(doc) = state.active_document() {
                                self.apply_move_align(doc, edge);
                            }
                        }
                        MoveToolbarAction::Distribute(mode) => {
                            self.commit_move_floating_selection();
                            if let Some(doc) = state.active_document() {
                                self.apply_move_distribute(doc, mode);
                            }
                        }
                    }
                }
                ToolId::Zoom => {
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ZoomIn,
                        Vec2::new(24.0, 22.0),
                        !state.zoom_tool_zooms_out,
                        s.zoom_in,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: Some(false),
                            scrubby: None,
                        });
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ZoomOut,
                        Vec2::new(24.0, 22.0),
                        state.zoom_tool_zooms_out,
                        s.zoom_out,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: Some(true),
                            scrubby: None,
                        });
                    }
                    toolbar_divider(ui);
                    let mut scrubby = state.zoom_scrubby;
                    if sharp_checkbox(ui, &mut scrubby, s.scrubby_zoom)
                        .on_hover_text("Drag left/right on canvas to zoom smoothly")
                        .changed()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: None,
                            scrubby: Some(scrubby),
                        });
                    }
                    toolbar_divider(ui);
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ActualSize,
                        ICON_BTN_SIZE,
                        false,
                        "100% — Actual Pixels (Ctrl+1)",
                    )
                    .clicked()
                    {
                        self.set_active_zoom_pct(&ctx, state, 100.0);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::FitView,
                        ICON_BTN_SIZE,
                        false,
                        &format!("{} (Ctrl+0)", s.fit_canvas),
                    )
                    .clicked()
                    {
                        self.fit_active_doc(&ctx, state);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::FillScreen,
                        ICON_BTN_SIZE,
                        false,
                        s.fill_canvas,
                    )
                    .clicked()
                    {
                        self.fill_active_doc(&ctx, state);
                    }
                }
                ToolId::Hand => {
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ActualSize,
                        ICON_BTN_SIZE,
                        false,
                        "100% — Actual Pixels (Ctrl+1)",
                    )
                    .clicked()
                    {
                        self.set_active_zoom_pct(&ctx, state, 100.0);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::FitView,
                        ICON_BTN_SIZE,
                        false,
                        &format!("{} (Ctrl+0)", s.fit_canvas),
                    )
                    .clicked()
                    {
                        self.fit_active_doc(&ctx, state);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::FillScreen,
                        ICON_BTN_SIZE,
                        false,
                        s.fill_canvas,
                    )
                    .clicked()
                    {
                        self.fill_active_doc(&ctx, state);
                    }
                }
                ToolId::RotateView => {
                    let cur_angle = state
                        .active_doc_id
                        .and_then(|id| self.views_by_doc.get(&id))
                        .map(|v| v.angle_deg)
                        .unwrap_or(0.0);
                    let mut ang = cur_angle as f32;
                    if sharp_scrubber(ui, s.rotation_angle, &mut ang, -180.0..=180.0, "°", 112.0) {
                        self.set_active_rotation(state, ang as f64);
                    }
                    toolbar_divider(ui);
                    if sharp_icon_button(
                        ui,
                        PainterIcon::RotateView,
                        ICON_BTN_SIZE,
                        false,
                        s.reset_rotation,
                    )
                    .clicked()
                    {
                        self.set_active_rotation(state, 0.0);
                    }
                }
                ToolId::MarqueeRect | ToolId::Lasso | ToolId::MagicWand => {
                    if state.active_tool == ToolId::MarqueeRect {
                        let opts = [(false, s.tool_marquee_rect), (true, s.tool_marquee_ellipse)];
                        sharp_dropdown_tipped(
                            ui,
                            "marquee_mode_dd",
                            &mut self.marquee_ellipse_mode,
                            &opts,
                            132.0,
                            "Switch between Rectangular and Elliptical Marquee",
                        );
                        toolbar_divider(ui);
                    } else if state.active_tool == ToolId::Lasso {
                        let prev = self.lasso_mode;
                        let opts = [
                            (LassoToolMode::Freehand, s.tool_lasso),
                            (LassoToolMode::Polygonal, s.tool_lasso_poly),
                            (LassoToolMode::Magnetic, s.tool_lasso_magnetic),
                            (LassoToolMode::Bezier, s.tool_lasso_bezier),
                        ];
                        sharp_dropdown_tipped(
                            ui,
                            "lasso_mode_dd",
                            &mut self.lasso_mode,
                            &opts,
                            136.0,
                            "Switch Lasso mode (Shift+L to cycle)",
                        );
                        if self.lasso_mode != prev {
                            self.polygonal_lasso_points.clear();
                            self.lasso_points.clear();
                            self.bezier_sel_nodes.clear();
                            self.bezier_sel_dragging = false;
                            self.magnetic_edge_map = None;
                        }
                        if self.lasso_mode == LassoToolMode::Magnetic {
                            toolbar_divider(ui);
                            let mut w_f = self.magnetic_width_px as f32;
                            if sharp_scrubber(ui, s.opt_width_px, &mut w_f, 4.0..=32.0, " px", 92.0)
                            {
                                self.magnetic_width_px = w_f.round().clamp(4.0, 32.0) as i32;
                            }
                        }
                        toolbar_divider(ui);
                    } else if state.active_tool == ToolId::MagicWand {
                        let prev = self.magic_wand_mode;
                        let opts = [
                            (MagicWandToolMode::MagicWand, s.tool_magic_wand),
                            (MagicWandToolMode::SimilarColor, s.tool_similar_color),
                            (MagicWandToolMode::QuickSelection, s.tool_quick_selection),
                        ];
                        sharp_dropdown_tipped(
                            ui,
                            "wand_mode_dd",
                            &mut self.magic_wand_mode,
                            &opts,
                            148.0,
                            "Switch Wand / Similar Color / Quick Selection (Shift+W to cycle)",
                        );
                        if self.magic_wand_mode != prev {
                            match self.magic_wand_mode {
                                MagicWandToolMode::MagicWand => self.wand_contiguous = true,
                                MagicWandToolMode::SimilarColor => self.wand_contiguous = false,
                                MagicWandToolMode::QuickSelection => {}
                            }
                        }
                        toolbar_divider(ui);
                    }

                    let mut op = state.selection_op;
                    let op_opts = [
                        (SelectionOp::Replace, s.sel_op_replace),
                        (SelectionOp::Add, s.sel_op_add),
                        (SelectionOp::Subtract, s.sel_op_sub),
                        (SelectionOp::Intersect, s.sel_op_intersect),
                    ];
                    if sharp_dropdown_tipped(
                        ui,
                        "sel_op_dd",
                        &mut op,
                        &op_opts,
                        92.0,
                        "Selection combination mode (Shift = Add, Alt = Subtract, Shift+Alt = Intersect)",
                    ) {
                        self.dispatch(AppCommand::SetSelectionOptions {
                            op: Some(op),
                            wand_tolerance: None,
                        });
                    }

                    toolbar_divider(ui);
                    if state.active_tool == ToolId::MagicWand {
                        if self.magic_wand_mode == MagicWandToolMode::QuickSelection {
                            sharp_scrubber(
                                ui,
                                s.opt_size,
                                &mut self.quick_select_radius,
                                4.0..=200.0,
                                " px",
                                96.0,
                            );
                            toolbar_divider(ui);
                            sharp_scrubber(
                                ui,
                                s.sel_tolerance,
                                &mut self.quick_select_tolerance,
                                1.0..=100.0,
                                "",
                                96.0,
                            );
                            toolbar_divider(ui);
                            let mut edge_pct = self.quick_select_edge_sensitivity * 100.0;
                            if sharp_scrubber(
                                ui,
                                s.opt_edge_sensitivity,
                                &mut edge_pct,
                                0.0..=100.0,
                                "%",
                                92.0,
                            ) {
                                self.quick_select_edge_sensitivity =
                                    (edge_pct / 100.0).clamp(0.0, 1.0);
                            }
                            toolbar_divider(ui);
                            sharp_checkbox(
                                ui,
                                &mut self.wand_sample_all_layers,
                                s.sel_sample_all_layers,
                            )
                            .on_hover_text("Sample colors across all visible layers");
                        } else {
                            let mut tol = state.wand_tolerance as f32;
                            if sharp_scrubber(ui, s.sel_tolerance, &mut tol, 0.0..=255.0, "", 104.0)
                            {
                                self.dispatch(AppCommand::SetSelectionOptions {
                                    op: None,
                                    wand_tolerance: Some(tol.round() as u8),
                                });
                            }
                            toolbar_divider(ui);
                            if sharp_checkbox(ui, &mut self.wand_contiguous, s.sel_contiguous)
                                .on_hover_text("Select only adjacent connected pixels")
                                .changed()
                            {
                                self.magic_wand_mode = if self.wand_contiguous {
                                    MagicWandToolMode::MagicWand
                                } else {
                                    MagicWandToolMode::SimilarColor
                                };
                            }
                            ui.add_space(4.0);
                            sharp_checkbox(
                                ui,
                                &mut self.wand_sample_all_layers,
                                s.sel_sample_all_layers,
                            )
                            .on_hover_text("Sample colors across all visible layers");
                            ui.add_space(4.0);
                            sharp_checkbox(ui, &mut self.selection_anti_alias, s.sel_anti_alias)
                                .on_hover_text("Smooth jagged diagonal and curved selection edges");
                        }
                    } else {
                        sharp_checkbox(ui, &mut self.selection_anti_alias, s.sel_anti_alias)
                            .on_hover_text("Smooth jagged diagonal and curved selection edges");
                        toolbar_divider(ui);
                        sharp_scrubber(
                            ui,
                            s.sel_feather_px,
                            &mut self.selection_feather_px,
                            0.0..=64.0,
                            " px",
                            104.0,
                        );
                    }

                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        s.sel_deselect,
                        Some(PainterIcon::CancelCircle),
                        ButtonVariant::Secondary,
                        Vec2::new(82.0, 22.0),
                    )
                    .on_hover_text("Clear active selection (Ctrl+D)")
                    .clicked()
                    {
                        self.deselect_active(state);
                    }
                }
                ToolId::Eyedropper => {
                    if self.eyedropper_tool.sub_mode == EyedropperSubMode::Measure {
                        let dpi = state
                            .active_document()
                            .map(|d| d.dpi as f32)
                            .unwrap_or(72.0);
                        render_measure_options(ui, &mut self.eyedropper_tool, dpi, s);
                    } else {
                        render_eyedropper_options(ui, &mut self.eyedropper_tool, s);
                    }
                }
                ToolId::Fill => {
                    render_fill_options(ui, &mut self.fill_tool, s);
                }
                ToolId::Gradient => {
                    let out = render_gradient_options(
                        ui,
                        &mut self.gradient_tool,
                        state.fg_color,
                        state.bg_color,
                        self.active_gradient_editor.is_some(),
                        self.active_gradient_manager.is_some(),
                        s,
                    );
                    if out.open_editor {
                        let def_name = match self.gradient_tool.active_preset {
                            GradientPresetRef::Detached => String::new(),
                            _ => format!("{} Copy", self.gradient_tool.active_preset_label(s)),
                        };
                        self.active_gradient_editor = Some(GradientEditorDialogState::open(
                            self.gradient_tool.stops.clone(),
                            self.gradient_tool.selected_stop,
                            self.gradient_tool.active_preset,
                            self.gradient_tool.reverse,
                            def_name,
                        ));
                    }
                    if out.open_manager {
                        self.active_gradient_manager = Some(GradientManagerDialogState::open(
                            self.gradient_tool.active_preset,
                        ));
                    }
                    if out.apply {
                        self.commit_gradient_live_draft(state);
                    } else if out.cancel {
                        self.cancel_gradient_live_draft();
                    } else if out.params_changed && self.gradient_tool.live_draft.is_some() {
                        self.update_gradient_live_preview(state);
                    }
                }
                ToolId::Shape => {
                    render_shape_options(ui, &mut self.shape_tool, &mut self.vector_draw_target, s);
                }
                ToolId::Pen => {
                    let pen_out =
                        render_pen_options(ui, &mut self.pen_tool, &mut self.vector_draw_target, s);
                    if pen_out.commit_draft {
                        if let Some(doc) = state.active_document() {
                            let closed =
                                self.pen_tool.draft_nodes.len() >= 3 && self.pen_tool.fill_enabled;
                            self.commit_pen_draft(doc, state, closed, s);
                        } else {
                            self.pen_tool.clear_draft();
                        }
                    } else if pen_out.cancel_draft {
                        self.pen_tool.clear_draft();
                    }
                    ui.separator();
                    let has_vec_paths = state.active_document().is_some_and(|doc| {
                        doc.layers
                            .iter()
                            .find(|l| l.id == doc.active_layer_id)
                            .is_some_and(|l| l.kind == LayerNodeKind::Vector)
                            && self
                                .vector_layers
                                .get(&doc.active_layer_id)
                                .is_some_and(|v| !v.is_empty())
                    });
                    if ui
                        .add_enabled_ui(has_vec_paths, |ui| {
                            sharp_button(
                                ui,
                                "Stroke Brush",
                                Some(PainterIcon::Brush),
                                ButtonVariant::Secondary,
                                Vec2::new(104.0, 22.0),
                            )
                            .on_hover_text(
                                "Stroke vector paths onto a new raster layer using the active Brush Style / 3-Slice Art Ribbon",
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.stroke_vector_paths_with_brush(state);
                    }
                }
                ToolId::Clone => {
                    let mut sz = state.brush_size as f32;
                    let mut hd = state.brush_hardness as f32;
                    let mut op = state.brush_opacity as f32;
                    let (sz_c, hd_c, op_c) = render_clone_toolbar(
                        ui,
                        s,
                        &mut self.clone_tool,
                        &mut sz,
                        &mut hd,
                        &mut op,
                    );
                    if sz_c || hd_c || op_c {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: sz_c.then_some(sz.round() as u16),
                            hardness: hd_c.then_some(hd.round() as u8),
                            opacity: op_c.then_some(op.round() as u8),
                            flow: None,
                        });
                    }
                }
                ToolId::Blur => {
                    let mut sz = state.brush_size as f32;
                    let mut hd = state.brush_hardness as f32;
                    let (sz_c, hd_c) =
                        render_blur_brush_toolbar(ui, s, &mut self.blur_tool, &mut sz, &mut hd);
                    if sz_c || hd_c {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: sz_c.then_some(sz.round() as u16),
                            hardness: hd_c.then_some(hd.round() as u8),
                            opacity: None,
                            flow: None,
                        });
                    }
                }
                ToolId::Dodge => {
                    let mut sz = state.brush_size as f32;
                    let mut hd = state.brush_hardness as f32;
                    let (sz_c, hd_c) =
                        render_dodge_toolbar(ui, s, &mut self.dodge_tool, &mut sz, &mut hd);
                    if sz_c || hd_c {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: sz_c.then_some(sz.round() as u16),
                            hardness: hd_c.then_some(hd.round() as u8),
                            opacity: None,
                            flow: None,
                        });
                    }
                }
                ToolId::Text => {
                    let has_draft = state
                        .active_doc_id
                        .is_some_and(|did| self.text_tool.has_draft(did));
                    let out = render_text_toolbar(ui, s, &mut self.text_tool, has_draft);
                    if out.commit
                        && let Some(doc) = state.active_document()
                    {
                        self.text_tool
                            .ensure_preview(ui.ctx(), state.fg_color, state.bg_color);
                        self.commit_text_draft(doc, state, s);
                    } else if out.cancel {
                        if let Some(doc) = state.active_document() {
                            self.cancel_text_draft(doc);
                        } else {
                            self.text_tool.clear_draft();
                        }
                    }
                }
                ToolId::SelectShape => {
                    let active_layer = state
                        .active_document()
                        .and_then(|doc| doc.layers.iter().find(|l| l.id == doc.active_layer_id));
                    let is_vector =
                        active_layer.is_some_and(|layer| layer.kind == LayerNodeKind::Vector);
                    if is_vector && let Some(doc) = state.active_document() {
                        self.sync_select_shape_scope(doc);
                    }
                    let (items, selected_ids) = if is_vector {
                        let layer_id = active_layer.map(|layer| layer.id).unwrap_or_default();
                        let items = self
                            .vector_layers
                            .get(&layer_id)
                            .cloned()
                            .unwrap_or_default();
                        (items, self.select_shape_tool.selected_ids.clone())
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                        self.select_shape_tool.prune_nodes(&items);
                        let sel_nodes = self.select_shape_tool.selected_nodes.clone();
                        let sel_seg = self.select_shape_tool.selected_segment;
                        if let Some(action) = render_direct_select_options(
                            ui,
                            &mut self.select_shape_tool.edit_path_sub_mode,
                            &items,
                            &sel_nodes,
                            sel_seg,
                            s,
                        ) {
                            self.apply_direct_select_inspector_action(state, action);
                        }
                        // Compact Fill / Stroke / Width editing right inside Edit Path
                        let mut style_ids: Vec<u64> = Vec::new();
                        if let Some((sid, _, _)) = sel_seg {
                            style_ids.push(sid);
                        }
                        for &(iid, _) in &sel_nodes {
                            if !style_ids.contains(&iid) {
                                style_ids.push(iid);
                            }
                        }
                        if style_ids.is_empty() {
                            style_ids = selected_ids.clone();
                        }
                        if style_ids.is_empty() && items.len() == 1 {
                            style_ids.push(items[0].id);
                        }
                        let style_targets: Vec<&VectorShapeItem> = items
                            .iter()
                            .filter(|it| !it.is_text() && style_ids.contains(&it.id))
                            .collect();
                        if !style_targets.is_empty() {
                            toolbar_divider(ui);
                            if let Some(style_action) = render_vector_style_controls(
                                ui,
                                "edit_path",
                                &style_targets,
                                state.fg_color,
                                state.bg_color,
                                true,
                                s,
                            ) {
                                let prev_sel = self.select_shape_tool.selected_ids.clone();
                                self.select_shape_tool.selected_ids = style_ids;
                                self.apply_select_shape_inspector_action(state, s, style_action);
                                if !prev_sel.is_empty() {
                                    self.select_shape_tool.selected_ids = prev_sel;
                                }
                            }
                        }
                    } else if let Some(action) = render_select_shape_options(
                        ui,
                        &items,
                        &selected_ids,
                        state.fg_color,
                        state.bg_color,
                        s,
                    ) {
                        self.apply_select_shape_inspector_action(state, s, action);
                    }
                    if is_vector && !items.is_empty() {
                        ui.separator();
                        if sharp_button(
                            ui,
                            "Stroke Brush",
                            Some(PainterIcon::Brush),
                            ButtonVariant::Secondary,
                            Vec2::new(104.0, 22.0),
                        )
                        .on_hover_text(
                            "Stroke selected vector paths (or all paths on layer) using the active Brush Style / 3-Slice Art Ribbon",
                        )
                        .clicked()
                        {
                            self.stroke_vector_paths_with_brush(state);
                        }
                    }
                }
                _ => {
                    // Unified 3-surface Brush Studio toolbar (Read-only Preset Dropdown + Brush Style + Manage Presets)
                    let builtins = builtin_brush_entries();
                    let cur_spec = current_ui_brush_spec(
                        state,
                        &self.brush_style,
                        &self.active_brush_custom_tip,
                        &self.active_art_ribbon,
                    );
                    let active_label = match self.active_brush_preset {
                        BrushPresetRef::BuiltIn(idx) => BUILTIN_BRUSH_PRESETS
                            .get(idx)
                            .map(|p| p.name.to_owned())
                            .unwrap_or_else(|| "Hard Round".to_owned()),
                        BrushPresetRef::Custom(idx) => self
                            .custom_brush_presets
                            .get(idx)
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| "Custom".to_owned()),
                        BrushPresetRef::Detached => "Custom (Unsaved)".to_owned(),
                    };
                    if let Some(picked) = brush_preset_dropdown(
                        ui,
                        &cur_spec,
                        &active_label,
                        self.active_brush_preset,
                        &builtins,
                        &self.custom_brush_presets,
                    ) {
                        match picked {
                            BrushPresetRef::BuiltIn(idx) => {
                                if let Some(bp) = BUILTIN_BRUSH_PRESETS.get(idx) {
                                    self.active_brush_preset = BrushPresetRef::BuiltIn(idx);
                                    self.brush_style = bp.style_config();
                                    save_active_brush_style(
                                        &self.host.paths.config_dir,
                                        &self.brush_style,
                                    );
                                    self.active_brush_custom_tip = None;
                                    self.active_art_ribbon = None;
                                    self.apply_builtin_preset(bp.id);
                                }
                            }
                            BrushPresetRef::Custom(idx) => {
                                if let Some(cp) = self.custom_brush_presets.get(idx).cloned() {
                                    self.active_brush_preset = BrushPresetRef::Custom(idx);
                                    self.brush_style = style_config_from_ui_spec(&cp.spec);
                                    save_active_brush_style(
                                        &self.host.paths.config_dir,
                                        &self.brush_style,
                                    );
                                    self.active_brush_custom_tip =
                                        custom_tip_from_ui(&cp.spec.custom_tip);
                                    self.active_art_ribbon =
                                        art_ribbon_from_ui(&cp.spec.art_ribbon_image);
                                    self.dispatch(apply_ui_brush_spec_command(
                                        format!("custom_{idx}"),
                                        &cp.spec,
                                    ));
                                }
                            }
                            BrushPresetRef::Detached => {}
                        }
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Sliders,
                        Vec2::new(24.0, 22.0),
                        self.active_brush_style_dialog.is_some(),
                        "Brush Style & Dynamics...",
                    )
                    .clicked()
                    {
                        let def_name = match self.active_brush_preset {
                            BrushPresetRef::Detached => String::new(),
                            _ => format!("{active_label} Copy"),
                        };
                        self.active_brush_style_dialog = Some(BrushStyleDialogState::open(
                            cur_spec,
                            self.active_brush_preset,
                            def_name,
                        ));
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Settings,
                        Vec2::new(24.0, 22.0),
                        self.active_brush_manager_dialog.is_some(),
                        "Manage Brush Presets...",
                    )
                    .clicked()
                    {
                        self.active_brush_manager_dialog =
                            Some(BrushManagerDialogState::open(self.active_brush_preset));
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Eraser,
                        Vec2::new(24.0, 22.0),
                        state.eraser_mode || state.active_tool == ToolId::Eraser,
                        s.brush_eraser_mode_tip,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::ToggleEraserMode);
                    }
                    toolbar_divider(ui);
                    let mut size = state.brush_size as f32;
                    if sharp_scrubber(ui, s.opt_size, &mut size, 1.0..=500.0, " px", 86.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: Some(size.round() as u16),
                            hardness: None,
                            opacity: None,
                            flow: None,
                        });
                    }
                    let mut hardness = state.brush_hardness as f32;
                    if sharp_scrubber(ui, s.opt_hardness, &mut hardness, 0.0..=100.0, "%", 96.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: Some(hardness.round() as u8),
                            opacity: None,
                            flow: None,
                        });
                    }
                    let mut opacity = state.brush_opacity as f32;
                    if sharp_scrubber(ui, s.opt_opacity, &mut opacity, 0.0..=100.0, "%", 92.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: None,
                            opacity: Some(opacity.round() as u8),
                            flow: None,
                        });
                    }
                    let mut flow = state.brush_flow as f32;
                    if sharp_scrubber(ui, s.opt_flow, &mut flow, 0.0..=100.0, "%", 82.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: None,
                            opacity: None,
                            flow: Some(flow.round() as u8),
                        });
                    }
                    let mut smooth = state.brush_smoothing_pct as f32;
                    if sharp_scrubber(ui, s.brush_smoothing, &mut smooth, 0.0..=100.0, "%", 90.0) {
                        self.dispatch(AppCommand::SetBrushTipOptions {
                            tip_shape: None,
                            spacing_pct: None,
                            roundness_pct: None,
                            angle_deg: None,
                            smoothing_mode: None,
                            smoothing_pct: Some(smooth.round() as u8),
                        });
                    }
                    toolbar_divider(ui);
                    let sym_opts = [
                        (SymmetryMode::Off, s.symmetry_off),
                        (SymmetryMode::Vertical, s.symmetry_vertical),
                        (SymmetryMode::Horizontal, s.symmetry_horizontal),
                        (SymmetryMode::DualAxis, s.symmetry_dual),
                        (SymmetryMode::Radial, s.symmetry_radial),
                    ];
                    let prev_sym_mode = self.brush_symmetry.mode;
                    if sharp_dropdown_tipped(
                        ui,
                        "brush_sym_dd",
                        &mut self.brush_symmetry.mode,
                        &sym_opts,
                        88.0,
                        s.symmetry_label,
                    ) && prev_sym_mode == SymmetryMode::Off
                        && self.brush_symmetry.is_active()
                        && let Some(doc) = state.active_document()
                    {
                        self.brush_symmetry.axis_x = doc.width as f32 * 0.5;
                        self.brush_symmetry.axis_y = doc.height as f32 * 0.5;
                    }
                    if self.brush_symmetry.mode == SymmetryMode::Radial {
                        let mut segs = self.brush_symmetry.clamped_radial_segments() as f32;
                        if sharp_scrubber(ui, "N", &mut segs, 2.0..=16.0, "", 54.0) {
                            self.brush_symmetry.radial_segments =
                                segs.round().clamp(2.0, 16.0) as u8;
                        }
                    }
                    if self.brush_symmetry.is_active()
                        && sharp_icon_button(
                            ui,
                            PainterIcon::AlignCenterH,
                            Vec2::new(24.0, 22.0),
                            false,
                            "Reset symmetry axis to canvas center",
                        )
                        .clicked()
                        && let Some(doc) = state.active_document()
                    {
                        self.brush_symmetry.axis_x = doc.width as f32 * 0.5;
                        self.brush_symmetry.axis_y = doc.height as f32 * 0.5;
                    }
                }
            }
        });
    }

    pub(super) fn render_tool_rail(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        prefs: &PreferencesState,
        s: &Strings,
    ) {
        let ctx = ui.ctx().clone();
        let two_cols = prefs.tool_rail_two_columns;
        let bottom_reserved = if two_cols { 88.0 } else { 78.0 };
        let mut dbl_tool: Option<ToolId> = None;
        let mut open_picker_target: Option<ColorPickTarget> = None;
        let mut selected_tool: Option<ToolId> = None;
        let mut trigger_transform_mode: Option<TransformMode> = None;
        let is_free_transform = self.free_transform.is_some();
        let mut next_marquee_ellipse = self.marquee_ellipse_mode;
        let mut next_lasso_mode = self.lasso_mode;
        let mut next_wand_mode = self.magic_wand_mode;
        let mut next_clone_mode = self.clone_tool.mode;
        let mut next_blur_mode = self.blur_tool.mode;
        let mut next_dodge_mode = self.dodge_tool.mode;
        let mut next_shape_kind = self.shape_tool.kind;
        let mut next_path_mode = self.select_shape_tool.mode;
        let mut next_edit_path_sub_mode = self.select_shape_tool.edit_path_sub_mode;
        let mut next_eyedropper_sub_mode = self.eyedropper_tool.sub_mode;

        let toggled_cols = dock_tool_rail_left_with_toggle(
            ui,
            two_cols,
            s.tool_rail_toggle_cols,
            bottom_reserved,
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                let btn_size = Vec2::splat(30.0);

                #[derive(Clone, Copy, PartialEq, Eq)]
                enum ToolRailEntry {
                    Tool(ToolId),
                    Transform,
                    EditPath,
                }

                const RAIL_GROUPS: &[&[ToolRailEntry]] = &[
                    &[
                        ToolRailEntry::Tool(ToolId::Move),
                        ToolRailEntry::Transform,
                        ToolRailEntry::Tool(ToolId::MarqueeRect),
                        ToolRailEntry::Tool(ToolId::Lasso),
                        ToolRailEntry::Tool(ToolId::MagicWand),
                        ToolRailEntry::Tool(ToolId::Crop),
                    ],
                    &[
                        ToolRailEntry::Tool(ToolId::Eyedropper),
                        ToolRailEntry::Tool(ToolId::Brush),
                        ToolRailEntry::Tool(ToolId::Eraser),
                        ToolRailEntry::Tool(ToolId::Fill),
                        ToolRailEntry::Tool(ToolId::Gradient),
                        ToolRailEntry::Tool(ToolId::Clone),
                        ToolRailEntry::Tool(ToolId::Blur),
                        ToolRailEntry::Tool(ToolId::Dodge),
                    ],
                    &[
                        ToolRailEntry::Tool(ToolId::SelectShape),
                        ToolRailEntry::EditPath,
                        ToolRailEntry::Tool(ToolId::Pen),
                        ToolRailEntry::Tool(ToolId::Text),
                        ToolRailEntry::Tool(ToolId::Shape),
                    ],
                    &[
                        ToolRailEntry::Tool(ToolId::Hand),
                        ToolRailEntry::Tool(ToolId::RotateView),
                        ToolRailEntry::Tool(ToolId::Zoom),
                    ],
                ];

                let mut render_entry = |ui: &mut Ui, entry: ToolRailEntry| {
                    if entry == ToolRailEntry::Transform {
                        let tip = format!("{} (Ctrl+T)", s.tool_transform);
                        let r = sharp_tool_button_flyout(
                            ui,
                            PainterIcon::Transform,
                            btn_size,
                            is_free_transform,
                            true,
                            &tip,
                        );
                        if r.clicked() {
                            trigger_transform_mode = Some(TransformMode::Free);
                        }
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for (mode, lbl) in [
                                (TransformMode::Free, s.menu_free_transform),
                                (TransformMode::Skew, s.tip_transform_skew),
                                (TransformMode::Distort, s.tip_transform_distort),
                                (TransformMode::Perspective, s.tip_transform_perspective),
                                (TransformMode::Warp, s.tip_transform_warp),
                            ] {
                                if sharp_menu_selectable_item(ui, lbl, false) {
                                    trigger_transform_mode = Some(mode);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                        return;
                    }
                    if entry == ToolRailEntry::EditPath {
                        let (ep_icon, ep_label) = match next_edit_path_sub_mode {
                            EditPathSubMode::Select => {
                                (PainterIcon::DirectSelect, s.tool_edit_path)
                            }
                            EditPathSubMode::AddNode => {
                                (PainterIcon::NodeAdd, s.tool_edit_path_add)
                            }
                            EditPathSubMode::DeleteNode => {
                                (PainterIcon::NodeDelete, s.tool_edit_path_delete)
                            }
                            EditPathSubMode::SlicePath => {
                                (PainterIcon::PathSlice, s.tool_edit_path_slice)
                            }
                            EditPathSubMode::ConvertPoint => {
                                (PainterIcon::NodeCusp, s.tool_edit_path_convert)
                            }
                        };
                        let tip = format!("{ep_label} (Shift+A)");
                        let active = !is_free_transform
                            && state.active_tool == ToolId::SelectShape
                            && next_path_mode == PathSelectMode::DirectSelection;
                        let r = sharp_tool_button_flyout(ui, ep_icon, btn_size, active, true, &tip);
                        if r.clicked() {
                            next_path_mode = PathSelectMode::DirectSelection;
                            selected_tool = Some(ToolId::SelectShape);
                        }
                        r.context_menu(|ui| {
                            ui.set_width(216.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for (sub, lbl) in [
                                (EditPathSubMode::Select, s.tool_edit_path),
                                (EditPathSubMode::AddNode, s.tool_edit_path_add),
                                (EditPathSubMode::DeleteNode, s.tool_edit_path_delete),
                                (EditPathSubMode::SlicePath, s.tool_edit_path_slice),
                                (EditPathSubMode::ConvertPoint, s.tool_edit_path_convert),
                            ] {
                                if sharp_menu_selectable_item(
                                    ui,
                                    lbl,
                                    next_edit_path_sub_mode == sub,
                                ) {
                                    next_edit_path_sub_mode = sub;
                                    next_path_mode = PathSelectMode::DirectSelection;
                                    selected_tool = Some(ToolId::SelectShape);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                        return;
                    }
                    let ToolRailEntry::Tool(tool) = entry else {
                        return;
                    };
                    let has_flyout = matches!(
                        tool,
                        ToolId::MarqueeRect
                            | ToolId::Lasso
                            | ToolId::MagicWand
                            | ToolId::Eyedropper
                            | ToolId::Clone
                            | ToolId::Blur
                            | ToolId::Dodge
                            | ToolId::Shape
                    );
                    let tip = if tool == ToolId::SelectShape {
                        format!("{} (A)", s.tool_select_shape)
                    } else if tool == ToolId::Eyedropper
                        && next_eyedropper_sub_mode == EyedropperSubMode::Measure
                    {
                        format!("{} (I)", s.tool_measure)
                    } else {
                        tool_display_name_full(
                            s,
                            tool,
                            next_marquee_ellipse,
                            next_lasso_mode,
                            next_wand_mode,
                            next_clone_mode,
                            next_blur_mode,
                            next_dodge_mode,
                        )
                    };
                    let icon = match tool {
                        ToolId::MarqueeRect if next_marquee_ellipse => PainterIcon::MarqueeEllipse,
                        ToolId::Lasso => match next_lasso_mode {
                            LassoToolMode::Freehand => PainterIcon::Lasso,
                            LassoToolMode::Polygonal => PainterIcon::LassoPolygonal,
                            LassoToolMode::Magnetic => PainterIcon::LassoMagnetic,
                            LassoToolMode::Bezier => PainterIcon::LassoBezier,
                        },
                        ToolId::MagicWand => match next_wand_mode {
                            MagicWandToolMode::MagicWand => PainterIcon::MagicWand,
                            MagicWandToolMode::SimilarColor => PainterIcon::SimilarColor,
                            MagicWandToolMode::QuickSelection => PainterIcon::QuickSelect,
                        },
                        ToolId::Eyedropper => match next_eyedropper_sub_mode {
                            EyedropperSubMode::Eyedropper => PainterIcon::Eyedropper,
                            EyedropperSubMode::Measure => PainterIcon::Ruler,
                        },
                        ToolId::Clone => match next_clone_mode {
                            CloneToolMode::CloneStamp => PainterIcon::CloneStamp,
                            CloneToolMode::PatternStamp => PainterIcon::PatternStamp,
                            CloneToolMode::SpotHealing => PainterIcon::SpotHealing,
                        },
                        ToolId::Blur => match next_blur_mode {
                            BlurBrushMode::Blur => PainterIcon::BlurDrop,
                            BlurBrushMode::Sharpen => PainterIcon::SharpenTriangle,
                            BlurBrushMode::Smudge => PainterIcon::SmudgeFinger,
                        },
                        ToolId::Dodge => match next_dodge_mode {
                            DodgeBurnMode::Dodge => PainterIcon::DodgeSun,
                            DodgeBurnMode::Burn => PainterIcon::BurnMoon,
                            DodgeBurnMode::SpongeSaturate | DodgeBurnMode::SpongeDesaturate => {
                                PainterIcon::Sponge
                            }
                        },
                        ToolId::Shape => match next_shape_kind {
                            ShapeKind::Ellipse => PainterIcon::ShapeEllipse,
                            ShapeKind::Line => PainterIcon::ShapeLine,
                            ShapeKind::Polygon | ShapeKind::Star => PainterIcon::ShapePolygon,
                            ShapeKind::Rectangle | ShapeKind::RoundedRect => PainterIcon::ShapeTool,
                        },
                        ToolId::SelectShape => PainterIcon::SelectShape,
                        _ => map_tool_icon(tool),
                    };
                    let is_active = !is_free_transform
                        && state.active_tool == tool
                        && (tool != ToolId::SelectShape
                            || next_path_mode == PathSelectMode::PathSelection);
                    let r =
                        sharp_tool_button_flyout(ui, icon, btn_size, is_active, has_flyout, &tip);
                    if r.double_clicked() {
                        dbl_tool = Some(tool);
                    } else if r.clicked() {
                        if tool == ToolId::SelectShape {
                            next_path_mode = PathSelectMode::PathSelection;
                        }
                        selected_tool = Some(tool);
                    }
                    if tool == ToolId::MarqueeRect {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_marquee_rect,
                                !next_marquee_ellipse,
                            ) {
                                next_marquee_ellipse = false;
                                selected_tool = Some(ToolId::MarqueeRect);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_marquee_ellipse,
                                next_marquee_ellipse,
                            ) {
                                next_marquee_ellipse = true;
                                selected_tool = Some(ToolId::MarqueeRect);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Lasso {
                        r.context_menu(|ui| {
                            ui.set_width(210.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for (mode, label) in [
                                (LassoToolMode::Freehand, s.tool_lasso),
                                (LassoToolMode::Polygonal, s.tool_lasso_poly),
                                (LassoToolMode::Magnetic, s.tool_lasso_magnetic),
                                (LassoToolMode::Bezier, s.tool_lasso_bezier),
                            ] {
                                if sharp_menu_selectable_item(ui, label, next_lasso_mode == mode) {
                                    next_lasso_mode = mode;
                                    selected_tool = Some(ToolId::Lasso);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::MagicWand {
                        r.context_menu(|ui| {
                            ui.set_width(220.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for (mode, label) in [
                                (MagicWandToolMode::MagicWand, s.tool_magic_wand),
                                (MagicWandToolMode::SimilarColor, s.tool_similar_color),
                                (MagicWandToolMode::QuickSelection, s.tool_quick_selection),
                            ] {
                                if sharp_menu_selectable_item(ui, label, next_wand_mode == mode) {
                                    next_wand_mode = mode;
                                    selected_tool = Some(ToolId::MagicWand);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Clone {
                        r.context_menu(|ui| {
                            ui.set_width(210.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for (mode, label) in [
                                (CloneToolMode::CloneStamp, s.tool_clone),
                                (CloneToolMode::PatternStamp, s.tool_pattern_stamp),
                                (CloneToolMode::SpotHealing, s.tool_spot_healing),
                            ] {
                                if sharp_menu_selectable_item(ui, label, next_clone_mode == mode) {
                                    next_clone_mode = mode;
                                    selected_tool = Some(ToolId::Clone);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Blur {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for (mode, label) in [
                                (BlurBrushMode::Blur, s.tool_blur),
                                (BlurBrushMode::Sharpen, s.tool_sharpen),
                                (BlurBrushMode::Smudge, s.tool_smudge),
                            ] {
                                if sharp_menu_selectable_item(ui, label, next_blur_mode == mode) {
                                    next_blur_mode = mode;
                                    selected_tool = Some(ToolId::Blur);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Dodge {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for (mode, label) in [
                                (DodgeBurnMode::Dodge, s.tool_dodge),
                                (DodgeBurnMode::Burn, s.tool_burn),
                                (DodgeBurnMode::SpongeSaturate, s.tool_sponge),
                            ] {
                                let is_sel = match mode {
                                    DodgeBurnMode::SpongeSaturate => matches!(
                                        next_dodge_mode,
                                        DodgeBurnMode::SpongeSaturate
                                            | DodgeBurnMode::SpongeDesaturate
                                    ),
                                    other => next_dodge_mode == other,
                                };
                                if sharp_menu_selectable_item(ui, label, is_sel) {
                                    next_dodge_mode = mode;
                                    selected_tool = Some(ToolId::Dodge);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::SelectShape {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(
                                ui,
                                "Path Selection (A)",
                                next_path_mode == PathSelectMode::PathSelection,
                            ) {
                                next_path_mode = PathSelectMode::PathSelection;
                                selected_tool = Some(ToolId::SelectShape);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(
                                ui,
                                "Direct Selection (Shift+A)",
                                next_path_mode == PathSelectMode::DirectSelection,
                            ) {
                                next_path_mode = PathSelectMode::DirectSelection;
                                selected_tool = Some(ToolId::SelectShape);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Eyedropper {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_eyedropper,
                                next_eyedropper_sub_mode == EyedropperSubMode::Eyedropper,
                            ) {
                                next_eyedropper_sub_mode = EyedropperSubMode::Eyedropper;
                                selected_tool = Some(ToolId::Eyedropper);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_measure,
                                next_eyedropper_sub_mode == EyedropperSubMode::Measure,
                            ) {
                                next_eyedropper_sub_mode = EyedropperSubMode::Measure;
                                selected_tool = Some(ToolId::Eyedropper);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Shape {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for &kind in &ShapeKind::ALL {
                                if sharp_menu_selectable_item(
                                    ui,
                                    shape_kind_label(s, kind),
                                    next_shape_kind == kind,
                                ) {
                                    next_shape_kind = kind;
                                    selected_tool = Some(ToolId::Shape);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    }
                };

                for (g_idx, group) in RAIL_GROUPS.iter().enumerate() {
                    if g_idx > 0 {
                        tool_rail_group_divider(ui);
                    }
                    if two_cols {
                        for pair in group.chunks(2) {
                            ui.horizontal(|ui| {
                                for &entry in pair {
                                    render_entry(ui, entry);
                                }
                            });
                        }
                    } else {
                        for &entry in *group {
                            render_entry(ui, entry);
                        }
                    }
                }
            },
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 4.0);
                    let well = fg_bg_swatch_pair(
                        ui,
                        "tool_rail_well",
                        state.fg_color,
                        state.bg_color,
                        !two_cols,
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
                        self.dispatch(AppCommand::SwapColors);
                    } else if well.reset {
                        self.dispatch(AppCommand::ResetColors);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::QuickMask,
                        Vec2::splat(28.0),
                        state.quick_mask,
                        s.opt_quick_mask,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::ToggleQuickMask);
                    }
                });
            },
        );

        if toggled_cols {
            let mut updated = prefs.clone();
            updated.tool_rail_two_columns = !updated.tool_rail_two_columns;
            self.dispatch(AppCommand::UpdatePreferences {
                preferences: updated,
            });
        }

        if self.lasso_mode != next_lasso_mode {
            self.polygonal_lasso_points.clear();
            self.lasso_points.clear();
            self.bezier_sel_nodes.clear();
            self.bezier_sel_dragging = false;
            self.magnetic_edge_map = None;
        }
        if self.magic_wand_mode != next_wand_mode {
            match next_wand_mode {
                MagicWandToolMode::MagicWand => self.wand_contiguous = true,
                MagicWandToolMode::SimilarColor => self.wand_contiguous = false,
                MagicWandToolMode::QuickSelection => {}
            }
        }
        let flyout_changed = self.marquee_ellipse_mode != next_marquee_ellipse
            || self.lasso_mode != next_lasso_mode
            || self.magic_wand_mode != next_wand_mode
            || self.clone_tool.mode != next_clone_mode
            || self.blur_tool.mode != next_blur_mode
            || self.dodge_tool.mode != next_dodge_mode
            || self.shape_tool.kind != next_shape_kind
            || self.select_shape_tool.mode != next_path_mode
            || self.eyedropper_tool.sub_mode != next_eyedropper_sub_mode;
        self.marquee_ellipse_mode = next_marquee_ellipse;
        self.lasso_mode = next_lasso_mode;
        self.magic_wand_mode = next_wand_mode;
        self.clone_tool.mode = next_clone_mode;
        self.blur_tool.mode = next_blur_mode;
        self.dodge_tool.mode = next_dodge_mode;
        self.shape_tool.kind = next_shape_kind;
        self.select_shape_tool.mode = next_path_mode;
        self.select_shape_tool.edit_path_sub_mode = next_edit_path_sub_mode;
        self.eyedropper_tool.sub_mode = next_eyedropper_sub_mode;
        if flyout_changed {
            self.save_tool_flyouts();
        }

        if let Some(mode) = trigger_transform_mode {
            self.begin_free_transform_in_mode(state, s, mode);
        }

        if let Some(tool) = selected_tool {
            if self.free_transform.is_some() {
                self.commit_free_transform();
            }
            if tool != ToolId::Lasso {
                self.polygonal_lasso_points.clear();
                self.bezier_sel_nodes.clear();
                self.bezier_sel_dragging = false;
                self.magnetic_edge_map = None;
            }
            if tool == ToolId::Crop {
                self.activate_crop_tool(state);
            } else {
                self.dispatch(AppCommand::SelectTool { tool });
            }
        }

        if let Some(target) = open_picker_target {
            self.open_color_picker(target, state);
        }

        match dbl_tool {
            Some(ToolId::Hand) => self.fit_active_doc(&ctx, state),
            Some(ToolId::Zoom) => self.set_active_zoom_pct(&ctx, state, 100.0),
            Some(ToolId::RotateView) => self.set_active_rotation(state, 0.0),
            _ => {}
        }
    }
}
