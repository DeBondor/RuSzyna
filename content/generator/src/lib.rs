// SPDX-License-Identifier: MPL-2.0
//! Writes Testowo, the small world of RuSzyna's own: a single-track line between two stations with everything on it, and
//! the vehicles which run there, in the text formats of MaSzyna.
//!
//! [`generate`] makes all files in memory, and always the same ones. Where things are is decided in [`line`] and
//! [`places`], what they look like in the modules of the models, and what they do in [`signals`].

pub mod font;
pub mod image;
pub mod line;
pub mod math;
pub mod mesh;
pub mod palette;
pub mod signs;
pub mod terrain;
pub mod textures;
pub mod tracks;

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

/// Files by their path from the root of a game folder, with `/` between the folders.
pub type Files = BTreeMap<String, Vec<u8>>;

/// Everything Testowo is made of.
pub fn generate() -> Result<Files, png::EncodingError> {
    let mut out = Files::new();
    for t in textures::all() {
        let path = format!("testowo/{}", t.name);
        out.insert(format!("textures/{path}.png"), t.summer.png()?);
        out.insert(
            format!("textures/{path}.mat"),
            textures::material(&path, t.winter.is_some()).into_bytes(),
        );
        if let Some(w) = &t.winter {
            out.insert(format!("textures/{path}_zima.png"), w.png()?);
        }
    }
    Ok(out)
}

/// Writes all files into a folder. Files which are there already are replaced, others stay. Gives the number of files and
/// their size.
pub fn write_to(folder: &Path) -> io::Result<(usize, usize)> {
    let files = generate().map_err(io::Error::other)?;
    for (path, bytes) in &files {
        let to = folder.join(path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(to, bytes)?;
    }
    Ok((files.len(), files.values().map(Vec::len).sum()))
}
