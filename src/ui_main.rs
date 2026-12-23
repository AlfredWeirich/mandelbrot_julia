//! Interactive Mandelbrot & Julia explorer powered by `iced 0.14` and `cartesius 0.3.8`.
//!
//! Replaces the legacy SDL2 / `sdl2_ttf` / `font-kit` / Unix-socket `dialog` stack with:
//! - Multi-window native `iced::daemon` (right-click spawns independent Julia windows in-process),
//! - Interactive `cartesius::RawImage` tiles with zero-copy RGBA8 GPU uploads, box-select zoom,
//!   cursor-centered scroll zoom, live hover coordinates, and debounced viewport resizing,
//! - Off-thread Rayon rendering via `tokio::task::spawn_blocking` with generation-based
//!   stale-frame discarding,
//! - Integrated telemetry and control sidebar with instant recoloring and keyboard shortcuts.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use cartesius::{
    ChartTheme, ExportFormat, GridItem, ImageEvent, ImageFit, ImageMouseButton, MultiChart,
    RawImage,
};
use clap::{ArgAction, Parser};
use iced::keyboard::{self, Key, Modifiers};
use iced::widget::{
    Column, Row, Space, Stack, button, checkbox, container, pick_list, rule, scrollable, text,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Size, Subscription, Task, Theme, time, window};

use mandelbrot_julia::app::AppState;
use mandelbrot_julia::charts::{
    DEFAULT_SURFACE_GRID_X, DEFAULT_SURFACE_GRID_Y, build_fractal_surface_3d_chart,
    build_iteration_histogram_chart,
};
use mandelbrot_julia::coloring::{COLORING_COUNT, get_color_name};
use mandelbrot_julia::constants::{
    ASPECT_RATIO, COORD_FILE, PRECISION, WIN_RESIZE_FACTOR, X_MAX_WORLD, X_MIN_WORLD, Y_MAX_WORLD,
    Y_MIN_WORLD, ZOOM_FACTOR,
};
use mandelbrot_julia::engine::{
    RenderRequest, RgbaRenderOutput, compute_fractal_rgba, recolor_rgba,
};
use mandelbrot_julia::geometry::{
    GeometryScratchpad, MandelbrotPoint, MoveDirection, WndPnt, WndRect, WrldPnt, WrldRect,
    move_world, world_from_window, zoom_world,
};
use mandelbrot_julia::number::{CompleteRound, Float};
use mandelbrot_julia::storage::{
    create_or_use_directory, load_vector_from_file, save_vector_to_file,
};

/// Width of the collapsible telemetry & control sidebar in logical pixels.
const SIDEBAR_WIDTH: f32 = 290.0;
/// Initial height of Mandelbrot and Julia windows in logical pixels.
const INITIAL_WINDOW_HEIGHT: f32 = 900.0;
/// Debounce interval before re-rendering after interactive window resizing.
const RESIZE_DEBOUNCE: Duration = Duration::from_millis(120);
/// Interval between Julia animation steps.
const JULIA_ANIM_INTERVAL: Duration = Duration::from_millis(150);

/// Returns the initial `(width, height)` in pixels for the fractal canvas area.
fn initial_fractal_dimensions() -> (usize, usize) {
    let h = INITIAL_WINDOW_HEIGHT as usize;
    let w = (INITIAL_WINDOW_HEIGHT * ASPECT_RATIO).round() as usize;
    (w, h)
}

/// Returns the initial OS window size for both Mandelbrot and Julia windows (`height = 900 px`).
fn initial_window_size() -> Size {
    let (fractal_w, fractal_h) = initial_fractal_dimensions();
    Size::new(fractal_w as f32 + SIDEBAR_WIDTH, fractal_h as f32)
}

/// CLI arguments matching the legacy `rug2` binary for seamless drop-in usage.
#[derive(Parser, Debug, Clone)]
#[command(
    author,
    version,
    about = "Interactive Mandelbrot and Julia Explorer (iced 0.14 + cartesius)",
    long_about = "
Compute and explore Mandelbrot and Julia sets interactively.

Key Commands:
- Escape: Close focused window
- l / s: Enlarge / Shrink window
- c / C (with optional Ctrl for 1° steps): Rotate viewport
- Arrow keys: Pan viewport
- a: Rebuild aspect ratio
- r: Reset to initial view (loaded world_coord.txt or default bounds)
- Ctrl+r: Reset to full default Mandelbrot bounds
- R: Load saved MandelbrotPoints data file
- i / o (with optional Ctrl for fine zoom): Zoom in / out at cursor
- d: Save PNG image and world coordinates
- D: Save MandelbrotPoints binary data file
- h: Toggle histogram equalization
- n: Next coloring algorithm
- j / J: Toggle Julia set animation
- t: Toggle telemetry & controls sidebar

Mouse Commands:
- Left-drag: Box-zoom into region
- Mouse wheel: Zoom in / out at cursor
- Right-click: Open new native Julia window at cursor coordinates
"
)]
struct Cli {
    /// Reload world coordinates from world file
    #[arg(long, short = 'r', action = ArgAction::SetTrue)]
    reload: bool,

    /// Directory to store pictures, world coordinates, and data files
    #[arg(long, short = 'd', default_value_t = String::from("./"))]
    directory: String,

    /// File name of the world coordinates
    #[arg(long, short = 'c', default_value_t = String::from(COORD_FILE))]
    world_file: String,

    /// File name to load/save iteration data (MandelbrotPoints)
    #[arg(long, short = 'D', default_value_t = String::from("world_data"))]
    data_file: String,

    /// Zoom factor per zoom step
    #[arg(long, short = 'z', default_value_t = ZOOM_FACTOR)]
    zoom_factor: f32,

    /// Render a Julia set instead of a Mandelbrot set
    #[arg(long)]
    is_julia: bool,

    /// Real part of the Julia set constant c
    #[arg(long, default_value_t = String::from("0.285"))]
    julia_cr: String,

    /// Imaginary part of the Julia set constant c
    #[arg(long, default_value_t = String::from("0.01"))]
    julia_ci: String,

    /// Radius of the Julia set animation circle
    #[arg(long, default_value_t = String::from("0.05"))]
    julia_radius: String,

    /// Angular step (radians) per Julia animation frame
    #[arg(long, default_value_t = String::from("0.025"))]
    julia_angle_step: String,

    /// Save each Julia animation frame to disk (one PNG per rendered frame)
    #[arg(long, action = ArgAction::SetTrue)]
    julia_save_anim: bool,

    /// Legacy compatibility flag (controls are integrated in the sidebar)
    #[arg(long)]
    no_dialog: bool,
}

/// Selectable coloring algorithm entry for the `pick_list` widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ColoringOption(u8);

impl ColoringOption {
    const ALL: [Self; COLORING_COUNT as usize] = [
        Self(0),
        Self(1),
        Self(2),
        Self(3),
        Self(4),
        Self(5),
    ];
}

impl std::fmt::Display for ColoringOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(get_color_name(self.0))
    }
}

/// Top-level messages processed by [`FractalDaemon`].
#[derive(Debug, Clone)]
enum Message {
    /// Window lifecycle event from `iced::window::events`.
    WindowEvent(window::Id, window::Event),
    /// Newly opened window handle resolved.
    WindowOpened(window::Id),
    /// Interactive pointer/viewport event emitted by `cartesius`'s `RawImage` tile.
    Image(window::Id, ImageEvent),
    /// Global keyboard shortcut pressed.
    KeyPressed(Key, Modifiers),
    /// Off-thread Rayon calculation completed.
    FrameReady(window::Id, Arc<RgbaRenderOutput>),
    /// Debounce timer tick for pending viewport resizes.
    ResizeDebounceTick,
    /// Periodic tick advancing active Julia animations.
    JuliaAnimTick,
    /// Background file save completed.
    SaveCompleted(window::Id, Result<String, String>),
    /// Background binary data file load completed.
    DataLoaded(window::Id, Result<Arc<(WndRect, Vec<MandelbrotPoint>)>, String>),
    /// Sidebar UI actions scoped to a specific window.
    SelectColoring(window::Id, ColoringOption),
    ToggleHistogram(window::Id, bool),
    ToggleHistogramPlot(window::Id, bool),
    ToggleHistogramLogY(window::Id, bool),
    Toggle3DSurface(window::Id, bool),
    ExportGrid(window::Id, ExportKind),
    ToggleSidebar(window::Id),
    ToggleJuliaAnim(window::Id, bool),
    ToggleJuliaSaveAnim(window::Id, bool),
    Rotate(window::Id, f64),
    ResetRotation(window::Id),
    ZoomCenter(window::Id, f32),
    Pan(window::Id, PanDir),
    ResetWorld(window::Id),
    ResetFullWorld(window::Id),
    RebuildAspect(window::Id),
    SaveImageAndWorld(window::Id),
    SavePointsData(window::Id),
    LoadPointsData(window::Id),
}

/// Supported `cartesius` export actions triggered from the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportKind {
    Png,
    Svg,
    AnimatedGif,
    Html,
}

/// Direction wrapper satisfying `Debug + Clone + Copy` for UI messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanDir {
    Up,
    Down,
    Left,
    Right,
}

impl From<PanDir> for MoveDirection {
    fn from(dir: PanDir) -> Self {
        match dir {
            PanDir::Up => Self::Up,
            PanDir::Down => Self::Down,
            PanDir::Left => Self::Left,
            PanDir::Right => Self::Right,
        }
    }
}

/// Per-window fractal state owning its [`AppState`] and [`MultiChart`] grid.
struct WindowState {
    state: AppState,
    initial_world: WrldRect,
    initial_angle: f64,
    grid: MultiChart,
    render_generation: u64,
    is_computing: bool,
    pending_recompute: bool,
    last_cursor_pixel: Option<(i32, i32)>,
    last_cursor_complex: Option<(String, String)>,
    pending_resize: Option<(usize, usize)>,
    resize_deadline: Option<Instant>,
    show_sidebar: bool,
    show_histogram_plot: bool,
    histogram_log_y: bool,
    show_3d_surface: bool,
    status: String,
    zoom_factor: f32,
}

impl WindowState {
    /// Creates a new window state with an initial black RGBA8 placeholder buffer.
    fn new(state: AppState, zoom_factor: f32) -> Self {
        let w = state.resized_window.pnt2.x.max(1) as u32;
        let h = state.resized_window.pnt2.y.max(1) as u32;
        let initial_rgba = Bytes::from(vec![0u8; (w as usize) * (h as usize) * 4]);
        let img = RawImage::try_new_rgba("", w, h, initial_rgba)
            .unwrap_or_else(|_| {
                RawImage::try_new_rgba("", 1, 1, Bytes::from_static(&[0, 0, 0, 255]))
                    .expect("1x1 fallback RGBA buffer is always valid")
            })
            .with_fit(ImageFit::Contain)
            .with_padding(0)
            .with_box_select(true);

        let grid = MultiChart::new(vec![GridItem::from(img)])
            .with_x_space(0)
            .with_y_space(0)
            .with_theme(ChartTheme::dark());

        let initial_world = state.world.clone();
        let initial_angle = state.angle;

        Self {
            state,
            initial_world,
            initial_angle,
            grid,
            render_generation: 0,
            is_computing: false,
            pending_recompute: false,
            last_cursor_pixel: None,
            last_cursor_complex: None,
            pending_resize: None,
            resize_deadline: None,
            show_sidebar: true,
            show_histogram_plot: false,
            histogram_log_y: true,
            show_3d_surface: false,
            status: "Rendering initial frame...".to_owned(),
            zoom_factor,
        }
    }

    /// Reads the active `(pitch, yaw)` orientation of any currently displayed 3D surface tile
    /// so user camera rotations are preserved across frame updates or recoloring.
    fn current_3d_camera(&self) -> Option<(f64, f64)> {
        for idx in 0..self.grid.len() {
            if let Some((pitch, yaw, _)) = self.grid.effective_3d_camera(idx) {
                return Some((pitch, yaw));
            }
        }
        None
    }

    /// Rebuilds the `MultiChart` tiles from Tile 0 (`RawImage`) plus any enabled `cartesius`
    /// analytical views (iteration histogram and GPU-textured 3D fractal landscape).
    fn rebuild_grid_tiles(&mut self) {
        let Some(base_img) = self.grid.image(0).cloned() else {
            return;
        };
        let cam = self.current_3d_camera();
        let mut items = vec![GridItem::Image(base_img.clone())];

        if self.show_histogram_plot {
            items.push(GridItem::Chart(build_iteration_histogram_chart(
                &self.state.mandelbrot_points,
                self.histogram_log_y,
            )));
        }

        if self.show_3d_surface {
            items.push(GridItem::Chart3D(build_fractal_surface_3d_chart(
                &self.state.mandelbrot_points,
                self.state.resized_window,
                base_img,
                DEFAULT_SURFACE_GRID_X,
                DEFAULT_SURFACE_GRID_Y,
                cam,
            )));
        }

        let (cols, spacing) = if items.len() == 1 { (1, 0) } else { (2, 8) };
        self.grid = MultiChart::new(items)
            .with_columns(cols)
            .with_x_space(spacing)
            .with_y_space(spacing)
            .with_theme(ChartTheme::dark());
    }

    /// Synchronizes any active histogram and 3D textured surface tiles with the current fractal
    /// points and image buffer. Updates existing tiles in-place so interactive 3D camera zoom,
    /// pan, and rotation deltas are preserved without resetting.
    fn sync_analytics_tiles(&mut self) {
        if !self.show_histogram_plot && !self.show_3d_surface {
            return;
        }
        let expected_len = 1 + usize::from(self.show_histogram_plot) + usize::from(self.show_3d_surface);
        if self.grid.len() != expected_len {
            self.rebuild_grid_tiles();
            return;
        }

        let Some(base_img) = self.grid.image(0).cloned() else {
            return;
        };

        let mut next_idx = 1usize;
        if self.show_histogram_plot {
            let new_hist =
                build_iteration_histogram_chart(&self.state.mandelbrot_points, self.histogram_log_y);
            if self.grid.update_chart(next_idx, |chart| *chart = new_hist).is_err() {
                self.rebuild_grid_tiles();
                return;
            }
            next_idx += 1;
        }

        if self.show_3d_surface {
            let base_orientation = self
                .grid
                .chart3d(next_idx)
                .map(|c| (c.pitch, c.yaw));
            let new_3d = build_fractal_surface_3d_chart(
                &self.state.mandelbrot_points,
                self.state.resized_window,
                base_img,
                DEFAULT_SURFACE_GRID_X,
                DEFAULT_SURFACE_GRID_Y,
                base_orientation,
            );
            if self.grid.update_chart3d(next_idx, |chart| *chart = new_3d).is_err() {
                self.rebuild_grid_tiles();
            }
        }
    }

    /// Builds a `Send`-safe [`GridItem`] snapshot of the current dashboard for off-thread
    /// `cartesius` exports (`PNG`, `SVG`, `AnimatedGif`, `HTML`).
    fn export_items_snapshot(&self, force_3d: bool) -> (Vec<GridItem>, usize, u32, String) {
        let title = self.window_title();
        let Some(base_img) = self.grid.image(0).cloned() else {
            return (Vec::new(), 1, 0, title);
        };
        let cam = self.current_3d_camera();

        if force_3d {
            // Turntable GIF export focuses on the 3D fractal landscape (even if 3D tile is hidden).
            let chart_3d = build_fractal_surface_3d_chart(
                &self.state.mandelbrot_points,
                self.state.resized_window,
                base_img,
                DEFAULT_SURFACE_GRID_X,
                DEFAULT_SURFACE_GRID_Y,
                cam,
            );
            return (vec![GridItem::Chart3D(chart_3d)], 1, 0, title);
        }

        let mut items = vec![GridItem::Image(base_img.clone())];
        if self.show_histogram_plot {
            items.push(GridItem::Chart(build_iteration_histogram_chart(
                &self.state.mandelbrot_points,
                self.histogram_log_y,
            )));
        }
        if self.show_3d_surface {
            items.push(GridItem::Chart3D(build_fractal_surface_3d_chart(
                &self.state.mandelbrot_points,
                self.state.resized_window,
                base_img,
                DEFAULT_SURFACE_GRID_X,
                DEFAULT_SURFACE_GRID_Y,
                cam,
            )));
        }
        let (cols, spacing) = if items.len() == 1 { (1, 0) } else { (2, 10) };
        (items, cols, spacing, title)
    }

    /// Formats the native OS window title reflecting mode, pixel size, and active coloring.
    fn window_title(&self) -> String {
        let prefix = if self.state.is_julia {
            "Julia"
        } else {
            "Mandelbrot"
        };
        let color_name = get_color_name(self.state.coloring);
        let hist_tag = if self.state.use_histogram {
            "hist"
        } else {
            "linear"
        };
        format!(
            "{prefix} {}x{} — {color_name} ({hist_tag})",
            self.state.resized_window.pnt2.x, self.state.resized_window.pnt2.y
        )
    }

    /// Maps an image pixel coordinate `(px, py)` to complex-plane `(re, im)` coordinates.
    fn pixel_to_world(&self, px: i32, py: i32) -> (Float, Float) {
        let prec = self.state.world.pnt1.x.prec();
        let center_x = Float::with_val(
            prec,
            (&self.state.world.pnt2.x + &self.state.world.pnt1.x).complete(prec) / 2.0,
        );
        let center_y = Float::with_val(
            prec,
            (&self.state.world.pnt2.y + &self.state.world.pnt1.y).complete(prec) / 2.0,
        );
        let (sin_a, cos_a) = self.state.angle.to_radians().sin_cos();
        let mut out_x = Float::with_val(prec, 0);
        let mut out_y = Float::with_val(prec, 0);
        let mut scratch = GeometryScratchpad::new(prec);

        world_from_window(
            px,
            py,
            &self.state.world.pnt2.x,
            &self.state.world.pnt1.x,
            &self.state.world.pnt2.y,
            &self.state.world.pnt1.y,
            &center_x,
            &center_y,
            self.state.resized_window.pnt2.x.max(1),
            self.state.resized_window.pnt2.y.max(1),
            sin_a,
            cos_a,
            &mut out_x,
            &mut out_y,
            &mut scratch,
        );
        (out_x, out_y)
    }

    /// Builds a [`RenderRequest`] for the current state and advances `render_generation`.
    fn next_render_request(&mut self) -> RenderRequest {
        self.render_generation = self.render_generation.saturating_add(1);
        RenderRequest {
            generation: self.render_generation,
            window: self.state.resized_window,
            world: self.state.world.clone(),
            angle: self.state.angle,
            is_julia: self.state.is_julia,
            julia_c: self.state.julia_c.clone(),
            coloring: self.state.coloring,
            use_histogram: self.state.use_histogram,
        }
    }

    /// Immediately recolors the existing `mandelbrot_points` without recomputing escape times.
    fn apply_instant_recolor(&mut self) {
        if self.state.mandelbrot_points.is_empty() {
            return;
        }
        let w = self.state.resized_window.pnt2.x as u32;
        let h = self.state.resized_window.pnt2.y as u32;
        let (rgba, color_name) = recolor_rgba(
            &self.state.mandelbrot_points,
            &self.state.resized_window,
            self.state.coloring,
            self.state.use_histogram,
        );
        if let Err(err) = self
            .grid
            .replace_image_rgba_data(0, w, h, Bytes::from(rgba))
        {
            tracing::warn!(?err, "failed to upload recolored RGBA8 frame");
            self.status = format!("Recolor error: {err}");
        } else {
            self.sync_analytics_tiles();
            self.status = format!(
                "Coloring: {color_name} (histogram: {})",
                self.state.use_histogram
            );
        }
    }
}

/// Multi-window `iced::daemon` hosting Mandelbrot and Julia explorer windows.
struct FractalDaemon {
    args: Cli,
    windows: BTreeMap<window::Id, WindowState>,
    focused_window: Option<window::Id>,
}

impl FractalDaemon {
    /// Boots the daemon and opens the initial Mandelbrot or Julia window.
    fn boot(args: Cli) -> (Self, Task<Message>) {
        let mut daemon = Self {
            args: args.clone(),
            windows: BTreeMap::new(),
            focused_window: None,
        };

        let initial_state = build_initial_app_state(&args);
        let task = daemon.open_explorer_window(initial_state, initial_window_size());
        (daemon, task)
    }

    /// Opens a new native window initialized with `app_state` and starts its first render.
    fn open_explorer_window(&mut self, app_state: AppState, size: Size) -> Task<Message> {
        let (id, open_task) = window::open(window::Settings {
            size,
            resizable: true,
            ..window::Settings::default()
        });
        let win_state = WindowState::new(app_state, self.args.zoom_factor);
        self.windows.insert(id, win_state);
        self.focused_window = Some(id);

        let render_task = self.schedule_render(id);
        Task::batch([open_task.map(Message::WindowOpened), render_task])
    }

    /// Schedules an off-thread Rayon computation for window `id` (coalescing concurrent requests).
    fn schedule_render(&mut self, id: window::Id) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&id) else {
            return Task::none();
        };

        if win.is_computing {
            // Coalesce rapid updates: run one fresh render right after the in-flight job finishes.
            win.pending_recompute = true;
            win.render_generation = win.render_generation.saturating_add(1);
            return Task::none();
        }

        win.is_computing = true;
        win.pending_recompute = false;
        win.status = "Computing...".to_owned();
        let req = win.next_render_request();

        Task::perform(
            async move {
                match tokio::task::spawn_blocking(move || compute_fractal_rgba(req)).await {
                    Ok(output) => Some(Arc::new(output)),
                    Err(err) => {
                        tracing::error!(?err, "fractal compute worker panicked or was cancelled");
                        None
                    }
                }
            },
            move |opt| match opt {
                Some(output) => Message::FrameReady(id, output),
                None => Message::SaveCompleted(id, Err("Compute worker aborted".to_owned())),
            },
        )
    }

    /// Returns the native window title for `id`.
    fn title(&self, id: window::Id) -> String {
        self.windows
            .get(&id)
            .map_or_else(|| String::from("Mandelbrot / Julia"), WindowState::window_title)
    }

    /// Uses a crisp dark theme matching the fractal canvas.
    fn theme(&self, _id: window::Id) -> Theme {
        Theme::Dark
    }

    /// Processes all UI, pointer, keyboard, timer, and worker messages.
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowOpened(id) => {
                self.focused_window = Some(id);
                Task::none()
            }
            Message::WindowEvent(id, event) => match event {
                window::Event::Focused => {
                    self.focused_window = Some(id);
                    Task::none()
                }
                window::Event::Closed => {
                    self.windows.remove(&id);
                    if self.focused_window == Some(id) {
                        self.focused_window = self.windows.keys().next().copied();
                    }
                    if self.windows.is_empty() {
                        iced::exit()
                    } else {
                        Task::none()
                    }
                }
                _ => Task::none(),
            },
            Message::Image(id, img_event) => self.handle_image_event(id, img_event),
            Message::KeyPressed(key, modifiers) => {
                let Some(id) = self.focused_window.or_else(|| self.windows.keys().next().copied())
                else {
                    return Task::none();
                };
                self.handle_key_pressed(id, key, modifiers)
            }
            Message::FrameReady(id, output) => self.handle_frame_ready(id, output),
            Message::ResizeDebounceTick => {
                let now = Instant::now();
                let ready_ids: Vec<window::Id> = self
                    .windows
                    .iter()
                    .filter_map(|(&id, w)| {
                        w.resize_deadline
                            .filter(|&deadline| now >= deadline)
                            .map(|_| id)
                    })
                    .collect();

                let mut tasks = Vec::new();
                for id in ready_ids {
                    if let Some(win) = self.windows.get_mut(&id) {
                        win.resize_deadline = None;
                        if let Some((w, h)) = win.pending_resize.take() {
                            if win.state.dont_resize {
                                win.state.dont_resize = false;
                                continue;
                            }
                            if w != win.state.resized_window.pnt2.x
                                || h != win.state.resized_window.pnt2.y
                            {
                                win.state
                                    .resized_window
                                    .set(WndPnt::with_val(0, 0), WndPnt::with_val(w, h));
                                tasks.push(self.schedule_render(id));
                            }
                        }
                    }
                }
                Task::batch(tasks)
            }
            Message::JuliaAnimTick => {
                let active_ids: Vec<window::Id> = self
                    .windows
                    .iter()
                    .filter_map(|(&id, w)| {
                        (w.state.animate_julia
                            && w.state.is_julia
                            && !w.state.julia_anim_pending
                            && !w.is_computing)
                            .then_some(id)
                    })
                    .collect();

                let mut tasks = Vec::new();
                for id in active_ids {
                    if let Some(win) = self.windows.get_mut(&id) {
                        win.state.julia_anim_angle += win.state.julia_angle_step;
                        let (center_cr, center_ci) = win.state.julia_center;
                        let new_cr = center_cr
                            + win.state.julia_radius * win.state.julia_anim_angle.cos();
                        let new_ci = center_ci
                            + win.state.julia_radius * win.state.julia_anim_angle.sin();
                        win.state.julia_c = (new_cr.to_string(), new_ci.to_string());
                        win.state.julia_anim_pending = true;
                        tasks.push(self.schedule_render(id));
                    }
                }
                Task::batch(tasks)
            }
            Message::SaveCompleted(id, result) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    match result {
                        Ok(msg) => {
                            tracing::info!(message = %msg, "save completed");
                            win.status = msg;
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "save failed");
                            win.status = format!("Error: {err}");
                        }
                    }
                }
                Task::none()
            }
            Message::DataLoaded(id, result) => {
                let Some(win) = self.windows.get_mut(&id) else {
                    return Task::none();
                };
                match result {
                    Ok(loaded) => {
                        let (loaded_wnd, ref loaded_pts) = *loaded;
                        win.state.resized_window = loaded_wnd;
                        win.state.mandelbrot_points = loaded_pts.clone();
                        win.state.dont_resize = true;
                        win.apply_instant_recolor();
                        win.status = format!(
                            "Loaded {}x{} ({} pts)",
                            loaded_wnd.pnt2.x,
                            loaded_wnd.pnt2.y,
                            loaded_pts.len()
                        );
                        let target_w = loaded_wnd.pnt2.x as f32
                            + if win.show_sidebar { SIDEBAR_WIDTH } else { 0.0 };
                        let target_h = loaded_wnd.pnt2.y as f32;
                        window::resize(id, Size::new(target_w.max(320.0), target_h.max(240.0)))
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "failed to load data file");
                        win.status = format!("Load error: {err}");
                        Task::none()
                    }
                }
            }
            Message::SelectColoring(id, option) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.coloring = option.0;
                    win.apply_instant_recolor();
                }
                Task::none()
            }
            Message::ToggleHistogram(id, enabled) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.use_histogram = enabled;
                    win.apply_instant_recolor();
                }
                Task::none()
            }
            Message::ToggleHistogramPlot(id, enabled) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.show_histogram_plot = enabled;
                    win.rebuild_grid_tiles();
                }
                Task::none()
            }
            Message::ToggleHistogramLogY(id, enabled) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.histogram_log_y = enabled;
                    if win.show_histogram_plot {
                        win.sync_analytics_tiles();
                    }
                }
                Task::none()
            }
            Message::Toggle3DSurface(id, enabled) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.show_3d_surface = enabled;
                    win.rebuild_grid_tiles();
                }
                Task::none()
            }
            Message::ExportGrid(id, kind) => self.spawn_cartesius_export(id, kind),
            Message::ToggleSidebar(id) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.show_sidebar = !win.show_sidebar;
                }
                Task::none()
            }
            Message::ToggleJuliaAnim(id, enabled) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.animate_julia = enabled;
                    win.status = format!("Julia animation: {enabled}");
                }
                Task::none()
            }
            Message::ToggleJuliaSaveAnim(id, enabled) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.julia_save_anim = enabled;
                }
                Task::none()
            }
            Message::Rotate(id, delta_deg) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.angle += delta_deg;
                }
                self.schedule_render(id)
            }
            Message::ResetRotation(id) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.angle = 0.0;
                }
                self.schedule_render(id)
            }
            Message::ZoomCenter(id, factor) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    let cx = (win.state.resized_window.pnt2.x / 2) as i32;
                    let cy = (win.state.resized_window.pnt2.y / 2) as i32;
                    zoom_world(
                        cx,
                        cy,
                        &mut win.state.world,
                        win.state.resized_window,
                        factor,
                        win.state.angle,
                    );
                }
                self.schedule_render(id)
            }
            Message::Pan(id, dir) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    let delta =
                        (win.state.world.pnt2.y.clone() - win.state.world.pnt1.y.clone()) / 50.0;
                    move_world(dir.into(), win.state.angle, &delta, &mut win.state.world);
                }
                self.schedule_render(id)
            }
            Message::ResetWorld(id) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.world = win.initial_world.clone();
                    win.state.angle = win.initial_angle;
                }
                self.schedule_render(id)
            }
            Message::ResetFullWorld(id) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.state.angle = 0.0;
                    win.state.world.reset_world();
                }
                self.schedule_render(id)
            }
            Message::RebuildAspect(id) => self.rebuild_aspect_ratio(id),
            Message::SaveImageAndWorld(id) => self.spawn_save_image_and_world(id),
            Message::SavePointsData(id) => self.spawn_save_points_data(id),
            Message::LoadPointsData(id) => self.spawn_load_points_data(id),
        }
    }

    /// Handles pointer and resize events coming from `cartesius`'s interactive `RawImage` tile.
    fn handle_image_event(&mut self, id: window::Id, event: ImageEvent) -> Task<Message> {
        match event {
            ImageEvent::BoxSelect {
                start_pixel,
                end_pixel,
                ..
            } => {
                let Some(win) = self.windows.get_mut(&id) else {
                    return Task::none();
                };
                let (w1_x, w1_y) =
                    win.pixel_to_world(start_pixel.0.round() as i32, start_pixel.1.round() as i32);
                let (w2_x, w2_y) =
                    win.pixel_to_world(end_pixel.0.round() as i32, end_pixel.1.round() as i32);

                if win.state.angle.abs() < 1e-9 {
                    let (min_x, max_x) = if w1_x <= w2_x { (w1_x, w2_x) } else { (w2_x, w1_x) };
                    let (min_y, max_y) = if w1_y <= w2_y { (w1_y, w2_y) } else { (w2_y, w1_y) };
                    if min_x != max_x && min_y != max_y {
                        win.state.world.pnt1.x = min_x;
                        win.state.world.pnt2.x = max_x;
                        win.state.world.pnt1.y = min_y;
                        win.state.world.pnt2.y = max_y;
                        return self.schedule_render(id);
                    }
                } else {
                    // Rotated viewport: center on selected midpoint and scale span proportionally.
                    let prec = win.state.world.pnt1.x.prec();
                    let mid_x = Float::with_val(prec, (&w1_x + &w2_x).complete(prec) / 2.0);
                    let mid_y = Float::with_val(prec, (&w1_y + &w2_y).complete(prec) / 2.0);
                    let wnd_w = win.state.resized_window.pnt2.x.max(1) as f64;
                    let wnd_h = win.state.resized_window.pnt2.y.max(1) as f64;
                    let frac_x = f64::from((end_pixel.0 - start_pixel.0).abs()).max(1.0) / wnd_w;
                    let frac_y = f64::from((end_pixel.1 - start_pixel.1).abs()).max(1.0) / wnd_h;
                    let span_x = Float::with_val(
                        prec,
                        (&win.state.world.pnt2.x - &win.state.world.pnt1.x).complete(prec),
                    );
                    let span_y = Float::with_val(
                        prec,
                        (&win.state.world.pnt2.y - &win.state.world.pnt1.y).complete(prec),
                    );
                    let half_x = Float::with_val(prec, &span_x * (frac_x * 0.5));
                    let half_y = Float::with_val(prec, &span_y * (frac_y * 0.5));
                    win.state.world.pnt1.x = Float::with_val(prec, &mid_x - &half_x);
                    win.state.world.pnt2.x = Float::with_val(prec, &mid_x + &half_x);
                    win.state.world.pnt1.y = Float::with_val(prec, &mid_y - &half_y);
                    win.state.world.pnt2.y = Float::with_val(prec, &mid_y + &half_y);
                    return self.schedule_render(id);
                }
                Task::none()
            }
            ImageEvent::Scroll {
                delta_y,
                pixel,
                modifiers,
                ..
            } => {
                if delta_y.abs() < f32::EPSILON {
                    return Task::none();
                }
                if let Some(win) = self.windows.get_mut(&id) {
                    let fine = if modifiers.control() { 0.7 } else { 1.0 };
                    let step = (win.zoom_factor * fine).max(1.05);
                    let factor = if delta_y > 0.0 { step } else { 1.0 / step };
                    zoom_world(
                        pixel.0.round() as i32,
                        pixel.1.round() as i32,
                        &mut win.state.world,
                        win.state.resized_window,
                        factor,
                        win.state.angle,
                    );
                }
                self.schedule_render(id)
            }
            ImageEvent::Click {
                button: ImageMouseButton::Right,
                pixel,
                ..
            } => {
                let Some(win) = self.windows.get(&id) else {
                    return Task::none();
                };
                let (cr, ci) =
                    win.pixel_to_world(pixel.0.round() as i32, pixel.1.round() as i32);
                let cr_str = cr.to_string();
                let ci_str = ci.to_string();
                let cr_f64 = cr.to_f64();
                let ci_f64 = ci.to_f64();

                let mut julia_args = self.args.clone();
                julia_args.reload = false;
                julia_args.is_julia = true;
                julia_args.julia_cr = cr_str;
                julia_args.julia_ci = ci_str;

                let mut julia_state = build_initial_app_state(&julia_args);
                julia_state.julia_center = (cr_f64, ci_f64);
                julia_state.coloring = win.state.coloring;
                julia_state.use_histogram = win.state.use_histogram;

                tracing::info!(cr = cr_f64, ci = ci_f64, "opening native Julia window");
                self.open_explorer_window(julia_state, initial_window_size())
            }
            ImageEvent::Click { .. } => Task::none(),
            ImageEvent::Hover { pixel, .. } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    let px = pixel.0.round() as i32;
                    let py = pixel.1.round() as i32;
                    win.last_cursor_pixel = Some((px, py));
                    let (re, im) = win.pixel_to_world(px, py);
                    win.last_cursor_complex =
                        Some((format!("{:.10}", re.to_f64()), format!("{:.10}", im.to_f64())));
                }
                Task::none()
            }
            ImageEvent::HoverLeft { .. } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.last_cursor_complex = None;
                }
                Task::none()
            }
            ImageEvent::ViewportResized { width, height, .. } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    let target_w = (width as usize).max(64);
                    let target_h = (height as usize).max(64);
                    if target_w != win.state.resized_window.pnt2.x
                        || target_h != win.state.resized_window.pnt2.y
                    {
                        win.pending_resize = Some((target_w, target_h));
                        win.resize_deadline = Some(Instant::now() + RESIZE_DEBOUNCE);
                    }
                }
                Task::none()
            }
        }
    }

    /// Handles a completed off-thread render result, discarding stale generations.
    fn handle_frame_ready(
        &mut self,
        id: window::Id,
        output: Arc<RgbaRenderOutput>,
    ) -> Task<Message> {
        let mut tasks = Vec::new();
        let Some(win) = self.windows.get_mut(&id) else {
            return Task::none();
        };

        win.is_computing = false;
        win.state.julia_anim_pending = false;

        // Upload the rendered RGBA8 buffer with zero-copy `Bytes` when still current (or no newer image yet).
        if output.generation == win.render_generation || win.state.mandelbrot_points.is_empty() {
            let w = output.window.pnt2.x as u32;
            let h = output.window.pnt2.y as u32;
            win.state.resized_window = output.window;
            win.state.mandelbrot_points = output.points.clone();

            let rgba_bytes = Bytes::from(output.rgba_buffer.clone());
            if let Err(err) = win.grid.replace_image_rgba_data(0, w, h, rgba_bytes) {
                tracing::warn!(?err, "failed to replace RGBA8 image tile");
                win.status = format!("Display error: {err}");
            } else {
                win.sync_analytics_tiles();
                win.status = format!("Ready ({w}x{}, {})", h, output.color_name);
            }

            // Optional Julia animation frame export (off-thread via spawn_blocking).
            if win.state.julia_save_anim && win.state.is_julia && win.state.animate_julia {
                if win.state.julia_anim_angle < 2.0 * std::f64::consts::PI {
                    let filename = format!("{}/frame_{:04}.png", self.args.directory, win.state.frame_idx);
                    let rgb = win
                        .grid
                        .image(0)
                        .map(|img| img.to_rgb_bytes().into_owned())
                        .unwrap_or_default();
                    win.state.frame_idx += 1;
                    tasks.push(Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                image::save_buffer(&filename, &rgb, w, h, image::ColorType::Rgb8)
                                    .map(|()| format!("Saved {filename}"))
                                    .map_err(|e| e.to_string())
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                        },
                        move |res| Message::SaveCompleted(id, res),
                    ));
                } else {
                    win.state.julia_save_anim = false;
                }
            }
        }

        if win.pending_recompute {
            tasks.push(self.schedule_render(id));
        }

        Task::batch(tasks)
    }

    /// Maps legacy `rug2` keyboard shortcuts to daemon actions for the focused window.
    fn handle_key_pressed(
        &mut self,
        id: window::Id,
        key: Key,
        modifiers: Modifiers,
    ) -> Task<Message> {
        match key {
            Key::Named(keyboard::key::Named::Escape) => window::close(id),
            Key::Named(keyboard::key::Named::ArrowUp) => self.update(Message::Pan(id, PanDir::Up)),
            Key::Named(keyboard::key::Named::ArrowDown) => {
                self.update(Message::Pan(id, PanDir::Down))
            }
            Key::Named(keyboard::key::Named::ArrowLeft) => {
                self.update(Message::Pan(id, PanDir::Left))
            }
            Key::Named(keyboard::key::Named::ArrowRight) => {
                self.update(Message::Pan(id, PanDir::Right))
            }
            Key::Character(ref ch) => match ch.as_str() {
                "l" | "L" => self.resize_window_by_factor(id, WIN_RESIZE_FACTOR),
                "s" | "S" => self.resize_window_by_factor(id, 1.0 / WIN_RESIZE_FACTOR),
                "a" | "A" => self.rebuild_aspect_ratio(id),
                "c" | "C" => {
                    let step = if modifiers.control() { 1.0 } else { 10.0 };
                    let delta = if modifiers.shift() || ch.as_str() == "C" {
                        step
                    } else {
                        -step
                    };
                    self.update(Message::Rotate(id, delta))
                }
                "h" | "H" => {
                    let next = self
                        .windows
                        .get(&id)
                        .is_some_and(|w| !w.state.use_histogram);
                    self.update(Message::ToggleHistogram(id, next))
                }
                "n" | "N" => {
                    let next = self
                        .windows
                        .get(&id)
                        .map_or(0, |w| (w.state.coloring + 1) % COLORING_COUNT);
                    self.update(Message::SelectColoring(id, ColoringOption(next)))
                }
                "r" if modifiers.control() => self.update(Message::ResetFullWorld(id)),
                "r" if !modifiers.shift() => self.update(Message::ResetWorld(id)),
                "R" | "r" => self.spawn_load_points_data(id),
                "i" | "I" => self.zoom_at_cursor(id, modifiers, true),
                "o" | "O" => self.zoom_at_cursor(id, modifiers, false),
                "d" if !modifiers.shift() => self.spawn_save_image_and_world(id),
                "D" | "d" => self.spawn_save_points_data(id),
                "j" | "J" => {
                    let next = self
                        .windows
                        .get(&id)
                        .is_some_and(|w| !w.state.animate_julia);
                    self.update(Message::ToggleJuliaAnim(id, next))
                }
                "t" | "T" => self.update(Message::ToggleSidebar(id)),
                _ => Task::none(),
            },
            _ => Task::none(),
        }
    }

    /// Zooms in or out around the last hovered pixel (or viewport center if not hovered).
    fn zoom_at_cursor(
        &mut self,
        id: window::Id,
        modifiers: Modifiers,
        zoom_in: bool,
    ) -> Task<Message> {
        if let Some(win) = self.windows.get_mut(&id) {
            let (px, py) = win.last_cursor_pixel.unwrap_or((
                (win.state.resized_window.pnt2.x / 2) as i32,
                (win.state.resized_window.pnt2.y / 2) as i32,
            ));
            let fine = if modifiers.control() { 0.7 } else { 1.0 };
            let step = (win.zoom_factor * fine).max(1.05);
            let factor = if zoom_in { step } else { 1.0 / step };
            zoom_world(
                px,
                py,
                &mut win.state.world,
                win.state.resized_window,
                factor,
                win.state.angle,
            );
        }
        self.schedule_render(id)
    }

    /// Scales the OS window dimensions of `id` by `factor`.
    fn resize_window_by_factor(&self, id: window::Id, factor: f32) -> Task<Message> {
        let Some(win) = self.windows.get(&id) else {
            return Task::none();
        };
        let img_w = (win.state.resized_window.pnt2.x as f32 * factor).clamp(160.0, 2400.0);
        let img_h = (win.state.resized_window.pnt2.y as f32 * factor).clamp(120.0, 1600.0);
        let sidebar = if win.show_sidebar { SIDEBAR_WIDTH } else { 0.0 };
        window::resize(id, Size::new(img_w + sidebar, img_h))
    }

    /// Restores the configured `ASPECT_RATIO` for the fractal viewport of `id`.
    fn rebuild_aspect_ratio(&self, id: window::Id) -> Task<Message> {
        let Some(win) = self.windows.get(&id) else {
            return Task::none();
        };
        let img_w = win.state.resized_window.pnt2.x as f32;
        let img_h = (img_w / ASPECT_RATIO).clamp(120.0, 1600.0);
        let sidebar = if win.show_sidebar { SIDEBAR_WIDTH } else { 0.0 };
        window::resize(id, Size::new(img_w + sidebar, img_h))
    }

    /// Saves the current fractal PNG and `world_coord.txt` off-thread.
    fn spawn_save_image_and_world(&mut self, id: window::Id) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&id) else {
            return Task::none();
        };
        let Some(img) = win.grid.image(0) else {
            win.status = "No image available to save".to_owned();
            return Task::none();
        };
        let w = img.width();
        let h = img.height();
        let rgb = img.to_rgb_bytes().into_owned();
        let dir = self.args.directory.clone();
        let world_file = self.args.world_file.clone();
        let x1 = win.state.world.pnt1.x.to_string();
        let y1 = win.state.world.pnt1.y.to_string();
        let x2 = win.state.world.pnt2.x.to_string();
        let y2 = win.state.world.pnt2.y.to_string();
        let angle = win.state.angle;
        win.status = "Saving PNG & world coordinates...".to_owned();

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    create_or_use_directory(&dir).map_err(|e| e.to_string())?;
                    let png_path = format!("{dir}/pic_{w}x{h}.png");
                    image::save_buffer(&png_path, &rgb, w, h, image::ColorType::Rgb8)
                        .map_err(|e| e.to_string())?;

                    let coord_path = format!("{dir}/{world_file}");
                    let mut file = File::create(&coord_path).map_err(|e| e.to_string())?;
                    writeln!(file, "{x1}").map_err(|e| e.to_string())?;
                    writeln!(file, "{y1}").map_err(|e| e.to_string())?;
                    writeln!(file, "{x2}").map_err(|e| e.to_string())?;
                    writeln!(file, "{y2}").map_err(|e| e.to_string())?;
                    writeln!(file, "{angle}").map_err(|e| e.to_string())?;
                    Ok(format!("Saved {png_path} & {coord_path}"))
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |res| Message::SaveCompleted(id, res),
        )
    }

    /// Serializes `mandelbrot_points` to disk off-thread.
    fn spawn_save_points_data(&mut self, id: window::Id) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&id) else {
            return Task::none();
        };
        let wnd = win.state.resized_window;
        let pts = win.state.mandelbrot_points.clone();
        let dir = self.args.directory.clone();
        let path = format!("{dir}/data_{}x{}", wnd.pnt2.x, wnd.pnt2.y);
        win.status = format!("Saving {path}...");

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    create_or_use_directory(&dir).map_err(|e| e.to_string())?;
                    save_vector_to_file(wnd, &pts, &path).map_err(|e| e.to_string())?;
                    Ok(format!("Saved {path}"))
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |res| Message::SaveCompleted(id, res),
        )
    }

    /// Deserializes `MandelbrotPoints` from disk off-thread.
    fn spawn_load_points_data(&mut self, id: window::Id) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&id) else {
            return Task::none();
        };
        let path = format!("{}/{}", self.args.directory, self.args.data_file);
        win.status = format!("Loading {path}...");

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    load_vector_from_file(&path)
                        .map(Arc::new)
                        .map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |res| Message::DataLoaded(id, res),
        )
    }

    /// Exports the current `cartesius` dashboard to PNG, SVG, 3D turntable GIF, or an interactive
    /// HTML5/SVG browser report on a background worker thread.
    fn spawn_cartesius_export(&mut self, id: window::Id, kind: ExportKind) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&id) else {
            return Task::none();
        };
        let force_3d = kind == ExportKind::AnimatedGif;
        let (items, cols, spacing, title) = win.export_items_snapshot(force_3d);
        if items.is_empty() {
            win.status = "Nothing to export yet".to_owned();
            return Task::none();
        }
        let dir = self.args.directory.clone();
        let w = win.state.resized_window.pnt2.x;
        let h = win.state.resized_window.pnt2.y;
        win.status = match kind {
            ExportKind::Png => "Exporting cartesius PNG...".to_owned(),
            ExportKind::Svg => "Exporting cartesius SVG...".to_owned(),
            ExportKind::AnimatedGif => "Rendering 3D turntable GIF (24 frames)...".to_owned(),
            ExportKind::Html => "Opening interactive HTML report...".to_owned(),
        };

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    create_or_use_directory(&dir).map_err(|e| e.to_string())?;
                    let export_grid = MultiChart::new(items)
                        .with_columns(cols)
                        .with_x_space(spacing)
                        .with_y_space(spacing)
                        .with_theme(ChartTheme::dark());

                    match kind {
                        ExportKind::Png => {
                            let path = format!("{dir}/cartesius_{w}x{h}.png");
                            export_grid
                                .export(&path, 1400, 900, ExportFormat::Png)
                                .map_err(|e| e.to_string())?;
                            Ok(format!("Exported {path}"))
                        }
                        ExportKind::Svg => {
                            let path = format!("{dir}/cartesius_{w}x{h}.svg");
                            export_grid
                                .export(&path, 1400, 900, ExportFormat::Svg)
                                .map_err(|e| e.to_string())?;
                            Ok(format!("Exported {path}"))
                        }
                        ExportKind::AnimatedGif => {
                            let path = format!("{dir}/fractal_3d_{w}x{h}.gif");
                            export_grid
                                .export(
                                    &path,
                                    800,
                                    600,
                                    ExportFormat::AnimatedGif {
                                        frames: 24,
                                        frame_delay_ms: 80,
                                    },
                                )
                                .map_err(|e| e.to_string())?;
                            Ok(format!("Exported {path}"))
                        }
                        ExportKind::Html => {
                            let path = export_grid
                                .show_in_browser(&title)
                                .map_err(|e| e.to_string())?;
                            Ok(format!("Opened {}", path.display()))
                        }
                    }
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |res| Message::SaveCompleted(id, res),
        )
    }

    /// Renders the interactive fractal canvas alongside the optional telemetry & control sidebar.
    fn view(&self, id: window::Id) -> Element<'_, Message> {
        let Some(win) = self.windows.get(&id) else {
            return Space::new().width(Length::Fill).height(Length::Fill).into();
        };

        let fractal_view = container(
            win.grid
                .to_element_with_image_events(move |ev| Message::Image(id, ev)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb8(14, 16, 22))),
            ..Default::default()
        });

        let mut layout = Row::new()
            .push(fractal_view)
            .width(Length::Fill)
            .height(Length::Fill);

        if win.show_sidebar {
            layout = layout.push(self.sidebar_view(id, win));
            layout.into()
        } else {
            let show_btn = container(
                button(text("Show (t)").size(12)).on_press(Message::ToggleSidebar(id)),
            )
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Start);

            Stack::new()
                .push(layout)
                .push(show_btn)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        }
    }

    /// Builds the integrated telemetry and control sidebar replacing the SDL text window and `dialog`.
    fn sidebar_view<'a>(&'a self, id: window::Id, win: &'a WindowState) -> Element<'a, Message> {
        let prec = win.state.world.pnt1.x.prec();
        let dx = Float::with_val(prec, &win.state.world.pnt2.x - &win.state.world.pnt1.x);
        let dy = Float::with_val(prec, &win.state.world.pnt2.y - &win.state.world.pnt1.y);

        let header = Row::new()
            .push(
                text(if win.state.is_julia {
                    "Julia Explorer"
                } else {
                    "Mandelbrot Explorer"
                })
                .size(16)
                .color(Color::from_rgb8(230, 235, 245)),
            )
            .push(Space::new().width(Length::Fill))
            .push(button(text("Hide (t)").size(12)).on_press(Message::ToggleSidebar(id)))
            .align_y(Alignment::Center);

        let mut telemetry = Column::new()
            .spacing(4)
            .push(telemetry_line("Angle", format!("{:.2}°", win.state.angle)))
            .push(telemetry_line("X Min", truncate_coord(&win.state.world.pnt1.x)))
            .push(telemetry_line("X Max", truncate_coord(&win.state.world.pnt2.x)))
            .push(telemetry_line("Delta X", format!("{:.4e}", dx.to_f64())))
            .push(telemetry_line("Y Min", truncate_coord(&win.state.world.pnt1.y)))
            .push(telemetry_line("Y Max", truncate_coord(&win.state.world.pnt2.y)))
            .push(telemetry_line("Delta Y", format!("{:.4e}", dy.to_f64())))
            .push(telemetry_line(
                "Buffer",
                format!(
                    "{} × {}",
                    win.state.resized_window.pnt2.x, win.state.resized_window.pnt2.y
                ),
            ))
            .push(telemetry_line(
                "Threads",
                rayon::current_num_threads().to_string(),
            ));

        if let Some((ref re, ref im)) = win.last_cursor_complex {
            telemetry = telemetry.push(telemetry_line("Cursor", format!("{re} + {im}i")));
        }
        if win.state.is_julia {
            telemetry = telemetry.push(telemetry_line(
                "Julia c",
                format!(
                    "({}, {})",
                    truncate_str(&win.state.julia_c.0, 12),
                    truncate_str(&win.state.julia_c.1, 12)
                ),
            ));
        }

        let coloring_picker = pick_list(
            &ColoringOption::ALL[..],
            Some(ColoringOption(win.state.coloring % COLORING_COUNT)),
            move |opt| Message::SelectColoring(id, opt),
        )
        .width(Length::Fill);

        let hist_toggle = checkbox(win.state.use_histogram)
            .label("Histogram Equalization (h)")
            .on_toggle(move |v| Message::ToggleHistogram(id, v));

        let zoom_row = Row::new()
            .spacing(6)
            .push(
                button(text("Zoom +").size(12))
                    .on_press(Message::ZoomCenter(id, win.zoom_factor)),
            )
            .push(
                button(text("Zoom −").size(12))
                    .on_press(Message::ZoomCenter(id, 1.0 / win.zoom_factor)),
            )
            .push(button(text("Reset").size(12)).on_press(Message::ResetWorld(id)))
            .push(button(text("Aspect").size(12)).on_press(Message::RebuildAspect(id)));

        let rot_row = Row::new()
            .spacing(6)
            .push(button(text("-10°").size(12)).on_press(Message::Rotate(id, -10.0)))
            .push(button(text("-1°").size(12)).on_press(Message::Rotate(id, -1.0)))
            .push(button(text("0°").size(12)).on_press(Message::ResetRotation(id)))
            .push(button(text("+1°").size(12)).on_press(Message::Rotate(id, 1.0)))
            .push(button(text("+10°").size(12)).on_press(Message::Rotate(id, 10.0)));

        let pan_row = Row::new()
            .spacing(6)
            .push(button(text("←").size(12)).on_press(Message::Pan(id, PanDir::Left)))
            .push(button(text("↑").size(12)).on_press(Message::Pan(id, PanDir::Up)))
            .push(button(text("↓").size(12)).on_press(Message::Pan(id, PanDir::Down)))
            .push(button(text("→").size(12)).on_press(Message::Pan(id, PanDir::Right)))
            .push(Space::new().width(Length::Fill))
            .push(button(text("Full").size(12)).on_press(Message::ResetFullWorld(id)));

        let io_row = Row::new()
            .spacing(6)
            .push(button(text("Save PNG").size(12)).on_press(Message::SaveImageAndWorld(id)))
            .push(button(text("Save Data").size(12)).on_press(Message::SavePointsData(id)))
            .push(button(text("Load").size(12)).on_press(Message::LoadPointsData(id)));

        let export_row_1 = Row::new()
            .spacing(6)
            .push(
                button(text("Grid PNG").size(12))
                    .on_press(Message::ExportGrid(id, ExportKind::Png)),
            )
            .push(
                button(text("Grid SVG").size(12))
                    .on_press(Message::ExportGrid(id, ExportKind::Svg)),
            );

        let export_row_2 = Row::new()
            .spacing(6)
            .push(
                button(text("3D GIF").size(12))
                    .on_press(Message::ExportGrid(id, ExportKind::AnimatedGif)),
            )
            .push(
                button(text("Open HTML").size(12))
                    .on_press(Message::ExportGrid(id, ExportKind::Html)),
            );

        let mut cartesius_views = Column::new()
            .spacing(6)
            .push(
                checkbox(win.show_histogram_plot)
                    .label("Show Iteration Histogram")
                    .on_toggle(move |v| Message::ToggleHistogramPlot(id, v)),
            );
        if win.show_histogram_plot {
            cartesius_views = cartesius_views.push(
                container(
                    checkbox(win.histogram_log_y)
                        .label("Logarithmic Y-Axis")
                        .on_toggle(move |v| Message::ToggleHistogramLogY(id, v)),
                )
                .padding(iced::Padding::new(0.0).left(18.0)),
            );
        }
        cartesius_views = cartesius_views.push(
            checkbox(win.show_3d_surface)
                .label("Show 3D Textured Surface")
                .on_toggle(move |v| Message::Toggle3DSurface(id, v)),
        );

        let mut content = Column::new()
            .spacing(10)
            .padding(12)
            .push(header)
            .push(rule::horizontal(1))
            .push(text("Telemetry").size(13).color(Color::from_rgb8(140, 175, 230)))
            .push(telemetry)
            .push(rule::horizontal(1))
            .push(text("Coloring").size(13).color(Color::from_rgb8(140, 175, 230)))
            .push(coloring_picker)
            .push(hist_toggle)
            .push(rule::horizontal(1))
            .push(text("Cartesius Views").size(13).color(Color::from_rgb8(140, 175, 230)))
            .push(cartesius_views)
            .push(rule::horizontal(1))
            .push(text("Navigation").size(13).color(Color::from_rgb8(140, 175, 230)))
            .push(zoom_row)
            .push(rot_row)
            .push(pan_row);

        if win.state.is_julia {
            content = content
                .push(rule::horizontal(1))
                .push(text("Julia Animation").size(13).color(Color::from_rgb8(140, 175, 230)))
                .push(
                    checkbox(win.state.animate_julia)
                        .label("Animate Julia Orbit (J)")
                        .on_toggle(move |v| Message::ToggleJuliaAnim(id, v)),
                )
                .push(
                    checkbox(win.state.julia_save_anim)
                        .label("Save Animation PNGs")
                        .on_toggle(move |v| Message::ToggleJuliaSaveAnim(id, v)),
                );
        }

        content = content
            .push(rule::horizontal(1))
            .push(text("Storage & Export").size(13).color(Color::from_rgb8(140, 175, 230)))
            .push(io_row)
            .push(export_row_1)
            .push(export_row_2)
            .push(rule::horizontal(1))
            .push(
                text(
                    "Drag: box-zoom · Wheel: zoom · Right-click: Julia window · t: toggle sidebar",
                )
                .size(11)
                .color(Color::from_rgb8(145, 152, 168)),
            )
            .push(
                text(&win.status)
                    .size(12)
                    .color(if win.is_computing {
                        Color::from_rgb8(245, 196, 81)
                    } else {
                        Color::from_rgb8(130, 212, 155)
                    }),
            );

        container(scrollable(content).height(Length::Fill))
            .width(Length::Fixed(SIDEBAR_WIDTH))
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb8(24, 27, 36))),
                border: Border {
                    color: Color::from_rgb8(48, 54, 68),
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            })
            .into()
    }

    /// Subscribes to window lifecycle events, keyboard shortcuts, and active timers.
    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::events().map(|(id, ev)| Message::WindowEvent(id, ev)),
            keyboard::listen().filter_map(|event| match event {
                keyboard::Event::KeyPressed { key, modifiers, .. } => {
                    Some(Message::KeyPressed(key, modifiers))
                }
                _ => None,
            }),
        ];

        let has_pending_resize = self.windows.values().any(|w| w.resize_deadline.is_some());
        if has_pending_resize {
            subs.push(time::every(Duration::from_millis(60)).map(|_| Message::ResizeDebounceTick));
        }

        let has_active_julia_anim = self
            .windows
            .values()
            .any(|w| w.state.animate_julia && w.state.is_julia);
        if has_active_julia_anim {
            subs.push(time::every(JULIA_ANIM_INTERVAL).map(|_| Message::JuliaAnimTick));
        }

        Subscription::batch(subs)
    }
}

/// Builds a compact label/value telemetry row for the sidebar.
fn telemetry_line<'a>(label: &'a str, value: String) -> Element<'a, Message> {
    Row::new()
        .spacing(6)
        .push(
            text(format!("{label}:"))
                .size(12)
                .color(Color::from_rgb8(155, 165, 185))
                .width(Length::Fixed(64.0)),
        )
        .push(
            text(value)
                .size(12)
                .color(Color::from_rgb8(225, 230, 240)),
        )
        .into()
}

/// Formats a high-precision [`Float`] to a compact display string for sidebar telemetry.
fn truncate_coord(val: &Float) -> String {
    truncate_str(&val.to_string(), 22)
}

/// Truncates a string to at most `max_chars` characters, appending `…` when shortened.
fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Constructs the initial [`AppState`] from parsed CLI arguments (including optional `--reload`).
fn build_initial_app_state(args: &Cli) -> AppState {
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
        resized_window: {
            let (w, h) = initial_fractal_dimensions();
            WndRect::with_val(0, w, 0, h)
        },
        draw_buffer: Vec::new(),
        mandelbrot_points: Vec::new(),
        is_julia: args.is_julia,
        julia_center: (
            args.julia_cr.parse().unwrap_or(0.285),
            args.julia_ci.parse().unwrap_or(0.01),
        ),
        julia_c: (args.julia_cr.clone(), args.julia_ci.clone()),
        julia_anim_angle: 0.0,
        animate_julia: false,
        julia_anim_pending: false,
        julia_radius: args.julia_radius.parse::<f64>().unwrap_or(0.05),
        julia_angle_step: args.julia_angle_step.parse::<f64>().unwrap_or(0.025),
        julia_save_anim: args.julia_save_anim,
        frame_idx: 0,
    };

    let path = format!("{}/{}", args.directory, args.world_file);
    let custom_location = args.directory != "./" || args.world_file != COORD_FILE;
    let should_load = args.reload
        || (!args.is_julia && custom_location && std::path::Path::new(&path).is_file());

    if should_load {
        match load_world_file(&path) {
            Ok((world, angle)) => {
                tracing::info!(path = %path, angle, "loaded world coordinates");
                state.world = world;
                state.angle = angle;
            }
            Err(err) => {
                tracing::warn!(path = %path, error = %err, "failed to load world file, using default bounds");
            }
        }
    }

    state.mouse_from = WrldPnt::with_val(state.world.pnt1.x.clone(), state.world.pnt1.y.clone());
    state
}

/// Parses a `world_coord.txt` file containing 4 coordinate lines and an optional rotation angle.
fn load_world_file(path: &str) -> Result<(WrldRect, f64), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut lines = BufReader::new(file).lines();

    let next_coord = |lines: &mut std::io::Lines<BufReader<File>>, label: &str| -> Result<Float, String> {
        let raw = lines
            .next()
            .ok_or_else(|| format!("missing {label} line"))?
            .map_err(|e| e.to_string())?;
        let parsed = Float::parse(raw).map_err(|_| format!("invalid {label} float"))?;
        Ok(Float::with_val(PRECISION, parsed))
    };

    let x1 = next_coord(&mut lines, "x1")?;
    let y1 = next_coord(&mut lines, "y1")?;
    let x2 = next_coord(&mut lines, "x2")?;
    let y2 = next_coord(&mut lines, "y2")?;
    let angle = match lines.next() {
        Some(Ok(raw)) => raw.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };

    Ok((WrldRect::with_val(x1, x2, y1, y2), angle))
}

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Cli::parse();
    if let Err(err) = create_or_use_directory(&args.directory) {
        tracing::warn!(dir = %args.directory, ?err, "failed to ensure output directory exists");
    }

    iced::daemon(
        move || FractalDaemon::boot(args.clone()),
        FractalDaemon::update,
        FractalDaemon::view,
    )
    .title(FractalDaemon::title)
    .theme(FractalDaemon::theme)
    .subscription(FractalDaemon::subscription)
    .antialiasing(true)
    .run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_world_coords_with_dir_flag_and_with_reload_flag() {
        #[cfg(feature = "use_f32")]
        let tol = 1e-5;
        #[cfg(not(feature = "use_f32"))]
        let tol = 1e-10;

        for argv in [
            vec!["mandelbrot_ui", "-d", "antennen"],
            vec!["mandelbrot_ui", "-r", "-d", "antennen"],
            vec!["mandelbrot_ui", "--reload", "-d", "./galaxie"],
        ] {
            let cli = Cli::try_parse_from(&argv).expect("cli parses");
            let state = build_initial_app_state(&cli);
            println!(
                "argv={argv:?} -> x1={}, x2={}, angle={}",
                state.world.pnt1.x, state.world.pnt2.x, state.angle
            );
            assert!(
                (state.world.pnt1.x.to_f64() - (-1.6746536157508)).abs() < tol,
                "expected loaded world coords for {argv:?}, got x1={}",
                state.world.pnt1.x
            );
        }
    }
}
