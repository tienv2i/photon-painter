use photon_painter_engine_ui::Rgba8;

use crate::channels::ChannelWriteMask;
use crate::color::{BlendMode, fill_is_special};
use crate::compose::{composite_u8, composite_u8_fill};
use crate::mask::LayerMask;
use crate::paint::{BrushBlendMode, composite_behind_u8};
use crate::surface::TiledSurface;

#[derive(Clone, Copy)]
pub(crate) struct Composite {
    pub(crate) color: Rgba8,
    pub(crate) opacity: f32,
    pub(crate) blend: BrushBlendMode,
    pub(crate) lock_alpha: bool,
    pub(crate) channels: ChannelWriteMask,
}

impl Composite {
    fn pixel(self, dst: [u8; 4], pos: [i32; 2], coverage: f32) -> [u8; 4] {
        if self.lock_alpha && dst[3] == 0 {
            return dst;
        }
        let rgb = [self.color.r, self.color.g, self.color.b, 255];
        let opacity = self.opacity * coverage;
        let k = opacity * f32::from(self.color.a) / 255.0;
        let mut output = match self.blend {
            BrushBlendMode::Clear if self.lock_alpha => return dst,
            BrushBlendMode::Clear => return self.channels.erase_pixel(dst, 1.0 - opacity),
            BrushBlendMode::Behind if self.lock_alpha => return dst,
            BrushBlendMode::Behind => composite_behind_u8(dst, rgb, k),
            mode => composite_layer_blend(mode.to_layer_blend(), dst, rgb, k, self.lock_alpha, pos),
        };
        if self.lock_alpha {
            output[3] = dst[3];
        }
        self.channels.mask_pixel(dst, output)
    }
}

fn composite_layer_blend(
    layer_blend: BlendMode,
    dst: [u8; 4],
    rgb: [u8; 4],
    k: f32,
    lock_alpha: bool,
    pos: [i32; 2],
) -> [u8; 4] {
    if k < 1.0 && fill_is_special(layer_blend) {
        // Photoshop special-eight blend modes fold opacity * coverage into Fill
        // inside the blend formula rather than lerping the finished blend.
        let backdrop = if lock_alpha { [dst[0], dst[1], dst[2], 255] } else { dst };
        composite_u8_fill(layer_blend, backdrop, rgb, 1.0, k, pos[0] as u32, pos[1] as u32)
    } else {
        composite_u8(layer_blend, dst, rgb, k, pos[0] as u32, pos[1] as u32)
    }
}

pub(crate) enum Target<'a> {
    Raster(&'a mut TiledSurface),
    Mask(&'a mut LayerMask),
}

impl Target<'_> {
    pub(crate) fn apply(&mut self, pos: [i32; 2], mut ink: Composite, coverage: f32) -> bool {
        let [x, y] = pos;
        if coverage <= 0.0 {
            return false;
        }
        match self {
            Self::Raster(surface) => {
                let dst = surface.read_pixel(x, y);
                let out = ink.pixel(dst, pos, coverage);
                if out == dst {
                    return false;
                }
                surface.write_pixel(x, y, out);
            }
            Self::Mask(mask) => {
                let dst = mask.raw_byte_at(x, y);
                let gray =
                    ((299 * u32::from(ink.color.r) + 587 * u32::from(ink.color.g) + 114 * u32::from(ink.color.b) + 500)
                        / 1000) as u8;
                ink.color = Rgba8::rgba(gray, gray, gray, ink.color.a);
                ink.channels = ChannelWriteMask::ALL;
                let out = if ink.blend == BrushBlendMode::Clear {
                    if ink.lock_alpha { dst } else { (f32::from(dst) * (1.0 - ink.opacity * coverage)).round() as u8 }
                } else {
                    ink.pixel([dst, dst, dst, 255], pos, coverage)[0]
                };
                if out == dst {
                    return false;
                }
                mask.write_raw_byte(x, y, out);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::composite_layer_blend;
    use crate::color::BlendMode;
    use crate::compose::{composite_u8, composite_u8_fill};

    #[test]
    fn special_eight_fill_folds_opacity_and_coverage_into_fill_blend() {
        let dst = [180, 120, 60, 255];
        let rgb = [200, 90, 30, 255];
        let out = composite_layer_blend(BlendMode::Difference, dst, rgb, 0.25, false, [0, 0]);
        let expected_fill = composite_u8_fill(BlendMode::Difference, dst, rgb, 1.0, 0.25, 0, 0);
        let regular_lerp = composite_u8(BlendMode::Difference, dst, rgb, 0.25, 0, 0);
        assert_eq!(out, expected_fill);
        assert_ne!(out, regular_lerp);
    }
}
