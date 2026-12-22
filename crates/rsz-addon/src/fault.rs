// SPDX-License-Identifier: MPL-2.0
//! What is wrong with an archive.

use serde::Serialize;

use crate::error::megabytes;
use crate::message::{Language, Message};

/// How bad a fault is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The add-on can be installed, but the player should know.
    Warning,
    /// The add-on isn't installed.
    Refusal,
}

/// Something wrong with an archive. Paths are those of the archive.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "fault", rename_all = "snake_case")]
#[non_exhaustive]
#[allow(missing_docs)] // the fields are what the sentence above them speaks of
pub enum Fault {
    /// A name with `..`, which leads out of the folder.
    LeadsOut { path: String },
    /// A name starting with a slash or the letter of a drive.
    Absolute { path: String },
    /// A name Windows keeps for a device.
    Device { path: String },
    /// A control character, a colon or a sign which turns the direction of the text around, to show another name.
    BadCharacter { path: String },
    /// A name longer or deeper than any real one.
    TooLong { path: String },
    /// A link, which could lead anywhere.
    Link { path: String },
    /// Neither a file nor a folder: a device, a pipe, an order to delete.
    Special { path: String },
    /// A file which needs a password.
    Encrypted { path: String },
    /// Two files whose names differ at most in case.
    Repeated { path: String, other: String },
    /// Files with the very same name.
    RepeatedNames,
    /// The name of a file is also that of a folder.
    FileAndFolder { path: String },
    /// It unpacks to far more than any real content does.
    Bomb { packed: u64, unpacked: u64 },
    /// Files which share their packed bytes, as only an archive made to do harm has.
    Overlapping,
    /// All the files together are larger than allowed.
    TooLarge { size: u64, limit: u64 },
    /// One file is larger than allowed.
    LargeFile { path: String, size: u64, limit: u64 },
    /// The archive has the same files in several versions; one of the folders has to be chosen.
    Variants { roots: Vec<String> },
    /// There's nothing of the game in it.
    NothingFound,
    /// There are textures, sounds or the like, but nothing says where in the game they belong.
    NoPlace,

    /// A program, a library or a script of the system. Never installed.
    Program { path: String },
    /// An archive in the archive. Neither opened nor installed.
    NestedArchive { path: String },
    /// A name no file on Windows can have. The file is left out.
    UnusableName { path: String },
    /// A file which belongs to the content, but not in any known folder. Left out.
    NotPlaced { path: String },
    /// Files in a folder of the archive which add-ons don't have, as those of the program itself. Left out.
    NotContent { folder: String, files: usize },
    /// The place of a folder was guessed.
    Guessed { from: String, to: String },
    /// The description of the add-on can't be used.
    BadManifest { reason: String },
    /// An add-on this one needs isn't there, or is too old.
    MissingDependency { id: String, version: String },
}

impl Fault {
    /// Whether the add-on can be installed in spite of it.
    pub fn severity(&self) -> Severity {
        match self {
            Fault::Program { .. }
            | Fault::NestedArchive { .. }
            | Fault::UnusableName { .. }
            | Fault::NotPlaced { .. }
            | Fault::NotContent { .. }
            | Fault::Guessed { .. }
            | Fault::BadManifest { .. }
            | Fault::MissingDependency { .. } => Severity::Warning,
            _ => Severity::Refusal,
        }
    }

    /// The text for the player.
    pub fn message(&self) -> Message {
        let of = |key, path: &String| Message::new(key).with("path", path);
        match self {
            Fault::LeadsOut { path } => of("addon.fault.leads_out", path),
            Fault::Absolute { path } => of("addon.fault.absolute", path),
            Fault::Device { path } => of("addon.fault.device", path),
            Fault::BadCharacter { path } => of("addon.fault.bad_character", path),
            Fault::TooLong { path } => of("addon.fault.too_long", path),
            Fault::Link { path } => of("addon.fault.link", path),
            Fault::Special { path } => of("addon.fault.special", path),
            Fault::Encrypted { path } => of("addon.fault.encrypted", path),
            Fault::Repeated { path, other } => of("addon.fault.repeated", path).with("other", other),
            Fault::RepeatedNames => Message::new("addon.fault.repeated_names"),
            Fault::FileAndFolder { path } => of("addon.fault.file_and_folder", path),
            Fault::Bomb { packed, unpacked } => Message::new("addon.fault.bomb")
                .with("packed", megabytes(*packed))
                .with("unpacked", megabytes(*unpacked)),
            Fault::Overlapping => Message::new("addon.fault.overlapping"),
            Fault::TooLarge { size, limit } => Message::new("addon.fault.too_large")
                .with("size", megabytes(*size))
                .with("limit", megabytes(*limit)),
            Fault::LargeFile { path, size, limit } => of("addon.fault.large_file", path)
                .with("size", megabytes(*size))
                .with("limit", megabytes(*limit)),
            Fault::Variants { roots } => Message::new("addon.fault.variants").with("roots", roots.join(", ")),
            Fault::NothingFound => Message::new("addon.fault.nothing_found"),
            Fault::NoPlace => Message::new("addon.fault.no_place"),
            Fault::Program { path } => of("addon.fault.program", path),
            Fault::NestedArchive { path } => of("addon.fault.nested_archive", path),
            Fault::UnusableName { path } => of("addon.fault.unusable_name", path),
            Fault::NotPlaced { path } => of("addon.fault.not_placed", path),
            Fault::NotContent { folder, files } => Message::new("addon.fault.not_content")
                .with("folder", folder)
                .with("files", files),
            Fault::Guessed { from, to } => {
                let from = if from.is_empty() { "/" } else { from };
                Message::new("addon.fault.guessed")
                    .with("from", from)
                    .with("to", to)
            }
            Fault::BadManifest { reason } => Message::new("addon.fault.bad_manifest").with("reason", reason),
            Fault::MissingDependency { id, version } if version.is_empty() => {
                Message::new("addon.fault.missing_dependency").with("id", id)
            }
            Fault::MissingDependency { id, version } => {
                Message::new("addon.fault.missing_dependency_version")
                    .with("id", id)
                    .with("version", version)
            }
        }
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message().text(Language::English))
    }
}

/// The faults found so far. A hostile archive may have one per file, and nobody reads them all.
#[derive(Clone, Debug, Default)]
pub(crate) struct Faults {
    refusals: Vec<Fault>,
    warnings: Vec<Fault>,
    left_out: usize,
}

impl Faults {
    /// How many of each severity are kept.
    const LIMIT: usize = 500;

    pub fn push(&mut self, fault: Fault) {
        let list = match fault.severity() {
            Severity::Refusal => &mut self.refusals,
            Severity::Warning => &mut self.warnings,
        };
        if list.len() < Self::LIMIT {
            list.push(fault);
        } else {
            self.left_out += 1;
        }
    }

    pub fn refused(&self) -> bool {
        !self.refusals.is_empty()
    }

    /// The refusals first, and how many more there were than are kept.
    pub fn finish(mut self) -> (Vec<Fault>, usize) {
        self.refusals.append(&mut self.warnings);
        (self.refusals, self.left_out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_kept_whatever_the_number_of_warnings() {
        let mut faults = Faults::default();
        for number in 0..Faults::LIMIT + 7 {
            faults.push(Fault::Program {
                path: number.to_string(),
            });
        }
        assert!(!faults.refused());
        faults.push(Fault::Overlapping);
        assert!(faults.refused());
        let (list, left_out) = faults.finish();
        assert_eq!(list[0], Fault::Overlapping);
        assert_eq!((list.len(), left_out), (Faults::LIMIT + 1, 7));
    }
}
