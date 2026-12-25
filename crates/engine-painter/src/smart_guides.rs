//! Smart Guides snapping: align moved layers, floating selections and transforms to the
//! edges and centers of other visible layers, emitting temporary guide lines (`L2`, zero GUI).

use photon_painter_engine_core::Session;
use photon_painter_engine_ui::{CanvasControlScheme, UiState};

use crate::doc::{LayerKind, LayerNode, PainterDocument};
use crate::geom::PixelRect;
use crate::selection_handlers::layer_content_bounds;
use crate::sidebar_ops::Guide;
use crate::tools::PainterState;

/// Result of snapping a moving bounding box against user guides and smart-guide layer targets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SmartSnapOutcome {
    pub dx: f64,
    pub dy: f64,
    /// Temporary smart guides aligned by this snap (at most one vertical and one horizontal).
    pub guides: Vec<Guide>,
}

/// Returns whether smart-guide snapping is enabled for the active canvas control scheme.
pub fn smart_guides_snapping(session: &Session, ws: &PainterState) -> bool {
    let scheme =
        session.slot::<UiState>().map_or_else(|_| CanvasControlScheme::default(), |ui| ui.canvas_control_scheme);
    scheme.smart_guides_snapping(ws.smart_guides, ws.snap_enabled)
}

/// Collects visible layer content bounding boxes that can act as smart-guide targets while moving
/// `moving_ids` (moving layers, their ancestors, their descendants, and a locked `"Background"`
/// base layer are excluded).
pub fn collect_smart_guide_targets(doc: &PainterDocument, moving_ids: &[u64]) -> Vec<PixelRect> {
    let mut out = Vec::new();
    for (idx, layer) in doc.layers.iter().enumerate() {
        // Locked bottom `"Background"` layer spans the whole canvas and is not a layer snap target.
        if idx == 0 && layer.locked && layer.name.eq_ignore_ascii_case("Background") {
            continue;
        }
        collect_node_targets(layer, moving_ids, &mut out);
    }
    out
}

fn subtree_contains_moving(layer: &LayerNode, moving_ids: &[u64]) -> bool {
    if moving_ids.contains(&layer.id) {
        return true;
    }
    match &layer.kind {
        LayerKind::Group { children, .. } => children.iter().any(|child| subtree_contains_moving(child, moving_ids)),
        _ => false,
    }
}

fn collect_node_targets(layer: &LayerNode, moving_ids: &[u64], out: &mut Vec<PixelRect>) {
    if moving_ids.contains(&layer.id) {
        return;
    }
    if subtree_contains_moving(layer, moving_ids) {
        // Ancestor group: its own bounds include the moving layer, so only descend to siblings.
        if let LayerKind::Group { children, .. } = &layer.kind {
            for child in children {
                collect_node_targets(child, moving_ids, out);
            }
        }
        return;
    }
    if !layer.visible {
        return;
    }
    if let LayerKind::Group { children, .. } = &layer.kind {
        for child in children {
            collect_node_targets(child, moving_ids, out);
        }
        return;
    }
    if let Some(bounds) = layer_content_bounds(layer, false)
        && !bounds.is_empty()
    {
        out.push(bounds);
    }
}

/// Snaps translation delta `(dx, dy)` so `bounds`' left/center/right and top/middle/bottom align
/// with user guides and smart-guide layer targets within `threshold_px`.
pub fn snap_bounds_to_guides_and_targets(
    bounds: [f64; 4],
    dx: f64,
    dy: f64,
    user_guides: &[Guide],
    smart_targets: &[PixelRect],
    threshold_px: f64,
) -> SmartSnapOutcome {
    if threshold_px <= 0.0 || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return SmartSnapOutcome { dx, dy, guides: Vec::new() };
    }
    let x_edges = [bounds[0], (bounds[0] + bounds[2]) * 0.5, bounds[2]];
    let y_edges = [bounds[1], (bounds[1] + bounds[3]) * 0.5, bounds[3]];
    let mut guides = Vec::new();
    let mut out_dx = dx;
    if let Some(hit) = best_axis_snap(x_edges, dx, false, user_guides, smart_targets, threshold_px) {
        out_dx = dx + hit.correction;
        if let Some(pos_px) = hit.smart_guide_pos {
            guides.push(Guide { id: 0, horizontal: false, pos_px });
        }
    }
    let mut out_dy = dy;
    if let Some(hit) = best_axis_snap(y_edges, dy, true, user_guides, smart_targets, threshold_px) {
        out_dy = dy + hit.correction;
        if let Some(pos_px) = hit.smart_guide_pos {
            guides.push(Guide { id: 0, horizontal: true, pos_px });
        }
    }
    SmartSnapOutcome { dx: out_dx, dy: out_dy, guides }
}

struct AxisSnap {
    correction: f64,
    smart_guide_pos: Option<f32>,
}

fn best_axis_snap(
    edges: [f64; 3],
    delta: f64,
    horizontal: bool,
    user_guides: &[Guide],
    smart_targets: &[PixelRect],
    threshold_px: f64,
) -> Option<AxisSnap> {
    let mut best: Option<AxisSnap> = None;
    let mut best_dist = f64::INFINITY;
    let mut consider = |target: f64, smart: bool| {
        for edge in edges {
            let corr = target - (edge + delta);
            let dist = corr.abs();
            if dist <= threshold_px && dist < best_dist {
                best_dist = dist;
                best = Some(AxisSnap { correction: corr, smart_guide_pos: smart.then_some(target as f32) });
            }
        }
    };
    for guide in user_guides {
        if guide.horizontal == horizontal {
            consider(f64::from(guide.pos_px), false);
        }
    }
    for rect in smart_targets {
        let [start, mid, end] = if horizontal {
            let (a, b) = (f64::from(rect.y0), f64::from(rect.y1));
            [a, (a + b) * 0.5, b]
        } else {
            let (a, b) = (f64::from(rect.x0), f64::from(rect.x1));
            [a, (a + b) * 0.5, b]
        };
        for target in [start, mid, end] {
            consider(target, true);
        }
    }
    best
}

/// Snapping flags computed from workspace state and active control scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapMode {
    pub user_guides: bool,
    pub smart_guides: bool,
    pub grid_cols_rows: Option<(u16, u16)>,
}

impl SnapMode {
    pub fn from_session(session: &Session) -> Self {
        let Ok(ws) = session.slot::<PainterState>() else {
            return Self::default();
        };
        let grid_cols_rows =
            (ws.snap_enabled && ws.custom_grid && ws.grid_snap).then_some((ws.grid_cols.max(1), ws.grid_rows.max(1)));
        Self {
            user_guides: ws.snap_enabled && ws.show_guides,
            smart_guides: smart_guides_snapping(session, ws),
            grid_cols_rows,
        }
    }

    pub const fn any(self) -> bool {
        self.user_guides || self.smart_guides || self.grid_cols_rows.is_some()
    }
}

/// Converts a [`PixelRect`] into `[x0, y0, x1, y1]` floating-point bounds.
pub const fn rect_bounds(rect: PixelRect) -> [f64; 4] {
    [rect.x0 as f64, rect.y0 as f64, rect.x1 as f64, rect.y1 as f64]
}

/// Snaps a bounding-box translation `(dx, dy)` against user guides and/or other visible layers.
pub fn snap_doc_bounds(
    doc: &PainterDocument,
    moving_ids: &[u64],
    bounds: [f64; 4],
    delta: (f64, f64),
    mode: SnapMode,
) -> SmartSnapOutcome {
    if !mode.any() {
        return SmartSnapOutcome { dx: delta.0, dy: delta.1, guides: Vec::new() };
    }
    let mut guides_buf: Vec<Guide> = if mode.user_guides { doc.guides.clone() } else { Vec::new() };
    if let Some((cols, rows)) = mode.grid_cols_rows {
        let w = f64::from(doc.size.width.max(1));
        let h = f64::from(doc.size.height.max(1));
        let c = cols.max(1);
        let r = rows.max(1);
        for i in 0..=c {
            guides_buf.push(Guide { id: 0, horizontal: false, pos_px: (w * f64::from(i) / f64::from(c)) as f32 });
        }
        for j in 0..=r {
            guides_buf.push(Guide { id: 0, horizontal: true, pos_px: (h * f64::from(j) / f64::from(r)) as f32 });
        }
    }
    let smart_targets = if mode.smart_guides { collect_smart_guide_targets(doc, moving_ids) } else { Vec::new() };
    if guides_buf.is_empty() && smart_targets.is_empty() {
        return SmartSnapOutcome { dx: delta.0, dy: delta.1, guides: Vec::new() };
    }
    snap_bounds_to_guides_and_targets(
        bounds,
        delta.0,
        delta.1,
        &guides_buf,
        &smart_targets,
        crate::sidebar_ops::DEFAULT_SNAP_THRESHOLD_PX,
    )
}

/// Serializes active temporary smart guides for command responses (`CLI`/`MCP` parity).
pub fn guides_json(guides: &[Guide]) -> Vec<serde_json::Value> {
    guides.iter().map(|g| serde_json::json!({ "horizontal": g.horizontal, "pos_px": g.pos_px })).collect()
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, Install, Result, Session};
    use photon_painter_engine_ui::{CanvasControlScheme, UiState};
    use serde_json::json;

    use crate::doc::PainterDocumentSlot;
    use crate::tools::PainterState;

    fn setup_two_layers() -> Result<Session> {
        let mut install = Install::default();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new(
            "painter.doc.new",
            json!({ "width": 200, "height": 200, "transparent": true }),
        ))?;
        // Layer A: 40x40 square at (20, 20)..(60, 60) (center x=40, y=40)
        s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Target" })))?;
        s.execute(CommandInvocation::new(
            "painter.select.rect",
            json!({ "x": 20, "y": 20, "width": 40, "height": 40 }),
        ))?;
        s.execute(CommandInvocation::new("painter.edit.fill", json!({ "color": "#ff0000" })))?;
        s.execute(CommandInvocation::new("painter.select.deselect", json!({})))?;
        // Layer B: 40x40 square at (100, 100)..(140, 140)
        s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Mover" })))?;
        s.execute(CommandInvocation::new(
            "painter.select.rect",
            json!({ "x": 100, "y": 100, "width": 40, "height": 40 }),
        ))?;
        s.execute(CommandInvocation::new("painter.edit.fill", json!({ "color": "#0000ff" })))?;
        s.execute(CommandInvocation::new("painter.select.deselect", json!({})))?;
        Ok(s)
    }

    #[test]
    fn toggle_smart_guides_validates_and_updates_state() -> Result<()> {
        let mut s = setup_two_layers()?;
        assert!(!s.slot::<PainterState>()?.smart_guides);
        let on = s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({})))?;
        assert_eq!(on.data["smart_guides"], json!(true));
        assert!(s.slot::<PainterState>()?.smart_guides);
        let off = s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({ "enabled": false })))?;
        assert_eq!(off.data["smart_guides"], json!(false));
        let bad = s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({ "enabled": "yes" })));
        assert!(bad.is_err());
        Ok(())
    }

    #[test]
    fn smart_guides_snap_layer_move_and_clear_on_end_across_schemes() -> Result<()> {
        for &scheme in CanvasControlScheme::ALL {
            let mut s = setup_two_layers()?;
            s.slot_mut::<UiState>()?.canvas_control_scheme = scheme;
            // Disabled by default: moving dx=-77 (left=23, 3px from Target left=20) does NOT snap.
            s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({})))?;
            let step_off = s.execute(CommandInvocation::new(
                "painter.layer.moveStep",
                json!({ "dx": -77, "dy": -77, "absolute": true, "preview": true }),
            ))?;
            assert_eq!(step_off.data["dx"], json!(-77));
            assert_eq!(step_off.data["dy"], json!(-77));
            assert!(s.slot::<PainterState>()?.active_smart_guides.is_empty());
            s.execute(CommandInvocation::new("painter.layer.moveCancel", json!({})))?;

            // Enable Smart Guides: moving dx=-77, dy=-77 snaps to Target left=20, top=20 (dx=-80, dy=-80).
            s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({ "enabled": true })))?;
            s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({})))?;
            let step_on = s.execute(CommandInvocation::new(
                "painter.layer.moveStep",
                json!({ "dx": -77, "dy": -77, "absolute": true, "preview": true }),
            ))?;
            assert_eq!(step_on.data["dx"], json!(-80));
            assert_eq!(step_on.data["dy"], json!(-80));
            assert_eq!(s.slot::<PainterState>()?.active_smart_guides.len(), 2);

            // Committing clears temporary smart guides.
            s.execute(CommandInvocation::new("painter.layer.moveEnd", json!({})))?;
            assert!(s.slot::<PainterState>()?.active_smart_guides.is_empty());
        }
        Ok(())
    }

    #[test]
    fn smart_guides_snap_free_transform_translation_and_clear_on_commit() -> Result<()> {
        let mut s = setup_two_layers()?;
        s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({ "enabled": true })))?;
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc().map(|d| d.id);
        assert!(doc.is_some());
        s.execute(CommandInvocation::new("painter.transform.begin", json!({})))?;
        // Mover starts at (100..140, 100..140). Shifting by (-78, -78) lands near Target (20..60, 20..60).
        let upd = s.execute(CommandInvocation::new(
            "painter.transform.update",
            json!({ "tx": -78.0, "ty": -78.0, "preview": true }),
        ))?;
        assert_eq!(upd.data["params"]["tx"], json!(-80.0));
        assert_eq!(upd.data["params"]["ty"], json!(-80.0));
        assert_eq!(s.slot::<PainterState>()?.active_smart_guides.len(), 2);
        s.execute(CommandInvocation::new("painter.transform.commit", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_smart_guides.is_empty());
        Ok(())
    }

    #[test]
    fn smart_guides_exclude_locked_background_and_selected_pixel_float() -> Result<()> {
        let mut s = setup_two_layers()?;
        // Lock the bottom "Background" layer and fill it so it would otherwise produce full-canvas bounds.
        {
            let doc = s
                .slot_mut::<PainterDocumentSlot>()?
                .active_doc_mut()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("missing active doc".into()))?;
            doc.layers[0].locked = true;
            if let crate::doc::LayerKind::Raster(surf) = &mut doc.layers[0].kind {
                surf.write_pixel(0, 0, [255, 255, 255, 255]);
                surf.write_pixel(199, 199, [255, 255, 255, 255]);
            }
        }
        let doc = s
            .slot::<PainterDocumentSlot>()?
            .active_doc()
            .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("missing active doc".into()))?;
        let mover_id = doc
            .active_layer_id
            .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("missing active layer".into()))?;
        let targets = super::collect_smart_guide_targets(doc, &[mover_id]);
        // Only "Target" (20..60) is collected; locked "Background" (0..200) is excluded.
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].x0, 20);
        assert_eq!(targets[0].x1, 60);

        // Moving selected pixels (float) does NOT snap to other layers' smart-guide edges.
        s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({ "enabled": true })))?;
        s.execute(CommandInvocation::new(
            "painter.select.rect",
            json!({ "x": 100, "y": 100, "width": 40, "height": 40 }),
        ))?;
        let floated = s.execute(CommandInvocation::new(
            "painter.select.float",
            json!({ "dx": -77, "dy": -77, "absolute": true, "preview": true }),
        ))?;
        assert_eq!(floated.data["dx"], json!(-77));
        assert_eq!(floated.data["dy"], json!(-77));
        assert!(s.slot::<PainterState>()?.active_smart_guides.is_empty());
        Ok(())
    }

    #[test]
    fn transform_scale_and_pivot_do_not_trigger_translation_snap() -> Result<()> {
        let mut s = setup_two_layers()?;
        s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({ "enabled": true })))?;
        s.execute(CommandInvocation::new("painter.guides.add", json!({ "horizontal": false, "pos_px": 98.0 })))?;
        s.execute(CommandInvocation::new("painter.transform.begin", json!({})))?;

        // Opposite-anchor scale sends tx/ty alongside scale_x/scale_y: must NOT snap tx/ty.
        let scaled = s.execute(CommandInvocation::new(
            "painter.transform.update",
            json!({ "tx": -2.0, "ty": 0.0, "scale_x": 1.1, "scale_y": 1.0, "preview": true }),
        ))?;
        assert_eq!(scaled.data["params"]["tx"], json!(-2.0));
        assert!(s.slot::<PainterState>()?.active_smart_guides.is_empty());

        // Pivot drag sends pivot_x/pivot_y alongside tx/ty: must NOT snap tx/ty.
        let pivoted = s.execute(CommandInvocation::new(
            "painter.transform.update",
            json!({ "pivot_x": 110.0, "pivot_y": 110.0, "tx": 1.5, "ty": 0.0, "preview": true }),
        ))?;
        assert_eq!(pivoted.data["params"]["tx"], json!(1.5));
        assert!(s.slot::<PainterState>()?.active_smart_guides.is_empty());

        s.execute(CommandInvocation::new("painter.transform.cancel", json!({})))?;
        Ok(())
    }

    #[test]
    fn nudge_with_snap_false_moves_away_from_guides_and_validates_toggles() -> Result<()> {
        let mut s = setup_two_layers()?;
        s.execute(CommandInvocation::new("painter.view.toggleSmartGuides", json!({ "enabled": true })))?;
        s.execute(CommandInvocation::new("painter.guides.add", json!({ "horizontal": false, "pos_px": 100.0 })))?;

        // Layer Mover starts at x=100 (aligned to guide at 100). Nudging 1px with snap:false must move by 1px.
        let nudged =
            s.execute(CommandInvocation::new("painter.layer.move", json!({ "dx": 1, "dy": 0, "snap": false })))?;
        assert_eq!(nudged.data["dx"], json!(1));
        assert_eq!(nudged.data["dy"], json!(0));

        // Floating selection nudge with snap:false also bypasses guide snapping.
        s.execute(CommandInvocation::new(
            "painter.select.rect",
            json!({ "x": 101, "y": 100, "width": 40, "height": 40 }),
        ))?;
        let float_nudged =
            s.execute(CommandInvocation::new("painter.select.float", json!({ "dx": 1, "dy": 0, "snap": false })))?;
        assert_eq!(float_nudged.data["dx"], json!(1));
        s.execute(CommandInvocation::new("painter.select.floatCancel", json!({})))?;

        // Non-boolean params must be rejected.
        assert!(s.execute(CommandInvocation::new("painter.layer.move", json!({ "dx": 1, "snap": "no" }))).is_err());
        assert!(s.execute(CommandInvocation::new("painter.select.float", json!({ "dx": 1, "snap": 0 }))).is_err());
        assert!(s.execute(CommandInvocation::new("painter.view.toggleSnap", json!({ "enabled": "no" }))).is_err());
        assert!(s.execute(CommandInvocation::new("painter.view.toggleGuides", json!({ "enabled": 1 }))).is_err());
        assert!(s.execute(CommandInvocation::new("painter.view.toggleRulers", json!({ "enabled": "yes" }))).is_err());
        assert!(s.execute(CommandInvocation::new("painter.guides.toggleLock", json!({ "locked": "yes" }))).is_err());
        Ok(())
    }

    #[test]
    fn custom_grid_snap_and_vector_grid_creation() -> Result<()> {
        let mut s = setup_two_layers()?;
        // Enable 4x4 custom grid on 200x200 canvas -> grid lines at 0, 50, 100, 150, 200.
        let g = s.execute(CommandInvocation::new(
            "painter.view.grid",
            json!({ "custom": true, "cols": 4, "rows": 4, "snap": true, "subdivisions": 2 }),
        ))?;
        assert_eq!(g.data["custom"], json!(true));
        assert_eq!(g.data["cols"], json!(4));
        assert_eq!(g.data["rows"], json!(4));
        assert_eq!(g.data["snap"], json!(true));

        // Step delta increases cols & rows.
        let inc = s.execute(CommandInvocation::new("painter.view.grid", json!({ "delta": 2 })))?;
        assert_eq!(inc.data["cols"], json!(6));
        assert_eq!(inc.data["rows"], json!(6));
        s.execute(CommandInvocation::new("painter.view.grid", json!({ "cols": 4, "rows": 4 })))?;

        // Mover is at (100..140, 100..140). Shifting by (-48, -48) lands at (52, 52), within 8px of grid line 50 -> snaps to (-50, -50).
        s.execute(CommandInvocation::new("painter.layer.moveBegin", json!({})))?;
        let step = s.execute(CommandInvocation::new(
            "painter.layer.moveStep",
            json!({ "dx": -48, "dy": -48, "absolute": true, "preview": true }),
        ))?;
        assert_eq!(step.data["dx"], json!(-50));
        assert_eq!(step.data["dy"], json!(-50));
        s.execute(CommandInvocation::new("painter.layer.moveCancel", json!({})))?;

        // Create Vector Grid in Lines mode (4x3 -> 1 frame + 3 vertical + 2 horizontal = 6 subpaths).
        let lines = s.execute(CommandInvocation::new(
            "painter.shape.createGrid",
            json!({ "cols": 4, "rows": 3, "grid_style": "lines" }),
        ))?;
        assert_eq!(lines.data["subpaths"], json!(6));

        // Create Vector Grid in Cells mode (3x2 -> 6 cell subpaths).
        let cells = s.execute(CommandInvocation::new(
            "painter.shape.createGrid",
            json!({ "x0": 10.0, "y0": 10.0, "x1": 100.0, "y1": 70.0, "cols": 3, "rows": 2, "grid_style": "cells" }),
        ))?;
        assert_eq!(cells.data["subpaths"], json!(6));
        Ok(())
    }
}
