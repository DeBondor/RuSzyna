// SPDX-License-Identifier: MPL-2.0
//! The statements which hold a scenery together, and how it is handed over.

use std::ops::ControlFlow;

use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::{Atmosphere, Camera, Entry, Error, Item, Lines, Options, Time, Triangles, Visitor, read};
use rsz_text::{Diagnostics, MemoryFiles};

use crate::{entries, faulty, item, read_files, read_text, says};

const CELL: &str = "node -1 0 c memcell 0 0 0 x 0 0 none endmemcell";

fn kinds(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.item.kind()).collect()
}

#[test]
fn first_init_comes_once() {
    let (scenery, faults) = read_text(&format!("{CELL} FirstInit {CELL} FirstInit"));
    assert_eq!(kinds(&scenery.entries), ["memcell", "firstinit", "memcell"]);
    assert_eq!(faults, Vec::<String>::new());
    let (scenery, _) = read_text(CELL);
    assert_eq!(kinds(&scenery.entries), ["memcell", "firstinit"]);
}

#[test]
fn an_entry_knows_the_whole_way_to_it() {
    let files = [
        (
            "test.scn",
            "include a.scm end\ninclude lamp.inc x end\n\n terrain t.txtf endterrain",
        ),
        ("a.scm", "\ninclude lamp.inc y end include lamp.inc z end"),
        (
            "lamp.inc",
            "node -1 0 (p1) memcell 0 0 0 x 0 0 none endmemcell node -1 0 (p1)2 memcell 0 0 0 x 0 0 none endmemcell",
        ),
        ("t.txtf", CELL),
    ];
    let (scenery, _) = read_files(&files, &Options::default());
    let ways: Vec<String> = scenery
        .entries
        .iter()
        .map(|entry| {
            let steps: Vec<String> = entry.from.iter().map(ToString::to_string).collect();
            steps.join(" < ")
        })
        .collect();
    let by_a = "scenery/a.scm:2 < scenery/test.scn:1";
    let terrain = "scenery/test.scn (a \"terrain\" directive):1 < scenery/test.scn:4";
    let direct = "scenery/test.scn:2";
    assert_eq!(ways, [by_a, by_a, by_a, by_a, direct, direct, terrain, ""]);
    assert_eq!(scenery.entries[0].from.first().map(|at| at.line), Some(1));
}

#[test]
fn a_word_for_a_number() {
    let text = "rotate 0 none 0 node -1 0 c memcell 0 0 0 x * 2 none endmemcell node -1 0 d memcell 0 0 0 x a 2 none endmemcell";
    let mut files = MemoryFiles::default();
    files.insert("scenery/t.scn", text);
    let diagnostics = Diagnostics::default();
    let scenery = rsz_scenery::Scenery::read(&files, "t.scn", &Options::default(), &diagnostics).unwrap();
    let values = scenery.entries.iter().filter_map(|entry| match &entry.item {
        Item::MemoryCell(cell) => Some(cell.values),
        _ => None,
    });
    assert_eq!(values.collect::<Vec<_>>(), [[0.0, 2.0]; 2]);
    let faults: Vec<String> = diagnostics.list().iter().map(ToString::to_string).collect();
    let expected = [
        "scenery/t.scn:1: info: expected a number for a rotation, found \"none\"",
        "scenery/t.scn:1: info: \"*\" stands for 0 as a value of a memory cell",
        "scenery/t.scn:1: warning: expected a number for a value of a memory cell, found \"a\"",
    ];
    assert_eq!(faults, expected);
}

#[test]
fn a_word_for_the_clouds_leaves_them() {
    let (scenery, faults) = read_text("atmo 0 0 0 100 2000 0 0 0 cloudy endatmo");
    let Item::Atmosphere(atmosphere) = &scenery.entries[0].item else {
        panic!()
    };
    assert_eq!((atmosphere.fog, atmosphere.overcast), ([100.0, 2000.0], None));
    let expected = "expected a number for the overcast of atmo, found \"cloudy\"";
    assert!(faults.iter().any(|fault| fault.ends_with(expected)), "{faults:?}");
}

#[test]
fn settings_of_the_world() {
    let Item::Atmosphere(atmosphere) = item("atmo 0 0 0 100 2000 0 0 0 1.5 endatmo") else {
        panic!()
    };
    assert_eq!(
        atmosphere,
        Atmosphere {
            fog: [100.0, 2000.0],
            overcast: Some(1.5)
        }
    );
    let Item::Atmosphere(older) = item("atmo 0 0 0 100 2000 0 0 0 endatmo") else {
        panic!()
    };
    assert_eq!(older.overcast, None);
    assert_eq!(
        item("time 10:30 endtime"),
        Item::Time(Time { hour: 10, minute: 30 })
    );
    assert_eq!(
        item("time 6:05 04:00 20:00 endtime"),
        Item::Time(Time { hour: 6, minute: 5 })
    );
    assert_eq!(
        item("sky Dir\\Sky.t3d endsky"),
        Item::Sky(Some("dir/sky.t3d".into()))
    );
    assert_eq!(item("sky none endsky"), Item::Sky(None));
    let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
    assert_eq!(
        item("config joinduplicatedevents Yes endconfig"),
        Item::Config(words(&["joinduplicatedevents", "Yes"]))
    );
    let (item_with_fault, faults) = faulty("config execonexit format.exe friction 0.5 endconfig");
    assert_eq!(
        item_with_fault,
        Item::Config(words(&["execonexit", "format.exe", "friction", "0.5"]))
    );
    assert!(
        says(&faults, "a scenery may not set \"execonexit\""),
        "{faults:?}"
    );
    assert_eq!(
        item("weather rain 2 endweather"),
        Item::Weather(words(&["rain", "2"]))
    );
    assert_eq!(
        item("lua Scripts\\Main.lua"),
        Item::Lua("Scripts/Main.lua".into())
    );
    assert_eq!(
        item("heightmap_terrain Map endheightmap_terrain"),
        Item::HeightMap("Map".into())
    );
    assert_eq!(
        item("heightmap_terrain endheightmap_terrain"),
        Item::HeightMap("test".into())
    );
    // no meaning any more
    assert!(entries("description any words enddescription light 1 2 3 endlight test x endtest").is_empty());
}

#[test]
fn cameras() {
    let read = entries(
        "origin 5 5 5 camera 1 2 3 10 20 30 endcamera camera 0 0 0 0 0 0 7 endcamera camera 1 1 1 endcamera endorigin",
    );
    let cameras: Vec<_> = read
        .iter()
        .map(|entry| match &entry.item {
            Item::Camera(camera) => *camera,
            other => panic!("{other:?}"),
        })
        .collect();
    let camera = |index, position: f64, angles| Camera {
        index,
        position: DVec3::splat(position),
        angles,
    };
    let first = Camera {
        index: 0,
        position: DVec3::new(1.0, 2.0, 3.0),
        angles: Vec3::new(10.0, 20.0, 30.0),
    };
    assert_eq!(
        cameras,
        [first, camera(7, 0.0, Vec3::ZERO), camera(8, 1.0, Vec3::ZERO)]
    );
    let (_, faults) = read_text("camera 0 0 0 0 0 0 10 endcamera");
    assert!(says(&faults, "10 cameras"), "{faults:?}");
}

#[test]
fn sections_and_groups() {
    let Item::Isolated(section) = item("isolated Sec A b endisolated") else {
        panic!()
    };
    assert_eq!(
        (&*section.name, section.members.len(), &*section.members[0]),
        ("sec", 2, "a")
    );
    let Item::Area(area) = item("area Yard s1 s2 endarea") else {
        panic!()
    };
    assert_eq!((&*area.name, area.members.len()), ("yard", 2));
    let grouped = entries(&format!(
        "{CELL} group {CELL} {CELL} endgroup {CELL} group {CELL} endgroup"
    ));
    let groups: Vec<_> = grouped.iter().map(|entry| entry.group).collect();
    assert_eq!(groups, [None, Some(1), Some(1), None, Some(2)]);
}

#[test]
fn templates_and_places() {
    let inside =
        "node -1 0 (p1)_a memcell 1 0 0 x (p2) 0 none endmemcell\n event (p1)_e getvalues 0 (p1)_a endevent";
    let main =
        "origin 10 0 0\ninclude lamp.inc L1 5 end\ninclude lamp.inc L2 6 end\nendorigin\nrotate 0 0 0\n";
    let (scenery, faults) = read_files(&[("test.scn", main), ("lamp.inc", inside)], &Options::default());
    assert_eq!(faults, Vec::<String>::new());
    let mut cells = Vec::new();
    for entry in &scenery.entries {
        if let Item::MemoryCell(cell) = &entry.item {
            cells.push((
                cell.node.name.as_deref(),
                cell.position.x,
                cell.values[0],
                entry.template,
                entry.at.line,
            ));
        }
    }
    assert_eq!(
        cells,
        [
            (Some("l1_a"), 11.0, 5.0, Some(1), 1),
            (Some("l2_a"), 11.0, 6.0, Some(2), 1)
        ]
    );
    assert!(scenery.entries[0].at.file.ends_with("lamp.inc"));
    assert_eq!(scenery.entries[1].template, Some(1));
}

#[test]
fn blocks_left_open_or_closed_twice() {
    for (text, fault) in [
        ("origin 1 0 0", "1 \"origin\" and 0 \"scale\""),
        ("endorigin", "\"endorigin\" without"),
        ("endscale", "\"endscale\" without"),
        ("scale 0 1 1 endscale", "has to be above 0"),
    ] {
        let (_, faults) = read_text(text);
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert!(says(&faults, fault), "{faults:?}");
    }
}

#[test]
fn words_which_are_no_statements() {
    // told once, not for every word up to the next statement
    let (scenery, faults) = read_text(&format!("some words here {CELL} more words"));
    assert_eq!(kinds(&scenery.entries), ["memcell", "firstinit"]);
    assert_eq!(faults.len(), 2, "{faults:?}");
    let (scenery, faults) = read_text(&format!("node -1 0 a gibberish 1 2 3 endgibberish {CELL}"));
    assert_eq!(kinds(&scenery.entries), ["memcell", "firstinit"]);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(says(&faults, "unknown type \"gibberish\""));
}

#[test]
fn nodes_of_the_newer_kinds_are_kept_raw() {
    let Item::Other {
        kind,
        node,
        place,
        words,
    } = item("origin 1 2 3 node -1 0 R road One Two endroad endorigin")
    else {
        panic!()
    };
    assert_eq!(
        (&*kind, node.name.as_deref(), place.offset()),
        ("road", Some("r"), DVec3::new(1.0, 2.0, 3.0))
    );
    assert_eq!(words, ["One", "Two"]);
}

#[test]
fn inline_catenary_nodes_keep_the_case_of_their_names() {
    for kind in [
        "suspension",
        "chain",
        "gantry",
        "anchor",
        "earthing",
        "disconnector",
    ] {
        let Item::Other { node, .. } = item(&format!("node -1 0 Tor1_P1 {kind} x end{kind}")) else {
            panic!()
        };
        assert_eq!(node.name.as_deref(), Some("Tor1_P1"), "{kind}");
        let Item::Other { node, .. } = item(&format!("node -1 0 None {kind} x end{kind}")) else {
            panic!()
        };
        assert_eq!(node.name, None, "{kind}");
    }
    // the others are lowered as the words which refer to them are: only A to Z
    let Item::Other { node, .. } = item("node -1 0 ŁÓDŹ_Tor road x endroad") else {
        panic!()
    };
    assert_eq!(node.name.as_deref(), Some("ŁÓdŹ_tor"));
}

#[test]
fn files_of_terrain_and_of_wires() {
    let files = [
        (
            "test.scn",
            "origin 1 0 0 terrain a.txtf A.btf b.sbt endterrain endorigin catenary Dir\\Line.txt endcatenary skin Wire",
        ),
        ("a.txtf", CELL),
    ];
    let (scenery, faults) = read_files(&files, &Options::default());
    assert_eq!(
        kinds(&scenery.entries),
        ["terrain", "memcell", "catenary", "skin", "firstinit"]
    );
    assert_eq!(faults.len(), 1);
    assert!(says(&faults, "the terrain a is there already"), "{faults:?}");
    let Item::MemoryCell(cell) = &scenery.entries[1].item else {
        panic!()
    };
    assert_eq!(cell.position.x, 1.0);
    let (_, faults) = read_text("terrain a.xyz endterrain");
    assert!(says(&faults, "unknown kind of a terrain file"), "{faults:?}");
}

#[test]
fn a_missing_file_is_a_fault_and_a_missing_scenery_an_error() {
    let (item, faults) = faulty(&format!("include gone.inc 1 end {CELL}"));
    assert_eq!(item.kind(), "memcell");
    assert!(says(&faults, "gone.inc"), "{faults:?}");
    let diagnostics = Diagnostics::default();
    let error = rsz_scenery::Scenery::read(
        &MemoryFiles::default(),
        "gone.scn",
        &Options::default(),
        &diagnostics,
    );
    assert!(matches!(error, Err(Error::Open { file, .. }) if file == "scenery/gone.scn"));
}

/// Stops the reading at the first chance.
struct Impatient(u32);

impl Visitor for Impatient {
    fn entry(&mut self, _entry: Entry) {
        self.0 += 1;
    }
    fn triangles(&mut self, _triangles: Triangles) {}
    fn lines(&mut self, _lines: Lines) {}
    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        assert!((0.0..=1.0).contains(&done), "{done}");
        ControlFlow::Break(())
    }
}

#[test]
fn the_visitor_can_stop_the_reading() {
    let mut files = MemoryFiles::default();
    files.insert("scenery/test.scn", format!("{CELL}\n").repeat(5000));
    let mut visitor = Impatient(0);
    let result = read(
        &files,
        "test.scn",
        &Options::default(),
        &Diagnostics::default(),
        &mut visitor,
    );
    assert!(matches!(result, Err(Error::Stopped)));
    assert!(visitor.0 < 5000);
}
