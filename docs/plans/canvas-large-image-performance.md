# Canvas / Large-Image Performance Plan

Status: **Phase 1 landed.** Phase 2/3 remain open.

Landed in this change: OS "Open With" / argv file opening, single-instance forwarding of open
requests, installer MIME scoping, and the full Phase 1 performance work described under
[Phase 1 — landed](#phase-1--landed). Everything not listed there is still open.

## Current architecture

- `PainterGuiApp::layer_pixels` holds one uncompressed RGBA8 buffer at full document size for
  every layer (`crates/gui/src/app.rs`). `layer_textures` mirrors each of them as a full-size
  GPU texture.
- The display path picks one of three renderers per document, in this order:
  1. **Oversized** (`width|height > max_texture_side`) — draw the checkerboard plus a notice.
     The document is never uploaded, so `egui_glow` cannot assert.
  2. **Live effects** — any visible transparency/filter/transform mask or plugin preview:
     `layer_effect_texture()` → `composite_with_layer_effects()` on the CPU into one cached
     texture.
  3. **Plain stack** (`is_plain_stack()`) — only Paint/Clone layers, Normal blend, 100% fill,
     no groups/masks/fills. Draw one mesh per layer and let the GPU alpha-blend them.
  4. **Everything else** — `doc_display_composite_texture()`: one flattened CPU composite,
     cached by pixel revision. This is the path that makes blend modes, fills, groups and
     masks actually visible.
- Both caches are keyed by a **pixel revision counter** plus a cheap style hash, never by
  hashing pixel buffers.
- Document dimensions are allowed up to 30000 x 30000 (`crates/ui-components/src/new_document.rs`,
  `crates/core/src/lib.rs`); such documents take the oversized fallback.

## Measurements

Before (temporary probe, optimized profile):

| Operation | Time |
|---|---|
| `composite_with_layer_effects`, 1024², one layer | 26 ms |
| 2048², one layer | 109 ms |
| 4096², one layer | 434 ms |
| 2048² with Gaussian-blur mask | 460 ms |
| Hash one 2048² RGBA buffer with `DefaultHasher` | 3.4 ms |
| `BrushStrokeSession::begin`, 2048² | 4.0 ms |
| memcpy 2048² (reference) | 0.077 ms |

After the fast-path rewrite (release, two opaque Normal layers, `black_box`-protected):

| Size | Before | After | Speed-up |
|---|---|---|---|
| 1024² | 26 ms | 4.0 ms | 6.5x |
| 2048² | 109 ms | 13.3 ms | 8.2x |
| 4096² | 434 ms | 68.5 ms | 6.3x |

Normal/opaque dropped from **~27 ms/MP to ~3.5 ms/MP**. Non-Normal blend modes are unchanged
at ~37 ms/MP because they still run the full per-pixel blend math; they now run only when pixels
change, not every frame.

Idle cost: with a 4096² document open and nothing happening, the process consumed **0 CPU ticks
over 10 s**. Previously marching ants forced a full recomposite every 60 ms.

## Phase 1 — landed

1. **GPU texture size guard.** `max_texture_side` is queried from the GL context at startup
   (`query_max_texture_side`) and mirrors the `egui_glow` assertion. Oversized documents render
   a notice instead of panicking; `reupload_layer_texture_full` also refuses to upload a texture
   past the limit.
2. **Blend modes / groups / fills now render.** The old per-layer mesh only set a tint alpha, so
   `blend_mode` was silently ignored (red multiply over blue drew pure red). Documents that are
   not a plain stack now go through a cached flattened composite. Covered by
   `display_selector_flattens_blends_groups_and_oversized_docs`.
3. **Channel View cached by revision.** No longer recomposites and re-uploads the whole document
   per frame; marching-ants repaints reuse the texture.
4. **Pixel revision counter replaces full-buffer hashing.** `doc_pixel_revisions` is bumped at
   every mutation site via `note_doc_pixels_changed`; `layer_effect_texture`, the display
   composite and the Channel View cache all key on it. `doc_style_key` captures everything that
   changes compositing without touching pixels. Removed ~17 ms/frame of hashing for five 2048²
   layers.
5. **`composite_with_layer_effects` fast paths.** Borrowed slices via `Cow` (no per-layer copy in
   the common case), memcpy-equivalent path for Normal + opaque, u8 blending instead of three
   f32 divisions per pixel, skipped empty rows, and cached mask-effect outputs. Output is
   byte-identical to the old implementation — `fast_paths_match_reference_pixel_for_pixel`
   compares against a reference copy of the original loop.
6. **Viewport-clamped configurable grid.** `paint_configurable_grid` now iterates only the
   visible document rect; Dots mode on a 30000px document no longer emits ~90k rectangles/frame.
7. **Per-document cleanup on close.** `release_document_resources` drops views, selections, saved
   channels, quick-mask textures, history and cached composites; `prune_layer_resources` (called
   each frame) deletes layer buffers/textures for layers that no longer exist. Wired into every
   `CloseDocument` dispatch site. Covered by
   `closing_a_document_releases_its_buffers_and_caches`.
8. **Eyedropper cache keyed by revision.** No longer returns stale colour after an edit.
9. **`composite_doc_buffer` borrows instead of cloning.** It no longer routes through
   `build_doc_layer_buffers` (which cloned every layer) and now uses the same compositor as the
   display path, so copy-merged / eyedropper / magic-wand / flatten agree with what is on screen.

## P1 — still open

- `UndoDelta::DocumentGeometry` retains full before/after buffers for every layer plus the live
  copy — three full copies per layer per resize. Use tile diffs.
- `build_doc_layer_buffers()` still clones for Copy Merged, ORA export and similar paths that
  need owned output. Stream tiles instead.
- `BrushStrokeSession` keeps a full-document snapshot plus a full `f32` coverage buffer
  (8 bytes/pixel) for the whole stroke. Use dirty-rect snapshots and sparse tile coverage.
- `update_layer_texture_partial()` ignores missing textures, so the first frame of a stroke can
  upload the whole layer. Create the texture when the stroke begins.

## P2 — still open

- `canvas_texture_options()` uses Linear minification with no mipmaps, causing shimmer at zoom
  < 100%. Do not simply set `mipmap_mode`: egui-glow regenerates mipmaps on every `set_partial`.
  Use a separate downscaled proxy texture rebuilt lazily.
- Coalesce pointer samples and defer heavy cache work until pointer-up / debounce.
- Add drag-and-drop file opening via the existing Tier 2 `comp_egui_kit::poll_file_drop` helper.
- Non-Normal blend modes are still ~37 ms/MP. SIMD-friendly u8 math or a GPU blend pass would
  remove the last CPU hotspot for those documents.

## Implementation phases

1. ~~Texture-size guard, revision counters for effect/channel textures, cached Channel View,
   clipped grid, resource cleanup on close, drop/argv file opening.~~ **Done.**
2. Tile-based compositor with empty-tile skip, borrowed-slice API, tile-diff undo, sparse brush
   snapshots.
3. Downscaled display proxy and mipmap-correct minification.

## Acceptance targets

| Target | Status |
|---|---|
| 2048² / 8 layers / blur mask: interaction under 16 ms/frame | Partial — plain stacks hit it; blend-mode documents still composite on change |
| 4096² full composite under 100 ms | **Met** — 68.5 ms (was 434 ms) |
| Five 4096² tabs open under ~2 GiB RAM | Open — buffers are released on close now, but tiles are still full-size |
| 30000² documents never panic or exhaust the GPU texture limit | **Met** — oversized documents render a notice |
| Idle canvas consumes no CPU | **Met** — 0 ticks over 10 s with a 4096² document open |
