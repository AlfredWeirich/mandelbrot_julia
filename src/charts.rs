//! `cartesius` visualization builders for fractal analytics:
//! - Live escape-time iteration distribution histogram ([`SingleChart`]),
//! - GPU-textured 3D fractal height-field landscape ([`Chart3D`] + [`Surface3D`]).

use cartesius::{
    Chart3D, LegendPosition, PointData, RawImage, Series, SeriesStyle, SingleChart, Surface3D,
};

use crate::constants::MAX_DIVERGENCE_ITER;
use crate::geometry::{MandelbrotPoint, WndRect};

/// Default bin count for the escape-time iteration histogram.
const HISTOGRAM_BINS: usize = 40;
/// Maximum X resolution for the interactive 3D fractal surface mesh.
pub const DEFAULT_SURFACE_GRID_X: usize = 96;
/// Maximum Y resolution for the interactive 3D fractal surface mesh.
pub const DEFAULT_SURFACE_GRID_Y: usize = 64;

/// Builds an interactive 2D [`SingleChart`] showing the distribution of escape-time iteration
/// counts across the current fractal viewport using [`MAX_DIVERGENCE_ITER`].
#[must_use]
pub fn build_iteration_histogram_chart(points: &[MandelbrotPoint], log_y: bool) -> SingleChart {
    build_iteration_histogram_chart_with_max_iter(points, log_y, MAX_DIVERGENCE_ITER)
}

/// Builds an interactive 2D [`SingleChart`] showing the distribution of escape-time iteration
/// counts across the current fractal viewport with an explicit `max_iter` interior cutoff.
///
/// Interior points (`iterations >= max_iter`) are excluded whenever exterior points exist so
/// the escape-time spectrum remains clearly readable. When `log_y` is enabled, empty
/// zero-count bins are filtered out to keep the logarithmic Y domain strictly positive.
#[must_use]
pub fn build_iteration_histogram_chart_with_max_iter(
    points: &[MandelbrotPoint],
    log_y: bool,
    max_iter: usize,
) -> SingleChart {
    let max_iter_f64 = max_iter.max(1) as f64;
    let mut samples: Vec<f32> = points
        .iter()
        .filter_map(|p| {
            let v = p.iterations;
            (v.is_finite() && v >= 0.0 && v < max_iter_f64).then_some(v as f32)
        })
        .collect();

    if samples.is_empty() {
        samples = points
            .iter()
            .filter_map(|p| p.iterations.is_finite().then_some(p.iterations as f32))
            .collect();
    }

    let raw_hist = Series::histogram(
        "Escape Iterations",
        &samples,
        HISTOGRAM_BINS,
        Some([66, 165, 245]),
    );

    let series = if log_y {
        // Logarithmic Y axes require strictly positive values; omit zero-count bins.
        let bar_width = match raw_hist.style {
            SeriesStyle::Bars { bar_width, .. } => bar_width,
            _ => None,
        };
        let positive_points: Vec<PointData> = raw_hist
            .points()
            .iter()
            .copied()
            .filter(|p| p.y > 0.0)
            .collect();
        Series::new(
            "Escape Iterations",
            SeriesStyle::Bars {
                bar_width,
                color: Some([66, 165, 245]),
            },
        )
        .with_points(positive_points)
    } else {
        raw_hist
    };

    SingleChart::new("Iteration Distribution")
        .add_series(series)
        .x_label("Iterations")
        .y_label(if log_y { "Pixels (log)" } else { "Pixels" })
        .log_scale(false, log_y)
        .with_legend_position(LegendPosition::UpperRight)
        .with_y_label_area_size(64)
}

/// Builds a GPU-textured interactive [`Chart3D`] draping `texture` onto a logarithmically
/// smoothed height-field `z = ln(1 + iterations)` sampled from `points`.
///
/// The X/Y footprint preserves the viewport's aspect ratio (`[-aspect..aspect] × [-1..1]`), and
/// `camera_orientation` optionally preserves the user's current `(pitch, yaw)` across updates.
#[must_use]
pub fn build_fractal_surface_3d_chart(
    points: &[MandelbrotPoint],
    window: WndRect,
    texture: RawImage,
    max_grid_x: usize,
    max_grid_y: usize,
    camera_orientation: Option<(f64, f64)>,
) -> Chart3D {
    let src_w = window.pnt2.x.max(1);
    let src_h = window.pnt2.y.max(1);

    // Scatter points into a dense row-major lookup table so downsampling is O(nx * ny).
    let mut iter_grid = vec![0.0_f32; src_w * src_h];
    for mp in points {
        let x = mp.window_coord.0;
        let y = mp.window_coord.1;
        if x >= 0 && y >= 0 {
            let ux = x as usize;
            let uy = y as usize;
            if ux < src_w && uy < src_h {
                let v = if mp.iterations.is_finite() && mp.iterations > 0.0 {
                    mp.iterations as f32
                } else {
                    0.0
                };
                iter_grid[uy * src_w + ux] = v;
            }
        }
    }

    let nx = src_w.min(max_grid_x.max(2)).max(2);
    let ny = src_h.min(max_grid_y.max(2)).max(2);
    let aspect = (src_w as f32 / src_h as f32).clamp(0.25, 4.0);

    let x_coords: Vec<f32> = (0..nx)
        .map(|ix| {
            let t = ix as f32 / (nx - 1) as f32;
            -aspect + 2.0 * aspect * t
        })
        .collect();

    let y_coords: Vec<f32> = (0..ny)
        .map(|iy| {
            let t = iy as f32 / (ny - 1) as f32;
            -1.0 + 2.0 * t
        })
        .collect();

    let mut z_values = Vec::with_capacity(nx * ny);
    for iy in 0..ny {
        let sy = ((iy * (src_h - 1)) / (ny - 1)).min(src_h - 1);
        for ix in 0..nx {
            let sx = ((ix * (src_w - 1)) / (nx - 1)).min(src_w - 1);
            let iter = iter_grid[sy * src_w + sx];
            z_values.push((1.0 + iter).ln());
        }
    }

    let (pitch, yaw) = camera_orientation.unwrap_or((0.55, 0.55));
    let mut chart = Chart3D::new("3D Fractal Landscape (Drag: Rotate · Wheel: Zoom)")
        .view_orientation(pitch, yaw)
        .labels("Re", "Im", "ln(1 + iter)")
        .with_legend_position(LegendPosition::Hidden)
        .with_minor_grid(false);

    if let Some(surface) =
        Surface3D::try_from_grid("Fractal Surface", x_coords, y_coords, z_values)
    {
        chart = chart.add_surface(
            surface
                .with_texture(texture)
                .with_wireframe(false)
                .with_alpha(1.0),
        );
    }

    chart
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;

    fn sample_points(w: usize, h: usize) -> Vec<MandelbrotPoint> {
        let mut pts = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let iter = if (x + y) % 5 == 0 {
                    MAX_DIVERGENCE_ITER as f64
                } else {
                    (x * 3 + y * 5 + 1) as f64
                };
                pts.push(MandelbrotPoint {
                    window_coord: (x as i32, y as i32),
                    iterations: iter,
                });
            }
        }
        pts
    }

    #[test]
    fn iteration_histogram_builds_linear_and_log_y_charts_cleanly() {
        let pts = sample_points(16, 12);

        let linear = build_iteration_histogram_chart(&pts, false);
        assert_eq!(linear.series.len(), 1);
        assert!(!linear.series[0].points().is_empty());

        let log_chart = build_iteration_histogram_chart(&pts, true);
        assert_eq!(log_chart.series.len(), 1);
        assert!(log_chart.series[0].points().iter().all(|p| p.y > 0.0));
    }

    #[test]
    fn fractal_surface_3d_builds_textured_mesh_and_preserves_camera() {
        let w = 20usize;
        let h = 10usize;
        let wnd = WndRect::with_val(0, w, 0, h);
        let pts = sample_points(w, h);
        let tex = RawImage::try_new_rgba(
            "Fractal",
            w as u32,
            h as u32,
            Bytes::from([30, 120, 220, 255].repeat(w * h)),
        )
        .expect("valid RGBA texture");

        let chart = build_fractal_surface_3d_chart(&pts, wnd, tex, 12, 8, Some((0.4, 1.2)));
        assert_eq!(chart.surfaces().len(), 1);
        assert!(chart.surfaces()[0].texture().is_some());
        assert!((chart.pitch - 0.4).abs() < 1e-9);
        assert!((chart.yaw - 1.2).abs() < 1e-9);
    }
}
