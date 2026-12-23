// SPDX-License-Identifier: MPL-2.0
//! What the tests on a real installation share.
#![allow(dead_code)] // each test takes its part

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use rsz_text::{Diagnostics, FileBytes, Files, Severity};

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

/// The files with that ending, as the folder from `root`, with a `/` after it, and the name.
pub fn files(root: &Path, ending: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = walkdir::WalkDir::new(root.join("dynamic"))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            let path = entry.path().strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
            let (folder, name) = path.rsplit_once('/')?;
            name.to_ascii_lowercase()
                .ends_with(ending)
                .then(|| (format!("{folder}/"), name.to_owned()))
        })
        .collect();
    found.sort();
    found
}

/// The faults of many files, by their kinds.
#[derive(Default)]
pub struct Report {
    /// Files read, with errors, with warnings.
    pub files: [usize; 3],
    /// By severity and kind: how many, in how many files, and an example.
    kinds: BTreeMap<(Severity, String), (usize, usize, String)>,
}

impl Report {
    /// Reads all the files side by side and puts their faults together.
    pub fn of<T: Sync>(items: &[T], read: impl Fn(&T, &Diagnostics) + Sync) -> Self {
        items
            .par_iter()
            .map(|item| {
                let diagnostics = Diagnostics::default();
                read(item, &diagnostics);
                Self::one(&diagnostics)
            })
            .reduce(Self::default, Self::merge)
    }

    fn one(diagnostics: &Diagnostics) -> Self {
        let mut report = Self::default();
        report.files[0] = 1;
        for fault in diagnostics.list() {
            let key = (fault.severity, kind(&fault.message));
            let entry = report
                .kinds
                .entry(key)
                .or_insert_with(|| (0, 1, fault.to_string()));
            entry.0 += fault.count as usize;
        }
        for (place, severity) in [(1, Severity::Error), (2, Severity::Warning)] {
            report.files[place] = usize::from(report.kinds.keys().any(|(known, _)| *known == severity));
        }
        report
    }

    fn merge(mut self, other: Self) -> Self {
        for (sum, more) in self.files.iter_mut().zip(other.files) {
            *sum += more;
        }
        for (key, (count, files, example)) in other.kinds {
            let entry = self.kinds.entry(key).or_insert((0, 0, example));
            entry.0 += count;
            entry.1 += files;
        }
        self
    }

    /// How many faults of the severity there are.
    pub fn count(&self, severity: Severity) -> usize {
        self.kinds
            .iter()
            .filter(|((known, _), _)| *known == severity)
            .map(|(_, (count, ..))| count)
            .sum()
    }

    /// Prints the numbers, and the kinds from the most common on.
    pub fn print(&self, title: &str) {
        let [files, bad, warned] = self.files;
        println!(
            "{title}: {files} files; {} errors in {bad} files, {} warnings in {warned} files, {} notes",
            self.count(Severity::Error),
            self.count(Severity::Warning),
            self.count(Severity::Info)
        );
        let mut kinds: Vec<_> = self.kinds.iter().collect();
        kinds.sort_by_key(|((severity, _), (count, ..))| {
            (std::cmp::Reverse(*severity), std::cmp::Reverse(*count))
        });
        for ((severity, kind), (count, files, example)) in kinds {
            println!("{severity} {count:6} in {files:4}  {kind}\n{:22}{example}", "");
        }
    }
}

/// The message without its numbers and its quoted words.
fn kind(message: &str) -> String {
    // to look into the faults one by one
    if std::env::var_os("RSZ_EVERY_FAULT").is_some() {
        return message.to_owned();
    }
    let mut kind = String::new();
    let mut quoted = false;
    let mut value = false;
    for letter in message.chars() {
        if value && !matches!(letter, ' ' | ':') {
            continue;
        }
        value = false;
        match letter {
            '`' | '"' => {
                quoted = !quoted;
                if quoted {
                    kind.push_str("`*`");
                }
            }
            _ if quoted => {}
            '=' => {
                kind.push_str("=*");
                value = true;
            }
            '0'..='9' => {
                if !kind.ends_with('N') {
                    kind.push('N');
                }
            }
            _ => kind.push(letter),
        }
    }
    kind
}
