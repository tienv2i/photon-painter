use super::*;

impl PainterGuiApp {
    pub(super) fn render_central_area(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let p = sharp_palette(ui.ctx());
        CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg_canvas).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // 1. Document Tab Bar
                let tab_items: Vec<DocTabItem<'_>> = state
                    .documents
                    .iter()
                    .map(|d| DocTabItem {
                        id: d.id,
                        title: &d.title,
                        zoom_pct: d.zoom_pct,
                        dirty: d.dirty,
                    })
                    .collect();
                let tab_out = document_tab_bar(
                    ui,
                    s.home_tab,
                    &tab_items,
                    state.active_doc_id,
                    s.new_document,
                    s.close_tab,
                );
                if let Some((id, pos)) = tab_out.context_menu_doc {
                    self.tab_context_menu = Some((id, pos));
                }
                if tab_out.select_home {
                    self.tab_context_menu = None;
                    self.dispatch(AppCommand::SelectDocument { id: None });
                } else if let Some(id) = tab_out.close_doc {
                    self.tab_context_menu = None;
                    self.request_close_documents(ui.ctx(), state, vec![id], false);
                } else if let Some(id) = tab_out.select_doc {
                    self.tab_context_menu = None;
                    self.dispatch(AppCommand::SelectDocument { id: Some(id) });
                } else if tab_out.new_doc {
                    self.tab_context_menu = None;
                    self.open_new_document(state);
                }

                // 2. Canvas or Home Screen
                if let Some(doc) = state.active_document() {
                    self.render_document_canvas(ui, state, doc, s);
                } else {
                    self.render_home_screen(ui, state, s);
                }
            });
    }

    pub(super) fn render_home_screen(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let p = sharp_palette(ui.ctx());
        let avail = ui.available_rect_before_wrap();
        ui.allocate_rect(avail, Sense::hover());

        let block_w = (avail.width() - 48.0).clamp(360.0, 620.0);
        let block_h = 300.0;
        let block_rect = Rect::from_center_size(avail.center(), Vec2::new(block_w, block_h));

        ui.scope_builder(egui::UiBuilder::new().max_rect(block_rect), |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                    ui.painter()
                        .rect_filled(logo_rect, CornerRadius::ZERO, p.bg_elevated);
                    ui.painter().rect_stroke(
                        logo_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.accent),
                        StrokeKind::Inside,
                    );
                    paint_svg_icon(
                        ui.painter(),
                        logo_rect.shrink(10.0),
                        PainterIcon::Brush,
                        p.accent,
                    );
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Photon Painter")
                                .size(22.0)
                                .color(p.text_primary),
                        );
                        ui.label(egui::RichText::new(s.home_tagline).color(p.text_secondary));
                    });
                });

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if sharp_button(
                        ui,
                        s.home_new_doc,
                        Some(PainterIcon::NewFile),
                        ButtonVariant::Primary,
                        Vec2::new(132.0, 32.0),
                    )
                    .clicked()
                    {
                        self.open_new_document(state);
                    }
                    ui.add_space(8.0);
                    if sharp_button(
                        ui,
                        s.home_from_clipboard,
                        Some(PainterIcon::Layers),
                        ButtonVariant::Secondary,
                        Vec2::new(132.0, 32.0),
                    )
                    .clicked()
                    {
                        self.new_document_from_clipboard(ui.ctx(), s);
                    }
                    ui.add_space(8.0);
                    if sharp_button(
                        ui,
                        s.home_open,
                        Some(PainterIcon::OpenFile),
                        ButtonVariant::Secondary,
                        Vec2::new(120.0, 32.0),
                    )
                    .clicked()
                    {
                        self.trigger_open_dialog(ui.ctx());
                    }
                });

                ui.add_space(20.0);
                ui.label(egui::RichText::new(s.home_recent).color(p.text_primary));
                ui.add_space(6.0);
                if self.recent_files.is_empty() {
                    let (box_rect, _) =
                        ui.allocate_exact_size(Vec2::new(block_w, 120.0), Sense::hover());
                    ui.painter()
                        .rect_filled(box_rect, CornerRadius::ZERO, p.bg_surface);
                    ui.painter().rect_stroke(
                        box_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.border),
                        StrokeKind::Inside,
                    );
                    let galley = ui.painter().layout_no_wrap(
                        s.home_no_recent.to_owned(),
                        egui::TextStyle::Body.resolve(ui.style()),
                        p.text_muted,
                    );
                    ui.painter().galley(
                        Pos2::new(
                            box_rect.center().x - galley.size().x * 0.5,
                            box_rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        p.text_muted,
                    );
                } else {
                    let recents = self.recent_files.clone();
                    Frame::NONE
                        .fill(p.bg_surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(Margin::same(4))
                        .show(ui, |ui| {
                            ui.set_width(block_w - 8.0);
                            for path in recents.iter().take(6) {
                                let name = path
                                    .file_name()
                                    .unwrap_or(path.as_os_str())
                                    .to_string_lossy();
                                let full = path.to_string_lossy();
                                let (r_rect, r_resp) = ui.allocate_exact_size(
                                    Vec2::new(block_w - 16.0, 26.0),
                                    Sense::click(),
                                );
                                if r_resp.hovered() {
                                    ui.painter().rect_filled(
                                        r_rect,
                                        CornerRadius::ZERO,
                                        p.bg_hover,
                                    );
                                }
                                let g1 = ui.painter().layout_no_wrap(
                                    name.into_owned(),
                                    egui::TextStyle::Body.resolve(ui.style()),
                                    p.text_primary,
                                );
                                ui.painter()
                                    .with_clip_rect(r_rect.shrink2(Vec2::new(8.0, 0.0)))
                                    .galley(
                                        Pos2::new(
                                            r_rect.left() + 8.0,
                                            r_rect.center().y - g1.size().y * 0.5,
                                        ),
                                        g1,
                                        p.text_primary,
                                    );
                                if r_resp.on_hover_text(full.as_ref()).clicked() {
                                    self.open_recent_file(path, s);
                                }
                            }
                        });
                }
            });
        });
    }

    pub(super) fn render_document_canvas(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        doc: &painter_protocol::DocumentTab,
        s: &Strings,
    ) {
        let ctx = ui.ctx().clone();
        let p = sharp_palette(&ctx);
        let ppp = ctx.pixels_per_point();
        let avail = ui.available_rect_before_wrap();
        let ruler_top_h = if state.show_rulers { 20.0 } else { 0.0 };
        let ruler_left_w = if state.show_rulers { 26.0 } else { 0.0 };
        let viewport_rect = Rect::from_min_max(
            Pos2::new(avail.left() + ruler_left_w, avail.top() + ruler_top_h),
            avail.right_bottom(),
        );
        self.last_viewport_rect = viewport_rect;

        let doc_size = Vec2::new(doc.width as f32, doc.height as f32);
        let view = self.views_by_doc.entry(doc.id).or_default();
        let was_init = view.initialized;
        view.sync_viewport_resize(viewport_rect, doc_size, ppp);
        if !was_init {
            let pct = view.view_zoom_pct(ppp);
            self.sync_core_zoom_pct(pct);
        }

        let top_ruler_rect = Rect::from_min_max(
            Pos2::new(avail.left() + ruler_left_w, avail.top()),
            Pos2::new(avail.right(), avail.top() + ruler_top_h),
        );
        let left_ruler_rect = Rect::from_min_max(
            Pos2::new(avail.left(), avail.top() + ruler_top_h),
            Pos2::new(avail.left() + ruler_left_w, avail.bottom()),
        );
        let top_ruler_resp = if state.show_rulers {
            Some(ui.interact(
                top_ruler_rect,
                ui.scope_id().with("top_ruler_guide_drag"),
                Sense::click_and_drag(),
            ))
        } else {
            None
        };
        let left_ruler_resp = if state.show_rulers {
            Some(ui.interact(
                left_ruler_rect,
                ui.scope_id().with("left_ruler_guide_drag"),
                Sense::click_and_drag(),
            ))
        } else {
            None
        };
        let resp = ui.allocate_rect(viewport_rect, Sense::click_and_drag());

        // Prevent Spacebar panning from activating any previously focused toolbar/rail/tab button
        let wants_kb = self.plugins.workspace_locked() || ctx.egui_wants_keyboard_input();
        if !wants_kb
            && (resp.clicked() || resp.drag_started() || ctx.input(|i| i.key_down(Key::Space)))
            && let Some(fid) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(fid));
        }

        // Read modifiers, pinch-to-zoom, and raw wheel events (separating Line vs Point units)
        let (
            space_down,
            middle_down,
            ctrl_down,
            alt_down,
            shift_down,
            pinch_zoom,
            wheel_line_delta,
            wheel_point_delta,
        ) = ctx.input_mut(|i| {
            let mut line_d = Vec2::ZERO;
            let mut point_d = Vec2::ZERO;
            for ev in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                    match unit {
                        egui::MouseWheelUnit::Line => line_d += *delta,
                        egui::MouseWheelUnit::Point => point_d += *delta,
                        egui::MouseWheelUnit::Page => line_d += *delta * 4.0,
                    }
                }
            }
            let space_active = i.key_down(Key::Space) && !wants_kb;
            if space_active {
                let _ = i.consume_key(egui::Modifiers::NONE, Key::Space);
            }
            (
                space_active,
                i.pointer.middle_down(),
                i.modifiers.ctrl || i.modifiers.command,
                i.modifiers.alt,
                i.modifiers.shift,
                i.zoom_delta(),
                line_d,
                point_d,
            )
        });

        // 1a. Native Touchpad Pinch-to-Zoom (1:1 at pointer)
        if resp.hovered() && (pinch_zoom - 1.0).abs() > 0.001 {
            let anchor = resp.hover_pos().unwrap_or_else(|| viewport_rect.center());
            let view = self.views_by_doc.entry(doc.id).or_default();
            view.zoom_at_widget_point(anchor, pinch_zoom as f64, ppp, viewport_rect, doc_size);
            let pct = view.view_zoom_pct(ppp);
            self.sync_core_zoom_pct(pct);
        }

        // 1b. Normalized Krita Wheel / Touchpad Swipe navigation (calibrated for Wayland/X11/Windows):
        //     - Plain Wheel/Swipe: Zoom at cursor (Line = 1.06^lines; Point = 1.0012^px, clamped ±20%/frame)
        //     - Shift + Wheel/Swipe: Pan horizontally (Line = 24px/line; Point = 0.75x px)
        //     - Ctrl  + Wheel/Swipe: Pan 2D (Line = 24px/line; Point = 0.75x px)
        let has_line = wheel_line_delta.x.abs() > 0.001 || wheel_line_delta.y.abs() > 0.001;
        let has_point = wheel_point_delta.x.abs() > 0.01 || wheel_point_delta.y.abs() > 0.01;
        if resp.hovered() && (has_line || has_point) {
            let view = self.views_by_doc.entry(doc.id).or_default();
            let pan_px = wheel_line_delta * 24.0 + wheel_point_delta * 0.75;
            if shift_down {
                let d = if pan_px.x.abs() > 0.01 {
                    pan_px.x
                } else {
                    pan_px.y
                };
                view.pan.x += d;
                view.constrain_pan(viewport_rect, doc_size);
            } else if ctrl_down {
                view.pan += pan_px;
                view.constrain_pan(viewport_rect, doc_size);
            } else {
                let mut factor = 1.0_f64;
                if wheel_line_delta.y.abs() > 0.001 {
                    factor *= 1.06_f64.powf(wheel_line_delta.y as f64);
                }
                if wheel_point_delta.y.abs() > 0.01 {
                    factor *= 1.0012_f64.powf(wheel_point_delta.y as f64);
                }
                factor = factor.clamp(1.0 / 1.20, 1.20);
                if (factor - 1.0).abs() > 0.0005 {
                    let anchor = resp.hover_pos().unwrap_or_else(|| viewport_rect.center());
                    view.zoom_at_widget_point(anchor, factor, ppp, viewport_rect, doc_size);
                    let pct = view.view_zoom_pct(ppp);
                    self.sync_core_zoom_pct(pct);
                } else if wheel_point_delta.x.abs() > 0.01 {
                    // Pure horizontal touchpad swipe pans X instead of zooming out
                    view.pan.x += wheel_point_delta.x * 0.75;
                    view.constrain_pan(viewport_rect, doc_size);
                }
            }
        }

        // Krita navigation modes:
        // - Middle-Click or Space+LMB:
        //     + Ctrl  => Smooth Zoom Drag (Krita default!)
        //     + Shift => Free Rotate Canvas (Krita default!)
        //     + plain => Pan Canvas
        let nav_chord = middle_down || space_down;
        let krita_chord_zoom = nav_chord && ctrl_down;
        let krita_chord_rotate = nav_chord && shift_down && !ctrl_down;
        let hand_mode =
            (state.active_tool == ToolId::Hand && !krita_chord_zoom && !krita_chord_rotate)
                || (nav_chord && !ctrl_down && !shift_down);
        let zoom_mode = state.active_tool == ToolId::Zoom && !nav_chord;
        let rotate_mode =
            (state.active_tool == ToolId::RotateView && !nav_chord) || krita_chord_rotate;

        // 2. Cursor icon feedback via deterministic CanvasCursorLayers priority
        if resp.hovered() {
            let mut cursor_layers = CanvasCursorLayers::default();
            if krita_chord_rotate || rotate_mode {
                cursor_layers.nav_chord = Some(egui::CursorIcon::Alias);
            } else if krita_chord_zoom {
                cursor_layers.nav_chord = Some(egui::CursorIcon::ZoomIn);
            } else if hand_mode {
                cursor_layers.nav_chord = Some(if resp.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            } else if zoom_mode {
                let out_dir = state.zoom_tool_zooms_out ^ alt_down;
                cursor_layers.active_tool = Some(if out_dir {
                    egui::CursorIcon::ZoomOut
                } else {
                    egui::CursorIcon::ZoomIn
                });
            }
            if let Some(icon) = resolve_canvas_cursor(cursor_layers) {
                ctx.set_cursor_icon(icon);
            }
        }

        // 3a. Krita Ctrl + Middle-Drag / Ctrl + Space + Drag => Smooth Zoom
        if krita_chord_zoom {
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.krita_zoom_anchor = Some(pos);
            }
            if resp.dragged() {
                let anchor = self
                    .krita_zoom_anchor
                    .or_else(|| resp.interact_pointer_pos())
                    .unwrap_or_else(|| viewport_rect.center());
                let delta = resp.drag_delta();
                // Dragging up (-y) or right (+x) zooms in, matching Krita (normalized 1.005/px)
                let amount = (-delta.y + delta.x * 0.5) as f64;
                if amount.abs() > 0.01 {
                    let factor = 1.005_f64.powf(amount);
                    let view = self.views_by_doc.entry(doc.id).or_default();
                    view.zoom_at_widget_point(anchor, factor, ppp, viewport_rect, doc_size);
                    let pct = view.view_zoom_pct(ppp);
                    self.sync_core_zoom_pct(pct);
                }
            }
            if resp.drag_stopped() {
                self.krita_zoom_anchor = None;
            }
        } else {
            self.krita_zoom_anchor = None;
        }

        // Cleanly release stale drag state if all pointer buttons were released outside viewport
        // (note: `active_guide_drag` commits on `!primary_down()` in section 5b below, so do NOT clear it here).
        if !ctx.input(|i| i.pointer.any_down()) {
            self.nav_drag_active = false;
            self.rotate_drag_active = false;
            self.brush_resize_anchor = None;
        }

        // 3b. Hand tool / Spacebar / Middle-mouse Pan
        if nav_chord && resp.drag_started() {
            self.nav_drag_active = true;
        }
        if (hand_mode || self.nav_drag_active)
            && resp.dragged()
            && !krita_chord_zoom
            && !krita_chord_rotate
        {
            let view = self.views_by_doc.entry(doc.id).or_default();
            view.pan += resp.drag_delta();
            view.constrain_pan(viewport_rect, doc_size);
        }

        // 4. Zoom Tool: Click (Ladder) / Scrubby Drag / Zoom Marquee
        if zoom_mode && !middle_down {
            let zoom_out = state.zoom_tool_zooms_out ^ alt_down;
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.zoom_drag_start = Some(pos);
                self.zoom_drag_current = Some(pos);
                self.zoom_scrub_active = false;
            }
            if resp.dragged()
                && let (Some(start), Some(cur)) =
                    (self.zoom_drag_start, resp.interact_pointer_pos())
            {
                self.zoom_drag_current = Some(cur);
                let travel = (cur.x - start.x).abs() + (cur.y - start.y).abs();
                if state.zoom_scrubby && (self.zoom_scrub_active || travel >= ZOOM_CLICK_SLOP_PX) {
                    self.zoom_scrub_active = true;
                    let dx = resp.drag_delta().x as f64;
                    if dx.abs() > 0.01 {
                        let factor = ZOOM_DRAG_FACTOR_PER_PX.powf(dx);
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        view.zoom_at_widget_point(start, factor, ppp, viewport_rect, doc_size);
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    }
                }
            }
            if resp.drag_stopped() {
                if let (Some(start), Some(end)) =
                    (self.zoom_drag_start.take(), self.zoom_drag_current.take())
                {
                    let travel = (end.x - start.x).abs() + (end.y - start.y).abs();
                    if self.zoom_scrub_active {
                        self.zoom_scrub_active = false;
                    } else if travel < ZOOM_CLICK_SLOP_PX {
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        let cur = view.view_zoom_pct(ppp);
                        let next = next_zoom_ladder_step(cur, !zoom_out);
                        view.zoom_at_widget_point(
                            start,
                            next / cur.max(0.01),
                            ppp,
                            viewport_rect,
                            doc_size,
                        );
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    } else if !zoom_out {
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        let tf = view.transform(doc_size);
                        let a = tf.map_to_document(start);
                        let b = tf.map_to_document(end);
                        let doc_marquee = Rect::from_two_pos(a, b);
                        view.zoom_to_document_rect(doc_marquee, viewport_rect, doc_size, ppp);
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    }
                }
                self.zoom_scrub_active = false;
            } else if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let view = self.views_by_doc.entry(doc.id).or_default();
                let cur = view.view_zoom_pct(ppp);
                let next = next_zoom_ladder_step(cur, !zoom_out);
                view.zoom_at_widget_point(pos, next / cur.max(0.01), ppp, viewport_rect, doc_size);
                let pct = view.view_zoom_pct(ppp);
                self.sync_core_zoom_pct(pct);
            }
        }

        // 5. Rotate View Tool OR Krita Shift+Middle / Shift+Space Free Rotate
        if rotate_mode {
            let center = viewport_rect.center();
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let view = self.views_by_doc.entry(doc.id).or_default();
                self.rotate_drag_active = true;
                self.rotate_start_pointer_angle = ((pos.y - center.y) as f64)
                    .atan2((pos.x - center.x) as f64)
                    .to_degrees();
                self.rotate_start_view_angle = view.angle_deg;
            }
            if resp.dragged()
                && self.rotate_drag_active
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let cur_ang = ((pos.y - center.y) as f64)
                    .atan2((pos.x - center.x) as f64)
                    .to_degrees();
                let mut next =
                    self.rotate_start_view_angle + (cur_ang - self.rotate_start_pointer_angle);
                // Snap to 15° when using Rotate Tool + Shift (or Ctrl+Shift during chord)
                if (!krita_chord_rotate && shift_down) || (krita_chord_rotate && alt_down) {
                    next = (next / 15.0).round() * 15.0;
                }
                let view = self.views_by_doc.entry(doc.id).or_default();
                view.set_rotation_about_center(next, viewport_rect, doc_size);
            }
            if resp.drag_stopped() {
                self.rotate_drag_active = false;
            }
        } else {
            self.rotate_drag_active = false;
        }

        let (tf, view_zoom_pct, view_angle_deg) = {
            let view = self.views_by_doc.entry(doc.id).or_default();
            (
                view.transform(doc_size),
                view.view_zoom_pct(ppp),
                view.angle_deg,
            )
        };

        // 5b. Interactive Ruler Drag-to-Create Guides, Ruler Right-Click & Existing Guide Move/Delete
        let mut just_opened_canvas_ctx_menu = false;
        let mut hovered_guide_id: Option<u64> = None;
        if let Some(ref tr) = top_ruler_resp {
            if tr.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if tr.secondary_clicked()
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            {
                self.open_ruler_context_menu(
                    doc.id,
                    state.active_tool,
                    pos,
                    GuideOrientation::Horizontal,
                );
                just_opened_canvas_ctx_menu = true;
            }
            if tr.drag_started()
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            {
                self.canvas_context_menu = None;
                let dpt = tf.map_to_document(pos);
                self.active_guide_drag = Some((None, GuideOrientation::Horizontal, dpt.y));
            }
        }
        if let Some(ref lr) = left_ruler_resp {
            if lr.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if lr.secondary_clicked()
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            {
                self.open_ruler_context_menu(
                    doc.id,
                    state.active_tool,
                    pos,
                    GuideOrientation::Vertical,
                );
                just_opened_canvas_ctx_menu = true;
            }
            if lr.drag_started()
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            {
                self.canvas_context_menu = None;
                let dpt = tf.map_to_document(pos);
                self.active_guide_drag = Some((None, GuideOrientation::Vertical, dpt.x));
            }
        }
        if resp.secondary_clicked()
            && !nav_chord
            && !self.nav_drag_active
            && let Some(pointer) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
        {
            let doc_pt = tf.map_to_document(pointer);
            self.open_canvas_context_menu(doc, state, &tf, pointer, doc_pt);
            just_opened_canvas_ctx_menu = true;
        }
        if self.nav_drag_active || pinch_zoom != 1.0 || wheel_line_delta != Vec2::ZERO {
            self.canvas_context_menu = None;
        }
        if self.active_guide_drag.is_none()
            && self.free_transform.is_none()
            && !nav_chord
            && !self.nav_drag_active
            && state.show_extras
            && state.show_guides
            && !state.guides_locked
            && matches!(state.active_tool, ToolId::Move | ToolId::SelectShape)
            && let Some(pointer) = resp.hover_pos().or_else(|| resp.interact_pointer_pos())
            && let Some((gid, orient)) = Self::hit_test_guide(doc, &tf, pointer)
        {
            hovered_guide_id = Some(gid);
            ctx.set_cursor_icon(match orient {
                GuideOrientation::Vertical => egui::CursorIcon::ResizeHorizontal,
                GuideOrientation::Horizontal => egui::CursorIcon::ResizeVertical,
            });
            if resp.drag_started() {
                let dpt = tf.map_to_document(pointer);
                let pos_px = match orient {
                    GuideOrientation::Vertical => dpt.x,
                    GuideOrientation::Horizontal => dpt.y,
                };
                self.active_guide_drag = Some((Some(gid), orient, pos_px));
            }
        }
        if let Some((gid_opt, orient, ref mut pos_px)) = self.active_guide_drag {
            ctx.set_cursor_icon(match orient {
                GuideOrientation::Vertical => egui::CursorIcon::ResizeHorizontal,
                GuideOrientation::Horizontal => egui::CursorIcon::ResizeVertical,
            });
            if let Some(pos) =
                ctx.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()))
            {
                let dpt = tf.map_to_document(pos);
                let mut next = match orient {
                    GuideOrientation::Vertical => dpt.x,
                    GuideOrientation::Horizontal => dpt.y,
                };
                if shift_down {
                    next = (next / 10.0).round() * 10.0;
                } else {
                    next = next.round();
                }
                *pos_px = next;
                if let Some(gid) = gid_opt {
                    hovered_guide_id = Some(gid);
                }
            }
            if !ctx.input(|i| i.pointer.primary_down()) {
                let final_pos = *pos_px;
                let inside_vp = ctx
                    .input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()))
                    .is_some_and(|p| viewport_rect.contains(p));
                self.active_guide_drag = None;
                match (gid_opt, inside_vp) {
                    (None, true) => {
                        self.dispatch(AppCommand::AddGuide {
                            orientation: orient,
                            pos_px: final_pos,
                        });
                    }
                    (Some(gid), true) => {
                        self.dispatch(AppCommand::MoveGuide {
                            id: gid,
                            pos_px: final_pos,
                        });
                    }
                    (Some(gid), false) => {
                        // Dragging a guide back onto the ruler removes it (Photoshop convention)
                        self.dispatch(AppCommand::RemoveGuide { id: gid });
                    }
                    (None, false) => {}
                }
            }
        }

        // 6. Track cursor + Selection Tools + Live BrushStrokeSession (Tier 1 Engine)
        let mut brush_resize_preview: Option<(Pos2, f32, f32)> = None;
        let is_paint_tool = matches!(
            state.active_tool,
            ToolId::Brush | ToolId::Eraser | ToolId::Clone | ToolId::Blur | ToolId::Dodge
        );
        let is_eraser_active = state.eraser_mode || state.active_tool == ToolId::Eraser;
        let active_layer_opt = doc.layers.iter().find(|l| l.id == doc.active_layer_id);
        // Keep object-level vector selection scoped to the active document/layer.
        self.sync_select_shape_scope(doc);
        let has_sel_for_paint = self.has_active_selection(doc.id);
        let paint_resolution = resolve_apply_targets(
            doc,
            default_apply_options(has_sel_for_paint, state.quick_mask),
            OperationKind::PixelPaint,
            has_sel_for_paint,
            state.quick_mask,
        );
        let can_paint_active = paint_resolution.is_ok();
        let paint_block_reason = paint_resolution.err();
        let hover_screen_pt = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        self.eyedropper_tool.active_sample = None;

        if let Some(pointer) = hover_screen_pt {
            let doc_pt = tf.map_to_document(pointer);
            self.cursor_canvas_pos = Some(doc_pt);

            // Effective SelectionOp (Shift=Add, Alt=Subtract, Shift+Alt=Intersect, else toolbar op)
            let eff_sel_op = if shift_down && alt_down {
                SelectionOp::Intersect
            } else if shift_down {
                SelectionOp::Add
            } else if alt_down {
                SelectionOp::Subtract
            } else {
                state.selection_op
            };

            if !nav_chord && !self.nav_drag_active && self.active_guide_drag.is_none() {
                if self
                    .free_transform
                    .as_ref()
                    .is_some_and(|ft| ft.session.doc_id() == doc.id)
                {
                    let mut preview_dirty = false;
                    let mut do_commit_ft = false;
                    if let Some(ft) = self.free_transform.as_mut() {
                        let (fw, fh) = ft.session.floating_size();
                        let base = PixelRect {
                            x0: 0,
                            y0: 0,
                            x1: fw,
                            y1: fh,
                        };
                        if ft.mode == TransformMode::Warp
                            && let Some(grid) = ft.session.warp_grid
                        {
                            let hover_pt = hit_test_warp_control_point(pointer, &grid, &tf);
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if ft.drag_warp_point.is_some() {
                                    egui::CursorIcon::Grabbing
                                } else if hover_pt.is_some() {
                                    egui::CursorIcon::Grab
                                } else {
                                    egui::CursorIcon::Move
                                });
                            }
                            if resp.drag_started() {
                                let start_screen =
                                    ctx.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
                                ft.drag_start_doc = tf.map_to_document(start_screen);
                                ft.drag_start_warp = Some(grid);
                                ft.drag_warp_point =
                                    hit_test_warp_control_point(start_screen, &grid, &tf);
                            }
                            if (resp.drag_started() || resp.dragged())
                                && let Some(start_grid) = ft.drag_start_warp
                            {
                                let dx = doc_pt.x - ft.drag_start_doc.x;
                                let dy = doc_pt.y - ft.drag_start_doc.y;
                                let mut next_grid = start_grid;
                                if let Some(pt_idx) = ft.drag_warp_point {
                                    next_grid[pt_idx][0] += dx;
                                    next_grid[pt_idx][1] += dy;
                                    ft.warp_preset = WarpPreset::Custom;
                                } else {
                                    for p in &mut next_grid {
                                        p[0] += dx;
                                        p[1] += dy;
                                    }
                                }
                                ft.session.warp_grid = Some(next_grid);
                                ft.session.interactive_preview = true;
                                preview_dirty = true;
                            }
                        } else {
                            let doc_corners = ft.session.current_corners();
                            let screen_corners =
                                doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
                            let pivot_screen =
                                tf.map_to_widget(Pos2::new(ft.pivot_doc[0], ft.pivot_doc[1]));
                            let hover_mode = if ft.drag_mode != TransformDragMode::None {
                                ft.drag_mode
                            } else {
                                hit_test_transform_handle_with_pivot(
                                    pointer,
                                    screen_corners,
                                    Some(pivot_screen),
                                    true,
                                )
                            };
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(cursor_for_transform_mode_oriented(
                                    hover_mode,
                                    screen_corners,
                                ));
                            }
                            let hit_now = hit_test_transform_handle_with_pivot(
                                pointer,
                                screen_corners,
                                Some(pivot_screen),
                                true,
                            );
                            if (resp.double_clicked() || (resp.clicked() && alt_down))
                                && hit_now == TransformDragMode::MovePivot
                            {
                                ft.reset_pivot_to_center();
                            } else if resp.double_clicked()
                                && hit_now == TransformDragMode::Translate
                            {
                                do_commit_ft = true;
                            } else {
                                if resp.drag_started() {
                                    let start_screen =
                                        ctx.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
                                    let start_doc = tf.map_to_document(start_screen);
                                    ft.drag_mode = hit_test_transform_handle_with_pivot(
                                        start_screen,
                                        screen_corners,
                                        Some(pivot_screen),
                                        true,
                                    );
                                    ft.drag_start_doc = start_doc;
                                    ft.drag_start_transform = ft.session.transform;
                                    ft.drag_start_quad = doc_corners;
                                    ft.drag_start_pivot = ft.pivot_doc;
                                    ft.drag_start_angle = (start_doc.y - ft.pivot_doc[1])
                                        .atan2(start_doc.x - ft.pivot_doc[0]);
                                }
                                if (resp.drag_started() || resp.dragged())
                                    && ft.drag_mode != TransformDragMode::None
                                {
                                    if ft.drag_mode == TransformDragMode::MovePivot {
                                        let mut next_pivot = [doc_pt.x, doc_pt.y];
                                        let mut snapped_anchor = None;
                                        if shift_down {
                                            for row in UiAnchor3x3::ALL_ROWS {
                                                for anchor in row {
                                                    let ap = FreeTransformState::quad_anchor_point(
                                                        doc_corners,
                                                        anchor,
                                                    );
                                                    let ap_screen =
                                                        tf.map_to_widget(Pos2::new(ap[0], ap[1]));
                                                    if pointer.distance(ap_screen) <= 18.0 {
                                                        next_pivot = ap;
                                                        snapped_anchor = Some(anchor);
                                                    }
                                                }
                                            }
                                        }
                                        ft.pivot_doc = next_pivot;
                                        ft.pivot_anchor = snapped_anchor;
                                    } else {
                                        if ft.drag_mode == TransformDragMode::Rotate {
                                            ft.live_rotate_pointer = Some(pointer);
                                            ft.live_rotate_snapped = shift_down;
                                        } else {
                                            ft.live_rotate_pointer = None;
                                            ft.live_rotate_snapped = false;
                                        }
                                        if matches!(
                                            ft.mode,
                                            TransformMode::Skew
                                                | TransformMode::Distort
                                                | TransformMode::Perspective
                                        ) {
                                            let next_quad = apply_quad_transform_drag_with_pivot(
                                                ft.drag_start_quad,
                                                ft.mode,
                                                ft.drag_mode,
                                                ft.drag_start_doc,
                                                doc_pt,
                                                ft.drag_start_angle,
                                                ft.pivot_doc,
                                                shift_down,
                                            );
                                            ft.session.custom_quad = Some(next_quad);
                                            if ft.drag_mode == TransformDragMode::Translate {
                                                let mut dx = doc_pt.x - ft.drag_start_doc.x;
                                                let mut dy = doc_pt.y - ft.drag_start_doc.y;
                                                if shift_down {
                                                    if dx.abs() >= dy.abs() {
                                                        dy = 0.0;
                                                    } else {
                                                        dx = 0.0;
                                                    }
                                                }
                                                ft.pivot_doc = [
                                                    ft.drag_start_pivot[0] + dx,
                                                    ft.drag_start_pivot[1] + dy,
                                                ];
                                            } else if ft.drag_mode != TransformDragMode::Rotate {
                                                ft.sync_pivot_to_anchor();
                                            }
                                        } else {
                                            ft.session.transform = apply_transform_drag_with_pivot(
                                                base,
                                                ft.drag_start_transform,
                                                ft.drag_mode,
                                                ft.drag_start_doc,
                                                doc_pt,
                                                ft.drag_start_angle,
                                                ft.pivot_doc,
                                                shift_down,
                                                alt_down,
                                                ft.aspect_lock,
                                            );
                                            if ft.drag_mode == TransformDragMode::Translate {
                                                let dx = ft.session.transform.center_x
                                                    - ft.drag_start_transform.center_x;
                                                let dy = ft.session.transform.center_y
                                                    - ft.drag_start_transform.center_y;
                                                ft.pivot_doc = [
                                                    ft.drag_start_pivot[0] + dx,
                                                    ft.drag_start_pivot[1] + dy,
                                                ];
                                            } else if ft.drag_mode != TransformDragMode::Rotate {
                                                ft.sync_pivot_to_anchor();
                                            }
                                        }
                                        ft.session.interactive_preview = true;
                                        preview_dirty = true;
                                    }
                                }
                            }
                        }
                    }
                    if do_commit_ft {
                        self.commit_free_transform();
                    } else if preview_dirty {
                        self.update_free_transform_preview();
                    }
                } else if is_brush_resize_tool(state.active_tool)
                    && shift_down
                    && !ctrl_down
                    && !alt_down
                    && (resp.dragged()
                        || (resp.is_pointer_button_down_on()
                            && ctx.input(|i| i.pointer.primary_pressed())))
                {
                    if self.brush_resize_anchor.is_none() {
                        self.brush_resize_anchor = Some((pointer, state.brush_size as f32));
                    }
                    if resp.dragged()
                        && let Some((anchor, start_size)) = self.brush_resize_anchor
                    {
                        ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        let zoom = tf.zoom() as f32;
                        let next_size =
                            compute_quick_brush_size(start_size, pointer.x - anchor.x, zoom);
                        let next_u16 = next_size.round().clamp(1.0, 500.0) as u16;
                        if next_u16 != state.brush_size {
                            self.dispatch(AppCommand::SetBrushOptions {
                                size: Some(next_u16),
                                hardness: None,
                                opacity: None,
                                flow: None,
                            });
                        }
                        let snapped_f32 = next_u16 as f32;
                        brush_resize_preview =
                            Some((anchor, snapped_f32 * zoom * 0.5, snapped_f32));
                    }
                } else if self.color_range_dialog.open {
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if (resp.clicked() || resp.drag_started() || resp.dragged())
                        && let Some(rgb) = self.sample_canvas_color(doc, doc_pt, resp.dragged())
                    {
                        self.color_range_dialog.target_rgb = rgb;
                        self.color_range_sample_center = [doc_pt.x, doc_pt.y];
                        self.color_range_dialog.dirty = true;
                        self.refresh_color_range_preview(state);
                    }
                } else if self
                    .selection_transform
                    .as_ref()
                    .is_some_and(|st| st.doc_id == doc.id)
                {
                    let mut preview_dirty = false;
                    let mut do_commit = false;
                    if let Some(st) = self.selection_transform.as_mut() {
                        let base = st.orig_mask.bounds().unwrap_or(PixelRect {
                            x0: 0,
                            y0: 0,
                            x1: doc.width,
                            y1: doc.height,
                        });
                        let doc_corners =
                            st.xform.corners(base.width() as f32, base.height() as f32);
                        let screen_corners =
                            doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
                        let hover_mode = if st.drag_mode != TransformDragMode::None {
                            st.drag_mode
                        } else {
                            hit_test_transform_handle(pointer, screen_corners)
                        };
                        if resp.hovered() || resp.dragged() {
                            ctx.set_cursor_icon(cursor_for_transform_mode_oriented(
                                hover_mode,
                                screen_corners,
                            ));
                        }
                        if resp.double_clicked() {
                            do_commit = true;
                        } else {
                            if resp.drag_started() {
                                let start_screen =
                                    ctx.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
                                let hit = hit_test_transform_handle(start_screen, screen_corners);
                                st.drag_mode = if hit == TransformDragMode::None {
                                    TransformDragMode::Translate
                                } else {
                                    hit
                                };
                                st.drag_start_doc = tf.map_to_document(start_screen);
                                st.drag_start_xform = st.xform;
                            }
                            if (resp.drag_started() || resp.dragged())
                                && st.drag_mode != TransformDragMode::None
                            {
                                let start_angle = (st.drag_start_doc.y
                                    - st.drag_start_xform.center_y)
                                    .atan2(st.drag_start_doc.x - st.drag_start_xform.center_x);
                                st.xform = apply_transform_drag(
                                    base,
                                    st.drag_start_xform,
                                    st.drag_mode,
                                    st.drag_start_doc,
                                    doc_pt,
                                    start_angle,
                                    shift_down,
                                    alt_down,
                                    shift_down,
                                );
                                preview_dirty = true;
                            } else if resp.drag_stopped() {
                                st.drag_mode = TransformDragMode::None;
                            }
                        }
                    }
                    if do_commit {
                        self.commit_selection_transform();
                    } else if preview_dirty {
                        self.apply_selection_transform_preview();
                    }
                } else if state.active_tool == ToolId::Eyedropper
                    && self.eyedropper_tool.sub_mode == EyedropperSubMode::Measure
                {
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if resp.drag_started() {
                        let pt = [doc_pt.x, doc_pt.y];
                        self.eyedropper_tool.measure_start = Some(pt);
                        self.eyedropper_tool.measure_end = Some(pt);
                        self.eyedropper_tool.measure_dragging = true;
                    } else if resp.dragged() && self.eyedropper_tool.measure_dragging {
                        let raw = [doc_pt.x, doc_pt.y];
                        let end =
                            if shift_down && let Some(start) = self.eyedropper_tool.measure_start {
                                snap_angle_15_deg(start, raw)
                            } else {
                                raw
                            };
                        self.eyedropper_tool.measure_end = Some(end);
                    } else if resp.drag_stopped() {
                        self.eyedropper_tool.measure_dragging = false;
                    }
                } else if state.active_tool == ToolId::Eyedropper
                    || (ctrl_down && is_quick_sampler_host_tool(state.active_tool))
                    || (alt_down && is_alt_quick_sampler_host_tool(state.active_tool))
                {
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    let (primary_pressed, primary_down) =
                        ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
                    let sample_now = (resp.is_pointer_button_down_on() && primary_pressed)
                        || resp.clicked()
                        || resp.drag_started()
                        || resp.dragged()
                        || (resp.is_pointer_button_down_on() && primary_down);
                    if sample_now
                        && let Some(rgb) =
                            self.sample_canvas_color(doc, doc_pt, resp.dragged() || primary_down)
                    {
                        self.eyedropper_tool.active_sample = Some((pointer, rgb));
                        let pick_bg = if state.active_tool == ToolId::Eyedropper {
                            alt_down
                        } else {
                            // On Brush/Eraser/Fill/Gradient:
                            //   Alt+Click or Ctrl+Click => Foreground
                            //   Ctrl+Alt+Click or Shift+Alt+Click => Background
                            alt_down && (ctrl_down || shift_down)
                        };
                        if pick_bg {
                            self.dispatch(AppCommand::SetBackgroundColor { rgb });
                        } else {
                            self.dispatch(AppCommand::SetForegroundColor { rgb });
                        }
                    }
                } else {
                    match state.active_tool {
                        ToolId::Crop => {
                            self.crop_tool.ensure_doc(doc.id);
                            let aspect = self.crop_tool.aspect_mode.ratio(doc.width, doc.height);
                            let hover_handle = if self.crop_tool.drag_handle != CropHandle::None {
                                self.crop_tool.drag_handle
                            } else if let Some(r) = self.crop_tool.rect {
                                let sr = Rect::from_two_pos(
                                    tf.map_to_widget(Pos2::new(r.x0 as f32, r.y0 as f32)),
                                    tf.map_to_widget(Pos2::new(r.x1 as f32, r.y1 as f32)),
                                );
                                hit_test_crop_handle(pointer, sr)
                            } else {
                                CropHandle::NewDrag
                            };
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(cursor_for_crop_handle(hover_handle));
                            }
                            if resp.clicked() && !resp.dragged() && self.crop_tool.rect.is_none() {
                                self.crop_tool.rect = Some(PixelRect {
                                    x0: 0,
                                    y0: 0,
                                    x1: doc.width,
                                    y1: doc.height,
                                });
                            } else if resp.drag_started() {
                                self.crop_tool.drag_handle = hover_handle;
                                self.crop_tool.drag_start_doc = doc_pt;
                                self.crop_tool.drag_start_rect = self.crop_tool.rect;
                                if hover_handle == CropHandle::NewDrag {
                                    self.crop_tool.rect = rect_from_new_crop_drag(
                                        doc_pt, doc_pt, doc.width, doc.height, aspect,
                                    );
                                }
                            } else if resp.dragged() {
                                match self.crop_tool.drag_handle {
                                    CropHandle::NewDrag => {
                                        self.crop_tool.rect = rect_from_new_crop_drag(
                                            self.crop_tool.drag_start_doc,
                                            doc_pt,
                                            doc.width,
                                            doc.height,
                                            aspect,
                                        );
                                    }
                                    CropHandle::None => {}
                                    handle => {
                                        if let Some(start_r) = self.crop_tool.drag_start_rect {
                                            let delta = doc_pt - self.crop_tool.drag_start_doc;
                                            self.crop_tool.rect = Some(apply_crop_handle_drag(
                                                start_r, handle, delta, doc.width, doc.height,
                                                aspect,
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Move => {
                            self.sync_move_tool_scope(doc);
                            self.move_tool.hover_outline = None;

                            let active_paint_has_sel = active_layer_opt
                                .is_some_and(|l| l.kind == LayerNodeKind::Paint)
                                && self
                                    .selections_by_doc
                                    .get(&doc.id)
                                    .is_some_and(|m| !m.is_empty());
                            let snap_to_layers =
                                state.snap_config.enabled && state.snap_config.snap_to_layers;

                            // Smart cursor (pure move, no canvas selection)
                            if resp.hovered() || resp.dragged() {
                                if resp.dragged() {
                                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                                } else {
                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                }
                            }

                            // Double-click a Text Object on the active Vector Layer -> open live Text Editor
                            if resp.double_clicked()
                                && let Ok(lid) = self.check_vector_edit_target(doc)
                                && let Some(items) = self.vector_layers.get(&lid)
                                && let Some(idx) = hit_test_vector_item(&tf, items, pointer, 9.0)
                                && items[idx].is_text()
                            {
                                let item_clone = items[idx].clone();
                                self.move_tool.clear_transient();
                                self.text_tool.begin_edit_item(doc.id, lid, &item_clone);
                                self.rerender_vector_layer(doc, lid, None, None);
                                self.dispatch(AppCommand::SelectTool { tool: ToolId::Text });
                            } else if resp.drag_started() {
                                self.move_tool.context_menu = None;
                                self.move_tool.hover_outline = None;

                                // Pure Move mode (selection disabled on Move Tool):
                                // 1. Active pixel selection (Floating Selection drag)
                                // 2. Selected vector object(s) / path(s) on active Vector layer
                                // 3. Active layer (or Layers-Panel multi-selection) fallback
                                if !alt_down && active_paint_has_sel {
                                    let lid = doc.active_layer_id;
                                    self.begin_multi_target_move_drag(
                                        doc,
                                        &[MoveTarget::Layer(lid)],
                                        doc_pt,
                                        true,
                                        snap_to_layers,
                                    );
                                } else {
                                    self.commit_move_floating_selection();
                                    let mut drag_targets: Vec<MoveTarget> = if active_layer_opt
                                        .is_some_and(|l| l.kind == LayerNodeKind::Vector)
                                        && self.select_shape_tool.active_layer_id
                                            == Some(doc.active_layer_id)
                                        && !self.select_shape_tool.selected_ids.is_empty()
                                    {
                                        self.select_shape_tool
                                            .selected_ids
                                            .iter()
                                            .map(|&item_id| MoveTarget::VectorObject {
                                                layer_id: doc.active_layer_id,
                                                item_id,
                                            })
                                            .collect()
                                    } else if self.move_tool.selected_targets.len() > 1 {
                                        self.move_tool.selected_targets.clone()
                                    } else {
                                        vec![MoveTarget::Layer(doc.active_layer_id)]
                                    };
                                    if drag_targets.is_empty() {
                                        drag_targets.push(MoveTarget::Layer(doc.active_layer_id));
                                    }
                                    self.move_tool.set_targets(drag_targets.clone());

                                    if alt_down
                                        && drag_targets
                                            .iter()
                                            .all(|t| matches!(t, MoveTarget::Layer(_)))
                                    {
                                        let root_ids: Vec<u64> =
                                            drag_targets.iter().map(|t| t.layer_id()).collect();
                                        let (work_doc, effective_roots) =
                                            self.duplicate_layers_for_alt_drag(doc, &root_ids);
                                        let dup_targets: Vec<MoveTarget> = effective_roots
                                            .into_iter()
                                            .map(MoveTarget::Layer)
                                            .collect();
                                        self.begin_multi_target_move_drag(
                                            &work_doc,
                                            &dup_targets,
                                            doc_pt,
                                            false,
                                            snap_to_layers,
                                        );
                                    } else {
                                        self.begin_multi_target_move_drag(
                                            doc,
                                            &drag_targets,
                                            doc_pt,
                                            false,
                                            snap_to_layers,
                                        );
                                        if self.move_tool.multi_drag.is_none()
                                            && drag_targets.iter().any(|t| {
                                                doc.layers
                                                    .iter()
                                                    .find(|l| l.id == t.layer_id())
                                                    .is_some_and(|l| {
                                                        Self::is_layer_effectively_locked_in(
                                                            &doc.layers,
                                                            l,
                                                        )
                                                    })
                                            })
                                        {
                                            self.status_notice =
                                                Some("Layer position is locked.".to_owned());
                                        }
                                    }
                                }
                            } else if resp.dragged() {
                                if self.select_shape_drag.is_some() {
                                    self.update_select_shape_drag(
                                        state,
                                        doc,
                                        tf.zoom() as f32,
                                        [doc_pt.x, doc_pt.y],
                                        pointer,
                                        shift_down,
                                    );
                                } else if self.move_tool.multi_drag.is_some() {
                                    self.update_multi_layer_move_drag(
                                        state,
                                        doc,
                                        tf.zoom() as f32,
                                        doc_pt,
                                        shift_down,
                                    );
                                }
                            }
                        }
                        ToolId::MarqueeRect => {
                            let inside_sel = eff_sel_op == SelectionOp::Replace
                                && self.selections_by_doc.get(&doc.id).is_some_and(|m| {
                                    !m.is_empty()
                                        && doc_pt.x >= 0.0
                                        && doc_pt.y >= 0.0
                                        && (doc_pt.x as u32) < doc.width
                                        && (doc_pt.y as u32) < doc.height
                                        && m.alpha_at(doc_pt.x as u32, doc_pt.y as u32) > 0.0
                                });
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(
                                    if self.selection_move_drag.is_some() || inside_sel {
                                        egui::CursorIcon::Move
                                    } else {
                                        egui::CursorIcon::Crosshair
                                    },
                                );
                            }
                            if resp.drag_started() {
                                if inside_sel && let Some(sel) = self.selections_by_doc.get(&doc.id)
                                {
                                    self.selection_move_drag =
                                        Some((doc.id, doc_pt, sel.raw_mask().to_vec()));
                                } else {
                                    self.marquee_drag_op = eff_sel_op;
                                    self.marquee_drag = Some((doc_pt, doc_pt, doc_pt));
                                }
                            } else if resp.dragged() {
                                if let Some((did, start, before_mask)) =
                                    self.selection_move_drag.as_ref()
                                    && *did == doc.id
                                {
                                    let mut dx = (doc_pt.x - start.x).round() as i32;
                                    let mut dy = (doc_pt.y - start.y).round() as i32;
                                    if shift_down {
                                        if dx.abs() >= dy.abs() {
                                            dy = 0;
                                        } else {
                                            dx = 0;
                                        }
                                    }
                                    if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                                        sel.raw_mask_mut().copy_from_slice(before_mask);
                                        sel.rebuild_cache();
                                        sel.translate(dx, dy);
                                        self.invalidate_quick_mask_texture(doc.id);
                                    }
                                } else if let Some((start, _, _)) = self.marquee_drag {
                                    let (a, b) =
                                        compute_marquee_rect(start, doc_pt, shift_down, alt_down);
                                    self.marquee_drag = Some((start, a, b));
                                }
                            }
                        }
                        ToolId::Lasso => {
                            let is_freehand = self.lasso_mode == LassoToolMode::Freehand;
                            let inside_sel = is_freehand
                                && eff_sel_op == SelectionOp::Replace
                                && self.selections_by_doc.get(&doc.id).is_some_and(|m| {
                                    !m.is_empty()
                                        && doc_pt.x >= 0.0
                                        && doc_pt.y >= 0.0
                                        && (doc_pt.x as u32) < doc.width
                                        && (doc_pt.y as u32) < doc.height
                                        && m.alpha_at(doc_pt.x as u32, doc_pt.y as u32) > 0.0
                                });
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(
                                    if self.selection_move_drag.is_some() || inside_sel {
                                        egui::CursorIcon::Move
                                    } else {
                                        egui::CursorIcon::Crosshair
                                    },
                                );
                            }
                            match self.lasso_mode {
                                LassoToolMode::Polygonal => {
                                    if resp.double_clicked() {
                                        if self.polygonal_lasso_points.len() >= 3 {
                                            self.commit_polygonal_lasso(state);
                                        }
                                    } else if resp.clicked() {
                                        let close_to_first = self.polygonal_lasso_points.len() >= 3
                                            && {
                                                let first = self.polygonal_lasso_points[0];
                                                let first_screen =
                                                    tf.map_to_widget(Pos2::new(first.0, first.1));
                                                pointer.distance(first_screen) <= 8.0
                                            };
                                        if close_to_first {
                                            self.commit_polygonal_lasso(state);
                                        } else {
                                            if self.polygonal_lasso_points.is_empty() {
                                                self.polygonal_lasso_op = eff_sel_op;
                                            }
                                            self.polygonal_lasso_points.push((doc_pt.x, doc_pt.y));
                                        }
                                    }
                                }
                                LassoToolMode::Magnetic => {
                                    if resp.double_clicked() {
                                        if self.polygonal_lasso_points.len() >= 3 {
                                            self.commit_polygonal_lasso(state);
                                        }
                                    } else if resp.clicked() {
                                        let close_to_first = self.polygonal_lasso_points.len() >= 3
                                            && {
                                                let first = self.polygonal_lasso_points[0];
                                                let first_screen =
                                                    tf.map_to_widget(Pos2::new(first.0, first.1));
                                                pointer.distance(first_screen) <= 8.0
                                            };
                                        if close_to_first {
                                            if let Some((did, ref map)) = self.magnetic_edge_map
                                                && did == doc.id
                                                && let (Some(&last), Some(&first)) = (
                                                    self.polygonal_lasso_points.last(),
                                                    self.polygonal_lasso_points.first(),
                                                )
                                            {
                                                let seg = map.trace_segment(
                                                    last,
                                                    first,
                                                    self.magnetic_width_px,
                                                );
                                                for pt in seg.into_iter().skip(1) {
                                                    self.polygonal_lasso_points.push(pt);
                                                }
                                            }
                                            self.commit_polygonal_lasso(state);
                                        } else {
                                            if self
                                                .magnetic_edge_map
                                                .as_ref()
                                                .is_none_or(|(did, _)| *did != doc.id)
                                            {
                                                let flat = self.composite_doc_buffer(doc);
                                                self.magnetic_edge_map = Some((
                                                    doc.id,
                                                    SobelEdgeMap::from_rgba(
                                                        &flat, doc.width, doc.height,
                                                    ),
                                                ));
                                            }
                                            let snapped = if let Some((_, ref map)) =
                                                self.magnetic_edge_map
                                            {
                                                map.snap_point(
                                                    doc_pt.x,
                                                    doc_pt.y,
                                                    self.magnetic_width_px,
                                                    0.08,
                                                )
                                            } else {
                                                (doc_pt.x, doc_pt.y)
                                            };
                                            if self.polygonal_lasso_points.is_empty() {
                                                self.polygonal_lasso_op = eff_sel_op;
                                                self.polygonal_lasso_points.push(snapped);
                                            } else if let (Some(&last), Some((_, map))) = (
                                                self.polygonal_lasso_points.last(),
                                                self.magnetic_edge_map.as_ref(),
                                            ) {
                                                let seg = map.trace_segment(
                                                    last,
                                                    snapped,
                                                    self.magnetic_width_px,
                                                );
                                                for pt in seg.into_iter().skip(1) {
                                                    self.polygonal_lasso_points.push(pt);
                                                }
                                            } else {
                                                self.polygonal_lasso_points.push(snapped);
                                            }
                                        }
                                    }
                                }
                                LassoToolMode::Bezier => {
                                    if resp.double_clicked() {
                                        if self.bezier_sel_nodes.len() >= 3 {
                                            self.commit_bezier_selection(state);
                                        }
                                    } else if resp.drag_started() || resp.clicked() {
                                        let close_to_first = self.bezier_sel_nodes.len() >= 3 && {
                                            let first = self.bezier_sel_nodes[0].pos;
                                            let first_screen =
                                                tf.map_to_widget(Pos2::new(first[0], first[1]));
                                            pointer.distance(first_screen) <= 8.0
                                        };
                                        if close_to_first {
                                            self.commit_bezier_selection(state);
                                        } else {
                                            if self.bezier_sel_nodes.is_empty() {
                                                self.bezier_sel_op = eff_sel_op;
                                            }
                                            self.bezier_sel_nodes
                                                .push(BezierNode::corner([doc_pt.x, doc_pt.y]));
                                            self.bezier_sel_dragging = resp.drag_started();
                                        }
                                    } else if resp.dragged()
                                        && self.bezier_sel_dragging
                                        && let Some(last) = self.bezier_sel_nodes.last_mut()
                                    {
                                        let dx = doc_pt.x - last.pos[0];
                                        let dy = doc_pt.y - last.pos[1];
                                        if dx * dx + dy * dy >= 4.0 {
                                            last.handle_out = [doc_pt.x, doc_pt.y];
                                            last.handle_in = [last.pos[0] - dx, last.pos[1] - dy];
                                            last.smooth = true;
                                        }
                                    }
                                }
                                LassoToolMode::Freehand => {
                                    if resp.drag_started() {
                                        if inside_sel
                                            && let Some(sel) = self.selections_by_doc.get(&doc.id)
                                        {
                                            self.selection_move_drag =
                                                Some((doc.id, doc_pt, sel.raw_mask().to_vec()));
                                        } else {
                                            self.lasso_drag_op = eff_sel_op;
                                            self.lasso_points.clear();
                                            self.lasso_points.push(doc_pt);
                                        }
                                    } else if resp.dragged() {
                                        if let Some((did, start, before_mask)) =
                                            self.selection_move_drag.as_ref()
                                            && *did == doc.id
                                        {
                                            let mut dx = (doc_pt.x - start.x).round() as i32;
                                            let mut dy = (doc_pt.y - start.y).round() as i32;
                                            if shift_down {
                                                if dx.abs() >= dy.abs() {
                                                    dy = 0;
                                                } else {
                                                    dx = 0;
                                                }
                                            }
                                            if let Some(sel) =
                                                self.selections_by_doc.get_mut(&doc.id)
                                            {
                                                sel.raw_mask_mut().copy_from_slice(before_mask);
                                                sel.rebuild_cache();
                                                sel.translate(dx, dy);
                                                self.invalidate_quick_mask_texture(doc.id);
                                            }
                                        } else if self
                                            .lasso_points
                                            .last()
                                            .is_none_or(|p| p.distance(doc_pt) >= 2.0)
                                        {
                                            self.lasso_points.push(doc_pt);
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::MagicWand => {
                            if self.magic_wand_mode == MagicWandToolMode::QuickSelection {
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                                }
                                if resp.drag_started() || resp.clicked() {
                                    let before = self
                                        .selections_by_doc
                                        .get(&doc.id)
                                        .map(|m| m.raw_mask().to_vec())
                                        .unwrap_or_else(|| {
                                            vec![0u8; (doc.width as usize) * (doc.height as usize)]
                                        });
                                    self.quick_select_stroke_before = Some((doc.id, before));
                                    let sample_buf = if self.wand_sample_all_layers {
                                        self.composite_doc_buffer(doc)
                                    } else {
                                        self.snapshot_layer_pixels(doc, doc.active_layer_id)
                                    };
                                    self.quick_select_sample_buf = Some((doc.id, sample_buf));
                                    let subtract = eff_sel_op == SelectionOp::Subtract || alt_down;
                                    let params = QuickSelectParams {
                                        radius: self.quick_select_radius,
                                        tolerance: self.quick_select_tolerance,
                                        edge_sensitivity: self.quick_select_edge_sensitivity,
                                        subtract,
                                    };
                                    if let Some((_, ref sbuf)) = self.quick_select_sample_buf {
                                        let sel =
                                            self.selections_by_doc.entry(doc.id).or_insert_with(
                                                || SelectionMask::new_empty(doc.width, doc.height),
                                            );
                                        if apply_quick_select_dab(
                                            sbuf, doc.width, doc.height, doc_pt.x, doc_pt.y,
                                            params, sel,
                                        )
                                        .is_some()
                                        {
                                            self.invalidate_quick_mask_texture(doc.id);
                                        }
                                    }
                                    if resp.clicked()
                                        && !resp.dragged()
                                        && let Some((did, before_mask)) =
                                            self.quick_select_stroke_before.take()
                                    {
                                        self.quick_select_sample_buf = None;
                                        if let Some(sel) = self.selections_by_doc.get(&did) {
                                            let after = sel.raw_mask().to_vec();
                                            if after != before_mask {
                                                self.push_selection_undo(
                                                    did,
                                                    "Quick Selection",
                                                    doc.width,
                                                    doc.height,
                                                    Some(before_mask),
                                                    Some(after),
                                                );
                                            }
                                        }
                                    }
                                } else if resp.dragged()
                                    && let Some((did, ref sbuf)) = self.quick_select_sample_buf
                                    && did == doc.id
                                {
                                    let subtract = eff_sel_op == SelectionOp::Subtract || alt_down;
                                    let params = QuickSelectParams {
                                        radius: self.quick_select_radius,
                                        tolerance: self.quick_select_tolerance,
                                        edge_sensitivity: self.quick_select_edge_sensitivity,
                                        subtract,
                                    };
                                    let sel =
                                        self.selections_by_doc.entry(doc.id).or_insert_with(|| {
                                            SelectionMask::new_empty(doc.width, doc.height)
                                        });
                                    if apply_quick_select_dab(
                                        sbuf, doc.width, doc.height, doc_pt.x, doc_pt.y, params,
                                        sel,
                                    )
                                    .is_some()
                                    {
                                        self.invalidate_quick_mask_texture(doc.id);
                                    }
                                }
                            } else {
                                let inside_sel = eff_sel_op == SelectionOp::Replace
                                    && self.selections_by_doc.get(&doc.id).is_some_and(|m| {
                                        !m.is_empty()
                                            && doc_pt.x >= 0.0
                                            && doc_pt.y >= 0.0
                                            && (doc_pt.x as u32) < doc.width
                                            && (doc_pt.y as u32) < doc.height
                                            && m.alpha_at(doc_pt.x as u32, doc_pt.y as u32) > 0.0
                                    });
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(
                                        if self.selection_move_drag.is_some() || inside_sel {
                                            egui::CursorIcon::Move
                                        } else {
                                            egui::CursorIcon::Crosshair
                                        },
                                    );
                                }
                                if resp.drag_started()
                                    && inside_sel
                                    && let Some(sel) = self.selections_by_doc.get(&doc.id)
                                {
                                    self.selection_move_drag =
                                        Some((doc.id, doc_pt, sel.raw_mask().to_vec()));
                                } else if resp.dragged()
                                    && let Some((did, start, before_mask)) =
                                        self.selection_move_drag.as_ref()
                                    && *did == doc.id
                                {
                                    let mut dx = (doc_pt.x - start.x).round() as i32;
                                    let mut dy = (doc_pt.y - start.y).round() as i32;
                                    if shift_down {
                                        if dx.abs() >= dy.abs() {
                                            dy = 0;
                                        } else {
                                            dx = 0;
                                        }
                                    }
                                    if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                                        sel.raw_mask_mut().copy_from_slice(before_mask);
                                        sel.rebuild_cache();
                                        sel.translate(dx, dy);
                                        self.invalidate_quick_mask_texture(doc.id);
                                    }
                                } else if resp.clicked() {
                                    let sx = doc_pt.x.floor() as i32;
                                    let sy = doc_pt.y.floor() as i32;
                                    if sx >= 0
                                        && sy >= 0
                                        && (sx as u32) < doc.width
                                        && (sy as u32) < doc.height
                                    {
                                        let sample_buf = if self.wand_sample_all_layers {
                                            let owned_layers = self.build_doc_layer_buffers(doc);
                                            let exports: Vec<OraLayerExport<'_>> = owned_layers
                                                .iter()
                                                .map(|(name, vis, op, bm, buf, vjson)| {
                                                    OraLayerExport {
                                                        name,
                                                        visible: *vis,
                                                        opacity_pct: *op,
                                                        blend_mode: *bm,
                                                        rgba8: buf,
                                                        vector_json: vjson.as_deref(),
                                                    }
                                                })
                                                .collect();
                                            composite_flat_rgba8(
                                                doc.width,
                                                doc.height,
                                                doc.background_rgba,
                                                &exports,
                                            )
                                        } else {
                                            let byte_len =
                                                (doc.width as usize) * (doc.height as usize) * 4;
                                            self.layer_pixels
                                                .get(&doc.active_layer_id)
                                                .filter(|(w, h, _)| {
                                                    *w == doc.width && *h == doc.height
                                                })
                                                .map(|(_, _, p)| p.clone())
                                                .unwrap_or_else(|| vec![0u8; byte_len])
                                        };
                                        let before = self
                                            .selections_by_doc
                                            .get(&doc.id)
                                            .map(|m| m.raw_mask().to_vec());
                                        let sel =
                                            self.selections_by_doc.entry(doc.id).or_insert_with(
                                                || SelectionMask::new_empty(doc.width, doc.height),
                                            );
                                        sel.apply_magic_wand_ex(
                                            &sample_buf,
                                            sx as u32,
                                            sy as u32,
                                            state.wand_tolerance,
                                            self.wand_contiguous,
                                            self.selection_anti_alias,
                                            eff_sel_op,
                                        );
                                        let after = Some(sel.raw_mask().to_vec());
                                        self.invalidate_quick_mask_texture(doc.id);
                                        self.push_selection_undo(
                                            doc.id,
                                            "Magic Wand",
                                            doc.width,
                                            doc.height,
                                            before,
                                            after,
                                        );
                                    }
                                }
                            }
                        }
                        ToolId::Brush | ToolId::Eraser => {
                            if resp.hovered() && !can_paint_active {
                                ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
                            }
                            if shift_down
                                && !ctrl_down
                                && resp.clicked()
                                && can_paint_active
                                && let Some((prev_doc_id, prev_pt)) = self.last_brush_end_pt
                                && prev_doc_id == doc.id
                            {
                                // Patchy/Krita Shift+Click: join previous stroke end with straight line
                                let lid = doc.active_layer_id;
                                let alpha_locked = active_layer_opt.is_some_and(|l| l.alpha_locked);
                                let params = BrushStrokeParams {
                                    color: state.fg_color,
                                    bg_color: state.bg_color,
                                    tip_shape: state.brush_tip_shape,
                                    size: state.brush_size as f32,
                                    hardness: state.brush_hardness as f32 / 100.0,
                                    opacity: state.brush_opacity as f32 / 100.0,
                                    flow: state.brush_flow as f32 / 100.0,
                                    spacing: state.brush_spacing_pct as f32 / 100.0,
                                    roundness: state.brush_roundness_pct as f32 / 100.0,
                                    angle_deg: state.brush_angle_deg as f32,
                                    smoothing_mode: BrushSmoothingMode::Off,
                                    smoothing_amount: 0.0,
                                    blend_mode: BlendMode::Normal,
                                    alpha_locked,
                                    eraser_mode: is_eraser_active,
                                    style: self.brush_style.clone(),
                                    custom_tip: self.active_brush_custom_tip.clone(),
                                    art_ribbon: self.active_art_ribbon.clone(),
                                };
                                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                let buf = &mut self
                                    .layer_pixels
                                    .entry(lid)
                                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                                    .2;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                let undo_opt = if self.brush_style.art_ribbon.enabled
                                    && self.active_art_ribbon.is_some()
                                {
                                    let u = stroke_polyline_with_brush(
                                        doc.id,
                                        lid,
                                        doc.width,
                                        doc.height,
                                        buf,
                                        sel_ref,
                                        params,
                                        &[(prev_pt.x, prev_pt.y), (doc_pt.x, doc_pt.y)],
                                    );
                                    if let Some(ref undo) = u {
                                        self.update_layer_texture_partial(lid, undo.rect);
                                    }
                                    u
                                } else if !self.brush_symmetry.is_active()
                                    && params.style.shape_dynamics_enabled
                                    && params.style.end_taper_pct > 0
                                {
                                    let poly = [(prev_pt.x, prev_pt.y), (doc_pt.x, doc_pt.y)];
                                    let u = stroke_polyline_with_brush(
                                        doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                        &poly,
                                    );
                                    if let Some(ref undo) = u {
                                        self.update_layer_texture_partial(lid, undo.rect);
                                    }
                                    u
                                } else {
                                    let (mut sess, d0) = BrushStrokeSession::begin(
                                        doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                        prev_pt.x, prev_pt.y,
                                    );
                                    let mut dirty = PixelRect::union_opt(
                                        d0,
                                        sess.stamp_line(
                                            buf,
                                            sel_ref,
                                            (prev_pt.x, prev_pt.y),
                                            (doc_pt.x, doc_pt.y),
                                        ),
                                    );
                                    if self.brush_symmetry.is_active() {
                                        for (ma, mb) in self
                                            .brush_symmetry
                                            .mirror_segment(
                                                [prev_pt.x, prev_pt.y],
                                                [doc_pt.x, doc_pt.y],
                                            )
                                            .into_iter()
                                            .skip(1)
                                        {
                                            let md = sess.stamp_line(
                                                buf,
                                                sel_ref,
                                                (ma[0], ma[1]),
                                                (mb[0], mb[1]),
                                            );
                                            dirty = PixelRect::union_opt(dirty, md);
                                        }
                                    }
                                    let u = sess.finish(buf);
                                    if let Some(d) = dirty {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                    u
                                };
                                if let Some(undo) = undo_opt {
                                    self.push_pixel_undo(
                                        if is_eraser_active {
                                            "Eraser Stroke"
                                        } else {
                                            "Brush Stroke"
                                        },
                                        undo,
                                    );
                                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                }
                                self.last_brush_end_pt = Some((doc.id, doc_pt));
                            } else if !shift_down {
                                self.brush_resize_anchor = None;
                                let (primary_pressed, primary_down) = ctx.input(|i| {
                                    (i.pointer.primary_pressed(), i.pointer.primary_down())
                                });
                                let brush_press_start = resp.is_pointer_button_down_on()
                                    && primary_pressed
                                    && self.active_brush_session.is_none()
                                    && self.active_mask_stroke.is_none()
                                    && self.active_ribbon_stroke.is_none();
                                let use_art_ribbon = !state.quick_mask
                                    && self.brush_style.art_ribbon.enabled
                                    && self.active_art_ribbon.is_some();
                                if brush_press_start {
                                    if can_paint_active {
                                        if use_art_ribbon {
                                            self.active_ribbon_stroke =
                                                Some((doc.id, doc.active_layer_id, vec![doc_pt]));
                                        } else {
                                            let alpha_locked =
                                                active_layer_opt.is_some_and(|l| l.alpha_locked);
                                            let params = self.build_active_brush_params(
                                                state,
                                                alpha_locked,
                                                is_eraser_active,
                                            );
                                            if state.quick_mask {
                                                let sel = self
                                                    .selections_by_doc
                                                    .entry(doc.id)
                                                    .or_insert_with(|| {
                                                        SelectionMask::new_empty(
                                                            doc.width, doc.height,
                                                        )
                                                    });
                                                let (sess, dirty) = BrushMaskStrokeSession::begin(
                                                    doc.id, sel, params, doc_pt.x, doc_pt.y,
                                                );
                                                self.active_mask_stroke = Some(sess);
                                                if let Some(d) = dirty {
                                                    self.update_quick_mask_texture_partial(
                                                        doc.id, d,
                                                    );
                                                }
                                            } else {
                                                let lid = doc.active_layer_id;
                                                let byte_len = (doc.width as usize)
                                                    * (doc.height as usize)
                                                    * 4;
                                                self.layer_pixels.entry(lid).or_insert_with(|| {
                                                    (doc.width, doc.height, vec![0u8; byte_len])
                                                });
                                                self.ensure_layer_texture(&ctx, lid);
                                                let buf = &mut self
                                                    .layer_pixels
                                                    .get_mut(&lid)
                                                    .expect("layer buffer initialized")
                                                    .2;
                                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                                let (mut sess, mut dirty) =
                                                    BrushStrokeSession::begin(
                                                        doc.id, lid, doc.width, doc.height, buf,
                                                        sel_ref, params, doc_pt.x, doc_pt.y,
                                                    );
                                                if self.brush_symmetry.is_active() {
                                                    for mp in self
                                                        .brush_symmetry
                                                        .mirror_point([doc_pt.x, doc_pt.y])
                                                        .into_iter()
                                                        .skip(1)
                                                    {
                                                        let md = sess.stamp_line(
                                                            buf,
                                                            sel_ref,
                                                            (mp[0], mp[1]),
                                                            (mp[0], mp[1]),
                                                        );
                                                        dirty = PixelRect::union_opt(dirty, md);
                                                    }
                                                    self.last_sym_brush_pt =
                                                        Some([doc_pt.x, doc_pt.y]);
                                                }
                                                self.active_brush_session = Some(sess);
                                                if let Some(d) = dirty {
                                                    self.update_layer_texture_partial(lid, d);
                                                }
                                            }
                                        }
                                    } else if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else if primary_down || resp.dragged() {
                                    if let Some((did, _lid, pts)) =
                                        self.active_ribbon_stroke.as_mut()
                                        && *did == doc.id
                                    {
                                        if pts.last().is_none_or(|p| p.distance(doc_pt) >= 2.0) {
                                            pts.push(doc_pt);
                                        }
                                    } else if let Some(sess) = self.active_mask_stroke.as_mut()
                                        && sess.doc_id() == doc.id
                                    {
                                        let dirty = if let Some(sel) =
                                            self.selections_by_doc.get_mut(&doc.id)
                                        {
                                            sess.move_to(sel, doc_pt.x, doc_pt.y)
                                        } else {
                                            None
                                        };
                                        if let Some(d) = dirty {
                                            self.update_quick_mask_texture_partial(doc.id, d);
                                        }
                                    } else if let Some(sess) = self.active_brush_session.as_mut()
                                        && sess.doc_id() == doc.id
                                    {
                                        let lid = sess.layer_id();
                                        let sel_ref = self.selections_by_doc.get(&doc.id);
                                        let dirty = if let Some((_, _, buf)) =
                                            self.layer_pixels.get_mut(&lid)
                                        {
                                            let mut d =
                                                sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y);
                                            if self.brush_symmetry.is_active() {
                                                let prev = self
                                                    .last_sym_brush_pt
                                                    .unwrap_or([doc_pt.x, doc_pt.y]);
                                                for (ma, mb) in self
                                                    .brush_symmetry
                                                    .mirror_segment(prev, [doc_pt.x, doc_pt.y])
                                                    .into_iter()
                                                    .skip(1)
                                                {
                                                    let md = sess.stamp_line(
                                                        buf,
                                                        sel_ref,
                                                        (ma[0], ma[1]),
                                                        (mb[0], mb[1]),
                                                    );
                                                    d = PixelRect::union_opt(d, md);
                                                }
                                                self.last_sym_brush_pt = Some([doc_pt.x, doc_pt.y]);
                                            }
                                            d
                                        } else {
                                            None
                                        };
                                        if let Some(d) = dirty {
                                            self.update_layer_texture_partial(lid, d);
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Fill => {
                            let fill_res = resolve_apply_targets(
                                doc,
                                default_apply_options(has_sel_for_paint, false),
                                OperationKind::PixelPaint,
                                has_sel_for_paint,
                                false,
                            );
                            if resp.hovered() {
                                ctx.set_cursor_icon(if fill_res.is_err() {
                                    egui::CursorIcon::NotAllowed
                                } else {
                                    egui::CursorIcon::Crosshair
                                });
                            }
                            if resp.clicked() {
                                match fill_res {
                                    Err(reason) => {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                    Ok(_) => {
                                        let sx = doc_pt.x.floor() as i32;
                                        let sy = doc_pt.y.floor() as i32;
                                        if sx >= 0
                                            && sy >= 0
                                            && (sx as u32) < doc.width
                                            && (sy as u32) < doc.height
                                        {
                                            let lid = doc.active_layer_id;
                                            let alpha_locked =
                                                active_layer_opt.is_some_and(|l| l.alpha_locked);
                                            let color = if self.fill_tool.use_bg_color {
                                                state.bg_color
                                            } else {
                                                state.fg_color
                                            };
                                            let sample_buf = if self.fill_tool.sample_all_layers {
                                                self.composite_doc_buffer(doc)
                                            } else {
                                                self.snapshot_layer_pixels(doc, lid)
                                            };
                                            let byte_len =
                                                (doc.width as usize) * (doc.height as usize) * 4;
                                            let dst_buf = &mut self
                                                .layer_pixels
                                                .entry(lid)
                                                .or_insert_with(|| {
                                                    (doc.width, doc.height, vec![0u8; byte_len])
                                                })
                                                .2;
                                            let sel_ref = self.selections_by_doc.get(&doc.id);
                                            let params = FillParams {
                                                color,
                                                opacity: 1.0,
                                                tolerance: self.fill_tool.tolerance,
                                                contiguous: self.fill_tool.contiguous,
                                                grow_px: self.fill_tool.grow_px,
                                                blend_mode: BlendMode::Normal,
                                                alpha_locked,
                                            };
                                            if let Some(undo) = flood_fill_rgba(
                                                doc.id,
                                                lid,
                                                &sample_buf,
                                                dst_buf,
                                                doc.width,
                                                doc.height,
                                                sx as u32,
                                                sy as u32,
                                                sel_ref,
                                                params,
                                            ) {
                                                let dirty = undo.rect;
                                                self.update_layer_texture_partial(lid, dirty);
                                                self.push_pixel_undo("Flood Fill", undo);
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Gradient => {
                            let can_grad = state.quick_mask || can_paint_active;
                            let lid = doc.active_layer_id;
                            let hit_handle = self.gradient_tool.live_draft.as_ref().and_then(|d| {
                                if d.doc_id != doc.id
                                    || d.layer_id != lid
                                    || d.quick_mask != state.quick_mask
                                {
                                    return None;
                                }
                                let ptr_w = tf.map_to_widget(doc_pt);
                                let a_w = tf.map_to_widget(Pos2::new(d.start[0], d.start[1]));
                                let b_w = tf.map_to_widget(Pos2::new(d.end[0], d.end[1]));
                                if ptr_w.distance(a_w) <= 10.0 {
                                    Some(GradientHandleDrag::Start)
                                } else if ptr_w.distance(b_w) <= 10.0 {
                                    Some(GradientHandleDrag::End)
                                } else {
                                    None
                                }
                            });
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if !can_grad {
                                    egui::CursorIcon::NotAllowed
                                } else if self.gradient_tool.drag_handle != GradientHandleDrag::None
                                {
                                    egui::CursorIcon::Grabbing
                                } else if hit_handle.is_some() {
                                    egui::CursorIcon::Grab
                                } else {
                                    egui::CursorIcon::Crosshair
                                });
                            }
                            if resp.drag_started() {
                                if !can_grad {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else if let Some(h) = hit_handle {
                                    self.gradient_tool.drag_handle = h;
                                } else {
                                    let pt = [doc_pt.x, doc_pt.y];
                                    let reuse_existing =
                                        self.gradient_tool.live_draft.as_ref().is_some_and(|d| {
                                            d.doc_id == doc.id
                                                && d.layer_id == lid
                                                && d.quick_mask == state.quick_mask
                                        });
                                    if reuse_existing {
                                        if let Some(d) = self.gradient_tool.live_draft.as_mut() {
                                            d.start = pt;
                                            d.end = pt;
                                        }
                                        self.gradient_tool.drag_handle = GradientHandleDrag::End;
                                        self.update_gradient_live_preview(state);
                                    } else {
                                        if self.gradient_tool.live_draft.is_some() {
                                            self.cancel_gradient_live_draft();
                                        }
                                        let (before_buf, before_sel_present) = if state.quick_mask {
                                            if let Some(sel) = self.selections_by_doc.get(&doc.id) {
                                                (sel.raw_mask().to_vec(), true)
                                            } else {
                                                (
                                                    vec![
                                                        0u8;
                                                        (doc.width as usize)
                                                            * (doc.height as usize)
                                                    ],
                                                    false,
                                                )
                                            }
                                        } else {
                                            let byte_len =
                                                (doc.width as usize) * (doc.height as usize) * 4;
                                            let buf = self
                                                .layer_pixels
                                                .entry(lid)
                                                .or_insert_with(|| {
                                                    (doc.width, doc.height, vec![0u8; byte_len])
                                                })
                                                .2
                                                .clone();
                                            (buf, false)
                                        };
                                        self.gradient_tool.live_draft = Some(GradientLiveDraft {
                                            doc_id: doc.id,
                                            layer_id: lid,
                                            quick_mask: state.quick_mask,
                                            start: pt,
                                            end: pt,
                                            before_buf,
                                            before_sel_present,
                                        });
                                        self.gradient_tool.drag_handle = GradientHandleDrag::End;
                                    }
                                }
                            } else if resp.dragged()
                                && self.gradient_tool.drag_handle != GradientHandleDrag::None
                            {
                                let raw_pt = [doc_pt.x, doc_pt.y];
                                if let Some(d) = self.gradient_tool.live_draft.as_mut() {
                                    match self.gradient_tool.drag_handle {
                                        GradientHandleDrag::Start => {
                                            d.start = if shift_down {
                                                snap_angle_15_deg(d.end, raw_pt)
                                            } else {
                                                raw_pt
                                            };
                                        }
                                        GradientHandleDrag::End => {
                                            d.end = if shift_down {
                                                snap_angle_15_deg(d.start, raw_pt)
                                            } else {
                                                raw_pt
                                            };
                                        }
                                        GradientHandleDrag::None => {}
                                    }
                                }
                                self.update_gradient_live_preview(state);
                            }
                        }
                        ToolId::Shape => {
                            let shape_res = self.check_shape_or_pen_target(doc);
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if shape_res.is_ok() {
                                    egui::CursorIcon::Crosshair
                                } else {
                                    egui::CursorIcon::NotAllowed
                                });
                            }
                            if resp.drag_started() {
                                match shape_res {
                                    Err(reason) => {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                    Ok(_) => {
                                        let snapped = self.snap_doc_point(
                                            state,
                                            doc,
                                            tf.zoom() as f32,
                                            doc_pt,
                                            &[],
                                        );
                                        let pt = [snapped.x, snapped.y];
                                        self.shape_tool.drag_start = Some(pt);
                                        self.shape_tool.drag_end = Some(pt);
                                        self.shape_tool.drag_shift = shift_down;
                                        self.shape_tool.drag_alt = alt_down;
                                    }
                                }
                            } else if resp.dragged() && self.shape_tool.drag_start.is_some() {
                                let snapped =
                                    self.snap_doc_point(state, doc, tf.zoom() as f32, doc_pt, &[]);
                                self.shape_tool.drag_end = Some([snapped.x, snapped.y]);
                                self.shape_tool.drag_shift = shift_down;
                                self.shape_tool.drag_alt = alt_down;
                                // Live ↑/↓ keys adjust corner radius (Rect) or sides/points (Polygon/Star) while dragging
                                let (up_key, down_key) = ctx.input(|i| {
                                    (
                                        i.key_pressed(egui::Key::ArrowUp),
                                        i.key_pressed(egui::Key::ArrowDown),
                                    )
                                });
                                if up_key || down_key {
                                    let dir = if up_key { 1 } else { -1 };
                                    match self.shape_tool.kind {
                                        ShapeKind::Rectangle => {
                                            if dir > 0 {
                                                let step = if shift_down { 8.0 } else { 2.0 };
                                                self.shape_tool.kind = ShapeKind::RoundedRect;
                                                self.shape_tool.corner_radius = step;
                                            }
                                        }
                                        ShapeKind::RoundedRect => {
                                            let step = if shift_down { 8.0 } else { 2.0 };
                                            self.shape_tool.corner_radius =
                                                (self.shape_tool.corner_radius + dir as f32 * step)
                                                    .clamp(0.0, 512.0);
                                        }
                                        ShapeKind::Polygon | ShapeKind::Star => {
                                            self.shape_tool.sides =
                                                (self.shape_tool.sides as i32 + dir).clamp(3, 24)
                                                    as u32;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        ToolId::Pen => match self.pen_tool.mode {
                            PenToolMode::DrawCurve => {
                                let pen_res = self.check_shape_or_pen_target(doc);
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(if pen_res.is_ok() {
                                        egui::CursorIcon::Crosshair
                                    } else {
                                        egui::CursorIcon::NotAllowed
                                    });
                                }
                                if self.pen_tool.draft_doc_id.is_some_and(|did| did != doc.id) {
                                    self.pen_tool.clear_draft();
                                }
                                let close_to_first = self.pen_tool.draft_nodes.len() >= 3
                                    && self.pen_tool.draft_nodes.first().is_some_and(|first| {
                                        let fs =
                                            tf.map_to_widget(Pos2::new(first.pos[0], first.pos[1]));
                                        pointer.distance(fs) <= 10.0
                                    });
                                if resp.double_clicked() && self.pen_tool.draft_nodes.len() >= 2 {
                                    match pen_res {
                                        Err(reason) => {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                        Ok(_) => {
                                            let closed = close_to_first
                                                || (self.pen_tool.draft_nodes.len() >= 3
                                                    && self.pen_tool.fill_enabled);
                                            self.commit_pen_draft(doc, state, closed, s);
                                        }
                                    }
                                } else if resp.drag_started() {
                                    match pen_res {
                                        Err(reason) => {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                        Ok(_) => {
                                            if close_to_first {
                                                self.commit_pen_draft(doc, state, true, s);
                                            } else {
                                                self.pen_tool.draft_doc_id = Some(doc.id);
                                                self.pen_tool
                                                    .draft_nodes
                                                    .push(BezierNode::corner([doc_pt.x, doc_pt.y]));
                                                self.pen_tool.dragging_new_node = true;
                                            }
                                        }
                                    }
                                } else if resp.dragged() && self.pen_tool.dragging_new_node {
                                    if let Some(last) = self.pen_tool.draft_nodes.last_mut() {
                                        let pos = last.pos;
                                        let dist = (doc_pt.x - pos[0]).hypot(doc_pt.y - pos[1]);
                                        if dist > 2.0 {
                                            last.handle_out = [doc_pt.x, doc_pt.y];
                                            last.handle_in =
                                                [2.0 * pos[0] - doc_pt.x, 2.0 * pos[1] - doc_pt.y];
                                            last.smooth = true;
                                        }
                                    }
                                } else if resp.clicked() {
                                    match pen_res {
                                        Err(reason) => {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                        Ok(_) => {
                                            if close_to_first {
                                                self.commit_pen_draft(doc, state, true, s);
                                            } else {
                                                self.pen_tool.draft_doc_id = Some(doc.id);
                                                self.pen_tool
                                                    .draft_nodes
                                                    .push(BezierNode::corner([doc_pt.x, doc_pt.y]));
                                            }
                                        }
                                    }
                                }
                            }
                            PenToolMode::EditNodes => {
                                let edit_res = self.check_vector_edit_target(doc);
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(if edit_res.is_err() {
                                        egui::CursorIcon::NotAllowed
                                    } else if self.pen_tool.drag_target != PenNodeDragTarget::None {
                                        egui::CursorIcon::Grabbing
                                    } else {
                                        egui::CursorIcon::Default
                                    });
                                }
                                if let Ok(lid) = edit_res {
                                    let active_item_idx =
                                        self.vector_layers.get(&lid).filter(|v| !v.is_empty()).map(
                                            |v| {
                                                self.pen_tool
                                                    .selected_item_idx
                                                    .filter(|&i| i < v.len())
                                                    .unwrap_or(v.len() - 1)
                                            },
                                        );
                                    if resp.double_clicked() {
                                        self.pen_tool.node_menu = None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            let before = self.snapshot_vector_items(lid);
                                            if let Some(items) = self.vector_layers.get_mut(&lid)
                                                && let Some(item) = items.get_mut(i_idx)
                                            {
                                                toggle_node_smooth(item, n_idx);
                                            }
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                            self.rerender_vector_layer(
                                                doc,
                                                lid,
                                                Some(before),
                                                Some("Toggle Smooth Node"),
                                            );
                                        }
                                    } else if resp.drag_started() {
                                        self.pen_tool.node_menu = None;
                                        let mut hit = PenNodeDragTarget::None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                        {
                                            hit = hit_test_vector_node_or_handle(
                                                &tf, item, pointer, 9.0,
                                            );
                                            if hit != PenNodeDragTarget::None {
                                                self.pen_tool.selected_item_idx = Some(i_idx);
                                            }
                                        }
                                        if hit == PenNodeDragTarget::None
                                            && let Some(items) = self.vector_layers.get(&lid)
                                            && let Some(new_i) =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)
                                        {
                                            self.pen_tool.selected_item_idx = Some(new_i);
                                            if let Some(item) = items.get(new_i) {
                                                hit = hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                );
                                            }
                                        }
                                        if hit != PenNodeDragTarget::None {
                                            self.pen_tool.drag_before_items =
                                                Some(self.snapshot_vector_items(lid));
                                            self.pen_tool.drag_target = hit;
                                            let sel_n = match hit {
                                                PenNodeDragTarget::Anchor(n)
                                                | PenNodeDragTarget::HandleIn(n)
                                                | PenNodeDragTarget::HandleOut(n) => Some(n),
                                                PenNodeDragTarget::None => None,
                                            };
                                            self.pen_tool.selected_node_idx = sel_n;
                                        }
                                    } else if resp.dragged()
                                        && self.pen_tool.drag_target != PenNodeDragTarget::None
                                    {
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(items) = self.vector_layers.get_mut(&lid)
                                            && let Some(item) = items.get_mut(i_idx)
                                        {
                                            move_vector_node_or_handle(
                                                item,
                                                self.pen_tool.drag_target,
                                                [doc_pt.x, doc_pt.y],
                                                alt_down,
                                            );
                                        }
                                        self.rerender_vector_layer(doc, lid, None, None);
                                    } else if resp.clicked() {
                                        self.pen_tool.node_menu = None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            self.pen_tool.selected_item_idx = Some(i_idx);
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                        } else if let Some(items) = self.vector_layers.get(&lid)
                                            && let Some(new_i) =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)
                                        {
                                            self.pen_tool.selected_item_idx = Some(new_i);
                                            self.pen_tool.selected_node_idx = None;
                                        }
                                    }
                                } else if (resp.clicked() || resp.drag_started())
                                    && let Err(reason) = edit_res
                                {
                                    self.status_notice =
                                        Some(block_reason_message(s, reason).to_owned());
                                }
                            }
                        },
                        ToolId::Clone => match self.clone_tool.mode {
                            CloneToolMode::PatternStamp => {
                                if resp.drag_started() || resp.clicked() {
                                    if !can_paint_active {
                                        if let Some(reason) = paint_block_reason {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                    } else {
                                        let lid = doc.active_layer_id;
                                        let alpha_lock =
                                            active_layer_opt.is_some_and(|l| l.alpha_locked);
                                        let patterns = builtin_patterns();
                                        let tile = patterns
                                            .get(self.clone_tool.pattern_index)
                                            .or_else(|| patterns.first())
                                            .cloned()
                                            .unwrap_or_else(|| PatternTile {
                                                id: "fallback".to_owned(),
                                                name: "Solid".to_owned(),
                                                width: 1,
                                                height: 1,
                                                rgba: vec![128, 128, 128, 255],
                                                builtin: true,
                                            });
                                        let byte_len =
                                            (doc.width as usize) * (doc.height as usize) * 4;
                                        let buf = &mut self
                                            .layer_pixels
                                            .entry(lid)
                                            .or_insert_with(|| {
                                                (doc.width, doc.height, vec![0u8; byte_len])
                                            })
                                            .2;
                                        let params = PatternStampParams {
                                            size: state.brush_size as f32,
                                            hardness: state.brush_hardness as f32 / 100.0,
                                            opacity: state.brush_opacity as f32 / 100.0,
                                            flow: (state.brush_flow as f32 / 100.0).max(0.05),
                                            spacing: 0.15,
                                            aligned: self.clone_tool.aligned,
                                            scale_pct: self.clone_tool.pattern_scale_pct,
                                            alpha_lock,
                                        };
                                        let mut sess = PatternStampSession::begin(
                                            lid,
                                            doc.width,
                                            doc.height,
                                            params,
                                            tile,
                                            (0, 0),
                                            buf,
                                        );
                                        let sel_ref = self.selections_by_doc.get(&doc.id);
                                        let dirty = sess.stamp_segment(
                                            (doc_pt.x, doc_pt.y),
                                            (doc_pt.x, doc_pt.y),
                                            buf,
                                            sel_ref,
                                        );
                                        if let Some(d) = dirty {
                                            self.update_layer_texture_partial(lid, d);
                                        }
                                        if resp.clicked() && !resp.dragged() {
                                            if let Some((_, _, b)) = self.layer_pixels.get(&lid)
                                                && let Some(tx) = sess.finish(b)
                                            {
                                                push_history_transaction(
                                                    &mut self.undo_stack,
                                                    &mut self.redo_stack,
                                                    tx,
                                                );
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        } else {
                                            self.clone_tool.live_source_pos =
                                                Some([doc_pt.x, doc_pt.y]);
                                            self.clone_tool.active_pattern_session = Some(sess);
                                        }
                                    }
                                } else if resp.dragged()
                                    && let Some(sess) =
                                        self.clone_tool.active_pattern_session.as_mut()
                                {
                                    let lid = doc.active_layer_id;
                                    let prev = self
                                        .clone_tool
                                        .live_source_pos
                                        .unwrap_or([doc_pt.x, doc_pt.y]);
                                    self.clone_tool.live_source_pos = Some([doc_pt.x, doc_pt.y]);
                                    let sel_ref = self.selections_by_doc.get(&doc.id);
                                    if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid)
                                        && let Some(d) = sess.stamp_segment(
                                            (prev[0], prev[1]),
                                            (doc_pt.x, doc_pt.y),
                                            buf,
                                            sel_ref,
                                        )
                                    {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                }
                            }
                            CloneToolMode::SpotHealing => {
                                if resp.drag_started() || resp.clicked() {
                                    if !can_paint_active {
                                        if let Some(reason) = paint_block_reason {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                    } else {
                                        let lid = doc.active_layer_id;
                                        let alpha_lock =
                                            active_layer_opt.is_some_and(|l| l.alpha_locked);
                                        let byte_len =
                                            (doc.width as usize) * (doc.height as usize) * 4;
                                        let buf = &mut self
                                            .layer_pixels
                                            .entry(lid)
                                            .or_insert_with(|| {
                                                (doc.width, doc.height, vec![0u8; byte_len])
                                            })
                                            .2;
                                        let params = SpotHealingParams {
                                            size: state.brush_size as f32,
                                            hardness: state.brush_hardness as f32 / 100.0,
                                            opacity: state.brush_opacity as f32 / 100.0,
                                            alpha_lock,
                                        };
                                        let mut sess = SpotHealingSession::begin(
                                            lid, doc.width, doc.height, params, buf,
                                        );
                                        sess.paint_mask_segment(
                                            (doc_pt.x, doc_pt.y),
                                            (doc_pt.x, doc_pt.y),
                                        );
                                        if resp.clicked() && !resp.dragged() {
                                            let sel_ref = self.selections_by_doc.get(&doc.id);
                                            let (dirty, tx_opt) =
                                                sess.finish_and_heal(buf, sel_ref);
                                            if let Some(d) = dirty {
                                                self.update_layer_texture_partial(lid, d);
                                            }
                                            if let Some(tx) = tx_opt {
                                                push_history_transaction(
                                                    &mut self.undo_stack,
                                                    &mut self.redo_stack,
                                                    tx,
                                                );
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        } else {
                                            self.clone_tool.healing_stroke_points.clear();
                                            self.clone_tool
                                                .healing_stroke_points
                                                .push([doc_pt.x, doc_pt.y]);
                                            self.clone_tool.active_healing_session = Some(sess);
                                        }
                                    }
                                } else if resp.dragged()
                                    && let Some(sess) =
                                        self.clone_tool.active_healing_session.as_mut()
                                {
                                    let prev = self
                                        .clone_tool
                                        .healing_stroke_points
                                        .last()
                                        .copied()
                                        .unwrap_or([doc_pt.x, doc_pt.y]);
                                    sess.paint_mask_segment(
                                        (prev[0], prev[1]),
                                        (doc_pt.x, doc_pt.y),
                                    );
                                    self.clone_tool
                                        .healing_stroke_points
                                        .push([doc_pt.x, doc_pt.y]);
                                }
                            }
                            CloneToolMode::CloneStamp => {
                                if alt_down && (resp.clicked() || resp.drag_started()) {
                                    self.clone_tool.source_pos = Some([doc_pt.x, doc_pt.y]);
                                    self.clone_tool.aligned_offset = None;
                                    self.clone_tool.live_source_pos = Some([doc_pt.x, doc_pt.y]);
                                } else if resp.drag_started() || resp.clicked() {
                                    if !can_paint_active {
                                        if let Some(reason) = paint_block_reason {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                    } else if let Some(src_pt) = self.clone_tool.source_pos {
                                        let offset = if self.clone_tool.aligned {
                                            if let Some(off) = self.clone_tool.aligned_offset {
                                                off
                                            } else {
                                                let off =
                                                    [src_pt[0] - doc_pt.x, src_pt[1] - doc_pt.y];
                                                self.clone_tool.aligned_offset = Some(off);
                                                off
                                            }
                                        } else {
                                            [src_pt[0] - doc_pt.x, src_pt[1] - doc_pt.y]
                                        };
                                        self.clone_tool.live_source_pos =
                                            Some([doc_pt.x + offset[0], doc_pt.y + offset[1]]);
                                        let lid = doc.active_layer_id;
                                        let alpha_locked =
                                            active_layer_opt.is_some_and(|l| l.alpha_locked);
                                        let src_buf = if self.clone_tool.sample_all_layers {
                                            self.composite_doc_buffer(doc)
                                        } else {
                                            self.snapshot_layer_pixels(doc, lid)
                                        };
                                        let byte_len =
                                            (doc.width as usize) * (doc.height as usize) * 4;
                                        let buf = &mut self
                                            .layer_pixels
                                            .entry(lid)
                                            .or_insert_with(|| {
                                                (doc.width, doc.height, vec![0u8; byte_len])
                                            })
                                            .2;
                                        let sel_ref = self.selections_by_doc.get(&doc.id);
                                        let params = CloneStampParams {
                                            size: state.brush_size as f32,
                                            hardness: state.brush_hardness as f32 / 100.0,
                                            opacity: state.brush_opacity as f32 / 100.0,
                                            alpha_locked,
                                            source_offset: offset,
                                        };
                                        let (sess, dirty) = CloneStampSession::begin(
                                            doc.id, lid, doc.width, doc.height, buf, src_buf,
                                            sel_ref, params, doc_pt.x, doc_pt.y,
                                        );
                                        if let Some(d) = dirty {
                                            self.update_layer_texture_partial(lid, d);
                                        }
                                        if resp.clicked() && !resp.dragged() {
                                            if let Some((_, _, b)) = self.layer_pixels.get(&lid)
                                                && let Some(undo) = sess.finish(b)
                                            {
                                                self.push_pixel_undo(s.tool_clone, undo);
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        } else {
                                            self.clone_tool.active_session = Some(sess);
                                        }
                                    } else {
                                        self.status_notice = Some(s.clone_hint.to_owned());
                                    }
                                } else if resp.dragged()
                                    && let Some(sess) = self.clone_tool.active_session.as_mut()
                                {
                                    let lid = doc.active_layer_id;
                                    let sel_ref = self.selections_by_doc.get(&doc.id);
                                    if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid)
                                        && let Some(d) =
                                            sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                    {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                    if let Some(off) = self.clone_tool.aligned_offset {
                                        self.clone_tool.live_source_pos =
                                            Some([doc_pt.x + off[0], doc_pt.y + off[1]]);
                                    }
                                }
                            }
                        },
                        ToolId::Blur => {
                            if resp.drag_started() || resp.clicked() {
                                if !can_paint_active {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else {
                                    let lid = doc.active_layer_id;
                                    let alpha_locked =
                                        active_layer_opt.is_some_and(|l| l.alpha_locked);
                                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                    let buf = &mut self
                                        .layer_pixels
                                        .entry(lid)
                                        .or_insert_with(|| {
                                            (doc.width, doc.height, vec![0u8; byte_len])
                                        })
                                        .2;
                                    let sel_ref = self.selections_by_doc.get(&doc.id);
                                    let params = BlurBrushParams {
                                        mode: self.blur_tool.mode,
                                        size: state.brush_size as f32,
                                        hardness: state.brush_hardness as f32 / 100.0,
                                        strength: self.blur_tool.strength as f32 / 100.0,
                                        alpha_locked,
                                    };
                                    let (sess, dirty) = BlurBrushSession::begin(
                                        doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                        doc_pt.x, doc_pt.y,
                                    );
                                    if let Some(d) = dirty {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                    if resp.clicked() && !resp.dragged() {
                                        if let Some((_, _, b)) = self.layer_pixels.get(&lid)
                                            && let Some(undo) = sess.finish(b)
                                        {
                                            self.push_pixel_undo(s.tool_blur, undo);
                                            self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                        }
                                    } else {
                                        self.blur_tool.active_session = Some(sess);
                                    }
                                }
                            } else if resp.dragged()
                                && let Some(sess) = self.blur_tool.active_session.as_mut()
                            {
                                let lid = doc.active_layer_id;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid)
                                    && let Some(d) = sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                {
                                    self.update_layer_texture_partial(lid, d);
                                }
                            }
                        }
                        ToolId::Dodge => {
                            if resp.drag_started() || resp.clicked() {
                                if !can_paint_active {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else {
                                    let lid = doc.active_layer_id;
                                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                    let buf = &mut self
                                        .layer_pixels
                                        .entry(lid)
                                        .or_insert_with(|| {
                                            (doc.width, doc.height, vec![0u8; byte_len])
                                        })
                                        .2;
                                    let sel_ref = self.selections_by_doc.get(&doc.id);
                                    let params = DodgeBurnParams {
                                        mode: self.dodge_tool.mode,
                                        range: self.dodge_tool.range,
                                        size: state.brush_size as f32,
                                        hardness: state.brush_hardness as f32 / 100.0,
                                        exposure: self.dodge_tool.exposure as f32 / 100.0,
                                    };
                                    let (sess, dirty) = DodgeBurnSession::begin(
                                        doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                        doc_pt.x, doc_pt.y,
                                    );
                                    if let Some(d) = dirty {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                    if resp.clicked() && !resp.dragged() {
                                        if let Some((_, _, b)) = self.layer_pixels.get(&lid)
                                            && let Some(undo) = sess.finish(b)
                                        {
                                            self.push_pixel_undo(s.tool_dodge, undo);
                                            self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                        }
                                    } else {
                                        self.dodge_tool.active_session = Some(sess);
                                    }
                                }
                            } else if resp.dragged()
                                && let Some(sess) = self.dodge_tool.active_session.as_mut()
                            {
                                let lid = doc.active_layer_id;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid)
                                    && let Some(d) = sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                {
                                    self.update_layer_texture_partial(lid, d);
                                }
                            }
                        }
                        ToolId::Text => {
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::Text);
                            }
                            if resp.drag_started() && self.text_tool.has_draft(doc.id) {
                                if let Some(anchor) = self.text_tool.anchor_doc {
                                    self.text_tool.dragging_anchor = true;
                                    self.text_tool.drag_offset =
                                        [doc_pt.x - anchor[0], doc_pt.y - anchor[1]];
                                }
                            } else if resp.dragged() && self.text_tool.dragging_anchor {
                                self.text_tool.anchor_doc = Some([
                                    doc_pt.x - self.text_tool.drag_offset[0],
                                    doc_pt.y - self.text_tool.drag_offset[1],
                                ]);
                            } else if resp.clicked() {
                                if !self.text_tool.has_draft(doc.id) {
                                    // Clicking an existing Text Object on the active Vector Layer
                                    // opens it for live non-destructive re-editing.
                                    let hit_text =
                                        self.check_vector_edit_target(doc).ok().and_then(|lid| {
                                            let items = self.vector_layers.get(&lid)?;
                                            let idx =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)?;
                                            let item = items.get(idx)?;
                                            item.is_text().then(|| (lid, item.clone()))
                                        });
                                    if let Some((lid, item)) = hit_text {
                                        self.text_tool.begin_edit_item(doc.id, lid, &item);
                                        self.rerender_vector_layer(doc, lid, None, None);
                                    } else {
                                        self.text_tool.begin_draft(doc.id, [doc_pt.x, doc_pt.y]);
                                    }
                                } else {
                                    self.text_tool.anchor_doc = Some([doc_pt.x, doc_pt.y]);
                                }
                            }
                        }
                        ToolId::SelectShape
                            if self.select_shape_tool.mode == PathSelectMode::DirectSelection =>
                        {
                            // Direct Selection (`A` / `Shift+A`): generous hit-test, immediate press-to-grab,
                            // live hover feedback, segment drag, and multi-node & Bézier handle editing.
                            let (primary_pressed, primary_down) = ctx
                                .input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
                            let cross_layer_hit = if primary_pressed
                                && resp.is_pointer_button_down_on()
                                && self.select_shape_tool.direct_drag_mode
                                    == DirectSelectDragMode::None
                            {
                                self.pick_vector_on_canvas(doc, &tf, pointer)
                                    .filter(|(id, _)| *id != doc.active_layer_id)
                            } else {
                                None
                            };
                            if let Some((lid, idx)) = cross_layer_hit {
                                self.activate_canvas_vector_layer(doc, lid);
                                self.select_shape_tool.selected_ids =
                                    vec![self.vector_layers[&lid][idx].id];
                            }
                            if let Some(lid) = cross_layer_hit
                                .map(|(id, _)| id)
                                .or_else(|| self.check_vector_edit_target(doc).ok())
                            {
                                let live_hit = if self.select_shape_tool.direct_drag_mode
                                    == DirectSelectDragMode::None
                                {
                                    self.vector_layers
                                        .get(&lid)
                                        .map(|items| {
                                            hit_test_direct_select(
                                                &tf,
                                                items,
                                                &self.select_shape_tool.selected_nodes,
                                                pointer,
                                            )
                                        })
                                        .unwrap_or(DirectSelectHoverTarget::None)
                                } else {
                                    self.select_shape_tool.direct_hover_target
                                };
                                self.select_shape_tool.direct_hover_target = live_hit;

                                let sub_mode = self.select_shape_tool.edit_path_sub_mode;
                                if resp.hovered() || primary_down {
                                    ctx.set_cursor_icon(
                                        if self.select_shape_tool.direct_drag_mode
                                            != DirectSelectDragMode::None
                                        {
                                            if self.select_shape_tool.direct_drag_mode
                                                == DirectSelectDragMode::MarqueeNodes
                                            {
                                                egui::CursorIcon::Crosshair
                                            } else {
                                                egui::CursorIcon::Grabbing
                                            }
                                        } else {
                                            match sub_mode {
                                                EditPathSubMode::AddNode => {
                                                    if matches!(
                                                        live_hit,
                                                        DirectSelectHoverTarget::Segment(_, _, _)
                                                    ) {
                                                        egui::CursorIcon::Crosshair
                                                    } else {
                                                        egui::CursorIcon::Default
                                                    }
                                                }
                                                EditPathSubMode::DeleteNode => {
                                                    if matches!(
                                                        live_hit,
                                                        DirectSelectHoverTarget::Anchor(_, _)
                                                    ) {
                                                        egui::CursorIcon::PointingHand
                                                    } else {
                                                        egui::CursorIcon::Default
                                                    }
                                                }
                                                EditPathSubMode::SlicePath => {
                                                    if matches!(
                                                        live_hit,
                                                        DirectSelectHoverTarget::Anchor(_, _)
                                                            | DirectSelectHoverTarget::Segment(
                                                                _,
                                                                _,
                                                                _
                                                            )
                                                    ) {
                                                        egui::CursorIcon::Crosshair
                                                    } else {
                                                        egui::CursorIcon::Default
                                                    }
                                                }
                                                EditPathSubMode::ConvertPoint => {
                                                    if matches!(
                                                        live_hit,
                                                        DirectSelectHoverTarget::Anchor(_, _)
                                                            | DirectSelectHoverTarget::HandleIn(
                                                                _,
                                                                _
                                                            )
                                                            | DirectSelectHoverTarget::HandleOut(
                                                                _,
                                                                _
                                                            )
                                                    ) {
                                                        egui::CursorIcon::Grab
                                                    } else {
                                                        egui::CursorIcon::Default
                                                    }
                                                }
                                                EditPathSubMode::Select => {
                                                    if live_hit != DirectSelectHoverTarget::None {
                                                        egui::CursorIcon::Grab
                                                    } else {
                                                        egui::CursorIcon::Default
                                                    }
                                                }
                                            }
                                        },
                                    );
                                }

                                if sub_mode == EditPathSubMode::Select
                                    && resp.double_clicked()
                                    && let DirectSelectHoverTarget::CornerWidget(iid, cidx) =
                                        live_hit
                                {
                                    // Double-click corner widget -> toggle radius 0 <-> last non-zero radius
                                    self.select_shape_tool.clear_direct_drag();
                                    let before = self.snapshot_vector_items(lid);
                                    let mut next = before.clone();
                                    if let Some(it) = next.iter_mut().find(|it| it.id == iid)
                                        && let Some(w) = it
                                            .live_corner_widgets()
                                            .into_iter()
                                            .find(|w| w.corner_idx == cidx)
                                    {
                                        let target_r = if w.current_radius > 0.5 {
                                            self.select_shape_tool.direct_last_nonzero_radius =
                                                w.current_radius;
                                            0.0
                                        } else {
                                            let fallback =
                                                self.select_shape_tool.direct_last_nonzero_radius;
                                            if fallback > 0.5 { fallback } else { 12.0 }
                                        };
                                        let single = if alt_down { Some(cidx) } else { None };
                                        if it.set_live_corner_radius(single, target_r) {
                                            self.vector_layers.insert(lid, next);
                                            self.rerender_vector_layer(
                                                doc,
                                                lid,
                                                Some(before),
                                                Some("Edit Corner Radius"),
                                            );
                                        }
                                    }
                                } else if sub_mode == EditPathSubMode::Select
                                    && resp.double_clicked()
                                    && let DirectSelectHoverTarget::Anchor(iid, nidx) = live_hit
                                {
                                    // Double-click anchor node -> toggle Smooth <-> Corner
                                    self.select_shape_tool.clear_direct_drag();
                                    self.select_shape_tool.selected_segment = None;
                                    self.select_shape_tool.selected_nodes = vec![(iid, nidx)];
                                    self.apply_direct_select_inspector_action(
                                        state,
                                        DirectSelectInspectorAction::ToggleSmooth,
                                    );
                                } else if sub_mode == EditPathSubMode::Select
                                    && resp.double_clicked()
                                    && let DirectSelectHoverTarget::Segment(iid, seg_idx, _) =
                                        live_hit
                                {
                                    // Double-click segment -> insert anchor node at exact click position `t`
                                    self.select_shape_tool.clear_direct_drag();
                                    let before = self.snapshot_vector_items(lid);
                                    let mut next = before.clone();
                                    if let Some(it) = next.iter_mut().find(|it| it.id == iid) {
                                        let t =
                                            closest_t_on_segment(it, seg_idx, [doc_pt.x, doc_pt.y]);
                                        if split_segment_at_t(it, seg_idx, t) {
                                            self.select_shape_tool.selected_segment = None;
                                            self.select_shape_tool.selected_nodes =
                                                vec![(iid, seg_idx + 1)];
                                            self.vector_layers.insert(lid, next);
                                            self.rerender_vector_layer(
                                                doc,
                                                lid,
                                                Some(before),
                                                Some("Split Segment"),
                                            );
                                        }
                                    }
                                } else if resp.is_pointer_button_down_on()
                                    && primary_pressed
                                    && self.select_shape_tool.direct_drag_mode
                                        == DirectSelectDragMode::None
                                {
                                    let before = self.snapshot_vector_items(lid);
                                    match sub_mode {
                                        EditPathSubMode::AddNode => {
                                            if let DirectSelectHoverTarget::Segment(
                                                iid,
                                                seg_idx,
                                                _,
                                            ) = live_hit
                                            {
                                                let mut next = before.clone();
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                {
                                                    let t = closest_t_on_segment(
                                                        it,
                                                        seg_idx,
                                                        [doc_pt.x, doc_pt.y],
                                                    );
                                                    if split_segment_at_t(it, seg_idx, t) {
                                                        self.select_shape_tool.selected_segment =
                                                            None;
                                                        self.select_shape_tool.selected_nodes =
                                                            vec![(iid, seg_idx + 1)];
                                                        self.vector_layers.insert(lid, next);
                                                        self.rerender_vector_layer(
                                                            doc,
                                                            lid,
                                                            Some(before),
                                                            Some("Add Anchor Node"),
                                                        );
                                                    }
                                                }
                                            } else if let DirectSelectHoverTarget::Anchor(
                                                iid,
                                                nidx,
                                            ) = live_hit
                                            {
                                                self.select_shape_tool.selected_segment = None;
                                                self.select_shape_tool.selected_nodes =
                                                    vec![(iid, nidx)];
                                            }
                                        }
                                        EditPathSubMode::DeleteNode => {
                                            if let DirectSelectHoverTarget::Anchor(iid, nidx) =
                                                live_hit
                                            {
                                                let mut next = before.clone();
                                                let mut removed = false;
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                    && nidx < it.nodes.len()
                                                {
                                                    it.nodes.remove(nidx);
                                                    it.live_shape = None;
                                                    removed = true;
                                                }
                                                if removed {
                                                    next.retain(|it| {
                                                        it.is_text() || it.nodes.len() >= 2
                                                    });
                                                    self.select_shape_tool.selected_segment = None;
                                                    self.select_shape_tool.selected_nodes.clear();
                                                    self.vector_layers.insert(lid, next);
                                                    self.rerender_vector_layer(
                                                        doc,
                                                        lid,
                                                        Some(before),
                                                        Some("Delete Anchor Node"),
                                                    );
                                                }
                                            }
                                        }
                                        EditPathSubMode::SlicePath => {
                                            let mut next = before.clone();
                                            let mut next_id = self.next_vector_item_id;
                                            let sliced = match live_hit {
                                                DirectSelectHoverTarget::Anchor(iid, nidx) => next
                                                    .iter()
                                                    .position(|it| it.id == iid)
                                                    .map(|pos| {
                                                        let pieces = cut_vector_path_at_node(
                                                            &next[pos],
                                                            nidx,
                                                            &mut next_id,
                                                        );
                                                        (pos, pieces, "Cut Path at Node")
                                                    }),
                                                DirectSelectHoverTarget::Segment(
                                                    iid,
                                                    seg_idx,
                                                    _,
                                                ) => next.iter().position(|it| it.id == iid).map(
                                                    |pos| {
                                                        let t = closest_t_on_segment(
                                                            &next[pos],
                                                            seg_idx,
                                                            [doc_pt.x, doc_pt.y],
                                                        );
                                                        let pieces = slice_vector_path_at_segment(
                                                            &next[pos],
                                                            seg_idx,
                                                            t,
                                                            &mut next_id,
                                                        );
                                                        (pos, pieces, "Slice Path Segment")
                                                    },
                                                ),
                                                _ => None,
                                            };
                                            if let Some((pos, pieces, label)) = sliced
                                                && !pieces.is_empty()
                                            {
                                                self.next_vector_item_id = next_id;
                                                let focus_id = pieces
                                                    .last()
                                                    .map(|p| p.id)
                                                    .unwrap_or(pieces[0].id);
                                                next.splice(pos..=pos, pieces);
                                                self.select_shape_tool.selected_segment = None;
                                                self.select_shape_tool.selected_nodes =
                                                    vec![(focus_id, 0)];
                                                self.vector_layers.insert(lid, next);
                                                self.rerender_vector_layer(
                                                    doc,
                                                    lid,
                                                    Some(before),
                                                    Some(label),
                                                );
                                            }
                                        }
                                        EditPathSubMode::ConvertPoint => match live_hit {
                                            DirectSelectHoverTarget::HandleIn(iid, nidx) => {
                                                self.select_shape_tool.direct_drag_mode =
                                                    DirectSelectDragMode::HandleIn;
                                                self.select_shape_tool.direct_active_handle =
                                                    Some((iid, nidx));
                                                self.select_shape_tool.direct_drag_before =
                                                    Some(before);
                                                self.select_shape_tool.direct_drag_start_doc =
                                                    [doc_pt.x, doc_pt.y];
                                            }
                                            DirectSelectHoverTarget::HandleOut(iid, nidx) => {
                                                self.select_shape_tool.direct_drag_mode =
                                                    DirectSelectDragMode::HandleOut;
                                                self.select_shape_tool.direct_active_handle =
                                                    Some((iid, nidx));
                                                self.select_shape_tool.direct_drag_before =
                                                    Some(before);
                                                self.select_shape_tool.direct_drag_start_doc =
                                                    [doc_pt.x, doc_pt.y];
                                            }
                                            DirectSelectHoverTarget::Anchor(iid, nidx) => {
                                                self.select_shape_tool.selected_segment = None;
                                                self.select_shape_tool.selected_nodes =
                                                    vec![(iid, nidx)];
                                                let mut next = before.clone();
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                {
                                                    set_vector_node_kind(
                                                        it,
                                                        nidx,
                                                        VectorNodeKind::Corner,
                                                    );
                                                }
                                                self.select_shape_tool.direct_drag_mode =
                                                    DirectSelectDragMode::ConvertPullHandles;
                                                self.select_shape_tool.direct_active_handle =
                                                    Some((iid, nidx));
                                                self.select_shape_tool.direct_drag_before =
                                                    Some(before);
                                                self.select_shape_tool.direct_drag_start_doc =
                                                    [doc_pt.x, doc_pt.y];
                                                self.preview_vector_items_fast(
                                                    doc,
                                                    lid,
                                                    next,
                                                    &[iid],
                                                );
                                            }
                                            _ => {}
                                        },
                                        EditPathSubMode::Select => {
                                            // Immediate press-to-grab (zero drag-slop miss!)
                                            match live_hit {
                                                DirectSelectHoverTarget::HandleIn(iid, nidx) => {
                                                    self.select_shape_tool.direct_drag_mode =
                                                        DirectSelectDragMode::HandleIn;
                                                    self.select_shape_tool.direct_active_handle =
                                                        Some((iid, nidx));
                                                    self.select_shape_tool.direct_drag_before =
                                                        Some(before);
                                                    self.select_shape_tool.direct_drag_start_doc =
                                                        [doc_pt.x, doc_pt.y];
                                                }
                                                DirectSelectHoverTarget::HandleOut(iid, nidx) => {
                                                    self.select_shape_tool.direct_drag_mode =
                                                        DirectSelectDragMode::HandleOut;
                                                    self.select_shape_tool.direct_active_handle =
                                                        Some((iid, nidx));
                                                    self.select_shape_tool.direct_drag_before =
                                                        Some(before);
                                                    self.select_shape_tool.direct_drag_start_doc =
                                                        [doc_pt.x, doc_pt.y];
                                                }
                                                DirectSelectHoverTarget::Anchor(iid, nidx) => {
                                                    self.select_shape_tool.selected_segment = None;
                                                    let key = (iid, nidx);
                                                    if shift_down {
                                                        if let Some(pos) = self
                                                            .select_shape_tool
                                                            .selected_nodes
                                                            .iter()
                                                            .position(|&k| k == key)
                                                        {
                                                            self.select_shape_tool
                                                                .selected_nodes
                                                                .remove(pos);
                                                        } else {
                                                            self.select_shape_tool
                                                                .selected_nodes
                                                                .push(key);
                                                        }
                                                    } else if !self
                                                        .select_shape_tool
                                                        .selected_nodes
                                                        .contains(&key)
                                                    {
                                                        self.select_shape_tool.selected_nodes =
                                                            vec![key];
                                                    }
                                                    if !self
                                                        .select_shape_tool
                                                        .selected_nodes
                                                        .is_empty()
                                                    {
                                                        self.select_shape_tool.direct_drag_mode =
                                                            DirectSelectDragMode::MoveNodes;
                                                        self.select_shape_tool.direct_drag_before =
                                                            Some(before);
                                                        self.select_shape_tool
                                                            .direct_drag_start_doc =
                                                            [doc_pt.x, doc_pt.y];
                                                    }
                                                }
                                                DirectSelectHoverTarget::CornerWidget(
                                                    iid,
                                                    cidx,
                                                ) => {
                                                    let start_r = before
                                                        .iter()
                                                        .find(|it| it.id == iid)
                                                        .and_then(|it| {
                                                            it.live_corner_widgets()
                                                                .into_iter()
                                                                .find(|w| w.corner_idx == cidx)
                                                        })
                                                        .map_or(0.0, |w| w.current_radius);
                                                    self.select_shape_tool.direct_drag_mode =
                                                        DirectSelectDragMode::CornerRadius;
                                                    self.select_shape_tool.direct_active_corner =
                                                        Some((iid, cidx));
                                                    self.select_shape_tool
                                                        .direct_corner_start_radius = start_r;
                                                    self.select_shape_tool.direct_corner_single =
                                                        alt_down;
                                                    self.select_shape_tool
                                                        .direct_corner_live_radius = Some(start_r);
                                                    self.select_shape_tool.direct_drag_before =
                                                        Some(before);
                                                    self.select_shape_tool.direct_drag_start_doc =
                                                        [doc_pt.x, doc_pt.y];
                                                }
                                                DirectSelectHoverTarget::Segment(
                                                    iid,
                                                    a_idx,
                                                    b_idx,
                                                ) => {
                                                    let ka = (iid, a_idx);
                                                    let kb = (iid, b_idx);
                                                    if shift_down {
                                                        self.select_shape_tool.selected_segment =
                                                            None;
                                                        for k in [ka, kb] {
                                                            if !self
                                                                .select_shape_tool
                                                                .selected_nodes
                                                                .contains(&k)
                                                            {
                                                                self.select_shape_tool
                                                                    .selected_nodes
                                                                    .push(k);
                                                            }
                                                        }
                                                        self.select_shape_tool.direct_drag_mode =
                                                            DirectSelectDragMode::MoveNodes;
                                                    } else {
                                                        self.select_shape_tool.selected_segment =
                                                            Some((iid, a_idx, b_idx));
                                                        self.select_shape_tool.selected_nodes =
                                                            vec![ka, kb];
                                                        self.select_shape_tool
                                                            .direct_active_segment =
                                                            Some((iid, a_idx, b_idx));
                                                        self.select_shape_tool.direct_drag_mode =
                                                            DirectSelectDragMode::BendSegment;
                                                    }
                                                    self.select_shape_tool.direct_drag_before =
                                                        Some(before);
                                                    self.select_shape_tool.direct_drag_start_doc =
                                                        [doc_pt.x, doc_pt.y];
                                                }
                                                DirectSelectHoverTarget::None => {
                                                    self.select_shape_tool.selected_segment = None;
                                                    self.select_shape_tool.direct_drag_mode =
                                                        DirectSelectDragMode::MarqueeNodes;
                                                    self.select_shape_tool.direct_drag_start_doc =
                                                        [doc_pt.x, doc_pt.y];
                                                    self.select_shape_tool.direct_marquee = Some([
                                                        doc_pt.x, doc_pt.y, doc_pt.x, doc_pt.y,
                                                    ]);
                                                    self.select_shape_tool
                                                        .direct_marquee_additive = shift_down;
                                                }
                                            }
                                        }
                                    }
                                } else if primary_down || resp.dragged() {
                                    match self.select_shape_tool.direct_drag_mode {
                                        DirectSelectDragMode::MarqueeNodes => {
                                            let s0 = self.select_shape_tool.direct_drag_start_doc;
                                            self.select_shape_tool.direct_marquee =
                                                Some([s0[0], s0[1], doc_pt.x, doc_pt.y]);
                                        }
                                        DirectSelectDragMode::MoveNodes => {
                                            if let Some(before) =
                                                self.select_shape_tool.direct_drag_before.clone()
                                            {
                                                let s0 =
                                                    self.select_shape_tool.direct_drag_start_doc;
                                                let snapped = self.snap_doc_point(
                                                    state,
                                                    doc,
                                                    tf.zoom() as f32,
                                                    doc_pt,
                                                    &[lid],
                                                );
                                                let mut dx = snapped.x - s0[0];
                                                let mut dy = snapped.y - s0[1];
                                                if shift_down {
                                                    if dx.abs() >= dy.abs() {
                                                        dy = 0.0;
                                                    } else {
                                                        dx = 0.0;
                                                    }
                                                }
                                                let mut next = before;
                                                for &(iid, nidx) in
                                                    &self.select_shape_tool.selected_nodes
                                                {
                                                    if let Some(it) =
                                                        next.iter_mut().find(|it| it.id == iid)
                                                        && let Some(node) = it.nodes.get_mut(nidx)
                                                    {
                                                        it.live_shape = None;
                                                        node.pos[0] += dx;
                                                        node.pos[1] += dy;
                                                        node.handle_in[0] += dx;
                                                        node.handle_in[1] += dy;
                                                        node.handle_out[0] += dx;
                                                        node.handle_out[1] += dy;
                                                    }
                                                }
                                                let mut moved_ids: Vec<u64> = self
                                                    .select_shape_tool
                                                    .selected_nodes
                                                    .iter()
                                                    .map(|(iid, _)| *iid)
                                                    .collect();
                                                moved_ids.sort_unstable();
                                                moved_ids.dedup();
                                                self.preview_vector_items_fast(
                                                    doc, lid, next, &moved_ids,
                                                );
                                            }
                                        }
                                        DirectSelectDragMode::HandleIn
                                        | DirectSelectDragMode::HandleOut => {
                                            if let Some(before) =
                                                self.select_shape_tool.direct_drag_before.clone()
                                                && let Some((iid, nidx)) =
                                                    self.select_shape_tool.direct_active_handle
                                            {
                                                let target =
                                                    if self.select_shape_tool.direct_drag_mode
                                                        == DirectSelectDragMode::HandleIn
                                                    {
                                                        PenNodeDragTarget::HandleIn(nidx)
                                                    } else {
                                                        PenNodeDragTarget::HandleOut(nidx)
                                                    };
                                                let mut next = before;
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                {
                                                    move_vector_node_or_handle(
                                                        it,
                                                        target,
                                                        [doc_pt.x, doc_pt.y],
                                                        alt_down
                                                            || sub_mode
                                                                == EditPathSubMode::ConvertPoint,
                                                    );
                                                }
                                                self.preview_vector_items_fast(
                                                    doc,
                                                    lid,
                                                    next,
                                                    &[iid],
                                                );
                                            }
                                        }
                                        DirectSelectDragMode::BendSegment => {
                                            if let Some(before) =
                                                self.select_shape_tool.direct_drag_before.clone()
                                                && let Some((iid, a_idx, b_idx)) =
                                                    self.select_shape_tool.direct_active_segment
                                            {
                                                let s0 =
                                                    self.select_shape_tool.direct_drag_start_doc;
                                                // Scale by 4/3 so the cubic Bézier midpoint tracks the cursor 1:1.
                                                let bx = (doc_pt.x - s0[0]) * (4.0 / 3.0);
                                                let by = (doc_pt.y - s0[1]) * (4.0 / 3.0);
                                                let mut next = before;
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                {
                                                    it.live_shape = None;
                                                    if let Some(a) = it.nodes.get_mut(a_idx) {
                                                        a.handle_out[0] += bx;
                                                        a.handle_out[1] += by;
                                                    }
                                                    if let Some(b) = it.nodes.get_mut(b_idx) {
                                                        b.handle_in[0] += bx;
                                                        b.handle_in[1] += by;
                                                    }
                                                }
                                                self.preview_vector_items_fast(
                                                    doc,
                                                    lid,
                                                    next,
                                                    &[iid],
                                                );
                                            }
                                        }
                                        DirectSelectDragMode::CornerRadius => {
                                            if let Some(before) =
                                                self.select_shape_tool.direct_drag_before.clone()
                                                && let Some((iid, cidx)) =
                                                    self.select_shape_tool.direct_active_corner
                                            {
                                                let s0 =
                                                    self.select_shape_tool.direct_drag_start_doc;
                                                let start_r = self
                                                    .select_shape_tool
                                                    .direct_corner_start_radius;
                                                let single =
                                                    if self.select_shape_tool.direct_corner_single
                                                        || alt_down
                                                    {
                                                        Some(cidx)
                                                    } else {
                                                        None
                                                    };
                                                let mut next = before;
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                    && let Some(w) = it
                                                        .live_corner_widgets()
                                                        .into_iter()
                                                        .find(|w| w.corner_idx == cidx)
                                                {
                                                    let dx = doc_pt.x - s0[0];
                                                    let dy = doc_pt.y - s0[1];
                                                    let proj =
                                                        dx * w.inward_dir[0] + dy * w.inward_dir[1];
                                                    let next_r =
                                                        (start_r + proj).clamp(0.0, w.max_radius);
                                                    self.select_shape_tool
                                                        .direct_corner_live_radius = Some(next_r);
                                                    if next_r > 0.5 {
                                                        self.select_shape_tool
                                                            .direct_last_nonzero_radius = next_r;
                                                    }
                                                    it.set_live_corner_radius(single, next_r);
                                                    self.preview_vector_items_fast(
                                                        doc,
                                                        lid,
                                                        next,
                                                        &[iid],
                                                    );
                                                }
                                            }
                                        }
                                        DirectSelectDragMode::ConvertPullHandles => {
                                            if let Some(before) =
                                                self.select_shape_tool.direct_drag_before.clone()
                                                && let Some((iid, nidx)) =
                                                    self.select_shape_tool.direct_active_handle
                                            {
                                                let s0 =
                                                    self.select_shape_tool.direct_drag_start_doc;
                                                let dist =
                                                    (doc_pt.x - s0[0]).hypot(doc_pt.y - s0[1]);
                                                let mut next = before;
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                    && let Some(node) = it.nodes.get_mut(nidx)
                                                {
                                                    it.live_shape = None;
                                                    let pos = node.pos;
                                                    if dist > 2.0 {
                                                        node.handle_out = [doc_pt.x, doc_pt.y];
                                                        node.handle_in = [
                                                            2.0 * pos[0] - doc_pt.x,
                                                            2.0 * pos[1] - doc_pt.y,
                                                        ];
                                                        node.smooth = true;
                                                    } else {
                                                        node.handle_in = pos;
                                                        node.handle_out = pos;
                                                        node.smooth = false;
                                                    }
                                                }
                                                self.preview_vector_items_fast(
                                                    doc,
                                                    lid,
                                                    next,
                                                    &[iid],
                                                );
                                            }
                                        }
                                        DirectSelectDragMode::None => {}
                                    }
                                } else if resp.clicked()
                                    && live_hit == DirectSelectHoverTarget::None
                                    && !shift_down
                                {
                                    // Clean click on empty canvas (not near any handle/node/segment) clears selection
                                    self.select_shape_tool.selected_nodes.clear();
                                }
                            }
                        }
                        ToolId::SelectShape => {
                            // Object-level selection & transform (Krita "Select Shapes").
                            if resp.hovered() || resp.dragged() {
                                let cursor = self.select_shape_hover_cursor(
                                    doc,
                                    &tf,
                                    pointer,
                                    resp.dragged(),
                                );
                                ctx.set_cursor_icon(cursor);
                            }
                            if resp.drag_started() {
                                let start_screen =
                                    ctx.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
                                let start_doc = tf.map_to_document(start_screen);
                                self.begin_select_shape_drag(
                                    doc,
                                    &tf,
                                    start_screen,
                                    [start_doc.x, start_doc.y],
                                    shift_down,
                                    alt_down,
                                    s,
                                );
                            }
                            if (resp.drag_started() || resp.dragged())
                                && self.select_shape_drag.is_some()
                            {
                                self.update_select_shape_drag(
                                    state,
                                    doc,
                                    tf.zoom() as f32,
                                    [doc_pt.x, doc_pt.y],
                                    pointer,
                                    shift_down,
                                );
                            } else if resp.double_clicked() {
                                // Double-click custom pivot -> reset back to OBB center.
                                let reset_pivot = if let Ok(lid) =
                                    self.check_vector_edit_target(doc)
                                    && let Some(items) = self.vector_layers.get(&lid)
                                    && let Some((obb_corners, _)) = combined_vector_obb(
                                        items,
                                        &self.select_shape_tool.selected_ids,
                                    ) {
                                    let obb_center = [
                                        (obb_corners[0][0]
                                            + obb_corners[1][0]
                                            + obb_corners[2][0]
                                            + obb_corners[3][0])
                                            * 0.25,
                                        (obb_corners[0][1]
                                            + obb_corners[1][1]
                                            + obb_corners[2][1]
                                            + obb_corners[3][1])
                                            * 0.25,
                                    ];
                                    let pivot_doc =
                                        self.select_shape_tool.custom_pivot.unwrap_or(obb_center);
                                    let pv =
                                        tf.map_to_widget(Pos2::new(pivot_doc[0], pivot_doc[1]));
                                    pointer.distance(pv) <= 10.0
                                } else {
                                    false
                                };
                                if reset_pivot {
                                    self.select_shape_tool.custom_pivot = None;
                                } else if let Some((lid, idx)) =
                                    self.pick_vector_on_canvas(doc, &tf, pointer)
                                {
                                    self.activate_canvas_vector_layer(doc, lid);
                                    let items = &self.vector_layers[&lid];
                                    if items[idx].is_text() {
                                        let item_clone = items[idx].clone();
                                        self.select_shape_tool.drag_mode =
                                            SelectShapeDragMode::None;
                                        self.select_shape_drag = None;
                                        self.text_tool.begin_edit_item(doc.id, lid, &item_clone);
                                        self.rerender_vector_layer(doc, lid, None, None);
                                        self.dispatch(AppCommand::SelectTool {
                                            tool: ToolId::Text,
                                        });
                                    } else {
                                        // Double-click a Bézier shape/path -> Direct Selection on that path!
                                        let item_id = items[idx].id;
                                        self.select_shape_tool.drag_mode =
                                            SelectShapeDragMode::None;
                                        self.select_shape_drag = None;
                                        self.select_shape_tool.mode =
                                            PathSelectMode::DirectSelection;
                                        self.select_shape_tool.selected_nodes =
                                            if !items[idx].nodes.is_empty() {
                                                vec![(item_id, 0)]
                                            } else {
                                                Vec::new()
                                            };
                                    }
                                }
                            } else if resp.clicked() {
                                if let Some((lid, idx)) =
                                    self.pick_vector_on_canvas(doc, &tf, pointer)
                                {
                                    self.activate_canvas_vector_layer(doc, lid);
                                    let hit_id = self.vector_layers[&lid][idx].id;
                                    if shift_down {
                                        if let Some(pos) = self
                                            .select_shape_tool
                                            .selected_ids
                                            .iter()
                                            .position(|&id| id == hit_id)
                                        {
                                            self.select_shape_tool.selected_ids.remove(pos);
                                        } else {
                                            self.select_shape_tool.selected_ids.push(hit_id);
                                        }
                                    } else if !self.select_shape_tool.selected_ids.contains(&hit_id)
                                    {
                                        self.select_shape_tool.selected_ids = vec![hit_id];
                                    }
                                } else if !shift_down {
                                    self.select_shape_tool.selected_ids.clear();
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.nav_drag_active = false;
            if let Some((did, _, before_mask)) = self.selection_move_drag.take()
                && did == doc.id
                && let Some(sel) = self.selections_by_doc.get(&did)
            {
                let after = sel.raw_mask().to_vec();
                if after != before_mask {
                    self.push_selection_undo(
                        did,
                        "Move Selection",
                        doc.width,
                        doc.height,
                        Some(before_mask),
                        Some(after),
                    );
                }
            }
            self.bezier_sel_dragging = false;
            if let Some((did, before_mask)) = self.quick_select_stroke_before.take() {
                self.quick_select_sample_buf = None;
                if let Some(sel) = self.selections_by_doc.get(&did) {
                    let after = sel.raw_mask().to_vec();
                    if after != before_mask {
                        self.push_selection_undo(
                            did,
                            "Quick Selection",
                            doc.width,
                            doc.height,
                            Some(before_mask),
                            Some(after),
                        );
                    }
                }
            }
            self.text_tool.dragging_anchor = false;
            if let Some(sess) = self.clone_tool.active_session.take() {
                let lid = doc.active_layer_id;
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(s.tool_clone, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            if let Some(sess) = self.clone_tool.active_pattern_session.take() {
                let lid = doc.active_layer_id;
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(tx) = sess.finish(buf)
                {
                    push_history_transaction(&mut self.undo_stack, &mut self.redo_stack, tx);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            if let Some(sess) = self.clone_tool.active_healing_session.take() {
                let lid = doc.active_layer_id;
                self.clone_tool.healing_stroke_points.clear();
                let sel_ref = self.selections_by_doc.get(&doc.id);
                if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                    let (dirty, tx_opt) = sess.finish_and_heal(buf, sel_ref);
                    if let Some(d) = dirty {
                        self.update_layer_texture_partial(lid, d);
                    }
                    if let Some(tx) = tx_opt {
                        push_history_transaction(&mut self.undo_stack, &mut self.redo_stack, tx);
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                }
            }
            if let Some(sess) = self.blur_tool.active_session.take() {
                let lid = doc.active_layer_id;
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(s.tool_blur, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            if let Some(sess) = self.dodge_tool.active_session.take() {
                let lid = doc.active_layer_id;
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(s.tool_dodge, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            self.brush_resize_anchor = None;
            self.eyedropper_tool.cached_composite = None;
            self.eyedropper_tool.active_sample = None;
            self.pen_tool.dragging_new_node = false;
            if self.pen_tool.drag_target != PenNodeDragTarget::None {
                self.pen_tool.drag_target = PenNodeDragTarget::None;
                if let Some(before) = self.pen_tool.drag_before_items.take()
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                {
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Edit Vector Node"));
                }
            }
            // Commit the SelectShape / vector-Move / Direct Selection drag as a single Undo transaction.
            if self.select_shape_tool.drag_mode != SelectShapeDragMode::None {
                self.finish_select_shape_drag(state, s);
            }
            if self.select_shape_tool.direct_drag_mode != DirectSelectDragMode::None {
                self.finish_direct_select_drag(doc);
            }
            self.gradient_tool.drag_handle = GradientHandleDrag::None;
            if self.shape_tool.drag_start.is_some() {
                let id = self.alloc_vector_item_id();
                let item_opt = self
                    .shape_tool
                    .build_item(id, state.fg_color, state.bg_color);
                self.shape_tool.drag_start = None;
                self.shape_tool.drag_end = None;
                if let Some(item) = item_opt {
                    let label = shape_kind_label(s, self.shape_tool.kind);
                    self.commit_vector_or_paint_item(doc, item, label, s);
                }
            }
            self.crop_tool.drag_handle = CropHandle::None;
            let mut need_hq_ft_refresh = false;
            if let Some(ft) = self.free_transform.as_mut() {
                ft.drag_mode = TransformDragMode::None;
                ft.drag_warp_point = None;
                ft.drag_start_warp = None;
                ft.live_rotate_pointer = None;
                ft.live_rotate_snapped = false;
                if ft.session.interactive_preview {
                    ft.session.interactive_preview = false;
                    need_hq_ft_refresh = true;
                }
            }
            if need_hq_ft_refresh {
                self.update_free_transform_preview();
            }
            if let Some(md) = self.move_drag.take() {
                let doc_id = md.session.doc_id();
                let lid = md.session.layer_id();
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid) {
                    let sel_ref = self.selections_by_doc.get(&doc_id);
                    let tx = md.session.commit_transaction("Move", buf, sel_ref);
                    if !tx.is_empty() {
                        self.push_history(tx);
                        self.dispatch(AppCommand::MarkDirty { id: doc_id });
                    }
                }
            }
            if self.move_tool.multi_drag.is_some() {
                self.commit_multi_layer_move_drag();
            }
            if let Some(collapse_target) = self.move_tool.pending_collapse_target.take() {
                self.move_tool.set_targets(vec![collapse_target]);
                self.dispatch(AppCommand::SelectLayer {
                    id: collapse_target.layer_id(),
                });
            }
            if let Some((did, a, b, additive)) = self.move_tool.marquee_drag.take()
                && did == doc.id
            {
                let matches = self.collect_move_marquee_matches(doc, a, b);
                if !matches.is_empty() {
                    if additive {
                        for (t, _) in &matches {
                            if !self.move_tool.selected_targets.contains(t) {
                                self.move_tool.selected_targets.push(*t);
                            }
                        }
                        self.move_tool.sync_layer_ids_from_targets();
                    } else {
                        self.move_tool
                            .set_targets(matches.iter().map(|(t, _)| *t).collect());
                    }
                    self.dispatch(AppCommand::SelectLayer {
                        id: matches[0].0.layer_id(),
                    });
                } else if !additive {
                    self.move_tool.set_single_layer(doc.active_layer_id);
                }
            }
            // Finalize Marquee (Rectangular or Elliptical) selection
            if let Some((_, a, b)) = self.marquee_drag.take()
                && let Some(pr) = PixelRect::from_clamped(
                    a.x.min(b.x).floor() as i32,
                    a.y.min(b.y).floor() as i32,
                    a.x.max(b.x).ceil() as i32,
                    a.y.max(b.y).ceil() as i32,
                    doc.width,
                    doc.height,
                )
            {
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                let sel = self
                    .selections_by_doc
                    .entry(doc.id)
                    .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
                let label = if self.marquee_ellipse_mode {
                    sel.apply_ellipse(pr, self.selection_anti_alias, self.marquee_drag_op);
                    "Elliptical Marquee Selection"
                } else {
                    sel.apply_rect(pr, self.marquee_drag_op);
                    "Marquee Selection"
                };
                if self.selection_feather_px > 0.1 {
                    sel.feather(self.selection_feather_px);
                }
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(doc.id, label, doc.width, doc.height, before, after);
            }
            // Finalize Freehand Lasso polygon selection
            if self.lasso_points.len() >= 3 {
                let pts: Vec<(f32, f32)> =
                    self.lasso_points.drain(..).map(|pt| (pt.x, pt.y)).collect();
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                let sel = self
                    .selections_by_doc
                    .entry(doc.id)
                    .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
                sel.apply_polygon_ex(&pts, self.selection_anti_alias, self.lasso_drag_op);
                if self.selection_feather_px > 0.1 {
                    sel.feather(self.selection_feather_px);
                }
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(
                    doc.id,
                    "Lasso Selection",
                    doc.width,
                    doc.height,
                    before,
                    after,
                );
            } else {
                self.lasso_points.clear();
            }
        }
        // Finalize Brush / Quick Mask / Direct Selection strokes on pointer release (including single click/tap)
        if resp.drag_stopped() || !ctx.input(|i| i.pointer.primary_down()) {
            self.brush_resize_anchor = None;
            self.active_smart_guides.clear();
            if self.select_shape_tool.direct_drag_mode != DirectSelectDragMode::None {
                self.finish_direct_select_drag(doc);
            }
            // Finalize live Quick Mask BrushMaskStrokeSession -> UndoDelta::SelectionPatch
            if let Some(sess) = self.active_mask_stroke.take() {
                let doc_id = sess.doc_id();
                if let Some(sel) = self.selections_by_doc.get_mut(&doc_id)
                    && let Some(delta) = sess.finish(sel)
                {
                    self.invalidate_quick_mask_texture(doc_id);
                    self.push_history(HistoryTransaction {
                        doc_id,
                        label: "Quick Mask Stroke".to_owned(),
                        deltas: vec![delta],
                    });
                }
            }
            // Finalize live BrushStrokeSession -> lightweight PixelPatchUndo (with exact End Taper replay)
            if let Some(sess) = self.active_brush_session.take() {
                self.last_sym_brush_pt = None;
                let lid = sess.layer_id();
                let doc_id = sess.doc_id();
                let (lx, ly) = sess.last_point();
                self.last_brush_end_pt = Some((doc_id, Pos2::new(lx, ly)));
                let sel_ref = self.selections_by_doc.get(&doc_id);
                let finished = if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                    sess.finish_with_taper(buf, sel_ref)
                } else {
                    (None, None)
                };
                if let Some(d) = finished.1 {
                    self.update_layer_texture_partial(lid, d);
                }
                if let Some(undo) = finished.0 {
                    self.push_pixel_undo(
                        if is_eraser_active {
                            "Eraser Stroke"
                        } else {
                            "Brush Stroke"
                        },
                        undo,
                    );
                    self.dispatch(AppCommand::MarkDirty { id: doc_id });
                }
            }
            // Finalize freehand 3-Slice Art Ribbon stroke along drawn polyline
            if let Some((doc_id, lid, pts)) = self.active_ribbon_stroke.take()
                && doc_id == doc.id
                && pts.len() >= 2
            {
                if let Some(&last_pt) = pts.last() {
                    self.last_brush_end_pt = Some((doc_id, last_pt));
                }
                let alpha_locked = active_layer_opt.is_some_and(|l| l.alpha_locked);
                let params = self.build_active_brush_params(state, alpha_locked, is_eraser_active);
                let poly: Vec<(f32, f32)> = pts.into_iter().map(|p| (p.x, p.y)).collect();
                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                let buf = &mut self
                    .layer_pixels
                    .entry(lid)
                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                    .2;
                let sel_ref = self.selections_by_doc.get(&doc_id);
                if let Some(undo) = stroke_polyline_with_brush(
                    doc_id, lid, doc.width, doc.height, buf, sel_ref, params, &poly,
                ) {
                    self.update_layer_texture_partial(lid, undo.rect);
                    self.push_pixel_undo("Art Ribbon Stroke", undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc_id });
                }
            }
        }

        // 7. Render Document (upright or rotated) via CanvasViewTransform
        let painter = ui.painter_at(viewport_rect);
        let doc_bounds_rect = Rect::from_min_size(Pos2::ZERO, doc_size);
        let corners = tf.map_document_rect(doc_bounds_rect);
        let doc_screen_bb = tf.document_widget_bounds();

        if tf.axis_aligned() {
            comp_egui_kit::paint_alpha_checkerboard(&painter, doc_screen_bb, 10.0);
        }
        let [br, bg, bb, ba] = doc.background_rgba;
        let bg_fill = if ba > 0 {
            Color32::from_rgba_unmultiplied(br, bg, bb, ba)
        } else if !tf.axis_aligned() {
            Color32::from_rgb(204, 204, 204)
        } else {
            Color32::TRANSPARENT
        };
        paint_doc_quad(&painter, corners, bg_fill, Stroke::NONE);

        // Render loaded raster/ORA layer textures using Patchy display interpolation rule
        let tex_filter = display_texture_filter(view_zoom_pct, !tf.axis_aligned());
        self.canvas_tex_filter = tex_filter;
        let tex_opts = Self::canvas_texture_options(tex_filter);
        let doc_painter = if tf.axis_aligned() {
            ui.painter_at(doc_screen_bb.intersect(viewport_rect))
        } else {
            ui.painter_at(viewport_rect)
        };
        let has_live_effects =
            painter_core::engine::layer_effects::has_live_layer_effects(&doc.layers)
                || self.plugins.preview(doc).is_some();
        // A document larger than the GPU texture limit cannot be uploaded in one piece.
        let oversized = doc.width > self.max_texture_side || doc.height > self.max_texture_side;
        let proxy_shift: u32 = if view_zoom_pct < 25.0 {
            2
        } else if view_zoom_pct < 50.0 {
            1
        } else {
            0
        };
        let use_display_proxy = proxy_shift > 0
            && !has_live_effects
            && !oversized
            && doc.width >= 64
            && doc.height >= 64
            && self.active_brush_session.is_none();
        // Documents that only use plain paint layers can be drawn per-layer on the GPU, but that
        // path ignores blend modes, fills, groups and masks. Everything else is flattened on the
        // CPU into one cached texture.
        let per_layer_gpu = !has_live_effects
            && !oversized
            && !use_display_proxy
            && painter_core::engine::layer_effects::is_plain_stack(&doc.layers);
        if oversized {
            // The GPU cannot hold a single texture this large (egui_glow asserts on it), so the
            // canvas keeps the checkerboard instead of panicking. Content stays intact and is
            // fully editable; resizing the document below the limit brings the preview back.
            self.mask_composite_texture = None;
            self.doc_display_composite = None;
            self.doc_display_proxy = None;
            paint_oversized_document_notice(
                &doc_painter,
                doc_screen_bb.intersect(viewport_rect),
                doc.width,
                doc.height,
                self.max_texture_side,
            );
        } else if has_live_effects {
            let texture = self.layer_effect_texture(&ctx, doc);
            paint_full_texture_mesh(&doc_painter, texture.id(), &corners, Color32::WHITE);
        } else if use_display_proxy {
            let texture = self.doc_display_proxy_texture(&ctx, doc, proxy_shift);
            self.mask_composite_texture = None;
            paint_full_texture_mesh(&doc_painter, texture.id(), &corners, Color32::WHITE);
        } else if per_layer_gpu {
            self.mask_composite_texture = None;
        } else {
            // Flattened display texture. Without this, non-Normal blend modes, fills and groups
            // were silently ignored by the per-layer mesh path.
            let texture = self.doc_display_composite_texture(&ctx, doc);
            self.mask_composite_texture = None;
            paint_full_texture_mesh(&doc_painter, texture.id(), &corners, Color32::WHITE);
        }
        if per_layer_gpu {
            for layer in doc.layers.iter().rev() {
                if !is_layer_effectively_visible(&doc.layers, layer)
                    || layer.opacity_pct == 0
                    || layer.kind.is_group()
                    || layer.kind.is_mask()
                {
                    continue;
                }
                let pixel_src_id = if layer.kind == LayerNodeKind::Clone {
                    layer.clone_source_id.unwrap_or(layer.id)
                } else {
                    layer.id
                };
                if let Some((w, h, rgba)) = self.layer_pixels.get(&pixel_src_id) {
                    let mut newly_created = false;
                    let tex = self.layer_textures.entry(pixel_src_id).or_insert_with(|| {
                        newly_created = true;
                        let img =
                            ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], rgba);
                        ctx.load_texture(format!("layer-tex-{pixel_src_id}"), img, tex_opts)
                    });
                    if newly_created {
                        self.layer_texture_filters.insert(pixel_src_id, tex_filter);
                    } else if self.layer_texture_filters.get(&pixel_src_id) != Some(&tex_filter)
                        && rgba.len() >= 4
                    {
                        let px0 = ColorImage::from_rgba_unmultiplied([1, 1], &rgba[..4]);
                        tex.set_partial([0, 0], px0, tex_opts);
                        self.layer_texture_filters.insert(pixel_src_id, tex_filter);
                    }
                    let alpha = ((layer.opacity_pct as f32 / 100.0) * 255.0).round() as u8;
                    let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
                    paint_full_texture_mesh(&doc_painter, tex.id(), &corners, tint);
                }
            }
        }

        // Live Channel View overlay (single-channel grayscale solo or multi-channel RGB filter).
        // The filtered composite is cached by pixel revision, so marching-ants repaints no longer
        // rebuild and re-upload the whole document every frame.
        if self.is_channel_view_filtered() && !oversized {
            let key: ChannelViewKey = (
                doc.id,
                self.doc_pixel_revision(doc.id),
                Self::doc_style_key(doc),
                tex_filter,
                self.channel_visible,
                self.channel_solo,
            );
            let reuse = matches!(&self.channel_view_cache, Some((cached, _)) if *cached == key);
            let tex = if reuse {
                self.channel_view_cache.as_ref().map(|(_, t)| t.clone())
            } else {
                let comp = self.composite_doc_buffer(doc);
                let filtered =
                    render_channel_view_rgba(&comp, self.channel_visible, self.channel_solo);
                let img = ColorImage::from_rgba_unmultiplied(
                    [doc.width as usize, doc.height as usize],
                    &filtered,
                );
                let tex_opts = Self::canvas_texture_options(tex_filter);
                let tex = match self.channel_view_cache.as_mut() {
                    Some((cached, existing)) if cached.0 == doc.id => {
                        existing.set(img, tex_opts);
                        existing.clone()
                    }
                    _ => {
                        let created = ctx.load_texture("channel_view_filtered", img, tex_opts);
                        self.channel_view_cache = Some((key, created.clone()));
                        created
                    }
                };
                Some(tex)
            };
            if let Some(tex) = tex {
                paint_full_texture_mesh(&doc_painter, tex.id(), &corners, Color32::WHITE);
            }
        }

        // Saved Alpha Channel translucent colored overlays (when their eye is enabled)
        if let Some(saved_list) = self.saved_channels_by_doc.get(&doc.id)
            && let Some(vis_ch) = saved_list.iter().find(|c| c.visible)
        {
            let overlay_rgba = render_saved_channel_overlay_rgba(vis_ch);
            let img = ColorImage::from_rgba_unmultiplied(
                [vis_ch.width as usize, vis_ch.height as usize],
                &overlay_rgba,
            );
            let tex_opts = TextureOptions {
                magnification: tex_filter,
                minification: egui::TextureFilter::Linear,
                ..Default::default()
            };
            let tex = if let Some(existing) = self.saved_channel_overlay_tex.as_mut() {
                existing.set(img, tex_opts);
                existing
            } else {
                self.saved_channel_overlay_tex.insert(ctx.load_texture(
                    "saved_channel_overlay",
                    img,
                    tex_opts,
                ))
            };
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let uvs = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            for (c, uv) in corners.iter().zip(uvs.iter()) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *c,
                    uv: *uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            doc_painter.add(egui::Shape::mesh(mesh));
        }

        // Quick Mask translucent red overlay (masked-out pixels shown in red tint)
        if state.quick_mask {
            let doc_id = doc.id;
            let dw = doc.width as usize;
            let dh = doc.height as usize;
            let sel_opt = self.selections_by_doc.get(&doc_id);
            let mut qm_created = false;
            let qm_tex = self.quick_mask_textures.entry(doc_id).or_insert_with(|| {
                qm_created = true;
                let mut rgba = vec![0u8; dw * dh * 4];
                if let Some(sel) = sel_opt
                    && sel.width() == doc.width
                    && sel.height() == doc.height
                {
                    let raw = sel.raw_mask();
                    for (i, &m) in raw.iter().enumerate() {
                        let alpha = (((255u16 - m as u16) * 110) / 255) as u8;
                        let off = i * 4;
                        rgba[off] = 220;
                        rgba[off + 1] = 40;
                        rgba[off + 2] = 40;
                        rgba[off + 3] = alpha;
                    }
                } else {
                    for chunk in rgba.as_chunks_mut::<4>().0 {
                        *chunk = [220, 40, 40, 110];
                    }
                }
                let img = ColorImage::from_rgba_unmultiplied([dw, dh], &rgba);
                ctx.load_texture(format!("quick-mask-tex-{doc_id}"), img, tex_opts)
            });
            if qm_created {
                self.quick_mask_texture_filters.insert(doc_id, tex_filter);
            } else if self.quick_mask_texture_filters.get(&doc_id) != Some(&tex_filter) {
                let alpha = sel_opt
                    .and_then(|s| s.raw_mask().first().copied())
                    .map_or(110u8, |m| (((255u16 - m as u16) * 110) / 255) as u8);
                let px0 = ColorImage::from_rgba_unmultiplied([1, 1], &[220, 40, 40, alpha]);
                qm_tex.set_partial([0, 0], px0, tex_opts);
                self.quick_mask_texture_filters.insert(doc_id, tex_filter);
            }
            let mut mesh = egui::Mesh::with_texture(qm_tex.id());
            let uvs = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            for (c, uv) in corners.iter().zip(uvs.iter()) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *c,
                    uv: *uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            doc_painter.add(egui::Shape::mesh(mesh));
        }

        // 8. Extras overlays (Configurable Grid, User Guides, Smart Guides, Pixel Grid >= 600%)
        if state.show_extras {
            if state.show_grid {
                let ui_grid = ui_grid_from_proto(state.grid_config);
                paint_configurable_grid(&doc_painter, &tf, doc_size, &ui_grid);
            }

            if state.show_guides || self.active_guide_drag.is_some() {
                let ui_guides: Vec<UiGuideLine> = doc
                    .guides
                    .iter()
                    .filter(|g| {
                        self.active_guide_drag
                            .is_none_or(|(drag_id, _, _)| drag_id != Some(g.id))
                    })
                    .map(|g| ui_guide_from_proto(*g))
                    .collect();
                let preview = self.active_guide_drag.map(|(_, o, pos)| {
                    (
                        match o {
                            GuideOrientation::Horizontal => UiGuideOrientation::Horizontal,
                            GuideOrientation::Vertical => UiGuideOrientation::Vertical,
                        },
                        pos,
                    )
                });
                let ptr = ctx.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
                paint_user_guides(
                    &painter,
                    viewport_rect,
                    &tf,
                    doc_size,
                    &ui_guides,
                    hovered_guide_id,
                    preview,
                    ptr,
                    state.guides_locked,
                );
            }

            if state.snap_config.show_smart_guides && !self.active_smart_guides.is_empty() {
                let ui_segs: Vec<UiSmartGuideSegment> = self
                    .active_smart_guides
                    .iter()
                    .map(ui_smart_guide_from_core)
                    .collect();
                paint_smart_guides(&painter, &tf, &ui_segs);
            }

            if state.show_pixel_grid {
                paint_pixel_grid(&doc_painter, viewport_rect, &tf, view_zoom_pct);
            }
        }

        // Document border
        paint_doc_quad(
            &painter,
            corners,
            Color32::TRANSPARENT,
            Stroke::new(1.0, p.border_strong),
        );

        // Zoom Marquee preview (when Scrubby Zoom is OFF)
        if zoom_mode
            && !state.zoom_scrubby
            && !(state.zoom_tool_zooms_out ^ alt_down)
            && let (Some(a), Some(b)) = (self.zoom_drag_start, self.zoom_drag_current)
            && ((b.x - a.x).abs() + (b.y - a.y).abs()) >= ZOOM_CLICK_SLOP_PX
        {
            let mr = Rect::from_two_pos(a, b);
            painter.rect_filled(
                mr,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 32),
            );
            painter.rect_stroke(
                mr,
                CornerRadius::ZERO,
                Stroke::new(1.0, p.accent),
                StrokeKind::Inside,
            );
        }

        // Animated Marching Ants for active SelectionMask
        if self.show_selection_edges
            && let Some(sel) = self.selections_by_doc.get(&doc.id)
            && !sel.is_empty()
        {
            let segs: Vec<(i32, i32, i32, i32)> = sel
                .contour_edges()
                .iter()
                .map(|c| (c.x0, c.y0, c.x1, c.y1))
                .collect();
            let t = ctx.input(|i| i.time);
            paint_selection_marching_ants(&painter, &tf, &segs, t);
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }

        // Live Marquee (Rect / Ellipse) & Lasso (Freehand / Polygonal) previews
        if let Some((_, a, b)) = self.marquee_drag {
            if self.marquee_ellipse_mode {
                paint_ellipse_preview(&painter, &tf, a, b);
            } else {
                let mr = Rect::from_two_pos(tf.map_to_widget(a), tf.map_to_widget(b));
                painter.rect_stroke(
                    mr,
                    CornerRadius::ZERO,
                    Stroke::new(1.5, Color32::BLACK),
                    StrokeKind::Outside,
                );
                painter.rect_stroke(
                    mr,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }
        if self.lasso_points.len() >= 2 {
            let pts: Vec<Pos2> = self
                .lasso_points
                .iter()
                .map(|&pt| tf.map_to_widget(pt))
                .collect();
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new(2.0, Color32::BLACK),
            ));
            painter.add(egui::Shape::line(pts, Stroke::new(1.0, Color32::WHITE)));
        }
        if state.active_tool == ToolId::Lasso {
            if matches!(
                self.lasso_mode,
                LassoToolMode::Polygonal | LassoToolMode::Magnetic
            ) && !self.polygonal_lasso_points.is_empty()
            {
                let cursor = if self.lasso_mode == LassoToolMode::Magnetic {
                    self.cursor_canvas_pos.map(|c| {
                        if let Some((did, ref map)) = self.magnetic_edge_map
                            && did == doc.id
                        {
                            let snapped = map.snap_point(c.x, c.y, self.magnetic_width_px, 0.08);
                            Pos2::new(snapped.0, snapped.1)
                        } else {
                            c
                        }
                    })
                } else {
                    self.cursor_canvas_pos
                };
                paint_polygonal_lasso_preview(
                    &painter,
                    &tf,
                    &self.polygonal_lasso_points,
                    cursor,
                    p.accent,
                );
            } else if self.lasso_mode == LassoToolMode::Bezier && !self.bezier_sel_nodes.is_empty()
            {
                paint_bezier_selection_preview(
                    &painter,
                    &tf,
                    &self.bezier_sel_nodes,
                    self.cursor_canvas_pos,
                    8.0,
                );
            }
        }
        if state.active_tool == ToolId::MagicWand
            && self.magic_wand_mode == MagicWandToolMode::QuickSelection
            && let Some(cur) = self.cursor_canvas_pos
        {
            let center = tf.map_to_widget(cur);
            let r = (self.quick_select_radius * tf.zoom() as f32).max(4.0);
            painter.circle_stroke(
                center,
                r,
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 200)),
            );
            painter.circle_stroke(center, r, Stroke::new(1.0, Color32::WHITE));
        }

        // Crop Tool overlay (`C`, `ToolId::Crop`)
        if state.active_tool == ToolId::Crop {
            let doc_screen_rect = Rect::from_two_pos(corners[0], corners[2]);
            if self.crop_tool.doc_id == Some(doc.id)
                && let Some(r) = self.crop_tool.rect
            {
                let crop_screen_rect = Rect::from_two_pos(
                    tf.map_to_widget(Pos2::new(r.x0 as f32, r.y0 as f32)),
                    tf.map_to_widget(Pos2::new(r.x1 as f32, r.y1 as f32)),
                );
                paint_crop_overlay(&painter, doc_screen_rect, crop_screen_rect);
            } else {
                // Waiting for first crop draw (or click to select full image): dim entire canvas
                painter.rect_filled(
                    doc_screen_rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 145),
                );
            }
        }

        // Free Transform / Skew / Distort / Perspective / Warp overlay
        if let Some(ft) = self.free_transform.as_ref()
            && ft.session.doc_id() == doc.id
        {
            if let Some(grid) = ft.session.warp_grid {
                paint_warp_overlay(&painter, &tf, &grid, p.accent);
            } else {
                let doc_corners = ft.session.current_corners();
                let screen_corners = doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
                let pivot_screen = tf.map_to_widget(Pos2::new(ft.pivot_doc[0], ft.pivot_doc[1]));
                let rotate_hud = if ft.drag_mode == TransformDragMode::Rotate
                    && let Some(ptr) = ft.live_rotate_pointer
                {
                    Some(TransformRotateHud {
                        pivot_screen,
                        pointer_screen: ptr,
                        angle_deg: ft.session.transform.angle_rad.to_degrees(),
                        snapped: ft.live_rotate_snapped,
                    })
                } else {
                    None
                };
                paint_transform_overlay_ex(&painter, screen_corners, pivot_screen, rotate_hud);
            }
        }

        // Canvas Size / Image Size Live Preview overlays (non-destructive)
        if let Some(dlg) = self.active_canvas_size_dialog.as_ref()
            && dlg.doc_id == doc.id
            && dlg.live_preview
        {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let (ax, ay) = dlg.anchor.factors();
            let (ox, oy) = canvas_anchor_offset(doc.width, doc.height, dst_w, dst_h, ax, ay);
            paint_canvas_size_preview(&painter, &tf, dst_w, dst_h, ox, oy, dlg.target_bg_rgba());
        }
        if let Some(dlg) = self.active_image_size_dialog.as_ref()
            && dlg.doc_id == doc.id
            && dlg.live_preview
        {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            paint_image_size_preview(
                &painter,
                &tf,
                doc.width,
                doc.height,
                dst_w,
                dst_h,
                dlg.mode,
                dlg.target_bg_rgba(),
            );
        }

        // Live freehand 3-Slice Art Ribbon path guide while dragging
        if let Some((did, _, pts)) = self.active_ribbon_stroke.as_ref()
            && *did == doc.id
            && pts.len() >= 2
        {
            let screen_pts: Vec<Pos2> = pts.iter().map(|&p| tf.map_to_widget(p)).collect();
            for pair in screen_pts.windows(2) {
                painter.line_segment(
                    [pair[0], pair[1]],
                    Stroke::new(3.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140)),
                );
                painter.line_segment(
                    [pair[0], pair[1]],
                    Stroke::new(1.5, Color32::from_rgb(56, 189, 248)),
                );
            }
        }

        // Shift+Click straight-line preview when holding Shift with Brush/Eraser
        if is_paint_tool
            && shift_down
            && !ctrl_down
            && !nav_chord
            && brush_resize_preview.is_none()
            && resp.hovered()
            && let (Some(pointer), Some((prev_doc_id, prev_pt))) =
                (hover_screen_pt, self.last_brush_end_pt)
            && prev_doc_id == doc.id
        {
            let a = tf.map_to_widget(prev_pt);
            painter.line_segment(
                [a, pointer],
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140)),
            );
            painter.line_segment(
                [a, pointer],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
            );
        }

        // Live Footprint Brush Cursor Outline (round / ellipse / square + center +)
        let quick_sampler_held = (ctrl_down && is_quick_sampler_host_tool(state.active_tool))
            || (alt_down && is_alt_quick_sampler_host_tool(state.active_tool));
        if is_paint_tool
            && !nav_chord
            && !quick_sampler_held
            && can_paint_active
            && brush_resize_preview.is_none()
            && resp.hovered()
            && let Some(pointer) = hover_screen_pt
        {
            paint_brush_cursor_outline(
                &painter,
                pointer,
                state.brush_size as f32,
                tf.zoom() as f32,
                state.brush_tip_shape == BrushTipShape::Square,
                state.brush_roundness_pct,
                state.brush_angle_deg as f32,
                view_angle_deg as f32,
                is_eraser_active,
            );
        }

        // Symmetry Painting axis guide overlay
        if matches!(state.active_tool, ToolId::Brush | ToolId::Eraser)
            && self.brush_symmetry.is_active()
        {
            paint_symmetry_overlay(
                &painter,
                &tf,
                doc.width,
                doc.height,
                &self.brush_symmetry,
                p.accent,
            );
        }

        // Measure / Ruler Tool overlay
        if state.active_tool == ToolId::Eyedropper
            && self.eyedropper_tool.sub_mode == EyedropperSubMode::Measure
            && let (Some(a), Some(b)) = (
                self.eyedropper_tool.measure_start,
                self.eyedropper_tool.measure_end,
            )
        {
            paint_measure_overlay(
                &painter,
                &tf,
                a,
                b,
                doc.dpi as f32,
                self.eyedropper_tool.measure_unit,
                p.accent,
            );
        }

        // Interactive Transform Selection bounding box overlay
        if let Some(st) = self
            .selection_transform
            .as_ref()
            .filter(|st| st.doc_id == doc.id)
        {
            let base = st.orig_mask.bounds().unwrap_or(PixelRect {
                x0: 0,
                y0: 0,
                x1: doc.width,
                y1: doc.height,
            });
            let doc_corners = st.xform.corners(base.width() as f32, base.height() as f32);
            let screen_corners = doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
            let pivot_screen = tf.map_to_widget(Pos2::new(st.xform.center_x, st.xform.center_y));
            paint_transform_overlay(&painter, screen_corners, pivot_screen);
        }

        // Compass HUD while dragging Rotate View
        if self.rotate_drag_active {
            paint_compass_hud(&painter, viewport_rect, view_angle_deg, p);
        }

        // Clone Stamp source crosshair / Spot Healing stroke overlay
        if state.active_tool == ToolId::Clone {
            match self.clone_tool.mode {
                CloneToolMode::CloneStamp => {
                    if let Some(src_pt) = self
                        .clone_tool
                        .live_source_pos
                        .or(self.clone_tool.source_pos)
                    {
                        paint_clone_source_overlay(&painter, &tf, src_pt, state.brush_size as f32);
                    }
                }
                CloneToolMode::SpotHealing => {
                    if !self.clone_tool.healing_stroke_points.is_empty() {
                        paint_spot_healing_overlay(
                            &painter,
                            &tf,
                            &self.clone_tool.healing_stroke_points,
                            state.brush_size as f32,
                        );
                    }
                }
                CloneToolMode::PatternStamp => {}
            }
        }

        // Text Tool live preview overlay + floating sharp inline text editor
        if state.active_tool == ToolId::Text && self.text_tool.has_draft(doc.id) {
            self.text_tool
                .ensure_preview(&ctx, state.fg_color, state.bg_color);
            if let Some(box_rect) = paint_text_draft_overlay(&painter, &tf, &self.text_tool) {
                let mut do_commit = false;
                let mut do_cancel = false;
                let editor_pos = Pos2::new(
                    box_rect.left().clamp(
                        viewport_rect.left() + 8.0,
                        (viewport_rect.right() - 260.0).max(viewport_rect.left() + 8.0),
                    ),
                    (box_rect.bottom() + 6.0).clamp(
                        viewport_rect.top() + 8.0,
                        (viewport_rect.bottom() - 104.0).max(viewport_rect.top() + 8.0),
                    ),
                );
                egui::Area::new(ui.scope_id().with("text_tool_inline_editor"))
                    .fixed_pos(editor_pos)
                    .order(egui::Order::Foreground)
                    .show(&ctx, |ui| {
                        Frame::NONE
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0, p.accent))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_width(248.0);
                                let te = egui::TextEdit::multiline(&mut self.text_tool.content)
                                    .desired_rows(2)
                                    .desired_width(236.0);
                                let te_resp = ui.add(te);
                                if te_resp.changed() {
                                    self.text_tool.invalidate_cache();
                                }
                                if ui.input(|i| {
                                    i.modifiers.command && i.key_pressed(egui::Key::Enter)
                                }) {
                                    do_commit = true;
                                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    do_cancel = true;
                                }
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if sharp_button(
                                        ui,
                                        s.dialog_ok,
                                        None,
                                        ButtonVariant::Primary,
                                        Vec2::new(68.0, 22.0),
                                    )
                                    .clicked()
                                    {
                                        do_commit = true;
                                    }
                                    ui.add_space(4.0);
                                    if sharp_button(
                                        ui,
                                        s.dialog_cancel,
                                        None,
                                        ButtonVariant::Secondary,
                                        Vec2::new(68.0, 22.0),
                                    )
                                    .clicked()
                                    {
                                        do_cancel = true;
                                    }
                                });
                            });
                    });
                if do_commit {
                    self.text_tool
                        .ensure_preview(&ctx, state.fg_color, state.bg_color);
                    self.commit_text_draft(doc, state, s);
                } else if do_cancel {
                    self.cancel_text_draft(doc);
                }
            }
        }

        // Gradient Tool interactive vector line & handles preview
        if let Some(draft) = self.gradient_tool.live_draft.as_ref()
            && draft.doc_id == doc.id
        {
            paint_gradient_drag_preview(&painter, &tf, draft.start, draft.end);
        }

        // Shape Tool live vector preview polyline
        if self.shape_tool.drag_start.is_some()
            && let Some(preview_item) =
                self.shape_tool
                    .build_item(0, state.fg_color, state.bg_color)
        {
            paint_vector_item_preview(&painter, &tf, &preview_item, p.accent);
        }

        // Pen Tool live draft curve or Vector Node Edit overlay
        if state.active_tool == ToolId::Pen {
            match self.pen_tool.mode {
                PenToolMode::DrawCurve => {
                    if !self.pen_tool.draft_nodes.is_empty() {
                        paint_pen_draft_overlay(
                            &painter,
                            &tf,
                            &self.pen_tool.draft_nodes,
                            self.cursor_canvas_pos,
                            p.accent,
                        );
                    }
                }
                PenToolMode::EditNodes => {
                    if let Ok(lid) = self.check_vector_edit_target(doc)
                        && let Some(items) = self.vector_layers.get(&lid)
                    {
                        paint_vector_edit_overlay(
                            &painter,
                            &tf,
                            items,
                            self.pen_tool.selected_item_idx,
                            self.pen_tool.selected_node_idx,
                            p.accent,
                        );
                    }
                }
            }
        }

        // Unified Move Tool (`V`) overlays: Hover outline, Marquee multi-layer select,
        // Passive Show Transform Controls, and Right-Click layers-under-pointer popup.
        if state.active_tool == ToolId::Move && self.free_transform.is_none() {
            if let Some((_, a, b, _)) = self.move_tool.marquee_drag {
                let previews: Vec<[f32; 4]> = self
                    .collect_move_marquee_matches(doc, a, b)
                    .into_iter()
                    .map(|(_, bounds)| bounds)
                    .collect();
                paint_move_marquee_overlay(&painter, &tf, a, b, &previews, p.accent);
            } else if let Some((_, hover_bounds)) = self.move_tool.hover_outline {
                paint_move_hover_outline(&painter, &tf, hover_bounds, p.accent);
            }
        }

        // Path Selection / Direct Selection overlay
        if self.free_transform.is_none()
            && (state.active_tool == ToolId::SelectShape
                || (state.active_tool == ToolId::Move
                    && !self.select_shape_tool.selected_ids.is_empty()))
            && let Ok(lid) = self.check_vector_edit_target(doc)
            && let Some(items) = self.vector_layers.get(&lid)
        {
            if state.active_tool == ToolId::SelectShape
                && self.select_shape_tool.mode == PathSelectMode::DirectSelection
            {
                let active_corner_hud = self
                    .select_shape_tool
                    .direct_active_corner
                    .zip(self.select_shape_tool.direct_corner_live_radius)
                    .map(|((iid, cidx), rad)| (iid, cidx, rad));
                paint_direct_select_overlay(
                    &painter,
                    &tf,
                    items,
                    &self.select_shape_tool.selected_nodes,
                    self.select_shape_tool.selected_segment,
                    self.select_shape_tool.direct_hover_target,
                    active_corner_hud,
                    self.select_shape_tool.direct_marquee,
                    p.accent,
                );
                if matches!(
                    self.select_shape_tool.edit_path_sub_mode,
                    EditPathSubMode::AddNode | EditPathSubMode::SlicePath
                ) && let DirectSelectHoverTarget::Segment(iid, seg_idx, next_idx) =
                    self.select_shape_tool.direct_hover_target
                    && let Some(cpos) = self.cursor_canvas_pos
                    && let Some(it) = items.iter().find(|it| it.id == iid)
                    && seg_idx < it.nodes.len()
                    && next_idx < it.nodes.len()
                {
                    let t = closest_t_on_segment(it, seg_idx, [cpos.x, cpos.y]);
                    let pt = painter_core::engine::eval_cubic_segment(
                        it.nodes[seg_idx].pos,
                        it.nodes[seg_idx].handle_out,
                        it.nodes[next_idx].handle_in,
                        it.nodes[next_idx].pos,
                        t,
                    );
                    let sp = tf.map_to_widget(Pos2::new(pt[0], pt[1]));
                    let fill = if self.select_shape_tool.edit_path_sub_mode
                        == EditPathSubMode::SlicePath
                    {
                        Color32::from_rgb(235, 92, 72)
                    } else {
                        p.accent
                    };
                    painter.circle_filled(sp, 4.5, fill);
                    painter.circle_stroke(sp, 4.5, Stroke::new(1.5, Color32::WHITE));
                }
            } else {
                let marquee = self
                    .select_shape_drag
                    .as_ref()
                    .filter(|sess| sess.mode == SelectShapeDragMode::MarqueeSelect)
                    .and_then(|sess| sess.marquee);
                let rotate_hud = self
                    .select_shape_drag
                    .as_ref()
                    .filter(|sess| sess.mode == SelectShapeDragMode::Rotate)
                    .and_then(|sess| {
                        let ptr = sess.live_pointer_screen?;
                        Some(TransformRotateHud {
                            pivot_screen: tf.map_to_widget(Pos2::new(sess.pivot[0], sess.pivot[1])),
                            pointer_screen: ptr,
                            angle_deg: sess.live_angle_deg,
                            snapped: sess.live_snapped,
                        })
                    });
                paint_select_shape_overlay(
                    &painter,
                    &tf,
                    items,
                    &self.select_shape_tool.selected_ids,
                    self.select_shape_tool.custom_pivot,
                    rotate_hud,
                    marquee,
                    p.accent,
                );
            }
        }

        // Unified 5-Tier Canvas & Ruler Context Menu
        self.render_canvas_context_menu(&ctx, doc, state, s, just_opened_canvas_ctx_menu);

        // Krita Quick Color Sampler / Eyedropper live comparison ring HUD
        if let Some((center, sampled_rgb)) = self.eyedropper_tool.active_sample {
            paint_eyedropper_ring(&painter, center, sampled_rgb, state.fg_color);
        }

        // Krita Shift+Drag live brush size HUD
        if let Some((center, radius, size_doc_px)) = brush_resize_preview {
            paint_brush_size_hud(&painter, center, radius, size_doc_px);
        }

        // Dynamic Rulers with live cursor highlight
        if state.show_rulers {
            paint_dynamic_rulers(
                ui.painter(),
                avail,
                ruler_top_h,
                ruler_left_w,
                &tf,
                self.cursor_canvas_pos,
                p,
            );
        }
    }
}
