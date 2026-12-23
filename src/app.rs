use crate::geometry::{MandelbrotPoint, WndRect, WrldPnt, WrldRect};

pub struct AppState {
    pub world: WrldRect,
    pub angle: f64,
    pub max_iter: usize,
    pub auto_max_iter: bool,
    pub redraw: bool,
    pub dont_resize: bool,
    pub use_histogram: bool,
    pub coloring: u8,
    pub mouse_from: WrldPnt,
    pub resized_window: WndRect,
    pub draw_buffer: Vec<u8>,
    pub mandelbrot_points: Vec<MandelbrotPoint>,
    pub is_julia: bool,
    pub julia_c: (String, String),
    pub julia_center: (f64, f64),
    pub julia_anim_angle: f64,
    pub animate_julia: bool,
    pub julia_anim_pending: bool,
    // If true, save each rendered Julia frame to disk
    pub julia_save_anim: bool,
    // Current frame index for saved animation frames
    pub frame_idx: usize,
    // Julia animation parameters
    pub julia_radius: f64,
    pub julia_angle_step: f64,
}
