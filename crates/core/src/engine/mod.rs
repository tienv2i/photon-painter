//! Tier 1 Pure Pixel, Selection, Blend & Live Brush Engine (0% GUI dependencies).

pub mod adjust;
pub mod adjust_extra;
pub mod align;
pub mod apply;
pub mod blend;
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
    blend_channel, blend_channel_u8, composite_layer_pixel_u8, composite_stroke_pixel,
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
    BooleanPathOp, PathOrderOp, boolean_vector_paths, cut_vector_path_at_node,
    expand_vector_stroke, fill_vector_paths_onto_rgba, join_vector_paths, offset_vector_path,
    rasterized_text_to_vector_paths, reorder_vector_items, reverse_vector_path,
    selection_to_vector_paths, set_vector_path_closed, set_vector_path_nodes_smooth,
    simplify_vector_path, stroke_vector_paths_onto_rgba, subdivide_vector_path,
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
    apply_quick_transform_to_layer, canvas_anchor_offset, crop_mask, crop_rgba, eval_warp_grid,
    non_transparent_bounds, quick_transform_mask, quick_transform_rgba, resample_mask,
    resample_rgba, resize_canvas_mask, resize_canvas_rgba, resize_image_mask, resize_image_rgba,
    warp_grid_for_preset, warp_grid_from_quad,
};
pub use transform_each::{
    TransformEachParams, apply_transform_each_raster, apply_transform_each_vector,
};
pub use vector::{
    BezierNode, LiveCornerWidget, LiveShapeParams, RasterizedTextBitmap, VectorFillRule,
    VectorGradientFill, VectorLineCap, VectorLineJoin, VectorShapeItem, VectorStrokeAlign,
    VectorTextAlign, VectorTextData, combined_vector_bounds, combined_vector_obb,
    flatten_bezier_path, item_intersects_rect, point_in_vector_item_fill,
    rasterize_vector_item_rgba, rasterize_vector_items_to_selection_mask,
    rasterize_vector_items_to_selection_mask_with_text, render_vector_items_onto_rgba_with_text,
    render_vector_layer_rgba, render_vector_layer_rgba_with_text, rotate_vector_item,
    scale_vector_item, scale_vector_item_oriented, split_segment_at_midpoint,
    translate_vector_item,
};

#[cfg(test)]
mod tests {
    use painter_protocol::{BlendMode, BrushSmoothingMode, BrushTipShape, SelectionOp};

    use super::*;

    fn test_params(opacity: f32, flow: f32) -> BrushStrokeParams {
        BrushStrokeParams {
            color: [255, 0, 0],
            bg_color: [0, 0, 255],
            tip_shape: BrushTipShape::Round,
            size: 10.0,
            hardness: 1.0,
            opacity,
            flow,
            spacing: 0.15,
            roundness: 1.0,
            angle_deg: 0.0,
            smoothing_mode: BrushSmoothingMode::Off,
            smoothing_amount: 0.0,
            blend_mode: BlendMode::Normal,
            alpha_locked: false,
            eraser_mode: false,
            style: painter_protocol::BrushStyleConfig::default(),
            custom_tip: None,
            art_ribbon: None,
        }
    }

    #[test]
    fn brush_style_dual_taper_gradient_scatter_and_custom_tip() {
        // 1. Dual Taper + Rainbow Gradient along polyline
        let (w, h) = (160u32, 60u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let rainbow = find_builtin_preset("rainbow_ribbon").expect("rainbow_ribbon exists");
        let mut params = test_params(1.0, 1.0);
        params.size = 20.0;
        params.style = rainbow.style_config();
        params.style.start_taper_pct = 25;
        params.style.end_taper_pct = 25;
        let pts = [(15.0, 30.0), (80.0, 30.0), (145.0, 30.0)];
        let undo = stroke_polyline_with_brush(1, 1, w, h, &mut buf, None, params, &pts);
        assert!(undo.is_some());
        // Left end (red-ish) vs middle (green/cyan-ish) should have distinct RGB colors
        let left_off = (30 * w + 25) as usize * 4;
        let mid_off = (30 * w + 80) as usize * 4;
        assert!(buf[left_off + 3] > 0 && buf[mid_off + 3] > 0);
        assert_ne!(&buf[left_off..left_off + 3], &buf[mid_off..mid_off + 3]);

        // 2. Sparkle Scatter (SoftStar + Screen blend + Scatter)
        let mut glow_buf = vec![0u8; (w * h * 4) as usize];
        let sparkle = find_builtin_preset("sparkle_scatter").expect("sparkle_scatter exists");
        let mut sp_params = test_params(0.9, 0.9);
        sp_params.tip_shape = sparkle.tip_shape;
        sp_params.size = 24.0;
        sp_params.style = sparkle.style_config();
        let sp_undo = stroke_polyline_with_brush(1, 1, w, h, &mut glow_buf, None, sp_params, &pts);
        assert!(sp_undo.is_some());

        // 3. Custom Image Tip capture & stamping
        let mut src = vec![0u8; (16 * 16 * 4) as usize];
        for y in 4..12 {
            for x in 4..12 {
                let off = (y * 16 + x) * 4;
                src[off..off + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let mask = CustomBrushTipMask::from_rgba_surface(&src, 16, 16, None, 64)
            .expect("captures non-empty mask");
        assert_eq!(mask.width, 8);
        assert!(mask.sample_bilinear(0.5, 0.5) > 0.9);

        let mut tip_buf = vec![0u8; (40 * 40 * 4) as usize];
        let mut tip_params = test_params(1.0, 1.0);
        tip_params.size = 16.0;
        tip_params.custom_tip = Some(std::sync::Arc::new(mask));
        let (sess, dirty) =
            BrushStrokeSession::begin(1, 1, 40, 40, &mut tip_buf, None, tip_params, 20.0, 20.0);
        assert!(dirty.is_some());
        assert!(sess.finish(&tip_buf).is_some());
    }

    #[test]
    fn art_ribbon_3slice_preserves_head_tail_and_stretches_or_tiles_body() {
        use painter_protocol::{ArtRibbonBodyMode, ArtRibbonConfig};

        // Synthetic 40x20 "Dog" ribbon:
        //   Head (x=0..10, u=0.0..0.25): Red [255, 0, 0]
        //   Body (x=10..30, u=0.25..0.75): Green [0, 255, 0]
        //   Tail (x=30..40, u=0.75..1.0): Blue [0, 0, 255]
        let (rw, rh) = (40u32, 20u32);
        let mut r_rgba = vec![0u8; (rw * rh * 4) as usize];
        for y in 0..rh {
            for x in 0..rw {
                let off = (y * rw + x) as usize * 4;
                let rgb = if x < 10 {
                    [255, 0, 0]
                } else if x < 30 {
                    [0, 255, 0]
                } else {
                    [0, 0, 255]
                };
                r_rgba[off..off + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
        let ribbon = ArtRibbonImage::from_rgba_surface(&r_rgba, rw, rh, None, 256)
            .expect("captures full ribbon");
        assert_eq!((ribbon.width, ribbon.height), (40, 20));

        let cfg = ArtRibbonConfig {
            enabled: true,
            head_slice_pct: 25,
            tail_slice_pct: 75,
            body_mode: ArtRibbonBodyMode::Stretch,
            flip_y: false,
            tint_with_fg: false,
        };
        // Natural ribbon width at height=20 is 40px -> Head=10px, Tail=10px.
        // On a 120px long path:
        //   s=5 (mid-head) => u=0.125 (unstretched!)
        //   s=60 (mid-body) => u=0.50
        //   s=115 (mid-tail) => u=0.875 (unstretched!)
        let u_head = map_3slice_ribbon_u(5.0, 120.0, 20.0, 2.0, &cfg);
        let u_body = map_3slice_ribbon_u(60.0, 120.0, 20.0, 2.0, &cfg);
        let u_tail = map_3slice_ribbon_u(115.0, 120.0, 20.0, 2.0, &cfg);
        assert!((u_head - 0.125).abs() < 1e-3, "u_head={u_head}");
        assert!((u_body - 0.50).abs() < 1e-3, "u_body={u_body}");
        assert!((u_tail - 0.875).abs() < 1e-3, "u_tail={u_tail}");

        // Render along a 120px straight path at y=30
        let (cw, ch) = (160u32, 60u32);
        let mut canvas = vec![0u8; (cw * ch * 4) as usize];
        let mut params = test_params(1.0, 1.0);
        params.size = 20.0;
        params.style.art_ribbon = cfg.clone();
        params.art_ribbon = Some(std::sync::Arc::new(ribbon.clone()));
        let pts = [(20.0_f32, 30.0), (140.0, 30.0)];
        let undo = stroke_polyline_with_brush(1, 1, cw, ch, &mut canvas, None, params, &pts);
        assert!(undo.is_some());

        let px = |x: u32, y: u32| -> [u8; 4] {
            let off = (y * cw + x) as usize * 4;
            [
                canvas[off],
                canvas[off + 1],
                canvas[off + 2],
                canvas[off + 3],
            ]
        };
        // Head at x=24 (s=4) is Red; Body at x=80 (s=60) is Green; Tail at x=136 (s=116) is Blue!
        assert!(
            px(24, 30)[0] > 220 && px(24, 30)[1] < 30,
            "head must be red"
        );
        assert!(
            px(80, 30)[1] > 220 && px(80, 30)[0] < 30,
            "stretched body must be green"
        );
        assert!(
            px(136, 30)[2] > 220 && px(136, 30)[1] < 30,
            "tail must be blue"
        );

        // Tile mode repeats body UV cleanly
        let tile_cfg = ArtRibbonConfig {
            body_mode: ArtRibbonBodyMode::Tile,
            ..cfg
        };
        let u_t1 = map_3slice_ribbon_u(15.0, 120.0, 20.0, 2.0, &tile_cfg);
        let u_t2 = map_3slice_ribbon_u(35.0, 120.0, 20.0, 2.0, &tile_cfg);
        assert!(
            (u_t1 - u_t2).abs() < 1e-3,
            "body tile period=20px: u_t1={u_t1} u_t2={u_t2}"
        );
    }

    #[test]
    fn guides_layout_snap_point_and_smart_guides_align_with_distance_callout() {
        use painter_protocol::{GridConfig, GuideLine, GuideOrientation, SnapConfig};

        let mut next_id = 1u64;
        let layout = generate_guide_layout(1000.0, 600.0, 2, 2, 40.0, 20.0, || {
            let id = next_id;
            next_id += 1;
            id
        });
        // 4 margin guides + 2 vertical gutter guides + 2 horizontal gutter guides = 8
        assert_eq!(layout.len(), 8);

        let guides = vec![
            GuideLine::from_px(1, GuideOrientation::Vertical, 100.0),
            GuideLine::from_px(2, GuideOrientation::Horizontal, 200.0),
        ];
        let siblings = vec![RectF::from_xywh(300.0, 50.0, 100.0, 80.0)];
        let ctx = SnapContext {
            doc_width: 1000.0,
            doc_height: 600.0,
            zoom: 1.0,
            show_grid: true,
            show_guides: true,
            grid: GridConfig {
                spacing_px: 64,
                subdivisions: 4,
                ..GridConfig::default()
            },
            snap: SnapConfig::default(),
            guides: &guides,
            sibling_rects: &siblings,
        };

        // 1. Point snaps to user guide within threshold
        let pt = snap_point_2d(104.0, 196.0, &ctx);
        assert!(pt.snapped_x && (pt.x - 100.0).abs() < 1e-3);
        assert!(pt.snapped_y && (pt.y - 200.0).abs() < 1e-3);

        // 2. Moving rect snaps left edge to sibling left edge (300.0) and emits Smart Guide + distance span
        let moving = RectF::from_xywh(200.0, 200.0, 80.0, 60.0);
        let res = snap_rect_translation(moving, 103.0, 0.0, &ctx);
        assert!(res.snapped_x);
        assert!((res.dx - 100.0).abs() < 1e-3, "dx={}", res.dx);
        assert!(
            res.smart_guides
                .iter()
                .any(|g| g.kind == SmartGuideKind::AlignmentEdge && (g.x0 - 300.0).abs() < 1e-3)
        );
        assert!(
            res.smart_guides
                .iter()
                .any(|g| g.kind == SmartGuideKind::DistanceSpan
                    && g.label.as_deref() == Some("70 px"))
        );

        // 3. Moving rect center snaps to document center (500.0, 300.0)
        let res_center = snap_rect_translation(moving, 258.0, 72.0, &ctx);
        assert!(res_center.snapped_x && res_center.snapped_y);
        let final_r = moving.translate(res_center.dx, res_center.dy);
        assert!((final_r.center_x() - 500.0).abs() < 1e-3);
        assert!((final_r.center_y() - 300.0).abs() < 1e-3);
    }

    #[test]
    fn pattern_define_tile_fill_and_content_aware_inpainting() {
        // 1. Built-in patterns exist and have non-empty RGBA
        let builtins = builtin_patterns();
        assert_eq!(builtins.len(), 6);
        assert!(
            builtins
                .iter()
                .all(|p| p.builtin && p.width > 0 && p.height > 0)
        );

        // 2. Define Pattern from an active selection
        let (w, h) = (32u32, 32u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = (y * w + x) as usize * 4;
                src[off..off + 4].copy_from_slice(&[20, 180, 90, 255]);
            }
        }
        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 8,
                y0: 8,
                x1: 24,
                y1: 24,
            },
            SelectionOp::Replace,
        );
        let pat = PatternTile::define_from_rgba(
            "p1".into(),
            "Green Tile".into(),
            &src,
            w,
            h,
            Some(&sel),
            256,
        )
        .expect("defines pattern from selection");
        assert_eq!((pat.width, pat.height), (16, 16));

        // 3. Pattern Fill onto transparent canvas
        let mut dst = vec![0u8; (w * h * 4) as usize];
        let undo = apply_edit_fill_rgba(
            1,
            1,
            &mut dst,
            w,
            h,
            None,
            Some(&pat),
            EditFillParams {
                content: EditFillContent::Pattern,
                fg_color: [0, 0, 0],
                bg_color: [255, 255, 255],
                blend_mode: BlendMode::Normal,
                opacity: 1.0,
                preserve_transparency: false,
                pattern_scale_pct: 100.0,
                pattern_offset_x: 0,
                pattern_offset_y: 0,
            },
        );
        assert!(undo.is_some());
        assert_eq!(&dst[0..4], &[20, 180, 90, 255]);

        // 4. Content-Aware Fill removes a black square inside a solid orange background
        let mut scene = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = (y * w + x) as usize * 4;
                if (12..20).contains(&x) && (12..20).contains(&y) {
                    scene[off..off + 4].copy_from_slice(&[0, 0, 0, 255]);
                } else {
                    scene[off..off + 4].copy_from_slice(&[240, 120, 30, 255]);
                }
            }
        }
        let mut hole = SelectionMask::new_empty(w, h);
        hole.apply_rect(
            PixelRect {
                x0: 12,
                y0: 12,
                x1: 20,
                y1: 20,
            },
            SelectionOp::Replace,
        );
        let ca_undo = apply_edit_fill_rgba(
            1,
            1,
            &mut scene,
            w,
            h,
            Some(&hole),
            None,
            EditFillParams {
                content: EditFillContent::ContentAware,
                fg_color: [0, 0, 0],
                bg_color: [255, 255, 255],
                blend_mode: BlendMode::Normal,
                opacity: 1.0,
                preserve_transparency: false,
                pattern_scale_pct: 100.0,
                pattern_offset_x: 0,
                pattern_offset_y: 0,
            },
        );
        assert!(ca_undo.is_some());
        let center_off = (16 * w + 16) as usize * 4;
        assert!(
            scene[center_off] > 230
                && (scene[center_off + 1] as i32 - 120).abs() <= 5
                && (scene[center_off + 2] as i32 - 30).abs() <= 5,
            "content-aware center reconstructed: {:?}",
            &scene[center_off..center_off + 4]
        );
    }

    #[test]
    fn snapshot_compositor_caps_overlap_at_opacity_without_seams() {
        let (w, h) = (40u32, 40u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let params = test_params(0.5, 0.5);

        let (mut sess, _) =
            BrushStrokeSession::begin(1, 1, w, h, &mut buf, None, params, 20.0, 20.0);
        // Stamp repeatedly over the exact same center; alpha must NEVER exceed 50% (~128)
        for _ in 0..8 {
            sess.move_to(&mut buf, None, 20.5, 20.0);
            sess.move_to(&mut buf, None, 19.5, 20.0);
        }
        let undo = sess.finish(&buf).expect("dirty patch");
        let center_a = buf[(20 * w as usize + 20) * 4 + 3];
        assert!(
            (126..=129).contains(&center_a),
            "expected ~128 (50% cap), got {center_a}"
        );

        // Patch Undo round-trip restores empty buffer exactly
        apply_rgba_patch(&mut buf, w, undo.rect, &undo.before);
        assert!(buf.iter().all(|&b| b == 0));
        apply_rgba_patch(&mut buf, w, undo.rect, &undo.after);
        assert_eq!(buf[(20 * w as usize + 20) * 4 + 3], center_a);
    }

    #[test]
    fn selection_clips_brush_strokes_and_magic_wand_flood_fills() {
        let (w, h) = (32u32, 32u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 10,
                y0: 10,
                x1: 20,
                y1: 20,
            },
            SelectionOp::Replace,
        );
        assert!(!sel.contour_edges().is_empty());

        let (mut sess, _) = BrushStrokeSession::begin(
            1,
            1,
            w,
            h,
            &mut buf,
            Some(&sel),
            test_params(1.0, 1.0),
            10.0,
            15.0,
        );
        sess.move_to(&mut buf, Some(&sel), 25.0, 15.0);
        let _ = sess.finish(&buf);

        // Inside selection (15, 15) is painted red; outside selection (8, 15) and (21, 15) stay untouched
        assert_eq!(buf[(15 * w as usize + 15) * 4 + 3], 255);
        assert_eq!(buf[(15 * w as usize + 8) * 4 + 3], 0);
        assert_eq!(buf[(15 * w as usize + 21) * 4 + 3], 0);

        // Magic wand on painted red region selects it cleanly
        let mut wand_sel = SelectionMask::new_empty(w, h);
        wand_sel.apply_magic_wand(&buf, 15, 15, 10, SelectionOp::Replace);
        assert_eq!(wand_sel.alpha_at(15, 15), 1.0);
        assert_eq!(wand_sel.alpha_at(2, 2), 0.0);
    }

    #[test]
    fn alpha_lock_preserves_transparent_pixels() {
        let (w, h) = (20u32, 20u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        // Pre-fill pixel (10,10) with opaque blue
        let idx = (10 * w as usize + 10) * 4;
        buf[idx..idx + 4].copy_from_slice(&[0, 0, 255, 255]);

        let mut params = test_params(1.0, 1.0);
        params.alpha_locked = true;
        let (sess, _) = BrushStrokeSession::begin(1, 1, w, h, &mut buf, None, params, 10.0, 10.0);
        let _ = sess.finish(&buf);

        // Opaque pixel turns red; adjacent transparent pixel (11,10) stays transparent!
        assert_eq!(&buf[idx..idx + 4], &[255, 0, 0, 255]);
        let adj = (10 * w as usize + 11) * 4;
        assert_eq!(buf[adj + 3], 0);
    }

    fn make_test_doc(
        layers: Vec<painter_protocol::LayerItem>,
        active_layer_id: u64,
    ) -> painter_protocol::DocumentTab {
        painter_protocol::DocumentTab {
            id: 1,
            title: "Test".into(),
            file_path: None,
            import_path: None,
            width: 32,
            height: 32,
            dpi: 72,
            unit: painter_protocol::MeasurementUnit::Pixels,
            color_model: painter_protocol::ColorModel::Rgba,
            bit_depth: painter_protocol::BitDepth::UInt8,
            color_profile: painter_protocol::ColorProfile::Srgb,
            background_mode: painter_protocol::BackgroundMode::AsFirstLayer,
            background_rgba: [255, 255, 255, 255],
            zoom_pct: 100,
            dirty: false,
            layers,
            active_layer_id,
            selected_layer_ids: std::collections::BTreeSet::new(),
            guides: Vec::new(),
        }
    }

    #[test]
    fn target_resolver_handles_paint_group_vector_locked_hidden_and_quick_mask() {
        use painter_protocol::{LayerItem, LayerNodeKind};

        let group = LayerItem::new_of_kind(10, LayerNodeKind::Group, "Group", None);
        let paint_in_group = LayerItem::new_of_kind(11, LayerNodeKind::Paint, "Paint 1", Some(10));
        let mut locked_in_group =
            LayerItem::new_of_kind(12, LayerNodeKind::Paint, "Locked", Some(10));
        locked_in_group.locked = true;
        let mut hidden_in_group =
            LayerItem::new_of_kind(13, LayerNodeKind::Paint, "Hidden", Some(10));
        hidden_in_group.visible = false;
        let vector_layer = LayerItem::new_of_kind(14, LayerNodeKind::Vector, "Vec", Some(10));
        let top_paint = LayerItem::new_of_kind(15, LayerNodeKind::Paint, "Top Paint", None);

        let layers = vec![
            group,
            paint_in_group,
            locked_in_group,
            hidden_in_group,
            vector_layer,
            top_paint,
        ];

        // Default options
        assert_eq!(
            default_apply_options(true, false),
            ApplyOptions {
                target: ApplyTarget::ActiveLayer,
                clip_to_selection: true,
            }
        );
        assert_eq!(
            default_apply_options(false, true),
            ApplyOptions {
                target: ApplyTarget::SelectionMask,
                clip_to_selection: false,
            }
        );

        // Active Paint layer
        let doc = make_test_doc(layers.clone(), 11);
        let res = resolve_apply_targets(
            &doc,
            ApplyOptions {
                target: ApplyTarget::ActiveLayer,
                clip_to_selection: true,
            },
            OperationKind::PixelPaint,
            true,
            false,
        )
        .unwrap();
        assert_eq!(res.layer_ids, vec![11]);
        assert!(res.effective_clip);
        assert!(!res.target_selection_mask);

        // Active Group: PixelPaint blocked, PixelFilter resolves visible unlocked Paint descendants
        let doc_group = make_test_doc(layers.clone(), 10);
        assert_eq!(
            resolve_apply_targets(
                &doc_group,
                ApplyOptions {
                    target: ApplyTarget::ActiveLayer,
                    clip_to_selection: false,
                },
                OperationKind::PixelPaint,
                false,
                false,
            ),
            Err(EditBlockReason::GroupNotPaintable)
        );
        let res_gf = resolve_apply_targets(
            &doc_group,
            ApplyOptions {
                target: ApplyTarget::ActiveLayer,
                clip_to_selection: false,
            },
            OperationKind::PixelFilter,
            false,
            false,
        )
        .unwrap();
        assert_eq!(res_gf.layer_ids, vec![11]);
        assert_eq!(res_gf.skipped_locked_or_hidden, 2);
        assert_eq!(res_gf.skipped_non_raster, 1);

        // Vector layer blocked
        let doc_vec = make_test_doc(layers.clone(), 14);
        assert_eq!(
            resolve_apply_targets(
                &doc_vec,
                ApplyOptions {
                    target: ApplyTarget::ActiveLayer,
                    clip_to_selection: false,
                },
                OperationKind::PixelFilter,
                false,
                false,
            ),
            Err(EditBlockReason::NonRasterLayer)
        );

        // Locked & Hidden layers blocked
        let doc_locked = make_test_doc(layers.clone(), 12);
        assert_eq!(
            resolve_apply_targets(
                &doc_locked,
                ApplyOptions {
                    target: ApplyTarget::ActiveLayer,
                    clip_to_selection: false,
                },
                OperationKind::PixelPaint,
                false,
                false,
            ),
            Err(EditBlockReason::LayerLocked)
        );
        let doc_hidden = make_test_doc(layers.clone(), 13);
        assert_eq!(
            resolve_apply_targets(
                &doc_hidden,
                ApplyOptions {
                    target: ApplyTarget::ActiveLayer,
                    clip_to_selection: false,
                },
                OperationKind::PixelPaint,
                false,
                false,
            ),
            Err(EditBlockReason::LayerHidden)
        );

        // Ancestor hidden blocks child Paint layer
        let mut layers_hidden_group = layers.clone();
        layers_hidden_group[0].visible = false;
        let doc_child_hidden = make_test_doc(layers_hidden_group, 11);
        assert_eq!(
            resolve_apply_targets(
                &doc_child_hidden,
                ApplyOptions {
                    target: ApplyTarget::ActiveLayer,
                    clip_to_selection: false,
                },
                OperationKind::PixelPaint,
                false,
                false,
            ),
            Err(EditBlockReason::LayerHidden)
        );

        // AllLayers collects all visible unlocked Paint layers
        let res_all = resolve_apply_targets(
            &doc,
            ApplyOptions {
                target: ApplyTarget::AllLayers,
                clip_to_selection: true,
            },
            OperationKind::PixelFilter,
            true,
            false,
        )
        .unwrap();
        assert_eq!(res_all.layer_ids, vec![11, 15]);
        assert_eq!(res_all.skipped_locked_or_hidden, 2);
        assert_eq!(res_all.skipped_non_raster, 1);

        // Quick Mask: PixelPaint allowed even without existing selection; PixelFilter requires selection
        let res_qm_paint = resolve_apply_targets(
            &doc,
            ApplyOptions {
                target: ApplyTarget::ActiveLayer,
                clip_to_selection: false,
            },
            OperationKind::PixelPaint,
            false,
            true,
        )
        .unwrap();
        assert!(res_qm_paint.target_selection_mask);
        assert!(!res_qm_paint.effective_clip);

        assert_eq!(
            resolve_apply_targets(
                &doc,
                ApplyOptions {
                    target: ApplyTarget::SelectionMask,
                    clip_to_selection: false,
                },
                OperationKind::PixelFilter,
                false,
                true,
            ),
            Err(EditBlockReason::NoActiveSelection)
        );
        let res_qm_filter = resolve_apply_targets(
            &doc,
            ApplyOptions {
                target: ApplyTarget::SelectionMask,
                clip_to_selection: false,
            },
            OperationKind::PixelFilter,
            true,
            true,
        )
        .unwrap();
        assert!(res_qm_filter.target_selection_mask);
    }

    #[test]
    fn history_transaction_push_cap_and_redo_clearing() {
        let mut undo = Vec::new();
        let mut redo = vec![HistoryTransaction {
            doc_id: 1,
            label: "Stale Redo".into(),
            deltas: vec![UndoDelta::SelectionPatch {
                doc_id: 1,
                before: None,
                after: Some(vec![255; 4]),
                width: 2,
                height: 2,
            }],
        }];

        // Empty transaction is ignored and does not clear redo
        push_history_transaction(
            &mut undo,
            &mut redo,
            HistoryTransaction {
                doc_id: 1,
                label: "Empty".into(),
                deltas: Vec::new(),
            },
        );
        assert!(undo.is_empty());
        assert_eq!(redo.len(), 1);

        // Non-empty transactions clear redo and cap at MAX_HISTORY_TRANSACTIONS
        for i in 0..(MAX_HISTORY_TRANSACTIONS + 10) {
            push_history_transaction(
                &mut undo,
                &mut redo,
                HistoryTransaction {
                    doc_id: 1,
                    label: format!("Step {i}"),
                    deltas: vec![UndoDelta::SelectionPatch {
                        doc_id: 1,
                        before: Some(vec![0; 4]),
                        after: Some(vec![255; 4]),
                        width: 2,
                        height: 2,
                    }],
                },
            );
        }
        assert!(redo.is_empty());
        assert_eq!(undo.len(), MAX_HISTORY_TRANSACTIONS);
        assert_eq!(undo.first().unwrap().label, "Step 10");
        assert_eq!(
            undo.last().unwrap().label,
            format!("Step {}", MAX_HISTORY_TRANSACTIONS + 9)
        );
    }

    #[test]
    fn brush_mask_stroke_session_paints_and_erases_selection_with_undo() {
        let mut mask = SelectionMask::new_empty(32, 32);
        let params = test_params(1.0, 1.0);

        let (mut sess, dirty) = BrushMaskStrokeSession::begin(1, &mut mask, params, 12.0, 16.0);
        assert!(dirty.is_some());
        sess.move_to(&mut mask, 20.0, 16.0);
        let delta = sess.finish(&mut mask).expect("selection patch");
        assert!(!mask.is_empty());
        assert!(!mask.contour_edges().is_empty());
        assert_eq!(mask.raw_mask()[16 * 32 + 16], 255);

        match delta {
            UndoDelta::SelectionPatch { before, after, .. } => {
                assert!(before.unwrap().iter().all(|&v| v == 0));
                assert_eq!(after.unwrap()[16 * 32 + 16], 255);
            }
            _ => panic!("expected SelectionPatch"),
        }

        // Erase center back to 0
        let mut erase_params = test_params(1.0, 1.0);
        erase_params.eraser_mode = true;
        let (sess_e, _) = BrushMaskStrokeSession::begin(1, &mut mask, erase_params, 16.0, 16.0);
        let delta_e = sess_e.finish(&mut mask).expect("erase patch");
        assert_eq!(mask.raw_mask()[16 * 32 + 16], 0);
        assert!(matches!(delta_e, UndoDelta::SelectionPatch { .. }));
    }

    #[test]
    fn all_eleven_filters_and_adjustments_on_rgba8_and_mask() {
        let (w, h) = (16u32, 16u32);
        let full = PixelRect {
            x0: 0,
            y0: 0,
            x1: w,
            y1: h,
        };
        // Gradient RGBA image (low-contrast 60..190) + opaque alpha
        let mut src = vec![0u8; (w * h * 4) as usize];
        let mut src_mask = vec![0u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                let r = 60 + (x as u8) * 8;
                let g = 80 + (y as u8) * 6;
                let b = 100 + ((x + y) as u8) * 3;
                src[idx * 4..idx * 4 + 4].copy_from_slice(&[r, g, b, 255]);
                src_mask[idx] = if x < 8 { 60 } else { 200 };
            }
        }
        let mut dst = vec![0u8; src.len()];
        let mut dst_mask = vec![0u8; src_mask.len()];

        // 1. AutoContrastFilter
        AutoContrastFilter.apply_rgba(&src, &mut dst, w, h, full);
        assert_ne!(dst, src);
        AutoContrastFilter.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        assert_eq!(dst_mask[0], 0);
        assert_eq!(dst_mask[15], 255);

        // 2. AutoLevelsFilter
        AutoLevelsFilter.apply_rgba(&src, &mut dst, w, h, full);
        assert_eq!(dst[0], 0);
        AutoLevelsFilter.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        assert_eq!(dst_mask[0], 0);
        assert_eq!(dst_mask[15], 255);

        // 3. AutoColorFilter
        AutoColorFilter.apply_rgba(&src, &mut dst, w, h, full);
        assert_ne!(dst, src);
        assert!(!AutoColorFilter.supports_mask());

        // 4. BrightnessContrastFilter
        let bc = BrightnessContrastFilter {
            brightness: 25.0,
            contrast: 20.0,
        };
        bc.apply_rgba(&src, &mut dst, w, h, full);
        assert!(dst[0] > src[0]);
        bc.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        assert!(dst_mask[0] > src_mask[0]);

        // 5. HslFilter
        let hsl = HslFilter {
            hue_deg: 120.0,
            saturation: 30.0,
            lightness: 10.0,
        };
        hsl.apply_rgba(&src, &mut dst, w, h, full);
        assert_ne!(dst, src);
        assert_eq!(dst[3], 255);

        // 6. LevelsFilter
        let lv = LevelsFilter {
            channel: ChannelTarget::Rgb,
            in_black: 50,
            gamma: 1.5,
            in_white: 200,
            out_black: 0,
            out_white: 255,
        };
        lv.apply_rgba(&src, &mut dst, w, h, full);
        assert_ne!(dst, src);
        lv.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        assert_eq!(dst_mask[15], 255);

        // 7. CurvesFilter
        let cv = CurvesFilter {
            channel: ChannelTarget::Rgb,
            points: vec![(0.0, 0.0), (0.5, 0.75), (1.0, 1.0)],
        };
        let lut = cv.build_lut();
        assert_eq!(lut[0], 0);
        assert_eq!(lut[255], 255);
        assert!(lut[128] > 180);
        cv.apply_rgba(&src, &mut dst, w, h, full);
        assert!(dst[0] > src[0]);
        cv.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        assert!(dst_mask[0] > src_mask[0]);

        // 8. InvertFilter
        InvertFilter.apply_rgba(&src, &mut dst, w, h, full);
        assert_eq!(dst[0], 255 - src[0]);
        assert_eq!(dst[3], 255);
        InvertFilter.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        assert_eq!(dst_mask[0], 255 - src_mask[0]);

        // 9. DesaturateFilter
        DesaturateFilter.apply_rgba(&src, &mut dst, w, h, full);
        assert_eq!(dst[0], dst[1]);
        assert_eq!(dst[1], dst[2]);
        assert_eq!(dst[3], 255);

        // 10. GaussianBlurFilter
        let blur = GaussianBlurFilter {
            radius_x: 2.0,
            radius_y: 2.0,
        };
        blur.apply_rgba(&src, &mut dst, w, h, full);
        assert_ne!(dst, src);
        blur.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        // Step edge at x=7..8 becomes feathered
        assert!(dst_mask[7] > 60 && dst_mask[7] < 200);

        // 11. SharpenFilter
        let sharp = SharpenFilter {
            amount: 1.5,
            radius: 1.5,
            threshold: 0,
        };
        sharp.apply_rgba(&src, &mut dst, w, h, full);
        assert_eq!(dst[3], 255);
        sharp.apply_mask(&src_mask, &mut dst_mask, w, h, full);
        // Step edge overshoots: dark side darker, bright side brighter
        assert!(dst_mask[7] < 60);
        assert!(dst_mask[8] > 200);
    }

    #[test]
    fn filter_preview_session_preview_restore_and_commit() {
        use std::collections::HashMap;

        let (w, h) = (16u32, 16u32);
        let full = PixelRect {
            x0: 0,
            y0: 0,
            x1: w,
            y1: h,
        };
        let mut layers = HashMap::new();
        let orig = vec![100u8; (w * h * 4) as usize];
        layers.insert(1u64, orig.clone());

        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 4,
                y0: 4,
                x1: 12,
                y1: 12,
            },
            SelectionOp::Replace,
        );

        let session =
            FilterPreviewSession::begin_layers(1, w, h, full, true, &[(1, false)], &layers);
        let dirty = session.apply_preview(&InvertFilter, &mut layers, Some(&mut sel));
        assert_eq!(dirty.len(), 1);
        // Inside selection inverted (100 -> 155), outside stays 100
        assert_eq!(layers[&1][(6 * w as usize + 6) * 4], 155);
        assert_eq!(layers[&1][0], 100);

        // Restore resets everything
        session.restore_all(&mut layers, Some(&mut sel));
        assert_eq!(layers[&1], orig);

        // Re-apply and commit produces HistoryTransaction
        session.apply_preview(&InvertFilter, &mut layers, Some(&mut sel));
        let tx = session.commit_transaction("Invert", &layers, Some(&sel));
        assert!(!tx.is_empty());
        assert_eq!(tx.deltas.len(), 1);

        // Selection mask preview session
        let sel_before = sel.raw_mask().to_vec();
        let sel_session = FilterPreviewSession::begin_selection(1, w, h, full, &sel);
        sel_session.apply_preview(&InvertFilter, &mut layers, Some(&mut sel));
        assert_eq!(sel.raw_mask()[0], 255);
        let sel_tx = sel_session.commit_transaction("Invert Mask", &layers, Some(&sel));
        assert_eq!(sel_tx.deltas.len(), 1);
        sel_session.restore_all(&mut layers, Some(&mut sel));
        assert_eq!(sel.raw_mask(), sel_before.as_slice());
    }

    #[test]
    fn resample_all_five_filters_and_premultiplied_alpha_no_dark_fringe() {
        use painter_protocol::ResampleFilter;

        // 8x4 test pattern: left half opaque pure red [255, 0, 0, 255], right half transparent [0, 0, 0, 0]
        let (sw, sh) = (8u32, 4u32);
        let mut src = vec![0u8; (sw * sh * 4) as usize];
        let mut src_mask = vec![0u8; (sw * sh) as usize];
        for y in 0..sh {
            for x in 0..sw {
                let idx = (y * sw + x) as usize;
                if x < 4 {
                    src[idx * 4..idx * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
                    src_mask[idx] = 255;
                }
            }
        }

        for filter in ResampleFilter::ALL {
            assert!(!filter.label().is_empty());

            // Upscale 8x4 -> 16x8
            let up = resample_rgba(&src, sw, sh, 16, 8, filter);
            assert_eq!(up.len(), 16 * 8 * 4);
            // Every pixel with alpha > 0 MUST have pure red (R >= 250, G == 0, B == 0) — zero dark fringe!
            for px in up.as_chunks::<4>().0 {
                if px[3] > 0 {
                    assert!(
                        px[0] >= 250 && px[1] == 0 && px[2] == 0,
                        "dark halo detected with {filter:?}: {px:?}"
                    );
                }
            }

            // Downscale 8x4 -> 4x2 (widened support)
            let down = resample_rgba(&src, sw, sh, 4, 2, filter);
            assert_eq!(down.len(), 4 * 2 * 4);
            // Leftmost pixel opaque red, rightmost transparent, zero dark fringe everywhere
            assert_eq!(&down[0..3], &[255, 0, 0]);
            assert!(
                down[3] >= 250,
                "expected opaque leftmost pixel with {filter:?}, got {}",
                down[3]
            );
            assert!(
                down[3 * 4 + 3] <= 5,
                "expected transparent rightmost pixel with {filter:?}, got {}",
                down[3 * 4 + 3]
            );
            for px in down.as_chunks::<4>().0 {
                if px[3] > 0 {
                    assert!(
                        px[0] >= 250 && px[1] == 0 && px[2] == 0,
                        "downscale dark halo with {filter:?}: {px:?}"
                    );
                }
            }

            // Mask resampling
            let up_m = resample_mask(&src_mask, sw, sh, 16, 8, filter);
            assert_eq!(up_m.len(), 16 * 8);
            assert_eq!(up_m[0], 255);
            assert_eq!(up_m[15], 0);
        }
    }

    #[test]
    fn resize_image_canvas_and_crop_primitives() {
        use painter_protocol::ResampleFilter;

        // 4x2 solid blue image
        let mut src = vec![0u8; 4 * 2 * 4];
        for px in src.as_chunks_mut::<4>().0 {
            *px = [0, 128, 255, 255];
        }
        let src_mask = vec![255u8; 4 * 2];

        // Exact resize 4x2 -> 8x8
        let exact = resize_image_rgba(&src, 4, 2, 8, 8, ResampleFilter::Bilinear, None);
        assert_eq!(exact.len(), 8 * 8 * 4);
        assert_eq!(&exact[0..4], &[0, 128, 255, 255]);

        // Pad-fit resize 4x2 (2:1) into 8x8 -> fits 8x4 centered at y=2..6, top/bottom padded white
        let pad = resize_image_rgba(
            &src,
            4,
            2,
            8,
            8,
            ResampleFilter::Bilinear,
            Some([255, 255, 255, 255]),
        );
        assert_eq!(&pad[0..4], &[255, 255, 255, 255]); // top margin
        assert_eq!(
            &pad[(4 * 8 + 4) * 4..(4 * 8 + 4) * 4 + 4],
            &[0, 128, 255, 255]
        ); // center
        assert_eq!(&pad[(7 * 8) * 4..(7 * 8) * 4 + 4], &[255, 255, 255, 255]); // bottom margin

        let pad_m = resize_image_mask(&src_mask, 4, 2, 8, 8, ResampleFilter::Bilinear, true);
        assert_eq!(pad_m[0], 0);
        assert_eq!(pad_m[4 * 8 + 4], 255);

        // Canvas anchor offsets (0.0, 0.5, 1.0)
        assert_eq!(canvas_anchor_offset(4, 2, 8, 6, 0.0, 0.0), (0, 0));
        assert_eq!(canvas_anchor_offset(4, 2, 8, 6, 0.5, 0.5), (2, 2));
        assert_eq!(canvas_anchor_offset(4, 2, 8, 6, 1.0, 1.0), (4, 4));
        // Cropping anchor offset
        assert_eq!(canvas_anchor_offset(8, 6, 4, 2, 0.5, 0.5), (-2, -2));

        // Expand canvas with center anchor
        let (ox, oy) = canvas_anchor_offset(4, 2, 8, 6, 0.5, 0.5);
        let expanded = resize_canvas_rgba(&src, 4, 2, 8, 6, ox, oy, [10, 20, 30, 255]);
        assert_eq!(&expanded[0..4], &[10, 20, 30, 255]);
        assert_eq!(
            &expanded[(2 * 8 + 2) * 4..(2 * 8 + 2) * 4 + 4],
            &[0, 128, 255, 255]
        );

        // Crop canvas back to original 4x2
        let (cw, ch, cropped) = crop_rgba(
            &expanded,
            8,
            6,
            PixelRect {
                x0: 2,
                y0: 2,
                x1: 6,
                y1: 4,
            },
        );
        assert_eq!((cw, ch), (4, 2));
        assert_eq!(cropped, src);

        // Crop mask with degenerate rect safely clamps to 1x1
        let exp_m = resize_canvas_mask(&src_mask, 4, 2, 8, 6, ox, oy);
        let (cmw, cmh, cm) = crop_mask(
            &exp_m,
            8,
            6,
            PixelRect {
                x0: 2,
                y0: 2,
                x1: 2,
                y1: 2,
            },
        );
        assert_eq!((cmw, cmh), (1, 1));
        assert_eq!(cm, vec![255]);
    }

    #[test]
    fn quick_transform_lossless_group_identities() {
        let (w, h) = (5u32, 3u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let mut mask = vec![0u8; (w * h) as usize];
        for i in 0..(w * h) as usize {
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[i as u8, (i * 3) as u8, (i * 7) as u8, 255]);
            mask[i] = (i * 15) as u8;
        }

        // 4x Rotate90Cw == identity
        let (mut cw, mut ch, mut cur) = (w, h, rgba.clone());
        let (mut mw, mut mh, mut cur_m) = (w, h, mask.clone());
        for _ in 0..4 {
            let (nw, nh, next) = quick_transform_rgba(&cur, cw, ch, QuickTransformKind::Rotate90Cw);
            cw = nw;
            ch = nh;
            cur = next;
            let (nmw, nmh, next_m) =
                quick_transform_mask(&cur_m, mw, mh, QuickTransformKind::Rotate90Cw);
            mw = nmw;
            mh = nmh;
            cur_m = next_m;
        }
        assert_eq!((cw, ch), (w, h));
        assert_eq!(cur, rgba);
        assert_eq!((mw, mh), (w, h));
        assert_eq!(cur_m, mask);

        // Rotate90Cw followed by Rotate90Ccw == identity
        let (rw, rh, r90) = quick_transform_rgba(&rgba, w, h, QuickTransformKind::Rotate90Cw);
        assert_eq!((rw, rh), (h, w));
        let (bw, bh, back) = quick_transform_rgba(&r90, rw, rh, QuickTransformKind::Rotate90Ccw);
        assert_eq!((bw, bh), (w, h));
        assert_eq!(back, rgba);

        // 2x FlipHorizontal == identity, 2x FlipVertical == identity, 2x Rotate180 == identity
        for kind in [
            QuickTransformKind::FlipHorizontal,
            QuickTransformKind::FlipVertical,
            QuickTransformKind::Rotate180,
        ] {
            let (w1, h1, once) = quick_transform_rgba(&rgba, w, h, kind);
            let (w2, h2, twice) = quick_transform_rgba(&once, w1, h1, kind);
            assert_eq!((w2, h2), (w, h));
            assert_eq!(twice, rgba);
        }
    }

    #[test]
    fn floating_transform_session_translate_scale_rotate_selection_and_undo() {
        use painter_protocol::ResampleFilter;
        use std::f32::consts::FRAC_PI_2;

        let (w, h) = (32u32, 32u32);
        let mut layer = vec![0u8; (w * h * 4) as usize];
        // Draw a 4x4 colored block at (4..8, 4..8) with distinct TL pixel (4,4) = red, rest = green
        for y in 4..8u32 {
            for x in 4..8u32 {
                let off = (y as usize * w as usize + x as usize) * 4;
                if x == 4 && y == 4 {
                    layer[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
                } else {
                    layer[off..off + 4].copy_from_slice(&[0, 200, 0, 255]);
                }
            }
        }
        // Also draw an unselected pixel at (20, 20) = blue
        let blue_off = (20 * w as usize + 20) * 4;
        layer[blue_off..blue_off + 4].copy_from_slice(&[0, 0, 255, 255]);
        let orig_layer = layer.clone();

        // Select only the 4x4 block at (4..8, 4..8)
        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 4,
                y0: 4,
                x1: 8,
                y1: 8,
            },
            SelectionOp::Replace,
        );
        let orig_sel = sel.raw_mask().to_vec();

        let mut session =
            FloatingTransformSession::begin(1, 2, w, h, &layer, Some(&sel)).expect("session");
        session.filter = ResampleFilter::Nearest;

        // 1. Translate +8 in X, +4 in Y -> block moves to (12..16, 8..12)
        session.transform.center_x += 8.0;
        session.transform.center_y += 4.0;
        let dirty = session.render_preview(&mut layer, Some(&mut sel));
        assert!(dirty.x0 <= 4 && dirty.x1 >= 16);
        // Old position cleared, new position has red at (12, 8), unselected blue untouched
        assert_eq!(layer[(4 * w as usize + 4) * 4 + 3], 0);
        assert_eq!(
            &layer[(8 * w as usize + 12) * 4..(8 * w as usize + 12) * 4 + 4],
            &[255, 0, 0, 255]
        );
        assert_eq!(&layer[blue_off..blue_off + 4], &[0, 0, 255, 255]);
        assert_eq!(
            sel.bounds(),
            Some(PixelRect {
                x0: 12,
                y0: 8,
                x1: 16,
                y1: 12
            })
        );

        // 2. Scale 2x around center (14, 10) -> occupies (10..18, 6..14)
        session.transform.scale_x = 2.0;
        session.transform.scale_y = 2.0;
        session.render_preview(&mut layer, Some(&mut sel));
        assert_eq!(
            sel.bounds(),
            Some(PixelRect {
                x0: 10,
                y0: 6,
                x1: 18,
                y1: 14
            })
        );

        // 3. Reset scale, rotate 90° CW around center (14, 10) -> TL red moves to TR (15, 8)
        session.transform.scale_x = 1.0;
        session.transform.scale_y = 1.0;
        session.transform.angle_rad = FRAC_PI_2;
        session.render_preview(&mut layer, Some(&mut sel));
        assert_eq!(
            &layer[(8 * w as usize + 15) * 4..(8 * w as usize + 15) * 4 + 4],
            &[255, 0, 0, 255]
        );

        // 4. Commit transaction & verify undo/redo round-trip
        let tx = session.commit_transaction("Free Transform", &layer, Some(&sel));
        assert_eq!(tx.deltas.len(), 2); // PixelPatch + SelectionPatch
        let committed_layer = layer.clone();
        let committed_sel = sel.raw_mask().to_vec();

        // Undo using deltas
        for delta in &tx.deltas {
            match delta {
                UndoDelta::PixelPatch(p) => apply_rgba_patch(&mut layer, w, p.rect, &p.before),
                UndoDelta::SelectionPatch { before, .. } => {
                    sel.raw_mask_mut().copy_from_slice(before.as_ref().unwrap());
                    sel.rebuild_cache();
                }
                UndoDelta::DocumentGeometry { .. } => {}
                UndoDelta::VectorLayerPatch { .. }
                | UndoDelta::AddedLayerSubtree { .. }
                | UndoDelta::LayerStack { .. }
                | UndoDelta::RasterizedLayer { .. }
                | UndoDelta::LayerMaskEffect { .. }
                | UndoDelta::LayerStyle { .. }
                | UndoDelta::LayerOffset { .. }
                | UndoDelta::LayerSurfaceSnapshot { .. } => {}
            }
        }
        assert_eq!(layer, orig_layer);
        assert_eq!(sel.raw_mask(), orig_sel.as_slice());

        // Redo using deltas
        for delta in &tx.deltas {
            match delta {
                UndoDelta::PixelPatch(p) => apply_rgba_patch(&mut layer, w, p.rect, &p.after),
                UndoDelta::SelectionPatch { after, .. } => {
                    sel.raw_mask_mut().copy_from_slice(after.as_ref().unwrap());
                    sel.rebuild_cache();
                }
                UndoDelta::DocumentGeometry { .. } => {}
                UndoDelta::VectorLayerPatch { .. }
                | UndoDelta::AddedLayerSubtree { .. }
                | UndoDelta::LayerStack { .. }
                | UndoDelta::RasterizedLayer { .. }
                | UndoDelta::LayerMaskEffect { .. }
                | UndoDelta::LayerStyle { .. }
                | UndoDelta::LayerOffset { .. }
                | UndoDelta::LayerSurfaceSnapshot { .. } => {}
            }
        }
        assert_eq!(layer, committed_layer);
        assert_eq!(sel.raw_mask(), committed_sel.as_slice());

        // Restore resets back to exact original
        session.restore(&mut layer, Some(&mut sel));
        assert_eq!(layer, orig_layer);
        assert_eq!(sel.raw_mask(), orig_sel.as_slice());

        // Quick transform in place on active selection flips TL red (4,4) -> TR red (7,4)
        let qtx = apply_quick_transform_to_layer(
            1,
            2,
            w,
            h,
            &mut layer,
            Some(&mut sel),
            QuickTransformKind::FlipHorizontal,
        )
        .expect("quick transform tx");
        assert!(!qtx.is_empty());
        assert_eq!(
            &layer[(4 * w as usize + 7) * 4..(4 * w as usize + 7) * 4 + 4],
            &[255, 0, 0, 255]
        );
        assert_eq!(&layer[blue_off..blue_off + 4], &[0, 0, 255, 255]);
    }

    #[test]
    fn selection_ellipse_and_polygon_ex_anti_aliasing() {
        let (w, h) = (32u32, 32u32);
        let rect = PixelRect {
            x0: 6,
            y0: 6,
            x1: 26,
            y1: 26,
        };

        // Hard ellipse: strictly {0, 255}, center inside, bounding corners outside
        let mut hard_ell = SelectionMask::new_empty(w, h);
        hard_ell.apply_ellipse(rect, false, SelectionOp::Replace);
        assert_eq!(hard_ell.raw_mask()[16 * w as usize + 16], 255);
        assert_eq!(hard_ell.raw_mask()[6 * w as usize + 6], 0);
        assert!(hard_ell.raw_mask().iter().all(|&v| v == 0 || v == 255));
        assert!(!hard_ell.contour_edges().is_empty());

        // Anti-aliased ellipse: smooth 1..=254 values on perimeter
        let mut aa_ell = SelectionMask::new_empty(w, h);
        aa_ell.apply_ellipse(rect, true, SelectionOp::Replace);
        assert_eq!(aa_ell.raw_mask()[16 * w as usize + 16], 255);
        assert_eq!(aa_ell.raw_mask()[6 * w as usize + 6], 0);
        assert!(
            aa_ell.raw_mask().iter().any(|&v| v > 0 && v < 255),
            "expected anti-aliased edge pixels on ellipse"
        );

        // Subtract smaller inner ellipse creates a ring
        aa_ell.apply_ellipse(
            PixelRect {
                x0: 12,
                y0: 12,
                x1: 20,
                y1: 20,
            },
            false,
            SelectionOp::Subtract,
        );
        assert_eq!(aa_ell.raw_mask()[16 * w as usize + 16], 0);
        assert_eq!(aa_ell.raw_mask()[8 * w as usize + 16], 255);

        // Polygon (diagonal triangle): non-AA vs 4x4 AA
        let tri = [(4.0, 26.0), (16.0, 4.0), (28.0, 26.0)];
        let mut poly_hard = SelectionMask::new_empty(w, h);
        poly_hard.apply_polygon_ex(&tri, false, SelectionOp::Replace);
        assert_eq!(poly_hard.raw_mask()[20 * w as usize + 16], 255);
        assert_eq!(poly_hard.raw_mask()[2 * w as usize + 2], 0);
        assert!(poly_hard.raw_mask().iter().all(|&v| v == 0 || v == 255));

        let mut poly_aa = SelectionMask::new_empty(w, h);
        poly_aa.apply_polygon_ex(&tri, true, SelectionOp::Replace);
        assert_eq!(poly_aa.raw_mask()[20 * w as usize + 16], 255);
        assert_eq!(poly_aa.raw_mask()[2 * w as usize + 2], 0);
        assert!(
            poly_aa.raw_mask().iter().any(|&v| v > 0 && v < 255),
            "expected 4x4 anti-aliased edge pixels on diagonal triangle"
        );
    }

    #[test]
    fn selection_magic_wand_ex_contiguous_global_aa_and_layer_alpha() {
        let (w, h) = (32u32, 16u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // Fill background opaque blue
        for px in rgba.as_chunks_mut::<4>().0 {
            *px = [0, 0, 200, 255];
        }
        // Two separated red islands: x=2..10, y=4..12 and x=20..28, y=4..12
        for y in 4..12usize {
            for x in (2..10usize).chain(20..28usize) {
                let off = (y * w as usize + x) * 4;
                rgba[off..off + 4].copy_from_slice(&[240, 20, 20, 255]);
            }
        }

        // Contiguous = true: selects only left island
        let mut sel_c = SelectionMask::new_empty(w, h);
        sel_c.apply_magic_wand_ex(&rgba, 5, 7, 10, true, false, SelectionOp::Replace);
        assert_eq!(sel_c.raw_mask()[7 * w as usize + 5], 255);
        assert_eq!(sel_c.raw_mask()[7 * w as usize + 24], 0);
        assert_eq!(sel_c.raw_mask()[0], 0);

        // Contiguous = false: selects BOTH islands globally
        let mut sel_g = SelectionMask::new_empty(w, h);
        sel_g.apply_magic_wand_ex(&rgba, 5, 7, 10, false, false, SelectionOp::Replace);
        assert_eq!(sel_g.raw_mask()[7 * w as usize + 5], 255);
        assert_eq!(sel_g.raw_mask()[7 * w as usize + 24], 255);
        assert_eq!(sel_g.raw_mask()[0], 0);

        // Anti-alias = true: interior stays 255, boundary gets smooth 1..254 transition
        let mut sel_aa = SelectionMask::new_empty(w, h);
        sel_aa.apply_magic_wand_ex(&rgba, 5, 7, 10, true, true, SelectionOp::Replace);
        assert_eq!(sel_aa.raw_mask()[7 * w as usize + 5], 255);
        assert_eq!(sel_aa.raw_mask()[0], 0);
        assert!(
            sel_aa.raw_mask().iter().any(|&v| v > 0 && v < 255),
            "expected softened boundary pixels when magic wand anti_alias is true"
        );
        assert!(!sel_aa.contour_edges().is_empty());

        // apply_layer_alpha copies exact alpha channel (Ctrl+Click layer thumbnail)
        let mut alpha_layer = vec![0u8; (w * h * 4) as usize];
        alpha_layer[(3 * w as usize + 4) * 4..((3 * w as usize + 4) * 4 + 4)]
            .copy_from_slice(&[255, 128, 0, 180]);
        alpha_layer[(8 * w as usize + 12) * 4..((8 * w as usize + 12) * 4 + 4)]
            .copy_from_slice(&[0, 255, 0, 255]);
        let mut sel_alpha = SelectionMask::new_empty(w, h);
        sel_alpha.apply_layer_alpha(&alpha_layer, SelectionOp::Replace);
        assert_eq!(sel_alpha.raw_mask()[3 * w as usize + 4], 180);
        assert_eq!(sel_alpha.raw_mask()[8 * w as usize + 12], 255);
        assert_eq!(sel_alpha.raw_mask()[0], 0);
    }

    #[test]
    fn selection_modify_feather_expand_contract_border_and_smooth() {
        let (w, h) = (48u32, 48u32);
        let rect = PixelRect {
            x0: 14,
            y0: 14,
            x1: 34,
            y1: 34,
        };

        // 1. Feather: blurs hard edges into smooth gradient, preserves center
        let mut sel_f = SelectionMask::new_empty(w, h);
        sel_f.apply_rect(rect, SelectionOp::Replace);
        sel_f.feather(2.5);
        assert_eq!(sel_f.raw_mask()[24 * w as usize + 24], 255);
        assert!(sel_f.raw_mask()[14 * w as usize + 24] > 0);
        assert!(sel_f.raw_mask()[14 * w as usize + 24] < 255);
        assert!(sel_f.raw_mask()[12 * w as usize + 24] > 0);

        // 2. Expand (exact disk, r=3): bounds grow by 3 in each direction, corners rounded
        let mut sel_e = SelectionMask::new_empty(w, h);
        sel_e.apply_rect(rect, SelectionOp::Replace);
        sel_e.expand(3);
        assert_eq!(
            sel_e.bounds(),
            Some(PixelRect {
                x0: 11,
                y0: 11,
                x1: 37,
                y1: 37,
            })
        );
        // Far diagonal corner of expanded bbox (11, 11) is outside Euclidean radius 3 from (14, 14)
        assert_eq!(sel_e.raw_mask()[11 * w as usize + 11], 0);
        assert_eq!(sel_e.raw_mask()[11 * w as usize + 24], 255);

        // 3. Contract (exact disk, r=3): bounds shrink by 3 in each direction
        let mut sel_c = SelectionMask::new_empty(w, h);
        sel_c.apply_rect(rect, SelectionOp::Replace);
        sel_c.contract(3);
        assert_eq!(
            sel_c.bounds(),
            Some(PixelRect {
                x0: 17,
                y0: 17,
                x1: 31,
                y1: 31,
            })
        );

        // Contract on select_all erodes cleanly from canvas edges (out-of-bounds treated as 0)
        let mut sel_all = SelectionMask::new_empty(w, h);
        sel_all.select_all();
        sel_all.contract(2);
        assert_eq!(
            sel_all.bounds(),
            Some(PixelRect {
                x0: 2,
                y0: 2,
                x1: w - 2,
                y1: h - 2,
            })
        );

        // Large-radius expand & contract (separable octagon path, r=18)
        let mut sel_big = SelectionMask::new_empty(64, 64);
        sel_big.apply_rect(
            PixelRect {
                x0: 28,
                y0: 28,
                x1: 36,
                y1: 36,
            },
            SelectionOp::Replace,
        );
        sel_big.expand(18);
        let b_big = sel_big.bounds().expect("expanded bounds");
        assert_eq!(b_big.x0, 10);
        assert_eq!(b_big.x1, 54);
        assert_eq!(sel_big.raw_mask()[10 * 64 + 10], 0); // octagonal corner cut
        assert_eq!(sel_big.raw_mask()[32 * 64 + 10], 255);
        sel_big.contract(18);
        assert_eq!(sel_big.raw_mask()[32 * 64 + 32], 255);
        assert_eq!(sel_big.raw_mask()[10 * 64 + 32], 0);

        // 4. Border (width=4 -> expand(2) - contract(2)): hollow ring
        let mut sel_b = SelectionMask::new_empty(w, h);
        sel_b.apply_rect(rect, SelectionOp::Replace);
        sel_b.border(4);
        assert_eq!(sel_b.raw_mask()[24 * w as usize + 24], 0); // hollow center
        assert_eq!(sel_b.raw_mask()[14 * w as usize + 24], 255); // border band
        assert_eq!(sel_b.raw_mask()[13 * w as usize + 24], 255);
        assert_eq!(sel_b.raw_mask()[15 * w as usize + 24], 255);
        assert_eq!(sel_b.raw_mask()[11 * w as usize + 24], 0); // outside border

        // 5. Smooth: rounds sharp square corner (14, 14) while keeping center 255
        let mut sel_s = SelectionMask::new_empty(w, h);
        sel_s.apply_rect(rect, SelectionOp::Replace);
        sel_s.smooth(3);
        assert_eq!(sel_s.raw_mask()[24 * w as usize + 24], 255);
        assert_eq!(sel_s.raw_mask()[2 * w as usize + 2], 0);
        assert!(
            sel_s.raw_mask()[14 * w as usize + 14] < 128,
            "expected sharp corner (14,14) to be rounded off by smooth(3), got {}",
            sel_s.raw_mask()[14 * w as usize + 14]
        );
    }

    #[test]
    fn flood_fill_contiguous_non_contiguous_grow_px_and_sample_all_layers() {
        let (w, h) = (32u32, 32u32);
        let px_off = |x: u32, y: u32| -> usize { ((y * w + x) as usize) * 4 };

        // Canvas divided vertically by a 2px black wall at x=15..17 on white background
        let mut base = vec![255u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 15..17 {
                base[px_off(x, y)..px_off(x, y) + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }

        // 1. Contiguous fill on left half leaves right half untouched + undo round-trip
        let mut dst = base.clone();
        let undo = flood_fill_rgba(
            1,
            1,
            &base,
            &mut dst,
            w,
            h,
            4,
            4,
            None,
            FillParams {
                color: [220, 40, 40],
                opacity: 1.0,
                tolerance: 10,
                contiguous: true,
                grow_px: 0,
                blend_mode: BlendMode::Normal,
                alpha_locked: false,
            },
        )
        .expect("contiguous fill patch");
        assert_eq!(&dst[px_off(4, 4)..px_off(4, 4) + 4], &[220, 40, 40, 255]);
        assert_eq!(&dst[px_off(15, 4)..px_off(15, 4) + 4], &[0, 0, 0, 255]);
        assert_eq!(
            &dst[px_off(24, 4)..px_off(24, 4) + 4],
            &[255, 255, 255, 255]
        );
        apply_rgba_patch(&mut dst, w, undo.rect, &undo.before);
        assert_eq!(dst, base);

        // 2. Non-contiguous fill colors both sides of the wall while preserving the wall
        let mut dst_nc = base.clone();
        let _ = flood_fill_rgba(
            1,
            1,
            &base,
            &mut dst_nc,
            w,
            h,
            4,
            4,
            None,
            FillParams {
                color: [30, 180, 90],
                opacity: 1.0,
                tolerance: 10,
                contiguous: false,
                grow_px: 0,
                blend_mode: BlendMode::Normal,
                alpha_locked: false,
            },
        )
        .expect("non-contiguous fill patch");
        assert_eq!(&dst_nc[px_off(4, 4)..px_off(4, 4) + 4], &[30, 180, 90, 255]);
        assert_eq!(
            &dst_nc[px_off(24, 4)..px_off(24, 4) + 4],
            &[30, 180, 90, 255]
        );
        assert_eq!(&dst_nc[px_off(15, 4)..px_off(15, 4) + 4], &[0, 0, 0, 255]);

        // 3. grow_px=1 expands under the black wall edge at x=15 (and sample_all_layers into empty paint layer)
        let mut paint_layer = vec![0u8; (w * h * 4) as usize];
        let _ = flood_fill_rgba(
            1,
            2,
            &base,
            &mut paint_layer,
            w,
            h,
            4,
            4,
            None,
            FillParams {
                color: [60, 100, 240],
                opacity: 1.0,
                tolerance: 10,
                contiguous: true,
                grow_px: 1,
                blend_mode: BlendMode::Normal,
                alpha_locked: false,
            },
        )
        .expect("sample_all_layers + grow_px fill");
        assert_eq!(
            &paint_layer[px_off(4, 4)..px_off(4, 4) + 4],
            &[60, 100, 240, 255]
        );
        // x=15 is 1px into the wall -> filled because grow_px=1
        assert_eq!(
            &paint_layer[px_off(15, 4)..px_off(15, 4) + 4],
            &[60, 100, 240, 255]
        );
        // x=16 is 2px from left region -> stays transparent
        assert_eq!(paint_layer[px_off(16, 4) + 3], 0);
        // Right half stays transparent
        assert_eq!(paint_layer[px_off(24, 4) + 3], 0);
    }

    #[test]
    fn sample_color_average_handles_1x1_3x3_5x5_and_edges() {
        let (w, h) = (5u32, 5u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) as usize) * 4;
                rgba[off..off + 4].copy_from_slice(&[(x * 50) as u8, (y * 50) as u8, 120, 255]);
            }
        }
        // 1x1 exact center (2, 2) -> [100, 100, 120]
        assert_eq!(sample_color_average(&rgba, w, h, 2, 2, 0), [100, 100, 120]);
        // 3x3 symmetric around (2, 2) -> average is still [100, 100, 120]
        assert_eq!(sample_color_average(&rgba, w, h, 2, 2, 1), [100, 100, 120]);
        // 5x5 full image around (2, 2) -> average is [100, 100, 120]
        assert_eq!(sample_color_average(&rgba, w, h, 2, 2, 2), [100, 100, 120]);
        // Corner (0, 0) with radius 1 averages 2x2: x in {0,50} avg 25, y in {0,50} avg 25
        assert_eq!(sample_color_average(&rgba, w, h, 0, 0, 1), [25, 25, 120]);
    }

    #[test]
    fn gradient_all_kinds_repeats_dither_and_quick_mask() {
        use painter_protocol::{GradientKind, GradientParams, GradientRepeat, GradientStop};

        let stops = vec![
            GradientStop {
                pos: 0.0,
                color: [0, 0, 0],
                alpha: 1.0,
            },
            GradientStop {
                pos: 1.0,
                color: [255, 255, 255],
                alpha: 1.0,
            },
        ];

        // Repeat modes + reverse
        assert!(
            (sample_gradient_ramp(&stops, 1.4, GradientRepeat::None, false)[0] - 1.0).abs() < 1e-4
        );
        assert!(
            (sample_gradient_ramp(&stops, 1.4, GradientRepeat::Forwards, false)[0] - 0.4).abs()
                < 1e-4
        );
        assert!(
            (sample_gradient_ramp(&stops, 1.4, GradientRepeat::Alternating, false)[0] - 0.6).abs()
                < 1e-4
        );
        assert!(
            (sample_gradient_ramp(&stops, 0.25, GradientRepeat::None, true)[0] - 0.75).abs() < 1e-4
        );

        // Verify all 6 GradientKinds evaluate cleanly and produce distinct expected geometry
        let start = [16.0, 16.0];
        let end = [32.0, 16.0];
        assert!((eval_gradient_t(24.0, 16.0, start, end, GradientKind::Linear) - 0.5).abs() < 1e-6);
        assert!((eval_gradient_t(8.0, 16.0, start, end, GradientKind::Linear) + 0.5).abs() < 1e-6);
        assert!(
            (eval_gradient_t(8.0, 16.0, start, end, GradientKind::Bilinear) - 0.5).abs() < 1e-6
        );
        assert!((eval_gradient_t(16.0, 32.0, start, end, GradientKind::Radial) - 1.0).abs() < 1e-6);
        assert!((eval_gradient_t(32.0, 32.0, start, end, GradientKind::Square) - 1.0).abs() < 1e-6);
        assert!(
            (eval_gradient_t(16.0, 32.0, start, end, GradientKind::Conical) - 0.25).abs() < 1e-6
        );
        let spiral_t = eval_gradient_t(24.0, 16.0, start, end, GradientKind::Spiral);
        assert!((spiral_t - 0.5).abs() < 1e-6);

        // Render every GradientKind & GradientRepeat onto RGBA8
        let (w, h) = (32u32, 32u32);
        for kind in GradientKind::ALL {
            assert!(!kind.label().is_empty());
            for repeat in GradientRepeat::ALL {
                assert!(!repeat.label().is_empty());
                let mut buf = vec![0u8; (w * h * 4) as usize];
                let params = GradientParams {
                    start: [4.0, 16.0],
                    end: [28.0, 16.0],
                    stops: stops.clone(),
                    kind,
                    repeat,
                    blend_mode: BlendMode::Normal,
                    opacity: 1.0,
                    reverse: false,
                    dither: true,
                };
                let undo = render_gradient_rgba(1, 1, &mut buf, w, h, None, false, &params)
                    .expect("gradient patch");
                assert_eq!(undo.rect.width(), w);
                assert_eq!(buf[(16 * w as usize + 28) * 4 + 3], 255);
            }
        }

        // Quick Mask rendering updates mask values and rebuilds bounds/contours
        let mut mask = SelectionMask::new_empty(32, 16);
        let mask_params = GradientParams {
            start: [0.0, 8.0],
            end: [32.0, 8.0],
            stops,
            kind: GradientKind::Linear,
            repeat: GradientRepeat::None,
            blend_mode: BlendMode::Normal,
            opacity: 1.0,
            reverse: false,
            dither: false,
        };
        render_gradient_mask(&mut mask, &mask_params);
        assert!(!mask.is_empty());
        assert!(mask.raw_mask()[8 * 32] < 15);
        assert!(mask.raw_mask()[8 * 32 + 31] > 240);
    }

    #[test]
    fn vector_shapes_rasterization_and_de_casteljau_midpoint_split() {
        let (w, h) = (64u32, 64u32);
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];

        let line = VectorShapeItem::from_line(1, [4.0, 4.0], [60.0, 4.0], blue, 3.0);
        let rect =
            VectorShapeItem::from_rect(2, 8.0, 8.0, 32.0, 32.0, 0.0, Some(red), Some(blue), 2.0);
        let rrect = VectorShapeItem::from_rect(3, 8.0, 8.0, 40.0, 40.0, 6.0, Some(red), None, 0.0);
        let ellipse =
            VectorShapeItem::from_ellipse(4, 12.0, 12.0, 52.0, 52.0, Some(red), Some(blue), 2.0);
        let poly =
            VectorShapeItem::from_polygon(5, 32.0, 32.0, 20.0, 20.0, 6, Some(red), None, 0.0);
        let star = VectorShapeItem::from_star(
            6,
            32.0,
            32.0,
            24.0,
            24.0,
            0.45,
            5,
            Some(red),
            Some(blue),
            1.5,
        );

        assert_eq!(line.nodes.len(), 2);
        assert!(!line.closed);
        assert_eq!(rect.nodes.len(), 4);
        assert_eq!(rrect.nodes.len(), 8);
        assert_eq!(ellipse.nodes.len(), 4);
        assert_eq!(poly.nodes.len(), 6);
        assert_eq!(star.nodes.len(), 10);

        // Rasterize rect onto RGBA8 with undo verification
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let undo = rasterize_vector_item_rgba(1, 1, &rect, &mut buf, w, h, None, false)
            .expect("vector rect patch");
        // Interior (20, 20) is solid red fill; edge (8, 20) is blue stroke; outside (2, 2) is empty
        assert_eq!(&buf[(20 * w as usize + 20) * 4..][..4], &red);
        assert_eq!(buf[(20 * w as usize + 8) * 4 + 2], 255);
        assert_eq!(buf[(2 * w as usize + 2) * 4 + 3], 0);
        apply_rgba_patch(&mut buf, w, undo.rect, &undo.before);
        assert!(buf.iter().all(|&b| b == 0));

        // render_vector_layer_rgba renders multiple items onto a fresh transparent canvas
        let layer_buf = render_vector_layer_rgba(&[ellipse.clone(), line], w, h);
        assert_eq!(layer_buf.len(), (w * h * 4) as usize);
        assert_eq!(&layer_buf[(32 * w as usize + 32) * 4..][..4], &red);
        assert_eq!(&layer_buf[(4 * w as usize + 32) * 4..][..4], &blue);

        // De Casteljau midpoint split preserves exact curve geometry on cubic Bézier ellipse
        let before_pts = flatten_bezier_path(&ellipse, 32);
        let mut split_ellipse = ellipse;
        split_segment_at_midpoint(&mut split_ellipse, 0);
        assert_eq!(split_ellipse.nodes.len(), 5);
        assert!(split_ellipse.nodes[1].smooth);
        let after_pts = flatten_bezier_path(&split_ellipse, 16);
        // The inserted midpoint must lie on the original ellipse quarter-arc at t=0.5 (within 1e-4)
        let mid_before = before_pts[16];
        let mid_after = split_ellipse.nodes[1].pos;
        assert!(
            (mid_before[0] - mid_after[0]).abs() < 1e-4
                && (mid_before[1] - mid_after[1]).abs() < 1e-4,
            "de Casteljau midpoint mismatch: before={mid_before:?}, after={mid_after:?}"
        );
        // Every point of the subdivided first half matches the original curve
        for i in 0..=16 {
            let a = before_pts[i];
            let b = after_pts[i];
            assert!(
                (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3,
                "curve drift at sample {i}: {a:?} vs {b:?}"
            );
        }
    }

    #[test]
    fn vector_bounds_fill_hit_marquee_transforms_and_selection_mask() {
        use std::f32::consts::FRAC_PI_2;

        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];

        // bounds: flattened polyline (8..32) padded by half the 4px stroke
        let rect =
            VectorShapeItem::from_rect(1, 10.0, 10.0, 30.0, 30.0, 0.0, Some(red), Some(blue), 4.0);
        assert_eq!(rect.bounds(), Some([8.0, 8.0, 32.0, 32.0]));
        // Empty geometry -> None
        let empty = VectorShapeItem {
            name: String::new(),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            id: 99,
            closed: false,
            nodes: Vec::new(),
            fill: None,
            stroke: None,
            stroke_width: 0.0,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
        };
        assert_eq!(empty.bounds(), None);

        // combined_vector_bounds unions selected shapes only
        let line = VectorShapeItem::from_line(2, [0.0, 0.0], [40.0, 0.0], blue, 2.0);
        assert_eq!(line.bounds(), Some([-1.0, -1.0, 41.0, 1.0]));
        let items = vec![rect.clone(), line.clone()];
        assert_eq!(
            combined_vector_bounds(&items, &[1, 2]),
            Some([-1.0, -1.0, 41.0, 32.0])
        );
        assert_eq!(combined_vector_bounds(&items, &[2]), line.bounds());
        assert_eq!(combined_vector_bounds(&items, &[7]), None);

        // point_in_vector_item_fill: inside the rect fill vs outside vs stroke-only path
        assert!(point_in_vector_item_fill(&rect, [20.0, 20.0]));
        assert!(!point_in_vector_item_fill(&rect, [36.0, 20.0]));
        assert!(!point_in_vector_item_fill(&line, [20.0, 0.0]));

        // item_intersects_rect: inside / corner overlap / fully containing / outside
        assert!(item_intersects_rect(&rect, [18.0, 18.0, 24.0, 24.0]));
        assert!(item_intersects_rect(&rect, [4.0, 4.0, 12.0, 12.0]));
        assert!(item_intersects_rect(&rect, [15.0, 15.0, 17.0, 17.0]));
        assert!(!item_intersects_rect(&rect, [40.0, 40.0, 50.0, 50.0]));
        assert!(!item_intersects_rect(&rect, [8.0, 40.0, 32.0, 44.0]));

        // translate moves bounds and anchors rigidly
        let mut moved = rect.clone();
        translate_vector_item(&mut moved, 5.0, -3.0);
        assert_eq!(moved.bounds(), Some([13.0, 5.0, 37.0, 29.0]));
        assert_eq!(
            moved.nodes[0].pos,
            [rect.nodes[0].pos[0] + 5.0, rect.nodes[0].pos[1] - 3.0]
        );

        // scale around center doubles extents; handle offset scales proportionally
        let ellipse = VectorShapeItem::from_ellipse(3, 0.0, 0.0, 20.0, 20.0, Some(red), None, 0.0);
        let pivot = [10.0, 10.0];
        let d0 = (
            ellipse.nodes[0].handle_out[0] - ellipse.nodes[0].pos[0],
            ellipse.nodes[0].handle_out[1] - ellipse.nodes[0].pos[1],
        );
        let mut scaled = ellipse.clone();
        scale_vector_item(&mut scaled, pivot, 2.0, 0.5);
        let sb = scaled.bounds().expect("scaled bounds");
        assert!((sb[0] + sb[2] - 20.0).abs() < 1e-3 && (sb[1] + sb[3] - 20.0).abs() < 1e-3);
        let d1 = (
            scaled.nodes[0].handle_out[0] - scaled.nodes[0].pos[0],
            scaled.nodes[0].handle_out[1] - scaled.nodes[0].pos[1],
        );
        assert!((d1.0 - d0.0 * 2.0).abs() < 1e-3 && (d1.1 - d0.1 * 0.5).abs() < 1e-3);

        // rotate 90° CCW around center: top anchor (10, 0) -> (20, 10), handle length preserved
        let mut rotated = ellipse.clone();
        rotate_vector_item(&mut rotated, pivot, FRAC_PI_2);
        let top = &rotated.nodes[0];
        assert!((top.pos[0] - 20.0).abs() < 1e-3 && (top.pos[1] - 10.0).abs() < 1e-3);
        let dl = (
            top.handle_out[0] - top.pos[0],
            top.handle_out[1] - top.pos[1],
        );
        assert!(((dl.0 * dl.0 + dl.1 * dl.1).sqrt() - d0.0.hypot(d0.1)).abs() < 1e-3);

        // rasterize_vector_items_to_selection_mask: opaque fill center selected, corner not
        let mask = rasterize_vector_items_to_selection_mask(&[rect], 64, 64);
        assert!(!mask.is_empty());
        assert_eq!(mask.alpha_at(20, 20), 1.0);
        assert_eq!(mask.alpha_at(2, 2), 0.0);
        assert!(mask.bounds().is_some());
        // Stroke-only open line still contributes its capsule coverage
        let line_mask =
            rasterize_vector_items_to_selection_mask(std::slice::from_ref(&line), 64, 8);
        assert_eq!(line_mask.alpha_at(0, 0), 1.0);
        assert_eq!(line_mask.alpha_at(4, 4), 0.0);
    }

    #[test]
    fn vector_layer_patch_undo_delta_round_trip() {
        let before = vec![VectorShapeItem::from_line(
            1,
            [0.0, 0.0],
            [10.0, 0.0],
            [0, 0, 0, 255],
            2.0,
        )];
        let mut after = before.clone();
        translate_vector_item(&mut after[0], 4.0, 4.0);

        let delta = UndoDelta::VectorLayerPatch {
            doc_id: 1,
            layer_id: 2,
            before: before.clone(),
            after: after.clone(),
        };
        match delta {
            UndoDelta::VectorLayerPatch {
                doc_id,
                layer_id,
                before: b,
                after: a,
            } => {
                assert_eq!((doc_id, layer_id), (1, 2));
                assert_eq!(b, before);
                assert_eq!(a, after);
            }
            _ => panic!("expected VectorLayerPatch"),
        }
    }

    #[test]
    fn retouch_clone_blur_and_dodge_burn_produce_valid_undo_patches() {
        let (w, h) = (32u32, 32u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        // Paint left half mid-gray [120, 120, 120, 255] and a bright red square at (4..12, 4..12)
        for y in 0..h {
            for x in 0..w {
                let off = (y as usize * w as usize + x as usize) * 4;
                if (4..12).contains(&x) && (4..12).contains(&y) {
                    buf[off..off + 4].copy_from_slice(&[220, 40, 40, 255]);
                } else if x < 16 {
                    buf[off..off + 4].copy_from_slice(&[120, 120, 120, 255]);
                }
            }
        }

        // 1. Clone Stamp copies red square from (8, 8) to (22, 8)
        let src_snapshot = buf.clone();
        let (mut clone_sess, _) = CloneStampSession::begin(
            1,
            1,
            w,
            h,
            &mut buf,
            src_snapshot,
            None,
            CloneStampParams {
                size: 8.0,
                hardness: 1.0,
                opacity: 1.0,
                alpha_locked: false,
                source_offset: [-14.0, 0.0],
            },
            22.0,
            8.0,
        );
        clone_sess.move_to(&mut buf, None, 23.0, 8.0);
        let clone_undo = clone_sess.finish(&buf).expect("clone undo");
        let dst_px = &buf[(8 * w as usize + 22) * 4..][..4];
        assert_eq!(dst_px, &[220, 40, 40, 255]);
        apply_rgba_patch(&mut buf, w, clone_undo.rect, &clone_undo.before);
        assert_eq!(buf[(8 * w as usize + 22) * 4 + 3], 0);

        // 2. Blur Brush softens the sharp red/gray edge at (12, 8)
        let before_edge = buf[(8 * w as usize + 12) * 4];
        let (mut blur_sess, _) = BlurBrushSession::begin(
            1,
            1,
            w,
            h,
            &mut buf,
            None,
            BlurBrushParams {
                mode: BlurBrushMode::Blur,
                size: 10.0,
                hardness: 0.5,
                strength: 0.8,
                alpha_locked: false,
            },
            12.0,
            8.0,
        );
        blur_sess.move_to(&mut buf, None, 12.0, 9.0);
        let blur_undo = blur_sess.finish(&buf).expect("blur undo");
        assert!(buf[(8 * w as usize + 12) * 4] > before_edge);
        apply_rgba_patch(&mut buf, w, blur_undo.rect, &blur_undo.before);
        assert_eq!(buf[(8 * w as usize + 12) * 4], before_edge);

        // 3. Dodge lightens mid-gray at (2, 20), Burn darkens it
        let before_gray = buf[(20 * w as usize + 2) * 4];
        let (dodge_sess, _) = DodgeBurnSession::begin(
            1,
            1,
            w,
            h,
            &mut buf,
            None,
            DodgeBurnParams {
                mode: DodgeBurnMode::Dodge,
                range: ToneRange::Midtones,
                size: 8.0,
                hardness: 0.8,
                exposure: 0.6,
            },
            2.0,
            20.0,
        );
        let dodge_undo = dodge_sess.finish(&buf).expect("dodge undo");
        assert!(buf[(20 * w as usize + 2) * 4] > before_gray);
        apply_rgba_patch(&mut buf, w, dodge_undo.rect, &dodge_undo.before);

        let (burn_sess, _) = DodgeBurnSession::begin(
            1,
            1,
            w,
            h,
            &mut buf,
            None,
            DodgeBurnParams {
                mode: DodgeBurnMode::Burn,
                range: ToneRange::Midtones,
                size: 8.0,
                hardness: 0.8,
                exposure: 0.6,
            },
            2.0,
            20.0,
        );
        let _ = burn_sess.finish(&buf).expect("burn undo");
        assert!(buf[(20 * w as usize + 2) * 4] < before_gray);
    }

    #[test]
    fn clipboard_copy_paste_and_solid_fill_respect_selection_and_undo() {
        let (w, h) = (16u32, 16u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 2,
                y0: 3,
                x1: 6,
                y1: 7,
            },
            SelectionOp::Replace,
        );

        let fill_undo =
            fill_solid_rgba(1, 1, &mut src, w, h, [10, 200, 30, 255], Some(&sel), false)
                .expect("fill undo");
        assert_eq!(&src[(4 * w as usize + 4) * 4..][..4], &[10, 200, 30, 255]);
        assert_eq!(src[3], 0);

        let clip = copy_region_rgba(&src, w, h, Some(&sel)).expect("copied clip");
        assert_eq!((clip.width, clip.height), (4, 4));
        assert_eq!((clip.origin_x, clip.origin_y), (2, 3));
        assert_eq!(&clip.rgba[0..4], &[10, 200, 30, 255]);

        // Without an active selection, copy_region_rgba tightly crops to non-transparent painted bounds
        let tight_no_sel = copy_region_rgba(&src, w, h, None).expect("tight raster copy");
        assert_eq!((tight_no_sel.width, tight_no_sel.height), (4, 4));
        assert_eq!((tight_no_sel.origin_x, tight_no_sel.origin_y), (2, 3));
        assert_eq!(&tight_no_sel.rgba[0..4], &[10, 200, 30, 255]);

        let mut dst = vec![0u8; (w * h * 4) as usize];
        let paste_undo =
            paste_rgba_onto_layer(1, 2, &mut dst, w, h, &clip, 8, 9, None, false).expect("paste");
        assert_eq!(&dst[(10 * w as usize + 9) * 4..][..4], &[10, 200, 30, 255]);
        apply_rgba_patch(&mut dst, w, paste_undo.rect, &paste_undo.before);
        assert!(dst.iter().all(|&b| b == 0));

        apply_rgba_patch(&mut src, w, fill_undo.rect, &fill_undo.before);
        assert!(src.iter().all(|&b| b == 0));
    }

    #[test]
    fn liquify_mesh_identity_freeze_reconstruct_and_scaled_render() {
        let (w, h) = (32u32, 32u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = (y as usize * w as usize + x as usize) * 4;
                src[off] = (x * 8) as u8;
                src[off + 1] = (y * 8) as u8;
                src[off + 2] = 128;
                src[off + 3] = 255;
            }
        }

        // Identity mesh returns byte-identical pixels
        let mut mesh = LiquifyMesh::new(w, h, 129);
        assert!(mesh.is_identity());
        assert_eq!(mesh.render_rgba(&src, w, h), src);

        // Freeze left side around (8, 16)
        mesh.apply_stroke(
            LiquifyTool::FreezeMask,
            8.0,
            16.0,
            8.0,
            16.0,
            18.0,
            100.0,
            100.0,
        );
        assert!(mesh.has_frozen_nodes());
        assert!(mesh.freeze_strength_at(8.0, 16.0) > 0.8);

        // Warp across both frozen (8, 16) and unfrozen (20, 16)
        mesh.apply_stroke(
            LiquifyTool::ForwardWarp,
            8.0,
            16.0,
            12.0,
            16.0,
            8.0,
            100.0,
            80.0,
        );
        mesh.apply_stroke(
            LiquifyTool::ForwardWarp,
            20.0,
            16.0,
            26.0,
            16.0,
            12.0,
            100.0,
            80.0,
        );
        assert!(!mesh.is_identity());
        let frozen_disp = mesh.displacement_at(8.0, 16.0);
        let free_disp = mesh.displacement_at(20.0, 16.0);
        assert!(
            frozen_disp[0].abs() < 0.5,
            "frozen region moved: {frozen_disp:?}"
        );
        assert!(
            free_disp[0].abs() > 1.0,
            "unfrozen region did not move: {free_disp:?}"
        );

        // Twirl, Pucker, Bloat, Smooth all run cleanly
        mesh.apply_stroke(
            LiquifyTool::TwirlClockwise,
            16.0,
            16.0,
            16.0,
            16.0,
            14.0,
            70.0,
            60.0,
        );
        mesh.apply_stroke(
            LiquifyTool::Pucker,
            14.0,
            14.0,
            14.0,
            14.0,
            10.0,
            60.0,
            60.0,
        );
        mesh.apply_stroke(LiquifyTool::Bloat, 22.0, 22.0, 22.0, 22.0, 10.0, 60.0, 60.0);
        mesh.apply_stroke(
            LiquifyTool::Smooth,
            16.0,
            16.0,
            20.0,
            16.0,
            10.0,
            50.0,
            50.0,
        );

        let rendered = mesh.render_rgba(&src, w, h);
        assert_ne!(rendered, src);

        // Scaled render onto 64x64 full-res target works cleanly
        let big = vec![128u8; 64 * 64 * 4];
        let rendered_big = mesh.render_rgba(&big, 64, 64);
        assert_eq!(rendered_big.len(), 64 * 64 * 4);

        // Reconstruct 100% restores unfrozen nodes to 0 while keeping freeze mask
        mesh.reconstruct(100.0);
        assert!(mesh.has_frozen_nodes());
        assert!(mesh.displacement_at(20.0, 16.0)[0].abs() < 0.05);

        // Reset clears both displacement and freeze
        mesh.reset();
        assert!(mesh.is_identity());
        assert!(!mesh.has_frozen_nodes());
    }

    #[test]
    fn channel_view_and_selection_translate() {
        let comp = vec![200, 100, 50, 255, 40, 80, 120, 255];
        let solo_r = render_channel_view_rgba(&comp, [true; 4], Some(0));
        assert_eq!(&solo_r[0..4], &[200, 200, 200, 255]);
        let no_b = render_channel_view_rgba(&comp, [true, true, false, true], None);
        assert_eq!(&no_b[0..4], &[200, 100, 0, 255]);
        let g_mask = extract_channel_mask(&comp, Some(1));
        assert_eq!(g_mask, vec![100, 80]);

        let mut sel = SelectionMask::new_empty(16, 16);
        sel.apply_rect(
            PixelRect {
                x0: 2,
                y0: 2,
                x1: 6,
                y1: 6,
            },
            SelectionOp::Replace,
        );
        sel.translate(4, 3);
        assert_eq!(
            sel.bounds(),
            Some(PixelRect {
                x0: 6,
                y0: 5,
                x1: 10,
                y1: 9,
            })
        );
    }

    #[test]
    fn floating_paste_session_preview_clip_restore_and_promote_isolated() {
        let (w, h) = (16u32, 16u32);
        // Existing layer: solid opaque blue background
        let mut layer = vec![0u8; (w * h * 4) as usize];
        for px in layer.as_chunks_mut::<4>().0 {
            *px = [0, 0, 200, 255];
        }
        let orig_layer = layer.clone();

        // Pasted 4x4 opaque red patch
        let pasted = [255u8, 0, 0, 255].repeat(16);

        // Clip mask covering x=6..10, y=6..10 (Paste Into Selection)
        let mut clip_sel = SelectionMask::new_empty(w, h);
        clip_sel.apply_rect(
            PixelRect {
                x0: 6,
                y0: 6,
                x1: 10,
                y1: 10,
            },
            SelectionOp::Replace,
        );

        let mut sess = FloatingTransformSession::from_pasted_rgba(
            1,
            10,
            w,
            h,
            &layer,
            &pasted,
            4,
            4,
            4,
            4,
            Some(&clip_sel),
        )
        .expect("floating paste session");
        sess.filter = painter_protocol::ResampleFilter::Nearest;
        assert_eq!(sess.floating_size(), (4, 4));
        assert!(sess.is_clipped_to_selection());

        // Initial preview at (4..8, 4..8) clipped to (6..10, 6..10) -> only (6..8, 6..8) is red
        sess.render_preview(&mut layer, None);
        assert_eq!(&layer[(6 * w as usize + 6) * 4..][..4], &[255, 0, 0, 255]);
        assert_eq!(&layer[(4 * w as usize + 4) * 4..][..4], &[0, 0, 200, 255]);

        // Translate (+2, +2) -> floating patch now covers (6..10, 6..10), fully inside clip mask
        sess.transform.center_x += 2.0;
        sess.transform.center_y += 2.0;
        sess.render_preview(&mut layer, None);
        assert_eq!(&layer[(9 * w as usize + 9) * 4..][..4], &[255, 0, 0, 255]);

        // render_transformed_isolated returns only the pasted red pixels on transparent backdrop
        let isolated = sess.render_transformed_isolated();
        assert_eq!(
            &isolated[(9 * w as usize + 9) * 4..][..4],
            &[255, 0, 0, 255]
        );
        assert_eq!(&isolated[0..4], &[0, 0, 0, 0]);

        // Commit produces a single undoable PixelPatch delta
        let tx = sess.commit_transaction("Paste Into Selection", &layer, None);
        assert_eq!(tx.deltas.len(), 1);

        // Restore cleanly reverts layer back to untouched original blue background
        sess.restore(&mut layer, None);
        assert_eq!(layer, orig_layer);
    }

    #[test]
    fn incremental_floating_selection_move_preserves_underlying_pixels_across_moves() {
        let (w, h) = (32u32, 32u32);
        // Layer has green background everywhere, plus a 4x4 red square at (2..6, 2..6)
        let mut layer = vec![0u8; (w * h * 4) as usize];
        for px in layer.as_chunks_mut::<4>().0 {
            *px = [0, 180, 0, 255];
        }
        for y in 2..6 {
            for x in 2..6 {
                let off = (y * w as usize + x) * 4;
                layer[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let orig_layer = layer.clone();

        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 2,
                y0: 2,
                x1: 6,
                y1: 6,
            },
            SelectionOp::Replace,
        );
        let orig_contours_len = sel.contour_edges().len();

        let mut sess = FloatingTransformSession::begin(1, 10, w, h, &layer, Some(&sel))
            .expect("floating selection session");
        assert!(!sess.is_modified());

        // Move #1: shift (+8, +4) -> red square now floats over green pixels at (10..14, 6..10)
        sess.transform.center_x += 8.0;
        sess.transform.center_y += 4.0;
        assert!(sess.is_modified());
        let dirty1 = sess.render_preview_incremental(&mut layer, Some(&mut sel));
        assert_eq!(
            dirty1,
            PixelRect {
                x0: 2,
                y0: 2,
                x1: 14,
                y1: 10
            }
        );
        // Original cutout is transparent, destination is red
        assert_eq!(&layer[(3 * w as usize + 3) * 4..][..4], &[0, 0, 0, 0]);
        assert_eq!(&layer[(7 * w as usize + 11) * 4..][..4], &[255, 0, 0, 255]);
        assert_eq!(
            sel.bounds(),
            Some(PixelRect {
                x0: 10,
                y0: 6,
                x1: 14,
                y1: 10
            })
        );
        assert_eq!(sel.contour_edges().len(), orig_contours_len);

        // Move #2 (still floating, NOT committed): shift (+10, +10) -> (20..24, 16..20)
        sess.transform.center_x += 10.0;
        sess.transform.center_y += 10.0;
        let dirty2 = sess.render_preview_incremental(&mut layer, Some(&mut sel));
        assert_eq!(
            dirty2,
            PixelRect {
                x0: 10,
                y0: 6,
                x1: 24,
                y1: 20
            }
        );
        // Underlying green pixels at Move #1's position (10..14, 6..10) MUST be intact, not erased!
        assert_eq!(&layer[(7 * w as usize + 11) * 4..][..4], &[0, 180, 0, 255]);
        // New destination (20..24, 16..20) has the red pixels
        assert_eq!(&layer[(17 * w as usize + 21) * 4..][..4], &[255, 0, 0, 255]);
        assert_eq!(sess.current_bounds(), [20.0, 16.0, 24.0, 20.0]);
        assert_eq!(
            sel.bounds(),
            Some(PixelRect {
                x0: 20,
                y0: 16,
                x1: 24,
                y1: 20
            })
        );

        // Restore cleanly reverts everything back to original state
        sess.restore(&mut layer, Some(&mut sel));
        assert_eq!(layer, orig_layer);
        assert_eq!(
            sel.bounds(),
            Some(PixelRect {
                x0: 2,
                y0: 2,
                x1: 6,
                y1: 6
            })
        );
    }
}
