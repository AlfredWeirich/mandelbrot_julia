use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};

use crate::geometry::{MandelbrotPoint, WndRect};

/// Upper bound on deserialized point counts to prevent OOM on corrupted files (`100M` pixels).
const MAX_POINTS_PER_FILE: usize = 100_000_000;

/// Domain errors returned when persisting or loading fractal data files.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// Filesystem I/O failure.
    #[error("storage I/O error: {0}")]
    Io(#[from] io::Error),
    /// Data file header or point count is invalid or exceeds safety limits.
    #[error("invalid fractal data file: {0}")]
    InvalidData(String),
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
}
