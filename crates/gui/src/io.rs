//! OpenRaster (`.ora` 0.0.5) native layered project I/O + 24+ raster format Open & Export.
//!
//! - Native format: `.ora` (ZIP with uncompressed `mimetype` = `image/openraster`, `stack.xml`,
//!   `data/layer_N.png`, `mergedimage.png`, `Thumbnails/thumbnail.png`).
//! - Multi-format import: delegates to `comp-image` (`PNG`, `JPEG`, `WebP`, `GIF`, `BMP`, `TIFF`,
//!   `PSD`, `JXL`, `HEIF`, `AVIF`, `QOI`, `TGA`, `ICO`, `SVG`, ...).
//! - Atomic writes: writes to sibling `.tmp` then renames to prevent corrupting user files.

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
    vector_json: Option<String>,
}

pub struct NativeLayerExport<'a> {
    pub metadata: &'a LayerItem,
    pub pixels: Option<&'a [u8]>,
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
            let rgba8 = if let Some(path) = &layer.raster {
                let mut bytes = Vec::new();
                archive.by_name(path).ok()?.read_to_end(&mut bytes).ok()?;
                let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
                if image.dimensions() != (width, height) {
                    return None;
                }
                image.into_raw()
            } else {
                Vec::new()
            };
            Some(LoadedLayerPixels {
                name: layer.metadata.name.clone(),
                visible: layer.metadata.visible,
                opacity_pct: layer.metadata.opacity_pct,
                blend_mode: layer.metadata.blend_mode,
                width,
                height,
                rgba8,
                is_vector: layer.metadata.kind == LayerNodeKind::Vector,
                vector_json: layer.vector_json,
                metadata: Some(layer.metadata),
            })
        })
        .collect()
}

fn is_ora_file(path: &Path) -> bool {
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
            layers.push(LoadedLayerPixels {
                metadata: None,
                name,
                visible,
                opacity_pct,
                blend_mode,
                width: doc_w,
                height: doc_h,
                rgba8: canvas_rgba,
                is_vector,
                vector_json,
            });
        }
    }

    if let Some(native_layers) = load_native_layers(&mut archive, doc_w, doc_h) {
        layers = native_layers;
    }
    if layers.is_empty() && background_rgba[3] == 0 {
        // Fallback to mergedimage.png if stack had no readable layers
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
    // Paint bottom-to-top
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

    // 1. Uncompressed `mimetype` MUST be the very first entry per ORA 0.0.5 spec
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored)
        .map_err(|e| e.to_string())?;
    zip.write_all(b"image/openraster")
        .map_err(|e| e.to_string())?;

    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    if !native.is_empty() {
        let mut metadata = Vec::with_capacity(native.len());
        for (index, layer) in native.iter().enumerate() {
            let raster = if let Some(pixels) = layer.pixels {
                let entry = format!("photon/source_{index}.png");
                zip.start_file(&entry, deflated)
                    .map_err(|e| e.to_string())?;
                zip.write_all(&encode_rgba_png(width, height, pixels)?)
                    .map_err(|e| e.to_string())?;
                Some(entry)
            } else {
                None
            };
            metadata.push(NativeLayer {
                metadata: layer.metadata.clone(),
                raster,
                vector_json: layer.vector_json.clone(),
            });
        }
        zip.start_file(NATIVE_LAYERS_PATH, deflated)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut zip, &metadata).map_err(|e| e.to_string())?;
    }

    // 2. Write each layer PNG + build stack.xml (with Photon Painter namespace for canvas background)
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

    // 3. Write flattened `mergedimage.png` + `Thumbnails/thumbnail.png` (max 256px)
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

/// Atomically export / overwrite a flattened raster image (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `QOI`).
pub fn export_vector_svg_atomic(
    path: &Path,
    width: u32,
    height: u32,
    layer_opacity: u8,
    items: &[painter_core::engine::VectorShapeItem],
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
    for item in items
        .iter()
        .filter(|item| item.visible && item.opacity_pct > 0)
    {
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
            crate::retouch_text_tools::vector_text_svg(item).unwrap_or_default()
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
            let (fill, fill_alpha) = paint(item.fill.filter(|_| item.closed));
            let (stroke, stroke_alpha) = paint(item.stroke);
            let stroke_width = item.stroke_width.max(0.0);
            format!(
                r#"<path d="{d}" fill="{fill}" fill-rule="evenodd" fill-opacity="{fill_alpha}" stroke="{stroke}" stroke-opacity="{stroke_alpha}" stroke-width="{stroke_width}" stroke-linecap="round" stroke-linejoin="round"/>"#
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
        BlendMode::HardLight => "svg:hard-light",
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
        use painter_core::engine::VectorShapeItem;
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

        // Verify ORA 0.0.5 magic header
        let raw = fs::read(&ora_path).expect("read raw");
        assert!(is_openraster_magic(&raw));

        // Reload and verify metadata + layers + vector/text JSON + photon:role background round-trip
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

        // Verify transparent background omits special layer and reloads as [0,0,0,0]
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
}
