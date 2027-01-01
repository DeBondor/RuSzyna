// SPDX-License-Identifier: MPL-2.0
//! What the tests on a real installation and against the original share.
#![allow(dead_code)] // each test takes its part

pub mod columns;
pub mod drawn;
pub mod operations;
pub mod random;
pub mod replay;
pub mod scenario;

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_physics::VehicleDefinition;
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::fiz::read_fiz;

/// The files of a folder.
pub struct Disk(pub PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// The folder a variable of the environment names, if it is there.
pub fn folder(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
}

/// The paths of all vehicle definitions of an installation below `dynamic`, without `.fiz`.
pub fn all_definitions(installation: &Path) -> Vec<String> {
    definitions_below(&installation.join("dynamic"))
}

/// The paths of all vehicle definitions below a folder, without `.fiz`.
fn definitions_below(root: &Path) -> Vec<String> {
    let mut open = vec![root.to_owned()];
    let mut found = Vec::new();
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else if path
                .extension()
                .is_some_and(|ending| ending.eq_ignore_ascii_case("fiz"))
            {
                let below = path
                    .strip_prefix(root)
                    .ok()
                    .and_then(|path| path.with_extension("").to_str().map(str::to_owned));
                found.extend(below.map(|path| path.replace('\\', "/")));
            }
        }
    }
    found.sort();
    found
}

/// Reads a definition by its path below `dynamic` without `.fiz`, or of the sources of the original with `cpp:`.
pub fn definition(installation: &Path, path: &str) -> Result<Arc<VehicleDefinition>, String> {
    let (disk, below) = match path.strip_prefix("cpp:") {
        Some(below) => (
            Disk(folder("RSZ_CPP_DIR").ok_or("RSZ_CPP_DIR isn't set")?),
            below.to_owned(),
        ),
        None => (Disk(installation.to_owned()), format!("dynamic/{path}")),
    };
    let (folder, name) = below.rsplit_once('/').unwrap_or(("", &below));
    let fiz = read_fiz(
        &disk,
        &format!("{folder}/"),
        &format!("{name}.fiz"),
        &Diagnostics::default(),
    )
    .map_err(|error| format!("{path}: {error}"))?;
    VehicleDefinition::new(name, fiz).map_err(|error| error.to_string())
}

/// A definition of the sources of the newer original (a53a875), by its path below `docs` without `.fiz`; none without the
/// sources.
pub fn proposed(path: &str) -> Option<Arc<VehicleDefinition>> {
    let sources = folder("RSZ_CPP_DIR")?;
    let file = sources.join(format!("docs/{path}.fiz"));
    assert!(
        file.is_file(),
        "RSZ_CPP_DIR is older than a53a875: no {}",
        file.display()
    );
    Some(definition(&sources, &format!("cpp:docs/{path}")).unwrap())
}

/// A replay in a line.
pub fn summary(name: &str, outcome: &replay::Outcome) -> String {
    let (values, exact) = outcome.counts();
    let worst = outcome.worst().map_or_else(
        || "all the very same".to_owned(),
        |(name, difference)| format!("the furthest apart is {name} by {:.1e}", difference.share()),
    );
    format!(
        "{name}: {} operations, {values} values of {} columns, {exact} the very same, {worst}",
        outcome.operations,
        outcome.columns.len()
    )
}

/// All vehicles of an installation with their paths. The files which are only parts of others are left out.
pub fn vehicles(installation: &Path) -> Vec<random::Kind> {
    readable(installation, all_definitions(installation))
}

/// The vehicles the sources of the original come with, in the `docs` of them.
pub fn vehicles_of_the_sources(installation: &Path) -> Vec<random::Kind> {
    let root = folder("RSZ_CPP_DIR").map(|root| root.join("docs"));
    let paths = root.map(|root| definitions_below(&root)).unwrap_or_default();
    let paths = paths.into_iter().map(|path| format!("cpp:docs/{path}"));
    readable(installation, paths.collect())
}

fn readable(installation: &Path, paths: Vec<String>) -> Vec<random::Kind> {
    use rayon::prelude::*;
    let read = |path: String| definition(installation, &path).ok().map(|kind| (path, kind));
    paths.into_par_iter().filter_map(read).collect()
}

/// The numbers the original wrote of a vehicle it put down, by their names (`params` of `run.sh`).
pub fn written(path: &Path) -> Result<HashMap<String, f64>, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    // the names of the files in it aren't always UTF-8
    let text = String::from_utf8_lossy(&bytes);
    let value = |line: &str| {
        let (name, value) = line.split_once('=')?;
        Some((name.to_owned(), value.parse().ok()?))
    };
    Ok(text.lines().filter_map(value).collect())
}
