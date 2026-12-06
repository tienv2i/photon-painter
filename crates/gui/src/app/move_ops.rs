use super::*;

impl PainterGuiApp {
    // Unified Move Tool (`V`): Auto-Select, Marquee, Passive Transform Controls,
    // Multi-Layer Drag, Alt-Duplicate, Nudge, Right-Click Layer Stack, Align & Distribute.
    // -----------------------------------------------------------------------

    pub(super) fn sync_move_tool_scope(&mut self, doc: &DocumentTab) {
        let valid_ids: Vec<u64> = doc.layers.iter().map(|l| l.id).collect();
        self.move_tool
            .selected_targets
            .retain(|target| match *target {
                MoveTarget::VectorObject { layer_id, item_id } => {
                    self.vector_layers.get(&layer_id).is_some_and(|items| {
                        items
                            .iter()
                            .any(|item| item.id == item_id && item.is_editable())
                    })
                }
                MoveTarget::Layer(_) => true,
            });
        self.move_tool
            .sync_doc(doc.id, doc.active_layer_id, &valid_ids);
    }

    pub(super) fn is_layer_effectively_locked_in(layers: &[LayerItem], layer: &LayerItem) -> bool {
        if layer.locked {
            return true;
        }
        let mut parent = layer.parent_id;
        for _ in 0..layers.len() {
            let Some(pid) = parent else {
                return false;
            };
            let Some(p) = layers.iter().find(|l| l.id == pid) else {
                break;
            };
            if p.locked {
                return true;
            }
            parent = p.parent_id;
        }
        parent.is_some()
    }

    pub(super) fn layer_content_bounds(
        &self,
        doc: &DocumentTab,
        layer_id: u64,
    ) -> Option<[f32; 4]> {
        let layer = doc.layers.iter().find(|l| l.id == layer_id)?;
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return None;
        }
        match layer.kind {
            LayerNodeKind::Group => {
                let mut acc: Option<[f32; 4]> = None;
                for child in doc
                    .layers
                    .iter()
                    .filter(|l| l.parent_id == Some(layer_id) && !l.kind.is_mask())
                {
                    if let Some(b) = self.layer_content_bounds(doc, child.id) {
                        acc = Some(match acc {
                            None => b,
                            Some(a) => [
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[2].max(b[2]),
                                a[3].max(b[3]),
                            ],
                        });
                    }
                }
                acc
            }
            LayerNodeKind::Vector => {
                let items = self.vector_layers.get(&layer_id)?;
                let mut acc: Option<[f32; 4]> = None;
                for item in items.iter().filter(|item| item.visible) {
                    if let Some(b) = item.bounds() {
                        acc = Some(match acc {
                            None => b,
                            Some(a) => [
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[2].max(b[2]),
                                a[3].max(b[3]),
                            ],
                        });
                    }
                }
                acc
            }
            LayerNodeKind::Paint => {
                if let Some(surface) = self.layer_surfaces.get(&layer_id) {
                    let (x0, y0, x1, y1) = surface.tight_bounds()?;
                    return Some([x0 as f32, y0 as f32, x1 as f32, y1 as f32]);
                }
                let (w, h, buf) = self.layer_pixels.get(&layer_id)?;
                let r = non_transparent_bounds(buf, *w, *h)?;
                Some([r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32])
            }
            _ => None,
        }
    }

    pub(super) fn move_target_leaf_ids(&self, doc: &DocumentTab, root_ids: &[u64]) -> Vec<u64> {
        let mut leaves = Vec::new();
        let mut stack: Vec<u64> = root_ids.to_vec();
        while let Some(id) = stack.pop() {
            let Some(layer) = doc.layers.iter().find(|l| l.id == id) else {
                continue;
            };
            if Self::is_layer_effectively_locked_in(&doc.layers, layer)
                || !is_layer_effectively_visible(&doc.layers, layer)
            {
                continue;
            }
            match layer.kind {
                LayerNodeKind::Group => {
                    for child in doc
                        .layers
                        .iter()
                        .filter(|l| l.parent_id == Some(id) && !l.kind.is_mask())
                    {
                        stack.push(child.id);
                    }
                }
                LayerNodeKind::Paint | LayerNodeKind::Vector if !leaves.contains(&id) => {
                    leaves.push(id);
                }
                _ => {}
            }
        }
        leaves
    }

    pub(super) fn layer_hierarchy_path(layers: &[LayerItem], layer: &LayerItem) -> String {
        let mut parts = vec![layer.name.clone()];
        let mut parent = layer.parent_id;
        while let Some(pid) = parent {
            let Some(p) = layers.iter().find(|l| l.id == pid) else {
                break;
            };
            parts.push(p.name.clone());
            parent = p.parent_id;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// Top-to-bottom list of visible layers whose artwork lies under `doc_pt`.
    pub(super) fn move_target_bounds(
        &self,
        doc: &DocumentTab,
        target: MoveTarget,
    ) -> Option<[f32; 4]> {
        match target {
            MoveTarget::Layer(lid) => self.layer_content_bounds(doc, lid),
            MoveTarget::VectorObject { layer_id, item_id } => self
                .vector_layers
                .get(&layer_id)?
                .iter()
                .find(|it| it.id == item_id)
                .and_then(|it| it.bounds()),
        }
    }

    /// True alpha- & geometry-aware cross-layer hit-test top-to-bottom:
    /// - Vector layers: tests each `VectorShapeItem` top-to-bottom by real fill/stroke geometry
    ///   (hollow interiors pass straight through to objects/layers below).
    /// - Paint/Raster layers: tests actual pixel alpha (`alpha >= 8`); transparent pixels pass
    ///   straight through to layers below!
    pub(super) fn hit_test_move_targets_at(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: Pos2,
    ) -> Vec<(MoveTarget, String)> {
        let mut hits = Vec::new();
        let px = doc_pt.x.floor() as i32;
        let py = doc_pt.y.floor() as i32;
        for layer in &doc.layers {
            if layer.kind.is_group()
                || layer.kind.is_mask()
                || layer.opacity_pct == 0
                || !is_layer_effectively_visible(&doc.layers, layer)
            {
                continue;
            }
            let layer_path = Self::layer_hierarchy_path(&doc.layers, layer);
            match layer.kind {
                LayerNodeKind::Vector => {
                    if let Some(items) = self.vector_layers.get(&layer.id) {
                        for it in items.iter().rev() {
                            if hit_test_single_vector_item(tf, it, pointer, 5.0) {
                                let item_lbl = format!("{layer_path} / {}", it.display_name());
                                hits.push((
                                    MoveTarget::VectorObject {
                                        layer_id: layer.id,
                                        item_id: it.id,
                                    },
                                    item_lbl,
                                ));
                            }
                        }
                    }
                }
                LayerNodeKind::Paint if px >= 0 && py >= 0 => {
                    let hit = self.layer_pixels.get(&layer.id).is_some_and(|(w, h, buf)| {
                        let (ux, uy) = (px as u32, py as u32);
                        if ux < *w && uy < *h {
                            let off = ((uy as usize) * (*w as usize) + (ux as usize)) * 4;
                            buf.get(off + 3).copied().unwrap_or(0) >= 8
                        } else {
                            false
                        }
                    });
                    if hit {
                        hits.push((MoveTarget::Layer(layer.id), layer_path));
                    }
                }
                _ => {}
            }
        }
        hits
    }

    /// Strict alpha/geometry-aware topmost Move target under pointer (transparent regions
    /// always pass straight through to objects/layers underneath!).
    #[allow(dead_code)]
    pub(super) fn topmost_move_target_at(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: Pos2,
    ) -> Option<MoveTarget> {
        self.hit_test_move_targets_at(doc, tf, pointer, doc_pt)
            .into_iter()
            .find(|(t, _)| {
                doc.layers
                    .iter()
                    .find(|l| l.id == t.layer_id())
                    .is_some_and(|l| !Self::is_layer_effectively_locked_in(&doc.layers, l))
            })
            .map(|(t, _)| t)
    }

    /// Resolve a clicked `MoveTarget` under `Object` / `Layer` / `Group` auto-select modes.
    pub(super) fn resolve_move_target(
        &self,
        doc: &DocumentTab,
        raw: MoveTarget,
        favor_selected: bool,
    ) -> MoveTarget {
        match self.move_tool.auto_select_target {
            MoveAutoSelectTarget::Object => raw,
            MoveAutoSelectTarget::Layer => MoveTarget::Layer(raw.layer_id()),
            MoveAutoSelectTarget::Group => {
                if favor_selected && self.move_tool.selected_targets.contains(&raw) {
                    return raw;
                }
                let mut outermost = raw.layer_id();
                let mut cur = doc.layers.iter().find(|l| l.id == outermost);
                while let Some(layer) = cur {
                    let Some(pid) = layer.parent_id else {
                        break;
                    };
                    let Some(parent) = doc.layers.iter().find(|l| l.id == pid) else {
                        break;
                    };
                    if parent.kind == LayerNodeKind::Group {
                        outermost = parent.id;
                    }
                    cur = Some(parent);
                }
                MoveTarget::Layer(outermost)
            }
        }
    }

    pub(super) fn collect_move_marquee_matches(
        &self,
        doc: &DocumentTab,
        a: Pos2,
        b: Pos2,
    ) -> Vec<(MoveTarget, [f32; 4])> {
        let min_x = a.x.min(b.x);
        let min_y = a.y.min(b.y);
        let max_x = a.x.max(b.x);
        let max_y = a.y.max(b.y);
        if max_x - min_x < 1.0 || max_y - min_y < 1.0 {
            return Vec::new();
        }
        let mut seen = Vec::new();
        let mut out = Vec::new();
        for layer in &doc.layers {
            if layer.kind.is_group()
                || layer.kind.is_mask()
                || layer.opacity_pct == 0
                || !is_layer_effectively_visible(&doc.layers, layer)
                || Self::is_layer_effectively_locked_in(&doc.layers, layer)
            {
                continue;
            }
            if layer.kind == LayerNodeKind::Vector
                && self.move_tool.auto_select_target == MoveAutoSelectTarget::Object
            {
                if let Some(items) = self.vector_layers.get(&layer.id) {
                    for it in items.iter().rev() {
                        if let Some(bounds) = it.bounds()
                            && bounds[2] >= min_x
                            && bounds[0] <= max_x
                            && bounds[3] >= min_y
                            && bounds[1] <= max_y
                        {
                            let target = MoveTarget::VectorObject {
                                layer_id: layer.id,
                                item_id: it.id,
                            };
                            if !seen.contains(&target) {
                                seen.push(target);
                                out.push((target, bounds));
                            }
                        }
                    }
                }
                continue;
            }
            let target = self.resolve_move_target(doc, MoveTarget::Layer(layer.id), false);
            if seen.contains(&target) {
                continue;
            }
            if let Some(bounds) = self.move_target_bounds(doc, target)
                && bounds[2] >= min_x
                && bounds[0] <= max_x
                && bounds[3] >= min_y
                && bounds[1] <= max_y
            {
                seen.push(target);
                out.push((target, bounds));
            }
        }
        out
    }

    pub(super) fn move_alignment_units(&self, doc: &DocumentTab) -> Vec<AlignmentUnit> {
        // When >= 2 vector/text objects are selected (within one or across multiple Vector layers),
        // align/distribute those objects directly; otherwise align/distribute selected root layers.
        if self.move_tool.selected_layer_ids.len() <= 1
            && self.select_shape_tool.selected_objects.len() >= 2
        {
            return self
                .select_shape_tool
                .selected_objects
                .iter()
                .enumerate()
                .filter_map(|(idx, &(lid, iid))| {
                    let layer = doc.layers.iter().find(|l| l.id == lid)?;
                    if layer.kind != LayerNodeKind::Vector {
                        return None;
                    }
                    let items = self.vector_layers.get(&lid)?;
                    let it = items.iter().find(|it| it.id == iid)?;
                    it.bounds().map(|bounds| AlignmentUnit {
                        id: idx as u64,
                        bounds,
                    })
                })
                .collect();
        }
        let roots: Vec<u64> = if self.move_tool.selected_layer_ids.is_empty() {
            vec![doc.active_layer_id]
        } else {
            self.move_tool.selected_layer_ids.clone()
        };
        roots
            .into_iter()
            .filter_map(|id| {
                let layer = doc.layers.iter().find(|l| l.id == id)?;
                if Self::is_layer_effectively_locked_in(&doc.layers, layer) {
                    return None;
                }
                self.layer_content_bounds(doc, id)
                    .map(|bounds| AlignmentUnit { id, bounds })
            })
            .collect()
    }

    /// Translate multiple root layers (Paint + Vector/Text) by per-root `(dx, dy)` in ONE Undo
    /// transaction. Used by Align, Distribute, and Arrow-Key Nudge.
    pub(super) fn offset_root_layers_with_undo(
        &mut self,
        doc: &DocumentTab,
        root_offsets: &[(u64, f32, f32)],
        undo_label: &str,
    ) {
        let mut deltas: Vec<UndoDelta> = Vec::new();
        for &(root_id, dx, dy) in root_offsets {
            if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
                continue;
            }
            for lid in self.move_target_leaf_ids(doc, &[root_id]) {
                let Some(layer) = doc.layers.iter().find(|l| l.id == lid) else {
                    continue;
                };
                match layer.kind {
                    LayerNodeKind::Vector => {
                        let before = self.snapshot_vector_items(lid);
                        if before.is_empty() {
                            continue;
                        }
                        let mut after = before.clone();
                        for it in after.iter_mut().filter(|item| item.is_editable()) {
                            translate_vector_item(it, dx, dy);
                        }
                        self.vector_layers.insert(lid, after.clone());
                        let rendered = render_vector_layer_rgba_with_text(
                            &after,
                            doc.width,
                            doc.height,
                            rasterize_vector_text_item,
                        );
                        self.layer_pixels
                            .insert(lid, (doc.width, doc.height, rendered));
                        self.reupload_layer_texture_full(lid);
                        deltas.push(UndoDelta::VectorLayerPatch {
                            doc_id: doc.id,
                            layer_id: lid,
                            before,
                            after,
                        });
                    }
                    LayerNodeKind::Paint => {
                        let ix = dx.round() as i32;
                        let iy = dy.round() as i32;
                        if ix != 0 || iy != 0 {
                            let surface = self.ensure_layer_surface(lid, doc.width, doc.height);
                            if !surface.is_empty() {
                                let before_offset = surface.offset();
                                surface.translate(ix, iy);
                                let after_offset = surface.offset();
                                self.project_layer_surface_to_canvas(lid, doc.width, doc.height);
                                deltas.push(UndoDelta::LayerOffset {
                                    doc_id: doc.id,
                                    layer_id: lid,
                                    before_offset,
                                    after_offset,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: undo_label.to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    fn apply_vector_object_alignment_offsets(
        &mut self,
        doc: &DocumentTab,
        pairs: &[(u64, f32, f32)],
        undo_label: &str,
    ) {
        let mut by_layer: HashMap<u64, Vec<(u64, f32, f32)>> = HashMap::new();
        for &(unit_idx, dx, dy) in pairs {
            if let Some(&(lid, iid)) = self
                .select_shape_tool
                .selected_objects
                .get(unit_idx as usize)
            {
                by_layer.entry(lid).or_default().push((iid, dx, dy));
            }
        }
        let mut deltas = Vec::new();
        for (lid, item_offsets) in by_layer {
            let before = self.snapshot_vector_items(lid);
            let mut after = before.clone();
            for (iid, dx, dy) in item_offsets {
                if let Some(it) = after.iter_mut().find(|it| it.id == iid) {
                    translate_vector_item(it, dx, dy);
                }
            }
            if before != after {
                self.vector_layers.insert(lid, after.clone());
                self.rerender_vector_layer(doc, lid, None, None);
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: undo_label.to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    pub(super) fn apply_move_align(&mut self, doc: &DocumentTab, edge: AlignEdge) {
        let units = self.move_alignment_units(doc);
        if units.is_empty() {
            return;
        }
        let sel_bounds = self
            .selections_by_doc
            .get(&doc.id)
            .and_then(|m| m.bounds())
            .map(|r| [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]);
        let reference = if !self.move_tool.align_to_canvas
            && let Some(sb) = sel_bounds
        {
            sb
        } else if self.move_tool.align_to_canvas || units.len() == 1 {
            [0.0, 0.0, doc.width as f32, doc.height as f32]
        } else {
            union_alignment_bounds(&units).unwrap_or([
                0.0,
                0.0,
                doc.width as f32,
                doc.height as f32,
            ])
        };
        let offsets = compute_align_deltas(&units, reference, edge);
        if offsets.is_empty() {
            return;
        }
        let pairs: Vec<(u64, f32, f32)> = offsets.into_iter().map(|o| (o.id, o.dx, o.dy)).collect();
        if self.move_tool.selected_layer_ids.len() <= 1
            && self.select_shape_tool.selected_objects.len() >= 2
        {
            self.apply_vector_object_alignment_offsets(doc, &pairs, "Align Objects");
            return;
        }
        self.offset_root_layers_with_undo(doc, &pairs, "Align Layers");
    }

    pub(super) fn apply_move_distribute(&mut self, doc: &DocumentTab, mode: DistributeMode) {
        let units = self.move_alignment_units(doc);
        let offsets = compute_distribute_deltas(&units, mode);
        if offsets.is_empty() {
            return;
        }
        let pairs: Vec<(u64, f32, f32)> = offsets.into_iter().map(|o| (o.id, o.dx, o.dy)).collect();
        if self.move_tool.selected_layer_ids.len() <= 1
            && self.select_shape_tool.selected_objects.len() >= 3
        {
            self.apply_vector_object_alignment_offsets(doc, &pairs, "Distribute Objects");
            return;
        }
        self.offset_root_layers_with_undo(doc, &pairs, "Distribute Layers");
    }

    pub(super) fn duplicate_layers_for_alt_drag(
        &mut self,
        doc: &DocumentTab,
        root_ids: &[u64],
    ) -> (DocumentTab, Vec<u64>) {
        let mut new_ids = Vec::new();
        for &src_id in root_ids {
            if root_ids.iter().any(|&other| {
                other != src_id
                    && painter_protocol::layer_subtree_ids(&doc.layers, other).contains(&src_id)
            }) {
                continue;
            }
            if let Some(id) = self.duplicate_layer_with_pixels(src_id) {
                new_ids.push(id);
            }
        }
        let final_snap = self.host.core.latest_snapshot();
        let next_doc = final_snap
            .active_document()
            .cloned()
            .unwrap_or_else(|| doc.clone());
        if new_ids.is_empty() {
            (next_doc, root_ids.to_vec())
        } else {
            self.move_tool
                .set_targets(new_ids.iter().copied().map(MoveTarget::Layer).collect());
            (next_doc, new_ids)
        }
    }

    /// Commit the Move Tool's persistent floating pixel selection into its target layer
    /// and record a single atomic Undo transaction.
    pub(super) fn commit_move_floating_selection(&mut self) {
        let Some(sess) = self.move_tool.floating_selection.take() else {
            return;
        };
        let doc_id = sess.doc_id();
        let lid = sess.layer_id();
        if sess.is_modified()
            && let Some((_, _, buf)) = self.layer_pixels.get(&lid)
        {
            let sel_ref = self.selections_by_doc.get(&doc_id);
            let tx = sess.commit_transaction("Move Selection", buf, sel_ref);
            if !tx.is_empty() {
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc_id });
            }
        }
    }

    /// Cancel/undo the Move Tool's persistent floating pixel selection, restoring both the
    /// layer pixels and selection mask to their exact pre-move state. Returns `true` if
    /// an active modified floating selection was undone.
    pub(super) fn cancel_move_floating_selection(&mut self) -> bool {
        let Some(sess) = self.move_tool.floating_selection.take() else {
            return false;
        };
        let doc_id = sess.doc_id();
        let lid = sess.layer_id();
        let was_modified = sess.is_modified();
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            sess.restore(buf, sel);
        }
        self.reupload_layer_texture_full(lid);
        if sess.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }
        was_modified
    }

    /// Lazily ensure an unbounded [`painter_core::engine::TiledSurface`] exists for Paint layer `lid`,
    /// seeding it from `layer_pixels` if not yet initialized.
    pub(super) fn ensure_layer_surface(
        &mut self,
        lid: u64,
        doc_w: u32,
        doc_h: u32,
    ) -> &mut painter_core::engine::TiledSurface {
        if !self.layer_surfaces.contains_key(&lid) {
            let surface = if let Some((w, h, rgba)) = self.layer_pixels.get(&lid) {
                painter_core::engine::TiledSurface::from_flat_rgba(*w, *h, rgba)
            } else {
                painter_core::engine::TiledSurface::new()
            };
            self.layer_surfaces.insert(lid, surface);
        }
        let _ = (doc_w, doc_h);
        self.layer_surfaces
            .get_mut(&lid)
            .expect("layer_surface just inserted")
    }

    /// Re-project the unbounded `TiledSurface` of layer `lid` into its canvas viewport buffer
    /// `layer_pixels[lid]` (`doc_w × doc_h`) and upload to GPU without ever clipping out-of-bounds tiles.
    pub(super) fn project_layer_surface_to_canvas(&mut self, lid: u64, doc_w: u32, doc_h: u32) {
        if let Some(surface) = self.layer_surfaces.get(&lid) {
            let projected = surface.to_flat_rgba(doc_w, doc_h);
            self.layer_pixels.insert(lid, (doc_w, doc_h, projected));
            self.reupload_layer_texture_full(lid);
        }
    }

    /// Sync a modified canvas rectangle `[rect.x0..rect.x1, rect.y0..rect.y1)` from `layer_pixels[lid]`
    /// back into `layer_surfaces[lid]` (when present) without disturbing out-of-bounds tiles.
    pub(super) fn sync_canvas_rect_to_surface(&mut self, lid: u64, rect: PixelRect) {
        if let Some(surface) = self.layer_surfaces.get_mut(&lid)
            && let Some((w, _h, rgba)) = self.layer_pixels.get(&lid)
        {
            surface.write_canvas_rect(rect.x0, rect.y0, rect.x1, rect.y1, *w, rgba);
        }
    }

    /// Explicitly discard any out-of-bounds pixels on an unbounded Paint layer (`TiledSurface`),
    /// trimming its stored tiles to `[0..doc.width, 0..doc.height]` as a single Undoable step.
    pub(super) fn crop_layer_to_canvas(&mut self, state: &AppState, layer_id: u64, label: &str) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(layer) = doc.layers.iter().find(|l| l.id == layer_id) else {
            return;
        };
        if layer.kind != LayerNodeKind::Paint
            || Self::is_layer_effectively_locked_in(&doc.layers, layer)
        {
            return;
        }
        let doc_w = doc.width;
        let doc_h = doc.height;
        let doc_id = doc.id;
        let before = self.ensure_layer_surface(layer_id, doc_w, doc_h).clone();
        let within_canvas = before.offset() == (0, 0)
            && before.bounds().is_none_or(|(x0, y0, x1, y1)| {
                x0 >= 0 && y0 >= 0 && x1 <= doc_w as i32 && y1 <= doc_h as i32
            });
        if within_canvas {
            self.status_notice = Some("Layer is already within canvas bounds".to_owned());
            return;
        }
        let projected = before.to_flat_rgba(doc_w, doc_h);
        let after = painter_core::engine::tiled_surface::TiledSurface::from_flat_rgba(
            doc_w, doc_h, &projected,
        );
        self.layer_surfaces.insert(layer_id, after.clone());
        self.project_layer_surface_to_canvas(layer_id, doc_w, doc_h);
        self.push_history(HistoryTransaction {
            doc_id,
            label: label.to_owned(),
            deltas: vec![UndoDelta::LayerSurfaceSnapshot {
                doc_id,
                layer_id,
                before,
                after,
            }],
        });
        self.dispatch(AppCommand::MarkDirty { id: doc_id });
        self.status_notice = Some(label.to_owned());
    }

    pub(super) fn begin_multi_target_move_drag(
        &mut self,
        doc: &DocumentTab,
        targets: &[MoveTarget],
        start_doc: Pos2,
        clip_to_selection: bool,
        snap_to_layers: bool,
    ) {
        let mut paint_ids: Vec<u64> = Vec::new();
        // map layer_id -> Option<Vec<u64>> (None = move all items on vector layer; Some(ids) = move specific items)
        let mut vector_item_map: HashMap<u64, Option<Vec<u64>>> = HashMap::new();
        for &target in targets {
            match target {
                MoveTarget::VectorObject { layer_id, item_id } => {
                    if let Some(layer) = doc.layers.iter().find(|l| l.id == layer_id)
                        && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
                    {
                        match vector_item_map.entry(layer_id) {
                            std::collections::hash_map::Entry::Occupied(mut e) => {
                                if let Some(list) = e.get_mut()
                                    && !list.contains(&item_id)
                                {
                                    list.push(item_id);
                                }
                            }
                            std::collections::hash_map::Entry::Vacant(e) => {
                                e.insert(Some(vec![item_id]));
                            }
                        }
                    }
                }
                MoveTarget::Layer(root_id) => {
                    for lid in self.move_target_leaf_ids(doc, &[root_id]) {
                        let Some(layer) = doc.layers.iter().find(|l| l.id == lid) else {
                            continue;
                        };
                        match layer.kind {
                            LayerNodeKind::Paint => {
                                if !paint_ids.contains(&lid) {
                                    paint_ids.push(lid);
                                }
                            }
                            LayerNodeKind::Vector => {
                                vector_item_map.insert(lid, None);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        let reuse_floating = clip_to_selection
            && paint_ids.len() == 1
            && vector_item_map.is_empty()
            && self
                .move_tool
                .floating_selection
                .as_ref()
                .is_some_and(|s| s.doc_id() == doc.id && s.layer_id() == paint_ids[0]);
        if !reuse_floating && self.move_tool.floating_selection.is_some() {
            self.commit_move_floating_selection();
        }

        let mut paint_sessions = Vec::new();
        let mut unbounded_paint_layers = Vec::new();
        if reuse_floating && let Some(sess) = self.move_tool.floating_selection.take() {
            let start_center = (sess.transform.center_x, sess.transform.center_y);
            paint_sessions.push((sess, start_center));
        } else if clip_to_selection {
            for lid in &paint_ids {
                let lid = *lid;
                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                let buf = &mut self
                    .layer_pixels
                    .entry(lid)
                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                    .2;
                let sel_ref = self.selections_by_doc.get(&doc.id);
                if let Some(sess) = FloatingTransformSession::begin(
                    doc.id, lid, doc.width, doc.height, buf, sel_ref,
                ) {
                    let start_center = (sess.transform.center_x, sess.transform.center_y);
                    paint_sessions.push((sess, start_center));
                }
            }
        } else {
            // Unbounded Krita-style lossless Paint layer translation: move the TiledSurface
            // offset in O(1) so pixels moved outside the canvas are NEVER cropped!
            for lid in &paint_ids {
                let lid = *lid;
                let surface = self.ensure_layer_surface(lid, doc.width, doc.height);
                if let Some((x0, y0, x1, y1)) = surface.tight_bounds() {
                    let start_offset = surface.offset();
                    unbounded_paint_layers.push((
                        lid,
                        start_offset,
                        [x0 as f32, y0 as f32, x1 as f32, y1 as f32],
                    ));
                }
            }
        }
        let mut vector_layers = Vec::new();
        for (lid, item_ids_opt) in vector_item_map {
            let before = self.snapshot_vector_items(lid);
            if !before.is_empty() {
                vector_layers.push((lid, before, item_ids_opt.unwrap_or_default()));
            }
        }
        if !paint_sessions.is_empty()
            || !unbounded_paint_layers.is_empty()
            || !vector_layers.is_empty()
        {
            // Cache sibling layer bounds once at drag start so we never scan all layers per mouse-move.
            let cached_sibling_rects = if snap_to_layers {
                let mut exclude_ids: Vec<u64> =
                    paint_sessions.iter().map(|(s, _)| s.layer_id()).collect();
                exclude_ids.extend(unbounded_paint_layers.iter().map(|(lid, _, _)| *lid));
                exclude_ids.extend(vector_layers.iter().map(|(lid, _, _)| *lid));
                self.collect_sibling_layer_rects(doc, &exclude_ids)
            } else {
                Vec::new()
            };
            self.move_tool.multi_drag = Some(MultiLayerMoveDrag {
                doc_id: doc.id,
                start_doc,
                paint_sessions,
                unbounded_paint_layers,
                vector_layers,
                cached_sibling_rects,
                last_paint_offset: Some((0, 0)),
                moved: false,
            });
        }
    }

    pub(super) fn update_multi_layer_move_drag(
        &mut self,
        state: &AppState,
        doc: &DocumentTab,
        zoom: f32,
        doc_pt: Pos2,
        shift_down: bool,
    ) {
        let Some(mut drag) = self.move_tool.multi_drag.take() else {
            return;
        };
        if drag.doc_id != doc.id {
            self.move_tool.multi_drag = Some(drag);
            return;
        }
        let mut dx = doc_pt.x - drag.start_doc.x;
        let mut dy = doc_pt.y - drag.start_doc.y;
        if shift_down {
            if dx.abs() >= dy.abs() {
                dy = 0.0;
            } else {
                dx = 0.0;
            }
        }
        // Compute combined current-start bounds of dragged targets for Smart Guides
        let mut moving_min_x = f32::INFINITY;
        let mut moving_min_y = f32::INFINITY;
        let mut moving_max_x = f32::NEG_INFINITY;
        let mut moving_max_y = f32::NEG_INFINITY;
        let mut extra_siblings: Vec<RectF> = Vec::new();
        for (sess, start_center) in &drag.paint_sessions {
            let (fw, fh) = sess.floating_size();
            let hw = fw as f32 * 0.5;
            let hh = fh as f32 * 0.5;
            moving_min_x = moving_min_x.min(start_center.0 - hw);
            moving_min_y = moving_min_y.min(start_center.1 - hh);
            moving_max_x = moving_max_x.max(start_center.0 + hw);
            moving_max_y = moving_max_y.max(start_center.1 + hh);
        }
        for &(_, _, b) in &drag.unbounded_paint_layers {
            moving_min_x = moving_min_x.min(b[0]);
            moving_min_y = moving_min_y.min(b[1]);
            moving_max_x = moving_max_x.max(b[2]);
            moving_max_y = moving_max_y.max(b[3]);
        }
        for (_, before, sel_items) in &drag.vector_layers {
            for it in before {
                let is_moving =
                    it.is_editable() && (sel_items.is_empty() || sel_items.contains(&it.id));
                if let Some(b) = it.bounds().filter(|_| it.visible) {
                    if is_moving {
                        moving_min_x = moving_min_x.min(b[0]);
                        moving_min_y = moving_min_y.min(b[1]);
                        moving_max_x = moving_max_x.max(b[2]);
                        moving_max_y = moving_max_y.max(b[3]);
                    } else {
                        extra_siblings.push(RectF::from_min_max(b[0], b[1], b[2], b[3]));
                    }
                }
            }
        }
        if moving_min_x < moving_max_x && moving_min_y < moving_max_y {
            let base_rect =
                RectF::from_min_max(moving_min_x, moving_min_y, moving_max_x, moving_max_y);
            let mut siblings = drag.cached_sibling_rects.clone();
            siblings.extend(extra_siblings);
            let sctx = SnapContext {
                doc_width: doc.width as f32,
                doc_height: doc.height as f32,
                zoom,
                show_grid: state.show_grid && state.show_extras,
                show_guides: state.show_guides && state.show_extras,
                grid: state.grid_config,
                snap: state.snap_config,
                guides: &doc.guides,
                sibling_rects: &siblings,
            };
            let res = snap_rect_translation(base_rect, dx, dy, &sctx);
            dx = res.dx;
            dy = res.dy;
            self.active_smart_guides = res.smart_guides;
        } else {
            self.active_smart_guides.clear();
        }
        if dx.abs() >= 0.5 || dy.abs() >= 0.5 {
            drag.moved = true;
            self.move_tool.pending_collapse_target = None;
        }

        let paint_dx = dx.round() as i32;
        let paint_dy = dy.round() as i32;
        let paint_changed = drag.last_paint_offset != Some((paint_dx, paint_dy));
        if paint_changed {
            drag.last_paint_offset = Some((paint_dx, paint_dy));
            for (sess, start_center) in &mut drag.paint_sessions {
                sess.transform.center_x = start_center.0 + paint_dx as f32;
                sess.transform.center_y = start_center.1 + paint_dy as f32;
                let lid = sess.layer_id();
                let has_sel = sess.has_selection();
                let dirty = if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                    let sel = if has_sel {
                        self.selections_by_doc.get_mut(&doc.id)
                    } else {
                        None
                    };
                    Some(sess.render_preview_incremental(buf, sel))
                } else {
                    None
                };
                if let Some(dirty) = dirty {
                    self.update_layer_texture_partial(lid, dirty);
                    if has_sel {
                        self.invalidate_quick_mask_texture(doc.id);
                    }
                }
            }
            for &(lid, (ox, oy), _) in &drag.unbounded_paint_layers {
                if let Some(surface) = self.layer_surfaces.get_mut(&lid) {
                    surface.set_offset(ox.saturating_add(paint_dx), oy.saturating_add(paint_dy));
                }
                self.project_layer_surface_to_canvas(lid, doc.width, doc.height);
            }
        }
        for (lid, before, sel_items) in &drag.vector_layers {
            let mut preview = before.clone();
            for it in &mut preview {
                if it.is_editable() && (sel_items.is_empty() || sel_items.contains(&it.id)) {
                    translate_vector_item(it, dx, dy);
                }
            }
            self.vector_layers.insert(*lid, preview.clone());
            let rendered = render_vector_layer_rgba_with_text(
                &preview,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            );
            self.layer_pixels
                .insert(*lid, (doc.width, doc.height, rendered));
            self.reupload_layer_texture_full(*lid);
        }
        self.move_tool.multi_drag = Some(drag);
    }

    pub(super) fn commit_multi_layer_move_drag(&mut self) {
        let Some(drag) = self.move_tool.multi_drag.take() else {
            return;
        };
        // Keep a single floating pixel selection alive across repeated Move drags so the user
        // can reposition it multiple times without prematurely merging into (and erasing) the layer below.
        if drag.vector_layers.is_empty()
            && drag.paint_sessions.len() == 1
            && drag.paint_sessions[0].0.has_selection()
        {
            if let Some((sess, _)) = drag.paint_sessions.into_iter().next()
                && sess.is_modified()
            {
                self.move_tool.floating_selection = Some(sess);
            }
            return;
        }
        let doc_id = drag.doc_id;
        let mut deltas: Vec<UndoDelta> = Vec::new();
        for (sess, _) in drag.paint_sessions {
            let lid = sess.layer_id();
            if let Some((_, _, buf)) = self.layer_pixels.get(&lid) {
                let sel_ref = if sess.has_selection() {
                    self.selections_by_doc.get(&doc_id)
                } else {
                    None
                };
                let tx = sess.commit_transaction("Move", buf, sel_ref);
                deltas.extend(tx.deltas);
            }
        }
        for (lid, before_offset, _) in drag.unbounded_paint_layers {
            if let Some(surface) = self.layer_surfaces.get(&lid) {
                let after_offset = surface.offset();
                if before_offset != after_offset {
                    deltas.push(UndoDelta::LayerOffset {
                        doc_id,
                        layer_id: lid,
                        before_offset,
                        after_offset,
                    });
                }
            }
        }
        for (lid, before, _) in drag.vector_layers {
            let after = self.snapshot_vector_items(lid);
            if before != after {
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if drag.moved && !deltas.is_empty() {
            let label = if deltas.len() >= 2 {
                "Move Layers"
            } else {
                "Move"
            };
            self.push_history(HistoryTransaction {
                doc_id,
                label: label.to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc_id });
        }
    }
}
