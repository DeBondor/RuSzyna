// SPDX-License-Identifier: MPL-2.0
//! Real sceneries, packed by the code of MaSzyna and read here with their files gone. The files are copied to the folder
//! `work` beside the program first, as nothing may be written in the installation. `RSZ_SCENERY` names other sceneries.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use rsz_scenery::world::{Packages, StoredFiles, When};
use rsz_scenery::{Options, ScenarioIndex, Scenery};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vfs::{Layer, LayerSource, Vfs};

use crate::folder::{Folder, assert_same, said};
use crate::reference::Reference;
use crate::{plain_package, put_package};

fn open_folder(folder: &Path) -> Vfs {
    let layer = Layer::scan(LayerSource::installation(folder)).expect("the folder can be read");
    Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts")
}

/// Copies what is opened.
struct Copying<'a> {
    files: &'a Vfs,
    to: PathBuf,
    copied: RefCell<BTreeSet<String>>,
}

impl Files for Copying<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let bytes = Files::open(self.files, path)?;
        if self.copied.borrow_mut().insert(path.to_lowercase()) {
            let to = self.to.join(path);
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::fs::write(to, bytes.as_slice())?;
        }
        Ok(bytes)
    }
}

#[test]
#[ignore = "needs a MaSzyna installation, and the program tests/cpp builds in RSZ_SCENERY_REFERENCE"]
fn real_sceneries_are_the_same_from_packages() {
    let Some(installation) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let names = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "zwierzyniec_sm42.scn".to_owned());
    let game = open_folder(Path::new(&installation));
    for name in names.split(',') {
        let Some(reference) = Reference::new(&format!("real-{name}")) else {
            return;
        };
        let copying = Copying {
            files: &game,
            to: reference.work.clone(),
            copied: RefCell::default(),
        };
        let diagnostics = Diagnostics::default();
        let options = Options::default();
        let plain = Scenery::read(&copying, name, &options, &diagnostics).unwrap();
        let faults = said(&diagnostics);
        let copied = copying.copied.into_inner();
        // once more without the copying, to compare the time
        let start = Instant::now();
        Scenery::read(&game, name, &options, &Diagnostics::default()).unwrap();
        println!("{name}: read from the files in {:.2?}", start.elapsed());
        for form in ["text", "binary"] {
            let written = String::from_utf8_lossy(&reference.run(&["pack", name, form])).into_owned();
            let packages: Vec<&str> = written
                .lines()
                .filter(|line| line.starts_with("package "))
                .collect();
            println!(
                "{name}, {form}: {} files, {} packages",
                copied.len(),
                packages.len()
            );
            let skipped = written.lines().filter(|line| line.starts_with("skipped "));
            skipped.for_each(|line| println!("    {line}"));
            let folder = open_folder(&reference.work);
            read_again(&folder, name, &plain, &faults, !packages.is_empty());
        }
        // nothing but what is kept: the last packages are of the binary form
        for path in &copied {
            std::fs::remove_file(reference.work.join(path)).unwrap();
        }
        let folder = open_folder(&reference.work);
        assert_eq!(
            rsz_scenery::world::stored_scenarios(&folder),
            [name.to_lowercase()]
        );
        read_again(&folder, name, &plain, &faults, true);
        let index = ScenarioIndex::read(&folder, name).unwrap().unwrap();
        let mut made = ScenarioIndex::make(&game, name, &Diagnostics::default()).unwrap();
        assert_eq!(index.trainsets.len(), made.trainsets.len());
        for (index, made) in index.trainsets.iter().zip(&mut made.trainsets) {
            let (index, made) = (&index.trainset, &mut made.trainset);
            assert_eq!(
                (&index.name, &index.track, index.offset),
                (&made.name, &made.track, made.offset)
            );
            assert_eq!(index.vehicles.len(), made.vehicles.len(), "{}", made.name);
            for (index, made) in index.vehicles.iter().zip(&mut made.vehicles) {
                made.at = index.at.clone();
                // the index doesn't have these
                made.node.range_max = index.node.range_max;
                made.destination = None;
                assert_eq!(index, made);
            }
        }
        println!("    {} trainsets in the index", index.trainsets.len());
    }
}

fn read_again(folder: &Vfs, name: &str, plain: &Scenery, faults: &[String], packages_expected: bool) {
    let start = Instant::now();
    let diagnostics = Diagnostics::default();
    let packages = Packages {
        listing: folder,
        when: When::Current,
    };
    let packaged =
        Scenery::read_packaged(folder, name, &Options::default(), &packages, &diagnostics).unwrap();
    let time = start.elapsed();
    let from: BTreeSet<&str> = packaged.entries.iter().map(|entry| &*entry.at.file).collect();
    let used = from.iter().filter(|file| file.ends_with("/package.eu07")).count();
    println!(
        "    {} entries, {} chunks in {time:.2?}, {used} packages used",
        packaged.entries.len(),
        packaged.triangles.len()
    );
    let said = said(&diagnostics);
    // The same fault has another place in a package. Of words which follow a broken statement only the first is told of, and
    // MaSzyna writes a `rotate` between the statements it packs, so that there can be a few more here.
    let message = |said: &String| said.rsplit(": ").next().unwrap_or_default().to_owned();
    let known: Vec<String> = faults.iter().map(message).collect();
    let more = said.iter().filter(|said| !known.contains(&message(said)));
    more.take(10)
        .for_each(|said| println!("    only from packages: {said}"));
    let again: Vec<String> = said.iter().map(message).collect();
    let less = faults.iter().filter(|said| !again.contains(&message(said)));
    less.take(10)
        .for_each(|said| println!("    only from files: {said}"));
    println!(
        "    {} remarks and faults, {} from the files",
        said.len(),
        faults.len()
    );
    assert_eq!(used > 0, packages_expected);
    assert_same(&packaged, plain);
    assert!(StoredFiles::new(folder).open(&format!("scenery/{name}")).is_ok());
}

/// How many triangles there are, and a sum over what they are which doesn't mind their order.
fn sum_of(scenery: &Scenery) -> (usize, u64) {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut found = (0, 0_u64);
    for chunk in &scenery.triangles {
        let look = format!("{:?} {:?}", chunk.surface, chunk.origin);
        for corners in chunk.vertices.chunks(3) {
            let mut hasher = DefaultHasher::new();
            look.hash(&mut hasher);
            for corner in corners {
                let numbers = corner.position.iter().chain(&corner.normal).chain(&corner.uv);
                numbers.for_each(|number| number.to_bits().hash(&mut hasher));
            }
            found = (found.0 + 1, found.1.wrapping_add(hasher.finish()));
        }
    }
    found
}

/// The start of a real file of terrain in a package written here, `RSZ_TERRAIN_MB` of it.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn real_terrain_of_a_package_is_read_by_many_threads() {
    let Some(installation) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let name = std::env::var("RSZ_TERRAIN").unwrap_or_else(|_| "lk197/lk197_zboze.scm".to_owned());
    let size = std::env::var("RSZ_TERRAIN_MB")
        .ok()
        .and_then(|size| size.parse::<usize>().ok())
        .unwrap_or(40);
    let game = open_folder(Path::new(&installation));
    let bytes = Files::open(&game, &format!("scenery/{name}")).unwrap();
    let text = &bytes.as_slice()[..bytes.len().min(size << 20)];
    // a run begins every 50 lines which end a node, as if they were of different regions
    let mut map = b"node 200 0 m model 1 2 3 0 a.t3d none endmodel\n".to_vec();
    let mut nodes = 0;
    let mut whole = 0;
    for line in text.split_inclusive(|byte| *byte == b'\n') {
        if nodes % 50 == 0 && line.starts_with(b"node ") {
            map.extend(b"rotate 0 0 0\n");
        }
        map.extend(line);
        if line.trim_ascii_end().ends_with(b"endtri") {
            nodes += 1;
            whole = map.len();
        }
    }
    map.truncate(whole);
    let mut folder = Folder::default();
    folder.put("scenery/big.scn", "include big/map.scm end\n");
    folder.put("scenery/big/map.scm", &map);
    let package = plain_package(&folder, "big/map.scm");
    put_package(&package, &mut folder, "scenery/source/big/map.0123abcd.eu07", 6);
    let read = |parallel: bool| {
        let options = Options {
            parallel,
            ..Options::default()
        };
        let start = Instant::now();
        let (scenery, said) = folder.read_with("big.scn", When::Current, &options);
        let time = start.elapsed();
        let threads = if parallel { "many threads" } else { "one thread" };
        println!(
            "{name}: {} MB, {nodes} nodes, {threads}: {time:.2?}, {} remarks",
            map.len() >> 20,
            said.len()
        );
        (sum_of(&scenery), said.len())
    };
    let alone = read(false);
    assert!(alone.0.0 > 0);
    assert_eq!(read(true), alone);
}
