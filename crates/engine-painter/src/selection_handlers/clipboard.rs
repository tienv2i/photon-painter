//! Clipboard handlers: Copy, Copy Merged, Cut, Photoshop-accurate Paste / Paste in Place, and headless setter (`L2`).

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::channels::ChannelTarget;
use crate::compose::flatten_slice_region;
use crate::doc::{ColorMode, LayerKind, LayerNode, PainterDocument, PainterDocumentSlot};
use crate::geom::PixelRect;
use crate::layer_ops::insert_layer_above_active;
use crate::selection::SelectionMask;
use crate::surface::TiledSurface;
use crate::tools::{ClipboardBuffer, PainterState};

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

fn copy_domain(doc: &PainterDocument) -> PixelRect {
    doc.selection
        .as_ref()
        .and_then(SelectionMask::bounds)
        .unwrap_or_else(|| PixelRect::from_size(doc.size))
        .intersect(&PixelRect::from_size(doc.size))
}

fn apply_selection_mask(rgba: &mut [u8], domain: PixelRect, mask: Option<&SelectionMask>) {
    let Some(mask) = mask else {
        return;
    };
    let w = domain.width() as usize;
    for wy in domain.y0..domain.y1 {
        let dy = (wy - domain.y0) as usize;
        for wx in domain.x0..domain.x1 {
            let cov = mask.byte_at(wx, wy);
            let idx = (dy * w + (wx - domain.x0) as usize) * 4;
            if cov == 0 {
                rgba[idx..idx + 4].fill(0);
            } else if cov < 255 {
                let a = rgba[idx + 3];
                let scaled = ((u16::from(a) * u16::from(cov) + 127) / 255) as u8;
                rgba[idx + 3] = scaled;
                if scaled == 0 {
                    rgba[idx..idx + 3].fill(0);
                }
            }
        }
    }
}

fn copy_active_region(session: &Session, require_raster: bool) -> Result<(u64, u64, PixelRect, ClipboardBuffer)> {
    let slot = session.slot::<PainterDocumentSlot>()?;
    let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let layer_id = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
    let layer = doc.layer(layer_id).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
    let domain = copy_domain(doc);
    let mut vector_layer = None;
    let rgba = match &layer.kind {
        LayerKind::Raster(surf) => surf.copy_rect_rgba8(domain, doc.selection.as_ref()),
        LayerKind::Vector(vec_data) if doc.selection.is_none() => {
            vector_layer = Some(Box::new((layer.name.clone(), vec_data.clone())));
            let mut single = layer.clone();
            single.visible = true;
            flatten_slice_region(doc.size, &[single], domain)
        }
        _ if require_raster => {
            return Err(EngineError::Failed(format!("layer `{}` is not a raster layer", layer.name)));
        }
        _ => {
            let mut single = layer.clone();
            single.visible = true;
            let mut buf = flatten_slice_region(doc.size, &[single], domain);
            apply_selection_mask(&mut buf, domain, doc.selection.as_ref());
            buf
        }
    };
    let mut clip = ClipboardBuffer::new(domain.width(), domain.height(), domain.x0, domain.y0, rgba, false);
    clip.vector_layer = vector_layer;
    Ok((doc.id, layer_id, domain, clip))
}

pub fn handle_edit_copy(session: &mut Session, _args: &Value) -> Result<Value> {
    let (_, _, domain, clip) = copy_active_region(session, false)?;
    let (w, h) = (clip.width, clip.height);
    session.slot_mut::<PainterState>()?.clipboard = Some(clip);
    Ok(json!({ "width": w, "height": h, "x": domain.x0, "y": domain.y0 }))
}

pub fn handle_edit_copy_merged(session: &mut Session, _args: &Value) -> Result<Value> {
    let (domain, clip) = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let domain = copy_domain(doc);
        let mut rgba = flatten_slice_region(doc.size, &doc.layers, domain);
        apply_selection_mask(&mut rgba, domain, doc.selection.as_ref());
        let clip = ClipboardBuffer::new(domain.width(), domain.height(), domain.x0, domain.y0, rgba, false);
        (domain, clip)
    };
    let (w, h) = (clip.width, clip.height);
    session.slot_mut::<PainterState>()?.clipboard = Some(clip);
    Ok(json!({ "width": w, "height": h, "x": domain.x0, "y": domain.y0 }))
}

pub fn handle_edit_cut(session: &mut Session, _args: &Value) -> Result<Value> {
    let (doc_id, layer_id, domain, clip) = copy_active_region(session, true)?;
    let (w, h) = (clip.width, clip.height);
    let is_vector_cut = clip.vector_layer.is_some();
    session.slot_mut::<PainterState>()?.clipboard = Some(clip);

    let (dirty, revision) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        if is_vector_cut {
            let locked = doc.layer(layer_id).is_some_and(|l| l.locked);
            if locked {
                return Err(EngineError::Failed("active layer is locked".to_string()));
            }
            let doc_bounds = PixelRect::from_size(doc.size);
            if doc.layers.len() > 1 {
                let _ = doc.remove_layer(layer_id);
            } else if let Some(layer) = doc.layer_mut(layer_id)
                && let LayerKind::Vector(vec_data) = &mut layer.kind
            {
                vec_data.path.subpaths.clear();
                vec_data.live_shape = None;
                vec_data.cumulative_linear = None;
                vec_data.rebuild_cache(doc_bounds);
            }
            doc.touch();
            (doc_bounds, doc.revision)
        } else {
            let sel = doc.selection.clone();
            let surf = doc.raster_surface_mut(layer_id).map_err(EngineError::Failed)?;
            let d = surf.clear_masked(domain, sel.as_ref());
            if !d.is_empty() {
                doc.touch();
            }
            (d, doc.revision)
        }
    };
    let ws = session.slot_mut::<PainterState>()?;
    ws.last_dirty_doc_id = doc_id;
    ws.last_dirty_revision = revision;
    ws.last_dirty_rect = (!dirty.is_empty()).then_some(dirty);
    Ok(json!({ "width": w, "height": h, "cleared": !dirty.is_empty() }))
}

fn convert_rgba_for_color_mode(rgba: &[u8], mode: ColorMode) -> Vec<u8> {
    let mut out = rgba.to_vec();
    crate::color_mode_ops::constrain_rgba_slice_in_place(&mut out, mode);
    out
}

fn tight_opaque_bounds(rgba: &[u8], w: u32, h: u32) -> Option<(i32, i32, i32, i32)> {
    let mut x0 = i32::MAX;
    let mut y0 = i32::MAX;
    let mut x1 = i32::MIN;
    let mut y1 = i32::MIN;
    let wu = w as usize;
    for y in 0..h as usize {
        for x in 0..wu {
            if rgba[(y * wu + x) * 4 + 3] > 0 {
                x0 = x0.min(x as i32);
                y0 = y0.min(y as i32);
                x1 = x1.max(x as i32 + 1);
                y1 = y1.max(y as i32 + 1);
            }
        }
    }
    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
}

fn center_in_target_keeping_painted_visible(target: PixelRect, clip: &ClipboardBuffer) -> (i32, i32) {
    let ox = target.x0 + (target.width() as i32 - clip.width as i32) / 2;
    let oy = target.y0 + (target.height() as i32 - clip.height as i32) / 2;
    let Some((px0, py0, px1, py1)) = tight_opaque_bounds(&clip.rgba, clip.width, clip.height) else {
        return (ox, oy);
    };
    let placed = PixelRect { x0: ox + px0, y0: oy + py0, x1: ox + px1, y1: oy + py1 };
    if placed.intersect(&target).is_empty() {
        let cx = target.x0 + (target.width() as i32 - (px1 - px0)) / 2 - px0;
        let cy = target.y0 + (target.height() as i32 - (py1 - py0)) / 2 - py0;
        return (cx, cy);
    }
    (ox, oy)
}

fn compute_paste_offset(doc: &PainterDocument, clip: &ClipboardBuffer, in_place: bool) -> (i32, i32, bool) {
    if in_place && !clip.from_system {
        return (clip.offset_x, clip.offset_y, false);
    }
    if let Some(bounds) = doc.selection.as_ref().and_then(SelectionMask::bounds) {
        let (ox, oy) = center_in_target_keeping_painted_visible(bounds, clip);
        return (ox, oy, true);
    }
    let (ox, oy) = center_in_target_keeping_painted_visible(PixelRect::from_size(doc.size), clip);
    (ox, oy, false)
}

fn parse_optional_cursor(args: &Value) -> Result<Option<[f64; 2]>> {
    match (args.get("x"), args.get("y")) {
        (None, None) => Ok(None),
        (Some(xv), Some(yv)) => {
            let x = xv
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| invalid("painter.edit.paste", "`x` must be a finite number"))?;
            let y = yv
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| invalid("painter.edit.paste", "`y` must be a finite number"))?;
            Ok(Some([x, y]))
        }
        _ => Err(invalid("painter.edit.paste", "both `x` and `y` must be provided together")),
    }
}

fn paste_impl(session: &mut Session, in_place: bool, cursor: Option<[f64; 2]>) -> Result<Value> {
    let clip = session
        .slot::<PainterState>()?
        .clipboard
        .clone()
        .ok_or_else(|| EngineError::Failed("clipboard is empty".to_string()))?;
    if let Some(boxed) = clip.vector_layer.as_ref()
        && !clip.from_system
    {
        let (src_name, mut vec_data) = boxed.as_ref().clone();
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let doc_bounds = PixelRect::from_size(doc.size);
        let mut ox = 0.0_f64;
        let mut oy = 0.0_f64;
        if let Some([x0, y0, x1, y1]) = crate::transform::compute_vector_bounds(&vec_data) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            if let Some([tx, ty]) = cursor {
                vec_data.translate_in_place(tx - cx, ty - cy);
                ox = tx - (x1 - x0) * 0.5;
                oy = ty - (y1 - y0) * 0.5;
            } else if !in_place {
                let target_cx = f64::from(doc.size.width) * 0.5;
                let target_cy = f64::from(doc.size.height) * 0.5;
                vec_data.translate_in_place(target_cx - cx, target_cy - cy);
                ox = target_cx - (x1 - x0) * 0.5;
                oy = target_cy - (y1 - y0) * 0.5;
            } else {
                ox = x0;
                oy = y0;
            }
        }
        vec_data.rebuild_cache(doc_bounds);
        let id = doc.alloc_layer_id();
        let name = if src_name.is_empty() { format!("Pasted Shape {id}") } else { format!("{src_name} Copy") };
        let layer = LayerNode::new(id, name, LayerKind::Vector(vec_data));
        insert_layer_above_active(doc, layer);
        doc.touch();
        let layer_count = doc.layers.len();
        return Ok(json!({
            "layer_id": id,
            "kind": "vector",
            "x": ox.round() as i32,
            "y": oy.round() as i32,
            "layer_count": layer_count
        }));
    }
    if clip.width == 0 || clip.height == 0 || clip.rgba.len() != (clip.width as usize) * (clip.height as usize) * 4 {
        return Err(EngineError::Failed("clipboard image is empty".to_string()));
    }
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let (ox, oy, clear_sel) = if let Some([tx, ty]) = cursor {
        let (ox, oy) = if let Some((px0, py0, px1, py1)) = tight_opaque_bounds(&clip.rgba, clip.width, clip.height) {
            ((tx - (px0 + px1) as f64 * 0.5).round() as i32, (ty - (py0 + py1) as f64 * 0.5).round() as i32)
        } else {
            ((tx - f64::from(clip.width) * 0.5).round() as i32, (ty - f64::from(clip.height) * 0.5).round() as i32)
        };
        (ox, oy, false)
    } else {
        compute_paste_offset(doc, &clip, in_place)
    };
    let converted = convert_rgba_for_color_mode(&clip.rgba, doc.color_mode);
    // Preserve full out-of-bounds pixels (Photoshop non-destructive paste: never clip to canvas).
    let surf = TiledSurface::from_rgba8_offset(ox, oy, clip.width, clip.height, &converted);
    let id = doc.alloc_layer_id();
    let layer = LayerNode::new(id, format!("Pasted Layer {id}"), LayerKind::Raster(surf));
    insert_layer_above_active(doc, layer);
    if matches!(doc.channel_target, ChannelTarget::LayerMask | ChannelTarget::Alpha(_)) {
        doc.channel_target = ChannelTarget::Composite;
    }
    if clear_sel {
        doc.selection = None;
    }
    doc.touch();
    let layer_count = doc.layers.len();
    if let Ok(ws) = session.slot_mut::<PainterState>() {
        ws.quick_mask = false;
    }
    Ok(json!({
        "layer_id": id,
        "width": clip.width,
        "height": clip.height,
        "x": ox,
        "y": oy,
        "layer_count": layer_count
    }))
}

pub fn handle_edit_paste(session: &mut Session, args: &Value) -> Result<Value> {
    let cursor = parse_optional_cursor(args)?;
    paste_impl(session, false, cursor)
}

pub fn handle_edit_paste_in_place(session: &mut Session, _args: &Value) -> Result<Value> {
    paste_impl(session, true, None)
}

fn assign_layer_ids_recursive(doc: &mut crate::doc::PainterDocument, layer: &mut LayerNode) {
    layer.id = doc.alloc_layer_id();
    if let LayerKind::Group { children, .. } = &mut layer.kind {
        for child in children {
            assign_layer_ids_recursive(doc, child);
        }
    }
}

/// Parses an SVG XML payload and inserts its layers above the active layer (`painter.edit.pasteSvg`).
pub fn handle_edit_paste_svg(session: &mut Session, args: &Value) -> Result<Value> {
    let svg = args
        .get("svg")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("painter.edit.pasteSvg", "missing non-empty `svg` XML string"))?;
    let custom_name = args.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());

    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let (mut layers, _svg_size, _dpi, warnings) = crate::svg::parse_svg_layers(svg, doc.size, doc.dpi)
        .map_err(|e| invalid("painter.edit.pasteSvg", e.to_string()))?;
    if layers.is_empty() {
        return Err(invalid("painter.edit.pasteSvg", "SVG contains no importable drawable elements"));
    }

    for layer in &mut layers {
        assign_layer_ids_recursive(doc, layer);
    }
    let imported_count = layers.len();
    let inserted = if layers.len() == 1 {
        let mut single = layers.remove(0);
        if let Some(name) = custom_name {
            single.name = name.to_string();
        }
        single
    } else {
        let group_id = doc.alloc_layer_id();
        let name = custom_name.unwrap_or("Pasted SVG").to_string();
        LayerNode::new(group_id, name, LayerKind::Group { children: layers, pass_through: false, vector_layer: false })
    };
    let inserted_id = inserted.id;
    insert_layer_above_active(doc, inserted);
    if matches!(doc.channel_target, ChannelTarget::LayerMask | ChannelTarget::Alpha(_)) {
        doc.channel_target = ChannelTarget::Composite;
    }
    doc.touch();
    let layer_count = doc.layers.len();
    if let Ok(ws) = session.slot_mut::<PainterState>() {
        ws.quick_mask = false;
    }
    Ok(json!({
        "layer_id": inserted_id,
        "imported_count": imported_count,
        "layer_count": layer_count,
        "warnings": warnings,
    }))
}

/// Injects straight-RGBA8 pixel data into `PainterState::clipboard` (used by OS clipboard bridge & headless tests).
pub fn handle_clipboard_set(session: &mut Session, args: &Value) -> Result<Value> {
    let width = args
        .get("width")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| invalid("painter.clipboard.set", "missing `width`"))?;
    let height = args
        .get("height")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| invalid("painter.clipboard.set", "missing `height`"))?;
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if width == 0 || height == 0 || expected == 0 {
        return Err(invalid("painter.clipboard.set", "clipboard dimensions must be non-zero"));
    }
    let arr = args
        .get("rgba")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("painter.clipboard.set", "missing `rgba` byte array"))?;
    if arr.len() != expected {
        return Err(invalid(
            "painter.clipboard.set",
            format!("expected {expected} RGBA bytes for {width}x{height}, got {}", arr.len()),
        ));
    }
    let mut rgba = Vec::with_capacity(expected);
    for v in arr {
        let byte = v
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| invalid("painter.clipboard.set", "`rgba` values must be 0..=255"))?;
        rgba.push(byte);
    }
    let offset_x = args.get("offset_x").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok()).unwrap_or(0);
    let offset_y = args.get("offset_y").and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok()).unwrap_or(0);
    let from_system = args.get("from_system").and_then(Value::as_bool).unwrap_or(true);
    let clip = ClipboardBuffer::new(width, height, offset_x, offset_y, rgba, from_system);
    let hash = clip.content_hash;
    session.slot_mut::<PainterState>()?.clipboard = Some(clip);
    Ok(json!({ "width": width, "height": height, "content_hash": hash }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AlphaChannel;
    use crate::mask::{LayerEditTarget, LayerMask};
    use crate::register;
    use photon_painter_engine_core::{CommandInvocation, Install};

    fn test_session() -> Result<Session> {
        let mut install = Install::new();
        register(&mut install);
        let mut session = Session::from_install(install);
        session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })))?;
        Ok(session)
    }

    #[test]
    fn paste_resets_mask_and_alpha_targets_to_content_composite() -> Result<()> {
        let mut session = test_session()?;
        let rgba = vec![255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255];
        session.slot_mut::<PainterState>()?.clipboard = Some(ClipboardBuffer::new(2, 2, 0, 0, rgba, false));
        {
            let doc = session
                .slot_mut::<PainterDocumentSlot>()?
                .active_doc_mut()
                .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
            let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("missing layer".into()))?;
            if let Some(layer) = doc.layer_mut(lid) {
                layer.mask = Some(LayerMask::reveal_all());
            }
            doc.set_edit_target(LayerEditTarget::Mask);
            assert_eq!(doc.channel_target, ChannelTarget::LayerMask);
        }
        handle_edit_paste(&mut session, &json!({}))?;
        {
            let doc = session
                .slot::<PainterDocumentSlot>()?
                .active_doc()
                .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
            assert_eq!(doc.edit_target, LayerEditTarget::Content);
            assert_eq!(doc.channel_target, ChannelTarget::Composite);
        }
        {
            let doc = session
                .slot_mut::<PainterDocumentSlot>()?
                .active_doc_mut()
                .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
            doc.alpha_channels.push(AlphaChannel::new(1, "Alpha 1", LayerMask::hide_all()));
            doc.channel_target = ChannelTarget::Alpha(0);
        }
        handle_edit_paste_in_place(&mut session, &json!({}))?;
        let doc = session
            .slot::<PainterDocumentSlot>()?
            .active_doc()
            .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        assert_eq!(doc.edit_target, LayerEditTarget::Content);
        assert_eq!(doc.channel_target, ChannelTarget::Composite);
        Ok(())
    }

    #[test]
    fn paste_svg_imports_vector_layer_and_rejects_malformed_xml() -> Result<()> {
        let mut session = test_session()?;
        let bad = session.execute(CommandInvocation::new("painter.edit.pasteSvg", json!({ "svg": "not xml" })));
        assert!(bad.is_err());

        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect x="4" y="4" width="16" height="12" fill="#ff0000"/></svg>"##;
        let out = session
            .execute(CommandInvocation::new("painter.edit.pasteSvg", json!({ "svg": svg, "name": "Red Box" })))?;
        assert_eq!(out.data["imported_count"], json!(1));
        let layer_id = out.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing layer_id".into()))?;
        let doc = session
            .slot::<PainterDocumentSlot>()?
            .active_doc()
            .ok_or_else(|| EngineError::Failed("missing active doc".into()))?;
        let layer = doc.layer(layer_id).ok_or_else(|| EngineError::Failed("missing pasted layer".into()))?;
        assert_eq!(layer.name, "Red Box");
        assert!(matches!(layer.kind, LayerKind::Vector(_)));
        Ok(())
    }

    #[test]
    fn paste_and_paste_svg_clear_stale_move_selection_and_exit_quick_mask() -> Result<()> {
        let mut session = test_session()?;
        let rgba = vec![255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255];
        session.slot_mut::<PainterState>()?.clipboard = Some(ClipboardBuffer::new(2, 2, 0, 0, rgba, false));
        {
            let doc = session
                .slot_mut::<PainterDocumentSlot>()?
                .active_doc_mut()
                .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
            let l2 = doc.add_raster_layer(Some("Other".into()));
            doc.move_layer_selection = vec![l2, 1];
        }
        session.slot_mut::<PainterState>()?.quick_mask = true;

        handle_edit_paste(&mut session, &json!({}))?;
        assert!(!session.slot::<PainterState>()?.quick_mask);
        {
            let doc = session
                .slot::<PainterDocumentSlot>()?
                .active_doc()
                .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
            assert!(doc.move_layer_selection.is_empty());
        }

        {
            let doc = session
                .slot_mut::<PainterDocumentSlot>()?
                .active_doc_mut()
                .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
            doc.move_layer_selection = vec![1];
        }
        session.slot_mut::<PainterState>()?.quick_mask = true;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="0" y="0" width="8" height="8" fill="#00ff00"/></svg>"##;
        handle_edit_paste_svg(&mut session, &json!({ "svg": svg }))?;
        assert!(!session.slot::<PainterState>()?.quick_mask);
        let doc = session
            .slot::<PainterDocumentSlot>()?
            .active_doc()
            .ok_or_else(|| EngineError::Failed("missing doc".into()))?;
        assert!(doc.move_layer_selection.is_empty());
        Ok(())
    }
}
