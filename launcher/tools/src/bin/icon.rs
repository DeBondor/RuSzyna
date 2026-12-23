// SPDX-License-Identifier: MPL-2.0
//! Draws `assets/icon.ico`, the icon of the program, from the logo.

use std::error::Error;
use std::path::Path;

use resvg::{tiny_skia, usvg};

/// The sizes Windows asks for.
const SIDES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() -> Result<(), Box<dyn Error>> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    let logo = std::fs::read(assets.join("pictures/logo.svg"))?;
    let logo = usvg::Tree::from_data(&logo, &usvg::Options::default())?;
    let mut pictures = Vec::new();
    for side in SIDES {
        let mut picture = tiny_skia::Pixmap::new(side, side).ok_or("a side is 0")?;
        let scale = side as f32 / logo.size().width();
        resvg::render(
            &logo,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut picture.as_mut(),
        );
        pictures.push(picture.encode_png()?);
    }
    let mut file = Vec::new();
    file.extend([0, 0, 1, 0]);
    file.extend((SIDES.len() as u16).to_le_bytes());
    let mut at = 6 + SIDES.len() * 16;
    for (side, picture) in SIDES.iter().zip(&pictures) {
        // 256 is written as 0; no palette; one plane of 32 bits
        file.extend([*side as u8, *side as u8, 0, 0, 1, 0, 32, 0]);
        file.extend(u32::try_from(picture.len())?.to_le_bytes());
        file.extend(u32::try_from(at)?.to_le_bytes());
        at += picture.len();
    }
    file.extend(pictures.concat());
    let to = assets.join("icon.ico");
    std::fs::write(&to, &file)?;
    println!("{}: {} bytes", to.display(), file.len());
    Ok(())
}
