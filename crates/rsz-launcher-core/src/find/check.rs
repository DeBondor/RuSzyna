// SPDX-License-Identifier: MPL-2.0
//! Whether an installation is whole, and which version it is.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{STEAM_APP, Vdf, places::read};
use crate::classic::executables;
use crate::date::Date;
use crate::text::{Message, say};

/// The folders without which nothing can be driven.
const NEEDED: [&str; 5] = ["dynamic", "models", "scenery", "sounds", "textures"];
/// The folders the game comes with, and could do without in part.
const EXPECTED: [&str; 2] = ["data", "fonts"];

/// How bad a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    /// Good to know.
    Note,
    /// Something will be missing.
    Warning,
    /// Nothing can be driven.
    Broken,
}

/// Something about an installation the player should know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// How bad it is.
    pub kind: FindingKind,
    /// What it is.
    pub message: Message,
}

/// Which version an installation is, as far as it can be read. MaSzyna has no numbers of versions, so it is told by days.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// The day its program was built.
    pub built: Option<Date>,
    /// The beginning of the commit it was built from.
    pub commit: Option<String>,
    /// The number of Steam for the state of all files.
    pub steam_build: Option<String>,
}

impl Version {
    /// In one line, `None` when nothing is known.
    pub fn line(&self) -> Option<String> {
        let mut parts = Vec::new();
        parts.extend(self.built.map(|day| day.to_string()));
        parts.extend(self.commit.clone());
        parts.extend(self.steam_build.as_ref().map(|build| format!("Steam {build}")));
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

/// What was found out about an installation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// Which version it is.
    pub version: Version,
    /// How many sceneries it has.
    pub sceneries: usize,
    /// Whether the original program is there, which RuSzyna doesn't need.
    pub has_program: bool,
    /// What is wrong or worth knowing, the worst first.
    pub findings: Vec<Finding>,
}

impl Check {
    /// Whether one can drive with it.
    pub fn is_usable(&self) -> bool {
        self.findings.iter().all(|finding| finding.kind < FindingKind::Broken)
    }
}

/// Whether the folder has the shape of the game: at least the sceneries and the vehicles.
pub(super) fn looks_right(root: &Path) -> bool {
    root.join("scenery").is_dir() && root.join("dynamic").is_dir()
}

/// Checks an installation. Reads the names in a few folders and three small files, so it takes some milliseconds.
pub fn check(root: &Path) -> Check {
    let mut check = Check::default();
    let mut say_so = |kind, message| check.findings.push(Finding { kind, message });
    if !root.is_dir() {
        say_so(FindingKind::Broken, say!("find.no_folder", path = root.display()));
        return check;
    }
    for folder in NEEDED {
        if !has_something(&root.join(folder)) {
            say_so(FindingKind::Broken, say!("find.missing_folder", folder = folder));
        }
    }
    for folder in EXPECTED {
        if !has_something(&root.join(folder)) {
            say_so(FindingKind::Warning, say!("find.expected_folder", folder = folder));
        }
    }
    if root.join("data").is_dir() && !root.join("data/load_weights.txt").is_file() {
        say_so(FindingKind::Warning, say!("find.no_weights"));
    }
    let sceneries = std::fs::read_dir(root.join("scenery")).map_or(0, |entries| {
        let names = entries.flatten().map(|entry| entry.file_name().to_string_lossy().to_lowercase());
        // those with a dollar are copies a launcher made
        names.filter(|name| name.ends_with(".scn") && !name.starts_with('$')).count()
    });
    if sceneries == 0 && root.join("scenery").is_dir() {
        say_so(FindingKind::Broken, say!("find.no_sceneries"));
    }
    let programs = executables(root);
    if programs.is_empty() {
        say_so(FindingKind::Note, say!("find.no_program"));
    }
    check.sceneries = sceneries;
    check.has_program = !programs.is_empty();
    check.version = version(root, &programs);
    check.findings.sort_by_key(|finding| std::cmp::Reverse(finding.kind));
    check
}

fn has_something(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some())
}

fn version(root: &Path, programs: &[std::path::PathBuf]) -> Version {
    let mut version = Version::default();
    for program in programs {
        let name = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let (built, commit) = from_program_name(&name);
        if built > version.built {
            version.built = built;
            version.commit = commit;
        }
    }
    let library = root.parent().filter(|common| common.ends_with("common")).and_then(Path::parent);
    version.steam_build = library.and_then(|library| {
        let manifest = read(&library.join(format!("appmanifest_{STEAM_APP}.acf")))?;
        let build = Vdf::parse(&manifest).get("AppState")?.text("buildid")?.to_owned();
        build.bytes().all(|digit| digit.is_ascii_digit()).then_some(build)
    });
    version
}

/// The day and the commit in a name as `eu07-x64_2026-12-20_d289d952a`.
fn from_program_name(name: &str) -> (Option<Date>, Option<String>) {
    let mut parts = name.split('_');
    let built = parts.find_map(Date::parse);
    let commit = parts
        .find(|part| part.len() >= 7 && part.bytes().all(|digit| digit.is_ascii_hexdigit()))
        .map(str::to_owned);
    (built, commit.filter(|_| built.is_some()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::find::tests::installation;

    fn keys(check: &Check) -> Vec<&str> {
        check.findings.iter().map(|finding| finding.message.key.as_str()).collect()
    }

    #[test]
    fn a_whole_one() {
        let folder = tempfile::tempdir().unwrap();
        installation(folder.path());
        fs::write(folder.path().join("scenery/$test.scn"), "").unwrap();
        let check = check(folder.path());
        assert!(check.is_usable() && check.findings.is_empty(), "{check:?}");
        assert_eq!(check.sceneries, 1);
        assert_eq!(check.version.line().unwrap(), "2026-12-20, d289d952a");
    }

    #[test]
    fn what_is_missing_is_said() {
        let folder = tempfile::tempdir().unwrap();
        installation(folder.path());
        fs::remove_file(folder.path().join("models/a.t3d")).unwrap();
        fs::remove_file(folder.path().join("data/load_weights.txt")).unwrap();
        fs::remove_file(folder.path().join("eu07-x64_2026-12-20_d289d952a.exe")).unwrap();
        let found = check(folder.path());
        assert!(!found.is_usable() && !found.has_program);
        assert_eq!(keys(&found), ["find.missing_folder", "find.expected_folder", "find.no_weights", "find.no_program"]);
        assert!(found.findings[0].message.en.contains("models"));
        assert_eq!(keys(&check(&folder.path().join("nothing"))), ["find.no_folder"]);
    }

    #[test]
    fn names_of_programs() {
        assert_eq!(from_program_name("eu07"), (None, None));
        assert_eq!(from_program_name("eu07_2021-05-01"), (Date::new(2021, 5, 1), None));
        assert_eq!(from_program_name("eu07_deadbeef"), (None, None));
    }
}
