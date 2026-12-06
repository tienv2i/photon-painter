# Photon Painter — Progress & Handoff

- **Last Updated**: 2026-12-07
- **Repository**: `git@github.com:tienv2i/photon-painter.git` (branch `main`)
- **Workspace Status**: All checks green (`python3 scripts/check_architecture.py` PASS [`Stage 5 metric = 58`], `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` **282 passed, 0 failed** [1 ignored]).

---

## Completed Milestones

### Foundation & Core Studio
- [x] Strict 3-tier workspace (`protocol`, `core`, `host`, `headless`, `cli`, `mcp`, `ui-components`, `gui`) built on `../photon-framework`.
- [x] Patchy-style 7-zone seamless sharp UI (`CornerRadius::ZERO`, 100% SVG icons, single-active embedded Noto fonts, EN/VI i18n, Dark/Light/System themes).
- [x] Krita canvas navigation (Pan, Zoom ladder, Free Rotate + Compass HUD, Mirror View, dynamic rulers, pixel grid).
- [x] `ColorPickerDialog` + OS Screen Color Picker + `NewDocumentDialog` (with presets & persistence) + OpenRaster (`.ora`) / PNG / JPEG / WebP I/O.
- [x] Krita Layer Tree Stage 1 (7 layer kinds, 4 mask kinds, `AlphaLock`, `InheritAlpha`, color labels, drag reorder, merge down).
- [x] Live Brush Engine (`BrushStrokeSession` Snapshot Compositor + `coverage_acc` + 8 built-in presets + Stabilizer + Footprint Cursor).

### Upgrade Wave 0 — Apply Pipeline, Atomic History, Quick Mask & Filter Suite
- [x] Unified 2-Axis Apply Pipeline (`crates/core/src/engine/apply.rs`) + `HistoryTransaction` (`history.rs`).
- [x] Quick Mask (`Q`) live Brush/Eraser painting (`BrushMaskStrokeSession`) + translucent red canvas overlay.
- [x] `SharpDialogSpec.dim_backdrop: bool` + `filter_ui.rs` (`apply_target_bar`, `levels_histogram_widget`, `curves_editor_widget`).
- [x] Complete `Filter` menu with Live Preview (`FilterPreviewSession`): `Auto Contrast`, `Auto Levels`, `Auto Color`, `Brightness / Contrast`, `HSL` (`Ctrl+U`), `Levels` (`Ctrl+L`), `Curves` (`Ctrl+M`), `Invert` (`Ctrl+I`), `Desaturate` (`Ctrl+Shift+U`), `Gaussian Blur`, `Sharpen`.

### Upgrade Wave 1 — Image Size, Canvas Size, Crop & Basic Transform
- [x] `AppCommand::ResizeDocument` + `ResampleFilter` (5 premultiplied-alpha-safe separable kernels: `Nearest`, `Bilinear`, `Bicubic`, `Gaussian`, `Lanczos`) + `UndoDelta::DocumentGeometry`.
- [x] `size_ui.rs`: `SizeBinding` (2-of-3 locks, `px/pt/in/cm/mm`, free-text ratio parser), `anchor_3x3_grid`, Paper/Standard/LoRA presets, `color_preset_dropdown`, `paint_crop_overlay`, `paint_transform_overlay`.
- [x] `Image Size...` (`Ctrl+Alt+I`) & `Canvas Size...` (`Ctrl+Alt+C`) dialogs matching `../photon/image-editor` (`Exact`/`Pad Fill`, 3×3 anchor, custom background picker, non-destructive live preview).
- [x] `Crop Tool (C)` (8 handles + Rule of Thirds + aspect presets) + `Image > Crop to Selection`.
- [x] `Image > Image Rotation` (lossless 90°/180°/Flip H/V), `Layer > Transform`, `Free Transform (Ctrl+T)` (`FloatingTransformSession`), and `Move Tool (V)`.

### Upgrade Wave 2 — Tool Rail (1-Col / 2-Col) & Full Selection Suite
- [x] `dock_tool_rail_left_with_toggle`: top `»`/`«` 1-col/2-col toggle button, scrollable middle tool groups (`tool_rail_group_divider`), pinned bottom FG/BG swatches & Quick Mask, sub-tool flyout triangles (`sharp_tool_button_flyout`), localized tool tooltips.
- [x] `Elliptical Marquee` (`Shift` 1:1, `Alt` from center), `Polygonal Lasso` (click vertices, double-click/`Enter` close, `Backspace` pop, `Esc` cancel), temporary Boolean modifiers (`Shift` Add, `Alt` Subtract, `Shift+Alt` Intersect).
- [x] Enhanced `Magic Wand` (`Contiguous`, `Sample All Layers`, `Anti-alias`), `Select > Modify` (`Feather` `Shift+F6`, `Expand`, `Contract`, `Border`, `Smooth`), `Reselect` (`Ctrl+Shift+D`), `Select from Layer Alpha` (`Ctrl+Click` layer row), `Show/Hide Selection Edges` (`Ctrl+H`).

### Upgrade Wave 3 — Krita Quick Ops, Fill, Gradient & Vector/Shape/Node Tools
- [x] Krita `Shift + Left-Drag` quick brush size with live HUD (`paint_brush_size_hud`).
- [x] Krita `Ctrl + Click/Drag` quick color sampler + standalone `Eyedropper (I)` (`1×1`/`3×3`/`5×5`, `Sample All Layers`, `paint_eyedropper_ring`).
- [x] `Fill Tool (G)`: Tolerance, `Grow (0..8 px)`, `Contiguous`, `Sample All Layers`, FG/BG source, Selection & AlphaLock aware.
- [x] `Gradient Tool (Shift+G)` matching `../photon/image-editor`: 6 geometries, 3 repeats, multi-stop `gradient_ramp_editor`, Bayer dither, Quick Mask gradient support.
- [x] `Shape Tool (U)` (flyout: `Line`, `Rectangle`, `RoundedRect`, `Ellipse`, `Polygon`, `Star`) & `Pen / Node Edit Tool (P)` (Cubic Bézier draw + anchor/handle editing, smooth/cusp toggle, de Casteljau segment splitting) with automatic `Vector` vs `Paint` layer routing.

### Upgrade Wave 4 — Retouch Tools, Live Text Objects, Clipboard, Channels & Liquify
- [x] Retouch tools (`crates/core/src/engine/retouch.rs`, `crates/gui/src/retouch_text_tools.rs`): `Clone Stamp (S)`, `Blur / Sharpen / Smudge (Shift+R)`, and `Dodge / Burn / Sponge (O)`.
- [x] Live non-destructive **Text Objects** (`T`) inside `LayerNodeKind::Vector` with `usvg`/`resvg` rasterizer, cached `fontdb`, exact bbox & Vietnamese diacritic-stable anchor, Bold + Outline, rotation, click/double-click re-editing, `SelectShape (A)` integration, `UndoDelta::VectorLayerPatch`, and `.ora` JSON persistence.
- [x] System + internal Clipboard (`Cut`, `Copy`, `Copy Merged`, `Paste`, `Paste into Selection`, `New from Clipboard`).
- [x] Channels (`RGB`/`R`/`G`/`B` solo views `Ctrl+2..5`, save/load selection channels) and interactive `Liquify...` (`Ctrl+Shift+X`) mesh warp dialog.
- [x] Crash log viewer (`crash.rs`) and debug hooks (`debug_hooks.rs`).

### Upgrade Wave 5 — Unified Move Tool, Align/Distribute, Projective/Warp Transform, Unified Toolbars, Tooltips & Shortcuts
- [x] Patchy/Photoshop Unified **Move Tool (`V`)** (`move_tool.rs`, `align.rs`): Auto-Select (`Layer`/`Group`), 3-pass hit-test, hover outline, marquee multi-layer selection, right-click layers-under-pointer popup, `Show Transform Controls`, multi-layer Paint + Vector drag, `Alt+Drag` duplicate, `Shift` axis-lock, arrow nudge, and 6 Align + 6 Distribute operations.
- [x] **Free Transform (`Ctrl+T`)** upgrade (`transform.rs`, `size_dialogs.rs`): `Free` (Scale/Rotate), `Skew`, `Distort`, `Perspective` (`QuadInverseHomography`), and **4×4 Bicubic Bézier Warp** (6 presets + `Bend %` + 16 control points), 8 `ResampleFilter` interpolation algorithms in dropdown, passive corner/knob rotate hit-test, opposite-corner/edge anchoring, default aspect lock + `Shift` toggle, `Alt` center-scale, double-click commit, and toolbar `Apply`/`Cancel`.
- [x] Unified `22px` tool options bars across all tools, click-to-type inline editing on `sharp_scrubber`, `sharp_dropdown_tipped`, `ButtonVariant::Danger` solid red styling, descriptive hover tooltips on all toolbar controls, and expanded keyboard shortcuts (Transform `1`–`5` / `Alt+H,V,R`, Layers `Alt+[/]` / `/` / `Ctrl+Alt+E`, View `Ctrl+R` / `Ctrl+'` / `Ctrl+;` / `Ctrl+Shift+H` / `Ctrl+Alt+0`, File `Ctrl+Alt+W`, Brush Hardness `Shift+[/]`) synced with menubar and `F1` dialog.

### Upgrade Wave 6 — UI Design System, Tier 2 Gradient Studio & Full UI Standardization
- [x] Established canonical UI standards in `docs/UI_GUIDELINES.md` and `AGENTS.md` (Visual Tokens, Tier 2 vs Tier 3 boundaries, Box Model padding/margin/border & width budgeting, explicit `Layout::top_down` / `left_to_right` invariants, Icon-first & Zero Prose Clutter, Read-only Built-in protection).
- [x] Added Tier 2 layout & input primitives (`sharp_text_input`, `sharp_section_frame`, `sharp_popup_frame`) in `crates/ui-components/src/chrome.rs` and standardized all `TextEdit` inputs and `Popup::menu` frames across Tier 2 and Tier 3.
- [x] Upgraded Gradient Tool to a 3-surface Tier 2 UX (`crates/ui-components/src/gradient_ui.rs`): read-only `gradient_preset_dropdown` (8 built-in presets with dynamic `FG->BG` / `FG->Transparent` auto-sync + JSON-persisted `gradient_presets.json` custom presets), Studio 2-Column `show_gradient_editor_dialog` (native `color_cube_picker` + full `ColorPickerDialog` / OS Screen Color Picker + read-only built-in `Update` lock), Master–Detail `show_gradient_manager_dialog`, `Blend Mode` & `Opacity %`, and interactive live preview with on-canvas Start/End handle dragging + `Apply (Enter)` / `Cancel (Esc)`.
- [x] Extracted `Shortcuts`, `Crash Log`, `Unsaved Close`, and `About` modal dialogs from Tier 3 into Tier 2 (`crates/ui-components/src/studio_dialogs.rs`).

### Upgrade Wave 7 — Brush Studio 3-Slice Ribbon, Guides & Smart Guides, Pattern/Fill, Unified Move (`Object`), Direct Select & Floating Paste
- [x] **Immediate Brush/Eraser Input & Crisp Pixel Filtering**: Pointer-down initiates strokes on frame 1 (supporting single-tap dots cleanly), Shift+Drag 1:1 brush resize anchored on press, Photoshop `Alt+Click/Drag` quick eyedropper (`Shift+Alt`/`Ctrl+Alt` for BG), and dynamic `TextureFilter::Nearest` at `>= 200%` zoom (or `>= 100%` grid/mask views) via `display_texture_filter`.
- [x] **Brush Studio Phase 3 (`brush_studio.rs`, `brush_bridge.rs`, `brush.rs`)**: 3-Slice Art-Ribbon engine (`ArtRibbonBodyMode`, `map_3slice_ribbon_u`, `render_art_ribbon_along_polyline`) with draggable cyan Head / amber Tail guide box (`paint_3slice_guide_box`), custom Tip & Ribbon file import, Freehand Art-Ribbon stroking, `Stroke Brush` along vector paths (`Pen` / `SelectShape`), and fixed `brush_preset_dropdown` popup width.
- [x] **Grid, Guides, Snap & Smart Guides (`guides.rs`, `guides_ui.rs`)**: Drag rulers to create guides, drag guides to move or drop back onto rulers to delete, `View > Grid & Snap...` & `New Guide...`, magenta object alignment & spacing `SmartGuideSegment` overlays with distance callouts wired into `Move`, `SelectShape`, and `Shape` (`Ctrl+Shift+;` / `Ctrl+Alt+;`).
- [x] **Define Pattern & Edit > Fill (`pattern.rs`, `pattern_fill_ui.rs`)**: 6 built-in patterns + persisted user `patterns.json` + PNG tiles, `Edit > Define Pattern...`, and `Edit > Fill...` (`Shift+F5`) supporting FG, BG, Color (`color_cube_picker`), Black / 50% Gray / White, `Pattern`, and `Content-Aware` inpainting.
- [x] **Move Tool (`V`) `Object`/`Layer`/`Group` + Direct Selection (`Shift+A`)**: Transparent pixels & hollow shapes pass clicks through to layers below; `MoveTarget` (`Layer` | `VectorObject`) selects individual Vector/Text items across layers or whole Raster layers; `SelectShape` Tool Rail flyout pairs **Path Selection (`A`)** with **Direct Selection (`Shift+A`)** featuring multi-node selection, `14px`/`13px`/`9px` generous hit zones, crisp haloed handles, and direct Bézier segment dragging.
- [x] **Non-Destructive Floating Paste & Vector/Raster Clipboard (`transform.rs`, `clipboard.rs`, `clipboard_io.rs`)**:
  - Handled `egui::Event::PasteImage` alongside `Event::Paste` & `Key::V`; tight-cropped `copy_region_rgba` to `non_transparent_bounds`; synced copied vector shapes as raster OS clipboard images with `has_external_image_update()`.
  - Raster `Ctrl+V` / `Ctrl+Shift+V` opens `FloatingTransformSession::from_pasted_rgba` with interactive transform frame, `To Layer` button (`render_transformed_isolated`), live mask clipping (`Paste Into Selection`), auto-commit on repeat `Ctrl+V`, centered placement on image, clears old selection, and switches to `Move Tool`.
  - Vector `Ctrl+V` creates a new `Pasted Vector` layer centered on the document (preserving coordinates on `Ctrl+Shift+V`) and activates `Move Tool` transform controls immediately.

---

## Verification Summary

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS (0 warnings) |
| `cargo test --workspace` | PASS (**72**: 37 `painter-core`, 11 `painter-gui`, 2 `painter-plugin-runtime`, 22 `painter-ui-components`) |
| `cargo build -p painter-gui` | PASS |

---

## Upgrade Wave 8 — Vector Sub-layers & Duplicate Layer

- [x] Expandable Vector Layers with per-object visibility, lock, name, opacity, blend mode, z-order and synchronized canvas selection.
- [x] Duplicate Layer with new IDs, copied pixel/vector/mask data, Group descendants and Undo/Redo.
- [x] Vector geometry updates during Image Size, Canvas Size and Crop.
- [x] Live Gaussian Blur Filter Mask and translation/scale/rotation Transform Mask, with editable settings preserved in Photon Painter’s OpenRaster metadata.
- [x] Standalone SVG export for Vector Layers, with live text converted to glyph outlines.

[Wave 8 scope and behavior](plans/vector-layer-group-and-duplicate-layer.md)

### External Plugins and Remove Background

- [x] **Plugin hosting** — GUI-free manifest and process runtime, versioned stdio protocol, installable packages, progress events and per-profile settings. The Manager uses a single list with descriptions and enable switches. The gear opens a plugin-declared settings dialog.
- [x] **Remove Background** — Standalone Rust/Tract CPU worker with eight segmentation models and two ViTMatte refiners. The settings dialog offers Download, Delete and Refresh. Downloads are checksum-verified and cached. Painter shows cancellable download, load and processing progress while restricting workspace interaction.
- [x] **Output and persistence** — The worker returns a same-size `Gray8` coverage mask. Preview leaves the document untouched. Apply adds a Transparency Mask in one undoable step, retains the source pixels and persists the editable mask in `.ora`.
- [x] **Gemini Dewatermark** — Standalone Rust worker using reverse alpha blending with bundled 48×48/96×96 captures and a multi-method detector. Outputs full RGBA (`OutputKind::Rgba`), applied as one undoable `PixelPatch` on the active raster layer. The two modes appear directly under the Gemini Dewatermark submenu.
- [x] **Canvas studio plugin layout** — `DialogLayout::CanvasStudio` + `Request::Invoke.mask` + `Runtime::invoke_with_mask`. Tier 2 `plugin_canvas.rs` renders the reusable image + mask-brush window (brush/eraser/rect, soft brush, pan/zoom, undo/redo, clear, preview overlay, debounced live preview >= 300 ms). Gemini Dewatermark ships a Simple (`form`) and Advanced (`canvas_studio`) action; the worker restricts detection/restoration to the painted mask (`region`/`bbox`). The canvas tracks dialog movement and has one Apply button in the footer.
- [x] **Development** — `just plugin-dev <name> [dev|prod|both]` builds any plugin under `plugins/` via `scripts/link_plugin.py` and links it into the profile; `just plugin-uninstall <name>` removes the link and enable flag. The packaging script builds a Linux archive without model files.
- **Additional verification** — The standalone workers pass format, Clippy and their unit tests. A separate integration test runs the packaged Remove Background worker through the runtime with a cold model cache. IS-Net Anime, IS-Net General Use, BiRefNet General Lite and BiRefNet Portrait were exercised on CPU. Desktop interaction with the progress lock remains to be checked manually.

[Plugin guide and protocol](PLUGINS.md)


### Recent Files, Layer Commands and Studio Sizing

- [x] **Recent Files** — Home and File use the same list of up to ten paths in the active profile’s `recent_files.json`. Successful opens and native saves update it. Clear Recent writes an empty list. Missing entries are removed on selection.
- [x] **Flatten Image** — Composites visible layers, masks and effects into a single Paint layer. Keeps document size, DPI, background and pixel transparency. Undo restores the original tree, including hidden layers.
- [x] **Merge Down** — Rasterizes the source subtree with its own opacity, masks and effects, then applies its blend mode against the target. The target’s masks/effects are baked into the merged pixels while its opacity/fill/blend stay on the resulting Paint layer. Locked and non-rasterizable layers are rejected, and one undo step restores both subtrees.
- [x] **Merge Visible** — Collapses visible raster roots into one Paint layer while preserving hidden, zero-opacity and non-rasterizable (Filter/File) subtrees. One undo step restores the original stack.
- [x] **Narrow-window toolbars** — Tool option bars scroll horizontally with a thin scrollbar instead of clipping trailing controls at the 760 px minimum window width.
- [x] **Rasterize Layer** — Converts the active visible, unlocked Vector layer in place at document resolution. Renders shapes and text through the existing vector renderer and preserves layer metadata and masks. Undo restores the vector objects.
- [x] **Liquify and Advanced plugin dialogs** — Use their own resizable viewport height. Parent-window resize clamps the dialog to fit and restores its requested height when space returns.
- **Verification** — Workspace tests cover recent-file persistence and tab reuse, layer compositing and Undo/Redo, canvas movement, and studio height across parent-window resizes. Manual desktop resize and drag remain to be checked.

[Remaining layer operations](plans/layer-multi-select-merge-flatten-rasterize.md)

---

## Desktop Integration — Open With, MIME Scope and Canvas Plan

- [x] **Open from the file manager** — The GUI accepts positional file arguments (`[FILE]...`), so the desktop entry's `Exec=… %F` no longer fails clap parsing and the process no longer exits. `file://` URIs and relative paths are normalized to absolute paths; missing or duplicate paths are dropped.
- [x] **Single instance** — When an instance is already live for the same profile/instance, the new process forwards `AppCommand::OpenExternalFile` over IPC, the host queues the path, and the GUI opens it in the running window. The launching process exits with success. The core only acknowledges the command; decoding and document creation stay in the GUI.
- [x] **MIME scope only** — The installers no longer call `xdg-mime default`, so they never reassign the user's image defaults. Desktop entries now declare the full supported image set (`image/openraster;image/png;…;image/svg+xml;`), so Photon Painter appears in *Open With* without taking over. The `image/openraster` MIME XML is installed only when the system database lacks it.
- [x] **Stale defaults cleanup** — `python3 scripts/install_dev.py unset-default` (also run by both uninstallers) removes only this project's entries from `mimeapps.list`, leaving every other application untouched.
- [x] **Installer noise** — Cache refreshes run quietly and report failures as warnings instead of dumping `xdg-mime`/`qtpaths` errors into the install log.
- [x] **Canvas performance plan** — Analysis and a three-phase optimization plan for large images live in `docs/plans/canvas-large-image-performance.md`. Phase 1 has landed; Phase 2/3 remain.

---

## Canvas Large-Image Performance — Phase 1

- [x] **GPU texture-size guard** — `max_texture_side` is queried from the GL context at startup (`query_max_texture_side`), matching the `egui_glow` assertion. Documents past the limit draw a notice over the checkerboard instead of panicking; layer texture uploads are guarded too. Previously a 30000px document (which the UI allows) crashed.
- [x] **Blend modes, groups and fills render correctly** — The per-layer GPU mesh only set a tint alpha and silently dropped `blend_mode`, so a Multiply layer over blue drew pure red. The display path now picks per document: oversized → notice, live effects → effect composite, plain stack (`is_plain_stack`) → per-layer GPU, anything else → cached flattened composite.
- [x] **Pixel revision counter** — `doc_pixel_revisions` is bumped at every pixel mutation (`note_doc_pixels_changed`). Effect, display and Channel View textures key on it plus a cheap `doc_style_key`, replacing full-buffer `DefaultHasher` hashing (~17 ms/frame for five 2048² layers).
- [x] **Channel View cached** — No longer recomposites and re-uploads the document every frame; marching-ants repaints reuse the texture.
- [x] **Composite fast paths** — `composite_with_layer_effects` borrows layer buffers via `Cow`, uses a memcpy-equivalent path for Normal + opaque, u8 math instead of three f32 divisions per pixel, skips empty rows and caches mask-effect outputs. Byte-identical output is enforced by a test against a reference copy of the original loop.
- [x] **Viewport-clamped grid** — `paint_configurable_grid` iterates only the visible document rect; Dots mode on a 30000px document no longer emits ~90k rectangles per frame.
- [x] **Cleanup on close** — `release_document_resources` drops views, selections, saved channels, quick-mask textures, history and cached composites; `prune_layer_resources` removes buffers for vanished layers. Wired into every `CloseDocument` dispatch.
- [x] **Eyedropper cache** — Keyed by pixel revision, so it no longer returns stale colour after an edit.
- [x] **`composite_doc_buffer` borrows** — No longer clones every layer through `build_doc_layer_buffers`, and uses the shared compositor so copy-merged / eyedropper / magic-wand / flatten match the screen.

### Verification
- `cargo test -p painter-gui --bin photon-painter` covers positional CLI parsing, path normalization, the display-path selector, cache reuse on idle frames, and resource release on close.
- `cargo test -p painter-core layer_effects` includes `fast_paths_match_reference_pixel_for_pixel` (byte-exact against the old implementation) and `plain_stack_detection_matches_gpu_safe_criteria`.
- Optimized benchmark: Normal/opaque composite 4096² dropped from 434 ms to 68.5 ms (~27 → ~3.5 ms/MP).
- Live: a real 4096×4096 PNG opened at full resolution in an isolated sandbox instance with no panics, and the process consumed **0 CPU ticks over 10 s** while idle (previously a full recomposite every 60 ms).
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` all pass (91 tests).
- Manually verified in an isolated sandbox instance: `photon-painter <file>` opens the image on startup, and a second launch with another file forwards it into the running window (`exit=0`, new document appears and becomes active).
- Installer dry-run in a temporary HOME leaves `mimeapps.list` byte-identical; `unset-default` removes only Photon Painter entries.

---

## Upgrade Wave 9 — Master Roadmap Completion (P0 Fixes, Path Suite, Tool Rail Flyouts, Filters, Performance & Multi-Select Layers)

Full checklist: [master-roadmap-and-tech-debt.md](plans/master-roadmap-and-tech-debt.md) (100% completed).

- [x] **Compositor & Move/Pen Bug Fixes**: Fixed inverted Porter–Duff alpha (`layers OVER background`) in `composite_doc_buffer` + regression test; split Move Tool into pure Move (default) vs Transform (`Ctrl+T` / 5 buttons) with Bilinear interactive preview; fixed Pen curve auto-commit on tool/mode switch, double-click, and Finish button; fixed Vector border visibility on default white BG and zero-width stroke toggle; added `VectorDrawTarget` (`Vector Layer` auto-create vs `Flatten Layer`) on Shape & Pen options bars.
- [x] **Titled Dialog Sections & `Edit → Stroke Selection...`**: Added `sharp_titled_section`, `sharp_toggle_section`, `sharp_modal_dialog_with_left_footer_enabled` (`chrome.rs`, `dialog.rs`, `UI_GUIDELINES.md`), Tier 1 SDF/Brush/Fill `stroke_selection.rs`, and Tier 2 `stroke_selection_ui.rs` with Live Preview.
- [x] **Complete `Path` Menu (Phase 2A & 2B) & Menu Bar Cleanup**: `path_ops.rs` (`Selection ↔ Path`, `Fill/Stroke Path`, `Close/Open`, `Reverse`, `Simplify`, `Subdivide`, `Smooth/Corner`, `Order`, `Boolean Union/Subtract/Intersect/Exclude`, `Convert Text to Path`); `Edit → Paste in Place`; `File → Place Image as Layer...`; `Select → Color Range...` (`color_range_ui.rs` + live canvas sampling); `Select → Transform Selection`; context-aware `add_enabled_ui` and complete EN/VI localization.
- [x] **Tool Rail Flyouts, Dynamic Saved Icons & Filter Expansion**: `Similar Color`, `Quick Selection`, `Magnetic Lasso`, `Bézier Selection`, `Pattern Stamp`, `Spot Healing Brush`, `Measure / Ruler Tool` (flyout on `Eyedropper`), `Symmetry / Mirror Painting` (`symmetry.rs` on Brush Options Bar), 15 new SVG flyout icons (`icons.rs`) that auto-swap on the Tool Rail and persist in `tool_flyouts.json`; 10 new filters (`Motion/Box/Surface Blur`, `Unsharp Mask`, `High Pass`, `Add Noise`, `Color Balance`, `Threshold`, `Posterize`, `Gradient Map`).
- [x] **Large-Image Performance Phase 2–3 & Advanced Layer Ops**: Sparse `64×64` `TiledSurface` + `TileDiffUndo` (`tiled_surface.rs`); sparse tile-backed `BrushStrokeSession`; integer `u8`/`u32` blend fast paths (`blend.rs`, `layer_effects.rs`); `ensure_layer_texture` partial upload; premultiplied-safe `doc_display_proxy` for zoom `< 50%`; multi-select layers (`Ctrl/Shift+Click` row body vs `Ctrl+Click` thumbnail alpha select), `Layer → Merge Layers` (`Ctrl+E`), and object-level `Layer → Rasterize Text`.
- **Verification**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (**96** `painter-core`, **33** `painter-ui-components`, **25** `painter-gui`, **3** `painter-plugin-runtime` = **157 passed**, 0 failed).

---

## Upgrade Wave 10 — Live Transform, Vector OBB, Layer Style & Refined UI Consistency (Completed)

Roadmap (archived): [archive/vector-transform-and-layer-blend-roadmap.md](plans/archive/vector-transform-and-layer-blend-roadmap.md)

- [x] **Refined UI Guidelines**: Updated `AGENTS.md`, `docs/UI_GUIDELINES.md`, and `docs/ARCHITECTURE.md` to emphasize clean, refined, consistent token-based UI rather than dogmatic zero-rounding everywhere.
- [x] **Gói 1 — Live Rotate, Free Pivot & Vector OBB**:
  - Visual top Rotation Handle (`rot_knob` at 22px), Live Angle HUD (`±deg°`), pivot-to-pointer guide ray, and `15° / 45° / 90°` snap tick ring in `paint_transform_overlay_ex` (`crates/ui-components/src/size_ui.rs`).
  - Free draggable Pivot reticle (with `Double-Click` / `Alt+Click` reset to center and `Shift` 9-anchor snapping) + compact `22×22px` 3×3 Reference Point picker (`compact_anchor_3x3`) on the Transform toolbar; rotation & `Alt+R` orbit cleanly around the active pivot.
  - Persistent Oriented Bounding Box (OBB) for Vector items (`VectorShapeItem::angle_rad`, `oriented_bounds`, `combined_vector_obb`, `scale_vector_item_oriented`) wired into `SelectShape` overlay, hit-testing, cursor orientation, and custom pivot dragging.
- [x] **Gói 2 — Parametric Live Shapes & Live Corner Widgets**:
  - Added `LiveShapeParams` (`Rect` with independent 4-corner radii `[TL, TR, BR, BL]`, `Polygon`, `Star`, `Ellipse`) + `rebuild_nodes_from_live_shape()` + `live_corner_widgets()` + `set_live_corner_radius()` in Tier 1 (`crates/core/src/engine/vector.rs`), kept synced across translate/rotate/OBB-scale and automatically cleared on freeform Bézier node edits.
  - Added live `↑`/`↓` key adjustments in `ShapeTool` while dragging (corner radius on Rectangle/RoundedRect, sides/points on Polygon/Star).
  - Rendered and hit-tested Live Corner Widgets strictly in `DirectSelection` (`Handle` → `Anchor` → `CornerWidget` → `Segment`) with uniform drag, `Alt+Drag` single-corner drag, double-click `0 ↔ last radius` toggle, live `R: …px` HUD badge, and single-step Undo.
- [x] **Gói 0 — Shortcut Registry, Design Tokens, EN/VI Tooltips & CanvasModalSession**:
  - Added `ShortcutPreset` (`Photoshop` default / `Krita`) in `crates/protocol` + centralized `crates/ui-components/src/shortcuts.rs` (`ShortcutAction`, `ShortcutContext`, `shortcut_label`, `shortcut_triggered`, automated conflict test `no_shortcut_conflicts_per_context_in_either_preset`).
  - Wired Preferences > Workspace `Shortcut Preset` selector, dynamic `F1` shortcuts dialog, Menu Bar shortcut labels, and resolved `M` / `Esc` / `1..6` conflicts.
  - Added Tier 2 Design Tokens (`TOOLBAR_HEIGHT`, `ICON_BTN_SIZE`, `TOOLBAR_GAP`, `SECTION_PAD_X`, `SECTION_PAD_Y`, `CONTROL_RADIUS`), localized Transform Options Bar EN/VI tooltips, `CanvasModalSession` + `settle_active_session`, deterministic `CanvasCursorLayers` priority, and stale drag cleanup on pointer release outside viewport.
- [x] **Gói 6 — Đợt A (Live Preview & Engine Acceleration)**:
  - Added `rayon` multi-threading (`par_chunks_mut`, 100% deterministic with pixel-count guards) in Tier 1 (`crates/core`) for `composite_with_layer_effects`, `FloatingTransformSession` (Affine / Homography), `GaussianBlurFilter` / `SharpenFilter` horizontal box-blur passes, `MotionBlurFilter`, and `SurfaceBlurFilter`.
  - Added `render_vector_items_onto_rgba_with_text` (Tier 1) and `VectorLiveEditCache` (Tier 3) caching static items below the active selection into `below_backdrop` and uploading only the dirty union rect via `update_layer_texture_partial` during `SelectShape`, `DirectSelection`, and `CornerWidget` drags.
- [x] **Gói 3 — `Transform Each & Clone` Dialog & `Transform Again` (`Ctrl+Shift+T`)**:
  - Tier 1 (`crates/core/src/engine/transform_each.rs`): `TransformEachParams`, `apply_transform_each_vector` (`Copies = 0..=100` progressive `T^1..T^N`, `per_object_origin`, deterministic SplitMix64 `Random`, Skew/Reflect/ScaleStroke), and `apply_transform_each_raster` (in-place + cumulative stamping).
  - Tier 2 (`crates/ui-components/src/transform_each_ui.rs`): `TransformEachDialogState` + `TransformEachOutcome` with `dim_backdrop: false`, `sharp_titled_section`, `anchor_3x3_grid`, `Live Preview`, `Reset`, `Copy (+1)`, and EN/VI strings.
  - Tier 3 (`crates/gui/src/app.rs`, `crates/gui/src/drawing_tools.rs`): `Edit → Transform Each...` (`Ctrl+Alt+Shift+D`), `Edit → Transform Again` (`Ctrl+Shift+T`), `SelectShape` toolbar icon button, non-destructive Live Preview, and single-step Undo.
- [x] **Gói 4A — Layer Blending Options & Layer Style (`fx`)**:
  - Expanded `BlendMode` from 8 to 18 modes (`ColorBurn`, `LinearBurn`, `ColorDodge`, `LinearDodge`, `HardLight`, `Exclusion`, `Hue`, `Saturation`, `Color`, `Luminosity` with W3C/Photoshop non-separable RGB math) across Tier 1, SVG export, and `.ora` I/O.
  - Added `LayerStyleConfig` (`DropShadowStyle`, `OuterGlowStyle`, `StrokeStyle` Outside/Inside/Center via 2D EDT, `ColorOverlayStyle`, `R/G/B` channel mask, `BlendIfRange` smooth split sliders, separated `fill_pct` vs `opacity_pct`), `AppCommand::SetLayerStyle`, and `UndoDelta::LayerStyle`.
  - Built Tier 2 Studio 2-Column `show_layer_style_dialog` (`crates/ui-components/src/layer_style_ui.rs`) with `Alt+Drag` split Blend If sliders and `dim_backdrop: false`; wired clickable `fx` badge on Layers Panel, `Layer → Blending Options` + right-click context menu, Live Preview, 1-step Undo, and `.ora` persistence.
- [x] **Gói 4B (Inner Shadow & Inner Glow) + Gói 5 Tech Debt & Adaptive Flattening**:
  - Added `InnerShadowStyle` and `InnerGlowStyle` to `LayerStyleConfig`, rendered in `layer_effects.rs` (clipped to original layer alpha), exposed as tabs/checkboxes in `show_layer_style_dialog`, and wired into `app.rs` & `.ora` metadata.
  - Fixed `Stroke Path (Line)` brush style leak (`use_current_brush == false` resets `style`, `custom_tip`, `art_ribbon`, `roundness`, `angle_deg`), upgraded `stroke_vector_paths_onto_rgba` to adaptive de Casteljau flattening (`flatness <= 0.5px`), and made `save_brush_presets` atomic via `.tmp` + `rename`.
- [x] **Gói 6B (Dirty-Rect Incremental Compositor) + Gói 5 Vector Core (Fill Rule, Dashed Stroke, Direct Curve Drag)**:
  - Added `composite_with_layer_effects_in_rect` (`crates/core/src/engine/layer_effects.rs`) + unit test `dirty_rect_compositor_matches_full_composite_and_preserves_outside` for ROI-scoped multi-layer/fx compositing.
  - Added `VectorFillRule` (`NonZero` / `EvenOdd`) and `stroke_dash: Vec<f32>` (with `dash_polyline_segments` + unit test `dashed_vector_stroke_leaves_transparent_gaps`) on `VectorShapeItem` (`crates/core/src/engine/vector.rs`).
  - Added **Direct Curve Drag** (`DirectSelectDragMode::BendSegment`) in `DirectSelection` (`crates/gui/src/drawing_tools.rs`, `crates/gui/src/app.rs`): dragging a Bézier segment bends its handles 1:1 (`4/3` midpoint pull factor) with `preview_vector_items_fast` and 1-step Undo `"Bend Curve Segment"`, while `Shift+Drag` retains rigid endpoint translation.
- [x] **Gói 4B (Hoàn tất) — Gradient Overlay, Bevel & Emboss `fx` & Built-in Style Presets**:
  - Added `GradientOverlayStyle` and `BevelEmbossStyle` to `LayerStyleConfig` (`crates/protocol/src/lib.rs`) with full CPU compositing in `crates/core/src/engine/layer_effects.rs` (tight opaque bbox directional gradient projection + Gaussian alpha heightfield normal shading for Inner/Outer bevel) + unit test `gradient_overlay_and_bevel_emboss_render_accurately`.
  - Extended `show_layer_style_dialog` (`crates/ui-components/src/layer_style_ui.rs`) with `Gradient Overlay` & `Bevel & Emboss` tabs, EN/VI i18n strings, and 5 built-in read-only Layer Style Presets (`Soft Shadow`, `Neon Glow`, `Sticker Outline`, `Sunset Gradient`, `Glossy Bevel`), wired into `app.rs` & `.ora` persistence.
- [x] **Gói 6B (Hoàn tất) — Dirty-Rect Partial Composite Upload, 3-Layer Split Cache & Latest-Wins Async Preview Worker**:
  - Wired `doc_display_composite_rgba` + `doc_dirty_rects` into `doc_display_composite_texture` (`crates/gui/src/app.rs`) so partial layer edits (`update_layer_texture_partial`) composite only the dirty rect via `composite_with_layer_effects_in_rect` + `apply_doc_background_in_rect` and upload via GPU `set_partial`.
  - Added Tier 1 `SplitLayerCache` (`crates/core/src/engine/layer_effects.rs`) caching `below_rgba` + `above_indices` for 3-layer split dirty-rect compositing (`split_layer_cache_matches_full_composite_for_dirty_rect`).
  - Added Tier 1 `LatestWinsWorker<Req, Res>` (`crates/core/src/engine/preview_worker.rs`) with `AtomicU64` generation token for non-blocking background preview execution (`latest_wins_worker_discards_stale_requests_and_returns_newest`).
- [x] **Gói 5 — Vector Stroke Cap/Join/Align/Dash/FillRule UI + Expand Stroke & Offset Path**:
  - Added `VectorLineCap` (`Round`/`Butt`/`Square`), `VectorLineJoin` (`Round`/`Miter`/`Bevel`), and `VectorStrokeAlign` (`Center`/`Inside`/`Outside`) on `VectorShapeItem` (`crates/core/src/engine/vector.rs`) with capped segment SDF & fill-boundary clipped `Inside`/`Outside` stroke rasterization + unit test `vector_stroke_align_inside_and_outside_respect_fill_boundary`.
  - Added `expand_vector_stroke` (Outline Stroke) and `offset_vector_path` (fill-only outward/inward contour offset) in `crates/core/src/engine/path_ops.rs` + unit test `expand_stroke_and_offset_path_produce_closed_vector_contours`.
  - Wired compact `Solid/Dash/Dot`, `Ctr/In/Out` alignment, and `NZ/EO` fill rule dropdowns onto `SelectShape` options bar (`crates/gui/src/drawing_tools.rs`), and added `Path → Expand Stroke (Outline)`, `Path → Offset Path (+8 px)`, and `Path → Offset Path (-8 px)` with EN/VI labels and 1-step Undo (`crates/gui/src/app.rs`).
- [x] **Gói 5 (Phần 2) — Import SVG thành Vector chỉnh sửa được, đồng bộ SVG Export & Join/Cut Path**:
  - Updated `export_vector_svg_atomic` (`crates/gui/src/io.rs`) to emit `fill-rule`, `stroke-dasharray`, `stroke-linecap`, and `stroke-linejoin` accurately.
  - Added `import_svg_to_vector_items` (`crates/gui/src/io.rs`) via `usvg` converting SVG `<path>` subpaths (`MoveTo`/`LineTo`/`QuadTo`/`CubicTo`/`Close` + transforms + styles) into editable `VectorShapeItem`s + `File → Import SVG as Vector...` (`crates/gui/src/app.rs`) + unit test `import_svg_to_vector_items_parses_paths_styles_and_dashes`.
  - Added `join_vector_paths` and `cut_vector_path_at_node` in Tier 1 (`crates/core/src/engine/path_ops.rs`) + `Path → Join Open Paths` & `Path → Cut Path at Selected Node` with 1-step Undo + unit test `join_and_cut_vector_paths_round_trip`.
- [x] **QA & Polish Pass — Persistent Active Brush Style, Copy/Paste/Clear Layer Style & Full EN/VI Vector Tooltips**:
  - Added atomic `load_active_brush_style` / `save_active_brush_style` (`active_brush_style.json` via `.tmp` + `rename` in `crates/gui/src/brush_bridge.rs`) + unit test `active_brush_style_persists_atomically_across_sessions` so the active brush style persists across app restarts.
  - Added **Copy Layer Style**, **Paste Layer Style**, and **Clear Layer Style** to the Layers Panel right-click context menu (`crates/gui/src/app.rs`) with atomic `UndoDelta::LayerStyle` undo/redo and EN/VI labels.
  - Localized all remaining `SelectShape` Options Bar tooltips (`Dash`, `Stroke Align`, `Fill Rule`, `Duplicate`, `Delete`) in `crates/ui-components/src/i18n.rs` & `crates/gui/src/drawing_tools.rs`; verified 100% pure 3-Tier crate boundaries.
- [x] **Vector Gradient Fill & Stroke Path Simulate Pressure**:
  - Added `VectorGradientFill` (linear & radial) on `VectorShapeItem` (`crates/core/src/engine/vector.rs`) with per-pixel bbox gradient evaluation, SVG `<defs><linearGradient/radialGradient>` export (`crates/gui/src/io.rs`), `SelectShape` Options Bar `Grad` toggle button, and unit test `vector_gradient_fill_renders_smooth_transition`.
  - Added **`Path → Stroke Path (Simulate Pressure)`** (`crates/gui/src/app.rs`, EN/VI `i18n.rs`) enabling dual-end brush taper along Bézier paths.
- **Verification**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (**110** `painter-core`, **37** `painter-ui-components`, **29** `painter-gui`, **3** `painter-plugin-runtime` = **179 passed**, 0 failed).

---

## Upgrade Wave 11 — UI Dialog Polish, Unified Canvas Context Menu & Plugin Engine v2 (Completed)

Roadmap (archived): [archive/ui-polish-context-menu-and-plugin-engine-v2.md](plans/archive/ui-polish-context-menu-and-plugin-engine-v2.md)
- [x] **Gói A (P0)**: Unified `p.bg_elevated` dialog surface, zero phantom scrollbars on `with_viewport_height()` dialogs, thin scrollbars (`ScrollStyle::thin()`), recessed `p.bg_surface` section cards, clean `Unsaved Changes`/`About`, and `Liquify...` layout & `Twirl (C)` polish.
- [x] **Gói B (P0)**: Standardized `CanvasStudio` (Canvas top `22px` Brush Bar with `Size`/`Soft`/EN-VI tooltips, `Reset`/`Show Preview`/`Preview` left footer, fixed `MaskTool::Rect` release bug + `press_origin()` with regression test, Host-owned Before/After `\` hold & draggable Split-View) + backward-compatible `Dialog::left_sidebar` (3-column studio) & `Dialog::toolbar_actions` mechanisms wired through `plugin-api`, `plugin_ui`, `plugin_canvas`, and `plugin_bridge`.
- [x] **Gói C (P1)**: Unified 5-tier Canvas & Ruler Context Menu (`crates/gui/src/canvas_context_menu.rs`, Tier 2 `show_quick_brush_popover_contents` in `chrome.rs`, full EN/VI i18n): Modal Sessions → Guide (even when locked) & Ruler → Paint/Retouch Quick Brush Popover → Selection → Move / SelectShape / DirectSelection (Node/Segment/Corner) / Eyedropper / ViewNav; replaced legacy ad-hoc `move_tool.context_menu` & `pen_tool.node_menu` popups.
- [x] **Gói D (P2)**: Plugin Engine v2 Level 2 (Interactive Real-Time Canvas Session): `BeginSession`/`SessionEvent`/`SessionUndo`/`SessionRedo`/`CommitSession`/`CancelSession`, `CanvasEvent`, `OverlayPrimitive`, `DialogLayout::InteractiveSession`, RAM-backed `/dev/shm` dirty-rect `InteractiveSession` + `coalesce_canvas_events` (`crates/plugin-runtime/src/session.rs`), `paint_plugin_overlays` + `apply_dirty_result_patch` (`TextureHandle::set_partial`) in `plugin_canvas.rs`, verified with end-to-end worker test `interactive_session_shm_dirty_rect_and_undo_round_trip`.
- [x] **Gói E (P3)**: Plugin Engine v2 Level 3 (Camera Raw / HDR Photo Studio): `PixelFormat` (`Rgba8`/`Rgba16`/`RgbaF32`), `InputKind::RawFile { extensions }` + `Registry::raw_file_handlers()`, `ImageMetadata`, `PluginSmartFilterRecord`, bidirectional `settings_patch` + `CanvasEvent::SamplePoint`, `HistogramData` + pinned `paint_plugin_histogram` + `paint_clipping_overlay` (`J`), `SettingKind::Float` (bipolar gradient strip), collapsible `Setting::section` Accordion, `SettingKind::Curve`, `SettingKind::ColorWheel`, and atomic JSON `PluginPreset` storage (`plugin_presets_persist_atomically_and_delete`).
- **Verification**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (**110** `painter-core`, **39** `painter-ui-components`, **29** `painter-gui`, **6** `painter-plugin-runtime` = **184 passed**, 0 failed).

---

## Upgrade Wave 12 — Unbounded Krita Layers (`TiledSurface`), Channels/Paths Panel & Modularization (Completed)

Roadmap (archived): [archive/unbounded-krita-layers-roadmap.md](plans/archive/unbounded-krita-layers-roadmap.md)
- [x] **Giai đoạn 1 (P0)**: Wired Krita-style unbounded `TiledSurface` (`layer_surfaces`) with O(1) lossless Move / Arrow Nudge / Align / Distribute + `UndoDelta::LayerOffset` (0% crop when dragging past canvas edges), Pure Move Tool (`V`), plus bugfixes for ruler-drag guide creation (`active_guide_drag` premature clear) and `New Guide / Layout` segmented control height (`guides_ui.rs`).
- [x] **Giai đoạn 2 (P1)**: `.ora` unbounded `x/y` lossless round-trip persistence (`io.rs` + unit test), non-destructive `Crop Tool` (`Delete Cropped Pixels` default off), and ellipsized document tab bar (`chrome.rs`) preventing long filenames from overflowing layout.
- [x] **Giai đoạn 3 (P2) & Channels/Paths Panel**:
  - Added `Layer → Crop Layer to Canvas` (Menu `Layer` + Layers Panel context menu + `UndoDelta::LayerSurfaceSnapshot` Undo/Redo + unit test).
  - Enhanced **Channels** tab with right-click context menus (`Load/Add/Subtract/Intersect Selection`, `Solo`, `Show All RGB`, `Duplicate`, `Invert`, `Fill White`, `Clear Black`, `New Layer from Channel`, `Delete`) + bottom toolbar actions + unit test.
  - Replaced dummy **Paths** tab with full live Vector Paths integration (lists all Vector layer paths with visibility/lock/selection sync, Fill/Stroke/Simulate Pressure/Path↔Selection/New/Duplicate/Delete toolbar & context menu).
- [x] **Modularization Refactor (All 3 Tiers)**:
  - Split `crates/gui/src/app.rs` (25,863L) into 20 cohesive functional modules under `crates/gui/src/app/` (`mod.rs`, `io_ops.rs`, `compositor.rs`, `vector_ops.rs`, `path_ops.rs`, `edit_ops.rs`, `layer_ops.rs`, `move_ops.rs`, `channels_view.rs`, `history_ops.rs`, `transform_ops.rs`, `filter_ops.rs`, `shortcuts.rs`, `menubar.rs`, `toolbar.rs`, `right_sidebar.rs`, `canvas_view.rs`, `dialogs.rs`, `canvas_context_menu.rs`, `plugin_bridge.rs`, `tests.rs`).
  - Extracted `crates/core/src/engine/tests.rs` (2,441L) out of `crates/core/src/engine/mod.rs` (now 139L).
  - Split `crates/ui-components/src/i18n.rs` (2,244L) into `crates/ui-components/src/i18n/{mod.rs, en.rs, vi.rs}` (~730–795L each).
- **Verification**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (**112** `painter-core`, **39** `painter-ui-components`, **32** `painter-gui`, **6** `painter-plugin-runtime` = **189 passed**, 0 failed).

---

## Upgrade Wave 13 — Edit Path 5-Mode Flyout, Vector Fill/Stroke Swatch Upgrade & Freehand Brush End Taper (Completed)

- [x] **Edit Path (`Shift+A`) 5-Mode Flyout & Tier 1 Cut/Cusp Engine**:
  - Added `VectorNodeKind` (`Corner` / `Cusp` / `Smooth`), `set_vector_node_kind`, `slice_vector_path_at_segment`, and updated `cut_vector_path_at_node` in `crates/core/src/engine/path_ops.rs` (unit test `slice_segment_and_node_kinds_work_for_closed_and_open_paths`).
  - Added 5 SVG icons (`NodeCorner`, `NodeCusp`, `NodeAdd`, `NodeDelete`, `PathSlice`) in `crates/ui-components/src/icons.rs` and EN/VI i18n strings.
  - Upgraded `Edit Path` on the Tool Rail & Options Bar into a 5-mode flyout (`Select`, `+ Node`, `- Node`, `Slice / Cut Path`, `Convert / Break Corner`) with live segment hover preview dots, persistent `Alt+Drag` handle break (`smooth = false`), `Corner`/`Cusp`/`Smooth` + `Cut at Node` controls, and node context menu `Break Corner (Cusp)`.
- [x] **Vector Fill / Stroke / Border Standardization & Bugfixes**:
  - Fixed `VectorStrokeAlign::Outside` bounding-box clipping in `VectorShapeItem::bounds` and `rasterize_vector_item_into`, and enabled SVG-consistent open-path fill rendering & hit-testing (`thick_outside_stroke_is_not_clipped_and_open_path_preserves_fill`).
  - Added Tier 2 `vector_style_swatch_popup` (`crates/ui-components/src/chrome.rs`) displaying actual solid/gradient/none colors with native `color_cube_picker` + `None` / `Solid` / `Grad` + quick FG/BG swatches, synced Fill ↔ Gradient checkbox state, and wired compact Fill/Stroke/Width controls into both `Select Shape` and `Edit Path` Options Bars.
- [x] **Freehand Brush End Taper (`end_taper_pct`)**:
  - Added `BrushStrokeSession::finish_with_taper` (`crates/core/src/engine/brush.rs`) recording the smoothed polyline when `shape_dynamics_enabled && end_taper_pct > 0`, restoring touched snapshot tiles on release, and replaying with exact `expected_total_length` & initial RNG seed while preserving exact `PixelPatchUndo` (`freehand_end_taper_replays_tail_and_preserves_exact_undo`).
  - Wired `finish_with_taper` for freehand strokes and `stroke_polyline_with_brush` for `Shift+Click` straight lines in `crates/gui/src/app/canvas_view.rs`.
- **Verification**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (**116** `painter-core`, **40** `painter-ui-components`, **32** `painter-gui`, **6** `painter-plugin-runtime` = **194 passed**, 0 failed).

---

## Upgrade Wave 14 — CLI-First Two-Plane Migration (Waves #1 – #7 Milestone)

Roadmap: [cli-first-architecture-migration.md](plans/cli-first-architecture-migration.md) · API Doc: [CLI_AND_PROTOCOL_API.md](CLI_AND_PROTOCOL_API.md)

- [x] **Tier 1 Headless & CLI Parity Expansion (`protocol` / `core` / `cli`) — `0` `pending_gui_commands`**:
  - Implemented headless execution, atomic `HistoryTransaction` Undo/Redo, and hierarchical `photon-painter-ctl` subcommands for: `RetouchStroke` (`Clone`, `HealingBrush`, `SpotHeal`, `Blur`/`Sharpen`/`Smudge`, `Dodge`/`Burn`/`Sponge`), `ApplyLiquify`, interactive `TransformSession`, `CropSession`, `FilterPreviewSession`, `GradientSession`, `LayerStylePreviewSession`, `EditFill`, `StrokeSelection`, `TransformEach`, `AlignLayers`/`DistributeLayers`, `VectorPathOps` (`Boolean`, `ExpandStroke`, `OffsetPath`, `Join`, `Cut`), and `VectorTextOps` (`AddVectorText`, `UpdateVectorText`, `RasterizeTextLayer` via embedded `usvg`/`resvg`).
  - Added authoritative non-JSON `CoreRenderSnapshot` + `composite_doc_region_rgba` read bridge on `PainterCore`, runnable NDJSON replay test `headless_scenario_jsonl_replays_with_zero_divergence` (`scenarios/agent_paint_vector_export.jsonl`), and architectural boundary check [scripts/check_architecture.py](../scripts/check_architecture.py).
- [x] **Tier 2 Componentization (`crates/ui-components`, `0%` `painter-core`/`fw-*`)**:
  - Extracted pure `Props -> Outcome / UiIntent` components for: `ColorPanel`, `LiquifyDialog`, all `OptionsToolbar` strips, all 3 Middle Right-Dock tabs (`Layers` + `Channels` + `Paths` + enhanced right-click context menus with `Blending Options`, `Rasterize Layer`, `Rasterize Text`, `Merge Visible`, `Flatten Image`, Background/empty-space menus), 18-mode `CanvasContextMenu`, `CanvasSize` & `ImageSize` dialogs/overlays, 16-kind `FilterDialogBodyUi`, `StudioHomeScreen`, `ShortcutsReference`, and Selection/Move/Vector/Gradient/Symmetry/Measure/Retouch/Text/Warp canvas overlays.
  - Upgraded **Text Tool (`T`)**: added toolbar Fill & Outline color swatches + dynamic palette sync on re-editing existing text, non-blocking background OS System Font loader (`SystemFontCatalog`), oriented 4-corner UV `Mesh` preview under canvas rotation, `line_height` cache key fix, fast Pass-1 layout measurement, and rotated box hit-test drag handling.
- [ ] **Remaining Stage 5 & 6**: Finalize GUI-to-Core pixel/undo cutover in `crates/gui` (drop local `layer_pixels`/`undo_stack` and remaining `58` direct `painter_core::engine` refs so `check_architecture.py --strict-gui` passes), add dev-mode per-command `tracing::debug!` + structured `AppEvent` signals, and verify full GUI↔Headless `Journal` replay (`0-divergence`).
- **Verification**: `python3 scripts/check_architecture.py` (**PASS**), `cargo fmt --all -- --check` (**ok**), `cargo clippy --workspace --all-targets -- -D warnings` (**ok**), and `cargo test --workspace` (**140** `painter-core`, **81** `painter-ui-components`, **41** `painter-gui`, **10** `painter-cli`, **6** `painter-plugin-runtime` [1 ignored] = **278 passed**, 0 failed).

---

## Upgrade Wave 15 — Live Layer Thumbnails, Shortcut Parity Fixes & Feature Roadmaps (Completed / Documented)

- [x] **Live Layer Thumbnails (`protocol` / `core` / `cli` / `ui-components` / `gui`)**:
  - Added [`AppQuery::LayerThumbnail`](../crates/protocol/src/lib.rs#L3239-L3245), premultiplied-alpha aspect-preserving box downsampling (`downsample_thumbnail_rgba`, `mask_to_thumbnail_rgba`, `solid_thumbnail_rgba` in `crates/core/src/engine/transform.rs`), and shared [`render_layer_thumbnail_with`](../crates/core/src/runtime_store.rs#L6858-L6966) supporting `Paint`, `Vector` (with Text), `Fill`, `TransparencyMask`/`FilterMask`/`TransformMask` (grayscale matte), `Group` subtrees, and `Clone` layers (`layer_thumbnail_query_and_aspect_downsample_cover_all_kinds`).
  - Exposed CLI command `photon-painter-ctl layer thumbnail --id <id> [--doc-id <id>] [--size 64] [--out thumb.png]` in `crates/cli/src/main.rs` (`0` extra crates).
  - Upgraded Tier 2 `krita_layer_row` / `background_layer_row` (`crates/ui-components/src/{chrome.rs, sidebar.rs}`) with `24×24` thumbnail previews over a shared crisp checkerboard + subtle node-kind corner badge on non-Paint layers (`layers_tab_renders_custom_thumbnail_texture_when_provided`), backed by per-layer dirty-revision texture caching (`CachedLayerThumb` in `crates/gui/src/app/{mod.rs, history_ops.rs, right_sidebar.rs}`) preserving `Stage 5 metric = 58`.
- [x] **Keyboard Repeat & Delete/Backspace Parity Fixes (`crates/gui/src/app/shortcuts.rs`)**:
  - Added `non_repeating_key_pressed` for one-shot shortcuts and `held_clipboard_shortcut` debounce across `egui::Event::Cut` / `Copy` / `Paste` while preserving intentional auto-repeat for `[`/`]`, `Ctrl+Z/Y`, Arrow keys, and `+`/`-` (`clipboard_and_oneshot_shortcuts_ignore_auto_repeat_until_released`).
  - Unified plain `Backspace` with `Delete` for vector item/node deletion and paint/selection pixel clearing (`plain_backspace_clears_selected_pixels_on_paint_layer`).
- [x] **Plans, Archive Cleanup & Open-Source Porting Analysis**:
  - Archived Wave 14 milestone record at [cli-first-waves-1-to-7-completed.md](plans/archive/cli-first-waves-1-to-7-completed.md) and scoped [cli-first-architecture-migration.md](plans/cli-first-architecture-migration.md) to remaining Stages 5 & 6.
  - Added [ui-dialog-semantic-automation.md](plans/ui-dialog-semantic-automation.md) (mouse-free `ui menu`, `ui dialog inspect/set/press`, `ui key`/`text` roadmap).
  - Added [vanishing-point-refine-edge-camera-raw.md](plans/vanishing-point-refine-edge-camera-raw.md) incorporating `photocraft-raw` / `craft-develop`, `matting`, and `vanishing` porting paths.
  - Documented full non-PSD issue audit, `../photocraft` reusable crate/module breakdown (`photocraft-tablet`, `photocraft-raw`, `content_aware`, `color_to_alpha`, `bg_erase`, `mixer`, `text warp/area/trace`), and right-sidebar docking/flyout/mask-thumb mechanisms in [PHOTOCRAFT_REUSE_AND_SIDEBAR_ANALYSIS.md](PHOTOCRAFT_REUSE_AND_SIDEBAR_ANALYSIS.md).
- **Verification**: `python3 scripts/check_architecture.py` (**PASS**, `Stage 5 metric = 58`), `cargo fmt --all -- --check` (**ok**), `cargo clippy --workspace --all-targets -- -D warnings` (**ok**), and `cargo test --workspace` (**141** `painter-core`, **82** `painter-ui-components`, **43** `painter-gui`, **10** `painter-cli`, **6** `painter-plugin-runtime` [1 ignored] = **282 passed**, 0 failed).
