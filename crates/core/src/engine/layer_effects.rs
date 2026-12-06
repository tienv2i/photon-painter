//! Non-destructive mask evaluation on temporary layer buffers.

use painter_protocol::{LayerItem, LayerMaskEffect, LayerNodeKind};
use rayon::prelude::*;

use super::{
    blend::{composite_layer_pixel_u8, composite_stroke_pixel},
    filter::{GaussianBlurFilter, PixelFilter},
    surface::PixelRect,
    transform::FloatingTransformSession,
};

pub fn has_live_layer_effects(layers: &[LayerItem]) -> bool {
    layers.iter().any(|layer| {
        layer.visible
            && layer.opacity_pct > 0
            && layer.parent_id.is_some()
            && (effect(layer).is_some() || layer.kind == LayerNodeKind::TransparencyMask)
    })
}

/// True when the document can be flattened by the GPU display path without losing anything.
///
/// Every visible paint-like layer must be a plain top-level stack entry using `Normal` blending
/// at full opacity/fill with no attached mask. Groups, fills, clones, vector layers and any
/// mask/effect force the CPU composite instead.
pub fn is_plain_stack(layers: &[LayerItem]) -> bool {
    if has_live_layer_effects(layers) {
        return false;
    }
    let has_masked_parent = layers.iter().any(|layer| {
        layer.visible && layer.opacity_pct > 0 && layer.parent_id.is_some() && layer.kind.is_mask()
    });
    if has_masked_parent {
        return false;
    }
    layers.iter().all(|layer| {
        if !layer.visible || layer.opacity_pct == 0 || layer.kind.is_mask() {
            return true;
        }
        layer.parent_id.is_none()
            && layer.kind == LayerNodeKind::Paint
            && layer.blend_mode == painter_protocol::BlendMode::Normal
            && layer.opacity_pct == 100
            && layer.fill_pct == 100
    })
}

fn effect(layer: &LayerItem) -> Option<LayerMaskEffect> {
    layer
        .mask_effect
        .or_else(|| LayerMaskEffect::for_kind(layer.kind))
        .filter(|effect| {
            effect.matches_kind(layer.kind)
                && match *effect {
                    LayerMaskEffect::GaussianBlur { radius } => radius > 0,
                    LayerMaskEffect::Transform {
                        x,
                        y,
                        scale_pct,
                        rotation_deg,
                    } => x != 0 || y != 0 || scale_pct != 100 || rotation_deg % 360 != 0,
                }
        })
}

fn apply_effect(rgba: &[u8], width: u32, height: u32, effect: LayerMaskEffect) -> Option<Vec<u8>> {
    match effect {
        LayerMaskEffect::GaussianBlur { radius } if radius > 0 => {
            let radius = f32::from(radius.min(128));
            let mut output = rgba.to_vec();
            GaussianBlurFilter {
                radius_x: radius,
                radius_y: radius,
            }
            .apply_rgba(
                rgba,
                &mut output,
                width,
                height,
                PixelRect {
                    x0: 0,
                    y0: 0,
                    x1: width,
                    y1: height,
                },
            );
            Some(output)
        }
        LayerMaskEffect::Transform {
            x,
            y,
            scale_pct: 100,
            rotation_deg,
        } if rotation_deg % 360 == 0 && (x != 0 || y != 0) => {
            Some(super::transform::resize_canvas_rgba(
                rgba,
                width,
                height,
                width,
                height,
                x.clamp(-(width as i32), width as i32),
                y.clamp(-(height as i32), height as i32),
                [0; 4],
            ))
        }
        LayerMaskEffect::Transform {
            x,
            y,
            scale_pct,
            rotation_deg,
        } if x != 0 || y != 0 || scale_pct != 100 || rotation_deg % 360 != 0 => {
            let blank = vec![0; rgba.len()];
            let mut transform = FloatingTransformSession::from_pasted_rgba(
                0, 0, width, height, &blank, rgba, width, height, x, y, None,
            )?;
            transform.transform.scale_x = f32::from(scale_pct.clamp(1, 1000)) / 100.0;
            transform.transform.scale_y = transform.transform.scale_x;
            transform.transform.angle_rad = f32::from(rotation_deg).to_radians();
            Some(transform.render_transformed_isolated())
        }
        _ => None,
    }
}

/// Composite document content with editable effects applied to each target in stack order.
/// The caller supplies original layer pixels, which are never modified by mask evaluation.
pub fn composite_with_layer_effects<'a>(
    width: u32,
    height: u32,
    layers: &[LayerItem],
    pixels: impl Fn(u64) -> Option<&'a [u8]>,
) -> Vec<u8> {
    struct Stack<'a, F> {
        width: u32,
        height: u32,
        layers: &'a [LayerItem],
        pixels: F,
    }

    /// Straight-alpha source-over with a constant weight (`0..=1`) for a fully opaque source.
    ///
    /// `composite_stroke_pixel` reduces to `out = src * w + dst * (1 - w)` when the source alpha
    /// is 255, which is the overwhelmingly common case for painted layers.
    #[inline]
    fn composite_opaque_weighted(dst: [u8; 4], src: [u8; 4], weight: f32) -> [u8; 4] {
        if weight >= 1.0 {
            return [src[0], src[1], src[2], 255];
        }
        let inv = 1.0 - weight;
        let out_a = weight + f32::from(dst[3]) / 255.0 * inv;
        if out_a <= 1e-5 {
            return [0, 0, 0, 0];
        }
        let mut out = [0u8; 4];
        for c in 0..3 {
            let sc = f32::from(src[c]) / 255.0;
            let dc = f32::from(dst[c]) / 255.0;
            let premul = weight * sc + f32::from(dst[3]) / 255.0 * inv * dc;
            out[c] = ((premul / out_a) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        out[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        out
    }

    impl<'a, F: Fn(u64) -> Option<&'a [u8]>> Stack<'_, F> {
        fn composite(&self, destination: &mut [[u8; 4]], parent: Option<u64>, depth: usize) {
            if depth >= 64 {
                return;
            }
            for layer in self.layers.iter().rev().filter(|layer| {
                layer.parent_id == parent
                    && layer.visible
                    && layer.opacity_pct > 0
                    && !layer.kind.is_mask()
            }) {
                let masks: Vec<_> = self
                    .layers
                    .iter()
                    .rev()
                    .filter(|mask| {
                        mask.parent_id == Some(layer.id)
                            && mask.visible
                            && mask.opacity_pct > 0
                            && (effect(mask).is_some()
                                || mask.kind == LayerNodeKind::TransparencyMask)
                    })
                    .collect();
                if layer.kind.is_group()
                    && masks.is_empty()
                    && layer.pass_through
                    && layer.opacity_pct == 100
                    && layer.fill_pct == 100
                    && layer.blend_mode == painter_protocol::BlendMode::Normal
                {
                    self.composite(destination, Some(layer.id), depth + 1);
                    continue;
                }
                let len = destination.len() * 4;
                // `Cow` lets the common single-mask case borrow the layer buffer and only
                // materialize an owned copy when a mask actually has to rewrite it.
                let mut source: std::borrow::Cow<'_, [u8]> = if layer.kind.is_group() {
                    let mut group = vec![0; len];
                    self.composite(group.as_chunks_mut::<4>().0, Some(layer.id), depth + 1);
                    group.into()
                } else if layer.kind == LayerNodeKind::Fill {
                    layer
                        .fill_rgba
                        .unwrap_or_default()
                        .repeat(destination.len())
                        .into()
                } else if let Some(rgba) = (self.pixels)(layer.clone_source_id.unwrap_or(layer.id))
                    && rgba.len() == len
                {
                    rgba.into()
                } else {
                    continue;
                };
                for mask in masks {
                    let coverage = f32::from(mask.opacity_pct.min(100)) / 100.0;
                    let bitmap = (self.pixels)(mask.id).filter(|raw| raw.len() == len);
                    if let Some(effect) = effect(mask) {
                        if let Some(output) = apply_effect(&source, self.width, self.height, effect)
                        {
                            for (index, (dst, new)) in source
                                .to_mut()
                                .as_chunks_mut::<4>()
                                .0
                                .iter_mut()
                                .zip(output.as_chunks::<4>().0)
                                .enumerate()
                            {
                                let weight = coverage
                                    * bitmap.map_or(1.0, |bitmap| {
                                        let [gray, _, _, alpha] = bitmap.as_chunks::<4>().0[index];
                                        f32::from(gray) * f32::from(alpha) / 65_025.0
                                    });
                                *dst = interpolate_rgba(*dst, *new, weight);
                            }
                        }
                    } else if let Some(bitmap) = bitmap {
                        for (dst, mask) in source
                            .to_mut()
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(bitmap.as_chunks::<4>().0)
                        {
                            let amount = f32::from(mask[0]) * f32::from(mask[3]) / 65_025.0;
                            dst[3] = (f32::from(dst[3]) * (1.0 - coverage * (1.0 - amount))).round()
                                as u8;
                        }
                    }
                }
                let opacity_num =
                    u32::from(layer.opacity_pct.min(100)) * u32::from(layer.fill_pct.min(100));
                let opacity = opacity_num as f32 / 10_000.0;
                let exact_opacity_u8 = (opacity_num * 255).is_multiple_of(10_000);
                let opacity_u8 = ((opacity_num * 255) / 10_000) as u8;
                let is_normal = layer.blend_mode == painter_protocol::BlendMode::Normal;
                let blend_mode = layer.blend_mode;
                let blend_chunk = |dst_chunk: &mut [[u8; 4]], src_chunk: &[[u8; 4]]| {
                    for (dst, &[r, g, b, a]) in dst_chunk.iter_mut().zip(src_chunk) {
                        if a == 0 && (is_normal || dst[3] == 0) {
                            continue;
                        }
                        if is_normal && a == 255 {
                            *dst = composite_opaque_weighted(*dst, [r, g, b, 255], opacity);
                        } else if exact_opacity_u8 {
                            *dst = composite_layer_pixel_u8(
                                *dst,
                                [r, g, b, a],
                                opacity_u8,
                                blend_mode,
                            );
                        } else {
                            *dst = composite_stroke_pixel(
                                *dst,
                                [r, g, b],
                                f32::from(a) / 255.0 * opacity,
                                blend_mode,
                                false,
                                false,
                            );
                        }
                    }
                };
                let src_px = source.as_chunks::<4>().0;
                if destination.len() >= 16_384 {
                    destination
                        .par_chunks_mut(4096)
                        .zip(src_px.par_chunks(4096))
                        .for_each(|(d, s)| blend_chunk(d, s));
                } else {
                    blend_chunk(destination, src_px);
                }
            }
        }
    }

    let stack = Stack {
        width,
        height,
        layers,
        pixels,
    };
    let mut result = vec![0; width as usize * height as usize * 4];
    stack.composite(result.as_chunks_mut::<4>().0, None, 0);
    result
}

fn interpolate_rgba(before: [u8; 4], after: [u8; 4], t: f32) -> [u8; 4] {
    if t >= 1.0 {
        return after;
    }
    if t <= 0.0 {
        return before;
    }
    let a = f32::from(before[3]) * (1.0 - t);
    let b = f32::from(after[3]) * t;
    let alpha = a + b;
    if alpha <= f32::EPSILON {
        return [0; 4];
    }
    let mut output = [0; 4];
    for channel in 0..3 {
        output[channel] = ((f32::from(before[channel]) * a + f32::from(after[channel]) * b) / alpha)
            .round() as u8;
    }
    output[3] = alpha.round() as u8;
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_and_filter_masks_apply_to_a_group_without_changing_source() {
        let group = LayerItem::new_of_kind(1, LayerNodeKind::Group, "Group", None);
        let paint = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Paint", Some(1));
        let mut transform =
            LayerItem::new_of_kind(3, LayerNodeKind::TransformMask, "Shift", Some(1));
        let filter = LayerItem::new_of_kind(4, LayerNodeKind::FilterMask, "Blur", Some(1));
        transform.mask_effect = Some(LayerMaskEffect::Transform {
            x: 4,
            y: 0,
            scale_pct: 100,
            rotation_deg: 0,
        });
        let (w, h) = (32, 24);
        let source_index = (12 * w + 10) as usize;
        let mut pixels = vec![0; (w * h * 4) as usize];
        pixels.as_chunks_mut::<4>().0[source_index] = [200, 64, 32, 255];
        let render = |layers: &[LayerItem]| {
            composite_with_layer_effects(w, h, layers, |id| (id == 2).then_some(pixels.as_slice()))
        };
        let shifted = render(&[group.clone(), transform.clone(), paint.clone()]);
        assert_eq!(
            shifted.as_chunks::<4>().0[source_index + 4],
            [200, 64, 32, 255]
        );
        assert_eq!(shifted.as_chunks::<4>().0[source_index], [0; 4]);
        let both = render(&[group, transform, filter, paint]);
        let both = both.as_chunks::<4>().0;
        assert!(both[source_index + 4][3] < 255);
        assert!(both[source_index + 5][3] > 0);
        assert_eq!(pixels.as_chunks::<4>().0[source_index], [200, 64, 32, 255]);
    }

    /// Reference implementation: the original per-pixel `composite_stroke_pixel` loop.
    fn reference_composite(
        width: u32,
        height: u32,
        layers: &[LayerItem],
        pixels: impl Fn(u64) -> Option<&'static [u8]>,
    ) -> Vec<u8> {
        fn walk(
            width: u32,
            height: u32,
            layers: &[LayerItem],
            pixels: &impl Fn(u64) -> Option<&'static [u8]>,
            destination: &mut [[u8; 4]],
            parent: Option<u64>,
            depth: usize,
        ) {
            if depth >= 64 {
                return;
            }
            for layer in layers.iter().rev().filter(|layer| {
                layer.parent_id == parent
                    && layer.visible
                    && layer.opacity_pct > 0
                    && !layer.kind.is_mask()
            }) {
                let masks: Vec<_> = layers
                    .iter()
                    .rev()
                    .filter(|mask| {
                        mask.parent_id == Some(layer.id)
                            && mask.visible
                            && mask.opacity_pct > 0
                            && (effect(mask).is_some()
                                || mask.kind == LayerNodeKind::TransparencyMask)
                    })
                    .collect();
                if layer.kind.is_group()
                    && masks.is_empty()
                    && layer.pass_through
                    && layer.opacity_pct == 100
                    && layer.fill_pct == 100
                    && layer.blend_mode == painter_protocol::BlendMode::Normal
                {
                    walk(
                        width,
                        height,
                        layers,
                        pixels,
                        destination,
                        Some(layer.id),
                        depth + 1,
                    );
                    continue;
                }
                let len = destination.len() * 4;
                let mut source = if layer.kind.is_group() {
                    let mut group = vec![0; len];
                    walk(
                        width,
                        height,
                        layers,
                        pixels,
                        group.as_chunks_mut::<4>().0,
                        Some(layer.id),
                        depth + 1,
                    );
                    group
                } else if layer.kind == LayerNodeKind::Fill {
                    layer
                        .fill_rgba
                        .unwrap_or_default()
                        .repeat(destination.len())
                } else if let Some(rgba) = pixels(layer.clone_source_id.unwrap_or(layer.id))
                    && rgba.len() == len
                {
                    rgba.to_vec()
                } else {
                    continue;
                };
                for mask in masks {
                    let coverage = f32::from(mask.opacity_pct.min(100)) / 100.0;
                    let bitmap = pixels(mask.id).filter(|raw| raw.len() == len);
                    if let Some(effect) = effect(mask) {
                        if let Some(output) = apply_effect(&source, width, height, effect) {
                            for (index, (dst, new)) in source
                                .as_chunks_mut::<4>()
                                .0
                                .iter_mut()
                                .zip(output.as_chunks::<4>().0)
                                .enumerate()
                            {
                                let weight = coverage
                                    * bitmap.map_or(1.0, |bitmap| {
                                        let [gray, _, _, alpha] = bitmap.as_chunks::<4>().0[index];
                                        f32::from(gray) * f32::from(alpha) / 65_025.0
                                    });
                                *dst = interpolate_rgba(*dst, *new, weight);
                            }
                        }
                    } else if let Some(bitmap) = bitmap {
                        for (dst, mask) in source
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(bitmap.as_chunks::<4>().0)
                        {
                            let amount = f32::from(mask[0]) * f32::from(mask[3]) / 65_025.0;
                            dst[3] = (f32::from(dst[3]) * (1.0 - coverage * (1.0 - amount))).round()
                                as u8;
                        }
                    }
                }
                let opacity = f32::from(layer.opacity_pct.min(100))
                    * f32::from(layer.fill_pct.min(100))
                    / 10_000.0;
                for (dst, &[r, g, b, a]) in destination.iter_mut().zip(source.as_chunks::<4>().0) {
                    *dst = composite_stroke_pixel(
                        *dst,
                        [r, g, b],
                        f32::from(a) / 255.0 * opacity,
                        layer.blend_mode,
                        false,
                        false,
                    );
                }
            }
        }
        let mut result = vec![0; width as usize * height as usize * 4];
        walk(
            width,
            height,
            layers,
            &pixels,
            result.as_chunks_mut::<4>().0,
            None,
            0,
        );
        result
    }

    fn sample_buffer(width: u32, height: u32, seed: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        let mut state = seed | 1;
        for _ in 0..(width * height) {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            out.push((state >> 24) as u8);
            out.push((state >> 16) as u8);
            out.push((state >> 8) as u8);
            // Vary alpha so partially transparent sources are covered too.
            out.push(((state >> 3) & 0xFF) as u8);
        }
        out
    }

    #[test]
    fn fast_paths_match_reference_pixel_for_pixel() {
        let (w, h) = (17, 13);
        let bottom = sample_buffer(w, h, 11);
        let top = sample_buffer(w, h, 29);
        let mask = sample_buffer(w, h, 47);
        let lookup = |id: u64| -> Option<&'static [u8]> {
            match id {
                1 => Some(Box::leak(bottom.clone().into_boxed_slice())),
                2 => Some(Box::leak(top.clone().into_boxed_slice())),
                3 => Some(Box::leak(mask.clone().into_boxed_slice())),
                _ => None,
            }
        };

        let mut cases: Vec<Vec<LayerItem>> = Vec::new();
        for blend in [
            painter_protocol::BlendMode::Normal,
            painter_protocol::BlendMode::Multiply,
            painter_protocol::BlendMode::Screen,
            painter_protocol::BlendMode::Difference,
        ] {
            let mut a = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Bottom", None);
            a.opacity_pct = 100;
            let mut b = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Top", None);
            b.blend_mode = blend;
            b.opacity_pct = 73;
            cases.push(vec![a.clone(), b.clone()]);
            // Same pair with a transparency mask on the top layer.
            let mut m = LayerItem::new_of_kind(3, LayerNodeKind::TransparencyMask, "Mask", Some(2));
            m.opacity_pct = 61;
            cases.push(vec![a.clone(), b.clone(), m.clone()]);
            // Group with pass-through and a nested layer.
            let mut group = LayerItem::new_of_kind(4, LayerNodeKind::Group, "Group", None);
            group.pass_through = true;
            let mut nested = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Nested", Some(4));
            nested.blend_mode = blend;
            cases.push(vec![a.clone(), group, nested]);
        }

        for layers in cases {
            let fast = composite_with_layer_effects(w, h, &layers, lookup);
            let slow = reference_composite(w, h, &layers, lookup);
            assert_eq!(fast, slow, "layers: {layers:?}");
        }
    }

    #[test]
    fn plain_stack_detection_matches_gpu_safe_criteria() {
        let mut base = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Base", None);
        assert!(is_plain_stack(&[base.clone()]));

        base.fill_pct = 50;
        assert!(!is_plain_stack(&[base.clone()]), "fill % needs CPU");

        base.fill_pct = 100;
        base.opacity_pct = 60;
        assert!(!is_plain_stack(&[base.clone()]), "layer opacity needs CPU");

        base.opacity_pct = 100;
        base.blend_mode = painter_protocol::BlendMode::Multiply;
        assert!(!is_plain_stack(&[base.clone()]), "blend needs CPU");

        base.blend_mode = painter_protocol::BlendMode::Normal;
        base.kind = LayerNodeKind::Fill;
        assert!(!is_plain_stack(&[base.clone()]), "fills need CPU");

        let group = LayerItem::new_of_kind(5, LayerNodeKind::Group, "G", None);
        let nested = LayerItem::new_of_kind(6, LayerNodeKind::Paint, "N", Some(5));
        assert!(!is_plain_stack(&[group, nested]), "groups need CPU");
    }
}
