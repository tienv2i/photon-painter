//! Unified pixel blending, Alpha Lock, and Eraser math shared across Brush, Fill, Merge, and Compositor.

use painter_protocol::BlendMode;

/// Divide `x` (in `0..=65_535`) by `255` with nearest-integer rounding (`(x + 127) / 255`).
#[inline]
fn div255(x: u32) -> u32 {
    (x + 128 + ((x + 128) >> 8)) >> 8
}

/// Evaluate a single RGB channel blend in `[0, 255]` using integer arithmetic.
#[inline]
pub fn blend_channel_u8(mode: BlendMode, src: u8, dst: u8) -> u8 {
    let s = u32::from(src);
    let d = u32::from(dst);
    match mode {
        BlendMode::Normal => src,
        BlendMode::Multiply => div255(s * d) as u8,
        BlendMode::Screen => (255 - div255((255 - s) * (255 - d))) as u8,
        BlendMode::Overlay => {
            if d < 128 {
                div255(2 * s * d) as u8
            } else {
                (255 - div255(2 * (255 - s) * (255 - d))) as u8
            }
        }
        BlendMode::Darken => src.min(dst),
        BlendMode::Lighten => src.max(dst),
        BlendMode::SoftLight => {
            // (1 - 2*s)*d^2 + 2*s*d = d * (255*d + 2*s*(255 - d)) / 255^2
            let num = d * (255 * d + 2 * s * (255 - d));
            ((num + 32_512) / 65_025) as u8
        }
        BlendMode::Difference => src.abs_diff(dst),
        BlendMode::ColorBurn => {
            if d == 255 {
                255
            } else {
                let inv_d = 255 - d;
                match (inv_d * 255 + (s >> 1)).checked_div(s) {
                    Some(q) => 255u32.saturating_sub(q) as u8,
                    None => 0,
                }
            }
        }
        BlendMode::LinearBurn => (s + d).saturating_sub(255) as u8,
        BlendMode::ColorDodge => {
            if d == 0 {
                0
            } else if s == 255 {
                255
            } else {
                let inv_s = 255 - s;
                ((d * 255 + (inv_s >> 1)) / inv_s).min(255) as u8
            }
        }
        BlendMode::LinearDodge => (s + d).min(255) as u8,
        BlendMode::HardLight => {
            if s < 128 {
                div255(2 * s * d) as u8
            } else {
                (255 - div255(2 * (255 - s) * (255 - d))) as u8
            }
        }
        BlendMode::Exclusion => (s + d).saturating_sub(2 * div255(s * d)).min(255) as u8,
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => src,
    }
}

#[inline]
fn lum(c: [f32; 3]) -> f32 {
    0.30 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[inline]
fn clip_color(mut c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 {
        let denom = (l - n).max(1e-6);
        for ch in &mut c {
            *ch = l + ((*ch - l) * l) / denom;
        }
    }
    if x > 1.0 {
        let denom = (x - l).max(1e-6);
        for ch in &mut c {
            *ch = l + ((*ch - l) * (1.0 - l)) / denom;
        }
    }
    [
        c[0].clamp(0.0, 1.0),
        c[1].clamp(0.0, 1.0),
        c[2].clamp(0.0, 1.0),
    ]
}

#[inline]
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

#[inline]
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

#[inline]
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    if c[idx[0]] > c[idx[1]] {
        idx.swap(0, 1);
    }
    if c[idx[1]] > c[idx[2]] {
        idx.swap(1, 2);
    }
    if c[idx[0]] > c[idx[1]] {
        idx.swap(0, 1);
    }
    let mut out = [0.0f32; 3];
    let c_min = c[idx[0]];
    let c_mid = c[idx[1]];
    let c_max = c[idx[2]];
    if c_max > c_min {
        out[idx[1]] = ((c_mid - c_min) * s) / (c_max - c_min);
        out[idx[2]] = s;
    }
    out
}

/// Evaluate RGB blend in `[0.0, 1.0]` for both separable and non-separable (`Hue`, `Saturation`,
/// `Color`, `Luminosity`) W3C/Photoshop blend modes.
#[inline]
pub fn blend_rgb_f32(mode: BlendMode, src: [f32; 3], dst: [f32; 3]) -> [f32; 3] {
    match mode {
        BlendMode::Hue => set_lum(set_sat(src, sat(dst)), lum(dst)),
        BlendMode::Saturation => set_lum(set_sat(dst, sat(src)), lum(dst)),
        BlendMode::Color => set_lum(src, lum(dst)),
        BlendMode::Luminosity => set_lum(dst, lum(src)),
        _ => [
            blend_channel(mode, src[0], dst[0]),
            blend_channel(mode, src[1], dst[1]),
            blend_channel(mode, src[2], dst[2]),
        ],
    }
}

/// Composite a straight-RGBA source pixel `src` with layer `opacity_u8` (`0..=255`)
/// over a straight-RGBA destination pixel `dst` using Porter-Duff `SrcOver` and `mode`.
#[inline]
pub fn composite_layer_pixel_u8(
    dst: [u8; 4],
    src: [u8; 4],
    opacity_u8: u8,
    mode: BlendMode,
) -> [u8; 4] {
    let sa65 = u32::from(src[3]) * u32::from(opacity_u8);
    if sa65 == 0 {
        return dst;
    }
    let da = u32::from(dst[3]);
    if da == 0 {
        return [src[0], src[1], src[2], div255(sa65) as u8];
    }
    if mode.is_non_separable() {
        return composite_stroke_pixel(
            dst,
            [src[0], src[1], src[2]],
            (sa65 as f32) / 65_025.0,
            mode,
            false,
            false,
        );
    }

    if sa65 == 65_025 && da == 255 {
        return [
            blend_channel_u8(mode, src[0], dst[0]),
            blend_channel_u8(mode, src[1], dst[1]),
            blend_channel_u8(mode, src[2], dst[2]),
            255,
        ];
    }

    if sa65 == 65_025 {
        let inv_da = 255 - da;
        let mut out = [0u8; 4];
        for c in 0..3 {
            let bc = u32::from(blend_channel_u8(mode, src[c], dst[c]));
            out[c] = div255(inv_da * u32::from(src[c]) + da * bc) as u8;
        }
        out[3] = 255;
        return out;
    }

    if da == 255 {
        let inv_sa65 = 65_025 - sa65;
        let mut out = [0u8; 4];
        for c in 0..3 {
            let bc = u32::from(blend_channel_u8(mode, src[c], dst[c]));
            out[c] = ((sa65 * bc + inv_sa65 * u32::from(dst[c]) + 32_512) / 65_025) as u8;
        }
        out[3] = 255;
        return out;
    }

    let inv_sa65 = 65_025 - sa65;
    let inv_da = 255 - da;
    let out_a_num = sa65 * 255 + da * inv_sa65;
    let half_a = out_a_num >> 1;
    let mut out = [0u8; 4];
    for c in 0..3 {
        let s = u32::from(src[c]);
        let d = u32::from(dst[c]);
        let bc = u32::from(blend_channel_u8(mode, src[c], dst[c]));
        let premul = sa65 * (inv_da * s + da * bc) + da * inv_sa65 * d;
        out[c] = ((premul + half_a) / out_a_num) as u8;
    }
    out[3] = ((out_a_num + 32_512) / 65_025) as u8;
    out
}

/// Evaluate a single RGB channel blend in `[0.0, 1.0]`.
#[inline]
pub fn blend_channel(mode: BlendMode, src: f32, dst: f32) -> f32 {
    match mode {
        BlendMode::Normal => src,
        BlendMode::Multiply => src * dst,
        BlendMode::Screen => 1.0 - (1.0 - src) * (1.0 - dst),
        BlendMode::Overlay => {
            if dst < 0.5 {
                2.0 * src * dst
            } else {
                1.0 - 2.0 * (1.0 - src) * (1.0 - dst)
            }
        }
        BlendMode::Darken => src.min(dst),
        BlendMode::Lighten => src.max(dst),
        BlendMode::SoftLight => (1.0 - 2.0 * src) * dst * dst + 2.0 * src * dst,
        BlendMode::Difference => (dst - src).abs(),
        BlendMode::ColorBurn => {
            if dst >= 1.0 {
                1.0
            } else if src <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - dst) / src).min(1.0)
            }
        }
        BlendMode::LinearBurn => (src + dst - 1.0).max(0.0),
        BlendMode::ColorDodge => {
            if dst <= 0.0 {
                0.0
            } else if src >= 1.0 {
                1.0
            } else {
                (dst / (1.0 - src)).min(1.0)
            }
        }
        BlendMode::LinearDodge => (src + dst).min(1.0),
        BlendMode::HardLight => {
            if src < 0.5 {
                2.0 * src * dst
            } else {
                1.0 - 2.0 * (1.0 - src) * (1.0 - dst)
            }
        }
        BlendMode::Exclusion => src + dst - 2.0 * src * dst,
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => src,
    }
}

/// Composite a solid brush color `[r, g, b]` with coverage `stroke_alpha` (`0.0..=1.0`)
/// over a snapshot pixel `snap`, respecting `BlendMode`, `alpha_locked`, and `eraser_mode`.
#[inline]
pub fn composite_stroke_pixel(
    snap: [u8; 4],
    fg: [u8; 3],
    stroke_alpha: f32,
    blend_mode: BlendMode,
    alpha_locked: bool,
    eraser_mode: bool,
) -> [u8; 4] {
    let sa = stroke_alpha.clamp(0.0, 1.0);
    if sa <= 1e-5 {
        return snap;
    }
    let da = snap[3] as f32 / 255.0;

    if eraser_mode {
        if alpha_locked || da <= 1e-5 {
            return snap;
        }
        let out_a = (da * (1.0 - sa)).clamp(0.0, 1.0);
        if out_a <= 1e-5 {
            return [0, 0, 0, 0];
        }
        return [
            snap[0],
            snap[1],
            snap[2],
            (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        ];
    }

    if alpha_locked {
        if da <= 1e-5 {
            return snap;
        }
        let sc = [
            fg[0] as f32 / 255.0,
            fg[1] as f32 / 255.0,
            fg[2] as f32 / 255.0,
        ];
        let dc = [
            snap[0] as f32 / 255.0,
            snap[1] as f32 / 255.0,
            snap[2] as f32 / 255.0,
        ];
        let bc = blend_rgb_f32(blend_mode, sc, dc);
        let mut out = snap;
        for c in 0..3 {
            let mixed = bc[c] * sa + dc[c] * (1.0 - sa);
            out[c] = (mixed * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        return out;
    }

    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 {
        return [0, 0, 0, 0];
    }
    let sc = [
        fg[0] as f32 / 255.0,
        fg[1] as f32 / 255.0,
        fg[2] as f32 / 255.0,
    ];
    let dc = [
        snap[0] as f32 / 255.0,
        snap[1] as f32 / 255.0,
        snap[2] as f32 / 255.0,
    ];
    let bc = if da > 1e-5 {
        blend_rgb_f32(blend_mode, sc, dc)
    } else {
        sc
    };
    let mut out = [0u8; 4];
    for c in 0..3 {
        let premul = sa * ((1.0 - da) * sc[c] + da * bc[c]) + da * (1.0 - sa) * dc[c];
        out[c] = ((premul / out_a) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    out
}

/// Composite an isolated `source` layer subtree over a `target` layer below using
/// `blend_mode` and optional `clip_alpha` mask, leaving `target` opacity/blend metadata
/// separate for the merged Paint layer.
pub fn composite_layers_below_with_source(
    target: &[u8],
    source: &[u8],
    clip_alpha: Option<&[u8]>,
    blend_mode: BlendMode,
) -> Vec<u8> {
    let mut merged = target.to_vec();
    for (index, (dst, src)) in merged
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(source.as_chunks::<4>().0)
        .enumerate()
    {
        let mut sa = f32::from(src[3]) / 255.0;
        if let Some(clip) = clip_alpha {
            sa *= f32::from(clip.get(index * 4 + 3).copied().unwrap_or(0)) / 255.0;
        }
        if sa <= 0.0001 {
            continue;
        }
        *dst = composite_stroke_pixel(*dst, [src[0], src[1], src[2]], sa, blend_mode, false, false);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_channel_u8_matches_f32_within_1_lsb() {
        for mode in BlendMode::ALL {
            for s in 0..=255u8 {
                for d in 0..=255u8 {
                    let u8_res = blend_channel_u8(mode, s, d);
                    let f32_res = (blend_channel(mode, f32::from(s) / 255.0, f32::from(d) / 255.0)
                        * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    assert!(
                        u8_res.abs_diff(f32_res) <= 1,
                        "mode={mode:?} s={s} d={d}: u8={u8_res} f32={f32_res}"
                    );
                }
            }
        }
    }

    #[test]
    fn composite_layer_pixel_u8_matches_stroke_pixel_within_1_lsb() {
        let samples = [0u8, 1, 17, 64, 127, 128, 192, 254, 255];
        let opacities = [0u8, 1, 64, 128, 186, 255];
        for mode in BlendMode::ALL {
            for &op in &opacities {
                for &da in &samples {
                    for &sa in &samples {
                        for &sr in &[0u8, 64, 128, 200, 255] {
                            for &dr in &[0u8, 50, 127, 180, 255] {
                                let dst = [dr, 255 - dr, dr / 2, da];
                                let src = [sr, 255 - sr, sr / 2, sa];
                                let u8_out = composite_layer_pixel_u8(dst, src, op, mode);
                                let stroke_alpha =
                                    (f32::from(sa) / 255.0) * (f32::from(op) / 255.0);
                                let ref_out = composite_stroke_pixel(
                                    dst,
                                    [src[0], src[1], src[2]],
                                    stroke_alpha,
                                    mode,
                                    false,
                                    false,
                                );
                                for c in 0..4 {
                                    assert!(
                                        u8_out[c].abs_diff(ref_out[c]) <= 1,
                                        "mode={mode:?} op={op} sa={sa} da={da} sr={sr} dr={dr} ch={c}: u8={u8_out:?} ref={ref_out:?}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
