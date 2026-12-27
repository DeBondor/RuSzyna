// SPDX-License-Identifier: MPL-2.0
//! The pictures which are kept. A note beside each says which files it was drawn from, so that it is known without reading any of them
//! whether it still is right.

use std::time::SystemTime;

use rsz_vfs::{UserDir, Vfs, VfsFile};
use serde::{Deserialize, Serialize};

use super::{LOOK, Portrait, Wish};
use crate::text::Result;

/// The folder of the pictures in the cache.
pub const FOLDER: &str = "portraits";
/// The largest note read, bytes.
const LARGEST_NOTE: u64 = 1 << 20;
/// The most pictures and notes which are kept, and the bytes of all of them.
pub const LIMITS: (usize, u64) = (12_000, 384 << 20);

/// A file something was drawn from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Source {
    path: String,
    size: u64,
    /// Nanoseconds since 1970.
    modified: Option<u64>,
}

impl Source {
    fn of(file: &VfsFile) -> Option<Self> {
        let stamp = file.stamp().ok()?;
        let since = stamp
            .modified
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok());
        Some(Self {
            path: file.path().key().to_owned(),
            size: stamp.size,
            modified: since.and_then(|since| u64::try_from(since.as_nanos()).ok()),
        })
    }

    fn is_the_same(&self, files: &Vfs) -> bool {
        files.find(&self.path).as_ref().and_then(Self::of).as_ref() == Some(self)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Note {
    portrait: Portrait,
    /// The name of the picture in the folder; the path in `portrait` is only for whoever asks.
    picture: String,
    sources: Vec<Source>,
}

fn hexadecimal(hasher: &blake3::Hasher) -> String {
    hasher.finalize().to_hex()[..32].to_owned()
}

/// The name of the note of a wish. It is another one with other add-ons, with other files in the folder of the vehicle, and with another
/// [`LOOK`].
fn name_of(files: &Vfs, wish: &Wish) -> String {
    let mut hasher = blake3::Hasher::new();
    let mut add = |text: &str| {
        hasher.update(&(text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    };
    add(&format!("look {LOOK}"));
    add(&serde_json::to_string(wish).unwrap_or_default());
    for layer in files.layers() {
        let root = std::fs::canonicalize(layer.root()).unwrap_or_else(|_| layer.root().to_owned());
        add(&root.to_string_lossy());
    }
    let mut beside: Vec<_> = files
        .files_in(&format!("dynamic/{}", wish.folder))
        .into_iter()
        .flatten()
        .map(|file| format!("{} {}", file.path().key(), file.indexed_size()))
        .collect();
    beside.sort_unstable();
    beside.iter().for_each(|file| add(file));
    hexadecimal(&hasher)
}

/// The picture of a checked wish, if it is there and nothing it was drawn from has changed.
pub fn find(files: &Vfs, cache: &UserDir, wish: &Wish) -> Option<Portrait> {
    let note = cache
        .read(&format!("{FOLDER}/{}.json", name_of(files, wish)), LARGEST_NOTE)
        .ok()?;
    let note: Note = serde_json::from_slice(&note).ok()?;
    let is_name = note.picture.len() == 32 && note.picture.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_name || !note.sources.iter().all(|source| source.is_the_same(files)) {
        return None;
    }
    let picture = format!("{FOLDER}/{}.png", note.picture);
    cache.exists(&picture).then_some(())?;
    Some(Portrait {
        file: cache.disk_path(&picture).ok()?,
        ..note.portrait
    })
}

/// Keeps a picture of a checked wish, which was drawn from the files `sources`. Gives it with the place of its file.
pub fn keep(
    files: &Vfs,
    cache: &UserDir,
    wish: &Wish,
    portrait: Portrait,
    png: &[u8],
    sources: impl IntoIterator<Item = String>,
) -> Result<Portrait> {
    let mut sources: Vec<Source> = sources
        .into_iter()
        .filter_map(|path| Source::of(&files.find(&path)?))
        .collect();
    sources.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    sources.dedup();
    let name = name_of(files, wish);
    let mut hasher = blake3::Hasher::new();
    hasher.update(name.as_bytes());
    hasher.update(&serde_json::to_vec(&sources).unwrap_or_default());
    let picture = hexadecimal(&hasher);
    let path = format!("{FOLDER}/{picture}.png");
    // the note comes last: without it there is no picture
    cache.write(&path, png)?;
    let note = Note {
        portrait: Portrait {
            file: std::path::PathBuf::new(),
            ..portrait
        },
        picture,
        sources,
    };
    let text = serde_json::to_vec(&note).unwrap_or_default();
    cache.write(&format!("{FOLDER}/{name}.json"), &text)?;
    Ok(Portrait {
        file: cache.disk_path(&path)?,
        ..note.portrait
    })
}

/// Deletes the oldest pictures and notes when there are more than `limits` allow, down to four fifths of them. Gives how many went.
pub fn prune(cache: &UserDir, folder: &str, limits: (usize, u64)) -> usize {
    let mut entries = cache.list(folder).unwrap_or_default();
    entries.retain(|entry| !entry.is_folder);
    let mut count = entries.len();
    let mut bytes: u64 = entries.iter().map(|entry| entry.size).sum();
    if count <= limits.0 && bytes <= limits.1 {
        return 0;
    }
    entries.sort_by_key(|entry| entry.modified);
    let mut gone = 0;
    for entry in entries {
        if count <= limits.0 / 5 * 4 && bytes <= limits.1 / 5 * 4 {
            break;
        }
        // one a window has open stays for the next time
        if cache.remove_file(&format!("{folder}/{}", entry.name)).is_ok() {
            count -= 1;
            bytes -= entry.size;
            gone += 1;
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use rsz_vfs::{Layer, LayerSource};

    use super::*;

    fn view(root: &Path) -> Vfs {
        let layer = Layer::scan(LayerSource::installation(root)).unwrap();
        Vfs::new(vec![layer.into()]).unwrap()
    }

    fn wish() -> Wish {
        Wish {
            folder: "made".into(),
            model: "fox".into(),
            ..Wish::default()
        }
    }

    #[test]
    fn a_picture_is_right_until_something_of_it_changes() {
        let (game, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let made = game.path().join("dynamic/made");
        fs::create_dir_all(&made).unwrap();
        fs::create_dir_all(game.path().join("textures")).unwrap();
        fs::write(made.join("fox.mmd"), "models: fox.t3d").unwrap();
        fs::write(game.path().join("textures/red.png"), "red").unwrap();
        let cache = UserDir::open(home.path(), &[]).unwrap();
        let sources = || ["dynamic/made/fox.mmd", "textures/red.png", "textures/none.png"].map(String::from);
        let files = view(game.path());
        assert_eq!(find(&files, &cache, &wish()), None);
        let portrait = Portrait {
            width: 640,
            height: 200,
            length: 15.9,
            ..Portrait::default()
        };
        let made_now = keep(&files, &cache, &wish(), portrait, b"png", sources()).unwrap();
        assert_eq!(fs::read(&made_now.file).unwrap(), b"png");
        assert_eq!(find(&files, &cache, &wish()), Some(made_now.clone()));
        let turned = Wish {
            turned: true,
            ..wish()
        };
        assert_eq!(find(&files, &cache, &turned), None);
        // a texture elsewhere
        fs::write(game.path().join("textures/red.png"), "redder").unwrap();
        assert_eq!(find(&view(game.path()), &cache, &wish()), None);
        fs::write(game.path().join("textures/red.png"), "red").unwrap();
        let again = keep(&view(game.path()), &cache, &wish(), made_now, b"png", sources()).unwrap();
        // a new file beside the definition may be another texture of the same name
        fs::write(made.join("red.mat"), "texture1: other").unwrap();
        assert_eq!(find(&view(game.path()), &cache, &wish()), None);
        fs::remove_file(made.join("red.mat")).unwrap();
        assert!(find(&view(game.path()), &cache, &wish()).is_some());
        fs::remove_file(&again.file).unwrap();
        assert_eq!(find(&view(game.path()), &cache, &wish()), None);
    }

    #[test]
    fn a_note_can_not_name_a_file_elsewhere() {
        let (game, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let cache = UserDir::open(home.path(), &[]).unwrap();
        cache.write("secret.png", b"x").unwrap();
        let files = view(game.path());
        let name = format!("{FOLDER}/{}.json", name_of(&files, &wish()));
        for picture in ["../secret", "", "zz"] {
            let note = Note {
                portrait: Portrait::default(),
                picture: picture.into(),
                sources: Vec::new(),
            };
            cache.write(&name, &serde_json::to_vec(&note).unwrap()).unwrap();
            assert_eq!(find(&files, &cache, &wish()), None);
        }
        cache.write(&name, b"{]").unwrap();
        assert_eq!(find(&files, &cache, &wish()), None);
    }

    #[test]
    fn the_oldest_make_room() {
        let home = tempfile::tempdir().unwrap();
        let cache = UserDir::open(home.path(), &[]).unwrap();
        for number in 0..10_u64 {
            cache.write(&format!("x/{number}"), &[0; 10]).unwrap();
            let file = fs::File::options()
                .write(true)
                .open(home.path().join(format!("x/{number}")))
                .unwrap();
            let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + number);
            file.set_modified(at).unwrap();
        }
        assert_eq!(prune(&cache, "x", (10, 100)), 0);
        assert_eq!(prune(&cache, "x", (5, 1000)), 6);
        let left: Vec<_> = cache
            .list("x")
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(left, ["6", "7", "8", "9"]);
        assert_eq!(prune(&cache, "x", (100, 30)), 2);
        assert_eq!(prune(&cache, "none", (1, 1)), 0);
    }
}
