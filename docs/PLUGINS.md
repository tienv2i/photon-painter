# Photon Painter Plugins

Use **Plugins → Plugin Manager → Install from File** to install a `.photon-plugin` archive, then enable it in the manager. Enabled plugins contribute actions to the **Plugins** menu. Plugin packages contain executables and run with the permissions of the Painter process.

## Remove Background

The standalone Linux worker uses Tract for CPU inference. It downloads and verifies the selected model on first use, then caches it under the active profile’s `plugins/cache/remove-background` directory. The worker imports legacy cached files once per profile. The current model session stays loaded across jobs.

| Model | Intended use | First download |
|---|---|---:|
| U²-Net small | Lightweight general-purpose segmentation | 5 MB |
| U²-Net | General-purpose segmentation | 176 MB |
| U²-Net person | Human segmentation | 176 MB |
| Silueta | Smaller general-purpose model | 44 MB |
| IS-Net Anime | Illustrated subjects and anime | 176 MB |
| IS-Net General Use | General foreground segmentation | 179 MB |
| BiRefNet General Lite | General foreground segmentation | 224 MB |
| BiRefNet Portrait | Portrait segmentation | 973 MB |
| ViTMatte Base | Refine alpha from a trimap | 387 MB |
| ViTMatte Small | Refine alpha from a trimap on CPU | 104 MB |

The BiRefNet variants take longer on CPU. [Upstream rembg model list](https://github.com/danielgatis/rembg#models)

1. Select a visible, unlocked Paint Layer with image pixels.
2. Open **Plugins → Remove Background**, choose a model and click **Preview**. Painter shows download, model load and inference progress while editing is locked. **Cancel** stops the job. The default retains soft alpha edges. **Hard mask** uses the configured foreground threshold.
3. Click **Apply** to add an editable Transparency Mask. Painter retains the source pixels and groups the mask addition into one Undo/Redo step. The editable mask persists in `.ora`.

Right-click the plugin name in Plugin Manager and choose **Prepare** to download and load its default model ahead of the first job. Use the gear in Plugin Manager to choose defaults and see installed models. Use **Download**, **Delete** and **Refresh** to manage the current profile’s cache. Alpha Matting can refine the segmentation with ViTMatte. When selected directly, ViTMatte uses the source alpha to seed its trimap. The output is an alpha mask, so the Decontaminate option does not modify the document’s RGB pixels.

### Result and transparency

The worker returns a `Gray8` alpha-coverage mask with the same width and height as the source layer. Each pixel holds one byte. A value of `0` hides the pixel, `255` preserves its source alpha, and intermediate values preserve a fraction of the source alpha. At full mask opacity, Painter multiplies the source alpha by `mask / 255` while retaining the source RGB.

**Preview** renders the mask on the canvas without adding a layer. **Apply** inserts a Transparency Mask under the original Paint Layer in one undoable operation. You can edit or toggle the mask, and Photon Painter preserves it when saving and reopening a native `.ora` project.

Build an archive with `plugins/remove-background/package.sh`. The Linux packaging script uses Cargo and `bsdtar`. Model files are downloaded separately by the worker.

## Gemini Dewatermark

The standalone Rust worker removes the Google Gemini / Imagen sparkle watermark
with **Reverse Alpha Blending** instead of inpainting, restoring the pixels that
were hidden under the semi-transparent logo. It bundles the real 48×48 and 96×96
alpha captures and uses a multi-method detector to skip clean images.

| Setting | Default | Notes |
|---|---|---|
| Logo size | `auto` | 48×48 up to 1024 px, 96×96 above; can be forced |
| Force remove | `false` | Skip detection and always restore the region |
| Logo value | `255` | White sparkle brightness; lower for grey logos |
| Painted mask (advanced) | `region` | Restrict search/restore to the painted mask (`region`) or fit the logo into the mask bounding box (`bbox`) |

The plugin registers two actions, so the menu offers both modes:

1. Select a visible, unlocked Paint Layer.
2. **Plugins → Gemini Dewatermark → Simple…**: the compact form (logo
   size, force remove, logo value). **Preview** shows the restored pixels;
   **Apply** commits.
3. **Plugins → Gemini Dewatermark → Advanced…**: the host's canvas
   studio window (`"layout": "canvas_studio"`). The left side is the layer with
   a mask brush (brush, eraser, rectangle, soft brush, pan/zoom, undo/redo,
   clear); the right side lists the same settings plus **Painted mask**. Live
   preview re-runs the worker only after the last edit and never more often
   than every 300 ms. **Preview** and the footer **Apply** can start a job immediately when idle. The canvas moves with the window and keeps its current zoom and pan.
4. **Apply** in either mode writes the full RGBA result back to the source
   layer in one undoable pixel patch, so the layer remains a normal raster
   layer.

The host sends the image and the painted `Gray8` mask (`mask.gray`, `0` = untouched, `255` = painted). The worker uses a non-empty mask as a search region. With `region` it restores logo pixels covered by paint. With `bbox` it fits the logo inside the painted bounding box.

This plugin uses the API v1 `rgba` output: the worker writes a tightly packed,
row-major RGBA8 file of exactly `width × height × 4` bytes. Unlike `alpha_mask`
(which adds a Transparency Mask), `rgba` replaces the source pixels through a
`PixelPatchUndo` transaction. Build with
`plugins/gemini-dewatermark/package.sh`; link a development build with
`just plugin-dev gemini-dewatermark`.

## Development profiles

From the workspace, run `just plugin-dev <name>` where `<name>` is a directory under `plugins/` (for example `just plugin-dev remove-background` or `just plugin-dev gemini-dewatermark`). Pass `prod` or `both` as the second argument for `just run` or both profiles. The shared `scripts/link_plugin.py` packages the worker, stages it in `plugins/<name>/target/linked-package`, links it from each profile's `plugins/packages` directory and enables it in `preferences.json`; re-running is safe and the runtime model cache survives across builds. Use `python3 scripts/link_plugin.py <name> both --archive /path/to/package.photon-plugin` to reuse an existing archive, and `just plugin-uninstall <name>` to remove a plugin.

Restart Painter after linking or rebuilding. Removing a linked plugin from the manager unlinks that profile entry and leaves the development build available to other profiles.

## Package format and lifecycle

The archive root contains `plugin.json` and a platform-specific executable. Use the Remove Background manifest as an example. The manifest declares a stable ID, plugin version, API version, the relative executable path, localized text, settings, actions and optional dialog fields. Settings support booleans, integer ranges and enumerated choices. Each action has an input and output kind. API v1 supports active raster layers and alpha-mask or RGBA outputs. An action with no dialog starts immediately; otherwise `dialog.layout` chooses the compact `form` modal or the reusable `canvas_studio` window (`crates/ui-components/src/plugin_canvas.rs`), which hands the worker the active image plus an optional user-painted mask.

Painter loads the manifest before starting the process. A worker runs in the package directory. Each request and response is one newline-terminated JSON object on standard input/output. Send logs to standard error. API v1 defines `hello`, `prepare` and `invoke`. Workers can emit optional `progress` responses before their final response. Painter passes absolute payload paths in a per-job temporary directory. The input contains tightly packed row-major RGBA8. An `alpha_mask` output is a tightly packed, row-major `Gray8` file of exactly `width × height` bytes, with no image header. `invoke` may also carry a `mask` path: a user-painted `Gray8` file of the same size that only the plugin interprets.

A worker can retain resources across requests. Disable, Remove, active-job cancellation and timeouts close the worker process. Host-side settings are normalized against the manifest and persisted per plugin in the active Painter profile. The GUI owns the preview and document transaction. It checks document identity, dimensions, layer editability and source bytes before applying a result.

- Plugin API and runtime are GUI-free crates.
- `ui-components` renders the Manager, plugin fields and the shared canvas studio from declarative data.
- `gui/src/plugin_bridge.rs` binds actions to snapshots, previews and history.
- `plugins/remove-background` is a standalone Cargo workspace. Model and inference dependencies only enter its worker build.
