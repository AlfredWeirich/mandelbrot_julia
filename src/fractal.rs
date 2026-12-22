use crate::constants::{CONVERGENCE_DIFF, EXPLODE_VAL, MAX_CONVERGENCE_ITER, MAX_DIVERGENCE_ITER};
use crate::geometry::{world_from_window, GeometryScratchpad, MandelbrotPoint, WndRect, WrldRect};
use crate::number::{Assign, CompleteRound, Float};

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

// --- ITERATOREN ---

pub fn mandelbrot_escape_time(cr: &Float, ci: &Float, s: &mut RenderScratchpad) -> f64 {
    s.zr.assign(0);
    s.zi.assign(0);

    for iterations in 0..MAX_DIVERGENCE_ITER {
        s.zr_pow2.assign(&s.zr * &s.zr);
        s.zi_pow2.assign(&s.zi * &s.zi);

        s.tmp.assign(&s.zr_pow2 + &s.zi_pow2);
        if s.tmp > EXPLODE_VAL {
            let r2_f = s.tmp.to_f64();
            return iterations as f64 + 1.0 - (r2_f.log2() * 0.5).log2();
        }

        s.tmp.assign(&s.zr * &s.zi);
        s.tmp <<= 1;
        s.zi.assign(&s.tmp + ci);
        s.zr.assign(&s.zr_pow2 - &s.zi_pow2);
        s.zr += cr;
    }
    MAX_DIVERGENCE_ITER as f64
}

pub fn julia_iter(
    zr0: &Float,
    zi0: &Float,
    cr: &Float,
    ci: &Float,
    s: &mut RenderScratchpad,
) -> f64 {
    // Initialize working vars in the scratchpad from the provided initial z
    s.zr.assign(zr0);
    s.zi.assign(zi0);

    for i in 0..MAX_DIVERGENCE_ITER {
        s.zr_pow2.assign(&s.zr * &s.zr);
        s.zi_pow2.assign(&s.zi * &s.zi);

        s.tmp.assign(&s.zr_pow2 + &s.zi_pow2);
        if s.tmp > EXPLODE_VAL {
            let r2_f = s.tmp.to_f64();
            return i as f64 + 1.0 - (r2_f.log2() * 0.5).log2();
        }

        s.tmp.assign(&s.zr * &s.zi);
        s.tmp <<= 1;
        s.zi.assign(&s.tmp + ci);
        s.zr.assign(&s.zr_pow2 - &s.zi_pow2);
        s.zr += cr;
    }
    0.0 //MAX_DIVERGENCE_ITER as f64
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

pub fn world_slice(
    y_start: usize,
    y_end: usize,
    window: WndRect,
    world: WrldRect,
    angle: f64,
    is_julia: bool,
    julia_c: (String, String),
) -> Vec<MandelbrotPoint> {
    let prec = world.pnt1.x.prec();
    let (sin_angle, cos_angle) = angle.to_radians().sin_cos();

    let y_end = y_end.min(window.pnt2.y);
    let mut mandelbrot_points = Vec::with_capacity(window.pnt2.x * (y_end - y_start));

    // --- SCRATCHPADS & TARGETS (Einmalige Allokation pro Thread-Slice) ---
    let mut geo_s = GeometryScratchpad::new(prec);
    let mut render_s = RenderScratchpad::new(prec);

    // Die Zielvariablen für world_from_window (Reuse in jedem Pixel)
    let mut x_rotated = Float::with_val(prec, 0);
    let mut y_rotated = Float::with_val(prec, 0);

    // Konstanten vorab berechnen
    let center_x = Float::with_val(prec, (&world.pnt2.x + &world.pnt1.x).complete(prec) / 2.0);
    let center_y = Float::with_val(prec, (&world.pnt2.y + &world.pnt1.y).complete(prec) / 2.0);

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

    // --- RENDER LOOP ---
    for x in 0..window.pnt2.x {
        for y in y_start..y_end {
            // 1. Geometrie berechnen (schreibt direkt in x_rotated, y_rotated)
            world_from_window(
                x as i32,
                y as i32,
                &world.pnt2.x,
                &world.pnt1.x,
                &world.pnt2.y,
                &world.pnt1.y,
                &center_x,
                &center_y,
                window.pnt2.x,
                window.pnt2.y,
                sin_angle,
                cos_angle,
                &mut x_rotated,
                &mut y_rotated,
                &mut geo_s,
            );

            // 2. Fraktal-Iteration (nutzt x_rotated/y_rotated als Input)
            let iterations = if let Some((ref j_cr, ref j_ci)) = j_c {
                // Use scratchpad-based julia_iter to avoid per-pixel clones

                julia_iter(&x_rotated, &y_rotated, j_cr, j_ci, &mut render_s)
            } else {
                mandelbrot_escape_time(&x_rotated, &y_rotated, &mut render_s)
            };

            mandelbrot_points.push(MandelbrotPoint {
                window_coord: (x as i32, y as i32),
                iterations,
            });
        }
    }

    mandelbrot_points
}
