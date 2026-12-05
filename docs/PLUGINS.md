# Photon Painter Plugins

Use **Plugins → Plugin Manager → Install from File** to install a `.photon-plugin` archive, then enable it in the manager. Enabled plugins contribute actions to the **Plugins** menu. Plugin packages contain executables and run with the permissions of the Painter process.

## Remove Background

The standalone Linux worker uses Tract for CPU inference. It downloads and verifies the selected model on first use, then caches it under `$XDG_CACHE_HOME/photon-painter/remove-background` (by default `~/.cache/photon-painter/remove-background`). The current model session stays loaded across jobs.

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

The BiRefNet variants take longer on CPU. [Upstream rembg model list](https://github.com/danielgatis/rembg#models)

1. Select a visible, unlocked Paint Layer with image pixels.
2. Open **Plugins → Remove Background**, choose a model and click **Preview**. Painter shows download, model load and inference progress while editing is locked. **Cancel** stops the job. The default retains soft alpha edges. **Hard mask** uses the configured foreground threshold.
3. Click **Apply** to add an editable Transparency Mask. Painter retains the source pixels and groups the mask addition into one Undo/Redo step. The editable mask persists in `.ora`.

Right-click the plugin name in Plugin Manager and choose **Prepare** to download and load its default model ahead of the first job. Use the gear button in Plugin Manager to choose the default model and edit the other plugin defaults. The model selected in the action dialog applies to that invocation.

### Result and transparency

The worker returns a `Gray8` alpha-coverage mask with the same width and height as the source layer. Each pixel holds one byte. A value of `0` hides the pixel, `255` preserves its source alpha, and intermediate values preserve a fraction of the source alpha. At full mask opacity, Painter multiplies the source alpha by `mask / 255` while retaining the source RGB.

**Preview** renders the mask on the canvas without adding a layer. **Apply** inserts a Transparency Mask under the original Paint Layer in one undoable operation. You can edit or toggle the mask, and Photon Painter preserves it when saving and reopening a native `.ora` project.

Build an archive with `plugins/remove-background/package.sh`. The Linux packaging script uses Cargo and `bsdtar`. Model files are downloaded separately by the worker.

## Development profiles

From the workspace, run `just plugin-dev` to rebuild and enable Remove Background for `just dev`. Use `just plugin-dev prod` for `just run` or `just plugin-dev both` for both profiles. The command links the package from each profile's `plugins/packages` directory to one build in `plugins/remove-background/target/linked-package` while the runtime model cache remains available across builds. Use `python3 plugins/remove-background/link_dev.py both --archive /path/to/package.photon-plugin` to reuse an existing archive.

Restart Painter after linking or rebuilding. Removing a linked plugin from the manager unlinks that profile entry and leaves the development build available to other profiles.

## Package format and lifecycle

The archive root contains `plugin.json` and a platform-specific executable. Use the Remove Background manifest as an example. The manifest declares a stable ID, plugin version, API version, the relative executable path, localized text, settings, actions and optional dialog fields. Settings support booleans, integer ranges and enumerated choices. Each action has an input and output kind. API v1 supports active raster layers and alpha masks. An action with no dialog starts immediately.

Painter loads the manifest before starting the process. A worker runs in the package directory. Each request and response is one newline-terminated JSON object on standard input/output. Send logs to standard error. API v1 defines `hello`, `prepare` and `invoke`. Workers can emit optional `progress` responses before their final response. Painter passes absolute payload paths in a per-job temporary directory. The input contains tightly packed row-major RGBA8. An `alpha_mask` output is a tightly packed, row-major `Gray8` file of exactly `width × height` bytes, with no image header.

A worker can retain resources across requests. Disable, Remove, active-job cancellation and timeouts close the worker process. Host-side settings are normalized against the manifest and persisted per plugin in the active Painter profile. The GUI owns the preview and document transaction. It checks document identity, dimensions, layer editability and source bytes before applying a result.

- Plugin API and runtime are GUI-free crates.
- `ui-components` renders the Manager and plugin fields from declarative data.
- `gui/src/plugin_bridge.rs` binds actions to snapshots, previews and history.
- `plugins/remove-background` is a standalone Cargo workspace. Model and inference dependencies only enter its worker build.
