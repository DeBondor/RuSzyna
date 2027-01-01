// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_event_conditions.cpp
//! `event ... endevent` of every type.

use rsz_core::glam::DVec3;
use rsz_scenery::{
    Action, Animation, Command, Comparison, Condition, DisconnectorState, Event, Item, Operator, Options,
    Parts, Pass, Side,
};

use crate::{faulty, item, read_files, read_text, says};

fn event(text: &str) -> Event {
    match item(text) {
        Item::Event(event) => *event,
        other => panic!("{other:?} isn't an event"),
    }
}

fn action(parameters: &str) -> Action {
    event(&format!("event e {parameters} endevent")).action
}

fn condition(text: &str) -> Condition {
    match action(&format!("updatevalues 0 cell * * * condition {text}")) {
        Action::UpdateValues { condition, .. } => condition,
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_every_event_has() {
    let event = event(
        "event First.Event getvalues 2.5 Cell_A|cell_b,none,cell_c randomdelay 3 departuredelay -10 endevent",
    );
    assert_eq!(&*event.name, "first.event");
    assert_eq!(event.delay, 2.5);
    assert_eq!(event.random_delay, 3.0);
    assert_eq!(event.departure_delay, Some(-10.0));
    assert_eq!(event.action, Action::GetValues);
    assert_eq!(event.targets.len(), 3);
    assert_eq!((&*event.targets[0], &*event.targets[1]), ("cell_a", "cell_b"));
    assert!(!event.ignored);
}

#[test]
fn an_event_named_none_is_kept_but_never_runs() {
    assert!(event("event none_x getvalues 0 none endevent").ignored);
    let Action::Multiple { children, .. } = action("multiple 0 none a none_b else c else d") else {
        panic!()
    };
    let children: Vec<_> = children
        .iter()
        .map(|child| (&*child.event, child.otherwise))
        .collect();
    assert_eq!(children, [("a", false), ("c", true), ("d", false)]);
}

#[test]
fn a_multiple_has_an_else_when_their_number_is_odd() {
    for (words, expected) in [
        ("a", false),
        ("a else", true),
        ("a else b else c", false),
        ("else a else else b condition trackfree", true),
    ] {
        let Action::Multiple { has_else, .. } = action(&format!("multiple 0 none {words}")) else {
            panic!()
        };
        assert_eq!(has_else, expected, "{words}");
    }
}

#[test]
fn an_event_of_an_unknown_type_is_left_out() {
    let (scenery, faults) =
        read_text("event a gibberish 0 none 1 2 endevent event b getvalues 0 none endevent");
    assert!(
        says(&faults, "unknown type \"gibberish\" of the event \"a\""),
        "{faults:?}"
    );
    assert_eq!(scenery.entries.len(), 2);
}

#[test]
fn values_of_memory_cells() {
    let Action::UpdateValues { values, condition } = action("updatevalues 0 c Some_Text * -2.5") else {
        panic!()
    };
    assert_eq!(values.text.as_deref(), Some("Some_Text"));
    assert_eq!(values.values, [None, Some(-2.5)]);
    assert!(condition.is_empty());
    let Action::AddValues { values, .. } = action("addvalues 0 c * 1 *") else {
        panic!()
    };
    assert_eq!((values.text, values.values), (None, [Some(1.0), None]));

    let copy = |parameters| match action(parameters) {
        Action::CopyValues { source, parts } => (source, parts),
        other => panic!("{other:?}"),
    };
    let all = Parts {
        text: true,
        values: [true, true],
    };
    assert_eq!(copy("copyvalues 0 a source"), (Some("source".into()), all));
    assert_eq!(copy("copyvalues 0 a"), (None, all));
    let some = Parts {
        text: true,
        values: [false, true],
    };
    assert_eq!(copy("copyvalues 0 a source 5"), (Some("source".into()), some));

    assert_eq!(action("whois 0 a"), Action::WhoIs { mask: 7 });
    assert_eq!(action("whois 0 a 17"), Action::WhoIs { mask: 17 });
    assert_eq!(action("logvalues 0 none"), Action::LogValues);
}

/// Where a command stands which is given at a place in an include. Also the faults.
fn command_at(around: &str, place: &str) -> (DVec3, Vec<String>) {
    let (scenery, faults) = read_text(&format!(
        "{around} event e putvalues 0 none {place} SetVelocity 40 0 endevent"
    ));
    let Item::Event(event) = &scenery.entries[0].item else {
        panic!()
    };
    let Action::PutValues { position, .. } = event.action else {
        panic!()
    };
    (position, faults)
}

/// The numbers of `tests/world/test_origin_transform.cpp`.
#[test]
fn a_command_is_turned_scaled_and_moved_with_its_include() {
    for (around, expected) in [
        ("", [0.0, 0.0, -80.0]),
        ("origin 100 5 200", [100.0, 5.0, 120.0]),
        ("origin 100 5 200 rotate 0 90 0", [20.0, 5.0, 200.0]),
        ("origin 100 5 200 rotate 0 180 0", [100.0, 5.0, 280.0]),
        ("origin 100 5 200 rotate 0 180 0 scale 1 1 2", [100.0, 5.0, 360.0]),
    ] {
        let (position, _) = command_at(around, "0 0 -80");
        assert!(
            position.distance(DVec3::from(expected)) < 1e-4,
            "{around}: {position}"
        );
    }
}

/// As `pkp/w28.inc` does: the place of the include once more, where one relative to it belongs.
#[test]
fn a_command_which_gives_the_place_of_its_include_again_is_only_moved_and_told_of() {
    let again = "gives the place of its include once more";
    let turned = "origin 100 5 200 rotate 0 90 0 scale 1 1 2";
    let (position, faults) = command_at(turned, "100 5 200");
    assert_eq!(position, DVec3::new(200.0, 10.0, 400.0));
    assert!(says(&faults, again), "{faults:?}");
    for place in ["0 0 0", "0 0 -80", "10 0 -80"] {
        let (_, faults) = command_at(turned, place);
        assert!(!says(&faults, again), "{place}: {faults:?}");
    }
    // an include within another: its own place, not the sum
    let inner = "origin 100 5 200 origin 10 0 30 rotate 0 90 0";
    let (position, faults) = command_at(inner, "10 0 30");
    assert_eq!(position, DVec3::new(120.0, 5.0, 260.0));
    assert!(says(&faults, again), "{faults:?}");
    assert!(!says(&command_at(inner, "110 5 230").1, again));
    // nothing to tell them by, and nothing wrong
    assert!(!says(&command_at("origin 0 0 0", "0 0 0").1, again));
    assert!(!says(&command_at("", "100 5 200").1, again));
}

#[test]
fn a_file_which_gives_its_place_again_is_told_of_once_with_the_number_of_its_events() {
    let sign = "event (p1) putvalues 0 none (p2) 0 (p3) SetVelocity 40 0 endevent ";
    let include = format!(
        "origin (p2) 0 (p3) {sign}{} endorigin",
        sign.replace("(p1)", "(p1)b")
    );
    let files = [
        (
            "test.scn",
            "include sign.inc a 10 20 end include sign.inc c 30 40 end",
        ),
        ("sign.inc", &include),
    ];
    let (_, faults) = read_files(&files, &Options::default());
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(
        says(&faults, "sign.inc") && says(&faults, "4 \"putvalues\""),
        "{faults:?}"
    );
}

#[test]
fn what_a_command_says() {
    let text = "origin 100 0 10 event e putvalues 0 none 1 2 3 SetVelocity 40 none endevent endorigin";
    let Action::PutValues {
        position,
        command,
        text,
        values,
    } = event(text).action
    else {
        panic!()
    };
    assert_eq!(position, DVec3::new(101.0, 2.0, 13.0));
    assert_eq!(
        (command, &*text, values),
        (Command::SetVelocity, "SetVelocity", [40.0, 0.0])
    );
}

#[test]
fn signs_are_known_by_the_text_of_their_command() {
    let command = |text: &str| match action(&format!("putvalues 0 none 0 0 0 {text} 1 2")) {
        Action::PutValues { command, text, .. } => (command, text.to_string()),
        other => panic!("{other:?}"),
    };
    for (text, expected) in [
        ("RoadVelocity", Command::RoadVelocity),
        ("SectionVelocity", Command::SectionVelocity),
        ("PointVelocity", Command::PointVelocity),
        ("ShuntVelocity", Command::ShuntVelocity),
        ("OutsideStation", Command::OutsideStation),
        ("CabSignal", Command::CabSignal),
        ("SignalAreaEnd", Command::SignalAreaEnd),
        // the case of the letters counts
        ("setvelocity", Command::Other),
        ("Timetable:none", Command::Other),
    ] {
        assert_eq!(command(text), (expected, text.to_owned()));
    }
    let stop = "PassengerStopPoint:Town".to_owned();
    assert_eq!(
        command("PassengerStopPoint:Town"),
        (Command::PassengerStopPoint, stop.clone())
    );
    assert_eq!(
        command("PassengerStopPoint:Town#2"),
        (Command::PassengerStopPoint, stop)
    );
}

#[test]
fn switches_and_tracks() {
    let switch = |state, speed, lag| Action::Switch { state, speed, lag };
    assert_eq!(action("switch 0 s 1"), switch(1, None, None));
    assert_eq!(action("switch 0 s 0 0.5"), switch(0, Some(0.5), None));
    assert_eq!(action("switch 0 s 0 0.5 0.02"), switch(0, Some(0.5), Some(0.02)));
    let delayed = event("event e switch 0 s 1 randomdelay 4 endevent");
    assert_eq!(
        (delayed.action, delayed.random_delay),
        (switch(1, None, None), 4.0)
    );
    assert_eq!(action("trackvel 0 t 30"), Action::TrackVelocity(30.0));
    assert_eq!(action("friction 0 none 0.3"), Action::Friction(0.3));
    assert_eq!(action("visible 0 n 0"), Action::Visible(false));
    assert_eq!(action("visible 0 n 1"), Action::Visible(true));
    assert_eq!(action("voltage 0 p 3300"), Action::Voltage(3300.0));

    let buckle = |parameters| match action(parameters) {
        Action::TrackBuckle(buckle) => buckle,
        other => panic!("{other:?}"),
    };
    assert_eq!(buckle("trackbuckle 0 t 0").amplitude, 0.0);
    let bent = buckle("trackbuckle 0 t 400 18 60 -1");
    assert_eq!(
        (bent.amplitude, bent.length, bent.centre, bent.side),
        (400.0, Some(18.0), Some(60.0), Some(Side::Left))
    );

    assert_eq!(
        action("disconnector 0 d open"),
        Action::Disconnector(DisconnectorState::Open)
    );
    assert_eq!(
        action("disconnector 0 d earthed"),
        Action::Disconnector(DisconnectorState::Earthed)
    );
    let (_, faults) = faulty("event e disconnector 0 d ajar endevent");
    assert!(says(&faults, "found \"ajar\""), "{faults:?}");
}

#[test]
fn sounds_textures_lights_and_texts() {
    assert_eq!(
        action("sound 0 s 1"),
        Action::Sound {
            mode: 1,
            radio_channel: 0
        }
    );
    assert_eq!(
        action("sound 0 s -1 5"),
        Action::Sound {
            mode: -1,
            radio_channel: 5
        }
    );
    let texture = |parameters| match action(parameters) {
        Action::Texture { slot, skin, cell } => (slot, skin.to_string(), cell),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        texture("texture 0 m -2 board none"),
        (2, "board".to_owned(), None)
    );
    assert_eq!(
        texture("texture 0 m 9 board cell"),
        (4, "board".to_owned(), Some("cell".into()))
    );
    let mut lights = [None; 8];
    (lights[0], lights[1], lights[2]) = (Some(1.0), Some(0.0), Some(2.5));
    assert_eq!(action("lights 0 m 1 0 2.5"), Action::Lights(lights));
    let (_, faults) = faulty("event e lights 0 m 1 1 1 1 1 1 1 1 1 1 endevent");
    assert_eq!(faults.len(), 1, "{faults:?}");
    // the text goes on to the end of the event, with the case of its letters
    assert_eq!(
        action("message 0 none Good \"morning, all\""),
        Action::Message("Good morning, all".to_owned())
    );
}

#[test]
fn animations() {
    let animation = |parameters| match action(parameters) {
        Action::Animation(animation) => animation,
        other => panic!("{other:?}"),
    };
    let (submodel, values): (rsz_scenery::Name, _) = ("arm".into(), [0.0, 45.0, 0.0, 20.0]);
    let rotate = Animation::Rotate {
        submodel: submodel.clone(),
        values,
    };
    assert_eq!(animation("animation 0 m rotate Arm 0 45 0 20"), rotate);
    let translate = Animation::Translate {
        submodel: submodel.clone(),
        values,
    };
    assert_eq!(animation("animation 0 m translate Arm 0 45 0 20"), translate);
    let digital = Animation::Digital {
        submodel: submodel.clone(),
        values,
    };
    // not supported, and its author hears so
    let (item, faults) = faulty("event e animation 0 m digital Arm 0 45 0 20 endevent");
    let Item::Event(event) = item else { panic!() };
    assert_eq!(event.action, Action::Animation(digital));
    assert!(
        says(&faults, "\"e\"") && says(&faults, "digital") && says(&faults, "\"arm\""),
        "{faults:?}"
    );
    let file = Animation::File {
        file: "dir/wave.vmd".into(),
        submodel,
        values,
    };
    assert_eq!(animation("animation 0 m dir\\wave.vmd Arm 0 45 0 20"), file);
    assert_eq!(
        animation("animation 0 m clip Open 0.5"),
        Animation::Clip {
            name: "Open".into(),
            pace: 0.5
        }
    );
    assert_eq!(
        animation("animation 0 m channel Door 1"),
        Animation::Channel {
            name: "Door".into(),
            value: 1.0
        }
    );
    // without a number a clip plays at its own pace
    let (item, faults) = faulty("event e animation 0 m clip Open endevent");
    let Item::Event(event) = item else { panic!() };
    assert_eq!(
        event.action,
        Action::Animation(Animation::Clip {
            name: "Open".into(),
            pace: 1.0
        })
    );
    assert_eq!(faults.len(), 1);
}

const OPERATORS: [(&str, Operator); 6] = [
    ("==", Operator::Equal),
    ("!=", Operator::NotEqual),
    ("<", Operator::Less),
    (">", Operator::Greater),
    ("<=", Operator::LessOrEqual),
    (">=", Operator::GreaterOrEqual),
];

#[test]
fn memcompareex_reads_every_pass_operator_and_left_out_value() {
    for (pass_word, pass) in [("all", Pass::All), ("any", Pass::Any), ("none", Pass::None)] {
        for (word, operator) in OPERATORS {
            for used in 0..8 {
                let part = |bit: u32, value: &str| match used & bit {
                    0 => "*".to_owned(),
                    _ => format!("{word} {value}"),
                };
                let text = format!(
                    "memcompareex {pass_word} {} {} {}",
                    part(1, "Zajety_tor"),
                    part(2, "-3.25"),
                    part(4, "1250")
                );
                let expected = Comparison {
                    pass,
                    text: (used & 1 != 0).then(|| (operator, "Zajety_tor".into())),
                    values: [
                        (used & 2 != 0).then_some((operator, -3.25)),
                        (used & 4 != 0).then_some((operator, 1250.0)),
                    ],
                };
                assert_eq!(condition(&text).cells, expected, "{text}");
            }
        }
    }
    let mixed = condition("memcompareex any != Blokada >= 1 < 2.5").cells;
    assert_eq!(mixed.pass, Pass::Any);
    assert_eq!(mixed.text, Some((Operator::NotEqual, "Blokada".into())));
    assert_eq!(
        mixed.values,
        [Some((Operator::GreaterOrEqual, 1.0)), Some((Operator::Less, 2.5))]
    );
}

#[test]
fn the_old_memcompare_asks_for_equality() {
    let cells = condition("memcompare Wolny * 3").cells;
    assert_eq!(cells.pass, Pass::All);
    assert_eq!(cells.text, Some((Operator::Equal, "Wolny".into())));
    assert_eq!(cells.values, [None, Some((Operator::Equal, 3.0))]);
}

#[test]
fn the_other_conditions() {
    let all = condition("trackoccupied trackfree probability 0.25 memcompareex none <= 3 * > -1.5");
    assert!(all.tracks_occupied && all.tracks_free);
    assert_eq!(all.probability, Some(0.25));
    assert_eq!(all.cells.pass, Pass::None);
    assert_eq!(all.cells.text, Some((Operator::LessOrEqual, "3".into())));
    assert_eq!(all.cells.values, [None, Some((Operator::Greater, -1.5))]);
    assert_eq!(condition("propability 0.5").probability, Some(0.5));
    let Action::Multiple {
        children, condition, ..
    } = action("multiple 0 t a b condition trackfree")
    else {
        panic!()
    };
    assert!(children.len() == 2 && condition.tracks_free);
}

#[test]
fn an_unknown_word_in_a_condition_is_told_and_skipped() {
    // a name after trackfree: the test takes the targets of the event, the name is skipped
    let (item, faults) = faulty("event e updatevalues 0 c * * * condition trackfree SomeTrack endevent");
    let Item::Event(event) = item else { panic!() };
    let Action::UpdateValues { condition, .. } = event.action else {
        panic!()
    };
    assert!(condition.tracks_free && !condition.tracks_occupied && condition.cells.is_empty());
    assert_eq!(faults.len(), 1);
    assert!(says(&faults, "unknown word \"sometrack\""), "{faults:?}");
}

#[test]
fn comparisons() {
    let holds = |text: &str, cell: &str, values| condition(text).cells.holds(cell, values);
    assert!(holds("memcompare Wolny * *", "Wolny", [0.0; 2]));
    assert!(!holds("memcompare Wolny * *", "Wolny2", [0.0; 2]));
    assert!(holds("memcompare Wol* * *", "Wolny2", [0.0; 2]));
    assert!(!holds("memcompare Wol* 1 *", "Wolny2", [0.0; 2]));
    assert!(holds("memcompareex any == x > 1 > 1", "y", [0.0, 2.0]));
    assert!(!holds("memcompareex none == x > 1 > 1", "y", [0.0, 2.0]));
    assert!(holds("memcompareex none == x > 1 > 1", "y", [0.0, 1.0]));
}
