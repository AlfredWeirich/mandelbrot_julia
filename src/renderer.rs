use crate::coloring::*;
use crate::geometry::{MandelbrotPoint, WndRect};
use sdl2::pixels::Color;
use sdl2::render::Canvas;
use sdl2::video::Window;

pub fn get_color_name(coloring: u8) -> &'static str {
    match coloring % 6 {
        5 => "range_color",
        1 => "simple_color_1",
        2 => "simple_color_2",
        3 => "simple_color_3",
        4 => "procedural_color",
        0 => "smooth_color",

        _ => "black",
    }
}

pub fn color_drawbuffer(
    mandelbrot_points: &[MandelbrotPoint],
    draw_buffer: &mut [u8],
    window: &WndRect,
    coloring: u8,
    use_histogramm: bool,
) -> String {
    let coloring = coloring % 6;
    let color_name = get_color_name(coloring);
    println!("Coloring: {}", color_name);

    // Get the window width for index computation
    let width = window.pnt2.x;
    let mndl_points = if use_histogramm {
        &histogram_coloring_1(window, mandelbrot_points)
    } else {
        mandelbrot_points
    };

    for mp in mndl_points.iter() {
        // Determine the color based on the number of iterations
        let color = match coloring {
            5 => range_color(mp.iterations),
            1 => simple_color_1(mp.iterations),
            2 => simple_color_2(mp.iterations),
            3 => simple_color_3(mp.iterations),
            4 => procedural_color(mp.iterations),
            0 => smooth_color(mp.iterations),
            _ => Color::RGB(0, 0, 0),
        };

        // Compute the index for the draw buffer
        let x = mp.window_coord.0 as usize;
        let y = mp.window_coord.1 as usize;
        let index = (y * width + x) * 3;

        // Update the draw buffer directly using slices
        draw_buffer[index..index + 3].copy_from_slice(&[color.r, color.g, color.b]);
    }
    color_name.to_string()
}

/// Renders the draw buffer to the canvas using a streaming texture.
///
/// # Arguments:
/// * `canvas` - Mutable reference to the SDL2 canvas.
/// * `draw_buffer` - Slice containing the RGB pixel data to be rendered.
/// * `width` - Width of the texture in pixels.
/// * `height` - Height of the texture in pixels.
pub fn render_drawbuffer(canvas: &mut Canvas<Window>, draw_buffer: &[u8], window: &WndRect) {
    let width = window.pnt2.x;
    let height = window.pnt2.y;
    // Create a streaming texture with the specified dimensions
    let texture_creator = canvas.texture_creator();
    let mut texture = texture_creator
        .create_texture_streaming(
            sdl2::pixels::PixelFormatEnum::RGB24,
            // canvas.default_pixel_format(), ---- das ist falsch
            width as u32,
            height as u32,
        )
        .expect("Failed to create streaming texture");

    // Update the texture with the draw buffer data
    texture
        .update(None, draw_buffer, width * 3)
        .expect("Failed to update texture");

    // texture.with_lock(rect, func);

    // Copy the texture to the canvas
    canvas
        .copy(&texture, None, None)
        .expect("Failed to copy texture to canvas");
}
