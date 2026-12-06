# Photon Painter

Native Rust 2024 / `egui` / OpenGL (`glow`) painting studio built on [`photon-framework`](https://github.com/tienv2i/photon-framework), designed with a clean, refined, consistent studio UI inspired by Patchy and Krita.

## Key Capabilities

- **Live Brush & Painting Engine**: Snapshot Compositor (`coverage_acc` prevents alpha-buildup seams), 8 built-in presets, stabilizer, footprint cursor, **freehand Start & End Taper (`start_taper_pct` / `end_taper_pct`)** with exact post-stroke tail replay & `Shift+Click` straight-line taper, **Krita Quick Brush Resize (`Shift + Left-Drag`)**, `[` / `]` proportional size & `Shift+[` / `Shift+]` hardness steps, and **Krita Quick Color Sampler (`Ctrl + Click/Drag`)** with 2-half comparison ring.
- **Layers, Masks & Layer Styles (`fx`)** — Expand Vector Layers into individual shapes, paths and text. Each object supports its own visibility, lock, opacity, blend mode (18 modes including Color/Linear Burn & Dodge, Hard Light, Exclusion, Hue/Saturation/Color/Luminosity) and stacking order. **Layer Style / Blending Options (`fx`)** provides non-destructive **Drop Shadow**, **Inner Shadow**, **Outer Glow**, **Inner Glow**, **Stroke** (`Outside`/`Inside`/`Center`), **Color Overlay**, **Gradient Overlay**, **Bevel & Emboss** (`Inner`/`Outer`), 5 built-in Style Presets, separated `Fill` vs `Opacity`, `R`/`G`/`B` channel toggles, and **Blend If** (`Alt+Drag` split sliders) with Live Preview, clickable `fx` badges on the Layers Panel, 1-step Undo, and `.ora` persistence. The Layers Panel right-click context menu exposes **Blending Options**, **Copy/Paste/Clear Layer Style**, **Duplicate**, **Merge Down**, **Merge Visible**, **Flatten Image**, **Rasterize Layer**, **Rasterize Text**, and Background/empty-space actions. Duplicate Layer (`Ctrl+J`) copies Paint, Vector and Group layer data, including children and masks, in one undoable operation. Gaussian Blur Filter Masks and Transform Masks remain editable in Photon Painter’s OpenRaster metadata. Both `Flatten Image` and `Rasterize Layer` support one-step Undo/Redo.
- **Krita Layer Tree & Unified 2-Axis Apply Pipeline**: 7 layer kinds (`Paint`, `Group`, `Vector`, `Filter`, `Clone`, `File`, …), 4 mask kinds, **live per-layer 24×24 thumbnails** (Paint, Vector/Text, Fill, Mask grayscale matte, and composited Groups, plus CLI `layer thumbnail`), `AlphaLock` / `InheritAlpha` / color labels, and unified target resolution (`ActiveLayer`, `AllLayers`, `SelectionMask` + `clip_to_selection`) with non-destructive Vector protection.
- **Full Selection Suite & Quick Mask (`Q`)**: 8-bit grayscale `SelectionMask`, Rectangular & Elliptical Marquee (`Shift` 1:1, `Alt` from center), Freehand & Polygonal Lasso, Magic Wand (`Contiguous`, `Sample All Layers`, `Anti-alias`), `Select > Modify` (`Feather` `Shift+F6`, `Expand`, `Contract`, `Border`, `Smooth`), `Reselect` (`Ctrl+Shift+D`), `Select from Layer Alpha` (`Ctrl+Click` layer row), `Show/Hide Edges` (`Ctrl+H`), and live Brush/Eraser/Gradient painting in Quick Mask (`Q`).
- **Filter & Adjustment Suite (60–120fps LUT Live Preview)**:
  - `Filter > Adjust`: `Auto Contrast`, `Auto Levels`, `Auto Color`, `Brightness / Contrast...`, `Hue / Saturation / Lightness...` (`Ctrl+U`), `Levels...` (`Ctrl+L`, real histogram), `Curves...` (`Ctrl+M`, Fritsch-Carlson monotone cubic spline), `Invert` (`Ctrl+I`), `Desaturate` (`Ctrl+Shift+U`).
  - `Filter > Blur`: `Gaussian Blur...` (3-pass separable box blur).
  - `Filter > Enhance`: `Sharpen...` (Unsharp Mask).
  - `Filter > Liquify...` (`Ctrl+Shift+X`): Interactive mesh warp dialog (`Push`, `Bloat`, `Pucker`, `Twirl`, `Freeze`, `Reconstruct`).
- **Document Geometry, Unified Move Tool, Align/Distribute & Transform**:
  - `Image Size...` (`Ctrl+Alt+I`) & `Canvas Size...` (`Ctrl+Alt+C`) with `SizeBinding` (2-of-3 locks + `px/pt/in/cm/mm` + free-text ratio), Paper/Standard/LoRA presets, 3×3 Anchor Grid, 8 premultiplied-alpha-safe resample kernels (`Nearest`, `Bilinear`, `Bicubic`, `Catmull-Rom`, `Mitchell`, `Gaussian`, `Lanczos2`, `Lanczos3`), `Exact` / `Pad Fill`, and non-destructive live preview.
  - `Crop Tool (C)` (8 handles + Rule of Thirds + aspect presets) & `Image > Crop to Selection`. Image Size, Canvas Size and Crop update vector geometry, raster content and selection together with Undo/Redo.
  - **Unified Move Tool (`V`)**: Auto-Select (`Layer` / `Group`), marquee multi-layer selection, hover outline, right-click layers-under-pointer menu, `Show Transform Controls`, multi-layer Paint + Vector dragging, `Alt+Drag` duplicate, `Shift` axis-lock, arrow nudge, and 6 Align + 6 Distribute operations.
  - **Free Transform (`Ctrl+T`) & Transform Each (`Ctrl+Alt+Shift+D`)**: `Free` (Scale/Rotate), `Skew`, `Distort`, `Perspective` (`QuadInverseHomography`), and **4×4 Bicubic Bézier Warp** (6 presets + `Bend %` + 16 control points), visual top Rotation Handle with Live Angle HUD & `15° / 45° / 90°` Shift snap ticks, freely draggable Pivot reticle (`Double-Click` / `Alt+Click` to re-center) + compact 3×3 Reference Point selector on the toolbar, 8 interpolation filters, flip/rotate (`Alt+H`/`Alt+V`/`Alt+R`), mode keys (`1`–`5`), toolbar `Apply (Enter)` / `Cancel (Esc)`, plus **`Transform Each & Clone`** (`Copies = 0..=100` progressive clones, Per-Object Origin, deterministic `Random`, Skew/Reflect/Scale Strokes, Live Preview) and **`Transform Again` (`Ctrl+Shift+T`)**.
- **Fill, Gradient, Retouch, Vector & Live Text**:
  - `Fill Tool (G)`: Tolerance, `Grow (0..8 px)`, `Contiguous`, `Sample All Layers`, Selection & AlphaLock aware.
  - `Gradient Tool (Shift+G)`: 6 geometries (`Linear`, `Bilinear`, `Radial`, `Square`, `Conical`, `Spiral`), 3 repeat modes (`None`, `Forwards`, `Alternating`), `Blend Mode`, `Opacity %`, Bayer dithering, Quick Mask support, **interactive live preview + on-canvas Start/End handle dragging + `Apply (Enter)` / `Cancel (Esc)`**, read-only toolbar preset dropdown (8 built-in dynamic/static presets + JSON-persisted custom presets), dedicated Tier 2 **`Gradient Editor`** (native `color_cube_picker` + full `ColorPickerDialog` + `OS Screen Color Picker`) and **`Manage Gradient Presets`** (Master–Detail, built-in read-only protection).
  - **Retouch Tools**: `Clone Stamp (S)`, `Blur / Sharpen / Smudge (Shift+R)`, and `Dodge / Burn / Sponge (O)`.
  - **Vector & Live Text**: `Select Shape (A)` with persistent Oriented Bounding Boxes (OBB), live Rotation Handle, free Pivot, and **`Edit Path` (`Shift+A`) 5-mode flyout** (`Select`, `Add Node (+)`, `Delete Node (-)`, `Slice / Cut Path` at nodes or segments, `Convert / Break Corner` for `Corner`/`Cusp`/`Smooth` tangents + persistent `Alt+Drag` handle break), parametric **Live Corner Widgets** (uniform / `Alt+Drag` per-corner rounding, double-click reset, `R: …px` HUD), **Direct Curve Drag** (drag any Bézier segment to bend handles 1:1; `Shift+Drag` to translate endpoints), inline **Fill / Stroke swatch popups** (`color_cube_picker` + `None` / `Solid` / `Gradient` + FG/BG) available in both `Select Shape` and `Edit Path`, `VectorFillRule` (`NonZero`/`EvenOdd`), open-path fill preservation, dashed/dotted strokes (`stroke_dash`), `LineCap` / `LineJoin` / `StrokeAlign` (`Center`/`Inside`/`Outside`), **`Path → Expand Stroke (Outline)`**, **`Offset Path (+/-8 px)`**, **`Join Open Paths`**, **`Cut Path at Selected Node`**, **`File → Import SVG as Vector...`** (editable Bézier import via `usvg`), `Shape Tool (U)` (`Line`, `Rectangle`, `RoundedRect`, `Ellipse`, `Polygon`, `Star` with live `↑`/`↓` corner/sides adjustment while dragging), `Pen / Node Edit Tool (P)` (Cubic Bézier + de Casteljau splitting), and **Live Text Objects (`T`)** (`usvg`/`resvg` rasterizer, Bold/Italic/Outline, **inline Fill & Outline color swatches** synced with FG/BG Color Panel, **non-blocking background OS font loader**, oriented rotated preview mesh, click/double-click re-editing, `.ora` JSON persistence, and headless CLI `vector add-text` / `update-text` / `rasterize-text`). The Vector Layer context menu also exports standalone SVG with text converted to outlines and synced `fill-rule` / `stroke-dasharray` / `stroke-linecap` / `stroke-linejoin`.
- **Automation-Agent-First & CLI-First Control (`photon-painter-ctl` & `photon-painter-mcp`)**: Full hierarchical clap CLI, NDJSON `batch` / `Journal` replay (`0-divergence` headless scenarios), interactive live sessions (`Transform`, `Crop`, `Filter Preview`, `Gradient`, `Layer Style FX`), Retouch, Liquify, Vector Path/Text ops, pixel/histogram inspection (`probe pixel`, `probe histogram`), JSON Schema discovery (`schema`), and Rhai Code Mode MCP server. See [CLI, Headless & MCP API Reference](docs/CLI_AND_PROTOCOL_API.md).
- **Clipboard, Channels & Atomic `HistoryTransaction` Undo/Redo**:
  - System + internal clipboard (`Cut`, `Copy`, `Copy Merged`, `Paste`, `Paste into Selection`, `New from Clipboard`), RGB/R/G/B channel solo views (`Ctrl+2`..`Ctrl+5`) & saved selections, and single-timeline undo/redo for `PixelPatch`, `VectorLayerPatch`, `SelectionPatch`, and `DocumentGeometry`.
- **Recent Files** — **File → Open Recent** and Home share a per-profile list. Selecting an open file focuses its tab, and selecting a missing file removes its entry.
- **Seamless Studio Chrome**: Unified `22px` options toolbars with click-to-type scrubbers and EN/VI hover tooltips, collapsible 1-column / 2-column Tool Rail (`»`/`«` toggle + scroll + pinned FG/BG & Quick Mask + sub-tool flyouts), centralized **Shortcut Registry** with selectable **Photoshop** (default) and **Krita** presets in Preferences + `F1` Keyboard Shortcuts reference, Krita canvas navigation (Pan, Zoom ladder, Free Rotate + Compass HUD, Mirror View, Rulers `Ctrl+R`, Grid `Ctrl+'`, Guides `Ctrl+;`), Color Picker + OS Screen Color Picker, OpenRaster (`.ora`) & PNG/JPEG/WebP I/O.

## Plugins

Install a `.photon-plugin` archive through **Plugins → Plugin Manager → Install from File**, then enable it. The manager shows a Settings button for plugins that declare a settings dialog.

- **Remove Background** runs locally on CPU. Its model manager lists eight segmentation models and two ViTMatte models with Download, Delete and Refresh controls. Applying the result creates an editable Transparency Mask.
- **Plugins → Gemini Dewatermark** contains **Simple…** and **Advanced…**. Advanced includes a mask canvas and a preview that moves with the dialog. Both modes apply their result as one undoable pixel edit.

[Plugin guide and model list](docs/PLUGINS.md)

## 3-Tier Architecture

1. **Tier 1 — Framework & Pure Engine (0% GUI)**
   - `crates/protocol` (`painter-protocol`): `AppState`, `AppCommand`, `AppQuery`, `AppEvent`, `ResampleFilter`, `GradientParams`, `ShapeKind`, JSON schemas.
   - `crates/core` (`painter-core`): Deterministic `AppCore` reducer + pure Rust `engine/` (`surface`, `blend`, `brush`, `selection`, `apply`, `history`, `adjust`, `filter`, `transform`, `align`, `fill`, `gradient`, `vector`, `retouch`, `channel`, `clipboard`, `liquify`).
   - `crates/host`, `crates/headless`, `crates/cli` (`photon-painter-ctl`), `crates/mcp` (`photon-painter-mcp`, Rhai Code Mode MCP server).
   - `crates/plugin-api` defines manifests and worker messages. `crates/plugin-runtime` manages packages and worker processes without GUI dependencies.

2. **Tier 2 — Sharp Studio UI Components (`crates/ui-components`, 0% core / `fw-*`)**
   - `theme`, `fonts` (single-active embedded `Noto Sans/Serif/Mono` for UI chrome + lazy non-blocking OS font options for Text Tool), `icons` (100% SVG via `resvg`), `i18n` (EN/VI), `button`, `dialog` (`dim_backdrop`), `panel`, `sidebar` (`Layers`/`Channels`/`Paths` + right-click context menus + Tool Rail + Right Dock), `chrome`, `canvas_view`, `color_picker`, `color_panel`, `new_document`, `brush_ui`, `filter_ui`, `size_ui`, `gradient_ui`, `liquify_ui`, `options_toolbar_ui`, `menubar`, `tool_rail`, `status_bar`, `bottom_panel`, `studio_dialogs`, `shortcuts`, `intent`.

3. **Tier 3 — Main GUI Shell (`crates/gui` — `photon-painter`)**
   - Thin GUI shell modules under `crates/gui/src/` and `crates/gui/src/app/` wiring `AppState` / `CoreRenderSnapshot` into Tier 2 pure components and dispatching `AppCommand`s via `painter-host` (`Journal` + Unix IPC).

## Documentation

- [Architecture Overview](docs/ARCHITECTURE.md)
- [CLI, Headless & MCP API Reference](docs/CLI_AND_PROTOCOL_API.md)
- [CLI-First Migration Roadmap](docs/plans/cli-first-architecture-migration.md)
- [Semantic UI & Dialog Automation Plan](docs/plans/ui-dialog-semantic-automation.md)
- [Feature Plan: Vanishing Point, Refine Edge & Camera Raw](docs/plans/vanishing-point-refine-edge-camera-raw.md)
- [PhotoCraft Reuse & Right Sidebar Analysis](docs/PHOTOCRAFT_REUSE_AND_SIDEBAR_ANALYSIS.md)
- [UI Component & Layout Guidelines](docs/UI_GUIDELINES.md)
- [Handoff & Progress Tracker](docs/HANDOFF.md)
- [Plugin packages and API](docs/PLUGINS.md)
- [Plugin API quick reference](docs/PLUGIN_API_QUICKREF.md)

## Quick Commands

```bash
just dev            # Run GUI in isolated dev profile
just headless       # Run headless daemon in isolated dev profile
just plugin-dev remove-background   # Build and link a plugin by name into the dev profile
just install-dev    # Build & install side-by-side dev channel (~/.local/bin/photon-painter-dev + icon + .desktop + MIME/default apps)
just relink-dev     # Re-stage dev wrapper/icon/.desktop without rebuilding
just uninstall-dev  # Remove dev channel from ~/.local
just mcp            # Launch Rhai Code Mode MCP server over stdio
python3 scripts/check_architecture.py   # Verify Tier 1/Tier 2 boundaries
just check          # cargo fmt --check + clippy -D warnings + cargo test --workspace
```
