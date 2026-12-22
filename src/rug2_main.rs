// see https://www.sekinoworld.com/fractal/coloring.htm

// export LIBRARY_PATH="$LIBRARY_PATH:/opt/homebrew/lib"
// cargo run --release --bin=rug2
// RUSTFLAGS="-C target-cpu=native" cargo run --release --bin rug2 -- --julia-angle-step=0.126 --directory="./tmp" --julia-save-anim

use clap::{ArgAction, Parser};
use mandelbrot_julia::renderer::{color_drawbuffer, render_drawbuffer};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::{Keycode, Mod},
    libc,
    pixels::Color,
    render::Canvas,
    video::Window,
};
use std::os::unix::net::UnixListener;
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    process::Child,
    process::Command,
    thread,
};

use font_kit::family_name::FamilyName;
use font_kit::handle::Handle;
use font_kit::properties::Properties;
use font_kit::source::SystemSource;
use std::path::PathBuf;

pub mod constants;
use constants::{
    ASPECT_RATIO, COORD_FILE, PRECISION, SOCKET_PATH, WINDOW_HEIGHT, WINDOW_WIDTH,
    WIN_RESIZE_FACTOR, X_MAX_WORLD, X_MIN_WORLD, Y_MAX_WORLD, Y_MIN_WORLD, ZOOM_FACTOR,
};
use mandelbrot_julia::geometry::{
    move_world, world_from_window, zoom_world, GeometryScratchpad, MoveDirection, WndPnt, WndRect,
    WrldPnt, WrldRect,
};
use mandelbrot_julia::resize_window;
use mandelbrot_julia::storage::{create_or_use_directory, load_vector_from_file, save_vector_to_file};

#[allow(unused_imports)]
use mandelbrot_julia::coloring::{
    histogram_coloring_1, histogram_coloring_2, procedural_color, simple_color_1, simple_color_2,
    smooth_color,
};
use mandelbrot_julia::fractal::world_slice;
use mandelbrot_julia::number::Float;

#[derive(Parser, Debug)]
#[command(
    author,
    version,
    about = "Compute Mandelbrot and Julia Sets",
    long_about = "
Compute Mandelbrot and Julia Sets.
Key Commands:
- Escape: Quit Programm
- l: Enlarge Window
- s: Shrink Window
- c and C (each with or w/o Ctrl): Rotate world content
- Cursor Keys: Move world content
- a: Rebuild apspect ratio
- r: Reset world coordinates
- R: Load Mandelbrot Data from File
- i: Zoom in world
- o: Zoom out world
- d: Save world coordinates and generate small picture
- D: Save MandelbrotPoints to disk
- h: toggle histogramm coloring
- n: next coloring
- J: toggle Julia set animation and save frames
- MouseButtonLeft: Zoom in
- MouseButtonRight: create Julia set at mouse position
- MouseWheel: Zoom in/out
"
)]
// #[command(group(
//     ArgGroup::new("data")
//         .required(false)
//         .args(&["data_file", "filename"])
// ))]
struct Cli {
    /// Reload world coordinates from world file
    #[arg(long, short = 'r',action = ArgAction::SetTrue)]
    reload: bool,

    /// The directory to store pictures and world coordinates (must be provided)
    #[arg(long, short='d', default_value_t = String::from("./"))]
    directory: String,

    /// The file name of the coordinates
    #[arg(long, short='c', default_value_t = String::from(COORD_FILE))]
    world_file: String,

    /// The file name to save iteration data (MandelbrotPoints)
    #[arg(long, short='D', default_value_t = String::from("world_data"))]
    data_file: String,

    /// Set the zoom factor (default is 1.0)
    #[arg(long, short = 'z', default_value_t = ZOOM_FACTOR)]
    zoom_factor: f32,

    /// Set to true to render a Julia set instead of a Mandelbrot set
    #[arg(long)]
    is_julia: bool,

    /// Real part of the Julia set constant c
    #[arg(long, default_value_t = String::from("0.285"))]
    julia_cr: String,

    /// Imaginary part of the Julia set constant c
    #[arg(long, default_value_t = String::from("0.01"))]
    julia_ci: String,

    /// Radius of the Julia set animation
    #[arg(long, default_value_t = String::from("0.05"))]
    julia_radius: String,

    /// Angle Increment of the Julia set animation
    #[arg(long, default_value_t = String::from("0.025"))]
    julia_angle_step: String,

    /// Save each Julia animation frame to disk (one PNG per rendered frame)
    #[arg(long, action = ArgAction::SetTrue)]
    julia_save_anim: bool,

    /// Set to true to prevent spawning the interactive dialog window
    #[arg(long)]
    no_dialog: bool,
}

use mandelbrot_julia::app::AppState;
// use mandelbrot::geometry::MandelbrotPoint;

pub struct DynamicText<'a> {
    pub content: String,
    pub texture: Option<sdl2::render::Texture<'a>>,
    pub is_dirty: bool,
}

impl<'a> DynamicText<'a> {
    pub fn new(initial: &str) -> Self {
        Self {
            content: initial.to_string(),
            texture: None,
            is_dirty: true,
        }
    }

    pub fn update_text(&mut self, new_text: String) {
        if self.content != new_text {
            self.content = new_text;
            self.is_dirty = true;
        }
    }

    pub fn render_if_dirty(
        &mut self,
        font: &sdl2::ttf::Font,
        texture_creator: &'a sdl2::render::TextureCreator<sdl2::video::WindowContext>,
    ) -> Result<(), String> {
        if self.is_dirty {
            if self.content.trim().is_empty() {
                self.texture = None;
            } else {
                let surface = font
                    .render(&self.content)
                    .blended(sdl2::pixels::Color::RGB(200, 200, 200))
                    .map_err(|e| e.to_string())?;

                let texture = texture_creator
                    .create_texture_from_surface(&surface)
                    .map_err(|e| e.to_string())?;

                self.texture = Some(texture);
            }
            self.is_dirty = false;
        }
        Ok(())
    }
}

pub fn main() -> Result<(), String> {
    let args = Cli::parse();

    let save_dir = args.directory.clone();
    create_or_use_directory(&save_dir).expect("create or use save_dir");

    let mut state = AppState {
        angle: 0.0,
        world: WrldRect::with_val(
            Float::with_val(PRECISION, X_MIN_WORLD),
            Float::with_val(PRECISION, X_MAX_WORLD),
            Float::with_val(PRECISION, Y_MIN_WORLD),
            Float::with_val(PRECISION, Y_MAX_WORLD),
        ),
        redraw: true,
        dont_resize: false,
        use_histogram: false,
        coloring: 0,
        mouse_from: WrldPnt::with_val(
            Float::with_val(PRECISION, X_MIN_WORLD),
            Float::with_val(PRECISION, Y_MIN_WORLD),
        ),
        resized_window: WndRect::with_val(0, WINDOW_WIDTH, 0, WINDOW_HEIGHT),
        draw_buffer: Vec::new(),
        mandelbrot_points: Vec::new(),
        is_julia: args.is_julia,
        julia_center: (
            args.julia_cr.parse().unwrap_or(0.285),
            args.julia_ci.parse().unwrap_or(0.01),
        ),
        julia_c: (args.julia_cr, args.julia_ci),
        julia_anim_angle: 0.0,
        animate_julia: false,
        julia_anim_pending: false,
        julia_radius: args.julia_radius.parse::<f64>().unwrap_or(0.05),
        julia_angle_step: args.julia_angle_step.parse::<f64>().unwrap_or(0.025),
        julia_save_anim: args.julia_save_anim,
        frame_idx: 0,
    };

    if args.reload {
        println!("Reloading world {}/{} ...", save_dir, args.world_file);
        let file =
            File::open(format!("{}/{}", save_dir, args.world_file)).expect("open world file");
        let reader = BufReader::new(file);
        let mut lines = reader.lines();
        let x1 = lines.next().unwrap().expect("read x1");
        let y1 = lines.next().unwrap().expect("read y1");
        let x2 = lines.next().unwrap().expect("read x2");
        let y2 = lines.next().unwrap().expect("read y2");
        if let Some(Ok(stored_angle)) = lines.next() {
            state.angle = stored_angle.parse::<f64>().expect("Convert angle to f64");
        }
        state.world = WrldRect::with_val(
            Float::with_val(PRECISION, Float::parse(x1).expect("parse x_start")),
            Float::with_val(PRECISION, Float::parse(x2).expect("parse x_end")),
            Float::with_val(PRECISION, Float::parse(y1).expect("parse y_start")),
            Float::with_val(PRECISION, Float::parse(y2).expect("parse y_end")),
        );
    }

    state.mouse_from = WrldPnt::with_val(state.world.pnt1.x.clone(), state.world.pnt1.y.clone());

    let zoom_factor = args.zoom_factor;

    // Build sdl window
    let sdl_context = sdl2::init()?;
    let video_subsystem = sdl_context.video()?;
    let title_prefix = if state.is_julia {
        "Julia"
    } else {
        "Mandelbrot"
    };
    let window = video_subsystem
        .window(
            &format!(
                "{} {}x{}",
                title_prefix, state.resized_window.pnt2.x, state.resized_window.pnt2.y
            ),
            state.resized_window.pnt2.x as u32,
            state.resized_window.pnt2.y as u32,
            // resized_width as u32,
            // resized_height as u32,
        )
        .position_centered()
        .resizable()
        .opengl()
        .build()
        .map_err(|e| e.to_string())?;
    let win_id = window.id();

    // build drawing canvas
    let mut canvas: Canvas<Window> = window
        .into_canvas()
        .present_vsync()
        .build()
        .map_err(|e| e.to_string())?;
    canvas.set_draw_color(Color::RGB(0, 0, 0));
    canvas.clear();
    canvas.present();
    // let x=canvas.window_mut().raise();

    // --- NEW: Text Window Setup ---
    let ttf_context = sdl2::ttf::init().map_err(|e| e.to_string())?;

    // Dynamically find the system monospace font
    let font_path = get_monospace_font_path()?;
    println!("Using font: {:?}", font_path); // Great for debugging environments

    // Load the resolved path
    let font = ttf_context.load_font(&font_path, 16)?;

    let text_window = video_subsystem
        .window("Telemetry & Stats", 600, 550) // Adjust size for 13 lines
        .position(50, 50)
        .resizable()
        .build()
        .map_err(|e| e.to_string())?;

    let _text_win_id = text_window.id();
    let mut text_canvas = text_window
        .into_canvas()
        .present_vsync()
        .build()
        .map_err(|e| e.to_string())?;
    let texture_creator = text_canvas.texture_creator();

    // Initialize exactly 13 lines
    let mut text_lines: Vec<DynamicText> = (0..13).map(|_| DynamicText::new("")).collect();
    let render_text_window = true;
    // ------------------------------

    let mut event_pump = sdl_context.event_pump()?;

    ///////////////// Send custom event
    // --------------------------------

    let ev = sdl_context.event().unwrap();
    let custom_event_type_id = unsafe { ev.register_event().unwrap() };
    // println!("Custom Event ID: {}", custom_event_type_id);
    let ev_sender = ev.event_sender();

    // Remove old socket if exists
    let _ = std::fs::remove_file(SOCKET_PATH);
    let listener = UnixListener::bind(SOCKET_PATH).expect("Failed to bind socket");

    //----------------- Backchannel

    // Start a thread to receive commands and build custom events
    thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(mut stream) => {
                    // Handle this connection in its own thread
                    let mut buffer = [0; 256];
                    loop {
                        match stream.read(&mut buffer) {
                            Ok(size) => {
                                if size == 0 {
                                    // Client closed the connection
                                    println!("Client disconnected.");
                                    break;
                                }
                                let message = String::from_utf8_lossy(&buffer[..size]);

                                let mut parts = message.splitn(2, ' '); // Split the string into at most two parts
                                let first_word = parts.next().unwrap_or("").to_string(); // Get the first word
                                let rest_of_message = parts.next().unwrap_or("").to_string(); // Get the rest of the string

                                // Allocate memory for the first word and the rest of the message
                                let data1 =
                                    Box::into_raw(Box::new(first_word)) as *mut libc::c_void;
                                let data2 =
                                    Box::into_raw(Box::new(rest_of_message)) as *mut libc::c_void;

                                let event = sdl2::event::Event::User {
                                    timestamp: 0,
                                    window_id: win_id,
                                    type_: custom_event_type_id,
                                    code: 0,
                                    data1,
                                    data2,
                                };

                                let _x = ev_sender.push_event(event);
                            }
                            Err(e) => {
                                eprintln!("Error reading stream: {}", e);
                                break;
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Connection to socket failed: {}", e);
                }
            }
        }
    });

    let ev_sender_timer = ev.event_sender();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let event = sdl2::event::Event::User {
                timestamp: 0,
                window_id: 0,
                type_: custom_event_type_id,
                code: 1, // 1 for timer
                data1: std::ptr::null_mut(),
                data2: std::ptr::null_mut(),
            };
            let _ = ev_sender_timer.push_event(event);
        }
    });

    // --------------------------------
    ///////////////// Send custom event
    ///
    use std::fs;
    let release_path = "./target/release/dialog";
    let debug_path = "./target/debug/dialog";

    let path_to_run = if fs::metadata(release_path).is_ok() {
        Some(release_path)
    } else if fs::metadata(debug_path).is_ok() {
        Some(debug_path)
    } else {
        eprintln!("Neither release nor debug versions of dialog exist.");
        None
    };

    let mut dialog_process: Option<Child> = None;

    if !args.no_dialog {
        if let Some(path) = path_to_run {
            #[cfg(target_os = "macos")]
            let command_result = Command::new("open")
                .arg(path) // Specify the file or application to open
                .spawn();

            #[cfg(target_os = "linux")]
            let command_result = Command::new("gnome-terminal")
                .arg("--")
                .arg("bash")
                .arg("-c")
                .arg(format!("./{}; exec bash", path)) // Ensure dialog runs and keeps the terminal open
                .spawn();

            match command_result {
                Ok(child) => {
                    println!("Program successfully started: {}", path);
                    println!("Child process ID: {}", child.id());

                    dialog_process = Some(child);
                }
                Err(e) => {
                    eprintln!("Failed to start program {}: {}", path, e);
                }
            }
        } else {
            eprintln!("No valid path to execute.");
        }
    }

    state.draw_buffer = vec![0u8; state.resized_window.num_pixels() * 3]; // RGB format, 3 bytes per pixel
    state.mandelbrot_points = Vec::new();

    'event_loop: loop {
        // save current mouse position
        let mouse_state = event_pump.mouse_state();
        let mouse_x = mouse_state.x();
        let mouse_y = mouse_state.y();

        for event in event_pump.poll_iter() {
            match event {
                //
                // finish program
                //
                Event::Quit { .. } => break 'event_loop,

                Event::KeyDown {
                    keycode: Some(key),
                    keymod,
                    window_id,
                    ..
                } => match key {
                    //
                    // finish program
                    //
                    Keycode::Escape => break 'event_loop,

                    //
                    // enlarge Window size
                    //
                    Keycode::L => {
                        println!("L pressed in window {}", window_id);
                        resize_window(&mut canvas, state.resized_window, WIN_RESIZE_FACTOR);
                    }

                    //
                    // rotate clock wise
                    //
                    Keycode::C => {
                        let angle_step: f64 =
                            if keymod.contains(Mod::LCTRLMOD) || keymod.contains(Mod::RCTRLMOD) {
                                1.0
                            } else {
                                10.0
                            };
                        if keymod.contains(Mod::LSHIFTMOD) || keymod.contains(Mod::RSHIFTMOD) {
                            state.angle += angle_step;
                        } else {
                            state.angle -= angle_step;
                        }
                        println!("C pressed, new angle={}", state.angle);
                        // let (from_x, from_y)=world_from_window_with_rotation()
                        state.redraw = true;
                    }

                    //
                    // move content up
                    //
                    Keycode::Up => {
                        // Movement vector in the rotated coordinate system (delta is the magnitude)

                        println!("Arrow Up pressed");
                        let delta: Float =
                            (state.world.pnt2.y.clone() - state.world.pnt1.y.clone()) / 50.0;
                        move_world(MoveDirection::Up, state.angle, &delta, &mut state.world);
                        state.redraw = true;
                    }
                    //
                    // move content down
                    //
                    Keycode::Down => {
                        println!("Arrow Down pressed");
                        let delta: Float =
                            (state.world.pnt2.y.clone() - state.world.pnt1.y.clone()) / 50.0;
                        move_world(MoveDirection::Down, state.angle, &delta, &mut state.world);
                        state.redraw = true;
                    }

                    //
                    // move content left
                    //
                    Keycode::Left => {
                        println!("Arrow Left pressed");
                        let delta: Float =
                            (state.world.pnt2.y.clone() - state.world.pnt1.y.clone()) / 50.0;
                        move_world(MoveDirection::Left, state.angle, &delta, &mut state.world);
                        state.redraw = true;
                    }
                    //
                    // move content right
                    //
                    Keycode::Right => {
                        println!("Arrow right pressed");
                        let delta: Float =
                            (state.world.pnt2.y.clone() - state.world.pnt1.y.clone()) / 50.0;
                        move_world(MoveDirection::Right, state.angle, &delta, &mut state.world);
                        state.redraw = true;
                    }

                    //
                    // shrink window size
                    //
                    Keycode::S => {
                        println!("S pressed");
                        resize_window(&mut canvas, state.resized_window, 1.0 / WIN_RESIZE_FACTOR);
                    }

                    //
                    // rebuild aspect ratio
                    //
                    Keycode::A => {
                        println!("A pressed");
                        let xs = state.resized_window.pnt2.x;
                        let ys = (xs as f32 / ASPECT_RATIO) as usize;
                        println!("  new height: {}", ys);
                        canvas
                            .window_mut()
                            .set_size(xs as u32, ys as u32)
                            .expect("resize window");
                    }

                    //
                    // toggle histogram coloring
                    //
                    Keycode::H => {
                        state.use_histogram = !state.use_histogram;
                        if state.use_histogram {
                            println!("H pressed: Use histogram");
                        } else {
                            println!("H pressed: Dont use histogram");
                        }

                        let color_name = color_drawbuffer(
                            &state.mandelbrot_points,
                            &mut state.draw_buffer,
                            &state.resized_window,
                            state.coloring,
                            state.use_histogram,
                        );
                        let _x = canvas.window_mut().set_title(&format!(
                            "Mandelbrot {}x{} - {}/{}",
                            state.resized_window.pnt2.x,
                            state.resized_window.pnt2.y,
                            color_name,
                            state.use_histogram
                        ));

                        render_drawbuffer(&mut canvas, &state.draw_buffer, &state.resized_window);

                        canvas.present();
                        // println!("   presented");
                        state.redraw = false;
                    }

                    //
                    // Next coloring algorithm
                    //
                    Keycode::N => {
                        state.coloring += 1;
                        println!("N pressed: Coloring = {}", state.coloring);

                        let color_name = color_drawbuffer(
                            &state.mandelbrot_points,
                            &mut state.draw_buffer,
                            &state.resized_window,
                            state.coloring,
                            state.use_histogram,
                        );
                        let _x = canvas.window_mut().set_title(&format!(
                            "Mandelbrot {}x{} - {}/{}",
                            state.resized_window.pnt2.x,
                            state.resized_window.pnt2.y,
                            color_name,
                            state.use_histogram
                        ));

                        render_drawbuffer(&mut canvas, &state.draw_buffer, &state.resized_window);

                        canvas.present();
                        // println!("   presented");
                        state.redraw = false;
                    }

                    //
                    // r: reset world coordinates and rotation angle
                    // R: read data file
                    //
                    Keycode::R => {
                        if keymod.contains(Mod::LSHIFTMOD) || keymod.contains(Mod::RSHIFTMOD) {
                            // Read data file
                            println!(" Read data file {}/{} ", save_dir, args.data_file);

                            let result =
                                load_vector_from_file(&format!("{}/{}", save_dir, args.data_file));

                            match result {
                                Ok(loaded_data) => {
                                    println!("File loaded");

                                    let _ = canvas.window_mut().set_title(&format!(
                                        "Mandelbrot {}x{}",
                                        state.resized_window.pnt2.x, state.resized_window.pnt2.y
                                    ));

                                    state.resized_window = loaded_data.0;
                                    state.mandelbrot_points = loaded_data.1;

                                    if let Err(e) = canvas.window_mut().set_size(
                                        state.resized_window.pnt2.x as u32,
                                        state.resized_window.pnt2.y as u32,
                                    ) {
                                        eprintln!("Failed to resize window: {}", e);
                                    }
                                }
                                Err(e) => {
                                    eprintln!("Failed to load data file: {}", e);
                                }
                            }

                            println!(
                                "Size after loading data Changed: {:?} world: {:?}",
                                state.resized_window, state.world
                            );

                            state.draw_buffer = vec![0u8; state.resized_window.num_pixels() * 3];

                            let color_name = color_drawbuffer(
                                &state.mandelbrot_points,
                                &mut state.draw_buffer,
                                &state.resized_window,
                                state.coloring,
                                state.use_histogram,
                            );
                            let _x = canvas.window_mut().set_title(&format!(
                                "Mandelbrot {}x{} - {}/{}",
                                state.resized_window.pnt2.x,
                                state.resized_window.pnt2.y,
                                color_name,
                                state.use_histogram
                            ));

                            render_drawbuffer(
                                &mut canvas,
                                &state.draw_buffer,
                                &state.resized_window,
                            );
                            canvas.present();
                            // println!("   presented");
                            state.redraw = false;
                            state.dont_resize = true;
                        } else {
                            // reset world coordinates
                            state.redraw = true;
                            state.angle = 0.0;
                            println!("R pressed");
                            state.world.reset_world();
                        }
                    }

                    //
                    // zoom in at current mouse position
                    //
                    Keycode::I => {
                        let zoom_step =
                            if keymod.contains(Mod::LCTRLMOD) || keymod.contains(Mod::RCTRLMOD) {
                                0.7
                            } else {
                                1.0
                            };
                        state.redraw = true;
                        println!(" Zoom In ... ");
                        zoom_world(
                            mouse_x,
                            mouse_y,
                            &mut state.world,
                            state.resized_window,
                            zoom_factor * zoom_step,
                            state.angle,
                        );
                    }

                    //
                    // zoom out at current mouse position
                    //
                    Keycode::O => {
                        let zoom_step =
                            if keymod.contains(Mod::LCTRLMOD) || keymod.contains(Mod::RCTRLMOD) {
                                0.7
                            } else {
                                1.0
                            };

                        state.redraw = true;
                        println!(" Zoom out ... ");

                        zoom_world(
                            mouse_x,
                            mouse_y,
                            &mut state.world,
                            state.resized_window,
                            1. / (zoom_factor * zoom_step),
                            state.angle,
                        );
                    }

                    //
                    // save Canvas or Mandelbrot Data to file
                    //
                    Keycode::D => {
                        if keymod.contains(Mod::LSHIFTMOD) || keymod.contains(Mod::RSHIFTMOD) {
                            println!(
                                " Create data file {}/data_{}x{} ",
                                save_dir, state.resized_window.pnt2.x, state.resized_window.pnt2.y
                            );

                            let result = save_vector_to_file(
                                state.resized_window,
                                &state.mandelbrot_points,
                                &format!(
                                    "{}/data_{}x{}",
                                    save_dir,
                                    state.resized_window.pnt2.x,
                                    state.resized_window.pnt2.y
                                ),
                            );

                            match result {
                                Ok(_) => {
                                    println!("Datafile saved");
                                }
                                Err(e) => {
                                    eprintln!("Failed to save data file: {}", e);
                                }
                            }
                        } else {
                            println!(
                                " Create image file {}/pic_{}x{}.png ",
                                save_dir, state.resized_window.pnt2.x, state.resized_window.pnt2.y
                            );
                            image::save_buffer(
                                format!(
                                    "{}/pic_{}x{}.png",
                                    save_dir,
                                    state.resized_window.pnt2.x,
                                    state.resized_window.pnt2.y
                                ),
                                &state.draw_buffer,
                                state.resized_window.pnt2.x as u32,
                                state.resized_window.pnt2.y as u32,
                                image::ColorType::Rgb8,
                            )
                            .expect("save image");

                            let mut file =
                                File::create(format!("{}/{}", save_dir, args.world_file))
                                    .expect("open world.txt");
                            println!(" write world file {}/{} ", save_dir, args.world_file);
                            writeln!(file, "{}", state.world.pnt1.x).unwrap();
                            writeln!(file, "{}", state.world.pnt1.y).unwrap();
                            writeln!(file, "{}", state.world.pnt2.x).unwrap();
                            writeln!(file, "{}", state.world.pnt2.y).unwrap();
                            writeln!(file, "{}", state.angle).unwrap();
                        }
                    }

                    //
                    // toggle Julia animation
                    //
                    Keycode::J => {
                        state.animate_julia = !state.animate_julia;
                        println!("J pressed: Animate Julia = {}", state.animate_julia);
                    }

                    //
                    // any other key
                    //
                    _ => {}
                },

                //
                // start select zoom in rect
                //
                Event::MouseButtonDown {
                    mouse_btn, x, y, ..
                } => {
                    let center_x: Float = (state.world.pnt2.x.clone() + state.world.pnt1.x.clone())
                        / Float::with_val(PRECISION, 2.0);
                    let center_y: Float = (state.world.pnt2.y.clone() + state.world.pnt1.y.clone())
                        / Float::with_val(PRECISION, 2.0);
                    // 1. Präzision bestimmen
                    let prec = state.world.pnt1.x.prec();

                    // 2. Ziel-Variablen und Scratchpad vorbereiten
                    let mut corrected_mouse_x = Float::with_val(prec, 0);
                    let mut corrected_mouse_y = Float::with_val(prec, 0);
                    let mut geo_s = GeometryScratchpad::new(prec);

                    // 3. Aufruf (jetzt ohne Rückgabewert, dafür mit Referenzen und Mutables)
                    world_from_window(
                        x,
                        y,
                        &state.world.pnt2.x,
                        &state.world.pnt1.x,
                        &state.world.pnt2.y,
                        &state.world.pnt1.y,
                        &center_x,
                        &center_y,
                        state.resized_window.pnt2.x,
                        state.resized_window.pnt2.y,
                        state.angle.to_radians().sin(),
                        state.angle.to_radians().cos(),
                        &mut corrected_mouse_x,
                        &mut corrected_mouse_y,
                        &mut geo_s,
                    );

                    if mouse_btn == sdl2::mouse::MouseButton::Right {
                        std::process::Command::new(std::env::current_exe().unwrap())
                            .args(&[
                                "--is-julia",
                                &format!("--julia-cr={}", corrected_mouse_x),
                                &format!("--julia-ci={}", corrected_mouse_y),
                                &format!("--julia-radius={}", args.julia_radius),
                                &format!("--julia-angle-step={}", args.julia_angle_step),
                                &format!("--julia-save-anim"),
                                &format!("--directory={}", args.directory),
                                "--no-dialog",
                            ])
                            .spawn()
                            .expect("Failed to start Julia window");
                    } else {
                        println!(
                            " Button Down at {}\n{} ",
                            corrected_mouse_x, corrected_mouse_y
                        );
                        state.mouse_from.set(corrected_mouse_x, corrected_mouse_y);
                    }
                }

                //
                // zoom in into rect
                //
                Event::MouseButtonUp {
                    mouse_btn, x, y, ..
                } => {
                    if mouse_btn != sdl2::mouse::MouseButton::Right {
                        let center_x: Float = (state.world.pnt2.x.clone()
                            + state.world.pnt1.x.clone())
                            / Float::with_val(PRECISION, 2.0);
                        let center_y: Float = (state.world.pnt2.y.clone()
                            + state.world.pnt1.y.clone())
                            / Float::with_val(PRECISION, 2.0);
                        // 1. Präzision bestimmen
                        let prec = state.world.pnt1.x.prec();

                        // 2. Ziel-Variablen und Scratchpad vorbereiten
                        let mut corrected_mouse_x = Float::with_val(prec, 0);
                        let mut corrected_mouse_y = Float::with_val(prec, 0);
                        let mut geo_s = GeometryScratchpad::new(prec);

                        // 3. Aufruf (jetzt ohne Rückgabewert, dafür mit Referenzen und Mutables)
                        world_from_window(
                            x,
                            y,
                            &state.world.pnt2.x,
                            &state.world.pnt1.x,
                            &state.world.pnt2.y,
                            &state.world.pnt1.y,
                            &center_x, // Falls center_x bereits eine Float ist, hier &center_x
                            &center_y,
                            state.resized_window.pnt2.x,
                            state.resized_window.pnt2.y,
                            state.angle.to_radians().sin(),
                            state.angle.to_radians().cos(),
                            &mut corrected_mouse_x,
                            &mut corrected_mouse_y,
                            &mut geo_s,
                        );
                        println!(
                            " Button up at {}\n{} ",
                            corrected_mouse_x, corrected_mouse_y
                        );
                        let mouse_to = WrldPnt::with_val(corrected_mouse_x, corrected_mouse_y);
                        if state.mouse_from != mouse_to {
                            state.redraw = true;
                            state.world.pnt1.x = state.mouse_from.x.clone();
                            state.world.pnt2.x = mouse_to.x.clone();
                            state.world.pnt1.y = state.mouse_from.y.clone();
                            state.world.pnt2.y = mouse_to.y.clone();
                        }
                    }
                }

                //
                // zoom in or out
                // y in MouseWheel Event is wheel direction
                //
                Event::MouseWheel { y: direction, .. } => {
                    state.redraw = true;
                    let factor = if direction == 1 {
                        println!(" Zoom In ... ");
                        zoom_factor
                    } else {
                        println!(" Zoom Out ... ");
                        1.0 / zoom_factor
                    };
                    zoom_world(
                        mouse_x,
                        mouse_y,
                        &mut state.world,
                        state.resized_window,
                        factor,
                        state.angle,
                    );
                }

                //
                // window size changed
                //
                Event::Window {
                    win_event: WindowEvent::SizeChanged(x, y),
                    ..
                } => {
                    if !state.dont_resize {
                        println!("Size Changed: {}/{}", x, y);
                        let (x, y) = canvas.output_size().unwrap();

                        state.resized_window.set(
                            WndPnt::with_val(0, 0),
                            WndPnt::with_val(x as usize, y as usize),
                        );
                        println!("Size Changed: {:?}", state.resized_window);

                        state.redraw = true;
                        state.draw_buffer = vec![0u8; state.resized_window.num_pixels() * 3];
                        let _ = canvas.window_mut().set_title(&format!(
                            "Mandelbrot {}x{}",
                            state.resized_window.pnt2.x, state.resized_window.pnt2.y
                        ));
                    } else {
                        state.dont_resize = false
                    }
                }
                Event::Window {
                    win_event: WindowEvent::Close,
                    ..
                } => break 'event_loop,
                Event::Window {
                    win_event: WindowEvent::FocusGained,
                    window_id,
                    ..
                } => {
                    println!("Window {} gained fokus", window_id);
                }
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    window_id,
                    ..
                } => {
                    println!("Window {} lost fokus", window_id);
                }
                ///////////////// receive custom event
                // --------------------------------
                Event::User {
                    timestamp: _,
                    window_id: _,
                    type_: _,
                    code,
                    data1,
                    data2,
                } => {
                    if code == 1 {
                        // Timer event
                        if state.animate_julia && state.is_julia {
                            // Only advance the animation if we don't already have
                            // a pending animation update that hasn't been rendered yet.
                            if !state.julia_anim_pending {
                                state.julia_anim_angle += state.julia_angle_step; // increment angle

                                let (center_cr, center_ci) = state.julia_center;
                                let new_cr =
                                    center_cr + state.julia_radius * state.julia_anim_angle.cos();
                                let new_ci =
                                    center_ci + state.julia_radius * state.julia_anim_angle.sin();

                                state.julia_c.0 = new_cr.to_string();
                                state.julia_c.1 = new_ci.to_string();
                                state.redraw = true;
                                state.julia_anim_pending = true;
                            }
                        }
                        continue;
                    }

                    // Safely reconstruct `Box<String>` from the raw pointers
                    let command: Box<String> = unsafe { Box::from_raw(data1 as *mut String) };
                    let params: Box<String> = unsafe { Box::from_raw(data2 as *mut String) };

                    println!("UserEvent: command: {} params: {} ", command, params);
                    let params: Vec<&str> = params.trim().split_whitespace().collect();

                    let command = command.as_str();
                    match command {
                        "l" => {
                            println!("l in User event");

                            let enlarge: f32 = if params.len() < 1 {
                                WIN_RESIZE_FACTOR
                            } else {
                                params[0].parse::<f32>().unwrap()
                            };
                            resize_window(&mut canvas, state.resized_window, enlarge);
                        }
                        "c" => {
                            println!("c in User event");

                            let rotate: f64 = if params.len() < 1 {
                                10.0
                            } else {
                                params[0].parse::<f64>().unwrap()
                            };
                            state.angle += rotate;
                            state.redraw = true;
                        }
                        "up" | "down" | "left" | "right" => {
                            println!("up/donw/left/right in User event");

                            let to_move: Float = if params.len() < 1 {
                                (state.world.pnt2.y.clone() - state.world.pnt1.y.clone()) / 50.0
                            } else {
                                Float::with_val(PRECISION, params[0].parse::<f64>().unwrap())
                            };
                            let direction = if command == "up" {
                                MoveDirection::Up
                            } else if command == "down" {
                                MoveDirection::Down
                            } else if command == "left" {
                                MoveDirection::Left
                            } else {
                                MoveDirection::Right
                            };
                            move_world(direction, state.angle, &to_move, &mut state.world);
                            state.redraw = true;
                        }
                        "a" | "aspect" => {
                            println!("aspect ratio in User event");

                            let xs = state.resized_window.pnt2.x;
                            let ys = (xs as f32 / ASPECT_RATIO) as usize;
                            println!("  new height: {}", ys);
                            canvas
                                .window_mut()
                                .set_size(xs as u32, ys as u32)
                                .expect("resize window");
                        }
                        "read" => {
                            println!("read data file in User event");
                            let file = if params.len() >= 1 {
                                params[0]
                            } else {
                                &args.data_file
                            };
                            let result = load_vector_from_file(&format!("{}/{}", save_dir, file));

                            match result {
                                Ok(loaded_data) => {
                                    println!("File loaded");

                                    let _ = canvas.window_mut().set_title(&format!(
                                        "Mandelbrot {}x{}",
                                        state.resized_window.pnt2.x, state.resized_window.pnt2.y
                                    ));

                                    state.resized_window = loaded_data.0;
                                    state.mandelbrot_points = loaded_data.1;

                                    if let Err(e) = canvas.window_mut().set_size(
                                        state.resized_window.pnt2.x as u32,
                                        state.resized_window.pnt2.y as u32,
                                    ) {
                                        eprintln!("Failed to resize window: {}", e);
                                    }
                                }
                                Err(e) => {
                                    eprintln!("Failed to load data file: {}", e);
                                }
                            }

                            println!(
                                "Size after loading data Changed: {:?} world: {:?}",
                                state.resized_window, state.world
                            );

                            state.draw_buffer = vec![0u8; state.resized_window.num_pixels() * 3];

                            let color_name = color_drawbuffer(
                                &state.mandelbrot_points,
                                &mut state.draw_buffer,
                                &state.resized_window,
                                state.coloring,
                                state.use_histogram,
                            );
                            println!("   Coloring: {}", color_name);
                            render_drawbuffer(
                                &mut canvas,
                                &state.draw_buffer,
                                &state.resized_window,
                            );
                            canvas.present();
                            // println!("   presented");
                            state.redraw = false;
                            state.dont_resize = true;
                        }
                        _ => {}
                    }
                }
                // --------------------------------
                ///////////////// receive custom event

                //
                // any other event
                //
                _ev => {
                    // println!("Event: {:?}", _ev)
                }
            }
        }

        // Calculate points' color
        // ==========================================
        // 1. MANDELBROT / JULIA RENDER BLOCK
        // ==========================================
        if state.redraw {
            canvas.clear();
            let world_clone = &state.world;
            let resized_window_clone = state.resized_window;
            let angle_clone = state.angle;
            let is_julia = state.is_julia;
            let julia_c = state.julia_c.clone();

            let chunk_rows = 32usize;
            let row_starts: Vec<usize> = (0..state.resized_window.pnt2.y)
                .step_by(chunk_rows)
                .collect();

            use rayon::prelude::*;
            state.mandelbrot_points = row_starts
                .into_par_iter()
                .flat_map_iter(|y_start| {
                    let y_end = (y_start + chunk_rows).min(resized_window_clone.pnt2.y);
                    world_slice(
                        y_start,
                        y_end,
                        resized_window_clone,
                        world_clone.clone(),
                        angle_clone,
                        is_julia,
                        julia_c.clone(),
                    )
                })
                .collect();

            let _color_name = color_drawbuffer(
                // ... deine bestehende color_drawbuffer Logik ...
                &state.mandelbrot_points,
                &mut state.draw_buffer,
                &state.resized_window,
                state.coloring,
                state.use_histogram,
            );

            // ... Title Setup & Image Save Logik ...
            render_drawbuffer(&mut canvas, &state.draw_buffer, &state.resized_window);
            canvas.present();

            // Optionally save a PNG frame for Julia animation (only while animation runs)
            if state.julia_save_anim && state.is_julia && state.animate_julia {
                // Stop saving once one full revolution is reached
                if state.julia_anim_angle < 2.0 * std::f64::consts::PI {
                    // prepare file name and clone buffer for background save
                    let dir = save_dir.clone();
                    let idx = state.frame_idx;
                    let filename = format!("{}/frame_{:04}.png", dir, idx);
                    let buf = state.draw_buffer.clone();
                    let w = state.resized_window.pnt2.x as u32;
                    let h = state.resized_window.pnt2.y as u32;

                    std::thread::spawn(move || {
                        let _ = image::save_buffer(&filename, &buf, w, h, image::ColorType::Rgb8);
                    });

                    state.frame_idx += 1;
                } else {
                    // reached full circle -> stop creating frames
                    state.julia_save_anim = false;
                }
            }

            state.redraw = false;
            state.julia_anim_pending = false;
        }


        // ==========================================
        // 2. TEXT WINDOW RENDER BLOCK (Unabhängig)
        // ==========================================
        if render_text_window {
            // A. Neue Daten injizieren (Mutiert is_dirty nur bei echten Änderungen)
            let prec = state.world.pnt1.x.prec();
            text_lines[0].update_text(format!("Angle: {:.4}", state.angle));
            text_lines[1].update_text(format!("X Min: {}", state.world.pnt1.x));
            text_lines[2].update_text(format!("X Max: {}", state.world.pnt2.x));
            text_lines[3].update_text(format!("Delta X: {}", Float::with_val(prec, &state.world.pnt1.x - &state.world.pnt2.x)));
            text_lines[4].update_text(format!("Y Min: {}", state.world.pnt1.y));
            text_lines[5].update_text(format!("Y Max: {}", state.world.pnt2.y));
            text_lines[6].update_text(format!("Delta Y: {}", Float::with_val(prec, &state.world.pnt1.y - &state.world.pnt2.y)));
            text_lines[7].update_text(format!("Use Histogram: {}", state.use_histogram));
            text_lines[8].update_text(format!(
                "Coloring Alg: {}",
                mandelbrot_julia::renderer::get_color_name(state.coloring)
            ));
            text_lines[7].update_text(format!("Is Julia: {}", state.is_julia));
            text_lines[8].update_text(format!(
                "Julia C: ({}, {})",
                state.julia_c.0, state.julia_c.1
            ));
            text_lines[9].update_text(format!("Animate Julia: {}", state.animate_julia));
            text_lines[10].update_text(format!(
                "Window Size: {}x{}",
                state.resized_window.pnt2.x, state.resized_window.pnt2.y
            ));
            text_lines[11].update_text(format!("Threads: {}", rayon::current_num_threads()));

            // B. Performance Check: Hat sich überhaupt ein String geändert?
            let needs_text_redraw = text_lines.iter().any(|line| line.is_dirty);

            if needs_text_redraw {
                // C. Nur auf die GPU zeichnen, wenn sich Daten geändert haben
                text_canvas.set_draw_color(Color::RGB(25, 25, 25));
                text_canvas.clear();

                let mut y_offset = 10;
                for line in &mut text_lines {
                    // Wandelt String -> Textur um (interner Check auf line.is_dirty)
                    if let Err(e) = line.render_if_dirty(&font, &texture_creator) {
                        eprintln!("Text render error: {}", e);
                    }

                    if let Some(ref tex) = line.texture {
                        let query = tex.query();
                        let target = sdl2::rect::Rect::new(10, y_offset, query.width, query.height);
                        let _ = text_canvas.copy(tex, None, Some(target));
                        y_offset += query.height as i32 + 5;
                    } else {
                        y_offset += 20;
                    }
                }
                text_canvas.present();
                // println!("Text Window Updated!"); // Optional fürs Debugging
            }
        }
    }

    // Kill the child process if it's still running
    if let Some(mut dialog) = dialog_process {
        if let Err(e) = dialog.kill() {
            eprintln!("Failed to kill child process: {}", e);
        } else {
            println!("Child process terminated successfully.");
            // Spawn a thread to wait on the child process
            thread::spawn(move || {
                if let Err(e) = dialog.wait() {
                    eprintln!("Failed to wait on child process: {}", e);
                } else {
                    println!("Child process exited cleanly. Id: {}", dialog.id());
                }
            });
        }
    }

    Ok(())
}

/// Dynamically resolves the path to the system's default monospace font.
pub fn get_monospace_font_path() -> Result<PathBuf, String> {
    let source = SystemSource::new();

    // Request the generic Monospace family
    let handle = source
        .select_best_match(&[FamilyName::Monospace], &Properties::new())
        .map_err(|e| format!("Failed to find a monospace font: {}", e))?;

    // Extract the path safely
    match handle {
        Handle::Path { path, .. } => Ok(path),
        Handle::Memory { bytes, .. } => {
            let tmp_path = std::env::temp_dir().join("sdl2_ttf_temp_monospace_font.ttf");
            std::fs::write(&tmp_path, &**bytes)
                .map_err(|e| format!("Failed to write in-memory font to temp file: {}", e))?;
            Ok(tmp_path)
        }
    }
}
