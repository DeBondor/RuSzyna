// SPDX-License-Identifier: MPL-2.0
//! Postcards: the picture the game takes of the player's train when a drive begins, one for each scenery.

use std::path::PathBuf;

use rsz_vfs::UserDir;

use super::kept::prune;
use crate::text::Result;

/// The folder of the postcards in the cache.
pub const FOLDER: &str = "postcards";
/// The most postcards which are kept, and the bytes of all of them.
pub const LIMITS: (usize, u64) = (400, 512 << 20);

/// Where the postcard of a scenery is in the cache. One the launcher has changed for a train of the player, as `$td.scn`, is the same place.
fn name_of(scenery: &str) -> String {
    let plain = scenery.replace('\\', "/").trim_matches('/').to_lowercase();
    let plain = plain.trim_start_matches('$');
    format!("{FOLDER}/{}.png", &blake3::hash(plain.as_bytes()).to_hex()[..32])
}

/// The postcard of a scenery, by its file as `td.scn`.
pub fn find(cache: &UserDir, scenery: &str) -> Option<PathBuf> {
    let name = name_of(scenery);
    cache.exists(&name).then(|| cache.disk_path(&name).ok())?
}

/// Keeps a postcard in the place of the last one of that scenery.
pub fn keep(cache: &UserDir, scenery: &str, png: &[u8]) -> Result<PathBuf> {
    let name = name_of(scenery);
    cache.write(&name, png)?;
    prune(cache, FOLDER, LIMITS);
    Ok(cache.disk_path(&name)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_one_replaces_it() {
        let home = tempfile::tempdir().unwrap();
        let cache = UserDir::open(home.path(), &[]).unwrap();
        assert_eq!(find(&cache, "td.scn"), None);
        keep(&cache, "td.scn", b"one").unwrap();
        let place = keep(&cache, "TD.scn", b"two").unwrap();
        assert_eq!(std::fs::read(&place).unwrap(), b"two");
        assert_eq!(find(&cache, "td.scn"), Some(place.clone()));
        assert_eq!(find(&cache, "$td.scn"), Some(place));
        assert_eq!(find(&cache, "other.scn"), None);
        assert_eq!(cache.list(FOLDER).unwrap().len(), 1);
    }
}
