# Plugin API Quick Reference (for agents)

This is a condensed map of the current Photon Painter plugin system. Read
`docs/ARCHITECTURE.md`, `docs/UI_GUIDELINES.md` and `docs/PLUGINS.md` in full
when changing the host, UI or protocol. For a new external worker plugin, this
file plus the `plugins/remove-background` example is usually enough.

## 1. Where plugin code lives

| Area | Files | Rule |
|---|---|---|
| API types | `crates/plugin-api/src/lib.rs` | GUI-free (`serde` only). Manifest, settings, JSONL requests/responses. |
| Runtime | `crates/plugin-runtime/src/lib.rs` | GUI-free. Package install/validate, profile settings, worker supervision. |
| Tier 2 UI | `crates/ui-components/src/plugin_ui.rs` | Declarative Manager + settings/action dialogs, `State + Outcome`. |
| Tier 2 studio | `crates/ui-components/src/plugin_canvas.rs` | Reusable image + mask-brush studio dialog (`canvas_studio` layout). |
| Tier 3 host | `crates/gui/src/plugin_bridge.rs` | Thin wiring: source snapshot → worker → preview/history. |
| Examples | `plugins/remove-background/` | Standalone Cargo workspace, not a member of the root workspace. |

New worker plugins belong under `plugins/<id>/` as standalone crates/packages
(exactly like `remove-background`) unless the task explicitly asks to change
the host.

## 2. Package format

A `.photon-plugin` archive is a ZIP whose root contains:

- `plugin.json` — manifest
- one executable — path must be relative, inside the package, no symlinks
- optional assets/licenses

Install via **Plugins → Plugin Manager → Install from File**. The runtime
validates: `id` (ASCII alnum/`.`/`-`/`_`, <= 100), `api_version` equal to
`painter_plugin_api::API_VERSION` (currently `1`), non-empty actions, unique
setting/action ids, dialog fields must reference existing settings, executable
inside package. Folder name in the profile must equal `manifest.id`.

Profile location: `<config>/<photon-painter[-dev]>/plugins/`:
- `packages/<plugin.id>/` (directory or symlink)
- `preferences.json`: `{ "<id>": { "enabled": bool, "values": { ... } } }`

## 3. Manifest (plugin.json)

Minimal shape:

```json
{
  "id": "org.example.plugin",
  "version": "0.1.0",
  "api_version": 1,
  "name": { "en": "Example", "vi": "Ví dụ" },
  "description": { "en": "...", "vi": "..." },
  "executable": "photon-example",
  "warm_up": false,
  "settings": [],
  "actions": [
    {
      "id": "example-action",
      "label": { "en": "Example…", "vi": "Ví dụ…" },
      "input": "active_raster_layer",
      "output": "alpha_mask",
      "dialog": {
        "title": { "en": "Example", "vi": "Ví dụ" },
        "fields": ["setting-id"]
      }
    },
    {
      "id": "example-advanced",
      "label": { "en": "Example — Advanced…", "vi": "Ví dụ — Nâng cao…" },
      "input": "active_raster_layer",
      "output": "rgba",
      "dialog": {
        "title": { "en": "Example — Advanced", "vi": "Ví dụ — Nâng cao" },
        "layout": "canvas_studio",
        "fields": ["setting-id"]
      }
    }
  ]
}
```

`Text` requires `en`, optional `vi`; `Text::localized(vi)` falls back to `en`.

### Settings

`Setting` = `{ id, label: Text, tooltip?: Text, type, ... }`:

- `"type": "bool"` → `{ "default": bool }`
- `"type": "integer"` → `{ "min": i32, "max": i32, "default": i32 }`
- `"type": "choice"` → `{ "values": [{ "value", "label" }], "default": string }`

`Manifest::normalize()` drops invalid values and fills defaults. GUI renders
these automatically via Tier 2 `sharp_checkbox`, `sharp_scrubber`,
`sharp_dropdown_tipped` inside `setting_row`; do not write custom widgets.

Actions with `dialog: null`/missing start immediately; actions with a dialog
open the declarative Tier 2 modal first.

`action.group: Text?` folds actions into a nested submenu:

```
Plugins → <plugin name> → <group> → (action A, action B, …)
```

Ungrouped actions appear directly under the plugin name. Gemini Dewatermark
omits `group` so Simple and Advanced share one submenu.

`dialog.layout` selects the window (default `"form"`):

- `"form"` — compact modal listing `fields`.
- `"canvas_studio"` — large studio window built by the host: left = the active
  layer image with a mask brush canvas (brush / eraser / rect, soft brush,
  pan, zoom, undo/redo, clear, preview overlay), right = `fields` rendered as
  the settings sidebar with Preview. Apply appears in the footer. The host knows nothing
  about the plugin's domain: it only hands over the image and the painted
  Gray8 mask. Live preview re-runs the worker only after the last edit and at
  least `300 ms` apart (`PREVIEW_MIN_INTERVAL`); `Preview`/`Apply` run
  immediately. Several actions per plugin is the supported way to offer a
  simple and an advanced mode.
  `InputKind` is currently only `active_raster_layer`. `OutputKind` is
  `alpha_mask` or `rgba`; see §7.

### Settings dialog (`settings_dialog`)

An optional, top-level manifest key declaring the dialog opened by
**Plugin Manager → Settings**. **No declaration ⇒ no Settings button** (the
plugin's action dialogs are *not* reused here).

```json
"settings_dialog": {
  "title": { "en": "Example · Settings", "vi": "Ví dụ · Cài đặt" },
  "description": { "en": "Pick the default model.", "vi": "Chọn model mặc định." },
  "layout": "model_manager",
  "fields": ["model"],
  "download": { "field": "model", "status": "model-status.jsonl" }
}
```

- `layout`: `"form"` (default) renders `fields` only; `"model_manager"` adds a
  model list with per-row **Download** / **Delete** and a footer **Refresh**.
- `fields`: setting ids shown in the dialog (empty ⇒ all settings).
- `download.field`: the `choice` setting whose `values` are models. Each value
  becomes one row; installed state and size come from the worker's report.
- `download.status`: relative path (inside the package) the worker writes its
  JSON-lines status report to.

Model-manager contract (host ⇄ worker):

- The host calls `invoke` with `action: "__photon_model_status"` (1×1 RGBA
  input) and injects hidden settings:
  - `__photon_model_cache_dir` — absolute per-profile cache directory
    (`<config>/<photon-painter[-dev]>/plugins/cache`).
  - `__photon_status_path` — the relative `download.status` path (worker CWD
    is the package root).
- The worker writes one JSON object per line to that path:
  `{ "model": "<choice value>", "installed": true, "bytes": 12345 }`.
- **Download** invokes the action `"download-model"` with the selected model
  stored in `download.field`; the worker downloads (with `JobProgress`) and
  writes a one-byte alpha-mask acknowledgement. **Delete** invokes the same
  action with `__photon_model_op` set to `delete`. The worker owns the model
  cache and removes the model there. Painter requests a fresh status report
  after either operation.
- `normalize()` strips `__photon_*` keys, so they are never persisted.
- Host helpers: `Registry::cache_dir()`, `Registry::package_file(pkg, rel)`,
  `Runtime::model_status(pkg, status, cache_dir, settings) -> Vec<CachedModel>`.

See `plugins/remove-background/plugin.json` for the reference declaration and
`plugins/remove-background/src/main.rs` for the worker side.

## 4. Wire protocol (one JSON object per line on stdin/stdout)

Use `stderr` for logs. Worker runs with CWD = package root. Max message 64 KiB.
Worker lifetime: spawned on first job (or on `Prepare`), reused across jobs,
killed on disable/remove/cancel/timeout (600 s host timeout).

Requests (`Request`):

```json
{ "method": "hello" }
{ "method": "prepare", "settings": { "key": value } }
{
  "method": "invoke",
  "action": "action-id",
  "settings": { "key": value },
  "width": 320,
  "height": 320,
  "input": "/abs/job/source.rgba",
  "output": "/abs/job/result.gray",
  "mask": "/abs/job/mask.gray"
}
```

`mask` is optional and only present for `canvas_studio` actions after the user
paints something.

Responses (`Response`):

```json
{ "status": "hello", "api_version": 1 }
{ "status": "progress", "progress": { "phase": "downloading", "received": 0, "total": 100 } }
{ "status": "progress", "progress": { "phase": "loading" } }
{ "status": "progress", "progress": { "phase": "processing" } }
{ "status": "ready" }
{ "status": "complete" }
{ "status": "error", "message": "..." }
```

`hello` must reply first. `prepare` is optional but used by Manager → `Prepare`
and by `warm_up` plugins. For `invoke`, write the result file, then send
`complete`. The host validates the file length before applying.

Progress phases: `downloading { received, total? }`, `loading`, `processing`.

## 5. Payload contract

Host writes tightly packed row-major RGBA8 to `input` (no header), length
`width * height * 4`. `MAX_PIXELS` is 64 M pixels.

Optional mask: tightly packed row-major `Gray8`, `width * height` bytes,
written to `mask` next to the source. `0` = untouched, `255` = painted; the
host never interprets it — the plugin decides (restrict the search area,
inpaint hint, weight, …). `Runtime::invoke_with_mask(...)` transports it and
rejects wrong lengths; `Runtime::invoke(...)` is the no-mask shorthand.

Current `alpha_mask` output: tightly packed row-major `Gray8` file at `output`,
exactly `width * height` bytes, no header. `0` = hidden, `255` = keep source
alpha, intermediate = fractional alpha. GUI creates an editable Transparency
Mask under the source layer in one undo step; source pixels are untouched.

## 6. GUI bridge lifecycle (what happens when a user clicks a plugin action)

1. `render_plugin_menu`: requires active doc, active layer visible/unlocked
   Paint layer, cached pixels, valid dimensions, plugin enabled.
2. Session stores source `{ doc_id, layer_id, width, height, rgba }`.
3. Dialog renders `dialog.fields` from settings via Tier 2 components; for
   `canvas_studio` the session also owns a `PluginCanvasState` (mask buffer).
4. `Preview` or `Apply` starts `Runtime::invoke_with_mask` with
   `canvas.mask_for_plugin()` (`None` until something is painted). Live
   preview is debounced to >= 300 ms after the last edit.
5. Result is validated (same dimensions, unchanged source bytes and doc id).
6. Apply creates a Transparency Mask with `AddedLayerSubtree` history for
   `alpha_mask`, or applies a pixel patch for `rgba`. The GUI refreshes the canvas.

## 7. RGBA output (implemented)

`OutputKind::Rgba` exists for plugins that must change pixel colour, not alpha.
The worker writes a tightly packed row-major RGBA8 file of exactly
`width × height × 4` bytes to the `output` path; the host validates the length
and applies a full-canvas `UndoDelta::PixelPatch` to the source layer (one undo
step, source layer stays a Paint layer). See `plugins/gemini-dewatermark` for a
reference worker. Choose `rgba` when the result is restored/edited pixels;
choose `alpha_mask` when the result is a mask (non-destructive).

## 8. Checklist for adding a plugin

- [ ] Worker is a standalone crate under `plugins/<id>/`; not in root workspace.
- [ ] `plugin.json` passes `read_package` validation; exe chmod +x.
- [ ] Worker handles `hello`, `prepare` (if `warm_up`), `invoke`, progress.
- [ ] Worker writes exact byte count; errors go to `Response::Error`.
- [ ] Settings localized `en`/`vi`; tooltips only (no long prose in UI).
- [ ] `package.sh` builds with `--locked --release` and zips manifest + exe.
- [ ] Grouped actions declare `action.group` (nested submenu, not flat items).
- [ ] Model-manager plugins declare `settings_dialog` and implement
      `__photon_model_status` and `download-model` for the per-profile cache.
- [ ] `just plugin-dev <name> [dev|prod|both]` links it via
      `scripts/link_plugin.py` (no per-plugin script needed); `just plugin-uninstall <name>`
      removes it.
- [ ] `docs/PLUGINS.md` documents behavior and output semantics.
- [ ] Verification: `cargo fmt --all -- --check`, `cargo clippy --workspace
      --all-targets -- -D warnings`, `cargo test --workspace`.

## 9. Reference implementation

Read `plugins/remove-background/src/main.rs` first (declarative mask plugin);
`plugins/gemini-dewatermark/` is the reference for `rgba` output with a
simple + `canvas_studio` action pair and optional mask handling.

`remove-background` shows the whole loop:
JSONL dispatch, `JobProgress`, persistent model/session cached across jobs,
settings parsing, RGBA → RGB conversion, inference, mask write.
