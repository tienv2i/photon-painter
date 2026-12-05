//! Tier 1 Deterministic Manual Liquify Engine — faithful Rust port of Patchy's `LiquifyMesh`.
//!
//! - Signed 24.8 fixed-point inverse displacement field on a bounded grid (capped at 129 nodes/axis).
//! - Normalized grid coordinates allow interactive editing on a 720 px proxy and a single
//!   full-resolution render on Apply.
//! - Deterministic premultiplied-alpha fixed-point bilinear resampling with edge clamping.
//! - 9 manual tools: `ForwardWarp`, `Reconstruct`, `Smooth`, `TwirlClockwise`,
//!   `TwirlCounterClockwise`, `Pucker`, `Bloat`, `FreezeMask`, `ThawMask`.

use std::f64::consts::PI;

const FIELD_SCALE: i64 = 256;
const GRID_SCALE: i64 = 65_536;

/// Manual Liquify brush tools (strictly manual brush gestures, matching Patchy).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LiquifyTool {
    #[default]
    ForwardWarp,
    Reconstruct,
    Smooth,
    TwirlClockwise,
    TwirlCounterClockwise,
    Pucker,
    Bloat,
    FreezeMask,
    ThawMask,
}

impl LiquifyTool {
    pub const WORKSPACE_TOOLS: [Self; 8] = [
        Self::ForwardWarp,
        Self::Reconstruct,
        Self::Smooth,
        Self::TwirlClockwise,
        Self::Pucker,
        Self::Bloat,
        Self::FreezeMask,
        Self::ThawMask,
    ];

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::ForwardWarp => "W",
            Self::Reconstruct => "R",
            Self::Smooth => "E",
            Self::TwirlClockwise | Self::TwirlCounterClockwise => "C",
            Self::Pucker => "S",
            Self::Bloat => "B",
            Self::FreezeMask => "F",
            Self::ThawMask => "D",
        }
    }

    /// True if holding the mouse button stationary continues applying dabs at `Rate`.
    pub const fn supports_stationary_rate(self) -> bool {
        matches!(
            self,
            Self::TwirlClockwise
                | Self::TwirlCounterClockwise
                | Self::Pucker
                | Self::Bloat
                | Self::Reconstruct
        )
    }
}

#[inline]
fn clamp_field_value(value: i64) -> i32 {
    const LIMIT: i64 = (i32::MAX / 2) as i64;
    value.clamp(-LIMIT, LIMIT) as i32
}

#[inline]
fn divide_rounded(numerator: i64, denominator: i64) -> i64 {
    if denominator <= 0 {
        return 0;
    }
    if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        -((-numerator + denominator / 2) / denominator)
    }
}

#[derive(Debug, Clone, Copy)]
struct GridSpan {
    node: usize,
    fraction: i64,
}

fn grid_spans(nodes: usize, output: usize) -> Vec<GridSpan> {
    let mut spans = Vec::with_capacity(output);
    let max_node = nodes.saturating_sub(2);
    for index in 0..output {
        let grid = if output <= 1 {
            0i64
        } else {
            (index as i64) * ((nodes - 1) as i64) * GRID_SCALE / ((output - 1) as i64)
        };
        let node = ((grid / GRID_SCALE) as usize).min(max_node);
        spans.push(GridSpan {
            node,
            fraction: grid - (node as i64) * GRID_SCALE,
        });
    }
    spans
}

fn bilinear_field(
    values: &[i32],
    columns: usize,
    rows: usize,
    output_x: usize,
    output_y: usize,
    output_width: usize,
    output_height: usize,
) -> i32 {
    if values.is_empty() || columns < 2 || rows < 2 {
        return 0;
    }
    let gx = if output_width <= 1 {
        0i64
    } else {
        (output_x as i64) * ((columns - 1) as i64) * GRID_SCALE / ((output_width - 1) as i64)
    };
    let gy = if output_height <= 1 {
        0i64
    } else {
        (output_y as i64) * ((rows - 1) as i64) * GRID_SCALE / ((output_height - 1) as i64)
    };
    let x0 = ((gx / GRID_SCALE) as usize).min(columns - 2);
    let y0 = ((gy / GRID_SCALE) as usize).min(rows - 2);
    let fx = gx - (x0 as i64) * GRID_SCALE;
    let fy = gy - (y0 as i64) * GRID_SCALE;
    let idx = |x: usize, y: usize| y * columns + x;
    let top =
        (values[idx(x0, y0)] as i64) * (GRID_SCALE - fx) + (values[idx(x0 + 1, y0)] as i64) * fx;
    let bottom = (values[idx(x0, y0 + 1)] as i64) * (GRID_SCALE - fx)
        + (values[idx(x0 + 1, y0 + 1)] as i64) * fx;
    let blended = divide_rounded(
        divide_rounded(top, GRID_SCALE) * (GRID_SCALE - fy)
            + divide_rounded(bottom, GRID_SCALE) * fy,
        GRID_SCALE,
    );
    clamp_field_value(blended)
}

fn bilinear_mask(
    values: &[u8],
    columns: usize,
    rows: usize,
    x: f64,
    y: f64,
    width: usize,
    height: usize,
) -> u8 {
    if values.is_empty() || columns < 2 || rows < 2 || width == 0 || height == 0 {
        return 0;
    }
    let gx = if width <= 1 {
        0.0
    } else {
        x.clamp(0.0, (width - 1) as f64) * ((columns - 1) as f64) / ((width - 1) as f64)
    };
    let gy = if height <= 1 {
        0.0
    } else {
        y.clamp(0.0, (height - 1) as f64) * ((rows - 1) as f64) / ((height - 1) as f64)
    };
    let x0 = (gx as usize).min(columns - 2);
    let y0 = (gy as usize).min(rows - 2);
    let fx = gx - (x0 as f64);
    let fy = gy - (y0 as f64);
    let idx = |xx: usize, yy: usize| yy * columns + xx;
    let top = (values[idx(x0, y0)] as f64) * (1.0 - fx) + (values[idx(x0 + 1, y0)] as f64) * fx;
    let bottom =
        (values[idx(x0, y0 + 1)] as f64) * (1.0 - fx) + (values[idx(x0 + 1, y0 + 1)] as f64) * fx;
    (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8
}

/// Bounded inverse-displacement mesh (24.8 fixed-point offsets + 8-bit freeze mask).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiquifyMesh {
    width: u32,
    height: u32,
    columns: usize,
    rows: usize,
    displacement_x_256: Vec<i32>,
    displacement_y_256: Vec<i32>,
    freeze_mask: Vec<u8>,
}

impl LiquifyMesh {
    pub fn new(width: u32, height: u32, maximum_nodes_per_axis: usize) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let node_limit = maximum_nodes_per_axis.clamp(2, 513);
        let columns = ((w as usize).div_ceil(8) + 1).clamp(2, node_limit);
        let rows = ((h as usize).div_ceil(8) + 1).clamp(2, node_limit);
        let count = columns * rows;
        Self {
            width: w,
            height: h,
            columns,
            rows,
            displacement_x_256: vec![0; count],
            displacement_y_256: vec![0; count],
            freeze_mask: vec![0; count],
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn is_identity(&self) -> bool {
        self.displacement_x_256.iter().all(|&v| v == 0)
            && self.displacement_y_256.iter().all(|&v| v == 0)
    }

    pub fn has_frozen_nodes(&self) -> bool {
        self.freeze_mask.iter().any(|&v| v != 0)
    }

    #[inline]
    fn node_index(&self, col: usize, row: usize) -> usize {
        row * self.columns + col
    }

    /// Node position & inverse displacement in mesh coordinates (used by `Show Mesh` overlay).
    pub fn node_display_pos(&self, col: usize, row: usize) -> [f32; 2] {
        let nx = if self.columns <= 1 {
            0.0
        } else {
            (col as f64) * ((self.width - 1) as f64) / ((self.columns - 1) as f64)
        };
        let ny = if self.rows <= 1 {
            0.0
        } else {
            (row as f64) * ((self.height - 1) as f64) / ((self.rows - 1) as f64)
        };
        let idx = self.node_index(col, row);
        let dx = (self.displacement_x_256[idx] as f64) / (FIELD_SCALE as f64);
        let dy = (self.displacement_y_256[idx] as f64) / (FIELD_SCALE as f64);
        [(nx - dx) as f32, (ny - dy) as f32]
    }

    /// Apply one sampled gesture in mesh coordinates.
    /// `size` is a diameter in mesh pixels; `pressure` and `density` are in `1..=100`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_stroke(
        &mut self,
        tool: LiquifyTool,
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        size: f64,
        pressure: f64,
        density: f64,
    ) {
        if self.columns < 2 || self.rows < 2 {
            return;
        }
        let radius = (size * 0.5).max(0.5);
        let p = pressure.clamp(1.0, 100.0) / 100.0;
        let d = density.clamp(1.0, 100.0) / 100.0;
        let dx = to_x - from_x;
        let dy = to_y - from_y;
        let distance = dx.hypot(dy);
        let steps = ((distance / (radius * 0.2).max(1.0)).ceil() as usize).max(1);
        for step in 1..=steps {
            let t = (step as f64) / (steps as f64);
            let prev_t = ((step - 1) as f64) / (steps as f64);
            let cx = from_x + dx * t;
            let cy = from_y + dy * t;
            let sdx = dx * (t - prev_t);
            let sdy = dy * (t - prev_t);
            self.apply_dab(tool, cx, cy, sdx, sdy, radius, p, d);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_dab(
        &mut self,
        tool: LiquifyTool,
        center_x: f64,
        center_y: f64,
        delta_x: f64,
        delta_y: f64,
        radius: f64,
        pressure: f64,
        density: f64,
    ) {
        let old_x = self.displacement_x_256.clone();
        let old_y = self.displacement_y_256.clone();
        let cols = self.columns;
        let rows = self.rows;
        let wm1 = (self.width.saturating_sub(1)) as f64;
        let hm1 = (self.height.saturating_sub(1)) as f64;

        for row in 0..rows {
            let node_y = if rows <= 1 {
                0.0
            } else {
                (row as f64) * hm1 / ((rows - 1) as f64)
            };
            let rel_y = node_y - center_y;
            if rel_y.abs() >= radius {
                continue;
            }
            for col in 0..cols {
                let node_x = if cols <= 1 {
                    0.0
                } else {
                    (col as f64) * wm1 / ((cols - 1) as f64)
                };
                let rel_x = node_x - center_x;
                let distance = rel_x.hypot(rel_y);
                if distance >= radius {
                    continue;
                }
                let idx = row * cols + col;
                let linear = 1.0 - distance / radius;
                let soft = linear * linear;
                let falloff = soft + (linear - soft) * density;
                let protection = if tool == LiquifyTool::ThawMask {
                    1.0
                } else {
                    1.0 - (self.freeze_mask[idx] as f64) / 255.0
                };
                let weight = falloff * pressure * protection;
                if weight <= 0.0 {
                    continue;
                }

                if matches!(tool, LiquifyTool::FreezeMask | LiquifyTool::ThawMask) {
                    let change = (falloff * pressure * 255.0).round() as i32;
                    let cur = self.freeze_mask[idx] as i32;
                    let next = if tool == LiquifyTool::FreezeMask {
                        cur + change
                    } else {
                        cur - change
                    };
                    self.freeze_mask[idx] = next.clamp(0, 255) as u8;
                    continue;
                }

                let mut add_offset = |ox: f64, oy: f64| {
                    self.displacement_x_256[idx] = clamp_field_value(
                        (self.displacement_x_256[idx] as i64)
                            + (ox * (FIELD_SCALE as f64)).round() as i64,
                    );
                    self.displacement_y_256[idx] = clamp_field_value(
                        (self.displacement_y_256[idx] as i64)
                            + (oy * (FIELD_SCALE as f64)).round() as i64,
                    );
                };

                match tool {
                    LiquifyTool::ForwardWarp => {
                        add_offset(-delta_x * weight, -delta_y * weight);
                    }
                    LiquifyTool::Reconstruct => {
                        let keep = (1.0 - weight).max(0.0);
                        self.displacement_x_256[idx] =
                            clamp_field_value(((old_x[idx] as f64) * keep).round() as i64);
                        self.displacement_y_256[idx] =
                            clamp_field_value(((old_y[idx] as f64) * keep).round() as i64);
                    }
                    LiquifyTool::Smooth => {
                        let mut sum_x = old_x[idx] as i64;
                        let mut sum_y = old_y[idx] as i64;
                        let mut count = 1i64;
                        for (ox, oy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                            let nx = col as isize + ox;
                            let ny = row as isize + oy;
                            if nx >= 0 && nx < cols as isize && ny >= 0 && ny < rows as isize {
                                let n_idx = (ny as usize) * cols + (nx as usize);
                                sum_x += old_x[n_idx] as i64;
                                sum_y += old_y[n_idx] as i64;
                                count += 1;
                            }
                        }
                        let avg_x = (sum_x as f64) / (count as f64);
                        let avg_y = (sum_y as f64) / (count as f64);
                        self.displacement_x_256[idx] = clamp_field_value(
                            ((old_x[idx] as f64) + (avg_x - (old_x[idx] as f64)) * weight).round()
                                as i64,
                        );
                        self.displacement_y_256[idx] = clamp_field_value(
                            ((old_y[idx] as f64) + (avg_y - (old_y[idx] as f64)) * weight).round()
                                as i64,
                        );
                    }
                    LiquifyTool::TwirlClockwise | LiquifyTool::TwirlCounterClockwise => {
                        let dir = if tool == LiquifyTool::TwirlClockwise {
                            -1.0
                        } else {
                            1.0
                        };
                        let angle = dir * 12.0 * PI / 180.0 * weight;
                        let (sin_a, cos_a) = angle.sin_cos();
                        let sx = rel_x * cos_a - rel_y * sin_a;
                        let sy = rel_x * sin_a + rel_y * cos_a;
                        add_offset(sx - rel_x, sy - rel_y);
                    }
                    LiquifyTool::Pucker => {
                        add_offset(rel_x * 0.12 * weight, rel_y * 0.12 * weight);
                    }
                    LiquifyTool::Bloat => {
                        add_offset(-rel_x * 0.12 * weight, -rel_y * 0.12 * weight);
                    }
                    LiquifyTool::FreezeMask | LiquifyTool::ThawMask => {}
                }
            }
        }
    }

    /// Move every node's displacement `amount_percent` (`0..=100`) back toward identity,
    /// scaled by freeze protection (fully frozen nodes stay put; freeze mask unchanged).
    pub fn reconstruct(&mut self, amount_percent: f64) {
        let amount = amount_percent.clamp(0.0, 100.0) / 100.0;
        for idx in 0..self.freeze_mask.len() {
            let keep = 1.0 - amount * (1.0 - (self.freeze_mask[idx] as f64) / 255.0);
            self.displacement_x_256[idx] =
                clamp_field_value(((self.displacement_x_256[idx] as f64) * keep).round() as i64);
            self.displacement_y_256[idx] =
                clamp_field_value(((self.displacement_y_256[idx] as f64) * keep).round() as i64);
        }
    }

    /// Clear both displacement and freeze mask.
    pub fn reset(&mut self) {
        self.displacement_x_256.fill(0);
        self.displacement_y_256.fill(0);
        self.freeze_mask.fill(0);
    }

    pub fn displacement_at(&self, x: f64, y: f64) -> [f64; 2] {
        let sx = (x.round() as i64).clamp(0, (self.width - 1) as i64) as usize;
        let sy = (y.round() as i64).clamp(0, (self.height - 1) as i64) as usize;
        [
            (bilinear_field(
                &self.displacement_x_256,
                self.columns,
                self.rows,
                sx,
                sy,
                self.width as usize,
                self.height as usize,
            ) as f64)
                / (FIELD_SCALE as f64),
            (bilinear_field(
                &self.displacement_y_256,
                self.columns,
                self.rows,
                sx,
                sy,
                self.width as usize,
                self.height as usize,
            ) as f64)
                / (FIELD_SCALE as f64),
        ]
    }

    pub fn freeze_strength_at(&self, x: f64, y: f64) -> f64 {
        (bilinear_mask(
            &self.freeze_mask,
            self.columns,
            self.rows,
            x,
            y,
            self.width as usize,
            self.height as usize,
        ) as f64)
            / 255.0
    }

    /// Render the normalized displacement field onto an RGBA8 `source` buffer of any size
    /// `(width, height)`. Exact identity mesh returns byte-identical pixels.
    pub fn render_rgba(&self, source: &[u8], width: u32, height: u32) -> Vec<u8> {
        let w = width as usize;
        let h = height as usize;
        if w == 0 || h == 0 || source.len() != w * h * 4 {
            return source.to_vec();
        }
        if self.is_identity() {
            return source.to_vec();
        }

        let spans_x = grid_spans(self.columns, w);
        let spans_y = grid_spans(self.rows, h);
        let target_x_denom = (self.width.saturating_sub(1)).max(1) as i64;
        let target_y_denom = (self.height.saturating_sub(1)).max(1) as i64;
        let same_width = (w as i64 - 1) == target_x_denom;
        let same_height = (h as i64 - 1) == target_y_denom;
        let max_x_256 = (w as i64 - 1) * FIELD_SCALE;
        let max_y_256 = (h as i64 - 1) * FIELD_SCALE;

        let mut output = vec![0u8; w * h * 4];
        let mut top_x = vec![0i64; w];
        let mut bottom_x = vec![0i64; w];
        let mut top_y = vec![0i64; w];
        let mut bottom_y = vec![0i64; w];
        let cols = self.columns;

        let interp_row = |field: &[i32], node_row: usize, out: &mut [i64]| {
            let base = node_row * cols;
            for (x, span) in spans_x.iter().enumerate() {
                out[x] = divide_rounded(
                    (field[base + span.node] as i64) * (GRID_SCALE - span.fraction)
                        + (field[base + span.node + 1] as i64) * span.fraction,
                    GRID_SCALE,
                );
            }
        };

        let mut cached_node: Option<usize> = None;
        for (y, row_span) in spans_y.iter().enumerate() {
            if cached_node != Some(row_span.node) {
                if cached_node.is_some_and(|prev| row_span.node == prev + 1) {
                    std::mem::swap(&mut top_x, &mut bottom_x);
                    std::mem::swap(&mut top_y, &mut bottom_y);
                } else {
                    interp_row(&self.displacement_x_256, row_span.node, &mut top_x);
                    interp_row(&self.displacement_y_256, row_span.node, &mut top_y);
                }
                interp_row(&self.displacement_x_256, row_span.node + 1, &mut bottom_x);
                interp_row(&self.displacement_y_256, row_span.node + 1, &mut bottom_y);
                cached_node = Some(row_span.node);
            }

            let fy_grid = row_span.fraction;
            let row_out_base = y * w * 4;
            for x in 0..w {
                let mesh_dx = clamp_field_value(divide_rounded(
                    top_x[x] * (GRID_SCALE - fy_grid) + bottom_x[x] * fy_grid,
                    GRID_SCALE,
                )) as i64;
                let mesh_dy = clamp_field_value(divide_rounded(
                    top_y[x] * (GRID_SCALE - fy_grid) + bottom_y[x] * fy_grid,
                    GRID_SCALE,
                )) as i64;

                let dx = if same_width {
                    mesh_dx
                } else {
                    divide_rounded(mesh_dx * (w as i64 - 1), target_x_denom)
                };
                let dy = if same_height {
                    mesh_dy
                } else {
                    divide_rounded(mesh_dy * (h as i64 - 1), target_y_denom)
                };

                let sx_256 = ((x as i64) * FIELD_SCALE + dx).clamp(0, max_x_256);
                let sy_256 = ((y as i64) * FIELD_SCALE + dy).clamp(0, max_y_256);
                let x0 = (sx_256 / FIELD_SCALE) as usize;
                let y0 = (sy_256 / FIELD_SCALE) as usize;
                let fx = sx_256 - (x0 as i64) * FIELD_SCALE;
                let fy = sy_256 - (y0 as i64) * FIELD_SCALE;

                let d_off = row_out_base + x * 4;
                let p00_off = (y0 * w + x0) * 4;

                if fx == 0 && fy == 0 {
                    let a = source[p00_off + 3];
                    if a == 0 {
                        output[d_off..d_off + 4].copy_from_slice(&[0, 0, 0, 0]);
                    } else {
                        output[d_off..d_off + 4].copy_from_slice(&source[p00_off..p00_off + 4]);
                    }
                    continue;
                }

                let x1 = (x0 + 1).min(w - 1);
                let y1 = (y0 + 1).min(h - 1);
                let p01_off = (y0 * w + x1) * 4;
                let p10_off = (y1 * w + x0) * 4;
                let p11_off = (y1 * w + x1) * 4;

                let w00 = (FIELD_SCALE - fx) * (FIELD_SCALE - fy);
                let w01 = fx * (FIELD_SCALE - fy);
                let w10 = (FIELD_SCALE - fx) * fy;
                let w11 = fx * fy;

                let a00 = source[p00_off + 3] as i64;
                let a01 = source[p01_off + 3] as i64;
                let a10 = source[p10_off + 3] as i64;
                let a11 = source[p11_off + 3] as i64;

                let alpha_sum = a00 * w00 + a01 * w01 + a10 * w10 + a11 * w11;
                output[d_off + 3] = divide_rounded(alpha_sum, GRID_SCALE).clamp(0, 255) as u8;

                if a00 != 0 && a01 == a00 && a10 == a00 && a11 == a00 {
                    for c in 0..3 {
                        let s = (source[p00_off + c] as i64) * w00
                            + (source[p01_off + c] as i64) * w01
                            + (source[p10_off + c] as i64) * w10
                            + (source[p11_off + c] as i64) * w11;
                        output[d_off + c] = divide_rounded(s, GRID_SCALE).clamp(0, 255) as u8;
                    }
                } else if alpha_sum == 0 {
                    output[d_off] = 0;
                    output[d_off + 1] = 0;
                    output[d_off + 2] = 0;
                } else {
                    for c in 0..3 {
                        let premul = (source[p00_off + c] as i64) * a00 * w00
                            + (source[p01_off + c] as i64) * a01 * w01
                            + (source[p10_off + c] as i64) * a10 * w10
                            + (source[p11_off + c] as i64) * a11 * w11;
                        output[d_off + c] = divide_rounded(premul, alpha_sum).clamp(0, 255) as u8;
                    }
                }
            }
        }
        output
    }

    /// Render blue Freeze Mask overlay onto a proxy RGBA8 buffer in place (clamped at 255).
    pub fn composite_freeze_overlay(&self, rgba: &mut [u8], width: u32, height: u32) {
        if !self.has_frozen_nodes() {
            return;
        }
        let w = width as usize;
        let h = height as usize;
        if rgba.len() != w * h * 4 {
            return;
        }
        for y in 0..h {
            let my = if h <= 1 {
                0.0
            } else {
                (y as f64) * ((self.height - 1) as f64) / ((h - 1) as f64)
            };
            for x in 0..w {
                let mx = if w <= 1 {
                    0.0
                } else {
                    (x as f64) * ((self.width - 1) as f64) / ((w - 1) as f64)
                };
                let strength = self.freeze_strength_at(mx, my);
                if strength <= 0.005 {
                    continue;
                }
                let off = (y * w + x) * 4;
                let a = (strength * 0.45).clamp(0.0, 0.55);
                let inv = 1.0 - a;
                rgba[off] = ((rgba[off] as f64) * inv + 32.0 * a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                rgba[off + 1] = ((rgba[off + 1] as f64) * inv + 112.0 * a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                rgba[off + 2] = ((rgba[off + 2] as f64) * inv + 255.0 * a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                rgba[off + 3] = rgba[off + 3].max((a * 255.0).round() as u8);
            }
        }
    }
}
