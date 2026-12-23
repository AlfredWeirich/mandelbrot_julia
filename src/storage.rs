use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::constants::{COORD_FILE, MAX_DIVERGENCE_ITER, PRECISION};
use crate::geometry::{MandelbrotPoint, WndRect, WrldRect};
use crate::number::{Float, precision_for_decimal_str};

/// Default filename for full fractal scene metadata (TOML format).
pub const SCENE_FILE: &str = "scene.toml";

/// Upper bound on deserialized point counts to prevent OOM on corrupted files (`100M` pixels).
const MAX_POINTS_PER_FILE: usize = 100_000_000;

/// Domain errors returned when persisting or loading fractal data and scene files.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// Filesystem I/O failure.
    #[error("storage I/O error: {0}")]
    Io(#[from] io::Error),
    /// Data or scene file syntax/bounds are invalid or exceed safety limits.
    #[error("invalid fractal data file: {0}")]
    InvalidData(String),
}

/// Complete, human-readable fractal scene specification persisted in [`SCENE_FILE`] (`scene.toml`)
/// with seamless fallback to legacy 5-line `world_coord.txt` files.
#[derive(Clone, Debug, PartialEq)]
pub struct FractalScene {
    /// Minimum real bound (`x1`) as a full-precision decimal string.
    pub x1: String,
    /// Minimum imaginary bound (`y1`) as a full-precision decimal string.
    pub y1: String,
    /// Maximum real bound (`x2`) as a full-precision decimal string.
    pub x2: String,
    /// Maximum imaginary bound (`y2`) as a full-precision decimal string.
    pub y2: String,
    /// Viewport rotation angle in degrees.
    pub angle: f64,
    /// Maximum escape-time iteration count.
    pub max_iter: usize,
    /// Whether `max_iter` scales automatically with zoom depth.
    pub auto_max_iter: bool,
    /// Active coloring algorithm index (`0..COLORING_COUNT`).
    pub coloring: u8,
    /// Whether cumulative histogram equalization is enabled.
    pub use_histogram: bool,
    /// Whether this scene represents a Julia set (`true`) or Mandelbrot set (`false`).
    pub is_julia: bool,
    /// Real component of the Julia constant `c`.
    pub julia_cr: String,
    /// Imaginary component of the Julia constant `c`.
    pub julia_ci: String,
}

impl FractalScene {
    /// Builds a [`FractalScene`] from runtime world bounds and rendering parameters.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn from_world(
        world: &WrldRect,
        angle: f64,
        max_iter: usize,
        auto_max_iter: bool,
        coloring: u8,
        use_histogram: bool,
        is_julia: bool,
        julia_c: &(String, String),
    ) -> Self {
        Self {
            x1: world.pnt1.x.to_string(),
            y1: world.pnt1.y.to_string(),
            x2: world.pnt2.x.to_string(),
            y2: world.pnt2.y.to_string(),
            angle,
            max_iter: max_iter.max(1),
            auto_max_iter,
            coloring,
            use_histogram,
            is_julia,
            julia_cr: julia_c.0.clone(),
            julia_ci: julia_c.1.clone(),
        }
    }

    /// Parses the stored decimal bounds into a [`WrldRect`], automatically sizing MPFR
    /// precision to preserve all digits present in the coordinate strings.
    pub fn to_world_rect(&self) -> Result<WrldRect, StorageError> {
        let prec = precision_for_decimal_str(&self.x1, PRECISION)
            .max(precision_for_decimal_str(&self.y1, PRECISION))
            .max(precision_for_decimal_str(&self.x2, PRECISION))
            .max(precision_for_decimal_str(&self.y2, PRECISION));

        let parse_coord = |raw: &str, label: &str| -> Result<Float, StorageError> {
            let parsed = Float::parse(raw)
                .map_err(|_| StorageError::InvalidData(format!("invalid {label} float: {raw}")))?;
            Ok(Float::with_val(prec, parsed))
        };

        let x1 = parse_coord(&self.x1, "x1")?;
        let y1 = parse_coord(&self.y1, "y1")?;
        let x2 = parse_coord(&self.x2, "x2")?;
        let y2 = parse_coord(&self.y2, "y2")?;
        Ok(WrldRect::with_val(x1, x2, y1, y2))
    }

    /// Writes the full scene in clean TOML format (`scene.toml`) without external dependencies.
    pub fn save_toml(&self, path: &str) -> Result<(), StorageError> {
        let file = File::create(path)?;
        let mut w = BufWriter::new(file);
        writeln!(w, "# mandelbrot_julia scene file (v1)")?;
        writeln!(w, "x1 = \"{}\"", escape_toml_str(&self.x1))?;
        writeln!(w, "y1 = \"{}\"", escape_toml_str(&self.y1))?;
        writeln!(w, "x2 = \"{}\"", escape_toml_str(&self.x2))?;
        writeln!(w, "y2 = \"{}\"", escape_toml_str(&self.y2))?;
        writeln!(w, "angle = {}", self.angle)?;
        writeln!(w, "max_iter = {}", self.max_iter.max(1))?;
        writeln!(w, "auto_max_iter = {}", self.auto_max_iter)?;
        writeln!(w, "coloring = {}", self.coloring)?;
        writeln!(w, "use_histogram = {}", self.use_histogram)?;
        writeln!(w, "is_julia = {}", self.is_julia)?;
        writeln!(w, "julia_cr = \"{}\"", escape_toml_str(&self.julia_cr))?;
        writeln!(w, "julia_ci = \"{}\"", escape_toml_str(&self.julia_ci))?;
        w.flush()?;
        Ok(())
    }

    /// Parses a [`FractalScene`] from a TOML scene file written by [`Self::save_toml`].
    pub fn load_toml(path: &str) -> Result<Self, StorageError> {
        let content = fs::read_to_string(path)?;
        let mut x1: Option<String> = None;
        let mut y1: Option<String> = None;
        let mut x2: Option<String> = None;
        let mut y2: Option<String> = None;
        let mut angle = 0.0_f64;
        let mut max_iter = MAX_DIVERGENCE_ITER;
        let mut auto_max_iter = false;
        let mut coloring = 0_u8;
        let mut use_histogram = false;
        let mut is_julia = false;
        let mut julia_cr = String::from("0.285");
        let mut julia_ci = String::from("0.01");

        for (line_idx, raw_line) in content.lines().enumerate() {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() || line.starts_with('[') {
                continue;
            }
            let Some((raw_key, raw_val)) = line.split_once('=') else {
                return Err(StorageError::InvalidData(format!(
                    "{path}:{}: expected `key = value`",
                    line_idx + 1
                )));
            };
            let key = raw_key.trim();
            let val = raw_val.trim();

            match key {
                "x1" => x1 = Some(parse_toml_string(val)?),
                "y1" => y1 = Some(parse_toml_string(val)?),
                "x2" => x2 = Some(parse_toml_string(val)?),
                "y2" => y2 = Some(parse_toml_string(val)?),
                "angle" => {
                    angle = val.parse::<f64>().map_err(|e| {
                        StorageError::InvalidData(format!("invalid angle `{val}`: {e}"))
                    })?;
                }
                "max_iter" => {
                    max_iter = val
                        .parse::<usize>()
                        .map_err(|e| {
                            StorageError::InvalidData(format!("invalid max_iter `{val}`: {e}"))
                        })?
                        .max(1);
                }
                "auto_max_iter" => {
                    auto_max_iter = val.parse::<bool>().map_err(|e| {
                        StorageError::InvalidData(format!("invalid auto_max_iter `{val}`: {e}"))
                    })?;
                }
                "coloring" => {
                    coloring = val.parse::<u8>().map_err(|e| {
                        StorageError::InvalidData(format!("invalid coloring `{val}`: {e}"))
                    })?;
                }
                "use_histogram" => {
                    use_histogram = val.parse::<bool>().map_err(|e| {
                        StorageError::InvalidData(format!("invalid use_histogram `{val}`: {e}"))
                    })?;
                }
                "is_julia" => {
                    is_julia = val.parse::<bool>().map_err(|e| {
                        StorageError::InvalidData(format!("invalid is_julia `{val}`: {e}"))
                    })?;
                }
                "julia_cr" => julia_cr = parse_toml_string(val)?,
                "julia_ci" => julia_ci = parse_toml_string(val)?,
                _ => {
                    // Forward-compatible: ignore unknown keys from newer versions.
                    tracing::debug!(key, path, "ignoring unknown scene.toml key");
                }
            }
        }

        let missing = |name: &str| StorageError::InvalidData(format!("missing `{name}` in {path}"));
        Ok(Self {
            x1: x1.ok_or_else(|| missing("x1"))?,
            y1: y1.ok_or_else(|| missing("y1"))?,
            x2: x2.ok_or_else(|| missing("x2"))?,
            y2: y2.ok_or_else(|| missing("y2"))?,
            angle,
            max_iter,
            auto_max_iter,
            coloring,
            use_histogram,
            is_julia,
            julia_cr,
            julia_ci,
        })
    }

    /// Writes the legacy 5-line `world_coord.txt` (`x1`, `y1`, `x2`, `y2`, `angle`).
    pub fn save_world_coord(&self, path: &str) -> Result<(), StorageError> {
        let file = File::create(path)?;
        let mut w = BufWriter::new(file);
        writeln!(w, "{}", self.x1)?;
        writeln!(w, "{}", self.y1)?;
        writeln!(w, "{}", self.x2)?;
        writeln!(w, "{}", self.y2)?;
        writeln!(w, "{}", self.angle)?;
        w.flush()?;
        Ok(())
    }

    /// Loads a legacy 4-or-5-line `world_coord.txt` into a [`FractalScene`] with default
    /// rendering metadata (`max_iter = 1000`, `coloring = 0`, `use_histogram = false`).
    pub fn load_world_coord(path: &str) -> Result<Self, StorageError> {
        let file = File::open(path)?;
        let mut lines = BufReader::new(file).lines();

        let next_line = |lines: &mut io::Lines<BufReader<File>>,
                         label: &str|
         -> Result<String, StorageError> {
            let raw = lines
                .next()
                .ok_or_else(|| StorageError::InvalidData(format!("missing {label} line in {path}")))??;
            Ok(raw.trim().to_owned())
        };

        let x1 = next_line(&mut lines, "x1")?;
        let y1 = next_line(&mut lines, "y1")?;
        let x2 = next_line(&mut lines, "x2")?;
        let y2 = next_line(&mut lines, "y2")?;
        let angle = match lines.next() {
            Some(Ok(raw)) => raw.trim().parse::<f64>().map_err(|e| {
                StorageError::InvalidData(format!("invalid angle `{raw}` in {path}: {e}"))
            })?,
            Some(Err(err)) => return Err(StorageError::Io(err)),
            None => 0.0,
        };

        let scene = Self {
            x1,
            y1,
            x2,
            y2,
            angle,
            max_iter: MAX_DIVERGENCE_ITER,
            auto_max_iter: false,
            coloring: 0,
            use_histogram: false,
            is_julia: false,
            julia_cr: String::from("0.285"),
            julia_ci: String::from("0.01"),
        };
        // Validate that coordinates parse cleanly.
        let _ = scene.to_world_rect()?;
        Ok(scene)
    }
}

/// Loads a [`FractalScene`] from `dir`, preferring `<dir>/scene.toml` when `world_file` is the
/// default `world_coord.txt` (or when `world_file` explicitly ends in `.toml`), and falling back
/// seamlessly to legacy `<dir>/<world_file>`.
///
/// Returns `(scene, loaded_path)`.
pub fn load_scene_or_world(
    dir: &str,
    world_file: &str,
) -> Result<(FractalScene, String), StorageError> {
    if world_file.ends_with(".toml") {
        let path = format!("{dir}/{world_file}");
        let scene = FractalScene::load_toml(&path)?;
        return Ok((scene, path));
    }

    if world_file == COORD_FILE {
        let scene_path = format!("{dir}/{SCENE_FILE}");
        if Path::new(&scene_path).is_file() {
            let scene = FractalScene::load_toml(&scene_path)?;
            return Ok((scene, scene_path));
        }
    }

    let world_path = format!("{dir}/{world_file}");
    let scene = FractalScene::load_world_coord(&world_path)?;
    Ok((scene, world_path))
}

/// Returns `true` if either `<dir>/scene.toml` (when `world_file == COORD_FILE`) or
/// `<dir>/<world_file>` exists on disk.
#[must_use]
pub fn scene_or_world_exists(dir: &str, world_file: &str) -> bool {
    if world_file == COORD_FILE && Path::new(&format!("{dir}/{SCENE_FILE}")).is_file() {
        return true;
    }
    Path::new(&format!("{dir}/{world_file}")).is_file()
}

fn escape_toml_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_toml_string(val: &str) -> Result<String, StorageError> {
    let trimmed = val.trim();
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        Ok(out)
    } else {
        // Also tolerate unquoted numbers written directly for coordinates.
        Ok(trimmed.to_owned())
    }
}

/// Ensures that `dir_name` exists as a directory, creating parent directories as needed.
pub fn create_or_use_directory(dir_name: &str) -> io::Result<()> {
    tracing::debug!(dir = dir_name, "ensuring output directory exists");
    if !fs::metadata(dir_name).map(|m| m.is_dir()).unwrap_or(false) {
        fs::create_dir_all(dir_name)?;
    }
    Ok(())
}

/// Serializes window dimensions and computed [`MandelbrotPoint`]s in little-endian binary format
/// (`u64 width`, `u64 height`, `u64 point_count`, followed by `(i32, i32, f64)` per point —
/// binary-compatible with legacy `bincode 1.x` files).
pub fn save_vector_to_file(
    window: WndRect,
    points: &[MandelbrotPoint],
    filename: &str,
) -> Result<(), StorageError> {
    let file = File::create(filename)?;
    let mut writer = BufWriter::new(file);

    writer.write_all(&(window.pnt2.x as u64).to_le_bytes())?;
    writer.write_all(&(window.pnt2.y as u64).to_le_bytes())?;
    writer.write_all(&(points.len() as u64).to_le_bytes())?;

    for mp in points {
        writer.write_all(&mp.window_coord.0.to_le_bytes())?;
        writer.write_all(&mp.window_coord.1.to_le_bytes())?;
        writer.write_all(&mp.iterations.to_le_bytes())?;
    }

    writer.flush()?;
    Ok(())
}

/// Loads window dimensions and computed [`MandelbrotPoint`]s from a binary file written by
/// [`save_vector_to_file`] (or legacy `bincode 1.x` exports).
pub fn load_vector_from_file(
    filename: &str,
) -> Result<(WndRect, Vec<MandelbrotPoint>), StorageError> {
    let file = File::open(filename)?;
    let mut reader = BufReader::new(file);

    let read_u64 = |r: &mut BufReader<File>| -> Result<u64, StorageError> {
        let mut buf = [0u8; 8];
        r.read_exact(&mut buf)?;
        Ok(u64::from_le_bytes(buf))
    };

    let width = usize::try_from(read_u64(&mut reader)?)
        .map_err(|_| StorageError::InvalidData("window width overflows usize".to_owned()))?;
    let height = usize::try_from(read_u64(&mut reader)?)
        .map_err(|_| StorageError::InvalidData("window height overflows usize".to_owned()))?;
    let count_u64 = read_u64(&mut reader)?;
    let count = usize::try_from(count_u64)
        .map_err(|_| StorageError::InvalidData("point count overflows usize".to_owned()))?;
    if count > MAX_POINTS_PER_FILE {
        return Err(StorageError::InvalidData(format!(
            "point count {count} exceeds maximum supported limit ({MAX_POINTS_PER_FILE})"
        )));
    }

    let mut points = Vec::with_capacity(count);
    let mut entry = [0u8; 16];
    for _ in 0..count {
        reader.read_exact(&mut entry)?;
        let x = i32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
        let y = i32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]);
        let iterations = f64::from_le_bytes([
            entry[8], entry[9], entry[10], entry[11], entry[12], entry[13], entry[14], entry[15],
        ]);
        points.push(MandelbrotPoint {
            window_coord: (x, y),
            iterations,
        });
    }

    Ok((WndRect::with_val(0, width, 0, height), points))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_roundtrip_matches_legacy_little_endian_layout() {
        let path = std::env::temp_dir().join("mandelbrot_julia_storage_roundtrip_test.bin");
        let path_str = path.to_string_lossy().into_owned();

        let wnd = WndRect::with_val(0, 3, 0, 2);
        let pts = vec![
            MandelbrotPoint {
                window_coord: (0, 0),
                iterations: 12.5,
            },
            MandelbrotPoint {
                window_coord: (2, 1),
                iterations: 999.25,
            },
        ];

        save_vector_to_file(wnd, &pts, &path_str).expect("save succeeds");
        let raw_len = fs::metadata(&path).expect("metadata").len();
        // Header: 3 * 8 bytes + 2 * 16 bytes = 56 bytes (exact bincode 1.x wire format)
        assert_eq!(raw_len, 24 + 2 * 16);

        let (loaded_wnd, loaded_pts) = load_vector_from_file(&path_str).expect("load succeeds");
        let _ = fs::remove_file(&path);

        assert_eq!(loaded_wnd.pnt2.x, 3);
        assert_eq!(loaded_wnd.pnt2.y, 2);
        assert_eq!(loaded_pts.len(), 2);
        assert_eq!(loaded_pts[0].window_coord, (0, 0));
        assert!((loaded_pts[0].iterations - 12.5).abs() < f64::EPSILON);
        assert_eq!(loaded_pts[1].window_coord, (2, 1));
        assert!((loaded_pts[1].iterations - 999.25).abs() < f64::EPSILON);
    }

    #[test]
    fn scene_toml_roundtrip_and_world_coord_fallback() {
        let dir = std::env::temp_dir().join("mandelbrot_julia_scene_test_dir");
        let dir_str = dir.to_string_lossy().into_owned();
        let _ = fs::remove_dir_all(&dir);
        create_or_use_directory(&dir_str).expect("create temp dir");

        let scene = FractalScene {
            x1: "-1.6746536157508660509111228935574129064".to_owned(),
            y1: "-1.0533886865154263179077680737616831334e-2".to_owned(),
            x2: "-1.6746536157508660509111228935582017874".to_owned(),
            y2: "-1.0533886865154263179077680738304357308e-2".to_owned(),
            angle: 41.0,
            max_iter: 4000,
            auto_max_iter: true,
            coloring: 4,
            use_histogram: true,
            is_julia: false,
            julia_cr: "0.285".to_owned(),
            julia_ci: "0.01".to_owned(),
        };

        // 1. Legacy fallback when only world_coord.txt exists
        let world_path = format!("{dir_str}/{COORD_FILE}");
        scene.save_world_coord(&world_path).expect("save world_coord");
        let (loaded_legacy, loaded_path) =
            load_scene_or_world(&dir_str, COORD_FILE).expect("load legacy");
        assert!(loaded_path.ends_with(COORD_FILE));
        assert_eq!(loaded_legacy.x1, scene.x1);
        assert!((loaded_legacy.angle - 41.0).abs() < 1e-12);
        assert_eq!(loaded_legacy.max_iter, MAX_DIVERGENCE_ITER);

        // 2. scene.toml preferred automatically once present
        let scene_path = format!("{dir_str}/{SCENE_FILE}");
        scene.save_toml(&scene_path).expect("save scene.toml");
        let (loaded_scene, loaded_path) =
            load_scene_or_world(&dir_str, COORD_FILE).expect("load scene.toml");
        assert!(loaded_path.ends_with(SCENE_FILE));
        assert_eq!(loaded_scene, scene);
        assert!(loaded_scene.to_world_rect().is_ok());

        let _ = fs::remove_dir_all(&dir);
    }
}
