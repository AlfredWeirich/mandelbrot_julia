pub const PRECISION: u32 = 128;
pub const X_MIN_WORLD: f32 = -2.;
pub const X_MAX_WORLD: f32 = 0.5;
pub const Y_MIN_WORLD: f32 = -1.0;
pub const Y_MAX_WORLD: f32 = 1.0;
pub const WINDOW_WIDTH: usize = 300;
pub const WINDOW_HEIGHT: usize = 192;
pub const ASPECT_RATIO: f32 = WINDOW_WIDTH as f32 / WINDOW_HEIGHT as f32;

pub const MAX_CONVERGENCE_ITER: usize = 768 * 64;
pub const CONVERGENCE_DIFF: f32 = 0.0001;

pub const MAX_DIVERGENCE_ITER: usize = 1000;
pub const EXPLODE_VAL: f32 = 1000000.0;

// pub const NUM_THREADS: usize = 16;
pub const ZOOM_FACTOR: f32 = 1.5;
pub const WIN_RESIZE_FACTOR: f32 = 2.0;
pub const COORD_FILE: &str = "world_coord.txt";

pub const SOCKET_PATH: &str = "/tmp/mandelbrot_socket";
