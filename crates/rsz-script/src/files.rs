// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/luasandbox.cpp, scripting/scriptscreenrules.cpp
//! The files a scenery script reads and writes: it reads the scenery folder, and writes only into a data folder of its
//! scenery, outside the game.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The largest script a scenery loads, and the largest file a script reads from the scenery folder.
pub const MAX_SCRIPT_FILE: u64 = 16 * 1024 * 1024;
/// The largest file a script writes.
pub const MAX_DATA_FILE: u64 = 1024 * 1024;
/// How much all the files of a data folder hold together.
pub const MAX_DATA_FOLDER: u64 = 16 * 1024 * 1024;
/// How many files a data folder holds.
pub const MAX_DATA_FILES: usize = 256;
/// The longest path a script writes to, in bytes.
pub const MAX_DATA_PATH: usize = 200;
/// How many folders deep a script writes.
pub const MAX_DATA_DEPTH: usize = 8;

/// Where the file functions of a scenery script read and write.
#[derive(Clone, Debug, Default)]
pub struct Folders {
    /// The scenery folder, which the scripts themselves and `eu07.read_file` are read from. `None`: nothing is read.
    pub scenery: Option<PathBuf>,
    /// The data folder of the scenery, see [`data_folder`]. `None`: nothing is written there or read from it.
    pub data: Option<PathBuf>,
}

/// Why a file wasn't written.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    #[error("{0}: no folder to write to (the game knows no folder of the player)")]
    NoFolder(String),
    #[error(
        "{0}: not a path to write to (a relative path of portable names, at most {MAX_DATA_PATH} bytes and \
         {MAX_DATA_DEPTH} folders deep, without '..')"
    )]
    BadPath(String),
    #[error("{0}: larger than {MAX_DATA_FILE} bytes")]
    TooLarge(String),
    #[error("{0}: not a file")]
    NotAFile(String),
    #[error("{0}: the data folder holds {MAX_DATA_FILES} files already")]
    TooManyFiles(String),
    #[error("{0}: the data folder would hold more than {MAX_DATA_FOLDER} bytes")]
    FolderFull(String),
    #[error("{0}: outside the data folder")]
    Outside(String),
    #[error("{0}: can't be written ({1})")]
    Io(String, String),
}

/// True for a relative path which stays inside its folder: no `..`, no drive or stream, no leading separator, no NUL. Both
/// `/` and `\` separate folders, on every system.
pub fn is_safe_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !path.contains([':', '\0'])
        && path.split(['/', '\\']).all(|name| name != "..")
}

/// True for a path a script may write to: safe as above, at most [`MAX_DATA_PATH`] bytes and [`MAX_DATA_DEPTH`] folders
/// deep, and each name one that every system takes as it is.
pub fn is_safe_write_path(path: &str) -> bool {
    path.len() <= MAX_DATA_PATH
        && is_safe_relative_path(path)
        && path.split(['/', '\\']).all(is_portable_name)
        && path.split(['/', '\\']).count() <= MAX_DATA_DEPTH + 1
}

fn is_portable_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(|c: char| (c as u32) < 0x20 || c == '\x7f' || "<>:\"|?*".contains(c))
        && !is_device_name(name)
}

/// The names Windows opens as its devices, whatever the extension ("nul.txt", "con .log").
fn is_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_lowercase();
    if ["con", "prn", "aux", "nul", "conin$", "conout$"].contains(&stem.as_str()) {
        return true;
    }
    stem.strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"))
        // Windows takes the superscript digits for digits here
        .is_some_and(|number| {
            let mut chars = number.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_digit() || "\u{b9}\u{b2}\u{b3}".contains(c))
                && chars.next().is_none()
        })
}

/// The file `path` of `folder`: a regular file of at most `limit` bytes, at a path which is safe
/// ([`is_safe_relative_path`]) and which no link in the folder leads out of it. `None` for anything else. A name which differs
/// from the one on the disk only in the case of its letters is found on every system, as the content is made on Windows.
pub fn read_file(folder: &Path, path: &str, limit: u64) -> Option<Vec<u8>> {
    if !is_safe_relative_path(path) {
        return None;
    }
    let found = on_disk(folder, path);
    // a folder or a device (CON, NUL...) isn't a regular file; asked before the opening, which could wait on a device
    let metadata = fs::metadata(&found).ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    // the folder itself may lie behind a link, as when the game is kept on another disk
    let root = fs::canonicalize(folder).ok()?;
    let found = fs::canonicalize(&found).ok()?;
    if !found.starts_with(&root) {
        return None;
    }
    let mut contents = Vec::new();
    // the file may grow meanwhile
    fs::File::open(&found)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut contents)
        .ok()?;
    (contents.len() as u64 <= limit).then_some(contents)
}

/// The path below the folder with each name as it is on the disk, when it's there in another case.
fn on_disk(folder: &Path, path: &str) -> PathBuf {
    let mut found = folder.to_path_buf();
    for name in path.split(['/', '\\']) {
        let mut next = found.join(name);
        if !cfg!(windows) && !next.exists() {
            let folded = name.to_lowercase();
            let mut names: Vec<_> = fs::read_dir(&found)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.file_name())
                .filter(|entry| entry.to_string_lossy().to_lowercase() == folded)
                .collect();
            names.sort();
            if let Some(name) = names.first() {
                next = found.join(name);
            }
        }
        found = next;
    }
    found
}

/// The data folder of a scenery in `root`: `root` and the name of its file without `.scn` (`td.scn`: `root/td`). `None`
/// when the name isn't a safe path.
pub fn data_folder(root: &Path, scenery: &str) -> Option<PathBuf> {
    let name = match scenery
        .len()
        .checked_sub(4)
        .and_then(|at| scenery.split_at_checked(at))
    {
        Some((name, extension)) if extension.eq_ignore_ascii_case(".scn") => name,
        _ => scenery,
    };
    is_safe_write_path(name).then(|| below(root, name))
}

fn below(folder: &Path, path: &str) -> PathBuf {
    path.split(['/', '\\'])
        .fold(folder.to_path_buf(), |path, name| path.join(name))
}

/// Writes the file `path` of the data folder, replacing what was there, and makes the folders it is in. Refused for a path
/// which isn't safe ([`is_safe_write_path`]), over the limits of this module, and when a link would lead out of the folder.
/// A refused write leaves the files as they were.
pub fn write_data_file(folder: Option<&Path>, path: &str, contents: &[u8]) -> Result<(), WriteError> {
    let name = || path.to_owned();
    let failed = |error: std::io::Error| WriteError::Io(path.to_owned(), error.kind().to_string());
    let folder = folder.ok_or_else(|| WriteError::NoFolder(name()))?;
    if !is_safe_write_path(path) {
        return Err(WriteError::BadPath(name()));
    }
    let size = contents.len() as u64;
    if size > MAX_DATA_FILE {
        return Err(WriteError::TooLarge(name()));
    }
    let target = below(folder, path);
    let replaced = match fs::symlink_metadata(&target) {
        // a link, a folder or anything else stays as it is
        Ok(there) if !there.is_file() => return Err(WriteError::NotAFile(name())),
        Ok(there) => Some(there.len()),
        Err(_) => None,
    };
    let (files, held) = measure(folder, 0).map_err(failed)?;
    if files + usize::from(replaced.is_none()) > MAX_DATA_FILES {
        return Err(WriteError::TooManyFiles(name()));
    }
    if held.saturating_sub(replaced.unwrap_or(0)) + size > MAX_DATA_FOLDER {
        return Err(WriteError::FolderFull(name()));
    }
    let (Some(parent), Some(file)) = (target.parent(), target.file_name()) else {
        return Err(WriteError::BadPath(name()));
    };
    fs::create_dir_all(parent).map_err(failed)?;
    // still inside the data folder, should a link in it lead elsewhere
    let root = fs::canonicalize(folder).map_err(failed)?;
    let parent = fs::canonicalize(parent).map_err(failed)?;
    if !parent.starts_with(&root) {
        return Err(WriteError::Outside(name()));
    }
    fs::write(parent.join(file), contents).map_err(failed)
}

/// How many files the data folder holds and their bytes; none when there is no folder yet. Links aren't followed.
fn measure(folder: &Path, depth: usize) -> std::io::Result<(usize, u64)> {
    let (mut files, mut bytes) = (0, 0);
    // a script can't make it deeper; what else is there isn't gone through for ever
    if depth > MAX_DATA_DEPTH + 1 || !folder.is_dir() {
        return Ok((files, bytes));
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let (inner, held) = measure(&entry.path(), depth + 1)?;
            files += inner;
            bytes += held;
        } else if kind.is_file() {
            files += 1;
            bytes += entry.metadata().map_or(0, |data| data.len());
        }
    }
    Ok((files, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, path: &str, contents: &str) {
        let path = below(root, path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn read(folder: &Path, path: &str) -> Option<String> {
        read_file(folder, path, 100).map(|bytes| String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn a_file_of_the_folder_is_read_and_nothing_outside_it() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "outside.txt", "secret");
        put(root.path(), "scenery/data.txt", "line 1\nline 2");
        put(root.path(), "scenery/sub/more.txt", "more");
        put(root.path(), "scenery/folder/inner.txt", "inner");
        let folder = root.path().join("scenery");
        assert_eq!(read(&folder, "data.txt").as_deref(), Some("line 1\nline 2"));
        assert_eq!(read(&folder, "sub/more.txt").as_deref(), Some("more"));
        assert_eq!(read(&folder, "sub\\more.txt").as_deref(), Some("more"));
        assert_eq!(read(&folder, "Sub/MORE.txt").as_deref(), Some("more"));
        assert!(read_file(&folder, "sub/more.txt", 4).is_some());
        assert!(read_file(&folder, "sub/more.txt", 3).is_none());
        let absolute = root.path().join("outside.txt");
        for path in [
            "../outside.txt",
            "sub/../../outside.txt",
            "..\\outside.txt",
            "sub\\..\\..\\outside.txt",
            "sub/..\\../outside.txt",
            absolute.to_str().unwrap(),
            "/outside.txt",
            "\\outside.txt",
            "C:outside.txt",
            "missing.txt",
            "folder",
            "",
            "data.txt\0x",
        ] {
            assert_eq!(read(&folder, path), None, "{path:?}");
        }
    }

    #[test]
    fn the_paths_a_script_may_write_to() {
        let long = "x".repeat(MAX_DATA_PATH);
        for path in [
            "state.txt",
            "saves/state.txt",
            "saves\\state.txt",
            "a/b/c/d/e/f/g/h/file.txt",
            "con_log.txt",
            "comx.txt",
            "com10.txt",
            "nul_state",
            ".hidden",
            "stan pociągu.txt",
            "a..b",
            &long,
        ] {
            assert!(is_safe_write_path(path), "{path:?}");
        }
        let too_long = "x".repeat(MAX_DATA_PATH + 1);
        for path in [
            "",
            "..",
            "../x.txt",
            "a/../../x.txt",
            "..\\x.txt",
            "/x.txt",
            "\\x.txt",
            "C:x.txt",
            "C:\\x.txt",
            "x.txt:stream",
            "a//b.txt",
            "a/",
            "./x.txt",
            "a/./x.txt",
            "con",
            "CON.txt",
            "saves/nul.dat",
            "Com1",
            "lpt9.log",
            "com\u{b9}",
            "aux",
            "prn.x.y",
            "conin$",
            "CONOUT$.txt",
            "con .txt",
            "a<b",
            "a>b",
            "a\"b",
            "a|b",
            "a?b",
            "a*b",
            "x.",
            "x ",
            "dir./x",
            "a\tb",
            "a\nb",
            "a\0b",
            "a/b/c/d/e/f/g/h/i/file.txt",
            &too_long,
        ] {
            assert!(!is_safe_write_path(path), "{path:?}");
        }
    }

    #[test]
    fn writes_go_into_the_data_folder_only() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "outside.txt", "kept");
        let data = root.path().join("data").join("td");
        let write = |path: &str, contents: &[u8]| write_data_file(Some(&data), path, contents);
        // the folder is made with the first file; a file is replaced, not added to
        write("state.txt", b"runs=1").unwrap();
        write("state.txt", b"runs=2").unwrap();
        assert_eq!(read(&data, "state.txt").as_deref(), Some("runs=2"));
        let bytes = b"a\0b\r\n\xff";
        write("saves\\day 1/bin.dat", bytes).unwrap();
        assert_eq!(
            read_file(&data, "saves/day 1/bin.dat", 100).as_deref(),
            Some(&bytes[..])
        );
        write("empty.txt", b"").unwrap();
        assert_eq!(read(&data, "empty.txt").as_deref(), Some(""));

        for path in [
            "../outside.txt",
            "../../outside.txt",
            "..\\outside.txt",
            "nul",
            "con.txt",
            "x:y",
        ] {
            assert_eq!(write(path, b"x"), Err(WriteError::BadPath(path.into())));
        }
        assert_eq!(read(root.path(), "outside.txt").as_deref(), Some("kept"));
        assert_eq!(write("saves", b"x"), Err(WriteError::NotAFile("saves".into())));
        assert!(data.join("saves").is_dir());
        assert_eq!(
            write_data_file(None, "a.txt", b"x"),
            Err(WriteError::NoFolder("a.txt".into()))
        );
    }

    #[test]
    fn the_limits_of_a_data_folder() {
        let full = vec![b'x'; MAX_DATA_FILE as usize];
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("bytes");
        let write = |path: &str, contents: &[u8]| write_data_file(Some(&data), path, contents);
        for part in 0..MAX_DATA_FOLDER / MAX_DATA_FILE {
            write(&format!("part{part}.dat"), &full).unwrap();
        }
        let mut over = full.clone();
        over.push(b'x');
        assert_eq!(
            write("part0.dat", &over),
            Err(WriteError::TooLarge("part0.dat".into()))
        );
        assert_eq!(fs::metadata(data.join("part0.dat")).unwrap().len(), MAX_DATA_FILE);
        assert_eq!(
            write("more.dat", b"x"),
            Err(WriteError::FolderFull("more.dat".into()))
        );
        assert!(!data.join("more.dat").exists());
        // a file replaced counts with its new size
        write("part0.dat", &full).unwrap();
        write("part0.dat", b"small").unwrap();
        write("more.dat", b"x").unwrap();

        let data = root.path().join("files");
        let write = |path: &str, contents: &[u8]| write_data_file(Some(&data), path, contents);
        for file in 0..MAX_DATA_FILES {
            write(&format!("sub{}/file{file}.txt", file % 4), b"x").unwrap();
        }
        assert_eq!(
            write("more.txt", b"x"),
            Err(WriteError::TooManyFiles("more.txt".into()))
        );
        write("sub0/file0.txt", b"y").unwrap();
    }

    /// Makes a link to a folder: on Windows a junction, which takes no rights of an administrator.
    fn link(to: &Path, at: &Path) {
        #[cfg(windows)]
        {
            let mut make = std::process::Command::new("cmd");
            let made = make
                .args(["/c", "mklink", "/J"])
                .arg(at)
                .arg(to)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
    }

    #[test]
    fn a_link_does_not_lead_a_read_out_of_the_folder() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "outside/secret.txt", "secret");
        put(root.path(), "game/scenery/sub/data.txt", "data");
        let game = root.path().join("game");
        let folder = game.join("scenery");
        link(&root.path().join("outside"), &folder.join("away"));
        assert!(folder.join("away/secret.txt").is_file());
        assert_eq!(read(&folder, "away/secret.txt"), None);
        // one which stays inside may be there
        link(&folder.join("sub"), &folder.join("other"));
        assert_eq!(read(&folder, "other/data.txt").as_deref(), Some("data"));
        // and the whole game may lie elsewhere, as may its folder of sceneries
        let moved = root.path().join("moved");
        link(&game, &moved);
        assert_eq!(
            read(&moved.join("scenery"), "sub/data.txt").as_deref(),
            Some("data")
        );
        assert_eq!(read(&moved.join("scenery"), "away/secret.txt"), None);
        fs::create_dir_all(root.path().join("parts")).unwrap();
        let folder = root.path().join("parts").join("scenery");
        link(&game.join("scenery"), &folder);
        assert_eq!(read(&folder, "sub/data.txt").as_deref(), Some("data"));
    }

    #[test]
    fn a_link_does_not_lead_a_write_out_of_the_folder() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "outside/kept.txt", "kept");
        let (outside, data) = (root.path().join("outside"), root.path().join("data"));
        fs::create_dir_all(&data).unwrap();
        link(&outside, &data.join("link"));
        let written = write_data_file(Some(&data), "link/kept.txt", b"x");
        assert_eq!(written, Err(WriteError::Outside("link/kept.txt".into())));
        assert_eq!(read(&outside, "kept.txt").as_deref(), Some("kept"));
    }

    #[test]
    fn the_data_folder_of_a_scenery() {
        let root = Path::new("user");
        assert_eq!(data_folder(root, "td.scn"), Some(root.join("td")));
        assert_eq!(data_folder(root, "Td.SCN"), Some(root.join("Td")));
        assert_eq!(
            data_folder(root, "lines\\l107.scn"),
            Some(root.join("lines").join("l107"))
        );
        assert_eq!(data_folder(root, "test.scm"), Some(root.join("test.scm")));
        for scenery in ["", ".scn", "../td.scn", "/td.scn", "C:td.scn", "con.scn", "żó"] {
            assert_eq!(
                data_folder(root, scenery).is_some(),
                scenery == "żó",
                "{scenery:?}"
            );
        }
    }
}
