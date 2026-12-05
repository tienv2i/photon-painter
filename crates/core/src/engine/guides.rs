//! Tier 1 Grid, Guide Line, Snap & Smart Guide Math Engine (`0%` GUI / `egui` dependencies).
//!
//! Computes:
//! - Configurable Grid & Guide Layout generation (columns, rows, margins, gutters)
//! - 2D point snapping (Shape, Pen, Marquee, Crop, Gradient, Guide drag)
//! - 2D bounding-box translation snapping with Photoshop/Figma-style Smart Guides
//!   (alignment edges, centers, flush touching, and equal-distance measurement callouts).

use painter_protocol::{GridConfig, GuideLine, GuideOrientation, SnapConfig};

/// Axis-aligned bounding box in document pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl RectF {
    pub fn from_min_max(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x: min_x.min(max_x),
            min_y: min_y.min(max_y),
            max_x: min_x.max(max_x),
            max_y: min_y.max(max_y),
        }
    }

    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::from_min_max(x, y, x + w, y + h)
    }

    pub fn width(self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }

    pub fn height(self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }

    pub fn center_x(self) -> f32 {
        (self.min_x + self.max_x) * 0.5
    }

    pub fn center_y(self) -> f32 {
        (self.min_y + self.max_y) * 0.5
    }

    pub fn translate(self, dx: f32, dy: f32) -> Self {
        Self {
            min_x: self.min_x + dx,
            min_y: self.min_y + dy,
            max_x: self.max_x + dx,
            max_y: self.max_y + dy,
        }
    }
}

/// Visual kind of a live Smart Guide segment rendered over the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartGuideKind {
    /// Edge-to-edge or edge-to-guide alignment (magenta).
    AlignmentEdge,
    /// Center-to-center alignment (magenta).
    AlignmentCenter,
    /// Distance measurement span between aligned objects (magenta with label).
    DistanceSpan,
}

/// A live Smart Guide line segment in document pixel coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartGuideSegment {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub kind: SmartGuideKind,
    pub label: Option<String>,
}

/// Context passed into Tier 1 snapping functions.
#[derive(Debug, Clone)]
pub struct SnapContext<'a> {
    pub doc_width: f32,
    pub doc_height: f32,
    pub zoom: f32,
    pub show_grid: bool,
    pub show_guides: bool,
    pub grid: GridConfig,
    pub snap: SnapConfig,
    pub guides: &'a [GuideLine],
    /// Sibling layer or vector object bounding boxes (excluding the actively moved item).
    pub sibling_rects: &'a [RectF],
}

impl<'a> SnapContext<'a> {
    /// Effective snap capture threshold in document pixels.
    pub fn threshold_doc_px(&self) -> f32 {
        let z = self.zoom.max(0.01);
        (self.snap.threshold_px.clamp(2, 32) as f32) / z
    }

    /// Effective grid snap step in document pixels (subdivision if > 1, else major spacing).
    pub fn grid_snap_step(&self) -> f32 {
        let major = self.grid.spacing_px.max(2) as f32;
        let sub = self.grid.subdivisions.max(1) as f32;
        (major / sub).max(1.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SnapPointResult {
    pub x: f32,
    pub y: f32,
    pub snapped_x: bool,
    pub snapped_y: bool,
    pub smart_guides: Vec<SmartGuideSegment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SnapRectResult {
    pub dx: f32,
    pub dy: f32,
    pub snapped_x: bool,
    pub snapped_y: bool,
    pub smart_guides: Vec<SmartGuideSegment>,
}

/// Generate a Photoshop-style Guide Layout (columns, rows, outer margin, inter-column/row gutter).
pub fn generate_guide_layout(
    doc_width: f32,
    doc_height: f32,
    cols: u8,
    rows: u8,
    margin_px: f32,
    gutter_px: f32,
    mut next_id: impl FnMut() -> u64,
) -> Vec<GuideLine> {
    let mut out = Vec::new();
    let m = margin_px.max(0.0);
    let g = gutter_px.max(0.0);

    if m > 0.5 {
        if m * 2.0 < doc_width {
            out.push(GuideLine::from_px(next_id(), GuideOrientation::Vertical, m));
            out.push(GuideLine::from_px(
                next_id(),
                GuideOrientation::Vertical,
                doc_width - m,
            ));
        }
        if m * 2.0 < doc_height {
            out.push(GuideLine::from_px(
                next_id(),
                GuideOrientation::Horizontal,
                m,
            ));
            out.push(GuideLine::from_px(
                next_id(),
                GuideOrientation::Horizontal,
                doc_height - m,
            ));
        }
    }

    if cols >= 2 {
        let inner_w = (doc_width - 2.0 * m).max(0.0);
        let total_gutters = g * (cols - 1) as f32;
        if inner_w > total_gutters + 1.0 {
            let col_w = (inner_w - total_gutters) / cols as f32;
            for i in 1..cols {
                let left_edge = m + i as f32 * col_w + (i - 1) as f32 * g;
                out.push(GuideLine::from_px(
                    next_id(),
                    GuideOrientation::Vertical,
                    left_edge,
                ));
                if g >= 1.0 {
                    out.push(GuideLine::from_px(
                        next_id(),
                        GuideOrientation::Vertical,
                        left_edge + g,
                    ));
                }
            }
        }
    }

    if rows >= 2 {
        let inner_h = (doc_height - 2.0 * m).max(0.0);
        let total_gutters = g * (rows - 1) as f32;
        if inner_h > total_gutters + 1.0 {
            let row_h = (inner_h - total_gutters) / rows as f32;
            for i in 1..rows {
                let top_edge = m + i as f32 * row_h + (i - 1) as f32 * g;
                out.push(GuideLine::from_px(
                    next_id(),
                    GuideOrientation::Horizontal,
                    top_edge,
                ));
                if g >= 1.0 {
                    out.push(GuideLine::from_px(
                        next_id(),
                        GuideOrientation::Horizontal,
                        top_edge + g,
                    ));
                }
            }
        }
    }

    out
}

/// Snap a single 2D document point `(x, y)` against Guides, Document Bounds/Center, Grid,
/// and Sibling Layer/Object edges/centers.
pub fn snap_point_2d(x: f32, y: f32, ctx: &SnapContext<'_>) -> SnapPointResult {
    if !ctx.snap.enabled {
        return SnapPointResult {
            x,
            y,
            snapped_x: false,
            snapped_y: false,
            smart_guides: Vec::new(),
        };
    }

    let thresh = ctx.threshold_doc_px();
    let mut best_x: Option<(f32, f32, Option<SmartGuideSegment>)> = None; // (dist, target_x, guide)
    let mut best_y: Option<(f32, f32, Option<SmartGuideSegment>)> = None;

    let mut try_x = |target: f32, guide: Option<SmartGuideSegment>| {
        let d = (target - x).abs();
        if d <= thresh && best_x.as_ref().is_none_or(|b| d < b.0) {
            best_x = Some((d, target, guide));
        }
    };
    let mut try_y = |target: f32, guide: Option<SmartGuideSegment>| {
        let d = (target - y).abs();
        if d <= thresh && best_y.as_ref().is_none_or(|b| d < b.0) {
            best_y = Some((d, target, guide));
        }
    };

    // 1. User Guides
    if ctx.snap.snap_to_guides && ctx.show_guides {
        for g in ctx.guides {
            match g.orientation {
                GuideOrientation::Vertical => try_x(g.pos_px(), None),
                GuideOrientation::Horizontal => try_y(g.pos_px(), None),
            }
        }
    }

    // 2. Document Bounds & Center
    if ctx.snap.snap_to_document_bounds {
        try_x(0.0, None);
        try_x(ctx.doc_width, None);
        let cx = ctx.doc_width * 0.5;
        try_x(
            cx,
            ctx.snap.show_smart_guides.then_some(SmartGuideSegment {
                x0: cx,
                y0: 0.0,
                x1: cx,
                y1: ctx.doc_height,
                kind: SmartGuideKind::AlignmentCenter,
                label: None,
            }),
        );

        try_y(0.0, None);
        try_y(ctx.doc_height, None);
        let cy = ctx.doc_height * 0.5;
        try_y(
            cy,
            ctx.snap.show_smart_guides.then_some(SmartGuideSegment {
                x0: 0.0,
                y0: cy,
                x1: ctx.doc_width,
                y1: cy,
                kind: SmartGuideKind::AlignmentCenter,
                label: None,
            }),
        );
    }

    // 3. Sibling Layers / Objects (Smart Guides)
    if ctx.snap.snap_to_layers {
        for r in ctx.sibling_rects {
            for (tx, kind) in [
                (r.min_x, SmartGuideKind::AlignmentEdge),
                (r.center_x(), SmartGuideKind::AlignmentCenter),
                (r.max_x, SmartGuideKind::AlignmentEdge),
            ] {
                let y0 = y.min(r.min_y);
                let y1 = y.max(r.max_y);
                try_x(
                    tx,
                    ctx.snap.show_smart_guides.then_some(SmartGuideSegment {
                        x0: tx,
                        y0,
                        x1: tx,
                        y1,
                        kind,
                        label: None,
                    }),
                );
            }
            for (ty, kind) in [
                (r.min_y, SmartGuideKind::AlignmentEdge),
                (r.center_y(), SmartGuideKind::AlignmentCenter),
                (r.max_y, SmartGuideKind::AlignmentEdge),
            ] {
                let x0 = x.min(r.min_x);
                let x1 = x.max(r.max_x);
                try_y(
                    ty,
                    ctx.snap.show_smart_guides.then_some(SmartGuideSegment {
                        x0,
                        y0: ty,
                        x1,
                        y1: ty,
                        kind,
                        label: None,
                    }),
                );
            }
        }
    }

    // 4. Grid (fallback if Guides / Document / Smart Guides did not already snap this axis)
    drop(try_x);
    drop(try_y);
    if ctx.snap.snap_to_grid && ctx.show_grid {
        let step = ctx.grid_snap_step();
        if best_x.is_none() {
            let gx = (x / step).round() * step;
            let d = (gx - x).abs();
            if d <= thresh {
                best_x = Some((d, gx, None));
            }
        }
        if best_y.is_none() {
            let gy = (y / step).round() * step;
            let d = (gy - y).abs();
            if d <= thresh {
                best_y = Some((d, gy, None));
            }
        }
    }

    let mut smart_guides = Vec::new();
    let (out_x, snapped_x) = if let Some((_, tx, seg)) = best_x {
        if let Some(s) = seg {
            smart_guides.push(s);
        }
        (tx, true)
    } else {
        (x, false)
    };
    let (out_y, snapped_y) = if let Some((_, ty, seg)) = best_y {
        if let Some(s) = seg {
            smart_guides.push(s);
        }
        (ty, true)
    } else {
        (y, false)
    };

    SnapPointResult {
        x: out_x,
        y: out_y,
        snapped_x,
        snapped_y,
        smart_guides,
    }
}

/// Snap a moving bounding box (`base_rect` translated by raw `(raw_dx, raw_dy)`) against
/// User Guides, Document Bounds/Center, Sibling Layers/Objects (with live magenta Smart Guides
/// & gap measurements), and Grid.
pub fn snap_rect_translation(
    base_rect: RectF,
    raw_dx: f32,
    raw_dy: f32,
    ctx: &SnapContext<'_>,
) -> SnapRectResult {
    if !ctx.snap.enabled {
        return SnapRectResult {
            dx: raw_dx,
            dy: raw_dy,
            snapped_x: false,
            snapped_y: false,
            smart_guides: Vec::new(),
        };
    }

    let moved = base_rect.translate(raw_dx, raw_dy);
    let thresh = ctx.threshold_doc_px();

    #[derive(Clone)]
    struct AxisCandidate {
        dist: f32,
        correction: f32,
        coord: f32,
        kind: SmartGuideKind,
        span_min: f32,
        span_max: f32,
        emit_guide: bool,
        distance_span: Option<SmartGuideSegment>,
    }

    let mut best_x: Option<AxisCandidate> = None;
    let mut best_y: Option<AxisCandidate> = None;

    let mut consider_x = |cand: AxisCandidate| {
        if cand.dist <= thresh && best_x.as_ref().is_none_or(|b| cand.dist < b.dist) {
            best_x = Some(cand);
        }
    };
    let mut consider_y = |cand: AxisCandidate| {
        if cand.dist <= thresh && best_y.as_ref().is_none_or(|b| cand.dist < b.dist) {
            best_y = Some(cand);
        }
    };

    let mx_anchors = [
        (moved.min_x, SmartGuideKind::AlignmentEdge),
        (moved.center_x(), SmartGuideKind::AlignmentCenter),
        (moved.max_x, SmartGuideKind::AlignmentEdge),
    ];
    let my_anchors = [
        (moved.min_y, SmartGuideKind::AlignmentEdge),
        (moved.center_y(), SmartGuideKind::AlignmentCenter),
        (moved.max_y, SmartGuideKind::AlignmentEdge),
    ];

    // 1. User Guides
    if ctx.snap.snap_to_guides && ctx.show_guides {
        for g in ctx.guides {
            let pos = g.pos_px();
            match g.orientation {
                GuideOrientation::Vertical => {
                    for (ax, kind) in mx_anchors {
                        consider_x(AxisCandidate {
                            dist: (pos - ax).abs(),
                            correction: pos - ax,
                            coord: pos,
                            kind,
                            span_min: 0.0,
                            span_max: ctx.doc_height,
                            emit_guide: false,
                            distance_span: None,
                        });
                    }
                }
                GuideOrientation::Horizontal => {
                    for (ay, kind) in my_anchors {
                        consider_y(AxisCandidate {
                            dist: (pos - ay).abs(),
                            correction: pos - ay,
                            coord: pos,
                            kind,
                            span_min: 0.0,
                            span_max: ctx.doc_width,
                            emit_guide: false,
                            distance_span: None,
                        });
                    }
                }
            }
        }
    }

    // 2. Document Edges & Center
    if ctx.snap.snap_to_document_bounds {
        let doc_x_targets = [
            (0.0, SmartGuideKind::AlignmentEdge, false),
            (ctx.doc_width * 0.5, SmartGuideKind::AlignmentCenter, true),
            (ctx.doc_width, SmartGuideKind::AlignmentEdge, false),
        ];
        for (tx, tkind, show) in doc_x_targets {
            for (ax, _) in mx_anchors {
                consider_x(AxisCandidate {
                    dist: (tx - ax).abs(),
                    correction: tx - ax,
                    coord: tx,
                    kind: tkind,
                    span_min: 0.0,
                    span_max: ctx.doc_height,
                    emit_guide: show && ctx.snap.show_smart_guides,
                    distance_span: None,
                });
            }
        }
        let doc_y_targets = [
            (0.0, SmartGuideKind::AlignmentEdge, false),
            (ctx.doc_height * 0.5, SmartGuideKind::AlignmentCenter, true),
            (ctx.doc_height, SmartGuideKind::AlignmentEdge, false),
        ];
        for (ty, tkind, show) in doc_y_targets {
            for (ay, _) in my_anchors {
                consider_y(AxisCandidate {
                    dist: (ty - ay).abs(),
                    correction: ty - ay,
                    coord: ty,
                    kind: tkind,
                    span_min: 0.0,
                    span_max: ctx.doc_width,
                    emit_guide: show && ctx.snap.show_smart_guides,
                    distance_span: None,
                });
            }
        }
    }

    // 3. Sibling Layers / Vector Objects (Smart Guides: edge, center, flush touch + gap callout)
    if ctx.snap.snap_to_layers {
        for r in ctx.sibling_rects {
            let rx_targets = [
                (r.min_x, SmartGuideKind::AlignmentEdge),
                (r.center_x(), SmartGuideKind::AlignmentCenter),
                (r.max_x, SmartGuideKind::AlignmentEdge),
            ];
            for (tx, tkind) in rx_targets {
                for (ax, _) in mx_anchors {
                    let gap_seg = if ctx.snap.show_smart_guides {
                        if moved.min_y > r.max_y + 2.0 {
                            let gap = moved.min_y - r.max_y;
                            Some(SmartGuideSegment {
                                x0: tx,
                                y0: r.max_y,
                                x1: tx,
                                y1: moved.min_y,
                                kind: SmartGuideKind::DistanceSpan,
                                label: Some(format!("{} px", gap.round() as i32)),
                            })
                        } else if r.min_y > moved.max_y + 2.0 {
                            let gap = r.min_y - moved.max_y;
                            Some(SmartGuideSegment {
                                x0: tx,
                                y0: moved.max_y,
                                x1: tx,
                                y1: r.min_y,
                                kind: SmartGuideKind::DistanceSpan,
                                label: Some(format!("{} px", gap.round() as i32)),
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    consider_x(AxisCandidate {
                        dist: (tx - ax).abs(),
                        correction: tx - ax,
                        coord: tx,
                        kind: tkind,
                        span_min: moved.min_y.min(r.min_y),
                        span_max: moved.max_y.max(r.max_y),
                        emit_guide: ctx.snap.show_smart_guides,
                        distance_span: gap_seg,
                    });
                }
            }

            let ry_targets = [
                (r.min_y, SmartGuideKind::AlignmentEdge),
                (r.center_y(), SmartGuideKind::AlignmentCenter),
                (r.max_y, SmartGuideKind::AlignmentEdge),
            ];
            for (ty, tkind) in ry_targets {
                for (ay, _) in my_anchors {
                    let gap_seg = if ctx.snap.show_smart_guides {
                        if moved.min_x > r.max_x + 2.0 {
                            let gap = moved.min_x - r.max_x;
                            Some(SmartGuideSegment {
                                x0: r.max_x,
                                y0: ty,
                                x1: moved.min_x,
                                y1: ty,
                                kind: SmartGuideKind::DistanceSpan,
                                label: Some(format!("{} px", gap.round() as i32)),
                            })
                        } else if r.min_x > moved.max_x + 2.0 {
                            let gap = r.min_x - moved.max_x;
                            Some(SmartGuideSegment {
                                x0: moved.max_x,
                                y0: ty,
                                x1: r.min_x,
                                y1: ty,
                                kind: SmartGuideKind::DistanceSpan,
                                label: Some(format!("{} px", gap.round() as i32)),
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    consider_y(AxisCandidate {
                        dist: (ty - ay).abs(),
                        correction: ty - ay,
                        coord: ty,
                        kind: tkind,
                        span_min: moved.min_x.min(r.min_x),
                        span_max: moved.max_x.max(r.max_x),
                        emit_guide: ctx.snap.show_smart_guides,
                        distance_span: gap_seg,
                    });
                }
            }
        }
    }

    // 4. Grid (fallback if Guides / Document / Smart Guides did not already snap this axis)
    drop(consider_x);
    drop(consider_y);
    if ctx.snap.snap_to_grid && ctx.show_grid {
        let step = ctx.grid_snap_step();
        if best_x.is_none() {
            for ax in [moved.min_x, moved.max_x] {
                let gx = (ax / step).round() * step;
                let d = (gx - ax).abs();
                if d <= thresh && best_x.as_ref().is_none_or(|b| d < b.dist) {
                    best_x = Some(AxisCandidate {
                        dist: d,
                        correction: gx - ax,
                        coord: gx,
                        kind: SmartGuideKind::AlignmentEdge,
                        span_min: 0.0,
                        span_max: ctx.doc_height,
                        emit_guide: false,
                        distance_span: None,
                    });
                }
            }
        }
        if best_y.is_none() {
            for ay in [moved.min_y, moved.max_y] {
                let gy = (ay / step).round() * step;
                let d = (gy - ay).abs();
                if d <= thresh && best_y.as_ref().is_none_or(|b| d < b.dist) {
                    best_y = Some(AxisCandidate {
                        dist: d,
                        correction: gy - ay,
                        coord: gy,
                        kind: SmartGuideKind::AlignmentEdge,
                        span_min: 0.0,
                        span_max: ctx.doc_width,
                        emit_guide: false,
                        distance_span: None,
                    });
                }
            }
        }
    }

    let mut smart_guides = Vec::new();
    let (dx, snapped_x) = if let Some(cx) = best_x {
        if cx.emit_guide {
            smart_guides.push(SmartGuideSegment {
                x0: cx.coord,
                y0: cx.span_min,
                x1: cx.coord,
                y1: cx.span_max,
                kind: cx.kind,
                label: None,
            });
            if let Some(ds) = cx.distance_span {
                smart_guides.push(ds);
            }
        }
        (raw_dx + cx.correction, true)
    } else {
        (raw_dx, false)
    };
    let (dy, snapped_y) = if let Some(cy) = best_y {
        if cy.emit_guide {
            smart_guides.push(SmartGuideSegment {
                x0: cy.span_min,
                y0: cy.coord,
                x1: cy.span_max,
                y1: cy.coord,
                kind: cy.kind,
                label: None,
            });
            if let Some(ds) = cy.distance_span {
                smart_guides.push(ds);
            }
        }
        (raw_dy + cy.correction, true)
    } else {
        (raw_dy, false)
    };

    SnapRectResult {
        dx,
        dy,
        snapped_x,
        snapped_y,
        smart_guides,
    }
}
