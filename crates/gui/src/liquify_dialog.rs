//! Tier 3 Liquify Session Bridge (`Filter > Liquify...`, `Ctrl+Shift+X`).
//!
//! Owns the proxy `LiquifyMesh` session state + GPU preview textures and delegates
//! all dialog layout, controls, mesh overlay rendering, and shortcuts to
//! [`painter_ui_components::show_liquify_dialog`].

use std::time::Instant;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use painter_core::engine::{
    LiquifyMesh, LiquifyTool, PixelPatchUndo, PixelRect, SelectionMask, extract_rgba_patch,
    proportional_brush_size, resample_mask, resample_rgba,
};
use painter_protocol::ResampleFilter;
use painter_ui_components::{
    LiquifyAction, LiquifyMeshGrid, LiquifyUiProps, LiquifyUiState, Strings, UiLiquifyTool,
    show_liquify_dialog,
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
    reconstruct_base: Option<LiquifyMesh>,
    stroke_active: bool,
    stroke_before: Option<LiquifyMesh>,
    last_proxy_pos: Option<[f64; 2]>,
    last_rate_dab: Instant,
    mesh_dirty: bool,
    preview_tex: Option<TextureHandle>,
    orig_tex: Option<TextureHandle>,
    pub ui_state: LiquifyUiState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiquifyOutcome {
    Open,
    Apply,
    Cancel,
}

fn to_core_tool(tool: UiLiquifyTool) -> LiquifyTool {
    match tool {
        UiLiquifyTool::ForwardWarp => LiquifyTool::ForwardWarp,
        UiLiquifyTool::Reconstruct => LiquifyTool::Reconstruct,
        UiLiquifyTool::Smooth => LiquifyTool::Smooth,
        UiLiquifyTool::TwirlClockwise => LiquifyTool::TwirlClockwise,
        UiLiquifyTool::TwirlCounterClockwise => LiquifyTool::TwirlCounterClockwise,
        UiLiquifyTool::Pucker => LiquifyTool::Pucker,
        UiLiquifyTool::Bloat => LiquifyTool::Bloat,
        UiLiquifyTool::FreezeMask => LiquifyTool::FreezeMask,
        UiLiquifyTool::ThawMask => LiquifyTool::ThawMask,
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
            reconstruct_base: None,
            stroke_active: false,
            stroke_before: None,
            last_proxy_pos: None,
            last_rate_dab: Instant::now(),
            mesh_dirty: true,
            preview_tex: None,
            orig_tex: None,
            ui_state: LiquifyUiState::new(default_brush),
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
            self.ui_state.reconstruct_amount = 0.0;
            self.ui_state.reconstructing = false;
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

    /// Render the full Liquify modal workspace via the pure Tier 2 UI component.
    pub fn show(&mut self, ctx: &Context, s: &Strings) -> LiquifyOutcome {
        self.ensure_textures(ctx);

        let tex_id = if self.ui_state.preview {
            self.preview_tex.as_ref().map(|t| t.id())
        } else {
            self.orig_tex.as_ref().map(|t| t.id())
        };

        let mut grid_points = Vec::new();
        let mesh_grid = if self.ui_state.show_mesh && self.ui_state.preview {
            let cols = self.mesh.columns();
            let rows = self.mesh.rows();
            grid_points.reserve(cols * rows);
            for r in 0..rows {
                for c in 0..cols {
                    grid_points.push(self.mesh.node_display_pos(c, r));
                }
            }
            Some(LiquifyMeshGrid {
                columns: cols,
                rows,
                nodes: &grid_points,
            })
        } else {
            None
        };

        let props = LiquifyUiProps {
            proxy_w: self.proxy_w,
            proxy_h: self.proxy_h,
            proxy_scale: self.proxy_scale(),
            texture: tex_id,
            mesh_grid,
            can_undo: !self.undo_stack.is_empty(),
            can_redo: !self.redo_stack.is_empty(),
        };

        let out = show_liquify_dialog(ctx, &mut self.ui_state, &props, s);

        for action in out.actions {
            match action {
                LiquifyAction::Undo => self.undo(),
                LiquifyAction::Redo => self.redo(),
                LiquifyAction::ReconstructChanged(amt) => {
                    if self.reconstruct_base.is_none() {
                        self.reconstruct_base = Some(self.mesh.clone());
                        self.ui_state.reconstructing = true;
                    }
                    self.ui_state.reconstruct_amount = amt;
                    if let Some(base) = &self.reconstruct_base {
                        self.mesh = base.clone();
                        self.mesh.reconstruct(amt as f64);
                        self.mesh_dirty = true;
                    }
                }
                LiquifyAction::CommitReconstruct => self.commit_reconstruct_if_pending(),
                LiquifyAction::CancelReconstruct => {
                    if let Some(base) = self.reconstruct_base.take() {
                        self.mesh = base;
                        self.ui_state.reconstruct_amount = 0.0;
                        self.ui_state.reconstructing = false;
                        self.mesh_dirty = true;
                    }
                }
                LiquifyAction::RestoreAll => {
                    self.commit_reconstruct_if_pending();
                    let before = self.mesh.clone();
                    self.mesh.reset();
                    self.push_undo(before);
                    self.mesh_dirty = true;
                }
                LiquifyAction::CanvasDragEnded => {
                    if self.stroke_active {
                        self.stroke_active = false;
                        self.last_proxy_pos = None;
                        if let Some(before) = self.stroke_before.take() {
                            self.push_undo(before);
                        }
                    }
                }
                LiquifyAction::BrushSizeStep { increase } => {
                    let next =
                        proportional_brush_size(self.ui_state.brush_size.round() as u16, increase)
                            as f32;
                    self.ui_state.brush_size = next.clamp(5.0, 2000.0);
                }
            }
        }

        if let Some(ev) = out.canvas_event {
            let eff_tool = if self.ui_state.tool == UiLiquifyTool::TwirlClockwise && ev.alt_down {
                LiquifyTool::TwirlCounterClockwise
            } else {
                to_core_tool(self.ui_state.tool)
            };
            let proxy_brush_size = (self.ui_state.brush_size as f64 * self.proxy_scale()).max(2.0);
            let pressure = self.ui_state.pressure as f64;
            let density = self.ui_state.density as f64;

            if ev.drag_started {
                self.commit_reconstruct_if_pending();
                let before = self.mesh.clone();
                if eff_tool.supports_stationary_rate()
                    || matches!(eff_tool, LiquifyTool::FreezeMask | LiquifyTool::ThawMask)
                {
                    self.mesh.apply_stroke(
                        eff_tool,
                        ev.proxy_pos[0],
                        ev.proxy_pos[1],
                        ev.proxy_pos[0],
                        ev.proxy_pos[1],
                        proxy_brush_size,
                        pressure,
                        density,
                    );
                    self.mesh_dirty = true;
                }
                if ev.clicked_only {
                    self.push_undo(before);
                } else {
                    self.stroke_active = true;
                    self.stroke_before = Some(before);
                    self.last_proxy_pos = Some(ev.proxy_pos);
                    self.last_rate_dab = Instant::now();
                }
            } else if ev.dragged && self.stroke_active {
                let pt = ev.proxy_pos;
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
                        pressure,
                        density,
                    );
                    self.last_proxy_pos = Some(pt);
                    self.last_rate_dab = Instant::now();
                    self.mesh_dirty = true;
                } else if eff_tool.supports_stationary_rate() {
                    let interval_ms =
                        (1000.0 / (self.ui_state.rate.clamp(1.0, 100.0) * 0.6)).max(16.0);
                    if self.last_rate_dab.elapsed().as_secs_f32() * 1000.0 >= interval_ms {
                        self.mesh.apply_stroke(
                            eff_tool,
                            pt[0],
                            pt[1],
                            pt[0],
                            pt[1],
                            proxy_brush_size,
                            pressure,
                            density,
                        );
                        self.last_rate_dab = Instant::now();
                        self.mesh_dirty = true;
                    }
                    ctx.request_repaint();
                }
            }
        }

        match out.dialog {
            Some(true) => {
                self.commit_reconstruct_if_pending();
                LiquifyOutcome::Apply
            }
            Some(false) => LiquifyOutcome::Cancel,
            None => LiquifyOutcome::Open,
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
