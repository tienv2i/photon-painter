//! Floating selection (`select.float` / `select.drop`) & selection outline translation (`L2`, zero GUI).

use std::collections::BTreeMap;

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::color::BlendMode;
use crate::compose::composite_u8;
use crate::doc::{LayerKind, LayerNode, PainterDocument, PainterDocumentSlot};
use crate::geom::PixelRect;
use crate::mask::{LayerEditTarget, LayerMask};
use crate::selection::SelectionMask;
use crate::sidebar_ops::{DEFAULT_SNAP_THRESHOLD_PX, snap_bbox_delta_to_guides};
use crate::smart_guides::{SnapMode, guides_json, rect_bounds, snap_doc_bounds};
use crate::surface::{TILE_SIZE, TiledSurface};
use crate::tools::PainterState;

/// In-flight floating selection cut (or copied) from a raster layer or layer mask.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatingSelection {
    pub doc_id: u64,
    pub layer_id: u64,
    pub mask_only: bool,
    original_surface: Option<TiledSurface>,
    original_mask: Option<LayerMask>,
    pub rest_surface: Option<TiledSurface>,
    pub rest_mask: Option<LayerMask>,
    pub piece_surface: Option<TiledSurface>,
    pub piece_mask: Option<LayerMask>,
    pub base_selection: SelectionMask,
    pub outline_selection: SelectionMask,
    pub offset_x: i32,
    pub offset_y: i32,
    pub start_bbox: Option<PixelRect>,
    pub start_revision: u64,
    pub start_dirty: bool,
    pub last_bounds: Option<PixelRect>,
    /// When `true`, `place_at` only records the offset and the pixels/mask are materialized once
    /// on `select.drop`, letting the UI render a GPU quad preview during the drag.
    pub deferred: bool,
    /// Optional parametric vector source preserved for live toolbar edits while floating
    /// (populated when Shape, Grid, or Pen auto-floats onto a Raster layer).
    pub source_vector: Option<Box<crate::shapes::VectorLayerData>>,
    /// Monotonic revision incremented when `piece_surface` is regenerated live so GPU preview caches rebuild.
    pub piece_rev: u64,
}

/// Live selection-outline drag session (without moving pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveSelectionMove {
    pub doc_id: u64,
    pub start_selection: SelectionMask,
    pub start_bbox: Option<PixelRect>,
    pub start_revision: u64,
    pub start_dirty: bool,
    pub total_dx: f64,
    pub total_dy: f64,
    pub last_ix: i32,
    pub last_iy: i32,
    /// When `true`, `outlineMoveStep` only records the delta and `outlineMoveEnd` applies
    /// `SelectionMask::translated` once, keeping GPU marching ants offset-only during drags.
    pub deferred: bool,
}

fn invalid(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: cmd.to_string(), message: msg.into() }
}

fn no_doc() -> EngineError {
    EngineError::Failed("no active document".to_string())
}

pub(crate) fn composite_surface_over(base: &TiledSurface, piece: &TiledSurface) -> TiledSurface {
    if piece.is_empty() {
        return base.clone();
    }
    if base.is_empty() {
        return piece.clone();
    }
    let mut out = base.clone();
    for (&(tx, ty), p_tile) in piece.tiles() {
        let dst_tile = out.tile_mut(tx, ty);
        for ly in 0..TILE_SIZE {
            for lx in 0..TILE_SIZE {
                let off = (ly * TILE_SIZE + lx) * 4;
                let src = [p_tile[off], p_tile[off + 1], p_tile[off + 2], p_tile[off + 3]];
                if src[3] == 0 {
                    continue;
                }
                let dst = [dst_tile[off], dst_tile[off + 1], dst_tile[off + 2], dst_tile[off + 3]];
                let mixed = composite_u8(BlendMode::Normal, dst, src, 1.0, lx as u32, ly as u32);
                dst_tile[off..off + 4].copy_from_slice(&mixed);
            }
        }
    }
    out
}

fn composite_mask_over(base: &LayerMask, piece: &LayerMask) -> LayerMask {
    if piece.tiles.is_empty() {
        return base.clone();
    }
    let mut out = base.clone();
    for (&(tx, ty), p_tile) in &piece.tiles {
        let dst_tile = out.tile_mut(tx, ty);
        for i in 0..p_tile.len() {
            let a = p_tile[i];
            if a > 0 {
                dst_tile[i] = dst_tile[i].max(a);
            }
        }
    }
    out
}

fn split_raster_by_selection(
    surf: &TiledSurface,
    sel: &SelectionMask,
    bounds: PixelRect,
    copy: bool,
) -> Result<(TiledSurface, TiledSurface, SelectionMask)> {
    let mut rest = surf.clone();
    let mut piece = TiledSurface::empty();

    for wy in bounds.y0..bounds.y1 {
        for wx in bounds.x0..bounds.x1 {
            let sa = sel.byte_at(wx, wy);
            if sa == 0 {
                continue;
            }
            let px = surf.read_pixel(wx, wy);
            if px[3] == 0 {
                continue;
            }
            let piece_a = ((u16::from(px[3]) * u16::from(sa) + 127) / 255) as u8;
            if piece_a == 0 {
                continue;
            }
            piece.write_pixel(wx, wy, [px[0], px[1], px[2], piece_a]);
            if !copy {
                let rest_a = px[3].saturating_sub(piece_a);
                let next_px = if rest_a == 0 { [0, 0, 0, 0] } else { [px[0], px[1], px[2], rest_a] };
                rest.write_pixel(wx, wy, next_px);
            }
        }
    }
    if piece.is_empty() {
        return Err(EngineError::Failed("selected area is empty".to_string()));
    }
    let outline = selection_from_surface(&piece);
    Ok((rest, piece, outline))
}

/// Builds a sparse selection mask from a piece surface's alpha channel.
///
/// Equivalent to [`SelectionMask::from_coverage`] over the canvas, but only allocates the tiles
/// that actually contain floating pixels (no full `width * height` `f32` buffer).
pub(crate) fn selection_from_surface(piece: &TiledSurface) -> SelectionMask {
    let side = TILE_SIZE as i32;
    let mut tiles = BTreeMap::new();
    let mut tight = PixelRect::EMPTY;
    for (&(tx, ty), tile) in piece.tiles() {
        let mut buf = vec![0u8; TILE_SIZE * TILE_SIZE];
        let mut any = false;
        let (mut lx0, mut ly0, mut lx1, mut ly1) = (TILE_SIZE, TILE_SIZE, 0usize, 0usize);
        for ly in 0..TILE_SIZE {
            for lx in 0..TILE_SIZE {
                let a = tile[(ly * TILE_SIZE + lx) * 4 + 3];
                if a == 0 {
                    continue;
                }
                buf[ly * TILE_SIZE + lx] = a;
                any = true;
                lx0 = lx0.min(lx);
                ly0 = ly0.min(ly);
                lx1 = lx1.max(lx);
                ly1 = ly1.max(ly);
            }
        }
        if !any {
            continue;
        }
        tiles.insert((tx, ty), std::sync::Arc::new(buf));
        let left = tx * side;
        let top = ty * side;
        tight = tight.union(&PixelRect::new(
            left + lx0 as i32,
            top + ly0 as i32,
            left + lx1 as i32 + 1,
            top + ly1 as i32 + 1,
        ));
    }
    SelectionMask { tiles, bounds: (!tight.is_empty()).then_some(tight), ..Default::default() }
}

fn split_mask_by_selection(
    mask: &LayerMask,
    sel: &SelectionMask,
    bounds: PixelRect,
    copy: bool,
) -> (LayerMask, LayerMask) {
    let mut rest = mask.clone();
    let mut piece = LayerMask { tiles: BTreeMap::new(), default_value: 0, ..mask.clone() };
    for wy in bounds.y0..bounds.y1 {
        for wx in bounds.x0..bounds.x1 {
            let sa = sel.byte_at(wx, wy);
            if sa == 0 {
                continue;
            }
            let mv = mask.raw_byte_at(wx, wy);
            let pv = ((u16::from(mv) * u16::from(sa) + 127) / 255) as u8;
            if pv > 0 {
                piece.write_raw_byte(wx, wy, pv);
            }
            if !copy {
                rest.write_raw_byte(wx, wy, mv.saturating_sub(pv));
            }
        }
    }
    (rest, piece)
}

impl FloatingSelection {
    /// Returns `true` when this float originated from an inserted object (Shape, Grid, Paste)
    /// rather than a selection cut/copied from existing layer pixels.
    #[must_use]
    pub fn is_inserted_piece(&self) -> bool {
        self.base_selection.is_empty()
    }

    pub fn begin_from_doc(doc: &PainterDocument, layer_id: u64, copy: bool) -> Result<Self> {
        let sel = doc
            .selection
            .as_ref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| EngineError::Failed("no active selection".to_string()))?;
        let layer = doc.layer(layer_id).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
        if !layer.visible {
            return Err(EngineError::Failed(format!("layer `{}` is hidden", layer.name)));
        }
        let sel_bounds = sel.bounds().unwrap_or_else(|| PixelRect::from_size(doc.size));
        let mask_only = doc.edit_target == LayerEditTarget::Mask && layer.mask.is_some();

        if mask_only {
            let mask = layer.mask.as_ref().ok_or_else(|| EngineError::Failed("layer has no mask".to_string()))?;
            let domain = sel_bounds.intersect(&PixelRect::from_size(doc.size));
            let (rest_mask, piece_mask) = split_mask_by_selection(mask, sel, domain, copy);
            return Ok(Self {
                doc_id: doc.id,
                layer_id,
                mask_only: true,
                original_surface: None,
                original_mask: Some(mask.clone()),
                rest_surface: None,
                rest_mask: Some(rest_mask),
                piece_surface: None,
                piece_mask: Some(piece_mask),
                base_selection: sel.clone(),
                outline_selection: sel.clone(),
                offset_x: 0,
                offset_y: 0,
                start_bbox: sel.bounds(),
                start_revision: doc.revision,
                start_dirty: doc.dirty,
                last_bounds: sel.bounds(),
                deferred: false,
                source_vector: None,
                piece_rev: 0,
            });
        }

        let LayerKind::Raster(surf) = &layer.kind else {
            return Err(EngineError::Failed(format!(
                "layer `{}` ({}) cannot float selected pixels",
                layer.name,
                layer.kind.kind_name()
            )));
        };
        let content_b = surf.content_bounds().unwrap_or(PixelRect::EMPTY);
        let domain = sel_bounds.intersect(&content_b);
        if domain.is_empty() {
            return Err(EngineError::Failed("selected area is empty".to_string()));
        }
        let (rest_surf, piece_surf, outline) = split_raster_by_selection(surf, sel, domain, copy)?;
        let start_bbox = outline.bounds().or(sel.bounds());
        Ok(Self {
            doc_id: doc.id,
            layer_id,
            mask_only: false,
            original_surface: Some(surf.clone()),
            original_mask: None,
            rest_surface: Some(rest_surf),
            rest_mask: None,
            piece_surface: Some(piece_surf),
            piece_mask: None,
            base_selection: sel.clone(),
            outline_selection: outline,
            offset_x: 0,
            offset_y: 0,
            start_bbox,
            start_revision: doc.revision,
            start_dirty: doc.dirty,
            last_bounds: start_bbox,
            deferred: false,
            source_vector: None,
            piece_rev: 0,
        })
    }

    pub fn from_inserted_vector(
        doc: &mut PainterDocument,
        layer_id: u64,
        source: crate::shapes::VectorLayerData,
    ) -> Result<(Self, Option<PixelRect>)> {
        let piece = source.cache.clone();
        let (mut float, dirty) = Self::from_inserted_piece(doc, layer_id, piece)?;
        float.source_vector = Some(Box::new(source));
        Ok((float, dirty))
    }

    pub fn from_inserted_piece(
        doc: &mut PainterDocument,
        layer_id: u64,
        piece: TiledSurface,
    ) -> Result<(Self, Option<PixelRect>)> {
        let canvas = PixelRect::from_size(doc.size);
        let start_revision = doc.revision;
        let start_dirty = doc.dirty;
        let original = {
            let layer = doc.layer(layer_id).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
            if layer.locked {
                return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
            }
            let LayerKind::Raster(surf) = &layer.kind else {
                return Err(EngineError::Failed(format!("layer `{}` is not a raster layer", layer.name)));
            };
            surf.clone()
        };
        let outline = selection_from_surface(&piece);
        let start_bbox = outline.bounds();
        let merged = composite_surface_over(&original, &piece);
        if let Some(layer) = doc.layer_mut(layer_id) {
            layer.kind = LayerKind::Raster(merged);
        }
        doc.selection = (!outline.is_empty()).then_some(outline.clone());
        doc.touch();
        let dirty = start_bbox.map(|b| b.inflate(2).intersect(&canvas)).filter(|r| !r.is_empty());
        let float = Self {
            doc_id: doc.id,
            layer_id,
            mask_only: false,
            original_surface: Some(original.clone()),
            original_mask: None,
            rest_surface: Some(original),
            rest_mask: None,
            piece_surface: Some(piece),
            piece_mask: None,
            base_selection: SelectionMask::default(),
            outline_selection: outline,
            offset_x: 0,
            offset_y: 0,
            start_bbox,
            start_revision,
            start_dirty,
            last_bounds: start_bbox,
            deferred: false,
            source_vector: None,
            piece_rev: 0,
        };
        Ok((float, dirty))
    }

    pub fn place_at(&mut self, doc: &mut PainterDocument, dx: i32, dy: i32) -> Result<Option<PixelRect>> {
        let canvas = PixelRect::from_size(doc.size);
        if self.deferred {
            // Deferred drag: record the offset only; pixels/mask are materialized on drop.
            self.offset_x = dx;
            self.offset_y = dy;
            let next_bounds = self.start_bbox.map(|b| b.translate(dx, dy));
            let dirty = match (self.last_bounds, next_bounds) {
                (Some(a), Some(b)) => Some(a.union(&b).inflate(2).intersect(&canvas)),
                _ => None,
            };
            self.last_bounds = next_bounds;
            doc.touch_selection();
            return Ok(dirty);
        }
        {
            let layer = doc.layer_mut(self.layer_id).ok_or_else(|| EngineError::Failed("layer missing".to_string()))?;
            if self.mask_only {
                if let (Some(rest), Some(piece)) = (self.rest_mask.as_ref(), self.piece_mask.as_ref()) {
                    let shifted = piece.translated(dx, dy);
                    layer.mask = Some(composite_mask_over(rest, &shifted));
                }
            } else if let (Some(rest), Some(piece)) = (self.rest_surface.as_ref(), self.piece_surface.as_ref()) {
                let shifted = piece.translated(dx, dy, None);
                layer.kind = LayerKind::Raster(composite_surface_over(rest, &shifted));
            }
        }
        let moved_sel = self.outline_selection.translated(dx, dy, doc.size);
        doc.selection = (!moved_sel.is_empty()).then_some(moved_sel);
        self.offset_x = dx;
        self.offset_y = dy;
        let next_bounds = self.start_bbox.map(|b| b.translate(dx, dy));
        let dirty = match (self.last_bounds, next_bounds) {
            (Some(a), Some(b)) => Some(a.union(&b).inflate(2).intersect(&canvas)),
            _ => None,
        };
        self.last_bounds = next_bounds;
        doc.touch();
        Ok(dirty)
    }

    /// Applies the deferred drag once: composites the offset piece into the layer and moves the mask.
    pub fn materialize(&self, doc: &mut PainterDocument) -> Result<()> {
        {
            let layer = doc.layer_mut(self.layer_id).ok_or_else(|| EngineError::Failed("layer missing".to_string()))?;
            if self.mask_only {
                if let (Some(rest), Some(piece)) = (self.rest_mask.as_ref(), self.piece_mask.as_ref()) {
                    let shifted = piece.translated(self.offset_x, self.offset_y);
                    layer.mask = Some(composite_mask_over(rest, &shifted));
                }
            } else if let (Some(rest), Some(piece)) = (self.rest_surface.as_ref(), self.piece_surface.as_ref()) {
                let shifted = piece.translated(self.offset_x, self.offset_y, None);
                layer.kind = LayerKind::Raster(composite_surface_over(rest, &shifted));
            }
        }
        let moved = self.outline_selection.translated(self.offset_x, self.offset_y, doc.size);
        doc.selection = (!moved.is_empty()).then_some(moved);
        Ok(())
    }

    fn rollback(&self, doc: &mut PainterDocument) {
        if let Some(layer) = doc.layer_mut(self.layer_id) {
            if self.mask_only {
                layer.mask.clone_from(&self.original_mask);
            } else if let Some(original) = &self.original_surface {
                layer.kind = LayerKind::Raster(original.clone());
            }
        }
        doc.selection = (!self.base_selection.is_empty()).then(|| self.base_selection.clone());
        doc.revision = self.start_revision;
        doc.dirty = self.start_dirty;
    }
}

/// Returns `true` when Move should float selected pixels rather than move the whole layer.
pub fn should_float_selected_pixels(doc: &PainterDocument, layer: &LayerNode) -> bool {
    if doc.selection.as_ref().is_none_or(SelectionMask::is_empty) || layer.locked || !layer.visible {
        return false;
    }
    if doc.edit_target == LayerEditTarget::Mask {
        return layer.mask.is_some();
    }
    matches!(layer.kind, LayerKind::Raster(_))
}

/// Drops any active floating piece cleanly onto its layer (clearing `active_float`).
/// If the active float was deferred (GPU-only preview), materializes it first so pixels are never lost.
pub fn drop_active_float_quietly(session: &mut Session) {
    let taken = session.slot_mut::<PainterState>().ok().and_then(|ws| ws.active_float.take());
    if let Some(fl) = taken
        && fl.deferred
        && let Ok(slot) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = slot.active_doc_mut().filter(|d| d.id == fl.doc_id)
    {
        let _ = fl.materialize(doc);
    }
}

pub(crate) fn commit_active_float(session: &mut Session) -> Result<()> {
    let float_doc = session.slot::<PainterState>()?.active_float.as_ref().map(|float| float.doc_id);
    if float_doc.is_some() && float_doc == session.slot::<PainterDocumentSlot>()?.active_id {
        session.execute(photon_painter_engine_core::CommandInvocation::new("painter.select.drop", json!({})))?;
    }
    Ok(())
}

pub fn handle_select_float(session: &mut Session, args: &Value) -> Result<Value> {
    let dx = args.get("dx").and_then(Value::as_f64).unwrap_or(0.0);
    let dy = args.get("dy").and_then(Value::as_f64).unwrap_or(0.0);
    let copy = args.get("copy").and_then(Value::as_bool).unwrap_or(false);
    let absolute = args.get("absolute").and_then(Value::as_bool).unwrap_or(false);
    let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(false);
    let allow_snap = match args.get("snap") {
        Some(v) => v.as_bool().ok_or_else(|| EngineError::InvalidParams {
            command: "painter.select.float".into(),
            message: "`snap` must be a boolean".into(),
        })?,
        None => true,
    };

    let snap_mode = if allow_snap { SnapMode::from_session(session) } else { SnapMode::default() };
    let existing_float = session.slot_mut::<PainterState>()?.active_float.take();

    let (mut float_st, dirty, doc_id, rev, smart_guides) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(no_doc)?;
        let layer_id = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;

        let mut fl = match existing_float {
            Some(cur) if cur.doc_id == doc.id && cur.layer_id == layer_id && !copy => cur,
            Some(cur) => {
                if cur.deferred && cur.doc_id == doc.id {
                    let _ = cur.materialize(doc);
                }
                FloatingSelection::begin_from_doc(doc, layer_id, copy)?
            }
            None => FloatingSelection::begin_from_doc(doc, layer_id, copy)?,
        };
        // Mask floats render through the CPU mask path, so only raster pieces can defer.
        fl.deferred = preview && !fl.mask_only;

        let mut target_dx = if absolute { dx } else { f64::from(fl.offset_x) + dx };
        let mut target_dy = if absolute { dy } else { f64::from(fl.offset_y) + dy };
        let mut smart_guides = Vec::new();
        // Selected pixels snap to user guides, not to other layers' Smart Guides targets.
        let float_snap = SnapMode {
            user_guides: snap_mode.user_guides,
            smart_guides: false,
            grid_cols_rows: snap_mode.grid_cols_rows,
        };
        if float_snap.any()
            && let Some(bbox) = fl.start_bbox
        {
            let snapped = snap_doc_bounds(doc, &[layer_id], rect_bounds(bbox), (target_dx, target_dy), float_snap);
            target_dx = snapped.dx;
            target_dy = snapped.dy;
            smart_guides = snapped.guides;
        }
        let ix = target_dx.round() as i32;
        let iy = target_dy.round() as i32;
        let dirty = fl.place_at(doc, ix, iy)?;
        (fl, dirty, doc.id, doc.revision, smart_guides)
    };

    let out = json!({
        "layer_id": float_st.layer_id,
        "dx": float_st.offset_x,
        "dy": float_st.offset_y,
        "smart_guides": guides_json(&smart_guides),
    });
    let ws = session.slot_mut::<PainterState>()?;
    ws.last_dirty_doc_id = doc_id;
    ws.last_dirty_revision = rev;
    ws.last_dirty_rect = dirty;
    ws.active_smart_guides = smart_guides;
    if float_st.last_bounds.is_none() {
        float_st.last_bounds = float_st.start_bbox;
    }
    ws.active_float = Some(float_st);
    Ok(out)
}

/// Applies a live style/geometry edit to the active floating selection's `source_vector`,
/// re-rasterizing its piece, updating bounds/outline, and re-compositing if materialized.
/// Returns `Ok(true)` if a floating vector object was updated.
pub(crate) fn apply_source_vector_edit(
    session: &mut Session,
    edit: impl FnOnce(&mut crate::shapes::VectorLayerData, PixelRect) -> bool,
) -> Result<bool> {
    let active_doc_id = session.slot::<PainterDocumentSlot>()?.active_id;
    let has_source = session
        .slot::<PainterState>()?
        .active_float
        .as_ref()
        .is_some_and(|fl| Some(fl.doc_id) == active_doc_id && fl.source_vector.is_some());
    if !has_source {
        return Ok(false);
    }
    let Some(mut fl) = session.slot_mut::<PainterState>()?.active_float.take() else {
        return Ok(false);
    };
    let mut dirty_info: Option<(u64, u64, Option<PixelRect>)> = None;
    let mut changed = false;
    {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        if let Some(doc) = slot.active_doc_mut().filter(|d| d.id == fl.doc_id) {
            let canvas = PixelRect::from_size(doc.size);
            if let Some(ref mut vec_data) = fl.source_vector
                && edit(vec_data, canvas)
            {
                changed = true;
                let prev_bounds = fl.last_bounds;
                vec_data.rebuild_cache(canvas);
                let new_piece = vec_data.cache.clone();
                let new_outline = selection_from_surface(&new_piece);
                let new_start_bbox = new_outline.bounds();
                fl.outline_selection = new_outline;
                fl.start_bbox = new_start_bbox;
                fl.last_bounds = new_start_bbox.map(|b| b.translate(fl.offset_x, fl.offset_y));
                fl.piece_surface = Some(new_piece);
                fl.piece_rev = fl.piece_rev.saturating_add(1);
                if !fl.deferred
                    && let Some(rest) = fl.rest_surface.as_ref()
                    && let Some(piece) = fl.piece_surface.as_ref()
                {
                    let shifted = piece.translated(fl.offset_x, fl.offset_y, None);
                    if let Some(layer) = doc.layer_mut(fl.layer_id) {
                        layer.kind = LayerKind::Raster(composite_surface_over(rest, &shifted));
                    }
                    let moved_sel = fl.outline_selection.translated(fl.offset_x, fl.offset_y, doc.size);
                    doc.selection = (!moved_sel.is_empty()).then_some(moved_sel);
                }
                let dirty = match (prev_bounds, fl.last_bounds) {
                    (Some(a), Some(b)) => Some(a.union(&b).inflate(2).intersect(&canvas)),
                    (a, b) => a.or(b).map(|r| r.inflate(2).intersect(&canvas)),
                };
                doc.touch();
                dirty_info = Some((doc.id, doc.revision, dirty));
            }
        }
    }
    let ws = session.slot_mut::<PainterState>()?;
    ws.active_float = Some(fl);
    if let Some((doc_id, rev, dirty)) = dirty_info {
        ws.record_dirty(doc_id, rev, dirty);
    }
    Ok(changed)
}

/// Deletes the active floating selection instead of punching a hole through the layer below.
/// - Inserted pieces (Shape, Grid, Pen, Paste) restore the untouched layer underneath.
/// - Cut/copied selections discard the floating piece while preserving `rest_surface`/`rest_mask`.
pub(crate) fn delete_active_float(session: &mut Session) -> Result<Option<Value>> {
    let active_doc_id = session.slot::<PainterDocumentSlot>()?.active_id;
    let matches_doc =
        session.slot::<PainterState>()?.active_float.as_ref().is_some_and(|fl| Some(fl.doc_id) == active_doc_id);
    if !matches_doc {
        return Ok(None);
    }
    let ws = session.slot_mut::<PainterState>()?;
    ws.active_smart_guides.clear();
    let Some(fl) = ws.active_float.take() else {
        return Ok(None);
    };
    let (doc_id, dirty, revision) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot
            .active_doc_mut()
            .filter(|d| d.id == fl.doc_id)
            .ok_or_else(|| EngineError::Failed("floating selection document closed".to_string()))?;
        let canvas = PixelRect::from_size(doc.size);
        let dirty = match (fl.start_bbox, fl.last_bounds) {
            (Some(a), Some(b)) => a.union(&b).inflate(2).intersect(&canvas),
            (Some(a), None) | (None, Some(a)) => a.inflate(2).intersect(&canvas),
            (None, None) => canvas,
        };
        if fl.base_selection.is_empty() {
            // Inserted piece (Shape, Grid, Pen, Paste): restore the untouched layer beneath.
            if let Some(layer) = doc.layer_mut(fl.layer_id)
                && let Some(orig) = fl.original_surface
            {
                layer.kind = LayerKind::Raster(orig);
            }
        } else if let Some(layer) = doc.layer_mut(fl.layer_id) {
            // Cut/copied float: drop the floating piece and keep the remaining layer pixels/mask.
            if fl.mask_only {
                if let Some(rest) = fl.rest_mask {
                    layer.mask = Some(rest);
                }
            } else if let Some(rest) = fl.rest_surface {
                layer.kind = LayerKind::Raster(rest);
            }
        }
        doc.set_selection(None, false);
        doc.touch();
        (doc.id, dirty, doc.revision)
    };
    let ws = session.slot_mut::<PainterState>()?;
    ws.record_dirty(doc_id, revision, (!dirty.is_empty()).then_some(dirty));
    Ok(Some(json!({ "cleared": true, "deleted_float": true })))
}

pub fn handle_select_drop(session: &mut Session, _args: &Value) -> Result<Value> {
    let ws = session.slot_mut::<PainterState>()?;
    ws.active_smart_guides.clear();
    let Some(fl) = ws.active_float.take() else {
        return Ok(json!({ "dropped": false }));
    };
    if fl.deferred {
        let (doc_id, revision, dirty) = {
            let slot = session.slot_mut::<PainterDocumentSlot>()?;
            let doc = slot
                .documents
                .iter_mut()
                .find(|d| d.id == fl.doc_id)
                .ok_or_else(|| EngineError::Failed("floating selection document closed".to_string()))?;
            fl.materialize(doc)?;
            let canvas = PixelRect::from_size(doc.size);
            let dirty = match (fl.start_bbox, fl.last_bounds) {
                (Some(a), Some(b)) => Some(a.union(&b).inflate(2).intersect(&canvas)),
                _ => None,
            };
            doc.touch();
            (doc.id, doc.revision, dirty)
        };
        let ws = session.slot_mut::<PainterState>()?;
        ws.last_dirty_doc_id = doc_id;
        ws.last_dirty_revision = revision;
        ws.last_dirty_rect = dirty;
    }
    Ok(json!({
        "dropped": true,
        "layer_id": fl.layer_id,
        "dx": fl.offset_x,
        "dy": fl.offset_y,
    }))
}

pub fn handle_select_float_cancel(session: &mut Session, _args: &Value) -> Result<Value> {
    let ws = session.slot_mut::<PainterState>()?;
    ws.active_smart_guides.clear();
    let Some(fl) = ws.active_float.take() else {
        return Ok(json!({ "cancelled": false }));
    };
    if let Ok(slot) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = slot.documents.iter_mut().find(|d| d.id == fl.doc_id)
    {
        fl.rollback(doc);
        return Ok(json!({ "cancelled": true }));
    }
    Ok(json!({ "cancelled": false }))
}

pub fn handle_select_translate(session: &mut Session, args: &Value) -> Result<Value> {
    let dx = args.get("dx").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
    let dy = args.get("dy").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
    drop_active_float_quietly(session);
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(no_doc)?;
    let Some(sel) = doc.selection.as_ref().filter(|s| !s.is_empty()) else {
        return Err(EngineError::Failed("no active selection".to_string()));
    };
    let next = sel.translated(dx, dy, doc.size);
    doc.selection = (!next.is_empty()).then_some(next);
    doc.touch_selection();
    Ok(json!({ "dx": dx, "dy": dy, "active": doc.selection.is_some() }))
}

pub fn handle_select_outline_move_begin(session: &mut Session, args: &Value) -> Result<Value> {
    let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(false);
    let _ = handle_select_outline_move_cancel(session, &json!({}));
    let mv = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(no_doc)?;
        let sel = doc
            .selection
            .as_ref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| EngineError::Failed("no active selection".to_string()))?;
        ActiveSelectionMove {
            doc_id: doc.id,
            start_selection: sel.clone(),
            start_bbox: sel.bounds(),
            start_revision: doc.revision,
            start_dirty: doc.dirty,
            total_dx: 0.0,
            total_dy: 0.0,
            last_ix: 0,
            last_iy: 0,
            deferred: false,
        }
    };
    let ws = session.slot_mut::<PainterState>()?;
    // Quick Mask renders its own rubylith overlay, so keep the CPU path live there.
    let deferred = preview && !ws.quick_mask;
    ws.active_selection_move = Some(ActiveSelectionMove { deferred, ..mv });
    Ok(json!({ "started": true, "deferred": deferred }))
}

pub fn handle_select_outline_move_step(session: &mut Session, args: &Value) -> Result<Value> {
    let dx = args.get("dx").and_then(Value::as_f64).unwrap_or(0.0);
    let dy = args.get("dy").and_then(Value::as_f64).unwrap_or(0.0);
    let absolute = args.get("absolute").and_then(Value::as_bool).unwrap_or(false);
    let (snap_active, mut mv) = {
        let ws = session.slot_mut::<PainterState>()?;
        let snap_active = ws.snap_enabled && ws.show_guides;
        let mv = ws
            .active_selection_move
            .take()
            .ok_or_else(|| invalid("painter.select.outlineMoveStep", "no active selection outline drag"))?;
        (snap_active, mv)
    };
    if absolute {
        mv.total_dx = dx;
        mv.total_dy = dy;
    } else {
        mv.total_dx += dx;
        mv.total_dy += dy;
    }
    let mut eff_dx = mv.total_dx;
    let mut eff_dy = mv.total_dy;
    let res = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot
            .active_doc_mut()
            .filter(|d| d.id == mv.doc_id)
            .ok_or_else(|| EngineError::Failed("selection move document closed".to_string()))?;
        if snap_active
            && !doc.guides.is_empty()
            && let Some(bbox) = mv.start_bbox
        {
            (eff_dx, eff_dy) = snap_bbox_delta_to_guides(bbox, eff_dx, eff_dy, &doc.guides, DEFAULT_SNAP_THRESHOLD_PX);
        }
        let ix = eff_dx.round() as i32;
        let iy = eff_dy.round() as i32;
        if ix != mv.last_ix || iy != mv.last_iy {
            if !mv.deferred {
                let next = mv.start_selection.translated(ix, iy, doc.size);
                doc.selection = (!next.is_empty()).then_some(next);
                doc.touch_selection();
            }
            mv.last_ix = ix;
            mv.last_iy = iy;
        }
        Ok(())
    };
    let ix = mv.last_ix;
    let iy = mv.last_iy;
    session.slot_mut::<PainterState>()?.active_selection_move = Some(mv);
    res?;
    Ok(json!({ "dx": ix, "dy": iy }))
}

pub fn handle_select_outline_move_end(session: &mut Session, _args: &Value) -> Result<Value> {
    let mv = session
        .slot_mut::<PainterState>()?
        .active_selection_move
        .take()
        .ok_or_else(|| EngineError::Failed("no active selection outline drag".to_string()))?;
    if mv.deferred && (mv.last_ix != 0 || mv.last_iy != 0) {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot
            .active_doc_mut()
            .filter(|d| d.id == mv.doc_id)
            .ok_or_else(|| EngineError::Failed("selection move document closed".to_string()))?;
        let next = mv.start_selection.translated(mv.last_ix, mv.last_iy, doc.size);
        doc.selection = (!next.is_empty()).then_some(next);
        doc.touch_selection();
    }
    Ok(json!({ "dx": mv.last_ix, "dy": mv.last_iy }))
}

pub fn handle_select_outline_move_cancel(session: &mut Session, _args: &Value) -> Result<Value> {
    let Some(mv) = session.slot_mut::<PainterState>()?.active_selection_move.take() else {
        return Ok(json!({ "cancelled": false }));
    };
    if let Ok(slot) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = slot.active_doc_mut().filter(|d| d.id == mv.doc_id)
    {
        doc.selection = (!mv.start_selection.is_empty()).then_some(mv.start_selection);
        doc.revision = mv.start_revision;
        doc.dirty = mv.start_dirty;
        return Ok(json!({ "cancelled": true }));
    }
    Ok(json!({ "cancelled": false }))
}
