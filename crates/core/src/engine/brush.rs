//! Reusable Krita + Patchy Live Brush Engine (`BrushSpec`, `BrushPresetSpec`, `BrushStrokeSession`).
//!
//! - **Patchy Snapshot Compositor**: accumulates per-dab `Flow` into `coverage_acc`, caps at
//!   `Opacity * Selection`, and blends once from the stroke-start snapshot → 0% overlap seams.
//! - **Krita Brush Mechanics**: Weighted Stabilizer smoothing, `Round` (smooth Hardness falloff +
//!   Roundness ellipse + Angle) and pixel-snapped `Square`, Alpha Lock, Eraser Mode (`E`), and
//!   8 built-in Krita/Patchy presets.
//! - **Direct Quick Mask painting**: can also paint directly into a `SelectionMask` (`Q` mode).

use painter_protocol::{BlendMode, BrushSmoothingMode, BrushTipShape};

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::history::UndoDelta;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Built-in Krita + Patchy brush preset definition.
#[derive(Debug, Clone, Copy)]
pub struct BrushPresetSpec {
    pub id: &'static str,
    pub name: &'static str,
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

pub const BUILTIN_BRUSH_PRESETS: &[BrushPresetSpec] = &[
    BrushPresetSpec {
        id: "hard_round",
        name: "Hard Round",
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
#[derive(Debug, Clone, Copy)]
pub struct BrushStrokeParams {
    pub color: [u8; 3],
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
}

/// Live per-stroke painting session with Snapshot Compositor + Weighted Stabilizer.
pub struct BrushStrokeSession {
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    params: BrushStrokeParams,
    snapshot_rgba: Vec<u8>,
    coverage_acc: Vec<f32>,
    total_dirty: Option<PixelRect>,
    last_raw: (f32, f32),
    last_smooth: (f32, f32),
    spacing_carry: f32,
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
        let rad = (-params.angle_deg).to_radians();
        let mut session = Self {
            doc_id,
            layer_id,
            width,
            height,
            params,
            snapshot_rgba: target_rgba.to_vec(),
            coverage_acc: vec![0.0; (width as usize) * (height as usize)],
            total_dirty: None,
            last_raw: (x, y),
            last_smooth: (x, y),
            spacing_carry: 0.0,
            cos_a: rad.cos(),
            sin_a: rad.sin(),
        };
        let dirty = session.stamp_dab(target_rgba, selection, x, y);
        session.total_dirty = PixelRect::union_opt(session.total_dirty, dirty);
        (session, dirty)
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
        self.spacing_carry = 0.0;
        let dirty = self.stroke_segment(target_rgba, selection, from, to);
        self.last_smooth = to;
        self.total_dirty = PixelRect::union_opt(self.total_dirty, dirty);
        dirty
    }

    /// Finish the stroke and produce a lightweight `PixelPatchUndo` containing only `total_dirty`.
    pub fn finish(self, target_rgba: &[u8]) -> Option<PixelPatchUndo> {
        let rect = self.total_dirty?;
        let before = extract_rgba_patch(&self.snapshot_rgba, self.width, rect);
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
        let step = (self.params.size * self.params.spacing.clamp(0.02, 2.0)).max(0.75);
        let mut d = step - self.spacing_carry;
        let mut dirty = None;
        while d <= dist {
            let t = d / dist;
            let px = a.0 + dx * t;
            let py = a.1 + dy * t;
            dirty = PixelRect::union_opt(dirty, self.stamp_dab(target_rgba, selection, px, py));
            d += step;
        }
        self.spacing_carry = (dist - (d - step)).max(0.0);
        dirty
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
        let radius = (self.params.size * 0.5).max(0.5);
        let is_one_px = self.params.size <= 1.25;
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
        let roundness = self.params.roundness.clamp(0.1, 1.0);
        let hardness = self.params.hardness.clamp(0.0, 1.0);
        let flow = self.params.flow.clamp(0.0, 1.0);
        let opacity = self.params.opacity.clamp(0.0, 1.0);
        let snap_px_x = cx.floor() as u32;
        let snap_px_y = cy.floor() as u32;

        let mut mod_x0 = u32::MAX;
        let mut mod_y0 = u32::MAX;
        let mut mod_x1 = 0u32;
        let mut mod_y1 = 0u32;

        for py in bounds.y0..bounds.y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in bounds.x0..bounds.x1 {
                let sel_a = selection.map_or(1.0, |s| s.alpha_at(px, py));
                if sel_a <= 1e-4 {
                    continue;
                }

                let dab_cov = if is_one_px {
                    if px == snap_px_x && py == snap_px_y {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    let dx = px as f32 + 0.5 - cx;
                    // Rotate into local brush tip space & apply roundness
                    let lx = dx * self.cos_a - dy * self.sin_a;
                    let ly = (dx * self.sin_a + dy * self.cos_a) / roundness;
                    let norm_dist = match self.params.tip_shape {
                        BrushTipShape::Round => (lx * lx + ly * ly).sqrt() / radius,
                        BrushTipShape::Square => lx.abs().max(ly.abs()) / radius,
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
                            // Smooth cubic falloff (zero harsh rings)
                            1.0 - (t * t * (3.0 - 2.0 * t))
                        }
                    }
                };

                if dab_cov <= 1e-4 {
                    continue;
                }

                let pidx = (py as usize) * w + (px as usize);
                let eff_dab = dab_cov * flow * sel_a;
                let acc = self.coverage_acc[pidx];
                let next_acc = (acc + eff_dab * (1.0 - acc)).min(1.0);
                self.coverage_acc[pidx] = next_acc;

                let stroke_alpha = next_acc.min(opacity * sel_a);
                let off = pidx * 4;
                let snap = [
                    self.snapshot_rgba[off],
                    self.snapshot_rgba[off + 1],
                    self.snapshot_rgba[off + 2],
                    self.snapshot_rgba[off + 3],
                ];
                let out = composite_stroke_pixel(
                    snap,
                    self.params.color,
                    stroke_alpha,
                    self.params.blend_mode,
                    self.params.alpha_locked,
                    self.params.eraser_mode,
                );
                if target_rgba[off..off + 4] != out {
                    target_rgba[off..off + 4].copy_from_slice(&out);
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
    let norm_dist = match tip_shape {
        BrushTipShape::Round => (lx * lx + ly * ly).sqrt() / radius,
        BrushTipShape::Square => lx.abs().max(ly.abs()) / radius,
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
