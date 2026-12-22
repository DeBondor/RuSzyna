// SPDX-License-Identifier: MPL-2.0
//! Making archives for the tests, also such as no honest program makes.
#![allow(dead_code)] // no test uses all of it

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_vfs::{Layer, LayerSource, UserDir, Vfs};
use sevenz_rust2::{ArchiveEntry, ArchiveWriter};
use zip::write::SimpleFileOptions;

/// A folder which is deleted at the end, not on the drive of the system.
pub fn folder() -> tempfile::TempDir {
    // cargo gives the tests of a folder `tests` one of its own; those of the library find theirs beside the program
    let base = option_env!("CARGO_TARGET_TMPDIR").map(PathBuf::from);
    let base = base.unwrap_or_else(|| {
        let program = std::env::current_exe().expect("the path of the test");
        program.parent().expect("its folder").join("tmp")
    });
    fs::create_dir_all(&base).expect("a folder for the tests");
    tempfile::Builder::new()
        .prefix("rsz-addon-")
        .tempdir_in(base)
        .expect("a temporary folder")
}

/// One entry of a zip, written as it is told, true or not.
#[derive(Clone, Debug)]
pub struct Raw {
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    pub flags: u16,
    pub method: u16,
    pub attributes: u32,
    pub crc: u32,
    /// The size unpacked.
    pub size: u32,
    /// Use the bytes of the entry with this number instead of its own.
    pub shares: Option<usize>,
}

pub fn raw(name: impl AsRef<[u8]>, data: impl AsRef<[u8]>) -> Raw {
    let data = data.as_ref();
    Raw {
        name: name.as_ref().to_vec(),
        flags: 0,
        method: 0,
        attributes: 0,
        crc: crc32fast::hash(data),
        size: data.len() as u32,
        data: data.to_vec(),
        shares: None,
    }
}

/// A zip of these entries.
pub fn raw_zip(entries: &[Raw]) -> Vec<u8> {
    let mut zip: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let mut offsets: Vec<u32> = Vec::new();
    for entry in entries {
        let mut common = Vec::new();
        for number in [20, entry.flags, entry.method, 0, 0x21] {
            common.extend(u16::to_le_bytes(number));
        }
        let packed = entry
            .shares
            .map_or(entry.data.len(), |other| entries[other].data.len());
        for number in [entry.crc, packed as u32, entry.size] {
            common.extend(u32::to_le_bytes(number));
        }
        common.extend(u16::to_le_bytes(entry.name.len() as u16));
        common.extend([0, 0]);

        let offset = match entry.shares {
            Some(other) => offsets[other],
            None => {
                let offset = zip.len() as u32;
                zip.extend(b"PK\x03\x04");
                zip.extend(&common);
                zip.extend(&entry.name);
                zip.extend(&entry.data);
                offset
            }
        };
        offsets.push(offset);
        central.extend(b"PK\x01\x02");
        central.extend(if entry.attributes >> 16 == 0 {
            [20, 0]
        } else {
            [20, 3]
        });
        central.extend(&common);
        central.extend([0; 6]);
        central.extend(entry.attributes.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend(&entry.name);
    }
    let start = zip.len() as u32;
    let count = (entries.len() as u16).to_le_bytes();
    let size = (central.len() as u32).to_le_bytes();
    zip.extend(central);
    zip.extend(b"PK\x05\x06\0\0\0\0");
    zip.extend(count);
    zip.extend(count);
    zip.extend(size);
    zip.extend(start.to_le_bytes());
    zip.extend([0, 0]);
    zip
}

/// A usual zip.
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .expect("an entry");
        writer.write_all(data).expect("its content");
    }
    writer.finish().expect("a zip").into_inner()
}

/// A usual 7z, all the files packed together.
pub fn seven(files: &[(&str, &[u8])]) -> Vec<u8> {
    let entries: Vec<_> = files
        .iter()
        .map(|(name, data)| (ArchiveEntry::new_file(name), *data))
        .collect();
    seven_of(entries, true)
}

pub fn seven_of(entries: Vec<(ArchiveEntry, &[u8])>, solid: bool) -> Vec<u8> {
    let mut writer = ArchiveWriter::new(Cursor::new(Vec::new())).expect("a 7z");
    if solid {
        let (entries, data): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .map(|(entry, data)| (entry, sevenz_rust2::SourceReader::new(data)))
            .unzip();
        writer.push_archive_entries(entries, data).expect("the entries");
    } else {
        for (entry, data) in entries {
            writer.push_archive_entry(entry, Some(data)).expect("an entry");
        }
    }
    writer.finish().expect("a 7z").into_inner()
}

/// A folder with a small game, one for add-ons, and one for archives.
pub struct World {
    pub folder: tempfile::TempDir,
}

/// What the small game has.
pub const GAME: &[(&str, &str)] = &[
    ("dynamic/pkp/ep07_v1/ep07.fiz", "game fiz"),
    ("dynamic/pkp/ep07_v1/ep07.mmd", "game mmd"),
    ("dynamic/pkp/ep07_v1/ep07-1002.mat", "game mat"),
    ("dynamic/pkp/ep07_v1/textures.txt", "game textures"),
    ("dynamic/cd/bdmtee_v1/bdmtee.fiz", "game cd"),
    ("scenery/calkowo.scn", "game scenery"),
    ("scripts/ekran.py", "print('game')"),
    ("textures/trawa.dds", "game grass"),
    ("eu07.exe", "MZ"),
];

impl World {
    pub fn new() -> Self {
        let world = Self { folder: folder() };
        for (name, content) in GAME {
            world.write(&format!("game/{name}"), content);
        }
        world
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        fs::write(&path, content).expect("the file");
        path
    }

    pub fn game_layer(&self) -> Arc<Layer> {
        Arc::new(Layer::scan(LayerSource::installation(self.path("game"))).expect("the game"))
    }

    pub fn game(&self) -> Vfs {
        Vfs::new(vec![self.game_layer()]).expect("the game")
    }

    pub fn addons(&self) -> UserDir {
        UserDir::open(&self.path("addons"), &[&self.path("game")]).expect("the folder of the add-ons")
    }
}

/// All the files below a folder, with slashes, sorted.
pub fn tree(root: &Path) -> Vec<String> {
    let files = walkdir::WalkDir::new(root)
        .into_iter()
        .map(|entry| entry.expect("an entry"));
    let files = files.filter(|entry| !entry.file_type().is_dir());
    let mut names: Vec<_> = files
        .map(|entry| {
            let path = entry.path().strip_prefix(root).expect("a path below");
            path.to_string_lossy().replace('\\', "/")
        })
        .collect();
    names.sort();
    names
}
