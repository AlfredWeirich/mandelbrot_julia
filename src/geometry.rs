// use crate::constants::{X_MAX_WORLD, X_MIN_WORLD, Y_MAX_WORLD, Y_MIN_WORLD};
// use rug::Float;
// use serde::{Deserialize, Serialize};

// pub enum MoveDirection {
//     Up,
//     Down,
//     Left,
//     Right,
// }

// pub fn move_world(direction: MoveDirection, angle: f64, delta: Float, world: &mut WrldRect) {
//     let angle_rad = angle.to_radians();

//     let (dx, dy) = match direction {
//         MoveDirection::Up => (
//             delta.clone() * angle_rad.sin(),
//             delta.clone() * angle_rad.cos(),
//         ),
//         MoveDirection::Down => (
//             -delta.clone() * angle_rad.sin(),
//             -delta.clone() * angle_rad.cos(),
//         ),
//         MoveDirection::Left => (
//             -delta.clone() * angle_rad.cos(),
//             delta.clone() * angle_rad.sin(),
//         ),
//         MoveDirection::Right => (
//             delta.clone() * angle_rad.cos(),
//             -delta.clone() * angle_rad.sin(),
//         ),
//     };

//     world.pnt1.x += dx.clone();
//     world.pnt2.x += dx;
//     world.pnt1.y += dy.clone();
//     world.pnt2.y += dy;
// }

// #[allow(clippy::too_many_arguments)]
// pub fn world_from_window(
//     wnd_x: i32,
//     wnd_y: i32,
//     wrld_max_x: Float,
//     wrld_min_x: Float,
//     wrld_max_y: Float,
//     wrld_min_y: Float,
//     center_x: Float,
//     center_y: Float,
//     wnd_width: usize,
//     wnd_height: usize,
//     sin_angle: f64,
//     cos_angle: f64,
// ) -> (Float, Float) {
//     let prec = wrld_max_x.prec();

//     let wrld_x = wrld_min_x.clone()
//         + (Float::with_val(prec, wnd_x) * (wrld_max_x.clone() - wrld_min_x.clone())
//             / Float::with_val(prec, wnd_width));
//     let wrld_y = wrld_min_y.clone()
//         + (Float::with_val(prec, wnd_y) * (wrld_max_y.clone() - wrld_min_y.clone())
//             / Float::with_val(prec, wnd_height));

//     let translated_x: Float = wrld_x - center_x.clone();
//     let translated_y: Float = wrld_y - center_y.clone();

//     let original_x = translated_x.clone() * cos_angle + translated_y.clone() * sin_angle;
//     let original_y = -translated_x * sin_angle + translated_y * cos_angle;

//     let final_x = original_x + center_x;
//     let final_y = original_y + center_y;

//     (final_x, final_y)
// }

// pub fn zoom_world(
//     mouse_x: i32,
//     mouse_y: i32,
//     world: &mut WrldRect,
//     resized_window: WndRect,
//     zoom_factor: f32,
//     rotation_angle: f64,
// ) {
//     let sin_angle = rotation_angle.to_radians().sin();
//     let cos_angle = rotation_angle.to_radians().cos();

//     let prec = world.pnt1.x.prec();
//     let center_x: Float =
//         (world.pnt2.x.clone() + world.pnt1.x.clone()) / Float::with_val(prec, 2.0);
//     let center_y: Float =
//         (world.pnt2.y.clone() + world.pnt1.y.clone()) / Float::with_val(prec, 2.0);
//     let (corrected_mouse_x, corrected_mouse_y) = world_from_window(
//         mouse_x,
//         mouse_y,
//         world.pnt2.x.clone(),
//         world.pnt1.x.clone(),
//         world.pnt2.y.clone(),
//         world.pnt1.y.clone(),
//         center_x,
//         center_y,
//         resized_window.pnt2.x,
//         resized_window.pnt2.y,
//         sin_angle,
//         cos_angle,
//     );

//     let x_range = (world.pnt2.x.clone() - world.pnt1.x.clone()) / zoom_factor;
//     let y_range = (world.pnt2.y.clone() - world.pnt1.y.clone()) / zoom_factor;

//     world.pnt1.x = corrected_mouse_x.clone() - x_range.clone() / 2.0;
//     world.pnt2.x = corrected_mouse_x + x_range / 2.0;
//     world.pnt1.y = corrected_mouse_y.clone() - y_range.clone() / 2.0;
//     world.pnt2.y = corrected_mouse_y + y_range / 2.0;
// }

// #[derive(PartialEq, Debug, Clone, Serialize, Deserialize)]
// pub struct WrldPnt {
//     pub x: Float,
//     pub y: Float,
//     precision: u32,
// }
// impl WrldPnt {
//     pub fn with_val(precision: u32, x: Float, y: Float) -> Self {
//         Self { precision, x, y }
//     }
//     pub fn set(&mut self, x: Float, y: Float) -> &mut Self {
//         self.x = x;
//         self.y = y;
//         self
//     }
// }

// #[derive(Debug, Clone, Serialize, Deserialize)]
// pub struct WrldRect {
//     pub pnt1: WrldPnt,
//     pub pnt2: WrldPnt,
// }
// impl WrldRect {
//     pub fn with_val(
//         precision: u32,
//         x_start: Float,
//         x_end: Float,
//         y_start: Float,
//         y_end: Float,
//     ) -> Self {
//         Self {
//             pnt1: WrldPnt::with_val(precision, x_start, y_start),
//             pnt2: WrldPnt::with_val(precision, x_end, y_end),
//         }
//     }

//     pub fn reset_world(&mut self) -> &mut Self {
//         let prec = self.pnt1.x.prec();
//         self.pnt1.x = Float::with_val(prec, X_MIN_WORLD);
//         self.pnt2.x = Float::with_val(prec, X_MAX_WORLD);
//         self.pnt1.y = Float::with_val(prec, Y_MIN_WORLD);
//         self.pnt2.y = Float::with_val(prec, Y_MAX_WORLD);
//         self
//     }
// }

// #[derive(Debug, Clone, Copy, Serialize, Deserialize)]
// pub struct WndPnt {
//     pub x: usize,
//     pub y: usize,
// }
// impl WndPnt {
//     pub fn with_val(x: usize, y: usize) -> Self {
//         Self { x, y }
//     }
//     pub fn set(&mut self, x: usize, y: usize) -> &mut Self {
//         self.x = x;
//         self.y = y;
//         self
//     }
// }

// #[derive(Debug, Clone, Copy, Serialize, Deserialize)]
// pub struct WndRect {
//     pub pnt1: WndPnt,
//     pub pnt2: WndPnt,
// }
// impl WndRect {
//     pub fn with_val(x_start: usize, x_end: usize, y_start: usize, y_end: usize) -> Self {
//         Self {
//             pnt1: WndPnt::with_val(x_start, y_start),
//             pnt2: WndPnt::with_val(x_end, y_end),
//         }
//     }

//     pub fn set(&mut self, pnt1: WndPnt, pnt2: WndPnt) -> &mut Self {
//         self.pnt1 = pnt1;
//         self.pnt2 = pnt2;
//         self
//     }
//     pub fn num_pixels(&self) -> usize {
//         self.pnt2.x * self.pnt2.y
//     }
// }

// #[derive(Serialize, Deserialize, Copy, Clone)]
// pub struct MandelbrotPoint {
//     pub window_coord: (i32, i32),
//     pub iterations: f64,
// }

use crate::constants::{
    MAX_DIVERGENCE_ITER, PRECISION, X_MAX_WORLD, X_MIN_WORLD, Y_MAX_WORLD, Y_MIN_WORLD,
};
use crate::number::{
    Assign, CompleteRound, Float, IS_RUG_BACKEND, MAX_DYNAMIC_PRECISION, float_exp, set_float_prec,
};
use serde::{Deserialize, Serialize};

// --- DIRECTION ENUM ---

pub enum MoveDirection {
    Up,
    Down,
    Left,
    Right,
}

// --- SCRATCHPADS FÜR ZERO-ALLOCATION ---

/// Hilfsstruktur, um Zwischenrechnungen in der Geometrie ohne
/// neue Allokationen durchzuführen.
pub struct GeometryScratchpad {
    pub t1: Float,
    pub t2: Float,
    pub t3: Float,
}

impl GeometryScratchpad {
    pub fn new(prec: u32) -> Self {
        Self {
            t1: Float::with_val(prec, 0),
            t2: Float::with_val(prec, 0),
            t3: Float::with_val(prec, 0),
        }
    }
}

// --- CORE GEOMETRY LOGIC ---

/// Transformiert Fenster-Pixelkoordinaten in die komplexe Ebene (World).
/// Nutzt ein Scratchpad und Out-Parameter, um 0 Allokationen pro Aufruf zu garantieren.
#[allow(clippy::too_many_arguments)]
pub fn world_from_window(
    wnd_x: i32,
    wnd_y: i32,
    wrld_max_x: &Float,
    wrld_min_x: &Float,
    wrld_max_y: &Float,
    wrld_min_y: &Float,
    center_x: &Float,
    center_y: &Float,
    wnd_width: usize,
    wnd_height: usize,
    sin_angle: f64,
    cos_angle: f64,
    out_x: &mut Float, // Zielvariable (bereits allokiert)
    out_y: &mut Float, // Zielvariable (bereits allokiert)
    s: &mut GeometryScratchpad,
) {
    // 1. Lineare Interpolation (Window -> World)
    // out_x = min_x + (wnd_x * (max_x - min_x) / width)
    s.t1.assign(wrld_max_x - wrld_min_x);
    s.t1 *= wnd_x;
    s.t1 /= wnd_width;
    out_x.assign(wrld_min_x + &s.t1);

    s.t1.assign(wrld_max_y - wrld_min_y);
    s.t1 *= wnd_y;
    s.t1 /= wnd_height;
    out_y.assign(wrld_min_y + &s.t1);

    // 2. Translation zum Rotationszentrum
    *out_x -= center_x;
    *out_y -= center_y;

    // 3. Rotation (Matrix-Multiplikation)
    // original_x = x*cos + y*sin
    // original_y = -x*sin + y*cos
    s.t1.assign(&*out_x * cos_angle);
    s.t2.assign(&*out_y * sin_angle);
    s.t3.assign(&s.t1 + &s.t2); // Temporäres original_x

    s.t1.assign(&*out_x * -sin_angle);
    s.t2.assign(&*out_y * cos_angle);
    out_y.assign(&s.t1 + &s.t2); // finales original_y

    out_x.assign(&s.t3); // finales original_x

    // 4. Translation zurück vom Zentrum
    *out_x += center_x;
    *out_y += center_y;
}

// --- WORLD MANIPULATION ---

pub fn move_world(direction: MoveDirection, angle: f64, delta: &Float, world: &mut WrldRect) {
    let prec = delta.prec();
    let (sin, cos) = angle.to_radians().sin_cos();

    let mut dx = Float::with_val(prec, 0);
    let mut dy = Float::with_val(prec, 0);

    match direction {
        MoveDirection::Up => {
            dx.assign(delta * sin);
            dy.assign(delta * cos);
        }
        MoveDirection::Down => {
            dx.assign(delta * -sin);
            dy.assign(delta * -cos);
        }
        MoveDirection::Left => {
            dx.assign(delta * -cos);
            dy.assign(delta * sin);
        }
        MoveDirection::Right => {
            dx.assign(delta * cos);
            dy.assign(delta * -sin);
        }
    };

    world.pnt1.x += &dx;
    world.pnt2.x += &dx;
    world.pnt1.y += &dy;
    world.pnt2.y += &dy;
}

pub fn zoom_world(
    mouse_x: i32,
    mouse_y: i32,
    world: &mut WrldRect,
    resized_window: WndRect,
    zoom_factor: f32,
    rotation_angle: f64,
) {
    let prec = world.pnt1.x.prec();
    let (sin_angle, cos_angle) = rotation_angle.to_radians().sin_cos();

    // Temporäre Variablen für die Zoom-Berechnung
    let mut s = GeometryScratchpad::new(prec);
    let center_x = Float::with_val(prec, (&world.pnt2.x + &world.pnt1.x).complete(prec) / 2.0);
    let center_y = Float::with_val(prec, (&world.pnt2.y + &world.pnt1.y).complete(prec) / 2.0);

    let mut mouse_world_x = Float::with_val(prec, 0);
    let mut mouse_world_y = Float::with_val(prec, 0);

    // Wo im Welt-Koordinatensystem liegt die Maus?
    world_from_window(
        mouse_x,
        mouse_y,
        &world.pnt2.x,
        &world.pnt1.x,
        &world.pnt2.y,
        &world.pnt1.y,
        &center_x,
        &center_y,
        resized_window.pnt2.x,
        resized_window.pnt2.y,
        sin_angle,
        cos_angle,
        &mut mouse_world_x,
        &mut mouse_world_y,
        &mut s,
    );

    // Neue Ausdehnung berechnen
    let x_range = Float::with_val(
        prec,
        (&world.pnt2.x - &world.pnt1.x).complete(prec) / zoom_factor,
    );
    let y_range = Float::with_val(
        prec,
        (&world.pnt2.y - &world.pnt1.y).complete(prec) / zoom_factor,
    );

    // Welt um den Mauspunkt neu zentrieren
    let half_x = Float::with_val(prec, &x_range / 2.0);
    let half_y = Float::with_val(prec, &y_range / 2.0);

    world.pnt1.x.assign(&mouse_world_x - &half_x);
    world.pnt2.x.assign(&mouse_world_x + &half_x);
    world.pnt1.y.assign(&mouse_world_y - &half_y);
    world.pnt2.y.assign(&mouse_world_y + &half_y);
}

// --- DATA STRUCTURES ---

#[derive(PartialEq, Debug, Clone, Serialize, Deserialize)]
pub struct WrldPnt {
    pub x: Float,
    pub y: Float,
}

impl WrldPnt {
    pub fn with_val(x: Float, y: Float) -> Self {
        Self { x, y }
    }
    pub fn set(&mut self, x: Float, y: Float) -> &mut Self {
        self.x = x;
        self.y = y;
        self
    }
}

#[derive(PartialEq, Debug, Clone, Serialize, Deserialize)]
pub struct WrldRect {
    pub pnt1: WrldPnt,
    pub pnt2: WrldPnt,
}

impl WrldRect {
    pub fn with_val(x_start: Float, x_end: Float, y_start: Float, y_end: Float) -> Self {
        Self {
            pnt1: WrldPnt::with_val(x_start, y_start),
            pnt2: WrldPnt::with_val(x_end, y_end),
        }
    }

    pub fn reset_world(&mut self) -> &mut Self {
        self.pnt1.x = Float::with_val(PRECISION, X_MIN_WORLD);
        self.pnt2.x = Float::with_val(PRECISION, X_MAX_WORLD);
        self.pnt1.y = Float::with_val(PRECISION, Y_MIN_WORLD);
        self.pnt2.y = Float::with_val(PRECISION, Y_MAX_WORLD);
        self
    }
}

/// Automatically scales MPFR significand precision upward when zooming deeper than the current
/// bit width can accurately resolve across `window` pixels.
///
/// Returns the active bit precision of `world` after any upgrade (no-op on `use_f64`/`use_f32`).
pub fn ensure_world_precision(world: &mut WrldRect, window: WndRect) -> u32 {
    let current_prec = world.pnt1.x.prec();
    if !IS_RUG_BACKEND {
        return current_prec;
    }

    let dx = Float::with_val(current_prec, &world.pnt2.x - &world.pnt1.x);
    let dy = Float::with_val(current_prec, &world.pnt2.y - &world.pnt1.y);
    let min_exp = match (float_exp(&dx), float_exp(&dy)) {
        (Some(ex), Some(ey)) => ex.min(ey),
        (Some(ex), None) => ex,
        (None, Some(ey)) => ey,
        (None, None) => return current_prec,
    };

    let max_dim = window.pnt2.x.max(window.pnt2.y).max(1);
    let pixel_bits = (usize::BITS - max_dim.leading_zeros()).max(10);
    // Require pixel resolution + 40 guard bits below the world span exponent.
    let needed = ((-min_exp).max(0) as u32)
        .saturating_add(pixel_bits)
        .saturating_add(40);
    let target_prec = needed
        .max(PRECISION)
        .div_ceil(64)
        .saturating_mul(64)
        .min(MAX_DYNAMIC_PRECISION);

    if target_prec > current_prec {
        set_float_prec(&mut world.pnt1.x, target_prec);
        set_float_prec(&mut world.pnt2.x, target_prec);
        set_float_prec(&mut world.pnt1.y, target_prec);
        set_float_prec(&mut world.pnt2.y, target_prec);
        tracing::info!(
            from_bits = current_prec,
            to_bits = target_prec,
            "upgraded MPFR world precision for deep zoom"
        );
        target_prec
    } else {
        current_prec
    }
}

/// Computes a smooth, zoom-depth-adapted maximum iteration budget for `world`.
///
/// Starts at [`MAX_DIVERGENCE_ITER`] (`1000`) for the default Mandelbrot bounds and scales
/// monotonically with `log10(zoom_depth)^1.5`, rounded to multiples of `100` and clamped
/// to `[MAX_DIVERGENCE_ITER, 50_000]`.
#[must_use]
pub fn auto_max_iter_for_world(world: &WrldRect) -> usize {
    let prec = world.pnt1.x.prec();
    let dx = Float::with_val(prec, &world.pnt2.x - &world.pnt1.x);
    let dy = Float::with_val(prec, &world.pnt2.y - &world.pnt1.y);
    let span_f64 = dx.to_f64().abs().min(dy.to_f64().abs());

    let zoom_decades = if span_f64.is_finite() && span_f64 > 1e-250 {
        (2.0 / span_f64).max(1.0).log10()
    } else {
        let min_exp = match (float_exp(&dx), float_exp(&dy)) {
            (Some(ex), Some(ey)) => ex.min(ey),
            (Some(ex), None) => ex,
            (None, Some(ey)) => ey,
            (None, None) => return MAX_DIVERGENCE_ITER,
        };
        ((2 - min_exp) as f64 * std::f64::consts::LOG10_2).max(0.0)
    };

    let raw = MAX_DIVERGENCE_ITER as f64 + 200.0 * zoom_decades.powf(1.5);
    let rounded = ((raw / 100.0).round() as usize) * 100;
    rounded.clamp(MAX_DIVERGENCE_ITER, 50_000)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WndPnt {
    pub x: usize,
    pub y: usize,
}
impl WndPnt {
    pub fn with_val(x: usize, y: usize) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WndRect {
    pub pnt1: WndPnt,
    pub pnt2: WndPnt,
}

impl WndRect {
    pub fn with_val(x_start: usize, x_end: usize, y_start: usize, y_end: usize) -> Self {
        Self {
            pnt1: WndPnt {
                x: x_start,
                y: y_start,
            },
            pnt2: WndPnt { x: x_end, y: y_end },
        }
    }
    pub fn set(&mut self, pnt1: WndPnt, pnt2: WndPnt) -> &mut Self {
        self.pnt1 = pnt1;
        self.pnt2 = pnt2;
        self
    }
    pub fn num_pixels(&self) -> usize {
        self.pnt2.x * self.pnt2.y
    }
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone)]
pub struct MandelbrotPoint {
    pub window_coord: (i32, i32),
    pub iterations: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::PRECISION;

    #[test]
    fn world_from_window_maps_center_and_corners_with_and_without_rotation() {
        let min_x = Float::with_val(PRECISION, -2.0);
        let max_x = Float::with_val(PRECISION, 2.0);
        let min_y = Float::with_val(PRECISION, -1.0);
        let max_y = Float::with_val(PRECISION, 1.0);
        let cx = Float::with_val(PRECISION, 0.0);
        let cy = Float::with_val(PRECISION, 0.0);

        let mut out_x = Float::with_val(PRECISION, 0);
        let mut out_y = Float::with_val(PRECISION, 0);
        let mut s = GeometryScratchpad::new(PRECISION);

        // Center pixel maps to (0, 0) regardless of rotation
        let (sin90, cos90) = 90.0_f64.to_radians().sin_cos();
        world_from_window(
            50, 50, &max_x, &min_x, &max_y, &min_y, &cx, &cy, 100, 100, sin90, cos90, &mut out_x,
            &mut out_y, &mut s,
        );
        assert!(out_x.to_f64().abs() < 1e-6);
        assert!(out_y.to_f64().abs() < 1e-6);

        // Top-left pixel (0, 0) with 0° maps to (-2.0, -1.0)
        world_from_window(
            0, 0, &max_x, &min_x, &max_y, &min_y, &cx, &cy, 100, 100, 0.0, 1.0, &mut out_x,
            &mut out_y, &mut s,
        );
        assert!((out_x.to_f64() - (-2.0)).abs() < 1e-6);
        assert!((out_y.to_f64() - (-1.0)).abs() < 1e-6);
    }

    #[test]
    fn move_and_zoom_world_preserve_expected_spans() {
        let mut world = WrldRect::with_val(
            Float::with_val(PRECISION, -2.0),
            Float::with_val(PRECISION, 2.0),
            Float::with_val(PRECISION, -1.0),
            Float::with_val(PRECISION, 1.0),
        );
        let delta = Float::with_val(PRECISION, 0.5);
        move_world(MoveDirection::Right, 0.0, &delta, &mut world);
        assert!((world.pnt1.x.to_f64() - (-1.5)).abs() < 1e-6);
        assert!((world.pnt2.x.to_f64() - 2.5).abs() < 1e-6);

        let wnd = WndRect::with_val(0, 100, 0, 100);
        zoom_world(50, 50, &mut world, wnd, 2.0, 0.0);
        let span_x = world.pnt2.x.to_f64() - world.pnt1.x.to_f64();
        let span_y = world.pnt2.y.to_f64() - world.pnt1.y.to_f64();
        assert!((span_x - 2.0).abs() < 1e-5);
        assert!((span_y - 1.0).abs() < 1e-5);
    }
}
