// SPDX-License-Identifier: MPL-2.0
//! Reads the textures of the installed game. Run with
//! `cargo test --release -p rsz-texture --test installation -- --ignored --nocapture`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use rsz_texture::*;

fn files(extensions: &[&str]) -> Vec<PathBuf> {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(walkdir::DirEntry::into_path)
        .filter(|path| {
            let extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default();
            extensions
                .iter()
                .any(|wanted| extension.eq_ignore_ascii_case(wanted))
        })
        .collect();
    files.sort();
    files
}

fn no_limit() -> Options {
    Options {
        max_size: 16384,
        ..Options::default()
    }
}

fn print_counts(counts: BTreeMap<String, u64>) {
    for (what, count) in counts {
        println!("{count:7}  {what}");
    }
}

fn describe_all(extensions: &[&str]) -> (usize, Vec<String>) {
    let files = files(extensions);
    let start = Instant::now();
    let counts = Mutex::new(BTreeMap::new());
    let refused: Vec<String> = files
        .par_iter()
        .filter_map(|path| match describe_file(path, &no_limit()) {
            Ok(info) => {
                let what = format!(
                    "{} {}{}{}{}{}",
                    info.container,
                    info.format,
                    if info.has_alpha { " alpha" } else { "" },
                    if info.shape == Shape::Cube { " cube" } else { "" },
                    if info.levels == 1 { ", one level" } else { "" },
                    if info.is_block_aligned() {
                        ""
                    } else {
                        ", not of whole blocks"
                    },
                );
                *counts.lock().unwrap().entry(what).or_insert(0) += 1;
                None
            }
            Err(error) => Some(error.to_string()),
        })
        .collect();
    println!(
        "{} files described in {:.1?}, {} refused",
        files.len(),
        start.elapsed(),
        refused.len()
    );
    print_counts(counts.into_inner().unwrap());
    refused.iter().for_each(|error| println!("refused: {error}"));
    (files.len(), refused)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_dds_header() {
    let (count, refused) = describe_all(&["dds"]);
    assert!(
        refused.len() * 1000 <= count,
        "{} of {count} refused",
        refused.len()
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_other_header() {
    let (count, refused) = describe_all(&["tga", "png", "bmp", "jpg", "jpeg", "tex"]);
    assert!(
        refused.len() * 1000 <= count,
        "{} of {count} refused",
        refused.len()
    );
}

/// Loads, decodes and makes thumbnails of every `step`th file, and checks them against the description.
fn load_some(extensions: &[&str], step: usize) {
    let files: Vec<PathBuf> = files(extensions).into_iter().step_by(step).collect();
    let start = Instant::now();
    let (read, bytes) = (AtomicU64::new(0), AtomicU64::new(0));
    let counts = Mutex::new(BTreeMap::new());
    // a few at once: decoded textures take a lot of memory, and others work on this computer
    let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build().unwrap();
    let failed: Vec<String> = pool.install(|| {
        files
            .par_iter()
            .filter_map(|path| {
                let options = Options::default();
                let loaded = match load_file(path, &options) {
                    Ok(loaded) => loaded,
                    Err(error) => return Some(error.to_string()),
                };
                assert_eq!(
                    describe_file(path, &options).unwrap(),
                    *loaded.texture.info(),
                    "{}",
                    path.display()
                );
                for warning in &loaded.warnings {
                    println!("{}: {warning}", path.display());
                    let kind = format!("{warning:?}")
                        .split([' ', '('])
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    *counts.lock().unwrap().entry(kind).or_insert(0) += 1;
                }
                read.fetch_add(1, Ordering::Relaxed);
                bytes.fetch_add(loaded.texture.data().len() as u64, Ordering::Relaxed);
                let small = thumbnail_file(path, 128, &options);
                let decoded = loaded.texture.decoded(options.color);
                match (small, decoded) {
                    (Ok(small), Ok(_)) if small.width.max(small.height) <= 128 => None,
                    (small, decoded) => Some(format!(
                        "{}: {:?} {:?}",
                        path.display(),
                        small.err(),
                        decoded.err()
                    )),
                }
            })
            .collect()
    });
    println!(
        "{} of {} files loaded and decoded in {:.1?}, {} MB for the graphics card",
        read.into_inner(),
        files.len(),
        start.elapsed(),
        bytes.into_inner() >> 20
    );
    print_counts(counts.into_inner().unwrap());
    failed.iter().for_each(|error| println!("failed: {error}"));
    assert!(
        failed.len() * 500 <= files.len(),
        "{} of {} failed",
        failed.len(),
        files.len()
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_sample_of_dds_files() {
    load_some(&["dds"], 20);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_sample_of_other_files() {
    load_some(&["png", "jpg", "jpeg"], 10);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_tga_and_bmp_file() {
    load_some(&["tga", "bmp", "tex"], 1);
}
