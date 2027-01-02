// SPDX-License-Identifier: MPL-2.0
//! Small files of the player's: read with a limit, written in one step, and set aside when they are damaged.

use std::fs::{File, TryLockError};

use rsz_vfs::UserDir;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::text::{Level, Notice, Result, io_failure, say};

/// The largest file read whole.
const LIMIT: u64 = 64 << 20;

/// Reads a file, `None` if there is none.
pub(crate) fn read_text(dir: &UserDir, name: &str) -> Result<Option<String>> {
    if !dir.exists(name) {
        return Ok(None);
    }
    let bytes = dir.read(name, LIMIT)?;
    Ok(Some(
        String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .to_owned(),
    ))
}

/// Reads a file of JSON, `None` if there is none.
pub(crate) fn read_json<T: DeserializeOwned>(dir: &UserDir, name: &str) -> Result<Option<T>> {
    let Some(text) = read_text(dir, name)? else {
        return Ok(None);
    };
    let value = serde_json::from_str(&text);
    value
        .map(Some)
        .map_err(|error| say!("error.bad_file", file = name, reason = error.to_string()).into())
}

/// Writes a file of JSON which a person can read, too.
pub(crate) fn write_json<T: Serialize>(dir: &UserDir, name: &str, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|error| say!("error.bad_file", file = name, reason = error.to_string()))?;
    Ok(dir.write(name, text.as_bytes())?)
}

/// Takes a file for this program alone, until what is returned is dropped. Nothing when another one has it.
pub(crate) fn claim(dir: &UserDir, name: &str) -> Result<Option<File>> {
    let path = dir.disk_path(name)?;
    // Windows gives a file to one alone only when it may be read or written anywhere
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(io_failure(&path))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(io_failure(&path)(error)),
    }
}

/// Reads a file with `parse`. A damaged one is put aside, so that nothing of it is lost, and the usual value is given with a
/// word on it.
pub(crate) fn read_or_set_aside<T: Default>(
    dir: &UserDir,
    name: &str,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Result<(T, Option<Notice>)> {
    let Some(text) = read_text(dir, name)? else {
        return Ok((T::default(), None));
    };
    match parse(&text) {
        Ok(value) => Ok((value, None)),
        Err(reason) => {
            let aside = format!("{name}.damaged");
            dir.write(&aside, text.as_bytes())?;
            dir.remove_file(name)?;
            let message = say!("error.broken_file", file = name, reason = reason, aside = aside);
            Ok((
                T::default(),
                Some(Notice {
                    level: Level::Warning,
                    message,
                }),
            ))
        }
    }
}

/// The files below a folder, by their paths from it. The first two hundred will do for a list.
pub(crate) fn files_below(folder: &std::path::Path) -> Vec<String> {
    const MOST: usize = 200;
    const DEEPEST: usize = 8;
    let mut files = Vec::new();
    let mut folders = vec![(folder.to_owned(), String::new(), 0)];
    while let Some((folder, prefix, depth)) = folders.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let Ok(kind) = entry.file_type() else { continue };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // a link isn't followed: it could lead anywhere
            if kind.is_dir() && depth < DEEPEST {
                folders.push((entry.path(), format!("{prefix}{name}/"), depth + 1));
            } else if kind.is_file() {
                files.push(format!("{prefix}{name}"));
            }
            if files.len() >= MOST {
                return files;
            }
        }
    }
    files
}
