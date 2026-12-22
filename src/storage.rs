use serde::{Deserialize, Serialize};
use std::fs::File;
use std::{fs, io};

use crate::geometry::{MandelbrotPoint, WndRect};

pub fn create_or_use_directory(dir_name: &str) -> io::Result<()> {
    println!("create_or_use_directory: {}", dir_name);
    if !fs::metadata(dir_name).map(|m| m.is_dir()).unwrap_or(false) {
        fs::create_dir_all(dir_name)?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct MandelbrotData {
    window: (usize, usize),
    points: Vec<MandelbrotPoint>,
}

pub fn save_vector_to_file(
    window: WndRect,
    points: &[MandelbrotPoint],
    filename: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let data = MandelbrotData {
        window: (window.pnt2.x, window.pnt2.y),
        points: points.to_owned(),
    };

    let file = File::create(filename)?;
    bincode::serialize_into(file, &data)?;
    Ok(())
}

pub fn load_vector_from_file(
    filename: &str,
) -> Result<(WndRect, Vec<MandelbrotPoint>), Box<dyn std::error::Error>> {
    let file = File::open(filename)?;
    let data: MandelbrotData = bincode::deserialize_from(file)?;

    Ok((
        WndRect::with_val(0, data.window.0, 0, data.window.1),
        data.points,
    ))
}
