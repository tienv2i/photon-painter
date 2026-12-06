//! Reusable Krita + Patchy Live Brush Engine (`BrushSpec`, `BrushPresetSpec`, `BrushStrokeSession`).
//!
//! - **Patchy Snapshot Compositor**: accumulates per-dab `Flow` into `coverage_acc`, caps at
//!   `Opacity * Selection`, and blends once from the stroke-start snapshot → 0% overlap seams.
//! - **Krita Brush Mechanics**: Weighted Stabilizer smoothing, `Round` (smooth Hardness falloff +
//!   Roundness ellipse + Angle) and pixel-snapped `Square`, Alpha Lock, Eraser Mode (`E`), and
//!   8 built-in Krita/Patchy presets.
//! - **Direct Quick Mask painting**: can also paint directly into a `SelectionMask` (`Q` mode).

use std::collections::HashMap;
use std::sync::Arc;

use painter_protocol::{
    ArtRibbonBodyMode, ArtRibbonConfig, BlendMode, BrushColorSource, BrushSmoothingMode,
    BrushStyleConfig, BrushTipShape, GradientRepeat, GradientStop,
};

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::gradient::sample_gradient_ramp;
use crate::engine::history::UndoDelta;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

const STROKE_TILE_SIZE: u32 = 64;
const STROKE_TILE_PIXELS: usize = (STROKE_TILE_SIZE as usize) * (STROKE_TILE_SIZE as usize);
const STROKE_TILE_RGBA_LEN: usize = STROKE_TILE_PIXELS * 4;

fn alloc_zeroed_snapshot_tile() -> Box<[u8; STROKE_TILE_RGBA_LEN]> {
    vec![0u8; STROKE_TILE_RGBA_LEN]
        .into_boxed_slice()
        .try_into()
        .expect("snapshot tile byte length matches")
}

fn alloc_zeroed_coverage_tile() -> Box<[f32; STROKE_TILE_PIXELS]> {
    vec![0.0_f32; STROKE_TILE_PIXELS]
        .into_boxed_slice()
        .try_into()
        .expect("coverage tile pixel count matches")
}

fn capture_snapshot_tile(
    width: u32,
    height: u32,
    target_rgba: &[u8],
    tx: u32,
    ty: u32,
) -> Box<[u8; STROKE_TILE_RGBA_LEN]> {
    let mut tile = alloc_zeroed_snapshot_tile();
    let tile_x0 = tx * STROKE_TILE_SIZE;
    let tile_y0 = ty * STROKE_TILE_SIZE;
    let copy_x1 = (tile_x0 + STROKE_TILE_SIZE).min(width);
    let copy_y1 = (tile_y0 + STROKE_TILE_SIZE).min(height);
    if copy_x1 <= tile_x0 || copy_y1 <= tile_y0 {
        return tile;
    }
    let row_bytes = (copy_x1 - tile_x0) as usize * 4;
    let doc_stride = width as usize;
    let tile_stride_bytes = STROKE_TILE_SIZE as usize * 4;
    for py in tile_y0..copy_y1 {
        let local_y = (py - tile_y0) as usize;
        let src_off = (py as usize * doc_stride + tile_x0 as usize) * 4;
        let dst_off = local_y * tile_stride_bytes;
        tile[dst_off..dst_off + row_bytes]
            .copy_from_slice(&target_rgba[src_off..src_off + row_bytes]);
    }
    tile
}

/// Captured 8-bit grayscale alpha mask for a custom image brush tip (0 = transparent, 255 = opaque).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomBrushTipMask {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

impl CustomBrushTipMask {
    /// Sample normalized UV coordinates `(u, v)` in `[0.0, 1.0]` with bilinear interpolation.
    pub fn sample_bilinear(&self, u: f32, v: f32) -> f32 {
        if self.width == 0
            || self.height == 0
            || !(0.0..=1.0).contains(&u)
            || !(0.0..=1.0).contains(&v)
        {
            return 0.0;
        }
        let fx = u * (self.width.saturating_sub(1)) as f32;
        let fy = v * (self.height.saturating_sub(1)) as f32;
        let x0 = (fx.floor() as u32).min(self.width - 1);
        let y0 = (fy.floor() as u32).min(self.height - 1);
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let w = self.width as usize;
        let a00 = self.alpha[y0 as usize * w + x0 as usize] as f32 / 255.0;
        let a10 = self.alpha[y0 as usize * w + x1 as usize] as f32 / 255.0;
        let a01 = self.alpha[y1 as usize * w + x0 as usize] as f32 / 255.0;
        let a11 = self.alpha[y1 as usize * w + x1 as usize] as f32 / 255.0;
        let top = a00 + (a10 - a00) * tx;
        let bot = a01 + (a11 - a01) * tx;
        (top + (bot - top) * ty).clamp(0.0, 1.0)
    }

    /// Capture a custom brush tip alpha mask from an RGBA surface (clipped to active selection
    /// and cropped to the non-transparent bounding box, scaled down to `<= max_dim`).
    pub fn from_rgba_surface(
        rgba: &[u8],
        width: u32,
        height: u32,
        selection: Option<&SelectionMask>,
        max_dim: u32,
    ) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
            return None;
        }
        let mut min_x = width;
        let mut min_y = height;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        for y in 0..height {
            for x in 0..width {
                let sel_a = selection.map_or(1.0, |s| s.alpha_at(x, y));
                if sel_a <= 1e-4 {
                    continue;
                }
                let off = (y as usize * width as usize + x as usize) * 4;
                let a = rgba[off + 3];
                if a > 4 {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x + 1);
                    max_y = max_y.max(y + 1);
                }
            }
        }
        if min_x >= max_x || min_y >= max_y {
            return None;
        }
        let bw = max_x - min_x;
        let bh = max_y - min_y;
        let max_side = bw.max(bh);
        let dst_side = max_side.min(max_dim.max(8));
        let mut out = vec![0u8; (dst_side as usize) * (dst_side as usize)];
        // Center the cropped artwork inside a square mask so rotation stays centered.
        let pad_x = (max_side - bw) as f32 * 0.5;
        let pad_y = (max_side - bh) as f32 * 0.5;
        for dy in 0..dst_side {
            let sy_f = (dy as f32 + 0.5) / dst_side as f32 * max_side as f32 - pad_y;
            if sy_f < 0.0 || sy_f >= bh as f32 {
                continue;
            }
            let sy = (min_y + sy_f.floor() as u32).min(height - 1);
            for dx in 0..dst_side {
                let sx_f = (dx as f32 + 0.5) / dst_side as f32 * max_side as f32 - pad_x;
                if sx_f < 0.0 || sx_f >= bw as f32 {
                    continue;
                }
                let sx = (min_x + sx_f.floor() as u32).min(width - 1);
                let sel_a = selection.map_or(1.0, |s| s.alpha_at(sx, sy));
                let off = (sy as usize * width as usize + sx as usize) * 4;
                let a = (rgba[off + 3] as f32 * sel_a).round().clamp(0.0, 255.0) as u8;
                out[dy as usize * dst_side as usize + dx as usize] = a;
            }
        }
        Some(Self {
            width: dst_side,
            height: dst_side,
            alpha: out,
        })
    }
}

/// Captured full-color RGBA8 artwork for a 3-Slice Art-Ribbon Brush (Head – Body – Tail).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtRibbonImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl ArtRibbonImage {
    /// Capture a cropped RGBA8 ribbon image from a layer surface (respecting active selection),
    /// preserving original aspect ratio and downscaling longest side to `<= max_dim`.
    pub fn from_rgba_surface(
        rgba: &[u8],
        width: u32,
        height: u32,
        selection: Option<&SelectionMask>,
        max_dim: u32,
    ) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
            return None;
        }
        let mut min_x = width;
        let mut min_y = height;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        for y in 0..height {
            for x in 0..width {
                let sel_a = selection.map_or(1.0, |s| s.alpha_at(x, y));
                if sel_a <= 1e-4 {
                    continue;
                }
                let off = (y as usize * width as usize + x as usize) * 4;
                if rgba[off + 3] > 4 {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x + 1);
                    max_y = max_y.max(y + 1);
                }
            }
        }
        if min_x >= max_x || min_y >= max_y {
            return None;
        }
        let bw = max_x - min_x;
        let bh = max_y - min_y;
        let max_side = bw.max(bh);
        let limit = max_dim.max(8);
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
            let sy = (min_y + ((dy as f32 + 0.5) / dst_h as f32 * bh as f32).floor() as u32)
                .min(height - 1);
            for dx in 0..dst_w {
                let sx = (min_x + ((dx as f32 + 0.5) / dst_w as f32 * bw as f32).floor() as u32)
                    .min(width - 1);
                let sel_a = selection.map_or(1.0, |s| s.alpha_at(sx, sy));
                let soff = (sy as usize * width as usize + sx as usize) * 4;
                let doff = (dy as usize * dst_w as usize + dx as usize) * 4;
                out[doff] = rgba[soff];
                out[doff + 1] = rgba[soff + 1];
                out[doff + 2] = rgba[soff + 2];
                out[doff + 3] = (rgba[soff + 3] as f32 * sel_a).round().clamp(0.0, 255.0) as u8;
            }
        }
        Some(Self {
            width: dst_w,
            height: dst_h,
            rgba: out,
        })
    }

    /// Premultiplied-alpha-safe bilinear RGBA sample in `[0.0, 1.0]` UV space.
    pub fn sample_bilinear_rgba(&self, u: f32, v: f32) -> [f32; 4] {
        if self.width == 0
            || self.height == 0
            || !(0.0..=1.0).contains(&u)
            || !(0.0..=1.0).contains(&v)
        {
            return [0.0; 4];
        }
        let fx = u * (self.width.saturating_sub(1)) as f32;
        let fy = v * (self.height.saturating_sub(1)) as f32;
        let x0 = (fx.floor() as u32).min(self.width - 1);
        let y0 = (fy.floor() as u32).min(self.height - 1);
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let w = self.width as usize;

        let fetch_pm = |x: u32, y: u32| -> [f32; 4] {
            let off = (y as usize * w + x as usize) * 4;
            let a = self.rgba[off + 3] as f32 / 255.0;
            [
                (self.rgba[off] as f32 / 255.0) * a,
                (self.rgba[off + 1] as f32 / 255.0) * a,
                (self.rgba[off + 2] as f32 / 255.0) * a,
                a,
            ]
        };
        let p00 = fetch_pm(x0, y0);
        let p10 = fetch_pm(x1, y0);
        let p01 = fetch_pm(x0, y1);
        let p11 = fetch_pm(x1, y1);
        let mut pm = [0.0f32; 4];
        for c in 0..4 {
            let top = p00[c] + (p10[c] - p00[c]) * tx;
            let bot = p01[c] + (p11[c] - p01[c]) * tx;
            pm[c] = (top + (bot - top) * ty).clamp(0.0, 1.0);
        }
        if pm[3] <= 1e-5 {
            [0.0; 4]
        } else {
            [
                (pm[0] / pm[3]).clamp(0.0, 1.0),
                (pm[1] / pm[3]).clamp(0.0, 1.0),
                (pm[2] / pm[3]).clamp(0.0, 1.0),
                pm[3],
            ]
        }
    }
}

/// Map path arc-length `s_px` in `[0, total_len_px]` to normalized horizontal texture coordinate
/// `u` in `[0, 1]` using 3-Slice Guides (Head – Stretch/Tile Body – Tail).
pub fn map_3slice_ribbon_u(
    s_px: f32,
    total_len_px: f32,
    ribbon_height_px: f32,
    image_aspect: f32,
    cfg: &ArtRibbonConfig,
) -> f32 {
    let total = total_len_px.max(1e-4);
    let s = s_px.clamp(0.0, total);
    let head_u = (cfg.head_slice_pct as f32 / 100.0).clamp(0.0, 0.90);
    let tail_u = (cfg.tail_slice_pct as f32 / 100.0).clamp((head_u + 0.05).min(1.0), 1.0);
    let nat_w = (ribbon_height_px.max(1.0) * image_aspect.max(0.05)).max(1.0);
    let head_len = nat_w * head_u;
    let tail_len = nat_w * (1.0 - tail_u);
    let fixed_len = head_len + tail_len;

    if total <= fixed_len {
        if fixed_len <= 1e-4 {
            return (s / total).clamp(0.0, 1.0);
        }
        let split = total * (head_len / fixed_len);
        if s <= split {
            (s / split.max(1e-4)) * head_u
        } else {
            let rem = (total - split).max(1e-4);
            tail_u + ((s - split) / rem) * (1.0 - tail_u)
        }
    } else if s < head_len {
        (s / head_len.max(1e-4)) * head_u
    } else if s > total - tail_len {
        tail_u + ((s - (total - tail_len)) / tail_len.max(1e-4)) * (1.0 - tail_u)
    } else {
        let body_s = s - head_len;
        let body_span = (total - fixed_len).max(1e-4);
        let body_u_span = (tail_u - head_u).max(1e-4);
        match cfg.body_mode {
            ArtRibbonBodyMode::Stretch => head_u + (body_s / body_span) * body_u_span,
            ArtRibbonBodyMode::Tile => {
                let tile_len = (nat_w * body_u_span).max(1.0);
                head_u + ((body_s % tile_len) / tile_len) * body_u_span
            }
        }
    }
}

/// Built-in Krita + Photoshop FX brush preset definition.
#[derive(Debug, Clone, Copy)]
pub struct BrushPresetSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub tip_shape: BrushTipShape,
    pub size: u16,
    pub hardness: u8,
    pub opacity: u8,
    pub flow: u8,
    pub spacing_pct: u8,
    pub roundness_pct: u8,
    pub angle_deg: i16,
    pub smoothing_mode: BrushSmoothingMode,
    pub smoothing_pct: u8,
    pub eraser_mode: bool,
}

impl BrushPresetSpec {
    /// Return the default Photoshop-style dynamics & color configuration for this built-in preset.
    pub fn style_config(&self) -> BrushStyleConfig {
        match self.id {
            "tapered_ink" => BrushStyleConfig {
                shape_dynamics_enabled: true,
                follow_direction: true,
                start_taper_pct: 26,
                end_taper_pct: 28,
                ..BrushStyleConfig::default()
            },
            "light_glow" => BrushStyleConfig {
                shape_dynamics_enabled: true,
                size_jitter_pct: 15,
                angle_jitter_pct: 20,
                start_taper_pct: 22,
                end_taper_pct: 22,
                transfer_enabled: true,
                blend_mode: BlendMode::Screen,
                ..BrushStyleConfig::default()
            },
            "sparkle_scatter" => BrushStyleConfig {
                shape_dynamics_enabled: true,
                size_jitter_pct: 65,
                angle_jitter_pct: 100,
                scattering_enabled: true,
                scatter_pct: 180,
                scatter_count: 3,
                scatter_count_jitter_pct: 40,
                transfer_enabled: true,
                opacity_jitter_pct: 45,
                blend_mode: BlendMode::Screen,
                ..BrushStyleConfig::default()
            },
            "rainbow_ribbon" => BrushStyleConfig {
                shape_dynamics_enabled: true,
                follow_direction: true,
                start_taper_pct: 12,
                end_taper_pct: 12,
                color_dynamics_enabled: true,
                color_source: BrushColorSource::GradientAlongStroke,
                gradient_stops: vec![
                    GradientStop {
                        pos: 0.0,
                        color: [255, 45, 85],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 0.2,
                        color: [255, 195, 0],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 0.4,
                        color: [40, 215, 110],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 0.6,
                        color: [0, 190, 255],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 0.8,
                        color: [110, 75, 255],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 1.0,
                        color: [255, 45, 180],
                        alpha: 1.0,
                    },
                ],
                gradient_cycle_px: 280.0,
                gradient_repeat: GradientRepeat::Forwards,
                ..BrushStyleConfig::default()
            },
            "sunset_mist" => BrushStyleConfig {
                shape_dynamics_enabled: true,
                size_jitter_pct: 35,
                scattering_enabled: true,
                scatter_pct: 90,
                scatter_count: 2,
                color_dynamics_enabled: true,
                color_source: BrushColorSource::GradientAlongStroke,
                gradient_stops: vec![
                    GradientStop {
                        pos: 0.0,
                        color: [30, 27, 75],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 0.35,
                        color: [190, 24, 93],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 0.72,
                        color: [249, 115, 22],
                        alpha: 1.0,
                    },
                    GradientStop {
                        pos: 1.0,
                        color: [253, 224, 71],
                        alpha: 1.0,
                    },
                ],
                gradient_cycle_px: 240.0,
                gradient_repeat: GradientRepeat::Alternating,
                transfer_enabled: true,
                opacity_jitter_pct: 35,
                ..BrushStyleConfig::default()
            },
            "chalk_dust" => BrushStyleConfig {
                shape_dynamics_enabled: true,
                size_jitter_pct: 25,
                angle_jitter_pct: 80,
                scattering_enabled: true,
                scatter_pct: 35,
                scatter_count: 2,
                transfer_enabled: true,
                opacity_jitter_pct: 30,
                ..BrushStyleConfig::default()
            },
            _ => BrushStyleConfig::default(),
        }
    }
}

pub const BUILTIN_BRUSH_PRESETS: &[BrushPresetSpec] = &[
    BrushPresetSpec {
        id: "hard_round",
        name: "Hard Round",
        category: "Painting",
        tip_shape: BrushTipShape::Round,
        size: 24,
        hardness: 88,
        opacity: 100,
        flow: 100,
        spacing_pct: 12,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 20,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "soft_round",
        name: "Soft Round",
        category: "Painting",
        tip_shape: BrushTipShape::Round,
        size: 48,
        hardness: 15,
        opacity: 100,
        flow: 85,
        spacing_pct: 10,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 20,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "ink_gpen",
        name: "Ink G-Pen",
        category: "Painting",
        tip_shape: BrushTipShape::Round,
        size: 8,
        hardness: 96,
        opacity: 100,
        flow: 100,
        spacing_pct: 8,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Stabilizer,
        smoothing_pct: 65,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "pencil_2b",
        name: "Pencil 2B",
        category: "Painting",
        tip_shape: BrushTipShape::Round,
        size: 5,
        hardness: 65,
        opacity: 78,
        flow: 65,
        spacing_pct: 14,
        roundness_pct: 85,
        angle_deg: -25,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 15,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "airbrush_soft",
        name: "Airbrush Soft",
        category: "Painting",
        tip_shape: BrushTipShape::Round,
        size: 90,
        hardness: 0,
        opacity: 70,
        flow: 25,
        spacing_pct: 10,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 25,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "flat_marker",
        name: "Flat Marker",
        category: "Painting",
        tip_shape: BrushTipShape::Square,
        size: 32,
        hardness: 92,
        opacity: 80,
        flow: 100,
        spacing_pct: 10,
        roundness_pct: 38,
        angle_deg: -35,
        smoothing_mode: BrushSmoothingMode::Stabilizer,
        smoothing_pct: 45,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "pixel_square",
        name: "Pixel 1px",
        category: "Painting",
        tip_shape: BrushTipShape::Square,
        size: 1,
        hardness: 100,
        opacity: 100,
        flow: 100,
        spacing_pct: 25,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Off,
        smoothing_pct: 0,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "soft_eraser",
        name: "Soft Eraser",
        category: "Painting",
        tip_shape: BrushTipShape::Round,
        size: 40,
        hardness: 25,
        opacity: 100,
        flow: 100,
        spacing_pct: 12,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 15,
        eraser_mode: true,
    },
    // --- Photoshop-style FX & Gradient Brushes ---
    BrushPresetSpec {
        id: "tapered_ink",
        name: "Tapered Ink",
        category: "Effects",
        tip_shape: BrushTipShape::Round,
        size: 14,
        hardness: 94,
        opacity: 100,
        flow: 100,
        spacing_pct: 8,
        roundness_pct: 80,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Stabilizer,
        smoothing_pct: 55,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "light_glow",
        name: "Light Glow",
        category: "Effects",
        tip_shape: BrushTipShape::SoftStar,
        size: 56,
        hardness: 15,
        opacity: 85,
        flow: 60,
        spacing_pct: 18,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 25,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "sparkle_scatter",
        name: "Sparkle Scatter",
        category: "Effects",
        tip_shape: BrushTipShape::SoftStar,
        size: 28,
        hardness: 40,
        opacity: 90,
        flow: 85,
        spacing_pct: 45,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 15,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "rainbow_ribbon",
        name: "Rainbow Ribbon",
        category: "Effects",
        tip_shape: BrushTipShape::Round,
        size: 28,
        hardness: 90,
        opacity: 100,
        flow: 100,
        spacing_pct: 6,
        roundness_pct: 45,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Stabilizer,
        smoothing_pct: 50,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "sunset_mist",
        name: "Sunset Mist",
        category: "Effects",
        tip_shape: BrushTipShape::Round,
        size: 52,
        hardness: 10,
        opacity: 75,
        flow: 45,
        spacing_pct: 22,
        roundness_pct: 100,
        angle_deg: 0,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 20,
        eraser_mode: false,
    },
    BrushPresetSpec {
        id: "chalk_dust",
        name: "Chalk Dust",
        category: "Effects",
        tip_shape: BrushTipShape::Chalk,
        size: 34,
        hardness: 72,
        opacity: 85,
        flow: 75,
        spacing_pct: 16,
        roundness_pct: 75,
        angle_deg: -20,
        smoothing_mode: BrushSmoothingMode::Basic,
        smoothing_pct: 15,
        eraser_mode: false,
    },
];

pub fn find_builtin_preset(id: &str) -> Option<&'static BrushPresetSpec> {
    BUILTIN_BRUSH_PRESETS.iter().find(|p| p.id == id)
}

/// Proportional brush size step (`[ / ]` keys — Patchy 10% step with 1px floor).
pub fn proportional_brush_size(current: u16, grow: bool) -> u16 {
    let cur = current.max(1) as f32;
    let next = if grow {
        (cur * 1.10).round().max(cur + 1.0)
    } else {
        (cur / 1.10).round().min(cur - 1.0)
    };
    next.clamp(1.0, 500.0) as u16
}

/// Active parameters for a single live brush stroke.
#[derive(Debug, Clone)]
pub struct BrushStrokeParams {
    pub color: [u8; 3],
    pub bg_color: [u8; 3],
    pub tip_shape: BrushTipShape,
    pub size: f32,
    pub hardness: f32,  // 0.0..=1.0
    pub opacity: f32,   // 0.0..=1.0
    pub flow: f32,      // 0.0..=1.0
    pub spacing: f32,   // 0.01..=2.0 (fraction of diameter)
    pub roundness: f32, // 0.1..=1.0
    pub angle_deg: f32, // degrees
    pub smoothing_mode: BrushSmoothingMode,
    pub smoothing_amount: f32, // 0.0..=1.0
    pub blend_mode: BlendMode,
    pub alpha_locked: bool,
    pub eraser_mode: bool,
    pub style: BrushStyleConfig,
    pub custom_tip: Option<Arc<CustomBrushTipMask>>,
    pub art_ribbon: Option<Arc<ArtRibbonImage>>,
}

/// Live per-stroke painting session with Snapshot Compositor, Weighted Stabilizer,
/// Photoshop-style Dynamics (Scatter, Dual Taper, Angle Follow, Color/Gradient, Transfer),
/// and optional Custom Image Brush Tip.
pub struct BrushStrokeSession {
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    params: BrushStrokeParams,
    snapshot_tiles: HashMap<(u32, u32), Box<[u8; STROKE_TILE_RGBA_LEN]>>,
    coverage_tiles: HashMap<(u32, u32), Box<[f32; STROKE_TILE_PIXELS]>>,
    total_dirty: Option<PixelRect>,
    last_raw: (f32, f32),
    last_smooth: (f32, f32),
    spacing_carry: f32,
    arc_length: f32,
    expected_total_length: Option<f32>,
    last_tangent_rad: f32,
    rng_state: u64,
    initial_rng_state: u64,
    recorded_points: Vec<(f32, f32)>,
    has_external_stamp_lines: bool,
    cos_a: f32,
    sin_a: f32,
}

impl BrushStrokeSession {
    /// Start a live stroke on `target_rgba` at document coordinates `(x, y)`.
    /// Returns `(session, initial_dirty_rect)`.
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        doc_id: u64,
        layer_id: u64,
        width: u32,
        height: u32,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
        params: BrushStrokeParams,
        x: f32,
        y: f32,
    ) -> (Self, Option<PixelRect>) {
        Self::begin_with_length(
            doc_id,
            layer_id,
            width,
            height,
            target_rgba,
            selection,
            params,
            x,
            y,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_with_length(
        doc_id: u64,
        layer_id: u64,
        width: u32,
        height: u32,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
        params: BrushStrokeParams,
        x: f32,
        y: f32,
        expected_total_length: Option<f32>,
    ) -> (Self, Option<PixelRect>) {
        let rad = (-params.angle_deg).to_radians();
        let seed = ((x.to_bits() as u64) << 32) ^ (y.to_bits() as u64) ^ 0x9E37_79B9_7F4A_7C15;
        let rng_init = if seed == 0 { 0xCAFE_BABE } else { seed };
        let record_for_end_taper = expected_total_length.is_none()
            && params.style.shape_dynamics_enabled
            && params.style.end_taper_pct > 0;
        let mut session = Self {
            doc_id,
            layer_id,
            width,
            height,
            params,
            snapshot_tiles: HashMap::new(),
            coverage_tiles: HashMap::new(),
            total_dirty: None,
            last_raw: (x, y),
            last_smooth: (x, y),
            spacing_carry: 0.0,
            arc_length: 0.0,
            expected_total_length,
            last_tangent_rad: 0.0,
            rng_state: rng_init,
            initial_rng_state: rng_init,
            recorded_points: if record_for_end_taper {
                vec![(x, y)]
            } else {
                Vec::new()
            },
            has_external_stamp_lines: false,
            cos_a: rad.cos(),
            sin_a: rad.sin(),
        };
        let dirty = session.stamp_dab(target_rgba, selection, x, y);
        session.total_dirty = PixelRect::union_opt(session.total_dirty, dirty);
        (session, dirty)
    }

    #[inline]
    fn next_f32(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        ((x >> 40) as f32) / ((1u32 << 24) as f32)
    }

    #[inline]
    fn next_signed(&mut self) -> f32 {
        self.next_f32() * 2.0 - 1.0
    }

    pub fn doc_id(&self) -> u64 {
        self.doc_id
    }

    pub fn layer_id(&self) -> u64 {
        self.layer_id
    }

    pub fn last_point(&self) -> (f32, f32) {
        self.last_smooth
    }

    /// Advance the live stroke to document coordinates `(x, y)`, applying smoothing & dab spacing.
    /// Returns `Some(dirty_rect)` covering only pixels modified in this step.
    pub fn move_to(
        &mut self,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
        x: f32,
        y: f32,
    ) -> Option<PixelRect> {
        let (sx, sy) = match self.params.smoothing_mode {
            BrushSmoothingMode::Off => (x, y),
            BrushSmoothingMode::Basic => {
                let k = (1.0 - self.params.smoothing_amount * 0.65).clamp(0.15, 1.0);
                (
                    self.last_smooth.0 + (x - self.last_smooth.0) * k,
                    self.last_smooth.1 + (y - self.last_smooth.1) * k,
                )
            }
            BrushSmoothingMode::Stabilizer => {
                let k = (1.0 - self.params.smoothing_amount * 0.85).clamp(0.08, 0.9);
                (
                    self.last_smooth.0 + (x - self.last_smooth.0) * k,
                    self.last_smooth.1 + (y - self.last_smooth.1) * k,
                )
            }
        };
        self.last_raw = (x, y);
        let dirty = self.stroke_segment(target_rgba, selection, self.last_smooth, (sx, sy));
        self.last_smooth = (sx, sy);
        if !self.recorded_points.is_empty()
            && let Some(&(px, py)) = self.recorded_points.last()
            && (sx - px).hypot(sy - py) > 0.01
        {
            self.recorded_points.push((sx, sy));
        }
        self.total_dirty = PixelRect::union_opt(self.total_dirty, dirty);
        dirty
    }

    /// Draw a straight line from `(x0, y0)` to `(x1, y1)` (used for `Shift + Click` straight lines).
    pub fn stamp_line(
        &mut self,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
        from: (f32, f32),
        to: (f32, f32),
    ) -> Option<PixelRect> {
        self.has_external_stamp_lines = true;
        self.spacing_carry = 0.0;
        let dirty = self.stroke_segment(target_rgba, selection, from, to);
        self.last_smooth = to;
        self.total_dirty = PixelRect::union_opt(self.total_dirty, dirty);
        dirty
    }

    /// Finalize a live freehand stroke with exact post-stroke End Taper replay when
    /// `shape_dynamics_enabled && end_taper_pct > 0`. Restores touched snapshot tiles and
    /// replays the recorded polyline with exact `expected_total_length` so both Start Taper
    /// and End Taper taper smoothly to sharp ends.
    ///
    /// Returns `(undo_patch, replayed_dirty_rect)` where `replayed_dirty_rect` is `Some` when
    /// the layer texture should be re-uploaded after tail taper finalization.
    pub fn finish_with_taper(
        mut self,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
    ) -> (Option<PixelPatchUndo>, Option<PixelRect>) {
        let mut replayed_dirty = None;
        if self.expected_total_length.is_none()
            && self.params.style.shape_dynamics_enabled
            && self.params.style.end_taper_pct > 0
            && !self.has_external_stamp_lines
            && self.recorded_points.len() >= 2
        {
            let mut total_len = 0.0_f32;
            for w in self.recorded_points.windows(2) {
                total_len += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
            }
            if total_len > 1.0 {
                // 1. Restore pre-stroke pixels for every touched tile
                let stride = self.width as usize;
                for (&(tx, ty), tile) in &self.snapshot_tiles {
                    let x0 = tx * STROKE_TILE_SIZE;
                    let y0 = ty * STROKE_TILE_SIZE;
                    let x1 = (x0 + STROKE_TILE_SIZE).min(self.width);
                    let y1 = (y0 + STROKE_TILE_SIZE).min(self.height);
                    if x1 <= x0 || y1 <= y0 {
                        continue;
                    }
                    let row_bytes = (x1 - x0) as usize * 4;
                    for py in y0..y1 {
                        let local_y = (py - y0) as usize;
                        let src_off = local_y * (STROKE_TILE_SIZE as usize) * 4;
                        let dst_off = (py as usize * stride + x0 as usize) * 4;
                        target_rgba[dst_off..dst_off + row_bytes]
                            .copy_from_slice(&tile[src_off..src_off + row_bytes]);
                    }
                }
                // 2. Reset transient stroke accumulators and replay with exact total arc length
                let pts = std::mem::take(&mut self.recorded_points);
                self.coverage_tiles.clear();
                self.spacing_carry = 0.0;
                self.arc_length = 0.0;
                self.expected_total_length = Some(total_len);
                self.last_tangent_rad = 0.0;
                self.rng_state = self.initial_rng_state;

                let d0 = self.stamp_dab(target_rgba, selection, pts[0].0, pts[0].1);
                self.total_dirty = PixelRect::union_opt(self.total_dirty, d0);
                for w in pts.windows(2) {
                    let d = self.stroke_segment(target_rgba, selection, w[0], w[1]);
                    self.total_dirty = PixelRect::union_opt(self.total_dirty, d);
                }
                replayed_dirty = self.total_dirty;
            }
        }
        (self.finish(target_rgba), replayed_dirty)
    }

    /// Finish the stroke and produce a lightweight `PixelPatchUndo` containing only `total_dirty`.
    pub fn finish(self, target_rgba: &[u8]) -> Option<PixelPatchUndo> {
        let rect = self.total_dirty?;
        if rect.is_empty() {
            return None;
        }
        let pw = rect.width() as usize;
        let ph = rect.height() as usize;
        let mut before = vec![0u8; pw * ph * 4];
        let tx0 = rect.x0 / STROKE_TILE_SIZE;
        let tx1 = (rect.x1 - 1) / STROKE_TILE_SIZE;
        let stride = self.width as usize;

        for py in rect.y0..rect.y1 {
            let ty = py / STROKE_TILE_SIZE;
            let local_y = (py - ty * STROKE_TILE_SIZE) as usize;
            let row_dst_base = (py - rect.y0) as usize * pw;

            for tx in tx0..=tx1 {
                let tile_x0 = tx * STROKE_TILE_SIZE;
                let seg_x0 = tile_x0.max(rect.x0);
                let seg_x1 = (tile_x0 + STROKE_TILE_SIZE).min(rect.x1);
                let seg_bytes = (seg_x1 - seg_x0) as usize * 4;
                let dst_off = (row_dst_base + (seg_x0 - rect.x0) as usize) * 4;

                if let Some(tile) = self.snapshot_tiles.get(&(tx, ty)) {
                    let local_x = (seg_x0 - tile_x0) as usize;
                    let src_off = (local_y * (STROKE_TILE_SIZE as usize) + local_x) * 4;
                    before[dst_off..dst_off + seg_bytes]
                        .copy_from_slice(&tile[src_off..src_off + seg_bytes]);
                } else {
                    let src_off = (py as usize * stride + seg_x0 as usize) * 4;
                    before[dst_off..dst_off + seg_bytes]
                        .copy_from_slice(&target_rgba[src_off..src_off + seg_bytes]);
                }
            }
        }

        let after = extract_rgba_patch(target_rgba, self.width, rect);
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

    fn stroke_segment(
        &mut self,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
        a: (f32, f32),
        b: (f32, f32),
    ) -> Option<PixelRect> {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 1e-4 {
            return None;
        }
        self.last_tangent_rad = dy.atan2(dx);
        let step = (self.params.size * self.params.spacing.clamp(0.02, 2.0)).max(0.75);
        let mut d = step - self.spacing_carry;
        let mut dirty = None;
        while d <= dist {
            let t = d / dist;
            let px = a.0 + dx * t;
            let py = a.1 + dy * t;
            self.arc_length += step;
            dirty = PixelRect::union_opt(dirty, self.stamp_dab(target_rgba, selection, px, py));
            d += step;
        }
        self.spacing_carry = (dist - (d - step)).max(0.0);
        dirty
    }

    fn compute_taper_scale(&self) -> f32 {
        let st = &self.params.style;
        if !st.shape_dynamics_enabled || (st.start_taper_pct == 0 && st.end_taper_pct == 0) {
            return 1.0;
        }
        if let Some(total) = self.expected_total_length
            && total > 1e-3
        {
            let u = (self.arc_length / total).clamp(0.0, 1.0);
            let mut scale = 1.0_f32;
            let start_frac = (st.start_taper_pct as f32 / 100.0).clamp(0.0, 0.5);
            let end_frac = (st.end_taper_pct as f32 / 100.0).clamp(0.0, 0.5);
            if start_frac > 1e-4 && u < start_frac {
                let t = (u / start_frac).clamp(0.0, 1.0);
                scale = scale.min(0.08 + 0.92 * (t * (2.0 - t)));
            }
            if end_frac > 1e-4 && u > 1.0 - end_frac {
                let t = ((1.0 - u) / end_frac).clamp(0.0, 1.0);
                scale = scale.min(0.08 + 0.92 * (t * (2.0 - t)));
            }
            return scale;
        }
        // Live freehand lead-in taper over initial distance proportional to brush size
        if st.start_taper_pct > 0 {
            let lead_px = (self.params.size * 3.5 * (st.start_taper_pct as f32 / 50.0)).max(12.0);
            if self.arc_length < lead_px {
                let t = (self.arc_length / lead_px).clamp(0.0, 1.0);
                return 0.12 + 0.88 * (t * (2.0 - t));
            }
        }
        1.0
    }

    fn resolve_dab_color(&mut self) -> ([u8; 3], f32) {
        if !self.params.style.color_dynamics_enabled || self.params.eraser_mode {
            return (self.params.color, 1.0);
        }
        let color_source = self.params.style.color_source;
        let hue_j = self.params.style.hue_jitter_pct;
        let sat_j = self.params.style.saturation_jitter_pct;
        let lit_j = self.params.style.lightness_jitter_pct;

        let (mut rgb, grad_a) = match color_source {
            BrushColorSource::Solid => (self.params.color, 1.0),
            BrushColorSource::FgBgJitter => {
                let f = self.next_f32();
                let fg = self.params.color;
                let bg = self.params.bg_color;
                let mix = |a: u8, b: u8| -> u8 {
                    (a as f32 + (b as f32 - a as f32) * f)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                (
                    [mix(fg[0], bg[0]), mix(fg[1], bg[1]), mix(fg[2], bg[2])],
                    1.0,
                )
            }
            BrushColorSource::GradientAlongStroke => {
                if self.params.style.gradient_stops.is_empty() {
                    (self.params.color, 1.0)
                } else {
                    let t = if let Some(total) = self.expected_total_length
                        && total > 1e-3
                    {
                        (self.arc_length / total) as f64
                    } else {
                        let cycle = self.params.style.gradient_cycle_px.max(16.0);
                        (self.arc_length / cycle) as f64
                    };
                    let rgba = sample_gradient_ramp(
                        &self.params.style.gradient_stops,
                        t,
                        self.params.style.gradient_repeat,
                        false,
                    );
                    (
                        [
                            (rgba[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                            (rgba[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                            (rgba[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                        ],
                        rgba[3],
                    )
                }
            }
            BrushColorSource::GradientPerDab => {
                if self.params.style.gradient_stops.is_empty() {
                    (self.params.color, 1.0)
                } else {
                    let t = self.next_f32() as f64;
                    let rgba = sample_gradient_ramp(
                        &self.params.style.gradient_stops,
                        t,
                        GradientRepeat::None,
                        false,
                    );
                    (
                        [
                            (rgba[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                            (rgba[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                            (rgba[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                        ],
                        rgba[3],
                    )
                }
            }
        };

        if hue_j > 0 || sat_j > 0 || lit_j > 0 {
            let dh = self.next_signed() * (hue_j as f32 / 100.0) * 180.0;
            let ds = self.next_signed() * (sat_j as f32 / 100.0);
            let dl = self.next_signed() * (lit_j as f32 / 100.0) * 0.5;
            rgb = jitter_rgb_hsl(rgb, dh, ds, dl);
        }
        (rgb, grad_a.clamp(0.0, 1.0))
    }

    fn stamp_dab(
        &mut self,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
        cx: f32,
        cy: f32,
    ) -> Option<PixelRect> {
        if self.params.opacity <= 0.001 || self.params.flow <= 0.001 {
            return None;
        }
        let count = if self.params.style.scattering_enabled {
            let base = self.params.style.scatter_count.clamp(1, 8) as f32;
            let jitter = self.params.style.scatter_count_jitter_pct as f32 / 100.0;
            let eff = if jitter > 0.0 {
                (base * (1.0 - self.next_f32() * jitter)).round().max(1.0)
            } else {
                base
            };
            eff as usize
        } else {
            1
        };

        let mut total_dirty = None;
        let perp_x = -self.last_tangent_rad.sin();
        let perp_y = self.last_tangent_rad.cos();
        let tang_x = self.last_tangent_rad.cos();
        let tang_y = self.last_tangent_rad.sin();

        for _ in 0..count {
            let (dx_off, dy_off) =
                if self.params.style.scattering_enabled && self.params.style.scatter_pct > 0 {
                    let spread = self.params.size * (self.params.style.scatter_pct as f32 / 100.0);
                    let p_off = self.next_signed() * spread;
                    let t_off = self.next_signed() * spread * 0.35;
                    (
                        perp_x * p_off + tang_x * t_off,
                        perp_y * p_off + tang_y * t_off,
                    )
                } else {
                    (0.0, 0.0)
                };
            let d = self.stamp_single_dab(target_rgba, selection, cx + dx_off, cy + dy_off);
            total_dirty = PixelRect::union_opt(total_dirty, d);
        }
        total_dirty
    }

    fn stamp_single_dab(
        &mut self,
        target_rgba: &mut [u8],
        selection: Option<&SelectionMask>,
        cx: f32,
        cy: f32,
    ) -> Option<PixelRect> {
        let taper = self.compute_taper_scale();
        let mut eff_size = self.params.size * taper;
        let mut eff_roundness = self.params.roundness.clamp(0.1, 1.0);
        let mut eff_angle_rad = (-self.params.angle_deg).to_radians();

        if self.params.style.shape_dynamics_enabled {
            if self.params.style.size_jitter_pct > 0 {
                let j = self.params.style.size_jitter_pct as f32 / 100.0;
                eff_size *= (1.0 - self.next_f32() * j).max(0.08);
            }
            if self.params.style.roundness_jitter_pct > 0 {
                let j = self.params.style.roundness_jitter_pct as f32 / 100.0;
                eff_roundness = (eff_roundness * (1.0 - self.next_f32() * j)).clamp(0.1, 1.0);
            }
            if self.params.style.follow_direction {
                eff_angle_rad -= self.last_tangent_rad;
            }
            if self.params.style.angle_jitter_pct > 0 {
                let j = self.params.style.angle_jitter_pct as f32 / 100.0;
                eff_angle_rad += self.next_signed() * std::f32::consts::PI * j;
            }
        }

        let (cos_a, sin_a) = if self.params.style.shape_dynamics_enabled {
            (eff_angle_rad.cos(), eff_angle_rad.sin())
        } else {
            (self.cos_a, self.sin_a)
        };

        let (dab_color, grad_alpha) = self.resolve_dab_color();
        let mut flow = self.params.flow.clamp(0.0, 1.0) * grad_alpha;
        let mut opacity = self.params.opacity.clamp(0.0, 1.0);
        if self.params.style.transfer_enabled {
            if self.params.style.opacity_jitter_pct > 0 {
                let j = self.params.style.opacity_jitter_pct as f32 / 100.0;
                opacity *= (1.0 - self.next_f32() * j).max(0.05);
            }
            if self.params.style.flow_jitter_pct > 0 {
                let j = self.params.style.flow_jitter_pct as f32 / 100.0;
                flow *= (1.0 - self.next_f32() * j).max(0.05);
            }
        }
        if opacity <= 0.001 || flow <= 0.001 {
            return None;
        }

        let eff_blend = if self.params.style.transfer_enabled
            && self.params.style.blend_mode != BlendMode::Normal
        {
            self.params.style.blend_mode
        } else {
            self.params.blend_mode
        };
        let per_dab_color_mode =
            self.params.style.color_dynamics_enabled && !self.params.eraser_mode;

        let radius = (eff_size * 0.5).max(0.5);
        let is_one_px = eff_size <= 1.25 && self.params.custom_tip.is_none();
        let r_ceil = if is_one_px {
            1
        } else {
            radius.ceil() as i32 + 1
        };

        // Clip dab bounds against both surface and active selection bounding box!
        let mut bx0 = cx.floor() as i32 - r_ceil;
        let mut by0 = cy.floor() as i32 - r_ceil;
        let mut bx1 = cx.ceil() as i32 + r_ceil + 1;
        let mut by1 = cy.ceil() as i32 + r_ceil + 1;
        if let Some(sel) = selection
            && let Some(sb) = sel.bounds()
        {
            bx0 = bx0.max(sb.x0 as i32);
            by0 = by0.max(sb.y0 as i32);
            bx1 = bx1.min(sb.x1 as i32);
            by1 = by1.min(sb.y1 as i32);
        }
        let bounds = PixelRect::from_clamped(bx0, by0, bx1, by1, self.width, self.height)?;

        let w = self.width as usize;
        let width = self.width;
        let height = self.height;
        let hardness = self.params.hardness.clamp(0.0, 1.0);
        let snap_px_x = cx.floor() as u32;
        let snap_px_y = cy.floor() as u32;
        let custom_tip = self.params.custom_tip.as_deref();
        let tip_shape = self.params.tip_shape;
        let alpha_locked = self.params.alpha_locked;
        let eraser_mode = self.params.eraser_mode;

        let sample_pixel_cov = |px: u32, py: u32, dy: f32| -> f32 {
            if let Some(mask) = custom_tip {
                let dx = px as f32 + 0.5 - cx;
                let lx = dx * cos_a - dy * sin_a;
                let ly = (dx * sin_a + dy * cos_a) / eff_roundness;
                let u = (lx / (radius * 2.0)) + 0.5;
                let v = (ly / (radius * 2.0)) + 0.5;
                mask.sample_bilinear(u, v)
            } else {
                eval_dab_coverage(
                    tip_shape,
                    is_one_px,
                    snap_px_x,
                    snap_px_y,
                    px,
                    py,
                    cx,
                    dy,
                    cos_a,
                    sin_a,
                    eff_roundness,
                    radius,
                    hardness,
                )
            }
        };

        let mut mod_x0 = u32::MAX;
        let mut mod_y0 = u32::MAX;
        let mut mod_x1 = 0u32;
        let mut mod_y1 = 0u32;

        let tx0 = bounds.x0 / STROKE_TILE_SIZE;
        let ty0 = bounds.y0 / STROKE_TILE_SIZE;
        let tx1 = (bounds.x1 - 1) / STROKE_TILE_SIZE;
        let ty1 = (bounds.y1 - 1) / STROKE_TILE_SIZE;

        for ty in ty0..=ty1 {
            let tile_origin_y = ty * STROKE_TILE_SIZE;
            let tile_y0 = tile_origin_y.max(bounds.y0);
            let tile_y1 = (tile_origin_y + STROKE_TILE_SIZE).min(bounds.y1);

            for tx in tx0..=tx1 {
                let tile_origin_x = tx * STROKE_TILE_SIZE;
                let tile_x0 = tile_origin_x.max(bounds.x0);
                let tile_x1 = (tile_origin_x + STROKE_TILE_SIZE).min(bounds.x1);

                // Skip allocating a sparse tile if no pixel inside this tile is actually hit.
                if !self.snapshot_tiles.contains_key(&(tx, ty))
                    || !self.coverage_tiles.contains_key(&(tx, ty))
                {
                    let mut any_hit = false;
                    'probe: for py in tile_y0..tile_y1 {
                        let dy = py as f32 + 0.5 - cy;
                        for px in tile_x0..tile_x1 {
                            let sel_a = selection.map_or(1.0, |s| s.alpha_at(px, py));
                            if sel_a <= 1e-4 {
                                continue;
                            }
                            if sample_pixel_cov(px, py, dy) > 1e-4 {
                                any_hit = true;
                                break 'probe;
                            }
                        }
                    }
                    if !any_hit {
                        continue;
                    }
                }

                // Lazily capture the pre-stroke snapshot and zeroed coverage tile before any
                // pixel in `(tx, ty)` is mutated in `target_rgba`.
                let snap_tile = self
                    .snapshot_tiles
                    .entry((tx, ty))
                    .or_insert_with(|| capture_snapshot_tile(width, height, target_rgba, tx, ty));
                let cov_tile = self
                    .coverage_tiles
                    .entry((tx, ty))
                    .or_insert_with(alloc_zeroed_coverage_tile);

                for py in tile_y0..tile_y1 {
                    let dy = py as f32 + 0.5 - cy;
                    let local_y = (py - tile_origin_y) as usize;
                    for px in tile_x0..tile_x1 {
                        let sel_a = selection.map_or(1.0, |s| s.alpha_at(px, py));
                        if sel_a <= 1e-4 {
                            continue;
                        }

                        let dab_cov = sample_pixel_cov(px, py, dy);
                        if dab_cov <= 1e-4 {
                            continue;
                        }

                        let local_x = (px - tile_origin_x) as usize;
                        let tile_pidx = local_y * (STROKE_TILE_SIZE as usize) + local_x;
                        let tile_off = tile_pidx * 4;
                        let off = ((py as usize) * w + (px as usize)) * 4;
                        let out = if per_dab_color_mode {
                            let dst = [
                                target_rgba[off],
                                target_rgba[off + 1],
                                target_rgba[off + 2],
                                target_rgba[off + 3],
                            ];
                            let dab_alpha = (dab_cov * flow * opacity * sel_a).clamp(0.0, 1.0);
                            composite_stroke_pixel(
                                dst,
                                dab_color,
                                dab_alpha,
                                eff_blend,
                                alpha_locked,
                                false,
                            )
                        } else {
                            let eff_dab = dab_cov * flow * sel_a;
                            let acc = cov_tile[tile_pidx];
                            let next_acc = (acc + eff_dab * (1.0 - acc)).min(1.0);
                            cov_tile[tile_pidx] = next_acc;

                            let stroke_alpha = next_acc.min(opacity * sel_a);
                            let snap = [
                                snap_tile[tile_off],
                                snap_tile[tile_off + 1],
                                snap_tile[tile_off + 2],
                                snap_tile[tile_off + 3],
                            ];
                            composite_stroke_pixel(
                                snap,
                                dab_color,
                                stroke_alpha,
                                eff_blend,
                                alpha_locked,
                                eraser_mode,
                            )
                        };

                        if target_rgba[off..off + 4] != out {
                            target_rgba[off..off + 4].copy_from_slice(&out);
                            mod_x0 = mod_x0.min(px);
                            mod_y0 = mod_y0.min(py);
                            mod_x1 = mod_x1.max(px + 1);
                            mod_y1 = mod_y1.max(py + 1);
                        }
                    }
                }
            }
        }

        if mod_x0 < mod_x1 && mod_y0 < mod_y1 {
            Some(PixelRect {
                x0: mod_x0,
                y0: mod_y0,
                x1: mod_x1,
                y1: mod_y1,
            })
        } else {
            None
        }
    }
}

/// Render a 3-Slice Art-Ribbon image (Head – Stretch/Tile Body – Tail) warped cleanly along any
/// polyline path, returning a lightweight `PixelPatchUndo` covering the modified bounding box.
#[allow(clippy::too_many_arguments)]
pub fn render_art_ribbon_along_polyline(
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    target_rgba: &mut [u8],
    selection: Option<&SelectionMask>,
    params: &BrushStrokeParams,
    ribbon: &ArtRibbonImage,
    points: &[(f32, f32)],
) -> Option<PixelPatchUndo> {
    if points.len() < 2 || width == 0 || height == 0 || ribbon.width == 0 || ribbon.height == 0 {
        return None;
    }
    // Build cumulative arc-length table for non-degenerate segments
    struct RibbonSeg {
        a: (f32, f32),
        b: (f32, f32),
        s0: f32,
        len: f32,
        tangent: (f32, f32),
    }
    let mut segs: Vec<RibbonSeg> = Vec::new();
    let mut total_len = 0.0_f32;
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for pair in points.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = dx.hypot(dy);
        if len < 1e-4 {
            continue;
        }
        let tx = dx / len;
        let ty = dy / len;
        segs.push(RibbonSeg {
            a,
            b,
            s0: total_len,
            len,
            tangent: (tx, ty),
        });
        total_len += len;
        min_x = min_x.min(a.0).min(b.0);
        min_y = min_y.min(a.1).min(b.1);
        max_x = max_x.max(a.0).max(b.0);
        max_y = max_y.max(a.1).max(b.1);
    }
    if segs.is_empty() || total_len < 1e-3 {
        return None;
    }

    let ribbon_h = params.size.max(2.0);
    let half_w = ribbon_h * 0.5;
    let pad = half_w + 2.0;
    let mut bx0 = (min_x - pad).floor() as i32;
    let mut by0 = (min_y - pad).floor() as i32;
    let mut bx1 = (max_x + pad).ceil() as i32;
    let mut by1 = (max_y + pad).ceil() as i32;
    if let Some(sel) = selection
        && let Some(sb) = sel.bounds()
    {
        bx0 = bx0.max(sb.x0 as i32);
        by0 = by0.max(sb.y0 as i32);
        bx1 = bx1.min(sb.x1 as i32);
        by1 = by1.min(sb.y1 as i32);
    }
    let bounds = PixelRect::from_clamped(bx0, by0, bx1, by1, width, height)?;
    let bw = bounds.width() as usize;
    let bh = bounds.height() as usize;

    // Nearest-segment projection map within `bounds`: (dist2, arc_s, signed_perp)
    let mut best = vec![(f32::INFINITY, 0.0_f32, 0.0_f32); bw * bh];
    let max_d = half_w + 1.0;
    let max_d2 = max_d * max_d;

    for seg in &segs {
        let (a, b, s0, seg_len, (tx, ty)) = (seg.a, seg.b, seg.s0, seg.len, seg.tangent);
        let sx0 = ((a.0.min(b.0) - max_d).floor() as i32).max(bounds.x0 as i32) as u32;
        let sy0 = ((a.1.min(b.1) - max_d).floor() as i32).max(bounds.y0 as i32) as u32;
        let sx1 = ((a.0.max(b.0) + max_d).ceil() as i32).min(bounds.x1 as i32) as u32;
        let sy1 = ((a.1.max(b.1) + max_d).ceil() as i32).min(bounds.y1 as i32) as u32;
        if sx0 >= sx1 || sy0 >= sy1 {
            continue;
        }
        // Normal pointing "down/right" of tangent
        let nx = -ty;
        let ny = tx;
        for py in sy0..sy1 {
            let cy = py as f32 + 0.5 - a.1;
            let row = (py - bounds.y0) as usize * bw;
            for px in sx0..sx1 {
                let cx = px as f32 + 0.5 - a.0;
                let proj = cx * tx + cy * ty;
                let t_clamped = proj.clamp(0.0, seg_len);
                let qx = cx - tx * t_clamped;
                let qy = cy - ty * t_clamped;
                let d2 = qx * qx + qy * qy;
                if d2 > max_d2 {
                    continue;
                }
                let idx = row + (px - bounds.x0) as usize;
                if d2 < best[idx].0 {
                    // Preserve signed perpendicular side relative to segment normal
                    let signed_perp = cx * nx + cy * ny;
                    best[idx] = (d2, s0 + t_clamped, signed_perp);
                }
            }
        }
    }

    let before = extract_rgba_patch(target_rgba, width, bounds);
    let aspect = ribbon.width as f32 / ribbon.height as f32;
    let cfg = &params.style.art_ribbon;
    let opacity = params.opacity.clamp(0.0, 1.0);
    let eff_blend = if params.style.transfer_enabled {
        params.style.blend_mode
    } else {
        params.blend_mode
    };
    let w_usize = width as usize;
    let mut modified = false;

    for ly in 0..bh {
        let py = bounds.y0 + ly as u32;
        let row = ly * bw;
        for lx in 0..bw {
            let (d2, arc_s, signed_perp) = best[row + lx];
            if !d2.is_finite() {
                continue;
            }
            let abs_d = d2.sqrt();
            if abs_d > half_w + 0.75 {
                continue;
            }
            let px = bounds.x0 + lx as u32;
            let sel_a = selection.map_or(1.0, |s| s.alpha_at(px, py));
            if sel_a <= 1e-4 {
                continue;
            }
            let edge_aa = if abs_d <= half_w - 0.5 {
                1.0
            } else {
                ((half_w + 0.75 - abs_d) / 1.25).clamp(0.0, 1.0)
            };
            let signed_d = abs_d.copysign(signed_perp);
            let mut v = (signed_d / ribbon_h) + 0.5;
            if cfg.flip_y {
                v = 1.0 - v;
            }
            if !(0.0..=1.0).contains(&v) {
                continue;
            }
            let u = map_3slice_ribbon_u(arc_s, total_len, ribbon_h, aspect, cfg);
            let sample = ribbon.sample_bilinear_rgba(u, v);
            let eff_a = (sample[3] * edge_aa * opacity * sel_a).clamp(0.0, 1.0);
            if eff_a <= 1e-4 {
                continue;
            }
            let src_rgb = if cfg.tint_with_fg {
                params.color
            } else {
                [
                    (sample[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                    (sample[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                    (sample[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                ]
            };
            let off = (py as usize * w_usize + px as usize) * 4;
            let dst = [
                target_rgba[off],
                target_rgba[off + 1],
                target_rgba[off + 2],
                target_rgba[off + 3],
            ];
            let out = composite_stroke_pixel(
                dst,
                src_rgb,
                eff_a,
                eff_blend,
                params.alpha_locked,
                params.eraser_mode,
            );
            target_rgba[off..off + 4].copy_from_slice(&out);
            modified = true;
        }
    }

    if !modified {
        return None;
    }
    let after = extract_rgba_patch(target_rgba, width, bounds);
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect: bounds,
        before,
        after,
    })
}

/// Stroke an entire polyline (e.g. a live preview curve or a flattened Vector Path) with exact
/// total arc-length so both Start Taper & End Taper, Gradient Along Stroke, and 3-Slice Art
/// Ribbons map cleanly from `0.0` to `1.0`.
#[allow(clippy::too_many_arguments)]
pub fn stroke_polyline_with_brush(
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    target_rgba: &mut [u8],
    selection: Option<&SelectionMask>,
    params: BrushStrokeParams,
    points: &[(f32, f32)],
) -> Option<PixelPatchUndo> {
    if points.is_empty() {
        return None;
    }
    if params.style.art_ribbon.enabled
        && let Some(ribbon) = params.art_ribbon.as_deref()
    {
        return render_art_ribbon_along_polyline(
            doc_id,
            layer_id,
            width,
            height,
            target_rgba,
            selection,
            &params,
            ribbon,
            points,
        );
    }
    let mut total_len = 0.0_f32;
    for pair in points.windows(2) {
        total_len += (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
    }
    let (mut session, _) = BrushStrokeSession::begin_with_length(
        doc_id,
        layer_id,
        width,
        height,
        target_rgba,
        selection,
        params,
        points[0].0,
        points[0].1,
        Some(total_len.max(1.0)),
    );
    for pair in points.windows(2) {
        let dirty = session.stroke_segment(target_rgba, selection, pair[0], pair[1]);
        session.total_dirty = PixelRect::union_opt(session.total_dirty, dirty);
    }
    session.finish(target_rgba)
}

fn jitter_rgb_hsl(rgb: [u8; 3], dh_deg: f32, ds: f32, dl: f32) -> [u8; 3] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut l = (max + min) * 0.5;
    let mut s = if d <= 1e-6 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6)
    };
    let mut h = if d <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    h = (h + dh_deg).rem_euclid(360.0);
    s = (s + ds).clamp(0.0, 1.0);
    l = (l + dl).clamp(0.0, 1.0);

    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c * 0.5;
    let (rr, gg, bb) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((rr + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((gg + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((bb + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn smooth_point(
    mode: BrushSmoothingMode,
    amount: f32,
    last_smooth: (f32, f32),
    x: f32,
    y: f32,
) -> (f32, f32) {
    match mode {
        BrushSmoothingMode::Off => (x, y),
        BrushSmoothingMode::Basic => {
            let k = (1.0 - amount * 0.65).clamp(0.15, 1.0);
            (
                last_smooth.0 + (x - last_smooth.0) * k,
                last_smooth.1 + (y - last_smooth.1) * k,
            )
        }
        BrushSmoothingMode::Stabilizer => {
            let k = (1.0 - amount * 0.85).clamp(0.08, 0.9);
            (
                last_smooth.0 + (x - last_smooth.0) * k,
                last_smooth.1 + (y - last_smooth.1) * k,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_dab_coverage(
    tip_shape: BrushTipShape,
    is_one_px: bool,
    snap_px_x: u32,
    snap_px_y: u32,
    px: u32,
    py: u32,
    cx: f32,
    dy: f32,
    cos_a: f32,
    sin_a: f32,
    roundness: f32,
    radius: f32,
    hardness: f32,
) -> f32 {
    if is_one_px {
        return if px == snap_px_x && py == snap_px_y {
            1.0
        } else {
            0.0
        };
    }
    let dx = px as f32 + 0.5 - cx;
    let lx = dx * cos_a - dy * sin_a;
    let ly = (dx * sin_a + dy * cos_a) / roundness;
    match tip_shape {
        BrushTipShape::Round | BrushTipShape::Square => {
            let norm_dist = match tip_shape {
                BrushTipShape::Round => (lx * lx + ly * ly).sqrt() / radius,
                _ => lx.abs().max(ly.abs()) / radius,
            };
            if norm_dist >= 1.0 {
                0.0
            } else if hardness >= 0.99 {
                1.0
            } else {
                let inner = hardness * 0.92;
                if norm_dist <= inner {
                    1.0
                } else {
                    let t = ((norm_dist - inner) / (1.0 - inner)).clamp(0.0, 1.0);
                    1.0 - (t * t * (3.0 - 2.0 * t))
                }
            }
        }
        BrushTipShape::SoftStar => {
            // 4-point sparkle/glow star: bright soft core + crisp tapered cardinal rays
            let nx = (lx / radius).abs();
            let ny = (ly / radius).abs();
            let r = (nx * nx + ny * ny).sqrt();
            if r >= 1.0 {
                return 0.0;
            }
            let core = (1.0 - (r / 0.42).min(1.0)).powi(2);
            let ray_x =
                ((1.0 - nx) * (1.0 - (ny / (0.18 * (1.0 - nx * 0.7).max(0.15))).min(1.0))).max(0.0);
            let ray_y =
                ((1.0 - ny) * (1.0 - (nx / (0.18 * (1.0 - ny * 0.7).max(0.15))).min(1.0))).max(0.0);
            let star = core.max(ray_x).max(ray_y);
            let boost = 0.6 + 0.4 * hardness;
            (star * boost / 0.6).clamp(0.0, 1.0)
        }
        BrushTipShape::Chalk => {
            let norm_dist = (lx * lx + ly * ly).sqrt() / radius;
            if norm_dist >= 1.0 {
                return 0.0;
            }
            let base = if hardness >= 0.99 {
                1.0
            } else {
                let inner = hardness * 0.85;
                if norm_dist <= inner {
                    1.0
                } else {
                    let t = ((norm_dist - inner) / (1.0 - inner)).clamp(0.0, 1.0);
                    1.0 - (t * t * (3.0 - 2.0 * t))
                }
            };
            // Deterministic spatial chalk grain hash
            let h = (px.wrapping_mul(374_761_393) ^ py.wrapping_mul(668_265_263))
                .wrapping_mul(1_274_126_177);
            let grain = ((h >> 24) as f32) / 255.0;
            let threshold = 0.28 + (1.0 - base) * 0.45;
            if grain < threshold {
                0.0
            } else {
                (base * ((grain - threshold) / (1.0 - threshold).max(0.05))).clamp(0.0, 1.0)
            }
        }
    }
}

/// Live per-stroke Quick Mask (`Q`) brush session painting directly onto an 8-bit `SelectionMask`.
///
/// - `eraser_mode == false`: paints white (`255`) to select.
/// - `eraser_mode == true`: paints black (`0`) to deselect.
pub struct BrushMaskStrokeSession {
    doc_id: u64,
    width: u32,
    height: u32,
    params: BrushStrokeParams,
    snapshot_mask: Vec<u8>,
    coverage_acc: Vec<f32>,
    total_dirty: Option<PixelRect>,
    last_smooth: (f32, f32),
    spacing_carry: f32,
    cos_a: f32,
    sin_a: f32,
}

impl BrushMaskStrokeSession {
    /// Start a live Quick Mask stroke on `mask` at document coordinates `(x, y)`.
    pub fn begin(
        doc_id: u64,
        mask: &mut SelectionMask,
        params: BrushStrokeParams,
        x: f32,
        y: f32,
    ) -> (Self, Option<PixelRect>) {
        let width = mask.width();
        let height = mask.height();
        let rad = (-params.angle_deg).to_radians();
        let mut session = Self {
            doc_id,
            width,
            height,
            params,
            snapshot_mask: mask.raw_mask().to_vec(),
            coverage_acc: vec![0.0; (width as usize) * (height as usize)],
            total_dirty: None,
            last_smooth: (x, y),
            spacing_carry: 0.0,
            cos_a: rad.cos(),
            sin_a: rad.sin(),
        };
        let dirty = session.stamp_dab(mask, x, y);
        session.total_dirty = PixelRect::union_opt(session.total_dirty, dirty);
        (session, dirty)
    }

    pub fn doc_id(&self) -> u64 {
        self.doc_id
    }

    pub fn last_point(&self) -> (f32, f32) {
        self.last_smooth
    }

    /// Advance the Quick Mask stroke to `(x, y)` with smoothing & spacing.
    pub fn move_to(&mut self, mask: &mut SelectionMask, x: f32, y: f32) -> Option<PixelRect> {
        let (sx, sy) = smooth_point(
            self.params.smoothing_mode,
            self.params.smoothing_amount,
            self.last_smooth,
            x,
            y,
        );
        let dirty = self.stroke_segment(mask, self.last_smooth, (sx, sy));
        self.last_smooth = (sx, sy);
        self.total_dirty = PixelRect::union_opt(self.total_dirty, dirty);
        dirty
    }

    /// Finish the Quick Mask stroke, rebuild the selection contour cache, and return `UndoDelta::SelectionPatch`.
    pub fn finish(self, mask: &mut SelectionMask) -> Option<UndoDelta> {
        mask.rebuild_cache();
        if self.snapshot_mask.as_slice() == mask.raw_mask() {
            return None;
        }
        Some(UndoDelta::SelectionPatch {
            doc_id: self.doc_id,
            before: Some(self.snapshot_mask),
            after: Some(mask.raw_mask().to_vec()),
            width: self.width,
            height: self.height,
        })
    }

    fn stroke_segment(
        &mut self,
        mask: &mut SelectionMask,
        a: (f32, f32),
        b: (f32, f32),
    ) -> Option<PixelRect> {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 1e-4 {
            return None;
        }
        let step = (self.params.size * self.params.spacing.clamp(0.02, 2.0)).max(0.75);
        let mut d = step - self.spacing_carry;
        let mut dirty = None;
        while d <= dist {
            let t = d / dist;
            let px = a.0 + dx * t;
            let py = a.1 + dy * t;
            dirty = PixelRect::union_opt(dirty, self.stamp_dab(mask, px, py));
            d += step;
        }
        self.spacing_carry = (dist - (d - step)).max(0.0);
        dirty
    }

    fn stamp_dab(&mut self, mask: &mut SelectionMask, cx: f32, cy: f32) -> Option<PixelRect> {
        if self.params.opacity <= 0.001 || self.params.flow <= 0.001 {
            return None;
        }
        let radius = (self.params.size * 0.5).max(0.5);
        let is_one_px = self.params.size <= 1.25;
        let r_ceil = if is_one_px {
            1
        } else {
            radius.ceil() as i32 + 1
        };

        let bounds = PixelRect::from_clamped(
            cx.floor() as i32 - r_ceil,
            cy.floor() as i32 - r_ceil,
            cx.ceil() as i32 + r_ceil + 1,
            cy.ceil() as i32 + r_ceil + 1,
            self.width,
            self.height,
        )?;

        let w = self.width as usize;
        let roundness = self.params.roundness.clamp(0.1, 1.0);
        let hardness = self.params.hardness.clamp(0.0, 1.0);
        let flow = self.params.flow.clamp(0.0, 1.0);
        let opacity = self.params.opacity.clamp(0.0, 1.0);
        let snap_px_x = cx.floor() as u32;
        let snap_px_y = cy.floor() as u32;
        let target_val = if self.params.eraser_mode { 0.0 } else { 255.0 };

        let raw = mask.raw_mask_mut();
        let mut mod_x0 = u32::MAX;
        let mut mod_y0 = u32::MAX;
        let mut mod_x1 = 0u32;
        let mut mod_y1 = 0u32;

        for py in bounds.y0..bounds.y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in bounds.x0..bounds.x1 {
                let dab_cov = eval_dab_coverage(
                    self.params.tip_shape,
                    is_one_px,
                    snap_px_x,
                    snap_px_y,
                    px,
                    py,
                    cx,
                    dy,
                    self.cos_a,
                    self.sin_a,
                    roundness,
                    radius,
                    hardness,
                );
                if dab_cov <= 1e-4 {
                    continue;
                }

                let pidx = (py as usize) * w + (px as usize);
                let eff_dab = dab_cov * flow;
                let acc = self.coverage_acc[pidx];
                let next_acc = (acc + eff_dab * (1.0 - acc)).min(1.0);
                self.coverage_acc[pidx] = next_acc;

                let stroke_alpha = next_acc.min(opacity);
                let snap = self.snapshot_mask[pidx] as f32;
                let out = (snap + (target_val - snap) * stroke_alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                if raw[pidx] != out {
                    raw[pidx] = out;
                    mod_x0 = mod_x0.min(px);
                    mod_y0 = mod_y0.min(py);
                    mod_x1 = mod_x1.max(px + 1);
                    mod_y1 = mod_y1.max(py + 1);
                }
            }
        }

        if mod_x0 < mod_x1 && mod_y0 < mod_y1 {
            Some(PixelRect {
                x0: mod_x0,
                y0: mod_y0,
                x1: mod_x1,
                y1: mod_y1,
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::surface::apply_rgba_patch;

    fn test_brush_params(size: f32, opacity: f32, flow: f32) -> BrushStrokeParams {
        BrushStrokeParams {
            color: [240, 48, 32],
            bg_color: [24, 96, 220],
            tip_shape: BrushTipShape::Round,
            size,
            hardness: 0.85,
            opacity,
            flow,
            spacing: 0.2,
            roundness: 1.0,
            angle_deg: 0.0,
            smoothing_mode: BrushSmoothingMode::Off,
            smoothing_amount: 0.0,
            blend_mode: BlendMode::Normal,
            alpha_locked: false,
            eraser_mode: false,
            style: BrushStyleConfig::default(),
            custom_tip: None,
            art_ribbon: None,
        }
    }

    #[test]
    fn sparse_brush_session_uses_minimal_tiles_on_large_canvas() {
        let (w, h) = (2048u32, 2048u32);
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        for y in 0..h {
            for x in 0..w {
                let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
                buf[off] = (x & 0xFF) as u8;
                buf[off + 1] = (y & 0xFF) as u8;
                buf[off + 2] = ((x ^ y) & 0xFF) as u8;
                buf[off + 3] = 200;
            }
        }
        let original = buf.clone();

        // Stroke straddling a single 64x64 tile intersection at (128, 128) touches at most 4 tiles.
        let params = test_brush_params(12.0, 0.7, 0.6);
        let (mut sess, initial_dirty) =
            BrushStrokeSession::begin(1, 1, w, h, &mut buf, None, params, 128.0, 128.0);
        assert!(initial_dirty.is_some());
        sess.move_to(&mut buf, None, 132.0, 130.0);

        assert!(
            !sess.snapshot_tiles.is_empty() && sess.snapshot_tiles.len() <= 4,
            "expected 1..=4 snapshot tiles, got {}",
            sess.snapshot_tiles.len()
        );
        assert_eq!(sess.coverage_tiles.len(), sess.snapshot_tiles.len());

        let center_off = (129 * w as usize + 130) * 4;
        assert_ne!(
            &buf[center_off..center_off + 4],
            &original[center_off..center_off + 4]
        );

        let undo = sess.finish(&buf).expect("expected dirty PixelPatchUndo");
        assert_ne!(undo.before, undo.after);

        apply_rgba_patch(&mut buf, w, undo.rect, &undo.before);
        assert_eq!(buf, original, "undo must restore exact original pixels");
    }

    #[test]
    fn sparse_brush_session_handles_untouched_rect_tiles_and_per_dab_color_mode() {
        let (w, h) = (256u32, 256u32);
        let mut buf = vec![42u8; (w as usize) * (h as usize) * 4];
        let original = buf.clone();

        let mut params = test_brush_params(8.0, 0.85, 0.75);
        params.spacing = 2.0;
        params.style.color_dynamics_enabled = true;
        params.style.color_source = BrushColorSource::FgBgJitter;
        params.style.hue_jitter_pct = 25;

        // Paint diagonal dabs across multiple tiles with large spacing so interior bounding-box
        // tiles remain untouched (testing `finish()` fallback to `target_rgba`), while also
        // exercising `per_dab_color_mode`.
        let (mut sess, _) =
            BrushStrokeSession::begin(1, 1, w, h, &mut buf, None, params, 10.0, 10.0);
        sess.move_to(&mut buf, None, 200.0, 200.0);

        assert!(
            sess.snapshot_tiles.contains_key(&(0, 0)),
            "start tile should be captured"
        );
        assert!(
            !sess.snapshot_tiles.contains_key(&(3, 0)),
            "off-diagonal corner tile inside total_dirty should remain untouched"
        );

        let undo = sess.finish(&buf).expect("expected dirty PixelPatchUndo");
        assert_ne!(buf, original);
        apply_rgba_patch(&mut buf, w, undo.rect, &undo.before);
        assert_eq!(buf, original);
    }

    #[test]
    fn freehand_end_taper_replays_tail_and_preserves_exact_undo() {
        let (w, h) = (180u32, 64u32);
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        let original = buf.clone();

        let mut params = test_brush_params(20.0, 1.0, 1.0);
        params.spacing = 0.1;
        params.style.shape_dynamics_enabled = true;
        params.style.start_taper_pct = 0;
        params.style.end_taper_pct = 35;

        let (mut sess, _) =
            BrushStrokeSession::begin(1, 1, w, h, &mut buf, None, params, 20.0, 32.0);
        for x in (30..=160).step_by(10) {
            sess.move_to(&mut buf, None, x as f32, 32.0);
        }
        let (undo_opt, replayed_dirty) = sess.finish_with_taper(&mut buf, None);
        assert!(replayed_dirty.is_some(), "end taper should replay tail");
        let undo = undo_opt.expect("expected undo patch");

        // Measure vertical opaque thickness at middle (x=70) vs near end (x=156)
        let col_thickness = |x: u32| -> u32 {
            (0..h)
                .filter(|&y| buf[((y * w + x) * 4 + 3) as usize] > 128)
                .count() as u32
        };
        let mid_thick = col_thickness(70);
        let end_thick = col_thickness(156);
        assert!(mid_thick >= 16, "middle should be full width: {mid_thick}");
        assert!(
            end_thick < mid_thick / 2,
            "end ({end_thick}) must taper narrower than middle ({mid_thick})"
        );

        // Undo must still restore exact pre-stroke canvas
        apply_rgba_patch(&mut buf, w, undo.rect, &undo.before);
        assert_eq!(buf, original);
    }
}
