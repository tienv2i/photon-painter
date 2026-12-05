//! Tier 1 Document Channels & Channel View Compositor (0% GUI dependencies).
//!
//! Supports:
//! - Derived component views (`RGB` Composite, `Red`, `Green`, `Blue`, `Alpha`)
//! - Multi-channel visibility filtering & single-channel grayscale isolation
//! - Extracting any channel (or luminosity) as an 8-bit `SelectionMask` or grayscale layer
//! - Document-owned `SavedChannel` (saved alpha channels with colored overlay support)

/// A document-owned saved alpha channel (e.g. saved selection `"Alpha 1"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedChannel {
    pub id: u64,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub mask: Vec<u8>,
    pub overlay_color: [u8; 3],
    pub overlay_opacity: u8,
    pub visible: bool,
}

impl SavedChannel {
    pub fn new(id: u64, name: impl Into<String>, width: u32, height: u32, mask: Vec<u8>) -> Self {
        let len = (width as usize) * (height as usize);
        let mut normalized = mask;
        normalized.resize(len, 0);
        Self {
            id,
            name: name.into(),
            width,
            height,
            mask: normalized,
            overlay_color: [220, 48, 48],
            overlay_opacity: 50,
            visible: false,
        }
    }
}

/// Render a channel-filtered view of `composite_rgba`:
/// - If `solo_channel` is `Some(0..=3)`, outputs crisp grayscale of that channel (`[v, v, v, 255]`).
/// - Otherwise filters RGB/Alpha by `visible: [bool; 4]`.
pub fn render_channel_view_rgba(
    composite_rgba: &[u8],
    visible: [bool; 4],
    solo_channel: Option<usize>,
) -> Vec<u8> {
    let mut out = vec![0u8; composite_rgba.len()];
    if let Some(ch) = solo_channel {
        let c = ch.min(3);
        for (src, dst) in composite_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<4>().0.iter_mut())
        {
            let v = src[c];
            *dst = [v, v, v, 255];
        }
        return out;
    }

    for (src, dst) in composite_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        dst[0] = if visible[0] { src[0] } else { 0 };
        dst[1] = if visible[1] { src[1] } else { 0 };
        dst[2] = if visible[2] { src[2] } else { 0 };
        dst[3] = if visible[3] { src[3] } else { 255 };
    }
    out
}

/// Extract an 8-bit grayscale mask from `composite_rgba` for:
/// - `None`: RGB luminosity (`30/59/11`, Patchy standard) premultiplied over white
/// - `Some(0..=2)`: Red, Green, or Blue component over white
/// - `Some(3)`: Alpha channel
pub fn extract_channel_mask(composite_rgba: &[u8], channel: Option<usize>) -> Vec<u8> {
    let px_count = composite_rgba.len() / 4;
    let mut mask = vec![0u8; px_count];
    for (i, px) in composite_rgba.as_chunks::<4>().0.iter().enumerate() {
        mask[i] = match channel {
            None => {
                let a = px[3] as u32;
                let r = (px[0] as u32 * a + 255 * (255 - a)) / 255;
                let g = (px[1] as u32 * a + 255 * (255 - a)) / 255;
                let b = (px[2] as u32 * a + 255 * (255 - a)) / 255;
                ((r * 30 + g * 59 + b * 11) / 100).min(255) as u8
            }
            Some(c @ 0..=2) => {
                let a = px[3] as u32;
                ((px[c] as u32 * a + 255 * (255 - a)) / 255).min(255) as u8
            }
            Some(_) => px[3],
        };
    }
    mask
}

/// Convert an 8-bit grayscale channel mask into an opaque RGBA8 layer buffer (`[v, v, v, 255]`).
pub fn channel_mask_to_grayscale_rgba(mask: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; mask.len() * 4];
    for (&v, dst) in mask.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        *dst = [v, v, v, 255];
    }
    out
}

/// Render a [`SavedChannel`] as a translucent colored overlay RGBA8 buffer (masked-out or selected tint).
pub fn render_saved_channel_overlay_rgba(ch: &SavedChannel) -> Vec<u8> {
    let mut out = vec![0u8; ch.mask.len() * 4];
    let max_a = ((ch.overlay_opacity.min(100) as u32) * 255) / 100;
    for (&m, dst) in ch.mask.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        // Show selected (white) area with colored tint, matching alpha-channel overlay preview
        let a = ((m as u32 * max_a) / 255).min(255) as u8;
        *dst = [
            ch.overlay_color[0],
            ch.overlay_color[1],
            ch.overlay_color[2],
            a,
        ];
    }
    out
}
