// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/odometer.cpp, vehicle/odometer.h
//! Saving the odometers to a file other simulations on the computer save to as well.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Day, Store};

/// The largest file read \[bytes\]; a line has some 30, so there is room for half a million vehicles.
const LARGEST_FILE: u64 = 16 * 1024 * 1024;

/// How often putting the file in place is tried: it can't be replaced while another simulation is reading it.
const ATTEMPTS: u32 = 5;

/// What a save did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// The file was written.
    pub written: bool,
    /// It was written because another simulation had put a file without the states of this one in place.
    pub again: bool,
    /// How many states not updated for long were dropped from it.
    pub expired: usize,
}

/// Why the odometers could not be saved. The states stay in the store, the next save tries again.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The file with the states could not be read.
    #[error("cannot read the odometer states of \"{}\": {source}", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// What happened.
        source: io::Error,
    },
    /// The file aside could not be written. Named is the file it stands for: its own name has a number which differs
    /// from run to run.
    #[error("cannot save the odometer states to \"{}\": writing the temporary file beside it failed: {source}", path.display())]
    Write {
        /// The file.
        path: PathBuf,
        /// What happened.
        source: io::Error,
    },
    /// The file aside could not be put in place.
    #[error("cannot save the odometer states to \"{}\": {source}", path.display())]
    Place {
        /// The file.
        path: PathBuf,
        /// What happened.
        source: io::Error,
    },
}

/// Reads a store from a file; one that is missing gives an empty store.
pub fn load(path: &Path, today: Day) -> Result<Store, SaveError> {
    let mut store = Store::default();
    let failed = |source| SaveError::Read {
        path: path.to_owned(),
        source,
    };
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(store),
        Err(error) => return Err(failed(error)),
    };
    let mut bytes = Vec::new();
    file.take(LARGEST_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if bytes.len() as u64 > LARGEST_FILE {
        return Err(failed(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the file is larger than {LARGEST_FILE} bytes"),
        )));
    }
    store.read(&String::from_utf8_lossy(&bytes), today);
    Ok(store)
}

/// Saves a store to a file. What other simulations saved there since is taken over, not overwritten, and the states not
/// updated for more than `period` days are dropped (0 keeps all). Writes only when there is something to write.
pub fn save(store: &mut Store, path: &Path, today: Day, period: i32) -> Result<Saved, SaveError> {
    if !store.modified && !store.unconfirmed {
        return Ok(Saved::default());
    }
    if let Some(folder) = path.parent() {
        // a folder that can't be made shows in the write below
        let _ = fs::create_dir_all(folder);
    }
    let there = load(path, today)?;
    store.merge(&there);
    let expired = store.expire(today, period);
    let again = !store.modified;
    if again {
        // another simulation which read the file before the last save of this one and put its own in place after it
        // dropped what this one wrote. When the file has it all, the same or newer, there is nothing to write.
        // Compared as the file has them, rounded to the digits written
        let mut as_written = Store::default();
        as_written.read(&store.write(), today);
        if there.holds(&as_written) {
            store.unconfirmed = false;
            return Ok(Saved::default());
        }
    }
    // written aside first, so a crash in the middle of a write doesn't lose the states
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".{}.tmp", std::process::id()));
    let aside = PathBuf::from(aside);
    if let Err(source) = fs::write(&aside, store.write()) {
        let _ = fs::remove_file(&aside);
        return Err(SaveError::Write {
            path: path.to_owned(),
            source,
        });
    }
    let mut attempt = 1;
    while let Err(source) = fs::rename(&aside, path) {
        if attempt == ATTEMPTS {
            let _ = fs::remove_file(&aside);
            return Err(SaveError::Place {
                path: path.to_owned(),
                source,
            });
        }
        attempt += 1;
        std::thread::sleep(Duration::from_millis(20));
    }
    store.modified = false;
    // another simulation may still put its own file over it: the next save looks whether the states are there
    store.unconfirmed = true;
    Ok(Saved {
        written: true,
        again,
        expired,
    })
}
