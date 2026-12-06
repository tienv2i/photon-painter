//! Tier 1 Pure Pixel, Selection, Blend & Live Brush Engine (0% GUI dependencies).

pub mod adjust;
pub mod adjust_extra;
pub mod align;
pub mod apply;
pub mod blend;
pub mod blend_vector;
pub mod brush;
pub mod channel;
pub mod clipboard;
pub mod fill;
pub mod filter;
pub mod filter_extra;
pub mod gradient;
pub mod guides;
pub mod healing;
pub mod history;
pub mod layer_effects;
pub mod liquify;
pub mod path_ops;
pub mod pattern;
pub mod preview_worker;
pub mod retouch;
pub mod selection;
pub mod smart_select;
pub mod stroke_selection;
pub mod surface;
pub mod symmetry;
pub mod tiled_surface;
pub mod transform;
pub mod transform_each;
pub mod vector;

pub use adjust::{
    AutoColorFilter, AutoContrastFilter, AutoLevelsFilter, BrightnessContrastFilter, ChannelTarget,
    CurvesFilter, DesaturateFilter, Histogram256, HslFilter, InvertFilter, LevelsFilter,
    apply_gray_lut_mask, apply_rgb_lut_rgba, compute_histogram_mask, compute_histogram_rgba,
};
pub use adjust_extra::{ColorBalanceFilter, GradientMapFilter, PosterizeFilter, ThresholdFilter};
pub use align::{
    AlignEdge, AlignmentOffset, AlignmentUnit, DistributeMode, compute_align_deltas,
    compute_distribute_deltas, union_alignment_bounds,
};
pub use apply::{
    ApplyOptions, ApplyTarget, EditBlockReason, OperationKind, ResolvedTargets,
    default_apply_options, resolve_apply_targets,
};
pub use blend::{
    blend_channel, blend_channel_u8, composite_layer_pixel_u8, composite_layers_below_with_source,
    composite_stroke_pixel,
};
pub use blend_vector::{
    BlendOrientation, BlendSpacingMode, VectorBlendData, evaluate_vector_blend,
    expand_vector_blend, make_vector_blend, release_vector_blend, replace_blend_spine,
    reverse_blend_spine, reverse_blend_stack,
};
pub use brush::{
    ArtRibbonImage, BUILTIN_BRUSH_PRESETS, BrushMaskStrokeSession, BrushPresetSpec,
    BrushStrokeParams, BrushStrokeSession, CustomBrushTipMask, find_builtin_preset,
    map_3slice_ribbon_u, proportional_brush_size, render_art_ribbon_along_polyline,
    stroke_polyline_with_brush,
};
pub use channel::{
    SavedChannel, channel_mask_to_grayscale_rgba, extract_channel_mask, render_channel_view_rgba,
    render_saved_channel_overlay_rgba,
};
pub use clipboard::{ClipboardImage, copy_region_rgba, fill_solid_rgba, paste_rgba_onto_layer};
pub use fill::{FillParams, flood_fill_rgba, sample_color_average};
pub use filter::{
    FilterPreviewSession, GaussianBlurFilter, PixelFilter, SharpenFilter,
    apply_filter_to_rgba_with_mask,
};
pub use filter_extra::{
    AddNoiseFilter, BoxBlurFilter, HighPassFilter, MotionBlurFilter, SurfaceBlurFilter,
    UnsharpMaskFilter,
};
pub use gradient::{
    eval_gradient_t, render_gradient_mask, render_gradient_rgba, sample_gradient_ramp,
};
pub use guides::{
    RectF, SmartGuideKind, SmartGuideSegment, SnapContext, SnapPointResult, SnapRectResult,
    generate_guide_layout, snap_point_2d, snap_rect_translation,
};
pub use healing::{PatternStampParams, PatternStampSession, SpotHealingParams, SpotHealingSession};
pub use history::{
    HistoryTransaction, MAX_HISTORY_TRANSACTIONS, UndoDelta, push_history_transaction,
};
pub use layer_effects::{
    SplitLayerCache, composite_with_layer_effects, composite_with_layer_effects_in_rect,
    has_live_layer_effects, is_plain_stack,
};
pub use liquify::{LiquifyMesh, LiquifyTool};
pub use path_ops::{
    BooleanPathOp, PathOrderOp, VectorNodeKind, boolean_vector_paths, break_vector_segment,
    convert_segment_to_curve, convert_segment_to_line, cut_vector_path_at_node,
    detach_vector_segment, expand_vector_stroke, fill_vector_paths_onto_rgba,
    join_endpoints_with_segment, join_vector_paths, offset_vector_path,
    rasterized_text_to_vector_paths, reorder_vector_items, reverse_vector_path,
    selection_to_vector_paths, set_vector_node_kind, set_vector_path_closed,
    set_vector_path_nodes_smooth, simplify_vector_path, slice_vector_path_at_segment,
    stroke_vector_paths_onto_rgba, subdivide_vector_path,
};
pub use pattern::{
    EditFillContent, EditFillParams, PatternTile, apply_edit_fill_rgba, builtin_patterns,
};
pub use preview_worker::LatestWinsWorker;
pub use retouch::{
    BlurBrushMode, BlurBrushParams, BlurBrushSession, CloneStampParams, CloneStampSession,
    DodgeBurnMode, DodgeBurnParams, DodgeBurnSession, ToneRange,
};
pub use selection::{ContourSegment, SelectionMask, clear_surface_pixels};
pub use smart_select::{
    ColorRangeParams, QuickSelectParams, SobelEdgeMap, apply_quick_select_dab,
    build_color_range_mask, transform_selection_mask,
};
pub use stroke_selection::{
    StrokeColorSource, StrokeDrawMode, StrokeFillMode, StrokePosition, StrokeSelectionParams,
    StrokeSelectionPreviewSession, apply_stroke_selection_rgba, extract_contour_loops,
};
pub use surface::{PixelPatchUndo, PixelRect, apply_rgba_patch, extract_rgba_patch};
pub use symmetry::{SymmetryConfig, SymmetryMode};
pub use tiled_surface::{
    TILE_BYTES, TILE_PIXELS, TILE_SIZE, TileDiffEntry, TileDiffUndo, TiledSurface,
};
pub use transform::{
    FloatingTransformSession, QuickTransformKind, Transform2D, TransformMode, WarpPreset,
    apply_quick_transform_to_layer, canvas_anchor_offset, crop_mask, crop_rgba,
    downsample_thumbnail_rgba, eval_warp_grid, mask_to_thumbnail_rgba, non_transparent_bounds,
    quick_transform_mask, quick_transform_rgba, resample_mask, resample_rgba, resize_canvas_mask,
    resize_canvas_rgba, resize_image_mask, resize_image_rgba, solid_thumbnail_rgba,
    warp_grid_for_preset, warp_grid_from_quad,
};
pub use transform_each::{
    TransformEachParams, apply_transform_each_raster, apply_transform_each_vector,
};
pub use vector::{
    BezierNode, LiveCornerWidget, LiveShapeParams, RasterizedTextBitmap, VectorFillRule,
    VectorGradientFill, VectorLineCap, VectorLineJoin, VectorShapeItem, VectorStrokeAlign,
    VectorTextAlign, VectorTextData, closest_t_on_segment, combined_vector_bounds,
    combined_vector_obb, eval_cubic_segment, flatten_bezier_path, item_intersects_rect,
    point_in_vector_item_fill, quick_transform_vector_items, rasterize_vector_item_rgba,
    rasterize_vector_items_to_selection_mask, rasterize_vector_items_to_selection_mask_with_text,
    render_vector_items_onto_rgba_with_text, render_vector_layer_rgba,
    render_vector_layer_rgba_with_text, rotate_vector_item, scale_vector_item,
    scale_vector_item_oriented, split_segment_at_midpoint, split_segment_at_t,
    transform_vector_item_with_session, translate_vector_item,
};

#[cfg(test)]
mod tests;
