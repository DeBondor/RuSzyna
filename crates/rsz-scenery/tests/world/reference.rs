// SPDX-License-Identifier: MPL-2.0
//! This crate against the code of MaSzyna itself: each reads what the other wrote. `RSZ_SCENERY_REFERENCE` names the program
//! `tests/cpp/build.sh` builds; the files go to the folder `work` beside it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use rsz_core::Rng;
use rsz_scenery::world::{Header, Kind, Package, Region, StoredFiles, Template, When};
use rsz_scenery::{Options, ScenarioIndex};
use rsz_text::{Diagnostics, Files, RandomSource};

use crate::folder::{Folder, assert_same, said, sources, yard};
use crate::writer::{self, Fields, Piece, Use};
use crate::{FIRST, first_package, put_package, put_templates};

pub struct Reference {
    program: PathBuf,
    pub work: PathBuf,
}

impl Reference {
    pub fn new(test: &str) -> Option<Self> {
        let program = PathBuf::from(std::env::var_os("RSZ_SCENERY_REFERENCE")?);
        let work = program.with_file_name("work").join(test);
        if work.exists() {
            std::fs::remove_dir_all(&work).unwrap();
        }
        std::fs::create_dir_all(&work).unwrap();
        Some(Self { program, work })
    }

    fn put(&self, folder: &Folder) {
        for (path, bytes) in &folder.files {
            let path = self.work.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
    }

    /// What is in the folder now. The clock says the same to all files, so their content is compared.
    fn take(&self) -> Folder {
        let mut folder = Folder {
            time: 1,
            ..Folder::default()
        };
        let mut left = vec![self.work.clone()];
        while let Some(inside) = left.pop() {
            for entry in std::fs::read_dir(inside).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    left.push(path);
                } else {
                    let name = path.strip_prefix(&self.work).unwrap().to_str().unwrap();
                    folder.put(&name.replace('\\', "/"), std::fs::read(&path).unwrap());
                }
            }
        }
        folder
    }

    fn remove(&self, folder: &Folder, keep: impl Fn(&str) -> bool) {
        for path in folder.files.keys().filter(|path| !keep(path)) {
            std::fs::remove_file(self.work.join(path)).unwrap();
        }
    }

    pub fn run(&self, words: &[&str]) -> Vec<u8> {
        let output = Command::new(&self.program)
            .args(words)
            .current_dir(&self.work)
            .output()
            .unwrap();
        let faults = String::from_utf8_lossy(&output.stderr);
        let status = output.status;
        assert!(status.success(), "{words:?}: {status} {faults}");
        // a file which is missing in a real scenery is only a remark, for both
        let missing = [
            "error: Failed to open file ",
            "error: Bad include: can't open file ",
        ];
        let faulty = |line: &&str| {
            line.contains("error: ") && !missing.iter().any(|missing| line.starts_with(missing))
        };
        assert!(!faults.lines().any(|line| faulty(&line)), "{words:?}: {faults}");
        output.stdout
    }

    /// The packages it reads, and the statements it finds.
    fn read(&self, scenario: &str) -> (BTreeSet<String>, Vec<String>) {
        let lines = String::from_utf8_lossy(&self.run(&["read", scenario])).into_owned();
        let (packages, statements): (Vec<&str>, _) =
            lines.lines().partition(|line| line.starts_with("package "));
        let packages = packages.iter().map(|line| line["package ".len()..].to_owned());
        (
            packages.collect(),
            statements.into_iter().map(str::to_owned).collect(),
        )
    }
}

fn used(scenery: &rsz_scenery::Scenery) -> BTreeSet<String> {
    let files = sources(scenery).into_iter();
    let folders = files.filter_map(|file| file.strip_suffix("/package.eu07").map(str::to_owned));
    folders.collect()
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_SCENERY_REFERENCE"]
fn packages_of_maszyna_are_read() {
    for form in ["text", "binary"] {
        let Some(reference) = Reference::new(form) else {
            return;
        };
        let whole = yard();
        let plain = whole.read("yard.scn");
        reference.put(&whole);
        let (none, statements) = reference.read("yard.scn");
        assert!(none.is_empty());
        let written = String::from_utf8(reference.run(&["pack", "yard.scn", form])).unwrap();
        let folders: Vec<&str> = written
            .lines()
            .filter_map(|line| line.strip_prefix("package "))
            .collect();
        assert_eq!(folders.len(), 4, "{written}");
        let folder = reference.take();
        let expected: BTreeSet<String> = folders.iter().map(|folder| folder.to_string()).collect();
        // their text, byte for byte
        std::fs::write(reference.work.join("list"), folders.join("\n") + "\n").unwrap();
        let texts = reference.run(&["texts", "list"]);
        let mut ours = Vec::new();
        for name in &folders {
            let package = Package::read(&folder, name).unwrap();
            assert_eq!(package.header.is_binary(), form == "binary");
            let text = package.text();
            ours.extend(format!("{name} {}\n", text.len()).as_bytes());
            ours.extend(text);
        }
        assert_eq!(String::from_utf8_lossy(&texts), String::from_utf8_lossy(&ours));
        // with the files there, with those of the maps gone, and with nothing but what is kept
        let maps = |path: &str| !path.starts_with("scenery/map/") || path.ends_with("consists.scm");
        let kept = |path: &str| path.starts_with("scenery/source/");
        let mut count = 0;
        for (step, keep) in [None, Some(&maps as &dyn Fn(&str) -> bool), Some(&kept)]
            .into_iter()
            .enumerate()
        {
            let mut here = folder.clone();
            if let Some(keep) = keep {
                let left = reference.take();
                reference.remove(&left, |path| keep(path) || path == "list");
                here.files.retain(|path, _| keep(path));
            }
            let (packages, theirs) = reference.read("yard.scn");
            assert_eq!(theirs, statements);
            for when in [When::Current, When::Gone] {
                let (packaged, said) = here.read_with("yard.scn", when, &Options::default());
                assert_same(&packaged, &plain);
                if step == 0 && when == When::Gone {
                    assert!(used(&packaged).is_empty());
                    continue;
                }
                if when == When::Current || step == 2 {
                    assert_eq!((said, used(&packaged)), (Vec::new(), packages.clone()));
                    assert_eq!(packages.len(), expected.len());
                    count += packages.len();
                }
            }
        }
        let files = StoredFiles::new(&folder);
        assert_eq!(
            files.open("scenery/yard.scn").unwrap().as_slice(),
            whole.get("scenery/yard.scn")
        );
        println!(
            "{form}: {} packages of MaSzyna's code read {count} times",
            folders.len()
        );
    }
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_SCENERY_REFERENCE"]
fn index_of_maszyna_is_the_one_made_here() {
    let Some(reference) = Reference::new("index") else {
        return;
    };
    let whole = yard();
    reference.put(&whole);
    reference.run(&["pack", "yard.scn", "binary"]);
    let folder = reference.take();
    let read = ScenarioIndex::read(&folder, "yard.scn").unwrap().unwrap();
    let diagnostics = Diagnostics::default();
    let mut made = ScenarioIndex::make(&whole, "yard.scn", &diagnostics).unwrap();
    assert_eq!(said(&diagnostics), [""; 0]);
    assert!(read.held.contains(&"map/a.scm".to_owned()) && read.stored.is_some());
    (made.held, made.stored) = (read.held.clone(), read.stored.clone());
    // the original takes the line where the word after the last one could be
    assert_eq!(made.trainsets[0].trainset.lines, (1, 3));
    made.trainsets[0].trainset.lines.1 += 1;
    made.trainsets[0].trainset.vehicles[0].at.1 = 1;
    assert_eq!(read, made);
    assert_eq!(read.trainsets.len(), 1);
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_SCENERY_REFERENCE"]
fn packages_written_here_are_read_by_maszyna() {
    for version in 3..=6 {
        let Some(reference) = Reference::new(&format!("ours-{version}")) else {
            return;
        };
        let mut folder = yard();
        reference.put(&folder);
        let (_, statements) = reference.read("yard.scn");
        put_package(&first_package(&folder), &mut folder, FIRST, version);
        put_templates(&mut folder);
        reference.put(&folder);
        let (packages, theirs) = reference.read("yard.scn");
        assert_eq!(theirs, statements);
        assert_eq!(packages, BTreeSet::from([FIRST.to_owned()]));
        if version == 6 {
            // the templates from their definitions
            let gone = |path: &str| {
                ["a.scm", "b.scm", "e.scm", "pole.inc", "lamp.inc"]
                    .iter()
                    .any(|name| path.ends_with(name))
            };
            reference.remove(&folder, |path| !gone(path));
            let (packages, theirs) = reference.read("yard.scn");
            assert_eq!((packages.len(), theirs), (1, statements));
        }
    }
}

/// The same hash as in `world.cpp`.
struct Dump(u64);

impl Dump {
    fn byte(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        bytes
            .iter()
            .filter(|byte| byte.is_ascii() && **byte != b'?')
            .for_each(|byte| self.byte(*byte));
        self.byte(0xFF);
    }

    fn put(&mut self, value: impl ToString) {
        self.bytes(value.to_string().as_bytes());
    }

    fn hash(self) -> String {
        format!("{:016x}", self.0)
    }
}

/// What we make of the file, or why it can't be read.
fn judge(kind: &str, bytes: &[u8]) -> Result<String, String> {
    let mut dump = Dump(0xCBF2_9CE4_8422_2325);
    match kind {
        "package" => {
            let header = Header::parse(bytes).map_err(|fault| fault.to_string())?;
            dump.put(header.version);
            dump.put(header.runs);
            dump.put(header.source);
            dump.bytes(&header.stands_for);
            header
                .rotation
                .iter()
                .for_each(|number| dump.put(number.to_bits()));
            dump.put(u8::from(header.origin.is_some()));
            let origin = header.origin.unwrap_or_default();
            origin.iter().for_each(|number| dump.put(number.to_bits()));
            dump.put(u8::from(header.scale.is_some()));
            let scale = header.scale.unwrap_or_default();
            scale.iter().for_each(|number| dump.put(number.to_bits()));
            let regions = header
                .regions
                .iter()
                .map(|region| region.path(header.is_binary()))
                .collect();
            for names in [&header.files, &header.layers, &regions] {
                dump.put(names.len());
                names.iter().for_each(|name| dump.put(name));
            }
            for stamp in &header.stamps {
                [stamp.size, stamp.time, stamp.content]
                    .iter()
                    .for_each(|number| dump.put(number));
            }
        }
        "region" => {
            // a region alone is read as the only one of a package
            let mut folder = Folder::default();
            let binary = Kind::of(bytes).is_some() || bytes.starts_with(b"EU07");
            let region = region_of(bytes);
            let header = Header {
                version: if binary { 6 } else { 4 },
                regions: vec![region],
                ..Header::default()
            };
            let head = match binary {
                true => writer::package_fields(&header).pack(b"ESPK", 6),
                false => writer::package_lines(&header).into_bytes(),
            };
            folder.put("p/package.eu07", head);
            folder.put("p/stands_for.scm", b"");
            folder.put(&format!("p/{}", region.path(binary)), bytes);
            let package = Package::read(&folder, "p").map_err(|fault| fault.to_string())?;
            for (number, run) in package.runs.iter().enumerate() {
                dump.put(number);
                dump.put(&run.layer);
                dump.bytes(&run.text);
            }
        }
        "stored" => {
            let mut folder = Folder::default();
            folder.put("scenery/source/files/a.eu07", bytes);
            dump.bytes(
                StoredFiles::new(&folder)
                    .open("scenery/a")
                    .map_err(|fault| fault.to_string())?
                    .as_slice(),
            );
        }
        "index" => {
            let index = ScenarioIndex::parse(bytes).map_err(|fault| fault.to_string())?;
            dump.put(index.marks.len());
            dump.put(index.statements.len());
            for set in &index.trainsets {
                let trainset = &set.trainset;
                dump.put(&set.file);
                dump.put(&trainset.name);
                dump.put(trainset.offset.to_bits());
                dump.put(trainset.velocity.to_bits());
                dump.put(u8::from(trainset.reversed));
                dump.put(trainset.lines.1);
                dump.put(trainset.vehicles.len());
                for vehicle in &trainset.vehicles {
                    dump.put(vehicle.node.name.as_deref().unwrap_or_default());
                }
            }
            index.held.iter().for_each(|held| dump.put(held));
            index.texts.iter().for_each(|text| dump.bytes(&text.bytes));
            dump.put(index.stored.map_or(-1, |stored| stored.len() as i64));
        }
        number => {
            let template = Template::parse(bytes, u64::from_str_radix(number, 16).unwrap())
                .map_err(|fault| fault.to_string())?;
            dump.put(template.parameters);
            dump.bytes(&template.text);
            for (offset, number) in &template.places {
                dump.put(offset);
                dump.put(number);
            }
            for statement in &template.statements {
                dump.put(match statement.kind {
                    rsz_scenery::world::StatementKind::Geometry => 0,
                    rsz_scenery::world::StatementKind::Logic => 1,
                    rsz_scenery::world::StatementKind::Transformation => 2,
                    rsz_scenery::world::StatementKind::Include => 3,
                });
                dump.put(&statement.keyword);
                dump.put(&statement.name);
            }
            for (file, definition) in &template.nested {
                dump.put(file);
                dump.put(definition);
            }
            dump.put(u8::from(template.leaves_rotation));
        }
    }
    Ok(dump.hash())
}

/// The region a binary file says it is of.
fn region_of(bytes: &[u8]) -> Region {
    let fields = unpacked(bytes).unwrap_or_default();
    Region {
        surroundings: fields.first().is_some_and(|byte| *byte != 0),
        number: fields
            .get(1..9)
            .map_or(3, |number| u64::from_le_bytes(number.try_into().unwrap())),
    }
}

fn unpacked(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut packed = bytes.get(24..)?;
    let mut fields = Vec::new();
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(&mut packed).ok()?;
    std::io::copy(&mut decoder, &mut fields).ok()?;
    Some(fields)
}

/// Whole files of every kind, runs in the order of their numbers from 0, as the reading of one region alone needs them.
fn examples() -> Vec<(String, Vec<u8>)> {
    let folder = yard();
    let mut package = first_package(&folder);
    package.header.origin = Some([1.5, -0.0, 1e-7]);
    package.header.scale = Some([2.0, 1.0, 0.1]);
    let mut examples = Vec::new();
    for version in 3..=6 {
        examples.push(("package".to_owned(), package.write(version)[0].1.clone()));
        for run in &mut package.runs {
            run.region = crate::region(3);
        }
        examples.push(("region".to_owned(), package.write(version).pop().unwrap().1));
        package = first_package(&folder);
    }
    package.runs[0].pieces = vec![Piece::Use(Use {
        definition: 5,
        file: "a",
        parameters: Vec::new(),
        marks: "",
        separators: vec![" ; ", "\n"],
    })];
    package.runs.truncate(1);
    examples.push(("region".to_owned(), package.write(6).pop().unwrap().1));
    examples.push((
        "stored".to_owned(),
        writer::stored_file("a", folder.get("scenery/map/b.scm")),
    ));
    let pole = crate::pole(&folder);
    examples.push((format!("{:x}", pole.number()), writer::template(&pole)));
    examples.push(("index".to_owned(), crate::index::index().into_bytes()));
    examples
}

fn damage(rng: &mut Rng, bytes: &mut Vec<u8>) {
    for _ in 0..=rng.below(2) {
        let at = rng.below(bytes.len());
        match rng.below(6) {
            0 => bytes.truncate(at),
            1 => bytes[at] = rng.below(256) as u8,
            2 => bytes[at] ^= 1 << rng.below(8),
            3 => bytes.insert(at, b"\t\n 0/-"[rng.below(6)]),
            4 => {
                bytes.remove(at);
            }
            _ => {
                let to = (at + 40).min(bytes.len());
                let part = bytes[at..to].to_vec();
                bytes.splice(at..at, part);
            }
        }
        if bytes.is_empty() {
            return;
        }
    }
}

#[test]
#[ignore = "needs the program tests/cpp builds, in RSZ_SCENERY_REFERENCE"]
fn damaged_files_are_judged_as_maszyna_judges_them() {
    let Some(reference) = Reference::new("judge") else {
        return;
    };
    let examples = examples();
    let whole: Vec<String> = examples
        .iter()
        .filter_map(|(kind, bytes)| judge(kind, bytes).ok())
        .collect();
    assert_eq!(whole.len(), examples.len());
    let mut rng = Rng::named(7, "damage");
    let mut files = Vec::new();
    let mut list = String::new();
    for number in 0..6000 {
        let (kind, bytes) = &examples[number % examples.len()];
        let mut bytes = bytes.clone();
        if number >= examples.len() {
            match unpacked(&bytes) {
                // half of them are damaged before they are packed, or nearly none gets past the checksum
                Some(mut fields) if rng.below(2) == 0 => {
                    let packed_kind = bytes[4..8].try_into().unwrap();
                    let version = u32::from(bytes[8]);
                    damage(&mut rng, &mut fields);
                    bytes = Fields(fields).pack(packed_kind, version);
                }
                _ => damage(&mut rng, &mut bytes),
            }
        }
        let name = format!("{number}");
        std::fs::write(reference.work.join(Path::new(&name)), &bytes).unwrap();
        list += &format!("{kind} {name}\n");
        files.push((kind.clone(), bytes));
    }
    std::fs::write(reference.work.join("list"), list).unwrap();
    let theirs = String::from_utf8_lossy(&reference.run(&["judge", "list"])).into_owned();
    let theirs: Vec<&str> = theirs.lines().collect();
    assert_eq!(theirs.len(), files.len());
    let (mut readable, mut differences) = (0, 0);
    for (number, ((kind, bytes), theirs)) in files.iter().zip(&theirs).enumerate() {
        let ours = judge(kind, bytes);
        // a later key which begins like these would be one of them to the original
        let is_later = |line: &[u8]| {
            let key = line.split(|byte| *byte == b'\t').next().unwrap_or_default();
            key.starts_with(b"stored") && key != b"stored" && key != b"storedfiles"
        };
        let same = match &ours {
            Ok(_) if kind == "index" && bytes.split(|byte| *byte == b'\n').any(is_later) => true,
            // we don't mind bits of a frame which mean nothing while its content is whole
            Ok(ours) => {
                ours == *theirs || (theirs.ends_with("packed fields are broken") && whole.contains(ours))
            }
            // the original finds out when it opens the file of that name, wherever that is
            Err(fault) => theirs.starts_with('-') || fault.starts_with("no region is named"),
        };
        readable += usize::from(ours.is_ok());
        if !same {
            differences += 1;
            println!("{number} {kind}: {ours:?}, MaSzyna: {theirs}");
        }
    }
    let thrown = theirs.iter().filter(|theirs| theirs.contains("thrown")).count();
    println!("{thrown} files would end the original");
    println!(
        "{} files, {readable} of them still readable, {differences} judged differently",
        files.len()
    );
    assert_eq!(differences, 0);
}
