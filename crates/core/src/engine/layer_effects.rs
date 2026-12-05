//! Non-destructive mask evaluation on temporary layer buffers.

use painter_protocol::{LayerItem, LayerMaskEffect, LayerNodeKind};

use super::{
    blend::composite_stroke_pixel,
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
                let mut source = if layer.kind.is_group() {
                    let mut group = vec![0; len];
                    self.composite(group.as_chunks_mut::<4>().0, Some(layer.id), depth + 1);
                    group
                } else if layer.kind == LayerNodeKind::Fill {
                    layer
                        .fill_rgba
                        .unwrap_or_default()
                        .repeat(destination.len())
                } else if let Some(rgba) = (self.pixels)(layer.clone_source_id.unwrap_or(layer.id))
                    && rgba.len() == len
                {
                    rgba.to_vec()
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
}
