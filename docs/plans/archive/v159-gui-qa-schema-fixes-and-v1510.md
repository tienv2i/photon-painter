# Plan: v1.5.9 GUI QA — Command Schema Fixes & v1.5.10 Version Bump

> **Status:** Completed (archived)
> **Created:** 2026-12-24
> **Based on:** QA pass on live v1.5.9 X11 GUI (`target/debug/photon-painter`, VI/EN + Light/Dark)

## Findings from QA
- `painter.view.zoomSet`: `params_schema` was bare `{"type":"object"}` while handler requires numeric `zoom`.
- `painter.shape.create`: bare schema while handler requires `x0`, `y0`, `x1`, `y1` plus optional kind/target_mode/style options.
- `painter.brush.set`: schema omitted foreground color; handler only read `color` although summary promised FG color (and `fg_color` was silently ignored).

## Phase 1 — Explicit Schemas & Regression Tests (`L2`)
- `crates/engine-painter/src/commands/doc.rs`: `zoomSet` → `cmd_schema` with `required: ["zoom"]`, `zoom` 0.05..=32, `fit_zoom`, `anchor_stage`, `stage_size`.
- `crates/engine-painter/src/commands/vector.rs`: `shape.create` → `cmd_schema` with `required: ["x0","y0","x1","y1"]`, `kind` (all `ShapeKind` ids), `target_mode` (`vector`/`auto`/`raster_float`), fill/stroke color and style, `path_op`, corners, sides, star ratio, `add_to_active`.
- `crates/engine-painter/src/commands/paint.rs` + `paint_handlers.rs`: document `color` and `fg_color` alias; handler accepts both via `color.or_else(|| fg_color)`.
- `crates/engine-painter/src/command_schema_tests.rs` (registered in `lib.rs`): 4 headless tests covering schema metadata, validation errors on empty params, FG color via both keys (and persistence across option edits), and float-rasterized shape not adding a layer.
- **DoD**: `cargo xtask ci` passes (418 `engine-painter` tests + workspace), verified via CLI `commands`, headless `serve` batch, and live GUI instance `7889` (screenshot `/tmp/opencode/fix1-gui.png`).

## Phase 2 — Version Bump `v1.5.9` → `v1.5.10`
- Bump `[workspace.package].version` in `Cargo.toml` to `1.5.10` and regenerate `Cargo.lock`.
- Update README heading/badge to `v1.5.10` (and `--version` example).
- Update `install.sh`: `DEFAULT_VERSION="v1.5.10"` and `--help` examples; verify `select_asset` patterns still match release artifacts; `bash -n install.sh`.
- **DoD**: `cargo xtask ci` passes, `cargo build --release --locked` compatible lockfile, `bash -n install.sh` passes.

## Phase 3 — Archive Plan, Commit, Push & Tag
- Archive this plan to `docs/plans/archive/`.
- Commit fixes, plan, and release bump; push `main` and tag `v1.5.10` to trigger `.github/workflows/release.yml`.

## Out of Scope / Follow-ups
- Remaining bare-schema commands such as `painter.layer.addGradientFill` (within current `bare_count <= 240` guard; handle in a separate pass).
- `Unsaved Changes` Cancel history-entry observation (needs dedicated reproduction).
