//! GUI-independent parallel Mandelbrot/Julia computation engine.
//!
//! All types in this module are `Send` so frames can be computed off the UI thread
//! (e.g. via `tokio::task::spawn_blocking`) while keeping generation tracking for
//! discarding stale renders during rapid zoom/resize interactions.

use rayon::prelude::*;

use crate::fractal::fill_world_rows;
use crate::geometry::{MandelbrotPoint, WndRect, WrldRect};
use crate::renderer::{color_drawbuffer, color_rgba_buffer};

/// Scanlines processed per Rayon work chunk (fine granularity improves work-stealing across
/// uneven interior/exterior regions).
const DEFAULT_CHUNK_ROWS: usize = 4;

/// Self-contained specification for computing a single fractal frame.
#[derive(Clone, Debug)]
pub struct RenderRequest {
    /// Monotonic request generation used by UI callers to discard stale results.
    pub generation: u64,
    /// Pixel dimensions of the output buffer.
    pub window: WndRect,
    /// Complex-plane bounding rectangle.
    pub world: WrldRect,
    /// Viewport rotation angle in degrees.
    pub angle: f64,
    /// When `true`, renders a Julia set for `julia_c`; otherwise renders the Mandelbrot set.
    pub is_julia: bool,
    /// Real and imaginary components of the Julia constant `c` as decimal strings.
    pub julia_c: (String, String),
    /// Active coloring algorithm index.
    pub coloring: u8,
    /// Whether to apply cumulative histogram equalization before coloring.
    pub use_histogram: bool,
}

/// Result of computing a fractal frame in tightly packed RGB8 format (`width * height * 3`).
pub struct RenderOutput {
    /// Generation copied from the originating [`RenderRequest`].
    pub generation: u64,
    /// Pixel dimensions of `rgb_buffer`.
    pub window: WndRect,
    /// Per-pixel escape-time iteration counts (kept for instant recoloring & serialization).
    pub points: Vec<MandelbrotPoint>,
    /// Tightly packed RGB8 pixel buffer (`width * height * 3` bytes).
    pub rgb_buffer: Vec<u8>,
    /// Name of the coloring algorithm applied.
    pub color_name: &'static str,
}

/// Result of computing a fractal frame in opaque RGBA8 format (`width * height * 4`),
/// suitable for zero-copy GPU texture upload via `cartesius::RawImage::try_new_rgba`.
pub struct RgbaRenderOutput {
    /// Generation copied from the originating [`RenderRequest`].
    pub generation: u64,
    /// Pixel dimensions of `rgba_buffer`.
    pub window: WndRect,
    /// Per-pixel escape-time iteration counts (kept for instant recoloring & serialization).
    pub points: Vec<MandelbrotPoint>,
    /// Tightly packed opaque RGBA8 pixel buffer (`width * height * 4` bytes).
    pub rgba_buffer: Vec<u8>,
    /// Name of the coloring algorithm applied.
    pub color_name: &'static str,
}

impl std::fmt::Debug for RenderOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderOutput")
            .field("generation", &self.generation)
            .field("window", &self.window)
            .field("points_len", &self.points.len())
            .field("rgb_bytes", &self.rgb_buffer.len())
            .field("color_name", &self.color_name)
            .finish()
    }
}

impl std::fmt::Debug for RgbaRenderOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RgbaRenderOutput")
            .field("generation", &self.generation)
            .field("window", &self.window)
            .field("points_len", &self.points.len())
            .field("rgba_bytes", &self.rgba_buffer.len())
            .field("color_name", &self.color_name)
            .finish()
    }
}

/// Computes all per-pixel escape-time iteration values in parallel across Rayon worker threads
/// directly into a single row-major allocation (zero intermediate per-chunk vectors).
#[must_use]
pub fn compute_fractal_points(
    window: WndRect,
    world: &WrldRect,
    angle: f64,
    is_julia: bool,
    julia_c: &(String, String),
) -> Vec<MandelbrotPoint> {
    let width = window.pnt2.x;
    let height = window.pnt2.y;
    if width == 0 || height == 0 {
        return Vec::new();
    }

    let mut points = vec![
        MandelbrotPoint {
            window_coord: (0, 0),
            iterations: 0.0,
        };
        width * height
    ];

    let chunk_pixels = width * DEFAULT_CHUNK_ROWS;
    points
        .par_chunks_mut(chunk_pixels)
        .enumerate()
        .for_each(|(chunk_idx, chunk)| {
            let y_start = chunk_idx * DEFAULT_CHUNK_ROWS;
            let rows_in_chunk = chunk.len() / width;
            let y_end = (y_start + rows_in_chunk).min(height);
            fill_world_rows(
                y_start,
                y_end,
                window,
                world,
                angle,
                is_julia,
                julia_c,
                chunk,
            );
        });

    points
}

/// Computes escape-time points and colors them into an RGB8 buffer (`width * height * 3`).
#[must_use]
pub fn compute_fractal(req: RenderRequest) -> RenderOutput {
    let points = compute_fractal_points(
        req.window,
        &req.world,
        req.angle,
        req.is_julia,
        &req.julia_c,
    );
    let mut rgb_buffer = vec![0u8; req.window.num_pixels() * 3];
    let _ = color_drawbuffer(
        &points,
        &mut rgb_buffer,
        &req.window,
        req.coloring,
        req.use_histogram,
    );
    let color_name = crate::coloring::get_color_name(req.coloring);

    RenderOutput {
        generation: req.generation,
        window: req.window,
        points,
        rgb_buffer,
        color_name,
    }
}

/// Computes escape-time points and colors them directly into an opaque RGBA8 buffer
/// (`width * height * 4`) ready for zero-copy GPU upload.
#[must_use]
pub fn compute_fractal_rgba(req: RenderRequest) -> RgbaRenderOutput {
    let points = compute_fractal_points(
        req.window,
        &req.world,
        req.angle,
        req.is_julia,
        &req.julia_c,
    );
    let (rgba_buffer, color_name) =
        recolor_rgba(&points, &req.window, req.coloring, req.use_histogram);

    RgbaRenderOutput {
        generation: req.generation,
        window: req.window,
        points,
        rgba_buffer,
        color_name,
    }
}

/// Recolors previously computed [`MandelbrotPoint`]s directly into a fresh opaque RGBA8 buffer
/// without recomputing escape-time iterations.
#[must_use]
pub fn recolor_rgba(
    points: &[MandelbrotPoint],
    window: &WndRect,
    coloring: u8,
    use_histogram: bool,
) -> (Vec<u8>, &'static str) {
    let mut rgba_buffer = vec![0u8; window.num_pixels() * 4];
    let color_name = color_rgba_buffer(points, &mut rgba_buffer, window, coloring, use_histogram);
    (rgba_buffer, color_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{PRECISION, X_MAX_WORLD, X_MIN_WORLD, Y_MAX_WORLD, Y_MIN_WORLD};
    use crate::number::Float;

    fn sample_request() -> RenderRequest {
        RenderRequest {
            generation: 7,
            window: WndRect::with_val(0, 16, 0, 12),
            world: WrldRect::with_val(
                Float::with_val(PRECISION, X_MIN_WORLD),
                Float::with_val(PRECISION, X_MAX_WORLD),
                Float::with_val(PRECISION, Y_MIN_WORLD),
                Float::with_val(PRECISION, Y_MAX_WORLD),
            ),
            angle: 0.0,
            is_julia: false,
            julia_c: (String::new(), String::new()),
            coloring: 0,
            use_histogram: false,
        }
    }

    #[test]
    fn compute_fractal_rgb_and_rgba_match_pixel_for_pixel() {
        let req = sample_request();
        let rgb_out = compute_fractal(req.clone());
        let rgba_out = compute_fractal_rgba(req);

        assert_eq!(rgb_out.generation, 7);
        assert_eq!(rgba_out.generation, 7);
        assert_eq!(rgb_out.points.len(), 16 * 12);
        assert_eq!(rgb_out.rgb_buffer.len(), 16 * 12 * 3);
        assert_eq!(rgba_out.rgba_buffer.len(), 16 * 12 * 4);
        assert_eq!(rgb_out.color_name, rgba_out.color_name);

        for i in 0..(16 * 12) {
            assert_eq!(rgba_out.rgba_buffer[i * 4], rgb_out.rgb_buffer[i * 3]);
            assert_eq!(rgba_out.rgba_buffer[i * 4 + 1], rgb_out.rgb_buffer[i * 3 + 1]);
            assert_eq!(rgba_out.rgba_buffer[i * 4 + 2], rgb_out.rgb_buffer[i * 3 + 2]);
            assert_eq!(rgba_out.rgba_buffer[i * 4 + 3], 255);
        }
    }

    #[test]
    fn render_request_and_outputs_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<RenderRequest>();
        assert_send::<RenderOutput>();
        assert_send::<RgbaRenderOutput>();
    }

    #[test]
    #[ignore = "manual release benchmark: cargo test --release --lib bench_render_performance -- --ignored --nocapture"]
    fn bench_render_performance() {
        use std::time::Instant;

        let window = WndRect::with_val(0, 800, 0, 512);
        let default_world = WrldRect::with_val(
            Float::with_val(PRECISION, X_MIN_WORLD),
            Float::with_val(PRECISION, X_MAX_WORLD),
            Float::with_val(PRECISION, Y_MIN_WORLD),
            Float::with_val(PRECISION, Y_MAX_WORLD),
        );
        let antennen_world = WrldRect::with_val(
            Float::with_val(
                PRECISION,
                Float::parse("-1.6746536157508660509111228935574129064074082342769106955038915")
                    .expect("x1"),
            ),
            Float::with_val(
                PRECISION,
                Float::parse("-1.6746536157508660509111228935582017874754373688807240220839877")
                    .expect("x2"),
            ),
            Float::with_val(
                PRECISION,
                Float::parse("-1.0533886865154263179077680737616831334861195505046355910861999e-2")
                    .expect("y1"),
            ),
            Float::with_val(
                PRECISION,
                Float::parse("-1.0533886865154263179077680738304357308857829033256836459193288e-2")
                    .expect("y2"),
            ),
        );

        for (label, world, angle, is_julia, julia_c) in [
            ("default_mandelbrot_800x512", default_world.clone(), 0.0, false, (String::new(), String::new())),
            ("antennen_deep_rot41_800x512", antennen_world, 41.0, false, (String::new(), String::new())),
            ("julia_800x512", default_world, 0.0, true, ("0.285".to_owned(), "0.01".to_owned())),
        ] {
            let mut best_ms = f64::INFINITY;
            let mut checksum = 0.0_f64;
            for _ in 0..3 {
                let req = RenderRequest {
                    generation: 1,
                    window,
                    world: world.clone(),
                    angle,
                    is_julia,
                    julia_c: julia_c.clone(),
                    coloring: 0,
                    use_histogram: false,
                };
                let t0 = Instant::now();
                let out = compute_fractal_rgba(req);
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                if ms < best_ms {
                    best_ms = ms;
                }
                checksum = out.points.iter().map(|p| p.iterations).sum();
            }
            println!("{label}: best={best_ms:.2} ms (iter_sum={checksum:.3})");
        }
    }
}
