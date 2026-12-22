// SPDX-License-Identifier: MPL-2.0
//! The list of the files of an installed add-on. It is written once, before the add-on gets its place, and never changed.

use std::fmt::Write;

use blake3::Hash;
use rsz_vfs::VfsPath;
use serde::Serialize;

/// A file of an installed add-on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileRecord {
    /// Its path in the game.
    pub path: VfsPath,
    /// In bytes.
    pub size: u64,
    /// BLAKE3 of its content.
    #[serde(serialize_with = "as_text")]
    pub hash: Hash,
    /// It is the same as the game's, so the add-on only notes it.
    pub in_game: bool,
}

fn as_text<S: serde::Serializer>(hash: &Hash, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&hash.to_hex())
}

/// The first line, with the version of the format.
const HEADER: &str = "ruszyna-addon-files 1";

/// The list as a text: a line for each file with the hash, the size, `+` or `=` for a file the game has, and the path.
pub(crate) fn to_text(records: &[FileRecord]) -> String {
    let mut text = String::with_capacity(records.len() * 140 + 32);
    text.push_str(HEADER);
    text.push('\n');
    for record in records {
        let sign = if record.in_game { '=' } else { '+' };
        // writing to a string can't fail
        let _ = writeln!(text, "{} {} {sign} {}", record.hash, record.size, record.path);
    }
    text
}

/// Reads what [`to_text`] wrote; the error says what is wrong and where.
pub(crate) fn parse(text: &str) -> Result<Vec<FileRecord>, String> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err(format!("line 1: expected \"{HEADER}\""));
    }
    let record = |line: &str| {
        let mut parts = line.splitn(4, ' ');
        Some(FileRecord {
            hash: Hash::from_hex(parts.next()?).ok()?,
            size: parts.next()?.parse().ok()?,
            in_game: match parts.next()? {
                "=" => true,
                "+" => false,
                _ => return None,
            },
            path: VfsPath::parse(parts.next()?)
                .ok()
                .filter(|path| !path.is_empty())?,
        })
    };
    lines
        .enumerate()
        .map(|(number, line)| {
            record(line)
                .ok_or_else(|| format!("line {}: expected a hash, a size, + or = and a path", number + 2))
        })
        .collect()
}

/// The hash of the whole add-on, the same for everybody who has the same files, whichever of them their game already had.
/// Sorts the list.
pub(crate) fn digest(records: &mut [FileRecord]) -> Hash {
    records.sort_by(|a, b| a.path.cmp(&b.path));
    let mut hasher = blake3::Hasher::new();
    for record in records {
        // no path has a zero byte
        hasher.update(record.path.key().as_bytes());
        hasher.update(&[0]);
        hasher.update(&record.size.to_le_bytes());
        hasher.update(record.hash.as_bytes());
    }
    hasher.finalize()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn record(path: &str, in_game: bool) -> FileRecord {
        FileRecord {
            path: VfsPath::parse(path).unwrap(),
            size: path.len() as u64,
            hash: blake3::hash(path.as_bytes()),
            in_game,
        }
    }

    #[test]
    fn a_list_is_read_as_it_was_written() {
        let records = [record("dynamic/pkp/a b/Ł.dds", false), record("textures/x", true)];
        assert_eq!(parse(&to_text(&records)).unwrap(), records);
        assert!(parse("").is_err());
        let wrong = to_text(&records).replace(" + ", " + ../");
        assert!(parse(&wrong).unwrap_err().starts_with("line 2"));
    }

    #[test]
    fn the_digest_is_of_the_content_only() {
        let mut a = [record("b", false), record("a", true)];
        let mut b = [record("A", false), record("b", false)];
        b[0].hash = a[1].hash;
        assert_eq!(digest(&mut a), digest(&mut b));
        b[0].size += 1;
        assert_ne!(digest(&mut a), digest(&mut b));
    }

    proptest! {
        #[test]
        fn garbage_is_an_error(text in any::<String>()) {
            prop_assert!(parse(&text).is_err());
            let _ = parse(&format!("{HEADER}\n{text}"));
        }
    }
}
