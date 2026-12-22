// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.cpp
//! Listing the folder of a layer, all folders of one depth at a time and side by side.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::layer::{File, Folder, Issue, IssueKind, Layer, LayerKind, LayerSource, SubFolder};
use crate::path::{MAX_DEPTH, MAX_PATH_BYTES, PathFault, VfsPath, check_name, fold, join, on_disk};

/// More than any installation has, and little enough to stay in memory.
pub(crate) const MAX_FILES: usize = 4_000_000;
/// The clock of a file system can be this coarse: a folder listed so soon after its change may have changed again.
const COARSE_CLOCK: i64 = 2_000_000_000;

/// A folder to go through.
struct Pending {
    path: String,
    /// Where the links followed on the way lead, for finding loops.
    links: Vec<PathBuf>,
}

/// Lists the folder of a layer. Folders of `known` which haven't changed since aren't listed again.
pub(crate) fn scan(source: LayerSource, known: Option<&[Folder]>) -> Result<Layer> {
    let known: HashMap<&str, &Folder> = known
        .unwrap_or_default()
        .iter()
        .map(|folder| (folder.path.as_str(), folder))
        .collect();
    // a root which can't be read is a fault, unlike a folder in it
    fs::read_dir(&source.root).map_err(Error::io(&source.root))?;

    let mut folders = Vec::with_capacity(known.len());
    let mut listed = 0;
    let mut count = 0;
    let mut level = vec![Pending {
        path: String::new(),
        links: Vec::new(),
    }];
    while !level.is_empty() {
        let visited: Vec<_> = level
            .into_par_iter()
            .map(|folder| visit(&source, folder, &known))
            .collect();
        level = Vec::new();
        for visit in visited {
            count += 1 + visit.folder.files.len();
            if count > MAX_FILES {
                return Err(Error::TooManyFiles {
                    path: source.root,
                    limit: MAX_FILES,
                });
            }
            listed += usize::from(visit.listed);
            folders.push(visit.folder);
            level.extend(visit.below);
        }
    }
    Ok(Layer::new(source, folders, listed))
}

struct Visit {
    folder: Folder,
    below: Vec<Pending>,
    listed: bool,
}

fn visit(source: &LayerSource, pending: Pending, known: &HashMap<&str, &Folder>) -> Visit {
    let disk = on_disk(&source.root, &pending.path);
    // taken before the listing: a change during it is seen the next time
    let changed = fs::metadata(&disk)
        .and_then(|data| data.modified())
        .ok()
        .map(nanoseconds);
    let reused = known
        .get(pending.path.as_str())
        .filter(|old| is_current(old, changed));
    let listed = reused.is_none();
    let mut folder = match reused {
        Some(old) => (*old).clone(),
        None => list(source, &pending.path, &disk, changed),
    };

    let mut below = Vec::with_capacity(folder.folders.len());
    let mut loops = Vec::new();
    for sub in &folder.folders {
        let path = join(&pending.path, &sub.name);
        let mut links = pending.links.clone();
        if sub.link {
            match follow(&disk, &disk.join(&*sub.name), &links) {
                Some(target) => links.push(target),
                None => {
                    loops.push(sub.name.clone());
                    continue;
                }
            }
        }
        below.push(Pending { path, links });
    }
    for name in loops {
        folder.folders.retain(|sub| sub.name != name);
        // looked at again next time, since the link may lead elsewhere by then
        folder.changed = None;
        folder.issues.push(Issue {
            path: join(&pending.path, &name),
            kind: IssueKind::LinkLoop,
        });
    }
    Visit {
        folder,
        below,
        listed,
    }
}

fn is_current(old: &Folder, changed: Option<i64>) -> bool {
    let Some(changed) = changed else {
        return false;
    };
    // a folder changed in the future, as by another clock, isn't suspect
    let age = old.listed.saturating_sub(changed);
    old.changed == Some(changed) && !(0..COARSE_CLOCK).contains(&age)
}

/// Where a link to a folder leads, `None` when it leads to a folder it is in, or in circles.
fn follow(folder: &Path, link: &Path, links: &[PathBuf]) -> Option<PathBuf> {
    let target = fs::canonicalize(link).ok()?;
    let here = fs::canonicalize(folder).ok()?;
    (!here.starts_with(&target) && !links.contains(&target)).then_some(target)
}

fn list(source: &LayerSource, path: &str, disk: &Path, changed: Option<i64>) -> Folder {
    let mut folder = Folder {
        path: path.to_owned(),
        changed,
        listed: nanoseconds(SystemTime::now()),
        folders: Vec::new(),
        files: Vec::new(),
        issues: Vec::new(),
    };
    if let Err(error) = list_into(source, &mut folder, disk) {
        // a listing cut short isn't kept
        folder.changed = None;
        folder.issues.push(Issue {
            path: path.to_owned(),
            kind: IssueKind::Unreadable(error.to_string()),
        });
    }
    // the order systems list in differs, and the index should not
    folder
        .files
        .sort_by_cached_key(|file| (fold(&file.name), file.name.clone()));
    folder
        .folders
        .sort_by_cached_key(|sub| (fold(&sub.name), sub.name.clone()));
    folder
}

fn list_into(source: &LayerSource, folder: &mut Folder, disk: &Path) -> io::Result<()> {
    let depth = if folder.path.is_empty() {
        0
    } else {
        folder.path.split('/').count()
    };
    for entry in fs::read_dir(disk)? {
        let entry = entry?;
        let name = entry.file_name();
        let path = join(&folder.path, &name.to_string_lossy());
        let mut skip = |kind| {
            folder.issues.push(Issue {
                path: path.clone(),
                kind,
            })
        };
        let Some(name) = name.to_str() else {
            skip(IssueKind::NotUnicode);
            continue;
        };
        if let Err(fault) = check_name(name) {
            skip(IssueKind::Name(fault));
            continue;
        }
        if path.len() > MAX_PATH_BYTES || depth >= MAX_DEPTH {
            skip(IssueKind::Name(PathFault::TooLong));
            continue;
        }
        if !source.exclude.is_empty() && source.exclude.contains(&VfsPath::trusted(path.clone())) {
            continue;
        }
        let mut kind = entry.file_type()?;
        let link = kind.is_symlink();
        // on Windows the listing has the size already, and asking the file itself would take long
        let data = if link {
            if source.kind == LayerKind::Addon {
                skip(IssueKind::Link);
                continue;
            }
            fs::metadata(entry.path())
        } else {
            entry.metadata()
        };
        let data = match data {
            Ok(data) => data,
            Err(error) => {
                skip(IssueKind::Unreadable(error.to_string()));
                // it may be readable the next time without the folder having changed
                folder.changed = None;
                continue;
            }
        };
        if link {
            kind = data.file_type();
        }
        if kind.is_dir() {
            folder.folders.push(SubFolder {
                name: name.into(),
                link,
            });
        } else if kind.is_file() {
            folder.files.push(File {
                name: name.into(),
                size: data.len(),
            });
        }
    }
    Ok(())
}

/// Nanoseconds since 1970, enough until 2262.
pub(crate) fn nanoseconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_nanos()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |n| -n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_made_right_after_a_change_is_not_trusted() {
        let folder = |changed, listed| Folder {
            path: String::new(),
            changed,
            listed,
            folders: Vec::new(),
            files: Vec::new(),
            issues: Vec::new(),
        };
        let now = 1_800_000_000_000_000_000;
        assert!(is_current(&folder(Some(now), now + COARSE_CLOCK), Some(now)));
        assert!(!is_current(&folder(Some(now), now + COARSE_CLOCK - 1), Some(now)));
        assert!(!is_current(&folder(Some(now), now), Some(now)));
        assert!(is_current(&folder(Some(now), now - 1), Some(now)));
        assert!(!is_current(&folder(Some(now), now + COARSE_CLOCK), Some(now + 1)));
        assert!(!is_current(&folder(None, now + COARSE_CLOCK), None));
    }
}
