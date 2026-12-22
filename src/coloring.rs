use crate::constants::MAX_DIVERGENCE_ITER;
use crate::geometry::{MandelbrotPoint, WndRect};
use sdl2::pixels::Color;

pub fn histogram_coloring_1(
    resized_window: &WndRect,
    mandelbrot_points: &[MandelbrotPoint],
) -> Vec<MandelbrotPoint> {
    // Step 1: Create a histogram of iteration counts
    let mut histogram = vec![0u32; MAX_DIVERGENCE_ITER + 1];
    let mut iterations_map = vec![vec![0u32; resized_window.pnt2.y]; resized_window.pnt2.x];

    for (x, column) in iterations_map
        .iter_mut()
        .enumerate()
        .take(resized_window.pnt2.x)
    {
        for (y, value) in column.iter_mut().enumerate().take(resized_window.pnt2.y) {
            let index = y * resized_window.pnt2.x + x;
            if index < mandelbrot_points.len() {
                let iter_count = mandelbrot_points[index].iterations.floor() as usize;
                *value = iter_count as u32; // Update the `iterations_map`

                if iter_count < MAX_DIVERGENCE_ITER {
                    histogram[iter_count] += 1;
                }
            }
        }
    }

    // Step 2: Calculate cumulative distribution
    let mut total = 0;

    for hist_value in histogram.iter().take(MAX_DIVERGENCE_ITER) {
        total += hist_value;
    }

    let mut cumulative_histogram = vec![0u32; MAX_DIVERGENCE_ITER + 1];
    let mut cumulative_sum = 0;
    for i in 0..MAX_DIVERGENCE_ITER {
        cumulative_sum += histogram[i];
        cumulative_histogram[i] = cumulative_sum;
    }

    let mut new_points = mandelbrot_points.to_vec(); // Clone the input points

    for (x, column) in iterations_map
        .iter()
        .enumerate()
        .take(resized_window.pnt2.x)
    {
        for (y, &iter_count) in column.iter().enumerate().take(resized_window.pnt2.y) {
            let index = y * resized_window.pnt2.x + x;

            if index < mandelbrot_points.len() {
                let iterations = if iter_count == MAX_DIVERGENCE_ITER as u32 {
                    MAX_DIVERGENCE_ITER as f64
                } else {
                    // Normalize based on cumulative distribution to create smooth gradient
                    let hue =
                        255.0 * (cumulative_histogram[iter_count as usize] as f64 / total as f64);
                    hue
                };

                new_points[index].iterations = iterations;
            }
        }
    }
    new_points
}

pub fn histogram_coloring_2(resized_window: &WndRect, mandelbrot_points: &mut [MandelbrotPoint]) {
    // // Step 1: Create a histogram of iteration counts
    let mut num_iterations_per_pixel = vec![0u32; MAX_DIVERGENCE_ITER + 1];

    for x in 0..resized_window.pnt2.x {
        for y in 0..resized_window.pnt2.y {
            let index = y * resized_window.pnt2.x + x;

            let i = mandelbrot_points[index].iterations.floor() as usize;
            if i <= MAX_DIVERGENCE_ITER {
                num_iterations_per_pixel[i] += 1;
            }
        }
    }

    // Step 2: Calculate cumulative distribution

    let mut total = 0;

    for val in num_iterations_per_pixel.iter().take(MAX_DIVERGENCE_ITER) {
        total += val;
    }
    // Step 3: Color pixels based on cumulative histogram
    let mut hue = vec![vec![0f32; resized_window.pnt2.y]; resized_window.pnt2.x];

    for (x, column) in hue.iter_mut().enumerate().take(resized_window.pnt2.x) {
        for (y, hue_value) in column.iter_mut().enumerate().take(resized_window.pnt2.y) {
            let index = y * resized_window.pnt2.x + x;

            if index < mandelbrot_points.len() {
                let iteration = mandelbrot_points[index].iterations.floor() as usize;

                // Compute hue value
                *hue_value = (0..iteration)
                    .map(|i| num_iterations_per_pixel[i] as f32 / total as f32)
                    .sum::<f32>()
                    * 768.0;

                // Update the Mandelbrot point's iterations
                mandelbrot_points[index].iterations = *hue_value as f64;
            }
        }
    }
}

#[allow(dead_code)]
pub fn smooth_color(iterations: f64) -> Color {
    // 1. Direkter Cast auf f32. Farbwerte brauchen keine f64-Präzision,
    // f32-ALU-Operationen sind oft minimal schneller.
    let iter_f32 = iterations as f32;

    // Konstante Evaluierung zur Compile-Zeit (falls MAX_DIVERGENCE_ITER eine Konstante ist)
    if iter_f32 >= MAX_DIVERGENCE_ITER as f32 {
        return Color::RGB(0, 0, 0);
    }

    let hue = (iter_f32 * 0.05).fract();

    // 2. Den Faktor (hue * 6.0) nur einmal berechnen
    let h6 = hue * 6.0;

    let s = 0.8;
    let v = 1.0;

    // 3. Die Shader-Logik kompakt formuliert
    let r = (h6 - 3.0).abs() - 1.0;
    let g = 2.0 - (h6 - 2.0).abs();
    let b = 2.0 - (h6 - 4.0).abs();

    // 4. clamp und mix in einem Rutsch.
    // Der Compiler inlines diese Operationen gnadenlos.
    let final_r = v * (1.0 - s + s * r.clamp(0.0, 1.0));
    let final_g = v * (1.0 - s + s * g.clamp(0.0, 1.0));
    let final_b = v * (1.0 - s + s * b.clamp(0.0, 1.0));

    Color::RGB(
        (final_r * 255.0) as u8,
        (final_g * 255.0) as u8,
        (final_b * 255.0) as u8,
    )
}

#[allow(dead_code)]
pub fn procedural_color(iterations: f64) -> Color {
    // println!("procedural_color");
    let hue = (iterations as f32 / MAX_DIVERGENCE_ITER as f32) * 360.0;
    let r = (hue.sin() * 127.0 + 90.0) as u8;
    let g = (hue.sin().cos() * 127.0 + 90.0) as u8;
    let b = ((hue * 1.5).sin() * 127.0 + 90.0) as u8;
    sdl2::pixels::Color::RGB(r, g, b)
}

#[allow(dead_code)]
pub fn simple_color_1(iterations: f64) -> Color {
    // println!("simple_color_1");
    let r = (iterations * 9.0) as usize;
    let g = (iterations * 7.0) as usize;
    let b = (iterations * 5.0) as usize;
    Color::RGB((r % 255) as u8, (g % 255) as u8, (b % 255) as u8) // Use a simple gradient for coloring
}

// Just give a SDL Color based on number iteration for a specific pixel
pub fn simple_color_2(iter: f64) -> Color {
    // println!("simple_color_2");
    if iter >= MAX_DIVERGENCE_ITER as f64 {
        Color::RGB(0, 0, 0) // Colore nero per i punti interni
    } else {
        let r = ((iter * 16.0) as usize % 255) as u8; // Colori graduali per i punti esterni
        let g_raw = iter.clamp(255.0, 255.0) as usize; //min(255, max(255, iter));
        let g = ((g_raw * 7) % 255) as u8;
        let b = ((iter * 9.0) as usize % 255) as u8;
        Color::RGB(r, g, b)
    }
}
pub fn simple_color_3(iter: f64) -> Color {
    // println!("simple_color_3");
    if iter >= MAX_DIVERGENCE_ITER as f64 {
        Color::RGB(0, 0, 0) // Colore nero per i punti interni
    } else {
        let r = ((iter * 255.0) as usize % 255) as u8;
        let g = ((iter * 511.0) as usize % 255) as u8;
        let b = ((iter * 1023.0) as usize % 255) as u8;

        Color::RGB(r, g, b)
    }
}

pub fn color_up_down(
    up: bool,
    m: f64,
    m1: f64,
    m2: f64,
    power: f32,
    c1: Color,
    c2: Color,
) -> Color {
    // s = (m - m1) / (m2 - m1)
    let s = (m as f32 - m1 as f32) / (m2 as f32 - m1 as f32);

    // t = s^power
    let t = if up {
        s.powf(power)
    } else {
        (1.0 - s).powf(power)
    };

    // R = round((1 - t) * R1 + t * R2)
    let r = ((1.0 - t) * c1.r as f32 + t * c2.r as f32).round() as u8;

    // G = round((1 - t) * G1 + t * G2)
    let g = ((1.0 - t) * c1.g as f32 + t * c2.g as f32).round() as u8;

    // B = round((1 - t) * B1 + t * B2)
    let b = ((1.0 - t) * c1.b as f32 + t * c2.b as f32).round() as u8;

    Color::RGB(r, g, b)
}

pub fn range_color(iter: f64) -> Color {
    struct RangeColor {
        to: f64,          // End of the range
        direction: bool,  // true for up, false for down
        end_color: Color, // Color at the end of the range
    }
    let mut previous_start: f64 = 0.0; // Initial start value

    let mut previous_color = Color::RGB(255, 0, 0); // Initial start color
    #[rustfmt::skip]
    static RANGES: [RangeColor; 2] = [
        RangeColor { to: 400.0,       direction: false,   end_color: Color::RGB(0,255,0) },
        RangeColor { to: 800.0,       direction: false,   end_color: Color::RGB(0,0,255) },
    ];

    // println!("Range Color");
    let power: f32 = 0.75;

    let color = RANGES
        .iter()
        .find_map(|range| {
            let start = previous_start;
            let end = range.to;
            if iter >= start && iter < end {
                Some(color_up_down(
                    range.direction,
                    iter,
                    start,
                    end,
                    power,
                    previous_color,
                    range.end_color,
                ))
            } else {
                // Update previous values for the next range
                previous_start = end;
                previous_color = range.end_color;
                None
            }
        })
        .unwrap_or(Color::RGB(0, 0, 0)); // Default color

    color
}
