// SPDX-License-Identifier: MPL-2.0
//! Reads small sceneries written for these tests.

mod cache;
mod events;
mod garbage;
mod ground;
mod header;
mod nodes;
mod reading;
mod shapes;
mod tracks;
mod traction;
mod vehicles;

use rsz_scenery::{Entry, Item, Options, Scenery};
use rsz_text::{Diagnostics, MemoryFiles, Severity};

/// Reads `scenery/test.scn` of the files, with the faults as text.
fn read_files(files: &[(&str, &str)], options: &Options) -> (Scenery, Vec<String>) {
    let mut memory = MemoryFiles::default();
    for (path, text) in files {
        memory.insert(&format!("scenery/{path}"), text);
    }
    let diagnostics = Diagnostics::default();
    let scenery = Scenery::read(&memory, "test.scn", options, &diagnostics).expect("test.scn is there");
    let faults = diagnostics
        .list()
        .into_iter()
        .filter(|fault| fault.severity >= Severity::Warning)
        .map(|fault| fault.to_string())
        .collect();
    (scenery, faults)
}

fn read_text(text: &str) -> (Scenery, Vec<String>) {
    read_files(&[("test.scn", text)], &Options::default())
}

/// The entries of a text which has to be without fault, but for the `FirstInit` at the end.
fn entries(text: &str) -> Vec<Entry> {
    let (mut scenery, faults) = read_text(text);
    assert_eq!(faults, Vec::<String>::new(), "{text}");
    assert_eq!(
        scenery.entries.pop().map(|entry| entry.item),
        Some(Item::FirstInit)
    );
    scenery.entries
}

/// The only entry of a text without fault.
fn item(text: &str) -> Item {
    let mut entries = entries(text);
    assert_eq!(entries.len(), 1, "{text}");
    entries.remove(0).item
}

/// The only entry of a text, and its faults.
fn faulty(text: &str) -> (Item, Vec<String>) {
    let (mut scenery, faults) = read_text(text);
    assert!(!faults.is_empty(), "{text}");
    (scenery.entries.remove(0).item, faults)
}

/// Whether one of the faults has the words.
fn says(faults: &[String], words: &str) -> bool {
    faults.iter().any(|fault| fault.contains(words))
}
