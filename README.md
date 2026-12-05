# Photon Painter

Native Rust 2024 / `egui` / OpenGL (`glow`) painting studio built on [`photon-framework`](https://github.com/tienv2i/photon-framework), designed with a sharp (`CornerRadius::ZERO`), seamless studio UI inspired by Patchy and Krita.

## Key Capabilities

- **Live Brush & Painting Engine**: Snapshot Compositor (`coverage_acc` prevents alpha-buildup seams), 8 built-in presets, stabilizer, footprint cursor, **Krita Quick Brush Resize (`Shift + Left-Drag`)**, `[` / `]` proportional steps, and **Krita Quick Color Sampler (`Ctrl + Click/Drag`)** with 2-half comparison ring.
- **Krita Layer Tree & Unified 2-Axis Apply Pipeline**: 7 layer kinds (`Paint`, `Group`, `Vector`, `Filter`, `Clone`, `File`, …), 4 mask kinds, `AlphaLock` / `InheritAlpha` / color labels, and unified target resolution (`ActiveLayer`, `AllLayers`, `SelectionMask` + `clip_to_selection`) with non-destructive Vector protection.
- **Full Selection Suite & Quick Mask (`Q`)**: 8-bit grayscale `SelectionMask`, Rectangular & Elliptical Marquee (`Shift` 1:1, `Alt` from center), Freehand & Polygonal Lasso, Magic Wand (`Contiguous`, `Sample All Layers`, `Anti-alias`), `Select > Modify` (`Feather` `Shift+F6`, `Expand`, `Contract`, `Border`, `Smooth`), `Reselect` (`Ctrl+Shift+D`), `Select from Layer Alpha` (`Ctrl+Click` layer row), `Show/Hide Edges` (`Ctrl+H`), and live Brush/Eraser/Gradient painting in Quick Mask (`Q`).
- **Filter & Adjustment Suite (60–120fps LUT Live Preview)**:
  - `Filter > Adjust`: `Auto Contrast`, `Auto Levels`, `Auto Color`, `Brightness / Contrast...`, `Hue / Saturation / Lightness...` (`Ctrl+U`), `Levels...` (`Ctrl+L`, real histogram), `Curves...` (`Ctrl+M`, Fritsch-Carlson monotone cubic spline), `Invert` (`Ctrl+I`), `Desaturate` (`Ctrl+Shift+U`).
  - `Filter > Blur`: `Gaussian Blur...` (3-pass separable box blur).
  - `Filter > Enhance`: `Sharpen...` (Unsharp Mask).
- **Document Geometry, Crop & Transform**:
  - `Image Size...` (`Ctrl+Alt+I`) & `Canvas Size...` (`Ctrl+Alt+C`) with `SizeBinding` (2-of-3 locks + `px/pt/in/cm/mm` + free-text ratio), Paper/Standard/LoRA presets, 3×3 Anchor Grid, 5 premultiplied-alpha-safe resample kernels (`Nearest`, `Bilinear`, `Bicubic`, `Gaussian`, `Lanczos`), `Exact` / `Pad Fill`, and non-destructive live preview.
  - `Crop Tool (C)` (8 handles + Rule of Thirds + aspect presets) & `Image > Crop to Selection`.
  - `Move Tool (V)`, `Free Transform (Ctrl+T)` (scale/rotate/translate/flip), `Image > Image Rotation`, and `Layer > Transform`.
- **Fill, Multi-Stop Gradient & Vector/Shape/Node Editing**:
  - `Fill Tool (G)`: Tolerance, `Grow (0..8 px)`, `Contiguous`, `Sample All Layers`, Selection & AlphaLock aware.
  - `Gradient Tool (Shift+G)`: 6 geometries (`Linear`, `Bilinear`, `Radial`, `Square`, `Conical`, `Spiral`), 3 repeat modes (`None`, `Forwards`, `Alternating`), multi-stop `GradientRampEditor`, Bayer dithering, and Quick Mask support.
  - `Shape Tool (U)` (flyout: `Line`, `Rectangle`, `RoundedRect`, `Ellipse`, `Polygon`, `Star`) & `Pen / Node Edit Tool (P)` (Cubic Bézier drawing + anchor/handle dragging, smooth/cusp toggle, de Casteljau segment splitting) — non-destructive on `Vector` layers, anti-aliased rasterize on `Paint` layers.
- **Atomic `HistoryTransaction` Undo/Redo**: Single-timeline undo/redo for `PixelPatch`, `SelectionPatch`, and `DocumentGeometry`.
- **Seamless Studio Chrome**: Collapsible 1-column / 2-column Tool Rail (`»`/`«` toggle + scroll + pinned FG/BG & Quick Mask + sub-tool flyouts), Krita canvas navigation (Pan, Zoom ladder, Free Rotate + Compass HUD, Mirror View), Color Picker + OS Screen Color Picker, OpenRaster (`.ora`) & PNG/JPEG/WebP I/O.

## 3-Tier Architecture

1. **Tier 1 — Framework & Pure Engine (0% GUI)**
   - `crates/protocol` (`painter-protocol`): `AppState`, `AppCommand`, `AppQuery`, `AppEvent`, `ResampleFilter`, `GradientParams`, `ShapeKind`, JSON schemas.
   - `crates/core` (`painter-core`): Deterministic `AppCore` reducer + pure Rust `engine/` (`surface`, `blend`, `brush`, `selection`, `apply`, `history`, `adjust`, `filter`, `transform`, `fill`, `gradient`, `vector`).
   - `crates/host`, `crates/headless`, `crates/cli` (`photon-painter-ctl`), `crates/mcp` (`photon-painter-mcp`, Rhai Code Mode MCP server).

2. **Tier 2 — Sharp Studio UI Components (`crates/ui-components`, 0% core / `fw-*`)**
   - `theme`, `fonts` (single-active embedded `Noto Sans/Serif/Mono`), `icons` (100% SVG via `resvg`), `i18n` (EN/VI), `button`, `dialog` (`dim_backdrop`), `panel`, `sidebar` (1-col/2-col Tool Rail + resizable Right Dock), `chrome`, `canvas_view`, `color_picker`, `new_document`, `brush_ui`, `filter_ui`, `size_ui`, `gradient_ui`.

3. **Tier 3 — Main GUI Shell (`crates/gui` — `photon-painter`)**
   - `app.rs`, `filters.rs`, `size_dialogs.rs`, `selection_ui.rs`, `drawing_tools.rs`, `io.rs`, `screen_picker.rs`.

## Documentation

- [Architecture Overview](docs/ARCHITECTURE.md)
- [Handoff & Progress Tracker](docs/HANDOFF.md)

## Quick Commands

```bash
just dev            # Run GUI in isolated dev profile
just install-dev    # Build & install side-by-side dev channel (~/.local/bin/photon-painter-dev + icon + .desktop)
just relink-dev     # Re-stage dev wrapper/icon/.desktop without rebuilding
just uninstall-dev  # Remove dev channel from ~/.local
just mcp            # Launch Rhai Code Mode MCP server over stdio
just check          # cargo fmt --check + clippy -D warnings + cargo test --workspace
```
