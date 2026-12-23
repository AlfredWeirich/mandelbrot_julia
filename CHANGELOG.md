# Changelog

All notable changes to `mandelbrot_julia` will be documented in this file.

## [0.2.3] - 2026-12-23

### Added
- **Hybrid precision engine (`f64` fast-path + dynamic MPFR precision):**
  - Default `use_rug` builds automatically dispatch to a zero-allocation native `f64` scanline kernel (`fill_world_rows_f64`) whenever pixel spacing is above `1e-13 * max_coord` (~19–23× faster shallow exploration), seamlessly switching to arbitrary-precision MPFR on deep zooms.
  - Automatic MPFR bit-precision scaling (`ensure_world_precision`, `128` → up to `2048` bits) as you zoom past 128-bit limits, plus precision auto-sizing when loading coordinate/scene files.
  - Active compute engine (`f64 (fast)`, `rug 128-bit`, `f32`) displayed live in sidebar telemetry and status bar.
- **Dynamic `max_iter` control & zoom-depth auto-scaling:**
  - Runtime `max_iter` (`100`–`100,000`) propagated through `fractal`, `engine`, `coloring`, `renderer`, `charts`, `mandelbrot_ui`, and `--bin image`.
  - Sidebar **Iterations** controls (`÷2`, `-500`, `+500`, `×2`, `1k`, and `Auto Max Iter` checkbox), `[` / `]` keyboard shortcuts, and `--max-iter` / `--auto-max-iter` CLI flags.
- **Cooperative job cancellation & coarse-to-fine progressive preview:**
  - In-flight Rayon compute jobs abort cooperatively via `AtomicBool` within ~1 scanline when a newer zoom/pan/resize request arrives or a window closes.
  - Heavy renders (`rug` precision, `max_iter > 2000`, or >1.5M pixels) render a fast `1/4`-resolution preview pass first (upscaled to exact viewport dimensions so mouse coordinates stay accurate) before refining to full resolution.
- **Viewport Undo/Redo history & full `scene.toml` persistence:**
  - Per-window 64-step Undo/Redo history (`Backspace` / `Ctrl+z` / `Ctrl+y`, plus `← Back` / `Fwd →` sidebar buttons).
  - Zero-dependency TOML scene files (`FractalScene` in `scene.toml`) written alongside backwards-compatible `world_coord.txt` on save, preserving bounds, angle, `max_iter`, `auto_max_iter`, coloring, histogram equalization, and Julia `c` across both `mandelbrot_ui` and `--bin image` (with CLI flags overriding scene defaults, plus `--no-histogram`).
- **Live Julia animation controls & test runner:**
  - Added live orbit radius (`r`, `÷2` / `×2` / `0.05`) and angular speed (`Δθ`, `÷2` / `×2` / `0.025`) controls to the Julia sidebar.
  - Added `./test_all.sh` (`--bench` optional) to run `cargo clippy --all-targets -- -D warnings` and `cargo test` across all three numeric backends.

### Changed
- Reduced `JULIA_ANIM_INTERVAL` from `150 ms` (~6.6 FPS) to `33 ms` (~30 FPS) and paired with `cartesius 0.3.10`'s synchronous `wgpu` 2D image shader for flicker-free Julia animations.

## [0.2.2] - 2026-12-23

### Added
- Algorithmic fractal-engine performance optimizations (`src/fractal.rs`, `src/engine.rs`, `src/number.rs`):
  - O(1) main-cardioid and period-2-bulb interior early-out (`is_in_cardioid_or_period2_bulb`) with a conservative `1e-10` boundary safety margin for arbitrary-precision deep zooms.
  - Strided exact Brent cycle detection in `mandelbrot_escape_time` and `julia_iter` (zero allocations, zero false positives) to terminate early on attracting interior orbits.
  - Exponent-guarded escape check (`escape_norm_sq`) avoiding 128-bit MPFR addition and `to_f64` conversion on >99.8% of iterations, paired with MPFR's specialized `mpfr_sqr` (`assign_square`).
  - Single-allocation row-major parallel rendering (`compute_fractal_points` + `fill_world_rows`) using fine-grained 4-row Rayon chunks (`par_chunks_mut`) and per-scanline affine X-stepping.
- Manual release benchmark `engine::tests::bench_render_performance` (`--ignored`) and unit tests for interior early-out and Brent cycle detection.
- `CHANGELOG.md` (included in `Cargo.toml` package metadata).

### Fixed
- Adjusted float comparison tolerance in `mandelbrot_ui`'s CLI world-coordinate loading test so `cargo test --no-default-features --features use_f32` passes cleanly.

## [0.2.1] - 2026-12-23

### Added
- Preview screenshot (`Antennen.png`) embedded at the top of `README.md`.

### Changed
- `mandelbrot_ui` now synchronizes active histogram and 3D textured surface tiles **in-place** (`sync_analytics_tiles` via `update_chart` / `update_chart3d`) across frame updates, recoloring, log-Y toggles, and loaded data files, preserving interactive 3D camera zoom, pan, and rotation deltas.
- Upgraded `cartesius` dependency to `0.3.9` (fixes GPU texture/mesh pointer-ABA cache collisions in `shader_3d`).

## [0.2.0] - 2026-12-22

### Added
- Complete migration from `sdl2` / `sdl2_ttf` / `font-kit` / Unix-socket `dialog` to **`iced 0.14`** + **`cartesius 0.3.8`**:
  - Multi-window native `iced::daemon` explorer (`mandelbrot_ui`, set as `default-run`): right-click any Mandelbrot coordinate to open an independent live Julia set window in-process.
  - Interactive `cartesius::RawImage` viewport with zero-copy RGBA8 GPU texture uploads, rotation-aware left-drag box-zoom, cursor-centered scroll-wheel zoom, live complex cursor coordinates, and debounced dynamic resizing (900 px initial height).
  - Non-blocking Rayon computation off the UI thread (`tokio::task::spawn_blocking`) with generation-based stale-frame coalescing.
  - Collapsible telemetry & controls sidebar (`Hide (t)` / floating `Show (t)` button) with instant recoloring across all 6 palettes and histogram equalization.
  - Built-in `cartesius` analytics views: toggleable **Iteration Distribution Histogram** (linear / logarithmic Y-axis) and GPU-textured **3D Fractal Landscape** (`Surface3D::with_texture`, `z = ln(1 + iter)`).
  - Direct exports from the sidebar: PNG + `world_coord.txt`, binary `MandelbrotPoints` save/load, `cartesius` dashboard PNG/SVG, 24-frame **3D Turntable Animated GIF**, and self-contained interactive **HTML5/SVG browser reports**.
- Auto-loading of `<directory>/<world_file>` when launching with `-d <dir>` or `-c <file>` in Mandelbrot mode; separated `r` / `Reset` (restore window's initial view) from `Ctrl+r` / `Full` (restore full default Mandelbrot bounds).
- Extended headless high-resolution renderer (`--bin image`) with `--height`, `--coloring`, `--histogram`, `--format <jpeg|png>`, and Julia flags (`--is-julia`, `--julia-cr`, `--julia-ci`).
- Comprehensive English `README.md` and crates.io packaging metadata (`Edition 2024`, `rust-version = "1.88"`, dual MIT / Apache-2.0 license, `include` whitelist).

### Changed
- Replaced `bincode 1.3.3` in `src/storage.rs` with zero-dependency little-endian `std::io` persistence (100% binary-compatible with legacy `bincode 1.x` data files) and typed `StorageError` (`thiserror`).
- Decoupled core coloring and engine modules from GUI types (`Rgb` struct, `src/engine.rs`, `src/charts.rs`) and replaced `println!` with structured `tracing`.
- Updated `crossbeam-epoch` to `0.9.21` (`cargo audit`: 0 vulnerabilities).

### Removed
- Removed `sdl2`, `font-kit`, `bincode`, `src/rug2_main.rs`, `src/dialog.rs`, and Unix-socket IPC (`SOCKET_PATH`).

## [0.1.0] - 2024-12-09

### Added
- Initial SDL2-based Mandelbrot & Julia set explorer (`rug2`), Unix-socket CLI companion (`dialog`), and headless JPEG renderer (`image`) supporting `use_rug`, `use_f64`, and `use_f32` precision backends.
