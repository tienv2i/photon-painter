//! Tier 1 Sparse Tiled RGBA8 Surface and Tile-Diff Undo primitives (0% GUI dependencies).

use std::collections::{BTreeSet, HashMap};

/// Edge length of a square surface tile in pixels.
pub const TILE_SIZE: u32 = 64;
/// Total number of pixels in a single tile.
pub const TILE_PIXELS: usize = (TILE_SIZE as usize) * (TILE_SIZE as usize);
/// Total byte size of an RGBA8 tile buffer.
pub const TILE_BYTES: usize = TILE_PIXELS * 4;

fn alloc_zeroed_tile() -> Box<[u8; TILE_BYTES]> {
    vec![0u8; TILE_BYTES]
        .into_boxed_slice()
        .try_into()
        .unwrap_or_else(|_| unreachable!("allocated exact TILE_BYTES length"))
}

fn is_tile_empty(tile: &[u8; TILE_BYTES]) -> bool {
    let (pixels, _) = tile.as_chunks::<4>();
    pixels.iter().all(|px| px[3] == 0)
}

/// Sparse 64×64 tiled RGBA8 pixel surface with signed document translation offset.
///
/// Tiles are keyed by signed `(tx, ty)` coordinates using Euclidean division so
/// negative coordinates map seamlessly, and fully transparent tiles are skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TiledSurface {
    offset_x: i32,
    offset_y: i32,
    tiles: HashMap<(i32, i32), Box<[u8; TILE_BYTES]>>,
}

impl Default for TiledSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl TiledSurface {
    /// Creates an empty surface at offset `(0, 0)`.
    pub fn new() -> Self {
        Self {
            offset_x: 0,
            offset_y: 0,
            tiles: HashMap::new(),
        }
    }

    /// Creates an empty surface with the specified `(offset_x, offset_y)`.
    pub fn with_offset(offset_x: i32, offset_y: i32) -> Self {
        Self {
            offset_x,
            offset_y,
            tiles: HashMap::new(),
        }
    }

    /// Returns the surface's current document offset `(offset_x, offset_y)`.
    pub fn offset(&self) -> (i32, i32) {
        (self.offset_x, self.offset_y)
    }

    /// Sets the surface's document offset `(offset_x, offset_y)`.
    pub fn set_offset(&mut self, offset_x: i32, offset_y: i32) {
        self.offset_x = offset_x;
        self.offset_y = offset_y;
    }

    /// Translates the surface's document offset by `(dx, dy)`.
    pub fn translate(&mut self, dx: i32, dy: i32) {
        self.offset_x = self.offset_x.saturating_add(dx);
        self.offset_y = self.offset_y.saturating_add(dy);
    }

    /// Returns the number of currently allocated tiles.
    pub fn allocated_tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// Returns the total pixel buffer memory held by allocated tiles in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.tiles.len() * TILE_BYTES
    }

    /// Returns `true` when no tiles are allocated.
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Builds a sparse `TiledSurface` from a flat `width × height` RGBA8 buffer,
    /// skipping any tile whose pixels are all transparent (`alpha == 0`).
    pub fn from_flat_rgba(width: u32, height: u32, rgba: &[u8]) -> Self {
        let mut surface = Self::new();
        let expected_len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if width == 0 || height == 0 || rgba.len() < expected_len {
            return surface;
        }

        let tiles_x = width.div_ceil(TILE_SIZE);
        let tiles_y = height.div_ceil(TILE_SIZE);
        let src_stride = (width as usize) * 4;
        let tile_stride = (TILE_SIZE as usize) * 4;

        for ty in 0..tiles_y {
            let y0 = (ty * TILE_SIZE) as usize;
            let y1 = (((ty + 1) * TILE_SIZE).min(height)) as usize;
            for tx in 0..tiles_x {
                let x0 = (tx * TILE_SIZE) as usize;
                let x1 = (((tx + 1) * TILE_SIZE).min(width)) as usize;
                let row_bytes = (x1 - x0) * 4;

                let has_opaque = (y0..y1).any(|y| {
                    let off = y * src_stride + x0 * 4;
                    let (pixels, _) = rgba[off..off + row_bytes].as_chunks::<4>();
                    pixels.iter().any(|px| px[3] > 0)
                });
                if !has_opaque {
                    continue;
                }

                let mut tile = alloc_zeroed_tile();
                for y in y0..y1 {
                    let src_off = y * src_stride + x0 * 4;
                    let dst_off = (y - y0) * tile_stride;
                    tile[dst_off..dst_off + row_bytes]
                        .copy_from_slice(&rgba[src_off..src_off + row_bytes]);
                }
                surface.tiles.insert((tx as i32, ty as i32), tile);
            }
        }

        surface
    }

    /// Renders the surface into a flat `width × height` RGBA8 buffer `[0..width, 0..height)`,
    /// honoring `(offset_x, offset_y)` without mutating or clipping out-of-bounds tiles.
    pub fn to_flat_rgba(&self, width: u32, height: u32) -> Vec<u8> {
        let total_bytes = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        let mut out = vec![0u8; total_bytes];
        if width == 0 || height == 0 {
            return out;
        }

        let dst_stride = (width as usize) * 4;
        let tile_stride = (TILE_SIZE as usize) * 4;
        let ts = TILE_SIZE as i64;
        let w = width as i64;
        let h = height as i64;

        for (&(tx, ty), tile) in &self.tiles {
            let tile_x0 = (tx as i64) * ts + (self.offset_x as i64);
            let tile_y0 = (ty as i64) * ts + (self.offset_y as i64);
            let x0 = tile_x0.max(0);
            let y0 = tile_y0.max(0);
            let x1 = (tile_x0 + ts).min(w);
            let y1 = (tile_y0 + ts).min(h);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }

            let src_x0 = (x0 - tile_x0) as usize;
            let copy_bytes = ((x1 - x0) as usize) * 4;
            for doc_y in y0..y1 {
                let src_y = (doc_y - tile_y0) as usize;
                let src_off = src_y * tile_stride + src_x0 * 4;
                let dst_off = (doc_y as usize) * dst_stride + (x0 as usize) * 4;
                out[dst_off..dst_off + copy_bytes]
                    .copy_from_slice(&tile[src_off..src_off + copy_bytes]);
            }
        }

        out
    }

    fn doc_to_tile_coord(&self, doc_x: i32, doc_y: i32) -> ((i32, i32), usize) {
        let lx = (doc_x as i64) - (self.offset_x as i64);
        let ly = (doc_y as i64) - (self.offset_y as i64);
        let ts = TILE_SIZE as i64;
        let tx = lx.div_euclid(ts) as i32;
        let ty = ly.div_euclid(ts) as i32;
        let px = lx.rem_euclid(ts) as usize;
        let py = ly.rem_euclid(ts) as usize;
        let byte_off = (py * (TILE_SIZE as usize) + px) * 4;
        ((tx, ty), byte_off)
    }

    /// Reads the RGBA8 pixel at document coordinates `(doc_x, doc_y)`.
    pub fn get_pixel(&self, doc_x: i32, doc_y: i32) -> [u8; 4] {
        let (coord, off) = self.doc_to_tile_coord(doc_x, doc_y);
        match self.tiles.get(&coord) {
            Some(tile) => [tile[off], tile[off + 1], tile[off + 2], tile[off + 3]],
            None => [0, 0, 0, 0],
        }
    }

    /// Writes an RGBA8 pixel at document coordinates `(doc_x, doc_y)`.
    ///
    /// Allocates a new tile only when `rgba[3] > 0` or the target tile already exists.
    pub fn set_pixel(&mut self, doc_x: i32, doc_y: i32, rgba: [u8; 4]) {
        let (coord, off) = self.doc_to_tile_coord(doc_x, doc_y);
        if let Some(tile) = self.tiles.get_mut(&coord) {
            tile[off..off + 4].copy_from_slice(&rgba);
        } else if rgba[3] > 0 {
            let mut tile = alloc_zeroed_tile();
            tile[off..off + 4].copy_from_slice(&rgba);
            self.tiles.insert(coord, tile);
        }
    }

    /// Returns the inclusive-exclusive bounding rectangle `(x0, y0, x1, y1)` in document
    /// coordinates covering all allocated tiles, or `None` if no tiles are allocated.
    pub fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let mut iter = self.tiles.keys().copied();
        let (first_tx, first_ty) = iter.next()?;
        let mut min_tx = first_tx;
        let mut max_tx = first_tx;
        let mut min_ty = first_ty;
        let mut max_ty = first_ty;

        for (tx, ty) in iter {
            min_tx = min_tx.min(tx);
            max_tx = max_tx.max(tx);
            min_ty = min_ty.min(ty);
            max_ty = max_ty.max(ty);
        }

        let ts = TILE_SIZE as i32;
        let x0 = min_tx.saturating_mul(ts).saturating_add(self.offset_x);
        let y0 = min_ty.saturating_mul(ts).saturating_add(self.offset_y);
        let x1 = max_tx
            .saturating_add(1)
            .saturating_mul(ts)
            .saturating_add(self.offset_x);
        let y1 = max_ty
            .saturating_add(1)
            .saturating_mul(ts)
            .saturating_add(self.offset_y);
        Some((x0, y0, x1, y1))
    }

    /// Returns the tight non-transparent pixel bounding rectangle `(x0, y0, x1, y1)` in
    /// document coordinates, or `None` if no pixel has `alpha > 0`.
    pub fn tight_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let ts = TILE_SIZE as i32;
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for (&(tx, ty), tile) in &self.tiles {
            let base_x = tx.saturating_mul(ts).saturating_add(self.offset_x);
            let base_y = ty.saturating_mul(ts).saturating_add(self.offset_y);
            for ly in 0..TILE_SIZE as usize {
                let row = ly * (TILE_SIZE as usize) * 4;
                for lx in 0..TILE_SIZE as usize {
                    if tile[row + lx * 4 + 3] > 0 {
                        let gx = base_x.saturating_add(lx as i32);
                        let gy = base_y.saturating_add(ly as i32);
                        min_x = min_x.min(gx);
                        min_y = min_y.min(gy);
                        max_x = max_x.max(gx);
                        max_y = max_y.max(gy);
                    }
                }
            }
        }
        if min_x <= max_x && min_y <= max_y {
            Some((
                min_x,
                min_y,
                max_x.saturating_add(1),
                max_y.saturating_add(1),
            ))
        } else {
            None
        }
    }

    /// Builds a sparse `TiledSurface` from a flat `width × height` RGBA8 buffer placed at
    /// document offset `(offset_x, offset_y)`, skipping fully transparent tiles.
    pub fn from_flat_rgba_at(
        offset_x: i32,
        offset_y: i32,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Self {
        let mut surface = Self::from_flat_rgba(width, height, rgba);
        surface.offset_x = offset_x;
        surface.offset_y = offset_y;
        surface
    }

    /// Writes a canvas-space rectangle `[x0..x1, y0..y1)` from a flat `canvas_w`-wide RGBA8 buffer
    /// into this surface **without modifying any out-of-bounds tiles**.
    pub fn write_canvas_rect(
        &mut self,
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
        canvas_w: u32,
        canvas_rgba: &[u8],
    ) {
        if x1 <= x0 || y1 <= y0 || canvas_w == 0 {
            return;
        }
        let stride = canvas_w as usize * 4;
        for y in y0..y1 {
            let row_base = y as usize * stride;
            for x in x0..x1 {
                let off = row_base + x as usize * 4;
                if off + 4 <= canvas_rgba.len() {
                    let px = [
                        canvas_rgba[off],
                        canvas_rgba[off + 1],
                        canvas_rgba[off + 2],
                        canvas_rgba[off + 3],
                    ];
                    self.set_pixel(x as i32, y as i32, px);
                }
            }
        }
        self.prune_empty_tiles();
    }

    /// Exports the tight non-empty bounding box `(x0, y0, width, height, rgba)` in document space,
    /// preserving all out-of-bounds pixels (e.g. for lossless OpenRaster `.ora` export).
    pub fn to_tight_flat_rgba(&self) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
        let (x0, y0, x1, y1) = self.bounds()?;
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let w = (x1 - x0) as u32;
        let h = (y1 - y0) as u32;
        let mut shifted = self.clone();
        shifted.offset_x = self.offset_x.saturating_sub(x0);
        shifted.offset_y = self.offset_y.saturating_sub(y0);
        let rgba = shifted.to_flat_rgba(w, h);
        Some((x0, y0, w, h, rgba))
    }

    /// Drops any allocated tile whose pixels are all transparent (`alpha == 0`).
    pub fn prune_empty_tiles(&mut self) {
        self.tiles.retain(|_, tile| !is_tile_empty(tile));
    }
}

/// Before/after snapshot of a single changed tile for [`TileDiffUndo`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileDiffEntry {
    pub coord: (i32, i32),
    pub before: Option<Box<[u8; TILE_BYTES]>>,
    pub after: Option<Box<[u8; TILE_BYTES]>>,
}

/// Compact tile-granular undo/redo delta between two [`TiledSurface`] states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileDiffUndo {
    pub before_offset: (i32, i32),
    pub after_offset: (i32, i32),
    pub entries: Vec<TileDiffEntry>,
}

impl TileDiffUndo {
    /// Computes the minimal tile diff from `before` to `after`.
    pub fn compute(before: &TiledSurface, after: &TiledSurface) -> Self {
        let mut coords: BTreeSet<(i32, i32)> = before.tiles.keys().copied().collect();
        coords.extend(after.tiles.keys().copied());

        let mut entries = Vec::new();
        for coord in coords {
            let b = before.tiles.get(&coord);
            let a = after.tiles.get(&coord);
            if b != a {
                entries.push(TileDiffEntry {
                    coord,
                    before: b.cloned(),
                    after: a.cloned(),
                });
            }
        }

        Self {
            before_offset: before.offset(),
            after_offset: after.offset(),
            entries,
        }
    }

    /// Returns `true` when neither the offset nor any tile changed.
    pub fn is_empty(&self) -> bool {
        self.before_offset == self.after_offset && self.entries.is_empty()
    }

    /// Applies the forward (`after`) state onto `surface`.
    pub fn apply_redo(&self, surface: &mut TiledSurface) {
        surface.set_offset(self.after_offset.0, self.after_offset.1);
        for entry in &self.entries {
            match &entry.after {
                Some(tile) => {
                    surface.tiles.insert(entry.coord, tile.clone());
                }
                None => {
                    surface.tiles.remove(&entry.coord);
                }
            }
        }
    }

    /// Reverts `surface` back to the `before` state.
    pub fn apply_undo(&self, surface: &mut TiledSurface) {
        surface.set_offset(self.before_offset.0, self.before_offset.1);
        for entry in &self.entries {
            match &entry.before {
                Some(tile) => {
                    surface.tiles.insert(entry.coord, tile.clone());
                }
                None => {
                    surface.tiles.remove(&entry.coord);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_flat_and_to_flat_roundtrip_skips_empty_tiles() {
        // 192x128 spans a 3x2 grid of 64x64 tiles (6 tiles total).
        let (w, h) = (192u32, 128u32);
        let mut flat = vec![0u8; (w as usize) * (h as usize) * 4];

        // Paint only in tile (0, 0) and tile (2, 1), leaving 4 tiles completely transparent.
        let p1 = (10usize * w as usize + 12) * 4;
        flat[p1..p1 + 4].copy_from_slice(&[255, 40, 20, 255]);
        let p2 = (100usize * w as usize + 180) * 4;
        flat[p2..p2 + 4].copy_from_slice(&[10, 200, 120, 180]);

        let surface = TiledSurface::from_flat_rgba(w, h, &flat);
        assert_eq!(surface.allocated_tile_count(), 2);
        assert_eq!(surface.memory_bytes(), 2 * TILE_BYTES);
        assert!(!surface.is_empty());
        assert_eq!(surface.get_pixel(12, 10), [255, 40, 20, 255]);
        assert_eq!(surface.get_pixel(180, 100), [10, 200, 120, 180]);
        assert_eq!(surface.get_pixel(80, 20), [0, 0, 0, 0]);

        let roundtrip = surface.to_flat_rgba(w, h);
        assert_eq!(roundtrip, flat);
    }

    #[test]
    fn translate_preserves_out_of_bounds_pixels_when_moved_back() {
        let (w, h) = (64u32, 64u32);
        let mut surface = TiledSurface::new();
        surface.set_pixel(5, 8, [10, 20, 30, 255]);
        surface.set_pixel(-12, -3, [40, 50, 60, 200]);

        assert_eq!(surface.allocated_tile_count(), 2);
        assert_eq!(surface.bounds(), Some((-64, -64, 64, 64)));
        assert_eq!(surface.get_pixel(-12, -3), [40, 50, 60, 200]);

        // Move far outside [0..64, 0..64) so all pixels are out-of-bounds of the viewport.
        surface.translate(-200, -200);
        assert_eq!(surface.offset(), (-200, -200));
        let empty_view = surface.to_flat_rgba(w, h);
        assert!(empty_view.iter().all(|&b| b == 0));

        // Move back by the exact opposite delta and verify pixels are intact.
        surface.translate(200, 200);
        assert_eq!(surface.offset(), (0, 0));
        assert_eq!(surface.get_pixel(5, 8), [10, 20, 30, 255]);
        assert_eq!(surface.get_pixel(-12, -3), [40, 50, 60, 200]);

        let view = surface.to_flat_rgba(w, h);
        let idx = (8usize * w as usize + 5) * 4;
        assert_eq!(&view[idx..idx + 4], &[10, 20, 30, 255]);

        // Moving the negative-coord pixel into [0..64, 0..64) makes it visible in flat render.
        surface.translate(20, 10);
        assert_eq!(surface.get_pixel(8, 7), [40, 50, 60, 200]);
        let shifted_view = surface.to_flat_rgba(w, h);
        let shifted_idx = (7usize * w as usize + 8) * 4;
        assert_eq!(
            &shifted_view[shifted_idx..shifted_idx + 4],
            &[40, 50, 60, 200]
        );
    }

    #[test]
    fn tile_diff_undo_and_redo_roundtrip() {
        let mut before = TiledSurface::new();
        before.set_pixel(10, 10, [100, 110, 120, 255]);
        before.set_pixel(70, 10, [10, 20, 30, 255]);

        let empty_diff = TileDiffUndo::compute(&before, &before);
        assert!(empty_diff.is_empty());

        let mut after = before.clone();
        // Modify tile (0, 0), delete tile (1, 0), allocate tile (-1, -1), and shift offset.
        after.set_pixel(10, 10, [255, 0, 0, 255]);
        after.set_pixel(70, 10, [0, 0, 0, 0]);
        after.prune_empty_tiles();
        after.set_pixel(-5, -5, [0, 255, 0, 255]);
        after.translate(12, -7);

        let diff = TileDiffUndo::compute(&before, &after);
        assert!(!diff.is_empty());
        assert_eq!(diff.entries.len(), 3);
        assert_eq!(diff.before_offset, (0, 0));
        assert_eq!(diff.after_offset, (12, -7));

        let mut working = after.clone();
        diff.apply_undo(&mut working);
        assert_eq!(working, before);

        diff.apply_redo(&mut working);
        assert_eq!(working, after);
    }

    #[test]
    fn prune_empty_tiles_releases_memory() {
        let mut surface = TiledSurface::new();
        // Writing a transparent pixel onto an unallocated tile does not allocate.
        surface.set_pixel(15, 15, [0, 0, 0, 0]);
        assert!(surface.is_empty());
        assert_eq!(surface.allocated_tile_count(), 0);
        assert_eq!(surface.memory_bytes(), 0);

        // Writing an opaque pixel allocates the tile.
        surface.set_pixel(15, 15, [200, 100, 50, 255]);
        surface.set_pixel(100, 100, [10, 20, 30, 128]);
        assert_eq!(surface.allocated_tile_count(), 2);
        assert_eq!(surface.memory_bytes(), 2 * TILE_BYTES);

        // Clearing the pixel leaves the tile allocated until pruned.
        surface.set_pixel(15, 15, [0, 0, 0, 0]);
        assert_eq!(surface.allocated_tile_count(), 2);

        surface.prune_empty_tiles();
        assert_eq!(surface.allocated_tile_count(), 1);
        assert_eq!(surface.memory_bytes(), TILE_BYTES);
        assert_eq!(surface.get_pixel(100, 100), [10, 20, 30, 128]);
        assert_eq!(surface.bounds(), Some((64, 64, 128, 128)));

        surface.set_pixel(100, 100, [0, 0, 0, 0]);
        surface.prune_empty_tiles();
        assert!(surface.is_empty());
        assert_eq!(surface.allocated_tile_count(), 0);
        assert_eq!(surface.memory_bytes(), 0);
        assert_eq!(surface.bounds(), None);
    }

    #[test]
    fn move_out_of_bounds_and_back_preserves_all_pixels_without_cropping() {
        let w = 16u32;
        let h = 16u32;
        let mut flat = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                flat[off] = (x * 15) as u8;
                flat[off + 1] = (y * 15) as u8;
                flat[off + 2] = 200;
                flat[off + 3] = 255;
            }
        }
        let mut surface = TiledSurface::from_flat_rgba(w, h, &flat);
        surface.translate(-10, -8);
        let clipped_view = surface.to_flat_rgba(w, h);
        assert_eq!(&clipped_view[(15usize) * 4..][..4], &[0, 0, 0, 0]);

        surface.translate(10, 8);
        let restored = surface.to_flat_rgba(w, h);
        assert_eq!(restored, flat);
    }

    #[test]
    fn write_canvas_rect_preserves_out_of_bounds_tiles() {
        let mut surface = TiledSurface::new();
        surface.set_pixel(-5, 3, [10, 20, 30, 255]);
        surface.set_pixel(2, 2, [40, 50, 60, 255]);
        let mut canvas = surface.to_flat_rgba(8, 8);
        let off = (2 * 8 + 2) * 4;
        canvas[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
        surface.write_canvas_rect(2, 2, 3, 3, 8, &canvas);
        assert_eq!(surface.get_pixel(2, 2), [255, 0, 0, 255]);
        assert_eq!(surface.get_pixel(-5, 3), [10, 20, 30, 255]);
    }
}
