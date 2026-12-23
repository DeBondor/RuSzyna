// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_world_source.cpp
//! Packages in place of the includes of a scenario.

use std::ops::ControlFlow;

use rsz_scenery::world::{Error, Header, Kind, Package as Read, Packages, When};
use rsz_scenery::{Entry, Item, Lines, Options, Scenery, Triangles, Visitor, read_packaged};
use rsz_text::Diagnostics;

use crate::folder::{Folder, assert_same, content, sources, yard};
use crate::writer::{Fields, source_hash};
use crate::{FIRST, FIRST_RUN, first_package, header, plain_package, put_package, put_templates};

const NOTHING: [&str; 0] = [];

fn from_first(scenery: &Scenery) -> bool {
    sources(scenery).contains("scenery/source/map/a.0123abcd.eu07/package.eu07")
}

#[test]
fn packages_of_every_version_give_what_the_files_give() {
    let mut folder = yard();
    let plain = folder.read("yard.scn");
    assert_eq!(plain.triangles.len(), 2);
    assert!(sources(&plain).contains("scenery/map/a.scm"));
    for version in 3..=6 {
        let mut folder = folder.clone();
        put_package(&first_package(&folder), &mut folder, FIRST, version);
        let (packaged, said) = folder.read_packaged("yard.scn");
        assert_eq!(said, NOTHING, "version {version}");
        assert!(from_first(&packaged));
        assert!(!sources(&packaged).contains("scenery/map/a.scm"));
        assert_same(&packaged, &plain);
        // the text a package stands for may have the other line ends
        let scenario = String::from_utf8(folder.get("scenery/yard.scn").to_vec()).unwrap();
        folder.put("scenery/yard.scn", scenario.replace('\n', "\r\n"));
        let (packaged, _) = folder.read_packaged("yard.scn");
        assert!(from_first(&packaged));
        assert_same(&packaged, &plain);
    }
    // without any package it is the usual reading
    let (packaged, said) = folder.read_packaged("yard.scn");
    assert_eq!((packaged, said), (plain, Vec::new()));
    folder.remove("scenery/yard.scn");
    let packages = rsz_scenery::world::Packages {
        listing: &folder,
        when: When::Current,
    };
    let diagnostics = Diagnostics::default();
    let missing = Scenery::read_packaged(&folder, "yard.scn", &Options::default(), &packages, &diagnostics);
    assert!(matches!(missing, Err(rsz_scenery::Error::Open { .. })));
}

#[test]
fn package_with_its_runs_tells_where_they_are_from() {
    let mut folder = yard();
    let package = first_package(&folder);
    let mut texts = Vec::new();
    for version in 3..=6 {
        put_package(&package, &mut folder, FIRST, version);
        let read = Read::read(&folder, FIRST).unwrap();
        assert_eq!(
            (read.header.version, read.header.is_binary()),
            (version, version > 4)
        );
        assert_eq!((read.header.runs, read.runs.len()), (6, 6));
        assert_eq!(read.header.stands_for, FIRST_RUN.as_bytes());
        assert_eq!(
            (&read.header.files, &read.header.stamps),
            (&package.header.files, &package.header.stamps)
        );
        assert_eq!(read.runs[1].region.to_string(), "surroundings/0000000000000099");
        assert_eq!(read.runs[4].layer, "scenery/map/b.scm");
        assert_eq!(read.templates.len(), usize::from(version == 6));
        texts.push(read.text());
    }
    assert!(texts.iter().all(|text| *text == texts[0]));
    let text = String::from_utf8_lossy(&texts[0]).into_owned();
    assert!(text.contains("\ninclude tpl/pole.inc \"Two words\"  3.5 end\n"));
    assert!(text.contains("//$a mark\ninclude tpl/pole.inc Pole_1 12.5 end\n"));
}

/// Reads the yard after the change; its first package mustn't be used. Gives what was said.
fn refused(change: impl Fn(&mut Folder)) -> Vec<String> {
    let mut folder = yard();
    put_package(&first_package(&folder), &mut folder, FIRST, 6);
    change(&mut folder);
    let (packaged, said) = folder.read_packaged("yard.scn");
    assert!(!from_first(&packaged));
    assert_same(&packaged, &folder.read("yard.scn"));
    said
}

fn replace(folder: &mut Folder, path: &str, from: &str, to: &str) {
    let text = String::from_utf8(folder.get(path).to_vec()).unwrap();
    assert!(text.contains(from));
    folder.time += 1;
    folder.put(path, text.replacen(from, to, 1));
}

const SCENARIO: &str = "scenery/yard.scn";

#[test]
fn package_is_not_read_in_place_of_other_text() {
    // nothing is said, as there is no package for this text
    let other = refused(|folder| replace(folder, SCENARIO, "between the maps", "between the map"));
    assert_eq!(other, NOTHING);
    let fewer = refused(|folder| replace(folder, SCENARIO, "include tpl/empty.inc end\n", ""));
    assert_eq!(fewer, NOTHING);
    // a longer word in place of the last one
    let longer = refused(|folder| {
        replace(
            folder,
            SCENARIO,
            "tpl/empty.inc end\nnode",
            "tpl/empty.inc endless end\nnode",
        );
    });
    assert_eq!(longer, NOTHING);
}

#[test]
fn package_is_read_only_with_the_transformations_it_was_made_with() {
    let ahead = |words: &'static str, after: &'static str| {
        refused(move |folder| {
            replace(
                folder,
                SCENARIO,
                "include map/a.scm",
                &format!("{words}\ninclude map/a.scm"),
            );
            replace(
                folder,
                SCENARIO,
                "tpl/empty.inc end",
                &format!("tpl/empty.inc end {after}"),
            );
        })
    };
    let turned = ahead("rotate 0 90 0", "");
    assert_eq!(turned.len(), 1);
    assert_eq!(
        turned[0],
        "the package scenery/source/map/a.0123abcd.eu07 was made with the rotation [0, 0, 0] ahead of its includes, \
        not [0, 90, 0], so they are read from their files"
    );
    let moved = ahead("origin 0 0 0", "endorigin");
    assert!(
        moved[0].contains("with the origin none ahead of its includes, not [0, 0, 0]"),
        "{moved:?}"
    );
    let scaled = ahead("scale 1 1 2", "endscale");
    assert!(
        scaled[0].contains("with the scale none ahead of its includes, not [1, 1, 2]"),
        "{scaled:?}"
    );
    // a closed block is none
    let mut folder = yard();
    put_package(&first_package(&folder), &mut folder, FIRST, 6);
    replace(
        &mut folder,
        SCENARIO,
        "include map/a.scm",
        "origin 1 1 1 endorigin include map/a.scm",
    );
    assert!(from_first(&folder.read_packaged("yard.scn").0));
}

#[test]
fn package_of_a_map_in_blocks_is_written_relative_to_them() {
    for version in [4, 6] {
        let mut folder = yard();
        let mut package = plain_package(&folder, "map/c.scm");
        package.header.origin = Some([10.0, 0.0, 0.1]);
        package.header.scale = Some([2.0, 2.0, 2.0]);
        package.header.rotation = [0.0, 33.3, 0.0];
        put_package(&package, &mut folder, "scenery/source/map/c.eu07", version);
        let (packaged, said) = folder.read_packaged("yard.scn");
        assert_eq!(said, NOTHING);
        assert!(sources(&packaged).contains("scenery/source/map/c.eu07/package.eu07"));
        assert_same(&packaged, &folder.read("yard.scn"));
    }
}

#[test]
fn package_is_read_only_while_its_files_are_as_they_were() {
    let changed = refused(|folder| replace(folder, "scenery/map/e.scm", "cell a", "cell b"));
    assert_eq!(changed.len(), 1);
    assert!(
        changed[0].contains("is out of date, scenery/map/e.scm changed"),
        "{changed:?}"
    );
    let template = refused(|folder| replace(folder, "scenery/tpl/lamp.inc", "8 0 0", "9 0 0"));
    assert!(template[0].contains("is out of date, scenery/tpl/lamp.inc changed"));
    let mut folder = yard();
    let mut package = first_package(&folder);
    put_package(&package, &mut folder, FIRST, 6);
    // another time and other line ends don't make another file
    folder.time = 77;
    replace(&mut folder, "scenery/map/a.scm", "\r\n", "\n");
    assert!(from_first(&folder.read_packaged("yard.scn").0));
    // the hash of the sources has the settings too
    package.header.source += 1;
    put_package(&package, &mut folder, FIRST, 6);
    let (packaged, said) = folder.read_packaged("yard.scn");
    assert!(!from_first(&packaged));
    assert!(said[0].contains("was made with other settings"), "{said:?}");
    package.header.stamps.pop();
    put_package(&package, &mut folder, FIRST, 6);
    assert!(folder.read_packaged("yard.scn").1[0].contains("has no stamps of its files"));
}

#[test]
fn package_stands_alone_when_the_files_of_its_map_are_gone() {
    let mut folder = yard();
    let plain = content(&folder.read("yard.scn"));
    let package = first_package(&folder);
    put_package(&package, &mut folder, FIRST, 6);
    let gone = |folder: &Folder| folder.read_with("yard.scn", When::Gone, &Options::default());
    let (packaged, said) = gone(&folder);
    assert!(!from_first(&packaged));
    assert!(
        said[0].contains("isn't needed as files of its map are there"),
        "{said:?}"
    );
    // one of its files is there
    folder.remove("scenery/map/a.scm");
    folder.remove("scenery/map/b.scm");
    let (packaged, said) = folder.read_packaged("yard.scn");
    assert!(!from_first(&packaged));
    assert!(
        said.iter()
            .any(|said| said.contains("is out of date, scenery/map/a.scm changed")),
        "{said:?}"
    );
    folder.remove("scenery/map/e.scm");
    // the templates may be others now, and are read from their files
    replace(&mut folder, "scenery/tpl/empty.inc", "nothing", "nothing at all");
    for (packaged, said) in [gone(&folder), folder.read_packaged("yard.scn")] {
        assert_eq!(said, NOTHING);
        assert_eq!(content(&packaged), plain);
    }
    // but the settings have to be the same
    let mut other = package;
    other.header.source += 1;
    put_package(&other, &mut folder, FIRST, 6);
    let said = folder.read_packaged("yard.scn").1;
    assert!(said[0].starts_with("error: scenery/yard.scn:6"), "{said:?}");
    assert!(said[0].contains("was made with other settings, and the files of its map aren't there"));
}

#[test]
fn package_which_stands_for_the_most_is_read() {
    let mut folder = yard();
    put_package(
        &plain_package(&folder, "map/a.scm"),
        &mut folder,
        "scenery/source/map/a.00000000.eu07",
        5,
    );
    put_package(
        &plain_package(&folder, "map/a.scm"),
        &mut folder,
        "scenery/source/map/a.eu07",
        4,
    );
    let (short, _) = folder.read_packaged("yard.scn");
    assert!(sources(&short).contains("scenery/source/map/a.00000000.eu07/package.eu07"));
    assert!(sources(&short).contains("scenery/map/b.scm"));
    put_package(&first_package(&folder), &mut folder, FIRST, 6);
    let (long, said) = folder.read_packaged("yard.scn");
    assert_eq!(said, NOTHING);
    assert!(from_first(&long) && !sources(&long).contains("scenery/map/b.scm"));
    // when it can't be read the next one is taken, and all is well again
    replace(&mut folder, "scenery/map/e.scm", "cell a", "cell b");
    let (next, said) = folder.read_packaged("yard.scn");
    assert_eq!(said, NOTHING);
    assert_same(&next, &folder.read("yard.scn"));
    assert!(sources(&next).contains("scenery/source/map/a.00000000.eu07/package.eu07"));
}

#[test]
fn map_included_twice_is_read_twice_from_one_package() {
    let mut folder = yard();
    folder.put(
        "scenery/twice.scn",
        "include map/d.scm end node -1 0 x memcell 0 0 0 a 1 2 none endmemcell\ninclude MAP\\D.scm end\n\
        node -1 0 none sound 0 0 include map/d.scm end 0 a.wav endsound include map/d.scm end",
    );
    let package = plain_package(&folder, "map/d.scm");
    put_package(&package, &mut folder, "scenery/source/map/d.eu07", 6);
    let (packaged, _) = folder.read_packaged("twice.scn");
    let from = |file: &str| {
        let entries = packaged.entries.iter();
        entries
            .filter(|entry| *entry.at.file == *file && matches!(entry.item, Item::Model(_)))
            .count()
    };
    // the second one is written in another way, and the third is inside of a statement
    assert_eq!(from("scenery/source/map/d.eu07/package.eu07"), 2);
    assert_eq!(from("scenery/map/d.scm"), 1);
}

#[test]
fn trainsets_are_still_known_by_their_lines() {
    let mut folder = yard();
    folder.put(
        "scenery/train.scn",
        "include map/c.scm end include map/d.scm end\n\ntrainset old rail 0 0\nendtrainset",
    );
    put_package(
        &plain_package(&folder, "map/c.scm"),
        &mut folder,
        "scenery/source/map/c.eu07",
        6,
    );
    let text =
        "trainset new rail 0 0 node -1 0 w dynamic wagon skin wagon 0 nobody 3 0 enddynamic endtrainset";
    let options = Options {
        trainsets: [(3, text.to_owned())].into(),
        ..Options::default()
    };
    let (scenery, said) = folder.read_with("train.scn", When::Current, &options);
    assert_eq!(said, NOTHING);
    let trainsets = scenery.items(|item| match item {
        Item::Trainset(trainset) => Some(&*trainset.name),
        _ => None,
    });
    assert_eq!(trainsets.collect::<Vec<_>>(), ["new"]);
    assert!(sources(&scenery).contains("scenery/source/map/c.eu07/package.eu07"));
}

#[test]
fn overhead_line_is_left_out_of_packages_too() {
    let mut folder = Folder::default();
    folder.put("scenery/line.scn", "include tra/wire.scm end");
    folder.put(
        "scenery/tra/wire.scm",
        "node -1 0 t traction none 3000 100 1 5 0 1 0 0 0 1 0 0 0 1 0 1 1 0 0 1 1 endtraction\n\
        node -1 0 m model 0 0 0 0 m.t3d none endmodel",
    );
    put_package(
        &plain_package(&folder, "tra/wire.scm"),
        &mut folder,
        "scenery/source/tra/wire.eu07",
        6,
    );
    let count = |overhead_line| {
        let options = Options {
            overhead_line,
            ..Options::default()
        };
        let (scenery, _) = folder.read_with("line.scn", When::Current, &options);
        scenery
            .items(|item| matches!(item, Item::Traction(_)).then_some(()))
            .count()
    };
    assert_eq!((count(true), count(false)), (1, 0));
}

#[test]
fn broken_packages_are_told_of_and_the_files_read() {
    let damaged = |file: &'static str, damage: fn(&mut Vec<u8>)| {
        let said = refused(move |folder| {
            let path = format!("{FIRST}/{file}");
            let mut bytes = folder.get(&path).to_vec();
            damage(&mut bytes);
            folder.put(&path, bytes);
        });
        assert_eq!(said.len(), 1, "{said:?}");
        said[0].clone()
    };
    let newer = damaged("package.eu07", |bytes| bytes[8] = 7);
    assert_eq!(
        newer,
        "error: scenery/source/map/a.0123abcd.eu07: the package can't be read: of the version 7, newer than this program reads (6)"
    );
    let cut = damaged("package.eu07", |bytes| bytes.truncate(60));
    assert!(cut.contains("its packed fields are broken"));
    let region = damaged("logic/package.eu07", |bytes| *bytes.last_mut().unwrap() ^= 1);
    assert_eq!(
        region,
        "error: scenery/yard.scn:6: the package scenery/source/map/a.0123abcd.eu07 can't be read, the includes are read \
        from their files: scenery/source/map/a.0123abcd.eu07/logic/package.eu07: its packed fields are broken"
    );
    let gone = refused(|folder| folder.remove(&format!("{FIRST}/logic/0000000000000007.eu07")));
    assert!(gone[0].contains("can't open scenery/source/map/a.0123abcd.eu07/logic/0000000000000007.eu07"));
}

#[test]
fn runs_of_a_package_are_all_there_and_once() {
    let folder = yard();
    let package = first_package(&folder);
    let files = package.write(5);
    let fault = |change: &dyn Fn(&mut Folder)| {
        let mut folder = folder.clone();
        for (file, bytes) in &files {
            folder.put(&format!("{FIRST}/{file}"), bytes);
        }
        change(&mut folder);
        Read::read(&folder, FIRST).unwrap_err()
    };
    let with_header = |folder: &mut Folder, change: &dyn Fn(&mut Header)| {
        let mut changed = first_package(&yard());
        change(&mut changed.header);
        changed.header.regions = vec![crate::region(0), crate::region(7)];
        let bytes = crate::writer::package_fields(&changed.header).pack(b"ESPK", 5);
        folder.put(&format!("{FIRST}/package.eu07"), bytes);
    };
    // the regions 0 and 7 have the runs 0, 3 and 5
    let missing = fault(&|folder| with_header(folder, &|_| {}));
    assert!(matches!(missing, Error::MissingRun(1)), "{missing}");
    let region = |number: u64, runs: &[u64]| {
        let head = Fields::default().u8(0).u64(number).u64(runs.len() as u64);
        let fields = runs
            .iter()
            .fold(head, |fields, run| fields.u64(*run).text("").text("text "));
        fields.pack(b"ESRG", 5)
    };
    let put = |folder: &mut Folder, first: &[u64], second: &[u64], count: u64| {
        with_header(folder, &|header| header.runs = count);
        folder.put(&format!("{FIRST}/logic/package.eu07"), region(0, first));
        folder.put(&format!("{FIRST}/logic/0000000000000007.eu07"), region(7, second));
    };
    let twice = fault(&|folder| put(folder, &[0, 1], &[1], 3));
    assert!(
        matches!(&twice, Error::File { source, .. } if matches!(**source, Error::TwiceRun(1))),
        "{twice}"
    );
    // the last one is missed by the number of all of them
    assert!(matches!(
        fault(&|folder| put(folder, &[0], &[1], 3)),
        Error::MissingRun(2)
    ));
    let mut whole = yard();
    put(&mut whole, &[1], &[0], 2);
    assert_eq!(Read::read(&whole, FIRST).unwrap().text(), b"text text ");
    let other = fault(&|folder| folder.put(&format!("{FIRST}/logic/package.eu07"), region(8, &[])));
    assert!(
        other
            .to_string()
            .ends_with("it holds another region, logic/0000000000000008"),
        "{other}"
    );
}

#[test]
fn files_of_other_kinds_are_refused() {
    let folder = yard();
    let package = crate::writer::package_fields(&header(&folder, FIRST_RUN, &["map/a.scm"], &[]));
    let bytes = package.pack(b"ESPK", 6);
    assert_eq!(Kind::of(&bytes), Some(Kind::Package));
    let read = Header::parse(&bytes).unwrap();
    assert_eq!(read.source, source_hash(&read.files, &read.stamps));
    // in frames of any size
    assert_eq!(Header::parse(&package.pack_by(b"ESPK", 6, 7)).unwrap(), read);
    assert!(matches!(
        Header::parse(&package.pack(b"ESRG", 6)),
        Err(Error::OtherKind)
    ));
    assert!(matches!(
        Header::parse(&package.pack(b"ESPK", 4)),
        Err(Error::UnknownVersion(4))
    ));
    assert!(matches!(
        Header::parse(&package.clone().u8(0).pack(b"ESPK", 6)),
        Err(Error::Fields)
    ));
    let mut planet = package;
    planet.0[0] = 1;
    assert!(matches!(
        Header::parse(&planet.pack(b"ESPK", 6)),
        Err(Error::Body)
    ));
    // more than there can be
    let mut large = bytes;
    large[22] = 0x40;
    assert!(matches!(Header::parse(&large), Err(Error::Packed)));
}

#[test]
fn templates_with_their_files_there_are_read_from_them() {
    let mut folder = yard();
    put_package(&first_package(&folder), &mut folder, FIRST, 6);
    put_templates(&mut folder);
    for layer in ["a", "b", "e"] {
        folder.remove(&format!("scenery/map/{layer}.scm"));
    }
    replace(&mut folder, "scenery/tpl/lamp.inc", "lamp.t3d", "other.t3d");
    let (packaged, said) = folder.read_packaged("yard.scn");
    assert_eq!(said, NOTHING);
    let lamps = packaged.items(|item| match item {
        Item::Model(model) if &*model.model == "other.t3d" => Some(()),
        _ => None,
    });
    assert_eq!(lamps.count(), 3);
}

/// Takes nothing, but counts how often it is told how far the reading is.
#[derive(Default)]
struct Watching(usize);

impl Visitor for Watching {
    fn entry(&mut self, _entry: Entry) {}
    fn triangles(&mut self, _triangles: Triangles) {}
    fn lines(&mut self, _lines: Lines) {}
    fn progress(&mut self, _done: f64) -> ControlFlow<()> {
        self.0 += 1;
        ControlFlow::Continue(())
    }
}

#[test]
fn many_shapes_of_a_package_are_read_by_many_threads() {
    let node = |number: usize| {
        let x = number % 3000;
        format!(
            "node -1 0 none triangles ground {x} 0 5 0 1 0 0 0 end {x} 0 9 0 1 0 0 1 end {}.5 1 5 0 1 0 1 0 endtri\n",
            x + 7
        )
    };
    let nodes = |count: usize, turn: &str| -> String {
        let run = |first: usize| turn.to_owned() + &(first..first + 5).map(node).collect::<String>();
        (0..count).step_by(5).map(run).collect()
    };
    let map = [
        nodes(4000, "rotate 0 45.25 0\n"),
        "node 200 0 m model 1 2 3 0 a.t3d none endmodel\n".to_owned(),
        nodes(12_000, "rotate 0 0 0\n"),
        // a number which is none, and a node with a word too few, which takes others along
        node(5).replace(" 9 ", " nine "),
        nodes(12_000, "rotate 0 0 0\n"),
        node(6).replacen(" end ", " ", 1),
        nodes(12_000, "rotate 0 0 0\n"),
        "node 200 0 l lines 9 9 9 1 0 0 0 5 5 5 endline\n".repeat(6000),
    ];
    let mut folder = Folder::default();
    folder.put("scenery/big.scn", "\n\ninclude big/map.scm end\n");
    folder.put("scenery/big/map.scm", map.concat());
    let plain = Scenery::read(&folder, "big.scn", &Options::default(), &Diagnostics::default()).unwrap();
    let package = plain_package(&folder, "big/map.scm");
    put_package(&package, &mut folder, "scenery/source/big/map.0123abcd.eu07", 6);
    let read = |parallel: bool| {
        let options = Options {
            parallel,
            ..Options::default()
        };
        let packages = Packages {
            listing: &folder,
            when: When::Current,
        };
        let diagnostics = Diagnostics::default();
        let scenery = Scenery::read_packaged(&folder, "big.scn", &options, &packages, &diagnostics).unwrap();
        assert_same(&scenery, &plain);
        let faults = diagnostics.take();
        let mut faults: Vec<String> = faults.iter().map(|fault| format!("{fault:?}")).collect();
        faults.sort();
        let mut watching = Watching::default();
        read_packaged(
            &folder,
            "big.scn",
            &options,
            &packages,
            &diagnostics,
            &mut watching,
        )
        .unwrap();
        (faults, watching.0)
    };
    let (alone, together) = (read(false), read(true));
    assert_eq!(alone.0, together.0);
    assert!(
        alone.0.len() > 3 && alone.0[0].contains("big.scn"),
        "{:?}",
        alone.0
    );
    // each stretch tells of it, and the reader itself after 1024 statements: most of them never came to it
    assert!(
        alone.1 > 45 && (4..25).contains(&together.1),
        "{} {}",
        alone.1,
        together.1
    );
}
