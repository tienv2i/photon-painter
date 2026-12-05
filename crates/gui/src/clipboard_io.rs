//! Unified Internal + OS System Clipboard for RGBA8 images (`arboard`).
//!
//! - Copying writes both the internal [`ClipboardImage`] (preserving exact `(origin_x, origin_y)`
//!   for `Paste in Place` / `Paste into Selection`) AND pushes straight RGBA8 to the OS clipboard
//!   so users can paste directly into other desktop applications.
//! - Pasting checks the OS clipboard first (if the OS image differs from what we last wrote, it
//!   adopts the external image from another app); otherwise it returns our internal clipboard with
//!   preserved origin coordinates.

use std::borrow::Cow;

use painter_core::engine::ClipboardImage;

#[derive(Default)]
pub struct AppClipboard {
    internal: Option<ClipboardImage>,
    /// Fingerprint of the last image we pushed to the OS clipboard `(w, h, len, first_16_hash)`.
    last_pushed_sig: Option<(u32, u32, usize, u64)>,
}

fn rgba_sig(w: u32, h: u32, bytes: &[u8]) -> (u32, u32, usize, u64) {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    // Sample up to 64 evenly spaced bytes for O(1) change detection
    let step = (bytes.len() / 64).max(1);
    let mut i = 0usize;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        i += step;
    }
    (w, h, bytes.len(), hash)
}

impl AppClipboard {
    /// Store `clip` in internal clipboard and attempt to publish it to the OS clipboard.
    pub fn set_image(&mut self, clip: ClipboardImage) {
        let sig = rgba_sig(clip.width, clip.height, &clip.rgba);
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let img = arboard::ImageData {
                width: clip.width as usize,
                height: clip.height as usize,
                bytes: Cow::Borrowed(&clip.rgba),
            };
            if cb.set_image(img).is_ok() {
                self.last_pushed_sig = Some(sig);
            }
        }
        self.internal = Some(clip);
    }

    /// Retrieve an image from the OS clipboard (if externally updated) or internal clipboard.
    pub fn get_image(&mut self) -> Option<ClipboardImage> {
        if let Ok(mut cb) = arboard::Clipboard::new()
            && let Ok(img) = cb.get_image()
            && img.width > 0
            && img.height > 0
        {
            let w = img.width as u32;
            let h = img.height as u32;
            let expected = (w as usize).saturating_mul(h as usize).saturating_mul(4);
            if img.bytes.len() == expected {
                let sig = rgba_sig(w, h, &img.bytes);
                if self.last_pushed_sig == Some(sig)
                    && let Some(ref internal) = self.internal
                {
                    return Some(internal.clone());
                }
                let ext = ClipboardImage {
                    width: w,
                    height: h,
                    origin_x: 0,
                    origin_y: 0,
                    rgba: img.bytes.into_owned(),
                };
                self.internal = Some(ext.clone());
                self.last_pushed_sig = Some(sig);
                return Some(ext);
            }
        }
        self.internal.clone()
    }

    /// Returns `true` if the OS clipboard currently holds an image different from the last image
    /// pushed by this application (e.g. a screenshot or image copied from another app).
    pub fn has_external_image_update(&self) -> bool {
        if let Ok(mut cb) = arboard::Clipboard::new()
            && let Ok(img) = cb.get_image()
            && img.width > 0
            && img.height > 0
        {
            let w = img.width as u32;
            let h = img.height as u32;
            let expected = (w as usize).saturating_mul(h as usize).saturating_mul(4);
            if img.bytes.len() == expected {
                let sig = rgba_sig(w, h, &img.bytes);
                return self.last_pushed_sig != Some(sig);
            }
        }
        false
    }

    /// True if an internal clipboard image is currently cached.
    #[allow(dead_code)]
    pub fn has_internal(&self) -> bool {
        self.internal.is_some()
    }
}
