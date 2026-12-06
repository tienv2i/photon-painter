//! Tier 3 Manual Liquify Workspace Dialog (`Filter > Liquify...`, `Ctrl+Shift+X`),
//! faithfully cloned from Patchy's proxy-backed Liquify workspace.

use std::time::Instant;

use egui::{
    Color32, ColorImage, Context, CornerRadius, Frame, Key, Margin, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Vec2,
};
use painter_core::engine::{
    LiquifyMesh, LiquifyTool, PixelPatchUndo, PixelRect, SelectionMask, extract_rgba_patch,
    proportional_brush_size, resample_mask, resample_rgba,
};
use painter_protocol::ResampleFilter;
use painter_ui_components::{
    ButtonVariant, SharpDialogSpec, SharpDialogState, Strings, sharp_button, sharp_checkbox,
    sharp_modal_dialog, sharp_palette, sharp_scrubber,
};

const MAX_PROXY_EDGE: u32 = 720;
const MAX_LIQUIFY_HISTORY: usize = 100;

pub struct LiquifyDialog {
    pub doc_id: u64,
    pub layer_id: u64,
    pub alpha_locked: bool,
    pub full_w: u32,
    pub full_h: u32,
    pub proxy_w: u32,
    pub proxy_h: u32,
    proxy_src: Vec<u8>,
    proxy_sel_mask: Option<Vec<u8>>,
    pub mesh: LiquifyMesh,
    undo_stack: Vec<LiquifyMesh>,
    redo_stack: Vec<LiquifyMesh>,
    pub tool: LiquifyTool,
    /// Brush diameter in document pixels (`5..=2000`).
    pub brush_size: f32,
    pub pressure: f32,
    pub density: f32,
    pub rate: f32,
    pub show_mesh: bool,
    pub preview: bool,
    /// Live Reconstruct amount slider (`0..=100`).
    reconstruct_base: Option<LiquifyMesh>,
    reconstruct_amount: f32,
    // Stroke tracking
    stroke_active: bool,
    stroke_before: Option<LiquifyMesh>,
    last_proxy_pos: Option<[f64; 2]>,
    last_rate_dab: Instant,
    // GPU texture caches
    mesh_dirty: bool,
    preview_tex: Option<TextureHandle>,
    orig_tex: Option<TextureHandle>,
    pub dialog_state: SharpDialogState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiquifyOutcome {
    Open,
    Apply,
    Cancel,
}

fn tool_label(s: &Strings, tool: LiquifyTool) -> &'static str {
    match tool {
        LiquifyTool::ForwardWarp => s.liq_warp,
        LiquifyTool::Reconstruct => s.liq_reconstruct,
        LiquifyTool::Smooth => s.liq_smooth,
        LiquifyTool::TwirlClockwise | LiquifyTool::TwirlCounterClockwise => s.liq_twirl,
        LiquifyTool::Pucker => s.liq_pucker,
        LiquifyTool::Bloat => s.liq_bloat,
        LiquifyTool::FreezeMask => s.liq_freeze,
        LiquifyTool::ThawMask => s.liq_thaw,
    }
}

impl LiquifyDialog {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        doc_id: u64,
        layer_id: u64,
        alpha_locked: bool,
        full_src: &[u8],
        full_w: u32,
        full_h: u32,
        selection: Option<&SelectionMask>,
    ) -> Self {
        let max_dim = full_w.max(full_h).max(1);
        let (proxy_w, proxy_h, proxy_src) = if max_dim > MAX_PROXY_EDGE {
            let scale = (MAX_PROXY_EDGE as f64) / (max_dim as f64);
            let pw = ((full_w as f64 * scale).round() as u32).max(1);
            let ph = ((full_h as f64 * scale).round() as u32).max(1);
            let down = resample_rgba(full_src, full_w, full_h, pw, ph, ResampleFilter::Bilinear);
            (pw, ph, down)
        } else {
            (full_w, full_h, full_src.to_vec())
        };

        let proxy_sel_mask = selection.filter(|m| !m.is_empty()).map(|sel| {
            if proxy_w == full_w && proxy_h == full_h {
                sel.raw_mask().to_vec()
            } else {
                resample_mask(
                    sel.raw_mask(),
                    full_w,
                    full_h,
                    proxy_w,
                    proxy_h,
                    ResampleFilter::Bilinear,
                )
            }
        });

        let mesh = LiquifyMesh::new(proxy_w, proxy_h, 129);
        let default_brush = ((full_w.min(full_h) as f32) * 0.14).clamp(24.0, 200.0);
        let dialog_state = SharpDialogState::new(Vec2::new(980.0, 680.0), Vec2::new(720.0, 520.0))
            .with_viewport_height();

        Self {
            doc_id,
            layer_id,
            alpha_locked,
            full_w,
            full_h,
            proxy_w,
            proxy_h,
            proxy_src,
            proxy_sel_mask,
            mesh,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            tool: LiquifyTool::ForwardWarp,
            brush_size: default_brush,
            pressure: 50.0,
            density: 50.0,
            rate: 80.0,
            show_mesh: false,
            preview: true,
            reconstruct_base: None,
            reconstruct_amount: 0.0,
            stroke_active: false,
            stroke_before: None,
            last_proxy_pos: None,
            last_rate_dab: Instant::now(),
            mesh_dirty: true,
            preview_tex: None,
            orig_tex: None,
            dialog_state,
        }
    }

    fn push_undo(&mut self, before: LiquifyMesh) {
        if before == self.mesh {
            return;
        }
        self.redo_stack.clear();
        self.undo_stack.push(before);
        if self.undo_stack.len() > MAX_LIQUIFY_HISTORY {
            let overflow = self.undo_stack.len() - MAX_LIQUIFY_HISTORY;
            self.undo_stack.drain(0..overflow);
        }
    }

    fn undo(&mut self) {
        self.commit_reconstruct_if_pending();
        if let Some(prev) = self.undo_stack.pop() {
            let cur = std::mem::replace(&mut self.mesh, prev);
            self.redo_stack.push(cur);
            self.mesh_dirty = true;
        }
    }

    fn redo(&mut self) {
        self.commit_reconstruct_if_pending();
        if let Some(next) = self.redo_stack.pop() {
            let cur = std::mem::replace(&mut self.mesh, next);
            self.undo_stack.push(cur);
            self.mesh_dirty = true;
        }
    }

    fn commit_reconstruct_if_pending(&mut self) {
        if let Some(base) = self.reconstruct_base.take() {
            self.push_undo(base);
            self.reconstruct_amount = 0.0;
        }
    }

    fn proxy_scale(&self) -> f64 {
        (self.proxy_w as f64) / (self.full_w.max(1) as f64)
    }

    fn ensure_textures(&mut self, ctx: &Context) {
        if self.orig_tex.is_none() {
            let img = ColorImage::from_rgba_unmultiplied(
                [self.proxy_w as usize, self.proxy_h as usize],
                &self.proxy_src,
            );
            self.orig_tex =
                Some(ctx.load_texture("liquify_proxy_orig", img, TextureOptions::LINEAR));
        }
        if self.mesh_dirty || self.preview_tex.is_none() {
            let mut rendered = self
                .mesh
                .render_rgba(&self.proxy_src, self.proxy_w, self.proxy_h);
            // Hard preview selection mask (keeps unselected pixels from proxy_src)
            if let Some(mask) = &self.proxy_sel_mask {
                for (i, &m) in mask.iter().enumerate() {
                    if m < 128 {
                        let off = i * 4;
                        rendered[off..off + 4].copy_from_slice(&self.proxy_src[off..off + 4]);
                    }
                }
            }
            self.mesh
                .composite_freeze_overlay(&mut rendered, self.proxy_w, self.proxy_h);
            let img = ColorImage::from_rgba_unmultiplied(
                [self.proxy_w as usize, self.proxy_h as usize],
                &rendered,
            );
            if let Some(tex) = self.preview_tex.as_mut() {
                tex.set(img, TextureOptions::LINEAR);
            } else {
                self.preview_tex =
                    Some(ctx.load_texture("liquify_proxy_preview", img, TextureOptions::LINEAR));
            }
            self.mesh_dirty = false;
        }
    }

    fn handle_modal_keys(&mut self, ctx: &Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            let ctrl = i.modifiers.command || i.modifiers.ctrl;
            if ctrl && i.modifiers.shift && i.key_pressed(Key::Z) || ctrl && i.key_pressed(Key::Y) {
                self.redo();
                return;
            }
            if ctrl && i.key_pressed(Key::Z) {
                self.undo();
                return;
            }
            if ctrl {
                return;
            }
            if i.key_pressed(Key::W) {
                self.tool = LiquifyTool::ForwardWarp;
            } else if i.key_pressed(Key::R) {
                self.tool = LiquifyTool::Reconstruct;
            } else if i.key_pressed(Key::E) {
                self.tool = LiquifyTool::Smooth;
            } else if i.key_pressed(Key::C) {
                self.tool = LiquifyTool::TwirlClockwise;
            } else if i.key_pressed(Key::S) {
                self.tool = LiquifyTool::Pucker;
            } else if i.key_pressed(Key::B) {
                self.tool = LiquifyTool::Bloat;
            } else if i.key_pressed(Key::F) {
                self.tool = LiquifyTool::FreezeMask;
            } else if i.key_pressed(Key::D) {
                self.tool = LiquifyTool::ThawMask;
            } else if i.key_pressed(Key::P) {
                self.preview = !self.preview;
            } else if i.key_pressed(Key::OpenBracket) {
                let next = proportional_brush_size(self.brush_size.round() as u16, false) as f32;
                self.brush_size = next.clamp(5.0, 2000.0);
            } else if i.key_pressed(Key::CloseBracket) {
                let next = proportional_brush_size(self.brush_size.round() as u16, true) as f32;
                self.brush_size = next.clamp(5.0, 2000.0);
            }
        });
    }

    /// Render the full Liquify modal workspace.
    pub fn show(&mut self, ctx: &Context, s: &Strings) -> LiquifyOutcome {
        self.handle_modal_keys(ctx);
        self.ensure_textures(ctx);

        let p = sharp_palette(ctx);
        let spec = SharpDialogSpec {
            id: "liquify_workspace_dialog",
            title: s.menu_liquify,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: None,
            live_preview_label: None,
            dim_backdrop: true,
        };

        let mut dialog_state = std::mem::take(&mut self.dialog_state);
        let out = sharp_modal_dialog(ctx, &mut dialog_state, &spec, None, |ui| {
            let total_h = ui.available_height().floor().max(0.0);
            ui.horizontal_top(|ui| {
                let gap = 8.0;
                ui.spacing_mut().item_spacing.x = gap;
                let left_btn_w = 132.0;
                let right_w = 216.0;

                // 1. Left Tool Rail (8 manual Liquify tools)
                Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(left_btn_w);
                        ui.set_min_height((total_h - 12.0).max(0.0));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(0.0, 3.0);
                            for &t in &LiquifyTool::WORKSPACE_TOOLS {
                                let active = self.tool == t;
                                let lbl = format!("{} ({})", tool_label(s, t), t.shortcut());
                                let variant = if active {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                };
                                let mut resp = sharp_button(
                                    ui,
                                    &lbl,
                                    None,
                                    variant,
                                    Vec2::new(left_btn_w, 26.0),
                                );
                                if matches!(
                                    t,
                                    LiquifyTool::TwirlClockwise
                                        | LiquifyTool::TwirlCounterClockwise
                                ) {
                                    resp = resp.on_hover_text(s.liq_twirl_tip);
                                }
                                if resp.clicked() {
                                    self.tool = t;
                                }
                            }
                        });
                    });

                // 2. Center Interactive Proxy Preview Canvas
                let canvas_w = (ui.available_width() - right_w - gap).max(220.0);
                let canvas_h = total_h;
                let (canvas_rect, resp) =
                    ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), Sense::click_and_drag());
                let painter = ui.painter_at(canvas_rect);
                painter.rect_filled(canvas_rect, CornerRadius::ZERO, p.bg_app);
                painter.rect_stroke(
                    canvas_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, p.border),
                    StrokeKind::Inside,
                );

                // Fit proxy image inside canvas_rect with 12px margin
                let pad = 12.0;
                let avail = Vec2::new(
                    (canvas_rect.width() - pad * 2.0).max(16.0),
                    (canvas_rect.height() - pad * 2.0).max(16.0),
                );
                let img_aspect = (self.proxy_w as f32) / (self.proxy_h.max(1) as f32);
                let (disp_w, disp_h) = if avail.x / avail.y > img_aspect {
                    (avail.y * img_aspect, avail.y)
                } else {
                    (avail.x, avail.x / img_aspect)
                };
                let img_rect =
                    Rect::from_center_size(canvas_rect.center(), Vec2::new(disp_w, disp_h));

                // Checkerboard backdrop for transparency
                let cell = 8.0;
                let cols_c = (img_rect.width() / cell).ceil() as i32;
                let rows_c = (img_rect.height() / cell).ceil() as i32;
                for cy in 0..rows_c {
                    for cx in 0..cols_c {
                        let c = if (cx + cy) % 2 == 0 {
                            Color32::from_gray(200)
                        } else {
                            Color32::from_gray(165)
                        };
                        let r = Rect::from_min_max(
                            Pos2::new(
                                img_rect.left() + cx as f32 * cell,
                                img_rect.top() + cy as f32 * cell,
                            ),
                            Pos2::new(
                                (img_rect.left() + (cx + 1) as f32 * cell).min(img_rect.right()),
                                (img_rect.top() + (cy + 1) as f32 * cell).min(img_rect.bottom()),
                            ),
                        );
                        painter.rect_filled(r, CornerRadius::ZERO, c);
                    }
                }

                // Draw proxy image (or original if Preview is OFF)
                let tex_opt = if self.preview {
                    self.preview_tex.as_ref()
                } else {
                    self.orig_tex.as_ref()
                };
                if let Some(tex) = tex_opt {
                    painter.image(
                        tex.id(),
                        img_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                // Show Mesh overlay (draws deformed grid lines)
                if self.show_mesh && self.preview {
                    let sx = img_rect.width() / (self.proxy_w.max(1) as f32);
                    let sy = img_rect.height() / (self.proxy_h.max(1) as f32);
                    let step_c = ((self.mesh.columns() as f32 * 16.0 / img_rect.width().max(1.0))
                        .ceil() as usize)
                        .max(1);
                    let step_r = ((self.mesh.rows() as f32 * 16.0 / img_rect.height().max(1.0))
                        .ceil() as usize)
                        .max(1);
                    let dark_s = Stroke::new(1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 120));
                    let light_s =
                        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160));
                    let to_scr = |p_mesh: [f32; 2]| {
                        Pos2::new(
                            img_rect.left() + p_mesh[0] * sx,
                            img_rect.top() + p_mesh[1] * sy,
                        )
                    };
                    for r in (0..self.mesh.rows()).step_by(step_r) {
                        for c in 0..self.mesh.columns().saturating_sub(1) {
                            let a = to_scr(self.mesh.node_display_pos(c, r));
                            let b = to_scr(self.mesh.node_display_pos(c + 1, r));
                            painter.line_segment([a, b], dark_s);
                            painter.line_segment([a, b], light_s);
                        }
                    }
                    for c in (0..self.mesh.columns()).step_by(step_c) {
                        for r in 0..self.mesh.rows().saturating_sub(1) {
                            let a = to_scr(self.mesh.node_display_pos(c, r));
                            let b = to_scr(self.mesh.node_display_pos(c, r + 1));
                            painter.line_segment([a, b], dark_s);
                            painter.line_segment([a, b], light_s);
                        }
                    }
                }

                // Pointer interaction on proxy canvas
                let alt_down = ctx.input(|i| i.modifiers.alt);
                let eff_tool = if self.tool == LiquifyTool::TwirlClockwise && alt_down {
                    LiquifyTool::TwirlCounterClockwise
                } else {
                    self.tool
                };
                let proxy_w_f = self.proxy_w as f32;
                let proxy_h_f = self.proxy_h as f32;
                let proxy_brush_size = (self.brush_size as f64 * self.proxy_scale()).max(2.0);
                let to_proxy = |pos: Pos2| -> [f64; 2] {
                    [
                        ((pos.x - img_rect.left()) / img_rect.width().max(1.0) * proxy_w_f) as f64,
                        ((pos.y - img_rect.top()) / img_rect.height().max(1.0) * proxy_h_f) as f64,
                    ]
                };

                if resp.drag_started() || resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        self.commit_reconstruct_if_pending();
                        let before = self.mesh.clone();
                        let pt = to_proxy(pos);
                        if eff_tool.supports_stationary_rate()
                            || matches!(eff_tool, LiquifyTool::FreezeMask | LiquifyTool::ThawMask)
                        {
                            self.mesh.apply_stroke(
                                eff_tool,
                                pt[0],
                                pt[1],
                                pt[0],
                                pt[1],
                                proxy_brush_size,
                                self.pressure as f64,
                                self.density as f64,
                            );
                            self.mesh_dirty = true;
                        }
                        if resp.clicked() && !resp.dragged() {
                            self.push_undo(before);
                        } else {
                            self.stroke_active = true;
                            self.stroke_before = Some(before);
                            self.last_proxy_pos = Some(pt);
                            self.last_rate_dab = Instant::now();
                        }
                    }
                } else if resp.dragged()
                    && self.stroke_active
                    && let Some(pos) = resp.interact_pointer_pos()
                {
                    let pt = to_proxy(pos);
                    let prev = self.last_proxy_pos.unwrap_or(pt);
                    let moved = (pt[0] - prev[0]).hypot(pt[1] - prev[1]);
                    if moved >= 0.25 {
                        self.mesh.apply_stroke(
                            eff_tool,
                            prev[0],
                            prev[1],
                            pt[0],
                            pt[1],
                            proxy_brush_size,
                            self.pressure as f64,
                            self.density as f64,
                        );
                        self.last_proxy_pos = Some(pt);
                        self.last_rate_dab = Instant::now();
                        self.mesh_dirty = true;
                    } else if eff_tool.supports_stationary_rate() {
                        // Rate 1..100 -> up to 60 stationary dabs/sec
                        let interval_ms = (1000.0 / (self.rate.clamp(1.0, 100.0) * 0.6)).max(16.0);
                        if self.last_rate_dab.elapsed().as_secs_f32() * 1000.0 >= interval_ms {
                            self.mesh.apply_stroke(
                                eff_tool,
                                pt[0],
                                pt[1],
                                pt[0],
                                pt[1],
                                proxy_brush_size,
                                self.pressure as f64,
                                self.density as f64,
                            );
                            self.last_rate_dab = Instant::now();
                            self.mesh_dirty = true;
                        }
                        ctx.request_repaint();
                    }
                }
                if resp.drag_stopped() && self.stroke_active {
                    self.stroke_active = false;
                    self.last_proxy_pos = None;
                    if let Some(before) = self.stroke_before.take() {
                        self.push_undo(before);
                    }
                }

                // Dual-contrast brush cursor outline
                if let Some(hover_pos) = resp.hover_pos()
                    && canvas_rect.contains(hover_pos)
                {
                    let screen_radius = ((proxy_brush_size * 0.5) as f32
                        * (img_rect.width() / self.proxy_w.max(1) as f32))
                        .max(3.0);
                    painter.circle_stroke(
                        hover_pos,
                        screen_radius,
                        Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 180)),
                    );
                    painter.circle_stroke(
                        hover_pos,
                        screen_radius,
                        Stroke::new(1.0, Color32::WHITE),
                    );
                }

                // 3. Right Controls Panel
                Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        let inner_w = right_w - 16.0;
                        ui.set_width(inner_w);
                        ui.set_min_height((total_h - 16.0).max(0.0));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 6.0);
                            let w_ctrl = inner_w;
                            sharp_scrubber(
                                ui,
                                s.opt_size,
                                &mut self.brush_size,
                                5.0..=2000.0,
                                " px",
                                w_ctrl,
                            );
                            sharp_scrubber(
                                ui,
                                s.liq_pressure,
                                &mut self.pressure,
                                1.0..=100.0,
                                "%",
                                w_ctrl,
                            );
                            sharp_scrubber(
                                ui,
                                s.liq_density,
                                &mut self.density,
                                1.0..=100.0,
                                "%",
                                w_ctrl,
                            );
                            sharp_scrubber(
                                ui,
                                s.liq_rate,
                                &mut self.rate,
                                1.0..=100.0,
                                "%",
                                w_ctrl,
                            );

                            ui.add_space(4.0);
                            // Local Undo / Redo
                            ui.horizontal(|ui| {
                                let hw = (w_ctrl - 4.0) * 0.5;
                                ui.add_enabled_ui(!self.undo_stack.is_empty(), |ui| {
                                    if sharp_button(
                                        ui,
                                        s.undo,
                                        None,
                                        ButtonVariant::Secondary,
                                        Vec2::new(hw, 24.0),
                                    )
                                    .clicked()
                                    {
                                        self.undo();
                                    }
                                });
                                ui.add_enabled_ui(!self.redo_stack.is_empty(), |ui| {
                                    if sharp_button(
                                        ui,
                                        s.redo,
                                        None,
                                        ButtonVariant::Secondary,
                                        Vec2::new(hw, 24.0),
                                    )
                                    .clicked()
                                    {
                                        self.redo();
                                    }
                                });
                            });

                            ui.add_space(4.0);
                            // Live Reconstruct Amount slider (respects Freeze Mask)
                            let mut amt = self.reconstruct_amount;
                            if sharp_scrubber(
                                ui,
                                s.liq_reconstruct_amt,
                                &mut amt,
                                0.0..=100.0,
                                "%",
                                w_ctrl,
                            ) {
                                if self.reconstruct_base.is_none() {
                                    self.reconstruct_base = Some(self.mesh.clone());
                                }
                                self.reconstruct_amount = amt;
                                if let Some(base) = &self.reconstruct_base {
                                    self.mesh = base.clone();
                                    self.mesh.reconstruct(amt as f64);
                                    self.mesh_dirty = true;
                                }
                            }
                            if self.reconstruct_base.is_some() {
                                ui.horizontal(|ui| {
                                    let hw = (w_ctrl - 4.0) * 0.5;
                                    if sharp_button(
                                        ui,
                                        s.dialog_ok,
                                        None,
                                        ButtonVariant::Primary,
                                        Vec2::new(hw, 22.0),
                                    )
                                    .clicked()
                                    {
                                        self.commit_reconstruct_if_pending();
                                    }
                                    if sharp_button(
                                        ui,
                                        s.dialog_cancel,
                                        None,
                                        ButtonVariant::Secondary,
                                        Vec2::new(hw, 22.0),
                                    )
                                    .clicked()
                                        && let Some(base) = self.reconstruct_base.take()
                                    {
                                        self.mesh = base;
                                        self.reconstruct_amount = 0.0;
                                        self.mesh_dirty = true;
                                    }
                                });
                            }

                            ui.add_space(4.0);
                            if sharp_button(
                                ui,
                                s.liq_restore_all,
                                None,
                                ButtonVariant::Secondary,
                                Vec2::new(w_ctrl, 24.0),
                            )
                            .clicked()
                            {
                                self.commit_reconstruct_if_pending();
                                let before = self.mesh.clone();
                                self.mesh.reset();
                                self.push_undo(before);
                                self.mesh_dirty = true;
                            }

                            ui.add_space(8.0);
                            sharp_checkbox(ui, &mut self.show_mesh, s.liq_show_mesh);
                            sharp_checkbox(ui, &mut self.preview, s.liq_preview);
                        });
                    });
            });
        });

        self.dialog_state = dialog_state;
        if out.ok {
            self.commit_reconstruct_if_pending();
            LiquifyOutcome::Apply
        } else if out.cancel {
            LiquifyOutcome::Cancel
        } else {
            LiquifyOutcome::Open
        }
    }

    /// Apply the completed displacement mesh ONCE at full layer resolution, respecting
    /// `selection` coverage and `alpha_locked`, returning an atomic `PixelPatchUndo`.
    pub fn apply_to_full_layer(
        &self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
    ) -> Option<PixelPatchUndo> {
        if self.mesh.is_identity() {
            return None;
        }
        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: self.full_w,
            y1: self.full_h,
        };
        let before = extract_rgba_patch(dst, self.full_w, full_rect);
        let warped = self.mesh.render_rgba(dst, self.full_w, self.full_h);
        let active_sel = selection.filter(|m| !m.is_empty());

        for y in 0..self.full_h {
            for x in 0..self.full_w {
                let sel_a = active_sel.map_or(1.0, |m| m.alpha_at(x, y));
                if sel_a <= 0.0 {
                    continue;
                }
                let off = (y as usize * self.full_w as usize + x as usize) * 4;
                if sel_a >= 0.999 {
                    dst[off] = warped[off];
                    dst[off + 1] = warped[off + 1];
                    dst[off + 2] = warped[off + 2];
                    if !self.alpha_locked {
                        dst[off + 3] = warped[off + 3];
                    }
                } else {
                    let inv = 1.0 - sel_a;
                    dst[off] = ((dst[off] as f32) * inv + (warped[off] as f32) * sel_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    dst[off + 1] = ((dst[off + 1] as f32) * inv + (warped[off + 1] as f32) * sel_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    dst[off + 2] = ((dst[off + 2] as f32) * inv + (warped[off + 2] as f32) * sel_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    if !self.alpha_locked {
                        dst[off + 3] = ((dst[off + 3] as f32) * inv
                            + (warped[off + 3] as f32) * sel_a)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }

        let after = extract_rgba_patch(dst, self.full_w, full_rect);
        if before == after {
            return None;
        }
        Some(PixelPatchUndo {
            doc_id: self.doc_id,
            layer_id: self.layer_id,
            rect: full_rect,
            before,
            after,
        })
    }
}
