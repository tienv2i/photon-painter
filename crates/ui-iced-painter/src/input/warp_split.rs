//! Interactive Split Warp hover preview, auto-snap to intersections, click-to-split,
//! and multi-node warp anchor selection (`L6`).

use photon_painter_engine::painter::tools::WarpSplitMode;
use photon_painter_engine::painter::transform::apply_affine;
use photon_painter_engine::{CommandInvocation, TransformMatrix, TransformMode, WarpMesh};

use crate::PainterApp;

struct WarpSplitHit {
    mesh: WarpMesh,
    matrix: TransformMatrix,
    src_bounds: [f64; 4],
    su: f64,
    sv: f64,
    snapped_u: bool,
    snapped_v: bool,
}

fn uv_to_src_pt(bounds: [f64; 4], uv: [f64; 2]) -> [f64; 2] {
    [bounds[0] + (bounds[2] - bounds[0]) * uv[0], bounds[1] + (bounds[3] - bounds[1]) * uv[1]]
}

fn src_pt_to_uv(bounds: [f64; 4], pt: [f64; 2]) -> Option<[f64; 2]> {
    let w = bounds[2] - bounds[0];
    let h = bounds[3] - bounds[1];
    if w.abs() < 1e-6 || h.abs() < 1e-6 {
        return None;
    }
    Some([(pt[0] - bounds[0]) / w, (pt[1] - bounds[1]) / h])
}

impl PainterApp {
    fn effective_warp_split_mode(&self) -> WarpSplitMode {
        let Some(ov) = self.snapshot.transform_overlay.as_ref() else {
            return WarpSplitMode::Off;
        };
        if ov.params.mode != TransformMode::Warp {
            return WarpSplitMode::Off;
        }
        if self.snapshot.warp_split_mode != WarpSplitMode::Off {
            return self.snapshot.warp_split_mode;
        }
        if self.modifiers.alt() {
            return WarpSplitMode::Cross;
        }
        WarpSplitMode::Off
    }

    fn doc_pos_to_warp_split_uv(&self, doc_pos: [f64; 2]) -> Option<WarpSplitHit> {
        let ov = self.snapshot.transform_overlay.as_ref()?;
        if ov.params.mode != TransformMode::Warp {
            return None;
        }
        let matrix = ov.params.effective_matrix(ov.src_bounds)?;
        let inv = ov.params.to_affine().inverse();
        let src_pt = apply_affine(inv, doc_pos);
        let raw_uv = src_pt_to_uv(ov.src_bounds, src_pt)?;
        let mesh = ov.params.warp_mesh.as_ref().cloned().unwrap_or_else(WarpMesh::identity);
        let [u, v] = mesh.inverse_uv(raw_uv);
        let (su, sv, snapped_u, snapped_v) = mesh.snap_split_uv(u, v, 0.028, self.modifiers.shift());
        Some(WarpSplitHit { mesh, matrix, src_bounds: ov.src_bounds, su, sv, snapped_u, snapped_v })
    }

    /// Updates live curved split-line preview and intersection snap dots on hover (zero snapshot rebuild).
    pub(crate) fn update_warp_split_hover(&mut self, doc_pos: [f64; 2]) {
        let mode = self.effective_warp_split_mode();
        if mode == WarpSplitMode::Off {
            if let Some(warp) = self.snapshot.warp_overlay.as_mut()
                && (!warp.split_preview_curves_uv.is_empty() || !warp.split_preview_dots_uv.is_empty())
            {
                warp.split_preview_curves_uv.clear();
                warp.split_preview_dots_uv.clear();
            }
            return;
        }
        let Some(doc) = self.snapshot.active_doc.as_ref() else {
            return;
        };
        let dw = f64::from(doc.width.max(1));
        let dh = f64::from(doc.height.max(1));
        let Some(WarpSplitHit { mesh, matrix, src_bounds, su, sv, snapped_u, snapped_v }) =
            self.doc_pos_to_warp_split_uv(doc_pos)
        else {
            return;
        };
        let to_doc_uv = |u: f64, v: f64| -> [f32; 2] {
            let src = uv_to_src_pt(src_bounds, mesh.eval_uv(u, v));
            let p = matrix.apply_point(src).unwrap_or(src);
            [(p[0] / dw) as f32, (p[1] / dh) as f32]
        };
        let steps = 28usize;
        let mut curves = Vec::new();
        let mut dots = Vec::new();
        let show_v = matches!(mode, WarpSplitMode::Vertical | WarpSplitMode::Cross) && !snapped_u;
        let show_h = matches!(mode, WarpSplitMode::Horizontal | WarpSplitMode::Cross) && !snapped_v;
        if show_v {
            curves.push((0..=steps).map(|i| to_doc_uv(su, (i as f64) / (steps as f64))).collect());
            for &vs in &mesh.v_splits {
                dots.push(to_doc_uv(su, vs));
            }
        }
        if show_h {
            curves.push((0..=steps).map(|i| to_doc_uv((i as f64) / (steps as f64), sv)).collect());
            for &us in &mesh.u_splits {
                dots.push(to_doc_uv(us, sv));
            }
        }
        if (show_v && show_h) || (snapped_u && snapped_v) {
            dots.push(to_doc_uv(su, sv));
        }
        if let Some(warp) = self.snapshot.warp_overlay.as_mut() {
            warp.split_preview_curves_uv = curves;
            warp.split_preview_dots_uv = dots;
        }
    }

    /// Inserts column and/or row split lines at the clicked position on the warped mesh.
    pub(crate) fn try_click_warp_split(&mut self, doc_pos: [f64; 2]) -> bool {
        let mode = self.effective_warp_split_mode();
        if mode == WarpSplitMode::Off {
            return false;
        }
        let Some(WarpSplitHit { su, sv, snapped_u, snapped_v, .. }) = self.doc_pos_to_warp_split_uv(doc_pos) else {
            return false;
        };
        let mut obj = serde_json::Map::new();
        if matches!(mode, WarpSplitMode::Vertical | WarpSplitMode::Cross) && !snapped_u {
            obj.insert("warp_split_u".to_string(), serde_json::json!(su));
        }
        if matches!(mode, WarpSplitMode::Horizontal | WarpSplitMode::Cross) && !snapped_v {
            obj.insert("warp_split_v".to_string(), serde_json::json!(sv));
        }
        if obj.is_empty() {
            return true;
        }
        obj.insert("preview".to_string(), serde_json::json!(true));
        self.warp_selected_anchors.clear();
        self.exec(
            "canvas.transform.warp_split",
            CommandInvocation::new("painter.transform.update", serde_json::Value::Object(obj)),
        );
        true
    }

    pub(crate) fn update_warp_anchor_selection(&mut self, idx: usize, shift: bool) {
        if shift {
            if let Some(pos) = self.warp_selected_anchors.iter().position(|&v| v == idx) {
                self.warp_selected_anchors.remove(pos);
            } else {
                self.warp_selected_anchors.push(idx);
            }
        } else if !self.warp_selected_anchors.contains(&idx) {
            self.warp_selected_anchors.clear();
            self.warp_selected_anchors.push(idx);
        }
        if let Some(warp) = self.snapshot.warp_overlay.as_mut() {
            warp.selected_anchors = self.warp_selected_anchors.clone();
        }
    }
}
