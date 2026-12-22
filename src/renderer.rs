use crate::coloring::{color_for_iteration, histogram_coloring_1};
use crate::geometry::{MandelbrotPoint, WndRect};

pub use crate::coloring::get_color_name;

/// Fills an RGB8 pixel buffer (`width * height * 3` bytes) from computed fractal iteration data.
///
/// Returns the name of the applied coloring algorithm.
pub fn color_drawbuffer(
    mandelbrot_points: &[MandelbrotPoint],
    draw_buffer: &mut [u8],
    window: &WndRect,
    coloring: u8,
    use_histogram: bool,
) -> String {
    let color_name = get_color_name(coloring);

    let width = window.pnt2.x;
    let mndl_points = if use_histogram {
        &histogram_coloring_1(window, mandelbrot_points)
    } else {
        mandelbrot_points
    };

    for mp in mndl_points.iter() {
        let color = color_for_iteration(coloring, mp.iterations);
        let x = mp.window_coord.0 as usize;
        let y = mp.window_coord.1 as usize;
        let index = (y * width + x) * 3;
        if index + 2 < draw_buffer.len() {
            draw_buffer[index..index + 3].copy_from_slice(&[color.r, color.g, color.b]);
        }
    }
    color_name.to_string()
}

/// Fills an opaque RGBA8 pixel buffer (`width * height * 4` bytes) from computed fractal
/// iteration data, ready for zero-copy GPU upload (e.g. via `cartesius::RawImage::try_new_rgba`).
///
/// Returns the static name of the applied coloring algorithm.
pub fn color_rgba_buffer(
    mandelbrot_points: &[MandelbrotPoint],
    rgba_buffer: &mut [u8],
    window: &WndRect,
    coloring: u8,
    use_histogram: bool,
) -> &'static str {
    let color_name = get_color_name(coloring);

    let width = window.pnt2.x;
    let mndl_points = if use_histogram {
        &histogram_coloring_1(window, mandelbrot_points)
    } else {
        mandelbrot_points
    };

    for mp in mndl_points.iter() {
        let color = color_for_iteration(coloring, mp.iterations);
        let x = mp.window_coord.0 as usize;
        let y = mp.window_coord.1 as usize;
        let index = (y * width + x) * 4;
        if index + 3 < rgba_buffer.len() {
            rgba_buffer[index..index + 4].copy_from_slice(&[color.r, color.g, color.b, 255]);
        }
    }
    color_name
}
