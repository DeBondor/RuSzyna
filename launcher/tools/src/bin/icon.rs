// SPDX-License-Identifier: MPL-2.0
//! Draws the icons of the program from the logo: `assets/icon.ico` for Windows and `assets/icon.icns` for macOS. Linux takes the logo
//! itself.

use std::error::Error;
use std::path::Path;

use resvg::{tiny_skia, usvg};

/// The sizes Windows asks for.
const SIDES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
/// The pictures of macOS with their names in the file. The last four are for screens with twice as many pixels.
const OF_MACOS: [(&[u8; 4], u32); 8] = [
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic13", 256),
    (b"ic14", 512),
];

fn picture(logo: &usvg::Tree, side: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut picture = tiny_skia::Pixmap::new(side, side).ok_or("a side is 0")?;
    let scale = side as f32 / logo.size().width();
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(logo, transform, &mut picture.as_mut());
    Ok(picture.encode_png()?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    let logo = std::fs::read(assets.join("pictures/logo.svg"))?;
    let logo = usvg::Tree::from_data(&logo, &usvg::Options::default())?;
    let pictures = SIDES
        .iter()
        .map(|side| picture(&logo, *side))
        .collect::<Result<Vec<_>, _>>()?;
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
    write(&assets.join("icon.ico"), &file)?;

    let mut entries = Vec::new();
    for (name, side) in OF_MACOS {
        let picture = picture(&logo, side)?;
        entries.extend(name);
        entries.extend(u32::try_from(picture.len() + 8)?.to_be_bytes());
        entries.extend(picture);
    }
    let mut file = b"icns".to_vec();
    file.extend(u32::try_from(entries.len() + 8)?.to_be_bytes());
    file.extend(entries);
    write(&assets.join("icon.icns"), &file)
}

fn write(to: &Path, file: &[u8]) -> Result<(), Box<dyn Error>> {
    std::fs::write(to, file)?;
    println!("{}: {} bytes", to.display(), file.len());
    Ok(())
}
