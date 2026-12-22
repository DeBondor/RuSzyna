// SPDX-License-Identifier: MPL-2.0
//! The sounds of a real installation: every file decoded, every definition of the vehicles read. Run with
//! `RSZ_MASZYNA_DIR` set and `-- --ignored --nocapture`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use rsz_audio::{
    BankOptions, FolderFiles, Reading, Sample, SoundBank, SoundDef, TextTokens, TokenSource, decode,
};

fn root() -> Option<PathBuf> {
    std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)
}

fn files(folder: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            files(&path, extensions, found);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| extensions.contains(&e.to_ascii_lowercase().as_str()))
        {
            found.push(path);
        }
    }
}

/// Runs the work for every item on all the processors.
fn in_parallel<T: Sync>(items: &[T], work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Relaxed)) {
                    work(item);
                }
            });
        }
    });
}

#[derive(Default)]
struct Totals {
    decoded: usize,
    long: usize,
    seconds: f64,
    memory: usize,
    silent: usize,
    refused: BTreeMap<String, String>,
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_sound_is_decoded() {
    let Some(root) = root() else { return };
    let mut sounds = Vec::new();
    for folder in ["sounds", "dynamic", "scenery"] {
        let extensions = ["ogg", "wav", "flac", "mp3", "opus"];
        files(&root.join(folder), &extensions, &mut sounds);
    }
    assert!(!sounds.is_empty(), "no sounds under RSZ_MASZYNA_DIR");
    let totals = Mutex::new(Totals::default());
    let begun = Instant::now();
    in_parallel(&sounds, |path| {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let result = std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| {
            let whole = decode(bytes.clone(), extension, f64::MAX).map_err(|e| e.to_string())?;
            let kept = decode(bytes, extension, 30.0).map_err(|e| e.to_string())?;
            Ok((whole, kept))
        });
        let mut totals = totals.lock().unwrap();
        match result {
            Ok((Sample::Pcm(pcm), kept)) => {
                totals.decoded += 1;
                totals.seconds += pcm.duration();
                totals.memory += kept.bytes();
                totals.long += usize::from(matches!(kept, Sample::Long(_)));
                totals.silent += usize::from(pcm.loudness == 0.0);
            }
            Ok((Sample::Long(_), _)) => unreachable!("nothing is longer than the most"),
            Err(error) => {
                let name = path.strip_prefix(&root).unwrap_or(path);
                totals.refused.insert(name.display().to_string(), error);
            }
        }
    });
    let totals = totals.into_inner().unwrap();
    println!(
        "{} files, {} decoded twice in {:.1} s: {:.1} h of sound, {} MB in memory if all were kept, {} streamed, {} \
         silent",
        sounds.len(),
        totals.decoded,
        begun.elapsed().as_secs_f64(),
        totals.seconds / 3600.0,
        totals.memory >> 20,
        totals.long,
        totals.silent,
    );
    for (path, error) in &totals.refused {
        println!("refused {path}: {error}");
    }
    // a few damaged files are the fault of the content, more of them that of the decoder
    assert!(totals.refused.len() * 100 < sounds.len());
}

/// The keys of the .mmd files followed by a block of a sound, or by one in the old form.
fn read_definitions(path: &Path, warnings: &mut Vec<String>) -> Vec<SoundDef> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let mut tokens = TextTokens::new(name, &text);
    let mut found = Vec::new();
    // only the blocks: which numbers an old one has depends on its key, which the vehicle knows
    while let Some(token) = tokens.next_token(true, "\n\r\t ;") {
        if token != "{" {
            continue;
        }
        let mut block = String::from("{");
        let mut depth = 1;
        while depth > 0 {
            let Some(token) = tokens.next_token(false, "\n\r\t ;") else {
                break;
            };
            depth += i32::from(token == "{") - i32::from(token == "}");
            block.push(' ');
            block.push_str(&token);
        }
        let keys = block.to_ascii_lowercase();
        if keys.contains("sound") && !keys.contains("model:") {
            found.push(SoundDef::parse(name, &block, Reading::default(), warnings));
        }
    }
    found
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_sounds_of_the_vehicles_are_found() {
    let Some(root) = root() else { return };
    let mut vehicles = Vec::new();
    files(&root.join("dynamic"), &["mmd"], &mut vehicles);
    let results = Mutex::new((
        0_usize,
        0_usize,
        Vec::new(),
        HashMap::<(String, String), ()>::new(),
    ));
    in_parallel(&vehicles, |path| {
        let mut warnings = Vec::new();
        let definitions = read_definitions(path, &mut warnings);
        let folder = path
            .parent()
            .and_then(|p| p.strip_prefix(&root).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let mut results = results.lock().unwrap();
        results.0 += definitions.len();
        results.1 += definitions.iter().filter(|d| d.inside.is_some()).count();
        results.2.extend(warnings);
        for name in definitions.iter().flat_map(SoundDef::files) {
            results.3.insert((folder.clone(), name.to_owned()), ());
        }
    });
    let (definitions, inside, warnings, names) = results.into_inner().unwrap();
    // only looked for: with no time for the threads to decode them
    let options = BankOptions {
        memory_limit: 0,
        threads: 1,
        ..BankOptions::default()
    };
    let mut bank = SoundBank::new(FolderFiles::new(&root), options);
    let mut missing: Vec<_> = names
        .keys()
        .filter(|(folder, name)| bank.find_file(name, Some(folder)).is_none())
        .map(|(folder, name)| format!("{folder}: {name}"))
        .collect();
    missing.sort();
    println!(
        "{} vehicle files, {definitions} sounds in blocks ({inside} with an inside variant), {} names of samples, {} \
         missing, {} warnings",
        vehicles.len(),
        names.len(),
        missing.len(),
        warnings.len(),
    );
    for line in missing.iter().take(40).chain(warnings.iter().take(40)) {
        println!("  {line}");
    }
    assert!(definitions > 0);
    assert!(missing.len() * 5 < names.len());
}
