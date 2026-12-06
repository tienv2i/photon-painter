//! Tier 1 GUI-free Document I/O: OpenRaster (`.ora` 0.0.5), 24+ raster formats (`comp-image`),
//! atomic raster export (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `QOI`), and SVG vector import/export.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use comp_image::{DecodeLimits, decode_rgba8};
use comp_open::{is_openraster_extension, is_openraster_magic};
use image::{ImageFormat, RgbaImage};
use painter_protocol::{BlendMode, LayerItem, LayerNodeKind};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const PHOTON_ORA_NS: &str = "https://photon-painter.local/ora/1.0";
const PHOTON_BG_ROLE: &str = "canvas-background";
const NATIVE_LAYERS_PATH: &str = "photon/layers.json";

#[derive(Debug, Clone)]
pub struct LoadedLayerPixels {
    pub metadata: Option<LayerItem>,
    pub name: String,
    pub visible: bool,
    pub opacity_pct: u8,
    pub blend_mode: BlendMode,
    pub width: u32,
    pub height: u32,
    pub rgba8: Vec<u8>,
    /// Optional unbounded layer surface `(offset_x, offset_y, surf_w, surf_h, rgba8)` for
    /// Krita-compatible `.ora` layers that extend outside `[0..doc_w, 0..doc_h]`.
    pub surface_pixels: Option<(i32, i32, u32, u32, Vec<u8>)>,
    /// True when the layer was saved by Photon Painter as a `LayerNodeKind::Vector` layer.
    pub is_vector: bool,
    /// Optional serialized `Vec<VectorShapeItem>` JSON (including editable Text Objects).
    pub vector_json: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LoadedDocument {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub is_ora: bool,
    pub source_path: PathBuf,
    pub background_rgba: [u8; 4],
    pub layers: Vec<LoadedLayerPixels>,
}

#[derive(Debug, Clone)]
pub struct OraLayerExport<'a> {
    pub name: &'a str,
    pub visible: bool,
    pub opacity_pct: u8,
    pub blend_mode: BlendMode,
    pub rgba8: &'a [u8],
    /// Optional serialized `Vec<VectorShapeItem>` JSON for `LayerNodeKind::Vector` layers.
    pub vector_json: Option<&'a str>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NativeLayer {
    metadata: LayerItem,
    raster: Option<String>,
    #[serde(default)]
    offset_x: i32,
    #[serde(default)]
    offset_y: i32,
    vector_json: Option<String>,
}

pub struct NativeLayerExport<'a> {
    pub metadata: &'a LayerItem,
    /// Optional `(rgba8, raster_width, raster_height, offset_x, offset_y)` for unbounded Paint layers.
    pub pixels: Option<(&'a [u8], u32, u32, i32, i32)>,
    pub vector_json: Option<String>,
}

fn load_native_layers(
    archive: &mut ZipArchive<fs::File>,
    width: u32,
    height: u32,
) -> Option<Vec<LoadedLayerPixels>> {
    let metadata: Vec<NativeLayer> =
        serde_json::from_reader(archive.by_name(NATIVE_LAYERS_PATH).ok()?).ok()?;
    if metadata.is_empty() {
        return None;
    }
    metadata
        .into_iter()
        .map(|layer| {
            let (rgba8, surface_pixels) = if let Some(path) = &layer.raster {
                let mut bytes = Vec::new();
                archive.by_name(path).ok()?.read_to_end(&mut bytes).ok()?;
                let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
                let (rw, rh) = image.dimensions();
                let projected =
                    blit_layer_into_canvas(&image, width, height, layer.offset_x, layer.offset_y);
                let surf =
                    if layer.offset_x != 0 || layer.offset_y != 0 || (rw, rh) != (width, height) {
                        Some((layer.offset_x, layer.offset_y, rw, rh, image.into_raw()))
                    } else {
                        None
                    };
                (projected, surf)
            } else {
                (Vec::new(), None)
            };
            Some(LoadedLayerPixels {
                name: layer.metadata.name.clone(),
                visible: layer.metadata.visible,
                opacity_pct: layer.metadata.opacity_pct,
                blend_mode: layer.metadata.blend_mode,
                width,
                height,
                rgba8,
                surface_pixels,
                is_vector: layer.metadata.kind == LayerNodeKind::Vector,
                vector_json: layer.vector_json,
                metadata: Some(layer.metadata),
            })
        })
        .collect()
}

pub fn is_ora_file(path: &Path) -> bool {
    if let Some(ext) = path.extension().and_then(|s| s.to_str())
        && is_openraster_extension(ext)
    {
        return true;
    }
    if let Ok(mut f) = fs::File::open(path) {
        let mut hdr = [0u8; 96];
        if let Ok(n) = f.read(&mut hdr) {
            return is_openraster_magic(&hdr[..n]);
        }
    }
    false
}

/// Open either a layered OpenRaster (`.ora`) project or any raster image supported by `comp-image`.
pub fn open_document_path(path: &Path) -> Result<LoadedDocument, String> {
    if is_ora_file(path) {
        open_ora(path)
    } else {
        open_raster(path)
    }
}

fn open_raster(path: &Path) -> Result<LoadedDocument, String> {
    let decoded = decode_rgba8(path, &DecodeLimits::default()).map_err(|e| e.to_string())?;
    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Image")
        .to_owned();
    let layer = LoadedLayerPixels {
        metadata: None,
        name: "Layer 1".to_owned(),
        visible: true,
        opacity_pct: 100,
        blend_mode: BlendMode::Normal,
        width: decoded.width,
        height: decoded.height,
        rgba8: (*decoded.rgba8).clone(),
        surface_pixels: None,
        is_vector: false,
        vector_json: None,
    };
    Ok(LoadedDocument {
        title,
        width: decoded.width,
        height: decoded.height,
        dpi: 72,
        is_ora: false,
        source_path: path.to_path_buf(),
        background_rgba: [0, 0, 0, 0],
        layers: vec![layer],
    })
}

fn open_ora(path: &Path) -> Result<LoadedDocument, String> {
    let file = fs::File::open(path).map_err(|e| format!("open .ora failed: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("invalid .ora archive: {e}"))?;

    let mut stack_xml = String::new();
    archive
        .by_name("stack.xml")
        .map_err(|e| format!("missing stack.xml: {e}"))?
        .read_to_string(&mut stack_xml)
        .map_err(|e| format!("read stack.xml failed: {e}"))?;

    let doc =
        roxmltree::Document::parse(&stack_xml).map_err(|e| format!("invalid stack.xml: {e}"))?;
    let image_node = doc
        .root_element()
        .descendants()
        .find(|n| n.has_tag_name("image"))
        .unwrap_or_else(|| doc.root_element());

    let doc_w: u32 = image_node
        .attribute("w")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1024)
        .clamp(1, 30000);
    let doc_h: u32 = image_node
        .attribute("h")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1024)
        .clamp(1, 30000);
    let dpi: u32 = image_node
        .attribute("xres")
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| v.round() as u32)
        .unwrap_or(72)
        .clamp(36, 1200);

    let mut background_rgba = [0u8, 0, 0, 0];
    let mut layers = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("layer")) {
        let Some(src) = node.attribute("src") else {
            continue;
        };
        let is_photon_bg = node.attribute((PHOTON_ORA_NS, "role")) == Some(PHOTON_BG_ROLE);
        let is_vector = node.attribute((PHOTON_ORA_NS, "kind")) == Some("vector");
        let vector_src = node
            .attribute((PHOTON_ORA_NS, "vector-src"))
            .map(str::to_owned);
        let name = node.attribute("name").unwrap_or("Layer").to_owned();
        let visible = node.attribute("visibility").unwrap_or("visible") != "hidden";
        let opacity_pct = node
            .attribute("opacity")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
            .unwrap_or(100);
        let blend_mode = parse_ora_composite_op(node.attribute("composite-op"));
        let offset_x: i32 = node
            .attribute("x")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let offset_y: i32 = node
            .attribute("y")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);

        let mut png_bytes = Vec::new();
        let read_ok = {
            if let Ok(mut entry) = archive.by_name(src) {
                entry.read_to_end(&mut png_bytes).is_ok()
            } else {
                false
            }
        };
        if read_ok && let Ok(img) = image::load_from_memory(&png_bytes) {
            let rgba = img.to_rgba8();
            let canvas_rgba = blit_layer_into_canvas(&rgba, doc_w, doc_h, offset_x, offset_y);
            if is_photon_bg
                && visible
                && let Some(solid) = uniform_solid_rgba(&canvas_rgba)
            {
                background_rgba = solid;
                continue;
            }
            let vector_json = vector_src.as_deref().and_then(|vsrc| {
                let mut s = String::new();
                archive
                    .by_name(vsrc)
                    .ok()?
                    .read_to_string(&mut s)
                    .ok()
                    .map(|_| s)
            });
            let (rw, rh) = (rgba.width(), rgba.height());
            let surface_pixels = if offset_x != 0 || offset_y != 0 || (rw, rh) != (doc_w, doc_h) {
                Some((offset_x, offset_y, rw, rh, rgba.into_raw()))
            } else {
                None
            };
            layers.push(LoadedLayerPixels {
                metadata: None,
                name,
                visible,
                opacity_pct,
                blend_mode,
                width: doc_w,
                height: doc_h,
                rgba8: canvas_rgba,
                surface_pixels,
                is_vector,
                vector_json,
            });
        }
    }

    if let Some(native_layers) = load_native_layers(&mut archive, doc_w, doc_h) {
        layers = native_layers;
    }
    if layers.is_empty() && background_rgba[3] == 0 {
        let mut png_bytes = Vec::new();
        if let Ok(mut entry) = archive.by_name("mergedimage.png")
            && entry.read_to_end(&mut png_bytes).is_ok()
            && let Ok(img) = image::load_from_memory(&png_bytes)
        {
            let rgba = img.to_rgba8();
            layers.push(LoadedLayerPixels {
                metadata: None,
                name: "Layer 1".to_owned(),
                visible: true,
                opacity_pct: 100,
                blend_mode: BlendMode::Normal,
                width: rgba.width(),
                height: rgba.height(),
                rgba8: rgba.into_raw(),
                surface_pixels: None,
                is_vector: false,
                vector_json: None,
            });
        }
    }

    if layers.is_empty() && background_rgba[3] == 0 {
        return Err("OpenRaster archive contained no readable layers".to_owned());
    }

    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_owned();
    Ok(LoadedDocument {
        title,
        width: doc_w,
        height: doc_h,
        dpi,
        is_ora: true,
        source_path: path.to_path_buf(),
        background_rgba,
        layers,
    })
}

fn uniform_solid_rgba(rgba8: &[u8]) -> Option<[u8; 4]> {
    let chunks = rgba8.as_chunks::<4>().0;
    let first = *chunks.first()?;
    if chunks.iter().all(|px| *px == first) {
        Some(first)
    } else {
        None
    }
}

fn blit_layer_into_canvas(src: &RgbaImage, doc_w: u32, doc_h: u32, ox: i32, oy: i32) -> Vec<u8> {
    if ox == 0 && oy == 0 && src.width() == doc_w && src.height() == doc_h {
        return src.as_raw().clone();
    }
    let mut dst = vec![0u8; (doc_w as usize) * (doc_h as usize) * 4];
    for sy in 0..src.height() {
        let dy = sy as i32 + oy;
        if dy < 0 || dy >= doc_h as i32 {
            continue;
        }
        for sx in 0..src.width() {
            let dx = sx as i32 + ox;
            if dx < 0 || dx >= doc_w as i32 {
                continue;
            }
            let p = src.get_pixel(sx, sy).0;
            let idx = ((dy as usize) * (doc_w as usize) + (dx as usize)) * 4;
            dst[idx..idx + 4].copy_from_slice(&p);
        }
    }
    dst
}

/// Composite visible layers (bottom-to-top) over optional background RGBA8 into a flat buffer.
pub fn composite_flat_rgba8(
    width: u32,
    height: u32,
    bg_rgba: [u8; 4],
    layers_top_to_bottom: &[OraLayerExport<'_>],
) -> Vec<u8> {
    let pixel_count = (width as usize) * (height as usize);
    let mut out = vec![0u8; pixel_count * 4];
    if bg_rgba[3] > 0 {
        for px in out.as_chunks_mut::<4>().0 {
            *px = bg_rgba;
        }
    }
    for layer in layers_top_to_bottom.iter().rev() {
        if !layer.visible || layer.opacity_pct == 0 || layer.rgba8.len() != out.len() {
            continue;
        }
        let op = layer.opacity_pct as f32 / 100.0;
        for (dst, src) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(layer.rgba8.as_chunks::<4>().0.iter())
        {
            let sa = (src[3] as f32 / 255.0) * op;
            if sa <= 0.0001 {
                continue;
            }
            let da = dst[3] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a <= 0.0001 {
                continue;
            }
            for c in 0..3 {
                let sc = src[c] as f32 / 255.0;
                let dc = dst[c] as f32 / 255.0;
                let blended = (sc * sa + dc * da * (1.0 - sa)) / out_a;
                dst[c] = (blended * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

pub struct OraSaveLayers<'a> {
    pub stack: &'a [OraLayerExport<'a>],
    pub native: &'a [NativeLayerExport<'a>],
}

/// Atomically save a multi-layer OpenRaster (`.ora` 0.0.5) file.
pub fn save_ora_atomic(
    path: &Path,
    width: u32,
    height: u32,
    dpi: u32,
    bg_rgba: [u8; 4],
    layers: OraSaveLayers<'_>,
) -> Result<(), String> {
    let OraSaveLayers {
        stack: layers_top_to_bottom,
        native,
    } = layers;
    let tmp_path = temp_sibling_path(path);
    let file = fs::File::create(&tmp_path).map_err(|e| format!("create tmp .ora failed: {e}"))?;
    let mut zip = ZipWriter::new(file);

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored)
        .map_err(|e| e.to_string())?;
    zip.write_all(b"image/openraster")
        .map_err(|e| e.to_string())?;

    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    if !native.is_empty() {
        let mut metadata = Vec::with_capacity(native.len());
        for (index, layer) in native.iter().enumerate() {
            let (raster, offset_x, offset_y) = if let Some((pixels, rw, rh, ox, oy)) = layer.pixels
            {
                let entry = format!("photon/source_{index}.png");
                zip.start_file(&entry, deflated)
                    .map_err(|e| e.to_string())?;
                zip.write_all(&encode_rgba_png(rw, rh, pixels)?)
                    .map_err(|e| e.to_string())?;
                (Some(entry), ox, oy)
            } else {
                (None, 0, 0)
            };
            metadata.push(NativeLayer {
                metadata: layer.metadata.clone(),
                raster,
                offset_x,
                offset_y,
                vector_json: layer.vector_json.clone(),
            });
        }
        zip.start_file(NATIVE_LAYERS_PATH, deflated)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut zip, &metadata).map_err(|e| e.to_string())?;
    }

    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<image version=\"0.0.5\" w=\"{width}\" h=\"{height}\" xres=\"{dpi}\" yres=\"{dpi}\" xmlns:photon=\"{PHOTON_ORA_NS}\">\n  <stack>\n"
    );
    for (idx, layer) in layers_top_to_bottom.iter().enumerate() {
        let src_name = format!("data/layer_{idx}.png");
        let png_bytes = encode_rgba_png(width, height, layer.rgba8)?;
        zip.start_file(&src_name, deflated)
            .map_err(|e| e.to_string())?;
        zip.write_all(&png_bytes).map_err(|e| e.to_string())?;

        let vis = if layer.visible { "visible" } else { "hidden" };
        let op = format!("{:.3}", (layer.opacity_pct as f32 / 100.0).clamp(0.0, 1.0));
        let comp = ora_composite_op(layer.blend_mode);
        let escaped_name = xml_escape(layer.name);
        let vector_attrs = if let Some(vjson) = layer.vector_json {
            let vsrc = format!("data/vector_{idx}.json");
            zip.start_file(&vsrc, deflated).map_err(|e| e.to_string())?;
            zip.write_all(vjson.as_bytes()).map_err(|e| e.to_string())?;
            format!(" photon:kind=\"vector\" photon:vector-src=\"{vsrc}\"")
        } else {
            String::new()
        };
        xml.push_str(&format!(
            "    <layer name=\"{escaped_name}\" src=\"{src_name}\" x=\"0\" y=\"0\" opacity=\"{op}\" visibility=\"{vis}\" composite-op=\"{comp}\"{vector_attrs}/>\n"
        ));
    }
    if bg_rgba[3] > 0 {
        let bg_src = "data/photon_background.png";
        let mut bg_buf = vec![0u8; (width as usize) * (height as usize) * 4];
        for px in bg_buf.as_chunks_mut::<4>().0 {
            *px = bg_rgba;
        }
        let bg_png = encode_rgba_png(width, height, &bg_buf)?;
        zip.start_file(bg_src, deflated)
            .map_err(|e| e.to_string())?;
        zip.write_all(&bg_png).map_err(|e| e.to_string())?;
        xml.push_str(&format!(
            "    <layer name=\"Background\" src=\"{bg_src}\" x=\"0\" y=\"0\" opacity=\"1.000\" visibility=\"visible\" composite-op=\"svg:src-over\" edit-locked=\"true\" photon:role=\"{PHOTON_BG_ROLE}\"/>\n"
        ));
    }
    xml.push_str("  </stack>\n</image>\n");

    zip.start_file("stack.xml", deflated)
        .map_err(|e| e.to_string())?;
    zip.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;

    let merged = composite_flat_rgba8(width, height, bg_rgba, layers_top_to_bottom);
    let merged_png = encode_rgba_png(width, height, &merged)?;
    zip.start_file("mergedimage.png", deflated)
        .map_err(|e| e.to_string())?;
    zip.write_all(&merged_png).map_err(|e| e.to_string())?;

    let thumb_png = encode_thumbnail_png(width, height, &merged, 256)?;
    zip.start_file("Thumbnails/thumbnail.png", deflated)
        .map_err(|e| e.to_string())?;
    zip.write_all(&thumb_png).map_err(|e| e.to_string())?;

    zip.finish()
        .map_err(|e| format!("finish .ora failed: {e}"))?;
    fs::rename(&tmp_path, path).map_err(|e| format!("atomic rename failed: {e}"))?;
    Ok(())
}

fn default_vector_text_svg(item: &crate::engine::VectorShapeItem) -> Option<String> {
    let text = item.text.as_ref()?;
    let [r, g, b, alpha] = item.fill.unwrap_or([0, 0, 0, 255]);
    let fsz = text.font_size.clamp(6.0, 512.0);
    let [ax, ay] = text.anchor;
    let opacity = f32::from(alpha) / 255.0;
    let esc = xml_escape(&text.content);
    Some(format!(
        r##"<text x="{ax:.2}" y="{:.2}" font-size="{fsz:.2}" fill="#{r:02x}{g:02x}{b:02x}" fill-opacity="{opacity}">{esc}</text>"##,
        ay + fsz * 0.92
    ))
}

pub fn export_vector_svg_atomic(
    path: &Path,
    width: u32,
    height: u32,
    layer_opacity: u8,
    items: &[crate::engine::VectorShapeItem],
) -> Result<(), String> {
    export_vector_svg_atomic_with(
        path,
        width,
        height,
        layer_opacity,
        items,
        default_vector_text_svg,
    )
}

/// Atomically export a Vector Layer to standalone SVG, using `text_renderer` for live text items.
pub fn export_vector_svg_atomic_with(
    path: &Path,
    width: u32,
    height: u32,
    layer_opacity: u8,
    items: &[crate::engine::VectorShapeItem],
    text_renderer: impl Fn(&crate::engine::VectorShapeItem) -> Option<String>,
) -> Result<(), String> {
    use std::fmt::Write as _;

    fn paint(value: Option<[u8; 4]>) -> (String, f32) {
        value.map_or_else(
            || ("none".into(), 1.0),
            |[r, g, b, a]| (format!("#{r:02x}{g:02x}{b:02x}"), f32::from(a) / 255.0),
        )
    }

    let opacity = f32::from(layer_opacity.min(100)) / 100.0;
    let mut xml = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><g opacity="{opacity}" style="isolation:isolate">"#
    );
    let mut export_items: Vec<crate::engine::VectorShapeItem> = Vec::new();
    for item in items
        .iter()
        .filter(|item| item.visible && item.opacity_pct > 0)
    {
        if item.is_blend() {
            export_items.extend(crate::engine::evaluate_vector_blend(item));
        } else {
            export_items.push(item.clone());
        }
    }
    for item in &export_items {
        let mode = match item.blend_mode {
            BlendMode::Normal => "normal",
            BlendMode::Multiply => "multiply",
            BlendMode::Screen => "screen",
            BlendMode::Overlay => "overlay",
            BlendMode::Darken => "darken",
            BlendMode::Lighten => "lighten",
            BlendMode::SoftLight => "soft-light",
            BlendMode::HardLight => "hard-light",
            BlendMode::ColorBurn => "color-burn",
            BlendMode::LinearBurn => "multiply",
            BlendMode::ColorDodge => "color-dodge",
            BlendMode::LinearDodge => "screen",
            BlendMode::Difference => "difference",
            BlendMode::Exclusion => "exclusion",
            BlendMode::Hue => "hue",
            BlendMode::Saturation => "saturation",
            BlendMode::Color => "color",
            BlendMode::Luminosity => "luminosity",
        };
        let opacity = f32::from(item.opacity_pct.min(100)) / 100.0;
        let name = xml_escape(&item.display_name());
        let content = if item.is_text() {
            text_renderer(item).unwrap_or_default()
        } else if let Some(first) = item.nodes.first() {
            let mut d = format!("M {} {}", first.pos[0], first.pos[1]);
            let count = item.nodes.len();
            let segments = if item.closed { count } else { count - 1 };
            for i in 0..segments {
                let previous = &item.nodes[i];
                let next = &item.nodes[(i + 1) % count];
                let [x1, y1] = previous.handle_out;
                let [x2, y2] = next.handle_in;
                let [x, y] = next.pos;
                write!(d, " C {x1} {y1} {x2} {y2} {x} {y}").unwrap();
            }
            if item.closed {
                d.push_str(" Z");
            }
            let (mut fill, mut fill_alpha) = paint(item.fill.filter(|_| item.closed));
            let mut defs = String::new();
            if item.closed
                && let Some(g) = item.fill_gradient
            {
                let gid = format!("vgrad_{}", item.id);
                let [r0, g0, b0, a0] = g.start_color;
                let [r1, g1, b1, a1] = g.end_color;
                let o0 = f32::from(a0) / 255.0;
                let o1 = f32::from(a1) / 255.0;
                if g.radial {
                    defs = format!(
                        r##"<defs><radialGradient id="{gid}" cx="50%" cy="50%" r="70%"><stop offset="0%" stop-color="#{r0:02x}{g0:02x}{b0:02x}" stop-opacity="{o0}"/><stop offset="100%" stop-color="#{r1:02x}{g1:02x}{b1:02x}" stop-opacity="{o1}"/></radialGradient></defs>"##
                    );
                } else {
                    let rad = g.angle_deg.to_radians();
                    let x1 = 50.0 - 50.0 * rad.cos();
                    let y1 = 50.0 - 50.0 * rad.sin();
                    let x2 = 50.0 + 50.0 * rad.cos();
                    let y2 = 50.0 + 50.0 * rad.sin();
                    defs = format!(
                        r##"<defs><linearGradient id="{gid}" x1="{x1:.1}%" y1="{y1:.1}%" x2="{x2:.1}%" y2="{y2:.1}%"><stop offset="0%" stop-color="#{r0:02x}{g0:02x}{b0:02x}" stop-opacity="{o0}"/><stop offset="100%" stop-color="#{r1:02x}{g1:02x}{b1:02x}" stop-opacity="{o1}"/></linearGradient></defs>"##
                    );
                }
                fill = format!("url(#{gid})");
                fill_alpha = 1.0;
            }
            let (stroke, stroke_alpha) = paint(item.stroke);
            let stroke_width = item.stroke_width.max(0.0);
            let fill_rule = match item.fill_rule {
                crate::engine::VectorFillRule::NonZero => "nonzero",
                crate::engine::VectorFillRule::EvenOdd => "evenodd",
            };
            let linecap = match item.stroke_cap {
                crate::engine::VectorLineCap::Round => "round",
                crate::engine::VectorLineCap::Butt => "butt",
                crate::engine::VectorLineCap::Square => "square",
            };
            let linejoin = match item.stroke_join {
                crate::engine::VectorLineJoin::Round => "round",
                crate::engine::VectorLineJoin::Miter => "miter",
                crate::engine::VectorLineJoin::Bevel => "bevel",
            };
            let dash_attr = if item.stroke_dash.is_empty() {
                String::new()
            } else {
                let list: Vec<String> =
                    item.stroke_dash.iter().map(|v| format!("{v:.2}")).collect();
                format!(r#" stroke-dasharray="{}""#, list.join(","))
            };
            format!(
                r#"{defs}<path d="{d}" fill="{fill}" fill-rule="{fill_rule}" fill-opacity="{fill_alpha}" stroke="{stroke}" stroke-opacity="{stroke_alpha}" stroke-width="{stroke_width}" stroke-linecap="{linecap}" stroke-linejoin="{linejoin}"{dash_attr}/>"#
            )
        } else {
            continue;
        };
        write!(xml, r#"<g opacity="{opacity}" style="mix-blend-mode:{mode}"><title>{name}</title>{content}</g>"#).unwrap();
    }
    xml.push_str("</g></svg>\n");
    let tmp_path = temp_sibling_path(path);
    fs::write(&tmp_path, xml).map_err(|err| err.to_string())?;
    fs::rename(&tmp_path, path).map_err(|err| err.to_string())
}

/// Import an SVG byte buffer into native editable [`crate::engine::VectorShapeItem`]s via `usvg`.
pub fn import_svg_to_vector_items(
    svg_bytes: &[u8],
    next_id: &mut u64,
) -> Result<(u32, u32, Vec<crate::engine::VectorShapeItem>), String> {
    use crate::engine::{
        BezierNode, VectorFillRule, VectorLineCap, VectorLineJoin, VectorShapeItem,
        VectorStrokeAlign,
    };
    use resvg::usvg;

    let tree = usvg::Tree::from_data(svg_bytes, &usvg::Options::default())
        .map_err(|e| format!("SVG parse failed: {e}"))?;
    let sz = tree.size();
    let doc_w = sz.width().round().max(1.0) as u32;
    let doc_h = sz.height().round().max(1.0) as u32;
    let mut items = Vec::new();

    fn map_pt(tf: usvg::Transform, x: f32, y: f32) -> [f32; 2] {
        [tf.sx * x + tf.kx * y + tf.tx, tf.ky * x + tf.sy * y + tf.ty]
    }

    fn walk_group(
        group: &usvg::Group,
        parent_tf: usvg::Transform,
        parent_opacity: f32,
        next_id: &mut u64,
        out: &mut Vec<VectorShapeItem>,
    ) {
        let tf = parent_tf.pre_concat(group.transform());
        let group_op = parent_opacity * group.opacity().get();
        for node in group.children() {
            match node {
                usvg::Node::Group(g) => walk_group(g, tf, group_op, next_id, out),
                usvg::Node::Path(p) => {
                    if !p.is_visible() {
                        continue;
                    }
                    let fill = p.fill().and_then(|f| match f.paint() {
                        usvg::Paint::Color(c) => Some([
                            c.red,
                            c.green,
                            c.blue,
                            (f.opacity().get() * 255.0).round().clamp(0.0, 255.0) as u8,
                        ]),
                        _ => None,
                    });
                    let fill_rule = p
                        .fill()
                        .map_or(VectorFillRule::NonZero, |f| match f.rule() {
                            usvg::FillRule::EvenOdd => VectorFillRule::EvenOdd,
                            usvg::FillRule::NonZero => VectorFillRule::NonZero,
                        });
                    let (stroke, stroke_width, stroke_dash, stroke_cap, stroke_join) =
                        if let Some(st) = p.stroke() {
                            let col = match st.paint() {
                                usvg::Paint::Color(c) => Some([
                                    c.red,
                                    c.green,
                                    c.blue,
                                    (st.opacity().get() * 255.0).round().clamp(0.0, 255.0) as u8,
                                ]),
                                _ => None,
                            };
                            let scale = ((tf.sx.hypot(tf.ky) + tf.kx.hypot(tf.sy)) * 0.5).max(0.01);
                            let dash = st
                                .dasharray()
                                .map(|arr| arr.iter().map(|&v| v * scale).collect())
                                .unwrap_or_default();
                            let cap = match st.linecap() {
                                usvg::LineCap::Butt => VectorLineCap::Butt,
                                usvg::LineCap::Square => VectorLineCap::Square,
                                usvg::LineCap::Round => VectorLineCap::Round,
                            };
                            let join = match st.linejoin() {
                                usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => {
                                    VectorLineJoin::Miter
                                }
                                usvg::LineJoin::Bevel => VectorLineJoin::Bevel,
                                usvg::LineJoin::Round => VectorLineJoin::Round,
                            };
                            (col, st.width().get() * scale, dash, cap, join)
                        } else {
                            (
                                None,
                                0.0,
                                Vec::new(),
                                VectorLineCap::Round,
                                VectorLineJoin::Round,
                            )
                        };

                    let mut cur_nodes: Vec<BezierNode> = Vec::new();
                    let mut flush = |nodes: &mut Vec<BezierNode>, closed: bool| {
                        if nodes.len() < 2 {
                            nodes.clear();
                            return;
                        }
                        if closed && nodes.len() >= 3 {
                            let first_pos = nodes[0].pos;
                            let last = nodes.last().cloned().unwrap();
                            if (first_pos[0] - last.pos[0]).hypot(first_pos[1] - last.pos[1]) < 0.25
                            {
                                nodes[0].handle_in = last.handle_in;
                                nodes.pop();
                            }
                        }
                        let id = *next_id;
                        *next_id += 1;
                        out.push(VectorShapeItem {
                            id,
                            name: format!("SVG Path {id}"),
                            shape_kind: None,
                            visible: true,
                            locked: false,
                            opacity_pct: (group_op * 100.0).round().clamp(0.0, 100.0) as u8,
                            blend_mode: BlendMode::Normal,
                            closed,
                            nodes: std::mem::take(nodes),
                            fill: if closed { fill } else { None },
                            fill_gradient: None,
                            fill_rule,
                            stroke,
                            stroke_width,
                            stroke_dash: stroke_dash.clone(),
                            stroke_cap,
                            stroke_join,
                            stroke_align: VectorStrokeAlign::Center,
                            angle_rad: 0.0,
                            live_shape: None,
                            text: None,
                            blend: None,
                        });
                    };

                    for seg in p.data().segments() {
                        match seg {
                            usvg::tiny_skia_path::PathSegment::MoveTo(pt) => {
                                flush(&mut cur_nodes, false);
                                cur_nodes.push(BezierNode::corner(map_pt(tf, pt.x, pt.y)));
                            }
                            usvg::tiny_skia_path::PathSegment::LineTo(pt) => {
                                cur_nodes.push(BezierNode::corner(map_pt(tf, pt.x, pt.y)));
                            }
                            usvg::tiny_skia_path::PathSegment::QuadTo(q, pt) => {
                                let p1 = map_pt(tf, q.x, q.y);
                                let p2 = map_pt(tf, pt.x, pt.y);
                                if let Some(prev) = cur_nodes.last_mut() {
                                    let p0 = prev.pos;
                                    prev.handle_out = [
                                        p0[0] + (p1[0] - p0[0]) * (2.0 / 3.0),
                                        p0[1] + (p1[1] - p0[1]) * (2.0 / 3.0),
                                    ];
                                    let h_in = [
                                        p2[0] + (p1[0] - p2[0]) * (2.0 / 3.0),
                                        p2[1] + (p1[1] - p2[1]) * (2.0 / 3.0),
                                    ];
                                    cur_nodes.push(BezierNode {
                                        pos: p2,
                                        handle_in: h_in,
                                        handle_out: p2,
                                        smooth: false,
                                    });
                                }
                            }
                            usvg::tiny_skia_path::PathSegment::CubicTo(c1, c2, pt) => {
                                let h1 = map_pt(tf, c1.x, c1.y);
                                let h2 = map_pt(tf, c2.x, c2.y);
                                let p2 = map_pt(tf, pt.x, pt.y);
                                if let Some(prev) = cur_nodes.last_mut() {
                                    prev.handle_out = h1;
                                }
                                cur_nodes.push(BezierNode {
                                    pos: p2,
                                    handle_in: h2,
                                    handle_out: p2,
                                    smooth: false,
                                });
                            }
                            usvg::tiny_skia_path::PathSegment::Close => {
                                flush(&mut cur_nodes, true);
                            }
                        }
                    }
                    flush(&mut cur_nodes, false);
                }
                _ => {}
            }
        }
    }

    walk_group(
        tree.root(),
        usvg::Transform::identity(),
        1.0,
        next_id,
        &mut items,
    );
    Ok((doc_w, doc_h, items))
}

/// Atomically export / overwrite a flattened raster image (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `QOI`).
pub fn export_raster_atomic(
    path: &Path,
    width: u32,
    height: u32,
    rgba8: &[u8],
) -> Result<(), String> {
    let img = RgbaImage::from_raw(width, height, rgba8.to_vec())
        .ok_or_else(|| "invalid RGBA8 dimensions".to_owned())?;
    let format = ImageFormat::from_path(path).unwrap_or(ImageFormat::Png);
    let tmp_path = temp_sibling_path(path);
    let mut buf = Cursor::new(Vec::new());
    if format == ImageFormat::Jpeg {
        let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
        rgb.write_to(&mut buf, ImageFormat::Jpeg)
            .map_err(|e| format!("encode JPEG failed: {e}"))?;
    } else {
        img.write_to(&mut buf, format)
            .map_err(|e| format!("encode image failed: {e}"))?;
    }
    fs::write(&tmp_path, buf.into_inner()).map_err(|e| format!("write tmp failed: {e}"))?;
    fs::rename(&tmp_path, path).map_err(|e| format!("atomic rename failed: {e}"))?;
    Ok(())
}

fn encode_rgba_png(width: u32, height: u32, rgba8: &[u8]) -> Result<Vec<u8>, String> {
    let img = RgbaImage::from_raw(width, height, rgba8.to_vec())
        .ok_or_else(|| "invalid layer RGBA8 buffer".to_owned())?;
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("encode PNG failed: {e}"))?;
    Ok(out.into_inner())
}

pub(crate) fn encode_png_rgba(width: u32, height: u32, rgba8: &[u8]) -> Result<Vec<u8>, String> {
    let img = RgbaImage::from_raw(width, height, rgba8.to_vec())
        .ok_or_else(|| "invalid RGBA8 buffer dimensions".to_owned())?;
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("encode png failed: {e}"))?;
    Ok(out.into_inner())
}

fn encode_thumbnail_png(
    width: u32,
    height: u32,
    rgba8: &[u8],
    max_edge: u32,
) -> Result<Vec<u8>, String> {
    let img = RgbaImage::from_raw(width, height, rgba8.to_vec())
        .ok_or_else(|| "invalid merged RGBA8 buffer".to_owned())?;
    let dyn_img = image::DynamicImage::ImageRgba8(img);
    let thumb = if width > max_edge || height > max_edge {
        dyn_img.thumbnail(max_edge, max_edge)
    } else {
        dyn_img
    };
    let mut out = Cursor::new(Vec::new());
    thumb
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("encode thumbnail failed: {e}"))?;
    Ok(out.into_inner())
}

fn temp_sibling_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    path.with_file_name(format!(".{file_name}.photon-tmp"))
}

fn ora_composite_op(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Normal => "svg:src-over",
        BlendMode::Multiply => "svg:multiply",
        BlendMode::Screen => "svg:screen",
        BlendMode::Overlay => "svg:overlay",
        BlendMode::Darken => "svg:darken",
        BlendMode::Lighten => "svg:lighten",
        BlendMode::SoftLight => "svg:soft-light",
        BlendMode::HardLight => "hard-light",
        BlendMode::ColorBurn => "svg:color-burn",
        BlendMode::LinearBurn => "svg:multiply",
        BlendMode::ColorDodge => "svg:color-dodge",
        BlendMode::LinearDodge => "svg:plus",
        BlendMode::Difference => "svg:difference",
        BlendMode::Exclusion => "svg:exclusion",
        BlendMode::Hue => "svg:hue",
        BlendMode::Saturation => "svg:saturation",
        BlendMode::Color => "svg:color",
        BlendMode::Luminosity => "svg:luminosity",
    }
}

fn parse_ora_composite_op(op: Option<&str>) -> BlendMode {
    match op.unwrap_or("svg:src-over") {
        "svg:multiply" => BlendMode::Multiply,
        "svg:screen" => BlendMode::Screen,
        "svg:overlay" => BlendMode::Overlay,
        "svg:darken" => BlendMode::Darken,
        "svg:lighten" => BlendMode::Lighten,
        "svg:soft-light" => BlendMode::SoftLight,
        "svg:hard-light" => BlendMode::HardLight,
        "svg:color-burn" => BlendMode::ColorBurn,
        "svg:color-dodge" => BlendMode::ColorDodge,
        "svg:plus" => BlendMode::LinearDodge,
        "svg:difference" => BlendMode::Difference,
        "svg:exclusion" => BlendMode::Exclusion,
        "svg:hue" => BlendMode::Hue,
        "svg:saturation" => BlendMode::Saturation,
        "svg:color" => BlendMode::Color,
        "svg:luminosity" => BlendMode::Luminosity,
        _ => BlendMode::Normal,
    }
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_export_preserves_cubic_paths_and_omits_hidden_objects() {
        use crate::engine::VectorShapeItem;
        let directory =
            std::env::temp_dir().join(format!("photon-svg-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("vector.svg");
        let mut visible = VectorShapeItem::from_ellipse(
            1,
            2.0,
            3.0,
            15.0,
            18.0,
            Some([20, 40, 60, 255]),
            None,
            0.0,
        );
        visible.name = "Ellipse <1>".into();
        visible.opacity_pct = 50;
        let mut hidden = VectorShapeItem::from_line(2, [0.0, 0.0], [5.0, 5.0], [255; 4], 1.0);
        hidden.visible = false;
        export_vector_svg_atomic(&path, 32, 24, 80, &[hidden, visible]).unwrap();
        let xml = fs::read_to_string(&path).unwrap();
        let document = roxmltree::Document::parse(&xml).unwrap();
        let paths: Vec<_> = document
            .descendants()
            .filter(|node| node.has_tag_name("path"))
            .collect();
        assert_eq!(paths.len(), 1);
        assert!(paths[0].attribute("d").unwrap().contains(" C "));
        assert_eq!(paths[0].parent().unwrap().attribute("opacity"), Some("0.5"));
        assert!(
            document
                .descendants()
                .any(|node| node.has_tag_name("title") && node.text() == Some("Ellipse <1>"))
        );
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn ora_save_and_reload_round_trip_preserves_layers_and_magic() {
        let dir = std::env::temp_dir().join("photon_painter_ora_test");
        let _ = fs::create_dir_all(&dir);
        let ora_path = dir.join("roundtrip.ora");

        let w = 32u32;
        let h = 24u32;
        let top = [255u8, 0, 0, 180].repeat((w * h) as usize);
        let bg = [255u8, 255, 255, 255].repeat((w * h) as usize);
        let sample_vec_json = r#"[{"id":1,"closed":true,"nodes":[],"fill":[255,255,255,255],"stroke":null,"stroke_width":0.0,"text":{"content":"Xin chào","font_key":"noto_sans","font_size":36.0,"bold":true,"italic":false,"align":"left","line_height":1.25,"anchor":[10.0,12.0],"rotation_rad":0.25,"layout_size":[120.0,45.0]}}]"#;
        let layers = [
            OraLayerExport {
                name: "Paint Layer 1",
                visible: true,
                opacity_pct: 80,
                blend_mode: BlendMode::Multiply,
                rgba8: &top,
                vector_json: None,
            },
            OraLayerExport {
                name: "Text Layer",
                visible: true,
                opacity_pct: 100,
                blend_mode: BlendMode::Normal,
                rgba8: &bg,
                vector_json: Some(sample_vec_json),
            },
        ];

        save_ora_atomic(
            &ora_path,
            w,
            h,
            300,
            [40, 80, 120, 255],
            OraSaveLayers {
                stack: &layers,
                native: &[],
            },
        )
        .expect("save ora");

        let raw = fs::read(&ora_path).expect("read raw");
        assert!(is_openraster_magic(&raw));

        let loaded = open_document_path(&ora_path).expect("reload ora");
        assert!(loaded.is_ora);
        assert_eq!(loaded.width, w);
        assert_eq!(loaded.height, h);
        assert_eq!(loaded.dpi, 300);
        assert_eq!(loaded.background_rgba, [40, 80, 120, 255]);
        assert_eq!(loaded.layers.len(), 2);
        assert_eq!(loaded.layers[0].name, "Paint Layer 1");
        assert!(!loaded.layers[0].is_vector);
        assert_eq!(loaded.layers[0].opacity_pct, 80);
        assert_eq!(loaded.layers[0].blend_mode, BlendMode::Multiply);
        assert_eq!(loaded.layers[1].name, "Text Layer");
        assert!(loaded.layers[1].is_vector);
        assert_eq!(
            loaded.layers[1].vector_json.as_deref(),
            Some(sample_vec_json)
        );

        let ora_trans = dir.join("transparent.ora");
        save_ora_atomic(
            &ora_trans,
            w,
            h,
            300,
            [0, 0, 0, 0],
            OraSaveLayers {
                stack: &layers[..1],
                native: &[],
            },
        )
        .expect("save trans");
        let loaded_trans = open_document_path(&ora_trans).expect("reload trans");
        assert_eq!(loaded_trans.background_rgba, [0, 0, 0, 0]);
        assert_eq!(loaded_trans.layers.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_svg_to_vector_items_parses_paths_styles_and_dashes() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80" viewBox="0 0 120 80">
            <path d="M 10 10 L 90 10 L 90 60 L 10 60 Z" fill="#ff3366" fill-rule="evenodd" stroke="#112233" stroke-width="4" stroke-dasharray="8,4" stroke-linecap="butt" stroke-linejoin="bevel"/>
        </svg>"##;
        let mut next_id = 1;
        let (w, h, items) = import_svg_to_vector_items(svg, &mut next_id).expect("import svg");
        assert_eq!((w, h), (120, 80));
        assert_eq!(items.len(), 1);
        let it = &items[0];
        assert!(it.closed);
        assert_eq!(it.nodes.len(), 4);
        assert_eq!(it.fill, Some([0xff, 0x33, 0x66, 255]));
        assert_eq!(it.fill_rule, crate::engine::VectorFillRule::EvenOdd);
        assert_eq!(it.stroke, Some([0x11, 0x22, 0x33, 255]));
        assert!((it.stroke_width - 4.0).abs() < 1e-3);
        assert_eq!(it.stroke_dash.len(), 2);
        assert_eq!(it.stroke_cap, crate::engine::VectorLineCap::Butt);
        assert_eq!(it.stroke_join, crate::engine::VectorLineJoin::Bevel);
    }

    #[test]
    fn ora_unbounded_layer_offset_round_trips_losslessly() {
        let dir = std::env::temp_dir().join(format!("photon_ora_unbounded_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unbounded.ora");

        let doc_w = 16u32;
        let doc_h = 16u32;
        let surf_w = 20u32;
        let surf_h = 20u32;
        let mut surf_rgba = vec![0u8; (surf_w * surf_h * 4) as usize];
        surf_rgba[0..4].copy_from_slice(&[12, 34, 56, 255]);
        let inside_off = ((6 * surf_w + 8) * 4) as usize;
        surf_rgba[inside_off..inside_off + 4].copy_from_slice(&[200, 100, 50, 255]);

        let meta = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Unbounded Paint", None);
        let canvas_proj = vec![0u8; (doc_w * doc_h * 4) as usize];
        let stack = [OraLayerExport {
            name: "Unbounded Paint",
            visible: true,
            opacity_pct: 100,
            blend_mode: BlendMode::Normal,
            rgba8: &canvas_proj,
            vector_json: None,
        }];
        let native = [NativeLayerExport {
            metadata: &meta,
            pixels: Some((&surf_rgba, surf_w, surf_h, -6, -4)),
            vector_json: None,
        }];

        save_ora_atomic(
            &path,
            doc_w,
            doc_h,
            72,
            [255, 255, 255, 255],
            OraSaveLayers {
                stack: &stack,
                native: &native,
            },
        )
        .expect("save unbounded ora");

        let loaded = open_document_path(&path).expect("reload unbounded ora");
        assert_eq!(loaded.layers.len(), 1);
        let (ox, oy, rw, rh, raw) = loaded.layers[0]
            .surface_pixels
            .as_ref()
            .expect("unbounded surface_pixels must be preserved");
        assert_eq!((*ox, *oy, *rw, *rh), (-6, -4, surf_w, surf_h));
        assert_eq!(&raw[0..4], &[12, 34, 56, 255]);
        let doc_inside_off = ((2 * doc_w + 2) * 4) as usize;
        assert_eq!(
            &loaded.layers[0].rgba8[doc_inside_off..doc_inside_off + 4],
            &[200, 100, 50, 255]
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
