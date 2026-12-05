//! Tier 1 Retouch Brush Engines: Clone Stamp (`S`), Blur / Sharpen / Smudge (`Shift+R`),
//! and Dodge / Burn / Sponge (`O`). Pure RGBA8 pixel math with `SelectionMask`, `AlphaLock`,
//! and minimal `PixelPatchUndo` extraction (0% GUI dependencies).

use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Smooth radial brush dab falloff in `[0.0, 1.0]` for normalized distance `d = dist / radius`.
#[inline]
fn round_falloff(dist: f32, radius: f32, hardness: f32) -> f32 {
    if dist >= radius {
        return 0.0;
    }
    let norm = (dist / radius.max(0.5)).clamp(0.0, 1.0);
    let h = hardness.clamp(0.0, 0.999);
    if norm <= h {
        1.0
    } else {
        let t = ((norm - h) / (1.0 - h)).clamp(0.0, 1.0);
        // Smoothstep falloff
        1.0 - (t * t * (3.0 - 2.0 * t))
    }
}

#[inline]
fn union_dirty(cur: &mut Option<PixelRect>, next: PixelRect) {
    if next.is_empty() {
        return;
    }
    *cur = Some(match *cur {
        Some(a) => a.union(next),
        None => next,
    });
}

#[inline]
fn dab_bounds(cx: f32, cy: f32, radius: f32, w: u32, h: u32) -> Option<PixelRect> {
    let x0 = ((cx - radius).floor() as i32).clamp(0, w as i32) as u32;
    let y0 = ((cy - radius).floor() as i32).clamp(0, h as i32) as u32;
    let x1 = ((cx + radius).ceil() as i32).clamp(0, w as i32) as u32;
    let y1 = ((cy + radius).ceil() as i32).clamp(0, h as i32) as u32;
    let r = PixelRect { x0, y0, x1, y1 };
    if r.is_empty() { None } else { Some(r) }
}

// ---------------------------------------------------------------------------
// 1. Clone Stamp Session (`S`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct CloneStampParams {
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub alpha_locked: bool,
    /// Offset from destination coordinate to source coordinate (`src = dst + offset`).
    pub source_offset: [f32; 2],
}

pub struct CloneStampSession {
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    params: CloneStampParams,
    snapshot: Vec<u8>,
    source_buf: Vec<u8>,
    coverage_acc: Vec<f32>,
    dirty: Option<PixelRect>,
    last_pos: (f32, f32),
    carry: f32,
}

impl CloneStampSession {
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        doc_id: u64,
        layer_id: u64,
        width: u32,
        height: u32,
        dst: &mut [u8],
        source_buf: Vec<u8>,
        selection: Option<&SelectionMask>,
        params: CloneStampParams,
        x: f32,
        y: f32,
    ) -> (Self, Option<PixelRect>) {
        let mut sess = Self {
            doc_id,
            layer_id,
            width,
            height,
            params,
            snapshot: dst.to_vec(),
            source_buf,
            coverage_acc: vec![0.0; (width as usize) * (height as usize)],
            dirty: None,
            last_pos: (x, y),
            carry: 0.0,
        };
        let d = sess.stamp_dab(dst, selection, x, y);
        (sess, d)
    }

    pub fn move_to(
        &mut self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        x: f32,
        y: f32,
    ) -> Option<PixelRect> {
        let (lx, ly) = self.last_pos;
        let dx = x - lx;
        let dy = y - ly;
        let dist = dx.hypot(dy);
        if dist < 0.25 {
            return None;
        }
        let step = (self.params.size * 0.15).max(1.0);
        let mut local_dirty: Option<PixelRect> = None;
        let mut traveled = step - self.carry;
        while traveled <= dist {
            let t = (traveled / dist).clamp(0.0, 1.0);
            let px = lx + dx * t;
            let py = ly + dy * t;
            if let Some(r) = self.stamp_dab(dst, selection, px, py) {
                union_dirty(&mut local_dirty, r);
            }
            traveled += step;
        }
        self.carry = (dist - (traveled - step)).max(0.0);
        self.last_pos = (x, y);
        local_dirty
    }

    fn stamp_dab(
        &mut self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        cx: f32,
        cy: f32,
    ) -> Option<PixelRect> {
        let radius = (self.params.size * 0.5).max(0.5);
        let rect = dab_bounds(cx, cy, radius, self.width, self.height)?;
        let w = self.width as usize;
        let h = self.height as i32;
        let wi = self.width as i32;
        let ox = self.params.source_offset[0].round() as i32;
        let oy = self.params.source_offset[1].round() as i32;
        let opacity = self.params.opacity.clamp(0.0, 1.0);

        for y in rect.y0..rect.y1 {
            let sy = y as i32 + oy;
            if sy < 0 || sy >= h {
                continue;
            }
            let dy = (y as f32 + 0.5) - cy;
            for x in rect.x0..rect.x1 {
                let sx = x as i32 + ox;
                if sx < 0 || sx >= wi {
                    continue;
                }
                let dx = (x as f32 + 0.5) - cx;
                let falloff = round_falloff(dx.hypot(dy), radius, self.params.hardness);
                if falloff <= 0.0 {
                    continue;
                }
                let sel_a = selection.map_or(1.0, |m| m.alpha_at(x, y));
                if sel_a <= 0.0 {
                    continue;
                }

                let dst_idx = y as usize * w + x as usize;
                let prev_cov = self.coverage_acc[dst_idx];
                let next_cov = (prev_cov + (1.0 - prev_cov) * falloff).clamp(0.0, 1.0);
                if (next_cov - prev_cov).abs() < 1e-4 {
                    continue;
                }
                self.coverage_acc[dst_idx] = next_cov;

                let eff = (next_cov * opacity * sel_a).clamp(0.0, 1.0);
                let s_off = (sy as usize * w + sx as usize) * 4;
                let d_off = dst_idx * 4;

                let sr = self.source_buf[s_off] as f32 / 255.0;
                let sg = self.source_buf[s_off + 1] as f32 / 255.0;
                let sb = self.source_buf[s_off + 2] as f32 / 255.0;
                let sa = (self.source_buf[s_off + 3] as f32 / 255.0) * eff;

                let dr = self.snapshot[d_off] as f32 / 255.0;
                let dg = self.snapshot[d_off + 1] as f32 / 255.0;
                let db = self.snapshot[d_off + 2] as f32 / 255.0;
                let da = self.snapshot[d_off + 3] as f32 / 255.0;

                if self.params.alpha_locked {
                    if da <= 0.0 {
                        continue;
                    }
                    let out_r = sr * sa + dr * (1.0 - sa);
                    let out_g = sg * sa + dg * (1.0 - sa);
                    let out_b = sb * sa + db * (1.0 - sa);
                    dst[d_off] = (out_r.clamp(0.0, 1.0) * 255.0).round() as u8;
                    dst[d_off + 1] = (out_g.clamp(0.0, 1.0) * 255.0).round() as u8;
                    dst[d_off + 2] = (out_b.clamp(0.0, 1.0) * 255.0).round() as u8;
                    dst[d_off + 3] = self.snapshot[d_off + 3];
                } else {
                    let out_a = sa + da * (1.0 - sa);
                    if out_a <= 1e-5 {
                        dst[d_off..d_off + 4].copy_from_slice(&[0, 0, 0, 0]);
                    } else {
                        let out_r = (sr * sa + dr * da * (1.0 - sa)) / out_a;
                        let out_g = (sg * sa + dg * da * (1.0 - sa)) / out_a;
                        let out_b = (sb * sa + db * da * (1.0 - sa)) / out_a;
                        dst[d_off] = (out_r.clamp(0.0, 1.0) * 255.0).round() as u8;
                        dst[d_off + 1] = (out_g.clamp(0.0, 1.0) * 255.0).round() as u8;
                        dst[d_off + 2] = (out_b.clamp(0.0, 1.0) * 255.0).round() as u8;
                        dst[d_off + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                }
            }
        }
        union_dirty(&mut self.dirty, rect);
        Some(rect)
    }

    pub fn finish(self, dst: &[u8]) -> Option<PixelPatchUndo> {
        let rect = self.dirty?;
        let before = extract_rgba_patch(&self.snapshot, self.width, rect);
        let after = extract_rgba_patch(dst, self.width, rect);
        if before == after {
            return None;
        }
        Some(PixelPatchUndo {
            doc_id: self.doc_id,
            layer_id: self.layer_id,
            rect,
            before,
            after,
        })
    }
}

// ---------------------------------------------------------------------------
// 2. Blur / Sharpen / Smudge Brush Session (`Shift+R`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlurBrushMode {
    #[default]
    Blur,
    Sharpen,
    Smudge,
}

#[derive(Debug, Clone, Copy)]
pub struct BlurBrushParams {
    pub mode: BlurBrushMode,
    pub size: f32,
    pub hardness: f32,
    pub strength: f32,
    pub alpha_locked: bool,
}

pub struct BlurBrushSession {
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    params: BlurBrushParams,
    snapshot: Vec<u8>,
    dirty: Option<PixelRect>,
    last_pos: (f32, f32),
    carry: f32,
    /// Carried RGBA stamp for `BlurBrushMode::Smudge`.
    smudge_stamp: Vec<f32>,
    smudge_side: usize,
}

impl BlurBrushSession {
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        doc_id: u64,
        layer_id: u64,
        width: u32,
        height: u32,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        params: BlurBrushParams,
        x: f32,
        y: f32,
    ) -> (Self, Option<PixelRect>) {
        let radius = (params.size * 0.5).max(1.0);
        let smudge_side = ((radius.ceil() as usize) * 2 + 1).clamp(3, 257);
        let mut sess = Self {
            doc_id,
            layer_id,
            width,
            height,
            params,
            snapshot: dst.to_vec(),
            dirty: None,
            last_pos: (x, y),
            carry: 0.0,
            smudge_stamp: Vec::new(),
            smudge_side,
        };
        if params.mode == BlurBrushMode::Smudge {
            sess.pickup_smudge(dst, x, y);
            (sess, None)
        } else {
            let d = sess.stamp_dab(dst, selection, x, y);
            (sess, d)
        }
    }

    pub fn move_to(
        &mut self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        x: f32,
        y: f32,
    ) -> Option<PixelRect> {
        let (lx, ly) = self.last_pos;
        let dx = x - lx;
        let dy = y - ly;
        let dist = dx.hypot(dy);
        if dist < 0.25 {
            return None;
        }
        let step = (self.params.size * 0.18).max(1.0);
        let mut local_dirty: Option<PixelRect> = None;
        let mut traveled = step - self.carry;
        while traveled <= dist {
            let t = (traveled / dist).clamp(0.0, 1.0);
            let px = lx + dx * t;
            let py = ly + dy * t;
            if let Some(r) = self.stamp_dab(dst, selection, px, py) {
                union_dirty(&mut local_dirty, r);
            }
            traveled += step;
        }
        self.carry = (dist - (traveled - step)).max(0.0);
        self.last_pos = (x, y);
        local_dirty
    }

    fn pickup_smudge(&mut self, dst: &[u8], cx: f32, cy: f32) {
        let side = self.smudge_side;
        let half = (side / 2) as i32;
        self.smudge_stamp.resize(side * side * 4, 0.0);
        let w = self.width as i32;
        let h = self.height as i32;
        let icx = cx.floor() as i32;
        let icy = cy.floor() as i32;
        for ly in 0..side {
            let sy = (icy + ly as i32 - half).clamp(0, h - 1) as usize;
            for lx in 0..side {
                let sx = (icx + lx as i32 - half).clamp(0, w - 1) as usize;
                let s_off = (sy * self.width as usize + sx) * 4;
                let t_off = (ly * side + lx) * 4;
                let a = dst[s_off + 3] as f32 / 255.0;
                // Store premultiplied RGBA so smudging across transparent edges never leaves dark fringe
                self.smudge_stamp[t_off] = (dst[s_off] as f32 / 255.0) * a;
                self.smudge_stamp[t_off + 1] = (dst[s_off + 1] as f32 / 255.0) * a;
                self.smudge_stamp[t_off + 2] = (dst[s_off + 2] as f32 / 255.0) * a;
                self.smudge_stamp[t_off + 3] = a;
            }
        }
    }

    fn stamp_dab(
        &mut self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        cx: f32,
        cy: f32,
    ) -> Option<PixelRect> {
        let radius = (self.params.size * 0.5).max(1.0);
        let rect = dab_bounds(cx, cy, radius, self.width, self.height)?;
        let strength = self.params.strength.clamp(0.01, 1.0);
        let w = self.width as usize;

        match self.params.mode {
            BlurBrushMode::Blur | BlurBrushMode::Sharpen => {
                // Read from a small local copy of the dab neighborhood (+1px border)
                let pad = if self.params.size >= 40.0 { 2i32 } else { 1i32 };
                let rw = (rect.x1 - rect.x0) as usize;
                let rh = (rect.y1 - rect.y0) as usize;
                let mut out_patch = vec![0u8; rw * rh * 4];
                let wi = self.width as i32;
                let hi = self.height as i32;

                for y in rect.y0..rect.y1 {
                    let dy = (y as f32 + 0.5) - cy;
                    for x in rect.x0..rect.x1 {
                        let d_off = (y as usize * w + x as usize) * 4;
                        let p_off = ((y - rect.y0) as usize * rw + (x - rect.x0) as usize) * 4;
                        out_patch[p_off..p_off + 4].copy_from_slice(&dst[d_off..d_off + 4]);

                        let dx = (x as f32 + 0.5) - cx;
                        let falloff = round_falloff(dx.hypot(dy), radius, self.params.hardness);
                        if falloff <= 0.0 {
                            continue;
                        }
                        let sel_a = selection.map_or(1.0, |m| m.alpha_at(x, y));
                        if sel_a <= 0.0 {
                            continue;
                        }

                        // Premultiplied box average over [-pad, +pad]
                        let mut sum_r = 0.0f32;
                        let mut sum_g = 0.0f32;
                        let mut sum_b = 0.0f32;
                        let mut sum_a = 0.0f32;
                        let mut cnt = 0.0f32;
                        for ky in -pad..=pad {
                            let sy = (y as i32 + ky).clamp(0, hi - 1) as usize;
                            for kx in -pad..=pad {
                                let sx = (x as i32 + kx).clamp(0, wi - 1) as usize;
                                let s_off = (sy * w + sx) * 4;
                                let a = dst[s_off + 3] as f32 / 255.0;
                                sum_r += (dst[s_off] as f32 / 255.0) * a;
                                sum_g += (dst[s_off + 1] as f32 / 255.0) * a;
                                sum_b += (dst[s_off + 2] as f32 / 255.0) * a;
                                sum_a += a;
                                cnt += 1.0;
                            }
                        }
                        let avg_a = sum_a / cnt;
                        let (avg_r, avg_g, avg_b) = if avg_a > 1e-5 {
                            (
                                (sum_r / cnt) / avg_a,
                                (sum_g / cnt) / avg_a,
                                (sum_b / cnt) / avg_a,
                            )
                        } else {
                            (0.0, 0.0, 0.0)
                        };

                        let orig_r = dst[d_off] as f32 / 255.0;
                        let orig_g = dst[d_off + 1] as f32 / 255.0;
                        let orig_b = dst[d_off + 2] as f32 / 255.0;
                        let orig_a = dst[d_off + 3] as f32 / 255.0;

                        let amt = (falloff * strength * sel_a).clamp(0.0, 1.0);
                        let (nr, ng, nb, na) = if self.params.mode == BlurBrushMode::Blur {
                            let na = if self.params.alpha_locked {
                                orig_a
                            } else {
                                orig_a + (avg_a - orig_a) * amt
                            };
                            (
                                orig_r + (avg_r - orig_r) * amt,
                                orig_g + (avg_g - orig_g) * amt,
                                orig_b + (avg_b - orig_b) * amt,
                                na,
                            )
                        } else {
                            // Unsharp mask local sharpen
                            let k = amt * 1.35;
                            (
                                orig_r + (orig_r - avg_r) * k,
                                orig_g + (orig_g - avg_g) * k,
                                orig_b + (orig_b - avg_b) * k,
                                orig_a,
                            )
                        };

                        out_patch[p_off] = (nr.clamp(0.0, 1.0) * 255.0).round() as u8;
                        out_patch[p_off + 1] = (ng.clamp(0.0, 1.0) * 255.0).round() as u8;
                        out_patch[p_off + 2] = (nb.clamp(0.0, 1.0) * 255.0).round() as u8;
                        out_patch[p_off + 3] = (na.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                }

                for y in rect.y0..rect.y1 {
                    let row_dst = (y as usize * w + rect.x0 as usize) * 4;
                    let row_src = ((y - rect.y0) as usize * rw) * 4;
                    dst[row_dst..row_dst + rw * 4]
                        .copy_from_slice(&out_patch[row_src..row_src + rw * 4]);
                }
            }
            BlurBrushMode::Smudge => {
                let side = self.smudge_side;
                let half = (side / 2) as i32;
                let icx = cx.floor() as i32;
                let icy = cy.floor() as i32;
                let carry_rate = (strength * 0.85).clamp(0.05, 0.95);

                for y in rect.y0..rect.y1 {
                    let ly = y as i32 - icy + half;
                    if ly < 0 || ly >= side as i32 {
                        continue;
                    }
                    let dy = (y as f32 + 0.5) - cy;
                    for x in rect.x0..rect.x1 {
                        let lx = x as i32 - icx + half;
                        if lx < 0 || lx >= side as i32 {
                            continue;
                        }
                        let dx = (x as f32 + 0.5) - cx;
                        let falloff = round_falloff(dx.hypot(dy), radius, self.params.hardness);
                        if falloff <= 0.0 {
                            continue;
                        }
                        let sel_a = selection.map_or(1.0, |m| m.alpha_at(x, y));
                        if sel_a <= 0.0 {
                            continue;
                        }

                        let d_off = (y as usize * w + x as usize) * 4;
                        let t_off = (ly as usize * side + lx as usize) * 4;

                        let da = dst[d_off + 3] as f32 / 255.0;
                        let dp_r = (dst[d_off] as f32 / 255.0) * da;
                        let dp_g = (dst[d_off + 1] as f32 / 255.0) * da;
                        let dp_b = (dst[d_off + 2] as f32 / 255.0) * da;

                        let sp_r = self.smudge_stamp[t_off];
                        let sp_g = self.smudge_stamp[t_off + 1];
                        let sp_b = self.smudge_stamp[t_off + 2];
                        let sp_a = self.smudge_stamp[t_off + 3];

                        let amt = (falloff * strength * sel_a).clamp(0.0, 1.0);
                        let out_pr = dp_r + (sp_r - dp_r) * amt;
                        let out_pg = dp_g + (sp_g - dp_g) * amt;
                        let out_pb = dp_b + (sp_b - dp_b) * amt;
                        let out_a = if self.params.alpha_locked {
                            da
                        } else {
                            dp_a_lerp(da, sp_a, amt)
                        };

                        if out_a > 1e-5 {
                            dst[d_off] = ((out_pr / out_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                            dst[d_off + 1] =
                                ((out_pg / out_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                            dst[d_off + 2] =
                                ((out_pb / out_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                            dst[d_off + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
                        } else {
                            dst[d_off..d_off + 4].copy_from_slice(&[0, 0, 0, 0]);
                        }

                        // Refresh smudge stamp with current canvas pixel
                        self.smudge_stamp[t_off] = sp_r * carry_rate + dp_r * (1.0 - carry_rate);
                        self.smudge_stamp[t_off + 1] =
                            sp_g * carry_rate + dp_g * (1.0 - carry_rate);
                        self.smudge_stamp[t_off + 2] =
                            sp_b * carry_rate + dp_b * (1.0 - carry_rate);
                        self.smudge_stamp[t_off + 3] = sp_a * carry_rate + da * (1.0 - carry_rate);
                    }
                }
            }
        }

        union_dirty(&mut self.dirty, rect);
        Some(rect)
    }

    pub fn finish(self, dst: &[u8]) -> Option<PixelPatchUndo> {
        let rect = self.dirty?;
        let before = extract_rgba_patch(&self.snapshot, self.width, rect);
        let after = extract_rgba_patch(dst, self.width, rect);
        if before == after {
            return None;
        }
        Some(PixelPatchUndo {
            doc_id: self.doc_id,
            layer_id: self.layer_id,
            rect,
            before,
            after,
        })
    }
}

#[inline]
fn dp_a_lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// ---------------------------------------------------------------------------
// 3. Dodge / Burn / Sponge Session (`O`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DodgeBurnMode {
    #[default]
    Dodge,
    Burn,
    SpongeSaturate,
    SpongeDesaturate,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToneRange {
    Shadows,
    #[default]
    Midtones,
    Highlights,
}

#[derive(Debug, Clone, Copy)]
pub struct DodgeBurnParams {
    pub mode: DodgeBurnMode,
    pub range: ToneRange,
    pub size: f32,
    pub hardness: f32,
    pub exposure: f32,
}

pub struct DodgeBurnSession {
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    params: DodgeBurnParams,
    snapshot: Vec<u8>,
    coverage_acc: Vec<f32>,
    dirty: Option<PixelRect>,
    last_pos: (f32, f32),
    carry: f32,
}

impl DodgeBurnSession {
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        doc_id: u64,
        layer_id: u64,
        width: u32,
        height: u32,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        params: DodgeBurnParams,
        x: f32,
        y: f32,
    ) -> (Self, Option<PixelRect>) {
        let mut sess = Self {
            doc_id,
            layer_id,
            width,
            height,
            params,
            snapshot: dst.to_vec(),
            coverage_acc: vec![0.0; (width as usize) * (height as usize)],
            dirty: None,
            last_pos: (x, y),
            carry: 0.0,
        };
        let d = sess.stamp_dab(dst, selection, x, y);
        (sess, d)
    }

    pub fn move_to(
        &mut self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        x: f32,
        y: f32,
    ) -> Option<PixelRect> {
        let (lx, ly) = self.last_pos;
        let dx = x - lx;
        let dy = y - ly;
        let dist = dx.hypot(dy);
        if dist < 0.25 {
            return None;
        }
        let step = (self.params.size * 0.15).max(1.0);
        let mut local_dirty: Option<PixelRect> = None;
        let mut traveled = step - self.carry;
        while traveled <= dist {
            let t = (traveled / dist).clamp(0.0, 1.0);
            let px = lx + dx * t;
            let py = ly + dy * t;
            if let Some(r) = self.stamp_dab(dst, selection, px, py) {
                union_dirty(&mut local_dirty, r);
            }
            traveled += step;
        }
        self.carry = (dist - (traveled - step)).max(0.0);
        self.last_pos = (x, y);
        local_dirty
    }

    fn stamp_dab(
        &mut self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
        cx: f32,
        cy: f32,
    ) -> Option<PixelRect> {
        let radius = (self.params.size * 0.5).max(0.5);
        let rect = dab_bounds(cx, cy, radius, self.width, self.height)?;
        let w = self.width as usize;
        let exposure = self.params.exposure.clamp(0.01, 1.0);

        for y in rect.y0..rect.y1 {
            let dy = (y as f32 + 0.5) - cy;
            for x in rect.x0..rect.x1 {
                let dx = (x as f32 + 0.5) - cx;
                let falloff = round_falloff(dx.hypot(dy), radius, self.params.hardness);
                if falloff <= 0.0 {
                    continue;
                }
                let sel_a = selection.map_or(1.0, |m| m.alpha_at(x, y));
                if sel_a <= 0.0 {
                    continue;
                }

                let idx = y as usize * w + x as usize;
                let d_off = idx * 4;
                if self.snapshot[d_off + 3] == 0 {
                    continue;
                }

                let prev_cov = self.coverage_acc[idx];
                let next_cov = (prev_cov + (1.0 - prev_cov) * falloff).clamp(0.0, 1.0);
                if (next_cov - prev_cov).abs() < 1e-4 {
                    continue;
                }
                self.coverage_acc[idx] = next_cov;

                let r = self.snapshot[d_off] as f32 / 255.0;
                let g = self.snapshot[d_off + 1] as f32 / 255.0;
                let b = self.snapshot[d_off + 2] as f32 / 255.0;
                let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);

                let range_weight = match self.params.range {
                    ToneRange::Shadows => (1.0 - luma).powi(2).max(0.15),
                    ToneRange::Midtones => (4.0 * luma * (1.0 - luma)).max(0.25),
                    ToneRange::Highlights => luma.powi(2).max(0.15),
                };

                let amt = (next_cov * exposure * range_weight * sel_a).clamp(0.0, 1.0);
                let (nr, ng, nb) = match self.params.mode {
                    DodgeBurnMode::Dodge => (
                        r + (1.0 - r) * amt,
                        g + (1.0 - g) * amt,
                        b + (1.0 - b) * amt,
                    ),
                    DodgeBurnMode::Burn => (r * (1.0 - amt), g * (1.0 - amt), b * (1.0 - amt)),
                    DodgeBurnMode::SpongeSaturate => {
                        let k = 1.0 + amt * 1.25;
                        (
                            luma + (r - luma) * k,
                            luma + (g - luma) * k,
                            luma + (b - luma) * k,
                        )
                    }
                    DodgeBurnMode::SpongeDesaturate => {
                        let k = 1.0 - amt;
                        (
                            luma + (r - luma) * k,
                            luma + (g - luma) * k,
                            luma + (b - luma) * k,
                        )
                    }
                };

                dst[d_off] = (nr.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[d_off + 1] = (ng.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[d_off + 2] = (nb.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[d_off + 3] = self.snapshot[d_off + 3];
            }
        }
        union_dirty(&mut self.dirty, rect);
        Some(rect)
    }

    pub fn finish(self, dst: &[u8]) -> Option<PixelPatchUndo> {
        let rect = self.dirty?;
        let before = extract_rgba_patch(&self.snapshot, self.width, rect);
        let after = extract_rgba_patch(dst, self.width, rect);
        if before == after {
            return None;
        }
        Some(PixelPatchUndo {
            doc_id: self.doc_id,
            layer_id: self.layer_id,
            rect,
            before,
            after,
        })
    }
}
