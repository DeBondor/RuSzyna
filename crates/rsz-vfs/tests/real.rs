// SPDX-License-Identifier: MPL-2.0
//! The real installation, read only. Run in release with `--ignored --nocapture` for the numbers.
mod common;

use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use common::scratch;
use rsz_vfs::{CacheUse, Layer, LayerSource, Refresh, UserDir, Vfs, VfsPath, open_cached};

fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    println!("{what}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    result
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_installation_is_indexed() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let source = LayerSource::installation(&root);
    let layer = timed("scan", || Layer::scan(source.clone()).unwrap());
    timed("scan again", || layer.refresh(Refresh::All).unwrap());
    timed("refresh", || layer.refresh(Refresh::Changed).unwrap());
    let one = timed("rayon pool of one", || rayon_of_one(&source));
    assert_eq!(one.file_count(), layer.file_count());

    let dir = scratch();
    let cache = UserDir::open(dir.path(), &[&root]).unwrap();
    timed("scan and keep", || open_cached(source.clone(), &cache).unwrap());
    let (kept, used) = timed("from the cache", || open_cached(source, &cache).unwrap());
    println!(
        "{used:?}, {} folders listed, index of {} bytes",
        kept.folders_listed(),
        cache.list("").unwrap()[0].size
    );
    assert!(!matches!(used, CacheUse::NotWritten(_)));
    assert_eq!(
        (kept.file_count(), kept.folder_count()),
        (layer.file_count(), layer.folder_count())
    );

    println!(
        "{} files in {} folders, {} bytes",
        layer.file_count(),
        layer.folder_count(),
        layer.total_size()
    );
    for issue in layer.issues() {
        println!("left out: {} {:?}", issue.path, issue.kind);
    }
    let layer = Arc::new(layer);
    let vfs = timed("view", || Vfs::new(vec![layer.clone()]).unwrap());
    assert_eq!(vfs.file_count(), layer.file_count());
    assert!(vfs.file_count() > 10_000);
    for folder in ["dynamic", "scenery", "textures", "models", "sounds"] {
        assert!(vfs.is_folder(folder), "{folder}");
    }

    // every file is found by its name in the other case and with the other slash, and leads to a file there is
    let files: Vec<_> = vfs.walk("").unwrap().collect();
    let names: Vec<String> = files
        .iter()
        .map(|file| file.path().to_uppercase().replace('/', "\\"))
        .collect();
    timed("a lookup of every file", || {
        for (file, name) in files.iter().zip(&names) {
            assert_eq!(vfs.file(name).unwrap(), *file);
        }
    });
    timed("a lookup of every texture without its extension", || {
        let extensions = [
            ".mat", ".dds", ".ktx2", ".tga", ".ktx", ".png", ".bmp", ".jpg", ".tex",
        ];
        for file in files.iter().filter(|file| file.path().extension() == Some("dds")) {
            let name = file.path().key().trim_end_matches(".dds").to_owned();
            let name = VfsPath::parse(&name).unwrap();
            assert!(
                vfs.find_in(&["dynamic", "", "textures"], &name, &extensions)
                    .is_some(),
                "{name}"
            );
        }
    });
    timed("a stamp of every file", || {
        files.iter().for_each(|file| drop(file.stamp()))
    });
}

fn rayon_of_one(source: &LayerSource) -> Layer {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    pool.install(|| Layer::scan(source.clone()).unwrap())
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_largest_files_are_streamed() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let vfs = Vfs::new(vec![Arc::new(
        Layer::scan(LayerSource::installation(root)).unwrap(),
    )])
    .unwrap();
    let mut files: Vec<_> = vfs
        .walk("scenery")
        .unwrap()
        .chain(vfs.walk("dynamic").unwrap())
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.indexed_size()));
    println!(
        "the largest: {:?}",
        files
            .iter()
            .take(5)
            .map(|f| (f, f.indexed_size()))
            .collect::<Vec<_>>()
    );
    // one of up to 512 MB, twice, so that the second time tells the speed without the disk
    let file = files.iter().find(|file| file.indexed_size() < 512 << 20).unwrap();
    println!("reading {file:?}");
    for _ in 0..2 {
        let whole = timed("whole", || file.read().unwrap());
        let streamed = timed("streamed", || {
            let mut reader = file.open().unwrap();
            io::copy(&mut reader.by_ref(), &mut io::sink()).unwrap()
        });
        assert_eq!(whole.len() as u64, streamed);
    }
}
