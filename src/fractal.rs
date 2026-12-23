use crate::constants::{CONVERGENCE_DIFF, EXPLODE_VAL, MAX_CONVERGENCE_ITER, MAX_DIVERGENCE_ITER};
use crate::geometry::{world_from_window, GeometryScratchpad, MandelbrotPoint, WndRect, WrldRect};
use crate::number::{Assign, CompleteRound, Float, assign_square, escape_norm_sq};

/// Conservative safety margin for `f64` interior early-out checks so boundary pixels
/// at arbitrary-precision deep zooms are never falsely classified as interior.
const INTERIOR_SAFETY_MARGIN: f64 = 1e-10;

/// Hält den Arbeitsspeicher für einen Thread bereit, um Heap-Allokationen
/// innerhalb der Pixel-Loops zu eliminieren.
pub struct RenderScratchpad {
    pub zr: Float,
    pub zi: Float,
    pub zr_pow2: Float,
    pub zi_pow2: Float,
    pub tmp: Float,
    pub last_zr: Float,
    pub last_zi: Float,
    pub dzr: Float,
    pub dzi: Float,
    pub prec: u32,
}

impl RenderScratchpad {
    pub fn new(prec: u32) -> Self {
        Self {
            zr: Float::with_val(prec, 0),
            zi: Float::with_val(prec, 0),
            zr_pow2: Float::with_val(prec, 0),
            zi_pow2: Float::with_val(prec, 0),
            tmp: Float::with_val(prec, 0),
            last_zr: Float::with_val(prec, 0),
            last_zi: Float::with_val(prec, 0),
            dzr: Float::with_val(prec, 0),
            dzi: Float::with_val(prec, 0),
            prec,
        }
    }
}

/// Fast O(1) interior check for the main Mandelbrot cardioid and period-2 bulb.
///
/// Uses a conservative margin (`1e-10`) in `f64` so points near the boundary always fall
/// through to the full-precision escape-time loop without any false positives.
#[inline]
#[must_use]
pub fn is_in_cardioid_or_period2_bulb(cr: f64, ci: f64) -> bool {
    let y2 = ci * ci;

    // Main cardioid: q * (q + (x - 1/4)) <= (1/4) * y^2, with q = (x - 1/4)^2 + y^2
    let xm = cr - 0.25;
    let q = xm * xm + y2;
    if q * (q + xm) + INTERIOR_SAFETY_MARGIN < 0.25 * y2 {
        return true;
    }

    // Period-2 bulb: (x + 1)^2 + y^2 <= (1/4)^2 = 0.0625
    let xp1 = cr + 1.0;
    xp1 * xp1 + y2 + INTERIOR_SAFETY_MARGIN < 0.0625
}

// --- ITERATOREN ---

/// Computes smooth escape-time iterations for the Mandelbrot set at `(cr, ci)`.
///
/// Combines an O(1) main-cardioid / period-2-bulb early-out with exact Brent cycle detection
/// (zero allocations, zero false positives) to skip wasted iterations for interior pixels.
pub fn mandelbrot_escape_time(cr: &Float, ci: &Float, s: &mut RenderScratchpad) -> f64 {
    if is_in_cardioid_or_period2_bulb(cr.to_f64(), ci.to_f64()) {
        return MAX_DIVERGENCE_ITER as f64;
    }

    s.zr.assign(0);
    s.zi.assign(0);
    s.last_zr.assign(0);
    s.last_zi.assign(0);

    let explode_f64 = f64::from(EXPLODE_VAL);
    let mut period_step: usize = 0;
    let mut period_limit: usize = 16;

    for iterations in 0..MAX_DIVERGENCE_ITER {
        assign_square(&mut s.zr_pow2, &s.zr);
        assign_square(&mut s.zi_pow2, &s.zi);

        if let Some(r2_f) = escape_norm_sq(&s.zr_pow2, &s.zi_pow2, explode_f64) {
            return iterations as f64 + 1.0 - (r2_f.log2() * 0.5).log2();
        }

        s.tmp.assign(&s.zr * &s.zi);
        s.tmp <<= 1;
        s.zi.assign(&s.tmp + ci);
        s.zr.assign(&s.zr_pow2 - &s.zi_pow2);
        s.zr += cr;

        // Strided exact Brent cycle detection: checking every 8th step reduces comparison
        // overhead by 87.5% while still guaranteeing detection of any period p (at lcm(p, 8)).
        period_step += 1;
        if (period_step & 7) == 0 && s.zr == s.last_zr && s.zi == s.last_zi {
            return MAX_DIVERGENCE_ITER as f64;
        }
        if period_step == period_limit {
            period_step = 0;
            period_limit <<= 1;
            s.last_zr.assign(&s.zr);
            s.last_zi.assign(&s.zi);
        }
    }
    MAX_DIVERGENCE_ITER as f64
}

/// Computes smooth escape-time iterations for a Julia set with constant `(cr, ci)` starting at `(zr0, zi0)`.
///
/// Uses strided exact Brent cycle detection to terminate early on attracting interior orbits.
pub fn julia_iter(
    zr0: &Float,
    zi0: &Float,
    cr: &Float,
    ci: &Float,
    s: &mut RenderScratchpad,
) -> f64 {
    s.zr.assign(zr0);
    s.zi.assign(zi0);
    s.last_zr.assign(zr0);
    s.last_zi.assign(zi0);

    let explode_f64 = f64::from(EXPLODE_VAL);
    let mut period_step: usize = 0;
    let mut period_limit: usize = 16;

    for i in 0..MAX_DIVERGENCE_ITER {
        assign_square(&mut s.zr_pow2, &s.zr);
        assign_square(&mut s.zi_pow2, &s.zi);

        if let Some(r2_f) = escape_norm_sq(&s.zr_pow2, &s.zi_pow2, explode_f64) {
            return i as f64 + 1.0 - (r2_f.log2() * 0.5).log2();
        }

        s.tmp.assign(&s.zr * &s.zi);
        s.tmp <<= 1;
        s.zi.assign(&s.tmp + ci);
        s.zr.assign(&s.zr_pow2 - &s.zi_pow2);
        s.zr += cr;

        period_step += 1;
        if (period_step & 7) == 0 && s.zr == s.last_zr && s.zi == s.last_zi {
            return 0.0;
        }
        if period_step == period_limit {
            period_step = 0;
            period_limit <<= 1;
            s.last_zr.assign(&s.zr);
            s.last_zi.assign(&s.zi);
        }
    }
    0.0
}

pub fn mandelbrot_convergence(cr: &Float, ci: &Float, s: &mut RenderScratchpad) -> usize {
    s.zr.assign(0);
    s.zi.assign(0);
    s.last_zr.assign(0);
    s.last_zi.assign(0);

    let conv_limit_sq = CONVERGENCE_DIFF * CONVERGENCE_DIFF;

    for iterations in 1..=MAX_CONVERGENCE_ITER {
        s.zr_pow2.assign(&s.zr * &s.zr);
        s.zi_pow2.assign(&s.zi * &s.zi);

        s.tmp.assign(&s.zr * &s.zi);
        s.tmp <<= 1;
        s.zi.assign(&s.tmp + ci);
        s.zr.assign(&s.zr_pow2 - &s.zi_pow2);
        s.zr += cr;

        // Diff Check: (zr-last_zr)^2 + (zi-last_zi)^2
        s.tmp.assign(&s.zr - &s.last_zr);
        s.zr_pow2.assign(&s.tmp * &s.tmp); // reuse zr2 as temporary storage for dist_sq
        s.tmp.assign(&s.zi - &s.last_zi);
        s.zr_pow2 += &s.tmp * &s.tmp;

        if s.zr_pow2 < conv_limit_sq {
            return iterations;
        }

        s.last_zr.assign(&s.zr);
        s.last_zi.assign(&s.zi);
    }
    MAX_CONVERGENCE_ITER
}

// --- MAIN RENDER LOGIC ---

/// Computes rows `y_start..y_end` directly into a pre-allocated row-major slice `out`
/// of length `(y_end - y_start) * window.pnt2.x`.
///
/// Uses exact `world_from_window` at the start of each scanline and affine stepping
/// (`x_rot += dx_x`, `y_rot += dy_x`) across columns to avoid per-pixel high-precision
/// divisions and rotation multiplications.
#[allow(clippy::too_many_arguments)]
pub fn fill_world_rows(
    y_start: usize,
    y_end: usize,
    window: WndRect,
    world: &WrldRect,
    angle: f64,
    is_julia: bool,
    julia_c: &(String, String),
    out: &mut [MandelbrotPoint],
) {
    let width = window.pnt2.x;
    let y_end = y_end.min(window.pnt2.y);
    if width == 0 || y_start >= y_end {
        return;
    }

    let prec = world.pnt1.x.prec();
    let (sin_angle, cos_angle) = angle.to_radians().sin_cos();

    // Thread-local scratchpads (single allocation per chunk)
    let mut geo_s = GeometryScratchpad::new(prec);
    let mut render_s = RenderScratchpad::new(prec);
    let mut x_rotated = Float::with_val(prec, 0);
    let mut y_rotated = Float::with_val(prec, 0);

    // Precompute rotation center and per-pixel affine X step in rotated world space:
    // world_from_window(x+1, y) - world_from_window(x, y) = (step_x * cos, -step_x * sin)
    let center_x = Float::with_val(prec, (&world.pnt2.x + &world.pnt1.x).complete(prec) / 2.0);
    let center_y = Float::with_val(prec, (&world.pnt2.y + &world.pnt1.y).complete(prec) / 2.0);
    let step_x = Float::with_val(prec, (&world.pnt2.x - &world.pnt1.x).complete(prec) / width);
    let dx_x = Float::with_val(prec, &step_x * cos_angle);
    let dy_x = Float::with_val(prec, &step_x * -sin_angle);

    let j_c = if is_julia {
        let j_cr = Float::parse(&julia_c.0)
            .ok()
            .map(|p| Float::with_val(prec, p))
            .unwrap_or_else(|| Float::new(prec));
        let j_ci = Float::parse(&julia_c.1)
            .ok()
            .map(|p| Float::with_val(prec, p))
            .unwrap_or_else(|| Float::new(prec));
        Some((j_cr, j_ci))
    } else {
        None
    };

    for (row_offset, y) in (y_start..y_end).enumerate() {
        let row_base = row_offset * width;
        if row_base + width > out.len() {
            break;
        }
        let row = &mut out[row_base..row_base + width];

        // Exact world coordinate at column x = 0 for this scanline
        world_from_window(
            0,
            y as i32,
            &world.pnt2.x,
            &world.pnt1.x,
            &world.pnt2.y,
            &world.pnt1.y,
            &center_x,
            &center_y,
            width,
            window.pnt2.y,
            sin_angle,
            cos_angle,
            &mut x_rotated,
            &mut y_rotated,
            &mut geo_s,
        );

        let y_i32 = y as i32;
        if let Some((ref j_cr, ref j_ci)) = j_c {
            for (x, slot) in row.iter_mut().enumerate() {
                let iterations = julia_iter(&x_rotated, &y_rotated, j_cr, j_ci, &mut render_s);
                *slot = MandelbrotPoint {
                    window_coord: (x as i32, y_i32),
                    iterations,
                };
                x_rotated += &dx_x;
                y_rotated += &dy_x;
            }
        } else {
            for (x, slot) in row.iter_mut().enumerate() {
                let iterations = mandelbrot_escape_time(&x_rotated, &y_rotated, &mut render_s);
                *slot = MandelbrotPoint {
                    window_coord: (x as i32, y_i32),
                    iterations,
                };
                x_rotated += &dx_x;
                y_rotated += &dy_x;
            }
        }
    }
}

/// Computes rows `y_start..y_end` and returns a freshly allocated row-major vector of points.
pub fn world_slice(
    y_start: usize,
    y_end: usize,
    window: WndRect,
    world: WrldRect,
    angle: f64,
    is_julia: bool,
    julia_c: (String, String),
) -> Vec<MandelbrotPoint> {
    let y_end = y_end.min(window.pnt2.y);
    if window.pnt2.x == 0 || y_start >= y_end {
        return Vec::new();
    }
    let mut points = vec![
        MandelbrotPoint {
            window_coord: (0, 0),
            iterations: 0.0,
        };
        window.pnt2.x * (y_end - y_start)
    ];
    fill_world_rows(
        y_start,
        y_end,
        window,
        &world,
        angle,
        is_julia,
        &julia_c,
        &mut points,
    );
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::PRECISION;

    #[test]
    fn cardioid_and_period2_bulb_checks_classify_interior_and_exterior_safely() {
        // Clearly inside main cardioid and period-2 bulb
        assert!(is_in_cardioid_or_period2_bulb(0.0, 0.0));
        assert!(is_in_cardioid_or_period2_bulb(-0.5, 0.0));
        assert!(is_in_cardioid_or_period2_bulb(-1.0, 0.0));
        assert!(is_in_cardioid_or_period2_bulb(-1.1, 0.05));

        // On exact cusp/boundary must return false (conservative safety margin)
        assert!(!is_in_cardioid_or_period2_bulb(0.25, 0.0));
        assert!(!is_in_cardioid_or_period2_bulb(-0.75, 0.0));
        assert!(!is_in_cardioid_or_period2_bulb(-1.25, 0.0));

        // Clearly exterior
        assert!(!is_in_cardioid_or_period2_bulb(0.5, 0.5));
        assert!(!is_in_cardioid_or_period2_bulb(-2.0, 0.0));
    }

    #[test]
    fn brent_cycle_detection_matches_interior_and_exterior_escape_times() {
        let mut s = RenderScratchpad::new(PRECISION);

        // Period-3 bulb center (outside cardioid & period-2 bulb, strictly interior)
        let cr_p3 = Float::with_val(PRECISION, -0.1225611668766536);
        let ci_p3 = Float::with_val(PRECISION, 0.7448617666197442);
        assert!(!is_in_cardioid_or_period2_bulb(cr_p3.to_f64(), ci_p3.to_f64()));
        assert_eq!(
            mandelbrot_escape_time(&cr_p3, &ci_p3, &mut s),
            MAX_DIVERGENCE_ITER as f64
        );

        // Escaping point must still return finite smooth escape count < MAX_DIVERGENCE_ITER
        let cr_out = Float::with_val(PRECISION, 0.5);
        let ci_out = Float::with_val(PRECISION, 0.5);
        let iters = mandelbrot_escape_time(&cr_out, &ci_out, &mut s);
        assert!(iters > 0.0 && iters < MAX_DIVERGENCE_ITER as f64);
    }
}
