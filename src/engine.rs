//! GUI-independent parallel Mandelbrot/Julia computation engine.
//!
//! All types in this module are `Send` so frames can be computed off the UI thread
//! (e.g. via `tokio::task::spawn_blocking`) while keeping generation tracking and cooperative
//! cancellation for discarding stale renders during rapid zoom/resize interactions.

use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;

use crate::constants::MAX_DIVERGENCE_ITER;
use crate::fractal::{
    ComputePrecision, fill_world_rows_f64, fill_world_rows_with_options, select_compute_precision,
};
use crate::geometry::{MandelbrotPoint, WndRect, WrldRect};
use crate::renderer::{color_drawbuffer_with_max_iter, color_rgba_buffer_with_max_iter};

/// Scanlines processed per Rayon work chunk (fine granularity improves work-stealing across
/// uneven interior/exterior regions).
const DEFAULT_CHUNK_ROWS: usize = 4;

/// Downscaling divisor used for coarse-to-fine progressive preview frames (`1/4` per axis = `1/16` pixels).
pub const PREVIEW_DOWNSCALE: usize = 4;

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
    /// Maximum escape-time iteration count per pixel.
    pub max_iter: usize,
    /// When `true`, renders at coarse preview resolution (`1/4` per axis) and upscales the
    /// RGBA8 output to `window` so UI hover/box-select coordinates remain exact while refining.
    pub is_preview: bool,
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
    /// Maximum iteration count used during computation.
    pub max_iter: usize,
    /// Floating-point kernel selected for this frame.
    pub precision: ComputePrecision,
}

/// Result of computing a fractal frame in opaque RGBA8 format (`width * height * 4`),
/// suitable for zero-copy GPU texture upload via `cartesius::RawImage::try_new_rgba`.
pub struct RgbaRenderOutput {
    /// Generation copied from the originating [`RenderRequest`].
    pub generation: u64,
    /// Pixel dimensions of `rgba_buffer`.
    pub window: WndRect,
    /// Per-pixel escape-time iteration counts (empty for coarse preview passes).
    pub points: Vec<MandelbrotPoint>,
    /// Tightly packed opaque RGBA8 pixel buffer (`width * height * 4` bytes).
    pub rgba_buffer: Vec<u8>,
    /// Name of the coloring algorithm applied.
    pub color_name: &'static str,
    /// Maximum iteration count used during computation.
    pub max_iter: usize,
    /// Floating-point kernel selected for this frame.
    pub precision: ComputePrecision,
    /// `true` if this output is an upscaled coarse preview pass awaiting full-res refinement.
    pub is_preview: bool,
}

impl std::fmt::Debug for RenderOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderOutput")
            .field("generation", &self.generation)
            .field("window", &self.window)
            .field("points_len", &self.points.len())
            .field("rgb_bytes", &self.rgb_buffer.len())
            .field("color_name", &self.color_name)
            .field("max_iter", &self.max_iter)
            .field("precision", &self.precision)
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
            .field("max_iter", &self.max_iter)
            .field("precision", &self.precision)
            .field("is_preview", &self.is_preview)
            .finish()
    }
}

/// Returns `true` when rendering `window` with `world` and `max_iter` is heavy enough to benefit
/// from a fast `1/4`-resolution progressive preview pass before the full-resolution render.
#[must_use]
pub fn should_use_progressive_preview(
    window: WndRect,
    world: &WrldRect,
    is_julia: bool,
    julia_c: &(String, String),
    max_iter: usize,
) -> bool {
    let w = window.pnt2.x;
    let h = window.pnt2.y;
    if w < 320 || h < 240 {
        return false;
    }
    let precision = select_compute_precision(world, window, is_julia, julia_c);
    matches!(precision, ComputePrecision::Rug(_))
        || max_iter > 2_000
        || w.saturating_mul(h) > 1_500_000
}

/// Nearest-neighbor upscales an opaque RGBA8 buffer from `(src_w, src_h)` to `(dst_w, dst_h)`.
#[must_use]
pub fn upscale_rgba_nearest(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let mut dst = vec![0u8; dst_w * dst_h * 4];
    for dy in 0..dst_h {
        let sy = (dy * src_h) / dst_h;
        let src_row_base = sy * src_w * 4;
        let dst_row_base = dy * dst_w * 4;
        for dx in 0..dst_w {
            let sx = (dx * src_w) / dst_w;
            let s_idx = src_row_base + sx * 4;
            let d_idx = dst_row_base + dx * 4;
            if s_idx + 4 <= src.len() {
                dst[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
            }
        }
    }
    dst
}

/// Computes all per-pixel escape-time iteration values in parallel across Rayon worker threads
/// using [`MAX_DIVERGENCE_ITER`] and automatic hybrid precision dispatch.
#[must_use]
pub fn compute_fractal_points(
    window: WndRect,
    world: &WrldRect,
    angle: f64,
    is_julia: bool,
    julia_c: &(String, String),
) -> Vec<MandelbrotPoint> {
    compute_fractal_points_with_options(
        window,
        world,
        angle,
        is_julia,
        julia_c,
        MAX_DIVERGENCE_ITER,
        None,
    )
    .map(|(pts, _)| pts)
    .unwrap_or_default()
}

/// Computes all per-pixel escape-time iteration values in parallel across Rayon worker threads
/// directly into a single row-major allocation, supporting explicit `max_iter`, automatic
/// `f64`/`rug` hybrid dispatch, and cooperative cancellation via `cancel`.
///
/// Returns `None` if `cancel` is triggered before computation finishes.
#[must_use]
pub fn compute_fractal_points_with_options(
    window: WndRect,
    world: &WrldRect,
    angle: f64,
    is_julia: bool,
    julia_c: &(String, String),
    max_iter: usize,
    cancel: Option<&AtomicBool>,
) -> Option<(Vec<MandelbrotPoint>, ComputePrecision)> {
    let width = window.pnt2.x;
    let height = window.pnt2.y;
    let max_iter = max_iter.max(1);
    let precision = select_compute_precision(world, window, is_julia, julia_c);

    if width == 0 || height == 0 {
        return Some((Vec::new(), precision));
    }
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return None;
    }

    let mut points = vec![
        MandelbrotPoint {
            window_coord: (0, 0),
            iterations: 0.0,
        };
        width * height
    ];

    let chunk_pixels = width * DEFAULT_CHUNK_ROWS;
    let use_f64_kernel = matches!(precision, ComputePrecision::F64Fast);
    let aborted = AtomicBool::new(false);

    points
        .par_chunks_mut(chunk_pixels)
        .enumerate()
        .for_each(|(chunk_idx, chunk)| {
            if aborted.load(Ordering::Relaxed)
                || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                aborted.store(true, Ordering::Relaxed);
                return;
            }
            let y_start = chunk_idx * DEFAULT_CHUNK_ROWS;
            let rows_in_chunk = chunk.len() / width;
            let y_end = (y_start + rows_in_chunk).min(height);
            let completed = if use_f64_kernel {
                fill_world_rows_f64(
                    y_start,
                    y_end,
                    window,
                    world,
                    angle,
                    is_julia,
                    julia_c,
                    max_iter,
                    cancel,
                    chunk,
                )
            } else {
                fill_world_rows_with_options(
                    y_start,
                    y_end,
                    window,
                    world,
                    angle,
                    is_julia,
                    julia_c,
                    max_iter,
                    cancel,
                    chunk,
                )
            };
            if !completed {
                aborted.store(true, Ordering::Relaxed);
            }
        });

    if aborted.load(Ordering::Relaxed)
        || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
    {
        return None;
    }

    Some((points, precision))
}

/// Computes escape-time points and colors them into an RGB8 buffer (`width * height * 3`).
#[must_use]
pub fn compute_fractal(req: RenderRequest) -> RenderOutput {
    let max_iter = req.max_iter.max(1);
    let (points, precision) = compute_fractal_points_with_options(
        req.window,
        &req.world,
        req.angle,
        req.is_julia,
        &req.julia_c,
        max_iter,
        None,
    )
    .unwrap_or_else(|| (Vec::new(), ComputePrecision::F64Fast));

    let mut rgb_buffer = vec![0u8; req.window.num_pixels() * 3];
    let _ = color_drawbuffer_with_max_iter(
        &points,
        &mut rgb_buffer,
        &req.window,
        req.coloring,
        req.use_histogram,
        max_iter,
    );
    let color_name = crate::coloring::get_color_name(req.coloring);

    RenderOutput {
        generation: req.generation,
        window: req.window,
        points,
        rgb_buffer,
        color_name,
        max_iter,
        precision,
    }
}

/// Computes escape-time points and colors them directly into an opaque RGBA8 buffer
/// (`width * height * 4`) ready for zero-copy GPU upload.
#[must_use]
pub fn compute_fractal_rgba(req: RenderRequest) -> RgbaRenderOutput {
    compute_fractal_rgba_cancellable(req, None)
        .expect("uncancellable fractal render always completes")
}

/// Cancellable variant of [`compute_fractal_rgba`] supporting both full-resolution renders
/// and fast `1/4`-resolution progressive preview passes (upscaled to `req.window`).
///
/// Returns `None` if `cancel` is set while computing.
#[must_use]
pub fn compute_fractal_rgba_cancellable(
    req: RenderRequest,
    cancel: Option<&AtomicBool>,
) -> Option<RgbaRenderOutput> {
    let max_iter = req.max_iter.max(1);

    if req.is_preview {
        let dst_w = req.window.pnt2.x.max(1);
        let dst_h = req.window.pnt2.y.max(1);
        let src_w = (dst_w / PREVIEW_DOWNSCALE).max(64).min(dst_w);
        let src_h = (dst_h / PREVIEW_DOWNSCALE).max(48).min(dst_h);
        let preview_window = WndRect::with_val(0, src_w, 0, src_h);

        let (preview_points, precision) = compute_fractal_points_with_options(
            preview_window,
            &req.world,
            req.angle,
            req.is_julia,
            &req.julia_c,
            max_iter,
            cancel,
        )?;

        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return None;
        }

        let (small_rgba, color_name) = recolor_rgba_with_max_iter(
            &preview_points,
            &preview_window,
            req.coloring,
            req.use_histogram,
            max_iter,
        );
        let rgba_buffer = upscale_rgba_nearest(&small_rgba, src_w, src_h, dst_w, dst_h);

        return Some(RgbaRenderOutput {
            generation: req.generation,
            window: req.window,
            points: Vec::new(),
            rgba_buffer,
            color_name,
            max_iter,
            precision,
            is_preview: true,
        });
    }

    let (points, precision) = compute_fractal_points_with_options(
        req.window,
        &req.world,
        req.angle,
        req.is_julia,
        &req.julia_c,
        max_iter,
        cancel,
    )?;

    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return None;
    }

    let (rgba_buffer, color_name) = recolor_rgba_with_max_iter(
        &points,
        &req.window,
        req.coloring,
        req.use_histogram,
        max_iter,
    );

    Some(RgbaRenderOutput {
        generation: req.generation,
        window: req.window,
        points,
        rgba_buffer,
        color_name,
        max_iter,
        precision,
        is_preview: false,
    })
}

/// Recolors previously computed [`MandelbrotPoint`]s directly into a fresh opaque RGBA8 buffer
/// without recomputing escape-time iterations, using [`MAX_DIVERGENCE_ITER`].
#[must_use]
pub fn recolor_rgba(
    points: &[MandelbrotPoint],
    window: &WndRect,
    coloring: u8,
    use_histogram: bool,
) -> (Vec<u8>, &'static str) {
    recolor_rgba_with_max_iter(points, window, coloring, use_histogram, MAX_DIVERGENCE_ITER)
}

/// Recolors previously computed [`MandelbrotPoint`]s directly into a fresh opaque RGBA8 buffer
/// with an explicit `max_iter` interior threshold.
#[must_use]
pub fn recolor_rgba_with_max_iter(
    points: &[MandelbrotPoint],
    window: &WndRect,
    coloring: u8,
    use_histogram: bool,
    max_iter: usize,
) -> (Vec<u8>, &'static str) {
    let mut rgba_buffer = vec![0u8; window.num_pixels() * 4];
    let color_name = color_rgba_buffer_with_max_iter(
        points,
        &mut rgba_buffer,
        window,
        coloring,
        use_histogram,
        max_iter,
    );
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
            max_iter: MAX_DIVERGENCE_ITER,
            is_preview: false,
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
        assert_eq!(rgb_out.precision, rgba_out.precision);

        for i in 0..(16 * 12) {
            assert_eq!(rgba_out.rgba_buffer[i * 4], rgb_out.rgb_buffer[i * 3]);
            assert_eq!(rgba_out.rgba_buffer[i * 4 + 1], rgb_out.rgb_buffer[i * 3 + 1]);
            assert_eq!(rgba_out.rgba_buffer[i * 4 + 2], rgb_out.rgb_buffer[i * 3 + 2]);
            assert_eq!(rgba_out.rgba_buffer[i * 4 + 3], 255);
        }
    }

    #[test]
    fn cooperative_cancellation_aborts_render_cleanly() {
        let cancel = AtomicBool::new(true);
        let req = sample_request();
        assert!(compute_fractal_rgba_cancellable(req, Some(&cancel)).is_none());
    }

    #[test]
    fn progressive_preview_upscales_to_exact_target_dimensions() {
        let mut req = sample_request();
        req.window = WndRect::with_val(0, 320, 0, 240);
        req.is_preview = true;
        let out = compute_fractal_rgba_cancellable(req, None).expect("preview completes");
        assert!(out.is_preview);
        assert!(out.points.is_empty());
        assert_eq!(out.rgba_buffer.len(), 320 * 240 * 4);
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
            let mut prec = ComputePrecision::F64Fast;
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
                    max_iter: MAX_DIVERGENCE_ITER,
                    is_preview: false,
                };
                let t0 = Instant::now();
                let out = compute_fractal_rgba(req);
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                if ms < best_ms {
                    best_ms = ms;
                }
                checksum = out.points.iter().map(|p| p.iterations).sum();
                prec = out.precision;
            }
            println!("{label} [{prec}]: best={best_ms:.2} ms (iter_sum={checksum:.3})");
        }
    }
}
