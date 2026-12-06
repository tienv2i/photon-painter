//! Pure Tier 1 `Transform Each & Clone` engine (CorelDRAW progressive `Copies = N` + Illustrator
//! `Transform Each` per-object origin, deterministic `Random`, and raster stamping).

use crate::engine::selection::SelectionMask;
use crate::engine::surface::PixelRect;
use crate::engine::transform::{non_transparent_bounds, source_over_rgba};
use crate::engine::vector::{
    VectorShapeItem, combined_vector_bounds, rotate_vector_item, scale_vector_item,
    translate_vector_item,
};

/// Parameters for `Transform Each & Clone` (both Vector items and Raster layers/selections).
#[derive(Debug, Clone, PartialEq)]
pub struct TransformEachParams {
    pub scale_x_pct: f32,
    pub scale_y_pct: f32,
    pub aspect_lock: bool,
    pub move_x: f32,
    pub move_y: f32,
    pub angle_deg: f32,
    pub skew_x_deg: f32,
    pub skew_y_deg: f32,
    pub reflect_x: bool,
    pub reflect_y: bool,
    /// Normalized anchor `(0.0..=1.0, 0.0..=1.0)` inside each object's (or shared) bounding box.
    pub anchor: (f32, f32),
    /// When `true`, each selected object transforms around its own anchor; when `false`, around
    /// the shared selection bounding box anchor.
    pub per_object_origin: bool,
    /// `0` = transform in-place; `1..=100` = keep originals and append `N` progressive clones `T^1..T^N`.
    pub copies: u32,
    /// Randomize scale/move/rotate/skew deterministically per object & copy within the configured bounds.
    pub random: bool,
    pub random_seed: u64,
    /// Scale vector `stroke_width` proportionally with average scale factor.
    pub scale_stroke: bool,
}

impl Default for TransformEachParams {
    fn default() -> Self {
        Self {
            scale_x_pct: 100.0,
            scale_y_pct: 100.0,
            aspect_lock: true,
            move_x: 0.0,
            move_y: 0.0,
            angle_deg: 0.0,
            skew_x_deg: 0.0,
            skew_y_deg: 0.0,
            reflect_x: false,
            reflect_y: false,
            anchor: (0.5, 0.5),
            per_object_origin: true,
            copies: 0,
            random: false,
            random_seed: 1,
            scale_stroke: true,
        }
    }
}

impl TransformEachParams {
    pub fn is_identity(&self) -> bool {
        self.copies == 0
            && (self.scale_x_pct - 100.0).abs() < 1e-3
            && (self.scale_y_pct - 100.0).abs() < 1e-3
            && self.move_x.abs() < 1e-3
            && self.move_y.abs() < 1e-3
            && self.angle_deg.abs() < 1e-3
            && self.skew_x_deg.abs() < 1e-3
            && self.skew_y_deg.abs() < 1e-3
            && !self.reflect_x
            && !self.reflect_y
    }
}

/// Deterministic SplitMix64 PRNG for reproducible `Random` variations.
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }

    fn next_u64(&mut self) -> u64 {
        let mut z = self.0;
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform float in `0.0..=1.0`.
    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    /// Interpolate between `identity` and `target` using a random factor in `0.0..=1.0`.
    fn vary(&mut self, identity: f32, target: f32) -> f32 {
        identity + (target - identity) * self.next_f32()
    }
}

/// 2×3 affine matrix `[a, b, c, d, tx, ty]` mapping `(x, y)` to `(a*x + c*y + tx, b*x + d*y + ty)`.
#[derive(Debug, Clone, Copy)]
struct Affine2D {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    tx: f32,
    ty: f32,
}

impl Affine2D {
    #[allow(clippy::too_many_arguments)]
    fn from_step(
        pivot: [f32; 2],
        sx: f32,
        sy: f32,
        skew_x_rad: f32,
        skew_y_rad: f32,
        angle_rad: f32,
        dx: f32,
        dy: f32,
    ) -> Self {
        let (sin_a, cos_a) = angle_rad.sin_cos();
        let tx_k = skew_x_rad.tan();
        let ty_k = skew_y_rad.tan();
        // M = R * Skew * Scale
        // Skew * Scale = [[sx, sy * tx_k], [sx * ty_k, sy]]
        let m00 = sx;
        let m01 = sy * tx_k;
        let m10 = sx * ty_k;
        let m11 = sy;
        let a = cos_a * m00 - sin_a * m10;
        let b = sin_a * m00 + cos_a * m10;
        let c = cos_a * m01 - sin_a * m11;
        let d = sin_a * m01 + cos_a * m11;
        let tx = pivot[0] + dx - (a * pivot[0] + c * pivot[1]);
        let ty = pivot[1] + dy - (b * pivot[0] + d * pivot[1]);
        Self { a, b, c, d, tx, ty }
    }

    #[inline]
    fn apply(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.a * p[0] + self.c * p[1] + self.tx,
            self.b * p[0] + self.d * p[1] + self.ty,
        ]
    }

    fn inverse(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-6 {
            return None;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        let tx = -(a * self.tx + c * self.ty);
        let ty = -(b * self.tx + d * self.ty);
        Some(Self { a, b, c, d, tx, ty })
    }
}

fn anchor_in_bounds(bounds: [f32; 4], anchor: (f32, f32)) -> [f32; 2] {
    [
        bounds[0] + (bounds[2] - bounds[0]) * anchor.0.clamp(0.0, 1.0),
        bounds[1] + (bounds[3] - bounds[1]) * anchor.1.clamp(0.0, 1.0),
    ]
}

#[allow(clippy::too_many_arguments)]
fn apply_step_to_vector_item(
    item: &mut VectorShapeItem,
    pivot: [f32; 2],
    sx: f32,
    sy: f32,
    skew_x_deg: f32,
    skew_y_deg: f32,
    angle_deg: f32,
    dx: f32,
    dy: f32,
    scale_stroke: bool,
) {
    let has_skew = skew_x_deg.abs() > 1e-4 || skew_y_deg.abs() > 1e-4;
    let avg_scale = (sx.abs() + sy.abs()) * 0.5;
    if scale_stroke && item.stroke.is_some() && avg_scale > 1e-4 {
        item.stroke_width = (item.stroke_width * avg_scale).clamp(0.25, 256.0);
    }

    if !has_skew && item.is_text() {
        scale_vector_item(item, pivot, sx, sy);
        if angle_deg.abs() > 1e-4 {
            rotate_vector_item(item, pivot, angle_deg.to_radians());
        }
        if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
            translate_vector_item(item, dx, dy);
        }
        return;
    }

    if !has_skew && sx > 0.0 && sy > 0.0 {
        scale_vector_item(item, pivot, sx, sy);
        if angle_deg.abs() > 1e-4 {
            rotate_vector_item(item, pivot, angle_deg.to_radians());
        }
        if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
            translate_vector_item(item, dx, dy);
        }
        return;
    }

    // General affine (includes skew or negative reflection)
    let m = Affine2D::from_step(
        pivot,
        sx,
        sy,
        skew_x_deg.clamp(-80.0, 80.0).to_radians(),
        skew_y_deg.clamp(-80.0, 80.0).to_radians(),
        angle_deg.to_radians(),
        dx,
        dy,
    );
    item.live_shape = None;
    item.angle_rad += angle_deg.to_radians();
    for node in &mut item.nodes {
        node.pos = m.apply(node.pos);
        node.handle_in = m.apply(node.handle_in);
        node.handle_out = m.apply(node.handle_out);
    }
}

/// Apply `Transform Each & Clone` to selected vector items on a Vector Layer.
///
/// - When `params.copies == 0`: transforms selected editable items in-place.
/// - When `params.copies > 0`: keeps originals untouched and appends `N` progressive clones
///   `T^1 .. T^N` (with deterministic per-object/copy variation when `params.random` is enabled).
///
/// Returns `(resulting_items, resulting_selected_ids)`.
pub fn apply_transform_each_vector(
    items: &[VectorShapeItem],
    selected_ids: &[u64],
    params: &TransformEachParams,
    mut alloc_id: impl FnMut() -> u64,
) -> (Vec<VectorShapeItem>, Vec<u64>) {
    let target_ids: Vec<u64> = if selected_ids.is_empty() {
        items
            .iter()
            .filter(|it| it.is_editable())
            .map(|it| it.id)
            .collect()
    } else {
        selected_ids.to_vec()
    };
    if target_ids.is_empty() {
        return (items.to_vec(), selected_ids.to_vec());
    }

    let shared_bounds = combined_vector_bounds(items, &target_ids);
    let copies = params.copies.min(100);
    let base_sx =
        (params.scale_x_pct.clamp(1.0, 1000.0) / 100.0) * if params.reflect_x { -1.0 } else { 1.0 };
    let base_sy =
        (params.scale_y_pct.clamp(1.0, 1000.0) / 100.0) * if params.reflect_y { -1.0 } else { 1.0 };

    let mut out = items.to_vec();
    let mut new_selected = Vec::new();

    if copies == 0 {
        for item in &mut out {
            if !item.is_editable() || !target_ids.contains(&item.id) {
                continue;
            }
            let pivot = if params.per_object_origin {
                item.bounds()
                    .or(shared_bounds)
                    .map_or([0.0, 0.0], |b| anchor_in_bounds(b, params.anchor))
            } else {
                shared_bounds.map_or([0.0, 0.0], |b| anchor_in_bounds(b, params.anchor))
            };
            let (sx, sy, skx, sky, ang, dx, dy) = if params.random {
                let mut rng = SplitMix64::new(
                    params.random_seed ^ item.id.wrapping_mul(0x9E37_79B9_7F4A_7C15),
                );
                let rsx = rng.vary(1.0, base_sx);
                let rsy = if params.aspect_lock {
                    rsx * if params.reflect_y ^ params.reflect_x {
                        -1.0
                    } else {
                        1.0
                    }
                } else {
                    rng.vary(1.0, base_sy)
                };
                (
                    rsx,
                    rsy,
                    rng.vary(0.0, params.skew_x_deg),
                    rng.vary(0.0, params.skew_y_deg),
                    rng.vary(0.0, params.angle_deg),
                    rng.vary(0.0, params.move_x),
                    rng.vary(0.0, params.move_y),
                )
            } else {
                (
                    base_sx,
                    base_sy,
                    params.skew_x_deg,
                    params.skew_y_deg,
                    params.angle_deg,
                    params.move_x,
                    params.move_y,
                )
            };
            apply_step_to_vector_item(
                item,
                pivot,
                sx,
                sy,
                skx,
                sky,
                ang,
                dx,
                dy,
                params.scale_stroke,
            );
            new_selected.push(item.id);
        }
        return (out, new_selected);
    }

    // Progressive cloning: T^1 .. T^N appended after originals
    let source_items: Vec<VectorShapeItem> = items
        .iter()
        .filter(|it| it.is_editable() && target_ids.contains(&it.id))
        .cloned()
        .collect();

    for src in &source_items {
        let mut current = src.clone();
        let orig_pivot = if params.per_object_origin {
            src.bounds()
                .or(shared_bounds)
                .map_or([0.0, 0.0], |b| anchor_in_bounds(b, params.anchor))
        } else {
            shared_bounds.map_or([0.0, 0.0], |b| anchor_in_bounds(b, params.anchor))
        };
        for copy_idx in 1..=copies {
            let mut next = current.clone();
            let new_id = alloc_id();
            next.id = new_id;
            next.name = format!("{} copy {}", src.display_name(), copy_idx);
            let step_pivot = if params.per_object_origin {
                next.bounds()
                    .map_or(orig_pivot, |b| anchor_in_bounds(b, params.anchor))
            } else {
                orig_pivot
            };
            let (sx, sy, skx, sky, ang, dx, dy) = if params.random {
                let mut rng = SplitMix64::new(
                    params.random_seed
                        ^ src.id.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ (copy_idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9),
                );
                let rsx = rng.vary(1.0, base_sx);
                let rsy = if params.aspect_lock {
                    rsx * if params.reflect_y ^ params.reflect_x {
                        -1.0
                    } else {
                        1.0
                    }
                } else {
                    rng.vary(1.0, base_sy)
                };
                (
                    rsx,
                    rsy,
                    rng.vary(0.0, params.skew_x_deg),
                    rng.vary(0.0, params.skew_y_deg),
                    rng.vary(0.0, params.angle_deg),
                    rng.vary(0.0, params.move_x),
                    rng.vary(0.0, params.move_y),
                )
            } else {
                (
                    base_sx,
                    base_sy,
                    params.skew_x_deg,
                    params.skew_y_deg,
                    params.angle_deg,
                    params.move_x,
                    params.move_y,
                )
            };
            apply_step_to_vector_item(
                &mut next,
                step_pivot,
                sx,
                sy,
                skx,
                sky,
                ang,
                dx,
                dy,
                params.scale_stroke,
            );
            current = next.clone();
            out.push(next);
            if copy_idx == copies {
                new_selected.push(new_id);
            }
        }
    }

    (out, new_selected)
}

#[inline]
fn sample_bilinear_rgba(patch: &[u8], pw: u32, ph: u32, sx: f32, sy: f32) -> [u8; 4] {
    if pw == 0 || ph == 0 {
        return [0, 0, 0, 0];
    }
    let fx = sx - 0.5;
    let fy = sy - 0.5;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let w = pw as usize;
    let load = |x: i32, y: i32| -> [f32; 4] {
        let ix = x.clamp(0, pw as i32 - 1) as usize;
        let iy = y.clamp(0, ph as i32 - 1) as usize;
        let off = (iy * w + ix) * 4;
        let a = patch[off + 3] as f32 / 255.0;
        [
            patch[off] as f32 / 255.0 * a,
            patch[off + 1] as f32 / 255.0 * a,
            patch[off + 2] as f32 / 255.0 * a,
            a,
        ]
    };
    let p00 = load(x0, y0);
    let p10 = load(x0 + 1, y0);
    let p01 = load(x0, y0 + 1);
    let p11 = load(x0 + 1, y0 + 1);
    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;
    let a = (p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11).clamp(0.0, 1.0);
    if a <= 1e-5 {
        return [0, 0, 0, 0];
    }
    let inv_a = 1.0 / a;
    [
        ((p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11) * inv_a * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8,
        ((p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11) * inv_a * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8,
        ((p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11) * inv_a * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8,
        (a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Apply `Transform Each & Clone` to a Raster layer (or its active selection), supporting both
/// in-place transform (`copies == 0`) and progressive stamping (`copies = 1..=100`).
///
/// Returns `Some((new_rgba, dirty_rect))` when pixels were updated.
pub fn apply_transform_each_raster(
    src_rgba: &[u8],
    width: u32,
    height: u32,
    selection: Option<&SelectionMask>,
    params: &TransformEachParams,
) -> Option<(Vec<u8>, PixelRect)> {
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if src_rgba.len() < expected || width == 0 || height == 0 {
        return None;
    }
    let active_sel = selection.filter(|s| !s.is_empty());
    let base_rect = if let Some(sel) = active_sel {
        sel.bounds()?
    } else {
        non_transparent_bounds(src_rgba, width, height)?
    };
    let pw = base_rect.width();
    let ph = base_rect.height();
    if pw == 0 || ph == 0 {
        return None;
    }

    let cw = width as usize;
    let mut patch = vec![0u8; (pw as usize) * (ph as usize) * 4];
    let mut dst = src_rgba[..expected].to_vec();
    let copies = params.copies.min(100);

    for ly in 0..ph {
        let sy = (base_rect.y0 + ly) as usize;
        for lx in 0..pw {
            let sx = (base_rect.x0 + lx) as usize;
            let idx = sy * cw + sx;
            let off = idx * 4;
            let mut px = [
                src_rgba[off],
                src_rgba[off + 1],
                src_rgba[off + 2],
                src_rgba[off + 3],
            ];
            if let Some(sel) = active_sel {
                let m = sel.raw_mask().get(idx).copied().unwrap_or(0);
                if m == 0 {
                    continue;
                }
                px[3] = ((px[3] as u16 * m as u16 + 127) / 255) as u8;
                if copies == 0 {
                    let keep = 255 - m;
                    dst[off + 3] = ((dst[off + 3] as u16 * keep as u16 + 127) / 255) as u8;
                    if dst[off + 3] == 0 {
                        dst[off..off + 4].fill(0);
                    }
                }
            } else if copies == 0 {
                dst[off..off + 4].fill(0);
            }
            let poff = ((ly as usize) * (pw as usize) + (lx as usize)) * 4;
            patch[poff..poff + 4].copy_from_slice(&px);
        }
    }

    let bounds_f = [
        base_rect.x0 as f32,
        base_rect.y0 as f32,
        base_rect.x1 as f32,
        base_rect.y1 as f32,
    ];
    let pivot = anchor_in_bounds(bounds_f, params.anchor);
    let base_sx =
        (params.scale_x_pct.clamp(1.0, 1000.0) / 100.0) * if params.reflect_x { -1.0 } else { 1.0 };
    let base_sy =
        (params.scale_y_pct.clamp(1.0, 1000.0) / 100.0) * if params.reflect_y { -1.0 } else { 1.0 };

    let total_steps = copies.max(1);
    let mut dirty = base_rect;

    for step in 1..=total_steps {
        let t = step as f32;
        let (sx, sy, skx, sky, ang, dx, dy) = if params.random {
            let mut rng = SplitMix64::new(
                params.random_seed ^ (step as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9),
            );
            let rsx = rng.vary(1.0, base_sx.powf(t));
            let rsy = if params.aspect_lock {
                rsx
            } else {
                rng.vary(1.0, base_sy.powf(t))
            };
            (
                rsx,
                rsy,
                rng.vary(0.0, (params.skew_x_deg * t).clamp(-80.0, 80.0)),
                rng.vary(0.0, (params.skew_y_deg * t).clamp(-80.0, 80.0)),
                rng.vary(0.0, params.angle_deg * t),
                rng.vary(0.0, params.move_x * t),
                rng.vary(0.0, params.move_y * t),
            )
        } else {
            let sx_acc = base_sx.abs().powf(t)
                * if params.reflect_x && step % 2 == 1 {
                    -1.0
                } else {
                    1.0
                };
            let sy_acc = base_sy.abs().powf(t)
                * if params.reflect_y && step % 2 == 1 {
                    -1.0
                } else {
                    1.0
                };
            (
                sx_acc,
                sy_acc,
                (params.skew_x_deg * t).clamp(-80.0, 80.0),
                (params.skew_y_deg * t).clamp(-80.0, 80.0),
                params.angle_deg * t,
                params.move_x * t,
                params.move_y * t,
            )
        };

        let fwd = Affine2D::from_step(
            pivot,
            sx,
            sy,
            skx.to_radians(),
            sky.to_radians(),
            ang.to_radians(),
            dx,
            dy,
        );
        let Some(inv) = fwd.inverse() else {
            continue;
        };

        let corners = [
            fwd.apply([bounds_f[0], bounds_f[1]]),
            fwd.apply([bounds_f[2], bounds_f[1]]),
            fwd.apply([bounds_f[2], bounds_f[3]]),
            fwd.apply([bounds_f[0], bounds_f[3]]),
        ];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for [cx, cy] in corners {
            min_x = min_x.min(cx);
            min_y = min_y.min(cy);
            max_x = max_x.max(cx);
            max_y = max_y.max(cy);
        }
        let Some(step_rect) = PixelRect::from_clamped(
            min_x.floor() as i32,
            min_y.floor() as i32,
            max_x.ceil() as i32,
            max_y.ceil() as i32,
            width,
            height,
        ) else {
            continue;
        };
        dirty = dirty.union(step_rect);

        for y in step_rect.y0..step_rect.y1 {
            let doc_y = y as f32 + 0.5;
            let row_base = y as usize * cw;
            for x in step_rect.x0..step_rect.x1 {
                let doc_x = x as f32 + 0.5;
                let [src_x, src_y] = inv.apply([doc_x, doc_y]);
                let lx = src_x - bounds_f[0];
                let ly = src_y - bounds_f[1];
                if lx >= 0.0 && ly >= 0.0 && lx < pw as f32 && ly < ph as f32 {
                    let sampled = sample_bilinear_rgba(&patch, pw, ph, lx, ly);
                    if sampled[3] > 0 {
                        let off = (row_base + x as usize) * 4;
                        source_over_rgba(&mut dst[off..off + 4], sampled);
                    }
                }
            }
        }
    }

    Some((dst, dirty))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progressive_vector_copies_and_deterministic_random() {
        let rect = VectorShapeItem::from_rect(
            1,
            10.0,
            10.0,
            30.0,
            30.0,
            0.0,
            Some([255, 0, 0, 255]),
            None,
            0.0,
        );
        let mut next_id = 100u64;
        let params = TransformEachParams {
            move_x: 20.0,
            copies: 3,
            ..TransformEachParams::default()
        };
        let (items, sel) =
            apply_transform_each_vector(std::slice::from_ref(&rect), &[1], &params, || {
                let id = next_id;
                next_id += 1;
                id
            });
        assert_eq!(items.len(), 4);
        assert_eq!(sel, vec![102]);
        // Copy 3 should be translated by 3 * 20 = +60px -> [70..90]
        let b3 = items[3].bounds().unwrap();
        assert!((b3[0] - 70.0).abs() < 1e-2);
        assert!((b3[2] - 90.0).abs() < 1e-2);

        // Deterministic Random with same seed produces byte-identical geometry
        let rand_params = TransformEachParams {
            move_x: 30.0,
            angle_deg: 45.0,
            copies: 2,
            random: true,
            random_seed: 42,
            ..TransformEachParams::default()
        };
        let mut id_a = 200u64;
        let (res_a, _) =
            apply_transform_each_vector(std::slice::from_ref(&rect), &[1], &rand_params, || {
                let id = id_a;
                id_a += 1;
                id
            });
        let mut id_b = 200u64;
        let (res_b, _) = apply_transform_each_vector(&[rect], &[1], &rand_params, || {
            let id = id_b;
            id_b += 1;
            id
        });
        assert_eq!(res_a, res_b);
    }

    #[test]
    fn raster_transform_each_stamps_progressive_copies() {
        let w = 64u32;
        let h = 32u32;
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 4..12 {
            for x in 4..12 {
                let off = ((y * w + x) * 4) as usize;
                src[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let params = TransformEachParams {
            move_x: 16.0,
            copies: 2,
            ..TransformEachParams::default()
        };
        let (dst, dirty) = apply_transform_each_raster(&src, w, h, None, &params).expect("raster");
        // Original at x=8, Copy 1 at x=24, Copy 2 at x=40 all red!
        assert_eq!(dst[((8 * w + 8) * 4) as usize], 255);
        assert_eq!(dst[((8 * w + 24) * 4) as usize], 255);
        assert_eq!(dst[((8 * w + 40) * 4) as usize], 255);
        assert!(dirty.x1 >= 44);
    }
}
