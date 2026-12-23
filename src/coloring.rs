use crate::constants::MAX_DIVERGENCE_ITER;
use crate::geometry::{MandelbrotPoint, WndRect};

/// Number of built-in coloring algorithms.
pub const COLORING_COUNT: u8 = 6;

/// GUI-independent 8-bit RGB color triplet.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
}

impl Rgb {
    /// Creates a new RGB color.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Returns the human-readable name for a coloring algorithm index.
#[must_use]
pub fn get_color_name(coloring: u8) -> &'static str {
    match coloring % COLORING_COUNT {
        5 => "range_color",
        1 => "simple_color_1",
        2 => "simple_color_2",
        3 => "simple_color_3",
        4 => "procedural_color",
        0 => "smooth_color",
        _ => "black",
    }
}

/// Maps an escape-time iteration count to an [`Rgb`] color using the selected algorithm index
/// and the default [`MAX_DIVERGENCE_ITER`] limit.
#[must_use]
pub fn color_for_iteration(coloring: u8, iterations: f64) -> Rgb {
    color_for_iteration_with_max_iter(coloring, iterations, MAX_DIVERGENCE_ITER)
}

/// Maps an escape-time iteration count to an [`Rgb`] color using the selected algorithm index
/// and an explicit `max_iter` interior threshold.
#[must_use]
pub fn color_for_iteration_with_max_iter(coloring: u8, iterations: f64, max_iter: usize) -> Rgb {
    let max_iter = max_iter.max(1);
    match coloring % COLORING_COUNT {
        5 => range_color_with_max_iter(iterations, max_iter),
        1 => simple_color_1(iterations),
        2 => simple_color_2_with_max_iter(iterations, max_iter),
        3 => simple_color_3_with_max_iter(iterations, max_iter),
        4 => procedural_color_with_max_iter(iterations, max_iter),
        0 => smooth_color_with_max_iter(iterations, max_iter),
        _ => Rgb::new(0, 0, 0),
    }
}

/// Normalizes escape-time iteration counts via a cumulative histogram for higher contrast
/// using [`MAX_DIVERGENCE_ITER`].
pub fn histogram_coloring_1(
    resized_window: &WndRect,
    mandelbrot_points: &[MandelbrotPoint],
) -> Vec<MandelbrotPoint> {
    histogram_coloring_1_with_max_iter(resized_window, mandelbrot_points, MAX_DIVERGENCE_ITER)
}

/// Normalizes escape-time iteration counts via a cumulative histogram for higher contrast
/// using an explicit `max_iter` interior threshold.
pub fn histogram_coloring_1_with_max_iter(
    _resized_window: &WndRect,
    mandelbrot_points: &[MandelbrotPoint],
    max_iter: usize,
) -> Vec<MandelbrotPoint> {
    let max_iter = max_iter.max(1);
    let mut histogram = vec![0u32; max_iter + 1];

    for mp in mandelbrot_points {
        let iter_count = if mp.iterations.is_finite() && mp.iterations >= 0.0 {
            mp.iterations.floor() as usize
        } else {
            0
        };
        if iter_count < max_iter {
            histogram[iter_count] += 1;
        }
    }

    let mut cumulative_histogram = vec![0u32; max_iter + 1];
    let mut total = 0u32;
    for i in 0..max_iter {
        total += histogram[i];
        cumulative_histogram[i] = total;
    }

    let mut new_points = Vec::with_capacity(mandelbrot_points.len());
    let max_iter_f64 = max_iter as f64;
    let inv_total = if total == 0 {
        0.0
    } else {
        255.0 / f64::from(total)
    };

    for mp in mandelbrot_points {
        let iter_count = if mp.iterations.is_finite() && mp.iterations >= 0.0 {
            mp.iterations.floor() as usize
        } else {
            0
        };
        let iterations = if iter_count >= max_iter {
            max_iter_f64
        } else if total == 0 {
            0.0
        } else {
            f64::from(cumulative_histogram[iter_count]) * inv_total
        };
        new_points.push(MandelbrotPoint {
            window_coord: mp.window_coord,
            iterations,
        });
    }
    new_points
}

/// In-place cumulative histogram coloring variant.
pub fn histogram_coloring_2(resized_window: &WndRect, mandelbrot_points: &mut [MandelbrotPoint]) {
    let mut num_iterations_per_pixel = vec![0u32; MAX_DIVERGENCE_ITER + 1];

    for x in 0..resized_window.pnt2.x {
        for y in 0..resized_window.pnt2.y {
            let index = y * resized_window.pnt2.x + x;
            if index < mandelbrot_points.len() {
                let i = mandelbrot_points[index].iterations.floor() as usize;
                if i <= MAX_DIVERGENCE_ITER {
                    num_iterations_per_pixel[i] += 1;
                }
            }
        }
    }

    let mut total = 0u32;
    for val in num_iterations_per_pixel.iter().take(MAX_DIVERGENCE_ITER) {
        total += val;
    }
    if total == 0 {
        return;
    }

    let mut hue = vec![vec![0f32; resized_window.pnt2.y]; resized_window.pnt2.x];

    for (x, column) in hue.iter_mut().enumerate().take(resized_window.pnt2.x) {
        for (y, hue_value) in column.iter_mut().enumerate().take(resized_window.pnt2.y) {
            let index = y * resized_window.pnt2.x + x;

            if index < mandelbrot_points.len() {
                let iteration = mandelbrot_points[index]
                    .iterations
                    .floor()
                    .clamp(0.0, MAX_DIVERGENCE_ITER as f64) as usize;

                *hue_value = (0..iteration)
                    .map(|i| num_iterations_per_pixel[i] as f32 / total as f32)
                    .sum::<f32>()
                    * 768.0;

                mandelbrot_points[index].iterations = *hue_value as f64;
            }
        }
    }
}

/// Smooth HSV-based continuous coloring using [`MAX_DIVERGENCE_ITER`].
#[must_use]
pub fn smooth_color(iterations: f64) -> Rgb {
    smooth_color_with_max_iter(iterations, MAX_DIVERGENCE_ITER)
}

/// Smooth HSV-based continuous coloring with an explicit `max_iter` interior threshold.
#[must_use]
pub fn smooth_color_with_max_iter(iterations: f64, max_iter: usize) -> Rgb {
    let iter_f32 = iterations as f32;

    if iter_f32 >= max_iter as f32 {
        return Rgb::new(0, 0, 0);
    }

    let hue = (iter_f32 * 0.05).fract();
    let h6 = hue * 6.0;

    let s = 0.8;
    let v = 1.0;

    let r = (h6 - 3.0).abs() - 1.0;
    let g = 2.0 - (h6 - 2.0).abs();
    let b = 2.0 - (h6 - 4.0).abs();

    let final_r = v * (1.0 - s + s * r.clamp(0.0, 1.0));
    let final_g = v * (1.0 - s + s * g.clamp(0.0, 1.0));
    let final_b = v * (1.0 - s + s * b.clamp(0.0, 1.0));

    Rgb::new(
        (final_r * 255.0) as u8,
        (final_g * 255.0) as u8,
        (final_b * 255.0) as u8,
    )
}

/// Trigonometric procedural palette coloring using [`MAX_DIVERGENCE_ITER`].
#[must_use]
pub fn procedural_color(iterations: f64) -> Rgb {
    procedural_color_with_max_iter(iterations, MAX_DIVERGENCE_ITER)
}

/// Trigonometric procedural palette coloring with an explicit `max_iter` normalization scale.
#[must_use]
pub fn procedural_color_with_max_iter(iterations: f64, max_iter: usize) -> Rgb {
    let hue = (iterations as f32 / max_iter.max(1) as f32) * 360.0;
    let r = (hue.sin() * 127.0 + 90.0) as u8;
    let g = (hue.sin().cos() * 127.0 + 90.0) as u8;
    let b = ((hue * 1.5).sin() * 127.0 + 90.0) as u8;
    Rgb::new(r, g, b)
}

/// Simple linear modulo gradient coloring (#1).
#[must_use]
pub fn simple_color_1(iterations: f64) -> Rgb {
    let r = (iterations * 9.0) as usize;
    let g = (iterations * 7.0) as usize;
    let b = (iterations * 5.0) as usize;
    Rgb::new((r % 255) as u8, (g % 255) as u8, (b % 255) as u8)
}

/// Simple gradient coloring with black interior (#2) using [`MAX_DIVERGENCE_ITER`].
#[must_use]
pub fn simple_color_2(iter: f64) -> Rgb {
    simple_color_2_with_max_iter(iter, MAX_DIVERGENCE_ITER)
}

/// Simple gradient coloring with black interior (#2) and explicit `max_iter`.
#[must_use]
pub fn simple_color_2_with_max_iter(iter: f64, max_iter: usize) -> Rgb {
    if iter >= max_iter as f64 {
        Rgb::new(0, 0, 0)
    } else {
        let r = ((iter * 16.0) as usize % 255) as u8;
        let g_raw = iter.clamp(255.0, 255.0) as usize;
        let g = ((g_raw * 7) % 255) as u8;
        let b = ((iter * 9.0) as usize % 255) as u8;
        Rgb::new(r, g, b)
    }
}

/// High-frequency modulo coloring with black interior (#3) using [`MAX_DIVERGENCE_ITER`].
#[must_use]
pub fn simple_color_3(iter: f64) -> Rgb {
    simple_color_3_with_max_iter(iter, MAX_DIVERGENCE_ITER)
}

/// High-frequency modulo coloring with black interior (#3) and explicit `max_iter`.
#[must_use]
pub fn simple_color_3_with_max_iter(iter: f64, max_iter: usize) -> Rgb {
    if iter >= max_iter as f64 {
        Rgb::new(0, 0, 0)
    } else {
        let r = ((iter * 255.0) as usize % 255) as u8;
        let g = ((iter * 511.0) as usize % 255) as u8;
        let b = ((iter * 1023.0) as usize % 255) as u8;
        Rgb::new(r, g, b)
    }
}

/// Power-interpolates between two colors `c1` and `c2` across range `[m1, m2]`.
#[must_use]
pub fn color_up_down(
    up: bool,
    m: f64,
    m1: f64,
    m2: f64,
    power: f32,
    c1: Rgb,
    c2: Rgb,
) -> Rgb {
    let s = (m as f32 - m1 as f32) / (m2 as f32 - m1 as f32);

    let t = if up {
        s.powf(power)
    } else {
        (1.0 - s).powf(power)
    };

    let r = ((1.0 - t) * c1.r as f32 + t * c2.r as f32).round() as u8;
    let g = ((1.0 - t) * c1.g as f32 + t * c2.g as f32).round() as u8;
    let b = ((1.0 - t) * c1.b as f32 + t * c2.b as f32).round() as u8;

    Rgb::new(r, g, b)
}

/// Piecewise range-interpolated coloring using [`MAX_DIVERGENCE_ITER`].
#[must_use]
pub fn range_color(iter: f64) -> Rgb {
    range_color_with_max_iter(iter, MAX_DIVERGENCE_ITER)
}

/// Piecewise range-interpolated coloring scaled proportionally to `max_iter`.
#[must_use]
pub fn range_color_with_max_iter(iter: f64, max_iter: usize) -> Rgb {
    struct RangeColor {
        to_frac: f64,
        direction: bool,
        end_color: Rgb,
    }
    let scale = max_iter.max(1) as f64;
    let mut previous_start: f64 = 0.0;
    let mut previous_color = Rgb::new(255, 0, 0);

    #[rustfmt::skip]
    static RANGES: [RangeColor; 2] = [
        RangeColor { to_frac: 0.4, direction: false, end_color: Rgb::new(0, 255, 0) },
        RangeColor { to_frac: 0.8, direction: false, end_color: Rgb::new(0, 0, 255) },
    ];

    let power: f32 = 0.75;

    RANGES
        .iter()
        .find_map(|range| {
            let start = previous_start;
            let end = range.to_frac * scale;
            if iter >= start && iter < end {
                Some(color_up_down(
                    range.direction,
                    iter,
                    start,
                    end,
                    power,
                    previous_color,
                    range.end_color,
                ))
            } else {
                previous_start = end;
                previous_color = range.end_color;
                None
            }
        })
        .unwrap_or(Rgb::new(0, 0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_algorithms_return_valid_rgb_and_black_interior_for_smooth() {
        assert_eq!(smooth_color(MAX_DIVERGENCE_ITER as f64), Rgb::new(0, 0, 0));
        assert_eq!(simple_color_2(MAX_DIVERGENCE_ITER as f64), Rgb::new(0, 0, 0));
        assert_eq!(simple_color_3(MAX_DIVERGENCE_ITER as f64), Rgb::new(0, 0, 0));
        assert_eq!(range_color(999.0), Rgb::new(0, 0, 0));

        for alg in 0..COLORING_COUNT {
            assert_ne!(get_color_name(alg), "black");
            let _ = color_for_iteration(alg, 42.5);
        }
    }

    #[test]
    fn histogram_coloring_handles_all_interior_points_without_nan() {
        let wnd = WndRect::with_val(0, 2, 0, 2);
        let pts = vec![
            MandelbrotPoint { window_coord: (0, 0), iterations: MAX_DIVERGENCE_ITER as f64 },
            MandelbrotPoint { window_coord: (1, 0), iterations: MAX_DIVERGENCE_ITER as f64 },
            MandelbrotPoint { window_coord: (0, 1), iterations: MAX_DIVERGENCE_ITER as f64 },
            MandelbrotPoint { window_coord: (1, 1), iterations: MAX_DIVERGENCE_ITER as f64 },
        ];
        let out = histogram_coloring_1(&wnd, &pts);
        assert!(out.iter().all(|p| p.iterations.is_finite()));
    }
}
