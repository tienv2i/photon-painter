//! Tier 1 Flood Fill (Paint Bucket) and Eyedropper Color Sampler (0% GUI dependencies).

use std::collections::VecDeque;

use painter_protocol::BlendMode;

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Parameters for flood-fill / paint bucket compositing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FillParams {
    pub color: [u8; 3],
    pub opacity: f32,
    pub tolerance: u8,
    pub contiguous: bool,
    pub grow_px: u32,
    pub blend_mode: BlendMode,
    pub alpha_locked: bool,
}

impl Default for FillParams {
    fn default() -> Self {
        Self {
            color: [0, 0, 0],
            opacity: 1.0,
            tolerance: 24,
            contiguous: true,
            grow_px: 0,
            blend_mode: BlendMode::Normal,
            alpha_locked: false,
        }
    }
}

/// Flood-fill `dst_rgba` using `sample_rgba` as the color-matching reference (supports
/// Sample Active Layer by passing the same buffer or Sample All Layers by passing the flattened
/// composite).
///
/// - Uses 4-connected BFS when `params.contiguous` is `true`, or global color-range match when
///   `false`, within `params.tolerance` per RGBA channel.
/// - If `params.grow_px > 0` (clamped `0..=8`), dilates the fill mask by a Euclidean disc of
///   radius `grow_px` so flat color fills tuck cleanly under anti-aliased lineart edges.
/// - Composites `params.color` respecting `params.opacity`, `params.blend_mode`, `selection`,
///   and `params.alpha_locked`, returning a minimal dirty [`PixelPatchUndo`].
#[allow(clippy::too_many_arguments)]
pub fn flood_fill_rgba(
    doc_id: u64,
    layer_id: u64,
    sample_rgba: &[u8],
    dst_rgba: &mut [u8],
    w: u32,
    h: u32,
    start_x: u32,
    start_y: u32,
    selection: Option<&SelectionMask>,
    params: FillParams,
) -> Option<PixelPatchUndo> {
    if w == 0 || h == 0 || start_x >= w || start_y >= h {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if sample_rgba.len() != expected || dst_rgba.len() != expected {
        return None;
    }
    let opacity = params.opacity.clamp(0.0, 1.0);
    if opacity <= 1e-5 {
        return None;
    }

    let sel_active = selection.filter(|s| !s.is_empty());
    if let Some(sel) = sel_active
        && sel.alpha_at(start_x, start_y) <= 1e-5
    {
        return None;
    }

    let wu = w as usize;
    let hu = h as usize;
    let seed_idx = (start_y as usize) * wu + (start_x as usize);
    let seed_px = [
        sample_rgba[seed_idx * 4],
        sample_rgba[seed_idx * 4 + 1],
        sample_rgba[seed_idx * 4 + 2],
        sample_rgba[seed_idx * 4 + 3],
    ];
    let tol = params.tolerance as i32;
    let matches_seed = |off: usize| -> bool {
        (sample_rgba[off] as i32 - seed_px[0] as i32).abs() <= tol
            && (sample_rgba[off + 1] as i32 - seed_px[1] as i32).abs() <= tol
            && (sample_rgba[off + 2] as i32 - seed_px[2] as i32).abs() <= tol
            && (sample_rgba[off + 3] as i32 - seed_px[3] as i32).abs() <= tol
    };

    let mut mask = vec![0u8; wu * hu];
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut any_masked = false;

    if params.contiguous {
        let mut queue = VecDeque::with_capacity(1024);
        mask[seed_idx] = 1;
        queue.push_back((start_x, start_y));
        min_x = start_x;
        max_x = start_x;
        min_y = start_y;
        max_y = start_y;
        any_masked = true;

        while let Some((x, y)) = queue.pop_front() {
            let neighbors = [
                (x.wrapping_sub(1), y, x > 0),
                (x + 1, y, x + 1 < w),
                (x, y.wrapping_sub(1), y > 0),
                (x, y + 1, y + 1 < h),
            ];
            for (nx, ny, valid) in neighbors {
                if !valid {
                    continue;
                }
                let nidx = (ny as usize) * wu + (nx as usize);
                if mask[nidx] != 0 {
                    continue;
                }
                if let Some(sel) = sel_active
                    && sel.alpha_at(nx, ny) <= 1e-5
                {
                    continue;
                }
                if matches_seed(nidx * 4) {
                    mask[nidx] = 1;
                    min_x = min_x.min(nx);
                    max_x = max_x.max(nx);
                    min_y = min_y.min(ny);
                    max_y = max_y.max(ny);
                    queue.push_back((nx, ny));
                }
            }
        }
    } else {
        for y in 0..h {
            let row = (y as usize) * wu;
            for x in 0..w {
                if let Some(sel) = sel_active
                    && sel.alpha_at(x, y) <= 1e-5
                {
                    continue;
                }
                let idx = row + (x as usize);
                if matches_seed(idx * 4) {
                    mask[idx] = 1;
                    if !any_masked {
                        min_x = x;
                        max_x = x;
                        min_y = y;
                        max_y = y;
                        any_masked = true;
                    } else {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
        }
    }

    if !any_masked {
        return None;
    }

    // Optional mask dilation (grow_px clamped to 0..=8) using Euclidean disc on boundary pixels.
    let grow = params.grow_px.min(8);
    if grow > 0 {
        let mut dilated = mask.clone();
        let r = grow as i32;
        let r_sq = r * r;
        let mut offsets = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                if (dx != 0 || dy != 0) && dx * dx + dy * dy <= r_sq {
                    offsets.push((dx, dy));
                }
            }
        }

        let orig_min_x = min_x;
        let orig_max_x = max_x;
        let orig_min_y = min_y;
        let orig_max_y = max_y;

        for y in orig_min_y..=orig_max_y {
            let row = (y as usize) * wu;
            for x in orig_min_x..=orig_max_x {
                let idx = row + (x as usize);
                if mask[idx] == 0 {
                    continue;
                }
                // Only boundary pixels (with at least one unmarked 4-neighbor) need to dilate.
                let is_boundary = (x > 0 && mask[idx - 1] == 0)
                    || (x + 1 < w && mask[idx + 1] == 0)
                    || (y > 0 && mask[idx - wu] == 0)
                    || (y + 1 < h && mask[idx + wu] == 0);
                if !is_boundary {
                    continue;
                }
                for &(dx, dy) in &offsets {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h {
                        let nxu = nx as u32;
                        let nyu = ny as u32;
                        let nidx = (nyu as usize) * wu + (nxu as usize);
                        if dilated[nidx] == 0 {
                            dilated[nidx] = 1;
                            min_x = min_x.min(nxu);
                            max_x = max_x.max(nxu);
                            min_y = min_y.min(nyu);
                            max_y = max_y.max(nyu);
                        }
                    }
                }
            }
        }
        mask = dilated;
    }

    let mut rect = PixelRect {
        x0: min_x,
        y0: min_y,
        x1: max_x + 1,
        y1: max_y + 1,
    };

    if let Some(sel) = sel_active
        && let Some(sb) = sel.bounds()
    {
        let ix0 = rect.x0.max(sb.x0);
        let iy0 = rect.y0.max(sb.y0);
        let ix1 = rect.x1.min(sb.x1);
        let iy1 = rect.y1.min(sb.y1);
        if ix1 <= ix0 || iy1 <= iy0 {
            return None;
        }
        rect = PixelRect {
            x0: ix0,
            y0: iy0,
            x1: ix1,
            y1: iy1,
        };
    }

    let before = extract_rgba_patch(dst_rgba, w, rect);
    let mut changed = false;

    for y in rect.y0..rect.y1 {
        let row = (y as usize) * wu;
        for x in rect.x0..rect.x1 {
            let idx = row + (x as usize);
            if mask[idx] == 0 {
                continue;
            }
            let sel_a = sel_active.map_or(1.0, |s| s.alpha_at(x, y));
            let eff_a = opacity * sel_a;
            if eff_a <= 1e-5 {
                continue;
            }
            let off = idx * 4;
            let dst_px = [
                dst_rgba[off],
                dst_rgba[off + 1],
                dst_rgba[off + 2],
                dst_rgba[off + 3],
            ];
            let out = composite_stroke_pixel(
                dst_px,
                params.color,
                eff_a,
                params.blend_mode,
                params.alpha_locked,
                false,
            );
            if out != dst_px {
                dst_rgba[off..off + 4].copy_from_slice(&out);
                changed = true;
            }
        }
    }

    if !changed {
        return None;
    }

    let after = extract_rgba_patch(dst_rgba, w, rect);
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect,
        before,
        after,
    })
}

/// Eyedropper color sampler: averages RGB values over the `(2*radius + 1)²` neighborhood around
/// `(x, y)` clamped to image bounds (radius `0` = 1×1, `1` = 3×3, `2` = 5×5).
pub fn sample_color_average(rgba: &[u8], w: u32, h: u32, x: u32, y: u32, radius: u32) -> [u8; 3] {
    if w == 0 || h == 0 {
        return [0, 0, 0];
    }
    let expected = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    if rgba.len() < expected {
        return [0, 0, 0];
    }

    let cx = x.min(w - 1);
    let cy = y.min(h - 1);
    let x0 = cx.saturating_sub(radius);
    let x1 = cx.saturating_add(radius).min(w - 1);
    let y0 = cy.saturating_sub(radius);
    let y1 = cy.saturating_add(radius).min(h - 1);

    let wu = w as usize;
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;

    for sy in y0..=y1 {
        let row = (sy as usize) * wu;
        for sx in x0..=x1 {
            let off = (row + (sx as usize)) * 4;
            sum_r += rgba[off] as u64;
            sum_g += rgba[off + 1] as u64;
            sum_b += rgba[off + 2] as u64;
            count += 1;
        }
    }

    if count == 0 {
        return [0, 0, 0];
    }
    let half = count / 2;
    [
        ((sum_r + half) / count).min(255) as u8,
        ((sum_g + half) / count).min(255) as u8,
        ((sum_b + half) / count).min(255) as u8,
    ]
}
