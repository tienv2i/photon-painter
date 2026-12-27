//! Composite only populated source tiles into a bounded GPU transform texture.
use super::{
    ActiveTransformSession, LayerMask, MAX_LIVE_PREVIEW_EDGE, PainterDocument, PixelRect, TILE_SIZE, TiledSurface,
    TransformTarget, alpha_over_rgba8, bake_linked_mask_alpha, collect_doc_ordered_layer_ids,
    preview_dimensions_for_max_edge,
};
use photon_painter_engine::TransformLayerSnapshot;
use std::collections::BTreeMap;

struct Source<'a> {
    surface: &'a TiledSurface,
    mask: Option<&'a LayerMask>,
    opacity: f32,
}

pub(super) fn render(
    doc: &PainterDocument,
    sess: &ActiveTransformSession,
    rect: PixelRect,
) -> Option<(Vec<u8>, u32, u32)> {
    let mut surfaces = BTreeMap::new();
    match &sess.target {
        TransformTarget::RasterLayer { layer_id, base } => {
            surfaces.insert(*layer_id, base);
        }
        TransformTarget::RasterSelection { layer_id, floating, .. } => {
            surfaces.insert(*layer_id, floating);
        }
        TransformTarget::VectorLayer { layer_id, base } => {
            surfaces.insert(*layer_id, &base.cache);
        }
        TransformTarget::TextLayer { layer_id, base } => {
            surfaces.insert(*layer_id, &base.cache);
        }
        TransformTarget::MultiLayer { items } => {
            for item in items {
                surfaces.insert(
                    item.layer_id,
                    match &item.base {
                        TransformLayerSnapshot::Raster(s) => s,
                        TransformLayerSnapshot::Vector(v) => &v.cache,
                        TransformLayerSnapshot::Text(t) => &t.cache,
                    },
                );
            }
        }
        TransformTarget::SelectionOnly { .. } => return None,
    }
    let mut order = Vec::new();
    collect_doc_ordered_layer_ids(&doc.layers, &mut order);
    let mut tiles: BTreeMap<(i32, i32), Vec<Source<'_>>> = BTreeMap::new();
    for id in order {
        let Some(&surface) = surfaces.get(&id) else { continue };
        let layer = doc.layer(id)?;
        if !layer.visible || layer.opacity <= 0. {
            continue;
        }
        for &key in surface.tiles().keys() {
            tiles.entry(key).or_default().push(Source { surface, mask: layer.mask.as_ref(), opacity: layer.opacity });
        }
    }
    let (w, h) = preview_dimensions_for_max_edge(rect.width(), rect.height(), MAX_LIVE_PREVIEW_EDGE);
    let mut output = vec![0; w as usize * h as usize * 4];
    let full = w == rect.width() && h == rect.height();
    let mut sums = if full { Vec::new() } else { vec![[0f32; 4]; output.len() / 4] };
    let side = TILE_SIZE as i32;
    for ((tx, ty), layers) in tiles {
        let r = PixelRect::new(tx * side, ty * side, tx * side + side, ty * side + side).intersect(&rect);
        if r.is_empty() {
            continue;
        }
        let mut pixels = vec![0; r.width() as usize * r.height() as usize * 4];
        for layer in layers {
            let mut raw = layer.surface.copy_rect_rgba8(r, None);
            if let Some(mask) = layer.mask {
                bake_linked_mask_alpha(&mut raw, r.x0, r.y0, r.width(), r.height(), mask);
            }
            if layer.opacity >= 1. && pixels.iter().all(|&v| v == 0) {
                pixels = raw;
            } else {
                alpha_over_rgba8(&mut pixels, &raw, layer.opacity);
            }
        }
        for (row, bytes) in pixels.chunks_exact(r.width() as usize * 4).enumerate() {
            let y = (r.y0 - rect.y0) as usize + row;
            let x = (r.x0 - rect.x0) as usize;
            if full {
                let off = (y * w as usize + x) * 4;
                output[off..off + bytes.len()].copy_from_slice(bytes);
            } else {
                let off = (y * h as usize / rect.height() as usize) * w as usize;
                for (i, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
                    let sum = &mut sums[off + (x + i) * w as usize / rect.width() as usize];
                    let a = f32::from(pixel[3]);
                    for c in 0..3 {
                        sum[c] += f32::from(pixel[c]) * a;
                    }
                    sum[3] += a;
                }
            }
        }
    }
    for (i, sum) in sums.into_iter().enumerate().filter(|(_, s)| s[3] > 0.) {
        let count = |i: usize, len: u32, n: u32| {
            ((i + 1) * len as usize).div_ceil(n as usize) - (i * len as usize).div_ceil(n as usize)
        };
        let area = count(i % w as usize, rect.width(), w) * count(i / w as usize, rect.height(), h);
        for c in 0..3 {
            output[i * 4 + c] = (sum[c] / sum[3]).round() as u8;
        }
        output[i * 4 + 3] = (sum[3] / area as f32).round() as u8;
    }
    Some((output, w, h))
}
