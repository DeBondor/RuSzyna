// SPDX-License-Identifier: MPL-2.0
//! Keeping the index of a layer from one start of the program to the next.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::layer::{Folder, Layer, LayerKind, LayerSource};
use crate::path::{VfsPath, check_name};
use crate::scan;
use crate::user::UserDir;

/// Changed with every change of what is written.
const MAGIC: &[u8; 8] = b"RSZVFS\0\x01";
const SIZE_LIMIT: u64 = 256 << 20;

/// What came of the kept index.
#[derive(Debug)]
pub enum CacheUse {
    /// The kept index was used and is still right.
    Fresh,
    /// The kept index was used, brought up to date and written again.
    Updated,
    /// There was none of any use, so the whole layer was listed.
    Rebuilt,
    /// The index is right, but couldn't be kept for the next time.
    NotWritten(Error),
}

#[derive(Serialize, Deserialize)]
struct Kept<S, F> {
    source: S,
    folders: F,
}

/// Makes the index of a layer from the one kept in `cache`, listing only the folders changed since (see
/// [`Refresh::Changed`](crate::Refresh::Changed)), and keeps the new one. A broken or foreign file there does no harm.
///
/// With the listings in the memory of the system this saves little: 87 ms against 135 ms for 89 thousand files. It's meant
/// for slow disks. On FAT and exFAT use [`Layer::scan`], since those don't note that a folder has changed.
pub fn open_cached(source: LayerSource, cache: &UserDir) -> Result<(Layer, CacheUse)> {
    if source.kind == LayerKind::Installation {
        cache.check_apart_from(&source.root)?;
    }
    let name = format!(
        "{:016x}.layer",
        hash(format!("{}\n{}", source.root.display(), source.id).as_bytes())
    );
    let kept = cache
        .read(&name, SIZE_LIMIT)
        .ok()
        .and_then(|bytes| decode(&bytes, &source));
    let old = kept.as_ref().map(Vec::len);
    let layer = scan::scan(source, kept.as_deref())?;
    // a folder which is gone changes the one it was in, which is then listed
    if layer.folders_listed() == 0 && old == Some(layer.folder_count()) {
        return Ok((layer, CacheUse::Fresh));
    }
    let used = match cache.write(&name, &encode(&layer)) {
        Err(error) => CacheUse::NotWritten(error),
        Ok(()) if layer.folders_listed() < layer.folder_count() => CacheUse::Updated,
        Ok(()) => CacheUse::Rebuilt,
    };
    Ok((layer, used))
}

fn encode(layer: &Layer) -> Vec<u8> {
    let kept = Kept {
        source: layer.source(),
        folders: layer.folders(),
    };
    // only a root whose name isn't Unicode can't be written; the layer is then listed every time
    let body = postcard::to_stdvec(&kept).unwrap_or_default();
    [MAGIC.as_slice(), &hash(&body).to_le_bytes(), &body].concat()
}

/// The folders in the file, `None` unless it's whole and of this very source.
fn decode(bytes: &[u8], source: &LayerSource) -> Option<Vec<Folder>> {
    let rest = bytes.strip_prefix(MAGIC)?;
    let (sum, body) = rest.split_first_chunk()?;
    if u64::from_le_bytes(*sum) != hash(body) {
        return None;
    }
    let kept: Kept<LayerSource, Vec<Folder>> = postcard::from_bytes(body).ok()?;
    let good_name = |name: &str| check_name(name).is_ok();
    let good = |folder: &Folder| {
        VfsPath::parse(&folder.path).is_ok_and(|path| path.as_str() == folder.path)
            && folder.files.iter().all(|file| good_name(&file.name))
            && folder.folders.iter().all(|sub| good_name(&sub.name))
    };
    (kept.source == *source && kept.folders.iter().all(good)).then_some(kept.folders)
}

/// FNV-1a. Against accidents, not against people: somebody who can write there can do worse.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layer::{File, SubFolder};
    use proptest::prelude::*;

    fn layer(folder_path: &str, file: &str, sub: &str) -> Layer {
        let folder = Folder {
            path: folder_path.into(),
            changed: Some(5),
            listed: 7,
            folders: vec![SubFolder {
                name: sub.into(),
                link: false,
            }],
            files: vec![File {
                name: file.into(),
                size: 9,
            }],
            issues: Vec::new(),
        };
        Layer::new(LayerSource::addon("a", "root"), vec![folder], 1)
    }

    #[test]
    fn an_index_comes_back_as_it_was_and_only_for_its_source() {
        let layer = layer("a/B", "c.txt", "d");
        let bytes = encode(&layer);
        assert_eq!(decode(&bytes, layer.source()).unwrap(), layer.folders());
        assert!(decode(&bytes, &LayerSource::addon("a", "other")).is_none());
        assert!(decode(&bytes, &LayerSource::installation("root")).is_none());
        assert!(decode(&bytes[..bytes.len() - 1], layer.source()).is_none());
    }

    #[test]
    fn names_leading_out_are_not_taken_from_a_file() {
        for (folder, file, sub) in [
            ("..", "a", "b"),
            ("a", "../a", "b"),
            ("a", "a", ".."),
            ("C:/x", "a", "b"),
            ("a//b", "a", "b"),
        ] {
            let layer = layer(folder, file, sub);
            assert!(
                decode(&encode(&layer), layer.source()).is_none(),
                "{folder} {file} {sub}"
            );
        }
    }

    proptest! {
        #[test]
        fn garbage_does_no_harm(body: Vec<u8>, place: proptest::sample::Index, byte: u8) {
            let source = LayerSource::addon("a", "root");
            prop_assert!(decode(&body, &source).is_none());
            // with a right sum, so that the garbage gets to the parser
            let whole = [MAGIC.as_slice(), &hash(&body).to_le_bytes(), &body].concat();
            decode(&whole, &source);
            let mut bytes = encode(&layer("a/B", "c.txt", "d"))[16..].to_vec();
            let at = place.index(bytes.len());
            bytes[at] = byte;
            decode(&[MAGIC.as_slice(), &hash(&bytes).to_le_bytes(), &bytes].concat(), &source);
        }
    }
}
