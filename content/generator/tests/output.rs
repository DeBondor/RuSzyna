// SPDX-License-Identifier: MPL-2.0
//! The output as a whole: always the same, small, and the same as what lies in `content/testowo`.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::FILES;

#[test]
fn two_runs_give_the_same() {
    let again = content_generator::generate().unwrap();
    assert!(*FILES == again);
}

#[test]
fn it_is_small() {
    let size: usize = FILES.values().map(Vec::len).sum();
    assert!(size < 5_000_000, "{size} bytes");
}

#[test]
fn paths_are_plain() {
    // games on every system have to find the files, whatever the case
    for path in FILES.keys() {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "/._".contains(c);
        assert!(path.chars().all(plain), "{path}");
    }
}

/// The pixels of a picture.
fn pixels(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut out = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut out).unwrap();
    out.truncate(info.buffer_size());
    (info.width, info.height, out)
}

fn list(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            list(&path, out)
        } else {
            out.push(path)
        }
    }
}

/// Fails after a change of the generator until it has been run again.
#[test]
fn the_folder_testowo_is_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../testowo");
    let mut found = Vec::new();
    list(&root, &mut found);
    let relative = |p: &PathBuf| {
        p.strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/")
    };
    let found: BTreeSet<String> = found.iter().map(relative).collect();
    let wanted: BTreeSet<String> = FILES.keys().cloned().collect();
    assert_eq!(
        found, wanted,
        "run `cargo run` in content/generator, and delete what is left over"
    );
    for (path, bytes) in FILES.iter() {
        let there = std::fs::read(root.join(path)).unwrap();
        // another version of the compressor may pack the same pixels in another way, and git may change the ends of lines
        let same = if path.ends_with(".png") {
            pixels(&there) == pixels(bytes)
        } else if path.ends_with(".ng3d") {
            there == *bytes
        } else {
            there.iter().filter(|b| **b != b'\r').eq(bytes.iter())
        };
        assert!(
            same,
            "{path} is not what the generator writes: run `cargo run` in content/generator"
        );
    }
}
