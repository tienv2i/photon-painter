//! Tier 1 Clipboard & Solid Fill pixel operations (0% GUI dependencies).

use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};
use crate::engine::transform::non_transparent_bounds;

/// In-memory RGBA8 clipboard image with original document placement offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardImage {
    pub width: u32,
    pub height: u32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub rgba: Vec<u8>,
}

/// Extract the selected region (or the non-transparent painted bounds when `selection` is
/// `None`/empty) into a tightly cropped [`ClipboardImage`].
///
/// Any empty transparent margins around the copied pixels are trimmed while preserving the exact
/// document-space `(origin_x, origin_y)` of the tight bounding box. Returns `None` if there are
/// no non-transparent pixels in the target region.
pub fn copy_region_rgba(
    src: &[u8],
    doc_w: u32,
    doc_h: u32,
    selection: Option<&SelectionMask>,
) -> Option<ClipboardImage> {
    if doc_w == 0 || doc_h == 0 || src.len() != (doc_w as usize * doc_h as usize * 4) {
        return None;
    }
    let active_sel = selection.filter(|m| !m.is_empty());
    let rect = if let Some(sel) = active_sel {
        sel.bounds()?
    } else {
        non_transparent_bounds(src, doc_w, doc_h)?
    };
    if rect.is_empty() {
        return None;
    }

    let cw = rect.width();
    let ch = rect.height();
    let mut out = vec![0u8; (cw as usize) * (ch as usize) * 4];
    for y in 0..ch {
        let sy = rect.y0 + y;
        for x in 0..cw {
            let sx = rect.x0 + x;
            let s_off = (sy as usize * doc_w as usize + sx as usize) * 4;
            let d_off = (y as usize * cw as usize + x as usize) * 4;
            let sel_a = active_sel.map_or(1.0, |m| m.alpha_at(sx, sy));
            if sel_a <= 0.0 {
                continue;
            }
            let a = ((src[s_off + 3] as f32) * sel_a).round().clamp(0.0, 255.0) as u8;
            if a == 0 {
                continue;
            }
            out[d_off] = src[s_off];
            out[d_off + 1] = src[s_off + 1];
            out[d_off + 2] = src[s_off + 2];
            out[d_off + 3] = a;
        }
    }

    // Trim any transparent padding inside the selection rectangle so floating paste frames hug
    // the actual painted pixels tightly while preserving exact document placement.
    let tight = non_transparent_bounds(&out, cw, ch)?;
    if tight.x0 == 0 && tight.y0 == 0 && tight.x1 == cw && tight.y1 == ch {
        Some(ClipboardImage {
            width: cw,
            height: ch,
            origin_x: rect.x0 as i32,
            origin_y: rect.y0 as i32,
            rgba: out,
        })
    } else {
        let trimmed = extract_rgba_patch(&out, cw, tight);
        Some(ClipboardImage {
            width: tight.width(),
            height: tight.height(),
            origin_x: rect.x0 as i32 + tight.x0 as i32,
            origin_y: rect.y0 as i32 + tight.y0 as i32,
            rgba: trimmed,
        })
    }
}

/// Alpha-over composite a [`ClipboardImage`] onto `dst` at `(offset_x, offset_y)`,
/// optionally clipped by `selection` and `alpha_locked`. Returns a minimal `PixelPatchUndo`.
#[allow(clippy::too_many_arguments)]
pub fn paste_rgba_onto_layer(
    doc_id: u64,
    layer_id: u64,
    dst: &mut [u8],
    doc_w: u32,
    doc_h: u32,
    clip: &ClipboardImage,
    offset_x: i32,
    offset_y: i32,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
) -> Option<PixelPatchUndo> {
    if doc_w == 0
        || doc_h == 0
        || clip.width == 0
        || clip.height == 0
        || dst.len() != (doc_w as usize * doc_h as usize * 4)
        || clip.rgba.len() != (clip.width as usize * clip.height as usize * 4)
    {
        return None;
    }

    let x0 = offset_x.clamp(0, doc_w as i32) as u32;
    let y0 = offset_y.clamp(0, doc_h as i32) as u32;
    let x1 = (offset_x + clip.width as i32).clamp(0, doc_w as i32) as u32;
    let y1 = (offset_y + clip.height as i32).clamp(0, doc_h as i32) as u32;
    let rect = PixelRect { x0, y0, x1, y1 };
    if rect.is_empty() {
        return None;
    }

    let active_sel = selection.filter(|m| !m.is_empty());
    let before = extract_rgba_patch(dst, doc_w, rect);

    for dy in rect.y0..rect.y1 {
        let sy = (dy as i32 - offset_y) as u32;
        for dx in rect.x0..rect.x1 {
            let sx = (dx as i32 - offset_x) as u32;
            let sel_a = active_sel.map_or(1.0, |m| m.alpha_at(dx, dy));
            if sel_a <= 0.0 {
                continue;
            }
            let s_off = (sy as usize * clip.width as usize + sx as usize) * 4;
            let sa = (clip.rgba[s_off + 3] as f32 / 255.0) * sel_a;
            if sa <= 0.0 {
                continue;
            }
            let sr = clip.rgba[s_off] as f32 / 255.0;
            let sg = clip.rgba[s_off + 1] as f32 / 255.0;
            let sb = clip.rgba[s_off + 2] as f32 / 255.0;

            let d_off = (dy as usize * doc_w as usize + dx as usize) * 4;
            let dr = dst[d_off] as f32 / 255.0;
            let dg = dst[d_off + 1] as f32 / 255.0;
            let db = dst[d_off + 2] as f32 / 255.0;
            let da = dst[d_off + 3] as f32 / 255.0;

            if alpha_locked {
                if da <= 0.0 {
                    continue;
                }
                dst[d_off] = ((sr * sa + dr * (1.0 - sa)).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[d_off + 1] =
                    ((sg * sa + dg * (1.0 - sa)).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[d_off + 2] =
                    ((sb * sa + db * (1.0 - sa)).clamp(0.0, 1.0) * 255.0).round() as u8;
            } else {
                let out_a = sa + da * (1.0 - sa);
                if out_a > 1e-5 {
                    dst[d_off] = (((sr * sa + dr * da * (1.0 - sa)) / out_a).clamp(0.0, 1.0)
                        * 255.0)
                        .round() as u8;
                    dst[d_off + 1] = (((sg * sa + dg * da * (1.0 - sa)) / out_a).clamp(0.0, 1.0)
                        * 255.0)
                        .round() as u8;
                    dst[d_off + 2] = (((sb * sa + db * da * (1.0 - sa)) / out_a).clamp(0.0, 1.0)
                        * 255.0)
                        .round() as u8;
                    dst[d_off + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        }
    }

    let after = extract_rgba_patch(dst, doc_w, rect);
    if before == after {
        return None;
    }
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect,
        before,
        after,
    })
}

/// Fill active selection (or entire layer when no selection) with a solid `rgba` color,
/// respecting `alpha_locked`. Returns a minimal `PixelPatchUndo`.
#[allow(clippy::too_many_arguments)]
pub fn fill_solid_rgba(
    doc_id: u64,
    layer_id: u64,
    dst: &mut [u8],
    doc_w: u32,
    doc_h: u32,
    rgba: [u8; 4],
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
) -> Option<PixelPatchUndo> {
    if doc_w == 0 || doc_h == 0 || dst.len() != (doc_w as usize * doc_h as usize * 4) {
        return None;
    }
    let active_sel = selection.filter(|m| !m.is_empty());
    let rect = if let Some(sel) = active_sel {
        sel.bounds()?
    } else {
        PixelRect {
            x0: 0,
            y0: 0,
            x1: doc_w,
            y1: doc_h,
        }
    };
    if rect.is_empty() {
        return None;
    }

    let before = extract_rgba_patch(dst, doc_w, rect);
    let sr = rgba[0] as f32 / 255.0;
    let sg = rgba[1] as f32 / 255.0;
    let sb = rgba[2] as f32 / 255.0;
    let base_sa = rgba[3] as f32 / 255.0;

    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let sel_a = active_sel.map_or(1.0, |m| m.alpha_at(x, y));
            if sel_a <= 0.0 {
                continue;
            }
            let sa = base_sa * sel_a;
            let d_off = (y as usize * doc_w as usize + x as usize) * 4;
            let da = dst[d_off + 3] as f32 / 255.0;
            if alpha_locked {
                if da <= 0.0 {
                    continue;
                }
                let dr = dst[d_off] as f32 / 255.0;
                let dg = dst[d_off + 1] as f32 / 255.0;
                let db = dst[d_off + 2] as f32 / 255.0;
                dst[d_off] = ((sr * sa + dr * (1.0 - sa)).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[d_off + 1] =
                    ((sg * sa + dg * (1.0 - sa)).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[d_off + 2] =
                    ((sb * sa + db * (1.0 - sa)).clamp(0.0, 1.0) * 255.0).round() as u8;
            } else {
                let dr = dst[d_off] as f32 / 255.0;
                let dg = dst[d_off + 1] as f32 / 255.0;
                let db = dst[d_off + 2] as f32 / 255.0;
                let out_a = sa + da * (1.0 - sa);
                if out_a > 1e-5 {
                    dst[d_off] = (((sr * sa + dr * da * (1.0 - sa)) / out_a).clamp(0.0, 1.0)
                        * 255.0)
                        .round() as u8;
                    dst[d_off + 1] = (((sg * sa + dg * da * (1.0 - sa)) / out_a).clamp(0.0, 1.0)
                        * 255.0)
                        .round() as u8;
                    dst[d_off + 2] = (((sb * sa + db * da * (1.0 - sa)) / out_a).clamp(0.0, 1.0)
                        * 255.0)
                        .round() as u8;
                    dst[d_off + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        }
    }

    let after = extract_rgba_patch(dst, doc_w, rect);
    if before == after {
        return None;
    }
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect,
        before,
        after,
    })
}
