// SPDX-License-Identifier: MPL-2.0
//! Going through the list of files of an archive, before anything of it is unpacked.

use std::collections::{HashMap, HashSet};

use blake3::Hash;
use rsz_vfs::VfsPath;

use crate::archive::{Archive, Entry, EntryKind};
use crate::content::{Class, classify};
use crate::fault::{Fault, Faults, Severity};
use crate::limits::Limits;
use crate::names::{clean, shown};

/// A file of an archive which may be installed.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    /// Its place in the list of the archive.
    pub index: usize,
    pub path: VfsPath,
    pub class: Class,
}

/// A mark of the whole list, by which an archive changed since is recognised.
pub(crate) fn listing(archive: &Archive) -> Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&archive.packed.to_le_bytes());
    for entry in &archive.entries {
        hasher.update(&(entry.name.len() as u64).to_le_bytes());
        hasher.update(entry.name.as_bytes());
        hasher.update(&entry.size.to_le_bytes());
        hasher.update(&entry.crc.unwrap_or_default().to_le_bytes());
        hasher.update(&[entry.kind as u8, u8::from(entry.encrypted)]);
    }
    hasher.finalize()
}

/// Finds what is wrong with the archive, and the files it can be installed from.
pub(crate) fn check(archive: &Archive, limits: &Limits, faults: &mut Faults) -> Vec<Candidate> {
    if archive.repeated {
        faults.push(Fault::RepeatedNames);
    }
    if archive.overlapping {
        faults.push(Fault::Overlapping);
    }
    check_sizes(archive, limits, faults);

    let mut candidates = Vec::new();
    // the files by their names in lowercase
    let mut known: HashMap<VfsPath, usize> = HashMap::new();
    let mut folders: HashSet<VfsPath> = HashSet::new();
    for (index, entry) in archive.entries.iter().enumerate() {
        let path = match clean(&entry.name) {
            Ok(path) => path,
            // an empty folder which can't be made is no loss
            Err(fault) if entry.kind == EntryKind::Folder && fault.severity() == Severity::Warning => continue,
            Err(fault) => {
                faults.push(fault);
                continue;
            }
        };
        let name = || shown(&entry.name);
        match entry.kind {
            EntryKind::File => {}
            EntryKind::Folder => {
                folders.insert(path);
                continue;
            }
            EntryKind::Link => {
                faults.push(Fault::Link { path: name() });
                continue;
            }
            EntryKind::Special => {
                faults.push(Fault::Special { path: name() });
                continue;
            }
        }
        if entry.encrypted {
            faults.push(Fault::Encrypted { path: name() });
            continue;
        }
        if path.is_empty() {
            continue;
        }
        if let Some(&other) = known.get(&path) {
            let other = &archive.entries[other];
            // the same file twice does no harm, and the first is as good as the second
            if !same_file(entry, other) {
                faults.push(Fault::Repeated {
                    path: name(),
                    other: shown(&other.name),
                });
            }
            continue;
        }
        known.insert(path.clone(), index);
        let class = classify(&path);
        match class {
            Class::Program => faults.push(Fault::Program { path: name() }),
            Class::Archive => faults.push(Fault::NestedArchive { path: name() }),
            Class::Junk => {}
            Class::Script(_) | Class::Other => candidates.push(Candidate { index, path, class }),
        }
    }
    for path in known.keys() {
        let mut folder = path.parent();
        // the folders around one which is known are known too
        while !folder.is_empty() && folders.insert(folder.clone()) {
            folder = folder.parent();
        }
    }
    for path in known.keys().filter(|path| folders.contains(path)) {
        faults.push(Fault::FileAndFolder { path: shown(path) });
    }
    candidates
}

fn check_sizes(archive: &Archive, limits: &Limits, faults: &mut Faults) {
    let mut total = 0u64;
    for entry in &archive.entries {
        total = total.saturating_add(entry.size);
        if entry.size > limits.file_size {
            faults.push(Fault::LargeFile {
                path: shown(&entry.name),
                size: entry.size,
                limit: limits.file_size,
            });
        }
    }
    if total > limits.total_size {
        faults.push(Fault::TooLarge {
            size: total,
            limit: limits.total_size,
        });
    }
    // the size of the archive itself, since the entries may lie about theirs or share it
    if total > limits.ratio_free && total / limits.ratio.max(1) > archive.packed {
        faults.push(Fault::Bomb {
            packed: archive.packed,
            unpacked: total,
        });
    }
}

/// Whether two entries are the same file, as far as the archive tells.
pub(crate) fn same_file(a: &Entry, b: &Entry) -> bool {
    a.size == b.size && (a.size == 0 || (a.crc.is_some() && a.crc == b.crc))
}
