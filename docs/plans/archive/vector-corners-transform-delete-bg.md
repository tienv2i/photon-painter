# Vector Corners, Shape Delete, Vector Transform & Background Color Fixes

## Waves
- **Wave 1**: Diagnose & fix `background_rgba` turning transparent when no white layer sits below; fix `Delete`/`Backspace` deleting selected Vector shape/layer in `PathSelect`/`Move`/`DirectSelect`.
- **Wave 2**: Shared `transform_live_shape_spec` across `transform_vector_data_matrix`, `transform_vector_data_warped`, and `transform/batch.rs` (axis-aligned scale + clamp, Flip H/V corner swap, rotate/skew/warp clears `live_shape`).
- **Wave 3**: Single-corner rounding polish (`corners_linked` synced with `PathSelect`, lock `single_corner` on `drag_begin`, `PathSelect` link/radii controls, `En`/`Vi` tooltips) + `vertex_radii: Option<Vec<f64>>` for `Triangle`/`Polygon`/`Star` with adjacent-edge fillet clamping.

## Verification
- Headless unit tests for every bug fix + `cargo xtask ci` passing cleanly.
- Atomic commit per wave, archive this plan when done.
