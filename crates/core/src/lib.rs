pub mod engine;

use fw_protocol::{CommandResponse, Envelope, ProtocolError};
use fw_runtime::AppCore;
use painter_protocol::{
    AppCommand, AppEvent, AppQuery, AppState, BackgroundMode, BitDepth, ColorModel, ColorProfile,
    DocumentTab, LayerItem, LayerNodeKind, MeasurementUnit, PreferencesState, protocol_schema_json,
    sanitized_document_name,
};

pub struct PainterCore {
    state: AppState,
    next_doc_id: u64,
    next_layer_id: u64,
}

impl Default for PainterCore {
    fn default() -> Self {
        Self {
            state: AppState::default(),
            next_doc_id: 2,
            next_layer_id: 3,
        }
    }
}

impl PainterCore {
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
                self.state.documents.push(doc);
                self.state.active_doc_id = Some(id);
                self.push_history(format!(
                    "New Document: {title} ({w}×{h} {}/{})",
                    model.short_label(),
                    depth.short_label()
                ));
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
                self.state.documents.push(doc);
                self.state.active_doc_id = Some(id);
                self.push_history(format!("Open: {title} ({width}×{height})"));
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
                let w = width.clamp(1, 16_384);
                let h = height.clamp(1, 16_384);
                if let Some(doc) = self.state.active_document_mut() {
                    doc.width = w;
                    doc.height = h;
                    if let Some(bg) = background_rgba {
                        doc.background_rgba = bg;
                    }
                    doc.dirty = true;
                    self.push_history(format!("Resize Document ({w}×{h})"));
                }
            }
            AppCommand::CloneBackgroundToLayer => {
                let next_lid = self.next_layer_id;
                let mut created_name: Option<String> = None;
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
                    created_name = Some(name);
                }
                if let Some(name) = created_name {
                    self.next_layer_id += 1;
                    self.push_history(format!("Clone Background -> {name}"));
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
                    self.state.documents.remove(idx);
                    if self.state.active_doc_id == Some(id) {
                        self.state.active_doc_id = self
                            .state
                            .documents
                            .get(idx.saturating_sub(1))
                            .or_else(|| self.state.documents.first())
                            .map(|d| d.id);
                    }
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
                    self.push_history(format!("Add Layer: {layer_name}"));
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
                    self.push_history(format!("Add {kind:?}: {layer_name}"));
                }
            }
            AppCommand::DuplicateLayer { id } => {
                let new_id = self.next_layer_id;
                let mut dup_name: Option<String> = None;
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
                    if let Some(root) = clones
                        .iter_mut()
                        .find(|layer| layer.id == replacements[&id])
                    {
                        root.name = unique_layer_name(&doc.layers, &format!("{} Copy", root.name));
                        dup_name = Some(root.name.clone());
                    }
                    doc.layers.splice(pos..pos, clones);
                    doc.active_layer_id = replacements[&id];
                    doc.selected_layer_ids.clear();
                    doc.dirty = true;
                    self.next_layer_id += ids.len() as u64;
                }
                if let Some(name) = dup_name {
                    self.push_history(format!("Duplicate Layer: {name}"));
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
                // Metadata-only merge: no rasterized content travels through this protocol
                // command, so only accept it when the source is a plain Paint layer with no
                // masks, effects, children or lock. The GUI composites pixel-exact merges
                // client-side through `replace_layers`; this path is only for headless clients
                // operating on the paintable model.
                let mut merged: Option<(String, String)> = None;
                if let Some(doc) = self.state.active_document_mut()
                    && let Some(pos) = doc.layers.iter().position(|l| l.id == id)
                {
                    let source = &doc.layers[pos];
                    let parent = source.parent_id;
                    let is_plain_paint = source.kind == LayerNodeKind::Paint
                        && !source.kind.is_mask()
                        && source.mask_effect.is_none()
                        && !source.has_mask
                        && !source.locked
                        && !doc
                            .layers
                            .iter()
                            .any(|layer| layer.parent_id == Some(source.id));
                    if is_plain_paint
                        && let Some(below_pos) = ((pos + 1)..doc.layers.len()).find(|&idx| {
                            let below = &doc.layers[idx];
                            below.parent_id == parent && !below.kind.is_mask() && !below.locked
                        })
                    {
                        let below_id = doc.layers[below_pos].id;
                        let below_name = doc.layers[below_pos].name.clone();
                        let source_name = source.name.clone();
                        doc.layers.remove(pos);
                        doc.active_layer_id = below_id;
                        doc.selected_layer_ids.clear();
                        doc.dirty = true;
                        merged = Some((source_name, below_name));
                    }
                }
                if let Some((source_name, target_name)) = merged {
                    self.push_history(format!("Merge Down: {source_name} into {target_name}"));
                }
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
                    self.push_history(format!("Delete Layer: {name}"));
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
            // The GUI decodes files and creates the document; acknowledging here keeps the
            // forwarded request idempotent and visible in the journal.
            AppCommand::OpenExternalFile { .. } => {}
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
}
