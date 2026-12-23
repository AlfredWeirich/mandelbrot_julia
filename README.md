# mandelbrot_julia

![Mandelbrot Explorer — Antennen](https://raw.githubusercontent.com/AlfredWeirich/mandelbrot_julia/master/assets/Antennen.png)

![Julia Animation](https://raw.githubusercontent.com/AlfredWeirich/mandelbrot_julia/master/assets/julia_orbit.gif)

<sub><em>(pictures generated with Cartesius)</em></sub>


An interactive, high-precision **Mandelbrot & Julia set explorer** and headless high-resolution fractal renderer written in Rust, built on top of [`iced`](https://github.com/iced-rs/iced) (`0.14`), [`cartesius`](https://crates.io/crates/cartesius) (`0.3.9`), [`rayon`](https://crates.io/crates/rayon), and [`rug`](https://crates.io/crates/rug) (arbitrary-precision MPFR floats).

---

## Highlights

- **Hybrid arbitrary-precision deep zooming** — defaults to `use_rug` with an automatic native **`f64` fast-path** for shallow views (~20× faster until pixel spacing drops below `1e-13`), seamlessly switching to **dynamically scaled MPFR** (`128` → up to `2048` bits as you zoom deeper) with zero-allocation per-thread scratchpads, plus pure-Rust `use_f64` and `use_f32` feature backends.
- **Multi-window native GUI (`iced::daemon`)** — right-click any point in the Mandelbrot plane to spawn an independent native Julia set window at that exact complex coordinate `c = Re + i·Im` inside the same process.
- **Interactive GPU-accelerated `cartesius` viewport** — zero-copy RGBA8 `bytes::Bytes` texture uploads, rotation-aware left-drag box-zoom with a live selection overlay, cursor-centered scroll-wheel zoom, live complex cursor readouts, viewport **Undo/Redo history** (`Backspace` / `Ctrl+z` / `Ctrl+y`), and debounced window resizing.
- **Non-blocking parallel engine with cooperative cancellation & progressive preview** — Rayon scanline rendering runs off the UI thread via `tokio::task::spawn_blocking`, immediately cancelling stale in-flight jobs on rapid zoom/pan and displaying a fast `1/4`-resolution preview pass before refining heavy deep-zoom frames.
- **Dynamic iteration control** — adjust `max_iter` live (`100`–`100,000`) via sidebar buttons, `[` / `]` shortcuts, or enable **Auto Max Iter** to scale the iteration budget automatically with zoom depth.
- **Built-in `cartesius` analytics & 3D views** — toggle a live **Iteration Distribution Histogram** (linear or logarithmic Y-axis) and an interactive **GPU-textured 3D Fractal Landscape** (`Surface3D::with_texture`, height `z = ln(1 + iter)`) with drag rotation, scroll zoom, and camera persistence across recoloring.
- **Rich export & scene pipeline** — save lossless PNGs + `world_coord.txt` + full **`scene.toml`** metadata (coloring, histogram, `max_iter`, rotation, Julia `c`), binary `MandelbrotPoints` snapshots (zero-dependency little-endian format), full `cartesius` dashboard PNG/SVG exports, **24-frame 3D turntable animated GIFs**, and self-contained interactive **HTML5/SVG browser reports**.
- **6 coloring algorithms + histogram equalization** — instant recoloring without recomputing escape-time iterations (`smooth_color`, `simple_color_1..3`, `procedural_color`, `range_color`, plus cumulative histogram equalization).
- **Julia orbit animations** — animate `c` along a circular orbit around a center point and optionally write numbered PNG frames (`frame_0000.png`, …) for video encoding.
- **Headless high-resolution renderer (`--bin image`)** — render poster-scale Mandelbrot or Julia images (e.g. 4K or 21000×13440) directly from saved `world_coord.txt` files in PNG or JPEG format.

---

## Prerequisites

- **Rust toolchain:** Rust `1.88+` (Edition 2024 dependency support for `cartesius`).
- **Default `use_rug` backend:** Builds GMP/MPFR via `gmp-mpfr-sys` (requires standard C build tools / `m4`; on macOS Xcode Command Line Tools are sufficient).
- **Pure-Rust alternative:** If you want to build without GMP/MPFR, use `--no-default-features --features use_f64` (or `use_f32`).

---

## Quick Start

Launch the interactive explorer (defaults to `mandelbrot_ui`):

```bash
cargo run --release
```

For maximum CPU throughput on your machine:

```bash
RUSTFLAGS="-C target-cpu=native" cargo run --release
```

Reload one of the saved coordinate locations (for example `./galaxie` or `./antennen` — `world_coord.txt` is loaded automatically when present in a `-d` directory):

```bash
cargo run --release -- -d ./galaxie
```

Start directly in Julia set mode with animated orbit frame export:

```bash
cargo run --release -- \
  --is-julia \
  --julia-cr 0.285 \
  --julia-ci 0.01 \
  --julia-radius 0.05 \
  --julia-angle-step 0.126 \
  --julia-save-anim \
  --directory ./tmp
```

---

## Interactive Controls

### Mouse

| Action | Behavior |
| :--- | :--- |
| **Left-drag** | Box-zoom into the selected region (supports rotated viewports) |
| **Scroll wheel** | Zoom in / out centered on the cursor (hold `Ctrl` for fine zoom) |
| **Right-click** | Open a new native Julia set window for the clicked complex coordinate |
| **Hover** | Display live complex-plane cursor coordinates in the sidebar |
| **3D tile drag / scroll** | Rotate and zoom the interactive 3D textured fractal landscape |

### Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `Esc` | Close the focused window (exits when the last window closes) |
| `Arrow keys` | Pan the viewport (aligned with current rotation angle) |
| `i` / `o` | Zoom in / out at the cursor (`Ctrl` for finer step) |
| `c` / `C` | Rotate counter-clockwise / clockwise by `10°` (`Ctrl` for `1°`) |
| `l` / `s` | Enlarge / shrink window dimensions |
| `a` | Restore default aspect ratio |
| `h` | Toggle cumulative histogram equalization (instant recolor) |
| `n` | Cycle to the next coloring algorithm (instant recolor) |
| `[` / `]` | Halve / double `max_iter` (disables Auto Max Iter) |
| `Backspace` / `Ctrl+z` | Undo previous viewport / iteration change |
| `Ctrl+y` / `Ctrl+Shift+z` | Redo viewport / iteration change |
| `r` | Reset to the initial view of this window (loaded `scene.toml` / `world_coord.txt` or default bounds) |
| `Ctrl+r` | Reset to the full default Mandelbrot bounds (`angle = 0°`) |
| `R` (`Shift+r`) | Load saved `MandelbrotPoints` binary data file |
| `d` | Save `pic_{w}x{h}.png`, `world_coord.txt`, and `scene.toml` |
| `D` (`Shift+d`) | Save `MandelbrotPoints` binary file (`data_{w}x{h}`) |
| `j` / `J` | Toggle Julia orbit animation (in Julia windows) |
| `t` | Show / hide the telemetry & controls sidebar (also via `Hide (t)` / `Show (t)` button) |

### Sidebar Controls & Buttons

The collapsible sidebar displays live telemetry (rotation angle, `X/Y` bounds & spans, buffer size, Rayon thread count, hovered complex cursor coordinate, and Julia `c` parameter) alongside grouped controls:

| Section | Control | Function |
| :--- | :--- | :--- |
| **Header** | `Hide (t)` / `Show (t)` | Collapse the sidebar for a full-window fractal view, or restore it via the floating `Show (t)` button in the top-right corner |
| **Coloring** | Coloring dropdown | Select any of the 6 palettes (`smooth_color`, `simple_color_1..3`, `procedural_color`, `range_color`) with instant recoloring |
| **Coloring** | `Histogram Equalization (h)` | Toggle cumulative histogram contrast normalization without recomputing iterations |
| **Iterations** | `÷2` / `-500` / `+500` / `×2` / `1k` | Adjust `max_iter` (`100`–`100,000`) manually and re-render |
| **Iterations** | `Auto Max Iter (by zoom depth)` | Scale `max_iter` automatically from `1000` up to `50,000` as zoom depth increases |
| **Cartesius Views** | `Show Iteration Histogram` | Toggle a live interactive 2D escape-time distribution chart next to the fractal |
| **Cartesius Views** | `Logarithmic Y-Axis` | Switch the iteration histogram between logarithmic and linear Y scaling (shown when the histogram is enabled) |
| **Cartesius Views** | `Show 3D Textured Surface` | Toggle an interactive GPU-textured 3D height-field landscape (`z = ln(1 + iter)`) draped with the current fractal image |
| **Navigation** | `← Back (N)` / `Fwd (M) →` | Step backward or forward through the per-window viewport history (`Backspace` / `Ctrl+z` / `Ctrl+y`) |
| **Navigation** | `Zoom +` / `Zoom −` | Zoom in or out around the viewport center by `--zoom-factor` |
| **Navigation** | `Reset` | Reset to the initial view of this window (loaded `world_coord.txt` or default bounds) |
| **Navigation** | `Full` | Reset to the full default Mandelbrot bounds (`angle = 0°`, shortcut `Ctrl+r`) |
| **Navigation** | `Aspect` | Resize window height to restore the default aspect ratio |
| **Navigation** | `-10°` / `-1°` / `0°` / `+1°` / `+10°` | Rotate the viewport in coarse (`10°`) or fine (`1°`) steps, or reset rotation to `0°` |
| **Navigation** | `←` / `↑` / `↓` / `→` | Pan the viewport in the current rotated coordinate frame |
| **Julia Animation** *(Julia windows only)* | `Animate Julia Orbit (J)` | Start or stop animating the Julia constant `c` along its circular orbit (~30 FPS, flicker-free) |
| **Julia Animation** *(Julia windows only)* | `r = …` (`÷2` / `×2` / `0.05`) | Halve, double, or reset the Julia orbit radius (`1e-5`–`2.0`) live while animating |
| **Julia Animation** *(Julia windows only)* | `Δθ = …` (`÷2` / `×2` / `0.025`) | Halve, double, or reset the angular step per frame (`0.001`–`0.5` rad) live |
| **Julia Animation** *(Julia windows only)* | `Save Animation PNGs` | Export each rendered animation frame as `<directory>/frame_0000.png`, … for one full revolution |
| **Storage & Export** | `Save PNG` | Save `<directory>/pic_<w>x<h>.png`, legacy `<directory>/world_coord.txt`, and full `<directory>/scene.toml` (off-thread) |
| **Storage & Export** | `Save Data` | Serialize computed iteration data (`MandelbrotPoints`) to `<directory>/data_<w>x<h>` |
| **Storage & Export** | `Load` | Load previously saved iteration data from `<directory>/<data-file>` without recomputing |
| **Storage & Export** | `Grid PNG` / `Grid SVG` | Export the active `cartesius` dashboard (fractal + any visible histogram/3D tiles) to `<directory>/cartesius_<w>x<h>.png` or `.svg` |
| **Storage & Export** | `3D GIF` | Render a 24-frame turntable animated GIF of the 3D fractal landscape to `<directory>/fractal_3d_<w>x<h>.gif` (works even while the 3D tile is hidden) |
| **Storage & Export** | `Open HTML` | Generate a self-contained interactive HTML5/SVG report and open it in the default web browser |

---

## CLI Reference

### Interactive Explorer (`mandelbrot_ui`)

```text
cargo run --release -- [OPTIONS]
```

| Flag | Default | Description |
| :--- | :--- | :--- |
| `-r`, `--reload` | `false` | Force-load initial world bounds and rotation angle from `<directory>/<world-file>` (also loaded automatically when `-d` or `-c` points to an existing world file in Mandelbrot mode) |
| `-d`, `--directory <DIR>` | `./` | Directory used for reading/writing images, coordinates, data files, and exports |
| `-c`, `--world-file <FILE>` | `world_coord.txt` | World coordinate file name |
| `-D`, `--data-file <FILE>` | `world_data` | Binary iteration data file loaded on `Shift+R` / **Load** |
| `-z`, `--zoom-factor <F32>` | `1.5` | Zoom multiplier per zoom step |
| `--max-iter <USIZE>` | `1000` *(or `scene.toml`)* | Override maximum escape-time iteration count |
| `--auto-max-iter` | `false` *(or `scene.toml`)* | Automatically scale `max_iter` with zoom depth |
| `--is-julia` | `false` | Launch directly in Julia set mode |
| `--julia-cr <STR>` | `0.285` | Real part of Julia constant `c` |
| `--julia-ci <STR>` | `0.01` | Imaginary part of Julia constant `c` |
| `--julia-radius <STR>` | `0.05` | Orbit radius for Julia animation |
| `--julia-angle-step <STR>` | `0.025` | Angular increment (radians) per Julia animation frame |
| `--julia-save-anim` | `false` | Save each rendered Julia animation frame as `frame_0000.png`, … for one full revolution |

### Headless High-Resolution Renderer (`--bin image`)

Render ultra-high-resolution images directly from a saved `world_coord.txt` without opening a GUI window:

```bash
cargo run --release --bin image -- \
  --width 3840 \
  --height 2160 \
  --format png \
  --coloring 4 \
  --histogram \
  --directory ./galaxie
```

| Flag | Default | Description |
| :--- | :--- | :--- |
| `-w`, `--width <PX>` | `1000` | Output image width in pixels |
| `-H`, `--height <PX>` | `width / ASPECT_RATIO` | Optional explicit output image height in pixels |
| `-d`, `--directory <DIR>` | `./` | Directory containing `scene.toml` / `world_coord.txt` and receiving the rendered image |
| `-c`, `--world-file <FILE>` | `world_coord.txt` | Input coordinate/scene file (`scene.toml` is auto-loaded when present in `-d` unless a custom file is given) |
| `--coloring <0..5>` | *from `scene.toml` or `0`* | Override coloring algorithm (`0=smooth`, `1=simple_1`, `2=simple_2`, `3=simple_3`, `4=procedural`, `5=range`) |
| `--histogram` / `--no-histogram` | *from `scene.toml` or `false`* | Enable or force-disable cumulative histogram equalization |
| `--max-iter <USIZE>` | *from `scene.toml` or `1000`* | Override maximum escape-time iteration count |
| `--auto-max-iter` | *from `scene.toml` or `false`* | Automatically scale `max_iter` from zoom depth |
| `-f`, `--format <FMT>` | `jpeg` | Output format: `jpeg` or `png` |
| `--is-julia` | *from `scene.toml` or `false`* | Render a Julia set (`julia_{w}x{h}.<ext>`) instead of Mandelbrot (`pic_{w}x{h}.<ext>`) |
| `--julia-cr <STR>` | *from `scene.toml` or `0.285`* | Real part of Julia constant `c` |
| `--julia-ci <STR>` | *from `scene.toml` or `0.01`* | Imaginary part of Julia constant `c` |

### Workflow: `mandelbrot_ui` → `image` (High-Resolution Rendering)

`mandelbrot_ui` and the headless `image` binary are designed to work together: explore interactively at screen resolution first, then re-render the exact same view at poster resolution.

1. **Explore and save coordinates in `mandelbrot_ui`:**
   Start the explorer pointing to a target directory (defaults to `./` if `-d` is omitted):
   ```bash
   cargo run --release -- -d ./my_fractal
   ```
   Zoom, pan, rotate, choose your coloring / histogram / `max_iter`, then press **`d`** (or click **Save PNG** in the sidebar).

2. **Where the saved files live:**
   `mandelbrot_ui` writes three files into `<directory>` (e.g. `./my_fractal/`):
   - `pic_<w>x<h>.png` — a preview image at the current window resolution.
   - `scene.toml` — complete human-readable scene state (full-precision bounds, rotation angle, `max_iter`, `auto_max_iter`, coloring index, histogram toggle, and Julia `c` parameters).
   - `world_coord.txt` (or the custom name passed via `-c` / `--world-file`) — legacy 5-line coordinate file kept for full backwards compatibility.

3. **Re-render at high resolution with `image`:**
   Point `--bin image` to the same directory — it automatically reads `scene.toml` (falling back to `world_coord.txt` for older folders) so palette, histogram, `max_iter`, rotation, and Julia mode match the GUI out of the box:
   ```bash
   # Re-render the saved scene at 4K lossless PNG (all scene settings inherited automatically)
   cargo run --release --bin image -- -d ./my_fractal -w 4000 -f png
   ```
   Any flag passed on the command line (such as `--coloring`, `--no-histogram`, or `--max-iter 8000`) overrides the corresponding value from `scene.toml`. The finished high-resolution image is written to `<directory>/pic_<w>x<h>.<ext>` (or `julia_<w>x<h>.<ext>`). You can also reopen any saved location in the GUI later via `cargo run --release -- -d ./my_fractal`.

---

## Precision Backends (Cargo Features)

Choose the numerical precision at compile time via Cargo feature flags:

| Feature | Precision | Speed | External C Libs | Command |
| :--- | :--- | :--- | :--- | :--- |
| `use_rug` *(default)* | Hybrid `f64` fast-path + dynamic MPFR (`128` → `2048`-bit) | Very fast shallow / High deep zoom | GMP / MPFR | `cargo run --release` |
| `use_f64` | IEEE 754 `f64` | Very fast | None | `cargo run --release --no-default-features --features use_f64` |
| `use_f32` | IEEE 754 `f32` | Fastest | None | `cargo run --release --no-default-features --features use_f32` |

> **Tip:** In `use_rug` mode, the engine automatically runs in native `f64` while pixel spacing is above `1e-13` and upgrades MPFR bit precision automatically beyond the baseline `PRECISION` (`128` bits in `src/constants.rs`) up to `2048` bits as you zoom deeper.

---

## Project Structure

```text
src/
├── ui_main.rs        # Multi-window iced 0.14 + cartesius 0.3.8 interactive explorer
├── image_writer.rs   # Headless high-resolution PNG/JPEG batch renderer
├── engine.rs         # GUI-free Send-safe Rayon compute engine (RGB8 & zero-copy RGBA8)
├── fractal.rs        # Escape-time & convergence iterators with thread-local scratchpads
├── geometry.rs       # World/window coordinate transforms, rotation, pan, and zoom math
├── coloring.rs       # GUI-independent Rgb type, 6 palettes, and histogram equalization
├── renderer.rs       # RGB8 and opaque RGBA8 pixel buffer painters
├── charts.rs         # cartesius builders for iteration histograms & 3D textured surfaces
├── storage.rs        # Zero-dependency little-endian binary persistence (StorageError)
├── number.rs         # Precision abstraction layer (rug::Float / native f64 / native f32)
├── app.rs            # Core AppState model
├── constants.rs      # Default bounds, iteration limits, zoom & precision constants
└── lib.rs            # Library crate root
```

---

## Development & Verification

Run the test suite and strict linter across all numerical backends:

```bash
# Default 128-bit rug backend
cargo clippy --all-targets -- -D warnings
cargo test

# Pure-Rust f64 and f32 backends
cargo test --no-default-features --features use_f64
cargo test --no-default-features --features use_f32
```

Control structured `tracing` logs at runtime via `RUST_LOG`:

```bash
RUST_LOG=debug cargo run --release
```
