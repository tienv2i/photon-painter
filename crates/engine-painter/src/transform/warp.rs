//! Bicubic 4x4 Bézier mesh warp types, presets, and triangle-grid CPU resampling (`L2`, zero GUI).
//!
//! Preset constructions match Patchy's `warp_mesh.cpp` normalized to `[0, 1]^2` source quad coords.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::geom::{PixelRect, PixelSize};
use crate::selection::{MASK_TILE_LEN, SelectionMask};
use crate::shapes::VectorLayerData;
use crate::surface::{TILE_BYTES, TILE_SIZE, TiledSurface};

use super::math::{TransformMatrix, TransformResample};
use super::resample::{TileLookup, resample_pad, sample_mask, sample_rgba};
use super::transform_vector_data_matrix;

const MAX_FLAT_DST_TILES: u64 = 65_536;
const MIN_WARP_GRID: usize = 24;
const MAX_WARP_GRID: usize = 48;

/// Built-in warp envelope preset styles (normalized `[0, 1]^2` cubic Bézier meshes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarpStyle {
    #[default]
    Custom,
    Arc,
    ArcLower,
    ArcUpper,
    Arch,
    Bulge,
    ShellLower,
    ShellUpper,
    Flag,
    Wave,
    Fish,
    Rise,
    Fisheye,
    Inflate,
    Squeeze,
    Twist,
    Cylinder,
}

impl WarpStyle {
    pub const ALL: &'static [Self] = &[
        Self::Custom,
        Self::Arc,
        Self::ArcLower,
        Self::ArcUpper,
        Self::Arch,
        Self::Bulge,
        Self::ShellLower,
        Self::ShellUpper,
        Self::Flag,
        Self::Wave,
        Self::Fish,
        Self::Rise,
        Self::Fisheye,
        Self::Inflate,
        Self::Squeeze,
        Self::Twist,
        Self::Cylinder,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Arc => "arc",
            Self::ArcLower => "arc_lower",
            Self::ArcUpper => "arc_upper",
            Self::Arch => "arch",
            Self::Bulge => "bulge",
            Self::ShellLower => "shell_lower",
            Self::ShellUpper => "shell_upper",
            Self::Flag => "flag",
            Self::Wave => "wave",
            Self::Fish => "fish",
            Self::Rise => "rise",
            Self::Fisheye => "fisheye",
            Self::Inflate => "inflate",
            Self::Squeeze => "squeeze",
            Self::Twist => "twist",
            Self::Cylinder => "cylinder",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::Arc => "Arc",
            Self::ArcLower => "Arc Lower",
            Self::ArcUpper => "Arc Upper",
            Self::Arch => "Arch",
            Self::Bulge => "Bulge",
            Self::ShellLower => "Shell Lower",
            Self::ShellUpper => "Shell Upper",
            Self::Flag => "Flag",
            Self::Wave => "Wave",
            Self::Fish => "Fish",
            Self::Rise => "Rise",
            Self::Fisheye => "Fisheye",
            Self::Inflate => "Inflate",
            Self::Squeeze => "Squeeze",
            Self::Twist => "Twist",
            Self::Cylinder => "Cylinder",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "custom" | "none" | "default" => Some(Self::Custom),
            "arc" | "warparc" | "warp_arc" => Some(Self::Arc),
            "arc_lower" | "arclower" | "warparclower" => Some(Self::ArcLower),
            "arc_upper" | "arcupper" | "warparcupper" => Some(Self::ArcUpper),
            "arch" | "warparch" => Some(Self::Arch),
            "bulge" | "warpbulge" => Some(Self::Bulge),
            "shell_lower" | "shelllower" | "warpshelllower" => Some(Self::ShellLower),
            "shell_upper" | "shellupper" | "warpshellupper" => Some(Self::ShellUpper),
            "flag" | "warpflag" => Some(Self::Flag),
            "wave" | "warpwave" => Some(Self::Wave),
            "fish" | "warpfish" => Some(Self::Fish),
            "rise" | "warprise" => Some(Self::Rise),
            "fisheye" | "warpfisheye" => Some(Self::Fisheye),
            "inflate" | "warpinflate" => Some(Self::Inflate),
            "squeeze" | "warpsqueeze" => Some(Self::Squeeze),
            "twist" | "warptwist" => Some(Self::Twist),
            "cylinder" | "patchycylinderwrap" => Some(Self::Cylinder),
            _ => None,
        }
    }
}

fn default_unit_splits() -> Vec<f64> {
    vec![0.0, 1.0]
}

/// Composite `cols × rows` bicubic Bézier warp mesh in normalized `[0, 1]^2` source-quad coordinates.
///
/// Control points are stored row-major with `(3 * cols + 1) * (3 * rows + 1)` entries.
/// Anchor intersection nodes live at `(3 * c, 3 * r)`; adjacent entries are cubic tangent handles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarpMesh {
    #[serde(default = "default_unit_splits")]
    pub u_splits: Vec<f64>,
    #[serde(default = "default_unit_splits")]
    pub v_splits: Vec<f64>,
    pub points_uv: Vec<[f64; 2]>,
    pub style: WarpStyle,
    pub bend: f64,
}

impl Default for WarpMesh {
    fn default() -> Self {
        Self::identity()
    }
}

impl WarpMesh {
    /// Uniform `1×1` (4×4 control-point) identity grid `[(col / 3.0, row / 3.0)]`.
    pub fn identity() -> Self {
        Self::grid(1, 1)
    }

    /// Uniform `cols × rows` composite bicubic Bézier identity grid (`cols`, `rows` clamped to `1..=12`).
    pub fn grid(cols: usize, rows: usize) -> Self {
        let cols = cols.clamp(1, 12);
        let rows = rows.clamp(1, 12);
        let u_splits: Vec<f64> = (0..=cols).map(|i| (i as f64) / (cols as f64)).collect();
        let v_splits: Vec<f64> = (0..=rows).map(|j| (j as f64) / (rows as f64)).collect();
        let u_cnt = cols * 3 + 1;
        let v_cnt = rows * 3 + 1;
        let mut pts = Vec::with_capacity(u_cnt * v_cnt);
        for r in 0..v_cnt {
            let v = (r as f64) / ((v_cnt - 1) as f64);
            for c in 0..u_cnt {
                let u = (c as f64) / ((u_cnt - 1) as f64);
                pts.push([u, v]);
            }
        }
        Self { u_splits, v_splits, points_uv: pts, style: WarpStyle::Custom, bend: 0.0 }
    }

    pub fn cols(&self) -> usize {
        self.u_splits.len().saturating_sub(1).max(1)
    }

    pub fn rows(&self) -> usize {
        self.v_splits.len().saturating_sub(1).max(1)
    }

    pub fn u_stride(&self) -> usize {
        self.cols() * 3 + 1
    }

    pub fn v_stride(&self) -> usize {
        self.rows() * 3 + 1
    }

    /// Returns `true` when `idx` is an intersection anchor node `(3*c, 3*r)`.
    pub fn is_anchor(&self, idx: usize) -> bool {
        let us = self.u_stride();
        if idx >= self.points_uv.len() || us == 0 {
            return false;
        }
        (idx % us).is_multiple_of(3) && (idx / us).is_multiple_of(3)
    }

    /// Returns indices of all `(cols + 1) * (rows + 1)` intersection anchor nodes.
    pub fn anchor_indices(&self) -> Vec<usize> {
        let us = self.u_stride();
        let mut out = Vec::with_capacity((self.cols() + 1) * (self.rows() + 1));
        for r in 0..=self.rows() {
            for c in 0..=self.cols() {
                let idx = (r * 3) * us + (c * 3);
                if idx < self.points_uv.len() {
                    out.push(idx);
                }
            }
        }
        out
    }

    /// Returns `(anchor_idx, handle_idx)` pairs for drawing tangent arms around intersection anchors.
    pub fn tangent_arm_pairs(&self) -> Vec<(usize, usize)> {
        let us = self.u_stride();
        let vs = self.v_stride();
        let mut pairs = Vec::new();
        for r in 0..=self.rows() {
            let rr = r * 3;
            for c in 0..=self.cols() {
                let cc = c * 3;
                let a = rr * us + cc;
                if cc > 0 {
                    pairs.push((a, rr * us + (cc - 1)));
                }
                if cc + 1 < us {
                    pairs.push((a, rr * us + (cc + 1)));
                }
                if rr > 0 {
                    pairs.push((a, (rr - 1) * us + cc));
                }
                if rr + 1 < vs {
                    pairs.push((a, (rr + 1) * us + cc));
                }
            }
        }
        pairs
    }

    /// Returns `true` when every control point matches the uniform identity grid within `1e-6`.
    pub fn is_identity(&self) -> bool {
        let us = self.u_stride();
        let vs = self.v_stride();
        if self.points_uv.len() != us * vs {
            return false;
        }
        for r in 0..vs {
            let ri = (r / 3).min(self.rows() - 1);
            let rf = (r - ri * 3) as f64 / 3.0;
            let ev = self.v_splits[ri] + (self.v_splits[ri + 1] - self.v_splits[ri]) * rf;
            for c in 0..us {
                let ci = (c / 3).min(self.cols() - 1);
                let cf = (c - ci * 3) as f64 / 3.0;
                let eu = self.u_splits[ci] + (self.u_splits[ci + 1] - self.u_splits[ci]) * cf;
                let [u, v] = self.points_uv[r * us + c];
                if (u - eu).abs() >= 1e-6 || (v - ev).abs() >= 1e-6 {
                    return false;
                }
            }
        }
        true
    }

    fn locate_span(splits: &[f64], t: f64) -> (usize, f64) {
        let n = splits.len().saturating_sub(1).max(1);
        let tc = t.clamp(0.0, 1.0);
        let mut idx = n - 1;
        for i in 0..n {
            if tc <= splits[i + 1] || i + 1 == n {
                idx = i;
                break;
            }
        }
        let a = splits[idx];
        let b = splits[idx + 1];
        let span = (b - a).max(1e-9);
        (idx, ((tc - a) / span).clamp(0.0, 1.0))
    }

    /// Evaluates the composite bicubic Bézier warp mesh at `(u, v)` in normalized `[0, 1]^2` space.
    #[inline]
    pub fn eval_uv(&self, u: f64, v: f64) -> [f64; 2] {
        let us = self.u_stride();
        let (ci, lu) = Self::locate_span(&self.u_splits, u);
        let (ri, lv) = Self::locate_span(&self.v_splits, v);
        let wu = bernstein_cubic(lu);
        let wv = bernstein_cubic(lv);
        let mut rx = 0.0;
        let mut ry = 0.0;
        for (dr, &wr) in wv.iter().enumerate() {
            let base = (ri * 3 + dr) * us + ci * 3;
            for (dc, &wc) in wu.iter().enumerate() {
                if let Some(&p) = self.points_uv.get(base + dc) {
                    let w = wc * wr;
                    rx += w * p[0];
                    ry += w * p[1];
                }
            }
        }
        [rx, ry]
    }

    /// Inserts a vertical split line at normalized `u ∈ (0, 1)` via exact cubic De Casteljau
    /// subdivision, preserving the warped surface identically while adding intersection anchors.
    pub fn subdivide_u(&mut self, u: f64) -> bool {
        if !u.is_finite() || u <= 1e-3 || u >= 1.0 - 1e-3 || self.cols() >= 12 {
            return false;
        }
        if self.u_splits.iter().any(|&s| (s - u).abs() < 1e-3) {
            return false;
        }
        let (ci, t) = Self::locate_span(&self.u_splits, u);
        let old_us = self.u_stride();
        let vs = self.v_stride();
        let new_us = old_us + 3;
        let mut next_pts = Vec::with_capacity(new_us * vs);
        for row in 0..vs {
            let row_start = row * old_us;
            let seg = ci * 3;
            next_pts.extend_from_slice(&self.points_uv[row_start..row_start + seg]);
            let p0 = self.points_uv[row_start + seg];
            let p1 = self.points_uv[row_start + seg + 1];
            let p2 = self.points_uv[row_start + seg + 2];
            let p3 = self.points_uv[row_start + seg + 3];
            let [q0, q1, q2, q3, r1, r2, r3] = split_cubic(p0, p1, p2, p3, t);
            next_pts.extend_from_slice(&[q0, q1, q2, q3, r1, r2, r3]);
            next_pts.extend_from_slice(&self.points_uv[row_start + seg + 4..row_start + old_us]);
        }
        self.u_splits.insert(ci + 1, u);
        self.points_uv = next_pts;
        self.style = WarpStyle::Custom;
        true
    }

    /// Inserts a horizontal split line at normalized `v ∈ (0, 1)` via exact cubic De Casteljau
    /// subdivision, preserving the warped surface identically while adding intersection anchors.
    pub fn subdivide_v(&mut self, v: f64) -> bool {
        if !v.is_finite() || v <= 1e-3 || v >= 1.0 - 1e-3 || self.rows() >= 12 {
            return false;
        }
        if self.v_splits.iter().any(|&s| (s - v).abs() < 1e-3) {
            return false;
        }
        let (ri, t) = Self::locate_span(&self.v_splits, v);
        let us = self.u_stride();
        let old_vs = self.v_stride();
        let new_vs = old_vs + 3;
        let mut next_pts = vec![[0.0; 2]; us * new_vs];
        let seg = ri * 3;
        for row in 0..seg {
            next_pts[row * us..(row + 1) * us].copy_from_slice(&self.points_uv[row * us..(row + 1) * us]);
        }
        for col in 0..us {
            let p0 = self.points_uv[seg * us + col];
            let p1 = self.points_uv[(seg + 1) * us + col];
            let p2 = self.points_uv[(seg + 2) * us + col];
            let p3 = self.points_uv[(seg + 3) * us + col];
            let split = split_cubic(p0, p1, p2, p3, t);
            for (dr, pt) in split.into_iter().enumerate() {
                next_pts[(seg + dr) * us + col] = pt;
            }
        }
        for row in (seg + 4)..old_vs {
            let dst_row = row + 3;
            next_pts[dst_row * us..(dst_row + 1) * us].copy_from_slice(&self.points_uv[row * us..(row + 1) * us]);
        }
        self.v_splits.insert(ri + 1, v);
        self.points_uv = next_pts;
        self.style = WarpStyle::Custom;
        true
    }

    /// Reshapes the warp mesh to a `cols × rows` grid (`1..=12`). When called on a `1×1` warped
    /// mesh (e.g. a preset or custom bend), subdivides it cleanly to preserve the current warp shape.
    pub fn set_grid(&mut self, cols: usize, rows: usize) {
        let cols = cols.clamp(1, 12);
        let rows = rows.clamp(1, 12);
        if self.cols() == 1 && self.rows() == 1 && !self.is_identity() {
            for i in 1..cols {
                self.subdivide_u((i as f64) / (cols as f64));
            }
            for j in 1..rows {
                self.subdivide_v((j as f64) / (rows as f64));
            }
            return;
        }
        *self = Self::grid(cols, rows);
    }

    /// Moves control point `idx` to `next_uv`. When `idx` is an intersection anchor `(3*c, 3*r)`,
    /// its adjacent tangent handles and corner interior controls translate together to keep smoothness.
    pub fn move_point(&mut self, idx: usize, next_uv: [f64; 2]) {
        let Some(&old_uv) = self.points_uv.get(idx) else {
            return;
        };
        let du = next_uv[0] - old_uv[0];
        let dv = next_uv[1] - old_uv[1];
        if self.is_anchor(idx) && (self.cols() > 1 || self.rows() > 1) {
            self.move_anchors_delta(&[idx], [du, dv]);
        } else {
            self.points_uv[idx] = next_uv;
            self.style = WarpStyle::Custom;
        }
    }

    /// Translates one or more anchor indices (plus their adjacent tangent/interior points,
    /// deduplicated so shared interior points are never double-shifted) by `duv`.
    pub fn move_anchors_delta(&mut self, anchor_indices: &[usize], duv: [f64; 2]) {
        let us = self.u_stride() as isize;
        let vs = self.v_stride() as isize;
        let mut moved = std::collections::HashSet::new();
        for &idx in anchor_indices {
            if idx >= self.points_uv.len() {
                continue;
            }
            if !self.is_anchor(idx) {
                moved.insert(idx);
                continue;
            }
            let r0 = (idx as isize) / us;
            let c0 = (idx as isize) % us;
            for dr in -1..=1 {
                for dc in -1..=1 {
                    let r = r0 + dr;
                    let c = c0 + dc;
                    if r >= 0 && r < vs && c >= 0 && c < us {
                        moved.insert((r * us + c) as usize);
                    }
                }
            }
        }
        for idx in moved {
            if let Some(p) = self.points_uv.get_mut(idx) {
                p[0] += duv[0];
                p[1] += duv[1];
            }
        }
        self.style = WarpStyle::Custom;
    }

    /// Projects a normalized point `target_uv` back onto parametric mesh coordinates `(u, v) ∈ [0, 1]^2`
    /// using coarse sampling + damped Newton-Raphson refinement (used by Split Warp hover/click).
    pub fn inverse_uv(&self, target_uv: [f64; 2]) -> [f64; 2] {
        let n = (self.cols().max(self.rows()) * 8).clamp(16, 48);
        let mut best_u = 0.5;
        let mut best_v = 0.5;
        let mut best_d2 = f64::INFINITY;
        for j in 0..=n {
            let v = (j as f64) / (n as f64);
            for i in 0..=n {
                let u = (i as f64) / (n as f64);
                let p = self.eval_uv(u, v);
                let dx = p[0] - target_uv[0];
                let dy = p[1] - target_uv[1];
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_u = u;
                    best_v = v;
                }
            }
        }
        let eps = 1e-4;
        let (mut u, mut v) = (best_u, best_v);
        for _ in 0..4 {
            let p = self.eval_uv(u, v);
            let rx = target_uv[0] - p[0];
            let ry = target_uv[1] - p[1];
            if rx * rx + ry * ry < 1e-10 {
                break;
            }
            let pu = self.eval_uv((u + eps).min(1.0), v);
            let pv = self.eval_uv(u, (v + eps).min(1.0));
            let du_step = ((u + eps).min(1.0) - u).max(1e-6);
            let dv_step = ((v + eps).min(1.0) - v).max(1e-6);
            let j00 = (pu[0] - p[0]) / du_step;
            let j10 = (pu[1] - p[1]) / du_step;
            let j01 = (pv[0] - p[0]) / dv_step;
            let j11 = (pv[1] - p[1]) / dv_step;
            let det = j00 * j11 - j01 * j10;
            if det.abs() < 1e-8 {
                break;
            }
            let du = (rx * j11 - ry * j01) / det;
            let dv = (j00 * ry - j10 * rx) / det;
            u = (u + du.clamp(-0.15, 0.15)).clamp(0.0, 1.0);
            v = (v + dv.clamp(-0.15, 0.15)).clamp(0.0, 1.0);
        }
        [u, v]
    }

    /// Auto-snaps split coordinates `(u, v)` to existing `u_splits`/`v_splits` (intersections)
    /// within `tol`, and optionally to clean fractions (`1/2`, `1/3`, `2/3`) of the containing cell.
    pub fn snap_split_uv(&self, u: f64, v: f64, tol: f64, snap_fractions: bool) -> (f64, f64, bool, bool) {
        let snap_axis = |splits: &[f64], val: f64| -> (f64, bool) {
            for &s in splits {
                if (val - s).abs() <= tol {
                    return (s, true);
                }
            }
            if snap_fractions {
                let (idx, local) = Self::locate_span(splits, val);
                for frac in [1.0 / 3.0, 0.5, 2.0 / 3.0] {
                    if (local - frac).abs() <= tol * 2.0 {
                        let snapped = splits[idx] + (splits[idx + 1] - splits[idx]) * frac;
                        return (snapped, false);
                    }
                }
            }
            (val.clamp(0.02, 0.98), false)
        };
        let (su, snapped_u) = snap_axis(&self.u_splits, u);
        let (sv, snapped_v) = snap_axis(&self.v_splits, v);
        (su, sv, snapped_u, snapped_v)
    }

    /// Generates a preset 4x4 warp mesh for `style` and `bend` percentage clamped to `[-100, 100]`.
    pub fn preset(style: WarpStyle, bend: f64) -> Self {
        let bend = if bend.is_finite() { bend.clamp(-100.0, 100.0) } else { 0.0 };
        if style == WarpStyle::Custom || bend.abs() < 1e-9 {
            return Self { style, bend, ..Self::identity() };
        }
        let raw = generate_raw_preset(style, bend);
        let points_uv = raw.elevate_to_4x4().to_vec();
        Self { u_splits: vec![0.0, 1.0], v_splits: vec![0.0, 1.0], points_uv, style, bend }
    }

    /// Returns the `[u_min, v_min, u_max, v_max]` AABB of all control points.
    pub fn bounding_uv_rect(&self) -> [f64; 4] {
        let mut min_u = f64::INFINITY;
        let mut min_v = f64::INFINITY;
        let mut max_u = f64::NEG_INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for &[u, v] in &self.points_uv {
            min_u = min_u.min(u);
            min_v = min_v.min(v);
            max_u = max_u.max(u);
            max_v = max_v.max(v);
        }
        [min_u, min_v, max_u, max_v]
    }
}

#[inline]
fn lerp_pt(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Exact cubic De Casteljau split at `t ∈ (0, 1)`, returning `[P0, L1, L2, M, R1, R2, P3]`.
#[inline]
fn split_cubic(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2], t: f64) -> [[f64; 2]; 7] {
    let p01 = lerp_pt(p0, p1, t);
    let p12 = lerp_pt(p1, p2, t);
    let p23 = lerp_pt(p2, p3, t);
    let p012 = lerp_pt(p01, p12, t);
    let p123 = lerp_pt(p12, p23, t);
    let mid = lerp_pt(p012, p123, t);
    [p0, p01, p012, mid, p123, p23, p3]
}

#[inline]
fn bernstein_cubic(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
}

// --- Preset Construction & Degree Elevation (based on Patchy warp_mesh.cpp) ---

struct RawMesh {
    u_order: usize,
    v_order: usize,
    pts: Vec<[f64; 2]>,
}

impl RawMesh {
    fn identity(u_order: usize, v_order: usize) -> Self {
        let mut pts = Vec::with_capacity(u_order * v_order);
        for row in 0..v_order {
            let fv = if v_order <= 1 { 0.0 } else { (row as f64) / ((v_order - 1) as f64) };
            for col in 0..u_order {
                let fu = if u_order <= 1 { 0.0 } else { (col as f64) / ((u_order - 1) as f64) };
                pts.push([fu, fv]);
            }
        }
        Self { u_order, v_order, pts }
    }

    fn push_identity_row(&mut self, y: f64) {
        self.pts.extend([[0.0, y], [1.0 / 3.0, y], [2.0 / 3.0, y], [1.0, y]]);
    }

    fn push_arc_row(&mut self, ax: f64, bx: f64, y: f64, theta: f64, bulge_up: bool) {
        let sin_t = theta.sin();
        let cos_t = theta.cos();
        let radius = (bx - ax) / (2.0 * sin_t);
        let handle = (4.0 / 3.0) * (theta * 0.5).tan() * radius;
        let dy = if bulge_up { -handle * sin_t } else { handle * sin_t };
        self.pts.extend([[ax, y], [ax + handle * cos_t, y + dy], [bx - handle * cos_t, y + dy], [bx, y]]);
    }

    fn mirror_vertically(self) -> Self {
        let mut out = vec![[0.0; 2]; self.pts.len()];
        for row in 0..self.v_order {
            let src_row = self.v_order - 1 - row;
            for col in 0..self.u_order {
                let src = self.pts[src_row * self.u_order + col];
                out[row * self.u_order + col] = [src[0], 1.0 - src[1]];
            }
        }
        Self { u_order: self.u_order, v_order: self.v_order, pts: out }
    }

    fn elevate_u(self) -> Self {
        let mut pts = Vec::with_capacity((self.u_order + 1) * self.v_order);
        let count = self.u_order;
        for row in 0..self.v_order {
            let slice = &self.pts[row * count..(row + 1) * count];
            pts.push(slice[0]);
            for i in 1..count {
                let alpha = (i as f64) / (count as f64);
                let a = slice[i - 1];
                let b = slice[i];
                pts.push([alpha * a[0] + (1.0 - alpha) * b[0], alpha * a[1] + (1.0 - alpha) * b[1]]);
            }
            pts.push(slice[count - 1]);
        }
        Self { u_order: count + 1, v_order: self.v_order, pts }
    }

    fn transpose(self) -> Self {
        let mut pts = vec![[0.0; 2]; self.pts.len()];
        for row in 0..self.v_order {
            for col in 0..self.u_order {
                pts[col * self.v_order + row] = self.pts[row * self.u_order + col];
            }
        }
        Self { u_order: self.v_order, v_order: self.u_order, pts }
    }

    fn elevate_to_4x4(mut self) -> [[f64; 2]; 16] {
        while self.u_order < 4 {
            self = self.elevate_u();
        }
        while self.v_order < 4 {
            self = self.transpose().elevate_u().transpose();
        }
        let mut out = [[0.0; 2]; 16];
        for (dst, &src) in out.iter_mut().zip(self.pts.iter()) {
            *dst = src;
        }
        out
    }
}

fn generate_raw_preset(style: WarpStyle, bend: f64) -> RawMesh {
    let theta = bend.abs() * PI / 200.0;
    let disp = 2.0 * bend / 100.0;
    match style {
        WarpStyle::Custom => RawMesh::identity(4, 4),
        WarpStyle::Arc => generate_arc(bend, theta),
        WarpStyle::ArcLower => generate_single_arc(bend, theta, false),
        WarpStyle::ArcUpper => generate_single_arc(bend, theta, true),
        WarpStyle::Arch | WarpStyle::Bulge => generate_arch_or_bulge(style == WarpStyle::Bulge, bend, theta),
        WarpStyle::ShellLower => generate_shell(bend, theta, false),
        WarpStyle::ShellUpper => generate_shell(bend, theta, true),
        WarpStyle::Flag => generate_flag(disp),
        WarpStyle::Wave => generate_wave(disp),
        WarpStyle::Fish => generate_fish(disp),
        WarpStyle::Rise => generate_rise(disp),
        WarpStyle::Fisheye => generate_fisheye(bend),
        WarpStyle::Inflate | WarpStyle::Squeeze => generate_inflate_or_squeeze(style == WarpStyle::Inflate, bend),
        WarpStyle::Twist => generate_twist(bend),
        WarpStyle::Cylinder => generate_cylinder(bend),
    }
}

fn generate_arc(bend: f64, theta: f64) -> RawMesh {
    let sin_t = theta.sin();
    let mut mesh = RawMesh { u_order: 4, v_order: 2, pts: Vec::with_capacity(8) };
    mesh.push_arc_row(-sin_t, 1.0 + sin_t, 1.0 - theta.cos(), theta, true);
    mesh.push_arc_row(0.0, 1.0, 1.0, theta, true);
    if bend < 0.0 { mesh.mirror_vertically() } else { mesh }
}

fn generate_single_arc(bend: f64, theta: f64, mirror: bool) -> RawMesh {
    let mut mesh = RawMesh { u_order: 4, v_order: 2, pts: Vec::with_capacity(8) };
    mesh.push_identity_row(0.0);
    mesh.push_arc_row(0.0, 1.0, 1.0, theta, bend < 0.0);
    if mirror { mesh.mirror_vertically() } else { mesh }
}

fn generate_arch_or_bulge(is_bulge: bool, bend: f64, theta: f64) -> RawMesh {
    let top_up = bend > 0.0;
    let bot_up = if is_bulge { !top_up } else { top_up };
    let mut mesh = RawMesh { u_order: 4, v_order: 2, pts: Vec::with_capacity(8) };
    mesh.push_arc_row(0.0, 1.0, 0.0, theta, top_up);
    mesh.push_arc_row(0.0, 1.0, 1.0, theta, bot_up);
    mesh
}

fn generate_shell(bend: f64, theta: f64, mirror: bool) -> RawMesh {
    let sin_t = theta.sin();
    let cos_t = theta.cos();
    let mut mesh = RawMesh { u_order: 4, v_order: 4, pts: Vec::with_capacity(16) };
    mesh.push_identity_row(0.0);
    mesh.push_identity_row(1.0 / 3.0);
    if bend > 0.0 {
        let r = 2.0 / 3.0;
        mesh.pts.extend([[-r * sin_t, r * cos_t], [1.0 / 3.0, r], [2.0 / 3.0, r], [1.0 + r * sin_t, r * cos_t]]);
        mesh.push_arc_row(-sin_t, 1.0 + sin_t, cos_t, theta, false);
    } else {
        let r = 1.0 / 3.0;
        mesh.pts.extend([
            [-r * sin_t, 1.0 - r * cos_t],
            [1.0 / 3.0, 2.0 / 3.0],
            [2.0 / 3.0, 2.0 / 3.0],
            [1.0 + r * sin_t, 1.0 - r * cos_t],
        ]);
        mesh.push_arc_row(0.0, 1.0, 1.0, theta, true);
    }
    if mirror { mesh.mirror_vertically() } else { mesh }
}

fn generate_flag(disp: f64) -> RawMesh {
    let mut mesh = RawMesh { u_order: 4, v_order: 2, pts: Vec::with_capacity(8) };
    mesh.push_identity_row(0.0);
    mesh.push_identity_row(1.0);
    mesh.pts[1][1] -= disp;
    mesh.pts[2][1] += disp;
    mesh.pts[5][1] -= disp;
    mesh.pts[6][1] += disp;
    mesh
}

fn generate_wave(disp: f64) -> RawMesh {
    let mut mesh = RawMesh { u_order: 4, v_order: 3, pts: Vec::with_capacity(12) };
    mesh.push_identity_row(0.0);
    mesh.push_identity_row(0.5);
    mesh.push_identity_row(1.0);
    mesh.pts[5][1] += disp;
    mesh.pts[6][1] -= disp;
    mesh
}

fn generate_fish(disp: f64) -> RawMesh {
    let mut mesh = RawMesh { u_order: 4, v_order: 2, pts: Vec::with_capacity(8) };
    mesh.push_identity_row(0.0);
    mesh.push_identity_row(1.0);
    mesh.pts[1][1] -= disp;
    mesh.pts[2][1] += disp;
    mesh.pts[5][1] += disp;
    mesh.pts[6][1] -= disp;
    mesh
}

fn generate_rise(disp: f64) -> RawMesh {
    let mut mesh = RawMesh { u_order: 4, v_order: 2, pts: Vec::with_capacity(8) };
    mesh.push_identity_row(0.0);
    mesh.push_identity_row(1.0);
    for idx in [0, 1, 4, 5] {
        mesh.pts[idx][1] += disp;
    }
    mesh
}

fn generate_fisheye(bend: f64) -> RawMesh {
    let mut mesh = RawMesh::identity(4, 4);
    let t = bend / 50.0;
    for row in 1..=2 {
        for col in 1..=2 {
            let idx = row * 4 + col;
            let cx = if col == 1 { 0.0 } else { 1.0 };
            let cy = if row == 1 { 0.0 } else { 1.0 };
            mesh.pts[idx][0] += t * (cx - mesh.pts[idx][0]);
            mesh.pts[idx][1] += t * (cy - mesh.pts[idx][1]);
        }
    }
    mesh
}

fn generate_inflate_or_squeeze(is_inflate: bool, bend: f64) -> RawMesh {
    let mut mesh = RawMesh::identity(3, 3);
    let d = bend / 200.0;
    mesh.pts[1][1] -= d;
    mesh.pts[7][1] += d;
    if is_inflate {
        mesh.pts[3][0] -= d;
        mesh.pts[5][0] += d;
    } else {
        mesh.pts[3][0] += d;
        mesh.pts[5][0] -= d;
    }
    mesh
}

fn generate_twist(bend: f64) -> RawMesh {
    let mut mesh = RawMesh::identity(4, 4);
    let m = bend.abs() / 100.0;
    if bend > 0.0 {
        mesh.pts[5][0] += m;
        mesh.pts[6][1] += m;
        mesh.pts[10][0] -= m;
        mesh.pts[9][1] -= m;
    } else {
        mesh.pts[5][1] += m;
        mesh.pts[6][0] -= m;
        mesh.pts[10][1] -= m;
        mesh.pts[9][0] += m;
    }
    mesh
}

fn generate_cylinder(bend: f64) -> RawMesh {
    let depth = (bend / 100.0) * 0.25;
    let col_x = [0.0, 0.0, 1.0, 1.0];
    let col_drop = [0.0, depth * 4.0 / 3.0, depth * 4.0 / 3.0, 0.0];
    let mut pts = Vec::with_capacity(16);
    for row in 0..4 {
        let row_y = (row as f64) / 3.0;
        for col in 0..4 {
            pts.push([col_x[col], row_y + col_drop[col]]);
        }
    }
    RawMesh { u_order: 4, v_order: 4, pts }
}

// --- Coordinate Mapping Helpers ---

/// Maps normalized `[u, v]` inside `src_bounds = [x0, y0, x1, y1]` to source-space `[sx, sy]`.
#[inline]
pub fn uv_to_src(src_bounds: [f64; 4], uv: [f64; 2]) -> [f64; 2] {
    [src_bounds[0] + uv[0] * (src_bounds[2] - src_bounds[0]), src_bounds[1] + uv[1] * (src_bounds[3] - src_bounds[1])]
}

/// Maps source-space `[sx, sy]` inside `src_bounds = [x0, y0, x1, y1]` to normalized `[u, v]`.
#[inline]
pub fn src_to_uv(src_bounds: [f64; 4], src: [f64; 2]) -> Option<[f64; 2]> {
    let w = src_bounds[2] - src_bounds[0];
    let h = src_bounds[3] - src_bounds[1];
    if w.abs() < 1e-9 || h.abs() < 1e-9 {
        return None;
    }
    let u = (src[0] - src_bounds[0]) / w;
    let v = (src[1] - src_bounds[1]) / h;
    (u.is_finite() && v.is_finite()).then_some([u, v])
}

/// Evaluates normalized `(u, v)` through optional `WarpMesh` and `matrix` into document space.
#[inline]
pub fn forward_warp_uv(
    src_bounds: [f64; 4],
    matrix: TransformMatrix,
    warp: Option<&WarpMesh>,
    uv: [f64; 2],
) -> Option<[f64; 2]> {
    let warped_uv = match warp {
        Some(w) if !w.is_identity() => w.eval_uv(uv[0], uv[1]),
        _ => uv,
    };
    matrix.apply_point(uv_to_src(src_bounds, warped_uv))
}

/// Maps a source-space point through `WarpMesh` and `matrix` into document space.
#[inline]
pub fn warp_src_point(
    src_bounds: [f64; 4],
    matrix: TransformMatrix,
    warp: Option<&WarpMesh>,
    src_pt: [f64; 2],
) -> Option<[f64; 2]> {
    let Some(w) = warp.filter(|m| !m.is_identity()) else {
        return matrix.apply_point(src_pt);
    };
    let Some(uv) = src_to_uv(src_bounds, src_pt) else {
        return matrix.apply_point(src_pt);
    };
    let warped_uv = w.eval_uv(uv[0], uv[1]);
    matrix.apply_point(uv_to_src(src_bounds, warped_uv))
}

/// Evaluates the 16 control points of `sess` in document space.
pub fn to_world_mesh_points(sess: &super::ActiveTransformSession) -> Vec<[f64; 2]> {
    sess.warp_world_points()
}

// --- Vector Warp ---

#[inline]
fn eval_cubic_point(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2], t: f64) -> [f64; 2] {
    let w = bernstein_cubic(t);
    [
        w[0] * p0[0] + w[1] * p1[0] + w[2] * p2[0] + w[3] * p3[0],
        w[0] * p0[1] + w[1] * p1[1] + w[2] * p2[1] + w[3] * p3[1],
    ]
}

#[inline]
fn fit_cubic_handles(q0: [f64; 2], q1: [f64; 2], q2: [f64; 2], q3: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    let b1 = [
        (-5.0 * q0[0] + 18.0 * q1[0] - 9.0 * q2[0] + 2.0 * q3[0]) / 6.0,
        (-5.0 * q0[1] + 18.0 * q1[1] - 9.0 * q2[1] + 2.0 * q3[1]) / 6.0,
    ];
    let b2 = [
        (2.0 * q0[0] - 9.0 * q1[0] + 18.0 * q2[0] - 5.0 * q3[0]) / 6.0,
        (2.0 * q0[1] - 9.0 * q1[1] + 18.0 * q2[1] - 5.0 * q3[1]) / 6.0,
    ];
    (b1, b2)
}

/// Transforms a [`VectorLayerData`] through `matrix` and optional [`WarpMesh`], bending edges along the patch.
pub fn transform_vector_data_warped(
    base: &VectorLayerData,
    src_bounds: [f64; 4],
    matrix: TransformMatrix,
    warp: Option<&WarpMesh>,
    doc_bounds: PixelRect,
) -> VectorLayerData {
    let Some(w) = warp.filter(|m| !m.is_identity()) else {
        return transform_vector_data_matrix(base, matrix, doc_bounds);
    };
    let mut next = base.clone();
    // Non-linear warp cannot be represented parametrically; keep crisp Bézier knots only.
    next.live_shape = None;
    for (sub_idx, sub) in next.path.subpaths.iter_mut().enumerate() {
        let orig = &base.path.subpaths[sub_idx].knots;
        let n = orig.len();
        if n == 0 {
            continue;
        }
        let anchors: Vec<[f64; 2]> =
            orig.iter().map(|k| warp_src_point(src_bounds, matrix, Some(w), k.anchor).unwrap_or(k.anchor)).collect();
        for (i, knot) in sub.knots.iter_mut().enumerate() {
            knot.anchor = anchors[i];
        }
        if n == 1 {
            sub.knots[0].in_ctrl =
                warp_src_point(src_bounds, matrix, Some(w), orig[0].in_ctrl).unwrap_or(orig[0].in_ctrl);
            sub.knots[0].out_ctrl =
                warp_src_point(src_bounds, matrix, Some(w), orig[0].out_ctrl).unwrap_or(orig[0].out_ctrl);
            continue;
        }
        let segs = if sub.closed { n } else { n - 1 };
        for i in 0..segs {
            let j = (i + 1) % n;
            let a = &orig[i];
            let b = &orig[j];
            let p1 = eval_cubic_point(a.anchor, a.out_ctrl, b.in_ctrl, b.anchor, 1.0 / 3.0);
            let p2 = eval_cubic_point(a.anchor, a.out_ctrl, b.in_ctrl, b.anchor, 2.0 / 3.0);
            let q1 = warp_src_point(src_bounds, matrix, Some(w), p1).unwrap_or(p1);
            let q2 = warp_src_point(src_bounds, matrix, Some(w), p2).unwrap_or(p2);
            let (b1, b2) = fit_cubic_handles(anchors[i], q1, q2, anchors[j]);
            sub.knots[i].out_ctrl = b1;
            sub.knots[j].in_ctrl = b2;
        }
        if !sub.closed {
            sub.knots[0].in_ctrl =
                warp_src_point(src_bounds, matrix, Some(w), orig[0].in_ctrl).unwrap_or(orig[0].in_ctrl);
            sub.knots[n - 1].out_ctrl =
                warp_src_point(src_bounds, matrix, Some(w), orig[n - 1].out_ctrl).unwrap_or(orig[n - 1].out_ctrl);
        }
    }
    next.rebuild_cache(doc_bounds);
    next
}

// --- Fast Triangle-Grid CPU Warp Resampling ---

#[derive(Clone, Copy)]
struct WarpVertex {
    dst: Option<[f64; 2]>,
    spx: f64,
    spy: f64,
}

struct WarpLattice {
    dim: usize,
    verts: Vec<WarpVertex>,
    dest_bounds: PixelRect,
}

fn axis_samples(n: usize, pad_uv: f64) -> Vec<f64> {
    let mut vals = Vec::with_capacity(n + 3);
    vals.push(-pad_uv);
    for i in 0..=n {
        vals.push((i as f64) / (n as f64));
    }
    vals.push(1.0 + pad_uv);
    vals
}

fn choose_warp_grid_n(src_bounds: [f64; 4], matrix: TransformMatrix, warp: &WarpMesh) -> usize {
    let [u0, v0, u1, v1] = warp.bounding_uv_rect();
    let corners = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for uv in corners {
        if let Some([dx, dy]) = matrix.apply_point(uv_to_src(src_bounds, uv)) {
            min_x = min_x.min(dx);
            min_y = min_y.min(dy);
            max_x = max_x.max(dx);
            max_y = max_y.max(dy);
        }
    }
    let extent = if min_x.is_finite() { (max_x - min_x).max(max_y - min_y) } else { 256.0 };
    (extent / 16.0).ceil().clamp(MIN_WARP_GRID as f64, MAX_WARP_GRID as f64) as usize
}

fn build_warp_lattice(
    src_bounds: [f64; 4],
    matrix: TransformMatrix,
    warp: &WarpMesh,
    pad_px: i32,
    clip: PixelRect,
) -> Option<WarpLattice> {
    let sw = src_bounds[2] - src_bounds[0];
    let sh = src_bounds[3] - src_bounds[1];
    if sw.abs() < 1e-9 || sh.abs() < 1e-9 {
        return None;
    }
    let n = choose_warp_grid_n(src_bounds, matrix, warp);
    let pad_u = (f64::from(pad_px) / sw.abs()).min(0.15);
    let pad_v = (f64::from(pad_px) / sh.abs()).min(0.15);
    let us = axis_samples(n, pad_u);
    let vs = axis_samples(n, pad_v);
    let dim = us.len();

    let mut verts = Vec::with_capacity(dim * dim);
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for &v in &vs {
        let spy = src_bounds[1] + v * sh;
        for &u in &us {
            let spx = src_bounds[0] + u * sw;
            let dst = forward_warp_uv(src_bounds, matrix, Some(warp), [u, v]);
            if let Some([dx, dy]) = dst {
                min_x = min_x.min(dx);
                min_y = min_y.min(dy);
                max_x = max_x.max(dx);
                max_y = max_y.max(dy);
            }
            verts.push(WarpVertex { dst, spx, spy });
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return None;
    }
    let rect = PixelRect::new(
        (min_x.floor() as i32).saturating_sub(1),
        (min_y.floor() as i32).saturating_sub(1),
        (max_x.ceil() as i32).saturating_add(1),
        (max_y.ceil() as i32).saturating_add(1),
    );
    let dest_bounds = rect.intersect(&clip);
    if dest_bounds.is_empty() {
        return None;
    }
    Some(WarpLattice { dim, verts, dest_bounds })
}

struct DstTileGrid {
    tile_bytes: usize,
    tx0: i32,
    ty0: i32,
    cols: i32,
    rows: i32,
    flat: Vec<Option<Vec<u8>>>,
    sparse: BTreeMap<(i32, i32), Vec<u8>>,
}

impl DstTileGrid {
    fn new(dest: PixelRect, tile_bytes: usize) -> Self {
        let side = TILE_SIZE as i32;
        let tx0 = dest.x0.div_euclid(side);
        let ty0 = dest.y0.div_euclid(side);
        let tx1 = (dest.x1 - 1).div_euclid(side);
        let ty1 = (dest.y1 - 1).div_euclid(side);
        let cols = tx1.saturating_sub(tx0).saturating_add(1);
        let rows = ty1.saturating_sub(ty0).saturating_add(1);
        let area = (cols.max(0) as u64).saturating_mul(rows.max(0) as u64);
        let flat = if area > 0 && area <= MAX_FLAT_DST_TILES { vec![None; area as usize] } else { Vec::new() };
        Self { tile_bytes, tx0, ty0, cols, rows, flat, sparse: BTreeMap::new() }
    }

    #[inline]
    fn tile_mut(&mut self, dtx: i32, dty: i32) -> &mut Vec<u8> {
        if !self.flat.is_empty() {
            let rx = dtx - self.tx0;
            let ry = dty - self.ty0;
            if rx >= 0 && ry >= 0 && rx < self.cols && ry < self.rows {
                let idx = (ry * self.cols + rx) as usize;
                let bytes = self.tile_bytes;
                return self.flat[idx].get_or_insert_with(|| vec![0u8; bytes]);
            }
        }
        let bytes = self.tile_bytes;
        self.sparse.entry((dtx, dty)).or_insert_with(|| vec![0u8; bytes])
    }

    #[inline]
    fn put_rgba(&mut self, wx: i32, wy: i32, px: [u8; 4]) {
        let dtx = wx >> 8;
        let dty = wy >> 8;
        let off = (((wy & 255) as usize) * TILE_SIZE + ((wx & 255) as usize)) * 4;
        let tile = self.tile_mut(dtx, dty);
        tile[off..off + 4].copy_from_slice(&px);
    }

    #[inline]
    fn put_mask(&mut self, wx: i32, wy: i32, val: u8) {
        let dtx = wx >> 8;
        let dty = wy >> 8;
        let off = ((wy & 255) as usize) * TILE_SIZE + ((wx & 255) as usize);
        let tile = self.tile_mut(dtx, dty);
        tile[off] = val;
    }

    fn into_tiles(self) -> BTreeMap<(i32, i32), Arc<Vec<u8>>> {
        let mut out = BTreeMap::new();
        if !self.flat.is_empty() {
            for (idx, slot) in self.flat.into_iter().enumerate() {
                if let Some(buf) = slot {
                    let rx = (idx as i32) % self.cols;
                    let ry = (idx as i32) / self.cols;
                    out.insert((self.tx0 + rx, self.ty0 + ry), Arc::new(buf));
                }
            }
        }
        for (coord, buf) in self.sparse {
            out.insert(coord, Arc::new(buf));
        }
        out
    }
}

#[inline]
fn edge_fn(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

fn rasterize_triangle(
    v0: WarpVertex,
    mut v1: WarpVertex,
    mut v2: WarpVertex,
    clip: PixelRect,
    mut visit: impl FnMut(i32, i32, f64, f64),
) {
    let (Some(p0), Some(mut p1), Some(mut p2)) = (v0.dst, v1.dst, v2.dst) else {
        return;
    };
    let mut area2 = edge_fn(p0, p1, p2);
    if !area2.is_finite() || area2.abs() < 1e-9 {
        return;
    }
    if area2 < 0.0 {
        std::mem::swap(&mut p1, &mut p2);
        std::mem::swap(&mut v1, &mut v2);
        area2 = -area2;
    }

    let min_x = p0[0].min(p1[0]).min(p2[0]).floor() as i32;
    let min_y = p0[1].min(p1[1]).min(p2[1]).floor() as i32;
    let max_x = (p0[0].max(p1[0]).max(p2[0]).ceil() as i32).saturating_add(1);
    let max_y = (p0[1].max(p1[1]).max(p2[1]).ceil() as i32).saturating_add(1);

    let ix0 = min_x.max(clip.x0);
    let iy0 = min_y.max(clip.y0);
    let ix1 = max_x.min(clip.x1);
    let iy1 = max_y.min(clip.y1);
    if ix0 >= ix1 || iy0 >= iy1 {
        return;
    }

    let inv_area = 1.0 / area2;
    let de0_dx = -(p2[1] - p1[1]);
    let de0_dy = p2[0] - p1[0];
    let de1_dx = -(p0[1] - p2[1]);
    let de1_dy = p0[0] - p2[0];
    let de2_dx = -(p1[1] - p0[1]);
    let de2_dy = p1[0] - p0[0];

    let dsx1 = v1.spx - v0.spx;
    let dsx2 = v2.spx - v0.spx;
    let dsy1 = v1.spy - v0.spy;
    let dsy2 = v2.spy - v0.spy;

    let dsx_dx = (de1_dx * dsx1 + de2_dx * dsx2) * inv_area;
    let dsx_dy = (de1_dy * dsx1 + de2_dy * dsx2) * inv_area;
    let dsy_dx = (de1_dx * dsy1 + de2_dx * dsy2) * inv_area;
    let dsy_dy = (de1_dy * dsy1 + de2_dy * dsy2) * inv_area;

    let start_p = [f64::from(ix0) + 0.5, f64::from(iy0) + 0.5];
    let mut e0_row = edge_fn(p1, p2, start_p);
    let mut e1_row = edge_fn(p2, p0, start_p);
    let mut e2_row = edge_fn(p0, p1, start_p);
    let mut sx_row = v0.spx + (e1_row * dsx1 + e2_row * dsx2) * inv_area;
    let mut sy_row = v0.spy + (e1_row * dsy1 + e2_row * dsy2) * inv_area;
    let tol = -1e-6 * area2;

    for wy in iy0..iy1 {
        let mut e0 = e0_row;
        let mut e1 = e1_row;
        let mut e2 = e2_row;
        let mut sx = sx_row;
        let mut sy = sy_row;
        for wx in ix0..ix1 {
            if e0 >= tol && e1 >= tol && e2 >= tol {
                visit(wx, wy, sx, sy);
            }
            e0 += de0_dx;
            e1 += de1_dx;
            e2 += de2_dx;
            sx += dsx_dx;
            sy += dsy_dx;
        }
        e0_row += de0_dy;
        e1_row += de1_dy;
        e2_row += de2_dy;
        sx_row += dsx_dy;
        sy_row += dsy_dy;
    }
}

fn rasterize_lattice(lattice: &WarpLattice, mut visit: impl FnMut(i32, i32, f64, f64)) {
    let dim = lattice.dim;
    for row in 0..(dim - 1) {
        let r0 = row * dim;
        let r1 = (row + 1) * dim;
        for col in 0..(dim - 1) {
            let v00 = lattice.verts[r0 + col];
            let v10 = lattice.verts[r0 + col + 1];
            let v11 = lattice.verts[r1 + col + 1];
            let v01 = lattice.verts[r1 + col];
            rasterize_triangle(v00, v10, v11, lattice.dest_bounds, &mut visit);
            rasterize_triangle(v00, v11, v01, lattice.dest_bounds, &mut visit);
        }
    }
}

/// Transforms a [`TiledSurface`] through `matrix` and an optional [`WarpMesh`] using fast triangle-grid inverse barycentric resampling.
pub fn transform_surface_warped(
    src: &TiledSurface,
    src_bounds: [f64; 4],
    matrix: TransformMatrix,
    warp: Option<&WarpMesh>,
    clip: PixelRect,
    resample: TransformResample,
) -> TiledSurface {
    let Some(w) = warp.filter(|m| !m.is_identity()) else {
        return super::resample::transform_surface_matrix(src, src_bounds, matrix, clip, resample);
    };
    if src.is_empty() || clip.is_empty() {
        return TiledSurface::empty();
    }
    let pad = resample_pad(resample);
    let Some(lattice) = build_warp_lattice(src_bounds, matrix, w, pad, clip) else {
        return TiledSurface::empty();
    };

    let grid = TileLookup::new(src.tiles());
    let sx_min = f64::from(grid.bounds_px.x0 - pad);
    let sy_min = f64::from(grid.bounds_px.y0 - pad);
    let sx_max = f64::from(grid.bounds_px.x1 + pad);
    let sy_max = f64::from(grid.bounds_px.y1 + pad);

    let mut dst = DstTileGrid::new(lattice.dest_bounds, TILE_BYTES);
    rasterize_lattice(&lattice, |wx, wy, spx, spy| {
        if spx < sx_min || spx > sx_max || spy < sy_min || spy > sy_max {
            return;
        }
        let px = sample_rgba(&grid, spx, spy, resample);
        if px[3] != 0 {
            dst.put_rgba(wx, wy, px);
        }
    });

    let mut out = TiledSurface::empty();
    for (coord, tile) in dst.into_tiles() {
        out.set_tile(coord.0, coord.1, Some(tile));
    }
    out
}

/// Transforms a [`SelectionMask`] through `matrix` and an optional [`WarpMesh`] using fast triangle-grid inverse barycentric resampling.
pub fn transform_selection_mask_warped(
    src: &SelectionMask,
    src_bounds: [f64; 4],
    matrix: TransformMatrix,
    warp: Option<&WarpMesh>,
    doc_size: PixelSize,
    resample: TransformResample,
) -> SelectionMask {
    let Some(w) = warp.filter(|m| !m.is_identity()) else {
        return super::resample::transform_selection_mask_matrix(src, src_bounds, matrix, doc_size, resample);
    };
    let clip = PixelRect::from_size(doc_size);
    if src.is_empty() || clip.is_empty() {
        return SelectionMask::empty();
    }
    let pad = resample_pad(resample);
    let Some(lattice) = build_warp_lattice(src_bounds, matrix, w, pad, clip) else {
        return SelectionMask::empty();
    };

    let grid = TileLookup::new(&src.tiles);
    let sx_min = f64::from(grid.bounds_px.x0 - pad);
    let sy_min = f64::from(grid.bounds_px.y0 - pad);
    let sx_max = f64::from(grid.bounds_px.x1 + pad);
    let sy_max = f64::from(grid.bounds_px.y1 + pad);

    let mut dst = DstTileGrid::new(lattice.dest_bounds, MASK_TILE_LEN);
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;

    rasterize_lattice(&lattice, |wx, wy, spx, spy| {
        if spx < sx_min || spx > sx_max || spy < sy_min || spy > sy_max {
            return;
        }
        let val = sample_mask(&grid, spx, spy, resample);
        if val != 0 {
            dst.put_mask(wx, wy, val);
            min_x = min_x.min(wx);
            min_y = min_y.min(wy);
            max_x = max_x.max(wx + 1);
            max_y = max_y.max(wy + 1);
        }
    });

    let tiles = dst.into_tiles();
    let bounds = (min_x < max_x && min_y < max_y).then(|| PixelRect::new(min_x, min_y, max_x, max_y));
    SelectionMask { tiles, bounds, ..Default::default() }
}

#[cfg(test)]
mod custom_grid_tests {
    use super::{WarpMesh, WarpStyle};

    #[test]
    fn de_casteljau_split_u_and_v_preserve_warped_surface_exactly() {
        let orig = WarpMesh::preset(WarpStyle::Arc, 50.0);
        let mut split = orig.clone();
        assert!(split.subdivide_u(0.35));
        assert!(split.subdivide_v(0.60));
        assert!(split.subdivide_u(0.75));
        assert_eq!(split.cols(), 3);
        assert_eq!(split.rows(), 2);
        // 4 * 3 = 12 intersection anchor nodes automatically created!
        assert_eq!(split.anchor_indices().len(), 12);

        for j in 0..=10 {
            let v = j as f64 / 10.0;
            for i in 0..=10 {
                let u = i as f64 / 10.0;
                let a = orig.eval_uv(u, v);
                let b = split.eval_uv(u, v);
                assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn inverse_uv_and_snap_split_uv_find_intersections() {
        let mut mesh = WarpMesh::grid(2, 2);
        let p = mesh.eval_uv(0.25, 0.75);
        let inv = mesh.inverse_uv(p);
        assert!((inv[0] - 0.25).abs() < 1e-3 && (inv[1] - 0.75).abs() < 1e-3);

        // Near existing intersection (0.5, 0.5) -> snaps both axes!
        let (su, sv, snap_u, snap_v) = mesh.snap_split_uv(0.51, 0.49, 0.03, false);
        assert!(snap_u && snap_v);
        assert!((su - 0.5).abs() < 1e-6 && (sv - 0.5).abs() < 1e-6);

        // Moving center anchor translates it cleanly.
        let center_anchor = mesh.anchor_indices()[4];
        let before = mesh.eval_uv(0.5, 0.5);
        mesh.move_anchors_delta(&[center_anchor], [0.05, -0.05]);
        let after = mesh.eval_uv(0.5, 0.5);
        assert!((after[0] - (before[0] + 0.05)).abs() < 1e-6);
        assert!((after[1] - (before[1] - 0.05)).abs() < 1e-6);
    }
}
