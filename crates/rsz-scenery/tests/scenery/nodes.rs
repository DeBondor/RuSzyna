// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_event_launcher_characterisation.cpp,
// tests/unit/test_scenemodelentries_characterisation.cpp, tests/unit/test_scenemodelentries_skip_characterisation.cpp
//! Models, memory cells, event launchers and sounds.

use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::signal::Kind;
use rsz_scenery::{CellCheck, Item, Launcher, Model, Timing, Trigger};

use crate::{entries, faulty, item, read_text, says};

fn launcher_of(item: Item) -> Launcher {
    match item {
        Item::Launcher(launcher) => *launcher,
        other => panic!("{other:?}"),
    }
}

fn launcher(definition: &str) -> Launcher {
    launcher_of(item(&format!("node -1 0 none eventlauncher 0 0 0 {definition}")))
}

#[test]
fn keys_of_launchers() {
    let key = |code, shift| Some(Trigger::Key { code, shift });
    for (word, expected) in [
        ("none", None),
        ("a", key(65, false)),
        ("z", key(90, false)),
        ("Q", key(81, false)),
        ("5", key(53, false)),
        ("[", key(91, false)),
        ("radio_call1", Some(Trigger::Radio(-1))),
        ("radio_call3", Some(Trigger::Radio(-3))),
        ("65", key(65, true)),
        ("90", key(90, true)),
        ("91", key(91, false)),
        ("97", key(65, false)),
        ("113", key(81, false)),
        ("122", key(90, false)),
        ("-3", Some(Trigger::Radio(-3))),
    ] {
        assert_eq!(
            launcher(&format!("50 {word} -5 first second end")).trigger,
            expected,
            "{word}"
        );
    }
    for word in ["{", "123", "200", "word"] {
        let (item, faults) = faulty(&format!(
            "node -1 0 none eventlauncher 0 0 0 50 {word} -5 first second end"
        ));
        assert_eq!(launcher_of(item).trigger, None);
        assert!(says(&faults, "unknown key"), "{faults:?}");
    }
}

#[test]
fn events_of_launchers() {
    for (definition, radius, event, second, by_train) in [
        (
            "-1 none -5 first second end",
            -1.0,
            Some("first"),
            Some("second"),
            false,
        ),
        (
            "0.5 none -5 first second end",
            0.5,
            Some("first"),
            Some("second"),
            false,
        ),
        ("300.25 none -5 first end", 300.25, Some("first"), None, false),
        ("50 none -5 first none end", 50.0, Some("first"), None, false),
        ("50 none -5 none second end", 50.0, None, Some("second"), false),
        (
            "50 none -5 first traintriggered end",
            50.0,
            Some("first"),
            None,
            true,
        ),
        (
            "50 none -5 first second traintriggered",
            50.0,
            Some("first"),
            Some("second"),
            true,
        ),
    ] {
        let launcher = launcher(definition);
        assert_eq!(launcher.radius, radius, "{definition}");
        assert_eq!(launcher.event.as_deref(), event, "{definition}");
        assert_eq!(launcher.shift_event.as_deref(), second, "{definition}");
        assert_eq!(launcher.by_train, by_train, "{definition}");
        assert_eq!((launcher.timing, launcher.condition), (Timing::Every(5.0), None));
    }
    // what follows a launcher is read whichever way it ends
    let two = "node -1 0 a eventlauncher 0 0 0 5 none 0 e traintriggered node -1 0 b eventlauncher 0 0 0 5 none 0 e end";
    assert_eq!(entries(two).len(), 2);
}

#[test]
fn conditions_of_launchers() {
    let check = |text: Option<&str>, values| {
        Some(CellCheck {
            cell: "cell".into(),
            text: text.map(Into::into),
            values,
        })
    };
    for start in ["50 none -5 first", "50 none -5 first second"] {
        for (condition, expected, by_train) in [
            ("cell * * * end", check(None, [None, None]), false),
            (
                "cell text 1.5 -2.25 end",
                check(Some("text"), [Some(1.5), Some(-2.25)]),
                false,
            ),
            ("cell text * 3 end", check(Some("text"), [None, Some(3.0)]), false),
            ("cell * 4 * end", check(None, [Some(4.0), None]), false),
            ("cell * * 5 traintriggered", check(None, [None, Some(5.0)]), true),
            (
                "cell text word 0 traintriggered end",
                check(Some("text"), [Some(0.0), Some(0.0)]),
                true,
            ),
        ] {
            let launcher = launcher(&format!("{start} condition {condition}"));
            assert_eq!(launcher.condition, expected, "{condition}");
            assert_eq!(launcher.by_train, by_train, "{condition}");
        }
    }
    // cut short: it is there with what it has, and the end is told once
    for cut in [
        "",
        "condition",
        "condition cell",
        "condition cell text",
        "condition cell text 1.5",
    ] {
        let (item, faults) = faulty(&format!(
            "node -1 0 none eventlauncher 0 0 0 50 none -5 first {cut}"
        ));
        assert_eq!(launcher_of(item).event.as_deref(), Some("first"));
        assert!(faults.len() <= 2, "{faults:?}");
    }
}

#[test]
fn times_of_launchers() {
    let at = |hour, minute| Timing::At { hour, minute };
    // the time as written, and with the scenery started 1.5 h later and 13.25 h earlier
    for (word, expected, later, earlier) in [
        ("-5", Timing::Every(5.0), Timing::Every(5.0), Timing::Every(5.0)),
        ("-0.5", Timing::Every(0.5), Timing::Every(0.5), Timing::Every(0.5)),
        ("0", Timing::Never, Timing::Never, Timing::Never),
        ("-10000", Timing::Once, Timing::Once, Timing::Once),
        ("5", at(0, 5), at(1, 35), at(10, 50)),
        ("0.5", at(0, 0), at(1, 30), at(10, 45)),
        ("905", at(9, 5), at(10, 35), at(19, 50)),
        ("1230", at(12, 30), at(14, 0), at(23, 15)),
        ("2359", at(23, 59), at(1, 29), at(10, 44)),
        ("2400", at(24, 0), at(1, 30), at(10, 45)),
        ("10000", at(100, 0), at(5, 30), at(14, 45)),
    ] {
        let launcher = launcher(&format!("-1 none {word} first end"));
        let timing = launcher.timing;
        assert_eq!(timing, expected, "{word}");
        assert_eq!(
            (timing.moved(0), timing.moved(90), timing.moved(-795)),
            (expected, later, earlier),
            "{word}"
        );
        assert_eq!(
            launcher.is_global(),
            matches!(expected, Timing::At { .. }),
            "{word}"
        );
    }
    assert!(!launcher("50 none 905 first end").is_global());
}

fn models(text: &str) -> Vec<Model> {
    let models = entries(text).into_iter().map(|entry| match entry.item {
        Item::Model(model) => *model,
        other => panic!("{other:?}"),
    });
    models.collect()
}

#[test]
fn a_model_and_its_options() {
    let text = "node 100 5 A.Name model 1 2 3 90 Dir\\Item.t3d Dir\\Skin,Second lights 1 0 2.5 lightcolors FF8000 -1 0000ff \
        angles 1 2 3 scale 1 2 3 notransition endmodel";
    let [model] = &models(text)[..] else { panic!() };
    assert_eq!((model.node.range_max, model.node.range_min), (100.0, 5.0));
    assert_eq!(model.node.name.as_deref(), Some("a.name"));
    assert_eq!(model.position, DVec3::new(1.0, 2.0, 3.0));
    assert_eq!(&*model.model, "dir/item.t3d");
    assert_eq!(&model.lights[..], [1.0, 0.0, 2.5]);
    assert_eq!(
        &model.light_colours[..],
        [Some([255, 128, 0]), None, Some([0, 0, 255])]
    );
    assert_eq!(
        (model.angles, model.scale),
        (Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0))
    );
    assert!(!model.light_transition && !model.terrain);
}

#[test]
fn a_model_is_placed_by_what_is_around_it() {
    let text = "origin 100 0 10 scale 2 3 2 rotate 10 90 0 node -1 0 none model 1 1 0 45 m.t3d none scale 2 1 1 endmodel endscale endorigin \
        rotate 0 0 0 node 100 -1 t model 0 0 0 0 t.t3d none endmodel";
    let [model, terrain] = &models(text)[..] else {
        panic!()
    };
    // 90 degrees take x to -z
    assert!(
        model.position.distance(DVec3::new(100.0, 3.0, 8.0)) < 1e-6,
        "{}",
        model.position
    );
    assert_eq!(model.angles, Vec3::new(10.0, 135.0, 0.0));
    assert_eq!(model.scale, Vec3::new(4.0, 3.0, 2.0));
    assert_eq!(model.node.name, None);
    assert!(terrain.terrain);
    assert_eq!((terrain.angles, terrain.scale), (Vec3::ZERO, Vec3::ONE));
}

/// The instances the original's reader of models was tested with.
#[test]
fn many_models_one_after_another() {
    let mut text = String::new();
    for i in 0..60 {
        let eol = if i % 5 == 0 { "\r\n" } else { "\n" };
        let model = if i % 4 == 0 {
            "Models\\Dir\\Item"
        } else {
            "models/dir/other"
        };
        text += &format!(
            "node {} 0 inst{i} model {:.6} {} 2.25 {} {model}{}.t3d",
            100 + i,
            f64::from(i) * 1.5,
            -i,
            i * 7 % 360,
            i % 3
        );
        text += &if i % 2 == 0 {
            format!(" Tex\\Skin{}", i % 4)
        } else {
            " none".to_owned()
        };
        if i % 3 == 0 {
            text += &format!("{eol}angles 1 2 {i}");
        }
        if i % 7 == 0 {
            text += &format!(" // trailing comment{eol}scale 1 2 3");
        }
        if i % 6 == 1 {
            text += " notransition";
        }
        text += if i % 9 == 0 { "\n\n" } else { " " };
        text += "endmodel";
        text += eol;
    }
    let models = models(&text);
    assert_eq!(models.len(), 60);
    for (i, model) in (0_u8..).zip(&models) {
        let number = f32::from(i);
        assert_eq!(model.node.name.as_deref(), Some(&*format!("inst{i}")));
        assert_eq!(
            model.position,
            DVec3::new(f64::from(i) * 1.5, -f64::from(i), 2.25)
        );
        let turned = Vec3::new(0.0, (number * 7.0) % 360.0, 0.0);
        assert_eq!(
            model.angles,
            if i % 3 == 0 {
                Vec3::new(1.0, 2.0, number)
            } else {
                turned
            }
        );
        assert_eq!(
            model.scale,
            if i % 7 == 0 {
                Vec3::new(1.0, 2.0, 3.0)
            } else {
                Vec3::ONE
            }
        );
        assert_eq!(model.light_transition, i % 6 != 1);
        let skin = (i % 2 == 0).then(|| format!("Tex/Skin{}", i % 4));
        assert_eq!(model.skin.as_deref(), skin.as_deref());
        let name = if i % 4 == 0 {
            "models/dir/item"
        } else {
            "models/dir/other"
        };
        assert_eq!(*model.model, format!("{name}{}.t3d", i % 3));
    }
}

#[test]
fn odd_models() {
    // a comment inside, quotes around the name
    assert_eq!(
        models("node 100 0 \"b\" model 1 2 3 4 m.t3d t.dds /* block */ endmodel").len(),
        1
    );
    // after the name of the skin, words which are no options are passed over as in the original
    assert_eq!(
        models("node 100 0 b model 1 2 3 4 m.t3d t.dds / endmodel").len(),
        1
    );
    // the last of two counts
    let [model] = &models("node 100 0 b model 1 2 3 4 m t angles 1 2 3 angles 4 5 6 endmodel")[..] else {
        panic!()
    };
    assert_eq!(model.angles, Vec3::new(4.0, 5.0, 6.0));
    for (text, fault) in [
        (
            "node 100 0 b model 1 2 3 4 m t scale 1 2 x endmodel",
            "can't be scaled",
        ),
        (
            "node 100 0 b model 1 2 3 4 m t scale -1 2 1 endmodel",
            "can't be scaled",
        ),
        (
            "node 100 0 b model 1 2 3 4 m t lightcolors red endmodel",
            "RRGGBB",
        ),
        ("node 100 0 b model 1 2 3 4 m t", "\"endmodel\""),
        (
            "node 100 0 b model 1 2 3x 4 m t endmodel",
            "only a part of \"3x\"",
        ),
    ] {
        let (item, faults) = faulty(text);
        assert!(says(&faults, fault), "{text}: {faults:?}");
        let Item::Model(model) = item else { panic!() };
        assert_eq!(
            (model.position, model.scale),
            (DVec3::new(1.0, 2.0, 3.0), Vec3::ONE),
            "{text}"
        );
    }
}

#[test]
fn memory_cells() {
    let Item::MemoryCell(cell) = item("node -1 0 Cell memcell 1 2 3 Some_Text 4 -5.5 Track_1 endmemcell")
    else {
        panic!()
    };
    assert_eq!(cell.node.name.as_deref(), Some("cell"));
    assert_eq!(
        (cell.position, cell.values),
        (DVec3::new(1.0, 2.0, 3.0), [4.0, -5.5])
    );
    assert_eq!(
        (&*cell.text, cell.track.as_deref()),
        ("Some_Text", Some("track_1"))
    );
    // without its end the next statement isn't lost
    let (scenery, faults) =
        read_text("node -1 0 a memcell 0 0 0 t 0 0 none node -1 0 b memcell 0 0 0 t 0 0 none endmemcell");
    assert_eq!(scenery.entries.len(), 3);
    assert!(says(&faults, "expected \"endmemcell\""), "{faults:?}");
}

#[test]
fn sounds() {
    let Item::Sound(sound) = item("node 300 0 Bell sound 1 2 3 Dir\\Bell.ogg endsound") else {
        panic!()
    };
    assert_eq!(sound.node.range_max, 300.0);
    assert_eq!(sound.position, DVec3::new(1.0, 2.0, 3.0));
    assert_eq!(sound.files.len(), 1);
    assert!(sound.files[0].eq_ignore_ascii_case("dir/bell.ogg"));
    let Item::Sound(sound) = item("node 300 0 Bell sound 1 2 3 [ a.ogg b.ogg ] endsound") else {
        panic!()
    };
    assert_eq!(sound.files.len(), 2);
}

/// Of `tests/world/test_outside_region.cpp`.
#[test]
fn what_stands_outside_the_region_is_told_of() {
    let outside = "outside the region";
    let track = |name: &str, x: f64| {
        let path = format!("{x} 0 0 0 0 0 0 0 0 0 {x} 0 30 0 0");
        format!("node -1 0 {name} track normal 30 1.435 0.25 25 20 0 flat unvis {path} endtrack ")
    };
    let model = |range: &str| format!("node -1 {range} tree model 0 0 -300000 0 a.t3d none endmodel");
    let wire = "node -1 0 wire traction s 3000 1500 0.01 cu 12 0 300000 5 0 300000 5 60 300000 6 0 300000 6 60 \
                0.8 10 2 0.1 vis endtraction";
    let sound = |range: &str| format!("node {range} 0 bell sound 300000 0 0 a.wav endsound");
    for (text, name) in [
        (track("lost", 2e9), "\"lost\""),
        (model("0"), "\"tree\""),
        (wire.to_owned(), "\"wire\""),
        (sound("100"), "\"bell\""),
    ] {
        let (_, faults) = read_text(&text);
        let told: Vec<_> = faults.iter().filter(|fault| fault.contains(outside)).collect();
        assert!(told.len() == 1 && told[0].contains(name), "{text}: {faults:?}");
    }
    let (_, faults) = read_text(&track("none", 250_000.0));
    assert!(says(&faults, "a track stands outside the region"), "{faults:?}");
    for text in [
        track("there", 249_999.0),
        // these work wherever they are
        "node -1 0 helper memcell 2000000000 0 0 a 0 0 none endmemcell".to_owned(),
        sound("-1"),
        sound("0"),
        sound("-20"),
        // the linker of the events tells of these
        "node -1 0 none eventlauncher 300000 0 0 50 none -5 first end".to_owned(),
    ] {
        let (_, faults) = read_text(&text);
        assert!(!says(&faults, outside), "{text}: {faults:?}");
    }
}

#[test]
fn a_scenery_full_of_lost_nodes_doesnt_fill_the_log() {
    let text: String = (0..200)
        .map(|index| format!("node -1 0 lost_{index} model 2000000000 0 0 0 a.t3d none endmodel "))
        .collect();
    let (_, faults) = read_text(&text);
    assert_eq!(faults.len(), 51);
    assert!(says(&faults, "\"lost_49\"") && !says(&faults, "\"lost_50\""));
    assert!(says(&faults, "further ones aren't listed"));
}

#[test]
fn a_signal_is_read_up_to_its_end() {
    let text = "node -1 0 A signal 1 2 3 45 kind main lamps zc endsignal \
        node -1 0 K memcell 0 0 0 a 1 2 none endmemcell";
    let kinds: Vec<_> = entries(text)
        .iter()
        .map(|entry| entry.item.kind().to_owned())
        .collect();
    assert_eq!(kinds, ["signal", "memcell"]);
}

#[test]
fn a_signal_stands_where_its_template_is_placed() {
    let text = "origin 100 0 10 rotate 0 90 0 node -1 0 Sem_A signal 1 2 0 45 kind distant refersto B endsignal \
        rotate 0 0 0 endorigin";
    let Item::Signal(signal) = item(text) else {
        panic!("a signal is read");
    };
    assert_eq!(signal.node.name.as_deref(), Some("sem_a"));
    assert!(
        signal.position.abs_diff_eq(DVec3::new(100.0, 2.0, 9.0), 1e-5),
        "{}",
        signal.position
    );
    assert_eq!((signal.heading, signal.kind), (135.0, Kind::Distant));
    assert_eq!(signal.refers_to.as_deref(), Some("b"));
}

#[test]
fn a_signal_with_a_fault_is_left_out_and_what_follows_is_read() {
    let text =
        "node -1 0 A signal 1 2 3 45 kind mast endsignal node -1 0 K memcell 0 0 0 a 1 2 none endmemcell";
    let (scenery, faults) = read_text(text);
    let kinds: Vec<_> = scenery.entries.iter().map(|entry| entry.item.kind()).collect();
    assert_eq!(kinds, ["memcell", "firstinit"]);
    assert!(
        says(&faults, "signal \"a\": the property kind without its value"),
        "{faults:?}"
    );
    let (scenery, faults) = read_text("node -1 0 A signal 1 2 3 45 kind main");
    assert_eq!(scenery.entries.len(), 1, "{:?}", scenery.entries);
    assert!(says(&faults, "endsignal"), "{faults:?}");
}
