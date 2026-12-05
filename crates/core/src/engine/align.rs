//! Tier 1 Layer & Object Alignment / Distribution Engine (0% GUI dependencies).
//!
//! Mirrors Photoshop / Patchy `Move` tool alignment & distribution semantics:
//! - Align Left / Center H / Right / Top / Center V / Bottom against a reference rect
//!   (active selection, canvas, or union of selected units).
//! - Distribute Left / Center H / Right / Top / Center V / Bottom / Equal Horizontal Gap /
//!   Equal Vertical Gap across 3+ units while keeping the two extreme units anchored.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlignEdge {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DistributeMode {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
    SpacingH,
    SpacingV,
}

/// A single alignable unit (root layer, group, or vector/text object) with document-space AABB
/// `[min_x, min_y, max_x, max_y]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlignmentUnit {
    pub id: u64,
    pub bounds: [f32; 4],
}

impl AlignmentUnit {
    #[inline]
    pub fn width(&self) -> f32 {
        (self.bounds[2] - self.bounds[0]).max(0.0)
    }

    #[inline]
    pub fn height(&self) -> f32 {
        (self.bounds[3] - self.bounds[1]).max(0.0)
    }

    #[inline]
    pub fn center_x(&self) -> f32 {
        (self.bounds[0] + self.bounds[2]) * 0.5
    }

    #[inline]
    pub fn center_y(&self) -> f32 {
        (self.bounds[1] + self.bounds[3]) * 0.5
    }
}

/// Computed translation offset `(dx, dy)` for a unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlignmentOffset {
    pub id: u64,
    pub dx: f32,
    pub dy: f32,
}

impl AlignmentOffset {
    #[inline]
    pub fn is_zero(&self) -> bool {
        self.dx.abs() < 1e-4 && self.dy.abs() < 1e-4
    }
}

/// Union bounding box of a slice of units.
pub fn union_alignment_bounds(units: &[AlignmentUnit]) -> Option<[f32; 4]> {
    let mut iter = units.iter();
    let first = iter.next()?;
    let mut acc = first.bounds;
    for u in iter {
        acc[0] = acc[0].min(u.bounds[0]);
        acc[1] = acc[1].min(u.bounds[1]);
        acc[2] = acc[2].max(u.bounds[2]);
        acc[3] = acc[3].max(u.bounds[3]);
    }
    Some(acc)
}

/// Compute per-unit translation deltas to align `units` to `reference` along `edge`.
pub fn compute_align_deltas(
    units: &[AlignmentUnit],
    reference: [f32; 4],
    edge: AlignEdge,
) -> Vec<AlignmentOffset> {
    let ref_cx = (reference[0] + reference[2]) * 0.5;
    let ref_cy = (reference[1] + reference[3]) * 0.5;
    units
        .iter()
        .map(|u| {
            let (dx, dy) = match edge {
                AlignEdge::Left => (reference[0] - u.bounds[0], 0.0),
                AlignEdge::CenterH => (ref_cx - u.center_x(), 0.0),
                AlignEdge::Right => (reference[2] - u.bounds[2], 0.0),
                AlignEdge::Top => (0.0, reference[1] - u.bounds[1]),
                AlignEdge::CenterV => (0.0, ref_cy - u.center_y()),
                AlignEdge::Bottom => (0.0, reference[3] - u.bounds[3]),
            };
            AlignmentOffset { id: u.id, dx, dy }
        })
        .filter(|o| !o.is_zero())
        .collect()
}

/// Compute per-unit translation deltas to distribute 3+ `units` evenly according to `mode`.
/// Returns an empty `Vec` when `units.len() < 3`.
pub fn compute_distribute_deltas(
    units: &[AlignmentUnit],
    mode: DistributeMode,
) -> Vec<AlignmentOffset> {
    if units.len() < 3 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..units.len()).collect();
    let key = |u: &AlignmentUnit| -> f32 {
        match mode {
            DistributeMode::Left | DistributeMode::SpacingH => u.bounds[0],
            DistributeMode::CenterH => u.center_x(),
            DistributeMode::Right => u.bounds[2],
            DistributeMode::Top | DistributeMode::SpacingV => u.bounds[1],
            DistributeMode::CenterV => u.center_y(),
            DistributeMode::Bottom => u.bounds[3],
        }
    };
    order.sort_by(|&a, &b| {
        key(&units[a])
            .partial_cmp(&key(&units[b]))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| units[a].id.cmp(&units[b].id))
    });

    let n = order.len();
    let mut out = Vec::new();

    match mode {
        DistributeMode::SpacingH => {
            let first = &units[order[0]];
            let last = &units[order[n - 1]];
            let total_span = last.bounds[2] - first.bounds[0];
            let sum_w: f32 = order.iter().map(|&i| units[i].width()).sum();
            let gap = (total_span - sum_w) / (n as f32 - 1.0);
            let mut cursor = first.bounds[2] + gap;
            for &idx in &order[1..n - 1] {
                let u = &units[idx];
                let dx = cursor - u.bounds[0];
                if dx.abs() >= 1e-4 {
                    out.push(AlignmentOffset {
                        id: u.id,
                        dx,
                        dy: 0.0,
                    });
                }
                cursor += u.width() + gap;
            }
        }
        DistributeMode::SpacingV => {
            let first = &units[order[0]];
            let last = &units[order[n - 1]];
            let total_span = last.bounds[3] - first.bounds[1];
            let sum_h: f32 = order.iter().map(|&i| units[i].height()).sum();
            let gap = (total_span - sum_h) / (n as f32 - 1.0);
            let mut cursor = first.bounds[3] + gap;
            for &idx in &order[1..n - 1] {
                let u = &units[idx];
                let dy = cursor - u.bounds[1];
                if dy.abs() >= 1e-4 {
                    out.push(AlignmentOffset {
                        id: u.id,
                        dx: 0.0,
                        dy,
                    });
                }
                cursor += u.height() + gap;
            }
        }
        DistributeMode::Left | DistributeMode::CenterH | DistributeMode::Right => {
            let start = key(&units[order[0]]);
            let end = key(&units[order[n - 1]]);
            let step = (end - start) / (n as f32 - 1.0);
            for (rank, &idx) in order.iter().enumerate().skip(1).take(n - 2) {
                let u = &units[idx];
                let target = start + step * (rank as f32);
                let dx = target - key(u);
                if dx.abs() >= 1e-4 {
                    out.push(AlignmentOffset {
                        id: u.id,
                        dx,
                        dy: 0.0,
                    });
                }
            }
        }
        DistributeMode::Top | DistributeMode::CenterV | DistributeMode::Bottom => {
            let start = key(&units[order[0]]);
            let end = key(&units[order[n - 1]]);
            let step = (end - start) / (n as f32 - 1.0);
            for (rank, &idx) in order.iter().enumerate().skip(1).take(n - 2) {
                let u = &units[idx];
                let target = start + step * (rank as f32);
                let dy = target - key(u);
                if dy.abs() >= 1e-4 {
                    out.push(AlignmentOffset {
                        id: u.id,
                        dx: 0.0,
                        dy,
                    });
                }
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_left_center_right_top_bottom_deltas() {
        let units = [
            AlignmentUnit {
                id: 1,
                bounds: [10.0, 20.0, 30.0, 40.0],
            },
            AlignmentUnit {
                id: 2,
                bounds: [50.0, 60.0, 90.0, 100.0],
            },
        ];
        let reference = [0.0, 0.0, 200.0, 200.0];

        let left = compute_align_deltas(&units, reference, AlignEdge::Left);
        assert_eq!(left.len(), 2);
        assert_eq!(
            left[0],
            AlignmentOffset {
                id: 1,
                dx: -10.0,
                dy: 0.0
            }
        );
        assert_eq!(
            left[1],
            AlignmentOffset {
                id: 2,
                dx: -50.0,
                dy: 0.0
            }
        );

        let center_h = compute_align_deltas(&units, reference, AlignEdge::CenterH);
        assert_eq!(
            center_h[0],
            AlignmentOffset {
                id: 1,
                dx: 80.0,
                dy: 0.0
            }
        );
        assert_eq!(
            center_h[1],
            AlignmentOffset {
                id: 2,
                dx: 30.0,
                dy: 0.0
            }
        );

        let bottom = compute_align_deltas(&units, reference, AlignEdge::Bottom);
        assert_eq!(
            bottom[0],
            AlignmentOffset {
                id: 1,
                dx: 0.0,
                dy: 160.0
            }
        );
        assert_eq!(
            bottom[1],
            AlignmentOffset {
                id: 2,
                dx: 0.0,
                dy: 100.0
            }
        );
    }

    #[test]
    fn distribute_spacing_and_centers_keeps_extremes_fixed() {
        let units = [
            AlignmentUnit {
                id: 1,
                bounds: [0.0, 0.0, 20.0, 20.0],
            },
            AlignmentUnit {
                id: 2,
                bounds: [25.0, 0.0, 45.0, 20.0],
            },
            AlignmentUnit {
                id: 3,
                bounds: [100.0, 0.0, 120.0, 20.0],
            },
        ];
        // Total span = 120, sum widths = 60, gap = 30 -> unit 2 should start at 20 + 30 = 50 (dx = +25)
        let spaced = compute_distribute_deltas(&units, DistributeMode::SpacingH);
        assert_eq!(
            spaced,
            vec![AlignmentOffset {
                id: 2,
                dx: 25.0,
                dy: 0.0
            }]
        );

        // Centers: 10, 35, 110 -> midpoint = 60 -> unit 2 dx = +25
        let centered = compute_distribute_deltas(&units, DistributeMode::CenterH);
        assert_eq!(
            centered,
            vec![AlignmentOffset {
                id: 2,
                dx: 25.0,
                dy: 0.0
            }]
        );

        // Fewer than 3 units returns empty
        assert!(compute_distribute_deltas(&units[..2], DistributeMode::SpacingH).is_empty());
    }
}
