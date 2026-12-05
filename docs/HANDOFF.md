# Photon Painter — Progress & Handoff

- **Last Updated**: 2026-12-05
- **Repository**: `git@github.com:tienv2i/photon-painter.git` (branch `main`)
- **Workspace Status**: All checks green (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` **48/48 passed**, `cargo build -p painter-gui`).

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

---

## Verification Summary

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS (0 warnings) |
| `cargo test --workspace` | PASS (**48/48**: 22 `painter-core`, 4 `painter-gui`, 22 `painter-ui-components`) |
| `cargo build -p painter-gui` | PASS |

---

## Next Backlog Ideas
- Serialize/deserialize `VectorShapeItem` layers in `.ora` / SVG sidecar export and scale vector coordinates during `Image Size` / `Canvas Size` / `Crop`.
- Retouch tools (`Clone Stamp`, `Blur Brush`, `Dodge / Burn`) & `Text Tool (T)` live text layer editing.
- Non-destructive `Filter Mask` & `Transform Mask` live compositing pipeline.
- Projective (`Distort` / `Perspective`) & `Warp` mesh transforms.
