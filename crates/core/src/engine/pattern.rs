//! Tier 1 Pattern Library, Define Pattern, and Photoshop-style Edit -> Fill Engine
//! (Foreground, Background, Custom Color, Black, 50% Gray, White, Seamless Pattern Fill,
//! and Content-Aware Inpainting Fill — `0%` GUI / `egui` dependencies).

use painter_protocol::BlendMode;

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Reusable seamless RGBA8 Pattern Tile (Built-in read-only or User-defined).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternTile {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub builtin: bool,
}

impl PatternTile {
    /// Capture a pattern tile from an RGBA surface (cropped to active selection bounds when
    /// present, or the full surface otherwise), scaled down if longest side exceeds `max_dim`.
    pub fn define_from_rgba(
        id: String,
        name: String,
        rgba: &[u8],
        doc_w: u32,
        doc_h: u32,
        selection: Option<&SelectionMask>,
        max_dim: u32,
    ) -> Option<Self> {
        if doc_w == 0 || doc_h == 0 || rgba.len() < (doc_w as usize * doc_h as usize * 4) {
            return None;
        }
        let active_sel = selection.filter(|m| !m.is_empty());
        let rect = if let Some(sel) = active_sel {
            sel.bounds()?
        } else {
            PixelRect {
                x0: 0,
                y0: 0,
                x1: doc_w,
                y1: doc_h,
            }
        };
        if rect.is_empty() {
            return None;
        }
        let bw = rect.width();
        let bh = rect.height();
        let limit = max_dim.max(8);
        let max_side = bw.max(bh);
        let (dst_w, dst_h) = if max_side <= limit {
            (bw, bh)
        } else {
            let scale = limit as f32 / max_side as f32;
            (
                ((bw as f32 * scale).round() as u32).max(1),
                ((bh as f32 * scale).round() as u32).max(1),
            )
        };
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
        for dy in 0..dst_h {
            let sy = (rect.y0 + ((dy as f32 + 0.5) / dst_h as f32 * bh as f32).floor() as u32)
                .min(doc_h - 1);
            for dx in 0..dst_w {
                let sx = (rect.x0 + ((dx as f32 + 0.5) / dst_w as f32 * bw as f32).floor() as u32)
                    .min(doc_w - 1);
                let sel_a = active_sel.map_or(1.0, |s| s.alpha_at(sx, sy));
                let soff = (sy as usize * doc_w as usize + sx as usize) * 4;
                let doff = (dy as usize * dst_w as usize + dx as usize) * 4;
                out[doff] = rgba[soff];
                out[doff + 1] = rgba[soff + 1];
                out[doff + 2] = rgba[soff + 2];
                out[doff + 3] = (rgba[soff + 3] as f32 * sel_a).round().clamp(0.0, 255.0) as u8;
            }
        }
        Some(Self {
            id,
            name,
            width: dst_w,
            height: dst_h,
            rgba: out,
            builtin: false,
        })
    }

    /// Sample tiled pattern at floating-point tile coordinates `(tx, ty)` with wrapping bilinear filter.
    pub fn sample_tiled_bilinear(&self, tx: f32, ty: f32) -> [u8; 4] {
        if self.width == 0 || self.height == 0 {
            return [0; 4];
        }
        let wf = self.width as f32;
        let hf = self.height as f32;
        let fx = tx.rem_euclid(wf);
        let fy = ty.rem_euclid(hf);
        let x0 = (fx.floor() as u32) % self.width;
        let y0 = (fy.floor() as u32) % self.height;
        let x1 = (x0 + 1) % self.width;
        let y1 = (y0 + 1) % self.height;
        let ux = fx - fx.floor();
        let uy = fy - fy.floor();
        let w = self.width as usize;

        let fetch = |x: u32, y: u32| -> [f32; 4] {
            let off = (y as usize * w + x as usize) * 4;
            let a = self.rgba[off + 3] as f32 / 255.0;
            [
                (self.rgba[off] as f32 / 255.0) * a,
                (self.rgba[off + 1] as f32 / 255.0) * a,
                (self.rgba[off + 2] as f32 / 255.0) * a,
                a,
            ]
        };
        let p00 = fetch(x0, y0);
        let p10 = fetch(x1, y0);
        let p01 = fetch(x0, y1);
        let p11 = fetch(x1, y1);
        let mut pm = [0.0f32; 4];
        for c in 0..4 {
            let top = p00[c] + (p10[c] - p00[c]) * ux;
            let bot = p01[c] + (p11[c] - p01[c]) * ux;
            pm[c] = (top + (bot - top) * uy).clamp(0.0, 1.0);
        }
        if pm[3] <= 1e-5 {
            [0; 4]
        } else {
            [
                ((pm[0] / pm[3]).clamp(0.0, 1.0) * 255.0).round() as u8,
                ((pm[1] / pm[3]).clamp(0.0, 1.0) * 255.0).round() as u8,
                ((pm[2] / pm[3]).clamp(0.0, 1.0) * 255.0).round() as u8,
                (pm[3] * 255.0).round().clamp(0.0, 255.0) as u8,
            ]
        }
    }
}

/// Built-in read-only procedural patterns shipped with Photon Painter.
pub fn builtin_patterns() -> Vec<PatternTile> {
    vec![
        make_checker_pattern(),
        make_diagonal_stripes_pattern(),
        make_polka_dots_pattern(),
        make_blueprint_grid_pattern(),
        make_crosshatch_pattern(),
        make_canvas_weave_pattern(),
    ]
}

fn make_checker_pattern() -> PatternTile {
    let (w, h) = (32u32, 32u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let dark = ((x / 16) + (y / 16)) % 2 == 1;
            let c = if dark {
                [64, 68, 76, 255]
            } else {
                [214, 218, 226, 255]
            };
            let off = (y * w + x) as usize * 4;
            rgba[off..off + 4].copy_from_slice(&c);
        }
    }
    PatternTile {
        id: "builtin_checker".to_owned(),
        name: "Checkerboard".to_owned(),
        width: w,
        height: h,
        rgba,
        builtin: true,
    }
}

fn make_diagonal_stripes_pattern() -> PatternTile {
    let (w, h) = (32u32, 32u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let band = ((x + y) % 16) < 6;
            let c = if band {
                [48, 56, 72, 255]
            } else {
                [235, 238, 244, 255]
            };
            let off = (y * w + x) as usize * 4;
            rgba[off..off + 4].copy_from_slice(&c);
        }
    }
    PatternTile {
        id: "builtin_stripes".to_owned(),
        name: "Diagonal Stripes".to_owned(),
        width: w,
        height: h,
        rgba,
        builtin: true,
    }
}

fn make_polka_dots_pattern() -> PatternTile {
    let (w, h) = (32u32, 32u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let centers = [(8.0_f32, 8.0_f32), (24.0, 24.0)];
    for y in 0..h {
        for x in 0..w {
            let mut min_d = f32::INFINITY;
            for (cx, cy) in centers {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                min_d = min_d.min(d);
            }
            let t = ((5.2 - min_d) / 1.2).clamp(0.0, 1.0);
            let r = (242.0 + (59.0 - 242.0) * t).round() as u8;
            let g = (244.0 + (130.0 - 244.0) * t).round() as u8;
            let b = (248.0 + (246.0 - 248.0) * t).round() as u8;
            let off = (y * w + x) as usize * 4;
            rgba[off..off + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    PatternTile {
        id: "builtin_dots".to_owned(),
        name: "Polka Dots".to_owned(),
        width: w,
        height: h,
        rgba,
        builtin: true,
    }
}

fn make_blueprint_grid_pattern() -> PatternTile {
    let (w, h) = (32u32, 32u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let major = x == 0 || y == 0;
            let sub = x % 8 == 0 || y % 8 == 0;
            let c = if major {
                [147, 197, 253, 255]
            } else if sub {
                [59, 130, 246, 255]
            } else {
                [30, 58, 138, 255]
            };
            let off = (y * w + x) as usize * 4;
            rgba[off..off + 4].copy_from_slice(&c);
        }
    }
    PatternTile {
        id: "builtin_blueprint".to_owned(),
        name: "Blueprint Grid".to_owned(),
        width: w,
        height: h,
        rgba,
        builtin: true,
    }
}

fn make_crosshatch_pattern() -> PatternTile {
    let (w, h) = (24u32, 24u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let d1 = (x + y) % 8 == 0;
            let d2 = (x + 24 - y) % 8 == 0;
            let c = if d1 || d2 {
                [52, 54, 62, 255]
            } else {
                [244, 241, 234, 255]
            };
            let off = (y * w + x) as usize * 4;
            rgba[off..off + 4].copy_from_slice(&c);
        }
    }
    PatternTile {
        id: "builtin_crosshatch".to_owned(),
        name: "Crosshatch".to_owned(),
        width: w,
        height: h,
        rgba,
        builtin: true,
    }
}

fn make_canvas_weave_pattern() -> PatternTile {
    let (w, h) = (16u32, 16u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let warp = ((x / 2 + y / 4) % 2) == 0;
            let seam = x % 4 == 0 || y % 4 == 0;
            let v = if seam {
                206
            } else if warp {
                232
            } else {
                220
            };
            let off = (y * w + x) as usize * 4;
            rgba[off..off + 4].copy_from_slice(&[
                v,
                v.saturating_sub(4),
                v.saturating_sub(10),
                255,
            ]);
        }
    }
    PatternTile {
        id: "builtin_weave".to_owned(),
        name: "Canvas Weave".to_owned(),
        width: w,
        height: h,
        rgba,
        builtin: true,
    }
}

/// Contents mode for Photoshop-style `Edit -> Fill...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditFillContent {
    Foreground,
    Background,
    Color([u8; 3]),
    ContentAware,
    Pattern,
    Black,
    Gray50,
    White,
}

/// Parameters for `apply_edit_fill_rgba`.
#[derive(Debug, Clone, Copy)]
pub struct EditFillParams {
    pub content: EditFillContent,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub blend_mode: BlendMode,
    pub opacity: f32,
    pub preserve_transparency: bool,
    pub pattern_scale_pct: f32,
    pub pattern_offset_x: i32,
    pub pattern_offset_y: i32,
}

/// Apply Photoshop-style `Edit -> Fill...` (Solid, Pattern, or Content-Aware Inpainting)
/// onto `dst`, returning a lightweight `PixelPatchUndo`.
#[allow(clippy::too_many_arguments)]
pub fn apply_edit_fill_rgba(
    doc_id: u64,
    layer_id: u64,
    dst: &mut [u8],
    doc_w: u32,
    doc_h: u32,
    selection: Option<&SelectionMask>,
    pattern: Option<&PatternTile>,
    params: EditFillParams,
) -> Option<PixelPatchUndo> {
    if doc_w == 0 || doc_h == 0 || dst.len() != (doc_w as usize * doc_h as usize * 4) {
        return None;
    }
    let active_sel = selection.filter(|m| !m.is_empty());
    let rect = if let Some(sel) = active_sel {
        sel.bounds()?
    } else {
        PixelRect {
            x0: 0,
            y0: 0,
            x1: doc_w,
            y1: doc_h,
        }
    };
    if rect.is_empty() {
        return None;
    }

    let opacity = params.opacity.clamp(0.0, 1.0);
    if opacity <= 1e-4 {
        return None;
    }

    if params.content == EditFillContent::ContentAware {
        let sel = active_sel?;
        return apply_content_aware_fill_rgba(
            doc_id,
            layer_id,
            dst,
            doc_w,
            doc_h,
            sel,
            rect,
            params.blend_mode,
            opacity,
            params.preserve_transparency,
        );
    }

    let before = extract_rgba_patch(dst, doc_w, rect);
    let scale = (params.pattern_scale_pct / 100.0).clamp(0.1, 4.0);

    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let sel_a = active_sel.map_or(1.0, |m| m.alpha_at(x, y));
            if sel_a <= 1e-4 {
                continue;
            }
            let (src_rgb, src_a) = match params.content {
                EditFillContent::Foreground => (params.fg_color, 1.0),
                EditFillContent::Background => (params.bg_color, 1.0),
                EditFillContent::Color(rgb) => (rgb, 1.0),
                EditFillContent::Black => ([0, 0, 0], 1.0),
                EditFillContent::Gray50 => ([128, 128, 128], 1.0),
                EditFillContent::White => ([255, 255, 255], 1.0),
                EditFillContent::Pattern => {
                    let pat = pattern?;
                    let tx = (x as i32 - params.pattern_offset_x) as f32 / scale;
                    let ty = (y as i32 - params.pattern_offset_y) as f32 / scale;
                    let px = pat.sample_tiled_bilinear(tx, ty);
                    ([px[0], px[1], px[2]], px[3] as f32 / 255.0)
                }
                EditFillContent::ContentAware => unreachable!(),
            };
            let eff_a = (src_a * opacity * sel_a).clamp(0.0, 1.0);
            if eff_a <= 1e-4 {
                continue;
            }
            let off = (y as usize * doc_w as usize + x as usize) * 4;
            let d = [dst[off], dst[off + 1], dst[off + 2], dst[off + 3]];
            let out = composite_stroke_pixel(
                d,
                src_rgb,
                eff_a,
                params.blend_mode,
                params.preserve_transparency,
                false,
            );
            dst[off..off + 4].copy_from_slice(&out);
        }
    }

    let after = extract_rgba_patch(dst, doc_w, rect);
    if before == after {
        return None;
    }
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect,
        before,
        after,
    })
}

/// Fast multi-pass Content-Aware Inpainting Fill:
/// reconstructs pixels inside `selection` from the surrounding exterior border ring using
/// onion-peel boundary initialization + multi-iteration harmonic diffusion so unwanted objects
/// or blemishes blend seamlessly into their surroundings.
#[allow(clippy::too_many_arguments)]
fn apply_content_aware_fill_rgba(
    doc_id: u64,
    layer_id: u64,
    dst: &mut [u8],
    doc_w: u32,
    doc_h: u32,
    selection: &SelectionMask,
    rect: PixelRect,
    blend_mode: BlendMode,
    opacity: f32,
    preserve_transparency: bool,
) -> Option<PixelPatchUndo> {
    let pad = 6i32;
    let work = PixelRect::from_clamped(
        rect.x0 as i32 - pad,
        rect.y0 as i32 - pad,
        rect.x1 as i32 + pad,
        rect.y1 as i32 + pad,
        doc_w,
        doc_h,
    )?;
    let ww = work.width() as usize;
    let wh = work.height() as usize;
    if ww == 0 || wh == 0 {
        return None;
    }

    // Build working float RGBA buffer and `known` mask (exterior pixels outside selection)
    let mut buf = vec![[0.0f32; 4]; ww * wh];
    let mut known = vec![false; ww * wh];
    let mut is_hole = vec![false; ww * wh];
    let mut any_known = false;
    let mut any_hole = false;

    for ly in 0..wh {
        let py = work.y0 + ly as u32;
        for lx in 0..ww {
            let px = work.x0 + lx as u32;
            let idx = ly * ww + lx;
            let sel_a = selection.alpha_at(px, py);
            if sel_a > 0.25 {
                is_hole[idx] = true;
                any_hole = true;
            } else {
                let off = (py as usize * doc_w as usize + px as usize) * 4;
                buf[idx] = [
                    dst[off] as f32,
                    dst[off + 1] as f32,
                    dst[off + 2] as f32,
                    dst[off + 3] as f32,
                ];
                known[idx] = true;
                any_known = true;
            }
        }
    }
    if !any_hole || !any_known {
        return None;
    }

    // Phase 1: Onion-peel inward initialization from known exterior boundary
    let mut filled = known.clone();
    let max_peel = (ww.max(wh) + 2).min(512);
    let mut next_filled = Vec::new();
    for _ in 0..max_peel {
        next_filled.clear();
        for ly in 0..wh {
            for lx in 0..ww {
                let idx = ly * ww + lx;
                if filled[idx] {
                    continue;
                }
                let mut sum = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for (dy, dx, wt) in [
                    (-1i32, 0i32, 1.0f32),
                    (1, 0, 1.0),
                    (0, -1, 1.0),
                    (0, 1, 1.0),
                    (-1, -1, 0.7),
                    (-1, 1, 0.7),
                    (1, -1, 0.7),
                    (1, 1, 0.7),
                ] {
                    let ny = ly as i32 + dy;
                    let nx = lx as i32 + dx;
                    if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                        let nidx = ny as usize * ww + nx as usize;
                        if filled[nidx] {
                            for c in 0..4 {
                                sum[c] += buf[nidx][c] * wt;
                            }
                            wsum += wt;
                        }
                    }
                }
                if wsum > 0.0 {
                    next_filled.push((
                        idx,
                        [sum[0] / wsum, sum[1] / wsum, sum[2] / wsum, sum[3] / wsum],
                    ));
                }
            }
        }
        if next_filled.is_empty() {
            break;
        }
        for &(idx, val) in &next_filled {
            buf[idx] = val;
            filled[idx] = true;
        }
    }

    // Phase 2: Harmonic Gauss-Seidel relaxation (smooth seamless gradient across the hole)
    let relax_iters = (ww.max(wh) / 2).clamp(16, 80);
    for _ in 0..relax_iters {
        for ly in 1..wh.saturating_sub(1) {
            for lx in 1..ww.saturating_sub(1) {
                let idx = ly * ww + lx;
                if !is_hole[idx] {
                    continue;
                }
                let up = buf[idx - ww];
                let dn = buf[idx + ww];
                let lt = buf[idx - 1];
                let rt = buf[idx + 1];
                for c in 0..4 {
                    buf[idx][c] = 0.25 * (up[c] + dn[c] + lt[c] + rt[c]);
                }
            }
        }
    }

    // Composite reconstructed pixels onto `dst` inside `rect`
    let before = extract_rgba_patch(dst, doc_w, rect);
    for py in rect.y0..rect.y1 {
        let ly = (py - work.y0) as usize;
        for px in rect.x0..rect.x1 {
            let sel_a = selection.alpha_at(px, py);
            if sel_a <= 1e-4 {
                continue;
            }
            let lx = (px - work.x0) as usize;
            let sample = buf[ly * ww + lx];
            let src_rgb = [
                sample[0].round().clamp(0.0, 255.0) as u8,
                sample[1].round().clamp(0.0, 255.0) as u8,
                sample[2].round().clamp(0.0, 255.0) as u8,
            ];
            let src_a = (sample[3] / 255.0).clamp(0.0, 1.0);
            let eff_a = (src_a * opacity * sel_a).clamp(0.0, 1.0);
            if eff_a <= 1e-4 {
                continue;
            }
            let off = (py as usize * doc_w as usize + px as usize) * 4;
            let d = [dst[off], dst[off + 1], dst[off + 2], dst[off + 3]];
            let out =
                composite_stroke_pixel(d, src_rgb, eff_a, blend_mode, preserve_transparency, false);
            dst[off..off + 4].copy_from_slice(&out);
        }
    }

    let after = extract_rgba_patch(dst, doc_w, rect);
    if before == after {
        return None;
    }
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect,
        before,
        after,
    })
}
