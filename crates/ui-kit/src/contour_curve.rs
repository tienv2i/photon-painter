//! Pure Layer Style contour falloff sampling shared by dialog curve previews (`L4`, zero GUI).

/// Default number of samples used when drawing contour preview curves.
pub const CONTOUR_CURVE_SAMPLES: usize = 48;

/// Samples the contour falloff multiplier for `kind` at normalized position `t` in `0..=1`.
/// Mirrors `engine-painter`'s `Contour::sample` so the preview matches rendered pixels.
pub fn contour_curve_level(kind: &str, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let value = match kind.trim().to_ascii_lowercase().as_str() {
        "linear" => 1.0,
        "gaussian" => (-3.0 * t * t).exp(),
        _ => 1.0 - t * t,
    };
    value.clamp(0.0, 1.0)
}

/// Samples the effective contour modulation across normalized edge distance `0..=1`.
///
/// `range` is the percentage (`0..=100`) of the effect edge the contour spans; samples outside
/// that window stay at `1.0` (unmodulated), matching `apply_contour_alpha`.
pub fn contour_curve_points(kind: &str, range: f32, samples: usize) -> Vec<(f32, f32)> {
    let n = samples.max(2);
    let window = (range.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);
    (0..n)
        .map(|i| {
            let x = i as f32 / (n - 1) as f32;
            let y = if window <= 0.0 || x > window { 1.0 } else { contour_curve_level(kind, x / window) };
            (x, y)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contour_levels_match_engine_sampling() {
        assert_eq!(contour_curve_level("linear", 0.0), 1.0);
        assert_eq!(contour_curve_level("linear", 0.7), 1.0);
        assert!((contour_curve_level("soft", 0.0) - 1.0).abs() < 1e-6);
        assert!(contour_curve_level("soft", 1.0).abs() < 1e-6);
        let mid_soft = contour_curve_level("soft", 0.5);
        assert!((mid_soft - 0.75).abs() < 1e-6);
        let mid_gauss = contour_curve_level("gaussian", 1.0);
        assert!((mid_gauss - (-3.0_f32).exp()).abs() < 1e-6);
        assert!(contour_curve_level("gaussian", 0.5) < contour_curve_level("soft", 0.5));
    }

    #[test]
    fn curve_points_respect_range_and_default_shape() {
        let linear = contour_curve_points("linear", 100.0, 16);
        assert!(linear.iter().all(|(_, y)| (*y - 1.0).abs() < 1e-6));
        let soft = contour_curve_points("soft", 100.0, 16);
        assert_eq!(soft.len(), 16);
        assert!(soft.last().is_some_and(|(_, y)| y.abs() < 1e-6));
        assert!(soft.iter().all(|(_, y)| (0.0..=1.0).contains(y)));
        let short = contour_curve_points("soft", 50.0, 21);
        // The contour ends at the range boundary (0.0) and samples past it stay unmodulated (1.0).
        assert!(short.iter().any(|(x, _)| (*x - 0.5).abs() < 1e-6));
        assert!(short.iter().filter(|(x, _)| *x > 0.5).all(|(_, y)| (*y - 1.0).abs() < 1e-6));
        assert!(short.iter().filter(|(x, _)| *x <= 0.5).all(|(_, y)| (0.0..=1.0).contains(y)));
        assert!(short.iter().filter(|(x, _)| *x < 0.5).all(|(_, y)| *y > 0.0));
        let zero = contour_curve_points("gaussian", 0.0, 8);
        assert!(zero.iter().all(|(_, y)| (*y - 1.0).abs() < 1e-6));
    }
}
