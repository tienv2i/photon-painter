//! Authoritative Tier 1 Document Runtime Store & Zero-Copy Render Snapshot (`0% GUI`).
//!
//! Owns all document pixel buffers, unbounded `TiledSurface`s, `VectorShapeItem` layers,
//! `SelectionMask`s, `HistoryTransaction` Undo/Redo stacks, and interactive pointer sessions
//! inside `PainterCore`, publishing `Arc`-shared `RenderStoreSnapshot`s to any attached shell.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use painter_protocol::{
    AppState, BackgroundMode, BitDepth, BlendMode, BrushStyleConfig, ColorModel, ColorProfile,
    CoreAlignEdge, CoreBooleanPathOp, CoreChannelTarget, CoreDistributeMode, CoreEditFillKind,
    CoreFilterTarget, CoreStrokePosition, CoreTextAlign, CoreTransformMode, DocumentTab,
    DocumentTransformOp, FilterSpec, GradientParams, GradientStop, LayerItem, LayerNodeKind,
    LayerStyleConfig, LiquifyOpKind, LiquifyStrokeSpec, MeasurementUnit, PointerButton,
    ResampleFilter, RetouchBlurMode, RetouchDodgeMode, RetouchOpKind, RetouchToneRange, ShapeKind,
    StrokePoint, ToolId, VectorGradientSpec, VectorPathNode,
};

use crate::engine::history::{AddedLayerContent, LayerStackSnapshot};
use crate::engine::{
    AddNoiseFilter, AlignEdge, AlignmentUnit, AutoColorFilter, AutoContrastFilter,
    AutoLevelsFilter, BezierNode, BlurBrushMode, BlurBrushParams, BlurBrushSession, BooleanPathOp,
    BoxBlurFilter, BrightnessContrastFilter, BrushStrokeParams, BrushStrokeSession,
    CloneStampParams, CloneStampSession, ColorBalanceFilter, DesaturateFilter, DistributeMode,
    DodgeBurnMode, DodgeBurnParams, DodgeBurnSession, EditFillContent, EditFillParams, FillParams,
    FilterPreviewSession, FloatingTransformSession, GaussianBlurFilter, HighPassFilter,
    HistoryTransaction, HslFilter, InvertFilter, LiquifyMesh, LiquifyTool,
    MAX_HISTORY_TRANSACTIONS, MotionBlurFilter, PixelFilter, PixelPatchUndo, PixelRect,
    PosterizeFilter, QuickTransformKind, RasterizedTextBitmap, SelectionMask, SharpenFilter,
    SpotHealingParams, SpotHealingSession, StrokeColorSource, StrokeDrawMode, StrokePosition,
    StrokeSelectionParams, SurfaceBlurFilter, ThresholdFilter, TiledSurface, ToneRange,
    TransformEachParams, UndoDelta, UnsharpMaskFilter, VectorFillRule, VectorGradientFill,
    VectorLineCap, VectorLineJoin, VectorShapeItem, VectorStrokeAlign, VectorTextAlign,
    VectorTextData, apply_edit_fill_rgba, apply_filter_to_rgba_with_mask, apply_rgba_patch,
    apply_stroke_selection_rgba, apply_transform_each_raster, apply_transform_each_vector,
    boolean_vector_paths, builtin_patterns, canvas_anchor_offset, combined_vector_bounds,
    composite_layers_below_with_source, composite_stroke_pixel, composite_with_layer_effects,
    composite_with_layer_effects_in_rect, compute_align_deltas, compute_distribute_deltas,
    compute_histogram_rgba, crop_mask, crop_rgba, cut_vector_path_at_node,
    downsample_thumbnail_rgba, expand_vector_stroke, extract_rgba_patch, flood_fill_rgba,
    has_live_layer_effects, is_plain_stack, join_vector_paths, mask_to_thumbnail_rgba,
    non_transparent_bounds, offset_vector_path, push_history_transaction, quick_transform_mask,
    quick_transform_rgba, quick_transform_vector_items, render_gradient_mask, render_gradient_rgba,
    render_vector_layer_rgba_with_text, resize_canvas_mask, resize_canvas_rgba, resize_image_mask,
    resize_image_rgba, sample_color_average, scale_vector_item, solid_thumbnail_rgba,
    stroke_polyline_with_brush, transform_vector_item_with_session, translate_vector_item,
    union_alignment_bounds, warp_grid_from_quad,
};
use crate::io::{
    NativeLayerExport, OraLayerExport, OraSaveLayers, encode_png_rgba, export_raster_atomic,
    export_vector_svg_atomic, import_svg_to_vector_items, open_document_path, save_ora_atomic,
};

/// Immutable zero-copy snapshot published by `PainterCore` after every state mutation.
#[derive(Clone, Default)]
pub struct RenderStoreSnapshot {
    pub generation: u64,
    pub layer_pixels: HashMap<u64, (u32, u32, Arc<Vec<u8>>)>,
    pub layer_surfaces: HashMap<u64, Arc<TiledSurface>>,
    pub layer_revisions: HashMap<u64, u64>,
    pub vector_layers: HashMap<u64, Arc<Vec<VectorShapeItem>>>,
    pub selections_by_doc: HashMap<u64, Arc<SelectionMask>>,
    pub selection_revisions: HashMap<u64, u64>,
}

/// Thread-safe read handle shared between `PainterCore` (`painter-host`) and thin render shells.
#[derive(Clone, Default)]
pub struct RenderStoreHandle {
    inner: Arc<RwLock<RenderStoreSnapshot>>,
}

impl RenderStoreHandle {
    pub fn snapshot(&self) -> RenderStoreSnapshot {
        self.inner.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn generation(&self) -> u64 {
        self.inner.read().map(|g| g.generation).unwrap_or(0)
    }

    pub(crate) fn publish(&self, next: RenderStoreSnapshot) {
        if let Ok(mut guard) = self.inner.write() {
            *guard = next;
        }
    }
}

/// Authoritative per-document render metadata snapshot exported by `PainterCore` /
/// `CoreDocumentRuntime` so render shells can inspect composited/tile state without calling
/// `painter_core::engine::layer_effects`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreRenderSnapshot {
    pub doc_id: u64,
    pub width: u32,
    pub height: u32,
    pub background_rgba: [u8; 4],
    pub pixel_revision: u64,
    pub layer_revisions: HashMap<u64, u64>,
    pub has_live_layer_effects: bool,
    pub is_plain_stack: bool,
}

struct ChannelMaskedFilter {
    inner: Box<dyn PixelFilter>,
    channel: CoreChannelTarget,
}

impl PixelFilter for ChannelMaskedFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        self.inner.apply_rgba(src, dst, width, height, roi);
        let keep_idx = match self.channel {
            CoreChannelTarget::Rgb => return,
            CoreChannelTarget::Red => 0,
            CoreChannelTarget::Green => 1,
            CoreChannelTarget::Blue => 2,
        };
        let Some(roi) = PixelRect::from_clamped(
            roi.x0 as i32,
            roi.y0 as i32,
            roi.x1 as i32,
            roi.y1 as i32,
            width,
            height,
        ) else {
            return;
        };
        let w = width as usize;
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                for c in 0..3 {
                    if c != keep_idx {
                        dst[off + c] = src[off + c];
                    }
                }
            }
        }
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        self.inner.apply_mask(src, dst, width, height, roi);
    }

    fn supports_mask(&self) -> bool {
        self.inner.supports_mask()
    }
}

enum ActivePointerSession {
    Brush {
        doc_id: u64,
        layer_id: u64,
        eraser: bool,
        session: Box<BrushStrokeSession>,
    },
    DragGesture {
        tool: ToolId,
        start: [f32; 2],
        points: Vec<[f32; 2]>,
    },
}

/// Active per-document interactive floating transform session wrapping [`FloatingTransformSession`].
pub struct ActiveTransformSession {
    pub session: FloatingTransformSession,
    pub mode: CoreTransformMode,
    pub init_center_x: f32,
    pub init_center_y: f32,
    pub original_vector_items: Option<Vec<VectorShapeItem>>,
}

/// Active per-document interactive filter preview session wrapping [`FilterPreviewSession`].
pub struct ActiveFilterPreviewSession {
    pub session: FilterPreviewSession,
    pub target_layer_ids: Vec<u64>,
    pub width: u32,
    pub height: u32,
    pub last_spec: Option<FilterSpec>,
}

/// Active per-document interactive gradient live preview session.
pub struct ActiveGradientSession {
    pub doc_id: u64,
    pub width: u32,
    pub height: u32,
    pub roi: PixelRect,
    pub layer_id: Option<u64>,
    pub alpha_locked: bool,
    pub original_rgba: Option<Vec<u8>>,
    pub original_mask: Option<Vec<u8>>,
    pub had_selection_entry: bool,
    pub params: GradientParams,
}

/// Active per-document interactive Crop session storing validated draft crop bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveCropSession {
    pub doc_id: u64,
    pub doc_width: u32,
    pub doc_height: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub angle_deg: f32,
    pub delete_cropped_pixels: bool,
}

/// Active per-document interactive Layer Style (`fx`) live preview session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveLayerStyleSession {
    pub doc_id: u64,
    pub layer_id: u64,
    pub before_style: Option<LayerStyleConfig>,
}

pub struct CoreDocumentRuntime {
    pub handle: RenderStoreHandle,
    generation: u64,
    pub layer_pixels: HashMap<u64, (u32, u32, Arc<Vec<u8>>)>,
    pub layer_surfaces: HashMap<u64, Arc<TiledSurface>>,
    pub layer_revisions: HashMap<u64, u64>,
    pub vector_layers: HashMap<u64, Arc<Vec<VectorShapeItem>>>,
    pub selections_by_doc: HashMap<u64, Arc<SelectionMask>>,
    pub last_selections_by_doc: HashMap<u64, Arc<SelectionMask>>,
    pub selection_revisions: HashMap<u64, u64>,
    pub undo_by_doc: HashMap<u64, Vec<HistoryTransaction>>,
    pub redo_by_doc: HashMap<u64, Vec<HistoryTransaction>>,
    next_vector_item_id: u64,
    pointer_session: Option<ActivePointerSession>,
    last_clone_offset: HashMap<u64, [f32; 2]>,
    pub transform_sessions: HashMap<u64, ActiveTransformSession>,
    pub filter_preview_sessions: HashMap<u64, ActiveFilterPreviewSession>,
    pub gradient_sessions: HashMap<u64, ActiveGradientSession>,
    pub crop_sessions: HashMap<u64, ActiveCropSession>,
    pub layer_style_sessions: HashMap<u64, ActiveLayerStyleSession>,
}

impl Default for CoreDocumentRuntime {
    fn default() -> Self {
        let mut rt = Self {
            handle: RenderStoreHandle::default(),
            generation: 0,
            layer_pixels: HashMap::new(),
            layer_surfaces: HashMap::new(),
            layer_revisions: HashMap::new(),
            vector_layers: HashMap::new(),
            selections_by_doc: HashMap::new(),
            last_selections_by_doc: HashMap::new(),
            selection_revisions: HashMap::new(),
            undo_by_doc: HashMap::new(),
            redo_by_doc: HashMap::new(),
            next_vector_item_id: 1,
            pointer_session: None,
            last_clone_offset: HashMap::new(),
            transform_sessions: HashMap::new(),
            filter_preview_sessions: HashMap::new(),
            gradient_sessions: HashMap::new(),
            crop_sessions: HashMap::new(),
            layer_style_sessions: HashMap::new(),
        };
        // Seed initial default document (doc 1, Paint Layer 2, 1920x1080 transparent)
        rt.init_empty_paint_layer(2, 1920, 1080);
        rt.publish();
        rt
    }
}

impl CoreDocumentRuntime {
    pub fn publish(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.handle.publish(RenderStoreSnapshot {
            generation: self.generation,
            layer_pixels: self.layer_pixels.clone(),
            layer_surfaces: self.layer_surfaces.clone(),
            layer_revisions: self.layer_revisions.clone(),
            vector_layers: self.vector_layers.clone(),
            selections_by_doc: self.selections_by_doc.clone(),
            selection_revisions: self.selection_revisions.clone(),
        });
    }

    fn bump_layer(&mut self, layer_id: u64) {
        let e = self.layer_revisions.entry(layer_id).or_insert(0);
        *e = e.wrapping_add(1);
    }

    fn bump_selection(&mut self, doc_id: u64) {
        let e = self.selection_revisions.entry(doc_id).or_insert(0);
        *e = e.wrapping_add(1);
    }

    pub fn init_empty_paint_layer(&mut self, layer_id: u64, width: u32, height: u32) {
        let bytes = vec![0u8; (width as usize) * (height as usize) * 4];
        self.layer_pixels
            .insert(layer_id, (width, height, Arc::new(bytes)));
        self.layer_surfaces
            .insert(layer_id, Arc::new(TiledSurface::new()));
        self.bump_layer(layer_id);
    }

    pub fn set_paint_layer_pixels(
        &mut self,
        layer_id: u64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) {
        let surf = TiledSurface::from_flat_rgba(width, height, &rgba);
        self.layer_pixels
            .insert(layer_id, (width, height, Arc::new(rgba)));
        self.layer_surfaces.insert(layer_id, Arc::new(surf));
        self.bump_layer(layer_id);
    }

    pub fn init_vector_layer(
        &mut self,
        layer_id: u64,
        width: u32,
        height: u32,
        items: Vec<VectorShapeItem>,
    ) {
        let rendered =
            render_vector_layer_rgba_with_text(&items, width, height, rasterize_core_vector_text);
        self.vector_layers.insert(layer_id, Arc::new(items));
        self.layer_pixels
            .insert(layer_id, (width, height, Arc::new(rendered)));
        self.bump_layer(layer_id);
    }

    pub fn remove_document_resources(&mut self, doc: &DocumentTab) {
        for layer in &doc.layers {
            self.layer_pixels.remove(&layer.id);
            self.layer_surfaces.remove(&layer.id);
            self.layer_revisions.remove(&layer.id);
            self.vector_layers.remove(&layer.id);
        }
        self.selections_by_doc.remove(&doc.id);
        self.last_selections_by_doc.remove(&doc.id);
        self.selection_revisions.remove(&doc.id);
        self.undo_by_doc.remove(&doc.id);
        self.redo_by_doc.remove(&doc.id);
        self.last_clone_offset.remove(&doc.id);
        self.transform_sessions.remove(&doc.id);
        self.filter_preview_sessions.remove(&doc.id);
        self.gradient_sessions.remove(&doc.id);
        self.crop_sessions.remove(&doc.id);
        self.layer_style_sessions.remove(&doc.id);
    }

    fn ensure_no_active_live_session(&self, doc_id: u64, action: &str) -> Result<(), String> {
        if self.transform_sessions.contains_key(&doc_id) {
            return Err(format!(
                "Cannot {action} while a Transform session is active; commit or cancel Transform first"
            ));
        }
        if self.filter_preview_sessions.contains_key(&doc_id) {
            return Err(format!(
                "Cannot {action} while a Filter Preview session is active; commit or cancel Filter Preview first"
            ));
        }
        if self.gradient_sessions.contains_key(&doc_id) {
            return Err(format!(
                "Cannot {action} while a Gradient session is active; commit or cancel Gradient first"
            ));
        }
        if self.crop_sessions.contains_key(&doc_id) {
            return Err(format!(
                "Cannot {action} while a Crop session is active; commit or cancel Crop first"
            ));
        }
        if self.layer_style_sessions.contains_key(&doc_id) {
            return Err(format!(
                "Cannot {action} while a Layer Style Preview session is active; commit or cancel Layer Style Preview first"
            ));
        }
        Ok(())
    }

    pub fn prune_orphan_layers(&mut self, state: &AppState) {
        let mut live_layers = std::collections::HashSet::new();
        for doc in &state.documents {
            for l in &doc.layers {
                live_layers.insert(l.id);
            }
        }
        self.layer_pixels.retain(|id, _| live_layers.contains(id));
        self.layer_surfaces.retain(|id, _| live_layers.contains(id));
        self.vector_layers.retain(|id, _| live_layers.contains(id));
    }

    pub fn push_tx(&mut self, state: &mut AppState, tx: HistoryTransaction) {
        if tx.is_empty() {
            return;
        }
        let label = tx.label.clone();
        let doc_id = tx.doc_id;
        let undo = self.undo_by_doc.entry(doc_id).or_default();
        let redo = self.redo_by_doc.entry(doc_id).or_default();
        push_history_transaction(undo, redo, tx);
        state.history_entries.push(label);
        if state.history_entries.len() > MAX_HISTORY_TRANSACTIONS {
            let overflow = state.history_entries.len() - MAX_HISTORY_TRANSACTIONS;
            state.history_entries.drain(0..overflow);
        }
    }

    pub fn is_layer_effectively_locked(layers: &[LayerItem], layer: &LayerItem) -> bool {
        if layer.locked || !layer.visible {
            return true;
        }
        let mut pid = layer.parent_id;
        let mut guard = 0usize;
        while let Some(id) = pid {
            guard += 1;
            if guard > layers.len() {
                break;
            }
            if let Some(parent) = layers.iter().find(|l| l.id == id) {
                if parent.locked || !parent.visible {
                    return true;
                }
                pid = parent.parent_id;
            } else {
                break;
            }
        }
        false
    }

    fn build_fill_layer_buffers(&self, doc: &DocumentTab) -> HashMap<u64, Vec<u8>> {
        let pixel_count = (doc.width as usize) * (doc.height as usize);
        let mut fill_buffers = HashMap::new();
        for layer in &doc.layers {
            if layer.kind == LayerNodeKind::Fill
                && let Some(fill) = layer.fill_rgba
            {
                fill_buffers.insert(layer.id, fill.repeat(pixel_count));
            }
        }
        fill_buffers
    }

    fn blend_fg_over_bg_rgba(fg_rgba: &mut [u8], bg: [u8; 4]) {
        if bg[3] == 0 {
            return;
        }
        for px in fg_rgba.as_chunks_mut::<4>().0.iter_mut() {
            let src = *px;
            let sa = f32::from(src[3]) / 255.0;
            if sa <= 1e-5 {
                *px = bg;
                continue;
            }
            if sa >= 1.0 - 1e-5 {
                continue;
            }
            let da = f32::from(bg[3]) / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a <= 1e-5 {
                *px = [0, 0, 0, 0];
                continue;
            }
            for c in 0..3 {
                let sc = f32::from(src[c]) / 255.0;
                let dc = f32::from(bg[c]) / 255.0;
                let blended = (sc * sa + dc * da * (1.0 - sa)) / out_a;
                px[c] = (blended * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            px[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }

    /// Build an authoritative render metadata snapshot for `doc`.
    pub fn render_snapshot(&self, doc: &DocumentTab) -> CoreRenderSnapshot {
        use std::hash::{Hash, Hasher};

        struct Fnv1aHasher(u64);
        impl Hasher for Fnv1aHasher {
            fn finish(&self) -> u64 {
                self.0
            }
            fn write(&mut self, bytes: &[u8]) {
                for &b in bytes {
                    self.0 ^= u64::from(b);
                    self.0 = self.0.wrapping_mul(0x1000_0000_01b3);
                }
            }
        }

        let mut layer_revisions = HashMap::with_capacity(doc.layers.len());
        let mut hasher = Fnv1aHasher(0xcbf2_9ce4_8422_2325);
        doc.id.hash(&mut hasher);
        doc.width.hash(&mut hasher);
        doc.height.hash(&mut hasher);
        doc.background_rgba.hash(&mut hasher);
        doc.layers.len().hash(&mut hasher);
        for layer in &doc.layers {
            let rev = self.layer_revisions.get(&layer.id).copied().unwrap_or(0);
            layer_revisions.insert(layer.id, rev);
            layer.id.hash(&mut hasher);
            rev.hash(&mut hasher);
            layer.kind.hash(&mut hasher);
            layer.parent_id.hash(&mut hasher);
            layer.clone_source_id.hash(&mut hasher);
            layer.visible.hash(&mut hasher);
            layer.pass_through.hash(&mut hasher);
            layer.inherit_alpha.hash(&mut hasher);
            layer.opacity_pct.hash(&mut hasher);
            layer.fill_pct.hash(&mut hasher);
            layer.blend_mode.hash(&mut hasher);
            layer.fill_rgba.hash(&mut hasher);
            layer.mask_effect.hash(&mut hasher);
            layer.style.hash(&mut hasher);
        }

        CoreRenderSnapshot {
            doc_id: doc.id,
            width: doc.width,
            height: doc.height,
            background_rgba: doc.background_rgba,
            pixel_revision: hasher.finish(),
            layer_revisions,
            has_live_layer_effects: has_live_layer_effects(&doc.layers),
            is_plain_stack: is_plain_stack(&doc.layers),
        }
    }

    /// Composite the requested document region `(x, y, width, height)` into tightly-packed RGBA8
    /// (with `doc.background_rgba` composited underneath), clamped to document bounds.
    pub fn composite_doc_region_rgba(
        &self,
        doc: &DocumentTab,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Vec<u8> {
        if width == 0 || height == 0 || doc.width == 0 || doc.height == 0 {
            return Vec::new();
        }
        let x1 = x.saturating_add(width).min(doc.width);
        let y1 = y.saturating_add(height).min(doc.height);
        let Some(rect) = PixelRect::from_clamped(
            x.min(i32::MAX as u32) as i32,
            y.min(i32::MAX as u32) as i32,
            x1.min(i32::MAX as u32) as i32,
            y1.min(i32::MAX as u32) as i32,
            doc.width,
            doc.height,
        ) else {
            return Vec::new();
        };
        if rect.x0 == 0 && rect.y0 == 0 && rect.x1 == doc.width && rect.y1 == doc.height {
            return self.composite_document_rgba(doc, true);
        }
        let w = doc.width;
        let h = doc.height;
        let pixel_len = (w as usize) * (h as usize) * 4;
        let fill_buffers = self.build_fill_layer_buffers(doc);
        let mut full = vec![0u8; pixel_len];
        let applied = composite_with_layer_effects_in_rect(
            w,
            h,
            &doc.layers,
            |lid| {
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && buf.len() == pixel_len
                {
                    return Some(buf.as_slice());
                }
                fill_buffers.get(&lid).map(Vec::as_slice)
            },
            rect,
            &mut full,
        )
        .unwrap_or(rect);
        let mut patch = extract_rgba_patch(&full, w, applied);
        Self::blend_fg_over_bg_rgba(&mut patch, doc.background_rgba);
        patch
    }

    pub fn composite_document_rgba(&self, doc: &DocumentTab, include_bg: bool) -> Vec<u8> {
        let w = doc.width;
        let h = doc.height;
        let pixel_len = (w as usize) * (h as usize) * 4;
        let fill_buffers = self.build_fill_layer_buffers(doc);
        let mut fg = composite_with_layer_effects(w, h, &doc.layers, |lid| {
            if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                && buf.len() == pixel_len
            {
                return Some(buf.as_slice());
            }
            fill_buffers.get(&lid).map(Vec::as_slice)
        });
        if include_bg {
            Self::blend_fg_over_bg_rgba(&mut fg, doc.background_rgba);
        }
        fg
    }

    pub fn build_brush_params(
        state: &AppState,
        alpha_locked: bool,
        eraser: bool,
    ) -> BrushStrokeParams {
        BrushStrokeParams {
            color: state.fg_color,
            bg_color: state.bg_color,
            tip_shape: state.brush_tip_shape,
            size: f32::from(state.brush_size.max(1)),
            hardness: f32::from(state.brush_hardness.min(100)) / 100.0,
            opacity: f32::from(state.brush_opacity.min(100)) / 100.0,
            flow: f32::from(state.brush_flow.min(100)) / 100.0,
            spacing: (f32::from(state.brush_spacing_pct.clamp(1, 200)) / 100.0).clamp(0.01, 2.0),
            roundness: (f32::from(state.brush_roundness_pct.clamp(10, 100)) / 100.0)
                .clamp(0.1, 1.0),
            angle_deg: f32::from(state.brush_angle_deg),
            smoothing_mode: state.brush_smoothing_mode,
            smoothing_amount: f32::from(state.brush_smoothing_pct.min(100)) / 100.0,
            blend_mode: BlendMode::Normal,
            alpha_locked,
            eraser_mode: eraser || state.eraser_mode || state.active_tool == ToolId::Eraser,
            style: BrushStyleConfig::default(),
            custom_tip: None,
            art_ribbon: None,
        }
    }

    fn ensure_mut_layer_rgba(&mut self, layer_id: u64, width: u32, height: u32) -> &mut Vec<u8> {
        let byte_len = (width as usize) * (height as usize) * 4;
        let entry = self
            .layer_pixels
            .entry(layer_id)
            .or_insert_with(|| (width, height, Arc::new(vec![0u8; byte_len])));
        if entry.0 != width || entry.1 != height || entry.2.len() != byte_len {
            *entry = (width, height, Arc::new(vec![0u8; byte_len]));
        }
        Arc::make_mut(&mut entry.2)
    }

    fn sync_surface_rect(&mut self, layer_id: u64, canvas_w: u32, rect: PixelRect) {
        let Some((_, _, rgba)) = self.layer_pixels.get(&layer_id).cloned() else {
            return;
        };
        let surf_arc = self
            .layer_surfaces
            .entry(layer_id)
            .or_insert_with(|| Arc::new(TiledSurface::new()));
        let surf = Arc::make_mut(surf_arc);
        surf.write_canvas_rect(rect.x0, rect.y0, rect.x1, rect.y1, canvas_w, &rgba);
        self.bump_layer(layer_id);
    }

    pub fn clone_background_layer(&mut self, doc: &DocumentTab, new_layer_id: u64) {
        let rgba = doc
            .background_rgba
            .repeat((doc.width as usize) * (doc.height as usize));
        self.set_paint_layer_pixels(new_layer_id, doc.width, doc.height, rgba);
    }

    pub fn duplicate_layer_buffers(
        &mut self,
        replacements: &HashMap<u64, u64>,
        width: u32,
        height: u32,
    ) {
        for (&old_id, &new_id) in replacements {
            if let Some((w, h, px)) = self.layer_pixels.get(&old_id).cloned() {
                self.layer_pixels.insert(new_id, (w, h, px));
            } else {
                self.init_empty_paint_layer(new_id, width, height);
            }
            if let Some(surf) = self.layer_surfaces.get(&old_id).cloned() {
                self.layer_surfaces.insert(new_id, surf);
            }
            if let Some(items) = self.vector_layers.get(&old_id) {
                let mut cloned: Vec<VectorShapeItem> = (**items).clone();
                for it in &mut cloned {
                    it.id = self.next_vector_item_id;
                    self.next_vector_item_id += 1;
                }
                self.vector_layers.insert(new_id, Arc::new(cloned));
            }
            self.bump_layer(new_id);
        }
    }

    pub fn open_file_into_state(
        &mut self,
        state: &mut AppState,
        next_doc_id: &mut u64,
        next_layer_id: &mut u64,
        path_str: &str,
    ) -> Result<(), String> {
        let path = Path::new(path_str);
        if !path.is_file() {
            return Err(format!("file does not exist: {path_str}"));
        }
        // Standalone SVG opens as an editable Vector document!
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let (w, h, items) = import_svg_to_vector_items(&bytes, &mut self.next_vector_item_id)?;
            let doc_id = *next_doc_id;
            *next_doc_id += 1;
            let vec_lid = *next_layer_id;
            *next_layer_id += 1;
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("SVG")
                .to_owned();
            let layer =
                LayerItem::new_of_kind(vec_lid, LayerNodeKind::Vector, "Vector Layer 1", None);
            self.init_vector_layer(vec_lid, w, h, items);
            let doc = DocumentTab {
                id: doc_id,
                title: title.clone(),
                file_path: None,
                import_path: Some(path.to_string_lossy().into_owned()),
                width: w,
                height: h,
                dpi: 72,
                unit: MeasurementUnit::Pixels,
                color_model: ColorModel::Rgba,
                bit_depth: BitDepth::UInt8,
                color_profile: ColorProfile::Srgb,
                background_mode: BackgroundMode::AsCanvasColor,
                background_rgba: [0, 0, 0, 0],
                zoom_pct: 100,
                dirty: false,
                layers: vec![layer],
                active_layer_id: vec_lid,
                selected_layer_ids: std::collections::BTreeSet::new(),
                guides: Vec::new(),
            };
            state.documents.push(doc);
            state.active_doc_id = Some(doc_id);
            state
                .history_entries
                .push(format!("Open SVG: {title} ({w}×{h})"));
            return Ok(());
        }

        let loaded = open_document_path(path)?;
        let doc_id = *next_doc_id;
        *next_doc_id += 1;
        let mut assigned_layers = Vec::with_capacity(loaded.layers.len().max(1));
        let mut id_map = HashMap::new();

        for l in &loaded.layers {
            let new_lid = *next_layer_id;
            *next_layer_id += 1;
            let mut meta = if let Some(mut existing) = l.metadata.clone() {
                if existing.id != 0 {
                    id_map.insert(existing.id, new_lid);
                }
                existing.id = new_lid;
                existing
            } else {
                let kind = if l.is_vector {
                    LayerNodeKind::Vector
                } else {
                    LayerNodeKind::Paint
                };
                let mut item = LayerItem::new_of_kind(new_lid, kind, l.name.clone(), None);
                item.visible = l.visible;
                item.opacity_pct = l.opacity_pct;
                item.blend_mode = l.blend_mode;
                item
            };
            meta.id = new_lid;
            if meta.kind == LayerNodeKind::Vector {
                let mut parsed: Vec<VectorShapeItem> = l
                    .vector_json
                    .as_deref()
                    .and_then(|j| serde_json::from_str(j).ok())
                    .unwrap_or_default();
                for it in &mut parsed {
                    if it.is_text() {
                        it.sync_text_nodes();
                    }
                    self.next_vector_item_id = self.next_vector_item_id.max(it.id + 1);
                }
                self.init_vector_layer(new_lid, loaded.width, loaded.height, parsed);
            } else if !l.rgba8.is_empty() {
                self.layer_pixels.insert(
                    new_lid,
                    (loaded.width, loaded.height, Arc::new(l.rgba8.clone())),
                );
                let surf = if let Some((ox, oy, rw, rh, raw)) = &l.surface_pixels {
                    TiledSurface::from_flat_rgba_at(*ox, *oy, *rw, *rh, raw)
                } else {
                    TiledSurface::from_flat_rgba(loaded.width, loaded.height, &l.rgba8)
                };
                self.layer_surfaces.insert(new_lid, Arc::new(surf));
                self.bump_layer(new_lid);
            } else if meta.kind.is_raster_paintable() {
                self.init_empty_paint_layer(new_lid, loaded.width, loaded.height);
            }
            assigned_layers.push(meta);
        }

        for layer in &mut assigned_layers {
            layer.parent_id = layer
                .parent_id
                .and_then(|pid| id_map.get(&pid).copied())
                .filter(|&pid| pid != layer.id);
            layer.clone_source_id = layer
                .clone_source_id
                .and_then(|sid| id_map.get(&sid).copied());
        }

        if assigned_layers.is_empty() {
            let lid = *next_layer_id;
            *next_layer_id += 1;
            self.init_empty_paint_layer(lid, loaded.width, loaded.height);
            assigned_layers.push(LayerItem::new_of_kind(
                lid,
                LayerNodeKind::Paint,
                "Paint Layer 1",
                None,
            ));
        }
        let active_layer_id = assigned_layers[0].id;
        let src_str = loaded.source_path.to_string_lossy().into_owned();
        let (file_path, import_path) = if loaded.is_ora {
            (Some(src_str), None)
        } else {
            (None, Some(src_str))
        };
        let doc = DocumentTab {
            id: doc_id,
            title: loaded.title.clone(),
            file_path,
            import_path,
            width: loaded.width,
            height: loaded.height,
            dpi: loaded.dpi,
            unit: MeasurementUnit::Pixels,
            color_model: ColorModel::Rgba,
            bit_depth: BitDepth::UInt8,
            color_profile: ColorProfile::Srgb,
            background_mode: BackgroundMode::AsCanvasColor,
            background_rgba: loaded.background_rgba,
            zoom_pct: 100,
            dirty: false,
            layers: assigned_layers,
            active_layer_id,
            selected_layer_ids: std::collections::BTreeSet::new(),
            guides: Vec::new(),
        };
        state.documents.push(doc);
        state.active_doc_id = Some(doc_id);
        state.history_entries.push(format!(
            "Open: {} ({}×{})",
            loaded.title, loaded.width, loaded.height
        ));
        Ok(())
    }

    pub fn export_or_save_document(&self, doc: &DocumentTab, target: &Path) -> Result<(), String> {
        if let Some(parent) = target.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let ext = target
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        if ext == "ora" {
            let empty_rgba = vec![0u8; (doc.width as usize) * (doc.height as usize) * 4];
            let mut vec_jsons: HashMap<u64, String> = HashMap::new();
            let mut tight_surfaces: HashMap<u64, (i32, i32, u32, u32, Vec<u8>)> = HashMap::new();
            for l in &doc.layers {
                if l.kind == LayerNodeKind::Vector
                    && let Some(items) = self.vector_layers.get(&l.id)
                    && let Ok(j) = serde_json::to_string(&**items)
                {
                    vec_jsons.insert(l.id, j);
                }
                if l.kind.is_raster_paintable()
                    && let Some(surf) = self.layer_surfaces.get(&l.id)
                    && let Some(tight) = surf.to_tight_flat_rgba()
                {
                    tight_surfaces.insert(l.id, tight);
                }
            }
            let stack: Vec<OraLayerExport<'_>> = doc
                .layers
                .iter()
                .filter(|l| !l.kind.is_mask() && !l.kind.is_group())
                .map(|l| {
                    let rgba = self
                        .layer_pixels
                        .get(&l.id)
                        .map(|(_, _, b)| b.as_slice())
                        .filter(|b| b.len() == empty_rgba.len())
                        .unwrap_or(empty_rgba.as_slice());
                    OraLayerExport {
                        name: &l.name,
                        visible: l.visible,
                        opacity_pct: l.opacity_pct,
                        blend_mode: l.blend_mode,
                        rgba8: rgba,
                        vector_json: vec_jsons.get(&l.id).map(String::as_str),
                    }
                })
                .collect();
            let native: Vec<NativeLayerExport<'_>> = doc
                .layers
                .iter()
                .map(|l| {
                    let pixels = if let Some((ox, oy, rw, rh, raw)) = tight_surfaces.get(&l.id) {
                        Some((raw.as_slice(), *rw, *rh, *ox, *oy))
                    } else if l.kind.is_raster_paintable() {
                        self.layer_pixels
                            .get(&l.id)
                            .map(|(w, h, b)| (b.as_slice(), *w, *h, 0, 0))
                    } else {
                        None
                    };
                    NativeLayerExport {
                        metadata: l,
                        pixels,
                        vector_json: vec_jsons.get(&l.id).cloned(),
                    }
                })
                .collect();
            save_ora_atomic(
                target,
                doc.width,
                doc.height,
                doc.dpi,
                doc.background_rgba,
                OraSaveLayers {
                    stack: &stack,
                    native: &native,
                },
            )
        } else if ext == "svg" {
            let mut merged_items = Vec::new();
            for l in doc.layers.iter().rev() {
                if l.visible
                    && l.kind == LayerNodeKind::Vector
                    && let Some(items) = self.vector_layers.get(&l.id)
                {
                    merged_items.extend((**items).clone());
                }
            }
            export_vector_svg_atomic(target, doc.width, doc.height, 100, &merged_items)
        } else {
            let flat = self.composite_document_rgba(doc, true);
            export_raster_atomic(target, doc.width, doc.height, &flat)
        }
    }

    pub fn stroke_brush_path(
        &mut self,
        state: &mut AppState,
        layer_id: Option<u64>,
        points: &[[f32; 2]],
        eraser: bool,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        if points.is_empty() {
            return Err("stroke_brush_path requires points".to_owned());
        }
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }
        let params = Self::build_brush_params(state, layer.alpha_locked, eraser);
        let poly: Vec<(f32, f32)> = points.iter().map(|p| (p[0], p[1])).collect();
        let sel = self.selections_by_doc.get(&doc.id).cloned();
        let buf = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
        if let Some(undo) = stroke_polyline_with_brush(
            doc.id,
            lid,
            doc.width,
            doc.height,
            buf,
            sel.as_deref(),
            params,
            &poly,
        ) {
            let dirty = undo.rect;
            self.sync_surface_rect(lid, doc.width, dirty);
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: if eraser {
                        "Eraser Stroke".to_owned()
                    } else {
                        "Brush Stroke".to_owned()
                    },
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                },
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn retouch_stroke(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        op: RetouchOpKind,
        points: &[StrokePoint],
        radius: Option<f32>,
        hardness: Option<f32>,
        opacity: Option<f32>,
        flow: Option<f32>,
        source_x: Option<f32>,
        source_y: Option<f32>,
        aligned: Option<bool>,
        sample_all_layers: Option<bool>,
        blur_mode: Option<RetouchBlurMode>,
        strength: Option<f32>,
        dodge_mode: Option<RetouchDodgeMode>,
        tone_range: Option<RetouchToneRange>,
        exposure: Option<f32>,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        if points.is_empty() {
            return Err("retouch_stroke requires at least one point".to_owned());
        }
        for pt in points {
            if !pt.x.is_finite() || !pt.y.is_finite() || !pt.pressure.is_finite() {
                return Err("retouch_stroke points must have finite coordinates".to_owned());
            }
        }
        if let Some(sx) = source_x
            && !sx.is_finite()
        {
            return Err("source_x must be finite".to_owned());
        }
        if let Some(sy) = source_y
            && !sy.is_finite()
        {
            return Err("source_y must be finite".to_owned());
        }

        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }

        let size = radius
            .map(|r| (r.max(0.5)) * 2.0)
            .unwrap_or_else(|| f32::from(state.brush_size.max(1)));
        let hardness_norm = hardness
            .unwrap_or_else(|| f32::from(state.brush_hardness.min(100)) / 100.0)
            .clamp(0.0, 1.0);
        let pressure_scale = (points
            .iter()
            .map(|p| p.pressure.clamp(0.05, 1.0))
            .sum::<f32>()
            / points.len() as f32)
            .clamp(0.05, 1.0);
        let base_op = opacity
            .unwrap_or_else(|| f32::from(state.brush_opacity.min(100)) / 100.0)
            .clamp(0.0, 1.0);
        let base_flow = flow
            .unwrap_or_else(|| {
                if opacity.is_some() {
                    1.0
                } else {
                    f32::from(state.brush_flow.min(100)) / 100.0
                }
            })
            .clamp(0.0, 1.0);
        let eff_opacity = (base_op * base_flow * pressure_scale).clamp(0.0, 1.0);

        let sel = self.selections_by_doc.get(&doc.id).cloned();

        let resolve_source_offset = |runtime: &mut Self| -> Result<[f32; 2], String> {
            let is_aligned = aligned.unwrap_or(true);
            match (source_x, source_y) {
                (Some(sx), Some(sy)) => {
                    let offset = [sx - points[0].x, sy - points[0].y];
                    if is_aligned {
                        runtime.last_clone_offset.insert(doc.id, offset);
                    }
                    Ok(offset)
                }
                (Some(_), None) | (None, Some(_)) => Err(
                    "Both source_x and source_y are required when specifying clone/heal source"
                        .to_owned(),
                ),
                (None, None) => {
                    if is_aligned {
                        runtime
                            .last_clone_offset
                            .get(&doc.id)
                            .copied()
                            .ok_or_else(|| {
                                "Clone Stamp / Healing Brush requires source_x and source_y"
                                    .to_owned()
                            })
                    } else {
                        Err("Clone Stamp / Healing Brush requires source_x and source_y".to_owned())
                    }
                }
            }
        };

        let tx_opt: Option<HistoryTransaction> = match op {
            RetouchOpKind::CloneStamp => {
                let source_offset = resolve_source_offset(self)?;
                let source_buf = if sample_all_layers.unwrap_or(false) {
                    self.composite_document_rgba(&doc, true)
                } else {
                    self.ensure_mut_layer_rgba(lid, doc.width, doc.height)
                        .clone()
                };
                let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
                let (mut sess, _) = CloneStampSession::begin(
                    doc.id,
                    lid,
                    doc.width,
                    doc.height,
                    dst,
                    source_buf,
                    sel.as_deref(),
                    CloneStampParams {
                        size,
                        hardness: hardness_norm,
                        opacity: eff_opacity,
                        alpha_locked: layer.alpha_locked,
                        source_offset,
                    },
                    points[0].x,
                    points[0].y,
                );
                for pt in &points[1..] {
                    sess.move_to(dst, sel.as_deref(), pt.x, pt.y);
                }
                sess.finish(dst).map(|undo| HistoryTransaction {
                    doc_id: doc.id,
                    label: "Clone Stamp".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                })
            }
            RetouchOpKind::HealingBrush => {
                let source_offset = resolve_source_offset(self)?;
                let source_buf = if sample_all_layers.unwrap_or(false) {
                    self.composite_document_rgba(&doc, true)
                } else {
                    self.ensure_mut_layer_rgba(lid, doc.width, doc.height)
                        .clone()
                };
                let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
                healing_brush_stroke(
                    doc.id,
                    lid,
                    doc.width,
                    doc.height,
                    dst,
                    &source_buf,
                    sel.as_deref(),
                    size,
                    hardness_norm,
                    eff_opacity,
                    layer.alpha_locked,
                    source_offset,
                    points,
                )
                .map(|undo| HistoryTransaction {
                    doc_id: doc.id,
                    label: "Healing Brush".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                })
            }
            RetouchOpKind::SpotHeal => {
                let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
                let mut sess = SpotHealingSession::begin(
                    lid,
                    doc.width,
                    doc.height,
                    SpotHealingParams {
                        size,
                        hardness: hardness_norm,
                        opacity: eff_opacity,
                        alpha_lock: layer.alpha_locked,
                    },
                    dst,
                );
                if points.len() == 1 {
                    sess.paint_mask_segment((points[0].x, points[0].y), (points[0].x, points[0].y));
                } else {
                    for win in points.windows(2) {
                        sess.paint_mask_segment((win[0].x, win[0].y), (win[1].x, win[1].y));
                    }
                }
                let (_dirty, mut tx_opt) = sess.finish_and_heal(dst, sel.as_deref());
                if let Some(ref mut tx) = tx_opt {
                    tx.doc_id = doc.id;
                    for delta in &mut tx.deltas {
                        if let UndoDelta::PixelPatch(p) = delta {
                            p.doc_id = doc.id;
                        }
                    }
                }
                tx_opt
            }
            RetouchOpKind::Blur | RetouchOpKind::Sharpen | RetouchOpKind::Smudge => {
                let mode = match blur_mode {
                    Some(RetouchBlurMode::Blur) => BlurBrushMode::Blur,
                    Some(RetouchBlurMode::Sharpen) => BlurBrushMode::Sharpen,
                    Some(RetouchBlurMode::Smudge) => BlurBrushMode::Smudge,
                    None => match op {
                        RetouchOpKind::Sharpen => BlurBrushMode::Sharpen,
                        RetouchOpKind::Smudge => BlurBrushMode::Smudge,
                        _ => BlurBrushMode::Blur,
                    },
                };
                let eff_strength = (strength.unwrap_or(0.5) * pressure_scale).clamp(0.01, 1.0);
                let label = match mode {
                    BlurBrushMode::Blur => "Blur Brush",
                    BlurBrushMode::Sharpen => "Sharpen Brush",
                    BlurBrushMode::Smudge => "Smudge Brush",
                }
                .to_owned();
                let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
                let (mut sess, _) = BlurBrushSession::begin(
                    doc.id,
                    lid,
                    doc.width,
                    doc.height,
                    dst,
                    sel.as_deref(),
                    BlurBrushParams {
                        mode,
                        size,
                        hardness: hardness_norm,
                        strength: eff_strength,
                        alpha_locked: layer.alpha_locked,
                    },
                    points[0].x,
                    points[0].y,
                );
                for pt in &points[1..] {
                    sess.move_to(dst, sel.as_deref(), pt.x, pt.y);
                }
                sess.finish(dst).map(|undo| HistoryTransaction {
                    doc_id: doc.id,
                    label,
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                })
            }
            RetouchOpKind::Dodge
            | RetouchOpKind::Burn
            | RetouchOpKind::SpongeSaturate
            | RetouchOpKind::SpongeDesaturate => {
                let mode = match dodge_mode {
                    Some(RetouchDodgeMode::Dodge) => DodgeBurnMode::Dodge,
                    Some(RetouchDodgeMode::Burn) => DodgeBurnMode::Burn,
                    Some(RetouchDodgeMode::SpongeSaturate) => DodgeBurnMode::SpongeSaturate,
                    Some(RetouchDodgeMode::SpongeDesaturate) => DodgeBurnMode::SpongeDesaturate,
                    None => match op {
                        RetouchOpKind::Burn => DodgeBurnMode::Burn,
                        RetouchOpKind::SpongeSaturate => DodgeBurnMode::SpongeSaturate,
                        RetouchOpKind::SpongeDesaturate => DodgeBurnMode::SpongeDesaturate,
                        _ => DodgeBurnMode::Dodge,
                    },
                };
                let range = match tone_range.unwrap_or_default() {
                    RetouchToneRange::Shadows => ToneRange::Shadows,
                    RetouchToneRange::Midtones => ToneRange::Midtones,
                    RetouchToneRange::Highlights => ToneRange::Highlights,
                };
                let eff_exposure = (exposure.unwrap_or(0.5) * pressure_scale).clamp(0.01, 1.0);
                let label = match mode {
                    DodgeBurnMode::Dodge => "Dodge",
                    DodgeBurnMode::Burn => "Burn",
                    DodgeBurnMode::SpongeSaturate => "Sponge (Saturate)",
                    DodgeBurnMode::SpongeDesaturate => "Sponge (Desaturate)",
                }
                .to_owned();
                let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
                let (mut sess, _) = DodgeBurnSession::begin(
                    doc.id,
                    lid,
                    doc.width,
                    doc.height,
                    dst,
                    sel.as_deref(),
                    DodgeBurnParams {
                        mode,
                        range,
                        size,
                        hardness: hardness_norm,
                        exposure: eff_exposure,
                    },
                    points[0].x,
                    points[0].y,
                );
                for pt in &points[1..] {
                    sess.move_to(dst, sel.as_deref(), pt.x, pt.y);
                }
                sess.finish(dst).map(|undo| HistoryTransaction {
                    doc_id: doc.id,
                    label,
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                })
            }
        };

        if let Some(tx) = tx_opt {
            for delta in &tx.deltas {
                if let UndoDelta::PixelPatch(p) = delta {
                    self.sync_surface_rect(lid, doc.width, p.rect);
                }
            }
            if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                d.dirty = true;
            }
            self.push_tx(state, tx);
        }
        Ok(())
    }

    pub fn apply_liquify(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        strokes: &[LiquifyStrokeSpec],
        mesh_density: Option<usize>,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        if self.transform_sessions.contains_key(&doc.id) {
            return Err(
                "Cannot apply Liquify while a Transform session is active; commit or cancel Transform first"
                    .to_owned(),
            );
        }
        if strokes.is_empty() {
            return Err("apply_liquify requires at least one stroke".to_owned());
        }
        for stroke in strokes {
            if !stroke.radius.is_finite()
                || !stroke.strength.is_finite()
                || !stroke.density.is_finite()
                || !stroke.twirl_rate.is_finite()
                || !stroke.reconstruct_pct.is_finite()
            {
                return Err("Liquify stroke parameters must be finite".to_owned());
            }
            for pt in &stroke.points {
                if !pt.x.is_finite() || !pt.y.is_finite() || !pt.pressure.is_finite() {
                    return Err("Liquify stroke points must have finite coordinates".to_owned());
                }
            }
            if stroke.points.is_empty()
                && !(stroke.tool == LiquifyOpKind::Reconstruct && stroke.reconstruct_pct > 0.0)
            {
                return Err("Liquify stroke requires at least one point".to_owned());
            }
        }

        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }

        let max_nodes = mesh_density.unwrap_or(129).clamp(2, 513);
        let mut mesh = LiquifyMesh::new(doc.width, doc.height, max_nodes);

        for stroke in strokes {
            let tool = match stroke.tool {
                LiquifyOpKind::Push => LiquifyTool::ForwardWarp,
                LiquifyOpKind::Bloat => LiquifyTool::Bloat,
                LiquifyOpKind::Pucker => LiquifyTool::Pucker,
                LiquifyOpKind::TwirlCw => LiquifyTool::TwirlClockwise,
                LiquifyOpKind::TwirlCcw => LiquifyTool::TwirlCounterClockwise,
                LiquifyOpKind::Smooth => LiquifyTool::Smooth,
                LiquifyOpKind::Reconstruct => LiquifyTool::Reconstruct,
                LiquifyOpKind::Freeze => LiquifyTool::FreezeMask,
                LiquifyOpKind::Thaw => LiquifyTool::ThawMask,
            };
            let size = (f64::from(stroke.radius).max(0.5)) * 2.0;
            let base_strength = match stroke.tool {
                LiquifyOpKind::TwirlCw | LiquifyOpKind::TwirlCcw => {
                    f64::from(stroke.strength) * (f64::from(stroke.twirl_rate) / 50.0)
                }
                _ => f64::from(stroke.strength),
            }
            .clamp(1.0, 100.0);
            let density = f64::from(stroke.density).clamp(1.0, 100.0);

            if stroke.points.len() == 1 {
                let p0 = stroke.points[0];
                let eff_p =
                    (base_strength * f64::from(p0.pressure.clamp(0.05, 1.0))).clamp(1.0, 100.0);
                mesh.apply_stroke(
                    tool,
                    f64::from(p0.x),
                    f64::from(p0.y),
                    f64::from(p0.x),
                    f64::from(p0.y),
                    size,
                    eff_p,
                    density,
                );
            } else if stroke.points.len() >= 2 {
                for win in stroke.points.windows(2) {
                    let avg_p = f64::from(
                        (win[0].pressure.clamp(0.05, 1.0) + win[1].pressure.clamp(0.05, 1.0)) * 0.5,
                    );
                    let eff_p = (base_strength * avg_p).clamp(1.0, 100.0);
                    mesh.apply_stroke(
                        tool,
                        f64::from(win[0].x),
                        f64::from(win[0].y),
                        f64::from(win[1].x),
                        f64::from(win[1].y),
                        size,
                        eff_p,
                        density,
                    );
                }
            }
            if stroke.tool == LiquifyOpKind::Reconstruct && stroke.reconstruct_pct > 0.0 {
                mesh.reconstruct(f64::from(stroke.reconstruct_pct));
            }
        }

        let before_full = self
            .ensure_mut_layer_rgba(lid, doc.width, doc.height)
            .clone();
        let mut warped = mesh.render_rgba(&before_full, doc.width, doc.height);

        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|s| !s.is_empty())
            .cloned();
        if sel.is_some() || layer.alpha_locked {
            let w = doc.width as usize;
            let h = doc.height as usize;
            for y in 0..h {
                for x in 0..w {
                    let off = (y * w + x) * 4;
                    let sel_a = sel.as_ref().map_or(1.0, |s| s.alpha_at(x as u32, y as u32));
                    if sel_a <= 1e-4 {
                        warped[off..off + 4].copy_from_slice(&before_full[off..off + 4]);
                        continue;
                    }
                    if sel_a < 0.999 {
                        let inv = 1.0 - sel_a;
                        for c in 0..4 {
                            let s = before_full[off + c] as f32;
                            let d = warped[off + c] as f32;
                            warped[off + c] = (s * inv + d * sel_a).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                    if layer.alpha_locked {
                        warped[off + 3] = before_full[off + 3];
                    }
                }
            }
        }

        if let Some(rect) = diff_bounds_rgba(&before_full, &warped, doc.width, doc.height) {
            let before_patch = extract_rgba_patch(&before_full, doc.width, rect);
            let after_patch = extract_rgba_patch(&warped, doc.width, rect);
            self.ensure_mut_layer_rgba(lid, doc.width, doc.height)
                .copy_from_slice(&warped);
            self.sync_surface_rect(lid, doc.width, rect);
            if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Liquify".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                        doc_id: doc.id,
                        layer_id: lid,
                        rect,
                        before: before_patch,
                        after: after_patch,
                    })],
                },
            );
        }
        Ok(())
    }

    pub fn begin_transform(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        mode: CoreTransformMode,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        if self.transform_sessions.contains_key(&doc.id) {
            return Err("Transform session already active for this document".to_owned());
        }
        self.ensure_no_active_live_session(doc.id, "begin Transform")?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if Self::is_layer_effectively_locked(&doc.layers, layer) {
            return Err(format!("Layer {lid} is locked or hidden"));
        }

        if layer.kind == LayerNodeKind::Vector {
            let items = self
                .vector_layers
                .get(&lid)
                .map(|v| (**v).clone())
                .unwrap_or_default();
            let bounds = combined_vector_bounds(&items, &[])
                .ok_or_else(|| "Nothing to transform on target Vector layer".to_owned())?;
            let session =
                FloatingTransformSession::begin_bounds(doc.id, lid, doc.width, doc.height, bounds)
                    .ok_or_else(|| "Nothing to transform on target Vector layer".to_owned())?;
            let init_center_x = session.transform.center_x;
            let init_center_y = session.transform.center_y;
            self.transform_sessions.insert(
                doc.id,
                ActiveTransformSession {
                    session,
                    mode,
                    init_center_x,
                    init_center_y,
                    original_vector_items: Some(items),
                },
            );
            return Ok(());
        }

        if !layer.kind.is_raster_paintable() {
            return Err(format!("Layer {lid} is not transformable"));
        }
        let layer_rgba = self
            .ensure_mut_layer_rgba(lid, doc.width, doc.height)
            .clone();
        let sel_opt = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|s| !s.is_empty())
            .cloned();
        let session = FloatingTransformSession::begin(
            doc.id,
            lid,
            doc.width,
            doc.height,
            &layer_rgba,
            sel_opt.as_deref(),
        )
        .ok_or_else(|| "Nothing to transform on target layer".to_owned())?;
        let init_center_x = session.transform.center_x;
        let init_center_y = session.transform.center_y;
        self.transform_sessions.insert(
            doc.id,
            ActiveTransformSession {
                session,
                mode,
                init_center_x,
                init_center_y,
                original_vector_items: None,
            },
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_transform(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        dx: f32,
        dy: f32,
        scale_x: f32,
        scale_y: f32,
        angle_deg: f32,
        quad_corners: Option<[[f32; 2]; 4]>,
        mode: Option<CoreTransformMode>,
    ) -> Result<(), String> {
        if !dx.is_finite()
            || !dy.is_finite()
            || !scale_x.is_finite()
            || !scale_y.is_finite()
            || !angle_deg.is_finite()
        {
            return Err("Transform parameters must be finite".to_owned());
        }
        if let Some(q) = quad_corners {
            for pt in q {
                if !pt[0].is_finite() || !pt[1].is_finite() {
                    return Err("Transform quad_corners must be finite".to_owned());
                }
            }
        } else if scale_x.abs() < 1e-4 || scale_y.abs() < 1e-4 {
            return Err("Transform scale_x and scale_y must be non-zero".to_owned());
        }

        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let Some(active) = self.transform_sessions.get_mut(&doc_id) else {
            return Err("No active Transform session".to_owned());
        };
        if let Some(m) = mode {
            active.mode = m;
        }
        if let Some(q) = quad_corners {
            if active.mode == CoreTransformMode::Warp {
                active.session.warp_grid = Some(warp_grid_from_quad(q));
                active.session.custom_quad = None;
            } else {
                active.session.custom_quad = Some(q);
                active.session.warp_grid = None;
            }
        } else {
            active.session.custom_quad = None;
            active.session.warp_grid = None;
            active.session.transform.center_x = active.init_center_x + dx;
            active.session.transform.center_y = active.init_center_y + dy;
            active.session.transform.scale_x = scale_x;
            active.session.transform.scale_y = scale_y;
            active.session.transform.angle_rad = angle_deg.to_radians();
        }

        let lid = active.session.layer_id();
        let cw = active.session.canvas_w();
        let ch = active.session.canvas_h();

        if let Some(orig_items) = active.original_vector_items.clone() {
            let mut preview_items = orig_items;
            for item in &mut preview_items {
                if item.is_editable() {
                    transform_vector_item_with_session(item, &active.session);
                }
            }
            self.init_vector_layer(lid, cw, ch, preview_items);
            return Ok(());
        }

        let has_sel = active.session.has_selection();
        let byte_len = (cw as usize) * (ch as usize) * 4;
        let entry = self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (cw, ch, Arc::new(vec![0u8; byte_len])));
        if entry.0 != cw || entry.1 != ch || entry.2.len() != byte_len {
            *entry = (cw, ch, Arc::new(vec![0u8; byte_len]));
        }
        let dst = Arc::make_mut(&mut entry.2);
        let sel_mut = if has_sel {
            self.selections_by_doc.get_mut(&doc_id).map(Arc::make_mut)
        } else {
            None
        };
        let dirty = active.session.render_preview_incremental(dst, sel_mut);
        self.sync_surface_rect(lid, cw, dirty);
        if has_sel {
            self.bump_selection(doc_id);
        }
        Ok(())
    }

    pub fn commit_transform(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let mut active = self
            .transform_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Transform session".to_owned())?;
        let lid = active.session.layer_id();
        let cw = active.session.canvas_w();
        let ch = active.session.canvas_h();

        if let Some(orig_items) = active.original_vector_items.take() {
            let final_items = self
                .vector_layers
                .get(&lid)
                .map(|v| (**v).clone())
                .unwrap_or_default();
            if orig_items != final_items {
                if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc_id) {
                    d.dirty = true;
                }
                self.push_tx(
                    state,
                    HistoryTransaction {
                        doc_id,
                        label: "Transform Vector".to_owned(),
                        deltas: vec![UndoDelta::VectorLayerPatch {
                            doc_id,
                            layer_id: lid,
                            before: orig_items,
                            after: final_items,
                        }],
                    },
                );
            }
            return Ok(());
        }

        let has_sel = active.session.has_selection();
        if !active.session.is_modified() {
            self.restore_raster_transform_session(doc_id, &active.session);
            return Ok(());
        }

        active.session.interactive_preview = false;
        let dirty = {
            let byte_len = (cw as usize) * (ch as usize) * 4;
            let entry = self
                .layer_pixels
                .entry(lid)
                .or_insert_with(|| (cw, ch, Arc::new(vec![0u8; byte_len])));
            let dst = Arc::make_mut(&mut entry.2);
            let sel_mut = if has_sel {
                self.selections_by_doc.get_mut(&doc_id).map(Arc::make_mut)
            } else {
                None
            };
            active.session.render_preview(dst, sel_mut)
        };
        self.sync_surface_rect(lid, cw, dirty);
        if has_sel {
            self.bump_selection(doc_id);
        }

        let final_rgba = self.ensure_mut_layer_rgba(lid, cw, ch).clone();
        let final_sel = self.selections_by_doc.get(&doc_id).map(|s| s.as_ref());
        let label = match active.mode {
            CoreTransformMode::Free => "Free Transform",
            CoreTransformMode::Skew => "Skew Transform",
            CoreTransformMode::Distort => "Distort Transform",
            CoreTransformMode::Perspective => "Perspective Transform",
            CoreTransformMode::Warp => "Warp Transform",
        };
        let tx = active
            .session
            .commit_transaction(label, &final_rgba, final_sel);
        if !tx.is_empty() {
            if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc_id) {
                d.dirty = true;
            }
            self.push_tx(state, tx);
        }
        Ok(())
    }

    pub fn cancel_transform(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let active = self
            .transform_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Transform session".to_owned())?;
        let lid = active.session.layer_id();
        let cw = active.session.canvas_w();
        let ch = active.session.canvas_h();

        if let Some(orig_items) = active.original_vector_items {
            self.init_vector_layer(lid, cw, ch, orig_items);
            return Ok(());
        }

        self.restore_raster_transform_session(doc_id, &active.session);
        Ok(())
    }

    fn restore_raster_transform_session(
        &mut self,
        doc_id: u64,
        session: &FloatingTransformSession,
    ) {
        let lid = session.layer_id();
        let cw = session.canvas_w();
        let ch = session.canvas_h();
        let has_sel = session.has_selection();
        let byte_len = (cw as usize) * (ch as usize) * 4;
        {
            let entry = self
                .layer_pixels
                .entry(lid)
                .or_insert_with(|| (cw, ch, Arc::new(vec![0u8; byte_len])));
            if entry.0 != cw || entry.1 != ch || entry.2.len() != byte_len {
                *entry = (cw, ch, Arc::new(vec![0u8; byte_len]));
            }
            let dst = Arc::make_mut(&mut entry.2);
            let sel_mut = if has_sel {
                self.selections_by_doc.get_mut(&doc_id).map(Arc::make_mut)
            } else {
                None
            };
            session.restore(dst, sel_mut);
        }
        self.sync_surface_rect(
            lid,
            cw,
            PixelRect {
                x0: 0,
                y0: 0,
                x1: cw,
                y1: ch,
            },
        );
        if has_sel {
            self.bump_selection(doc_id);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn flood_fill(
        &mut self,
        state: &mut AppState,
        layer_id: Option<u64>,
        x: u32,
        y: u32,
        tolerance: Option<u8>,
        contiguous: Option<bool>,
        grow_px: Option<u8>,
        sample_all_layers: Option<bool>,
        use_bg_color: Option<bool>,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }
        let sel = self.selections_by_doc.get(&doc.id).cloned();
        let sample_buf = if sample_all_layers.unwrap_or(false) {
            self.composite_document_rgba(&doc, true)
        } else {
            self.ensure_mut_layer_rgba(lid, doc.width, doc.height)
                .clone()
        };
        let dst_buf = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
        let color = if use_bg_color.unwrap_or(false) {
            state.bg_color
        } else {
            state.fg_color
        };
        let params = FillParams {
            color,
            opacity: 1.0,
            tolerance: tolerance.unwrap_or(state.wand_tolerance),
            contiguous: contiguous.unwrap_or(true),
            grow_px: grow_px.unwrap_or(0) as u32,
            blend_mode: BlendMode::Normal,
            alpha_locked: layer.alpha_locked,
        };
        if let Some(undo) = flood_fill_rgba(
            doc.id,
            lid,
            &sample_buf,
            dst_buf,
            doc.width,
            doc.height,
            x,
            y,
            sel.as_deref(),
            params,
        ) {
            let dirty = undo.rect;
            self.sync_surface_rect(lid, doc.width, dirty);
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Flood Fill".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                },
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_gradient(
        &mut self,
        state: &mut AppState,
        layer_id: Option<u64>,
        start: [f32; 2],
        end: [f32; 2],
        kind: painter_protocol::GradientKind,
        repeat: painter_protocol::GradientRepeat,
        stops: Option<Vec<GradientStop>>,
        opacity_pct: Option<u8>,
        blend_mode: Option<BlendMode>,
        reverse: bool,
        dither: bool,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let resolved_stops = stops.unwrap_or_else(|| {
            vec![
                GradientStop {
                    pos: 0.0,
                    color: state.fg_color,
                    alpha: 1.0,
                },
                GradientStop {
                    pos: 1.0,
                    color: state.bg_color,
                    alpha: 1.0,
                },
            ]
        });
        let params = GradientParams {
            start: [f64::from(start[0]), f64::from(start[1])],
            end: [f64::from(end[0]), f64::from(end[1])],
            stops: resolved_stops,
            kind,
            repeat,
            blend_mode: blend_mode.unwrap_or(BlendMode::Normal),
            opacity: f32::from(opacity_pct.unwrap_or(100).min(100)) / 100.0,
            reverse,
            dither,
        };
        if state.quick_mask && layer_id.is_none() {
            let label = format!("Gradient Quick Mask ({})", kind.label());
            return self.mutate_selection(state, &label, |mask, _, _| {
                render_gradient_mask(mask, &params);
            });
        }
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }
        let sel = self.selections_by_doc.get(&doc.id).cloned();
        let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
        if let Some(undo) = render_gradient_rgba(
            doc.id,
            lid,
            dst,
            doc.width,
            doc.height,
            sel.as_deref(),
            layer.alpha_locked,
            &params,
        ) {
            let dirty = undo.rect;
            self.sync_surface_rect(lid, doc.width, dirty);
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: format!("Gradient ({})", kind.label()),
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                },
            );
        }
        Ok(())
    }

    fn resolve_gradient_params(
        state: &AppState,
        mut params: GradientParams,
    ) -> Result<GradientParams, String> {
        if !params.start[0].is_finite()
            || !params.start[1].is_finite()
            || !params.end[0].is_finite()
            || !params.end[1].is_finite()
            || !params.opacity.is_finite()
        {
            return Err("Gradient parameters must be finite".to_owned());
        }
        if params.stops.is_empty() {
            params.stops = vec![
                GradientStop {
                    pos: 0.0,
                    color: state.fg_color,
                    alpha: 1.0,
                },
                GradientStop {
                    pos: 1.0,
                    color: state.bg_color,
                    alpha: 1.0,
                },
            ];
        } else {
            for stop in &params.stops {
                if !stop.pos.is_finite() || !stop.alpha.is_finite() {
                    return Err("Gradient stop pos and alpha must be finite".to_owned());
                }
            }
        }
        Ok(params)
    }

    fn copy_rgba_roi_into(src: &[u8], dst: &mut [u8], width: u32, roi: PixelRect) {
        let w = width as usize;
        let row_bytes = roi.width() as usize * 4;
        if row_bytes == 0 {
            return;
        }
        for y in roi.y0..roi.y1 {
            let off = ((y as usize) * w + (roi.x0 as usize)) * 4;
            dst[off..off + row_bytes].copy_from_slice(&src[off..off + row_bytes]);
        }
    }

    fn render_gradient_session_preview(&mut self, doc_id: u64) {
        let Some(active) = self.gradient_sessions.get(&doc_id) else {
            return;
        };
        let width = active.width;
        let height = active.height;
        let roi = active.roi;
        let params = active.params.clone();

        if let Some(lid) = active.layer_id {
            let alpha_locked = active.alpha_locked;
            let orig_rgba = active.original_rgba.clone();
            let sel = self
                .selections_by_doc
                .get(&doc_id)
                .filter(|s| !s.is_empty())
                .cloned();
            if let Some(orig) = orig_rgba {
                let dst = self.ensure_mut_layer_rgba(lid, width, height);
                Self::copy_rgba_roi_into(&orig, dst, width, roi);
                let _ = render_gradient_rgba(
                    doc_id,
                    lid,
                    dst,
                    width,
                    height,
                    sel.as_deref(),
                    alpha_locked,
                    &params,
                );
                self.sync_surface_rect(lid, width, roi);
            }
        } else if let Some(orig_mask) = active.original_mask.clone() {
            let mask_arc = self
                .selections_by_doc
                .entry(doc_id)
                .or_insert_with(|| Arc::new(SelectionMask::new_empty(width, height)));
            let mask = Arc::make_mut(mask_arc);
            if mask.raw_mask().len() == orig_mask.len() {
                mask.raw_mask_mut().copy_from_slice(&orig_mask);
            }
            render_gradient_mask(mask, &params);
            self.bump_selection(doc_id);
        }
    }

    pub fn begin_gradient(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        params: GradientParams,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        self.ensure_no_active_live_session(doc.id, "begin Gradient")?;
        let resolved_params = Self::resolve_gradient_params(state, params)?;

        if state.quick_mask && layer_id.is_none() {
            let existing = self.selections_by_doc.get(&doc.id);
            let had_selection_entry = existing.is_some();
            let orig_mask = existing
                .map(|m| m.raw_mask().to_vec())
                .unwrap_or_else(|| vec![0u8; (doc.width as usize) * (doc.height as usize)]);
            self.gradient_sessions.insert(
                doc.id,
                ActiveGradientSession {
                    doc_id: doc.id,
                    width: doc.width,
                    height: doc.height,
                    roi: PixelRect {
                        x0: 0,
                        y0: 0,
                        x1: doc.width,
                        y1: doc.height,
                    },
                    layer_id: None,
                    alpha_locked: false,
                    original_rgba: None,
                    original_mask: Some(orig_mask),
                    had_selection_entry,
                    params: resolved_params,
                },
            );
            self.render_gradient_session_preview(doc.id);
            return Ok(());
        }

        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }

        let orig_rgba = self
            .ensure_mut_layer_rgba(lid, doc.width, doc.height)
            .clone();
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|s| !s.is_empty());
        let roi = sel
            .and_then(|s| s.bounds())
            .and_then(|sb| {
                PixelRect::from_clamped(
                    sb.x0 as i32,
                    sb.y0 as i32,
                    sb.x1 as i32,
                    sb.y1 as i32,
                    doc.width,
                    doc.height,
                )
            })
            .unwrap_or(PixelRect {
                x0: 0,
                y0: 0,
                x1: doc.width,
                y1: doc.height,
            });

        self.gradient_sessions.insert(
            doc.id,
            ActiveGradientSession {
                doc_id: doc.id,
                width: doc.width,
                height: doc.height,
                roi,
                layer_id: Some(lid),
                alpha_locked: layer.alpha_locked,
                original_rgba: Some(orig_rgba),
                original_mask: None,
                had_selection_entry: false,
                params: resolved_params,
            },
        );
        self.render_gradient_session_preview(doc.id);
        Ok(())
    }

    pub fn update_gradient(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        params: GradientParams,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        if !self.gradient_sessions.contains_key(&doc_id) {
            return Err("No active Gradient session".to_owned());
        }
        let resolved_params = Self::resolve_gradient_params(state, params)?;
        if let Some(active) = self.gradient_sessions.get_mut(&doc_id) {
            active.params = resolved_params;
        }
        self.render_gradient_session_preview(doc_id);
        Ok(())
    }

    pub fn commit_gradient(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let active = self
            .gradient_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Gradient session".to_owned())?;

        if let Some(lid) = active.layer_id {
            if let Some(orig) = active.original_rgba {
                let live = self.ensure_mut_layer_rgba(lid, active.width, active.height);
                let before = extract_rgba_patch(&orig, active.width, active.roi);
                let after = extract_rgba_patch(live, active.width, active.roi);
                if before != after {
                    if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc_id) {
                        d.dirty = true;
                    }
                    self.push_tx(
                        state,
                        HistoryTransaction {
                            doc_id,
                            label: format!("Gradient ({})", active.params.kind.label()),
                            deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                                doc_id,
                                layer_id: lid,
                                rect: active.roi,
                                before,
                                after,
                            })],
                        },
                    );
                }
            }
        } else {
            let before_mask = if active.had_selection_entry {
                active.original_mask
            } else {
                None
            };
            let after_mask = self
                .selections_by_doc
                .get(&doc_id)
                .filter(|m| !m.is_empty())
                .map(|m| m.raw_mask().to_vec());
            if after_mask.is_none() {
                self.selections_by_doc.remove(&doc_id);
            }
            if before_mask != after_mask {
                if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc_id) {
                    d.dirty = true;
                }
                self.push_tx(
                    state,
                    HistoryTransaction {
                        doc_id,
                        label: format!("Gradient Quick Mask ({})", active.params.kind.label()),
                        deltas: vec![UndoDelta::SelectionPatch {
                            doc_id,
                            before: before_mask,
                            after: after_mask,
                            width: active.width,
                            height: active.height,
                        }],
                    },
                );
            }
        }
        Ok(())
    }

    pub fn cancel_gradient(&mut self, state: &AppState, doc_id: Option<u64>) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let active = self
            .gradient_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Gradient session".to_owned())?;

        if let Some(lid) = active.layer_id {
            if let Some(orig) = active.original_rgba {
                let dst = self.ensure_mut_layer_rgba(lid, active.width, active.height);
                Self::copy_rgba_roi_into(&orig, dst, active.width, active.roi);
                self.sync_surface_rect(lid, active.width, active.roi);
            }
        } else {
            if !active.had_selection_entry {
                self.selections_by_doc.remove(&doc_id);
            } else if let (Some(orig), Some(mask_arc)) = (
                active.original_mask,
                self.selections_by_doc.get_mut(&doc_id),
            ) {
                let mask = Arc::make_mut(mask_arc);
                if mask.raw_mask().len() == orig.len() {
                    mask.raw_mask_mut().copy_from_slice(&orig);
                    mask.rebuild_cache();
                }
            }
            self.bump_selection(doc_id);
        }
        Ok(())
    }

    fn resolve_or_create_vector_layer(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
        requested_layer_id: Option<u64>,
    ) -> Result<(u64, u32, u32, u64), String> {
        self.resolve_or_create_vector_layer_in_doc(state, next_layer_id, None, requested_layer_id)
    }

    fn resolve_or_create_vector_layer_in_doc(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
        doc_id: Option<u64>,
        requested_layer_id: Option<u64>,
    ) -> Result<(u64, u32, u32, u64), String> {
        let doc_idx = match doc_id {
            Some(id) => state
                .documents
                .iter()
                .position(|d| d.id == id)
                .ok_or_else(|| format!("Document {id} not found"))?,
            None => state
                .active_doc_id
                .and_then(|aid| state.documents.iter().position(|d| d.id == aid))
                .or_else(|| (!state.documents.is_empty()).then_some(0))
                .ok_or_else(|| "No active document".to_owned())?,
        };
        let doc = state.documents[doc_idx].clone();
        self.ensure_no_active_live_session(doc.id, "modify vector layer")?;
        if let Some(req_id) = requested_layer_id {
            let layer = doc
                .layers
                .iter()
                .find(|l| l.id == req_id)
                .ok_or_else(|| format!("Layer {req_id} not found"))?;
            if layer.kind != LayerNodeKind::Vector
                || Self::is_layer_effectively_locked(&doc.layers, layer)
            {
                return Err(format!("Layer {req_id} is not an editable Vector layer"));
            }
            return Ok((doc.id, doc.width, doc.height, req_id));
        }
        if let Some(active) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
            && active.kind == LayerNodeKind::Vector
            && !Self::is_layer_effectively_locked(&doc.layers, active)
        {
            return Ok((doc.id, doc.width, doc.height, active.id));
        }
        let new_lid = *next_layer_id;
        *next_layer_id += 1;
        let doc_mut = &mut state.documents[doc_idx];
        let insert_pos = doc_mut
            .layers
            .iter()
            .position(|l| l.id == doc_mut.active_layer_id)
            .unwrap_or(0);
        let parent_id = doc_mut.layers.get(insert_pos).and_then(|l| l.parent_id);
        let item =
            LayerItem::new_of_kind(new_lid, LayerNodeKind::Vector, "Vector Layer", parent_id);
        doc_mut.layers.insert(insert_pos, item);
        doc_mut.active_layer_id = new_lid;
        doc_mut.selected_layer_ids.clear();
        doc_mut.dirty = true;
        let (target_doc_id, w, h) = (doc_mut.id, doc_mut.width, doc_mut.height);
        self.init_vector_layer(new_lid, w, h, Vec::new());
        Ok((target_doc_id, w, h, new_lid))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_vector_path(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
        layer_id: Option<u64>,
        name: Option<String>,
        nodes: Vec<VectorPathNode>,
        closed: bool,
        fill_rgba: Option<[u8; 4]>,
        fill_gradient: Option<VectorGradientSpec>,
        stroke_rgba: Option<[u8; 4]>,
        stroke_width: f32,
        opacity_pct: Option<u8>,
    ) -> Result<(), String> {
        if nodes.len() < 2 {
            return Err("add_vector_path requires at least 2 nodes".to_owned());
        }
        let (doc_id, w, h, lid) =
            self.resolve_or_create_vector_layer(state, next_layer_id, layer_id)?;
        let item_id = self.next_vector_item_id;
        self.next_vector_item_id += 1;
        let bezier_nodes: Vec<BezierNode> = nodes
            .into_iter()
            .map(|n| BezierNode {
                pos: n.pos,
                handle_in: n.handle_in.unwrap_or(n.pos),
                handle_out: n.handle_out.unwrap_or(n.pos),
                smooth: n.smooth,
            })
            .collect();
        let item = VectorShapeItem {
            id: item_id,
            name: name.unwrap_or_else(|| format!("Path {item_id}")),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: opacity_pct.unwrap_or(100).min(100),
            blend_mode: BlendMode::Normal,
            closed,
            nodes: bezier_nodes,
            fill: fill_rgba,
            fill_gradient: fill_gradient.map(|g| VectorGradientFill {
                start_color: g.start_color,
                end_color: g.end_color,
                angle_deg: g.angle_deg,
                radial: g.radial,
            }),
            stroke: stroke_rgba,
            stroke_width: stroke_width.max(0.0),
            fill_rule: VectorFillRule::NonZero,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        };
        self.append_vector_item_with_undo(state, doc_id, lid, w, h, item, "Add Vector Path");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_vector_shape(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
        layer_id: Option<u64>,
        name: Option<String>,
        kind: ShapeKind,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        corner_radius: Option<f32>,
        sides: Option<u8>,
        inner_ratio: Option<f32>,
        fill_rgba: Option<[u8; 4]>,
        stroke_rgba: Option<[u8; 4]>,
        stroke_width: Option<f32>,
        opacity_pct: Option<u8>,
    ) -> Result<(), String> {
        let fg = state.fg_color;
        let (doc_id, w, h, lid) =
            self.resolve_or_create_vector_layer(state, next_layer_id, layer_id)?;
        let item_id = self.next_vector_item_id;
        self.next_vector_item_id += 1;
        let default_fill = fill_rgba.or(Some([fg[0], fg[1], fg[2], 255]));
        let sw = stroke_width.unwrap_or(0.0).max(0.0);
        let mut item = match kind {
            ShapeKind::Line => VectorShapeItem::from_line(
                item_id,
                [x, y],
                [x + width, y + height],
                stroke_rgba.unwrap_or([fg[0], fg[1], fg[2], 255]),
                sw.max(2.0),
            ),
            ShapeKind::Rectangle => VectorShapeItem::from_rect(
                item_id,
                x,
                y,
                x + width,
                y + height,
                0.0,
                default_fill,
                stroke_rgba,
                sw,
            ),
            ShapeKind::RoundedRect => VectorShapeItem::from_rect(
                item_id,
                x,
                y,
                x + width,
                y + height,
                corner_radius.unwrap_or(12.0),
                default_fill,
                stroke_rgba,
                sw,
            ),
            ShapeKind::Ellipse => VectorShapeItem::from_ellipse(
                item_id,
                x,
                y,
                x + width,
                y + height,
                default_fill,
                stroke_rgba,
                sw,
            ),
            ShapeKind::Polygon => VectorShapeItem::from_polygon(
                item_id,
                x + width * 0.5,
                y + height * 0.5,
                width.abs() * 0.5,
                height.abs() * 0.5,
                u32::from(sides.unwrap_or(5).max(3)),
                default_fill,
                stroke_rgba,
                sw,
            ),
            ShapeKind::Star => VectorShapeItem::from_star(
                item_id,
                x + width * 0.5,
                y + height * 0.5,
                width.abs() * 0.5,
                height.abs() * 0.5,
                inner_ratio.unwrap_or(0.45),
                u32::from(sides.unwrap_or(5).max(3)),
                default_fill,
                stroke_rgba,
                sw,
            ),
        };
        if let Some(custom_name) = name {
            item.name = custom_name;
        }
        if let Some(op) = opacity_pct {
            item.opacity_pct = op.min(100);
        }
        let label = format!("Add {}", kind.label());
        self.append_vector_item_with_undo(state, doc_id, lid, w, h, item, &label);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn append_vector_item_with_undo(
        &mut self,
        state: &mut AppState,
        doc_id: u64,
        lid: u64,
        width: u32,
        height: u32,
        item: VectorShapeItem,
        label: &str,
    ) {
        let before: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let mut after = before.clone();
        after.push(item);
        self.commit_vector_layer_patch(state, doc_id, lid, width, height, before, after, label);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_vector_text(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        content: String,
        font_key: String,
        font_size: f32,
        bold: bool,
        italic: bool,
        align: CoreTextAlign,
        line_height: Option<f32>,
        x: f32,
        y: f32,
        rotation_deg: Option<f32>,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: Option<f32>,
    ) -> Result<u64, String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("Text anchor coordinates (x, y) must be finite".to_owned());
        }
        if !font_size.is_finite() || font_size <= 0.0 {
            return Err("font_size must be a positive finite number".to_owned());
        }
        if let Some(lh) = line_height
            && (!lh.is_finite() || lh <= 0.0)
        {
            return Err("line_height must be a positive finite number".to_owned());
        }
        if let Some(deg) = rotation_deg
            && !deg.is_finite()
        {
            return Err("rotation_deg must be finite".to_owned());
        }
        if let Some(sw) = stroke_width
            && (!sw.is_finite() || sw < 0.0)
        {
            return Err("stroke_width must be a non-negative finite number".to_owned());
        }

        let fg = state.fg_color;
        let (target_doc_id, w, h, lid) =
            self.resolve_or_create_vector_layer_in_doc(state, next_layer_id, doc_id, layer_id)?;
        let item_id = self.next_vector_item_id;
        self.next_vector_item_id += 1;

        let fill_rgba = fill.unwrap_or([fg[0], fg[1], fg[2], 255]);
        let sw = stroke_width.unwrap_or(0.0).max(0.0);
        let mut text_data = VectorTextData {
            content,
            font_key,
            font_size: font_size.clamp(6.0, 512.0),
            bold,
            italic,
            align: map_core_text_align(align),
            box_width: None,
            line_height: line_height.unwrap_or(1.25).clamp(0.8, 3.0),
            anchor: [x, y],
            rotation_rad: rotation_deg.unwrap_or(0.0).to_radians(),
            layout_size: [0.0, 0.0],
        };
        text_data.layout_size = measure_text_layout_size(&text_data, fill_rgba, stroke, sw);

        let item = VectorShapeItem::from_text(item_id, text_data, fill_rgba, stroke, sw);
        self.append_vector_item_with_undo(state, target_doc_id, lid, w, h, item, "Add Vector Text");
        Ok(item_id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_vector_text(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        item_id: u64,
        content: Option<String>,
        font_key: Option<String>,
        font_size: Option<f32>,
        bold: Option<bool>,
        italic: Option<bool>,
        align: Option<CoreTextAlign>,
        x: Option<f32>,
        y: Option<f32>,
        rotation_deg: Option<f32>,
        fill: Option<[u8; 4]>,
        stroke: Option<Option<[u8; 4]>>,
        stroke_width: Option<f32>,
    ) -> Result<(), String> {
        if let Some(fs) = font_size
            && (!fs.is_finite() || fs <= 0.0)
        {
            return Err("font_size must be a positive finite number".to_owned());
        }
        if let Some(nx) = x
            && !nx.is_finite()
        {
            return Err("x must be finite".to_owned());
        }
        if let Some(ny) = y
            && !ny.is_finite()
        {
            return Err("y must be finite".to_owned());
        }
        if let Some(deg) = rotation_deg
            && !deg.is_finite()
        {
            return Err("rotation_deg must be finite".to_owned());
        }
        if let Some(sw) = stroke_width
            && (!sw.is_finite() || sw < 0.0)
        {
            return Err("stroke_width must be a non-negative finite number".to_owned());
        }

        let (target_doc_id, width, height, lid) =
            self.resolve_editable_vector_layer(state, doc_id, layer_id, "update vector text")?;
        let before: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let mut after = before.clone();
        let item = after
            .iter_mut()
            .find(|it| it.id == item_id)
            .ok_or_else(|| format!("Vector item {item_id} not found on layer {lid}"))?;
        let Some(mut text_data) = item.text.clone() else {
            return Err(format!("Vector item {item_id} is not a Text Object"));
        };

        if let Some(c) = content {
            text_data.content = c;
        }
        if let Some(fk) = font_key {
            text_data.font_key = fk;
        }
        if let Some(fs) = font_size {
            text_data.font_size = fs.clamp(6.0, 512.0);
        }
        if let Some(b) = bold {
            text_data.bold = b;
        }
        if let Some(i) = italic {
            text_data.italic = i;
        }
        if let Some(a) = align {
            text_data.align = map_core_text_align(a);
        }
        if let Some(nx) = x {
            text_data.anchor[0] = nx;
        }
        if let Some(ny) = y {
            text_data.anchor[1] = ny;
        }
        if let Some(deg) = rotation_deg {
            text_data.rotation_rad = deg.to_radians();
        }
        if let Some(f) = fill {
            item.fill = Some(f);
        }
        if let Some(s) = stroke {
            item.stroke = s;
        }
        if let Some(sw) = stroke_width {
            item.stroke_width = sw.max(0.0);
        }

        let fill_rgba = item.fill.unwrap_or([0, 0, 0, 255]);
        text_data.layout_size =
            measure_text_layout_size(&text_data, fill_rgba, item.stroke, item.stroke_width);
        item.text = Some(text_data);
        item.sync_text_nodes();

        self.commit_vector_layer_patch(
            state,
            target_doc_id,
            lid,
            width,
            height,
            before,
            after,
            "Update Vector Text",
        );
        Ok(())
    }

    pub fn rasterize_text_layer(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
    ) -> Result<(), String> {
        let (target_doc_id, width, height, lid) =
            self.resolve_editable_vector_layer(state, doc_id, layer_id, "rasterize text layer")?;
        let layer = state
            .documents
            .iter()
            .find(|d| d.id == target_doc_id)
            .and_then(|d| d.layers.iter().find(|l| l.id == lid))
            .cloned()
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        let vec_items: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let raster_rgba = render_vector_layer_rgba_with_text(
            &vec_items,
            width,
            height,
            rasterize_core_vector_text,
        );
        let before_content = AddedLayerContent {
            layer: layer.clone(),
            pixels: Some((width, height, raster_rgba.clone())),
            vector_items: Some(vec_items),
        };
        let mut after_layer = layer;
        after_layer.kind = LayerNodeKind::Paint;
        let after_content = AddedLayerContent {
            layer: after_layer.clone(),
            pixels: Some((width, height, raster_rgba.clone())),
            vector_items: None,
        };
        self.vector_layers.remove(&lid);
        self.set_paint_layer_pixels(lid, width, height, raster_rgba);
        if let Some(d) = state.documents.iter_mut().find(|d| d.id == target_doc_id)
            && let Some(slot) = d.layers.iter_mut().find(|l| l.id == lid)
        {
            *slot = after_layer;
            d.dirty = true;
        }
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: target_doc_id,
                label: "Rasterize Text Layer".to_owned(),
                deltas: vec![UndoDelta::RasterizedLayer {
                    before: Box::new(before_content),
                    after: Box::new(after_content),
                }],
            },
        );
        Ok(())
    }

    fn resolve_editable_vector_layer(
        &self,
        state: &AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        action: &str,
    ) -> Result<(u64, u32, u32, u64), String> {
        let doc = match doc_id {
            Some(id) => state
                .documents
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("Document {id} not found"))?,
            None => state
                .active_document()
                .ok_or_else(|| "No active document".to_owned())?,
        };
        self.ensure_no_active_live_session(doc.id, action)?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if layer.kind != LayerNodeKind::Vector
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Vector layer"));
        }
        Ok((doc.id, doc.width, doc.height, lid))
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_vector_layer_patch(
        &mut self,
        state: &mut AppState,
        doc_id: u64,
        layer_id: u64,
        width: u32,
        height: u32,
        before: Vec<VectorShapeItem>,
        after: Vec<VectorShapeItem>,
        label: &str,
    ) {
        self.init_vector_layer(layer_id, width, height, after.clone());
        if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc_id) {
            d.dirty = true;
        }
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id,
                label: label.to_owned(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id,
                    layer_id,
                    before,
                    after,
                }],
            },
        );
    }

    /// Combine two or more closed vector paths on a vector layer via Boolean set operation.
    pub fn boolean_vector_paths_op(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        item_ids: Vec<u64>,
        op: CoreBooleanPathOp,
    ) -> Result<(), String> {
        let (doc_id, width, height, lid) = self.resolve_editable_vector_layer(
            state,
            doc_id,
            layer_id,
            "perform Boolean vector path operation",
        )?;
        let before: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let mut closed_targets = Vec::new();
        for id in &item_ids {
            if !seen.insert(*id) {
                continue;
            }
            let item = before
                .iter()
                .find(|it| it.id == *id)
                .ok_or_else(|| format!("Vector item {id} not found on layer {lid}"))?;
            if !item.closed || item.is_text() || item.nodes.len() < 3 {
                return Err(format!(
                    "Vector item {id} must be a closed non-text path with at least 3 nodes"
                ));
            }
            closed_targets.push(item.clone());
        }
        if closed_targets.len() < 2 {
            return Err("Boolean vector operation requires at least 2 closed paths".to_owned());
        }
        let (engine_op, label) = match op {
            CoreBooleanPathOp::Union => (BooleanPathOp::Union, "Boolean Union"),
            CoreBooleanPathOp::Subtract => (BooleanPathOp::Subtract, "Boolean Subtract"),
            CoreBooleanPathOp::Intersect => (BooleanPathOp::Intersect, "Boolean Intersect"),
            CoreBooleanPathOp::Exclude => (BooleanPathOp::Exclude, "Boolean Exclude"),
        };
        let insert_pos = before
            .iter()
            .position(|it| seen.contains(&it.id))
            .unwrap_or(before.len());
        let mut next_id = self.next_vector_item_id;
        let result_paths =
            boolean_vector_paths(&closed_targets, engine_op, &mut next_id, width, height);
        self.next_vector_item_id = next_id;

        let mut after: Vec<VectorShapeItem> = before
            .iter()
            .filter(|it| !seen.contains(&it.id))
            .cloned()
            .collect();
        let pos = insert_pos.min(after.len());
        for (offset, item) in result_paths.into_iter().enumerate() {
            after.insert(pos + offset, item);
        }
        self.commit_vector_layer_patch(state, doc_id, lid, width, height, before, after, label);
        Ok(())
    }

    /// Expand (outline) a vector item's stroke into filled closed contour path(s).
    pub fn expand_vector_stroke_op(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        item_id: u64,
    ) -> Result<(), String> {
        let (doc_id, width, height, lid) =
            self.resolve_editable_vector_layer(state, doc_id, layer_id, "expand vector stroke")?;
        let before: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let item = before
            .iter()
            .find(|it| it.id == item_id)
            .ok_or_else(|| format!("Vector item {item_id} not found on layer {lid}"))?;
        if item.is_text() {
            return Err(format!("Cannot expand stroke on text item {item_id}"));
        }
        let mut next_id = self.next_vector_item_id;
        let generated = expand_vector_stroke(item, &mut next_id, width, height);
        if generated.is_empty() {
            return Err(format!(
                "Vector item {item_id} has no visible stroke to expand"
            ));
        }
        self.next_vector_item_id = next_id;

        let mut after = Vec::with_capacity(before.len() + generated.len());
        for it in &before {
            if it.id == item_id {
                after.extend(generated.clone());
            } else {
                after.push(it.clone());
            }
        }
        self.commit_vector_layer_patch(
            state,
            doc_id,
            lid,
            width,
            height,
            before,
            after,
            "Expand Vector Stroke",
        );
        Ok(())
    }

    /// Offset a closed vector item outward (`offset_px > 0`) or inward (`offset_px < 0`).
    pub fn offset_vector_path_op(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        item_id: u64,
        offset_px: f32,
    ) -> Result<(), String> {
        if !offset_px.is_finite() {
            return Err("offset_px must be finite".to_owned());
        }
        let px = offset_px.round() as i32;
        if px == 0 {
            return Err("offset_vector_path requires a non-zero offset_px".to_owned());
        }
        let (doc_id, width, height, lid) =
            self.resolve_editable_vector_layer(state, doc_id, layer_id, "offset vector path")?;
        let before: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let item = before
            .iter()
            .find(|it| it.id == item_id)
            .ok_or_else(|| format!("Vector item {item_id} not found on layer {lid}"))?;
        if item.is_text() {
            return Err(format!("Cannot offset text item {item_id}"));
        }
        let mut next_id = self.next_vector_item_id;
        let generated = offset_vector_path(item, &mut next_id, px, width, height);
        if generated.is_empty() {
            return Err(format!(
                "Offsetting vector item {item_id} by {px} px produced an empty path"
            ));
        }
        self.next_vector_item_id = next_id;

        let mut after = Vec::with_capacity(before.len() + generated.len());
        for it in &before {
            if it.id == item_id {
                after.extend(generated.clone());
            } else {
                after.push(it.clone());
            }
        }
        let label = format!("Offset Path ({px:+} px)");
        self.commit_vector_layer_patch(state, doc_id, lid, width, height, before, after, &label);
        Ok(())
    }

    /// Join two or more open vector paths by connecting their closest endpoints.
    pub fn join_vector_paths_op(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        item_ids: Vec<u64>,
    ) -> Result<(), String> {
        let (doc_id, width, height, lid) =
            self.resolve_editable_vector_layer(state, doc_id, layer_id, "join vector paths")?;
        let before: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let mut open_targets = Vec::new();
        for id in &item_ids {
            if !seen.insert(*id) {
                continue;
            }
            let item = before
                .iter()
                .find(|it| it.id == *id)
                .ok_or_else(|| format!("Vector item {id} not found on layer {lid}"))?;
            if item.closed || item.is_text() || item.nodes.is_empty() {
                return Err(format!(
                    "Vector item {id} must be an open non-text path to join"
                ));
            }
            open_targets.push(item.clone());
        }
        if open_targets.len() < 2 {
            return Err("Joining vector paths requires at least 2 open paths".to_owned());
        }
        let insert_pos = before
            .iter()
            .position(|it| seen.contains(&it.id))
            .unwrap_or(before.len());
        let mut merged = open_targets[0].clone();
        let mut next_id = self.next_vector_item_id;
        for next in &open_targets[1..] {
            let id = next_id;
            next_id += 1;
            merged = join_vector_paths(&merged, next, id)
                .ok_or_else(|| format!("Failed to join open vector paths on layer {lid}"))?;
        }
        self.next_vector_item_id = next_id;

        let mut after: Vec<VectorShapeItem> = before
            .iter()
            .filter(|it| !seen.contains(&it.id))
            .cloned()
            .collect();
        let pos = insert_pos.min(after.len());
        after.insert(pos, merged);
        self.commit_vector_layer_patch(
            state,
            doc_id,
            lid,
            width,
            height,
            before,
            after,
            "Join Vector Paths",
        );
        Ok(())
    }

    /// Cut (split) a vector path at anchor `node_idx`.
    pub fn cut_vector_path_op(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        item_id: u64,
        node_idx: usize,
    ) -> Result<(), String> {
        let (doc_id, width, height, lid) =
            self.resolve_editable_vector_layer(state, doc_id, layer_id, "cut vector path")?;
        let before: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let item = before
            .iter()
            .find(|it| it.id == item_id)
            .ok_or_else(|| format!("Vector item {item_id} not found on layer {lid}"))?;
        if item.is_text() {
            return Err(format!("Cannot cut text item {item_id}"));
        }
        let mut next_id = self.next_vector_item_id;
        let parts = cut_vector_path_at_node(item, node_idx, &mut next_id);
        if parts.is_empty() {
            return Err(format!(
                "Cannot cut vector item {item_id} at node {node_idx}"
            ));
        }
        self.next_vector_item_id = next_id;

        let mut after = Vec::with_capacity(before.len() + parts.len());
        for it in &before {
            if it.id == item_id {
                after.extend(parts.clone());
            } else {
                after.push(it.clone());
            }
        }
        self.commit_vector_layer_patch(
            state,
            doc_id,
            lid,
            width,
            height,
            before,
            after,
            "Cut Vector Path",
        );
        Ok(())
    }

    pub fn mutate_selection(
        &mut self,
        state: &mut AppState,
        label: &str,
        f: impl FnOnce(&mut SelectionMask, &DocumentTab, &Self),
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let mut mask = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| (**m).clone())
            .unwrap_or_else(|| SelectionMask::new_empty(doc.width, doc.height));
        let before = (!mask.is_empty()).then(|| mask.raw_mask().to_vec());
        f(&mut mask, &doc, self);
        let after = (!mask.is_empty()).then(|| mask.raw_mask().to_vec());
        if let Some(prev) = self.selections_by_doc.get(&doc.id)
            && !prev.is_empty()
            && mask.is_empty()
        {
            self.last_selections_by_doc.insert(doc.id, prev.clone());
        }
        if mask.is_empty() {
            self.selections_by_doc.remove(&doc.id);
        } else {
            self.selections_by_doc.insert(doc.id, Arc::new(mask));
        }
        self.bump_selection(doc.id);
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: label.to_owned(),
                deltas: vec![UndoDelta::SelectionPatch {
                    doc_id: doc.id,
                    before,
                    after,
                    width: doc.width,
                    height: doc.height,
                }],
            },
        );
        Ok(())
    }

    fn build_pixel_filter(spec: &FilterSpec) -> Box<dyn PixelFilter> {
        match spec {
            FilterSpec::Invert => Box::new(InvertFilter),
            FilterSpec::Desaturate => Box::new(DesaturateFilter),
            FilterSpec::AutoContrast => Box::new(AutoContrastFilter),
            FilterSpec::AutoLevels => Box::new(AutoLevelsFilter),
            FilterSpec::AutoColor => Box::new(AutoColorFilter),
            FilterSpec::BrightnessContrast {
                brightness,
                contrast,
            } => Box::new(BrightnessContrastFilter {
                brightness: *brightness,
                contrast: *contrast,
            }),
            FilterSpec::Hsl {
                hue_deg,
                saturation,
                lightness,
            } => Box::new(HslFilter {
                hue_deg: *hue_deg,
                saturation: *saturation,
                lightness: *lightness,
            }),
            FilterSpec::GaussianBlur { radius } => Box::new(GaussianBlurFilter {
                radius_x: *radius,
                radius_y: *radius,
            }),
            FilterSpec::BoxBlur { radius } => Box::new(BoxBlurFilter {
                radius_x: *radius as f32,
                radius_y: *radius as f32,
                iterations: 1,
            }),
            FilterSpec::MotionBlur {
                angle_deg,
                distance_px,
            } => Box::new(MotionBlurFilter {
                angle_deg: *angle_deg,
                distance: *distance_px as f32,
            }),
            FilterSpec::SurfaceBlur { radius, threshold } => Box::new(SurfaceBlurFilter {
                radius: *radius,
                threshold: *threshold,
            }),
            FilterSpec::Sharpen { amount, radius } => Box::new(SharpenFilter {
                amount: *amount,
                radius: *radius,
                threshold: 0,
            }),
            FilterSpec::UnsharpMask {
                amount_pct,
                radius_px,
                threshold,
            } => Box::new(UnsharpMaskFilter {
                amount: *amount_pct / 100.0,
                radius: *radius_px,
                threshold: *threshold,
            }),
            FilterSpec::HighPass { radius_px } => Box::new(HighPassFilter { radius: *radius_px }),
            FilterSpec::AddNoise {
                amount_pct,
                monochromatic,
                seed,
            } => Box::new(AddNoiseFilter {
                amount: *amount_pct / 100.0,
                monochromatic: *monochromatic,
                seed: *seed as u32,
            }),
            FilterSpec::Threshold { level } => Box::new(ThresholdFilter { level: *level }),
            FilterSpec::Posterize { levels } => Box::new(PosterizeFilter { levels: *levels }),
            FilterSpec::ColorBalance {
                shadows,
                midtones,
                highlights,
                preserve_luminosity,
            } => Box::new(ColorBalanceFilter {
                shadows: *shadows,
                midtones: *midtones,
                highlights: *highlights,
                preserve_luminosity: *preserve_luminosity,
            }),
        }
    }

    fn filter_spec_label(spec: &FilterSpec) -> &'static str {
        match spec {
            FilterSpec::Invert => "Invert",
            FilterSpec::Desaturate => "Desaturate",
            FilterSpec::AutoContrast => "Auto Contrast",
            FilterSpec::AutoLevels => "Auto Levels",
            FilterSpec::AutoColor => "Auto Color",
            FilterSpec::BrightnessContrast { .. } => "Brightness/Contrast",
            FilterSpec::Hsl { .. } => "Hue/Saturation",
            FilterSpec::GaussianBlur { .. } => "Gaussian Blur",
            FilterSpec::BoxBlur { .. } => "Box Blur",
            FilterSpec::MotionBlur { .. } => "Motion Blur",
            FilterSpec::SurfaceBlur { .. } => "Surface Blur",
            FilterSpec::Sharpen { .. } => "Sharpen",
            FilterSpec::UnsharpMask { .. } => "Unsharp Mask",
            FilterSpec::HighPass { .. } => "High Pass",
            FilterSpec::AddNoise { .. } => "Add Noise",
            FilterSpec::Threshold { .. } => "Threshold",
            FilterSpec::Posterize { .. } => "Posterize",
            FilterSpec::ColorBalance { .. } => "Color Balance",
        }
    }

    fn resolve_filter_layer_ids(
        doc: &DocumentTab,
        layer_id: Option<u64>,
        target: CoreFilterTarget,
    ) -> Result<Vec<u64>, String> {
        match target {
            CoreFilterTarget::AllLayers => {
                let ids: Vec<u64> = doc
                    .layers
                    .iter()
                    .filter(|l| {
                        l.kind.is_raster_paintable()
                            && !Self::is_layer_effectively_locked(&doc.layers, l)
                    })
                    .map(|l| l.id)
                    .collect();
                if ids.is_empty() {
                    Err("No editable raster layers found".to_owned())
                } else {
                    Ok(ids)
                }
            }
            CoreFilterTarget::ActiveLayer => {
                let active_id = layer_id.unwrap_or(doc.active_layer_id);
                let Some(active) = doc.layers.iter().find(|l| l.id == active_id) else {
                    return Err("Active layer not found".to_owned());
                };
                if active.kind.is_group() {
                    let sub = painter_protocol::layer_subtree_ids(&doc.layers, active_id);
                    let ids: Vec<u64> = doc
                        .layers
                        .iter()
                        .filter(|l| {
                            sub.contains(&l.id)
                                && l.kind.is_raster_paintable()
                                && !Self::is_layer_effectively_locked(&doc.layers, l)
                        })
                        .map(|l| l.id)
                        .collect();
                    if ids.is_empty() {
                        Err("Group contains no editable raster layers".to_owned())
                    } else {
                        Ok(ids)
                    }
                } else if active.kind.is_raster_paintable()
                    && !Self::is_layer_effectively_locked(&doc.layers, active)
                {
                    Ok(vec![active_id])
                } else {
                    Err("Active layer is not an editable raster layer".to_owned())
                }
            }
            CoreFilterTarget::SelectionMask => Ok(Vec::new()),
        }
    }

    fn take_layer_bufs(&mut self, layer_ids: &[u64], w: u32, h: u32) -> HashMap<u64, Vec<u8>> {
        let mut map = HashMap::with_capacity(layer_ids.len());
        for &lid in layer_ids {
            let buf = self.ensure_mut_layer_rgba(lid, w, h);
            map.insert(lid, std::mem::take(buf));
        }
        map
    }

    fn return_layer_bufs(&mut self, mut bufs: HashMap<u64, Vec<u8>>, w: u32, h: u32) {
        for (lid, buf) in bufs.drain() {
            self.layer_pixels.insert(lid, (w, h, Arc::new(buf)));
        }
    }

    pub fn apply_filter(
        &mut self,
        state: &mut AppState,
        spec: &FilterSpec,
        clip_to_selection: bool,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let target_ids = Self::resolve_filter_layer_ids(&doc, None, CoreFilterTarget::ActiveLayer)?;
        let filter_box = Self::build_pixel_filter(spec);

        let sel = if clip_to_selection {
            self.selections_by_doc.get(&doc.id).cloned()
        } else {
            None
        };
        let roi = sel.as_ref().and_then(|s| s.bounds()).unwrap_or(PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        });
        let mut deltas = Vec::new();
        for lid in target_ids {
            let alpha_locked = doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .is_some_and(|l| l.alpha_locked);
            let before_full = self
                .ensure_mut_layer_rgba(lid, doc.width, doc.height)
                .clone();
            let before_patch = extract_rgba_patch(&before_full, doc.width, roi);
            let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
            apply_filter_to_rgba_with_mask(
                filter_box.as_ref(),
                &before_full,
                dst,
                doc.width,
                doc.height,
                roi,
                sel.as_deref(),
                alpha_locked,
            );
            let after_patch = extract_rgba_patch(dst, doc.width, roi);
            if before_patch != after_patch {
                self.sync_surface_rect(lid, doc.width, roi);
                deltas.push(UndoDelta::PixelPatch(PixelPatchUndo {
                    doc_id: doc.id,
                    layer_id: lid,
                    rect: roi,
                    before: before_patch,
                    after: after_patch,
                }));
            }
        }
        if !deltas.is_empty() {
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Apply Filter".to_owned(),
                    deltas,
                },
            );
        }
        Ok(())
    }

    pub fn begin_filter_preview(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        apply_target: Option<CoreFilterTarget>,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        self.ensure_no_active_live_session(doc.id, "begin Filter Preview")?;

        let target = apply_target.unwrap_or(if state.quick_mask && layer_id.is_none() {
            CoreFilterTarget::SelectionMask
        } else {
            CoreFilterTarget::ActiveLayer
        });

        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };

        if target == CoreFilterTarget::SelectionMask {
            if let std::collections::hash_map::Entry::Vacant(e) =
                self.selections_by_doc.entry(doc.id)
            {
                if state.quick_mask {
                    e.insert(Arc::new(SelectionMask::new_empty(doc.width, doc.height)));
                } else {
                    return Err("No active selection mask to filter".to_owned());
                }
            }
            let sel = self
                .selections_by_doc
                .get(&doc.id)
                .ok_or_else(|| "No active selection mask to filter".to_owned())?;
            if sel.is_empty() && !state.quick_mask {
                return Err("No active selection mask to filter".to_owned());
            }
            let roi = sel.bounds().unwrap_or(full_rect);
            let session =
                FilterPreviewSession::begin_selection(doc.id, doc.width, doc.height, roi, sel);
            self.filter_preview_sessions.insert(
                doc.id,
                ActiveFilterPreviewSession {
                    session,
                    target_layer_ids: Vec::new(),
                    width: doc.width,
                    height: doc.height,
                    last_spec: None,
                },
            );
            return Ok(());
        }

        let target_layer_ids = Self::resolve_filter_layer_ids(&doc, layer_id, target)?;
        let targets: Vec<(u64, bool)> = target_layer_ids
            .iter()
            .map(|&lid| {
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                (lid, alpha_locked)
            })
            .collect();
        let has_sel = self
            .selections_by_doc
            .get(&doc.id)
            .is_some_and(|s| !s.is_empty());
        let roi = if has_sel {
            self.selections_by_doc
                .get(&doc.id)
                .and_then(|s| s.bounds())
                .unwrap_or(full_rect)
        } else {
            full_rect
        };
        let bufs = self.take_layer_bufs(&target_layer_ids, doc.width, doc.height);
        let session = FilterPreviewSession::begin_layers(
            doc.id, doc.width, doc.height, roi, has_sel, &targets, &bufs,
        );
        self.return_layer_bufs(bufs, doc.width, doc.height);
        self.filter_preview_sessions.insert(
            doc.id,
            ActiveFilterPreviewSession {
                session,
                target_layer_ids,
                width: doc.width,
                height: doc.height,
                last_spec: None,
            },
        );
        Ok(())
    }

    pub fn update_filter_preview(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        spec: FilterSpec,
        channel: Option<CoreChannelTarget>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let Some(active) = self.filter_preview_sessions.get(&doc_id) else {
            return Err("No active Filter Preview session".to_owned());
        };
        let targeting_selection = active.session.is_targeting_selection();
        let target_layer_ids = active.target_layer_ids.clone();
        let width = active.width;
        let height = active.height;

        let base_filter = Self::build_pixel_filter(&spec);
        if targeting_selection && !base_filter.supports_mask() {
            return Err(format!(
                "Filter '{}' does not support SelectionMask",
                Self::filter_spec_label(&spec)
            ));
        }
        let filter: Box<dyn PixelFilter> = match channel.unwrap_or(CoreChannelTarget::Rgb) {
            CoreChannelTarget::Rgb => base_filter,
            ch if !targeting_selection => Box::new(ChannelMaskedFilter {
                inner: base_filter,
                channel: ch,
            }),
            _ => base_filter,
        };

        let mut bufs = self.take_layer_bufs(&target_layer_ids, width, height);
        let dirty = {
            let active_mut = self
                .filter_preview_sessions
                .get_mut(&doc_id)
                .ok_or_else(|| "No active Filter Preview session".to_owned())?;
            active_mut.last_spec = Some(spec);
            let sel_mut = self.selections_by_doc.get_mut(&doc_id).map(Arc::make_mut);
            active_mut
                .session
                .apply_preview(filter.as_ref(), &mut bufs, sel_mut)
        };
        self.return_layer_bufs(bufs, width, height);

        for (lid, rect) in dirty {
            self.sync_surface_rect(lid, width, rect);
        }
        if targeting_selection {
            self.bump_selection(doc_id);
        }
        Ok(())
    }

    pub fn commit_filter_preview(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let active = self
            .filter_preview_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Filter Preview session".to_owned())?;

        let mut bufs = HashMap::with_capacity(active.target_layer_ids.len());
        for &lid in &active.target_layer_ids {
            let buf = self
                .ensure_mut_layer_rgba(lid, active.width, active.height)
                .clone();
            bufs.insert(lid, buf);
        }
        let sel_ref = self.selections_by_doc.get(&doc_id).map(|s| s.as_ref());
        let label = active
            .last_spec
            .as_ref()
            .map(|s| format!("Filter ({})", Self::filter_spec_label(s)))
            .unwrap_or_else(|| "Apply Filter".to_owned());
        let tx = active.session.commit_transaction(label, &bufs, sel_ref);
        if !tx.is_empty() {
            if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc_id) {
                d.dirty = true;
            }
            self.push_tx(state, tx);
        }
        Ok(())
    }

    pub fn cancel_filter_preview(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let active = self
            .filter_preview_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Filter Preview session".to_owned())?;

        let targeting_selection = active.session.is_targeting_selection();
        let mut bufs = self.take_layer_bufs(&active.target_layer_ids, active.width, active.height);
        let dirty = {
            let sel_mut = self.selections_by_doc.get_mut(&doc_id).map(Arc::make_mut);
            active.session.restore_all(&mut bufs, sel_mut)
        };
        self.return_layer_bufs(bufs, active.width, active.height);
        for (lid, rect) in dirty {
            self.sync_surface_rect(lid, active.width, rect);
        }
        if targeting_selection {
            self.bump_selection(doc_id);
        }
        Ok(())
    }

    pub fn resize_image_all(
        &mut self,
        state: &mut AppState,
        new_w: u32,
        new_h: u32,
        filter: ResampleFilter,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let dst_w = new_w.clamp(1, 16_384);
        let dst_h = new_h.clamp(1, 16_384);
        if dst_w == doc.width && dst_h == doc.height {
            return Ok(());
        }
        let sx = dst_w as f32 / doc.width.max(1) as f32;
        let sy = dst_h as f32 / doc.height.max(1) as f32;
        let mut layer_patches = Vec::new();
        let mut deltas = Vec::new();
        for l in &doc.layers {
            if l.kind == LayerNodeKind::Vector {
                let before: Vec<VectorShapeItem> = self
                    .vector_layers
                    .get(&l.id)
                    .map(|v| (**v).clone())
                    .unwrap_or_default();
                let mut after = before.clone();
                for it in &mut after {
                    scale_vector_item(it, [0.0, 0.0], sx, sy);
                }
                self.init_vector_layer(l.id, dst_w, dst_h, after.clone());
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: l.id,
                    before,
                    after,
                });
            } else if l.kind.is_raster_paintable() {
                let before = self
                    .ensure_mut_layer_rgba(l.id, doc.width, doc.height)
                    .clone();
                let after =
                    resize_image_rgba(&before, doc.width, doc.height, dst_w, dst_h, filter, None);
                self.set_paint_layer_pixels(l.id, dst_w, dst_h, after.clone());
                layer_patches.push((l.id, before, after));
            }
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before.as_ref().and_then(|raw| {
            let resized =
                resize_image_mask(raw, doc.width, doc.height, dst_w, dst_h, filter, false);
            let mut m = SelectionMask::new_empty(dst_w, dst_h);
            m.raw_mask_mut().copy_from_slice(&resized);
            m.rebuild_cache();
            if m.is_empty() {
                self.selections_by_doc.remove(&doc.id);
                None
            } else {
                let out = m.raw_mask().to_vec();
                self.selections_by_doc.insert(doc.id, Arc::new(m));
                Some(out)
            }
        });
        self.bump_selection(doc.id);
        if let Some(d) = state.active_document_mut() {
            d.width = dst_w;
            d.height = dst_h;
            d.dirty = true;
        }
        deltas.push(UndoDelta::DocumentGeometry {
            doc_id: doc.id,
            before_width: doc.width,
            before_height: doc.height,
            before_bg_rgba: doc.background_rgba,
            after_width: dst_w,
            after_height: dst_h,
            after_bg_rgba: doc.background_rgba,
            layers: layer_patches,
            selection_before: sel_before,
            selection_after: sel_after,
        });
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: format!("Image Size ({dst_w}×{dst_h})"),
                deltas,
            },
        );
        Ok(())
    }

    pub fn resize_canvas_all(
        &mut self,
        state: &mut AppState,
        new_w: u32,
        new_h: u32,
        anchor: [u8; 2],
        bg_override: Option<[u8; 4]>,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let dst_w = new_w.clamp(1, 16_384);
        let dst_h = new_h.clamp(1, 16_384);
        let after_bg = bg_override.unwrap_or(doc.background_rgba);
        let (ox, oy) = canvas_anchor_offset(
            doc.width,
            doc.height,
            dst_w,
            dst_h,
            f32::from(anchor[0].min(2)) * 0.5,
            f32::from(anchor[1].min(2)) * 0.5,
        );
        let mut layer_patches = Vec::new();
        let mut deltas = Vec::new();
        for l in &doc.layers {
            if l.kind == LayerNodeKind::Vector {
                let before: Vec<VectorShapeItem> = self
                    .vector_layers
                    .get(&l.id)
                    .map(|v| (**v).clone())
                    .unwrap_or_default();
                let mut after = before.clone();
                for it in &mut after {
                    translate_vector_item(it, ox as f32, oy as f32);
                }
                self.init_vector_layer(l.id, dst_w, dst_h, after.clone());
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: l.id,
                    before,
                    after,
                });
            } else if l.kind.is_raster_paintable() {
                let before = self
                    .ensure_mut_layer_rgba(l.id, doc.width, doc.height)
                    .clone();
                let after = resize_canvas_rgba(
                    &before,
                    doc.width,
                    doc.height,
                    dst_w,
                    dst_h,
                    ox,
                    oy,
                    [0, 0, 0, 0],
                );
                self.set_paint_layer_pixels(l.id, dst_w, dst_h, after.clone());
                layer_patches.push((l.id, before, after));
            }
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before.as_ref().and_then(|raw| {
            let resized = resize_canvas_mask(raw, doc.width, doc.height, dst_w, dst_h, ox, oy);
            let mut m = SelectionMask::new_empty(dst_w, dst_h);
            m.raw_mask_mut().copy_from_slice(&resized);
            m.rebuild_cache();
            if m.is_empty() {
                self.selections_by_doc.remove(&doc.id);
                None
            } else {
                let out = m.raw_mask().to_vec();
                self.selections_by_doc.insert(doc.id, Arc::new(m));
                Some(out)
            }
        });
        self.bump_selection(doc.id);
        if let Some(d) = state.active_document_mut() {
            d.width = dst_w;
            d.height = dst_h;
            d.background_rgba = after_bg;
            d.dirty = true;
        }
        deltas.push(UndoDelta::DocumentGeometry {
            doc_id: doc.id,
            before_width: doc.width,
            before_height: doc.height,
            before_bg_rgba: doc.background_rgba,
            after_width: dst_w,
            after_height: dst_h,
            after_bg_rgba: after_bg,
            layers: layer_patches,
            selection_before: sel_before,
            selection_after: sel_after,
        });
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: format!("Canvas Size ({dst_w}×{dst_h})"),
                deltas,
            },
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_crop(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        x: Option<i32>,
        y: Option<i32>,
        width: Option<u32>,
        height: Option<u32>,
        delete_cropped_pixels: bool,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        self.ensure_no_active_live_session(doc.id, "begin Crop")?;
        let cx = x.unwrap_or(0);
        let cy = y.unwrap_or(0);
        let cw = width.unwrap_or(doc.width);
        let ch = height.unwrap_or(doc.height);
        if cw == 0 || ch == 0 {
            return Err("Crop width and height must be non-zero".to_owned());
        }
        if PixelRect::from_clamped(
            cx,
            cy,
            cx.saturating_add(cw as i32),
            cy.saturating_add(ch as i32),
            doc.width,
            doc.height,
        )
        .is_none()
        {
            return Err("Crop rectangle does not overlap document".to_owned());
        }
        self.crop_sessions.insert(
            doc.id,
            ActiveCropSession {
                doc_id: doc.id,
                doc_width: doc.width,
                doc_height: doc.height,
                x: cx,
                y: cy,
                width: cw,
                height: ch,
                angle_deg: 0.0,
                delete_cropped_pixels,
            },
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_crop(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        x: Option<i32>,
        y: Option<i32>,
        width: Option<u32>,
        height: Option<u32>,
        angle_deg: Option<f32>,
        delete_cropped_pixels: Option<bool>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let Some(active) = self.crop_sessions.get_mut(&doc_id) else {
            return Err("No active Crop session".to_owned());
        };
        let nx = x.unwrap_or(active.x);
        let ny = y.unwrap_or(active.y);
        let nw = width.unwrap_or(active.width);
        let nh = height.unwrap_or(active.height);
        let na = angle_deg.unwrap_or(active.angle_deg);
        let ndel = delete_cropped_pixels.unwrap_or(active.delete_cropped_pixels);
        if !na.is_finite() {
            return Err("Crop angle_deg must be finite".to_owned());
        }
        if nw == 0 || nh == 0 {
            return Err("Crop width and height must be non-zero".to_owned());
        }
        if PixelRect::from_clamped(
            nx,
            ny,
            nx.saturating_add(nw as i32),
            ny.saturating_add(nh as i32),
            active.doc_width,
            active.doc_height,
        )
        .is_none()
        {
            return Err("Crop rectangle does not overlap document".to_owned());
        }
        active.x = nx;
        active.y = ny;
        active.width = nw;
        active.height = nh;
        active.angle_deg = na;
        active.delete_cropped_pixels = ndel;
        Ok(())
    }

    pub fn commit_crop(&mut self, state: &mut AppState, doc_id: Option<u64>) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let active = self
            .crop_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Crop session".to_owned())?;
        let doc = state
            .documents
            .iter()
            .find(|d| d.id == doc_id)
            .ok_or_else(|| format!("Document {doc_id} not found"))?;
        let rect = PixelRect::from_clamped(
            active.x,
            active.y,
            active.x.saturating_add(active.width as i32),
            active.y.saturating_add(active.height as i32),
            doc.width,
            doc.height,
        )
        .ok_or_else(|| "Crop rectangle does not overlap document".to_owned())?;
        if rect.x0 == 0
            && rect.y0 == 0
            && rect.width() == doc.width
            && rect.height() == doc.height
            && active.angle_deg.abs() <= 1e-4
        {
            return Ok(());
        }
        self.crop_document_by_id(
            state,
            Some(doc_id),
            active.x,
            active.y,
            active.width,
            active.height,
            active.angle_deg,
        )
    }

    pub fn cancel_crop(&mut self, state: &AppState, doc_id: Option<u64>) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        if self.crop_sessions.remove(&doc_id).is_none() {
            return Err("No active Crop session".to_owned());
        }
        Ok(())
    }

    pub fn begin_layer_style_preview(
        &mut self,
        state: &AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        self.ensure_no_active_live_session(doc.id, "begin Layer Style Preview")?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        self.layer_style_sessions.insert(
            doc.id,
            ActiveLayerStyleSession {
                doc_id: doc.id,
                layer_id: lid,
                before_style: layer.style.clone(),
            },
        );
        Ok(())
    }

    pub fn update_layer_style_preview(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        style: Option<LayerStyleConfig>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let layer_id = self
            .layer_style_sessions
            .get(&doc_id)
            .map(|s| s.layer_id)
            .ok_or_else(|| "No active Layer Style Preview session".to_owned())?;
        let doc = state
            .documents
            .iter_mut()
            .find(|d| d.id == doc_id)
            .ok_or_else(|| format!("Document {doc_id} not found"))?;
        let layer = doc
            .layers
            .iter_mut()
            .find(|l| l.id == layer_id)
            .ok_or_else(|| format!("Layer {layer_id} not found"))?;
        layer.style = style.filter(LayerStyleConfig::has_any_effect);
        self.bump_layer(layer_id);
        Ok(())
    }

    pub fn commit_layer_style_preview(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let session = self
            .layer_style_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Layer Style Preview session".to_owned())?;
        let (opacity, fill, blend_mode, after_style) = {
            let doc = state
                .documents
                .iter_mut()
                .find(|d| d.id == doc_id)
                .ok_or_else(|| format!("Document {doc_id} not found"))?;
            let layer = doc
                .layers
                .iter()
                .find(|l| l.id == session.layer_id)
                .ok_or_else(|| format!("Layer {} not found", session.layer_id))?;
            if session.before_style != layer.style {
                doc.dirty = true;
            }
            (
                layer.opacity_pct,
                layer.fill_pct,
                layer.blend_mode,
                layer.style.clone(),
            )
        };
        if session.before_style != after_style {
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id,
                    label: "Layer Style".to_owned(),
                    deltas: vec![UndoDelta::LayerStyle {
                        layer_id: session.layer_id,
                        before_opacity: opacity,
                        before_fill: fill,
                        before_blend: blend_mode,
                        before_style: session.before_style,
                        after_opacity: opacity,
                        after_fill: fill,
                        after_blend: blend_mode,
                        after_style,
                    }],
                },
            );
        }
        self.bump_layer(session.layer_id);
        Ok(())
    }

    pub fn cancel_layer_style_preview(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
    ) -> Result<(), String> {
        let doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let session = self
            .layer_style_sessions
            .remove(&doc_id)
            .ok_or_else(|| "No active Layer Style Preview session".to_owned())?;
        if let Some(doc) = state.documents.iter_mut().find(|d| d.id == doc_id)
            && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == session.layer_id)
        {
            layer.style = session.before_style;
        }
        self.bump_layer(session.layer_id);
        Ok(())
    }

    fn rotated_crop_rgba(
        src: &[u8],
        src_w: u32,
        src_h: u32,
        rect: PixelRect,
        angle_deg: f32,
    ) -> Vec<u8> {
        let dst_w = rect.width();
        let dst_h = rect.height();
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
        if src.len() < (src_w as usize) * (src_h as usize) * 4 {
            return out;
        }
        let cx = rect.x0 as f32 + dst_w as f32 * 0.5;
        let cy = rect.y0 as f32 + dst_h as f32 * 0.5;
        let theta = angle_deg.to_radians();
        let cos_t = theta.cos();
        let sin_t = theta.sin();
        let sw_i = src_w as i32;
        let sh_i = src_h as i32;
        let sw_u = src_w as usize;

        for dy in 0..dst_h {
            let oy = dy as f32 + 0.5 - dst_h as f32 * 0.5;
            for dx in 0..dst_w {
                let ox = dx as f32 + 0.5 - dst_w as f32 * 0.5;
                let sx = cx + ox * cos_t + oy * sin_t - 0.5;
                let sy = cy - ox * sin_t + oy * cos_t - 0.5;
                let ix = sx.floor() as i32;
                let iy = sy.floor() as i32;
                let fx = sx - ix as f32;
                let fy = sy - iy as f32;
                let weights = [
                    (ix, iy, (1.0 - fx) * (1.0 - fy)),
                    (ix + 1, iy, fx * (1.0 - fy)),
                    (ix, iy + 1, (1.0 - fx) * fy),
                    (ix + 1, iy + 1, fx * fy),
                ];
                let mut pr = 0.0f32;
                let mut pg = 0.0f32;
                let mut pb = 0.0f32;
                let mut pa = 0.0f32;
                for (nx, ny, w) in weights {
                    if nx >= 0 && ny >= 0 && nx < sw_i && ny < sh_i {
                        let off = ((ny as usize) * sw_u + (nx as usize)) * 4;
                        let a = f32::from(src[off + 3]);
                        pr += f32::from(src[off]) * a * w;
                        pg += f32::from(src[off + 1]) * a * w;
                        pb += f32::from(src[off + 2]) * a * w;
                        pa += a * w;
                    }
                }
                let d_off = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;
                if pa > 1e-5 {
                    out[d_off] = (pr / pa).round().clamp(0.0, 255.0) as u8;
                    out[d_off + 1] = (pg / pa).round().clamp(0.0, 255.0) as u8;
                    out[d_off + 2] = (pb / pa).round().clamp(0.0, 255.0) as u8;
                    out[d_off + 3] = pa.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    }

    fn rotated_crop_mask(
        src: &[u8],
        src_w: u32,
        src_h: u32,
        rect: PixelRect,
        angle_deg: f32,
    ) -> Vec<u8> {
        let dst_w = rect.width();
        let dst_h = rect.height();
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize)];
        if src.len() < (src_w as usize) * (src_h as usize) {
            return out;
        }
        let cx = rect.x0 as f32 + dst_w as f32 * 0.5;
        let cy = rect.y0 as f32 + dst_h as f32 * 0.5;
        let theta = angle_deg.to_radians();
        let cos_t = theta.cos();
        let sin_t = theta.sin();
        let sw_i = src_w as i32;
        let sh_i = src_h as i32;
        let sw_u = src_w as usize;

        for dy in 0..dst_h {
            let oy = dy as f32 + 0.5 - dst_h as f32 * 0.5;
            for dx in 0..dst_w {
                let ox = dx as f32 + 0.5 - dst_w as f32 * 0.5;
                let sx = cx + ox * cos_t + oy * sin_t - 0.5;
                let sy = cy - ox * sin_t + oy * cos_t - 0.5;
                let ix = sx.floor() as i32;
                let iy = sy.floor() as i32;
                let fx = sx - ix as f32;
                let fy = sy - iy as f32;
                let weights = [
                    (ix, iy, (1.0 - fx) * (1.0 - fy)),
                    (ix + 1, iy, fx * (1.0 - fy)),
                    (ix, iy + 1, (1.0 - fx) * fy),
                    (ix + 1, iy + 1, fx * fy),
                ];
                let mut acc = 0.0f32;
                for (nx, ny, w) in weights {
                    if nx >= 0 && ny >= 0 && nx < sw_i && ny < sh_i {
                        acc += f32::from(src[(ny as usize) * sw_u + (nx as usize)]) * w;
                    }
                }
                out[(dy as usize) * (dst_w as usize) + (dx as usize)] =
                    acc.round().clamp(0.0, 255.0) as u8;
            }
        }
        out
    }

    pub fn crop_document(
        &mut self,
        state: &mut AppState,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        self.crop_document_by_id(state, None, x, y, width, height, 0.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn crop_document_by_id(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        angle_deg: f32,
    ) -> Result<(), String> {
        let doc = doc_id
            .and_then(|id| state.documents.iter().find(|d| d.id == id))
            .or_else(|| state.active_document())
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        self.ensure_no_active_live_session(doc.id, "crop document")?;
        let rect = PixelRect::from_clamped(
            x,
            y,
            x.saturating_add(width as i32),
            y.saturating_add(height as i32),
            doc.width,
            doc.height,
        )
        .ok_or_else(|| "Crop rectangle does not overlap document".to_owned())?;
        let (dst_w, dst_h) = (rect.width(), rect.height());
        let is_rotated = angle_deg.abs() > 1e-4;
        let cx = rect.x0 as f32 + dst_w as f32 * 0.5;
        let cy = rect.y0 as f32 + dst_h as f32 * 0.5;
        let theta = angle_deg.to_radians();
        let cos_t = theta.cos();
        let sin_t = theta.sin();

        let mut layer_patches = Vec::new();
        let mut deltas = Vec::new();
        for l in &doc.layers {
            if l.kind == LayerNodeKind::Vector {
                let before: Vec<VectorShapeItem> = self
                    .vector_layers
                    .get(&l.id)
                    .map(|v| (**v).clone())
                    .unwrap_or_default();
                let mut after = before.clone();
                for it in &mut after {
                    if is_rotated {
                        let map_pt = |p: [f32; 2]| {
                            let vx = p[0] - cx;
                            let vy = p[1] - cy;
                            [
                                dst_w as f32 * 0.5 + vx * cos_t - vy * sin_t,
                                dst_h as f32 * 0.5 + vx * sin_t + vy * cos_t,
                            ]
                        };
                        for n in &mut it.nodes {
                            n.pos = map_pt(n.pos);
                            n.handle_in = map_pt(n.handle_in);
                            n.handle_out = map_pt(n.handle_out);
                        }
                        it.live_shape = None;
                    } else {
                        translate_vector_item(it, -(rect.x0 as f32), -(rect.y0 as f32));
                    }
                }
                self.init_vector_layer(l.id, dst_w, dst_h, after.clone());
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: l.id,
                    before,
                    after,
                });
            } else if l.kind.is_raster_paintable() {
                let before = self
                    .ensure_mut_layer_rgba(l.id, doc.width, doc.height)
                    .clone();
                let after = if is_rotated {
                    Self::rotated_crop_rgba(&before, doc.width, doc.height, rect, angle_deg)
                } else {
                    crop_rgba(&before, doc.width, doc.height, rect).2
                };
                self.set_paint_layer_pixels(l.id, dst_w, dst_h, after.clone());
                layer_patches.push((l.id, before, after));
            }
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before.as_ref().and_then(|raw| {
            let cropped = if is_rotated {
                Self::rotated_crop_mask(raw, doc.width, doc.height, rect, angle_deg)
            } else {
                crop_mask(raw, doc.width, doc.height, rect).2
            };
            let mut m = SelectionMask::new_empty(dst_w, dst_h);
            m.raw_mask_mut().copy_from_slice(&cropped);
            m.rebuild_cache();
            if m.is_empty() {
                self.selections_by_doc.remove(&doc.id);
                None
            } else {
                let out = m.raw_mask().to_vec();
                self.selections_by_doc.insert(doc.id, Arc::new(m));
                Some(out)
            }
        });
        self.bump_selection(doc.id);
        if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
            d.width = dst_w;
            d.height = dst_h;
            d.dirty = true;
        }
        deltas.push(UndoDelta::DocumentGeometry {
            doc_id: doc.id,
            before_width: doc.width,
            before_height: doc.height,
            before_bg_rgba: doc.background_rgba,
            after_width: dst_w,
            after_height: dst_h,
            after_bg_rgba: doc.background_rgba,
            layers: layer_patches,
            selection_before: sel_before,
            selection_after: sel_after,
        });
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: format!("Crop ({dst_w}×{dst_h})"),
                deltas,
            },
        );
        Ok(())
    }

    pub fn transform_document(
        &mut self,
        state: &mut AppState,
        op: DocumentTransformOp,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let kind = match op {
            DocumentTransformOp::Rotate90Cw => QuickTransformKind::Rotate90Cw,
            DocumentTransformOp::Rotate90Ccw => QuickTransformKind::Rotate90Ccw,
            DocumentTransformOp::Rotate180 => QuickTransformKind::Rotate180,
            DocumentTransformOp::FlipHorizontal => QuickTransformKind::FlipHorizontal,
            DocumentTransformOp::FlipVertical => QuickTransformKind::FlipVertical,
        };
        let (dst_w, dst_h) = match kind {
            QuickTransformKind::Rotate90Cw | QuickTransformKind::Rotate90Ccw => {
                (doc.height, doc.width)
            }
            _ => (doc.width, doc.height),
        };
        let mut layer_patches = Vec::new();
        let mut deltas = Vec::new();
        for l in &doc.layers {
            if l.kind == LayerNodeKind::Vector {
                let before: Vec<VectorShapeItem> = self
                    .vector_layers
                    .get(&l.id)
                    .map(|v| (**v).clone())
                    .unwrap_or_default();
                let mut after = before.clone();
                if matches!(
                    kind,
                    QuickTransformKind::Rotate90Cw | QuickTransformKind::Rotate90Ccw
                ) {
                    for it in &mut after {
                        for n in &mut it.nodes {
                            let map_pt = |p: [f32; 2]| match kind {
                                QuickTransformKind::Rotate90Cw => [doc.height as f32 - p[1], p[0]],
                                _ => [p[1], doc.width as f32 - p[0]],
                            };
                            n.pos = map_pt(n.pos);
                            n.handle_in = map_pt(n.handle_in);
                            n.handle_out = map_pt(n.handle_out);
                        }
                        it.live_shape = None;
                    }
                } else {
                    quick_transform_vector_items(&mut after, &[], kind);
                }
                self.init_vector_layer(l.id, dst_w, dst_h, after.clone());
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: l.id,
                    before,
                    after,
                });
            } else if l.kind.is_raster_paintable() {
                let before = self
                    .ensure_mut_layer_rgba(l.id, doc.width, doc.height)
                    .clone();
                let (_, _, after) = quick_transform_rgba(&before, doc.width, doc.height, kind);
                self.set_paint_layer_pixels(l.id, dst_w, dst_h, after.clone());
                layer_patches.push((l.id, before, after));
            }
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before.as_ref().and_then(|raw| {
            let (_, _, xf) = quick_transform_mask(raw, doc.width, doc.height, kind);
            let mut m = SelectionMask::new_empty(dst_w, dst_h);
            m.raw_mask_mut().copy_from_slice(&xf);
            m.rebuild_cache();
            if m.is_empty() {
                self.selections_by_doc.remove(&doc.id);
                None
            } else {
                let out = m.raw_mask().to_vec();
                self.selections_by_doc.insert(doc.id, Arc::new(m));
                Some(out)
            }
        });
        self.bump_selection(doc.id);
        if let Some(d) = state.active_document_mut() {
            d.width = dst_w;
            d.height = dst_h;
            d.dirty = true;
        }
        deltas.push(UndoDelta::DocumentGeometry {
            doc_id: doc.id,
            before_width: doc.width,
            before_height: doc.height,
            before_bg_rgba: doc.background_rgba,
            after_width: dst_w,
            after_height: dst_h,
            after_bg_rgba: doc.background_rgba,
            layers: layer_patches,
            selection_before: sel_before,
            selection_after: sel_after,
        });
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: format!("Transform Document ({op:?})"),
                deltas,
            },
        );
        Ok(())
    }

    pub fn crop_to_selection(&mut self, state: &mut AppState) -> Result<(), String> {
        let doc_id = state
            .active_doc_id
            .ok_or_else(|| "No active document".to_owned())?;
        let bounds = self
            .selections_by_doc
            .get(&doc_id)
            .and_then(|m| m.bounds())
            .ok_or_else(|| "No active selection bounds to crop to".to_owned())?;
        self.crop_document(
            state,
            bounds.x0 as i32,
            bounds.y0 as i32,
            bounds.width(),
            bounds.height(),
        )
    }

    pub fn trim_transparent(&mut self, state: &mut AppState) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let comp = self.composite_document_rgba(&doc, false);
        let bounds = non_transparent_bounds(&comp, doc.width, doc.height)
            .ok_or_else(|| "Document contains only transparent pixels".to_owned())?;
        if bounds.x0 == 0 && bounds.y0 == 0 && bounds.x1 == doc.width && bounds.y1 == doc.height {
            return Ok(());
        }
        self.crop_document(
            state,
            bounds.x0 as i32,
            bounds.y0 as i32,
            bounds.width(),
            bounds.height(),
        )
    }

    pub fn duplicate_active_document(
        &mut self,
        state: &mut AppState,
        next_doc_id: &mut u64,
        next_layer_id: &mut u64,
        title: Option<String>,
    ) -> Result<(), String> {
        let src = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let new_doc_id = *next_doc_id;
        *next_doc_id += 1;

        let mut id_map = HashMap::new();
        let mut new_layers = Vec::with_capacity(src.layers.len());
        for layer in &src.layers {
            let new_lid = *next_layer_id;
            *next_layer_id += 1;
            id_map.insert(layer.id, new_lid);
            let mut copy = layer.clone();
            copy.id = new_lid;
            if let Some(items) = self.vector_layers.get(&layer.id).cloned() {
                let mut vec_copy = (*items).clone();
                for it in &mut vec_copy {
                    it.id = self.next_vector_item_id;
                    self.next_vector_item_id += 1;
                }
                self.init_vector_layer(new_lid, src.width, src.height, vec_copy);
            } else if let Some((w, h, px)) = self.layer_pixels.get(&layer.id).cloned() {
                self.layer_pixels.insert(new_lid, (w, h, px));
                if let Some(surf) = self.layer_surfaces.get(&layer.id).cloned() {
                    self.layer_surfaces.insert(new_lid, surf);
                } else {
                    self.layer_surfaces
                        .insert(new_lid, Arc::new(TiledSurface::new()));
                }
                self.bump_layer(new_lid);
            } else if layer.kind.is_raster_paintable() {
                self.init_empty_paint_layer(new_lid, src.width, src.height);
            }
            new_layers.push(copy);
        }

        for layer in &mut new_layers {
            layer.parent_id = layer
                .parent_id
                .and_then(|pid| id_map.get(&pid).copied())
                .filter(|&pid| pid != layer.id);
            layer.clone_source_id = layer
                .clone_source_id
                .and_then(|sid| id_map.get(&sid).copied());
        }

        let new_active_layer_id = id_map
            .get(&src.active_layer_id)
            .copied()
            .or_else(|| new_layers.first().map(|l| l.id))
            .unwrap_or(0);
        let new_selected_layer_ids = src
            .selected_layer_ids
            .iter()
            .filter_map(|id| id_map.get(id).copied())
            .collect();

        if let Some(mask) = self.selections_by_doc.get(&src.id).cloned() {
            self.selections_by_doc.insert(new_doc_id, mask);
            self.bump_selection(new_doc_id);
        }

        let doc_title = title.unwrap_or_else(|| format!("{} Copy", src.title));
        let duplicated = DocumentTab {
            id: new_doc_id,
            title: doc_title.clone(),
            file_path: None,
            import_path: None,
            active_layer_id: new_active_layer_id,
            selected_layer_ids: new_selected_layer_ids,
            dirty: true,
            layers: new_layers,
            ..src
        };
        state.documents.push(duplicated);
        state.active_doc_id = Some(new_doc_id);
        state
            .history_entries
            .push(format!("Duplicate Document: {doc_title}"));
        Ok(())
    }

    pub fn clear_active_layer(
        &mut self,
        state: &mut AppState,
        layer_id: Option<u64>,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }
        if layer.alpha_locked {
            return Err("Layer alpha is locked".to_owned());
        }
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .cloned();
        let roi = sel.as_ref().and_then(|m| m.bounds()).unwrap_or(PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        });
        let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
        let before = extract_rgba_patch(dst, doc.width, roi);
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let idx = (y as usize) * (doc.width as usize) + (x as usize);
                let sel_a = sel.as_ref().map_or(255u8, |m| m.raw_mask()[idx]);
                if sel_a == 0 {
                    continue;
                }
                let off = idx * 4;
                if sel_a == 255 {
                    dst[off] = 0;
                    dst[off + 1] = 0;
                    dst[off + 2] = 0;
                    dst[off + 3] = 0;
                } else {
                    let keep = 255u16 - u16::from(sel_a);
                    let new_a = ((u16::from(dst[off + 3]) * keep + 127) / 255) as u8;
                    if new_a == 0 {
                        dst[off] = 0;
                        dst[off + 1] = 0;
                        dst[off + 2] = 0;
                    }
                    dst[off + 3] = new_a;
                }
            }
        }
        let after = extract_rgba_patch(dst, doc.width, roi);
        if before != after {
            self.sync_surface_rect(lid, doc.width, roi);
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Clear".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                        doc_id: doc.id,
                        layer_id: lid,
                        rect: roi,
                        before,
                        after,
                    })],
                },
            );
        }
        Ok(())
    }

    pub fn fill_layer_with_color(
        &mut self,
        state: &mut AppState,
        layer_id: Option<u64>,
        rgba: Option<[u8; 4]>,
        opacity_pct: Option<u8>,
        blend_mode: Option<BlendMode>,
        preserve_transparency: bool,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }
        let fill_rgba =
            rgba.unwrap_or([state.fg_color[0], state.fg_color[1], state.fg_color[2], 255]);
        let op = f32::from(opacity_pct.unwrap_or(100).min(100)) / 100.0;
        let base_a = (f32::from(fill_rgba[3]) / 255.0) * op;
        if base_a <= 0.0001 {
            return Ok(());
        }
        let bm = blend_mode.unwrap_or(BlendMode::Normal);
        let alpha_locked = layer.alpha_locked || preserve_transparency;
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .cloned();
        let roi = sel.as_ref().and_then(|m| m.bounds()).unwrap_or(PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        });
        let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
        let before = extract_rgba_patch(dst, doc.width, roi);
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let idx = (y as usize) * (doc.width as usize) + (x as usize);
                let sel_a = sel
                    .as_ref()
                    .map_or(1.0, |m| f32::from(m.raw_mask()[idx]) / 255.0);
                if sel_a <= 0.0001 {
                    continue;
                }
                let off = idx * 4;
                let px = [dst[off], dst[off + 1], dst[off + 2], dst[off + 3]];
                let out = composite_stroke_pixel(
                    px,
                    [fill_rgba[0], fill_rgba[1], fill_rgba[2]],
                    base_a * sel_a,
                    bm,
                    alpha_locked,
                    false,
                );
                dst[off..off + 4].copy_from_slice(&out);
            }
        }
        let after = extract_rgba_patch(dst, doc.width, roi);
        if before != after {
            self.sync_surface_rect(lid, doc.width, roi);
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Fill".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                        doc_id: doc.id,
                        layer_id: lid,
                        rect: roi,
                        before,
                        after,
                    })],
                },
            );
        }
        Ok(())
    }

    pub fn reselect(&mut self, state: &mut AppState) -> Result<(), String> {
        let doc_id = state
            .active_doc_id
            .ok_or_else(|| "No active document".to_owned())?;
        let Some(prev) = self.last_selections_by_doc.get(&doc_id).cloned() else {
            return Err("No previous selection to restore".to_owned());
        };
        if prev.is_empty() {
            return Err("No previous selection to restore".to_owned());
        }
        self.mutate_selection(state, "Reselect", |mask, doc, _| {
            if prev.width() == doc.width && prev.height() == doc.height {
                mask.raw_mask_mut().copy_from_slice(prev.raw_mask());
                mask.rebuild_cache();
            }
        })
    }

    pub fn flatten_image(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let before = self.snapshot_layer_stack(&doc);
        let merged = self.composite_document_rgba(&doc, true);
        let flat_id = *next_layer_id;
        *next_layer_id += 1;
        let flat_layer = LayerItem::new_of_kind(flat_id, LayerNodeKind::Paint, "Flattened", None);
        self.set_paint_layer_pixels(flat_id, doc.width, doc.height, merged.clone());
        let after = LayerStackSnapshot {
            layers: vec![flat_layer.clone()],
            active_layer_id: flat_id,
            content: vec![AddedLayerContent {
                layer: flat_layer.clone(),
                pixels: Some((doc.width, doc.height, merged)),
                vector_items: None,
            }],
        };
        if let Some(d) = state.active_document_mut() {
            d.layers = vec![flat_layer];
            d.active_layer_id = flat_id;
            d.selected_layer_ids.clear();
            d.background_rgba = [0, 0, 0, 0];
            d.dirty = true;
        }
        self.prune_orphan_layers(state);
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: "Flatten Image".to_owned(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            },
        );
        Ok(())
    }

    pub fn merge_visible_layers(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let before = self.snapshot_layer_stack(&doc);
        let merged = self.composite_document_rgba(&doc, false);
        let merged_id = *next_layer_id;
        *next_layer_id += 1;
        let merged_layer =
            LayerItem::new_of_kind(merged_id, LayerNodeKind::Paint, "Merged Visible", None);
        self.set_paint_layer_pixels(merged_id, doc.width, doc.height, merged.clone());
        let mut new_layers = vec![merged_layer.clone()];
        for l in &doc.layers {
            if !l.visible && l.parent_id.is_none() {
                let sub = painter_protocol::layer_subtree_ids(&doc.layers, l.id);
                for item in &doc.layers {
                    if sub.contains(&item.id) {
                        new_layers.push(item.clone());
                    }
                }
            }
        }
        let after = self.snapshot_layer_stack_with(&doc, &new_layers, merged_id);
        if let Some(d) = state.active_document_mut() {
            d.layers = new_layers;
            d.active_layer_id = merged_id;
            d.selected_layer_ids.clear();
            d.dirty = true;
        }
        self.prune_orphan_layers(state);
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: "Merge Visible".to_owned(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            },
        );
        Ok(())
    }

    fn is_pure_mergeable_vector_layer(&self, doc: &DocumentTab, layer: &LayerItem) -> bool {
        layer.kind == LayerNodeKind::Vector
            && !layer.has_mask
            && !has_live_layer_effects(std::slice::from_ref(layer))
            && painter_protocol::layer_subtree_ids(&doc.layers, layer.id).len() == 1
    }

    fn combine_vector_layers_items(
        &mut self,
        doc: &DocumentTab,
        ordered_layer_ids_bottom_to_top: &[u64],
        target_id: u64,
    ) -> Vec<VectorShapeItem> {
        let mut out = Vec::new();
        let mut used_ids = std::collections::BTreeSet::new();
        for &lid in ordered_layer_ids_bottom_to_top {
            let layer_meta = doc.layers.iter().find(|l| l.id == lid);
            let layer_vis = layer_meta.is_none_or(|l| l.visible);
            let layer_op = layer_meta.map_or(100, |l| l.opacity_pct);
            let items = self
                .vector_layers
                .get(&lid)
                .map(|arc| (**arc).clone())
                .unwrap_or_default();
            for mut item in items {
                if lid != target_id {
                    item.visible = item.visible && layer_vis;
                    item.opacity_pct = ((u16::from(item.opacity_pct) * u16::from(layer_op) + 50)
                        / 100)
                        .min(100) as u8;
                }
                if !used_ids.insert(item.id) {
                    item.id = self.next_vector_item_id;
                    self.next_vector_item_id += 1;
                    used_ids.insert(item.id);
                }
                out.push(item);
            }
        }
        out
    }

    fn render_isolated_subtree(
        &self,
        doc: &DocumentTab,
        root_id: u64,
        ids: &[u64],
        neutralize_root: bool,
    ) -> Vec<u8> {
        let mut stack: Vec<LayerItem> = doc
            .layers
            .iter()
            .filter(|layer| ids.contains(&layer.id))
            .cloned()
            .collect();
        for layer in &mut stack {
            if layer.parent_id.is_some_and(|pid| !ids.contains(&pid)) {
                layer.parent_id = None;
            }
            if neutralize_root && layer.id == root_id {
                layer.opacity_pct = 100;
                layer.fill_pct = 100;
                layer.blend_mode = BlendMode::Normal;
                layer.inherit_alpha = false;
            }
        }
        composite_with_layer_effects(doc.width, doc.height, &stack, |lid| {
            self.layer_pixels
                .get(&lid)
                .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                .map(|(_, _, pixels)| pixels.as_slice())
        })
    }

    pub fn merge_layer_down(&mut self, state: &mut AppState, id: u64) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let pos = doc
            .layers
            .iter()
            .position(|l| l.id == id)
            .ok_or_else(|| format!("Layer {id} not found"))?;
        let source = &doc.layers[pos];
        if Self::is_layer_effectively_locked(&doc.layers, source) || source.kind.is_mask() {
            return Err("Source layer cannot be merged down".to_owned());
        }
        let parent = source.parent_id;
        let below_pos = ((pos + 1)..doc.layers.len())
            .find(|&idx| {
                let b = &doc.layers[idx];
                b.parent_id == parent
                    && !b.kind.is_mask()
                    && !Self::is_layer_effectively_locked(&doc.layers, b)
            })
            .ok_or_else(|| "No editable layer below to merge into".to_owned())?;
        let target = &doc.layers[below_pos];
        let below_id = target.id;
        let before = self.snapshot_layer_stack(&doc);

        let src_sub = painter_protocol::layer_subtree_ids(&doc.layers, id);
        let dst_sub = painter_protocol::layer_subtree_ids(&doc.layers, below_id);

        if self.is_pure_mergeable_vector_layer(&doc, source)
            && self.is_pure_mergeable_vector_layer(&doc, target)
        {
            let merged_items = self.combine_vector_layers_items(&doc, &[below_id, id], below_id);
            let mut remaining: Vec<LayerItem> = doc
                .layers
                .iter()
                .filter(|l| {
                    !src_sub.contains(&l.id) && !(dst_sub.contains(&l.id) && l.id != below_id)
                })
                .cloned()
                .collect();
            if let Some(merged_target) = remaining.iter_mut().find(|l| l.id == below_id) {
                merged_target.kind = LayerNodeKind::Vector;
                merged_target.has_mask = false;
                merged_target.mask_effect = None;
                merged_target.clone_source_id = None;
                merged_target.fill_rgba = None;
            }
            self.init_vector_layer(below_id, doc.width, doc.height, merged_items);
            let after = self.snapshot_layer_stack_with(&doc, &remaining, below_id);
            if let Some(d) = state.active_document_mut() {
                d.layers = remaining;
                d.active_layer_id = below_id;
                d.selected_layer_ids.clear();
                d.dirty = true;
            }
            self.prune_orphan_layers(state);
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Merge Down".to_owned(),
                    deltas: vec![UndoDelta::LayerStack { before, after }],
                },
            );
            return Ok(());
        }

        let target_pixels = self.render_isolated_subtree(&doc, below_id, &dst_sub, true);
        let source_pixels = self.render_isolated_subtree(&doc, id, &src_sub, false);
        let clip_alpha = source.inherit_alpha.then_some(target_pixels.as_slice());
        let merged_rgba = composite_layers_below_with_source(
            &target_pixels,
            &source_pixels,
            clip_alpha,
            source.blend_mode,
        );

        let mut remaining: Vec<LayerItem> = doc
            .layers
            .iter()
            .filter(|l| !src_sub.contains(&l.id) && !(dst_sub.contains(&l.id) && l.id != below_id))
            .cloned()
            .collect();
        if let Some(merged_target) = remaining.iter_mut().find(|l| l.id == below_id) {
            merged_target.kind = LayerNodeKind::Paint;
            merged_target.has_mask = false;
            merged_target.mask_effect = None;
            merged_target.clone_source_id = None;
            merged_target.fill_rgba = None;
            merged_target.style = None;
        }
        self.vector_layers.remove(&below_id);
        self.set_paint_layer_pixels(below_id, doc.width, doc.height, merged_rgba);

        let after = self.snapshot_layer_stack_with(&doc, &remaining, below_id);
        if let Some(d) = state.active_document_mut() {
            d.layers = remaining;
            d.active_layer_id = below_id;
            d.selected_layer_ids.clear();
            d.dirty = true;
        }
        self.prune_orphan_layers(state);
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: "Merge Down".to_owned(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            },
        );
        Ok(())
    }

    pub fn rasterize_layer(
        &mut self,
        state: &mut AppState,
        layer_id: Option<u64>,
    ) -> Result<(), String> {
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .cloned()
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if layer.kind != LayerNodeKind::Vector
            || Self::is_layer_effectively_locked(&doc.layers, &layer)
        {
            return Err(format!("Layer {lid} is not an editable Vector layer"));
        }
        let vec_items: Vec<VectorShapeItem> = self
            .vector_layers
            .get(&lid)
            .map(|v| (**v).clone())
            .unwrap_or_default();
        let raster_rgba = render_vector_layer_rgba_with_text(
            &vec_items,
            doc.width,
            doc.height,
            rasterize_core_vector_text,
        );
        let before_content = AddedLayerContent {
            layer: layer.clone(),
            pixels: Some((doc.width, doc.height, raster_rgba.clone())),
            vector_items: Some(vec_items),
        };
        let mut after_layer = layer;
        after_layer.kind = LayerNodeKind::Paint;
        let after_content = AddedLayerContent {
            layer: after_layer.clone(),
            pixels: Some((doc.width, doc.height, raster_rgba.clone())),
            vector_items: None,
        };
        self.vector_layers.remove(&lid);
        self.set_paint_layer_pixels(lid, doc.width, doc.height, raster_rgba);
        if let Some(d) = state.active_document_mut()
            && let Some(slot) = d.layers.iter_mut().find(|l| l.id == lid)
        {
            *slot = after_layer;
            d.dirty = true;
        }
        self.push_tx(
            state,
            HistoryTransaction {
                doc_id: doc.id,
                label: "Rasterize Layer".to_owned(),
                deltas: vec![UndoDelta::RasterizedLayer {
                    before: Box::new(before_content),
                    after: Box::new(after_content),
                }],
            },
        );
        Ok(())
    }

    pub fn translate_layer(
        &mut self,
        state: &mut AppState,
        layer_id: Option<u64>,
        dx: i32,
        dy: i32,
    ) -> Result<(), String> {
        if dx == 0 && dy == 0 {
            return Ok(());
        }
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if Self::is_layer_effectively_locked(&doc.layers, layer) {
            return Err(format!("Layer {lid} is locked or hidden"));
        }
        if layer.kind == LayerNodeKind::Vector {
            let before: Vec<VectorShapeItem> = self
                .vector_layers
                .get(&lid)
                .map(|v| (**v).clone())
                .unwrap_or_default();
            let mut after = before.clone();
            for it in &mut after {
                translate_vector_item(it, dx as f32, dy as f32);
            }
            self.init_vector_layer(lid, doc.width, doc.height, after.clone());
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Move Vector Layer".to_owned(),
                    deltas: vec![UndoDelta::VectorLayerPatch {
                        doc_id: doc.id,
                        layer_id: lid,
                        before,
                        after,
                    }],
                },
            );
        } else if layer.kind.is_raster_paintable() {
            let surf_arc = self.layer_surfaces.entry(lid).or_insert_with(|| {
                let raw = self
                    .layer_pixels
                    .get(&lid)
                    .map(|(_, _, b)| b.as_slice())
                    .unwrap_or(&[]);
                Arc::new(TiledSurface::from_flat_rgba(doc.width, doc.height, raw))
            });
            let surf = Arc::make_mut(surf_arc);
            let before_offset = surf.offset();
            surf.translate(dx, dy);
            let after_offset = surf.offset();
            let projected = surf.to_flat_rgba(doc.width, doc.height);
            self.layer_pixels
                .insert(lid, (doc.width, doc.height, Arc::new(projected)));
            self.bump_layer(lid);
            if let Some(d) = state.active_document_mut() {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Move Layer".to_owned(),
                    deltas: vec![UndoDelta::LayerOffset {
                        doc_id: doc.id,
                        layer_id: lid,
                        before_offset,
                        after_offset,
                    }],
                },
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn edit_fill(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        kind: CoreEditFillKind,
        color: Option<[u8; 4]>,
        pattern_index: Option<usize>,
        opacity_pct: f32,
        blend_mode: BlendMode,
        preserve_transparency: bool,
    ) -> Result<(), String> {
        if !opacity_pct.is_finite() {
            return Err("EditFill opacity_pct must be finite".to_owned());
        }
        let target_doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let doc = state
            .documents
            .iter()
            .find(|d| d.id == target_doc_id)
            .cloned()
            .ok_or_else(|| format!("Document {target_doc_id} not found"))?;
        self.ensure_no_active_live_session(doc.id, "edit fill")?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }

        let opacity = (opacity_pct.clamp(0.0, 100.0)) / 100.0;
        if opacity <= 1e-4 {
            return Ok(());
        }

        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .cloned();

        if kind == CoreEditFillKind::Clear {
            if layer.alpha_locked {
                return Err("Layer alpha is locked".to_owned());
            }
            if preserve_transparency {
                return Ok(());
            }
            let roi = sel.as_ref().and_then(|m| m.bounds()).unwrap_or(PixelRect {
                x0: 0,
                y0: 0,
                x1: doc.width,
                y1: doc.height,
            });
            let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
            let before = extract_rgba_patch(dst, doc.width, roi);
            for y in roi.y0..roi.y1 {
                for x in roi.x0..roi.x1 {
                    let idx = (y as usize) * (doc.width as usize) + (x as usize);
                    let sel_a = sel
                        .as_ref()
                        .map_or(1.0, |m| f32::from(m.raw_mask()[idx]) / 255.0);
                    let eff_clear = (opacity * sel_a).clamp(0.0, 1.0);
                    if eff_clear <= 1e-4 {
                        continue;
                    }
                    let off = idx * 4;
                    if eff_clear >= 0.9999 {
                        dst[off..off + 4].fill(0);
                    } else {
                        let new_a = ((f32::from(dst[off + 3]) * (1.0 - eff_clear)).round())
                            .clamp(0.0, 255.0) as u8;
                        if new_a == 0 {
                            dst[off..off + 4].fill(0);
                        } else {
                            dst[off + 3] = new_a;
                        }
                    }
                }
            }
            let after = extract_rgba_patch(dst, doc.width, roi);
            if before != after {
                self.sync_surface_rect(lid, doc.width, roi);
                if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                    d.dirty = true;
                }
                self.push_tx(
                    state,
                    HistoryTransaction {
                        doc_id: doc.id,
                        label: "Edit Fill (Clear)".to_owned(),
                        deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                            doc_id: doc.id,
                            layer_id: lid,
                            rect: roi,
                            before,
                            after,
                        })],
                    },
                );
            }
            return Ok(());
        }

        let patterns = builtin_patterns();
        let mut pat_tile = None;
        let (content, color_alpha) = match kind {
            CoreEditFillKind::Foreground => (EditFillContent::Foreground, 1.0),
            CoreEditFillKind::Background => (EditFillContent::Background, 1.0),
            CoreEditFillKind::Color => {
                let rgba = color.ok_or_else(|| "EditFill kind=color requires color".to_owned())?;
                (
                    EditFillContent::Color([rgba[0], rgba[1], rgba[2]]),
                    f32::from(rgba[3]) / 255.0,
                )
            }
            CoreEditFillKind::Pattern => {
                let idx = pattern_index.unwrap_or(0);
                let pat = patterns.get(idx).cloned().ok_or_else(|| {
                    format!("Pattern index {idx} out of range (0..{})", patterns.len())
                })?;
                pat_tile = Some(pat);
                (EditFillContent::Pattern, 1.0)
            }
            CoreEditFillKind::Clear => unreachable!(),
        };

        let eff_opacity = (opacity * color_alpha).clamp(0.0, 1.0);
        if eff_opacity <= 1e-4 {
            return Ok(());
        }

        let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
        if let Some(undo) = apply_edit_fill_rgba(
            doc.id,
            lid,
            dst,
            doc.width,
            doc.height,
            sel.as_deref(),
            pat_tile.as_ref(),
            EditFillParams {
                content,
                fg_color: state.fg_color,
                bg_color: state.bg_color,
                blend_mode,
                opacity: eff_opacity,
                preserve_transparency: layer.alpha_locked || preserve_transparency,
                pattern_scale_pct: 100.0,
                pattern_offset_x: 0,
                pattern_offset_y: 0,
            },
        ) {
            let dirty = undo.rect;
            self.sync_surface_rect(lid, doc.width, dirty);
            if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Edit Fill".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                },
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_selection(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        width_px: f32,
        color: [u8; 4],
        position: CoreStrokePosition,
        opacity_pct: f32,
        blend_mode: BlendMode,
    ) -> Result<(), String> {
        if !width_px.is_finite() || width_px <= 0.0 {
            return Err("StrokeSelection width_px must be > 0".to_owned());
        }
        if !opacity_pct.is_finite() {
            return Err("StrokeSelection opacity_pct must be finite".to_owned());
        }
        let target_doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let doc = state
            .documents
            .iter()
            .find(|d| d.id == target_doc_id)
            .cloned()
            .ok_or_else(|| format!("Document {target_doc_id} not found"))?;
        self.ensure_no_active_live_session(doc.id, "stroke selection")?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if !layer.kind.is_raster_paintable()
            || Self::is_layer_effectively_locked(&doc.layers, layer)
        {
            return Err(format!("Layer {lid} is not an editable Paint layer"));
        }
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .cloned()
            .ok_or_else(|| "No active selection to stroke".to_owned())?;

        let eff_opacity = (opacity_pct.clamp(0.0, 100.0) / 100.0) * (f32::from(color[3]) / 255.0);
        if eff_opacity <= 1e-4 {
            return Ok(());
        }

        let pos = match position {
            CoreStrokePosition::Inside => StrokePosition::Inside,
            CoreStrokePosition::Center => StrokePosition::Center,
            CoreStrokePosition::Outside => StrokePosition::Outside,
        };
        let params = StrokeSelectionParams {
            stroke_enabled: true,
            draw_mode: StrokeDrawMode::Line,
            position: pos,
            line_width: width_px.clamp(1.0, 200.0),
            color_source: StrokeColorSource::Color([color[0], color[1], color[2]]),
            fg_color: state.fg_color,
            bg_color: state.bg_color,
            anti_alias: true,
            opacity: eff_opacity,
            blend_mode,
            fill_enabled: false,
            alpha_locked: layer.alpha_locked,
            ..StrokeSelectionParams::default()
        };

        let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
        if let Some(undo) = apply_stroke_selection_rgba(
            doc.id, lid, dst, doc.width, doc.height, &sel, &params, None, None,
        ) {
            let dirty = undo.rect;
            self.sync_surface_rect(lid, doc.width, dirty);
            if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: "Stroke Selection".to_owned(),
                    deltas: vec![UndoDelta::PixelPatch(undo)],
                },
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn transform_each(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
        scale_x_pct: f32,
        scale_y_pct: f32,
        rotate_deg: f32,
        move_x: f32,
        move_y: f32,
        reflect_h: bool,
        reflect_v: bool,
        copy: bool,
    ) -> Result<(), String> {
        if !scale_x_pct.is_finite()
            || !scale_y_pct.is_finite()
            || !rotate_deg.is_finite()
            || !move_x.is_finite()
            || !move_y.is_finite()
        {
            return Err("TransformEach parameters must be finite".to_owned());
        }
        if scale_x_pct <= 0.0 || scale_y_pct <= 0.0 {
            return Err("TransformEach scale_x_pct and scale_y_pct must be > 0".to_owned());
        }
        let target_doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let doc = state
            .documents
            .iter()
            .find(|d| d.id == target_doc_id)
            .cloned()
            .ok_or_else(|| format!("Document {target_doc_id} not found"))?;
        self.ensure_no_active_live_session(doc.id, "transform each")?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let layer = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .ok_or_else(|| format!("Layer {lid} not found"))?;
        if Self::is_layer_effectively_locked(&doc.layers, layer) {
            return Err(format!("Layer {lid} is locked or hidden"));
        }

        let params = TransformEachParams {
            scale_x_pct,
            scale_y_pct,
            aspect_lock: false,
            move_x,
            move_y,
            angle_deg: rotate_deg,
            skew_x_deg: 0.0,
            skew_y_deg: 0.0,
            reflect_x: reflect_h,
            reflect_y: reflect_v,
            anchor: (0.5, 0.5),
            per_object_origin: true,
            copies: if copy { 1 } else { 0 },
            random: false,
            random_seed: 1,
            scale_stroke: true,
        };

        if layer.kind == LayerNodeKind::Vector {
            let before: Vec<VectorShapeItem> = self
                .vector_layers
                .get(&lid)
                .map(|v| (**v).clone())
                .unwrap_or_default();
            if before.is_empty() {
                return Ok(());
            }
            let mut next_id = self.next_vector_item_id;
            let (after, _) = apply_transform_each_vector(&before, &[], &params, || {
                let id = next_id;
                next_id += 1;
                id
            });
            self.next_vector_item_id = next_id;
            if after != before {
                self.init_vector_layer(lid, doc.width, doc.height, after.clone());
                if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                    d.dirty = true;
                }
                self.push_tx(
                    state,
                    HistoryTransaction {
                        doc_id: doc.id,
                        label: "Transform Each".to_owned(),
                        deltas: vec![UndoDelta::VectorLayerPatch {
                            doc_id: doc.id,
                            layer_id: lid,
                            before,
                            after,
                        }],
                    },
                );
            }
            return Ok(());
        }

        if layer.kind.is_raster_paintable() {
            if layer.alpha_locked {
                return Err("Layer alpha is locked".to_owned());
            }
            let sel = self
                .selections_by_doc
                .get(&doc.id)
                .filter(|m| !m.is_empty())
                .cloned();
            let src = self
                .ensure_mut_layer_rgba(lid, doc.width, doc.height)
                .clone();
            if let Some((new_rgba, dirty)) =
                apply_transform_each_raster(&src, doc.width, doc.height, sel.as_deref(), &params)
            {
                let before = extract_rgba_patch(&src, doc.width, dirty);
                let after = extract_rgba_patch(&new_rgba, doc.width, dirty);
                if before != after {
                    let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
                    dst.copy_from_slice(&new_rgba);
                    self.sync_surface_rect(lid, doc.width, dirty);
                    if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                        d.dirty = true;
                    }
                    self.push_tx(
                        state,
                        HistoryTransaction {
                            doc_id: doc.id,
                            label: "Transform Each".to_owned(),
                            deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                                doc_id: doc.id,
                                layer_id: lid,
                                rect: dirty,
                                before,
                                after,
                            })],
                        },
                    );
                }
            }
            return Ok(());
        }

        Err(format!("Layer {lid} does not support Transform Each"))
    }

    fn layer_alignment_bounds(&self, doc: &DocumentTab, layer_id: u64) -> Option<[f32; 4]> {
        let layer = doc.layers.iter().find(|l| l.id == layer_id)?;
        match layer.kind {
            LayerNodeKind::Vector => self.vector_layers.get(&layer_id).and_then(|items| {
                let ids: Vec<u64> = items.iter().map(|it| it.id).collect();
                combined_vector_bounds(items, &ids)
            }),
            LayerNodeKind::Group => {
                let mut acc: Option<[f32; 4]> = None;
                for child in doc.layers.iter().filter(|l| l.parent_id == Some(layer_id)) {
                    if let Some(cb) = self.layer_alignment_bounds(doc, child.id) {
                        acc = Some(match acc {
                            None => cb,
                            Some(cur) => [
                                cur[0].min(cb[0]),
                                cur[1].min(cb[1]),
                                cur[2].max(cb[2]),
                                cur[3].max(cb[3]),
                            ],
                        });
                    }
                }
                acc
            }
            kind if kind.is_raster_paintable() => {
                if let Some(surf) = self.layer_surfaces.get(&layer_id)
                    && let Some((x0, y0, x1, y1)) = surf.tight_bounds()
                {
                    return Some([x0 as f32, y0 as f32, x1 as f32, y1 as f32]);
                }
                self.layer_pixels
                    .get(&layer_id)
                    .and_then(|(w, h, px)| non_transparent_bounds(px, *w, *h))
                    .map(|r| [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32])
            }
            _ => None,
        }
    }

    fn collect_movable_layer_ids(layers: &[LayerItem], root_id: u64, out: &mut Vec<u64>) {
        let Some(layer) = layers.iter().find(|l| l.id == root_id) else {
            return;
        };
        if Self::is_layer_effectively_locked(layers, layer) {
            return;
        }
        if layer.kind == LayerNodeKind::Group {
            for child in layers.iter().filter(|l| l.parent_id == Some(root_id)) {
                Self::collect_movable_layer_ids(layers, child.id, out);
            }
        } else if (layer.kind == LayerNodeKind::Vector || layer.kind.is_raster_paintable())
            && !out.contains(&root_id)
        {
            out.push(root_id);
        }
    }

    fn resolve_alignment_units(
        &self,
        doc: &DocumentTab,
        layer_ids: &[u64],
        fallback_active: bool,
    ) -> Result<Vec<AlignmentUnit>, String> {
        let raw_ids: Vec<u64> = if !layer_ids.is_empty() {
            layer_ids.to_vec()
        } else if !doc.selected_layer_ids.is_empty() {
            doc.selected_layer_ids.iter().copied().collect()
        } else if fallback_active {
            vec![doc.active_layer_id]
        } else {
            Vec::new()
        };
        let mut seen = HashSet::new();
        let mut units = Vec::new();
        for lid in raw_ids {
            if !seen.insert(lid) {
                continue;
            }
            let layer = doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .ok_or_else(|| format!("Layer {lid} not found"))?;
            if Self::is_layer_effectively_locked(&doc.layers, layer) {
                return Err(format!("Layer {lid} is locked or hidden"));
            }
            if let Some(bounds) = self.layer_alignment_bounds(doc, lid) {
                units.push(AlignmentUnit { id: lid, bounds });
            }
        }
        Ok(units)
    }

    fn apply_alignment_offsets(
        &mut self,
        state: &mut AppState,
        doc: &DocumentTab,
        offsets: &[(u64, f32, f32)],
        undo_label: &str,
    ) {
        let mut moved_layers: HashMap<u64, (f32, f32)> = HashMap::new();
        let mut ordered_lids = Vec::new();
        for &(unit_id, dx, dy) in offsets {
            let mut leaves = Vec::new();
            Self::collect_movable_layer_ids(&doc.layers, unit_id, &mut leaves);
            for lid in leaves {
                moved_layers.entry(lid).or_insert_with(|| {
                    ordered_lids.push(lid);
                    (dx, dy)
                });
            }
        }

        let mut deltas = Vec::new();
        for lid in ordered_lids {
            let Some(&(dx, dy)) = moved_layers.get(&lid) else {
                continue;
            };
            let Some(layer) = doc.layers.iter().find(|l| l.id == lid) else {
                continue;
            };
            if layer.kind == LayerNodeKind::Vector {
                let before: Vec<VectorShapeItem> = self
                    .vector_layers
                    .get(&lid)
                    .map(|v| (**v).clone())
                    .unwrap_or_default();
                let mut after = before.clone();
                for it in &mut after {
                    translate_vector_item(it, dx, dy);
                }
                if after != before {
                    self.init_vector_layer(lid, doc.width, doc.height, after.clone());
                    deltas.push(UndoDelta::VectorLayerPatch {
                        doc_id: doc.id,
                        layer_id: lid,
                        before,
                        after,
                    });
                }
            } else if layer.kind.is_raster_paintable() {
                let idx = dx.round() as i32;
                let idy = dy.round() as i32;
                if idx == 0 && idy == 0 {
                    continue;
                }
                let surf_arc = self.layer_surfaces.entry(lid).or_insert_with(|| {
                    let raw = self
                        .layer_pixels
                        .get(&lid)
                        .map(|(_, _, b)| b.as_slice())
                        .unwrap_or(&[]);
                    Arc::new(TiledSurface::from_flat_rgba(doc.width, doc.height, raw))
                });
                let surf = Arc::make_mut(surf_arc);
                let before_offset = surf.offset();
                surf.translate(idx, idy);
                let after_offset = surf.offset();
                let projected = surf.to_flat_rgba(doc.width, doc.height);
                self.layer_pixels
                    .insert(lid, (doc.width, doc.height, Arc::new(projected)));
                self.bump_layer(lid);
                deltas.push(UndoDelta::LayerOffset {
                    doc_id: doc.id,
                    layer_id: lid,
                    before_offset,
                    after_offset,
                });
            }
        }

        if !deltas.is_empty() {
            if let Some(d) = state.documents.iter_mut().find(|d| d.id == doc.id) {
                d.dirty = true;
            }
            self.push_tx(
                state,
                HistoryTransaction {
                    doc_id: doc.id,
                    label: undo_label.to_owned(),
                    deltas,
                },
            );
        }
    }

    pub fn align_layers(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_ids: &[u64],
        edge: CoreAlignEdge,
        align_to_canvas: bool,
    ) -> Result<(), String> {
        let target_doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let doc = state
            .documents
            .iter()
            .find(|d| d.id == target_doc_id)
            .cloned()
            .ok_or_else(|| format!("Document {target_doc_id} not found"))?;
        self.ensure_no_active_live_session(doc.id, "align layers")?;

        let units = self.resolve_alignment_units(&doc, layer_ids, true)?;
        if units.is_empty() {
            return Ok(());
        }
        let sel_bounds = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .and_then(|m| m.bounds())
            .map(|r| [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]);
        let reference = if !align_to_canvas && let Some(sb) = sel_bounds {
            sb
        } else if align_to_canvas || units.len() == 1 {
            [0.0, 0.0, doc.width as f32, doc.height as f32]
        } else {
            union_alignment_bounds(&units).unwrap_or([
                0.0,
                0.0,
                doc.width as f32,
                doc.height as f32,
            ])
        };

        let engine_edge = match edge {
            CoreAlignEdge::Left => AlignEdge::Left,
            CoreAlignEdge::CenterH => AlignEdge::CenterH,
            CoreAlignEdge::Right => AlignEdge::Right,
            CoreAlignEdge::Top => AlignEdge::Top,
            CoreAlignEdge::CenterV => AlignEdge::CenterV,
            CoreAlignEdge::Bottom => AlignEdge::Bottom,
        };
        let offsets = compute_align_deltas(&units, reference, engine_edge);
        if offsets.is_empty() {
            return Ok(());
        }
        let pairs: Vec<(u64, f32, f32)> = offsets.into_iter().map(|o| (o.id, o.dx, o.dy)).collect();
        self.apply_alignment_offsets(state, &doc, &pairs, "Align Layers");
        Ok(())
    }

    pub fn distribute_layers(
        &mut self,
        state: &mut AppState,
        doc_id: Option<u64>,
        layer_ids: &[u64],
        mode: CoreDistributeMode,
        _align_to_canvas: bool,
    ) -> Result<(), String> {
        let target_doc_id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let doc = state
            .documents
            .iter()
            .find(|d| d.id == target_doc_id)
            .cloned()
            .ok_or_else(|| format!("Document {target_doc_id} not found"))?;
        self.ensure_no_active_live_session(doc.id, "distribute layers")?;

        let units = self.resolve_alignment_units(&doc, layer_ids, false)?;
        if units.len() < 3 {
            return Ok(());
        }
        let engine_mode = match mode {
            CoreDistributeMode::Left => DistributeMode::Left,
            CoreDistributeMode::CenterH => DistributeMode::CenterH,
            CoreDistributeMode::Right => DistributeMode::Right,
            CoreDistributeMode::Top => DistributeMode::Top,
            CoreDistributeMode::CenterV => DistributeMode::CenterV,
            CoreDistributeMode::Bottom => DistributeMode::Bottom,
            CoreDistributeMode::SpacingH => DistributeMode::SpacingH,
            CoreDistributeMode::SpacingV => DistributeMode::SpacingV,
        };
        let offsets = compute_distribute_deltas(&units, engine_mode);
        if offsets.is_empty() {
            return Ok(());
        }
        let pairs: Vec<(u64, f32, f32)> = offsets.into_iter().map(|o| (o.id, o.dx, o.dy)).collect();
        self.apply_alignment_offsets(state, &doc, &pairs, "Distribute Layers");
        Ok(())
    }

    fn snapshot_layer_stack(&self, doc: &DocumentTab) -> LayerStackSnapshot {
        self.snapshot_layer_stack_with(doc, &doc.layers, doc.active_layer_id)
    }

    fn snapshot_layer_stack_with(
        &self,
        doc: &DocumentTab,
        layers: &[LayerItem],
        active_layer_id: u64,
    ) -> LayerStackSnapshot {
        let content = layers
            .iter()
            .map(|l| AddedLayerContent {
                layer: l.clone(),
                pixels: self
                    .layer_pixels
                    .get(&l.id)
                    .map(|(w, h, b)| (*w, *h, (**b).clone()))
                    .or_else(|| {
                        Some((
                            doc.width,
                            doc.height,
                            vec![0u8; (doc.width as usize) * (doc.height as usize) * 4],
                        ))
                    }),
                vector_items: self.vector_layers.get(&l.id).map(|v| (**v).clone()),
            })
            .collect();
        LayerStackSnapshot {
            layers: layers.to_vec(),
            active_layer_id,
            content,
        }
    }

    pub fn undo(&mut self, state: &mut AppState) -> Result<(), String> {
        let doc_id = state
            .active_doc_id
            .ok_or_else(|| "No active document".to_owned())?;
        self.ensure_no_active_live_session(doc_id, "undo")?;
        let tx = self
            .undo_by_doc
            .get_mut(&doc_id)
            .and_then(Vec::pop)
            .ok_or_else(|| "Nothing to undo".to_owned())?;
        for delta in tx.deltas.iter().rev() {
            self.apply_delta(state, delta, true);
        }
        self.redo_by_doc.entry(doc_id).or_default().push(tx);
        if let Some(d) = state.active_document_mut() {
            d.dirty = true;
        }
        Ok(())
    }

    pub fn redo(&mut self, state: &mut AppState) -> Result<(), String> {
        let doc_id = state
            .active_doc_id
            .ok_or_else(|| "No active document".to_owned())?;
        self.ensure_no_active_live_session(doc_id, "redo")?;
        let tx = self
            .redo_by_doc
            .get_mut(&doc_id)
            .and_then(Vec::pop)
            .ok_or_else(|| "Nothing to redo".to_owned())?;
        for delta in &tx.deltas {
            self.apply_delta(state, delta, false);
        }
        self.undo_by_doc.entry(doc_id).or_default().push(tx);
        if let Some(d) = state.active_document_mut() {
            d.dirty = true;
        }
        Ok(())
    }

    fn apply_delta(&mut self, state: &mut AppState, delta: &UndoDelta, is_undo: bool) {
        match delta {
            UndoDelta::PixelPatch(p) => {
                let Some(doc) = state.documents.iter().find(|d| d.id == p.doc_id) else {
                    return;
                };
                let (w, h) = (doc.width, doc.height);
                let dst = self.ensure_mut_layer_rgba(p.layer_id, w, h);
                apply_rgba_patch(dst, w, p.rect, if is_undo { &p.before } else { &p.after });
                self.sync_surface_rect(p.layer_id, w, p.rect);
            }
            UndoDelta::VectorLayerPatch {
                doc_id,
                layer_id,
                before,
                after,
            } => {
                let Some(doc) = state.documents.iter().find(|d| d.id == *doc_id) else {
                    return;
                };
                let items = if is_undo { before } else { after };
                self.init_vector_layer(*layer_id, doc.width, doc.height, items.clone());
            }
            UndoDelta::SelectionPatch {
                doc_id,
                before,
                after,
                width,
                height,
            } => {
                let target = if is_undo { before } else { after };
                if let Some(raw) = target {
                    let mut m = SelectionMask::new_empty(*width, *height);
                    if m.raw_mask_mut().len() == raw.len() {
                        m.raw_mask_mut().copy_from_slice(raw);
                        m.rebuild_cache();
                    }
                    self.selections_by_doc.insert(*doc_id, Arc::new(m));
                } else {
                    self.selections_by_doc.remove(doc_id);
                }
                self.bump_selection(*doc_id);
            }
            UndoDelta::DocumentGeometry {
                doc_id,
                before_width,
                before_height,
                before_bg_rgba,
                after_width,
                after_height,
                after_bg_rgba,
                layers,
                selection_before,
                selection_after,
            } => {
                let (w, h, bg, sel) = if is_undo {
                    (
                        *before_width,
                        *before_height,
                        *before_bg_rgba,
                        selection_before,
                    )
                } else {
                    (*after_width, *after_height, *after_bg_rgba, selection_after)
                };
                if let Some(doc) = state.documents.iter_mut().find(|d| d.id == *doc_id) {
                    doc.width = w;
                    doc.height = h;
                    doc.background_rgba = bg;
                }
                for (lid, b_rgba, a_rgba) in layers {
                    let px = if is_undo { b_rgba } else { a_rgba };
                    self.set_paint_layer_pixels(*lid, w, h, px.clone());
                }
                if let Some(raw) = sel {
                    let mut m = SelectionMask::new_empty(w, h);
                    if m.raw_mask_mut().len() == raw.len() {
                        m.raw_mask_mut().copy_from_slice(raw);
                        m.rebuild_cache();
                    }
                    self.selections_by_doc.insert(*doc_id, Arc::new(m));
                } else {
                    self.selections_by_doc.remove(doc_id);
                }
                self.bump_selection(*doc_id);
            }
            UndoDelta::LayerStack { before, after } => {
                let snap = if is_undo { before } else { after };
                for c in &snap.content {
                    if let Some(items) = &c.vector_items {
                        let (w, h) = c.pixels.as_ref().map_or((1920, 1080), |(w, h, _)| (*w, *h));
                        self.init_vector_layer(c.layer.id, w, h, items.clone());
                    } else if let Some((w, h, px)) = &c.pixels {
                        self.set_paint_layer_pixels(c.layer.id, *w, *h, px.clone());
                    }
                }
                if let Some(doc) = state.active_document_mut() {
                    doc.layers = snap.layers.clone();
                    doc.active_layer_id = snap.active_layer_id;
                    doc.selected_layer_ids.clear();
                }
            }
            UndoDelta::RasterizedLayer { before, after } => {
                let c = if is_undo { before } else { after };
                if let Some(items) = &c.vector_items {
                    let (w, h) = c.pixels.as_ref().map_or((1920, 1080), |(w, h, _)| (*w, *h));
                    self.init_vector_layer(c.layer.id, w, h, items.clone());
                } else if let Some((w, h, px)) = &c.pixels {
                    self.vector_layers.remove(&c.layer.id);
                    self.set_paint_layer_pixels(c.layer.id, *w, *h, px.clone());
                }
                if let Some(doc) = state.active_document_mut()
                    && let Some(slot) = doc.layers.iter_mut().find(|l| l.id == c.layer.id)
                {
                    *slot = c.layer.clone();
                }
            }
            UndoDelta::LayerOffset {
                doc_id,
                layer_id,
                before_offset,
                after_offset,
            } => {
                let Some(doc) = state.documents.iter().find(|d| d.id == *doc_id) else {
                    return;
                };
                let (ox, oy) = if is_undo {
                    *before_offset
                } else {
                    *after_offset
                };
                if let Some(surf_arc) = self.layer_surfaces.get_mut(layer_id) {
                    let surf = Arc::make_mut(surf_arc);
                    surf.set_offset(ox, oy);
                    let projected = surf.to_flat_rgba(doc.width, doc.height);
                    self.layer_pixels
                        .insert(*layer_id, (doc.width, doc.height, Arc::new(projected)));
                    self.bump_layer(*layer_id);
                }
            }
            UndoDelta::LayerStyle {
                layer_id,
                before_opacity,
                before_fill,
                before_blend,
                before_style,
                after_opacity,
                after_fill,
                after_blend,
                after_style,
            } => {
                if let Some(doc) = state
                    .documents
                    .iter_mut()
                    .find(|d| d.layers.iter().any(|l| l.id == *layer_id))
                    && let Some(l) = doc.layers.iter_mut().find(|l| l.id == *layer_id)
                {
                    if is_undo {
                        l.opacity_pct = *before_opacity;
                        l.fill_pct = *before_fill;
                        l.blend_mode = *before_blend;
                        l.style = before_style.clone();
                    } else {
                        l.opacity_pct = *after_opacity;
                        l.fill_pct = *after_fill;
                        l.blend_mode = *after_blend;
                        l.style = after_style.clone();
                    }
                    self.bump_layer(*layer_id);
                }
            }
            UndoDelta::LayerMaskEffect {
                layer_id,
                before,
                after,
            } => {
                if let Some(doc) = state.active_document_mut()
                    && let Some(l) = doc.layers.iter_mut().find(|l| l.id == *layer_id)
                {
                    l.mask_effect = Some(if is_undo { *before } else { *after });
                }
            }
            UndoDelta::LayerSurfaceSnapshot {
                doc_id,
                layer_id,
                before,
                after,
            } => {
                let Some(doc) = state.documents.iter().find(|d| d.id == *doc_id) else {
                    return;
                };
                let surf = if is_undo {
                    before.clone()
                } else {
                    after.clone()
                };
                let projected = surf.to_flat_rgba(doc.width, doc.height);
                self.layer_surfaces.insert(*layer_id, Arc::new(surf));
                self.layer_pixels
                    .insert(*layer_id, (doc.width, doc.height, Arc::new(projected)));
                self.bump_layer(*layer_id);
            }
            UndoDelta::AddedLayerSubtree { .. } => {}
        }
    }

    pub fn pointer_down(
        &mut self,
        state: &mut AppState,
        pos: [f32; 2],
        button: PointerButton,
        alt: bool,
    ) -> Result<(), String> {
        if button != PointerButton::Primary {
            return Ok(());
        }
        let doc = state
            .active_document()
            .cloned()
            .ok_or_else(|| "No active document".to_owned())?;

        // Quick Alt-sampler or Eyedropper samples color directly from merged composite
        if state.active_tool == ToolId::Eyedropper
            || (alt && matches!(state.active_tool, ToolId::Brush | ToolId::Fill))
        {
            let flat = self.composite_document_rgba(&doc, true);
            let sx = pos[0]
                .round()
                .clamp(0.0, (doc.width.saturating_sub(1)) as f32) as u32;
            let sy = pos[1]
                .round()
                .clamp(0.0, (doc.height.saturating_sub(1)) as f32) as u32;
            state.fg_color = sample_color_average(&flat, doc.width, doc.height, sx, sy, 0);
            return Ok(());
        }

        match state.active_tool {
            ToolId::Brush | ToolId::Eraser => {
                let lid = doc.active_layer_id;
                let layer = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .ok_or_else(|| "Active layer not found".to_owned())?;
                if !layer.kind.is_raster_paintable()
                    || Self::is_layer_effectively_locked(&doc.layers, layer)
                {
                    return Err("Active layer is not an editable Paint layer".to_owned());
                }
                let eraser = state.active_tool == ToolId::Eraser || state.eraser_mode;
                let params = Self::build_brush_params(state, layer.alpha_locked, eraser);
                let sel = self.selections_by_doc.get(&doc.id).cloned();
                let dst = self.ensure_mut_layer_rgba(lid, doc.width, doc.height);
                let (session, dirty) = BrushStrokeSession::begin(
                    doc.id,
                    lid,
                    doc.width,
                    doc.height,
                    dst,
                    sel.as_deref(),
                    params,
                    pos[0],
                    pos[1],
                );
                if let Some(r) = dirty {
                    self.sync_surface_rect(lid, doc.width, r);
                }
                state.ui.active_session = Some("brush".to_owned());
                self.pointer_session = Some(ActivePointerSession::Brush {
                    doc_id: doc.id,
                    layer_id: lid,
                    eraser,
                    session: Box::new(session),
                });
            }
            ToolId::Fill => {
                let x = pos[0].round().max(0.0) as u32;
                let y = pos[1].round().max(0.0) as u32;
                self.flood_fill(state, None, x, y, None, None, None, None, None)?;
            }
            ToolId::MagicWand => {
                let x = pos[0].round().max(0.0) as u32;
                let y = pos[1].round().max(0.0) as u32;
                let tol = state.wand_tolerance;
                let op = state.selection_op;
                let sample = self.composite_document_rgba(&doc, true);
                self.mutate_selection(state, "Magic Wand", |mask, _, _| {
                    mask.apply_magic_wand_ex(&sample, x, y, tol, true, true, op);
                })?;
            }
            other => {
                state.ui.active_session = Some(format!("{other:?}").to_ascii_lowercase());
                self.pointer_session = Some(ActivePointerSession::DragGesture {
                    tool: other,
                    start: pos,
                    points: vec![pos],
                });
            }
        }
        Ok(())
    }

    pub fn pointer_move(&mut self, state: &mut AppState, pos: [f32; 2]) -> Result<(), String> {
        let Some(mut session) = self.pointer_session.take() else {
            return Ok(());
        };
        match &mut session {
            ActivePointerSession::Brush {
                doc_id,
                layer_id,
                session: stroke,
                ..
            } => {
                if let Some(doc) = state.documents.iter().find(|d| d.id == *doc_id).cloned() {
                    let sel = self.selections_by_doc.get(doc_id).cloned();
                    let dst = self.ensure_mut_layer_rgba(*layer_id, doc.width, doc.height);
                    if let Some(dirty) = stroke.move_to(dst, sel.as_deref(), pos[0], pos[1]) {
                        self.sync_surface_rect(*layer_id, doc.width, dirty);
                    }
                }
            }
            ActivePointerSession::DragGesture { points, .. } => {
                points.push(pos);
            }
        }
        self.pointer_session = Some(session);
        Ok(())
    }

    pub fn pointer_up(
        &mut self,
        state: &mut AppState,
        next_layer_id: &mut u64,
        pos: [f32; 2],
    ) -> Result<(), String> {
        state.ui.active_session = None;
        let Some(session) = self.pointer_session.take() else {
            return Ok(());
        };
        match session {
            ActivePointerSession::Brush {
                doc_id,
                layer_id,
                eraser,
                mut session,
            } => {
                if let Some(doc) = state.documents.iter().find(|d| d.id == doc_id).cloned() {
                    let sel = self.selections_by_doc.get(&doc_id).cloned();
                    let dst = self.ensure_mut_layer_rgba(layer_id, doc.width, doc.height);
                    let d1 = session.move_to(dst, sel.as_deref(), pos[0], pos[1]);
                    let (undo_opt, d2) = session.finish_with_taper(dst, sel.as_deref());
                    if let Some(r) = PixelRect::union_opt(d1, d2) {
                        self.sync_surface_rect(layer_id, doc.width, r);
                    }
                    if let Some(undo) = undo_opt {
                        self.sync_surface_rect(layer_id, doc.width, undo.rect);
                        if let Some(d) = state.active_document_mut() {
                            d.dirty = true;
                        }
                        self.push_tx(
                            state,
                            HistoryTransaction {
                                doc_id,
                                label: if eraser {
                                    "Eraser Stroke".to_owned()
                                } else {
                                    "Brush Stroke".to_owned()
                                },
                                deltas: vec![UndoDelta::PixelPatch(undo)],
                            },
                        );
                    }
                }
            }
            ActivePointerSession::DragGesture {
                tool,
                start,
                mut points,
            } => {
                points.push(pos);
                match tool {
                    ToolId::MarqueeRect => {
                        let x0 = start[0].min(pos[0]).floor() as i32;
                        let y0 = start[1].min(pos[1]).floor() as i32;
                        let x1 = start[0].max(pos[0]).ceil() as i32;
                        let y1 = start[1].max(pos[1]).ceil() as i32;
                        let op = state.selection_op;
                        self.mutate_selection(state, "Rectangular Marquee", |mask, doc, _| {
                            if let Some(r) =
                                PixelRect::from_clamped(x0, y0, x1, y1, doc.width, doc.height)
                            {
                                mask.apply_rect(r, op);
                            }
                        })?;
                    }
                    ToolId::Lasso => {
                        let poly: Vec<(f32, f32)> = points.iter().map(|p| (p[0], p[1])).collect();
                        let op = state.selection_op;
                        if poly.len() >= 3 {
                            self.mutate_selection(state, "Lasso Selection", |mask, _, _| {
                                mask.apply_polygon_ex(&poly, true, op);
                            })?;
                        }
                    }
                    ToolId::Shape => {
                        let x = start[0].min(pos[0]);
                        let y = start[1].min(pos[1]);
                        let w = (pos[0] - start[0]).abs().max(1.0);
                        let h = (pos[1] - start[1]).abs().max(1.0);
                        self.add_vector_shape(
                            state,
                            next_layer_id,
                            None,
                            None,
                            ShapeKind::Rectangle,
                            x,
                            y,
                            w,
                            h,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                        )?;
                    }
                    ToolId::Gradient => {
                        self.apply_gradient(
                            state,
                            None,
                            start,
                            pos,
                            painter_protocol::GradientKind::Linear,
                            painter_protocol::GradientRepeat::None,
                            None,
                            None,
                            None,
                            false,
                            true,
                        )?;
                    }
                    ToolId::Move => {
                        let dx = (pos[0] - start[0]).round() as i32;
                        let dy = (pos[1] - start[1]).round() as i32;
                        self.translate_layer(state, None, dx, dy)?;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub fn query_sample_pixel(
        &self,
        state: &AppState,
        doc_id: Option<u64>,
        x: u32,
        y: u32,
        merged: bool,
    ) -> Result<serde_json::Value, String> {
        let doc = match doc_id {
            Some(id) => state
                .documents
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("Document {id} not found"))?,
            None => state
                .active_document()
                .ok_or_else(|| "No active document".to_owned())?,
        };
        if x >= doc.width || y >= doc.height {
            return Err(format!(
                "Pixel ({x}, {y}) out of bounds for {}×{} document",
                doc.width, doc.height
            ));
        }
        let idx = ((y as usize) * (doc.width as usize) + (x as usize)) * 4;
        let rgba = if merged {
            let flat = self.composite_document_rgba(doc, true);
            [flat[idx], flat[idx + 1], flat[idx + 2], flat[idx + 3]]
        } else {
            self.layer_pixels
                .get(&doc.active_layer_id)
                .filter(|(_, _, b)| idx + 4 <= b.len())
                .map(|(_, _, b)| [b[idx], b[idx + 1], b[idx + 2], b[idx + 3]])
                .unwrap_or([0, 0, 0, 0])
        };
        Ok(serde_json::json!({
            "doc_id": doc.id,
            "x": x,
            "y": y,
            "merged": merged,
            "rgba": rgba,
            "hex": format!("#{:02X}{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2], rgba[3]),
        }))
    }

    pub fn query_selection_info(
        &self,
        state: &AppState,
        doc_id: Option<u64>,
    ) -> Result<serde_json::Value, String> {
        let doc = match doc_id {
            Some(id) => state
                .documents
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("Document {id} not found"))?,
            None => state
                .active_document()
                .ok_or_else(|| "No active document".to_owned())?,
        };
        if let Some(mask) = self.selections_by_doc.get(&doc.id)
            && !mask.is_empty()
        {
            let non_zero = mask.raw_mask().iter().filter(|&&v| v > 0).count();
            let bounds = mask.bounds().map(|b| [b.x0, b.y0, b.width(), b.height()]);
            Ok(serde_json::json!({
                "doc_id": doc.id,
                "has_selection": true,
                "bounds": bounds,
                "selected_pixels": non_zero,
            }))
        } else {
            Ok(serde_json::json!({
                "doc_id": doc.id,
                "has_selection": false,
                "bounds": serde_json::Value::Null,
                "selected_pixels": 0,
            }))
        }
    }

    pub fn query_vector_items(
        &self,
        state: &AppState,
        doc_id: Option<u64>,
        layer_id: Option<u64>,
    ) -> Result<serde_json::Value, String> {
        let doc = match doc_id {
            Some(id) => state
                .documents
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("Document {id} not found"))?,
            None => state
                .active_document()
                .ok_or_else(|| "No active document".to_owned())?,
        };
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let items: &[VectorShapeItem] = self
            .vector_layers
            .get(&lid)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        Ok(serde_json::json!({
            "doc_id": doc.id,
            "layer_id": lid,
            "count": items.len(),
            "items": items,
        }))
    }

    pub fn query_history(
        &self,
        state: &AppState,
        doc_id: Option<u64>,
    ) -> Result<serde_json::Value, String> {
        let id = doc_id
            .or(state.active_doc_id)
            .ok_or_else(|| "No active document".to_owned())?;
        let undo_labels: Vec<&str> = self
            .undo_by_doc
            .get(&id)
            .map(|v| v.iter().map(|t| t.label.as_str()).collect())
            .unwrap_or_default();
        let redo_labels: Vec<&str> = self
            .redo_by_doc
            .get(&id)
            .map(|v| v.iter().map(|t| t.label.as_str()).collect())
            .unwrap_or_default();
        Ok(serde_json::json!({
            "doc_id": id,
            "undo_count": undo_labels.len(),
            "redo_count": redo_labels.len(),
            "undo_stack": undo_labels,
            "redo_stack": redo_labels,
            "entries": state.history_entries,
        }))
    }

    pub fn query_histogram(
        &self,
        state: &AppState,
        doc_id: Option<u64>,
    ) -> Result<serde_json::Value, String> {
        let doc = match doc_id {
            Some(id) => state
                .documents
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("Document {id} not found"))?,
            None => state
                .active_document()
                .ok_or_else(|| "No active document".to_owned())?,
        };
        let flat = self.composite_document_rgba(doc, true);
        let full_roi = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        let hist = compute_histogram_rgba(&flat, doc.width, doc.height, full_roi, None);
        let mean_of = |bins: &[u32; 256]| -> f64 {
            let mut sum = 0u64;
            let mut total = 0u64;
            for (i, &c) in bins.iter().enumerate() {
                sum += (i as u64) * (c as u64);
                total += c as u64;
            }
            if total == 0 {
                0.0
            } else {
                sum as f64 / total as f64
            }
        };
        Ok(serde_json::json!({
            "doc_id": doc.id,
            "width": doc.width,
            "height": doc.height,
            "mean_r": mean_of(&hist.r),
            "mean_g": mean_of(&hist.g),
            "mean_b": mean_of(&hist.b),
            "mean_luma": mean_of(&hist.luma),
        }))
    }

    pub fn render_layer_thumbnail_rgba(
        &self,
        doc: &DocumentTab,
        layer_id: u64,
        size: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        render_layer_thumbnail_with(doc, layer_id, size, |lid| {
            self.layer_pixels
                .get(&lid)
                .map(|(w, h, buf)| (*w, *h, buf.as_slice()))
        })
    }

    pub fn query_layer_thumbnail(
        &self,
        state: &AppState,
        doc_id: Option<u64>,
        layer_id: u64,
        size: u32,
    ) -> Result<serde_json::Value, String> {
        let doc = match doc_id {
            Some(id) => state
                .documents
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("Document {id} not found"))?,
            None => state
                .active_document()
                .ok_or_else(|| "No active document".to_owned())?,
        };
        let (width, height, rgba) = self.render_layer_thumbnail_rgba(doc, layer_id, size)?;
        let non_transparent_pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();
        let png = encode_png_rgba(width, height, &rgba)?;
        Ok(serde_json::json!({
            "doc_id": doc.id,
            "layer_id": layer_id,
            "width": width,
            "height": height,
            "non_transparent_pixels": non_transparent_pixels,
            "png_base64": encode_base64(&png),
        }))
    }
}

/// Authoritative pure thumbnail generator shared across Core queries and attached render shells.
pub fn render_layer_thumbnail_with<'a>(
    doc: &DocumentTab,
    layer_id: u64,
    size: u32,
    get_pixels: impl Fn(u64) -> Option<(u32, u32, &'a [u8])>,
) -> Result<(u32, u32, Vec<u8>), String> {
    let layer = doc
        .layers
        .iter()
        .find(|l| l.id == layer_id)
        .ok_or_else(|| format!("Layer {layer_id} not found in document {}", doc.id))?;
    let max_edge = size.clamp(8, 256);

    match layer.kind {
        LayerNodeKind::Fill => Ok(solid_thumbnail_rgba(
            layer.fill_rgba.unwrap_or([0, 0, 0, 0]),
            doc.width,
            doc.height,
            max_edge,
        )),
        LayerNodeKind::TransparencyMask
        | LayerNodeKind::FilterMask
        | LayerNodeKind::TransformMask
        | LayerNodeKind::SelectionMask => {
            if let Some((w, h, buf)) = get_pixels(layer.id)
                && w > 0
                && h > 0
            {
                Ok(mask_to_thumbnail_rgba(buf, w, h, max_edge))
            } else {
                Ok(solid_thumbnail_rgba(
                    [255, 255, 255, 255],
                    doc.width,
                    doc.height,
                    max_edge,
                ))
            }
        }
        LayerNodeKind::Group => {
            let mut sub_ids: HashSet<u64> = HashSet::from([layer.id]);
            loop {
                let prev_len = sub_ids.len();
                for candidate in &doc.layers {
                    if let Some(pid) = candidate.parent_id
                        && sub_ids.contains(&pid)
                    {
                        sub_ids.insert(candidate.id);
                    }
                }
                if sub_ids.len() == prev_len {
                    break;
                }
            }
            let subtree_layers: Vec<LayerItem> = doc
                .layers
                .iter()
                .filter(|l| sub_ids.contains(&l.id))
                .cloned()
                .map(|mut l| {
                    if l.id == layer.id {
                        l.parent_id = None;
                        l.visible = true;
                        l.pass_through = false;
                    }
                    l
                })
                .collect();
            let pixel_count = (doc.width as usize).saturating_mul(doc.height as usize);
            let pixel_len = pixel_count.saturating_mul(4);
            let mut fill_buffers: HashMap<u64, Vec<u8>> = HashMap::new();
            for item in &subtree_layers {
                if item.kind == LayerNodeKind::Fill
                    && let Some(fill) = item.fill_rgba
                {
                    fill_buffers.insert(item.id, fill.repeat(pixel_count));
                }
            }
            let comp =
                composite_with_layer_effects(doc.width, doc.height, &subtree_layers, |lid| {
                    if let Some((w, h, buf)) = get_pixels(lid)
                        && w == doc.width
                        && h == doc.height
                        && buf.len() == pixel_len
                    {
                        return Some(buf);
                    }
                    fill_buffers.get(&lid).map(Vec::as_slice)
                });
            Ok(downsample_thumbnail_rgba(
                &comp, doc.width, doc.height, max_edge,
            ))
        }
        LayerNodeKind::Paint
        | LayerNodeKind::Vector
        | LayerNodeKind::Clone
        | LayerNodeKind::Filter
        | LayerNodeKind::File => {
            let src_id = layer.clone_source_id.unwrap_or(layer.id);
            if let Some((w, h, buf)) = get_pixels(src_id)
                && w > 0
                && h > 0
            {
                return Ok(downsample_thumbnail_rgba(buf, w, h, max_edge));
            }
            Ok(solid_thumbnail_rgba(
                [0, 0, 0, 0],
                doc.width,
                doc.height,
                max_edge,
            ))
        }
    }
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Frequency-separating Healing Brush stroke: interpolates destination low-frequency tone via
/// harmonic diffusion across the stroke mask and transfers high-frequency texture from `source_buf`.
#[allow(clippy::too_many_arguments)]
fn healing_brush_stroke(
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    dst: &mut [u8],
    source_buf: &[u8],
    selection: Option<&SelectionMask>,
    size: f32,
    hardness: f32,
    opacity: f32,
    alpha_locked: bool,
    source_offset: [f32; 2],
    points: &[StrokePoint],
) -> Option<PixelPatchUndo> {
    let expected_len = (width as usize).saturating_mul(height as usize) * 4;
    if width == 0
        || height == 0
        || dst.len() != expected_len
        || source_buf.len() != expected_len
        || points.is_empty()
        || opacity <= 1e-4
    {
        return None;
    }

    let radius = (size * 0.5).max(0.5);
    let step = (size.max(1.0) * 0.15).max(1.0);
    let mut mask = vec![0.0f32; (width as usize) * (height as usize)];
    let mut mask_bounds: Option<PixelRect> = None;

    let mut stamp_mask_dab = |cx: f32, cy: f32| {
        let x0 = ((cx - radius).floor() as i32).clamp(0, width as i32) as u32;
        let y0 = ((cy - radius).floor() as i32).clamp(0, height as i32) as u32;
        let x1 = ((cx + radius).ceil() as i32).clamp(0, width as i32) as u32;
        let y1 = ((cy + radius).ceil() as i32).clamp(0, height as i32) as u32;
        let rect = PixelRect { x0, y0, x1, y1 };
        if rect.is_empty() {
            return;
        }
        let h_clamped = hardness.clamp(0.0, 0.999);
        for y in rect.y0..rect.y1 {
            let dy = (y as f32 + 0.5) - cy;
            for x in rect.x0..rect.x1 {
                let dx = (x as f32 + 0.5) - cx;
                let dist = dx.hypot(dy);
                if dist >= radius {
                    continue;
                }
                let norm = (dist / radius.max(0.5)).clamp(0.0, 1.0);
                let falloff = if norm <= h_clamped {
                    1.0
                } else {
                    let t = ((norm - h_clamped) / (1.0 - h_clamped)).clamp(0.0, 1.0);
                    1.0 - (t * t * (3.0 - 2.0 * t))
                };
                if falloff <= 0.0 {
                    continue;
                }
                let idx = y as usize * width as usize + x as usize;
                if falloff > mask[idx] {
                    mask[idx] = falloff;
                }
            }
        }
        mask_bounds = PixelRect::union_opt(mask_bounds, Some(rect));
    };

    stamp_mask_dab(points[0].x, points[0].y);
    let mut carry = 0.0f32;
    for win in points.windows(2) {
        let (x0, y0) = (win[0].x, win[0].y);
        let (x1, y1) = (win[1].x, win[1].y);
        let dx = x1 - x0;
        let dy = y1 - y0;
        let dist = dx.hypot(dy);
        if dist < 0.25 {
            continue;
        }
        let mut traveled = step - carry;
        while traveled <= dist {
            let t = (traveled / dist).clamp(0.0, 1.0);
            stamp_mask_dab(x0 + dx * t, y0 + dy * t);
            traveled += step;
        }
        carry = (dist - (traveled - step)).max(0.0);
    }

    let mask_rect = mask_bounds?;
    let before_snapshot = dst.to_vec();
    let pad = (size * 0.6).ceil().max(8.0) as i32;
    let work = PixelRect::from_clamped(
        mask_rect.x0 as i32 - pad,
        mask_rect.y0 as i32 - pad,
        mask_rect.x1 as i32 + pad,
        mask_rect.y1 as i32 + pad,
        width,
        height,
    )?;

    let ww = work.width() as usize;
    let wh = work.height() as usize;
    let total = ww * wh;
    let mut smooth_buf = vec![[0.0f32; 4]; total];
    let mut known = vec![false; total];
    let mut is_hole = vec![false; total];
    let mut hole_coords = Vec::new();
    let mut any_known = false;

    for ly in 0..wh {
        let py = work.y0 + ly as u32;
        for lx in 0..ww {
            let px = work.x0 + lx as u32;
            let w_idx = ly * ww + lx;
            let p_idx = py as usize * width as usize + px as usize;
            if mask[p_idx] > 0.01 {
                is_hole[w_idx] = true;
                hole_coords.push((lx, ly));
            } else {
                let off = p_idx * 4;
                let a = before_snapshot[off + 3] as f32 / 255.0;
                smooth_buf[w_idx] = [
                    before_snapshot[off] as f32 * a,
                    before_snapshot[off + 1] as f32 * a,
                    before_snapshot[off + 2] as f32 * a,
                    a,
                ];
                known[w_idx] = true;
                any_known = true;
            }
        }
    }

    if hole_coords.is_empty() {
        return None;
    }

    let ox = source_offset[0].round() as i32;
    let oy = source_offset[1].round() as i32;

    if any_known {
        const NEIGHBORS_8: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, 0.7),
            (-1, 1, 0.7),
            (1, -1, 0.7),
            (1, 1, 0.7),
        ];
        let mut filled = known.clone();
        let mut in_frontier = vec![false; total];
        let mut frontier: Vec<(usize, usize)> = Vec::new();
        for &(lx, ly) in &hole_coords {
            let idx = ly * ww + lx;
            let touches_known = NEIGHBORS_8.iter().any(|&(dy, dx, _)| {
                let ny = ly as i32 + dy;
                let nx = lx as i32 + dx;
                ny >= 0
                    && ny < wh as i32
                    && nx >= 0
                    && nx < ww as i32
                    && known[ny as usize * ww + nx as usize]
            });
            if touches_known {
                in_frontier[idx] = true;
                frontier.push((lx, ly));
            }
        }

        let mut next_frontier: Vec<(usize, usize)> = Vec::new();
        let mut wave_vals: Vec<(usize, [f32; 4])> = Vec::new();
        while !frontier.is_empty() {
            wave_vals.clear();
            next_frontier.clear();
            for &(lx, ly) in &frontier {
                let idx = ly * ww + lx;
                let mut sum = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for &(dy, dx, wt) in &NEIGHBORS_8 {
                    let ny = ly as i32 + dy;
                    let nx = lx as i32 + dx;
                    if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                        let nidx = ny as usize * ww + nx as usize;
                        if filled[nidx] {
                            for c in 0..4 {
                                sum[c] += smooth_buf[nidx][c] * wt;
                            }
                            wsum += wt;
                        }
                    }
                }
                if wsum > 0.0 {
                    wave_vals.push((
                        idx,
                        [sum[0] / wsum, sum[1] / wsum, sum[2] / wsum, sum[3] / wsum],
                    ));
                }
            }
            for &(idx, val) in &wave_vals {
                smooth_buf[idx] = val;
                filled[idx] = true;
            }
            for &(lx, ly) in &frontier {
                for &(dy, dx, _) in &NEIGHBORS_8 {
                    let ny = ly as i32 + dy;
                    let nx = lx as i32 + dx;
                    if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                        let nux = nx as usize;
                        let nuy = ny as usize;
                        let nidx = nuy * ww + nux;
                        if is_hole[nidx] && !filled[nidx] && !in_frontier[nidx] {
                            in_frontier[nidx] = true;
                            next_frontier.push((nux, nuy));
                        }
                    }
                }
            }
            std::mem::swap(&mut frontier, &mut next_frontier);
        }

        const LAPLACIAN_8: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, 0.25),
            (-1, 1, 0.25),
            (1, -1, 0.25),
            (1, 1, 0.25),
        ];
        let relax_iters = (mask_rect.width().max(mask_rect.height()) / 2).clamp(24, 64);
        for _ in 0..relax_iters {
            for &(lx, ly) in &hole_coords {
                let idx = ly * ww + lx;
                let mut sum = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for &(dy, dx, wt) in &LAPLACIAN_8 {
                    let ny = ly as i32 + dy;
                    let nx = lx as i32 + dx;
                    if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                        let nidx = ny as usize * ww + nx as usize;
                        for c in 0..4 {
                            sum[c] += smooth_buf[nidx][c] * wt;
                        }
                        wsum += wt;
                    }
                }
                if wsum > 0.0 {
                    for c in 0..4 {
                        smooth_buf[idx][c] = sum[c] / wsum;
                    }
                }
            }
        }
    } else {
        // Fallback when stroke covers entire working rectangle: seed from source pixels.
        for &(lx, ly) in &hole_coords {
            let px = work.x0 + lx as u32;
            let py = work.y0 + ly as u32;
            let sx = px as i32 + ox;
            let sy = py as i32 + oy;
            if sx >= 0 && sx < width as i32 && sy >= 0 && sy < height as i32 {
                let s_off = (sy as usize * width as usize + sx as usize) * 4;
                let a = source_buf[s_off + 3] as f32 / 255.0;
                smooth_buf[ly * ww + lx] = [
                    source_buf[s_off] as f32 * a,
                    source_buf[s_off + 1] as f32 * a,
                    source_buf[s_off + 2] as f32 * a,
                    a,
                ];
            }
        }
    }

    let mut mod_x0 = width;
    let mut mod_y0 = height;
    let mut mod_x1 = 0u32;
    let mut mod_y1 = 0u32;

    for &(lx, ly) in &hole_coords {
        let px = work.x0 + lx as u32;
        let py = work.y0 + ly as u32;
        let sel_a = selection.map_or(1.0, |m| m.alpha_at(px, py));
        if sel_a <= 1e-4 {
            continue;
        }
        let p_idx = py as usize * width as usize + px as usize;
        let eff_w = (mask[p_idx] * opacity * sel_a).clamp(0.0, 1.0);
        if eff_w <= 1e-4 {
            continue;
        }

        let pm = smooth_buf[ly * ww + lx];
        let healed_a = pm[3].clamp(0.0, 1.0);
        let (base_r, base_g, base_b) = if healed_a > 1e-4 {
            (pm[0] / healed_a, pm[1] / healed_a, pm[2] / healed_a)
        } else {
            (0.0, 0.0, 0.0)
        };

        let sx = px as i32 + ox;
        let sy = py as i32 + oy;
        let hf = if sx >= 0 && sx < width as i32 && sy >= 0 && sy < height as i32 {
            let s_off = (sy as usize * width as usize + sx as usize) * 4;
            if source_buf[s_off + 3] > 0 {
                let mut sum_rgb = [0.0f32; 3];
                let mut w_sum = 0.0f32;
                for ky in -2..=2 {
                    let ny = sy + ky;
                    if ny < 0 || ny >= height as i32 {
                        continue;
                    }
                    for kx in -2..=2 {
                        let nx = sx + kx;
                        if nx < 0 || nx >= width as i32 {
                            continue;
                        }
                        let n_off = (ny as usize * width as usize + nx as usize) * 4;
                        let na = source_buf[n_off + 3] as f32 / 255.0;
                        if na > 0.0 {
                            sum_rgb[0] += source_buf[n_off] as f32 * na;
                            sum_rgb[1] += source_buf[n_off + 1] as f32 * na;
                            sum_rgb[2] += source_buf[n_off + 2] as f32 * na;
                            w_sum += na;
                        }
                    }
                }
                if w_sum > 1e-4 {
                    [
                        source_buf[s_off] as f32 - sum_rgb[0] / w_sum,
                        source_buf[s_off + 1] as f32 - sum_rgb[1] / w_sum,
                        source_buf[s_off + 2] as f32 - sum_rgb[2] / w_sum,
                    ]
                } else {
                    [0.0; 3]
                }
            } else {
                [0.0; 3]
            }
        } else {
            [0.0; 3]
        };

        let hr = (base_r + hf[0]).clamp(0.0, 255.0);
        let hg = (base_g + hf[1]).clamp(0.0, 255.0);
        let hb = (base_b + hf[2]).clamp(0.0, 255.0);

        let off = p_idx * 4;
        let orig = [
            before_snapshot[off],
            before_snapshot[off + 1],
            before_snapshot[off + 2],
            before_snapshot[off + 3],
        ];
        let out = if alpha_locked {
            if orig[3] == 0 {
                orig
            } else {
                [
                    (orig[0] as f32 + (hr - orig[0] as f32) * eff_w)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (orig[1] as f32 + (hg - orig[1] as f32) * eff_w)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (orig[2] as f32 + (hb - orig[2] as f32) * eff_w)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    orig[3],
                ]
            }
        } else {
            let oa = orig[3] as f32 / 255.0;
            let out_a = (oa + (healed_a - oa) * eff_w).clamp(0.0, 1.0);
            if out_a <= 1e-4 {
                [0, 0, 0, 0]
            } else {
                let out_r =
                    (orig[0] as f32 * oa + (hr * healed_a - orig[0] as f32 * oa) * eff_w) / out_a;
                let out_g =
                    (orig[1] as f32 * oa + (hg * healed_a - orig[1] as f32 * oa) * eff_w) / out_a;
                let out_b =
                    (orig[2] as f32 * oa + (hb * healed_a - orig[2] as f32 * oa) * eff_w) / out_a;
                [
                    out_r.round().clamp(0.0, 255.0) as u8,
                    out_g.round().clamp(0.0, 255.0) as u8,
                    out_b.round().clamp(0.0, 255.0) as u8,
                    (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
                ]
            }
        };

        if dst[off..off + 4] != out {
            dst[off..off + 4].copy_from_slice(&out);
            mod_x0 = mod_x0.min(px);
            mod_y0 = mod_y0.min(py);
            mod_x1 = mod_x1.max(px + 1);
            mod_y1 = mod_y1.max(py + 1);
        }
    }

    if mod_x0 >= mod_x1 || mod_y0 >= mod_y1 {
        return None;
    }
    let dirty_rect = PixelRect {
        x0: mod_x0,
        y0: mod_y0,
        x1: mod_x1,
        y1: mod_y1,
    };
    let before = extract_rgba_patch(&before_snapshot, width, dirty_rect);
    let after = extract_rgba_patch(dst, width, dirty_rect);
    if before == after {
        return None;
    }
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect: dirty_rect,
        before,
        after,
    })
}

fn diff_bounds_rgba(before: &[u8], after: &[u8], w: u32, h: u32) -> Option<PixelRect> {
    let cw = w as usize;
    let ch = h as usize;
    if before.len() != cw * ch * 4 || after.len() != cw * ch * 4 {
        return None;
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..ch {
        let row_base = y * cw * 4;
        for x in 0..cw {
            let off = row_base + x * 4;
            if before[off..off + 4] != after[off..off + 4] {
                min_x = min_x.min(x as u32);
                min_y = min_y.min(y as u32);
                max_x = max_x.max(x as u32 + 1);
                max_y = max_y.max(y as u32 + 1);
            }
        }
    }
    if min_x < max_x && min_y < max_y {
        Some(PixelRect {
            x0: min_x,
            y0: min_y,
            x1: max_x,
            y1: max_y,
        })
    } else {
        None
    }
}

const CORE_ROBOTO_BYTES: &[u8] =
    include_bytes!("../../ui-components/assets/fonts/Roboto-Regular.ttf");
const CORE_ROBOTO_CONDENSED_BYTES: &[u8] =
    include_bytes!("../../ui-components/assets/fonts/RobotoCondensed-Regular.ttf");
const CORE_NOTO_SERIF_BYTES: &[u8] =
    include_bytes!("../../ui-components/assets/fonts/NotoSerif-Regular.ttf");
const CORE_NOTO_SERIF_DISPLAY_BYTES: &[u8] =
    include_bytes!("../../ui-components/assets/fonts/NotoSerifDisplay-Regular.ttf");
const CORE_LIBERATION_SERIF_BYTES: &[u8] =
    include_bytes!("../../ui-components/assets/fonts/LiberationSerif-Regular.ttf");
const CORE_NOTO_SANS_MONO_BYTES: &[u8] =
    include_bytes!("../../ui-components/assets/fonts/NotoSansMono-Regular.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum CoreEmbeddedFont {
    Roboto,
    RobotoCondensed,
    NotoSerif,
    NotoSerifDisplay,
    LiberationSerif,
    NotoSansMono,
}

impl CoreEmbeddedFont {
    fn from_key(key: &str) -> Self {
        let norm = key.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        match norm.as_str() {
            "roboto_condensed" => Self::RobotoCondensed,
            "noto_serif" => Self::NotoSerif,
            "noto_serif_display" => Self::NotoSerifDisplay,
            "liberation_serif" => Self::LiberationSerif,
            "noto_sans_mono" => Self::NotoSansMono,
            // Roboto serves as the deterministic built-in sans-serif fallback for `"noto_sans"`
            // and unrecognized keys without requiring OS font scans or GUI crate dependencies.
            _ => Self::Roboto,
        }
    }

    const fn bytes(self) -> &'static [u8] {
        match self {
            Self::Roboto => CORE_ROBOTO_BYTES,
            Self::RobotoCondensed => CORE_ROBOTO_CONDENSED_BYTES,
            Self::NotoSerif => CORE_NOTO_SERIF_BYTES,
            Self::NotoSerifDisplay => CORE_NOTO_SERIF_DISPLAY_BYTES,
            Self::LiberationSerif => CORE_LIBERATION_SERIF_BYTES,
            Self::NotoSansMono => CORE_NOTO_SANS_MONO_BYTES,
        }
    }

    const fn fallback_family(self) -> &'static str {
        match self {
            Self::Roboto => "Roboto",
            Self::RobotoCondensed => "Roboto Condensed",
            Self::NotoSerif => "Noto Serif",
            Self::NotoSerifDisplay => "Noto Serif Display",
            Self::LiberationSerif => "Liberation Serif",
            Self::NotoSansMono => "Noto Sans Mono",
        }
    }
}

type CoreFontDbEntry = (Arc<resvg::usvg::fontdb::Database>, String);

fn cached_core_fontdb(font: CoreEmbeddedFont) -> CoreFontDbEntry {
    static CACHE: OnceLock<Mutex<HashMap<CoreEmbeddedFont, CoreFontDbEntry>>> = OnceLock::new();
    let map_mutex = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map_mutex.lock()
        && let Some(entry) = guard.get(&font)
    {
        return entry.clone();
    }
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_font_data(font.bytes().to_vec());
    let family = db
        .faces()
        .next()
        .and_then(|f| f.families.first().map(|(name, _)| name.clone()))
        .unwrap_or_else(|| font.fallback_family().to_owned());
    let entry = (Arc::new(db), family);
    if let Ok(mut guard) = map_mutex.lock() {
        guard.insert(font, entry.clone());
    }
    entry
}

fn map_core_text_align(align: CoreTextAlign) -> VectorTextAlign {
    match align {
        CoreTextAlign::Left => VectorTextAlign::Left,
        CoreTextAlign::Center => VectorTextAlign::Center,
        CoreTextAlign::Right => VectorTextAlign::Right,
    }
}

fn xml_escape_text(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[allow(clippy::too_many_arguments)]
fn build_core_text_group_svg(
    lines: &[&str],
    family: &str,
    fsz: f32,
    line_h: f32,
    anchor_x: f32,
    text_anchor: &str,
    bold: bool,
    italic: bool,
    fill_rgba: [u8; 4],
    outline: Option<([u8; 4], f32)>,
) -> String {
    let mut tspans = String::new();
    for (idx, line) in lines.iter().enumerate() {
        let y = fsz * 0.92 + (idx as f32) * line_h;
        let esc = xml_escape_text(line);
        tspans.push_str(&format!(
            r#"<tspan x="{anchor_x:.2}" y="{y:.2}">{esc}</tspan>"#
        ));
    }

    let fill_hex = format!(
        "#{:02x}{:02x}{:02x}",
        fill_rgba[0], fill_rgba[1], fill_rgba[2]
    );
    let fill_op = f32::from(fill_rgba[3]) / 255.0;
    let bold_w = (fsz * 0.045).max(0.8);
    let fam_esc = xml_escape_text(family);

    let text_elements = match (outline, bold) {
        (Some((oc, ow)), true) => {
            let out_hex = format!("#{:02x}{:02x}{:02x}", oc[0], oc[1], oc[2]);
            let out_op = f32::from(oc[3]) / 255.0;
            let total_out = (ow * 2.0 + bold_w).max(1.0);
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="none" stroke="{out_hex}" stroke-opacity="{out_op:.4}" stroke-width="{total_out:.2}" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>
    <text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" fill-opacity="{fill_op:.4}" stroke="{fill_hex}" stroke-opacity="{fill_op:.4}" stroke-width="{bold_w:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
        (Some((oc, ow)), false) => {
            let out_hex = format!("#{:02x}{:02x}{:02x}", oc[0], oc[1], oc[2]);
            let out_op = f32::from(oc[3]) / 255.0;
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" fill-opacity="{fill_op:.4}" stroke="{out_hex}" stroke-opacity="{out_op:.4}" stroke-width="{:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#,
                (ow * 2.0).max(1.0)
            )
        }
        (None, true) => {
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" fill-opacity="{fill_op:.4}" stroke="{fill_hex}" stroke-opacity="{fill_op:.4}" stroke-width="{bold_w:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
        (None, false) => {
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" fill-opacity="{fill_op:.4}" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
    };

    if italic {
        let pivot_y = fsz * 0.5;
        format!(
            r#"<g transform="translate(0, {pivot_y:.2}) skewX(-12) translate(0, {:.2})">{text_elements}</g>"#,
            -pivot_y
        )
    } else {
        format!("<g>{text_elements}</g>")
    }
}

fn measure_text_layout_size(
    data: &VectorTextData,
    fill_rgba: [u8; 4],
    stroke: Option<[u8; 4]>,
    stroke_width: f32,
) -> [f32; 2] {
    let fsz = data.font_size.clamp(6.0, 512.0);
    let line_h = (fsz * data.line_height.clamp(0.8, 3.0)).ceil();
    if data.content.is_empty() {
        return [(fsz * 0.5).ceil().clamp(8.0, 4096.0), line_h];
    }
    let lines: Vec<&str> = data.content.split('\n').collect();
    let box_h = ((lines.len().max(1) as f32) * line_h).max(line_h);
    let (fontdb, family) = cached_core_fontdb(CoreEmbeddedFont::from_key(&data.font_key));
    let opts = resvg::usvg::Options {
        fontdb,
        ..resvg::usvg::Options::default()
    };
    let outline = stroke
        .filter(|_| stroke_width > 0.0)
        .map(|s| (s, stroke_width));
    let measure_group = build_core_text_group_svg(
        &lines,
        &family,
        fsz,
        line_h,
        0.0,
        "start",
        data.bold,
        data.italic,
        fill_rgba,
        outline,
    );
    let measure_svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="4096" viewBox="0 0 4096 4096">{measure_group}</svg>"#
    );
    let measured_w = resvg::usvg::Tree::from_str(&measure_svg, &opts)
        .map(|tree| tree.root().abs_stroke_bounding_box().width().max(fsz * 0.5))
        .unwrap_or_else(|_| fsz * 0.5);
    let box_w = data
        .box_width
        .map_or(measured_w, |bw| bw.max(measured_w))
        .ceil()
        .clamp(8.0, 4096.0);
    [box_w, box_h]
}

fn rasterize_core_vector_text(item: &VectorShapeItem) -> Option<RasterizedTextBitmap> {
    let data = item.text.as_ref()?;
    if data.content.is_empty() {
        return None;
    }
    let fill_rgba = item.fill.unwrap_or([0, 0, 0, 255]);
    let outline = item
        .stroke
        .filter(|_| item.stroke_width > 0.0)
        .map(|s| (s, item.stroke_width));
    let (fontdb, family) = cached_core_fontdb(CoreEmbeddedFont::from_key(&data.font_key));
    let opts = resvg::usvg::Options {
        fontdb,
        ..resvg::usvg::Options::default()
    };

    let lines: Vec<&str> = data.content.split('\n').collect();
    let fsz = data.font_size.clamp(6.0, 512.0);
    let line_h = (fsz * data.line_height.clamp(0.8, 3.0)).ceil();
    let [box_w, box_h] = if data.layout_size[0] >= 8.0 && data.layout_size[1] >= 8.0 {
        data.layout_size
    } else {
        measure_text_layout_size(data, fill_rgba, item.stroke, item.stroke_width)
    };

    let (text_anchor, anchor_x) = match data.align {
        VectorTextAlign::Left => ("start", 0.0f32),
        VectorTextAlign::Center => ("middle", box_w * 0.5),
        VectorTextAlign::Right => ("end", box_w),
    };
    let group_svg = build_core_text_group_svg(
        &lines,
        &family,
        fsz,
        line_h,
        anchor_x,
        text_anchor,
        data.bold,
        data.italic,
        fill_rgba,
        outline,
    );

    let extra_pad = (fsz * 0.45
        + outline.map_or(0.0, |(_, ow)| ow * 2.5)
        + if data.italic { fsz * 0.25 } else { 0.0 })
    .ceil();
    let cx = box_w * 0.5;
    let cy = box_h * 0.5;
    let half_w = box_w * 0.5 + extra_pad;
    let half_h = box_h * 0.5 + extra_pad;
    let (sin, cos) = data.rotation_rad.sin_cos();
    let rot_half_w = (half_w * cos.abs() + half_h * sin.abs()).ceil();
    let rot_half_h = (half_w * sin.abs() + half_h * cos.abs()).ceil();

    let canvas_w = ((rot_half_w * 2.0).ceil() as u32).clamp(1, 4096);
    let canvas_h = ((rot_half_h * 2.0).ceil() as u32).clamp(1, 4096);
    let tx = rot_half_w - cx;
    let ty = rot_half_h - cy;
    let rot_deg = data.rotation_rad.to_degrees();

    let render_svg = if data.rotation_rad.abs() > 1e-5 {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{canvas_w}" height="{canvas_h}" viewBox="0 0 {canvas_w} {canvas_h}">
  <g transform="rotate({rot_deg:.3}, {rot_half_w:.2}, {rot_half_h:.2}) translate({tx:.2}, {ty:.2})">
    {group_svg}
  </g>
</svg>"#
        )
    } else {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{canvas_w}" height="{canvas_h}" viewBox="0 0 {canvas_w} {canvas_h}">
  <g transform="translate({tx:.2}, {ty:.2})">
    {group_svg}
  </g>
</svg>"#
        )
    };

    let tree = resvg::usvg::Tree::from_str(&render_svg, &opts).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(canvas_w, canvas_h)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    let raw = pixmap.data();
    let mut straight = vec![0u8; raw.len()];
    let mut any_visible = false;
    for (src, dst) in raw
        .as_chunks::<4>()
        .0
        .iter()
        .zip(straight.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        any_visible = true;
        if a == 255 {
            *dst = *src;
        } else {
            let af = f32::from(a) / 255.0;
            dst[0] = ((f32::from(src[0]) / af).clamp(0.0, 255.0)).round() as u8;
            dst[1] = ((f32::from(src[1]) / af).clamp(0.0, 255.0)).round() as u8;
            dst[2] = ((f32::from(src[2]) / af).clamp(0.0, 255.0)).round() as u8;
            dst[3] = a;
        }
    }
    if !any_visible {
        return None;
    }

    let origin_x = (data.anchor[0] - tx).round() as i32;
    let origin_y = (data.anchor[1] - ty).round() as i32;
    Some(RasterizedTextBitmap {
        width: canvas_w,
        height: canvas_h,
        origin_x,
        origin_y,
        rgba: straight,
    })
}
