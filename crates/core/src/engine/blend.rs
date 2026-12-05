//! Unified pixel blending, Alpha Lock, and Eraser math shared across Brush, Fill, Merge, and Compositor.

use painter_protocol::BlendMode;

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
        let mut out = snap;
        for c in 0..3 {
            let sc = fg[c] as f32 / 255.0;
            let dc = snap[c] as f32 / 255.0;
            let bc = blend_channel(blend_mode, sc, dc);
            let mixed = bc * sa + dc * (1.0 - sa);
            out[c] = (mixed * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        return out;
    }

    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 {
        return [0, 0, 0, 0];
    }
    let mut out = [0u8; 4];
    for c in 0..3 {
        let sc = fg[c] as f32 / 255.0;
        let dc = snap[c] as f32 / 255.0;
        let bc = if da > 1e-5 {
            blend_channel(blend_mode, sc, dc)
        } else {
            sc
        };
        let premul = sa * ((1.0 - da) * sc + da * bc) + da * (1.0 - sa) * dc;
        out[c] = ((premul / out_a) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    out
}
