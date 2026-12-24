// SPDX-License-Identifier: MPL-2.0
//! The folder and the zip of a package, with the list of its files which the launcher reads before it installs or updates.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;

use crate::workspace::Result;

/// The name of the list, and its format: both as in `rsz-launcher-core`, `src/program/package.rs`.
const MANIFEST: &str = "package.json";
const SCHEMA: &str = "ruszyna.package/1";

/// A file of the package.
pub struct Item {
    /// Its path in the package, with `/`.
    pub name: String,
    pub content: Vec<u8>,
    pub program: bool,
}

impl Item {
    pub fn text(name: impl Into<String>, content: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            content: content.into(),
            program: false,
        }
    }

    pub fn file(name: impl Into<String>, path: &Path) -> Result<Self> {
        Ok(Self::text(name, read(path)?))
    }
}

/// What the list says of the whole package.
pub struct About<'a> {
    pub version: &'a str,
    pub commit: &'a str,
}

pub struct Packed {
    pub folder: PathBuf,
    pub zip: PathBuf,
    pub sha256: String,
    /// The bytes of the zip.
    pub size: u64,
    /// The bytes of the files.
    pub unpacked: u64,
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The files below a folder, with their names under `name`, in the same order on every system.
pub fn folder(name: &str, path: &Path) -> Result<Vec<Item>> {
    let fault = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut entries: Vec<_> = fs::read_dir(path)
        .map_err(fault)?
        .collect::<std::io::Result<_>>()
        .map_err(fault)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    let mut items = Vec::new();
    for entry in entries {
        let own = format!("{name}/{}", entry.file_name().to_string_lossy());
        if entry.file_type().map_err(fault)?.is_dir() {
            items.extend(folder(&own, &entry.path())?);
        } else {
            items.push(Item::file(own, &entry.path())?);
        }
    }
    Ok(items)
}

#[derive(Serialize)]
struct Listed<'a> {
    path: &'a str,
    bytes: usize,
    sha256: String,
    program: bool,
}

#[derive(Serialize)]
struct Manifest<'a> {
    schema: &'a str,
    version: &'a str,
    os: &'a str,
    arch: &'a str,
    commit: &'a str,
    files: Vec<Listed<'a>>,
}

fn manifest(files: &[Item], about: &About<'_>) -> Result<Item> {
    let list = Manifest {
        schema: SCHEMA,
        version: about.version,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        commit: about.commit,
        files: files
            .iter()
            .map(|item| Listed {
                path: &item.name,
                bytes: item.content.len(),
                sha256: hex(Sha256::digest(&item.content)),
                program: item.program,
            })
            .collect(),
    };
    let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    Ok(Item::text(MANIFEST, text + "\n"))
}

/// Writes `<out>/<name>/`, `<out>/<name>.zip` and `<out>/<name>.zip.sha256`, in place of those of an earlier run. The same files give the
/// same zip.
pub fn pack(out: &Path, name: &str, mut files: Vec<Item>, about: &About<'_>) -> Result<Packed> {
    files.sort_by(|a, b| a.name.cmp(&b.name));
    if let Some(two) = files.windows(2).find(|two| two[0].name == two[1].name) {
        return Err(format!("{} is in the package twice", two[0].name));
    }
    files.push(manifest(&files, about)?);
    let folder = out.join(name);
    let fault = |path: &Path| {
        let path = path.display().to_string();
        move |e: std::io::Error| format!("{path}: {e}")
    };
    if folder.exists() {
        fs::remove_dir_all(&folder).map_err(fault(&folder))?;
    }
    fs::create_dir_all(&folder).map_err(fault(&folder))?;
    for item in &files {
        let path = folder.join(&item.name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(fault(parent))?;
        }
        fs::write(&path, &item.content).map_err(fault(&path))?;
        #[cfg(unix)]
        if item.program {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(fault(&path))?;
        }
    }

    let zip = out.join(format!("{name}.zip"));
    let file = fs::File::create(&zip).map_err(fault(&zip))?;
    let mut writer = zip::ZipWriter::new(file);
    let zip_fault = |e: zip::result::ZipError| format!("{}: {e}", zip.display());
    for item in &files {
        // no times: the same files give the same zip
        let mode = if item.program { 0o755 } else { 0o644 };
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default())
            // on Windows the library would leave out which files are programs
            .system(zip::System::Unix)
            .unix_permissions(mode);
        writer
            .start_file(format!("{name}/{}", item.name), options)
            .map_err(zip_fault)?;
        writer.write_all(&item.content).map_err(fault(&zip))?;
    }
    writer.finish().map_err(zip_fault)?;

    let sha256 = sha256_of(&zip)?;
    // the form `sha256sum -c` reads
    let sum = out.join(format!("{name}.zip.sha256"));
    fs::write(&sum, format!("{sha256}  {name}.zip\n")).map_err(fault(&sum))?;
    let size = fs::metadata(&zip).map_err(fault(&zip))?.len();
    Ok(Packed {
        folder,
        zip,
        sha256,
        size,
        unpacked: files.iter().map(|item| item.content.len() as u64).sum(),
    })
}

fn hex(sum: impl IntoIterator<Item = u8>) -> String {
    sum.into_iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_of(path: &Path) -> Result<String> {
    let fault = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = fs::File::open(path).map_err(fault)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let count = file.read(&mut buffer).map_err(fault)?;
        if count == 0 {
            return Ok(hex(hash.finalize()));
        }
        hash.update(&buffer[..count]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABOUT: About<'_> = About {
        version: "1",
        commit: "abc",
    };

    fn items() -> Vec<Item> {
        let mut game = Item::text("game.exe", vec![7; 5000]);
        game.program = true;
        vec![
            game,
            Item::text("LICENSE", "words"),
            Item::text("content/a/b.txt", "deep"),
        ]
    }

    #[test]
    fn sha256_of_a_known_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        fs::write(&path, "abc").unwrap();
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_of(&path).unwrap(), expected);
    }

    #[test]
    fn a_package_holds_the_files_its_list_and_its_sum() {
        let dir = tempfile::tempdir().unwrap();
        let packed = pack(dir.path(), "game-1", items(), &ABOUT).unwrap();
        assert_eq!(read(&packed.folder.join("LICENSE")).unwrap(), b"words");
        assert_eq!(read(&packed.folder.join("content/a/b.txt")).unwrap(), b"deep");
        let sum = fs::read_to_string(dir.path().join("game-1.zip.sha256")).unwrap();
        assert_eq!(sum, format!("{}  game-1.zip\n", packed.sha256));

        let mut archive = zip::ZipArchive::new(fs::File::open(&packed.zip).unwrap()).unwrap();
        assert_eq!(archive.len(), 4);
        {
            let mut game = archive.by_name("game-1/game.exe").unwrap();
            assert_eq!(game.unix_mode().map(|m| m & 0o777), Some(0o755));
            let mut content = Vec::new();
            game.read_to_end(&mut content).unwrap();
            assert_eq!(content, vec![7; 5000]);
        }
        let list: serde_json::Value =
            serde_json::from_reader(archive.by_name("game-1/package.json").unwrap()).unwrap();
        assert_eq!((&list["schema"], &list["version"]), (&SCHEMA.into(), &"1".into()));
        let files = list["files"].as_array().unwrap();
        assert_eq!(files.len(), 3);
        let licence = files.iter().find(|file| file["path"] == "LICENSE").unwrap();
        assert_eq!(licence["sha256"], hex(Sha256::digest(b"words")).as_str());
        assert_eq!(
            (&licence["bytes"], &licence["program"]),
            (&5.into(), &false.into())
        );
    }

    #[test]
    fn a_second_run_gives_the_same_zip_and_leaves_no_old_files() {
        let dir = tempfile::tempdir().unwrap();
        let first = pack(dir.path(), "game-1", items(), &ABOUT).unwrap();
        fs::write(first.folder.join("old.dll"), "").unwrap();
        // in whatever order they were found
        let turned = items().into_iter().rev().collect();
        let second = pack(dir.path(), "game-1", turned, &ABOUT).unwrap();
        assert_eq!(first.sha256, second.sha256);
        assert!(!second.folder.join("old.dll").exists());
        let twice = items().into_iter().chain(items()).collect();
        assert!(pack(dir.path(), "game-1", twice, &ABOUT).is_err());
    }

    #[test]
    fn a_folder_with_its_folders() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("b/c")).unwrap();
        fs::write(dir.path().join("b/c/d.txt"), "d").unwrap();
        fs::write(dir.path().join("a.txt"), "a").unwrap();
        let names: Vec<_> = folder("content", dir.path())
            .unwrap()
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(names, ["content/a.txt", "content/b/c/d.txt"]);
    }
}
