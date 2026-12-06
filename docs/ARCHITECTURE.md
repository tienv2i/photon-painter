# Photon Painter — Architecture

Photon Painter enforces a strict **3-Tier Architecture** so the core painting/imaging engine stays deterministic, testable, and headless-ready while UI components remain completely decoupled from application state.

```mermaid
flowchart TD
    T1["Tier 1: crates/protocol + crates/core (0% GUI / egui)"]
    T2["Tier 2: crates/ui-components (0% painter-core / fw-*)"]
    T3["Tier 3: crates/gui (eframe + glow OpenGL Shell)"]
    T1 --> T3
    T2 --> T3
```

---

## 1. Tier 1 (`crates/protocol` & `crates/core/src/engine/`)

| Module | Responsibility |
|---|---|
| `surface.rs` | `PixelRect`, `PixelPatchUndo`, minimal dirty-region RGBA patch extraction & restoration. |
| `blend.rs` | Blend mode math (`blend_channel`, `composite_stroke_pixel`) and integer `u8`/`u32` fast paths (`blend_channel_u8`, `composite_layer_pixel_u8`). |
| `brush.rs` | `BrushStrokeSession` (sparse `64×64` tile snapshot & coverage compositor), 8 built-in presets, Stabilizer, `BrushMaskStrokeSession` for Quick Mask (`Q`), and 3-Slice `ArtRibbonImage` engine. |
| `selection.rs` | 8-bit `SelectionMask`, cached Marching Ants contours, `apply_rect`, `apply_ellipse`, `apply_polygon_ex` (4×4 AA), `apply_magic_wand_ex` (contiguous/global/AA), `apply_layer_alpha`, `feather`/`expand`/`contract`/`border`/`smooth`. |
| `apply.rs` | Unified 2-axis target resolver (`ApplyTarget` + `clip_to_selection`) enforcing `Paint`, `Group` subtree, `Vector` non-destructive guard, `Locked`, `Hidden`, and `QuickMask` rules. |
| `history.rs` | `HistoryTransaction` (capped at 64 transactions) unifying `UndoDelta::PixelPatch`, `UndoDelta::VectorLayerPatch`, `UndoDelta::SelectionPatch`, `UndoDelta::DocumentGeometry`, added layer subtrees, and layer mask effect edits. |
| `adjust.rs` | `Histogram256`, 256-entry LUT helpers, `AutoContrast`, `AutoLevels`, `AutoColor`, `BrightnessContrast`, `Hsl`, `Levels`, `Curves` (Fritsch-Carlson monotone cubic Hermite spline), `Invert`, `Desaturate`. |
| `filter.rs` | `PixelFilter` trait (RGBA8 + Gray8 mask), `GaussianBlurFilter` (3-pass separable box blur), `SharpenFilter` (Unsharp Mask), `FilterPreviewSession`. |
| `transform.rs` | 8 premultiplied-alpha-safe separable resample kernels (`Nearest`, `Bilinear`, `Bicubic`, `Catmull-Rom`, `Mitchell`, `Gaussian`, `Lanczos2`, `Lanczos3`), `Exact`/`Pad Fill` image resize, Anchor 3×3 canvas resize, `Crop`, lossless `Rotate 90°/180°` & `Flip H/V`, and `FloatingTransformSession` (`Free`, `Skew`, `Distort`, `Perspective` via `QuadInverseHomography`, 4×4 Bicubic Bézier `Warp`, plus `from_pasted_rgba` / `clip_mask` / `render_transformed_isolated` for non-destructive Floating Paste & `To Layer`). |
| `guides.rs` | Grid layout math (`generate_guide_layout`), `snap_point_2d`, `snap_rect_translation` prioritizing user Guides and object Smart Guides (`SmartGuideSegment`) over Grid lines with live distance callouts. |
| `pattern.rs` | Seamless `PatternTile` (`define_from_rgba`, 6 built-in tiles) & `Edit > Fill...` (`EditFillContent`: FG, BG, Black/50% Gray/White, `Pattern`, and `ContentAware` multi-ring harmonic inpainting). |
| `align.rs` | Multi-layer Align (6 edges/centers) & Distribute (6 spacing/center modes) against selection bounds or canvas. |
| `fill.rs` | Scanline flood-fill (`Tolerance`, `Grow`, `Contiguous`, `Sample All Layers`, `SelectionMask`, `AlphaLock`) + `sample_color_average` (`1×1`/`3×3`/`5×5`). |
| `gradient.rs` | 6 gradient geometries (`Linear`, `Bilinear`, `Radial`, `Square`, `Conical`, `Spiral`), 3 repeat modes (`None`, `Forwards`, `Alternating`), multi-stop RGBA ramps, deterministic 4×4 Bayer dither, Quick Mask gradient rendering. |
| `vector.rs` | `BezierNode`, `VectorShapeItem` (`Line`, `Rectangle`, `RoundedRect`, `Ellipse`, `Polygon`, `Star`, and live `Text` objects), de Casteljau midpoint split, 4×4 AA scanline fill + capsule SDF stroke rasterizer, hit-testing, and `render_vector_layer_rgba`. |
| `retouch.rs` | `Clone Stamp`, `Blur / Sharpen / Smudge`, and `Dodge / Burn / Sponge` stroke processors with `PixelPatchUndo`. |
| `channel.rs` | RGB/R/G/B channel isolation views and named saved selection masks. |
| `clipboard.rs` | Internal + OS RGBA clipboard (`copy_region_rgba` tight-cropping to `non_transparent_bounds`, `paste_rgba_onto_layer`) and selection-masked `Cut` / `Copy` / `Copy Merged` / Floating `Paste` / `Paste into Selection`. |
| `layer_effects.rs` | Non-destructive Transparency Mask, Gaussian Blur Filter Mask and affine Transform Mask compositing on layer and Group buffers. |
| `liquify.rs` | Interactive mesh-warp engine (`Push`, `Bloat`, `Pucker`, `Twirl`, `Freeze`, `Reconstruct`). |
| `stroke_selection.rs` | 2D Euclidean SDF (Felzenszwalb–Huttenlocher) `Line` (`Inside`/`Center`/`Outside`, AA), contour-loop `CurrentBrush` stroking, and combined `Fill + Stroke` preview/commit (`StrokeSelectionPreviewSession`). |
| `path_ops.rs` | `selection_to_vector_paths` (RDP + Catmull–Rom), path editing (`simplify`, `reverse`, `close/open`, `subdivide`, `smooth/corner`), `reorder_vector_items`, `fill`/`stroke` path onto RGBA, `boolean_vector_paths` (`Union`/`Subtract`/`Intersect`/`Exclude`), and `rasterized_text_to_vector_paths`. |
| `filter_extra.rs` | Extended spatial filters: `MotionBlurFilter`, `BoxBlurFilter`, `SurfaceBlurFilter`, `UnsharpMaskFilter`, `HighPassFilter`, `AddNoiseFilter`. |
| `adjust_extra.rs` | Extended color adjustments: `ColorBalanceFilter`, `ThresholdFilter`, `PosterizeFilter`, `GradientMapFilter`. |
| `smart_select.rs` | `QuickSelectParams` + `apply_quick_select_dab` (edge-barrier region growing), `SobelEdgeMap` (Magnetic Lasso snap + Dijkstra livewire), `build_color_range_mask`, and `transform_selection_mask`. |
| `healing.rs` | `PatternStampSession` (tiling `PatternTile` stamp) and `SpotHealingSession` (harmonic diffusion + local texture transfer). |
| `symmetry.rs` | `SymmetryMode` (`Off`, `Vertical`, `Horizontal`, `DualAxis`, `Radial`) and `SymmetryConfig` point/segment mirroring for brush strokes. |
| `tiled_surface.rs` | Sparse `64×64` `TiledSurface` with `(offset_x, offset_y)` preserving out-of-bounds pixels on translation, plus `TileDiffEntry` / `TileDiffUndo`. |

---

## 2. Layer & Selection Interaction Rules

- **Global Selection belongs to Document**: Stored in `selections_by_doc: HashMap<u64, SelectionMask>` so switching layers preserves the active selection (e.g., Magic Wand on Lineart → paint/fill/filter on Color Layer).
- **Paint vs Vector Layers**:
  - Destructive raster tools (`Brush`, `Eraser`, `Fill`, `Gradient`, `Filter` on `ActiveLayer`, `Move`, `Free Transform`) are gated by `resolve_apply_targets` and blocked on `Vector`, `Locked`, `Hidden`, and `Group` (except `PixelFilter` which recurses into visible unlocked `Paint` children of a `Group`).
  - `Shape (U)` and `Pen (P)` support `VectorDrawTarget` (`VectorLayer` default: appends to active editable `Vector` layer or auto-creates a new `Vector` layer above the active layer in 1 atomic undo step; `FlattenLayer`: rasterizes anti-aliased pixels onto the active `Paint` layer clipped by `SelectionMask` and `AlphaLock`).
  - Document-level geometry operations transform Paint layers and selection atomically. Image Size, Canvas Size and Crop also update vector geometry through `VectorLayerPatch` entries in the same transaction.

- **Duplicate Layer** clones a layer subtree, assigns new layer/object IDs, and keeps source pixel and vector data separate. `AddedLayerSubtree` records the duplicate’s tree and content together for Undo/Redo.
- **OpenRaster** retains a standard stack and merged preview. Photon Painter’s native metadata stores editable layer relationships, original pixels and vector items, including masks whose output may be baked into the standard stack preview.

---

- **Flatten and Rasterize** use the GUI-free effect compositor and vector renderer. `ReplaceLayerStack` validates the active document, layer IDs and ancestry in the core reducer. `LayerStack` and `RasterizedLayer` history deltas restore layer content and metadata in one step. The GUI owns pixel buffers and texture uploads.

## 3. Tier 2 UI Rules (`crates/ui-components`)

See the full standard in [UI Component & Layout Guidelines](UI_GUIDELINES.md). Key invariants:

- **Clean, refined, consistent chrome**: cohesive Tier 2 visual tokens (`sharp_palette(ctx)`, crisp `1px` borders, restrained uniform corner radius & minimal shadows — avoiding heavy drop shadows or arbitrary mixed rounding).
- **100% SVG icons** (`resvg` DPI-aware rasterization) — zero Unicode/emoji UI glyphs.
- **Single-active embedded font** (`Noto Sans`, `Noto Serif`, `Noto Sans Mono`, full Vietnamese support, 0 OS font scans).
- **Unified Tier 2 Chrome & Dialogs**: `22px` toolbar height, `24×22` icon buttons, `sharp_dropdown_tipped`, `sharp_text_input` (`set_clip_rect` + `1px` `Inside` border), `sharp_section_frame`, `sharp_titled_section`, `sharp_toggle_section`, `sharp_popup_frame`, click-to-type `sharp_scrubber`, `ButtonVariant::Primary` / `ButtonVariant::Danger`, and Tier 2 `State + Outcome` dialogs (`color_picker`, `color_range_ui`, `new_document`, `gradient_ui`, `brush_studio`, `guides_ui`, `pattern_fill_ui`, `stroke_selection_ui`, `studio_dialogs`).
- **True-color Live Preview**: Filter, Adjustment, Image Size, and Canvas Size dialogs set `dim_backdrop: false` on `SharpDialogSpec` so canvas colors are never dimmed while editing.

- **Studio height** — `SharpDialogState::with_viewport_height()` keeps a resizable dialog’s requested height independent of the measured content. Use it for viewports that fill the dialog, as Liquify and Canvas Studio do.

## 4. External plugin boundary

- `crates/plugin-api` defines the versioned manifest, the settings schema, request and response types, and job progress messages. `crates/plugin-runtime` owns package validation, per-profile settings and worker supervision. Both crates are GUI-free.
- `crates/ui-components/src/plugin_ui.rs` renders the Manager and settings/action dialogs from declarative metadata; `crates/ui-components/src/plugin_canvas.rs` provides the reusable image + mask-brush `canvas_studio` dialog (`State + Outcome`, plugin-agnostic mask transport). The GUI bridge owns source snapshots, busy-state interaction locking, preview and the undoable document update.
- The worker receives an RGBA8 snapshot and returns either a same-size `Gray8` coverage file (`alpha_mask`) or a same-size RGBA8 file (`rgba`). Painter validates the result length and checks that the original layer is still editable and its pixels match the snapshot before applying it. `alpha_mask` goes through the layer compositor as a Transparency Mask; `rgba` replaces the source pixels through a single `PixelPatchUndo`. Only the GUI host mutates the document.
- `plugins/remove-background` is a standalone Cargo workspace. Tract inference, model downloads and caching run in its worker process.
- `plugins/gemini-dewatermark` is a standalone Cargo workspace. It bundles the Gemini 48×48/96×96 alpha captures and performs lossless reverse alpha blending in its worker process, returning `rgba`.

[Plugin guide and wire protocol](PLUGINS.md)
