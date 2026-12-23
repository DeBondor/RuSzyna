// SPDX-License-Identifier: MPL-2.0
//! Small pictures of the game's textures, kept as files a window can show.

use std::path::PathBuf;

use rsz_texture::{Options, thumbnail_file};
use rsz_vfs::{UserDir, Vfs, split_extension};

use crate::text::{Result, say};

/// The least and the largest side of a small picture.
const SIDES: std::ops::RangeInclusive<u32> = 16..=1024;

/// Makes a small picture of a texture of the game, `png` in the folder `cache`, and gives its place. The next time it is
/// there already. `path` may be without an ending, or have one of a texture which is there in another format.
pub fn picture(vfs: &Vfs, cache: &UserDir, path: &str, side: u32) -> Result<PathBuf> {
    let side = side.clamp(*SIDES.start(), *SIDES.end());
    let file = vfs
        .find(path)
        .or_else(|| vfs.find_with_extension(split_extension(path).0, &rsz_texture::EXTENSIONS))
        .ok_or_else(|| say!("library.no_picture", file = path))?;
    let stamp = file.stamp()?;
    let place = file.disk_path();
    let mut hasher = blake3::Hasher::new();
    hasher.update(place.to_string_lossy().as_bytes());
    hasher.update(&[0]);
    hasher.update(format!("{stamp:?} {side}").as_bytes());
    let name = format!("pictures/{}.png", &hasher.finalize().to_hex()[..32]);
    if !cache.exists(&name) {
        let image = thumbnail_file(&place, side, &Options::default())
            .map_err(|error| say!("library.bad_picture", file = path, reason = error.to_string()))?;
        let png = image
            .to_png()
            .map_err(|error| say!("library.bad_picture", file = path, reason = error.to_string()))?;
        cache.write(&name, &png)?;
    }
    Ok(cache.disk_path(&name)?)
}
