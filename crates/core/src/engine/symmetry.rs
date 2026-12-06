//! Tier 1 Symmetry / Mirror Drawing Engine (`0%` GUI / `egui` dependencies).
//!
//! Computes mirrored canvas points and line segments across vertical, horizontal,
//! dual-axis, or N-fold radial symmetry axes.

use std::f32::consts::TAU;

/// Active symmetry axis mode for stroke mirroring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SymmetryMode {
    #[default]
    Off,
    Vertical,
    Horizontal,
    DualAxis,
    Radial,
}

/// Configuration for mirroring brush points and segments in canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SymmetryConfig {
    pub mode: SymmetryMode,
    pub axis_x: f32,
    pub axis_y: f32,
    pub radial_segments: u8,
}

impl Default for SymmetryConfig {
    fn default() -> Self {
        Self {
            mode: SymmetryMode::Off,
            axis_x: 0.0,
            axis_y: 0.0,
            radial_segments: 6,
        }
    }
}

impl SymmetryConfig {
    /// Returns `true` when a symmetry mode other than [`SymmetryMode::Off`] is active.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.mode != SymmetryMode::Off
    }

    /// Returns `radial_segments` clamped to the supported `2..=16` range.
    #[inline]
    pub fn clamped_radial_segments(&self) -> u8 {
        self.radial_segments.clamp(2, 16)
    }

    /// Mirror a single canvas point `p` according to `self.mode`.
    pub fn mirror_point(&self, p: [f32; 2]) -> Vec<[f32; 2]> {
        match self.mode {
            SymmetryMode::Off => vec![p],
            SymmetryMode::Vertical => vec![p, [2.0 * self.axis_x - p[0], p[1]]],
            SymmetryMode::Horizontal => vec![p, [p[0], 2.0 * self.axis_y - p[1]]],
            SymmetryMode::DualAxis => {
                let mx = 2.0 * self.axis_x - p[0];
                let my = 2.0 * self.axis_y - p[1];
                vec![p, [mx, p[1]], [p[0], my], [mx, my]]
            }
            SymmetryMode::Radial => {
                let n = self.clamped_radial_segments();
                let dx = p[0] - self.axis_x;
                let dy = p[1] - self.axis_y;
                let step = TAU / n as f32;
                let mut out = Vec::with_capacity(n as usize);
                out.push(p);
                for k in 1..n {
                    let (sin_a, cos_a) = (k as f32 * step).sin_cos();
                    out.push([
                        self.axis_x + dx * cos_a - dy * sin_a,
                        self.axis_y + dx * sin_a + dy * cos_a,
                    ]);
                }
                out
            }
        }
    }

    /// Mirror a line segment `(a, b)` into paired `(a_i, b_i)` segments.
    pub fn mirror_segment(&self, a: [f32; 2], b: [f32; 2]) -> Vec<([f32; 2], [f32; 2])> {
        self.mirror_point(a)
            .into_iter()
            .zip(self.mirror_point(b))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_pt_near(actual: [f32; 2], expected: [f32; 2], eps: f32) {
        assert!(
            (actual[0] - expected[0]).abs() <= eps && (actual[1] - expected[1]).abs() <= eps,
            "expected {expected:?} (±{eps}), got {actual:?}"
        );
    }

    #[test]
    fn default_is_off_with_six_radial_segments() {
        let cfg = SymmetryConfig::default();
        assert_eq!(cfg.mode, SymmetryMode::Off);
        assert!(!cfg.is_active());
        assert_eq!(cfg.axis_x, 0.0);
        assert_eq!(cfg.axis_y, 0.0);
        assert_eq!(cfg.radial_segments, 6);
        assert_eq!(cfg.clamped_radial_segments(), 6);
    }

    #[test]
    fn off_returns_single_original_point() {
        let cfg = SymmetryConfig {
            mode: SymmetryMode::Off,
            axis_x: 100.0,
            axis_y: 50.0,
            radial_segments: 6,
        };
        assert!(!cfg.is_active());
        assert_eq!(cfg.mirror_point([12.5, 34.0]), vec![[12.5, 34.0]]);
    }

    #[test]
    fn vertical_mirrors_across_axis_x() {
        let cfg = SymmetryConfig {
            mode: SymmetryMode::Vertical,
            axis_x: 100.0,
            axis_y: 50.0,
            radial_segments: 6,
        };
        assert!(cfg.is_active());
        assert_eq!(
            cfg.mirror_point([70.0, 20.0]),
            vec![[70.0, 20.0], [130.0, 20.0]]
        );
    }

    #[test]
    fn horizontal_mirrors_across_axis_y() {
        let cfg = SymmetryConfig {
            mode: SymmetryMode::Horizontal,
            axis_x: 100.0,
            axis_y: 50.0,
            radial_segments: 6,
        };
        assert!(cfg.is_active());
        assert_eq!(
            cfg.mirror_point([70.0, 20.0]),
            vec![[70.0, 20.0], [70.0, 80.0]]
        );
    }

    #[test]
    fn dual_axis_mirrors_all_four_quadrants() {
        let cfg = SymmetryConfig {
            mode: SymmetryMode::DualAxis,
            axis_x: 100.0,
            axis_y: 50.0,
            radial_segments: 6,
        };
        assert_eq!(
            cfg.mirror_point([70.0, 20.0]),
            vec![[70.0, 20.0], [130.0, 20.0], [70.0, 80.0], [130.0, 80.0]]
        );
    }

    #[test]
    fn radial_four_rotates_in_quarter_turns() {
        let cfg = SymmetryConfig {
            mode: SymmetryMode::Radial,
            axis_x: 50.0,
            axis_y: 50.0,
            radial_segments: 4,
        };
        let pts = cfg.mirror_point([60.0, 50.0]);
        assert_eq!(pts.len(), 4);
        assert_eq!(pts[0], [60.0, 50.0]);
        assert_pt_near(pts[1], [50.0, 60.0], 1e-5);
        assert_pt_near(pts[2], [40.0, 50.0], 1e-5);
        assert_pt_near(pts[3], [50.0, 40.0], 1e-5);
    }

    #[test]
    fn radial_six_and_clamping() {
        let low = SymmetryConfig {
            mode: SymmetryMode::Radial,
            axis_x: 0.0,
            axis_y: 0.0,
            radial_segments: 1,
        };
        assert_eq!(low.clamped_radial_segments(), 2);
        assert_eq!(low.mirror_point([10.0, 0.0]).len(), 2);

        let high = SymmetryConfig {
            mode: SymmetryMode::Radial,
            axis_x: 0.0,
            axis_y: 0.0,
            radial_segments: 99,
        };
        assert_eq!(high.clamped_radial_segments(), 16);
        assert_eq!(high.mirror_point([10.0, 0.0]).len(), 16);

        let cfg = SymmetryConfig {
            mode: SymmetryMode::Radial,
            axis_x: 10.0,
            axis_y: 20.0,
            radial_segments: 6,
        };
        let pts = cfg.mirror_point([20.0, 20.0]);
        assert_eq!(pts.len(), 6);
        assert_eq!(pts[0], [20.0, 20.0]);
        let cos60 = 0.5_f32;
        let sin60 = 3.0_f32.sqrt() * 0.5;
        assert_pt_near(pts[1], [10.0 + 10.0 * cos60, 20.0 + 10.0 * sin60], 1e-5);
        assert_pt_near(pts[2], [10.0 - 10.0 * cos60, 20.0 + 10.0 * sin60], 1e-5);
        assert_pt_near(pts[3], [0.0, 20.0], 1e-5);
        assert_pt_near(pts[4], [10.0 - 10.0 * cos60, 20.0 - 10.0 * sin60], 1e-5);
        assert_pt_near(pts[5], [10.0 + 10.0 * cos60, 20.0 - 10.0 * sin60], 1e-5);
    }

    #[test]
    fn mirror_segment_zips_endpoints() {
        let cfg = SymmetryConfig {
            mode: SymmetryMode::DualAxis,
            axis_x: 10.0,
            axis_y: 20.0,
            radial_segments: 6,
        };
        let segs = cfg.mirror_segment([2.0, 5.0], [6.0, 10.0]);
        assert_eq!(
            segs,
            vec![
                ([2.0, 5.0], [6.0, 10.0]),
                ([18.0, 5.0], [14.0, 10.0]),
                ([2.0, 35.0], [6.0, 30.0]),
                ([18.0, 35.0], [14.0, 30.0]),
            ]
        );
    }
}
