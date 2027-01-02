// SPDX-License-Identifier: MPL-2.0
//! The version of the program: what it is, setting it everywhere at once, and what has to be so before a release.
//!
//! The middle number goes up when something of an older version stops working, a saved drive or playing together, and for larger news.
//! The last one goes up for repairs. The number in the repository is always that of the next release.

use std::cmp::Ordering;
use std::path::Path;

use clap::Args as Arguments;

use crate::workspace::{Result, Workspace, output_of};

/// What decides whether versions understand each other: what it is, its file and the constant in it.
const FORMATS: [(&str, &str, &str); 3] = [
    ("saved drives", "crates/rsz-sim/src/save.rs", "VERSION"),
    ("the network", "crates/rsz-net/src/message.rs", "PROTOCOL_VERSION"),
    (
        "sessions of the game",
        "crates/rsz-sim/src/net/parcel.rs",
        "VERSION",
    ),
];
/// What is new in each version, in English and Polish.
const CHANGES: &str = "CHANGELOG.md";
/// What every release says, with places for the version and for what is new.
const RELEASE: &str = "tools/package/release.md";
/// Where the changes in English and in Polish go in it.
const PLACES: [(&str, &str); 2] = [("English", "{changes}"), ("Polski", "{zmiany}")];

#[derive(Arguments)]
pub struct Args {
    /// The version the program gets, such as 0.3.0. Without it the present one is printed.
    version: Option<String>,
    /// Look whether this version can come after the last one: it is higher, and has another middle number if the two don't understand each
    /// other.
    #[arg(long, conflicts_with_all = ["version", "notes"])]
    check: bool,
    /// Print the text of the release, for which its changes have to be written down.
    #[arg(long, conflicts_with = "version")]
    notes: bool,
}

pub fn run(workspace: &Workspace, args: &Args) -> Result<bool> {
    let now = current(workspace)?;
    if let Some(wanted) = &args.version {
        let wanted = Version::read(wanted)?;
        if wanted < now {
            return Err(format!("{wanted} is lower than {now}, which is there now"));
        }
        set(workspace, wanted)?;
        println!("{now} -> {wanted}");
    } else if args.notes {
        let text = |file: &str| read(&workspace.root.join(file));
        print!("{}", notes(&text(RELEASE)?, &text(CHANGES)?, now)?);
    } else if args.check {
        return check(workspace, now);
    } else {
        println!("{now}");
    }
    Ok(true)
}

/// Three numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version([u32; 3]);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

impl Version {
    fn read(text: &str) -> Result<Self> {
        let wrong = || format!("{text:?} isn't a version such as 0.3.0");
        let numbers: Vec<u32> = text
            .split('.')
            .map(|part| part.parse().map_err(|_| wrong()))
            .collect::<Result<_>>()?;
        let version = Self(numbers.try_into().map_err(|_| wrong())?);
        // neither +1 nor 01
        if version.to_string() == text {
            Ok(version)
        } else {
            Err(wrong())
        }
    }

    /// Whether programs of both may be expected to understand each other.
    fn is_kin(self, other: Self) -> bool {
        self.0[..2] == other.0[..2]
    }
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// The place of the version in the text of a `Cargo.toml`: that of `[workspace.package]`.
fn place(manifest: &str) -> Option<std::ops::Range<usize>> {
    let section = manifest.find("[workspace.package]")?;
    let rest = &manifest[section..];
    let end = rest[1..].find("\n[").map_or(rest.len(), |end| end + 1);
    let key = "\nversion = \"";
    let from = section + rest[..end].find(key)? + key.len();
    Some(from..from + manifest[from..].find('"')?)
}

/// The version in both workspaces, which has to be the same.
fn current(workspace: &Workspace) -> Result<Version> {
    let of = |workspace: &Workspace| {
        let path = workspace.root.join("Cargo.toml");
        let text = read(&path)?;
        let place = place(&text).ok_or_else(|| format!("{} has no version", path.display()))?;
        Version::read(&text[place])
    };
    let (engine, launcher) = (of(workspace)?, of(&workspace.launcher()?)?);
    if engine == launcher {
        Ok(engine)
    } else {
        Err(format!(
            "the engine is {engine} and the launcher is {launcher}: set both with `cargo xtask version <version>`"
        ))
    }
}

fn set(workspace: &Workspace, wanted: Version) -> Result<()> {
    for workspace in [Workspace::find(Some(&workspace.root))?, workspace.launcher()?] {
        let path = workspace.root.join("Cargo.toml");
        let mut text = read(&path)?;
        let place = place(&text).ok_or_else(|| format!("{} has no version", path.display()))?;
        text.replace_range(place, &wanted.to_string());
        std::fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
        // only our own crates, and without asking anybody
        let mut update = workspace.cargo();
        update.args(["update", "--workspace", "--offline"]);
        output_of(&mut update)?.ok_or("there is no cargo")?;
    }
    Ok(())
}

/// The number a constant has in a source file.
fn constant(source: &str, name: &str) -> Option<u32> {
    let key = format!("const {name}: u");
    let line = source.lines().find(|line| line.contains(&key))?;
    let value = line.split_once('=')?.1.trim();
    value.strip_suffix(';')?.parse().ok()
}

fn git(workspace: &Workspace, arguments: &[&str]) -> Result<String> {
    let mut git = std::process::Command::new("git");
    git.current_dir(&workspace.root).args(arguments);
    output_of(&mut git)?.ok_or_else(|| "there is no git".to_owned())
}

/// The newest version which was released, by the tags.
fn released(tags: &str) -> Option<Version> {
    let versions = tags.lines().filter_map(|tag| tag.trim().strip_prefix('v'));
    versions.filter_map(|tag| Version::read(tag).ok()).max()
}

fn check(workspace: &Workspace, now: Version) -> Result<bool> {
    let mut faults = Vec::new();
    match released(&git(workspace, &["tag", "--list", "v*"])?) {
        None => println!("no version has been released, as far as the tags here tell"),
        Some(last) => {
            println!("{now} after {last}");
            let mut formats = Vec::new();
            for (what, file, name) in FORMATS {
                let number = |text: &str| {
                    constant(text, name).ok_or_else(|| format!("{file} has no constant {name} any more"))
                };
                let before = number(&git(workspace, &["show", &format!("v{last}:{file}")])?)?;
                formats.push((what, before, number(&read(&workspace.root.join(file))?)?));
            }
            faults.extend(compare(last, now, &formats));
        }
    }
    for fault in &faults {
        eprintln!("error: {fault}");
    }
    Ok(faults.is_empty())
}

/// What is wrong with a version which comes after another one, by the formats of both.
fn compare(last: Version, now: Version, formats: &[(&str, u32, u32)]) -> Vec<String> {
    let mut faults = Vec::new();
    match now.cmp(&last) {
        Ordering::Greater => {}
        Ordering::Equal | Ordering::Less => {
            faults.push(format!(
                "{last} is released already: the next version has to be higher than {now}"
            ));
        }
    }
    for (what, before, number) in formats {
        if before != number && now.is_kin(last) {
            let Version([major, minor, _]) = last;
            faults.push(format!(
                "the format of {what} went from {before} to {number} since {last}, so this is {major}.{}.0 and not {now}",
                minor + 1
            ));
        }
    }
    faults
}

/// What is new in a version: the text in English and that in Polish.
fn changes(text: &str, version: Version) -> Result<[String; 2]> {
    let title = format!("## {version}");
    let mut own = text
        .lines()
        .skip_while(|line| line.trim_end() != title)
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .peekable();
    if own.peek().is_none() {
        return Err(format!("{CHANGES} says nothing of {version} under {title:?}"));
    }
    let own: Vec<&str> = own.collect();
    let part = |language: &str| {
        let title = format!("### {language}");
        let lines = own.iter().skip_while(|line| line.trim_end() != title).skip(1);
        let lines: Vec<&str> = lines
            .take_while(|line| !line.starts_with("### "))
            .copied()
            .collect();
        let text = lines.join("\n").trim().to_owned();
        if text.is_empty() {
            Err(format!("{CHANGES} has no text under {title:?} of {version}"))
        } else {
            Ok(text)
        }
    };
    Ok([part(PLACES[0].0)?, part(PLACES[1].0)?])
}

/// The text of a release.
fn notes(release: &str, all: &str, version: Version) -> Result<String> {
    let mut text = release.replace("{version}", &version.to_string());
    for ((_, place), new) in PLACES.iter().zip(changes(all, version)?) {
        if !text.contains(place) {
            return Err(format!("{RELEASE} has no {place}"));
        }
        text = text.replace(place, &new);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::read(text).expect("a version")
    }

    #[test]
    fn a_version_is_three_plain_numbers() {
        assert_eq!(version("0.10.2"), Version([0, 10, 2]));
        assert!(version("0.10.0") > version("0.9.9"));
        for wrong in [
            "",
            "1",
            "0.2",
            "0.2.0.1",
            "v0.2.0",
            "0.2.0-beta",
            "0.02.0",
            "+0.2.0",
            " 0.2.0",
        ] {
            assert!(Version::read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_the_version_of_the_workspace_is_replaced() {
        let text = "[workspace]\nmembers = []\n\n[workspace.package]\nedition = \"2024\"\nversion = \"0.1.0\"\n\n[x]\nversion = \"7\"\n";
        assert_eq!(place(text).map(|place| &text[place]), Some("0.1.0"));
        // that of something else isn't taken for it
        assert_eq!(
            place("[workspace.package]\nedition = \"2024\"\n\n[x]\nversion = \"7\"\n"),
            None
        );
    }

    #[test]
    fn a_changed_format_needs_another_middle_number() {
        let same = [("saved drives", 9, 9)];
        let other = [("saved drives", 9, 10), ("the network", 3, 3)];
        let faults = |last, now, formats| compare(version(last), version(now), formats).len();
        assert_eq!(faults("0.2.0", "0.2.1", &same[..]), 0);
        assert_eq!(faults("0.2.0", "0.2.1", &other[..]), 1);
        assert_eq!(faults("0.2.0", "0.3.0", &other[..]), 0);
        assert_eq!(faults("0.2.0", "1.0.0", &other[..]), 0);
        // released already
        assert_eq!(faults("0.2.0", "0.2.0", &same[..]), 1);
        assert_eq!(faults("0.2.0", "0.1.9", &same[..]), 1);
    }

    #[test]
    fn the_formats_are_found_in_the_sources() {
        assert_eq!(constant("pub const VERSION: u16 = 6;\n", "VERSION"), Some(6));
        assert_eq!(constant("pub const PROTOCOL_VERSION: u32 = 3;", "VERSION"), None);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the workspace");
        for (_, file, name) in FORMATS {
            let text = read(&root.join(file)).expect("the file is there");
            assert!(constant(&text, name).is_some(), "{name} in {file}");
        }
    }

    #[test]
    fn the_newest_tag_counts() {
        assert_eq!(
            released("v0.1.0\nv0.10.0\nv0.9.0\nvery\n"),
            Some(version("0.10.0"))
        );
        assert_eq!(released(""), None);
    }

    #[test]
    fn the_text_of_a_release_has_what_is_new_in_both_languages() {
        let all = "# Changes\n\n## 0.3.0\n\n### English\n\n- new\n\n### Polski\n\n- nowe\n\n## 0.2.0\n\n### English\n\nold\n";
        let release = "RuSzyna {version}\n{changes}\n---\n{zmiany}\n";
        assert_eq!(
            notes(release, all, version("0.3.0")).expect("both are there"),
            "RuSzyna 0.3.0\n- new\n---\n- nowe\n"
        );
        // without Polish, without the version, without a place for it
        assert!(notes(release, all, version("0.2.0")).is_err());
        assert!(notes(release, all, version("0.4.0")).is_err());
        assert!(notes("{changes}", all, version("0.3.0")).is_err());
    }
}
