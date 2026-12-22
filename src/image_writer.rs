use std::fs::File;
use std::io::{BufRead, BufReader};

use clap::{ArgAction, Parser, ValueEnum};

use mandelbrot_julia::coloring::get_color_name;
use mandelbrot_julia::constants::{ASPECT_RATIO, COORD_FILE, PRECISION};
use mandelbrot_julia::engine::compute_fractal_points;
use mandelbrot_julia::geometry::{WndRect, WrldRect};
use mandelbrot_julia::number::Float;
use mandelbrot_julia::renderer::color_drawbuffer;
use mandelbrot_julia::storage::create_or_use_directory;

/// Output image file format for the headless renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    /// Lossy JPEG output (`.jpeg`, default for backwards compatibility).
    Jpeg,
    /// Lossless PNG output (`.png`).
    Png,
}

impl OutputFormat {
    /// Returns the file extension matching this format.
    const fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Png => "png",
        }
    }
}

#[derive(Parser, Debug)]
#[command(author, version, about = "Headless high-resolution Mandelbrot & Julia image renderer")]
struct Cli {
    /// Output image width in pixels
    #[arg(long, short = 'w', default_value_t = 1000)]
    width: usize,

    /// Optional output image height in pixels (defaults to width / ASPECT_RATIO)
    #[arg(long, short = 'H')]
    height: Option<usize>,

    /// Directory to store pictures and read world coordinates
    #[arg(long, short = 'd', default_value_t = String::from("./"))]
    directory: String,

    /// File name of the world coordinates
    #[arg(long, short = 'c', default_value_t = String::from(COORD_FILE))]
    world_file: String,

    /// Coloring algorithm index (0=smooth, 1=simple_1, 2=simple_2, 3=simple_3, 4=procedural, 5=range)
    #[arg(long, default_value_t = 0)]
    coloring: u8,

    /// Apply cumulative histogram equalization before coloring
    #[arg(long, action = ArgAction::SetTrue)]
    histogram: bool,

    /// Output image format (`jpeg` or `png`)
    #[arg(long, short = 'f', value_enum, default_value_t = OutputFormat::Jpeg)]
    format: OutputFormat,

    /// Render a Julia set instead of a Mandelbrot set
    #[arg(long, action = ArgAction::SetTrue)]
    is_julia: bool,

    /// Real part of the Julia set constant c (used with --is-julia)
    #[arg(long, default_value_t = String::from("0.285"))]
    julia_cr: String,

    /// Imaginary part of the Julia set constant c (used with --is-julia)
    #[arg(long, default_value_t = String::from("0.01"))]
    julia_ci: String,
}

/// Resolves validated `(width, height)` pixel dimensions from CLI inputs.
fn resolve_dimensions(width: usize, height: Option<usize>) -> (usize, usize) {
    let w = width.max(1);
    let h = height
        .unwrap_or_else(|| (w as f32 / ASPECT_RATIO) as usize)
        .max(1);
    (w, h)
}

fn next_coord(lines: &mut std::io::Lines<BufReader<File>>, label: &str) -> Result<Float, String> {
    let raw = lines
        .next()
        .ok_or_else(|| format!("missing {label} line"))?
        .map_err(|e| format!("failed reading {label}: {e}"))?;
    let parsed = Float::parse(raw).map_err(|_| format!("invalid {label} float"))?;
    Ok(Float::with_val(PRECISION, parsed))
}

fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Cli::parse();
    let save_dir = args.directory;
    create_or_use_directory(&save_dir).map_err(|e| format!("create save_dir: {e}"))?;

    let (window_width, window_height) = resolve_dimensions(args.width, args.height);
    let color_name = get_color_name(args.coloring);
    tracing::info!(
        width = window_width,
        height = window_height,
        coloring = color_name,
        histogram = args.histogram,
        is_julia = args.is_julia,
        format = args.format.extension(),
        "generating high-resolution fractal image"
    );

    let coord_path = format!("{}/{}", save_dir, args.world_file);
    let file = File::open(&coord_path).map_err(|e| format!("open {coord_path}: {e}"))?;
    let mut lines = BufReader::new(file).lines();

    let x1 = next_coord(&mut lines, "x1")?;
    let y1 = next_coord(&mut lines, "y1")?;
    let x2 = next_coord(&mut lines, "x2")?;
    let y2 = next_coord(&mut lines, "y2")?;
    let angle = match lines.next() {
        Some(Ok(stored_angle)) => stored_angle
            .trim()
            .parse::<f64>()
            .map_err(|e| format!("invalid angle: {e}"))?,
        _ => 0.0,
    };

    let world = WrldRect::with_val(x1, x2, y1, y2);
    let window = WndRect::with_val(0, window_width, 0, window_height);
    let mut draw_buffer = vec![0u8; window.num_pixels() * 3];

    let julia_c = (args.julia_cr, args.julia_ci);
    let mandelbrot_points =
        compute_fractal_points(window, &world, angle, args.is_julia, &julia_c);

    let _ = color_drawbuffer(
        &mandelbrot_points,
        &mut draw_buffer,
        &window,
        args.coloring,
        args.histogram,
    );

    let prefix = if args.is_julia { "julia" } else { "pic" };
    let out_path = format!(
        "{save_dir}/{prefix}_{}x{}.{}",
        window.pnt2.x,
        window.pnt2.y,
        args.format.extension()
    );
    image::save_buffer(
        &out_path,
        &draw_buffer,
        window.pnt2.x as u32,
        window.pnt2.y as u32,
        image::ColorType::Rgb8,
    )
    .map_err(|e| format!("save image {out_path}: {e}"))?;

    tracing::info!(path = %out_path, "image written successfully");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_dimensions_uses_aspect_ratio_or_explicit_height() {
        assert_eq!(resolve_dimensions(300, None), (300, 192));
        assert_eq!(resolve_dimensions(1920, Some(1080)), (1920, 1080));
        assert_eq!(resolve_dimensions(0, Some(0)), (1, 1));
    }

    #[test]
    fn output_format_extensions_match_expected_names() {
        assert_eq!(OutputFormat::Jpeg.extension(), "jpeg");
        assert_eq!(OutputFormat::Png.extension(), "png");
    }
}
