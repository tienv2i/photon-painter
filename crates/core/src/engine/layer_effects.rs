//! Non-destructive mask evaluation on temporary layer buffers.

use painter_protocol::{
    BlendIfRange, BlendMode, LayerItem, LayerMaskEffect, LayerNodeKind, LayerStyleConfig,
    StrokeStylePosition,
};
use rayon::prelude::*;

use super::{
    blend::{composite_layer_pixel_u8, composite_stroke_pixel},
    filter::{GaussianBlurFilter, PixelFilter},
    surface::PixelRect,
    transform::FloatingTransformSession,
};

pub fn has_live_layer_effects(layers: &[LayerItem]) -> bool {
    layers.iter().any(|layer| {
        layer.visible
            && layer.opacity_pct > 0
            && ((layer.parent_id.is_some()
                && (effect(layer).is_some() || layer.kind == LayerNodeKind::TransparencyMask))
                || layer
                    .style
                    .as_ref()
                    .is_some_and(LayerStyleConfig::has_any_effect))
    })
}

/// Evaluate Photoshop-style `Blend If` attenuation (`0.0..=1.0`) for a grayscale luminance `0..=255`.
#[inline]
pub fn evaluate_blend_if_factor(luma: u8, range: BlendIfRange) -> f32 {
    if range.is_default() {
        return 1.0;
    }
    let b_min = range.black_min.min(range.black_max);
    let b_max = range.black_min.max(range.black_max);
    let w_min = range.white_min.min(range.white_max);
    let w_max = range.white_min.max(range.white_max);

    let dark = if b_min == 0 && b_max == 0 {
        1.0
    } else if luma <= b_min {
        0.0
    } else if luma >= b_max {
        1.0
    } else {
        f32::from(luma - b_min) / f32::from(b_max - b_min)
    };
    let light = if w_min == 255 && w_max == 255 {
        1.0
    } else if luma >= w_max {
        0.0
    } else if luma <= w_min {
        1.0
    } else {
        f32::from(w_max - luma) / f32::from(w_max - w_min)
    };
    dark * light
}

#[inline]
fn rgb_luma_u8(r: u8, g: u8, b: u8) -> u8 {
    ((77u32 * u32::from(r) + 150u32 * u32::from(g) + 29u32 * u32::from(b) + 128) >> 8) as u8
}

/// Fast 1D squared Euclidean Distance Transform (Felzenszwalb & Huttenlocher, O(n)).
fn edt_1d(f: &[f32], out: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f32; n + 1];
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        let mut s;
        loop {
            let vk = v[k];
            let num = (f[q] + (q * q) as f32) - (f[vk] + (vk * vk) as f32);
            let den = 2.0 * (q as f32 - vk as f32);
            s = num / den;
            if s <= z[k] {
                if k == 0 {
                    break;
                }
                k -= 1;
            } else {
                break;
            }
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    let mut k = 0usize;
    for (q, dst) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let d = q as f32 - v[k] as f32;
        *dst = d * d + f[v[k]];
    }
}

/// Compute 2D Euclidean distance to the nearest `target_inside` pixel (`alpha >= 128`).
fn compute_2d_edt(alpha: &[u8], w: usize, h: usize, target_inside: bool) -> Vec<f32> {
    const INF: f32 = 1e12;
    let n = w * h;
    let mut tmp = vec![0.0f32; n];
    let mut col_in = vec![0.0f32; h];
    let mut col_out = vec![0.0f32; h];
    for x in 0..w {
        for y in 0..h {
            let inside = alpha[y * w + x] >= 128;
            col_in[y] = if inside == target_inside { 0.0 } else { INF };
        }
        edt_1d(&col_in, &mut col_out);
        for y in 0..h {
            tmp[y * w + x] = col_out[y];
        }
    }
    let mut dist = vec![0.0f32; n];
    for y in 0..h {
        let row_s = &tmp[y * w..(y + 1) * w];
        let row_d = &mut dist[y * w..(y + 1) * w];
        edt_1d(row_s, row_d);
        for d in row_d.iter_mut() {
            *d = d.sqrt();
        }
    }
    dist
}

fn composite_styled_layer(
    destination: &mut [[u8; 4]],
    source_px: &[[u8; 4]],
    width: u32,
    height: u32,
    layer: &LayerItem,
    style: &LayerStyleConfig,
) {
    let w = width as usize;
    let h = height as usize;
    let n = w * h;
    if destination.len() != n || source_px.len() != n {
        return;
    }
    let layer_op = f32::from(layer.opacity_pct.min(100)) / 100.0;
    let fill_op = f32::from(layer.fill_pct.min(100)) / 100.0;
    let content_op = layer_op * fill_op;

    let alpha_buf: Vec<u8> = source_px.iter().map(|p| p[3]).collect();
    let full_roi = PixelRect {
        x0: 0,
        y0: 0,
        x1: width,
        y1: height,
    };

    // 1. Drop Shadow (behind layer content)
    if style.drop_shadow.enabled && style.drop_shadow.opacity_pct > 0 {
        let ds = style.drop_shadow;
        let rad = f32::from(ds.angle_deg).to_radians();
        let dx = (f32::from(ds.distance_px) * rad.cos()).round() as i32;
        let dy = (f32::from(ds.distance_px) * rad.sin()).round() as i32;
        let mut shifted = vec![0u8; n];
        for y in 0..h {
            let sy = y as i32 - dy;
            if sy < 0 || sy >= h as i32 {
                continue;
            }
            for x in 0..w {
                let sx = x as i32 - dx;
                if sx >= 0 && sx < w as i32 {
                    shifted[y * w + x] = alpha_buf[sy as usize * w + sx as usize];
                }
            }
        }
        let mask = if ds.size_px > 0 {
            let mut blurred = vec![0u8; n];
            let r = (f32::from(ds.size_px) * 0.5).clamp(0.5, 64.0);
            let blur = GaussianBlurFilter {
                radius_x: r,
                radius_y: r,
            };
            blur.apply_mask(&shifted, &mut blurred, width, height, full_roi);
            blurred
        } else {
            shifted
        };
        let eff_op = (f32::from(ds.opacity_pct.min(100)) / 100.0) * layer_op;
        for (dst, &ma) in destination.iter_mut().zip(&mask) {
            if ma == 0 {
                continue;
            }
            *dst = composite_stroke_pixel(
                *dst,
                ds.color,
                (f32::from(ma) / 255.0) * eff_op,
                ds.blend_mode,
                false,
                false,
            );
        }
    }

    // 2. Outer Glow (behind layer content)
    if style.outer_glow.enabled && style.outer_glow.opacity_pct > 0 && style.outer_glow.size_px > 0
    {
        let og = style.outer_glow;
        let mut blurred = vec![0u8; n];
        let r = (f32::from(og.size_px) * 0.5).clamp(0.5, 64.0);
        let blur = GaussianBlurFilter {
            radius_x: r,
            radius_y: r,
        };
        blur.apply_mask(&alpha_buf, &mut blurred, width, height, full_roi);
        let eff_op = (f32::from(og.opacity_pct.min(100)) / 100.0) * layer_op;
        for ((dst, &ga), &oa) in destination.iter_mut().zip(&blurred).zip(&alpha_buf) {
            if ga == 0 || oa == 255 {
                continue;
            }
            let outside_w = 1.0 - f32::from(oa) / 255.0;
            let a = (f32::from(ga) / 255.0) * outside_w * eff_op;
            if a > 1e-4 {
                *dst = composite_stroke_pixel(*dst, og.color, a, og.blend_mode, false, false);
            }
        }
    }

    // 3. Layer Content (+ Color Overlay, Blend If, R/G/B Channel Mask)
    let co = style.color_overlay;
    let co_op = if co.enabled && co.opacity_pct > 0 {
        f32::from(co.opacity_pct.min(100)) / 100.0
    } else {
        0.0
    };
    let all_channels = style.channel_r && style.channel_g && style.channel_b;
    let has_blend_if = !style.blend_if_this.is_default() || !style.blend_if_under.is_default();
    for (dst, &src) in destination.iter_mut().zip(source_px) {
        if src[3] == 0 {
            continue;
        }
        let blend_if_w = if has_blend_if {
            let this_f =
                evaluate_blend_if_factor(rgb_luma_u8(src[0], src[1], src[2]), style.blend_if_this);
            let under_f =
                evaluate_blend_if_factor(rgb_luma_u8(dst[0], dst[1], dst[2]), style.blend_if_under);
            this_f * under_f
        } else {
            1.0
        };
        if blend_if_w <= 1e-4 {
            continue;
        }
        let orig_dst = *dst;
        // Content pixels at fill_pct * opacity_pct
        let mut cur = orig_dst;
        if content_op > 1e-4 {
            let mut content_rgb = [src[0], src[1], src[2]];
            if co_op > 1e-4 {
                let tinted = composite_stroke_pixel(
                    [src[0], src[1], src[2], 255],
                    co.color,
                    co_op,
                    co.blend_mode,
                    false,
                    false,
                );
                content_rgb = [tinted[0], tinted[1], tinted[2]];
            }
            cur = composite_stroke_pixel(
                cur,
                content_rgb,
                (f32::from(src[3]) / 255.0) * content_op * blend_if_w,
                layer.blend_mode,
                false,
                false,
            );
        } else if co_op > 1e-4 {
            // Fill = 0% with Color Overlay enabled: overlay renders at layer opacity
            cur = composite_stroke_pixel(
                cur,
                co.color,
                (f32::from(src[3]) / 255.0) * co_op * layer_op * blend_if_w,
                co.blend_mode,
                false,
                false,
            );
        }
        if all_channels {
            *dst = cur;
        } else {
            if style.channel_r {
                dst[0] = cur[0];
            }
            if style.channel_g {
                dst[1] = cur[1];
            }
            if style.channel_b {
                dst[2] = cur[2];
            }
            dst[3] = cur[3];
        }
    }

    // 3b. Inner Shadow (over layer content, clipped to original layer alpha)
    if style.inner_shadow.enabled && style.inner_shadow.opacity_pct > 0 {
        let is = style.inner_shadow;
        let rad = f32::from(is.angle_deg).to_radians();
        let dx = (f32::from(is.distance_px) * rad.cos()).round() as i32;
        let dy = (f32::from(is.distance_px) * rad.sin()).round() as i32;
        let mut shifted_inv = vec![255u8; n];
        for y in 0..h {
            let sy = y as i32 - dy;
            if sy < 0 || sy >= h as i32 {
                continue;
            }
            for x in 0..w {
                let sx = x as i32 - dx;
                if sx >= 0 && sx < w as i32 {
                    shifted_inv[y * w + x] = 255 - alpha_buf[sy as usize * w + sx as usize];
                }
            }
        }
        let mask = if is.size_px > 0 {
            let mut blurred = vec![0u8; n];
            let r = (f32::from(is.size_px) * 0.5).clamp(0.5, 64.0);
            let blur = GaussianBlurFilter {
                radius_x: r,
                radius_y: r,
            };
            blur.apply_mask(&shifted_inv, &mut blurred, width, height, full_roi);
            blurred
        } else {
            shifted_inv
        };
        let eff_op = (f32::from(is.opacity_pct.min(100)) / 100.0) * layer_op;
        for ((dst, &ma), &oa) in destination.iter_mut().zip(&mask).zip(&alpha_buf) {
            if ma == 0 || oa == 0 {
                continue;
            }
            let cov = (f32::from(ma) / 255.0) * (f32::from(oa) / 255.0) * eff_op;
            if cov > 1e-4 {
                *dst = composite_stroke_pixel(*dst, is.color, cov, is.blend_mode, false, false);
            }
        }
    }

    // 3c. Inner Glow (over layer content, clipped to original layer alpha)
    if style.inner_glow.enabled && style.inner_glow.opacity_pct > 0 && style.inner_glow.size_px > 0
    {
        let ig = style.inner_glow;
        let inv_alpha: Vec<u8> = alpha_buf.iter().map(|&a| 255 - a).collect();
        let mut blurred = vec![0u8; n];
        let r = (f32::from(ig.size_px) * 0.5).clamp(0.5, 64.0);
        let blur = GaussianBlurFilter {
            radius_x: r,
            radius_y: r,
        };
        blur.apply_mask(&inv_alpha, &mut blurred, width, height, full_roi);
        let eff_op = (f32::from(ig.opacity_pct.min(100)) / 100.0) * layer_op;
        for ((dst, &ga), &oa) in destination.iter_mut().zip(&blurred).zip(&alpha_buf) {
            if ga == 0 || oa == 0 {
                continue;
            }
            let cov = (f32::from(ga) / 255.0) * (f32::from(oa) / 255.0) * eff_op;
            if cov > 1e-4 {
                *dst = composite_stroke_pixel(*dst, ig.color, cov, ig.blend_mode, false, false);
            }
        }
    }

    // 3d. Gradient Overlay (clipped to original layer alpha)
    if style.gradient_overlay.enabled && style.gradient_overlay.opacity_pct > 0 {
        let go = style.gradient_overlay;
        let mut min_x = w;
        let mut max_x = 0usize;
        let mut min_y = h;
        let mut max_y = 0usize;
        for y in 0..h {
            for x in 0..w {
                if alpha_buf[y * w + x] > 0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        if min_x <= max_x && min_y <= max_y {
            let cx = (min_x + max_x) as f32 * 0.5;
            let cy = (min_y + max_y) as f32 * 0.5;
            let half_w = ((max_x - min_x) as f32 * 0.5).max(0.5);
            let half_h = ((max_y - min_y) as f32 * 0.5).max(0.5);
            let rad = f32::from(go.angle_deg).to_radians();
            let dir_x = rad.cos();
            let dir_y = rad.sin();
            let scale = (f32::from(go.scale_pct.clamp(10, 200)) / 100.0).max(0.1);
            let proj_half = (half_w * dir_x.abs() + half_h * dir_y.abs()).max(0.5) * scale;
            let eff_op = (f32::from(go.opacity_pct.min(100)) / 100.0) * layer_op;
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let idx = y * w + x;
                    let oa = alpha_buf[idx];
                    if oa == 0 {
                        continue;
                    }
                    let proj = (x as f32 - cx) * dir_x + (y as f32 - cy) * dir_y;
                    let mut t = (0.5 + proj / (2.0 * proj_half)).clamp(0.0, 1.0);
                    if go.reverse {
                        t = 1.0 - t;
                    }
                    let rgb = [
                        (f32::from(go.start_color[0]) * (1.0 - t) + f32::from(go.end_color[0]) * t)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        (f32::from(go.start_color[1]) * (1.0 - t) + f32::from(go.end_color[1]) * t)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        (f32::from(go.start_color[2]) * (1.0 - t) + f32::from(go.end_color[2]) * t)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                    ];
                    let cov = (f32::from(oa) / 255.0) * eff_op;
                    if cov > 1e-4 {
                        destination[idx] = composite_stroke_pixel(
                            destination[idx],
                            rgb,
                            cov,
                            go.blend_mode,
                            false,
                            false,
                        );
                    }
                }
            }
        }
    }

    // 3e. Bevel & Emboss (directional highlight/shadow from smoothed alpha heightfield)
    if style.bevel_emboss.enabled
        && style.bevel_emboss.size_px > 0
        && (style.bevel_emboss.highlight_opacity_pct > 0
            || style.bevel_emboss.shadow_opacity_pct > 0)
    {
        let be = style.bevel_emboss;
        let mut heightfield = vec![0u8; n];
        let r = (f32::from(be.size_px) * 0.5).clamp(0.5, 32.0);
        let blur = GaussianBlurFilter {
            radius_x: r,
            radius_y: r,
        };
        blur.apply_mask(&alpha_buf, &mut heightfield, width, height, full_roi);
        let rad = f32::from(be.angle_deg).to_radians();
        let lx = rad.cos();
        let ly = rad.sin();
        let depth = f32::from(be.depth_pct.clamp(1, 500)) / 100.0;
        let hi_op = (f32::from(be.highlight_opacity_pct.min(100)) / 100.0) * layer_op;
        let sh_op = (f32::from(be.shadow_opacity_pct.min(100)) / 100.0) * layer_op;
        for y in 0..h {
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(h - 1);
            for x in 0..w {
                let idx = y * w + x;
                let oa = f32::from(alpha_buf[idx]) / 255.0;
                let mask_w = if be.inner { oa } else { 1.0 - oa };
                if mask_w <= 1e-4 {
                    continue;
                }
                let xm = x.saturating_sub(1);
                let xp = (x + 1).min(w - 1);
                let gx = (f32::from(heightfield[y * w + xp]) - f32::from(heightfield[y * w + xm]))
                    / 255.0;
                let gy = (f32::from(heightfield[yp * w + x]) - f32::from(heightfield[ym * w + x]))
                    / 255.0;
                let dot = (gx * lx + gy * ly) * depth * 3.0;
                if dot > 1e-4 && hi_op > 1e-4 {
                    let cov = dot.min(1.0) * mask_w * hi_op;
                    destination[idx] = composite_stroke_pixel(
                        destination[idx],
                        be.highlight_color,
                        cov,
                        BlendMode::Screen,
                        false,
                        false,
                    );
                } else if dot < -1e-4 && sh_op > 1e-4 {
                    let cov = (-dot).min(1.0) * mask_w * sh_op;
                    destination[idx] = composite_stroke_pixel(
                        destination[idx],
                        be.shadow_color,
                        cov,
                        BlendMode::Multiply,
                        false,
                        false,
                    );
                }
            }
        }
    }

    // 4. Stroke (Outside / Inside / Center)
    if style.stroke.enabled && style.stroke.opacity_pct > 0 && style.stroke.size_px > 0 {
        let st = style.stroke;
        let sz = f32::from(st.size_px);
        let eff_op = (f32::from(st.opacity_pct.min(100)) / 100.0) * layer_op;
        let dist_outside = if matches!(
            st.position,
            StrokeStylePosition::Outside | StrokeStylePosition::Center
        ) {
            Some(compute_2d_edt(&alpha_buf, w, h, true))
        } else {
            None
        };
        let dist_inside = if matches!(
            st.position,
            StrokeStylePosition::Inside | StrokeStylePosition::Center
        ) {
            Some(compute_2d_edt(&alpha_buf, w, h, false))
        } else {
            None
        };
        for (i, dst_px) in destination.iter_mut().enumerate().take(n) {
            let cov = match st.position {
                StrokeStylePosition::Outside => {
                    let d = dist_outside.as_ref().unwrap()[i];
                    if d > 0.0 && d <= sz + 0.5 {
                        (sz + 0.5 - d).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                }
                StrokeStylePosition::Inside => {
                    let d = dist_inside.as_ref().unwrap()[i];
                    if d > 0.0 && d <= sz + 0.5 {
                        (sz + 0.5 - d).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                }
                StrokeStylePosition::Center => {
                    let half = sz * 0.5;
                    let d_out = dist_outside.as_ref().unwrap()[i];
                    let d_in = dist_inside.as_ref().unwrap()[i];
                    let d = if d_out > 0.0 { d_out } else { d_in };
                    if d <= half + 0.5 {
                        (half + 0.5 - d).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                }
            };
            if cov > 1e-4 {
                *dst_px = composite_stroke_pixel(
                    *dst_px,
                    st.color,
                    cov * eff_op,
                    st.blend_mode,
                    false,
                    false,
                );
            }
        }
    }
}

/// True when the document can be flattened by the GPU display path without losing anything.
///
/// Every visible paint-like layer must be a plain top-level stack entry using `Normal` blending
/// at full opacity/fill with no attached mask. Groups, fills, clones, vector layers and any
/// mask/effect force the CPU composite instead.
pub fn is_plain_stack(layers: &[LayerItem]) -> bool {
    if has_live_layer_effects(layers) {
        return false;
    }
    let has_masked_parent = layers.iter().any(|layer| {
        layer.visible && layer.opacity_pct > 0 && layer.parent_id.is_some() && layer.kind.is_mask()
    });
    if has_masked_parent {
        return false;
    }
    layers.iter().all(|layer| {
        if !layer.visible || layer.opacity_pct == 0 || layer.kind.is_mask() {
            return true;
        }
        layer.parent_id.is_none()
            && layer.kind == LayerNodeKind::Paint
            && layer.blend_mode == painter_protocol::BlendMode::Normal
            && layer.opacity_pct == 100
            && layer.fill_pct == 100
    })
}

fn effect(layer: &LayerItem) -> Option<LayerMaskEffect> {
    layer
        .mask_effect
        .or_else(|| LayerMaskEffect::for_kind(layer.kind))
        .filter(|effect| {
            effect.matches_kind(layer.kind)
                && match *effect {
                    LayerMaskEffect::GaussianBlur { radius } => radius > 0,
                    LayerMaskEffect::Transform {
                        x,
                        y,
                        scale_pct,
                        rotation_deg,
                    } => x != 0 || y != 0 || scale_pct != 100 || rotation_deg % 360 != 0,
                }
        })
}

fn apply_effect(rgba: &[u8], width: u32, height: u32, effect: LayerMaskEffect) -> Option<Vec<u8>> {
    match effect {
        LayerMaskEffect::GaussianBlur { radius } if radius > 0 => {
            let radius = f32::from(radius.min(128));
            let mut output = rgba.to_vec();
            GaussianBlurFilter {
                radius_x: radius,
                radius_y: radius,
            }
            .apply_rgba(
                rgba,
                &mut output,
                width,
                height,
                PixelRect {
                    x0: 0,
                    y0: 0,
                    x1: width,
                    y1: height,
                },
            );
            Some(output)
        }
        LayerMaskEffect::Transform {
            x,
            y,
            scale_pct: 100,
            rotation_deg,
        } if rotation_deg % 360 == 0 && (x != 0 || y != 0) => {
            Some(super::transform::resize_canvas_rgba(
                rgba,
                width,
                height,
                width,
                height,
                x.clamp(-(width as i32), width as i32),
                y.clamp(-(height as i32), height as i32),
                [0; 4],
            ))
        }
        LayerMaskEffect::Transform {
            x,
            y,
            scale_pct,
            rotation_deg,
        } if x != 0 || y != 0 || scale_pct != 100 || rotation_deg % 360 != 0 => {
            let blank = vec![0; rgba.len()];
            let mut transform = FloatingTransformSession::from_pasted_rgba(
                0, 0, width, height, &blank, rgba, width, height, x, y, None,
            )?;
            transform.transform.scale_x = f32::from(scale_pct.clamp(1, 1000)) / 100.0;
            transform.transform.scale_y = transform.transform.scale_x;
            transform.transform.angle_rad = f32::from(rotation_deg).to_radians();
            Some(transform.render_transformed_isolated())
        }
        _ => None,
    }
}

/// Composite document content with editable effects applied to each target in stack order.
/// The caller supplies original layer pixels, which are never modified by mask evaluation.
pub fn composite_with_layer_effects<'a>(
    width: u32,
    height: u32,
    layers: &[LayerItem],
    pixels: impl Fn(u64) -> Option<&'a [u8]>,
) -> Vec<u8> {
    struct Stack<'a, F> {
        width: u32,
        height: u32,
        layers: &'a [LayerItem],
        pixels: F,
    }

    /// Straight-alpha source-over with a constant weight (`0..=1`) for a fully opaque source.
    ///
    /// `composite_stroke_pixel` reduces to `out = src * w + dst * (1 - w)` when the source alpha
    /// is 255, which is the overwhelmingly common case for painted layers.
    #[inline]
    fn composite_opaque_weighted(dst: [u8; 4], src: [u8; 4], weight: f32) -> [u8; 4] {
        if weight >= 1.0 {
            return [src[0], src[1], src[2], 255];
        }
        let inv = 1.0 - weight;
        let out_a = weight + f32::from(dst[3]) / 255.0 * inv;
        if out_a <= 1e-5 {
            return [0, 0, 0, 0];
        }
        let mut out = [0u8; 4];
        for c in 0..3 {
            let sc = f32::from(src[c]) / 255.0;
            let dc = f32::from(dst[c]) / 255.0;
            let premul = weight * sc + f32::from(dst[3]) / 255.0 * inv * dc;
            out[c] = ((premul / out_a) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        out[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        out
    }

    impl<'a, F: Fn(u64) -> Option<&'a [u8]>> Stack<'_, F> {
        fn composite(&self, destination: &mut [[u8; 4]], parent: Option<u64>, depth: usize) {
            if depth >= 64 {
                return;
            }
            for layer in self.layers.iter().rev().filter(|layer| {
                layer.parent_id == parent
                    && layer.visible
                    && layer.opacity_pct > 0
                    && !layer.kind.is_mask()
            }) {
                let masks: Vec<_> = self
                    .layers
                    .iter()
                    .rev()
                    .filter(|mask| {
                        mask.parent_id == Some(layer.id)
                            && mask.visible
                            && mask.opacity_pct > 0
                            && (effect(mask).is_some()
                                || mask.kind == LayerNodeKind::TransparencyMask)
                    })
                    .collect();
                if layer.kind.is_group()
                    && masks.is_empty()
                    && layer.pass_through
                    && layer.opacity_pct == 100
                    && layer.fill_pct == 100
                    && layer.blend_mode == painter_protocol::BlendMode::Normal
                {
                    self.composite(destination, Some(layer.id), depth + 1);
                    continue;
                }
                let len = destination.len() * 4;
                // `Cow` lets the common single-mask case borrow the layer buffer and only
                // materialize an owned copy when a mask actually has to rewrite it.
                let mut source: std::borrow::Cow<'_, [u8]> = if layer.kind.is_group() {
                    let mut group = vec![0; len];
                    self.composite(group.as_chunks_mut::<4>().0, Some(layer.id), depth + 1);
                    group.into()
                } else if layer.kind == LayerNodeKind::Fill {
                    layer
                        .fill_rgba
                        .unwrap_or_default()
                        .repeat(destination.len())
                        .into()
                } else if let Some(rgba) = (self.pixels)(layer.clone_source_id.unwrap_or(layer.id))
                    && rgba.len() == len
                {
                    rgba.into()
                } else {
                    continue;
                };
                for mask in masks {
                    let coverage = f32::from(mask.opacity_pct.min(100)) / 100.0;
                    let bitmap = (self.pixels)(mask.id).filter(|raw| raw.len() == len);
                    if let Some(effect) = effect(mask) {
                        if let Some(output) = apply_effect(&source, self.width, self.height, effect)
                        {
                            for (index, (dst, new)) in source
                                .to_mut()
                                .as_chunks_mut::<4>()
                                .0
                                .iter_mut()
                                .zip(output.as_chunks::<4>().0)
                                .enumerate()
                            {
                                let weight = coverage
                                    * bitmap.map_or(1.0, |bitmap| {
                                        let [gray, _, _, alpha] = bitmap.as_chunks::<4>().0[index];
                                        f32::from(gray) * f32::from(alpha) / 65_025.0
                                    });
                                *dst = interpolate_rgba(*dst, *new, weight);
                            }
                        }
                    } else if let Some(bitmap) = bitmap {
                        for (dst, mask) in source
                            .to_mut()
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(bitmap.as_chunks::<4>().0)
                        {
                            let amount = f32::from(mask[0]) * f32::from(mask[3]) / 65_025.0;
                            dst[3] = (f32::from(dst[3]) * (1.0 - coverage * (1.0 - amount))).round()
                                as u8;
                        }
                    }
                }
                if let Some(style) = layer.style.as_ref().filter(|s| s.has_any_effect()) {
                    composite_styled_layer(
                        destination,
                        source.as_chunks::<4>().0,
                        self.width,
                        self.height,
                        layer,
                        style,
                    );
                    continue;
                }
                let opacity_num =
                    u32::from(layer.opacity_pct.min(100)) * u32::from(layer.fill_pct.min(100));
                let opacity = opacity_num as f32 / 10_000.0;
                let exact_opacity_u8 = (opacity_num * 255).is_multiple_of(10_000);
                let opacity_u8 = ((opacity_num * 255) / 10_000) as u8;
                let is_normal = layer.blend_mode == painter_protocol::BlendMode::Normal;
                let blend_mode = layer.blend_mode;
                let blend_chunk = |dst_chunk: &mut [[u8; 4]], src_chunk: &[[u8; 4]]| {
                    for (dst, &[r, g, b, a]) in dst_chunk.iter_mut().zip(src_chunk) {
                        if a == 0 && (is_normal || dst[3] == 0) {
                            continue;
                        }
                        if is_normal && a == 255 {
                            *dst = composite_opaque_weighted(*dst, [r, g, b, 255], opacity);
                        } else if exact_opacity_u8 {
                            *dst = composite_layer_pixel_u8(
                                *dst,
                                [r, g, b, a],
                                opacity_u8,
                                blend_mode,
                            );
                        } else {
                            *dst = composite_stroke_pixel(
                                *dst,
                                [r, g, b],
                                f32::from(a) / 255.0 * opacity,
                                blend_mode,
                                false,
                                false,
                            );
                        }
                    }
                };
                let src_px = source.as_chunks::<4>().0;
                if destination.len() >= 16_384 {
                    destination
                        .par_chunks_mut(4096)
                        .zip(src_px.par_chunks(4096))
                        .for_each(|(d, s)| blend_chunk(d, s));
                } else {
                    blend_chunk(destination, src_px);
                }
            }
        }
    }

    let stack = Stack {
        width,
        height,
        layers,
        pixels,
    };
    let mut result = vec![0; width as usize * height as usize * 4];
    stack.composite(result.as_chunks_mut::<4>().0, None, 0);
    result
}

/// Incremental dirty-rect compositor for fast partial updates (`O(dirty_area)`) when no spatial
/// effect (`GaussianBlur` / `TransformMask` / `fx`) extends beyond `dirty_rect`.
/// Falls back transparently to full compositing + rect copy when spatial effects are active,
/// guaranteeing byte-identical results in all cases.
pub fn composite_with_layer_effects_in_rect<'a>(
    width: u32,
    height: u32,
    layers: &[LayerItem],
    pixels: impl Fn(u64) -> Option<&'a [u8]>,
    dirty_rect: PixelRect,
    dst_rgba: &mut [u8],
) -> Option<PixelRect> {
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if dst_rgba.len() != expected || width == 0 || height == 0 {
        return None;
    }
    let rect = PixelRect::from_clamped(
        dirty_rect.x0 as i32,
        dirty_rect.y0 as i32,
        dirty_rect.x1 as i32,
        dirty_rect.y1 as i32,
        width,
        height,
    )?;

    let has_spatial = layers.iter().any(|l| {
        l.visible
            && l.opacity_pct > 0
            && (effect(l).is_some()
                || l.kind.is_group()
                || l.kind == LayerNodeKind::TransparencyMask
                || l.style
                    .as_ref()
                    .is_some_and(LayerStyleConfig::has_any_effect))
    });

    let cw = width as usize;
    let rw = rect.width() as usize;
    if has_spatial {
        let full = composite_with_layer_effects(width, height, layers, pixels);
        for y in rect.y0..rect.y1 {
            let off = ((y as usize) * cw + (rect.x0 as usize)) * 4;
            dst_rgba[off..off + rw * 4].copy_from_slice(&full[off..off + rw * 4]);
        }
        return Some(rect);
    }

    // Fast path: clear & composite strictly within `rect`!
    for y in rect.y0..rect.y1 {
        let off = ((y as usize) * cw + (rect.x0 as usize)) * 4;
        dst_rgba[off..off + rw * 4].fill(0);
    }
    for layer in layers.iter().rev().filter(|layer| {
        layer.parent_id.is_none() && layer.visible && layer.opacity_pct > 0 && !layer.kind.is_mask()
    }) {
        let opacity_num =
            u32::from(layer.opacity_pct.min(100)) * u32::from(layer.fill_pct.min(100));
        let opacity = opacity_num as f32 / 10_000.0;
        let exact_opacity_u8 = (opacity_num * 255).is_multiple_of(10_000);
        let opacity_u8 = ((opacity_num * 255) / 10_000) as u8;
        let blend_mode = layer.blend_mode;

        if layer.kind == LayerNodeKind::Fill {
            let [r, g, b, a] = layer.fill_rgba.unwrap_or_default();
            if a == 0 {
                continue;
            }
            for y in rect.y0..rect.y1 {
                let row_off = ((y as usize) * cw + (rect.x0 as usize)) * 4;
                let row = dst_rgba[row_off..row_off + rw * 4].as_chunks_mut::<4>().0;
                for dst in row {
                    *dst = if exact_opacity_u8 {
                        composite_layer_pixel_u8(*dst, [r, g, b, a], opacity_u8, blend_mode)
                    } else {
                        composite_stroke_pixel(
                            *dst,
                            [r, g, b],
                            f32::from(a) / 255.0 * opacity,
                            blend_mode,
                            false,
                            false,
                        )
                    };
                }
            }
            continue;
        }

        let Some(src_rgba) = pixels(layer.clone_source_id.unwrap_or(layer.id)) else {
            continue;
        };
        if src_rgba.len() != expected {
            continue;
        }
        let is_normal = blend_mode == painter_protocol::BlendMode::Normal;
        for y in rect.y0..rect.y1 {
            let row_off = ((y as usize) * cw + (rect.x0 as usize)) * 4;
            let dst_row = dst_rgba[row_off..row_off + rw * 4].as_chunks_mut::<4>().0;
            let src_row = src_rgba[row_off..row_off + rw * 4].as_chunks::<4>().0;
            for (dst, &[r, g, b, a]) in dst_row.iter_mut().zip(src_row) {
                if a == 0 && (is_normal || dst[3] == 0) {
                    continue;
                }
                *dst = if exact_opacity_u8 {
                    composite_layer_pixel_u8(*dst, [r, g, b, a], opacity_u8, blend_mode)
                } else {
                    composite_stroke_pixel(
                        *dst,
                        [r, g, b],
                        f32::from(a) / 255.0 * opacity,
                        blend_mode,
                        false,
                        false,
                    )
                };
            }
        }
    }
    Some(rect)
}

/// 3-Layer Split Cache (`below_rgba` + live `active_layer_id` + `above` layers) for accelerating
/// incremental painting or live edits on deep multi-layer documents (30–50+ layers) without
/// re-blending static layers below the active layer on every stroke dab.
#[derive(Debug, Clone)]
pub struct SplitLayerCache {
    pub width: u32,
    pub height: u32,
    pub active_layer_id: u64,
    pub below_rgba: Vec<u8>,
    /// Indices into `layers` (bottom-to-top) strictly above `active_layer_id`.
    pub above_indices: Vec<usize>,
}

impl SplitLayerCache {
    /// Build a 3-layer split cache for a flat top-level stack (no groups/masks/spatial `fx`)
    /// around `active_layer_id`. Returns `None` when the stack has groups, masks, or spatial `fx`
    /// that require full tree evaluation.
    pub fn build<'a>(
        width: u32,
        height: u32,
        layers: &[LayerItem],
        active_layer_id: u64,
        layer_pixels: impl Fn(u64) -> Option<&'a [u8]>,
    ) -> Option<Self> {
        if has_live_layer_effects(layers)
            || layers
                .iter()
                .any(|l| l.parent_id.is_some() || l.kind == LayerNodeKind::Group)
        {
            return None;
        }
        let active_pos = layers.iter().position(|l| l.id == active_layer_id)?;
        // `layers` is top-to-bottom: indices > active_pos are BELOW; indices < active_pos are ABOVE.
        let below_slice = &layers[(active_pos + 1)..];
        let below_rgba = composite_with_layer_effects(width, height, below_slice, layer_pixels);
        let above_indices: Vec<usize> = (0..active_pos).rev().collect();
        Some(Self {
            width,
            height,
            active_layer_id,
            below_rgba,
            above_indices,
        })
    }

    /// Composite `below_rgba + active_layer + above_layers` strictly inside `dirty_rect`, writing
    /// directly into `dst` (full-document RGBA buffer).
    pub fn composite_dirty_rect<'a>(
        &self,
        layers: &[LayerItem],
        layer_pixels: impl Fn(u64) -> Option<&'a [u8]>,
        dirty_rect: PixelRect,
        dst: &mut [u8],
    ) -> Option<PixelRect> {
        let rect = PixelRect {
            x0: dirty_rect.x0.min(self.width),
            y0: dirty_rect.y0.min(self.height),
            x1: dirty_rect.x1.min(self.width),
            y1: dirty_rect.y1.min(self.height),
        };
        if rect.is_empty() || dst.len() != (self.width as usize) * (self.height as usize) * 4 {
            return None;
        }
        let active_layer = layers.iter().find(|l| l.id == self.active_layer_id)?;
        let w = self.width as usize;
        let stride = w * 4;
        for y in rect.y0..rect.y1 {
            let off = y as usize * stride + rect.x0 as usize * 4;
            let len = (rect.x1 - rect.x0) as usize * 4;
            dst[off..off + len].copy_from_slice(&self.below_rgba[off..off + len]);
        }
        let mut to_blend: Vec<&LayerItem> = Vec::with_capacity(1 + self.above_indices.len());
        to_blend.push(active_layer);
        for &idx in &self.above_indices {
            if let Some(l) = layers.get(idx) {
                to_blend.push(l);
            }
        }
        for layer in to_blend {
            if !layer.visible || layer.opacity_pct == 0 {
                continue;
            }
            let Some(src) = layer_pixels(layer.id) else {
                continue;
            };
            if src.len() != dst.len() {
                continue;
            }
            let opacity_num = u32::from(layer.opacity_pct.min(100)) * 255;
            let exact_opacity_u8 = opacity_num.is_multiple_of(100);
            let opacity_u8 = (opacity_num / 100) as u8;
            let opacity = f32::from(layer.opacity_pct.min(100)) / 100.0;
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let off = (y as usize * w + x as usize) * 4;
                    let s = [src[off], src[off + 1], src[off + 2], src[off + 3]];
                    if s[3] == 0 {
                        continue;
                    }
                    let d = [dst[off], dst[off + 1], dst[off + 2], dst[off + 3]];
                    let out = if exact_opacity_u8 {
                        composite_layer_pixel_u8(d, s, opacity_u8, layer.blend_mode)
                    } else {
                        composite_stroke_pixel(
                            d,
                            [s[0], s[1], s[2]],
                            f32::from(s[3]) / 255.0 * opacity,
                            layer.blend_mode,
                            false,
                            false,
                        )
                    };
                    dst[off..off + 4].copy_from_slice(&out);
                }
            }
        }
        Some(rect)
    }
}

fn interpolate_rgba(before: [u8; 4], after: [u8; 4], t: f32) -> [u8; 4] {
    if t >= 1.0 {
        return after;
    }
    if t <= 0.0 {
        return before;
    }
    let a = f32::from(before[3]) * (1.0 - t);
    let b = f32::from(after[3]) * t;
    let alpha = a + b;
    if alpha <= f32::EPSILON {
        return [0; 4];
    }
    let mut output = [0; 4];
    for channel in 0..3 {
        output[channel] = ((f32::from(before[channel]) * a + f32::from(after[channel]) * b) / alpha)
            .round() as u8;
    }
    output[3] = alpha.round() as u8;
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_and_filter_masks_apply_to_a_group_without_changing_source() {
        let group = LayerItem::new_of_kind(1, LayerNodeKind::Group, "Group", None);
        let paint = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Paint", Some(1));
        let mut transform =
            LayerItem::new_of_kind(3, LayerNodeKind::TransformMask, "Shift", Some(1));
        let filter = LayerItem::new_of_kind(4, LayerNodeKind::FilterMask, "Blur", Some(1));
        transform.mask_effect = Some(LayerMaskEffect::Transform {
            x: 4,
            y: 0,
            scale_pct: 100,
            rotation_deg: 0,
        });
        let (w, h) = (32, 24);
        let source_index = (12 * w + 10) as usize;
        let mut pixels = vec![0; (w * h * 4) as usize];
        pixels.as_chunks_mut::<4>().0[source_index] = [200, 64, 32, 255];
        let render = |layers: &[LayerItem]| {
            composite_with_layer_effects(w, h, layers, |id| (id == 2).then_some(pixels.as_slice()))
        };
        let shifted = render(&[group.clone(), transform.clone(), paint.clone()]);
        assert_eq!(
            shifted.as_chunks::<4>().0[source_index + 4],
            [200, 64, 32, 255]
        );
        assert_eq!(shifted.as_chunks::<4>().0[source_index], [0; 4]);
        let both = render(&[group, transform, filter, paint]);
        let both = both.as_chunks::<4>().0;
        assert!(both[source_index + 4][3] < 255);
        assert!(both[source_index + 5][3] > 0);
        assert_eq!(pixels.as_chunks::<4>().0[source_index], [200, 64, 32, 255]);
    }

    /// Reference implementation: the original per-pixel `composite_stroke_pixel` loop.
    fn reference_composite(
        width: u32,
        height: u32,
        layers: &[LayerItem],
        pixels: impl Fn(u64) -> Option<&'static [u8]>,
    ) -> Vec<u8> {
        fn walk(
            width: u32,
            height: u32,
            layers: &[LayerItem],
            pixels: &impl Fn(u64) -> Option<&'static [u8]>,
            destination: &mut [[u8; 4]],
            parent: Option<u64>,
            depth: usize,
        ) {
            if depth >= 64 {
                return;
            }
            for layer in layers.iter().rev().filter(|layer| {
                layer.parent_id == parent
                    && layer.visible
                    && layer.opacity_pct > 0
                    && !layer.kind.is_mask()
            }) {
                let masks: Vec<_> = layers
                    .iter()
                    .rev()
                    .filter(|mask| {
                        mask.parent_id == Some(layer.id)
                            && mask.visible
                            && mask.opacity_pct > 0
                            && (effect(mask).is_some()
                                || mask.kind == LayerNodeKind::TransparencyMask)
                    })
                    .collect();
                if layer.kind.is_group()
                    && masks.is_empty()
                    && layer.pass_through
                    && layer.opacity_pct == 100
                    && layer.fill_pct == 100
                    && layer.blend_mode == painter_protocol::BlendMode::Normal
                {
                    walk(
                        width,
                        height,
                        layers,
                        pixels,
                        destination,
                        Some(layer.id),
                        depth + 1,
                    );
                    continue;
                }
                let len = destination.len() * 4;
                let mut source = if layer.kind.is_group() {
                    let mut group = vec![0; len];
                    walk(
                        width,
                        height,
                        layers,
                        pixels,
                        group.as_chunks_mut::<4>().0,
                        Some(layer.id),
                        depth + 1,
                    );
                    group
                } else if layer.kind == LayerNodeKind::Fill {
                    layer
                        .fill_rgba
                        .unwrap_or_default()
                        .repeat(destination.len())
                } else if let Some(rgba) = pixels(layer.clone_source_id.unwrap_or(layer.id))
                    && rgba.len() == len
                {
                    rgba.to_vec()
                } else {
                    continue;
                };
                for mask in masks {
                    let coverage = f32::from(mask.opacity_pct.min(100)) / 100.0;
                    let bitmap = pixels(mask.id).filter(|raw| raw.len() == len);
                    if let Some(effect) = effect(mask) {
                        if let Some(output) = apply_effect(&source, width, height, effect) {
                            for (index, (dst, new)) in source
                                .as_chunks_mut::<4>()
                                .0
                                .iter_mut()
                                .zip(output.as_chunks::<4>().0)
                                .enumerate()
                            {
                                let weight = coverage
                                    * bitmap.map_or(1.0, |bitmap| {
                                        let [gray, _, _, alpha] = bitmap.as_chunks::<4>().0[index];
                                        f32::from(gray) * f32::from(alpha) / 65_025.0
                                    });
                                *dst = interpolate_rgba(*dst, *new, weight);
                            }
                        }
                    } else if let Some(bitmap) = bitmap {
                        for (dst, mask) in source
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(bitmap.as_chunks::<4>().0)
                        {
                            let amount = f32::from(mask[0]) * f32::from(mask[3]) / 65_025.0;
                            dst[3] = (f32::from(dst[3]) * (1.0 - coverage * (1.0 - amount))).round()
                                as u8;
                        }
                    }
                }
                let opacity = f32::from(layer.opacity_pct.min(100))
                    * f32::from(layer.fill_pct.min(100))
                    / 10_000.0;
                for (dst, &[r, g, b, a]) in destination.iter_mut().zip(source.as_chunks::<4>().0) {
                    *dst = composite_stroke_pixel(
                        *dst,
                        [r, g, b],
                        f32::from(a) / 255.0 * opacity,
                        layer.blend_mode,
                        false,
                        false,
                    );
                }
            }
        }
        let mut result = vec![0; width as usize * height as usize * 4];
        walk(
            width,
            height,
            layers,
            &pixels,
            result.as_chunks_mut::<4>().0,
            None,
            0,
        );
        result
    }

    fn sample_buffer(width: u32, height: u32, seed: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        let mut state = seed | 1;
        for _ in 0..(width * height) {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            out.push((state >> 24) as u8);
            out.push((state >> 16) as u8);
            out.push((state >> 8) as u8);
            // Vary alpha so partially transparent sources are covered too.
            out.push(((state >> 3) & 0xFF) as u8);
        }
        out
    }

    #[test]
    fn fast_paths_match_reference_pixel_for_pixel() {
        let (w, h) = (17, 13);
        let bottom = sample_buffer(w, h, 11);
        let top = sample_buffer(w, h, 29);
        let mask = sample_buffer(w, h, 47);
        let lookup = |id: u64| -> Option<&'static [u8]> {
            match id {
                1 => Some(Box::leak(bottom.clone().into_boxed_slice())),
                2 => Some(Box::leak(top.clone().into_boxed_slice())),
                3 => Some(Box::leak(mask.clone().into_boxed_slice())),
                _ => None,
            }
        };

        let mut cases: Vec<Vec<LayerItem>> = Vec::new();
        for blend in [
            painter_protocol::BlendMode::Normal,
            painter_protocol::BlendMode::Multiply,
            painter_protocol::BlendMode::Screen,
            painter_protocol::BlendMode::Difference,
        ] {
            let mut a = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Bottom", None);
            a.opacity_pct = 100;
            let mut b = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Top", None);
            b.blend_mode = blend;
            b.opacity_pct = 73;
            cases.push(vec![a.clone(), b.clone()]);
            // Same pair with a transparency mask on the top layer.
            let mut m = LayerItem::new_of_kind(3, LayerNodeKind::TransparencyMask, "Mask", Some(2));
            m.opacity_pct = 61;
            cases.push(vec![a.clone(), b.clone(), m.clone()]);
            // Group with pass-through and a nested layer.
            let mut group = LayerItem::new_of_kind(4, LayerNodeKind::Group, "Group", None);
            group.pass_through = true;
            let mut nested = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Nested", Some(4));
            nested.blend_mode = blend;
            cases.push(vec![a.clone(), group, nested]);
        }

        for layers in cases {
            let fast = composite_with_layer_effects(w, h, &layers, lookup);
            let slow = reference_composite(w, h, &layers, lookup);
            assert_eq!(fast, slow, "layers: {layers:?}");
        }
    }

    #[test]
    fn plain_stack_detection_matches_gpu_safe_criteria() {
        let mut base = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Base", None);
        assert!(is_plain_stack(&[base.clone()]));

        base.fill_pct = 50;
        assert!(!is_plain_stack(&[base.clone()]), "fill % needs CPU");

        base.fill_pct = 100;
        base.opacity_pct = 60;
        assert!(!is_plain_stack(&[base.clone()]), "layer opacity needs CPU");

        base.opacity_pct = 100;
        base.blend_mode = painter_protocol::BlendMode::Multiply;
        assert!(!is_plain_stack(&[base.clone()]), "blend needs CPU");

        base.blend_mode = painter_protocol::BlendMode::Normal;
        base.kind = LayerNodeKind::Fill;
        assert!(!is_plain_stack(&[base.clone()]), "fills need CPU");

        let group = LayerItem::new_of_kind(5, LayerNodeKind::Group, "G", None);
        let nested = LayerItem::new_of_kind(6, LayerNodeKind::Paint, "N", Some(5));
        assert!(!is_plain_stack(&[group, nested]), "groups need CPU");
    }

    #[test]
    fn layer_style_fx_blend_if_and_channel_mask_render_accurately() {
        let w = 24u32;
        let h = 24u32;
        let mut bg_buf = vec![0u8; (w * h * 4) as usize];
        for px in bg_buf.as_chunks_mut::<4>().0 {
            *px = [20, 40, 200, 255];
        }
        let mut fg_buf = vec![0u8; (w * h * 4) as usize];
        for y in 8..16 {
            for x in 8..16 {
                let off = ((y * w + x) * 4) as usize;
                fg_buf[off..off + 4].copy_from_slice(&[240, 240, 240, 255]);
            }
        }
        let bg = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "BG", None);
        let mut fg = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "FG", None);
        fg.fill_pct = 0; // Fill 0% hides raw pixels while keeping fx visible!
        let mut style = LayerStyleConfig::default();
        style.color_overlay.enabled = true;
        style.color_overlay.color = [255, 0, 0];
        style.color_overlay.opacity_pct = 100;
        style.stroke.enabled = true;
        style.stroke.color = [0, 255, 0];
        style.stroke.size_px = 2;
        style.stroke.position = StrokeStylePosition::Outside;
        fg.style = Some(style);
        assert!(!is_plain_stack(&[fg.clone(), bg.clone()]));

        let out = composite_with_layer_effects(w, h, &[fg, bg], |id| match id {
            1 => Some(&bg_buf),
            2 => Some(&fg_buf),
            _ => None,
        });
        // Center pixel (12, 12) gets pure red Color Overlay despite fill_pct == 0
        let c_off = ((12 * w + 12) * 4) as usize;
        assert_eq!(&out[c_off..c_off + 4], &[255, 0, 0, 255]);
        // Pixel 1px outside box (7, 12) gets green Outside Stroke
        let s_off = ((12 * w + 7) * 4) as usize;
        assert_eq!(&out[s_off..s_off + 4], &[0, 255, 0, 255]);

        // Blend If split range factor check
        let range = BlendIfRange {
            black_min: 50,
            black_max: 150,
            white_min: 200,
            white_max: 250,
        };
        assert_eq!(evaluate_blend_if_factor(40, range), 0.0);
        assert!((evaluate_blend_if_factor(100, range) - 0.5).abs() < 1e-4);
        assert_eq!(evaluate_blend_if_factor(175, range), 1.0);
        assert!((evaluate_blend_if_factor(225, range) - 0.5).abs() < 1e-4);
        assert_eq!(evaluate_blend_if_factor(255, range), 0.0);
    }

    #[test]
    fn dirty_rect_compositor_matches_full_composite_and_preserves_outside() {
        let w = 16u32;
        let h = 16u32;
        let mut l1_px = vec![0u8; (w * h * 4) as usize];
        let mut l2_px = vec![0u8; (w * h * 4) as usize];
        for px in l1_px.as_chunks_mut::<4>().0 {
            *px = [100, 150, 200, 255];
        }
        for px in l2_px.as_chunks_mut::<4>().0 {
            *px = [200, 80, 40, 180];
        }
        let l1 = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "L1", None);
        let mut l2 = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "L2", None);
        l2.blend_mode = painter_protocol::BlendMode::Multiply;
        let layers = [l2, l1];
        let get = |id: u64| match id {
            1 => Some(l1_px.as_slice()),
            2 => Some(l2_px.as_slice()),
            _ => None,
        };
        let full = composite_with_layer_effects(w, h, &layers, get);
        let mut partial = vec![99u8; (w * h * 4) as usize];
        let rect = PixelRect {
            x0: 4,
            y0: 4,
            x1: 12,
            y1: 12,
        };
        assert_eq!(
            composite_with_layer_effects_in_rect(w, h, &layers, get, rect, &mut partial),
            Some(rect)
        );
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                if (4..12).contains(&x) && (4..12).contains(&y) {
                    assert_eq!(&partial[off..off + 4], &full[off..off + 4]);
                } else {
                    assert_eq!(&partial[off..off + 4], &[99, 99, 99, 99]);
                }
            }
        }
    }

    #[test]
    fn gradient_overlay_and_bevel_emboss_render_accurately() {
        let (w, h) = (32u32, 32u32);
        let mut style = LayerStyleConfig::default();
        style.gradient_overlay.enabled = true;
        style.gradient_overlay.start_color = [255, 0, 0];
        style.gradient_overlay.end_color = [0, 0, 255];
        style.gradient_overlay.angle_deg = 0; // left -> right
        style.bevel_emboss.enabled = true;
        style.bevel_emboss.size_px = 4;
        style.bevel_emboss.angle_deg = 0;

        let mut layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "L1", None);
        layer.style = Some(style);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 6..26 {
            for x in 6..26 {
                let off = ((y * w + x) * 4) as usize;
                px[off..off + 4].copy_from_slice(&[128, 128, 128, 255]);
            }
        }
        let out = composite_with_layer_effects(w, h, &[layer], |_| Some(px.as_slice()));
        // Left side of square (x=8, y=16) should be predominantly red; right side (x=23, y=16) blue.
        let left_off = ((16 * w + 8) * 4) as usize;
        let right_off = ((16 * w + 23) * 4) as usize;
        assert!(
            out[left_off] > out[left_off + 2],
            "left={:?}",
            &out[left_off..left_off + 4]
        );
        assert!(
            out[right_off + 2] > out[right_off],
            "right={:?}",
            &out[right_off..right_off + 4]
        );
    }

    #[test]
    fn split_layer_cache_matches_full_composite_for_dirty_rect() {
        let (w, h) = (16u32, 16u32);
        let mut l1_px = vec![0u8; (w * h * 4) as usize];
        let mut l2_px = vec![0u8; (w * h * 4) as usize];
        let mut l3_px = vec![0u8; (w * h * 4) as usize];
        for px in l1_px.as_chunks_mut::<4>().0 {
            *px = [60, 120, 200, 255];
        }
        for px in l2_px.as_chunks_mut::<4>().0 {
            *px = [220, 90, 40, 160];
        }
        for px in l3_px.as_chunks_mut::<4>().0 {
            *px = [40, 200, 100, 120];
        }
        let l1 = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Bottom", None);
        let mut l2 = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Middle", None);
        l2.blend_mode = BlendMode::Multiply;
        let mut l3 = LayerItem::new_of_kind(3, LayerNodeKind::Paint, "Top", None);
        l3.blend_mode = BlendMode::Screen;
        let layers = [l3, l2, l1];
        let get = |id: u64| match id {
            1 => Some(l1_px.as_slice()),
            2 => Some(l2_px.as_slice()),
            3 => Some(l3_px.as_slice()),
            _ => None,
        };
        let cache = SplitLayerCache::build(w, h, &layers, 2, get).expect("split cache");
        let full = composite_with_layer_effects(w, h, &layers, get);
        let mut partial = vec![77u8; (w * h * 4) as usize];
        let rect = PixelRect {
            x0: 3,
            y0: 3,
            x1: 11,
            y1: 11,
        };
        assert_eq!(
            cache.composite_dirty_rect(&layers, get, rect, &mut partial),
            Some(rect)
        );
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                if (3..11).contains(&x) && (3..11).contains(&y) {
                    assert_eq!(&partial[off..off + 4], &full[off..off + 4]);
                } else {
                    assert_eq!(&partial[off..off + 4], &[77, 77, 77, 77]);
                }
            }
        }
    }
}
