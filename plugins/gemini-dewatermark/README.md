# Gemini Dewatermark (`org.photon.gemini-dewatermark`)

Lossless removal of the Google Gemini / Imagen 3 sparkle watermark with
**Reverse Alpha Blending**:

```
original = (watermarked - alpha * logo) / (1 - alpha)
```

Unlike inpainting, this restores the actual pixels hidden under the
semi-transparent logo instead of blurring the area. The worker bundles the real
48×48 and 96×96 Gemini alpha captures (`assets/bg_48.png`, `assets/bg_96.png`).

## Behavior

- `Auto` size: 48×48 with a 32 px margin for images up to 1024 px on both axes,
  96×96 with a 64 px margin above that.
- A multi-method detector (template correlation, differential analysis,
  brightness, edge/saturation/local-contrast penalties, radial gradient) skips
  clean images unless **Force remove** is enabled.
- Output is full-size RGBA. Photon Painter applies it as a single undoable
  pixel patch to the active Paint layer, so the layer stays raster and editable.

## Modes

Open **Plugins → Gemini Dewatermark** and choose a mode.

- **Simple…** (`form` dialog): the settings below.
- **Advanced…** (`canvas_studio` layout): the host opens a
  large studio window — layer image with a mask brush on the left (brush,
  eraser, rectangle, soft brush, pan/zoom, undo/redo, clear), plugin settings
  on the right, and a preview overlay. Edits re-run the worker at most once
  per 300 ms after the last change; **Preview**/**Apply** are immediate.

The host only sends the image and the painted mask (`mask.gray`, `Gray8`,
`0` = untouched, `255` = painted). Interpreting it is this plugin's job.

## Settings

| Setting | Default | Notes |
|---|---|---|
| Logo size | `auto` | `small` = 48×48, `large` = 96×96 |
| Force remove | `false` | Skip detection |
| Logo value | `255` | White sparkle brightness; lower for grey logos |
| Painted mask | `region` | Advanced mode only: `region` restores only logo pixels covered by the paint, `bbox` re-centres the logo inside the painted bounding box |

## Mask handling

A non-empty mask restricts both detection and restoration:

- `region` keeps the usual bottom-right logo position (or the forced size) and
  skips every logo pixel the user did not paint, so the paint acts as a
  stencil.
- `bbox` moves the logo onto the centre of the painted bounding box, which is
  useful when the watermark is elsewhere or the image was cropped.

With no paint (or an all-zero mask) both modes behave like the simple action.

## Build & install

```bash
plugins/gemini-dewatermark/package.sh          # standalone .photon-plugin archive
just plugin-dev gemini-dewatermark             # build + link into the dev profile
just plugin-dev gemini-dewatermark both        # dev + prod profiles
just plugin-uninstall gemini-dewatermark       # remove link + enable flag
```

`just plugin-dev` packages the worker, stages it in `target/linked-package` and
links it into `~/.config/photon-painter-dev/plugins/packages/`, enabling the
plugin in `preferences.json`. Restart Painter, then use **Plugins → Remove
Gemini Watermark…**.

## Protocol

The worker implements Photon Painter plugin API v1 over newline-delimited JSON
on stdio: `hello`, `prepare`, `invoke`, `progress`, `ready`, `complete`,
`error`. It reads a tightly packed RGBA8 file, an optional `mask` Gray8 file and
writes a same-size RGBA8 file.
See `docs/PLUGIN_API_QUICKREF.md`.
