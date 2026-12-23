use clap::{ArgAction, Parser, ValueEnum};

use mandelbrot_julia::coloring::get_color_name;
use mandelbrot_julia::constants::{ASPECT_RATIO, COORD_FILE};
use mandelbrot_julia::engine::compute_fractal_points_with_options;
use mandelbrot_julia::geometry::{WndRect, auto_max_iter_for_world, ensure_world_precision};
use mandelbrot_julia::renderer::color_drawbuffer_with_max_iter;
use mandelbrot_julia::storage::{FractalScene, create_or_use_directory, load_scene_or_world};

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

    /// Directory to store pictures and read scene.toml / world_coord.txt
    #[arg(long, short = 'd', default_value_t = String::from("./"))]
    directory: String,

    /// File name of the world coordinates (or a .toml scene file); defaults to scene.toml when present, else world_coord.txt
    #[arg(long, short = 'c', default_value_t = String::from(COORD_FILE))]
    world_file: String,

    /// Coloring algorithm index (0=smooth, 1=simple_1, 2=simple_2, 3=simple_3, 4=procedural, 5=range); defaults to scene.toml or 0
    #[arg(long)]
    coloring: Option<u8>,

    /// Apply cumulative histogram equalization before coloring (overrides scene.toml)
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "no_histogram")]
    histogram: bool,

    /// Disable cumulative histogram equalization even if enabled in scene.toml
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "histogram")]
    no_histogram: bool,

    /// Maximum escape-time iteration count (overrides scene.toml)
    #[arg(long)]
    max_iter: Option<usize>,

    /// Automatically scale max iterations from zoom depth (overrides scene.toml)
    #[arg(long, action = ArgAction::SetTrue)]
    auto_max_iter: bool,

    /// Output image format (`jpeg` or `png`)
    #[arg(long, short = 'f', value_enum, default_value_t = OutputFormat::Jpeg)]
    format: OutputFormat,

    /// Render a Julia set instead of a Mandelbrot set (overrides scene.toml)
    #[arg(long, action = ArgAction::SetTrue)]
    is_julia: bool,

    /// Real part of the Julia set constant c (overrides scene.toml)
    #[arg(long)]
    julia_cr: Option<String>,

    /// Imaginary part of the Julia set constant c (overrides scene.toml)
    #[arg(long)]
    julia_ci: Option<String>,
}

/// Effective rendering parameters resolved from a loaded [`FractalScene`] plus CLI overrides.
#[derive(Debug, PartialEq)]
struct ResolvedRenderParams {
    coloring: u8,
    use_histogram: bool,
    max_iter: usize,
    is_julia: bool,
    julia_c: (String, String),
}

/// Resolves validated `(width, height)` pixel dimensions from CLI inputs.
fn resolve_dimensions(width: usize, height: Option<usize>) -> (usize, usize) {
    let w = width.max(1);
    let h = height
        .unwrap_or_else(|| (w as f32 / ASPECT_RATIO) as usize)
        .max(1);
    (w, h)
}

/// Merges loaded [`FractalScene`] metadata with explicit CLI overrides.
fn resolve_scene_params(
    scene: &FractalScene,
    args: &Cli,
    auto_iter_value: usize,
) -> ResolvedRenderParams {
    let coloring = args.coloring.unwrap_or(scene.coloring);
    let use_histogram = if args.histogram {
        true
    } else if args.no_histogram {
        false
    } else {
        scene.use_histogram
    };
    let max_iter = if let Some(explicit) = args.max_iter {
        explicit.max(1)
    } else if args.auto_max_iter || scene.auto_max_iter {
        auto_iter_value.max(1)
    } else {
        scene.max_iter.max(1)
    };
    let is_julia = args.is_julia || scene.is_julia;
    let julia_c = (
        args.julia_cr
            .clone()
            .unwrap_or_else(|| scene.julia_cr.clone()),
        args.julia_ci
            .clone()
            .unwrap_or_else(|| scene.julia_ci.clone()),
    );

    ResolvedRenderParams {
        coloring,
        use_histogram,
        max_iter,
        is_julia,
        julia_c,
    }
}

fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Cli::parse();
    let save_dir = args.directory.clone();
    create_or_use_directory(&save_dir).map_err(|e| format!("create save_dir: {e}"))?;

    let (scene, loaded_path) = load_scene_or_world(&save_dir, &args.world_file)
        .map_err(|e| format!("load scene/world from {save_dir}: {e}"))?;
    let mut world = scene
        .to_world_rect()
        .map_err(|e| format!("parse world bounds from {loaded_path}: {e}"))?;
    let angle = scene.angle;

    let (window_width, window_height) = resolve_dimensions(args.width, args.height);
    let window = WndRect::with_val(0, window_width, 0, window_height);
    let _ = ensure_world_precision(&mut world, window);
    let auto_iter_value = auto_max_iter_for_world(&world);
    let resolved = resolve_scene_params(&scene, &args, auto_iter_value);

    let color_name = get_color_name(resolved.coloring);
    tracing::info!(
        source = %loaded_path,
        width = window_width,
        height = window_height,
        max_iter = resolved.max_iter,
        coloring = color_name,
        histogram = resolved.use_histogram,
        is_julia = resolved.is_julia,
        format = args.format.extension(),
        "generating high-resolution fractal image"
    );

    let mut draw_buffer = vec![0u8; window.num_pixels() * 3];
    let (mandelbrot_points, precision) = compute_fractal_points_with_options(
        window,
        &world,
        angle,
        resolved.is_julia,
        &resolved.julia_c,
        resolved.max_iter,
        None,
    )
    .ok_or_else(|| "fractal computation unexpectedly cancelled".to_owned())?;

    let _ = color_drawbuffer_with_max_iter(
        &mandelbrot_points,
        &mut draw_buffer,
        &window,
        resolved.coloring,
        resolved.use_histogram,
        resolved.max_iter,
    );

    let prefix = if resolved.is_julia { "julia" } else { "pic" };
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

    tracing::info!(path = %out_path, engine = %precision, "image written successfully");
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

    #[test]
    fn scene_params_inherit_from_scene_and_respect_cli_overrides() {
        let scene = FractalScene {
            x1: "-2".to_owned(),
            y1: "-1".to_owned(),
            x2: "0.5".to_owned(),
            y2: "1".to_owned(),
            angle: 15.0,
            max_iter: 4000,
            auto_max_iter: false,
            coloring: 4,
            use_histogram: true,
            is_julia: true,
            julia_cr: "0.3".to_owned(),
            julia_ci: "-0.02".to_owned(),
        };

        let inherited_cli = Cli::try_parse_from(["image", "-d", "./demo"]).expect("parse");
        let inherited = resolve_scene_params(&scene, &inherited_cli, 6000);
        assert_eq!(inherited.coloring, 4);
        assert!(inherited.use_histogram);
        assert_eq!(inherited.max_iter, 4000);
        assert!(inherited.is_julia);
        assert_eq!(inherited.julia_c, ("0.3".to_owned(), "-0.02".to_owned()));

        let override_cli = Cli::try_parse_from([
            "image",
            "--coloring",
            "0",
            "--no-histogram",
            "--max-iter",
            "8000",
        ])
        .expect("parse");
        let overridden = resolve_scene_params(&scene, &override_cli, 6000);
        assert_eq!(overridden.coloring, 0);
        assert!(!overridden.use_histogram);
        assert_eq!(overridden.max_iter, 8000);
    }
}
