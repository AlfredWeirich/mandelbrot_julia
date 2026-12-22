use clap::Parser;
use mandelbrot_julia::number::Float;
use std::fs::File;
use std::io::{BufRead, BufReader};

pub mod constants;
use constants::{ASPECT_RATIO, COORD_FILE, PRECISION};

use mandelbrot_julia::fractal::world_slice;
use mandelbrot_julia::geometry::{MandelbrotPoint, WndRect, WrldRect};
use mandelbrot_julia::renderer::color_drawbuffer;
use mandelbrot_julia::storage::create_or_use_directory;

#[allow(unused_imports)]
use mandelbrot_julia::coloring::{histogram_coloring_1, simple_color_1, simple_color_2};

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Cli {
    /// Set width of the image to create
    #[arg(long, short = 'w', default_value_t = 1000)]
    width: usize,

    /// The directory to store pictures and world coordinates (must be provided)
    #[arg(long, short='d', default_value_t = String::from("./"))]
    directory: String,

    /// The file name of the coordinates
    #[arg(long, short='c', default_value_t = String::from(COORD_FILE))]
    world_file: String,
}

pub fn main() -> Result<(), String> {
    let mut angle: f64 = 0.0; // Rotation angle in degrees

    let args = Cli::parse();

    let save_dir = args.directory;
    create_or_use_directory(&save_dir).expect("create or use save_dir");

    let window_width: usize = args.width;
    let window_height = (window_width as f32 / ASPECT_RATIO) as usize;
    println!("Generate image: {}x{}", window_width, window_height);

    let file = File::open(format!("{}/{}", save_dir, args.world_file)).expect("open world file");
    let reader = BufReader::new(file);
    let mut lines = reader.lines();
    let x1 = lines.next().unwrap().expect("read x1");
    let y1 = lines.next().unwrap().expect("read y1");
    let x2 = lines.next().unwrap().expect("read x2");
    let y2 = lines.next().unwrap().expect("read y2");
    if let Some(Ok(stored_angle)) = lines.next() {
        angle = stored_angle.parse::<f64>().expect("Convert angle to f64");
    }

    // world rect
    let world = WrldRect::with_val(
        Float::with_val(PRECISION, Float::parse(x1).expect("parse x_start")),
        Float::with_val(PRECISION, Float::parse(x2).expect("parse x_end")),
        Float::with_val(PRECISION, Float::parse(y1).expect("parse y_start")),
        Float::with_val(PRECISION, Float::parse(y2).expect("parse y_end")),
    );

    let window: WndRect = WndRect::with_val(0, window_width, 0, window_height);

    let mut draw_buffer = vec![0u8; window.num_pixels() * 3]; // RGB format, 3 bytes per pixel

    // Calculate points' color

    println!("We Draw x: {:?} ... ", world,);

    let chunk_rows = 32usize;
    let row_starts: Vec<usize> = (0..window.pnt2.y).step_by(chunk_rows).collect();

    use rayon::prelude::*;
    let mandelbrot_points: Vec<MandelbrotPoint> = row_starts
        .into_par_iter()
        .flat_map_iter(|y_start| {
            let y_end = (y_start + chunk_rows).min(window.pnt2.y);
            world_slice(
                y_start,
                y_end,
                window,
                world.clone(),
                angle,
                false,
                (String::new(), String::new()),
            )
        })
        .collect();

    println!("   collected");

    color_drawbuffer(&mandelbrot_points, &mut draw_buffer, &window, 0, false);
    println!(" Saved Picture buffer");
    println!(" Create image file ... ");
    image::save_buffer(
        format!("{}/pic_{}x{}.jpeg", save_dir, window.pnt2.x, window.pnt2.y),
        &draw_buffer,
        window.pnt2.x as u32,
        window.pnt2.y as u32,
        image::ColorType::Rgb8,
    )
    .expect("save png image");

    // // use the tiff feature of image crate
    // image::save_buffer(
    //     "./pic.tiff",
    //     &draw_buffer,
    //     // resized_width as u32,
    //     // resized_height as u32,
    //     window.pnt2.x as u32,
    //     window.pnt2.y as u32,
    //     image::ColorType::Rgb8,
    // )
    // .expect("save tiff image");

    Ok(())
}
