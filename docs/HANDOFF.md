# Photon Painter — Progress & Handoff

- **Last Updated**: 2026-12-05
- **Repository**: `git@github.com:tienv2i/photon-painter.git` (branch `main`)
- **Workspace Status**: All checks green (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` **60/60 passed**, `cargo build -p painter-gui -p painter-cli -p painter-mcp`).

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

---

## Verification Summary

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS (0 warnings) |
| `cargo test --workspace` | PASS (**60/60**: 30 `painter-core`, 8 `painter-gui`, 22 `painter-ui-components`) |
| `cargo build -p painter-gui -p painter-cli -p painter-mcp` | PASS |

---

## Next Backlog Ideas
- Scale vector coordinates automatically during `Image Size` / `Canvas Size` / `Crop`.
- Non-destructive `Filter Mask` & `Transform Mask` live compositing pipeline.
- Standalone SVG export for `Vector` layers.
