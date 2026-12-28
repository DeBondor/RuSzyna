// SPDX-License-Identifier: MPL-2.0
//! The reader on a real installation. Run it in release mode:
//! `cargo test --release -p rsz-text --test installation -- --ignored --nocapture --test-threads 1`

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rsz_text::{Diagnostics, FileBytes, Files, IncludeAction, Reader, Severity};

const EXTENSIONS: [&str; 9] = ["scn", "scm", "inc", "ctr", "fiz", "mmd", "mat", "t3d", "txt"];
/// Above this a file is terrain, which has a test of its own.
const LARGE: u64 = 20_000_000;

fn installation() -> Option<PathBuf> {
    std::env::var_os("RSZ_MASZYNA_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
}

fn text_files(root: &Path) -> Vec<(PathBuf, u64)> {
    let mut files: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter(|entry| {
            let extension = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
        .filter_map(|entry| Some((entry.path().to_owned(), entry.metadata().ok()?.len())))
        .collect();
    files.sort();
    files
}

struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

fn megabytes_per_second(bytes: u64, time: Duration) -> f64 {
    bytes as f64 / 1e6 / time.as_secs_f64()
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn speed() {
    let Some(root) = installation() else { return };
    let files = text_files(&root.join("scenery"));
    let Some((path, _)) = files.iter().max_by_key(|(_, size)| *size) else {
        return;
    };
    let mut content = Vec::new();
    io::Read::read_to_end(
        &mut io::Read::take(std::fs::File::open(path).expect("the file opens"), 200_000_000),
        &mut content,
    )
    .expect("the file reads");
    let size = content.len() as u64;
    let bytes = FileBytes::new(content);
    let diagnostics = Diagnostics::default();
    let one = OneFile(bytes);
    let reader = || {
        Reader::open(&one, "", "terrain", &diagnostics)
            .expect("it is there")
            .keep_includes()
    };

    let measure = |what: &str, run: &mut dyn FnMut() -> u64| {
        // the best of a few runs, for other programs disturb a measurement
        let mut time = Duration::MAX;
        let mut count = 0;
        for _ in 0..5 {
            let start = Instant::now();
            count = run();
            time = time.min(start.elapsed());
        }
        println!(
            "{what}: {:.0} MB/s, {:.1} million tokens, {:.1} ns each",
            megabytes_per_second(size, time),
            count as f64 / 1e6,
            time.as_nanos() as f64 / count.max(1) as f64
        );
        count
    };
    let mut sum = 0.0;
    let tokens = measure("tokens", &mut || {
        let mut reader = reader();
        let mut count = 0;
        while let Some(token) = reader.token() {
            count += u64::from(!token.text.is_empty());
        }
        count
    });
    let numbers = measure("tokens, the numbers read", &mut || {
        let mut reader = reader();
        let mut count = 0;
        while let Some(token) = reader.token() {
            count += 1;
            if token.text.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
                sum += token.text.parse::<f64>().unwrap_or_default();
            }
        }
        count
    });
    let values = measure("peek and read::<f64>", &mut || {
        let mut reader = reader();
        let mut count = 0;
        // a terrain file is numbers with a word or a name now and then
        while let Some(token) = reader.peek() {
            count += 1;
            if token.text.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
                sum += reader.read::<f64>("a vertex").unwrap_or_default();
            } else {
                reader.token();
            }
        }
        count
    });
    measure("skipping", &mut || {
        reader().skip_until("no such token");
        tokens
    });
    assert!(tokens > 1_000_000 && tokens == numbers && tokens == values && sum.is_finite());
}

struct OneFile(FileBytes);

impl Files for OneFile {
    fn open(&self, _path: &str) -> io::Result<FileBytes> {
        Ok(self.0.clone())
    }
}

/// Runs the work on the items with a few threads.
fn in_parallel<T: Sync>(items: &[T], threads: usize, work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    work(item);
                }
            });
        }
    });
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_small_file() {
    let Some(root) = installation() else { return };
    let files = text_files(&root);
    let all = Diagnostics::default();
    let totals = Mutex::new((0_u64, 0_u64, 0_u64));
    let start = Instant::now();
    let small: Vec<_> = files.iter().filter(|(_, size)| *size <= LARGE).collect();
    in_parallel(&small, 4, |(path, _)| {
        let Ok(bytes) = std::fs::read(path) else { return };
        let (size, diagnostics) = (bytes.len() as u64, Diagnostics::default());
        let one = OneFile(FileBytes::new(bytes));
        let name = path.strip_prefix(&root).unwrap_or(path).to_string_lossy();
        let mut reader = Reader::open(&one, "", &name, &diagnostics)
            .expect("it is there")
            .keep_includes();
        let (mut tokens, mut foreign) = (0, 0);
        while let Some(token) = reader.token() {
            tokens += 1;
            foreign += u64::from(!token.text.is_ascii());
        }
        let mut totals = totals.lock().unwrap();
        *totals = (totals.0 + size, totals.1 + tokens, totals.2 + foreign);
        all.merge(&diagnostics);
    });
    let (bytes, tokens, foreign) = *totals.lock().unwrap();
    println!(
        "{} files, {:.0} MB, {tokens} tokens, {foreign} of them not ASCII, {:.1} s, {} faults",
        small.len(),
        bytes as f64 / 1e6,
        start.elapsed().as_secs_f64(),
        all.len()
    );
    for diagnostic in all.list().iter().take(20) {
        println!("  {diagnostic}");
    }
    assert!(tokens > 0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn sceneries_with_their_includes() {
    let Some(root) = installation() else { return };
    let mut sceneries: Vec<_> = std::fs::read_dir(root.join("scenery"))
        .expect("the folder of the sceneries")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.to_ascii_lowercase().ends_with(".scn"))
        .collect();
    sceneries.sort();
    // RSZ_SCENERY names others, with commas between them
    let sceneries: Vec<_> = match std::env::var("RSZ_SCENERY") {
        Ok(names) => names.split(',').map(str::to_owned).collect(),
        Err(_) => {
            let step = (sceneries.len() / 12).max(1);
            sceneries.into_iter().step_by(step).collect()
        }
    };
    let results = Mutex::new(Vec::new());
    let start = Instant::now();
    in_parallel(&sceneries, 4, |name| {
        let (disk, diagnostics) = (Disk(root.clone()), Diagnostics::default());
        let (mut includes, mut tokens, mut deepest, mut skipped) = (0_u64, 0_u64, 0, 0);
        let mut templates = 0;
        // of all files included, those left out too, each as often as it is included
        let (mut volume, mut sizes) = (0_u64, std::collections::HashMap::new());
        let start = Instant::now();
        {
            let reader = Reader::open(&disk, "scenery/", name, &diagnostics).expect("the scenery opens");
            let mut reader = reader.on_include(|include| {
                includes += 1;
                let size = || std::fs::metadata(root.join(include.path)).map_or(0, |data| data.len());
                let size = *sizes.entry(include.path.to_owned()).or_insert_with(size);
                volume += size;
                if !include.name.ends_with(".inc") && (include.is_terrain() || size > LARGE) {
                    skipped += 1;
                    return IncludeAction::Skip;
                }
                IncludeAction::Read
            });
            while reader.token().is_some() {
                tokens += 1;
                deepest = reader.depth().max(deepest);
                if let Some(template) = reader.template() {
                    templates = template.number;
                }
            }
        }
        let errors = diagnostics
            .list()
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        let line = format!(
            "{name}: {tokens} tokens, {includes} includes ({templates} templates, {skipped} left out), \
             {} MB of them, {deepest} deep, {:.1} s, {errors} errors",
            volume >> 20,
            start.elapsed().as_secs_f64()
        );
        let first = diagnostics.list().first().map(ToString::to_string);
        results.lock().unwrap().push((line, first, tokens));
    });
    let mut results = results.into_inner().unwrap();
    results.sort();
    for (line, first, _) in &results {
        println!(
            "{line}{}",
            first
                .as_ref()
                .map_or(String::new(), |first| format!("\n    {first}"))
        );
    }
    println!(
        "{} sceneries in {:.1} s",
        results.len(),
        start.elapsed().as_secs_f64()
    );
    assert!(results.iter().all(|(_, _, tokens)| *tokens > 0));
}

/// Gigabytes of terrain; new files are begun for 45 seconds.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn large_files() {
    let Some(root) = installation() else { return };
    let mut large = text_files(&root);
    large.retain(|(_, size)| *size > LARGE);
    let all = Diagnostics::default();
    let totals = Mutex::new((0, 0_u64, 0_u64));
    let start = Instant::now();
    // few at a time, for each is read into memory whole
    in_parallel(&large, 3, |(path, size)| {
        if start.elapsed() > Duration::from_secs(45) {
            return;
        }
        let Ok(bytes) = std::fs::read(path) else { return };
        let (one, diagnostics) = (OneFile(FileBytes::new(bytes)), Diagnostics::default());
        let name = path.strip_prefix(&root).unwrap_or(path).to_string_lossy();
        let mut reader = Reader::open(&one, "", &name, &diagnostics)
            .expect("it is there")
            .keep_includes();
        let mut tokens = 0;
        while reader.token().is_some() {
            tokens += 1;
        }
        let mut totals = totals.lock().unwrap();
        *totals = (totals.0 + 1, totals.1 + size, totals.2 + tokens);
        all.merge(&diagnostics);
    });
    let (files, bytes, tokens) = *totals.lock().unwrap();
    let time = start.elapsed();
    println!(
        "{files} of {} files, {:.0} MB, {tokens} tokens, {:.1} s, {:.0} MB/s with the reading, {} faults",
        large.len(),
        bytes as f64 / 1e6,
        time.as_secs_f64(),
        megabytes_per_second(bytes, time),
        all.len()
    );
    assert!(large.is_empty() || tokens > 0);
}
