//! Tier 1 Vector, Shape, and Cubic Bézier Path Engine (0% GUI dependencies).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use painter_protocol::BlendMode;

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Cubic Bézier quarter-circle handle factor `4/3 * (sqrt(2) - 1)`.
const KAPPA: f32 = 0.552_284_8;

/// Single anchor node of a cubic Bézier path in document coordinates.
/// For sharp corner nodes, `handle_in == pos` and `handle_out == pos`.
#[derive(Debug, Clone, PartialEq)]
pub struct BezierNode {
    pub pos: [f32; 2],
    pub handle_in: [f32; 2],
    pub handle_out: [f32; 2],
    pub smooth: bool,
}

impl BezierNode {
    /// Construct a sharp corner node with collapsed handles.
    pub const fn corner(pos: [f32; 2]) -> Self {
        Self {
            pos,
            handle_in: pos,
            handle_out: pos,
            smooth: false,
        }
    }
}

/// Parametric shape or editable cubic Bézier path item for rasterization or Vector Layers.
#[derive(Debug, Clone, PartialEq)]
pub struct VectorShapeItem {
    pub id: u64,
    pub closed: bool,
    pub nodes: Vec<BezierNode>,
    pub fill: Option<[u8; 4]>,
    pub stroke: Option<[u8; 4]>,
    pub stroke_width: f32,
}

impl VectorShapeItem {
    /// Open straight line segment from `p0` to `p1`.
    pub fn from_line(
        id: u64,
        p0: [f32; 2],
        p1: [f32; 2],
        stroke: [u8; 4],
        stroke_width: f32,
    ) -> Self {
        Self {
            id,
            closed: false,
            nodes: vec![BezierNode::corner(p0), BezierNode::corner(p1)],
            fill: None,
            stroke: Some(stroke),
            stroke_width,
        }
    }

    /// Axis-aligned rectangle or rounded rectangle (when `corner_radius > 0.0`).
    #[allow(clippy::too_many_arguments)]
    pub fn from_rect(
        id: u64,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        corner_radius: f32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let left = x0.min(x1);
        let right = x0.max(x1);
        let top = y0.min(y1);
        let bottom = y0.max(y1);
        let w = right - left;
        let h = bottom - top;
        let r = corner_radius.max(0.0).min(w * 0.5).min(h * 0.5);

        let nodes = if r <= 1e-4 {
            vec![
                BezierNode::corner([left, top]),
                BezierNode::corner([right, top]),
                BezierNode::corner([right, bottom]),
                BezierNode::corner([left, bottom]),
            ]
        } else {
            let k = r * KAPPA;
            vec![
                // Top-left arc end -> top edge
                BezierNode {
                    pos: [left + r, top],
                    handle_in: [left + r - k, top],
                    handle_out: [left + r, top],
                    smooth: false,
                },
                // Top-right arc start
                BezierNode {
                    pos: [right - r, top],
                    handle_in: [right - r, top],
                    handle_out: [right - r + k, top],
                    smooth: false,
                },
                // Top-right arc end -> right edge
                BezierNode {
                    pos: [right, top + r],
                    handle_in: [right, top + r - k],
                    handle_out: [right, top + r],
                    smooth: false,
                },
                // Bottom-right arc start
                BezierNode {
                    pos: [right, bottom - r],
                    handle_in: [right, bottom - r],
                    handle_out: [right, bottom - r + k],
                    smooth: false,
                },
                // Bottom-right arc end -> bottom edge
                BezierNode {
                    pos: [right - r, bottom],
                    handle_in: [right - r + k, bottom],
                    handle_out: [right - r, bottom],
                    smooth: false,
                },
                // Bottom-left arc start
                BezierNode {
                    pos: [left + r, bottom],
                    handle_in: [left + r, bottom],
                    handle_out: [left + r - k, bottom],
                    smooth: false,
                },
                // Bottom-left arc end -> left edge
                BezierNode {
                    pos: [left, bottom - r],
                    handle_in: [left, bottom - r + k],
                    handle_out: [left, bottom - r],
                    smooth: false,
                },
                // Top-left arc start
                BezierNode {
                    pos: [left, top + r],
                    handle_in: [left, top + r],
                    handle_out: [left, top + r - k],
                    smooth: false,
                },
            ]
        };

        Self {
            id,
            closed: true,
            nodes,
            fill,
            stroke,
            stroke_width,
        }
    }

    /// 4-node cubic Bézier ellipse inscribed in `[x0, y0]..[x1, y1]` using `KAPPA = 0.55228475`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_ellipse(
        id: u64,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let left = x0.min(x1);
        let right = x0.max(x1);
        let top = y0.min(y1);
        let bottom = y0.max(y1);
        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let rx = (right - left) * 0.5;
        let ry = (bottom - top) * 0.5;
        let kx = rx * KAPPA;
        let ky = ry * KAPPA;

        let nodes = vec![
            // Top
            BezierNode {
                pos: [cx, cy - ry],
                handle_in: [cx - kx, cy - ry],
                handle_out: [cx + kx, cy - ry],
                smooth: true,
            },
            // Right
            BezierNode {
                pos: [cx + rx, cy],
                handle_in: [cx + rx, cy - ky],
                handle_out: [cx + rx, cy + ky],
                smooth: true,
            },
            // Bottom
            BezierNode {
                pos: [cx, cy + ry],
                handle_in: [cx + kx, cy + ry],
                handle_out: [cx - kx, cy + ry],
                smooth: true,
            },
            // Left
            BezierNode {
                pos: [cx - rx, cy],
                handle_in: [cx - rx, cy + ky],
                handle_out: [cx - rx, cy - ky],
                smooth: true,
            },
        ];

        Self {
            id,
            closed: true,
            nodes,
            fill,
            stroke,
            stroke_width,
        }
    }

    /// Regular polygon with `sides` vertices (clamped to `>= 3`).
    #[allow(clippy::too_many_arguments)]
    pub fn from_polygon(
        id: u64,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        sides: u32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let n = sides.max(3);
        let mut nodes = Vec::with_capacity(n as usize);
        for i in 0..n {
            let angle = -FRAC_PI_2 + (i as f32) * (TAU / n as f32);
            nodes.push(BezierNode::corner([
                cx + rx * angle.cos(),
                cy + ry * angle.sin(),
            ]));
        }
        Self {
            id,
            closed: true,
            nodes,
            fill,
            stroke,
            stroke_width,
        }
    }

    /// Star polygon with `points` outer tips (clamped to `>= 3`) and `inner_ratio` in `0.05..=0.99`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_star(
        id: u64,
        cx: f32,
        cy: f32,
        outer_rx: f32,
        outer_ry: f32,
        inner_ratio: f32,
        points: u32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let n = points.max(3);
        let ratio = inner_ratio.clamp(0.05, 0.99);
        let inner_rx = outer_rx * ratio;
        let inner_ry = outer_ry * ratio;
        let total = n * 2;
        let mut nodes = Vec::with_capacity(total as usize);
        for i in 0..total {
            let angle = -FRAC_PI_2 + (i as f32) * (PI / n as f32);
            let (rx, ry) = if i % 2 == 0 {
                (outer_rx, outer_ry)
            } else {
                (inner_rx, inner_ry)
            };
            nodes.push(BezierNode::corner([
                cx + rx * angle.cos(),
                cy + ry * angle.sin(),
            ]));
        }
        Self {
            id,
            closed: true,
            nodes,
            fill,
            stroke,
            stroke_width,
        }
    }
}

/// Flatten a cubic Bézier [`VectorShapeItem`] into a polyline in document coordinates.
pub fn flatten_bezier_path(item: &VectorShapeItem, steps_per_segment: usize) -> Vec<[f32; 2]> {
    let n = item.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![item.nodes[0].pos];
    }

    let steps = steps_per_segment.max(1);
    let seg_count = if item.closed { n } else { n - 1 };
    let mut pts = Vec::with_capacity(seg_count * steps + 1);
    pts.push(item.nodes[0].pos);

    for i in 0..seg_count {
        let a = &item.nodes[i];
        let b = &item.nodes[(i + 1) % n];
        let p0 = a.pos;
        let p1 = a.handle_out;
        let p2 = b.handle_in;
        let p3 = b.pos;

        if p1 == p0 && p2 == p3 {
            pts.push(p3);
        } else {
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                let u = 1.0 - t;
                let u2 = u * u;
                let t2 = t * t;
                let b0 = u2 * u;
                let b1 = 3.0 * u2 * t;
                let b2 = 3.0 * u * t2;
                let b3 = t2 * t;
                pts.push([
                    b0 * p0[0] + b1 * p1[0] + b2 * p2[0] + b3 * p3[0],
                    b0 * p0[1] + b1 * p1[1] + b2 * p2[1] + b3 * p3[1],
                ]);
            }
        }
    }

    pts
}

/// Split segment `seg_idx` at `t = 0.5` using exact de Casteljau subdivision, inserting a new
/// node at `seg_idx + 1` while preserving the exact cubic Bézier curve geometry.
pub fn split_segment_at_midpoint(item: &mut VectorShapeItem, seg_idx: usize) {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return;
    }

    let next_idx = (seg_idx + 1) % n;
    let p0 = item.nodes[seg_idx].pos;
    let p1 = item.nodes[seg_idx].handle_out;
    let p2 = item.nodes[next_idx].handle_in;
    let p3 = item.nodes[next_idx].pos;

    let mid = |a: [f32; 2], b: [f32; 2]| -> [f32; 2] { [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5] };
    let is_line = p1 == p0 && p2 == p3;

    let q0 = mid(p0, p1);
    let q1 = mid(p1, p2);
    let q2 = mid(p2, p3);
    let r0 = mid(q0, q1);
    let r1 = mid(q1, q2);
    let s = mid(r0, r1);

    item.nodes[seg_idx].handle_out = if is_line { p0 } else { q0 };
    item.nodes[next_idx].handle_in = if is_line { p3 } else { q2 };

    let new_node = BezierNode {
        pos: s,
        handle_in: if is_line { s } else { r0 },
        handle_out: if is_line { s } else { r1 },
        smooth: !is_line,
    };
    item.nodes.insert(seg_idx + 1, new_node);
}

/// Distance from point `(px, py)` to line segment `a..b`.
#[inline]
fn point_to_segment_dist(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-10 {
        return (px - a[0]).hypot(py - a[1]);
    }
    let t = (((px - a[0]) * vx + (py - a[1]) * vy) / len_sq).clamp(0.0, 1.0);
    let cx = a[0] + vx * t;
    let cy = a[1] + vy * t;
    (px - cx).hypot(py - cy)
}

/// Core vector rasterizer returning `(rect, changed)` without allocating undo patches.
#[allow(clippy::too_many_arguments)]
fn rasterize_vector_item_into(
    item: &VectorShapeItem,
    dst_rgba: &mut [u8],
    w: u32,
    h: u32,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
) -> Option<(PixelRect, bool)> {
    if w == 0 || h == 0 {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if dst_rgba.len() != expected {
        return None;
    }

    let do_fill = item.fill.is_some_and(|c| c[3] > 0) && item.closed;
    let do_stroke = item.stroke.is_some_and(|c| c[3] > 0) && item.stroke_width > 0.0;
    if !do_fill && !do_stroke {
        return None;
    }

    let pts = flatten_bezier_path(item, 24);
    if pts.len() < 2 {
        return None;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &[px, py] in &pts {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return None;
    }

    let pad = (item.stroke_width.max(0.0) * 0.5 + 2.0).ceil();
    let mut rect = PixelRect::from_clamped(
        (min_x - pad).floor() as i32,
        (min_y - pad).floor() as i32,
        (max_x + pad).ceil() as i32,
        (max_y + pad).ceil() as i32,
        w,
        h,
    )?;

    let sel_active = selection.filter(|s| !s.is_empty());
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

    let rw = rect.width() as usize;
    let rh = rect.height() as usize;
    let area = rw * rh;

    // 1. 4×4 sub-pixel anti-aliased scanline fill (non-zero winding rule)
    let fill_cov: Option<Vec<f32>> = if do_fill && pts.len() >= 3 {
        let mut cov = vec![0.0f32; area];
        let mut crossings: Vec<(f32, i32)> = Vec::with_capacity(64);
        let x0_f = rect.x0 as f32;
        let x1_f = rect.x1 as f32;

        for ly in 0..rh {
            let y_base = (rect.y0 as usize + ly) as f32;
            let row_off = ly * rw;
            for sy_idx in 0..4 {
                let sy = y_base + (sy_idx as f32 + 0.5) * 0.25;
                crossings.clear();
                for seg in pts.windows(2) {
                    let p0 = seg[0];
                    let p1 = seg[1];
                    let (y0, y1) = (p0[1], p1[1]);
                    if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                        let t = (sy - y0) / (y1 - y0);
                        let ix = p0[0] + t * (p1[0] - p0[0]);
                        let dir = if y1 > y0 { 1 } else { -1 };
                        crossings.push((ix, dir));
                    }
                }
                if crossings.is_empty() {
                    continue;
                }
                crossings.sort_by(|a, b| a.0.total_cmp(&b.0));

                let mut winding = 0i32;
                let mut span_start = 0.0f32;
                for &(ix, dir) in &crossings {
                    let prev_winding = winding;
                    winding += dir;
                    if prev_winding == 0 && winding != 0 {
                        span_start = ix;
                    } else if prev_winding != 0 && winding == 0 {
                        let sx0 = span_start.max(x0_f);
                        let sx1 = ix.min(x1_f);
                        if sx1 > sx0 {
                            let px_start = (sx0.floor() as u32).max(rect.x0);
                            let px_end = (sx1.ceil() as u32).min(rect.x1);
                            for px in px_start..px_end {
                                let pxf = px as f32;
                                let mut hits = 0u32;
                                for sx_idx in 0..4 {
                                    let sample_x = pxf + (sx_idx as f32 + 0.5) * 0.25;
                                    if sample_x >= sx0 && sample_x < sx1 {
                                        hits += 1;
                                    }
                                }
                                if hits > 0 {
                                    cov[row_off + (px - rect.x0) as usize] += hits as f32 / 16.0;
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(cov)
    } else {
        None
    };

    // 2. Anti-aliased capsule SDF stroke along polyline segments
    let stroke_cov: Option<Vec<f32>> = if do_stroke {
        let mut cov = vec![0.0f32; area];
        let half_w = item.stroke_width * 0.5;
        let seg_pad = half_w + 1.5;

        for seg in pts.windows(2) {
            let a = seg[0];
            let b = seg[1];
            let sx0 = (a[0].min(b[0]) - seg_pad).floor().max(rect.x0 as f32) as u32;
            let sy0 = (a[1].min(b[1]) - seg_pad).floor().max(rect.y0 as f32) as u32;
            let sx1 = (a[0].max(b[0]) + seg_pad).ceil().min(rect.x1 as f32) as u32;
            let sy1 = (a[1].max(b[1]) + seg_pad).ceil().min(rect.y1 as f32) as u32;
            if sx1 <= sx0 || sy1 <= sy0 {
                continue;
            }
            for y in sy0..sy1 {
                let py = y as f32 + 0.5;
                let row_off = (y - rect.y0) as usize * rw;
                for x in sx0..sx1 {
                    let px = x as f32 + 0.5;
                    let d = point_to_segment_dist(px, py, a, b);
                    let c = (half_w + 0.5 - d).clamp(0.0, 1.0);
                    if c > 0.0 {
                        let idx = row_off + (x - rect.x0) as usize;
                        if c > cov[idx] {
                            cov[idx] = c;
                        }
                    }
                }
            }
        }
        Some(cov)
    } else {
        None
    };

    // 3. Composite fill then stroke onto dst_rgba respecting selection & alpha_locked
    let fill_rgba = item.fill.unwrap_or([0, 0, 0, 0]);
    let fill_alpha = fill_rgba[3] as f32 / 255.0;
    let stroke_rgba = item.stroke.unwrap_or([0, 0, 0, 0]);
    let stroke_alpha = stroke_rgba[3] as f32 / 255.0;
    let wu = w as usize;
    let mut changed = false;

    for ly in 0..rh {
        let y = rect.y0 + ly as u32;
        let dst_row = (y as usize) * wu;
        let cov_row = ly * rw;
        for lx in 0..rw {
            let x = rect.x0 + lx as u32;
            let sel_a = sel_active.map_or(1.0, |s| s.alpha_at(x, y));
            if sel_a <= 1e-5 {
                continue;
            }
            let cidx = cov_row + lx;
            let fc = fill_cov.as_ref().map_or(0.0, |v| v[cidx]);
            let sc = stroke_cov.as_ref().map_or(0.0, |v| v[cidx]);
            if fc <= 1e-5 && sc <= 1e-5 {
                continue;
            }

            let off = (dst_row + (x as usize)) * 4;
            let orig = [
                dst_rgba[off],
                dst_rgba[off + 1],
                dst_rgba[off + 2],
                dst_rgba[off + 3],
            ];
            let mut cur = orig;

            if fc > 1e-5 {
                let fa = (fc * fill_alpha * sel_a).clamp(0.0, 1.0);
                cur = composite_stroke_pixel(
                    cur,
                    [fill_rgba[0], fill_rgba[1], fill_rgba[2]],
                    fa,
                    BlendMode::Normal,
                    alpha_locked,
                    false,
                );
            }
            if sc > 1e-5 {
                let sa = (sc * stroke_alpha * sel_a).clamp(0.0, 1.0);
                cur = composite_stroke_pixel(
                    cur,
                    [stroke_rgba[0], stroke_rgba[1], stroke_rgba[2]],
                    sa,
                    BlendMode::Normal,
                    alpha_locked,
                    false,
                );
            }

            if cur != orig {
                dst_rgba[off..off + 4].copy_from_slice(&cur);
                changed = true;
            }
        }
    }

    Some((rect, changed))
}

/// Rasterize a single [`VectorShapeItem`] onto `dst_rgba` (4×4 AA scanline fill + capsule SDF
/// stroke), returning a tight [`PixelPatchUndo`] if any pixels changed.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_vector_item_rgba(
    doc_id: u64,
    layer_id: u64,
    item: &VectorShapeItem,
    dst_rgba: &mut [u8],
    w: u32,
    h: u32,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
) -> Option<PixelPatchUndo> {
    if w == 0 || h == 0 {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if dst_rgba.len() != expected {
        return None;
    }

    // Pre-compute tight AABB to snapshot `before` before mutating `dst_rgba`.
    let do_fill = item.fill.is_some_and(|c| c[3] > 0) && item.closed;
    let do_stroke = item.stroke.is_some_and(|c| c[3] > 0) && item.stroke_width > 0.0;
    if !do_fill && !do_stroke {
        return None;
    }
    let pts = flatten_bezier_path(item, 24);
    if pts.len() < 2 {
        return None;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &[px, py] in &pts {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return None;
    }

    let pad = (item.stroke_width.max(0.0) * 0.5 + 2.0).ceil();
    let mut rect = PixelRect::from_clamped(
        (min_x - pad).floor() as i32,
        (min_y - pad).floor() as i32,
        (max_x + pad).ceil() as i32,
        (max_y + pad).ceil() as i32,
        w,
        h,
    )?;

    if let Some(sel) = selection.filter(|s| !s.is_empty())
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
    let (_, changed) = rasterize_vector_item_into(item, dst_rgba, w, h, selection, alpha_locked)?;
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

/// Render all [`VectorShapeItem`]s cleanly onto a fresh transparent RGBA8 buffer for
/// `LayerNodeKind::Vector` display.
pub fn render_vector_layer_rgba(items: &[VectorShapeItem], w: u32, h: u32) -> Vec<u8> {
    let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    let mut buf = vec![0u8; len];
    if w == 0 || h == 0 {
        return buf;
    }
    for item in items {
        let _ = rasterize_vector_item_into(item, &mut buf, w, h, None, false);
    }
    buf
}
