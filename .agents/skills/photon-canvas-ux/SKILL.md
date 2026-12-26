---
name: photon-canvas-ux
description: >-
  Canvas interaction, unified Krita Paint control standard, touch parity, and
  GPU hot-path performance invariants for photon-painter. Activate when adding
  or editing canvas tools, gestures, scroll-wheel actions, modifier drags,
  shortcuts, cursors, or interactive previews.
---

# Photon Painter Canvas UX & Performance

## 1. Unified Krita Paint Control Standard
All canvas gestures, scroll-wheel actions, modifier drags, ToolRail ordering, and single-key shortcuts follow **one unified Krita Paint standard** (legacy `"photoshop"`/`"hybrid"` settings normalize cleanly to `Krita`):

- **Navigation**: plain scroll zooms (`Ctrl+Scroll` pans vertically, `Shift+Scroll` pans horizontally); `Space+Drag` / `Middle-Drag` pans; `Ctrl+Space+Drag` / `Ctrl+Middle-Drag` zooms smoothly; `Shift+Space+Drag` / `Shift+Middle-Drag` rotates; `1/2/4/5/6` = Zoom 100% / Fit / Rotate −15° / Reset / +15°; `M` = Mirror; `W` = Wrap-Around; `Tab` = Canvas-Only; `F11` = Screen Mode; Right-click = Pop-up Palette.
- **Painting & Color**: `B` = Freehand Brush (`Shift+B` cycles Vector Brush); `E` = Eraser Mode (`Shift+E` = Eraser); `V` = Brush Line; `F` = Fill Bucket (`Shift+F` = Enclose & Fill); `G` = Gradient; `Shift+Left-Drag` resizes brush; `Ctrl+Left-Click` samples color across all Paint/Fill/Retouch tools; `Alt+Click` sets Clone/Healing source.
- **Move, Transform & Selection**: `T` = Move Tool (default `MoveMode::CurrentLayer`, `Ctrl` temporarily inverts `CurrentLayer` ↔ `ContentLayer`, `Ctrl+Alt+Click` cycles overlapping layers, `Shift+Click` toggles multi-select, atomic 1-step Undo on raster selection move); `Ctrl+T` = Transform Tool; `Shift+T` = Type Tool; `C` = Crop; `Shift+M` = Marquee (`Space+Drag` repositions live); `L` = Lasso; `Shift+W` = Quick/Contiguous Select; 5 boolean modes (`Replace`, `Add`, `Subtract`, `Intersect`, `Xor`); `Ctrl+Shift+A` / `Ctrl+D` = Deselect; `A` = Select Shapes (`PathSelect`, direct bounding-box handles) / `Shift+A` cycles `DirectSelect` (Edit Shapes).

Add unit tests exercising any new canvas input, modifier, or shortcut.

## 2. Five Performance Invariants
1. **Separate hot-path from `refresh_snapshot()`**: never rebuild menus, sidebar, thumbnails, or histogram during continuous pointer drag, scrubber drag, pan/zoom/rotate, or transform.
2. **GPU-first interactive preview**: render drag previews via GPU quads/UV/overlays; commit CPU raster/resample on release or `Commit`.
3. **Dirty-rect / `256×256` tile bounds**: never scan, clone, or re-upload the full canvas for local edits.
4. **Viewport / proxy LOD**: run live slider previews for full-image `O(W×H)` effects on visible viewport or downscaled proxy/mip; run full-res only on `OK` / `Commit`.
5. **Thin `UiSnapshot` & short `Session` locks**: keep GPU textures, mip caches, and thumbnails in `L6` LRU/revision-keyed caches.

## 3. Interaction Parity Checklist
- Handle `iced::Event::Touch` directly before mouse guards on interactive stages, scrubbers, and color pickers.
- Isolate right-click (context menu/picker only — never paints/selects/commits).
- Respect `rotation + mirror_h` in `draw_brush_cursor` and transform/crop cursor overrides.
- Route Quick Mask & Layer Mask painting through `ActiveStrokeSession` with tile-safe snapshot compositing.
- Hoist `CoverageBuffer` tile lookup outside inner pixel loops.
