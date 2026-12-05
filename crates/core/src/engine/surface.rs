//! Reusable Tier 1 Pixel Surface, Dirty Rect, and lightweight Patch Undo primitives.
//!
//! Zero GUI dependencies: shared across GUI live painting, Headless, CLI, and MCP automation.

/// Inclusive-exclusive integer pixel rectangle `[x0..x1, y0..y1)` inside a surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl PixelRect {
    pub fn from_clamped(
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        let cx0 = x0.clamp(0, width as i32) as u32;
        let cy0 = y0.clamp(0, height as i32) as u32;
        let cx1 = x1.clamp(0, width as i32) as u32;
        let cy1 = y1.clamp(0, height as i32) as u32;
        if cx1 > cx0 && cy1 > cy0 {
            Some(Self {
                x0: cx0,
                y0: cy0,
                x1: cx1,
                y1: cy1,
            })
        } else {
            None
        }
    }

    pub const fn width(self) -> u32 {
        self.x1.saturating_sub(self.x0)
    }

    pub const fn height(self) -> u32 {
        self.y1.saturating_sub(self.y0)
    }

    pub const fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub fn union_opt(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        match (a, b) {
            (Some(x), Some(y)) => Some(x.union(y)),
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => None,
        }
    }
}

/// Lightweight dirty-region pixel patch for Undo / Redo (avoids cloning full 4K buffers per stroke).
#[derive(Debug, Clone)]
pub struct PixelPatchUndo {
    pub doc_id: u64,
    pub layer_id: u64,
    pub rect: PixelRect,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

/// Extract a tightly-packed RGBA8 sub-rectangle from a full `width × height` RGBA8 buffer.
pub fn extract_rgba_patch(full: &[u8], width: u32, rect: PixelRect) -> Vec<u8> {
    let pw = rect.width() as usize;
    let ph = rect.height() as usize;
    let mut patch = vec![0u8; pw * ph * 4];
    let stride = (width as usize) * 4;
    let row_bytes = pw * 4;
    for row in 0..ph {
        let src_y = (rect.y0 as usize) + row;
        let src_off = src_y * stride + (rect.x0 as usize) * 4;
        let dst_off = row * row_bytes;
        patch[dst_off..dst_off + row_bytes].copy_from_slice(&full[src_off..src_off + row_bytes]);
    }
    patch
}

/// Blit a tightly-packed RGBA8 sub-rectangle back into a full `width × height` RGBA8 buffer.
pub fn apply_rgba_patch(full: &mut [u8], width: u32, rect: PixelRect, patch: &[u8]) {
    let pw = rect.width() as usize;
    let ph = rect.height() as usize;
    let stride = (width as usize) * 4;
    let row_bytes = pw * 4;
    if patch.len() != ph * row_bytes {
        return;
    }
    for row in 0..ph {
        let dst_y = (rect.y0 as usize) + row;
        let dst_off = dst_y * stride + (rect.x0 as usize) * 4;
        let src_off = row * row_bytes;
        full[dst_off..dst_off + row_bytes].copy_from_slice(&patch[src_off..src_off + row_bytes]);
    }
}
