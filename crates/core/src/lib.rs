pub mod engine;
pub mod io;
pub mod runtime_store;

use std::path::Path;

pub use engine::transform::{
    downsample_thumbnail_rgba, mask_to_thumbnail_rgba, solid_thumbnail_rgba,
};
use fw_protocol::{CommandResponse, Envelope, ProtocolError};
use fw_runtime::AppCore;
use painter_protocol::{
    AppCommand, AppEvent, AppQuery, AppState, BackgroundMode, BitDepth, ColorModel, ColorProfile,
    DocumentTab, LayerItem, LayerNodeKind, MeasurementUnit, PreferencesState, SelectionModifyOp,
    protocol_schema_json, sanitized_document_name,
};
pub use runtime_store::{
    CoreDocumentRuntime, CoreRenderSnapshot, RenderStoreHandle, RenderStoreSnapshot,
    render_layer_thumbnail_with,
};

pub struct PainterCore {
    state: AppState,
    next_doc_id: u64,
    next_layer_id: u64,
    runtime: CoreDocumentRuntime,
}

impl Default for PainterCore {
    fn default() -> Self {
        Self {
            state: AppState::default(),
            next_doc_id: 2,
            next_layer_id: 3,
            runtime: CoreDocumentRuntime::default(),
        }
    }
}

impl PainterCore {
    pub fn render_store(&self) -> RenderStoreHandle {
        self.runtime.handle.clone()
    }

    fn resolve_doc(&self, doc_id: Option<u64>) -> Option<&DocumentTab> {
        match doc_id {
            Some(id) => self.state.documents.iter().find(|d| d.id == id),
            None => self.state.active_document(),
        }
    }

    pub fn render_snapshot(&self, doc_id: Option<u64>) -> Option<CoreRenderSnapshot> {
        let doc = self.resolve_doc(doc_id)?;
        Some(self.runtime.render_snapshot(doc))
    }

    pub fn composite_doc_region_rgba(
        &self,
        doc_id: Option<u64>,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>> {
        let doc = self.resolve_doc(doc_id)?;
        Some(
            self.runtime
                .composite_doc_region_rgba(doc, x, y, width, height),
        )
    }
    fn push_history(&mut self, entry: impl Into<String>) {
        self.state.history_entries.push(entry.into());
        if self.state.history_entries.len() > 64 {
            let overflow = self.state.history_entries.len() - 64;
            self.state.history_entries.drain(0..overflow);
        }
    }

    fn sanitize_preferences(mut prefs: PreferencesState) -> PreferencesState {
        prefs.ui_scale_pct = prefs.ui_scale_pct.map(|v| v.clamp(75, 200));
        prefs.font_scale_pct = prefs.font_scale_pct.clamp(80, 150);
        prefs
    }
}

impl AppCore for PainterCore {
    type State = AppState;
    type Command = AppCommand;
    type Query = AppQuery;
    type Event = AppEvent;
    type Custom = ();

    fn snapshot(&self) -> Self::State {
        self.state.clone()
    }

    fn revision(&self) -> u64 {
        self.state.revision
    }

    fn dispatch(&mut self, envelope: Envelope<Self::Command>) -> CommandResponse {
        match envelope.command {
            AppCommand::NewDocument {
                title,
                width,
                height,
                dpi,
                unit,
                color_model,
                bit_depth,
                color_profile,
                background_mode,
                background_rgba,
                add_empty_layer,
            } => {
                let id = self.next_doc_id;
                self.next_doc_id += 1;
                let w = width.unwrap_or(1920).clamp(16, 30000);
                let h = height.unwrap_or(1080).clamp(16, 30000);
                let d = dpi.unwrap_or(72).clamp(36, 1200);
                let raw_title = title.unwrap_or_default();
                let sanitized = sanitized_document_name(&raw_title);
                let title = if sanitized.is_empty() {
                    format!("Untitled-{id}")
                } else {
                    sanitized
                };
                let bg_mode = background_mode.unwrap_or(BackgroundMode::AsCanvasColor);
                let bg_rgba = background_rgba.unwrap_or([255, 255, 255, 255]);
                let _add_paint = add_empty_layer.unwrap_or(true);
                let model = color_model.unwrap_or(ColorModel::Rgba);
                let depth = bit_depth.unwrap_or(BitDepth::UInt8);
                let profile = color_profile.unwrap_or(if depth.is_float() {
                    ColorProfile::SrgbLinear
                } else {
                    ColorProfile::Srgb
                });

                // Always start with an editable Paint Layer 1; the locked bottom Background
                // is stored in `background_rgba` and serialized with `photon:role="canvas-background"`.
                let paint_id = self.next_layer_id;
                self.next_layer_id += 1;
                let layers = vec![LayerItem::new_of_kind(
                    paint_id,
                    LayerNodeKind::Paint,
                    "Paint Layer 1",
                    None,
                )];
                let active_layer_id = paint_id;

                let doc = DocumentTab {
                    id,
                    title: title.clone(),
                    file_path: None,
                    import_path: None,
                    width: w,
                    height: h,
                    dpi: d,
                    unit: unit.unwrap_or(MeasurementUnit::Pixels),
                    color_model: model,
                    bit_depth: depth,
                    color_profile: profile,
                    background_mode: bg_mode,
                    background_rgba: bg_rgba,
                    zoom_pct: 100,
                    dirty: false,
                    layers,
                    active_layer_id,
                    selected_layer_ids: std::collections::BTreeSet::new(),
                    guides: Vec::new(),
                };
                self.runtime.init_empty_paint_layer(paint_id, w, h);
                self.state.documents.push(doc);
                self.state.active_doc_id = Some(id);
                self.push_history(format!(
                    "New Document: {title} ({w}×{h} {}/{})",
                    model.short_label(),
                    depth.short_label()
                ));
                self.runtime.publish();
            }
            AppCommand::OpenDocument {
                title,
                width,
                height,
                dpi,
                file_path,
                import_path,
                background_rgba,
                layers,
            } => {
                let id = self.next_doc_id;
                self.next_doc_id += 1;
                let mut assigned_layers = Vec::with_capacity(layers.len().max(1));
                let mut restored_ids = std::collections::HashMap::new();
                for mut l in layers {
                    if l.id != 0 {
                        restored_ids.entry(l.id).or_insert(self.next_layer_id);
                    }
                    let lid = self.next_layer_id;
                    self.next_layer_id += 1;
                    l.id = lid;
                    assigned_layers.push(l);
                }
                for layer in &mut assigned_layers {
                    layer.parent_id = layer
                        .parent_id
                        .and_then(|id| restored_ids.get(&id).copied())
                        .filter(|id| *id != layer.id);
                    layer.clone_source_id = layer
                        .clone_source_id
                        .and_then(|id| restored_ids.get(&id).copied());
                }
                let topology = assigned_layers.clone();
                for layer in &mut assigned_layers {
                    if layer.parent_id.is_some() && !valid_layer_ancestry(layer.id, &topology, &[])
                    {
                        layer.parent_id = None;
                    }
                }
                let mask_parents: std::collections::HashSet<_> = assigned_layers
                    .iter()
                    .filter(|layer| layer.kind.is_mask())
                    .filter_map(|layer| layer.parent_id)
                    .collect();
                for layer in &mut assigned_layers {
                    if mask_parents.contains(&layer.id) {
                        layer.has_mask = true;
                    }
                }
                if assigned_layers.is_empty() {
                    let lid = self.next_layer_id;
                    self.next_layer_id += 1;
                    assigned_layers.push(LayerItem::new_of_kind(
                        lid,
                        LayerNodeKind::Paint,
                        "Paint Layer 1",
                        None,
                    ));
                }
                let active_layer_id = assigned_layers.first().map(|l| l.id).unwrap_or(0);
                let doc = DocumentTab {
                    id,
                    title: title.clone(),
                    file_path,
                    import_path,
                    width: width.clamp(1, 30000),
                    height: height.clamp(1, 30000),
                    dpi: dpi.clamp(36, 1200),
                    unit: MeasurementUnit::Pixels,
                    color_model: ColorModel::Rgba,
                    bit_depth: BitDepth::UInt8,
                    color_profile: ColorProfile::Srgb,
                    background_mode: BackgroundMode::AsCanvasColor,
                    background_rgba: background_rgba.unwrap_or([0, 0, 0, 0]),
                    zoom_pct: 100,
                    dirty: false,
                    layers: assigned_layers,
                    active_layer_id,
                    selected_layer_ids: std::collections::BTreeSet::new(),
                    guides: Vec::new(),
                };
                let clamped_w = width.clamp(1, 30000);
                let clamped_h = height.clamp(1, 30000);
                for layer in &doc.layers {
                    if layer.kind == LayerNodeKind::Vector {
                        self.runtime
                            .init_vector_layer(layer.id, clamped_w, clamped_h, Vec::new());
                    } else if layer.kind.is_raster_paintable() {
                        self.runtime
                            .init_empty_paint_layer(layer.id, clamped_w, clamped_h);
                    }
                }
                self.state.documents.push(doc);
                self.state.active_doc_id = Some(id);
                self.push_history(format!("Open: {title} ({width}×{height})"));
                self.runtime.publish();
            }
            AppCommand::SetDocumentBackground { rgba } => {
                if let Some(doc) = self.state.active_document_mut() {
                    doc.background_rgba = rgba;
                    doc.dirty = true;
                    let label = if rgba[3] == 0 {
                        "Transparent".to_owned()
                    } else {
                        format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
                    };
                    self.push_history(format!("Background: {label}"));
                }
            }
            AppCommand::ResizeDocument {
                width,
                height,
                background_rgba,
            } => {
                let _ = self.runtime.resize_canvas_all(
                    &mut self.state,
                    width.clamp(1, 16_384),
                    height.clamp(1, 16_384),
                    [1, 1],
                    background_rgba,
                );
                self.runtime.publish();
            }
            AppCommand::CloneBackgroundToLayer => {
                let next_lid = self.next_layer_id;
                let mut created_doc: Option<(DocumentTab, String)> = None;
                if let Some(doc) = self.state.active_document_mut() {
                    let name = unique_layer_name(&doc.layers, "Background Layer");
                    doc.layers.push(LayerItem::new_of_kind(
                        next_lid,
                        LayerNodeKind::Paint,
                        name.clone(),
                        None,
                    ));
                    doc.active_layer_id = next_lid;
                    doc.selected_layer_ids.clear();
                    doc.dirty = true;
                    created_doc = Some((doc.clone(), name));
                }
                if let Some((doc_snap, name)) = created_doc {
                    self.next_layer_id += 1;
                    self.runtime.clone_background_layer(&doc_snap, next_lid);
                    self.push_history(format!("Clone Background -> {name}"));
                    self.runtime.publish();
                }
            }
            AppCommand::MarkSaved {
                id,
                file_path,
                title,
            } => {
                if let Some(doc) = self.state.documents.iter_mut().find(|d| d.id == id) {
                    if let Some(p) = file_path {
                        doc.file_path = Some(p);
                    }
                    if let Some(t) = title {
                        doc.title = t;
                    }
                    doc.dirty = false;
                }
            }
            AppCommand::MarkDirty { id } => {
                if let Some(doc) = self.state.documents.iter_mut().find(|d| d.id == id) {
                    doc.dirty = true;
                }
            }
            AppCommand::CloseDocument { id } => {
                if let Some(idx) = self.state.documents.iter().position(|d| d.id == id) {
                    let removed = self.state.documents.remove(idx);
                    self.runtime.remove_document_resources(&removed);
                    if self.state.active_doc_id == Some(id) {
                        self.state.active_doc_id = self
                            .state
                            .documents
                            .get(idx.saturating_sub(1))
                            .or_else(|| self.state.documents.first())
                            .map(|d| d.id);
                    }
                    self.runtime.publish();
                }
            }
            AppCommand::SelectDocument { id } => {
                if let Some(target_id) = id {
                    if self.state.documents.iter().any(|d| d.id == target_id) {
                        self.state.active_doc_id = Some(target_id);
                    }
                } else {
                    self.state.active_doc_id = None;
                }
            }
            AppCommand::SelectTool { tool } => {
                self.state.active_tool = tool;
            }
            AppCommand::SetBrushOptions {
                size,
                hardness,
                opacity,
                flow,
            } => {
                if let Some(s) = size {
                    self.state.brush_size = s.clamp(1, 500);
                }
                if let Some(h) = hardness {
                    self.state.brush_hardness = h.min(100);
                }
                if let Some(o) = opacity {
                    self.state.brush_opacity = o.min(100);
                }
                if let Some(f) = flow {
                    self.state.brush_flow = f.min(100);
                }
            }
            AppCommand::SetBrushTipOptions {
                tip_shape,
                spacing_pct,
                roundness_pct,
                angle_deg,
                smoothing_mode,
                smoothing_pct,
            } => {
                if let Some(sh) = tip_shape {
                    self.state.brush_tip_shape = sh;
                }
                if let Some(sp) = spacing_pct {
                    self.state.brush_spacing_pct = sp.clamp(1, 200);
                }
                if let Some(rn) = roundness_pct {
                    self.state.brush_roundness_pct = rn.clamp(10, 100);
                }
                if let Some(ang) = angle_deg {
                    self.state.brush_angle_deg = ang.clamp(-180, 180);
                }
                if let Some(sm) = smoothing_mode {
                    self.state.brush_smoothing_mode = sm;
                }
                if let Some(spct) = smoothing_pct {
                    self.state.brush_smoothing_pct = spct.min(100);
                }
            }
            AppCommand::ApplyBrushPreset {
                preset_id,
                tip_shape,
                size,
                hardness,
                opacity,
                flow,
                spacing_pct,
                roundness_pct,
                angle_deg,
                smoothing_mode,
                smoothing_pct,
                eraser_mode,
            } => {
                self.state.brush_preset_id = preset_id;
                self.state.brush_tip_shape = tip_shape;
                self.state.brush_size = size.clamp(1, 500);
                self.state.brush_hardness = hardness.min(100);
                self.state.brush_opacity = opacity.min(100);
                self.state.brush_flow = flow.min(100);
                self.state.brush_spacing_pct = spacing_pct.clamp(1, 200);
                self.state.brush_roundness_pct = roundness_pct.clamp(10, 100);
                self.state.brush_angle_deg = angle_deg.clamp(-180, 180);
                self.state.brush_smoothing_mode = smoothing_mode;
                self.state.brush_smoothing_pct = smoothing_pct.min(100);
                self.state.eraser_mode = eraser_mode;
            }
            AppCommand::ToggleEraserMode => {
                self.state.eraser_mode = !self.state.eraser_mode;
            }
            AppCommand::SetSelectionOptions { op, wand_tolerance } => {
                if let Some(o) = op {
                    self.state.selection_op = o;
                }
                if let Some(tol) = wand_tolerance {
                    self.state.wand_tolerance = tol;
                }
            }
            AppCommand::SetForegroundColor { rgb } => {
                self.state.fg_color = rgb;
            }
            AppCommand::SetBackgroundColor { rgb } => {
                self.state.bg_color = rgb;
            }
            AppCommand::SwapColors => {
                std::mem::swap(&mut self.state.fg_color, &mut self.state.bg_color);
            }
            AppCommand::ResetColors => {
                self.state.fg_color = [0x00, 0x00, 0x00];
                self.state.bg_color = [0xff, 0xff, 0xff];
            }
            AppCommand::AddLayer { name } => {
                let layer_id = self.next_layer_id;
                self.next_layer_id += 1;
                if let Some(doc) = self.state.active_document_mut() {
                    let layer_name =
                        name.unwrap_or_else(|| unique_layer_name(&doc.layers, "Paint Layer"));
                    let parent_id = doc
                        .layers
                        .iter()
                        .find(|l| l.id == doc.active_layer_id)
                        .and_then(|l| {
                            if l.kind.is_group() {
                                Some(l.id)
                            } else {
                                l.parent_id
                            }
                        });
                    let insert_pos = doc
                        .layers
                        .iter()
                        .position(|l| l.id == doc.active_layer_id)
                        .map(|p| {
                            if doc.layers[p].kind.is_group() {
                                p + 1
                            } else {
                                p
                            }
                        })
                        .unwrap_or(0);
                    doc.layers.insert(
                        insert_pos,
                        LayerItem::new_of_kind(
                            layer_id,
                            LayerNodeKind::Paint,
                            layer_name.clone(),
                            parent_id,
                        ),
                    );
                    doc.active_layer_id = layer_id;
                    doc.selected_layer_ids.clear();
                    doc.dirty = true;
                    let (w, h) = (doc.width, doc.height);
                    self.runtime.init_empty_paint_layer(layer_id, w, h);
                    self.push_history(format!("Add Layer: {layer_name}"));
                    self.runtime.publish();
                }
            }
            AppCommand::AddLayerOfKind {
                kind,
                name,
                parent_id,
            } => {
                let layer_id = self.next_layer_id;
                self.next_layer_id += 1;
                let fg = self.state.fg_color;
                if let Some(doc) = self.state.active_document_mut() {
                    let layer_name = name.unwrap_or_else(|| {
                        unique_layer_name(&doc.layers, kind.default_name_prefix())
                    });
                    let active_id = doc.active_layer_id;
                    let resolved_parent = if kind.is_mask() {
                        parent_id.or(Some(active_id))
                    } else {
                        parent_id.or_else(|| {
                            doc.layers.iter().find(|l| l.id == active_id).and_then(|l| {
                                if l.kind.is_group() {
                                    Some(l.id)
                                } else {
                                    l.parent_id
                                }
                            })
                        })
                    };
                    if kind.is_mask()
                        && let Some(pid) = resolved_parent
                        && let Some(parent) = doc.layers.iter_mut().find(|l| l.id == pid)
                    {
                        parent.has_mask = true;
                    }
                    let mut item =
                        LayerItem::new_of_kind(layer_id, kind, layer_name.clone(), resolved_parent);
                    if kind == LayerNodeKind::Clone {
                        item.clone_source_id = Some(active_id);
                    } else if kind == LayerNodeKind::Fill {
                        item.fill_rgba = Some([fg[0], fg[1], fg[2], 255]);
                    }
                    let anchor = if kind.is_mask() {
                        resolved_parent.unwrap_or(active_id)
                    } else {
                        active_id
                    };
                    let insert_pos = doc
                        .layers
                        .iter()
                        .position(|layer| layer.id == anchor)
                        .map(|index| {
                            if kind.is_mask() || doc.layers[index].kind.is_group() {
                                index + 1
                            } else {
                                index
                            }
                        })
                        .unwrap_or(0);
                    doc.layers.insert(insert_pos, item);
                    doc.active_layer_id = layer_id;
                    doc.selected_layer_ids.clear();
                    doc.dirty = true;
                    let (w, h) = (doc.width, doc.height);
                    if kind == LayerNodeKind::Vector {
                        self.runtime.init_vector_layer(layer_id, w, h, Vec::new());
                    } else if kind.is_raster_paintable() {
                        self.runtime.init_empty_paint_layer(layer_id, w, h);
                    }
                    self.push_history(format!("Add {kind:?}: {layer_name}"));
                    self.runtime.publish();
                }
            }
            AppCommand::DuplicateLayer { id } => {
                let new_id = self.next_layer_id;
                let mut dup_info: Option<(String, std::collections::HashMap<u64, u64>, u32, u32)> =
                    None;
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(pos) = doc.layers.iter().position(|l| l.id == id)
                {
                    let ids = painter_protocol::layer_subtree_ids(&doc.layers, id);
                    let replacements: std::collections::HashMap<_, _> =
                        ids.iter().copied().zip(new_id..).collect();
                    let mut clones: Vec<_> = doc
                        .layers
                        .iter()
                        .filter_map(|layer| {
                            let mut copy = layer.clone();
                            copy.id = *replacements.get(&layer.id)?;
                            copy.parent_id = layer
                                .parent_id
                                .map(|pid| replacements.get(&pid).copied().unwrap_or(pid));
                            copy.clone_source_id = layer
                                .clone_source_id
                                .map(|sid| replacements.get(&sid).copied().unwrap_or(sid));
                            Some(copy)
                        })
                        .collect();
                    let mut root_name = String::new();
                    if let Some(root) = clones
                        .iter_mut()
                        .find(|layer| layer.id == replacements[&id])
                    {
                        root.name = unique_layer_name(&doc.layers, &format!("{} Copy", root.name));
                        root_name = root.name.clone();
                    }
                    doc.layers.splice(pos..pos, clones);
                    doc.active_layer_id = replacements[&id];
                    doc.selected_layer_ids.clear();
                    doc.dirty = true;
                    self.next_layer_id += ids.len() as u64;
                    dup_info = Some((root_name, replacements, doc.width, doc.height));
                }
                if let Some((name, replacements, w, h)) = dup_info {
                    self.runtime.duplicate_layer_buffers(&replacements, w, h);
                    self.push_history(format!("Duplicate Layer: {name}"));
                    self.runtime.publish();
                }
            }
            AppCommand::RestoreLayerSubtree {
                doc_id,
                index,
                layers,
                active_layer_id,
            } => {
                if let Some(doc) = self.state.active_document_mut()
                    && doc.id == doc_id
                    && layers.iter().any(|layer| layer.id == active_layer_id)
                    && layers.iter().enumerate().all(|(index, layer)| {
                        layer.id > 0
                            && layer.id < u64::MAX
                            && layers[..index]
                                .iter()
                                .all(|existing| existing.id != layer.id)
                            && doc.layers.iter().all(|existing| existing.id != layer.id)
                            && valid_layer_ancestry(layer.id, &layers, &doc.layers)
                    })
                {
                    if let Some(highest) = layers.iter().map(|layer| layer.id).max() {
                        self.next_layer_id = self.next_layer_id.max(highest.saturating_add(1));
                    }
                    let index = index.min(doc.layers.len());
                    let mask_parents: Vec<_> = layers
                        .iter()
                        .filter(|layer| layer.kind.is_mask())
                        .filter_map(|layer| layer.parent_id)
                        .collect();
                    doc.layers.splice(index..index, layers);
                    for layer in &mut doc.layers {
                        if mask_parents.contains(&layer.id) {
                            layer.has_mask = true;
                        }
                    }
                    doc.active_layer_id = active_layer_id;
                    doc.selected_layer_ids.clear();
                    doc.dirty = true;
                }
            }
            AppCommand::ReplaceLayerStack {
                doc_id,
                layers,
                active_layer_id,
            } => {
                let valid = layers.iter().any(|layer| layer.id == active_layer_id)
                    && layers.iter().enumerate().all(|(index, layer)| {
                        layer.id > 0
                            && layer.id < u64::MAX
                            && layers[..index].iter().all(|prior| prior.id != layer.id)
                            && valid_layer_ancestry(layer.id, &layers, &[])
                    })
                    && self
                        .state
                        .documents
                        .iter()
                        .filter(|doc| doc.id != doc_id)
                        .all(|doc| {
                            !doc.layers
                                .iter()
                                .any(|existing| layers.iter().any(|layer| layer.id == existing.id))
                        });
                if valid
                    && let Some(doc) = self.state.active_document_mut()
                    && doc.id == doc_id
                {
                    for layer in &layers {
                        self.next_layer_id = self.next_layer_id.max(layer.id + 1);
                    }
                    doc.layers = layers;
                    doc.active_layer_id = active_layer_id;
                    doc.selected_layer_ids
                        .retain(|id| doc.layers.iter().any(|l| l.id == *id));
                    doc.dirty = true;
                }
            }
            AppCommand::MergeLayerDown { id } => {
                if let Err(msg) = self.runtime.merge_layer_down(&mut self.state, id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("merge_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::GroupSelectedLayer { id, clipping } => {
                let group_id = self.next_layer_id;
                let clipped_id = self.next_layer_id + 1;
                let mut did_group = false;
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(pos) = doc.layers.iter().position(|l| l.id == id)
                {
                    let orig_parent = doc.layers[pos].parent_id;
                    let group_name = unique_layer_name(&doc.layers, "Group");
                    let group_item = LayerItem::new_of_kind(
                        group_id,
                        LayerNodeKind::Group,
                        group_name,
                        orig_parent,
                    );
                    doc.layers[pos].parent_id = Some(group_id);
                    doc.layers.insert(pos, group_item);
                    if clipping {
                        let clip_name = unique_layer_name(&doc.layers, "Clipped Layer");
                        let mut clip_layer = LayerItem::new_of_kind(
                            clipped_id,
                            LayerNodeKind::Paint,
                            clip_name,
                            Some(group_id),
                        );
                        clip_layer.inherit_alpha = true;
                        doc.layers.insert(pos + 1, clip_layer);
                        doc.active_layer_id = clipped_id;
                    } else {
                        doc.active_layer_id = group_id;
                    }
                    doc.selected_layer_ids.clear();
                    doc.dirty = true;
                    did_group = true;
                }
                if did_group {
                    self.next_layer_id += if clipping { 2 } else { 1 };
                    self.push_history(if clipping {
                        "Quick Clipping Group"
                    } else {
                        "Quick Group"
                    });
                }
            }
            AppCommand::MoveLayerOrder { id, up } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(pos) = doc.layers.iter().position(|l| l.id == id)
                {
                    let parent = doc.layers[pos].parent_id;
                    let swap_idx = if up {
                        (0..pos).rev().find(|&i| doc.layers[i].parent_id == parent)
                    } else {
                        ((pos + 1)..doc.layers.len()).find(|&i| doc.layers[i].parent_id == parent)
                    };
                    if let Some(target) = swap_idx {
                        doc.layers.swap(pos, target);
                        doc.dirty = true;
                    }
                }
            }
            AppCommand::ReparentLayer {
                id,
                new_parent_id,
                insert_before_id,
                insert_at_bottom,
            } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(src_pos) = doc.layers.iter().position(|l| l.id == id)
                {
                    let src_is_mask = doc.layers[src_pos].kind.is_mask();
                    let subtree_ids = painter_protocol::layer_subtree_ids(&doc.layers, id);
                    // Prevent cycles: cannot reparent a layer into itself or its own descendant.
                    let parent_valid = !new_parent_id.is_some_and(|pid| subtree_ids.contains(&pid))
                        && match new_parent_id {
                            Some(pid) => doc.layers.iter().find(|l| l.id == pid).is_some_and(|p| {
                                if src_is_mask {
                                    !p.kind.is_mask()
                                } else {
                                    p.kind.is_group()
                                }
                            }),
                            None => !src_is_mask,
                        };
                    if parent_valid {
                        let subtree_set: std::collections::BTreeSet<u64> =
                            subtree_ids.iter().copied().collect();
                        let mut subtree = Vec::with_capacity(subtree_ids.len());
                        let mut remaining = Vec::with_capacity(doc.layers.len());
                        for mut layer in doc.layers.drain(..) {
                            if subtree_set.contains(&layer.id) {
                                if layer.id == id {
                                    layer.parent_id = new_parent_id;
                                }
                                subtree.push(layer);
                            } else {
                                if Some(layer.id) == new_parent_id && layer.kind.is_group() {
                                    layer.expanded = true;
                                }
                                remaining.push(layer);
                            }
                        }

                        let insert_idx = if let Some(bid) = insert_before_id
                            && let Some(bpos) = remaining.iter().position(|l| l.id == bid)
                        {
                            bpos
                        } else if insert_at_bottom {
                            if let Some(pid) = new_parent_id {
                                let group_sub =
                                    painter_protocol::layer_subtree_ids(&remaining, pid);
                                remaining
                                    .iter()
                                    .rposition(|l| group_sub.contains(&l.id))
                                    .map_or(remaining.len(), |p| p + 1)
                            } else {
                                remaining.len()
                            }
                        } else if let Some(pid) = new_parent_id
                            && let Some(ppos) = remaining.iter().position(|l| l.id == pid)
                        {
                            ppos + 1
                        } else {
                            0
                        };

                        let clamped = insert_idx.min(remaining.len());
                        remaining.splice(clamped..clamped, subtree);
                        doc.layers = remaining;
                        doc.active_layer_id = id;
                        doc.dirty = true;
                    }
                }
            }
            AppCommand::RenameLayer { id, name } => {
                let trimmed = name.trim();
                if !trimmed.is_empty()
                    && let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.name = trimmed.to_owned();
                    doc.dirty = true;
                }
            }
            AppCommand::RemoveLayer { id } => {
                let mut removed_name: Option<String> = None;
                if let Some(doc) = self.state.active_document_mut() {
                    let mut to_remove = vec![id];
                    let mut idx = 0;
                    while idx < to_remove.len() {
                        let pid = to_remove[idx];
                        for l in &doc.layers {
                            if l.parent_id == Some(pid) && !to_remove.contains(&l.id) {
                                to_remove.push(l.id);
                            }
                        }
                        idx += 1;
                    }
                    if doc.layers.len() > to_remove.len()
                        && let Some(target) = doc.layers.iter().find(|l| l.id == id)
                    {
                        removed_name = Some(target.name.clone());
                        let mask_parents: Vec<_> = doc
                            .layers
                            .iter()
                            .filter(|layer| layer.kind.is_mask() && to_remove.contains(&layer.id))
                            .filter_map(|layer| layer.parent_id)
                            .collect();
                        doc.layers.retain(|l| !to_remove.contains(&l.id));
                        for parent in mask_parents {
                            let has_mask = doc.layers.iter().any(|layer| {
                                layer.kind.is_mask() && layer.parent_id == Some(parent)
                            });
                            if let Some(layer) =
                                doc.layers.iter_mut().find(|layer| layer.id == parent)
                            {
                                layer.has_mask = has_mask;
                            }
                        }
                        doc.selected_layer_ids
                            .retain(|lid| !to_remove.contains(lid));
                        if to_remove.contains(&doc.active_layer_id)
                            && let Some(next_active) = doc
                                .layers
                                .iter()
                                .find(|l| doc.selected_layer_ids.contains(&l.id))
                                .or_else(|| doc.layers.first())
                                .map(|l| l.id)
                        {
                            doc.active_layer_id = next_active;
                        }
                        doc.dirty = true;
                    }
                }
                if let Some(name) = removed_name {
                    self.runtime.prune_orphan_layers(&self.state);
                    self.push_history(format!("Delete Layer: {name}"));
                    self.runtime.publish();
                }
            }
            AppCommand::SelectLayer { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && doc.layers.iter().any(|l| l.id == id)
                {
                    doc.active_layer_id = id;
                    doc.selected_layer_ids.clear();
                }
            }
            AppCommand::SetLayerSelection {
                ids,
                active_layer_id,
            } => {
                if let Some(doc) = self.state.active_document_mut() {
                    let valid_ids: Vec<u64> = ids
                        .into_iter()
                        .filter(|id| doc.layers.iter().any(|l| l.id == *id))
                        .collect();
                    doc.selected_layer_ids = valid_ids.iter().copied().collect();
                    if let Some(aid) = active_layer_id
                        && doc.layers.iter().any(|l| l.id == aid)
                    {
                        doc.active_layer_id = aid;
                    } else if !doc.selected_layer_ids.is_empty()
                        && !doc.selected_layer_ids.contains(&doc.active_layer_id)
                        && let Some(&first_id) = valid_ids.first()
                    {
                        doc.active_layer_id = first_id;
                    }
                }
            }
            AppCommand::ToggleLayerSelection { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && doc.layers.iter().any(|l| l.id == id)
                {
                    if doc.selected_layer_ids.is_empty()
                        && doc.layers.iter().any(|l| l.id == doc.active_layer_id)
                    {
                        doc.selected_layer_ids.insert(doc.active_layer_id);
                    }
                    if doc.selected_layer_ids.contains(&id) {
                        if doc.selected_layer_ids.len() > 1 {
                            doc.selected_layer_ids.remove(&id);
                            if doc.active_layer_id == id
                                && let Some(next_id) = doc
                                    .layers
                                    .iter()
                                    .find(|l| doc.selected_layer_ids.contains(&l.id))
                                    .map(|l| l.id)
                            {
                                doc.active_layer_id = next_id;
                            }
                        }
                    } else {
                        doc.selected_layer_ids.insert(id);
                        doc.active_layer_id = id;
                    }
                }
            }
            AppCommand::SelectLayerRange { to_id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(anchor_pos) =
                        doc.layers.iter().position(|l| l.id == doc.active_layer_id)
                    && let Some(target_pos) = doc.layers.iter().position(|l| l.id == to_id)
                {
                    let (lo, hi) = if anchor_pos <= target_pos {
                        (anchor_pos, target_pos)
                    } else {
                        (target_pos, anchor_pos)
                    };
                    let anchor_id = doc.active_layer_id;
                    doc.selected_layer_ids = doc.layers[lo..=hi]
                        .iter()
                        .filter(|l| !l.kind.is_mask() || l.id == anchor_id || l.id == to_id)
                        .map(|l| l.id)
                        .collect();
                }
            }
            AppCommand::ToggleLayerVisibility { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.visible = !layer.visible;
                    doc.dirty = true;
                }
            }
            AppCommand::ToggleLayerLock { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.locked = !layer.locked;
                    doc.dirty = true;
                }
            }
            AppCommand::ToggleLayerAlphaLock { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.alpha_locked = !layer.alpha_locked;
                    doc.dirty = true;
                }
            }
            AppCommand::ToggleLayerInheritAlpha { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.inherit_alpha = !layer.inherit_alpha;
                    doc.dirty = true;
                }
            }
            AppCommand::ToggleGroupExpanded { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.expanded = !layer.expanded;
                }
            }
            AppCommand::ToggleGroupPassThrough { id } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.pass_through = !layer.pass_through;
                    doc.dirty = true;
                }
            }
            AppCommand::SetLayerColorLabel { id, label } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.color_label = label;
                    doc.dirty = true;
                }
            }
            AppCommand::SetLayerMaskEffect { id, effect } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|layer| layer.id == id)
                    && effect.matches_kind(layer.kind)
                {
                    layer.mask_effect = Some(effect);
                    doc.dirty = true;
                }
            }
            AppCommand::SetLayerOpacity { id, opacity_pct } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.opacity_pct = opacity_pct.min(100);
                    doc.dirty = true;
                }
            }
            AppCommand::SetLayerFill { id, fill_pct } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.fill_pct = fill_pct.min(100);
                    doc.dirty = true;
                }
            }
            AppCommand::SetLayerBlendMode { id, blend_mode } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.blend_mode = blend_mode;
                    doc.dirty = true;
                }
            }
            AppCommand::SetLayerStyle {
                id,
                style,
                opacity_pct,
                fill_pct,
                blend_mode,
            } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(layer) = doc.layers.iter_mut().find(|l| l.id == id)
                {
                    layer.style = style.filter(|s| s.has_any_effect());
                    if let Some(op) = opacity_pct {
                        layer.opacity_pct = op.min(100);
                    }
                    if let Some(fl) = fill_pct {
                        layer.fill_pct = fl.min(100);
                    }
                    if let Some(bm) = blend_mode {
                        layer.blend_mode = bm;
                    }
                    doc.dirty = true;
                }
            }
            AppCommand::BeginLayerStylePreview { doc_id, layer_id } => {
                if let Err(msg) =
                    self.runtime
                        .begin_layer_style_preview(&self.state, doc_id, layer_id)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("layer_style_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::UpdateLayerStylePreview { doc_id, style } => {
                if let Err(msg) =
                    self.runtime
                        .update_layer_style_preview(&mut self.state, doc_id, style)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("layer_style_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CommitLayerStylePreview { doc_id } => {
                if let Err(msg) = self
                    .runtime
                    .commit_layer_style_preview(&mut self.state, doc_id)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("layer_style_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CancelLayerStylePreview { doc_id } => {
                if let Err(msg) = self
                    .runtime
                    .cancel_layer_style_preview(&mut self.state, doc_id)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("layer_style_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SetZoom { zoom_pct } => {
                if let Some(doc) = self.state.active_document_mut() {
                    doc.zoom_pct = zoom_pct.clamp(10, 3200);
                }
            }
            AppCommand::ToggleQuickMask => {
                self.state.quick_mask = !self.state.quick_mask;
            }
            AppCommand::ToggleRulers => {
                self.state.show_rulers = !self.state.show_rulers;
            }
            AppCommand::ToggleGrid => {
                self.state.show_grid = !self.state.show_grid;
            }
            AppCommand::ToggleGuides => {
                self.state.show_guides = !self.state.show_guides;
            }
            AppCommand::ToggleLockGuides => {
                self.state.guides_locked = !self.state.guides_locked;
            }
            AppCommand::ToggleSnap => {
                self.state.snap_config.enabled = !self.state.snap_config.enabled;
            }
            AppCommand::ToggleSmartGuides => {
                self.state.snap_config.show_smart_guides =
                    !self.state.snap_config.show_smart_guides;
            }
            AppCommand::UpdateGridConfig { config } => {
                self.state.grid_config = config;
            }
            AppCommand::UpdateSnapConfig { config } => {
                self.state.snap_config = config;
            }
            AppCommand::AddGuide {
                orientation,
                pos_px,
            } => {
                let gid = self.next_layer_id;
                self.next_layer_id += 1;
                if let Some(doc) = self.state.active_document_mut() {
                    doc.guides.push(painter_protocol::GuideLine::from_px(
                        gid,
                        orientation,
                        pos_px,
                    ));
                    self.state.show_guides = true;
                }
            }
            AppCommand::MoveGuide { id, pos_px } => {
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(g) = doc.guides.iter_mut().find(|g| g.id == id)
                {
                    g.pos_tenths = (pos_px * 10.0).round() as i32;
                }
            }
            AppCommand::RemoveGuide { id } => {
                if let Some(doc) = self.state.active_document_mut() {
                    doc.guides.retain(|g| g.id != id);
                }
            }
            AppCommand::ClearGuides => {
                if let Some(doc) = self.state.active_document_mut() {
                    doc.guides.clear();
                }
            }
            AppCommand::ApplyGuideLayout {
                cols,
                rows,
                margin_px,
                gutter_px,
                clear_existing,
            } => {
                let mut next_id = self.next_layer_id;
                if let Some(doc) = self.state.active_document_mut() {
                    let generated = crate::engine::generate_guide_layout(
                        doc.width as f32,
                        doc.height as f32,
                        cols,
                        rows,
                        margin_px,
                        gutter_px,
                        || {
                            let id = next_id;
                            next_id += 1;
                            id
                        },
                    );
                    if clear_existing {
                        doc.guides.clear();
                    }
                    doc.guides.extend(generated);
                    self.state.show_guides = true;
                }
                self.next_layer_id = next_id;
            }
            AppCommand::TogglePixelGrid => {
                self.state.show_pixel_grid = !self.state.show_pixel_grid;
            }
            AppCommand::ToggleExtras => {
                self.state.show_extras = !self.state.show_extras;
            }
            AppCommand::SetZoomToolOptions { zooms_out, scrubby } => {
                if let Some(z) = zooms_out {
                    self.state.zoom_tool_zooms_out = z;
                }
                if let Some(s) = scrubby {
                    self.state.zoom_scrubby = s;
                }
            }
            AppCommand::SetRightSidebarWidth { width } => {
                self.state.right_sidebar_width = width.clamp(220, 520);
            }
            AppCommand::UpdatePreferences { preferences } => {
                self.state.preferences = Self::sanitize_preferences(preferences);
            }
            AppCommand::ResetPreferences => {
                self.state.preferences = PreferencesState::default();
            }
            AppCommand::OpenExternalFile { path } | AppCommand::OpenFile { path } => {
                if let Err(msg) = self.runtime.open_file_into_state(
                    &mut self.state,
                    &mut self.next_doc_id,
                    &mut self.next_layer_id,
                    &path,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("io_error", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SaveDocument { id, path } => {
                let target_doc = id
                    .and_then(|did| self.state.documents.iter().find(|d| d.id == did).cloned())
                    .or_else(|| self.state.active_document().cloned());
                let Some(doc) = target_doc else {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("no_document", "No active document"),
                    );
                };
                let resolved_path = path.or_else(|| doc.file_path.clone());
                let Some(dest_str) = resolved_path else {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new(
                            "missing_path",
                            "Document has no saved path; provide `path`",
                        ),
                    );
                };
                if let Err(msg) = self
                    .runtime
                    .export_or_save_document(&doc, Path::new(&dest_str))
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("io_error", msg),
                    );
                }
                if let Some(d) = self.state.documents.iter_mut().find(|d| d.id == doc.id) {
                    d.file_path = Some(dest_str);
                    d.dirty = false;
                }
            }
            AppCommand::ExportImage { path } => {
                let Some(doc) = self.state.active_document().cloned() else {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("no_document", "No active document"),
                    );
                };
                if let Err(msg) = self.runtime.export_or_save_document(&doc, Path::new(&path)) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("io_error", msg),
                    );
                }
            }
            AppCommand::ResizeImage {
                width,
                height,
                filter,
            } => {
                if let Err(msg) =
                    self.runtime
                        .resize_image_all(&mut self.state, width, height, filter)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("resize_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ResizeCanvas {
                width,
                height,
                anchor,
                background_rgba,
            } => {
                if let Err(msg) = self.runtime.resize_canvas_all(
                    &mut self.state,
                    width,
                    height,
                    anchor,
                    background_rgba,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("resize_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CropDocument {
                x,
                y,
                width,
                height,
                delete_pixels: _,
            } => {
                if let Err(msg) = self
                    .runtime
                    .crop_document(&mut self.state, x, y, width, height)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("crop_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::BeginCrop {
                doc_id,
                x,
                y,
                width,
                height,
                delete_cropped_pixels,
            } => {
                if let Err(msg) = self.runtime.begin_crop(
                    &self.state,
                    doc_id,
                    x,
                    y,
                    width,
                    height,
                    delete_cropped_pixels,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("crop_session_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::UpdateCrop {
                doc_id,
                x,
                y,
                width,
                height,
                angle_deg,
                delete_cropped_pixels,
            } => {
                if let Err(msg) = self.runtime.update_crop(
                    &self.state,
                    doc_id,
                    x,
                    y,
                    width,
                    height,
                    angle_deg,
                    delete_cropped_pixels,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("crop_session_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CommitCrop { doc_id } => {
                if let Err(msg) = self.runtime.commit_crop(&mut self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("crop_session_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CancelCrop { doc_id } => {
                if let Err(msg) = self.runtime.cancel_crop(&self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("crop_session_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CropToSelection => {
                if let Err(msg) = self.runtime.crop_to_selection(&mut self.state) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("crop_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::TrimTransparent => {
                if let Err(msg) = self.runtime.trim_transparent(&mut self.state) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("trim_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::DuplicateActiveDocument { title } => {
                if let Err(msg) = self.runtime.duplicate_active_document(
                    &mut self.state,
                    &mut self.next_doc_id,
                    &mut self.next_layer_id,
                    title,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("duplicate_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ClearActiveLayer { layer_id } => {
                if let Err(msg) = self.runtime.clear_active_layer(&mut self.state, layer_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("clear_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::FillLayerWithColor {
                layer_id,
                rgba,
                opacity_pct,
                blend_mode,
                preserve_transparency,
            } => {
                if let Err(msg) = self.runtime.fill_layer_with_color(
                    &mut self.state,
                    layer_id,
                    rgba,
                    opacity_pct,
                    blend_mode,
                    preserve_transparency,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("fill_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::TransformDocument { op } => {
                if let Err(msg) = self.runtime.transform_document(&mut self.state, op) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("transform_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::FlattenImage => {
                if let Err(msg) = self
                    .runtime
                    .flatten_image(&mut self.state, &mut self.next_layer_id)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("flatten_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::MergeVisibleLayers => {
                if let Err(msg) = self
                    .runtime
                    .merge_visible_layers(&mut self.state, &mut self.next_layer_id)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("merge_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::RasterizeLayer { id } => {
                if let Err(msg) = self.runtime.rasterize_layer(&mut self.state, id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("rasterize_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::TranslateLayer { id, dx, dy } => {
                if let Err(msg) = self.runtime.translate_layer(&mut self.state, id, dx, dy) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("translate_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::StrokeBrushPath {
                layer_id,
                points,
                eraser,
            } => {
                if let Err(msg) =
                    self.runtime
                        .stroke_brush_path(&mut self.state, layer_id, &points, eraser)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::RetouchStroke {
                doc_id,
                layer_id,
                op,
                points,
                radius,
                hardness,
                opacity,
                flow,
                source_x,
                source_y,
                aligned,
                sample_all_layers,
                blur_mode,
                strength,
                dodge_mode,
                tone_range,
                exposure,
            } => {
                if let Err(msg) = self.runtime.retouch_stroke(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    op,
                    &points,
                    radius,
                    hardness,
                    opacity,
                    flow,
                    source_x,
                    source_y,
                    aligned,
                    sample_all_layers,
                    blur_mode,
                    strength,
                    dodge_mode,
                    tone_range,
                    exposure,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ApplyLiquify {
                doc_id,
                layer_id,
                strokes,
                mesh_density,
            } => {
                if let Err(msg) = self.runtime.apply_liquify(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    &strokes,
                    mesh_density,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("liquify_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::BeginTransform {
                doc_id,
                layer_id,
                mode,
            } => {
                if let Err(msg) = self
                    .runtime
                    .begin_transform(&self.state, doc_id, layer_id, mode)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("transform_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::UpdateTransform {
                doc_id,
                dx,
                dy,
                scale_x,
                scale_y,
                angle_deg,
                quad_corners,
                mode,
            } => {
                if let Err(msg) = self.runtime.update_transform(
                    &self.state,
                    doc_id,
                    dx,
                    dy,
                    scale_x,
                    scale_y,
                    angle_deg,
                    quad_corners,
                    mode,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("transform_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CommitTransform { doc_id } => {
                if let Err(msg) = self.runtime.commit_transform(&mut self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("transform_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CancelTransform { doc_id } => {
                if let Err(msg) = self.runtime.cancel_transform(&self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("transform_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::AddVectorPath {
                layer_id,
                name,
                nodes,
                closed,
                fill_rgba,
                fill_gradient,
                stroke_rgba,
                stroke_width,
                opacity_pct,
            } => {
                if let Err(msg) = self.runtime.add_vector_path(
                    &mut self.state,
                    &mut self.next_layer_id,
                    layer_id,
                    name,
                    nodes,
                    closed,
                    fill_rgba,
                    fill_gradient,
                    stroke_rgba,
                    stroke_width,
                    opacity_pct,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::AddVectorShape {
                layer_id,
                name,
                kind,
                x,
                y,
                width,
                height,
                corner_radius,
                sides,
                inner_ratio,
                fill_rgba,
                stroke_rgba,
                stroke_width,
                opacity_pct,
            } => {
                if let Err(msg) = self.runtime.add_vector_shape(
                    &mut self.state,
                    &mut self.next_layer_id,
                    layer_id,
                    name,
                    kind,
                    x,
                    y,
                    width,
                    height,
                    corner_radius,
                    sides,
                    inner_ratio,
                    fill_rgba,
                    stroke_rgba,
                    stroke_width,
                    opacity_pct,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::AddVectorText {
                doc_id,
                layer_id,
                content,
                font_key,
                font_size,
                bold,
                italic,
                align,
                line_height,
                x,
                y,
                rotation_deg,
                fill,
                stroke,
                stroke_width,
            } => {
                if let Err(msg) = self.runtime.add_vector_text(
                    &mut self.state,
                    &mut self.next_layer_id,
                    doc_id,
                    layer_id,
                    content,
                    font_key,
                    font_size,
                    bold,
                    italic,
                    align,
                    line_height,
                    x,
                    y,
                    rotation_deg,
                    fill,
                    stroke,
                    stroke_width,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::UpdateVectorText {
                doc_id,
                layer_id,
                item_id,
                content,
                font_key,
                font_size,
                bold,
                italic,
                align,
                x,
                y,
                rotation_deg,
                fill,
                stroke,
                stroke_width,
            } => {
                if let Err(msg) = self.runtime.update_vector_text(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    item_id,
                    content,
                    font_key,
                    font_size,
                    bold,
                    italic,
                    align,
                    x,
                    y,
                    rotation_deg,
                    fill,
                    stroke,
                    stroke_width,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::RasterizeTextLayer { doc_id, layer_id } => {
                if let Err(msg) =
                    self.runtime
                        .rasterize_text_layer(&mut self.state, doc_id, layer_id)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::BooleanVectorPaths {
                doc_id,
                layer_id,
                item_ids,
                op,
            } => {
                if let Err(msg) = self.runtime.boolean_vector_paths_op(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    item_ids,
                    op,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ExpandVectorStroke {
                doc_id,
                layer_id,
                item_id,
            } => {
                if let Err(msg) =
                    self.runtime
                        .expand_vector_stroke_op(&mut self.state, doc_id, layer_id, item_id)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::OffsetVectorPath {
                doc_id,
                layer_id,
                item_id,
                offset_px,
            } => {
                if let Err(msg) = self.runtime.offset_vector_path_op(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    item_id,
                    offset_px,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::JoinVectorPaths {
                doc_id,
                layer_id,
                item_ids,
            } => {
                if let Err(msg) =
                    self.runtime
                        .join_vector_paths_op(&mut self.state, doc_id, layer_id, item_ids)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CutVectorPath {
                doc_id,
                layer_id,
                item_id,
                node_idx,
            } => {
                if let Err(msg) = self.runtime.cut_vector_path_op(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    item_id,
                    node_idx,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::FloodFillAt {
                layer_id,
                x,
                y,
                tolerance,
                contiguous,
                grow_px,
                sample_all_layers,
                use_bg_color,
            } => {
                if let Err(msg) = self.runtime.flood_fill(
                    &mut self.state,
                    layer_id,
                    x,
                    y,
                    tolerance,
                    contiguous,
                    grow_px,
                    sample_all_layers,
                    use_bg_color,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ApplyGradient {
                layer_id,
                start,
                end,
                kind,
                repeat,
                stops,
                opacity_pct,
                blend_mode,
                reverse,
                dither,
            } => {
                if let Err(msg) = self.runtime.apply_gradient(
                    &mut self.state,
                    layer_id,
                    start,
                    end,
                    kind,
                    repeat,
                    stops,
                    opacity_pct,
                    blend_mode,
                    reverse,
                    dither,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("invalid_command", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::BeginGradient {
                doc_id,
                layer_id,
                params,
            } => {
                if let Err(msg) = self
                    .runtime
                    .begin_gradient(&self.state, doc_id, layer_id, params)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("gradient_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::UpdateGradient { doc_id, params } => {
                if let Err(msg) = self.runtime.update_gradient(&self.state, doc_id, params) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("gradient_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CommitGradient { doc_id } => {
                if let Err(msg) = self.runtime.commit_gradient(&mut self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("gradient_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CancelGradient { doc_id } => {
                if let Err(msg) = self.runtime.cancel_gradient(&self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("gradient_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SelectAll => {
                if let Err(msg) =
                    self.runtime
                        .mutate_selection(&mut self.state, "Select All", |mask, _, _| {
                            mask.select_all();
                        })
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ClearSelection => {
                if let Err(msg) =
                    self.runtime
                        .mutate_selection(&mut self.state, "Deselect", |mask, _, _| {
                            mask.deselect();
                        })
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::Reselect => {
                if let Err(msg) = self.runtime.reselect(&mut self.state) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::InvertSelection => {
                if let Err(msg) = self.runtime.mutate_selection(
                    &mut self.state,
                    "Invert Selection",
                    |mask, _, _| {
                        mask.invert();
                    },
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SelectRect {
                x,
                y,
                width,
                height,
                op,
                feather_px,
            } => {
                let effective_op = op.unwrap_or(self.state.selection_op);
                if let Err(msg) = self.runtime.mutate_selection(
                    &mut self.state,
                    "Rectangular Selection",
                    |mask, doc, _| {
                        if let Some(rect) = crate::engine::PixelRect::from_clamped(
                            x.floor() as i32,
                            y.floor() as i32,
                            (x + width).ceil() as i32,
                            (y + height).ceil() as i32,
                            doc.width,
                            doc.height,
                        ) {
                            mask.apply_rect(rect, effective_op);
                            if let Some(f) = feather_px.filter(|&v| v > 0.0) {
                                mask.feather(f);
                            }
                        }
                    },
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SelectEllipse {
                x,
                y,
                width,
                height,
                op,
                anti_alias,
                feather_px,
            } => {
                let effective_op = op.unwrap_or(self.state.selection_op);
                if let Err(msg) = self.runtime.mutate_selection(
                    &mut self.state,
                    "Elliptical Selection",
                    |mask, doc, _| {
                        if let Some(rect) = crate::engine::PixelRect::from_clamped(
                            x.floor() as i32,
                            y.floor() as i32,
                            (x + width).ceil() as i32,
                            (y + height).ceil() as i32,
                            doc.width,
                            doc.height,
                        ) {
                            mask.apply_ellipse(rect, anti_alias, effective_op);
                            if let Some(f) = feather_px.filter(|&v| v > 0.0) {
                                mask.feather(f);
                            }
                        }
                    },
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SelectLasso {
                points,
                op,
                anti_alias,
                feather_px,
            } => {
                let effective_op = op.unwrap_or(self.state.selection_op);
                let poly: Vec<(f32, f32)> = points.into_iter().map(|p| (p[0], p[1])).collect();
                if let Err(msg) = self.runtime.mutate_selection(
                    &mut self.state,
                    "Lasso Selection",
                    |mask, _, _| {
                        mask.apply_polygon_ex(&poly, anti_alias, effective_op);
                        if let Some(f) = feather_px.filter(|&v| v > 0.0) {
                            mask.feather(f);
                        }
                    },
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SelectMagicWand {
                x,
                y,
                tolerance,
                contiguous,
                sample_all_layers,
                anti_alias,
                op,
            } => {
                let tol = tolerance.unwrap_or(self.state.wand_tolerance);
                let effective_op = op.unwrap_or(self.state.selection_op);
                let res = self.runtime.mutate_selection(
                    &mut self.state,
                    "Magic Wand",
                    |mask, doc, rt| {
                        let sample = if sample_all_layers {
                            rt.composite_document_rgba(doc, true)
                        } else {
                            rt.layer_pixels
                                .get(&doc.active_layer_id)
                                .map(|(_, _, b)| (**b).clone())
                                .unwrap_or_else(|| {
                                    vec![0u8; (doc.width as usize) * (doc.height as usize) * 4]
                                })
                        };
                        mask.apply_magic_wand_ex(
                            &sample,
                            x,
                            y,
                            tol,
                            contiguous,
                            anti_alias,
                            effective_op,
                        );
                    },
                );
                if let Err(msg) = res {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ModifySelection { op, radius_px } => {
                let r_u32 = radius_px.round().max(1.0) as u32;
                if let Err(msg) = self.runtime.mutate_selection(
                    &mut self.state,
                    "Modify Selection",
                    |mask, _, _| match op {
                        SelectionModifyOp::Feather => mask.feather(radius_px.max(0.1)),
                        SelectionModifyOp::Expand => mask.expand(r_u32),
                        SelectionModifyOp::Contract => mask.contract(r_u32),
                        SelectionModifyOp::Border => mask.border(r_u32),
                        SelectionModifyOp::Smooth => mask.smooth(r_u32),
                    },
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::ApplyFilter {
                spec,
                clip_to_selection,
            } => {
                if let Err(msg) =
                    self.runtime
                        .apply_filter(&mut self.state, &spec, clip_to_selection)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("filter_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::BeginFilterPreview {
                doc_id,
                layer_id,
                apply_target,
            } => {
                if let Err(msg) =
                    self.runtime
                        .begin_filter_preview(&self.state, doc_id, layer_id, apply_target)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("filter_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::UpdateFilterPreview {
                doc_id,
                spec,
                channel,
            } => {
                if let Err(msg) =
                    self.runtime
                        .update_filter_preview(&self.state, doc_id, spec, channel)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("filter_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CommitFilterPreview { doc_id } => {
                if let Err(msg) = self.runtime.commit_filter_preview(&mut self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("filter_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CancelFilterPreview { doc_id } => {
                if let Err(msg) = self.runtime.cancel_filter_preview(&self.state, doc_id) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("filter_preview_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::Undo => {
                if let Err(msg) = self.runtime.undo(&mut self.state) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("undo_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::Redo => {
                if let Err(msg) = self.runtime.redo(&mut self.state) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("redo_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CanvasPointerDown {
                pos, button, alt, ..
            } => {
                if let Err(msg) = self.runtime.pointer_down(&mut self.state, pos, button, alt) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("input_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CanvasPointerMove { pos, .. } => {
                if let Err(msg) = self.runtime.pointer_move(&mut self.state, pos) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("input_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::CanvasPointerUp { pos, .. } => {
                if let Err(msg) =
                    self.runtime
                        .pointer_up(&mut self.state, &mut self.next_layer_id, pos)
                {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("input_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::SetWorkspaceUi {
                active_dialog,
                show_tool_rail,
                show_toolbar,
                show_right_sidebar,
                show_statusbar,
                canvas_only_mode,
                pan_x_px,
                pan_y_px,
                rotation_cdeg,
                mirror_view,
            } => {
                if let Some(dlg) = active_dialog {
                    self.state.ui.active_dialog = dlg;
                }
                if let Some(v) = show_tool_rail {
                    self.state.ui.show_tool_rail = v;
                }
                if let Some(v) = show_toolbar {
                    self.state.ui.show_toolbar = v;
                }
                if let Some(v) = show_right_sidebar {
                    self.state.ui.show_right_sidebar = v;
                }
                if let Some(v) = show_statusbar {
                    self.state.ui.show_statusbar = v;
                }
                if let Some(v) = canvas_only_mode {
                    self.state.ui.canvas_only_mode = v;
                }
                if let Some(v) = pan_x_px {
                    self.state.ui.pan_x_px = v;
                }
                if let Some(v) = pan_y_px {
                    self.state.ui.pan_y_px = v;
                }
                if let Some(v) = rotation_cdeg {
                    self.state.ui.rotation_cdeg = v.clamp(-18_000, 18_000);
                }
                if let Some(v) = mirror_view {
                    self.state.ui.mirror_view = v;
                }
            }
            AppCommand::EditFill {
                doc_id,
                layer_id,
                kind,
                color,
                pattern_index,
                opacity_pct,
                blend_mode,
                preserve_transparency,
            } => {
                if let Err(msg) = self.runtime.edit_fill(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    kind,
                    color,
                    pattern_index,
                    opacity_pct,
                    blend_mode,
                    preserve_transparency,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("edit_fill_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::StrokeSelection {
                doc_id,
                layer_id,
                width_px,
                color,
                position,
                opacity_pct,
                blend_mode,
            } => {
                if let Err(msg) = self.runtime.stroke_selection(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    width_px,
                    color,
                    position,
                    opacity_pct,
                    blend_mode,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("stroke_selection_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::TransformEach {
                doc_id,
                layer_id,
                scale_x_pct,
                scale_y_pct,
                rotate_deg,
                move_x,
                move_y,
                reflect_h,
                reflect_v,
                copy,
            } => {
                if let Err(msg) = self.runtime.transform_each(
                    &mut self.state,
                    doc_id,
                    layer_id,
                    scale_x_pct,
                    scale_y_pct,
                    rotate_deg,
                    move_x,
                    move_y,
                    reflect_h,
                    reflect_v,
                    copy,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("transform_each_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::AlignLayers {
                doc_id,
                layer_ids,
                edge,
                align_to_canvas,
            } => {
                if let Err(msg) = self.runtime.align_layers(
                    &mut self.state,
                    doc_id,
                    &layer_ids,
                    edge,
                    align_to_canvas,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("align_layers_failed", msg),
                    );
                }
                self.runtime.publish();
            }
            AppCommand::DistributeLayers {
                doc_id,
                layer_ids,
                mode,
                align_to_canvas,
            } => {
                if let Err(msg) = self.runtime.distribute_layers(
                    &mut self.state,
                    doc_id,
                    &layer_ids,
                    mode,
                    align_to_canvas,
                ) {
                    return CommandResponse::failed(
                        envelope.id,
                        self.state.revision,
                        ProtocolError::new("distribute_layers_failed", msg),
                    );
                }
                self.runtime.publish();
            }
        }
        self.state.revision += 1;
        CommandResponse::completed(envelope.id, self.state.revision)
    }

    fn query(&self, query: Self::Query) -> Result<serde_json::Value, ProtocolError> {
        match query {
            AppQuery::State => serde_json::to_value(&self.state)
                .map_err(|e| ProtocolError::new("encode_error", e.to_string())),
            AppQuery::Preferences => serde_json::to_value(&self.state.preferences)
                .map_err(|e| ProtocolError::new("encode_error", e.to_string())),
            AppQuery::ActiveDocument => serde_json::to_value(self.state.active_document())
                .map_err(|e| ProtocolError::new("encode_error", e.to_string())),
            AppQuery::Schema => Ok(protocol_schema_json()),
            AppQuery::SamplePixel {
                doc_id,
                x,
                y,
                merged,
            } => self
                .runtime
                .query_sample_pixel(&self.state, doc_id, x, y, merged)
                .map_err(|m| ProtocolError::new("query_error", m)),
            AppQuery::SelectionInfo { doc_id } => self
                .runtime
                .query_selection_info(&self.state, doc_id)
                .map_err(|m| ProtocolError::new("query_error", m)),
            AppQuery::VectorItems { doc_id, layer_id } => self
                .runtime
                .query_vector_items(&self.state, doc_id, layer_id)
                .map_err(|m| ProtocolError::new("query_error", m)),
            AppQuery::History { doc_id } => self
                .runtime
                .query_history(&self.state, doc_id)
                .map_err(|m| ProtocolError::new("query_error", m)),
            AppQuery::Histogram { doc_id } => self
                .runtime
                .query_histogram(&self.state, doc_id)
                .map_err(|m| ProtocolError::new("query_error", m)),
            AppQuery::LayerThumbnail {
                doc_id,
                layer_id,
                size,
            } => self
                .runtime
                .query_layer_thumbnail(&self.state, doc_id, layer_id, size)
                .map_err(|m| ProtocolError::new("query_error", m)),
        }
    }
}

fn valid_layer_ancestry(id: u64, layers: &[LayerItem], existing: &[LayerItem]) -> bool {
    let mut current = id;
    let mut visited = std::collections::HashSet::new();
    while visited.insert(current) {
        let Some(layer) = layers
            .iter()
            .chain(existing)
            .find(|layer| layer.id == current)
        else {
            return false;
        };
        let Some(parent) = layer.parent_id else {
            return true;
        };
        current = parent;
    }
    false
}

fn unique_layer_name(existing: &[LayerItem], base: &str) -> String {
    if !existing.iter().any(|l| l.name.eq_ignore_ascii_case(base)) {
        return base.to_owned();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base} {n}");
        if !existing
            .iter()
            .any(|l| l.name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fw_protocol::ClientKind;
    use painter_protocol::{Locale, ToolId};

    #[test]
    fn core_dispatches_document_layer_and_preferences() {
        let mut core = PainterCore::default();
        assert_eq!(core.snapshot().documents.len(), 1);

        let r1 = core.dispatch(Envelope::new(
            "req-1",
            ClientKind::Cli,
            AppCommand::NewDocument {
                title: Some("Poster".to_owned()),
                width: Some(1024),
                height: Some(1024),
                dpi: Some(300),
                unit: None,
                color_model: None,
                bit_depth: Some(BitDepth::Float16),
                color_profile: None,
                background_mode: Some(BackgroundMode::AsCanvasColor),
                background_rgba: None,
                add_empty_layer: None,
            },
        ));
        assert!(r1.ok);
        assert_eq!(core.snapshot().documents.len(), 2);
        let poster = core.snapshot().active_document().unwrap().clone();
        assert_eq!(poster.title, "Poster");
        assert_eq!(poster.bit_depth, BitDepth::Float16);
        assert_eq!(poster.color_profile, ColorProfile::SrgbLinear);
        assert_eq!(poster.layers.len(), 1);

        let r2 = core.dispatch(Envelope::new(
            "req-2",
            ClientKind::Cli,
            AppCommand::SelectTool { tool: ToolId::Pen },
        ));
        assert!(r2.ok);
        assert_eq!(core.snapshot().active_tool, ToolId::Pen);

        let mut prefs = core.snapshot().preferences;
        prefs.locale = Locale::Vi;
        prefs.font_scale_pct = 120;
        let r3 = core.dispatch(Envelope::new(
            "req-3",
            ClientKind::Gui,
            AppCommand::UpdatePreferences { preferences: prefs },
        ));
        assert!(r3.ok);
        assert_eq!(core.snapshot().preferences.locale, Locale::Vi);
        assert_eq!(core.snapshot().preferences.font_scale_pct, 120);

        // CloneBackgroundToLayer keeps background_rgba intact and auto-numbers duplicate names
        let orig_bg = core.snapshot().active_document().unwrap().background_rgba;
        for expected in [
            "Background Layer",
            "Background Layer 2",
            "Background Layer 3",
        ] {
            let r = core.dispatch(Envelope::new(
                "req-clone",
                ClientKind::Gui,
                AppCommand::CloneBackgroundToLayer,
            ));
            assert!(r.ok);
            let snap = core.snapshot();
            let doc = snap.active_document().unwrap();
            assert_eq!(doc.background_rgba, orig_bg);
            assert_eq!(doc.layers.last().unwrap().name, expected);
        }
    }

    #[test]
    fn krita_layer_tree_group_clipping_and_kinds() {
        let mut core = PainterCore::default();
        let base_id = core.snapshot().active_document().unwrap().active_layer_id;

        // Add Vector Layer
        core.dispatch(Envelope::new(
            "v1",
            ClientKind::Gui,
            AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: None,
                parent_id: None,
            },
        ));
        let snap = core.snapshot();
        let vec_layer = snap.active_document().unwrap().layers[0].clone();
        assert_eq!(vec_layer.kind, LayerNodeKind::Vector);

        // Quick Clipping Group (Ctrl+Shift+G) on base layer
        core.dispatch(Envelope::new(
            "g1",
            ClientKind::Gui,
            AppCommand::GroupSelectedLayer {
                id: base_id,
                clipping: true,
            },
        ));
        let snap = core.snapshot();
        let doc = snap.active_document().unwrap();
        let group = doc.layers.iter().find(|l| l.kind.is_group()).unwrap();
        let clipped = doc.layers.iter().find(|l| l.inherit_alpha).unwrap();
        assert_eq!(clipped.parent_id, Some(group.id));
        assert_eq!(
            doc.layers
                .iter()
                .find(|l| l.id == base_id)
                .unwrap()
                .parent_id,
            Some(group.id)
        );

        // Toggle Alpha Lock + Rename + Transparency Mask
        core.dispatch(Envelope::new(
            "a1",
            ClientKind::Gui,
            AppCommand::ToggleLayerAlphaLock { id: clipped.id },
        ));
        core.dispatch(Envelope::new(
            "r1",
            ClientKind::Gui,
            AppCommand::RenameLayer {
                id: clipped.id,
                name: "Shading".to_owned(),
            },
        ));
        let snap = core.snapshot();
        let updated = snap
            .active_document()
            .unwrap()
            .layers
            .iter()
            .find(|l| l.id == clipped.id)
            .unwrap();
        assert!(updated.alpha_locked);
        assert_eq!(updated.name, "Shading");
    }

    #[test]
    fn resize_document_clamps_dimensions_updates_bg_and_bumps_revision() {
        let mut core = PainterCore::default();
        let rev0 = core.revision();

        let res = core.dispatch(Envelope::new(
            "rz-1",
            ClientKind::Gui,
            AppCommand::ResizeDocument {
                width: 800,
                height: 600,
                background_rgba: Some([10, 20, 30, 255]),
            },
        ));
        assert!(res.ok);
        assert_eq!(core.revision(), rev0 + 1);
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.width, 800);
        assert_eq!(doc.height, 600);
        assert_eq!(doc.background_rgba, [10, 20, 30, 255]);
        assert!(doc.dirty);

        // Clamp bounds (1..=16_384) and preserve background_rgba when None
        core.dispatch(Envelope::new(
            "rz-2",
            ClientKind::Cli,
            AppCommand::ResizeDocument {
                width: 0,
                height: 99_999,
                background_rgba: None,
            },
        ));
        let doc2 = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc2.width, 1);
        assert_eq!(doc2.height, 16_384);
        assert_eq!(doc2.background_rgba, [10, 20, 30, 255]);
    }

    #[test]
    fn layer_multi_select_toggle_range_set_and_clear() {
        let mut core = PainterCore::default();
        let l1 = core.snapshot().active_document().unwrap().active_layer_id;

        core.dispatch(Envelope::new(
            "add-2",
            ClientKind::Gui,
            AppCommand::AddLayer {
                name: Some("Layer 2".to_owned()),
            },
        ));
        let l2 = core.snapshot().active_document().unwrap().active_layer_id;

        // Add a mask on Layer 2 to verify range skips intermediate masks unless endpoint.
        core.dispatch(Envelope::new(
            "add-mask",
            ClientKind::Gui,
            AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::TransparencyMask,
                name: Some("Mask".to_owned()),
                parent_id: Some(l2),
            },
        ));
        let mask_id = core.snapshot().active_document().unwrap().active_layer_id;

        // Select L2 before adding L3 and L4 at top.
        core.dispatch(Envelope::new(
            "sel-2",
            ClientKind::Gui,
            AppCommand::SelectLayer { id: l2 },
        ));
        core.dispatch(Envelope::new(
            "add-3",
            ClientKind::Gui,
            AppCommand::AddLayer {
                name: Some("Layer 3".to_owned()),
            },
        ));
        let l3 = core.snapshot().active_document().unwrap().active_layer_id;
        core.dispatch(Envelope::new(
            "add-4",
            ClientKind::Gui,
            AppCommand::AddLayer {
                name: Some("Layer 4".to_owned()),
            },
        ));
        let l4 = core.snapshot().active_document().unwrap().active_layer_id;
        // Stack order: [l4, l3, l2, mask_id, l1]
        assert_eq!(
            core.snapshot()
                .active_document()
                .unwrap()
                .effective_selected_layer_ids(),
            vec![l4]
        );

        // ToggleLayerSelection: adding l1 inserts anchor l4 and l1, updates active_layer_id to l1.
        core.dispatch(Envelope::new(
            "tog-1",
            ClientKind::Gui,
            AppCommand::ToggleLayerSelection { id: l1 },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.active_layer_id, l1);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l4, l1]);

        // ToggleLayerSelection: toggling l1 off keeps l4 and moves active_layer_id to l4.
        core.dispatch(Envelope::new(
            "tog-1-off",
            ClientKind::Gui,
            AppCommand::ToggleLayerSelection { id: l1 },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.active_layer_id, l4);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l4]);

        // ToggleLayerSelection: cannot deselect the last remaining selected layer.
        core.dispatch(Envelope::new(
            "tog-4-keep",
            ClientKind::Gui,
            AppCommand::ToggleLayerSelection { id: l4 },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.active_layer_id, l4);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l4]);

        // SelectLayerRange from anchor l1 down/up to l4 skips intermediate mask_id.
        core.dispatch(Envelope::new(
            "sel-1",
            ClientKind::Gui,
            AppCommand::SelectLayer { id: l1 },
        ));
        core.dispatch(Envelope::new(
            "range-1-to-4",
            ClientKind::Gui,
            AppCommand::SelectLayerRange { to_id: l4 },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.active_layer_id, l1);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l4, l3, l2, l1]);

        // Repeated Shift+Click adjusts range cleanly while keeping anchor l1.
        core.dispatch(Envelope::new(
            "range-1-to-3",
            ClientKind::Gui,
            AppCommand::SelectLayerRange { to_id: l3 },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.active_layer_id, l1);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l3, l2, l1]);

        // Range targeting mask_id explicitly includes mask_id as endpoint.
        core.dispatch(Envelope::new(
            "range-1-to-mask",
            ClientKind::Gui,
            AppCommand::SelectLayerRange { to_id: mask_id },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.effective_selected_layer_ids(), vec![mask_id, l1]);

        // SetLayerSelection filters invalid IDs and updates active_layer_id if needed.
        core.dispatch(Envelope::new(
            "set-sel",
            ClientKind::Gui,
            AppCommand::SetLayerSelection {
                ids: vec![999_999, l3, l2],
                active_layer_id: None,
            },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.active_layer_id, l3);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l3, l2]);

        // SetLayerSelection with explicit valid active_layer_id.
        core.dispatch(Envelope::new(
            "set-sel-active",
            ClientKind::Gui,
            AppCommand::SetLayerSelection {
                ids: vec![l4, l2],
                active_layer_id: Some(l2),
            },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert_eq!(doc.active_layer_id, l2);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l4, l2]);

        // RemoveLayer prunes deleted IDs from selected_layer_ids.
        core.dispatch(Envelope::new(
            "rm-2",
            ClientKind::Gui,
            AppCommand::RemoveLayer { id: l2 },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert!(!doc.selected_layer_ids.contains(&l2));
        assert!(!doc.selected_layer_ids.contains(&mask_id));
        assert_eq!(doc.active_layer_id, l4);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l4]);

        // SelectLayer clears multi-selection.
        core.dispatch(Envelope::new(
            "set-sel-2",
            ClientKind::Gui,
            AppCommand::SetLayerSelection {
                ids: vec![l4, l3, l1],
                active_layer_id: Some(l4),
            },
        ));
        core.dispatch(Envelope::new(
            "sel-3",
            ClientKind::Gui,
            AppCommand::SelectLayer { id: l3 },
        ));
        let doc = core.snapshot().active_document().unwrap().clone();
        assert!(doc.selected_layer_ids.is_empty());
        assert_eq!(doc.active_layer_id, l3);
        assert_eq!(doc.effective_selected_layer_ids(), vec![l3]);
    }

    #[test]
    fn reparent_layer_moves_between_groups_and_root_safely() {
        let mut core = PainterCore::default();
        core.dispatch(Envelope::new(
            "doc",
            ClientKind::Gui,
            AppCommand::NewDocument {
                title: Some("Reparent".into()),
                width: Some(64),
                height: Some(64),
                dpi: Some(72),
                unit: None,
                color_model: None,
                bit_depth: None,
                color_profile: None,
                background_mode: None,
                background_rgba: None,
                add_empty_layer: None,
            },
        ));
        let base_id = core.snapshot().active_document().unwrap().active_layer_id;
        core.dispatch(Envelope::new(
            "g1",
            ClientKind::Gui,
            AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Group,
                name: Some("Group A".into()),
                parent_id: None,
            },
        ));
        let g1 = core.snapshot().active_document().unwrap().active_layer_id;
        core.dispatch(Envelope::new(
            "sel_base",
            ClientKind::Gui,
            AppCommand::SelectLayer { id: base_id },
        ));
        core.dispatch(Envelope::new(
            "g2",
            ClientKind::Gui,
            AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Group,
                name: Some("Group B".into()),
                parent_id: None,
            },
        ));
        let g2 = core.snapshot().active_document().unwrap().active_layer_id;
        core.dispatch(Envelope::new(
            "c1",
            ClientKind::Gui,
            AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Paint,
                name: Some("Child".into()),
                parent_id: Some(g1),
            },
        ));
        let child = core.snapshot().active_document().unwrap().active_layer_id;

        // Move Child from Group A -> Group B
        core.dispatch(Envelope::new(
            "mv1",
            ClientKind::Gui,
            AppCommand::ReparentLayer {
                id: child,
                new_parent_id: Some(g2),
                insert_before_id: None,
                insert_at_bottom: false,
            },
        ));
        let snap1 = core.snapshot();
        let doc = snap1.active_document().unwrap();
        assert_eq!(
            doc.layers.iter().find(|l| l.id == child).unwrap().parent_id,
            Some(g2)
        );

        // Self-cycle into descendant is ignored
        core.dispatch(Envelope::new(
            "cyc",
            ClientKind::Gui,
            AppCommand::ReparentLayer {
                id: g2,
                new_parent_id: Some(child),
                insert_before_id: None,
                insert_at_bottom: false,
            },
        ));
        let snap1 = core.snapshot();
        let doc = snap1.active_document().unwrap();
        assert_eq!(
            doc.layers.iter().find(|l| l.id == g2).unwrap().parent_id,
            None
        );

        // Move Child out to Root bottom
        core.dispatch(Envelope::new(
            "mv2",
            ClientKind::Gui,
            AppCommand::ReparentLayer {
                id: child,
                new_parent_id: None,
                insert_before_id: None,
                insert_at_bottom: true,
            },
        ));
        let snap1 = core.snapshot();
        let doc = snap1.active_document().unwrap();
        let moved = doc.layers.last().unwrap();
        assert_eq!(moved.id, child);
        assert_eq!(moved.parent_id, None);
    }

    #[test]
    fn headless_core_executes_paint_vector_filter_pointer_undo_and_io_without_gui() {
        use painter_protocol::{FilterSpec, PointerButton};

        let mut core = PainterCore::default();
        let tmp = std::env::temp_dir().join(format!(
            "photon_core_headless_parity_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 1. Create a 64x64 white document via CLI envelope
        assert!(
            core.dispatch(Envelope::new(
                "new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("HeadlessCanvas".into()),
                    width: Some(64),
                    height: Some(64),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: Some([255, 255, 255, 255]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );

        // 2. Paint via interactive pointer down/move/up in Brush mode
        core.dispatch(Envelope::new(
            "fg",
            ClientKind::Cli,
            AppCommand::SetForegroundColor { rgb: [240, 20, 40] },
        ));
        core.dispatch(Envelope::new(
            "bopt",
            ClientKind::Cli,
            AppCommand::SetBrushOptions {
                size: Some(10),
                hardness: Some(100),
                opacity: Some(100),
                flow: Some(100),
            },
        ));
        assert!(
            core.dispatch(Envelope::new(
                "pd",
                ClientKind::Cli,
                AppCommand::CanvasPointerDown {
                    pos: [16.0, 16.0],
                    button: PointerButton::Primary,
                    shift: false,
                    ctrl: false,
                    alt: false,
                    pressure: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "pm",
                ClientKind::Cli,
                AppCommand::CanvasPointerMove {
                    pos: [48.0, 16.0],
                    shift: false,
                    ctrl: false,
                    alt: false,
                    pressure: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "pu",
                ClientKind::Cli,
                AppCommand::CanvasPointerUp {
                    pos: [48.0, 16.0],
                    button: PointerButton::Primary,
                    shift: false,
                    ctrl: false,
                    alt: false,
                },
            ))
            .ok
        );

        // Sample painted pixel directly from Core without any GUI!
        let px = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 32,
                y: 16,
                merged: true,
            })
            .unwrap();
        assert_eq!(px["rgba"][0], 240);
        assert_eq!(px["rgba"][1], 20);
        assert_eq!(px["rgba"][2], 40);

        // 3. Undo & Redo restore and re-apply exact pixel state in Core
        assert!(
            core.dispatch(Envelope::new("u1", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let px_undo = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 32,
                y: 16,
                merged: true,
            })
            .unwrap();
        assert_eq!(px_undo["rgba"], serde_json::json!([255, 255, 255, 255]));
        assert!(
            core.dispatch(Envelope::new("r1", ClientKind::Cli, AppCommand::Redo))
                .ok
        );

        // 4. Select region + Invert filter clipped to selection
        assert!(
            core.dispatch(Envelope::new(
                "sel",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 28.0,
                    y: 12.0,
                    width: 8.0,
                    height: 8.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        let sel_info = core
            .query(AppQuery::SelectionInfo { doc_id: None })
            .unwrap();
        assert_eq!(sel_info["has_selection"], true);
        assert_eq!(sel_info["selected_pixels"], 64);

        assert!(
            core.dispatch(Envelope::new(
                "flt",
                ClientKind::Cli,
                AppCommand::ApplyFilter {
                    spec: FilterSpec::Invert,
                    clip_to_selection: true,
                },
            ))
            .ok
        );
        let px_inv = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 32,
                y: 16,
                merged: true,
            })
            .unwrap();
        assert_eq!(px_inv["rgba"], serde_json::json!([15, 235, 215, 255]));

        // 5. Add parametric Vector Shape on auto-created Vector layer
        assert!(
            core.dispatch(Envelope::new(
                "vshape",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    name: Some("BlueBox".into()),
                    kind: painter_protocol::ShapeKind::Rectangle,
                    x: 8.0,
                    y: 36.0,
                    width: 24.0,
                    height: 20.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([20, 80, 220, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: Some(100),
                },
            ))
            .ok
        );
        let vitems = core
            .query(AppQuery::VectorItems {
                doc_id: None,
                layer_id: None,
            })
            .unwrap();
        assert_eq!(vitems["count"], 1);

        // 6. Save .ora, Export .png, and Open .ora round-trip in pure Headless Core
        let ora_path = tmp.join("project.ora");
        let png_path = tmp.join("render.png");
        assert!(
            core.dispatch(Envelope::new(
                "save_ora",
                ClientKind::Cli,
                AppCommand::SaveDocument {
                    id: None,
                    path: Some(ora_path.to_string_lossy().into_owned()),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "exp_png",
                ClientKind::Cli,
                AppCommand::ExportImage {
                    path: png_path.to_string_lossy().into_owned(),
                },
            ))
            .ok
        );
        assert!(ora_path.is_file());
        assert!(png_path.is_file());

        let mut fresh_core = PainterCore::default();
        assert!(
            fresh_core
                .dispatch(Envelope::new(
                    "open_ora",
                    ClientKind::Cli,
                    AppCommand::OpenFile {
                        path: ora_path.to_string_lossy().into_owned(),
                    },
                ))
                .ok
        );
        let reloaded_px = fresh_core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 16,
                y: 44,
                merged: true,
            })
            .unwrap();
        assert_eq!(reloaded_px["rgba"], serde_json::json!([20, 80, 220, 255]));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn core_merge_layer_down_preserves_target_opacity_and_merges_vector_stack() {
        let mut core = PainterCore::default();
        let ev = core.dispatch(Envelope::new(
            "new_doc",
            ClientKind::Cli,
            AppCommand::NewDocument {
                title: Some("Merge Test".to_owned()),
                width: Some(64),
                height: Some(64),
                dpi: Some(72),
                unit: None,
                color_model: None,
                bit_depth: None,
                color_profile: None,
                background_mode: None,
                background_rgba: Some([0, 0, 0, 0]),
                add_empty_layer: Some(true),
            },
        ));
        assert!(ev.ok);

        // Vector + Vector non-destructive merge down
        let add_v1 = core.dispatch(Envelope::new(
            "add_v1",
            ClientKind::Cli,
            AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some("Vec 1".to_owned()),
                parent_id: None,
            },
        ));
        assert!(add_v1.ok);
        let v1_id = core.state.active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "shape1",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: Some(v1_id),
                    name: Some("S1".to_owned()),
                    kind: painter_protocol::ShapeKind::Rectangle,
                    x: 4.0,
                    y: 4.0,
                    width: 24.0,
                    height: 24.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([220, 40, 40, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: Some(100),
                },
            ))
            .ok
        );

        let add_v2 = core.dispatch(Envelope::new(
            "add_v2",
            ClientKind::Cli,
            AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some("Vec 2".to_owned()),
                parent_id: None,
            },
        ));
        assert!(add_v2.ok);
        let v2_id = core.state.active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "shape2",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: Some(v2_id),
                    name: Some("S2".to_owned()),
                    kind: painter_protocol::ShapeKind::Rectangle,
                    x: 36.0,
                    y: 36.0,
                    width: 20.0,
                    height: 20.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([40, 200, 80, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: Some(100),
                },
            ))
            .ok
        );

        assert!(
            core.dispatch(Envelope::new(
                "merge_vec",
                ClientKind::Cli,
                AppCommand::MergeLayerDown { id: v2_id },
            ))
            .ok
        );
        let doc_after_vec = core.state.active_document().unwrap();
        let merged_vec = doc_after_vec
            .layers
            .iter()
            .find(|l| l.id == v1_id)
            .expect("target vector layer survives");
        assert_eq!(merged_vec.kind, LayerNodeKind::Vector);
        let vitems = core
            .query(AppQuery::VectorItems {
                doc_id: None,
                layer_id: Some(v1_id),
            })
            .unwrap();
        assert_eq!(vitems["count"], 2);

        // Vector -> Paint merge preserves target opacity & blend metadata without double-applying
        let base_paint_id = doc_after_vec.layers.last().unwrap().id;
        assert!(
            core.dispatch(Envelope::new(
                "op_target",
                ClientKind::Cli,
                AppCommand::SetLayerOpacity {
                    id: base_paint_id,
                    opacity_pct: 50,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fg_red",
                ClientKind::Cli,
                AppCommand::SetForegroundColor { rgb: [200, 0, 0] },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill_base",
                ClientKind::Cli,
                AppCommand::FloodFillAt {
                    layer_id: Some(base_paint_id),
                    x: 2,
                    y: 2,
                    tolerance: Some(0),
                    contiguous: Some(false),
                    grow_px: None,
                    sample_all_layers: None,
                    use_bg_color: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "merge_down_vec_into_paint",
                ClientKind::Cli,
                AppCommand::MergeLayerDown { id: v1_id },
            ))
            .ok
        );
        let doc_after_paint = core.state.active_document().unwrap();
        let final_target = doc_after_paint
            .layers
            .iter()
            .find(|l| l.id == base_paint_id)
            .unwrap();
        assert_eq!(final_target.kind, LayerNodeKind::Paint);
        assert_eq!(final_target.opacity_pct, 50);
        let sampled = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 2,
                y: 2,
                merged: true,
            })
            .unwrap();
        let alpha = sampled["rgba"][3].as_u64().unwrap();
        assert!(
            (120..=135).contains(&alpha),
            "expected ~50% alpha after merge down (not double-applied), got {alpha}"
        );
    }

    #[test]
    fn core_executes_fill_clear_reselect_crop_selection_trim_and_duplicate_doc() {
        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new_doc",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("Ops".to_owned()),
                    width: Some(64),
                    height: Some(64),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );

        // Select 16..48 x 16..48, fill green, clear left half, deselect & reselect
        assert!(
            core.dispatch(Envelope::new(
                "sel",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 16.0,
                    y: 16.0,
                    width: 32.0,
                    height: 32.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: None,
                    rgba: Some([20, 200, 60, 255]),
                    opacity_pct: None,
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "desel",
                ClientKind::Cli,
                AppCommand::ClearSelection
            ))
            .ok
        );
        assert_eq!(
            core.query(AppQuery::SelectionInfo { doc_id: None })
                .unwrap()["has_selection"],
            false
        );
        assert!(
            core.dispatch(Envelope::new(
                "resel",
                ClientKind::Cli,
                AppCommand::Reselect
            ))
            .ok
        );
        assert_eq!(
            core.query(AppQuery::SelectionInfo { doc_id: None })
                .unwrap()["has_selection"],
            true
        );

        // Duplicate document preserves buffers & selection
        assert!(
            core.dispatch(Envelope::new(
                "dup",
                ClientKind::Cli,
                AppCommand::DuplicateActiveDocument {
                    title: Some("Ops Copy".to_owned()),
                },
            ))
            .ok
        );
        let dup_doc = core.state.active_document().unwrap();
        assert_eq!(dup_doc.title, "Ops Copy");
        assert_eq!(
            core.query(AppQuery::SamplePixel {
                doc_id: None,
                x: 24,
                y: 24,
                merged: true,
            })
            .unwrap()["rgba"],
            serde_json::json!([20, 200, 60, 255])
        );

        // Trim transparent shrinks 64x64 down to 32x32 filled box
        assert!(
            core.dispatch(Envelope::new(
                "trim",
                ClientKind::Cli,
                AppCommand::TrimTransparent,
            ))
            .ok
        );
        let trimmed = core.state.active_document().unwrap();
        assert_eq!((trimmed.width, trimmed.height), (32, 32));

        // Clear center via selection + CropToSelection
        assert!(
            core.dispatch(Envelope::new(
                "sel2",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 8.0,
                    y: 8.0,
                    width: 16.0,
                    height: 16.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "clr",
                ClientKind::Cli,
                AppCommand::ClearActiveLayer { layer_id: None },
            ))
            .ok
        );
        assert_eq!(
            core.query(AppQuery::SamplePixel {
                doc_id: None,
                x: 12,
                y: 12,
                merged: true,
            })
            .unwrap()["rgba"],
            serde_json::json!([0, 0, 0, 0])
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_sel",
                ClientKind::Cli,
                AppCommand::CropToSelection,
            ))
            .ok
        );
        let cropped = core.state.active_document().unwrap();
        assert_eq!((cropped.width, cropped.height), (16, 16));
    }

    #[test]
    fn core_flood_fill_and_gradient_support_options_and_quick_mask() {
        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new_doc",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("FillGrad".to_owned()),
                    width: Some(16),
                    height: Some(16),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: Some([0, 0, 0, 255]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "add_paint",
                ClientKind::Cli,
                AppCommand::AddLayer {
                    name: Some("TopPaint".to_owned()),
                },
            ))
            .ok
        );
        let top_id = core.state.active_document().unwrap().active_layer_id;
        // Draw a horizontal divider across Layer 1 (base) at y=8 so sample_all_layers sees it
        let base_id = core.state.active_document().unwrap().layers[0].id;
        assert!(
            core.dispatch(Envelope::new(
                "fg_white",
                ClientKind::Cli,
                AppCommand::SetForegroundColor {
                    rgb: [255, 255, 255],
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "bg_blue",
                ClientKind::Cli,
                AppCommand::SetBackgroundColor { rgb: [0, 80, 220] },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "brush_thin",
                ClientKind::Cli,
                AppCommand::SetBrushOptions {
                    size: Some(2),
                    hardness: None,
                    opacity: None,
                    flow: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "bar",
                ClientKind::Cli,
                AppCommand::StrokeBrushPath {
                    layer_id: Some(base_id),
                    points: vec![[0.0, 8.0], [15.0, 8.0]],
                    eraser: false,
                },
            ))
            .ok
        );
        // Flood-fill top half of empty top_id with bg_color and sample_all_layers=true -> should stop at y=8
        assert!(
            core.dispatch(Envelope::new(
                "fill_sample_all",
                ClientKind::Cli,
                AppCommand::FloodFillAt {
                    layer_id: Some(top_id),
                    x: 4,
                    y: 2,
                    tolerance: Some(8),
                    contiguous: Some(true),
                    grow_px: Some(0),
                    sample_all_layers: Some(true),
                    use_bg_color: Some(true),
                },
            ))
            .ok
        );
        assert_eq!(
            core.query(AppQuery::SamplePixel {
                doc_id: None,
                x: 4,
                y: 2,
                merged: false,
            })
            .unwrap()["rgba"],
            serde_json::json!([0, 80, 220, 255])
        );
        // Bottom half on top_id remained transparent because sample_all_layers respected base_id divider!
        assert_eq!(
            core.query(AppQuery::SamplePixel {
                doc_id: None,
                x: 4,
                y: 13,
                merged: false,
            })
            .unwrap()["rgba"],
            serde_json::json!([0, 0, 0, 0])
        );

        // Quick-mask gradient updates selection mask rather than paint pixels when layer_id=None
        assert!(
            core.dispatch(Envelope::new(
                "qm_on",
                ClientKind::Cli,
                AppCommand::ToggleQuickMask,
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "qm_grad",
                ClientKind::Cli,
                AppCommand::ApplyGradient {
                    layer_id: None,
                    start: [0.0, 0.0],
                    end: [15.0, 0.0],
                    kind: painter_protocol::GradientKind::Linear,
                    repeat: painter_protocol::GradientRepeat::None,
                    stops: None,
                    opacity_pct: Some(100),
                    blend_mode: None,
                    reverse: false,
                    dither: false,
                },
            ))
            .ok
        );
        let doc_id = core.state.active_document().unwrap().id;
        let mask = core
            .runtime
            .handle
            .snapshot()
            .selections_by_doc
            .get(&doc_id)
            .cloned()
            .expect("quick mask gradient sets selection mask");
        assert!(mask.alpha_at(0, 8) > mask.alpha_at(15, 8));
    }

    #[test]
    fn headless_scenario_jsonl_replays_with_zero_divergence() {
        let script = include_str!("../../../scenarios/agent_paint_vector_export.jsonl");
        let cmds: Vec<AppCommand> = script
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .enumerate()
            .map(|(idx, line)| {
                serde_json::from_str::<AppCommand>(line)
                    .unwrap_or_else(|e| panic!("scenario line {}: {e}", idx + 1))
            })
            .collect();
        assert!(cmds.len() >= 15);

        let run_once = |tag: &str| {
            let mut core = PainterCore::default();
            for (i, cmd) in cmds.iter().cloned().enumerate() {
                let res = core.dispatch(Envelope::new(format!("{tag}_{i}"), ClientKind::Cli, cmd));
                assert!(
                    res.ok,
                    "scenario step {i} failed: {:?}",
                    res.error.as_ref().map(|e| &e.message)
                );
            }
            let doc = core.state.active_document().unwrap().clone();
            let comp = core.runtime.composite_document_rgba(&doc, true);
            let brush_px = core
                .query(AppQuery::SamplePixel {
                    doc_id: None,
                    x: 18,
                    y: 12,
                    merged: true,
                })
                .unwrap();
            let fill_px = core
                .query(AppQuery::SamplePixel {
                    doc_id: None,
                    x: 44,
                    y: 16,
                    merged: true,
                })
                .unwrap();
            let vec_px = core
                .query(AppQuery::SamplePixel {
                    doc_id: None,
                    x: 18,
                    y: 44,
                    merged: true,
                })
                .unwrap();
            (comp, doc.layers.len(), brush_px, fill_px, vec_px)
        };

        let (comp_a, layers_a, brush_a, fill_a, vec_a) = run_once("a");
        let (comp_b, layers_b, brush_b, fill_b, vec_b) = run_once("b");
        assert_eq!(comp_a, comp_b, "replay diverged at byte level");
        assert_eq!(layers_a, layers_b);
        assert_eq!(brush_a, brush_b);
        assert_eq!(fill_a, fill_b);
        assert_eq!(vec_a, vec_b);
        // Verify independent regions in final composite across brush, fill, vector, and filtered gradient:
        assert_eq!(brush_a["rgba"], serde_json::json!([220, 30, 45, 255]));
        assert_eq!(fill_a["rgba"], serde_json::json!([30, 110, 220, 255]));
        assert_eq!(vec_a["rgba"], serde_json::json!([20, 170, 90, 255]));
        let grad_px = &comp_a[(44 * 64 + 44) * 4..][..4];
        assert_eq!(grad_px[3], 255);
    }

    #[test]
    fn headless_retouch_clone_heal_spot_heal_blur_dodge_and_undo_redo() {
        use painter_protocol::{
            RetouchBlurMode, RetouchDodgeMode, RetouchOpKind, RetouchToneRange, StrokePoint,
        };

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new_doc",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("RetouchTest".to_owned()),
                    width: Some(64),
                    height: Some(64),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: Some([0, 0, 0, 255]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );

        let sample_px = |core: &PainterCore, x: u32, y: u32, merged: bool| -> [u8; 4] {
            let v = core
                .query(AppQuery::SamplePixel {
                    doc_id: None,
                    x,
                    y,
                    merged,
                })
                .unwrap();
            let arr = v["rgba"].as_array().unwrap();
            [
                arr[0].as_u64().unwrap() as u8,
                arr[1].as_u64().unwrap() as u8,
                arr[2].as_u64().unwrap() as u8,
                arr[3].as_u64().unwrap() as u8,
            ]
        };

        // Fill base paint layer with uniform medium gray [128, 128, 128, 255].
        assert!(
            core.dispatch(Envelope::new(
                "fill_gray",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: None,
                    rgba: Some([128, 128, 128, 255]),
                    opacity_pct: None,
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        let base_layer_id = core.state.active_document().unwrap().active_layer_id;

        // Paint a bright red dot at (10, 10) for clone/spot-heal testing.
        assert!(
            core.dispatch(Envelope::new(
                "set_fg_red",
                ClientKind::Cli,
                AppCommand::SetForegroundColor { rgb: [240, 20, 20] },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "brush_opts",
                ClientKind::Cli,
                AppCommand::SetBrushOptions {
                    size: Some(6),
                    hardness: Some(100),
                    opacity: Some(100),
                    flow: Some(100),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "paint_red",
                ClientKind::Cli,
                AppCommand::StrokeBrushPath {
                    layer_id: None,
                    points: vec![[10.0, 10.0]],
                    eraser: false,
                },
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 10, 10, false), [240, 20, 20, 255]);

        // 1. Clone Stamp from (10, 10) onto (30, 10) + selection clipping test
        assert!(
            core.dispatch(Envelope::new(
                "sel_rect_clone",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 28.0,
                    y: 8.0,
                    width: 4.0,
                    height: 4.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "clone_stroke",
                ClientKind::Cli,
                AppCommand::RetouchStroke {
                    doc_id: None,
                    layer_id: None,
                    op: RetouchOpKind::CloneStamp,
                    points: vec![StrokePoint::new(30.0, 10.0)],
                    radius: Some(6.0),
                    hardness: Some(1.0),
                    opacity: Some(1.0),
                    flow: Some(1.0),
                    source_x: Some(10.0),
                    source_y: Some(10.0),
                    aligned: Some(true),
                    sample_all_layers: Some(false),
                    blur_mode: None,
                    strength: None,
                    dodge_mode: None,
                    tone_range: None,
                    exposure: None,
                },
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 30, 10, false), [240, 20, 20, 255]);
        // Outside selection rect (x=26, y=10) must remain untouched gray!
        assert_eq!(sample_px(&core, 26, 10, false), [128, 128, 128, 255]);
        // Undo & Redo Clone Stamp
        assert!(
            core.dispatch(Envelope::new(
                "undo_clone",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 30, 10, false), [128, 128, 128, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "redo_clone",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 30, 10, false), [240, 20, 20, 255]);

        // Clear selection for subsequent operations
        assert!(
            core.dispatch(Envelope::new(
                "clear_sel",
                ClientKind::Cli,
                AppCommand::ClearSelection,
            ))
            .ok
        );

        // 2. Spot Heal over the red blemish at (10, 10) -> should heal back close to [128, 128, 128]
        assert!(
            core.dispatch(Envelope::new(
                "spot_heal",
                ClientKind::Cli,
                AppCommand::RetouchStroke {
                    doc_id: None,
                    layer_id: None,
                    op: RetouchOpKind::SpotHeal,
                    points: vec![StrokePoint::new(10.0, 10.0)],
                    radius: Some(5.0),
                    hardness: Some(0.8),
                    opacity: Some(1.0),
                    flow: None,
                    source_x: None,
                    source_y: None,
                    aligned: None,
                    sample_all_layers: None,
                    blur_mode: None,
                    strength: None,
                    dodge_mode: None,
                    tone_range: None,
                    exposure: None,
                },
            ))
            .ok
        );
        let healed = sample_px(&core, 10, 10, false);
        assert!(
            (healed[0] as i32 - 128).abs() < 25 && (healed[1] as i32 - 128).abs() < 25,
            "expected spot heal near gray [128,128,128], got {healed:?}"
        );
        assert!(
            core.dispatch(Envelope::new(
                "undo_spot",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 10, 10, false), [240, 20, 20, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "redo_spot",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 10, 10, false), healed);

        // 3. Healing Brush from a textured bright patch on an upper layer (sample_all_layers=true)
        assert!(
            core.dispatch(Envelope::new(
                "add_top_layer",
                ClientKind::Cli,
                AppCommand::AddLayer {
                    name: Some("TopSample".to_owned()),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill_top_bright",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: None,
                    rgba: Some([220, 220, 220, 255]),
                    opacity_pct: None,
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        // Heal the red dot at (30, 10) on base_layer_id sampling from bright clean (50, 50) across all layers
        assert!(
            core.dispatch(Envelope::new(
                "heal_brush",
                ClientKind::Cli,
                AppCommand::RetouchStroke {
                    doc_id: None,
                    layer_id: Some(base_layer_id),
                    op: RetouchOpKind::HealingBrush,
                    points: vec![StrokePoint::new(30.0, 10.0)],
                    radius: Some(5.0),
                    hardness: Some(0.9),
                    opacity: Some(1.0),
                    flow: None,
                    source_x: Some(50.0),
                    source_y: Some(50.0),
                    aligned: Some(false),
                    sample_all_layers: Some(true),
                    blur_mode: None,
                    strength: None,
                    dodge_mode: None,
                    tone_range: None,
                    exposure: None,
                },
            ))
            .ok
        );
        // Select base layer so SamplePixel(merged=false) reads base_layer_id
        assert!(
            core.dispatch(Envelope::new(
                "select_base",
                ClientKind::Cli,
                AppCommand::SelectLayer { id: base_layer_id },
            ))
            .ok
        );
        let hb_px = sample_px(&core, 30, 10, false);
        assert!(
            (hb_px[0] as i32 - 128).abs() < 25 && (hb_px[1] as i32 - 128).abs() < 25,
            "healing brush should adapt to destination gray ~128 instead of copying 220, got {hb_px:?}"
        );
        assert!(
            core.dispatch(Envelope::new("undo_hb", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(sample_px(&core, 30, 10, false), [240, 20, 20, 255]);
        assert!(
            core.dispatch(Envelope::new("redo_hb", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        assert_eq!(sample_px(&core, 30, 10, false), hb_px);

        // 4. Blur Brush on the sharp red edge at x=28 (so x=27 transitions from gray 128 toward red)
        assert!(
            core.dispatch(Envelope::new(
                "undo_hb_2",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        let before_blur = sample_px(&core, 27, 10, false);
        assert_eq!(before_blur, [128, 128, 128, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "blur_stroke",
                ClientKind::Cli,
                AppCommand::RetouchStroke {
                    doc_id: None,
                    layer_id: Some(base_layer_id),
                    op: RetouchOpKind::Blur,
                    points: vec![StrokePoint::new(27.0, 10.0), StrokePoint::new(32.0, 10.0)],
                    radius: Some(4.0),
                    hardness: Some(1.0),
                    opacity: None,
                    flow: None,
                    source_x: None,
                    source_y: None,
                    aligned: None,
                    sample_all_layers: None,
                    blur_mode: Some(RetouchBlurMode::Blur),
                    strength: Some(1.0),
                    dodge_mode: None,
                    tone_range: None,
                    exposure: None,
                },
            ))
            .ok
        );
        let after_blur = sample_px(&core, 27, 10, false);
        assert_ne!(
            after_blur,
            [128, 128, 128, 255],
            "blur should soften red edge outward"
        );
        assert!(
            core.dispatch(Envelope::new(
                "undo_blur",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 27, 10, false), [128, 128, 128, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "redo_blur",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 27, 10, false), after_blur);

        // 5. Dodge and Burn on neutral gray at (50, 50) & (50, 30)
        assert!(
            core.dispatch(Envelope::new(
                "dodge_stroke",
                ClientKind::Cli,
                AppCommand::RetouchStroke {
                    doc_id: None,
                    layer_id: Some(base_layer_id),
                    op: RetouchOpKind::Dodge,
                    points: vec![StrokePoint::new(50.0, 50.0)],
                    radius: Some(4.0),
                    hardness: Some(1.0),
                    opacity: None,
                    flow: None,
                    source_x: None,
                    source_y: None,
                    aligned: None,
                    sample_all_layers: None,
                    blur_mode: None,
                    strength: None,
                    dodge_mode: Some(RetouchDodgeMode::Dodge),
                    tone_range: Some(RetouchToneRange::Midtones),
                    exposure: Some(0.8),
                },
            ))
            .ok
        );
        let dodged = sample_px(&core, 50, 50, false);
        assert!(dodged[0] > 128 && dodged[1] > 128 && dodged[2] > 128);
        assert!(
            core.dispatch(Envelope::new(
                "undo_dodge",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 50, 50, false), [128, 128, 128, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "redo_dodge",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 50, 50, false), dodged);

        assert!(
            core.dispatch(Envelope::new(
                "burn_stroke",
                ClientKind::Cli,
                AppCommand::RetouchStroke {
                    doc_id: None,
                    layer_id: Some(base_layer_id),
                    op: RetouchOpKind::Burn,
                    points: vec![StrokePoint::new(50.0, 30.0)],
                    radius: Some(4.0),
                    hardness: Some(1.0),
                    opacity: None,
                    flow: None,
                    source_x: None,
                    source_y: None,
                    aligned: None,
                    sample_all_layers: None,
                    blur_mode: None,
                    strength: None,
                    dodge_mode: Some(RetouchDodgeMode::Burn),
                    tone_range: Some(RetouchToneRange::Midtones),
                    exposure: Some(0.8),
                },
            ))
            .ok
        );
        let burned = sample_px(&core, 50, 30, false);
        assert!(burned[0] < 128 && burned[1] < 128 && burned[2] < 128);
        assert!(
            core.dispatch(Envelope::new(
                "undo_burn",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 50, 30, false), [128, 128, 128, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "redo_burn",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 50, 30, false), burned);
    }

    #[test]
    fn apply_liquify_push_freeze_selection_and_undo_redo() {
        use painter_protocol::{LiquifyOpKind, LiquifyStrokeSpec, StrokePoint};

        let mut core = PainterCore::default();
        let sample_px = |c: &PainterCore, x: u32, y: u32, merged: bool| -> [u8; 4] {
            let v = c
                .query(AppQuery::SamplePixel {
                    doc_id: None,
                    x,
                    y,
                    merged,
                })
                .expect("sample_pixel");
            serde_json::from_value(v["rgba"].clone()).expect("rgba")
        };

        assert!(
            core.dispatch(Envelope::new(
                "new_liq",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("LiquifyTest".to_owned()),
                    width: Some(64),
                    height: Some(64),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );

        // Paint a solid red vertical stripe at x=20..26, y=8..56
        assert!(
            core.dispatch(Envelope::new(
                "sel_stripe",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 20.0,
                    y: 8.0,
                    width: 6.0,
                    height: 48.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill_stripe",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: None,
                    rgba: Some([240, 20, 20, 255]),
                    opacity_pct: Some(100),
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "clear_sel_liq",
                ClientKind::Cli,
                AppCommand::ClearSelection,
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 22, 16, false), [240, 20, 20, 255]);
        assert_eq!(sample_px(&core, 28, 16, false), [0, 0, 0, 0]);
        assert_eq!(sample_px(&core, 28, 36, false), [0, 0, 0, 0]);

        // Freeze around y=16, then push both y=16 (frozen) and y=36 (free) rightward
        let resp = core.dispatch(Envelope::new(
            "apply_liq",
            ClientKind::Cli,
            AppCommand::ApplyLiquify {
                doc_id: None,
                layer_id: None,
                mesh_density: Some(65),
                strokes: vec![
                    LiquifyStrokeSpec {
                        tool: LiquifyOpKind::Freeze,
                        points: vec![StrokePoint::new(24.0, 16.0)],
                        radius: 12.0,
                        strength: 100.0,
                        density: 100.0,
                        twirl_rate: 50.0,
                        reconstruct_pct: 0.0,
                    },
                    LiquifyStrokeSpec {
                        tool: LiquifyOpKind::Push,
                        points: vec![StrokePoint::new(23.0, 16.0), StrokePoint::new(33.0, 16.0)],
                        radius: 8.0,
                        strength: 100.0,
                        density: 80.0,
                        twirl_rate: 50.0,
                        reconstruct_pct: 0.0,
                    },
                    LiquifyStrokeSpec {
                        tool: LiquifyOpKind::Push,
                        points: vec![StrokePoint::new(23.0, 36.0), StrokePoint::new(33.0, 36.0)],
                        radius: 12.0,
                        strength: 100.0,
                        density: 80.0,
                        twirl_rate: 50.0,
                        reconstruct_pct: 0.0,
                    },
                ],
            },
        ));
        assert!(resp.ok, "apply_liquify failed: {:?}", resp.error);

        // Frozen region (28, 16) stays transparent while unfrozen region (28, 36) received pushed red!
        assert_eq!(sample_px(&core, 28, 16, false), [0, 0, 0, 0]);
        let pushed_px = sample_px(&core, 28, 36, false);
        assert!(
            pushed_px[3] > 128 && pushed_px[0] > 180,
            "expected pushed red at (28, 36), got {pushed_px:?}"
        );

        // Undo & Redo
        assert!(
            core.dispatch(Envelope::new("undo_liq", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(sample_px(&core, 28, 36, false), [0, 0, 0, 0]);
        assert!(
            core.dispatch(Envelope::new("redo_liq", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        assert_eq!(sample_px(&core, 28, 36, false), pushed_px);

        // Selection clipping test: select only y=44..60, push at y=22 (outside selection) -> no change!
        assert!(
            core.dispatch(Envelope::new(
                "sel_clip",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 0.0,
                    y: 44.0,
                    width: 64.0,
                    height: 16.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "liq_outside_sel",
                ClientKind::Cli,
                AppCommand::ApplyLiquify {
                    doc_id: None,
                    layer_id: None,
                    mesh_density: None,
                    strokes: vec![LiquifyStrokeSpec {
                        tool: LiquifyOpKind::Push,
                        points: vec![StrokePoint::new(23.0, 22.0), StrokePoint::new(33.0, 22.0)],
                        radius: 10.0,
                        strength: 100.0,
                        density: 80.0,
                        twirl_rate: 50.0,
                        reconstruct_pct: 0.0,
                    }],
                },
            ))
            .ok
        );
        assert_eq!(sample_px(&core, 28, 22, false), [0, 0, 0, 0]);
    }

    #[test]
    fn transform_session_cancel_has_zero_undo_and_commit_supports_undo_redo() {
        use painter_protocol::CoreTransformMode;

        let mut core = PainterCore::default();
        let sample_px = |c: &PainterCore, x: u32, y: u32, merged: bool| -> [u8; 4] {
            let v = c
                .query(AppQuery::SamplePixel {
                    doc_id: None,
                    x,
                    y,
                    merged,
                })
                .expect("sample_pixel");
            serde_json::from_value(v["rgba"].clone()).expect("rgba")
        };

        assert!(
            core.dispatch(Envelope::new(
                "new_xf",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("TransformTest".to_owned()),
                    width: Some(64),
                    height: Some(64),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 160, 0, 255]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );

        // Paint an 8x8 red square at (8..16, 8..16)
        assert!(
            core.dispatch(Envelope::new(
                "sel_sq",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 8.0,
                    y: 8.0,
                    width: 8.0,
                    height: 8.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill_sq",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: None,
                    rgba: Some([240, 20, 20, 255]),
                    opacity_pct: Some(100),
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "clear_sel_xf",
                ClientKind::Cli,
                AppCommand::ClearSelection,
            ))
            .ok
        );
        let history_len_before = core.snapshot().history_entries.len();
        assert_eq!(sample_px(&core, 11, 11, false), [240, 20, 20, 255]);
        assert_eq!(sample_px(&core, 27, 19, true), [0, 160, 0, 255]);

        // 1. BeginTransform -> UpdateTransform -> check live composited preview -> CancelTransform
        assert!(
            core.dispatch(Envelope::new(
                "begin_xf_1",
                ClientKind::Cli,
                AppCommand::BeginTransform {
                    doc_id: None,
                    layer_id: None,
                    mode: CoreTransformMode::Free,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "upd_xf_1",
                ClientKind::Cli,
                AppCommand::UpdateTransform {
                    doc_id: None,
                    dx: 16.0,
                    dy: 8.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    angle_deg: 0.0,
                    quad_corners: None,
                    mode: None,
                },
            ))
            .ok
        );
        // Live preview shows red square shifted to (24..32, 16..24) and original (11,11) transparent/green
        assert_eq!(sample_px(&core, 11, 11, false), [0, 0, 0, 0]);
        assert_eq!(sample_px(&core, 11, 11, true), [0, 160, 0, 255]);
        assert_eq!(sample_px(&core, 27, 19, false), [240, 20, 20, 255]);
        assert_eq!(sample_px(&core, 27, 19, true), [240, 20, 20, 255]);

        assert!(
            core.dispatch(Envelope::new(
                "cancel_xf_1",
                ClientKind::Cli,
                AppCommand::CancelTransform { doc_id: None },
            ))
            .ok
        );
        // Restored cleanly with 0 Undo entries added
        assert_eq!(core.snapshot().history_entries.len(), history_len_before);
        assert_eq!(sample_px(&core, 11, 11, false), [240, 20, 20, 255]);
        assert_eq!(sample_px(&core, 27, 19, false), [0, 0, 0, 0]);

        // 2. BeginTransform -> UpdateTransform -> CommitTransform -> Undo -> Redo
        assert!(
            core.dispatch(Envelope::new(
                "begin_xf_2",
                ClientKind::Cli,
                AppCommand::BeginTransform {
                    doc_id: None,
                    layer_id: None,
                    mode: CoreTransformMode::Free,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "upd_xf_2",
                ClientKind::Cli,
                AppCommand::UpdateTransform {
                    doc_id: None,
                    dx: 16.0,
                    dy: 8.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    angle_deg: 0.0,
                    quad_corners: None,
                    mode: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "commit_xf_2",
                ClientKind::Cli,
                AppCommand::CommitTransform { doc_id: None },
            ))
            .ok
        );
        assert_eq!(
            core.snapshot().history_entries.len(),
            history_len_before + 1
        );
        assert_eq!(sample_px(&core, 11, 11, false), [0, 0, 0, 0]);
        assert_eq!(sample_px(&core, 27, 19, false), [240, 20, 20, 255]);

        // Undo -> Redo
        assert!(
            core.dispatch(Envelope::new("undo_xf", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(sample_px(&core, 11, 11, false), [240, 20, 20, 255]);
        assert_eq!(sample_px(&core, 27, 19, false), [0, 0, 0, 0]);
        assert!(
            core.dispatch(Envelope::new("redo_xf", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        assert_eq!(sample_px(&core, 11, 11, false), [0, 0, 0, 0]);
        assert_eq!(sample_px(&core, 27, 19, false), [240, 20, 20, 255]);
    }

    #[test]
    fn headless_filter_preview_session_cancel_commit_undo_redo_and_selection_mask() {
        use painter_protocol::{CoreChannelTarget, CoreFilterTarget, FilterSpec};

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("Filter Preview Test".to_owned()),
                    width: Some(16),
                    height: Some(16),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: None,
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );
        let active_lid = core.snapshot().active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "fill",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: Some(active_lid),
                    rgba: Some([40, 100, 200, 255]),
                    opacity_pct: Some(100),
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        let sample = |core: &PainterCore, x: u32, y: u32| -> [u8; 4] {
            let snap = core.runtime.handle.snapshot();
            let (_, _, rgba) = snap.layer_pixels.get(&active_lid).unwrap();
            let off = ((y as usize) * 16 + (x as usize)) * 4;
            [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
        };
        let hist_before = core.snapshot().history_entries.len();
        assert_eq!(sample(&core, 4, 4), [40, 100, 200, 255]);

        // 1. BeginFilterPreview -> UpdateFilterPreview -> CancelFilterPreview (0 Undo)
        assert!(
            core.dispatch(Envelope::new(
                "fp_begin_1",
                ClientKind::Cli,
                AppCommand::BeginFilterPreview {
                    doc_id: None,
                    layer_id: Some(active_lid),
                    apply_target: Some(CoreFilterTarget::ActiveLayer),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fp_upd_1",
                ClientKind::Cli,
                AppCommand::UpdateFilterPreview {
                    doc_id: None,
                    spec: FilterSpec::Invert,
                    channel: None,
                },
            ))
            .ok
        );
        assert_eq!(sample(&core, 4, 4), [215, 155, 55, 255]);
        // Undo blocked while filter preview is active
        assert!(
            !core
                .dispatch(Envelope::new(
                    "fp_undo_block",
                    ClientKind::Cli,
                    AppCommand::Undo
                ))
                .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fp_cancel_1",
                ClientKind::Cli,
                AppCommand::CancelFilterPreview { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before);
        assert_eq!(sample(&core, 4, 4), [40, 100, 200, 255]);

        // 2. BeginFilterPreview -> UpdateFilterPreview (channel=Red, non-compounding) -> Commit -> Undo -> Redo
        assert!(
            core.dispatch(Envelope::new(
                "fp_begin_2",
                ClientKind::Cli,
                AppCommand::BeginFilterPreview {
                    doc_id: None,
                    layer_id: None,
                    apply_target: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fp_upd_2a",
                ClientKind::Cli,
                AppCommand::UpdateFilterPreview {
                    doc_id: None,
                    spec: FilterSpec::BrightnessContrast {
                        brightness: 50.0,
                        contrast: 0.0,
                    },
                    channel: None,
                },
            ))
            .ok
        );
        assert_ne!(sample(&core, 4, 4), [40, 100, 200, 255]);
        // Second update replaces preview cleanly from clean snapshot with Red channel only
        assert!(
            core.dispatch(Envelope::new(
                "fp_upd_2b",
                ClientKind::Cli,
                AppCommand::UpdateFilterPreview {
                    doc_id: None,
                    spec: FilterSpec::Invert,
                    channel: Some(CoreChannelTarget::Red),
                },
            ))
            .ok
        );
        assert_eq!(sample(&core, 4, 4), [215, 100, 200, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "fp_commit_2",
                ClientKind::Cli,
                AppCommand::CommitFilterPreview { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before + 1);
        assert_eq!(sample(&core, 4, 4), [215, 100, 200, 255]);

        assert!(
            core.dispatch(Envelope::new("fp_undo", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(sample(&core, 4, 4), [40, 100, 200, 255]);
        assert!(
            core.dispatch(Envelope::new("fp_redo", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        assert_eq!(sample(&core, 4, 4), [215, 100, 200, 255]);

        // 3. SelectionMask target preview -> Commit -> Undo -> Redo
        assert!(
            core.dispatch(Envelope::new(
                "fp_sel_rect",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 2.0,
                    y: 2.0,
                    width: 6.0,
                    height: 6.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        let doc_id = core.snapshot().active_doc_id.unwrap();
        assert!(
            core.dispatch(Envelope::new(
                "fp_sel_begin",
                ClientKind::Cli,
                AppCommand::BeginFilterPreview {
                    doc_id: Some(doc_id),
                    layer_id: None,
                    apply_target: Some(CoreFilterTarget::SelectionMask),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fp_sel_upd",
                ClientKind::Cli,
                AppCommand::UpdateFilterPreview {
                    doc_id: Some(doc_id),
                    spec: FilterSpec::Invert,
                    channel: None,
                },
            ))
            .ok
        );
        // Inside rect (4,4) was 255 -> now 0
        assert_eq!(
            core.runtime
                .handle
                .snapshot()
                .selections_by_doc
                .get(&doc_id)
                .unwrap()
                .raw_mask()[4 * 16 + 4],
            0
        );
        assert!(
            core.dispatch(Envelope::new(
                "fp_sel_commit",
                ClientKind::Cli,
                AppCommand::CommitFilterPreview {
                    doc_id: Some(doc_id)
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fp_sel_undo",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(
            core.runtime
                .handle
                .snapshot()
                .selections_by_doc
                .get(&doc_id)
                .unwrap()
                .raw_mask()[4 * 16 + 4],
            255
        );
    }

    #[test]
    fn headless_gradient_session_cancel_commit_undo_redo() {
        use painter_protocol::{
            BlendMode, GradientKind, GradientParams, GradientRepeat, GradientStop,
        };

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("Gradient Session Test".to_owned()),
                    width: Some(32),
                    height: Some(32),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: None,
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );
        let active_lid = core.snapshot().active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "fill",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: Some(active_lid),
                    rgba: Some([10, 20, 30, 255]),
                    opacity_pct: Some(100),
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        let sample = |core: &PainterCore, x: u32, y: u32| -> [u8; 4] {
            let snap = core.runtime.handle.snapshot();
            let (_, _, rgba) = snap.layer_pixels.get(&active_lid).unwrap();
            let off = ((y as usize) * 32 + (x as usize)) * 4;
            [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
        };
        let hist_before = core.snapshot().history_entries.len();
        assert_eq!(sample(&core, 1, 1), [10, 20, 30, 255]);

        let params1 = GradientParams {
            start: [0.0, 0.0],
            end: [31.0, 0.0],
            stops: vec![
                GradientStop {
                    pos: 0.0,
                    color: [255, 0, 0],
                    alpha: 1.0,
                },
                GradientStop {
                    pos: 1.0,
                    color: [0, 0, 255],
                    alpha: 1.0,
                },
            ],
            kind: GradientKind::Linear,
            repeat: GradientRepeat::None,
            blend_mode: BlendMode::Normal,
            opacity: 1.0,
            reverse: false,
            dither: false,
        };
        let params2 = GradientParams {
            stops: vec![
                GradientStop {
                    pos: 0.0,
                    color: [0, 255, 0],
                    alpha: 1.0,
                },
                GradientStop {
                    pos: 1.0,
                    color: [255, 255, 0],
                    alpha: 1.0,
                },
            ],
            ..params1.clone()
        };

        // 1. BeginGradient -> UpdateGradient -> CancelGradient (0 Undo)
        assert!(
            core.dispatch(Envelope::new(
                "grad_begin_1",
                ClientKind::Cli,
                AppCommand::BeginGradient {
                    doc_id: None,
                    layer_id: Some(active_lid),
                    params: params1.clone(),
                },
            ))
            .ok
        );
        assert!(sample(&core, 0, 0)[0] > 200);
        assert!(
            core.dispatch(Envelope::new(
                "grad_upd_1",
                ClientKind::Cli,
                AppCommand::UpdateGradient {
                    doc_id: None,
                    params: params2.clone(),
                },
            ))
            .ok
        );
        // Live preview switched cleanly from red->blue to green->yellow
        assert!(sample(&core, 0, 0)[1] > 200);
        assert!(sample(&core, 0, 0)[0] < 30);
        // Undo blocked while gradient session is active
        assert!(
            !core
                .dispatch(Envelope::new(
                    "grad_undo_block",
                    ClientKind::Cli,
                    AppCommand::Undo
                ))
                .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "grad_cancel_1",
                ClientKind::Cli,
                AppCommand::CancelGradient { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before);
        assert_eq!(sample(&core, 0, 0), [10, 20, 30, 255]);
        assert_eq!(sample(&core, 31, 0), [10, 20, 30, 255]);

        // 2. BeginGradient -> UpdateGradient -> CommitGradient -> Undo -> Redo
        assert!(
            core.dispatch(Envelope::new(
                "grad_begin_2",
                ClientKind::Cli,
                AppCommand::BeginGradient {
                    doc_id: None,
                    layer_id: None,
                    params: params1,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "grad_upd_2",
                ClientKind::Cli,
                AppCommand::UpdateGradient {
                    doc_id: None,
                    params: params2,
                },
            ))
            .ok
        );
        let committed_left = sample(&core, 0, 0);
        let committed_right = sample(&core, 31, 0);
        assert!(committed_left[1] > 200 && committed_left[0] < 30);
        assert!(committed_right[0] > 200 && committed_right[1] > 200);

        assert!(
            core.dispatch(Envelope::new(
                "grad_commit_2",
                ClientKind::Cli,
                AppCommand::CommitGradient { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before + 1);
        assert_eq!(sample(&core, 0, 0), committed_left);
        assert_eq!(sample(&core, 31, 0), committed_right);

        assert!(
            core.dispatch(Envelope::new(
                "grad_undo",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(sample(&core, 0, 0), [10, 20, 30, 255]);
        assert_eq!(sample(&core, 31, 0), [10, 20, 30, 255]);

        assert!(
            core.dispatch(Envelope::new(
                "grad_redo",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(sample(&core, 0, 0), committed_left);
        assert_eq!(sample(&core, 31, 0), committed_right);
    }

    #[test]
    fn crop_session_preview_cancel_commit_undo_redo_and_rotated_crop() {
        use painter_protocol::ShapeKind;

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "crop_new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("Crop Session Test".to_owned()),
                    width: Some(32),
                    height: Some(32),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );
        let active_lid = core.snapshot().active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "crop_fill_bg",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: Some(active_lid),
                    rgba: Some([10, 20, 30, 255]),
                    opacity_pct: None,
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_sel_inner",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 8.0,
                    y: 8.0,
                    width: 16.0,
                    height: 16.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_fill_inner",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: Some(active_lid),
                    rgba: Some([200, 40, 20, 255]),
                    opacity_pct: None,
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_vec",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    kind: ShapeKind::Rectangle,
                    name: None,
                    x: 10.0,
                    y: 10.0,
                    width: 12.0,
                    height: 12.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([0, 255, 0, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: None,
                },
            ))
            .ok
        );

        let sample_layer = |c: &PainterCore, lid: u64, x: u32, y: u32| -> [u8; 4] {
            let snap = c.snapshot();
            let doc = snap.active_document().unwrap();
            let (_, _, rgba) = c.runtime.layer_pixels.get(&lid).unwrap();
            let off = ((y as usize) * (doc.width as usize) + (x as usize)) * 4;
            [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
        };
        let hist_before = core.snapshot().history_entries.len();

        // 1. BeginCrop (defaults to full doc) -> UpdateCrop -> CancelCrop (0 Undo)
        assert!(
            core.dispatch(Envelope::new(
                "crop_begin_1",
                ClientKind::Cli,
                AppCommand::BeginCrop {
                    doc_id: None,
                    x: None,
                    y: None,
                    width: None,
                    height: None,
                    delete_cropped_pixels: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_upd_1",
                ClientKind::Cli,
                AppCommand::UpdateCrop {
                    doc_id: None,
                    x: Some(8),
                    y: Some(8),
                    width: Some(16),
                    height: Some(16),
                    angle_deg: Some(0.0),
                    delete_cropped_pixels: Some(true),
                },
            ))
            .ok
        );
        // Undo blocked while Crop session is active
        assert!(
            !core
                .dispatch(Envelope::new(
                    "crop_undo_blocked",
                    ClientKind::Cli,
                    AppCommand::Undo
                ))
                .ok
        );
        // Doc size remains 32x32 during preview
        assert_eq!(core.snapshot().active_document().unwrap().width, 32);
        assert_eq!(core.snapshot().active_document().unwrap().height, 32);

        assert!(
            core.dispatch(Envelope::new(
                "crop_cancel_1",
                ClientKind::Cli,
                AppCommand::CancelCrop { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before);
        assert_eq!(core.snapshot().active_document().unwrap().width, 32);
        assert_eq!(sample_layer(&core, active_lid, 0, 0), [10, 20, 30, 255]);

        // 2. BeginCrop -> UpdateCrop -> CommitCrop -> Undo -> Redo
        assert!(
            core.dispatch(Envelope::new(
                "crop_begin_2",
                ClientKind::Cli,
                AppCommand::BeginCrop {
                    doc_id: None,
                    x: Some(4),
                    y: Some(4),
                    width: Some(24),
                    height: Some(24),
                    delete_cropped_pixels: true,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_upd_2",
                ClientKind::Cli,
                AppCommand::UpdateCrop {
                    doc_id: None,
                    x: Some(8),
                    y: Some(8),
                    width: Some(16),
                    height: Some(16),
                    angle_deg: None,
                    delete_cropped_pixels: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_commit_2",
                ClientKind::Cli,
                AppCommand::CommitCrop { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before + 1);
        assert_eq!(core.snapshot().active_document().unwrap().width, 16);
        assert_eq!(core.snapshot().active_document().unwrap().height, 16);
        assert_eq!(sample_layer(&core, active_lid, 0, 0), [200, 40, 20, 255]);

        assert!(
            core.dispatch(Envelope::new(
                "crop_undo_2",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(core.snapshot().active_document().unwrap().width, 32);
        assert_eq!(core.snapshot().active_document().unwrap().height, 32);
        assert_eq!(sample_layer(&core, active_lid, 0, 0), [10, 20, 30, 255]);

        assert!(
            core.dispatch(Envelope::new(
                "crop_redo_2",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(core.snapshot().active_document().unwrap().width, 16);
        assert_eq!(core.snapshot().active_document().unwrap().height, 16);
        assert_eq!(sample_layer(&core, active_lid, 0, 0), [200, 40, 20, 255]);

        // 3. Rotated crop commit -> Undo -> Redo
        assert!(
            core.dispatch(Envelope::new(
                "crop_begin_rot",
                ClientKind::Cli,
                AppCommand::BeginCrop {
                    doc_id: None,
                    x: Some(2),
                    y: Some(2),
                    width: Some(12),
                    height: Some(12),
                    delete_cropped_pixels: true,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_upd_rot",
                ClientKind::Cli,
                AppCommand::UpdateCrop {
                    doc_id: None,
                    x: None,
                    y: None,
                    width: None,
                    height: None,
                    angle_deg: Some(15.0),
                    delete_cropped_pixels: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "crop_commit_rot",
                ClientKind::Cli,
                AppCommand::CommitCrop { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().active_document().unwrap().width, 12);
        assert_eq!(core.snapshot().active_document().unwrap().height, 12);
        assert_eq!(sample_layer(&core, active_lid, 6, 6), [200, 40, 20, 255]);
        assert!(
            core.dispatch(Envelope::new(
                "crop_undo_rot",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(core.snapshot().active_document().unwrap().width, 16);
        assert!(
            core.dispatch(Envelope::new(
                "crop_redo_rot",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(core.snapshot().active_document().unwrap().width, 12);
    }

    #[test]
    fn layer_style_preview_live_composite_cancel_commit_undo_redo() {
        use painter_protocol::{BlendMode, LayerStyleConfig};

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "fx_new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("FX Preview Test".to_owned()),
                    width: Some(48),
                    height: Some(48),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );
        let active_lid = core.snapshot().active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "fx_sel",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 16.0,
                    y: 16.0,
                    width: 16.0,
                    height: 16.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fx_fill",
                ClientKind::Cli,
                AppCommand::FillLayerWithColor {
                    layer_id: Some(active_lid),
                    rgba: Some([220, 30, 30, 255]),
                    opacity_pct: None,
                    blend_mode: None,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fx_desel",
                ClientKind::Cli,
                AppCommand::ClearSelection,
            ))
            .ok
        );

        let sample_comp = |c: &PainterCore, x: u32, y: u32| -> [u8; 4] {
            let snap = c.snapshot();
            let doc = snap.active_document().unwrap();
            let comp = c.runtime.composite_document_rgba(doc, true);
            let off = ((y as usize) * (doc.width as usize) + (x as usize)) * 4;
            [comp[off], comp[off + 1], comp[off + 2], comp[off + 3]]
        };
        assert_eq!(sample_comp(&core, 34, 24), [0, 0, 0, 0]);
        let hist_before = core.snapshot().history_entries.len();

        let mut fx_style = LayerStyleConfig::default();
        fx_style.drop_shadow.enabled = true;
        fx_style.drop_shadow.color = [0, 0, 255];
        fx_style.drop_shadow.opacity_pct = 100;
        fx_style.drop_shadow.angle_deg = 0;
        fx_style.drop_shadow.distance_px = 4;
        fx_style.drop_shadow.size_px = 0;
        fx_style.drop_shadow.blend_mode = BlendMode::Normal;
        fx_style.stroke.enabled = true;
        fx_style.stroke.color = [0, 255, 0];
        fx_style.stroke.size_px = 2;
        fx_style.stroke.opacity_pct = 100;

        // 1. BeginLayerStylePreview -> UpdateLayerStylePreview -> verify live composite -> Cancel (0 Undo)
        assert!(
            core.dispatch(Envelope::new(
                "fx_begin_1",
                ClientKind::Cli,
                AppCommand::BeginLayerStylePreview {
                    doc_id: None,
                    layer_id: Some(active_lid),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fx_upd_1",
                ClientKind::Cli,
                AppCommand::UpdateLayerStylePreview {
                    doc_id: None,
                    style: Some(fx_style.clone()),
                },
            ))
            .ok
        );
        // Live composite reflects fx outside the 16..32 square
        let preview_px = sample_comp(&core, 34, 24);
        assert!(preview_px[3] > 0, "expected live fx pixel at (34, 24)");
        // Undo blocked while Layer Style Preview is active
        assert!(
            !core
                .dispatch(Envelope::new(
                    "fx_undo_blocked",
                    ClientKind::Cli,
                    AppCommand::Undo
                ))
                .ok
        );

        assert!(
            core.dispatch(Envelope::new(
                "fx_cancel_1",
                ClientKind::Cli,
                AppCommand::CancelLayerStylePreview { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before);
        assert_eq!(sample_comp(&core, 34, 24), [0, 0, 0, 0]);
        assert!(
            core.snapshot()
                .active_document()
                .unwrap()
                .layers
                .iter()
                .find(|l| l.id == active_lid)
                .unwrap()
                .style
                .is_none()
        );

        // 2. BeginLayerStylePreview -> UpdateLayerStylePreview -> Commit -> Undo -> Redo
        assert!(
            core.dispatch(Envelope::new(
                "fx_begin_2",
                ClientKind::Cli,
                AppCommand::BeginLayerStylePreview {
                    doc_id: None,
                    layer_id: Some(active_lid),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fx_upd_2",
                ClientKind::Cli,
                AppCommand::UpdateLayerStylePreview {
                    doc_id: None,
                    style: Some(fx_style.clone()),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fx_commit_2",
                ClientKind::Cli,
                AppCommand::CommitLayerStylePreview { doc_id: None },
            ))
            .ok
        );
        assert_eq!(core.snapshot().history_entries.len(), hist_before + 1);
        assert_eq!(sample_comp(&core, 34, 24), preview_px);
        assert_eq!(
            core.snapshot()
                .active_document()
                .unwrap()
                .layers
                .iter()
                .find(|l| l.id == active_lid)
                .unwrap()
                .style
                .as_ref(),
            Some(&fx_style)
        );

        assert!(
            core.dispatch(Envelope::new(
                "fx_undo_2",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert_eq!(sample_comp(&core, 34, 24), [0, 0, 0, 0]);
        assert!(
            core.snapshot()
                .active_document()
                .unwrap()
                .layers
                .iter()
                .find(|l| l.id == active_lid)
                .unwrap()
                .style
                .is_none()
        );

        assert!(
            core.dispatch(Envelope::new(
                "fx_redo_2",
                ClientKind::Cli,
                AppCommand::Redo
            ))
            .ok
        );
        assert_eq!(sample_comp(&core, 34, 24), preview_px);
        assert_eq!(
            core.snapshot()
                .active_document()
                .unwrap()
                .layers
                .iter()
                .find(|l| l.id == active_lid)
                .unwrap()
                .style
                .as_ref(),
            Some(&fx_style)
        );
    }

    #[test]
    fn vector_path_editing_ops_and_undo_redo_parity() {
        use painter_protocol::{CoreBooleanPathOp, ShapeKind, VectorPathNode};

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "v_doc",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("VecOps".to_owned()),
                    width: Some(128),
                    height: Some(128),
                    dpi: None,
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );

        let vector_items = |c: &PainterCore| -> Vec<serde_json::Value> {
            c.query(AppQuery::VectorItems {
                doc_id: None,
                layer_id: None,
            })
            .unwrap()["items"]
                .as_array()
                .unwrap()
                .clone()
        };

        // Add two overlapping rectangles for Boolean Union + Undo/Redo
        assert!(
            core.dispatch(Envelope::new(
                "v_r1",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    name: Some("R1".to_owned()),
                    kind: ShapeKind::Rectangle,
                    x: 16.0,
                    y: 16.0,
                    width: 40.0,
                    height: 40.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([255, 0, 0, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "v_r2",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    name: Some("R2".to_owned()),
                    kind: ShapeKind::Rectangle,
                    x: 36.0,
                    y: 26.0,
                    width: 40.0,
                    height: 40.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([0, 0, 255, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: None,
                },
            ))
            .ok
        );
        let items_before_bool = vector_items(&core);
        assert_eq!(items_before_bool.len(), 2);
        let r1_id = items_before_bool[0]["id"].as_u64().unwrap();
        let r2_id = items_before_bool[1]["id"].as_u64().unwrap();

        assert!(
            core.dispatch(Envelope::new(
                "v_union",
                ClientKind::Cli,
                AppCommand::BooleanVectorPaths {
                    doc_id: None,
                    layer_id: None,
                    item_ids: vec![r1_id, r2_id],
                    op: CoreBooleanPathOp::Union,
                },
            ))
            .ok
        );
        let after_union = vector_items(&core);
        assert_eq!(after_union.len(), 1);
        let union_id = after_union[0]["id"].as_u64().unwrap();
        assert_ne!(union_id, r1_id);
        assert_ne!(union_id, r2_id);

        // Undo restores 2 shapes, Redo restores 1 unioned shape
        assert!(
            core.dispatch(Envelope::new("v_u1", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(vector_items(&core).len(), 2);
        assert!(
            core.dispatch(Envelope::new("v_rd1", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        assert_eq!(vector_items(&core).len(), 1);

        // Exercise Subtract, Intersect, Exclude via BooleanVectorPaths + Undo
        for (idx, op) in [
            CoreBooleanPathOp::Subtract,
            CoreBooleanPathOp::Intersect,
            CoreBooleanPathOp::Exclude,
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                core.dispatch(Envelope::new(
                    format!("v_u_pre_{idx}"),
                    ClientKind::Cli,
                    AppCommand::Undo,
                ))
                .ok
            );
            assert_eq!(vector_items(&core).len(), 2);
            assert!(
                core.dispatch(Envelope::new(
                    format!("v_bool_{idx}"),
                    ClientKind::Cli,
                    AppCommand::BooleanVectorPaths {
                        doc_id: None,
                        layer_id: None,
                        item_ids: vec![r1_id, r2_id],
                        op,
                    },
                ))
                .ok
            );
            assert!(
                !vector_items(&core).is_empty(),
                "boolean {op:?} should produce non-empty path"
            );
        }

        // Undo back to 2 rects and run Union so we have a single closed path for Offset + Cut
        assert!(
            core.dispatch(Envelope::new(
                "v_u_reunion",
                ClientKind::Cli,
                AppCommand::Undo
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "v_reunion",
                ClientKind::Cli,
                AppCommand::BooleanVectorPaths {
                    doc_id: None,
                    layer_id: None,
                    item_ids: vec![r1_id, r2_id],
                    op: CoreBooleanPathOp::Union,
                },
            ))
            .ok
        );
        assert_eq!(vector_items(&core).len(), 1);

        // OffsetVectorPath (+4 px) + Undo
        let bool_result_id = vector_items(&core)[0]["id"].as_u64().unwrap();
        assert!(
            core.dispatch(Envelope::new(
                "v_off",
                ClientKind::Cli,
                AppCommand::OffsetVectorPath {
                    doc_id: None,
                    layer_id: None,
                    item_id: bool_result_id,
                    offset_px: 4.0,
                },
            ))
            .ok
        );
        let after_offset = vector_items(&core);
        assert_eq!(after_offset.len(), 1);
        let offset_id = after_offset[0]["id"].as_u64().unwrap();
        assert_ne!(offset_id, bool_result_id);
        assert!(
            core.dispatch(Envelope::new("v_u2", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(
            vector_items(&core)[0]["id"].as_u64().unwrap(),
            bool_result_id
        );

        // Add stroked rect -> ExpandVectorStroke
        assert!(
            core.dispatch(Envelope::new(
                "v_stroked",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    name: Some("Stroked".to_owned()),
                    kind: ShapeKind::Rectangle,
                    x: 80.0,
                    y: 20.0,
                    width: 28.0,
                    height: 28.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: None,
                    stroke_rgba: Some([0, 200, 0, 255]),
                    stroke_width: Some(6.0),
                    opacity_pct: None,
                },
            ))
            .ok
        );
        let stroked_id = vector_items(&core).last().unwrap()["id"].as_u64().unwrap();
        assert!(
            core.dispatch(Envelope::new(
                "v_exp",
                ClientKind::Cli,
                AppCommand::ExpandVectorStroke {
                    doc_id: None,
                    layer_id: None,
                    item_id: stroked_id,
                },
            ))
            .ok
        );
        let after_expand = vector_items(&core);
        assert!(after_expand.len() >= 2);
        let expanded_item = after_expand.last().unwrap();
        assert!(expanded_item["fill"].is_array());
        assert!(expanded_item["stroke"].is_null());

        // CutVectorPath on closed bool_result_id opens it (`closed == false`)
        assert!(
            core.dispatch(Envelope::new(
                "v_cut_closed",
                ClientKind::Cli,
                AppCommand::CutVectorPath {
                    doc_id: None,
                    layer_id: None,
                    item_id: bool_result_id,
                    node_idx: 0,
                },
            ))
            .ok
        );
        let after_cut_closed = vector_items(&core);
        assert_eq!(after_cut_closed[0]["closed"].as_bool(), Some(false));

        // Add two open paths -> JoinVectorPaths -> CutVectorPath on open path splits into 2
        let open_node = |x: f32, y: f32| VectorPathNode {
            pos: [x, y],
            handle_in: None,
            handle_out: None,
            smooth: false,
        };
        assert!(
            core.dispatch(Envelope::new(
                "v_o1",
                ClientKind::Cli,
                AppCommand::AddVectorPath {
                    layer_id: None,
                    name: Some("OpenA".to_owned()),
                    nodes: vec![open_node(10.0, 90.0), open_node(30.0, 90.0)],
                    closed: false,
                    fill_rgba: None,
                    fill_gradient: None,
                    stroke_rgba: Some([255, 255, 0, 255]),
                    stroke_width: 2.0,
                    opacity_pct: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "v_o2",
                ClientKind::Cli,
                AppCommand::AddVectorPath {
                    layer_id: None,
                    name: Some("OpenB".to_owned()),
                    nodes: vec![open_node(34.0, 90.0), open_node(60.0, 90.0)],
                    closed: false,
                    fill_rgba: None,
                    fill_gradient: None,
                    stroke_rgba: Some([255, 255, 0, 255]),
                    stroke_width: 2.0,
                    opacity_pct: None,
                },
            ))
            .ok
        );
        let items_pre_join = vector_items(&core);
        let count_pre_join = items_pre_join.len();
        let oa_id = items_pre_join[count_pre_join - 2]["id"].as_u64().unwrap();
        let ob_id = items_pre_join[count_pre_join - 1]["id"].as_u64().unwrap();
        assert!(
            core.dispatch(Envelope::new(
                "v_join",
                ClientKind::Cli,
                AppCommand::JoinVectorPaths {
                    doc_id: None,
                    layer_id: None,
                    item_ids: vec![oa_id, ob_id],
                },
            ))
            .ok
        );
        let items_post_join = vector_items(&core);
        assert_eq!(items_post_join.len(), count_pre_join - 1);
        let joined_item = items_post_join.last().unwrap();
        let joined_id = joined_item["id"].as_u64().unwrap();
        assert_eq!(joined_item["nodes"].as_array().unwrap().len(), 4);

        // Cut open joined path at interior node 1 -> splits into 2 open paths
        assert!(
            core.dispatch(Envelope::new(
                "v_cut_open",
                ClientKind::Cli,
                AppCommand::CutVectorPath {
                    doc_id: None,
                    layer_id: None,
                    item_id: joined_id,
                    node_idx: 1,
                },
            ))
            .ok
        );
        let items_post_cut = vector_items(&core);
        assert_eq!(items_post_cut.len(), count_pre_join);

        // Undo splits back into joined path, Redo splits again
        assert!(
            core.dispatch(Envelope::new("v_u3", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(vector_items(&core).len(), count_pre_join - 1);
        assert!(
            core.dispatch(Envelope::new("v_rd3", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        assert_eq!(vector_items(&core).len(), count_pre_join);
    }

    #[test]
    fn core_render_snapshot_and_composite_doc_region_rgba_match_full_composite() {
        use painter_protocol::{BlendMode, DropShadowStyle, LayerStyleConfig, ToolId};

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "rs_doc",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("SnapshotBridge".to_owned()),
                    width: Some(64),
                    height: Some(48),
                    dpi: None,
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([12, 34, 56, 255]),
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );

        let doc = core.snapshot().active_document().unwrap().clone();
        let snap0 = core.render_snapshot(None).expect("active render_snapshot");
        assert_eq!(snap0.doc_id, doc.id);
        assert_eq!(snap0.width, 64);
        assert_eq!(snap0.height, 48);
        assert_eq!(snap0.background_rgba, [12, 34, 56, 255]);
        assert!(!snap0.has_live_layer_effects);
        assert!(snap0.is_plain_stack);
        assert!(snap0.layer_revisions.contains_key(&doc.active_layer_id));

        // Tool-only change must NOT alter pixel_revision
        assert!(
            core.dispatch(Envelope::new(
                "rs_tool",
                ClientKind::Cli,
                AppCommand::SelectTool {
                    tool: ToolId::Brush,
                },
            ))
            .ok
        );
        let snap_after_tool = core.render_snapshot(Some(doc.id)).unwrap();
        assert_eq!(snap_after_tool.pixel_revision, snap0.pixel_revision);

        // Brush stroke mutates layer -> bumps layer_revisions & pixel_revision
        assert!(
            core.dispatch(Envelope::new(
                "rs_brush",
                ClientKind::Cli,
                AppCommand::SetBrushOptions {
                    size: Some(6),
                    hardness: Some(100),
                    opacity: Some(100),
                    flow: Some(100),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "rs_fg",
                ClientKind::Cli,
                AppCommand::SetForegroundColor { rgb: [220, 40, 80] },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "rs_stroke",
                ClientKind::Cli,
                AppCommand::StrokeBrushPath {
                    layer_id: None,
                    points: vec![[20.0, 20.0], [32.0, 24.0]],
                    eraser: false,
                },
            ))
            .ok
        );
        let snap1 = core.render_snapshot(None).unwrap();
        assert_ne!(snap1.pixel_revision, snap0.pixel_revision);
        assert!(
            snap1.layer_revisions[&doc.active_layer_id]
                > snap0.layer_revisions[&doc.active_layer_id]
        );

        // Verify composite_doc_region_rgba matches full composite slice byte-for-byte
        let doc_after_stroke = core.snapshot().active_document().unwrap().clone();
        let full = core
            .runtime
            .composite_document_rgba(&doc_after_stroke, true);
        let region = core
            .composite_doc_region_rgba(None, 12, 10, 28, 22)
            .expect("region");
        assert_eq!(region.len(), 28 * 22 * 4);
        for row in 0..22usize {
            let full_off = ((10 + row) * 64 + 12) * 4;
            let reg_off = row * 28 * 4;
            assert_eq!(
                &region[reg_off..reg_off + 28 * 4],
                &full[full_off..full_off + 28 * 4]
            );
        }

        // Adding a live layer style flips is_plain_stack -> false and has_live_layer_effects -> true
        assert!(
            core.dispatch(Envelope::new(
                "rs_fx",
                ClientKind::Cli,
                AppCommand::SetLayerStyle {
                    id: doc.active_layer_id,
                    style: Some(LayerStyleConfig {
                        drop_shadow: DropShadowStyle {
                            enabled: true,
                            color: [0, 0, 0],
                            opacity_pct: 80,
                            angle_deg: 135,
                            distance_px: 4,
                            size_px: 3,
                            blend_mode: BlendMode::Normal,
                        },
                        ..LayerStyleConfig::default()
                    }),
                    opacity_pct: None,
                    fill_pct: None,
                    blend_mode: None,
                },
            ))
            .ok
        );
        let snap_fx = core.render_snapshot(None).unwrap();
        assert!(snap_fx.has_live_layer_effects);
        assert!(!snap_fx.is_plain_stack);
        assert_ne!(snap_fx.pixel_revision, snap1.pixel_revision);

        let doc_fx = core.snapshot().active_document().unwrap().clone();
        let full_fx = core.runtime.composite_document_rgba(&doc_fx, true);
        let region_fx = core
            .composite_doc_region_rgba(Some(doc.id), 10, 8, 36, 30)
            .unwrap();
        assert_eq!(region_fx.len(), 36 * 30 * 4);
        for row in 0..30usize {
            let full_off = ((8 + row) * 64 + 10) * 4;
            let reg_off = row * 36 * 4;
            assert_eq!(
                &region_fx[reg_off..reg_off + 36 * 4],
                &full_fx[full_off..full_off + 36 * 4]
            );
        }

        // Edge cases: nonexistent doc_id -> None; zero-size or OOB region -> empty Vec
        assert!(core.render_snapshot(Some(999_999)).is_none());
        assert!(
            core.composite_doc_region_rgba(Some(999_999), 0, 0, 8, 8)
                .is_none()
        );
        assert!(
            core.composite_doc_region_rgba(None, 0, 0, 0, 10)
                .unwrap()
                .is_empty()
        );
        assert!(
            core.composite_doc_region_rgba(None, 200, 0, 10, 10)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn edit_fill_foreground_pattern_clear_preserve_alpha_and_undo_redo() {
        use painter_protocol::{BlendMode, CoreEditFillKind};

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("EditFillTest".into()),
                    width: Some(16),
                    height: Some(16),
                    dpi: None,
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fg",
                ClientKind::Cli,
                AppCommand::SetForegroundColor { rgb: [200, 40, 20] },
            ))
            .ok
        );
        // Select a 6x6 region [2..8, 2..8] and EditFill with Foreground
        assert!(
            core.dispatch(Envelope::new(
                "sel",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 2.0,
                    y: 2.0,
                    width: 6.0,
                    height: 6.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "ef_fg",
                ClientKind::Cli,
                AppCommand::EditFill {
                    doc_id: None,
                    layer_id: None,
                    kind: CoreEditFillKind::Foreground,
                    color: None,
                    pattern_index: None,
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        let px_in = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 4,
                y: 4,
                merged: false,
            })
            .unwrap();
        assert_eq!(px_in["rgba"], serde_json::json!([200, 40, 20, 255]));
        let px_out = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 0,
                y: 0,
                merged: false,
            })
            .unwrap();
        assert_eq!(px_out["rgba"], serde_json::json!([0, 0, 0, 0]));

        // EditFill Color with preserve_transparency=true over full canvas should only recolor painted pixels
        assert!(
            core.dispatch(Envelope::new(
                "desel",
                ClientKind::Cli,
                AppCommand::ClearSelection,
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "ef_col",
                ClientKind::Cli,
                AppCommand::EditFill {
                    doc_id: None,
                    layer_id: None,
                    kind: CoreEditFillKind::Color,
                    color: Some([10, 200, 30, 255]),
                    pattern_index: None,
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                    preserve_transparency: true,
                },
            ))
            .ok
        );
        let px_recolor = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 4,
                y: 4,
                merged: false,
            })
            .unwrap();
        assert_eq!(px_recolor["rgba"], serde_json::json!([10, 200, 30, 255]));
        let px_still_empty = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 0,
                y: 0,
                merged: false,
            })
            .unwrap();
        assert_eq!(px_still_empty["rgba"], serde_json::json!([0, 0, 0, 0]));

        // Pattern fill on (10..16, 10..16) + Clear + Undo/Redo
        assert!(
            core.dispatch(Envelope::new(
                "sel2",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 10.0,
                    y: 10.0,
                    width: 6.0,
                    height: 6.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "ef_pat",
                ClientKind::Cli,
                AppCommand::EditFill {
                    doc_id: None,
                    layer_id: None,
                    kind: CoreEditFillKind::Pattern,
                    color: None,
                    pattern_index: Some(0),
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        let px_pat = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 12,
                y: 12,
                merged: false,
            })
            .unwrap();
        assert!(px_pat["rgba"][3].as_u64().unwrap() > 0);

        assert!(
            core.dispatch(Envelope::new(
                "ef_clear",
                ClientKind::Cli,
                AppCommand::EditFill {
                    doc_id: None,
                    layer_id: None,
                    kind: CoreEditFillKind::Clear,
                    color: None,
                    pattern_index: None,
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        let px_cleared = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 12,
                y: 12,
                merged: false,
            })
            .unwrap();
        assert_eq!(px_cleared["rgba"], serde_json::json!([0, 0, 0, 0]));

        assert!(
            core.dispatch(Envelope::new("u1", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let px_undo = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 12,
                y: 12,
                merged: false,
            })
            .unwrap();
        assert_eq!(px_undo["rgba"], px_pat["rgba"]);

        assert!(
            core.dispatch(Envelope::new("r1", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        let px_redo = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 12,
                y: 12,
                merged: false,
            })
            .unwrap();
        assert_eq!(px_redo["rgba"], serde_json::json!([0, 0, 0, 0]));
    }

    #[test]
    fn stroke_selection_inside_center_outside_and_undo_redo() {
        use painter_protocol::{BlendMode, CoreStrokePosition};

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("StrokeSelTest".into()),
                    width: Some(32),
                    height: Some(32),
                    dpi: None,
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: None,
                },
            ))
            .ok
        );
        // Without a selection, StrokeSelection fails cleanly
        let no_sel_resp = core.dispatch(Envelope::new(
            "ss_err",
            ClientKind::Cli,
            AppCommand::StrokeSelection {
                doc_id: None,
                layer_id: None,
                width_px: 2.0,
                color: [255, 0, 0, 255],
                position: CoreStrokePosition::Inside,
                opacity_pct: 100.0,
                blend_mode: BlendMode::Normal,
            },
        ));
        assert!(!no_sel_resp.ok);

        // Select [8..24, 8..24] and stroke Inside with width=2
        assert!(
            core.dispatch(Envelope::new(
                "sel",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 8.0,
                    y: 8.0,
                    width: 16.0,
                    height: 16.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "ss_in",
                ClientKind::Cli,
                AppCommand::StrokeSelection {
                    doc_id: None,
                    layer_id: None,
                    width_px: 2.0,
                    color: [255, 20, 40, 255],
                    position: CoreStrokePosition::Inside,
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                },
            ))
            .ok
        );
        // Inside boundary (8, 8) should be painted; interior center (16, 16) and exterior (6, 8) stay empty
        let on_edge = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 8,
                y: 8,
                merged: false,
            })
            .unwrap();
        assert!(on_edge["rgba"][3].as_u64().unwrap() > 200);
        assert_eq!(on_edge["rgba"][0], 255);
        let center = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 16,
                y: 16,
                merged: false,
            })
            .unwrap();
        assert_eq!(center["rgba"], serde_json::json!([0, 0, 0, 0]));
        let outside = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 6,
                y: 8,
                merged: false,
            })
            .unwrap();
        assert_eq!(outside["rgba"], serde_json::json!([0, 0, 0, 0]));

        // Undo restores empty pixel at (8, 8), Redo restores stroke
        assert!(
            core.dispatch(Envelope::new("u", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let after_undo = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 8,
                y: 8,
                merged: false,
            })
            .unwrap();
        assert_eq!(after_undo["rgba"], serde_json::json!([0, 0, 0, 0]));
        assert!(
            core.dispatch(Envelope::new("r", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        let after_redo = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 8,
                y: 8,
                merged: false,
            })
            .unwrap();
        assert_eq!(after_redo["rgba"], on_edge["rgba"]);
    }

    #[test]
    fn transform_each_raster_and_vector_with_copy_and_undo_redo() {
        use painter_protocol::{BlendMode, CoreEditFillKind, ShapeKind};

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("TransformEachTest".into()),
                    width: Some(64),
                    height: Some(64),
                    dpi: None,
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: None,
                },
            ))
            .ok
        );
        // 1. Paint 8x8 square at [4..12, 4..12], deselect, then TransformEach move_x=20, copy=false
        assert!(
            core.dispatch(Envelope::new(
                "sel",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 4.0,
                    y: 4.0,
                    width: 8.0,
                    height: 8.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill",
                ClientKind::Cli,
                AppCommand::EditFill {
                    doc_id: None,
                    layer_id: None,
                    kind: CoreEditFillKind::Color,
                    color: Some([30, 120, 240, 255]),
                    pattern_index: None,
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "desel",
                ClientKind::Cli,
                AppCommand::ClearSelection
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "te_raster",
                ClientKind::Cli,
                AppCommand::TransformEach {
                    doc_id: None,
                    layer_id: None,
                    scale_x_pct: 100.0,
                    scale_y_pct: 100.0,
                    rotate_deg: 0.0,
                    move_x: 20.0,
                    move_y: 0.0,
                    reflect_h: false,
                    reflect_v: false,
                    copy: false,
                },
            ))
            .ok
        );
        let orig_spot = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 8,
                y: 8,
                merged: false,
            })
            .unwrap();
        assert_eq!(orig_spot["rgba"], serde_json::json!([0, 0, 0, 0]));
        let moved_spot = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 28,
                y: 8,
                merged: false,
            })
            .unwrap();
        assert_eq!(moved_spot["rgba"], serde_json::json!([30, 120, 240, 255]));

        // Undo restores original spot
        assert!(
            core.dispatch(Envelope::new("u1", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let restored = core
            .query(AppQuery::SamplePixel {
                doc_id: None,
                x: 8,
                y: 8,
                merged: false,
            })
            .unwrap();
        assert_eq!(restored["rgba"], serde_json::json!([30, 120, 240, 255]));

        // 2. Vector layer: Add rectangle at (10, 10, 10x10), TransformEach with copy=true and move_x=20
        assert!(
            core.dispatch(Envelope::new(
                "vshape",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    name: Some("Box".into()),
                    kind: ShapeKind::Rectangle,
                    x: 10.0,
                    y: 10.0,
                    width: 10.0,
                    height: 10.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([255, 0, 0, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: Some(100),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "te_vec",
                ClientKind::Cli,
                AppCommand::TransformEach {
                    doc_id: None,
                    layer_id: None,
                    scale_x_pct: 100.0,
                    scale_y_pct: 100.0,
                    rotate_deg: 0.0,
                    move_x: 20.0,
                    move_y: 0.0,
                    reflect_h: false,
                    reflect_v: false,
                    copy: true,
                },
            ))
            .ok
        );
        let items = core
            .query(AppQuery::VectorItems {
                doc_id: None,
                layer_id: None,
            })
            .unwrap();
        assert_eq!(items["count"], 2);
        let vec_lid = items["layer_id"].as_u64().unwrap();
        let clone_bounds = core.runtime.vector_layers[&vec_lid][1].bounds().unwrap();
        assert!((clone_bounds[0] - 30.0).abs() < 1e-3);

        // Undo removes cloned vector item
        assert!(
            core.dispatch(Envelope::new("u2", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let items_undo = core
            .query(AppQuery::VectorItems {
                doc_id: None,
                layer_id: None,
            })
            .unwrap();
        assert_eq!(items_undo["count"], 1);
    }

    #[test]
    fn align_and_distribute_layers_mixed_raster_vector_and_undo_redo() {
        use painter_protocol::{
            BlendMode, CoreAlignEdge, CoreDistributeMode, CoreEditFillKind, ShapeKind,
        };

        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("AlignDistTest".into()),
                    width: Some(200),
                    height: Some(100),
                    dpi: None,
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: None,
                },
            ))
            .ok
        );
        let doc = core.snapshot().active_document().unwrap().clone();
        let layer_a = doc.active_layer_id; // Paint layer A: 20x20 at x=[0..20]
        assert!(
            core.dispatch(Envelope::new(
                "sel_a",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 0.0,
                    y: 10.0,
                    width: 20.0,
                    height: 20.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill_a",
                ClientKind::Cli,
                AppCommand::EditFill {
                    doc_id: None,
                    layer_id: Some(layer_a),
                    kind: CoreEditFillKind::Color,
                    color: Some([255, 0, 0, 255]),
                    pattern_index: None,
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                    preserve_transparency: false,
                },
            ))
            .ok
        );

        // Paint layer B: 20x20 at x=[25..45]
        assert!(
            core.dispatch(Envelope::new(
                "add_b",
                ClientKind::Cli,
                AppCommand::AddLayer {
                    name: Some("B".into()),
                },
            ))
            .ok
        );
        let layer_b = core.snapshot().active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "sel_b",
                ClientKind::Cli,
                AppCommand::SelectRect {
                    x: 25.0,
                    y: 10.0,
                    width: 20.0,
                    height: 20.0,
                    op: None,
                    feather_px: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "fill_b",
                ClientKind::Cli,
                AppCommand::EditFill {
                    doc_id: None,
                    layer_id: Some(layer_b),
                    kind: CoreEditFillKind::Color,
                    color: Some([0, 255, 0, 255]),
                    pattern_index: None,
                    opacity_pct: 100.0,
                    blend_mode: BlendMode::Normal,
                    preserve_transparency: false,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "desel",
                ClientKind::Cli,
                AppCommand::ClearSelection
            ))
            .ok
        );

        // Vector layer C: 20x20 at x=[100..120]
        assert!(
            core.dispatch(Envelope::new(
                "vec_c",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    name: Some("C".into()),
                    kind: ShapeKind::Rectangle,
                    x: 100.0,
                    y: 40.0,
                    width: 20.0,
                    height: 20.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([0, 0, 255, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: Some(100),
                },
            ))
            .ok
        );
        let layer_c = core.snapshot().active_document().unwrap().active_layer_id;

        // Distribute SpacingH across [A, B, C]: span=120, sum_w=60, gap=30 -> B moves from [25..45] to [50..70] (dx=+25)
        assert!(
            core.dispatch(Envelope::new(
                "dist",
                ClientKind::Cli,
                AppCommand::DistributeLayers {
                    doc_id: None,
                    layer_ids: vec![layer_a, layer_b, layer_c],
                    mode: CoreDistributeMode::SpacingH,
                    align_to_canvas: false,
                },
            ))
            .ok
        );
        let b_surf = core.render_store().snapshot().layer_surfaces[&layer_b].clone();
        assert_eq!(b_surf.tight_bounds(), Some((50, 10, 70, 30)));

        // Align all 3 layers to Top of canvas (y=0)
        assert!(
            core.dispatch(Envelope::new(
                "align_top",
                ClientKind::Cli,
                AppCommand::AlignLayers {
                    doc_id: None,
                    layer_ids: vec![layer_a, layer_b, layer_c],
                    edge: CoreAlignEdge::Top,
                    align_to_canvas: true,
                },
            ))
            .ok
        );
        let b_surf2 = core.render_store().snapshot().layer_surfaces[&layer_b].clone();
        assert_eq!(b_surf2.tight_bounds(), Some((50, 0, 70, 20)));
        let c_bounds = core.runtime.vector_layers[&layer_c][0].bounds().unwrap();
        assert!((c_bounds[1] - 0.0).abs() < 1e-3);

        // Undo Align -> Undo Distribute restores exact original bounds
        assert!(
            core.dispatch(Envelope::new("u1", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let c_bounds_u1 = core.runtime.vector_layers[&layer_c][0].bounds().unwrap();
        assert!((c_bounds_u1[1] - 40.0).abs() < 1e-3);
        assert!(
            core.dispatch(Envelope::new("u2", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let b_surf_u2 = core.render_store().snapshot().layer_surfaces[&layer_b].clone();
        assert_eq!(b_surf_u2.tight_bounds(), Some((25, 10, 45, 30)));

        // Redo Distribute
        assert!(
            core.dispatch(Envelope::new("r1", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        let b_surf_r1 = core.render_store().snapshot().layer_surfaces[&layer_b].clone();
        assert_eq!(b_surf_r1.tight_bounds(), Some((50, 10, 70, 30)));
    }

    #[test]
    fn headless_vector_text_add_update_rasterize_undo_redo() {
        use painter_protocol::CoreTextAlign;
        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new_doc",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    title: Some("TextTest".into()),
                    width: Some(240),
                    height: Some(120),
                    dpi: Some(72),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    add_empty_layer: None,
                },
            ))
            .ok
        );

        // Add Vector Text Object (auto-creates a Vector layer)
        assert!(
            core.dispatch(Envelope::new(
                "add_txt",
                ClientKind::Cli,
                AppCommand::AddVectorText {
                    doc_id: None,
                    layer_id: None,
                    content: "Xin chào".into(),
                    font_key: "noto_sans".into(),
                    font_size: 36.0,
                    bold: false,
                    italic: false,
                    align: CoreTextAlign::Left,
                    line_height: Some(1.25),
                    x: 16.0,
                    y: 20.0,
                    rotation_deg: None,
                    fill: Some([255, 0, 0, 255]),
                    stroke: None,
                    stroke_width: None,
                },
            ))
            .ok
        );

        let doc = core.snapshot().active_document().unwrap().clone();
        let vec_lid = doc.active_layer_id;
        assert_eq!(
            doc.layers.iter().find(|l| l.id == vec_lid).unwrap().kind,
            LayerNodeKind::Vector
        );
        let items_v1 = core.runtime.vector_layers[&vec_lid].clone();
        assert_eq!(items_v1.len(), 1);
        let item_id = items_v1[0].id;
        assert_eq!(items_v1[0].text.as_ref().unwrap().content, "Xin chào");
        assert!(items_v1[0].text.as_ref().unwrap().layout_size[0] > 20.0);

        let comp_v1 = core.runtime.composite_document_rgba(&doc, false);
        let red_pixels_v1 = comp_v1
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 32 && px[0] > 180 && px[1] < 40)
            .count();
        assert!(
            red_pixels_v1 > 40,
            "expected rendered red glyphs, got {red_pixels_v1}"
        );

        // Update Vector Text Object (change content, font, bold, color, position)
        assert!(
            core.dispatch(Envelope::new(
                "upd_txt",
                ClientKind::Cli,
                AppCommand::UpdateVectorText {
                    doc_id: None,
                    layer_id: Some(vec_lid),
                    item_id,
                    content: Some("PHOTON".into()),
                    font_key: Some("roboto_condensed".into()),
                    font_size: Some(42.0),
                    bold: Some(true),
                    italic: Some(true),
                    align: Some(CoreTextAlign::Center),
                    x: Some(24.0),
                    y: Some(28.0),
                    rotation_deg: Some(10.0),
                    fill: Some([0, 200, 80, 255]),
                    stroke: Some(Some([0, 0, 255, 255])),
                    stroke_width: Some(2.0),
                },
            ))
            .ok
        );
        let items_v2 = core.runtime.vector_layers[&vec_lid].clone();
        let t2 = items_v2[0].text.as_ref().unwrap();
        assert_eq!(t2.content, "PHOTON");
        assert_eq!(t2.font_key, "roboto_condensed");
        assert!(t2.bold && t2.italic);
        assert_eq!(t2.align, crate::engine::VectorTextAlign::Center);

        let doc_v2 = core.snapshot().active_document().unwrap().clone();
        let comp_v2 = core.runtime.composite_document_rgba(&doc_v2, false);
        let green_pixels_v2 = comp_v2
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 32 && px[1] > 140)
            .count();
        assert!(
            green_pixels_v2 > 40,
            "expected updated green glyphs, got {green_pixels_v2}"
        );

        // Rasterize Vector Text Layer -> Paint layer
        assert!(
            core.dispatch(Envelope::new(
                "rast_txt",
                ClientKind::Cli,
                AppCommand::RasterizeTextLayer {
                    doc_id: None,
                    layer_id: Some(vec_lid),
                },
            ))
            .ok
        );
        let doc_rast = core.snapshot().active_document().unwrap().clone();
        assert_eq!(
            doc_rast
                .layers
                .iter()
                .find(|l| l.id == vec_lid)
                .unwrap()
                .kind,
            LayerNodeKind::Paint
        );
        assert!(!core.runtime.vector_layers.contains_key(&vec_lid));
        let comp_rast = core.runtime.composite_document_rgba(&doc_rast, false);
        assert_eq!(comp_rast, comp_v2);

        // Undo RasterizeTextLayer -> restores Vector layer + Text item
        assert!(
            core.dispatch(Envelope::new("u1", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        let doc_u1 = core.snapshot().active_document().unwrap().clone();
        assert_eq!(
            doc_u1.layers.iter().find(|l| l.id == vec_lid).unwrap().kind,
            LayerNodeKind::Vector
        );
        assert_eq!(
            core.runtime.vector_layers[&vec_lid][0]
                .text
                .as_ref()
                .unwrap()
                .content,
            "PHOTON"
        );

        // Undo UpdateVectorText -> restores "Xin chào" and red fill
        assert!(
            core.dispatch(Envelope::new("u2", ClientKind::Cli, AppCommand::Undo))
                .ok
        );
        assert_eq!(
            core.runtime.vector_layers[&vec_lid][0]
                .text
                .as_ref()
                .unwrap()
                .content,
            "Xin chào"
        );
        let doc_u2 = core.snapshot().active_document().unwrap().clone();
        assert_eq!(
            core.runtime.composite_document_rgba(&doc_u2, false),
            comp_v1
        );

        // Redo UpdateVectorText -> Redo RasterizeTextLayer
        assert!(
            core.dispatch(Envelope::new("r1", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        assert_eq!(
            core.runtime.vector_layers[&vec_lid][0]
                .text
                .as_ref()
                .unwrap()
                .content,
            "PHOTON"
        );
        assert!(
            core.dispatch(Envelope::new("r2", ClientKind::Cli, AppCommand::Redo))
                .ok
        );
        let doc_r2 = core.snapshot().active_document().unwrap().clone();
        assert_eq!(
            doc_r2.layers.iter().find(|l| l.id == vec_lid).unwrap().kind,
            LayerNodeKind::Paint
        );
        assert_eq!(
            core.runtime.composite_document_rgba(&doc_r2, false),
            comp_v2
        );
    }

    #[test]
    fn layer_thumbnail_query_and_aspect_downsample_cover_all_kinds() {
        let mut core = PainterCore::default();
        assert!(
            core.dispatch(Envelope::new(
                "new-doc",
                ClientKind::Cli,
                AppCommand::NewDocument {
                    width: Some(120),
                    height: Some(60),
                    title: Some("ThumbTest".to_owned()),
                    background_mode: Some(BackgroundMode::AsCanvasColor),
                    background_rgba: Some([0, 0, 0, 0]),
                    unit: None,
                    bit_depth: None,
                    color_model: None,
                    color_profile: None,
                    dpi: None,
                    add_empty_layer: Some(true),
                },
            ))
            .ok
        );
        let doc_id = core.snapshot().active_doc_id.unwrap();
        let paint_lid = core.snapshot().active_document().unwrap().active_layer_id;

        // Paint layer: draw a red brush stroke
        assert!(
            core.dispatch(Envelope::new(
                "fg",
                ClientKind::Cli,
                AppCommand::SetForegroundColor { rgb: [220, 40, 30] },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "brush",
                ClientKind::Cli,
                AppCommand::SetBrushOptions {
                    size: Some(20),
                    hardness: None,
                    opacity: None,
                    flow: None,
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "stroke",
                ClientKind::Cli,
                AppCommand::StrokeBrushPath {
                    layer_id: Some(paint_lid),
                    points: vec![[10.0, 30.0], [110.0, 30.0]],
                    eraser: false,
                },
            ))
            .ok
        );

        let paint_thumb = core
            .query(AppQuery::LayerThumbnail {
                doc_id: Some(doc_id),
                layer_id: paint_lid,
                size: 40,
            })
            .expect("paint thumbnail");
        assert_eq!(paint_thumb["width"].as_u64(), Some(40));
        assert_eq!(paint_thumb["height"].as_u64(), Some(20));
        assert!(paint_thumb["non_transparent_pixels"].as_u64().unwrap() > 0);
        assert!(
            !paint_thumb["png_base64"]
                .as_str()
                .unwrap_or_default()
                .is_empty()
        );

        // Fill layer thumbnail (2:1 aspect preserved)
        assert!(
            core.dispatch(Envelope::new(
                "fill-layer",
                ClientKind::Cli,
                AppCommand::AddLayerOfKind {
                    name: Some("BlueFill".to_owned()),
                    kind: LayerNodeKind::Fill,
                    parent_id: None,
                },
            ))
            .ok
        );
        let fill_lid = core.snapshot().active_document().unwrap().active_layer_id;
        let fill_thumb = core
            .query(AppQuery::LayerThumbnail {
                doc_id: Some(doc_id),
                layer_id: fill_lid,
                size: 32,
            })
            .expect("fill thumbnail");
        assert_eq!(fill_thumb["width"].as_u64(), Some(32));
        assert_eq!(fill_thumb["height"].as_u64(), Some(16));
        assert_eq!(fill_thumb["non_transparent_pixels"].as_u64(), Some(32 * 16));

        // Group layer thumbnail compositing child layers
        assert!(
            core.dispatch(Envelope::new(
                "grp-layer",
                ClientKind::Cli,
                AppCommand::AddLayerOfKind {
                    name: Some("MyGroup".to_owned()),
                    kind: LayerNodeKind::Group,
                    parent_id: None,
                },
            ))
            .ok
        );
        let grp_lid = core.snapshot().active_document().unwrap().active_layer_id;
        assert!(
            core.dispatch(Envelope::new(
                "vec-in-grp",
                ClientKind::Cli,
                AppCommand::AddLayerOfKind {
                    name: Some("ShapeChild".to_owned()),
                    kind: LayerNodeKind::Vector,
                    parent_id: Some(grp_lid),
                },
            ))
            .ok
        );
        assert!(
            core.dispatch(Envelope::new(
                "rect",
                ClientKind::Cli,
                AppCommand::AddVectorShape {
                    layer_id: None,
                    name: None,
                    kind: painter_protocol::ShapeKind::Rectangle,
                    x: 20.0,
                    y: 10.0,
                    width: 80.0,
                    height: 40.0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: Some([30, 180, 90, 255]),
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: None,
                },
            ))
            .ok
        );
        let grp_thumb = core
            .query(AppQuery::LayerThumbnail {
                doc_id: Some(doc_id),
                layer_id: grp_lid,
                size: 48,
            })
            .expect("group thumbnail");
        assert_eq!(grp_thumb["width"].as_u64(), Some(48));
        assert_eq!(grp_thumb["height"].as_u64(), Some(24));
        assert!(grp_thumb["non_transparent_pixels"].as_u64().unwrap() > 100);
    }
}
