pub mod app;
pub mod coloring;
pub mod constants;
pub mod fractal;
pub mod geometry;
pub mod number;
pub mod renderer;
pub mod storage;

use geometry::WndRect;
use sdl2::render::Canvas;

pub fn resize_window(
    canvas: &mut Canvas<sdl2::video::Window>,
    resized_window: WndRect,
    factor: f32,
) {
    let resized_width = (resized_window.pnt2.x as f32 * factor) as usize;
    let resized_height = (resized_window.pnt2.y as f32 * factor) as usize;

    canvas
        .window_mut()
        .set_size(resized_width as u32, resized_height as u32)
        .expect("resize window");
}
