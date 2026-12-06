//! Thin GUI re-export over Tier 1 `painter_core::io` (injecting embedded Noto outline conversion
//! when exporting standalone SVG with live text objects).

use std::path::Path;

pub use painter_core::io::{
    NativeLayerExport, OraLayerExport, OraSaveLayers, composite_flat_rgba8, export_raster_atomic,
    export_vector_svg_atomic_with, import_svg_to_vector_items, open_document_path, save_ora_atomic,
};

pub fn export_vector_svg_atomic(
    path: &Path,
    width: u32,
    height: u32,
    layer_opacity: u8,
    items: &[painter_core::engine::VectorShapeItem],
) -> Result<(), String> {
    export_vector_svg_atomic_with(
        path,
        width,
        height,
        layer_opacity,
        items,
        crate::retouch_text_tools::vector_text_svg,
    )
}
