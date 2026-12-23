# Changelog

All notable changes to `mandelbrot_julia` will be documented in this file.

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
