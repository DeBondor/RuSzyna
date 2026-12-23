// SPDX-License-Identifier: MPL-2.0

use std::collections::HashSet;

use rsz_text::{Diagnostics, encode_1250};
use rsz_vfs::UserDir;

use super::*;
use crate::library::{EndFacts, Facts, Traction, Train};
use crate::text::Level;

fn end(connections: u32, control: &str) -> EndFacts {
    EndFacts {
        connections,
        control: control.to_owned(),
        coupler: "screw".to_owned(),
    }
}

fn library() -> Library {
    let engine = |traction, control: &str| Facts {
        mass: 80_000.0,
        length: 16.0,
        max_speed: 125.0,
        power: 2000.0,
        powered: true,
        traction,
        rail: true,
        brake_settings: 0b0111,
        front: end(0x7f, control),
        rear: end(0x7f, control),
        ..Facts::default()
    };
    let wagon = Facts {
        mass: 20_000.0,
        length: 14.0,
        max_speed: 100.0,
        rail: true,
        loads: vec!["coal".to_owned()],
        max_load: 60.0,
        brake_settings: 0b0011,
        front: end(0x3, ""),
        rear: end(0x23, ""),
        ..Facts::default()
    };
    let half = Facts {
        front: end(0x7f, "unit"),
        rear: end(0xff, "unit"),
        ..engine(Traction::Electric, "")
    };
    let car = Facts {
        rail: false,
        ..wagon.clone()
    };
    Library::made_up(
        vec![
            ("made/electric", engine(Traction::Electric, "one")),
            ("made/diesel", engine(Traction::Diesel, "one")),
            ("made/plain_e", engine(Traction::Electric, "")),
            ("made/plain_d", engine(Traction::Diesel, "")),
            ("made/other", engine(Traction::Electric, "two")),
            ("made/wagon", wagon),
            ("made/half", half),
            ("made/car", car),
        ],
        &[("coal", 1000.0), ("people", 80.0)],
    )
}

fn car(model: &str, name: &str) -> Car {
    Car {
        name: name.to_owned(),
        folder: "Made".to_owned(),
        model: model.to_owned(),
        ..Car::default()
    }
}

fn keys<'n>(notices: impl IntoIterator<Item = &'n crate::text::Notice>) -> Vec<&'n str> {
    notices
        .into_iter()
        .map(|notice| notice.message.key.as_str())
        .collect()
}

#[test]
fn two_ends_have_in_common_what_both_have() {
    let library = library();
    let mut cars = [car("electric", "a"), car("wagon", "b"), car("wagon", "c")];
    couple(&mut cars, &library, false);
    assert_eq!(cars.each_ref().map(|car| car.coupling), [0x3, 0x3, 0]);
    // the rear of a wagon has the main pipe, and turned round it looks at the engine
    cars[1].turned = true;
    couple(&mut cars, &library, false);
    assert_eq!(cars.each_ref().map(|car| car.coupling), [0x23, 0x3, 0]);

    cars[0].coupling = 0x2b;
    let joint = joint(&cars, 0, &library).unwrap();
    assert_eq!((joint.possible, joint.suggested), (0x23, 0x23));
    assert_eq!(keys(&joint.notices), ["coupling.impossible"]);
    assert!(
        joint.notices[0].message.en.contains("high voltage"),
        "{}",
        joint.notices[0].message.en
    );
    // what is possible stays when it's asked for, what isn't is chosen anew
    cars[1].coupling = 0x1;
    couple(&mut cars, &library, true);
    assert_eq!(cars.each_ref().map(|car| car.coupling), [0x23, 0x1, 0]);
}

/// `TTrain::CompatibleCoupling`: eu07/maszyna#520
#[test]
fn engines_of_other_kinds_do_not_work_in_multiple() {
    let library = library();
    let check = |one: &str, other: &str| {
        let mut cars = [car(one, "a"), car(other, "b")];
        cars[0].coupling = 0x7;
        let joint = joint(&cars, 0, &library).unwrap();
        (
            joint.suggested & Coupling::CONTROL != 0,
            keys(&joint.notices).join(" "),
        )
    };
    assert_eq!(check("electric", "electric"), (true, String::new()));
    assert_eq!(check("electric", "diesel"), (true, String::new()));
    assert_eq!(
        check("electric", "other"),
        (false, "coupling.other_control".to_owned())
    );
    assert_eq!(
        check("plain_e", "plain_d"),
        (false, "coupling.other_engines".to_owned())
    );
    assert_eq!(check("plain_e", "plain_e"), (true, String::new()));
}

#[test]
fn figures_of_a_train() {
    let library = library();
    let mut cars = [car("electric", "a"), car("wagon", "b"), car("wagon", "c")];
    cars[0].crew = Crew::Front;
    cars[1].load = Some(Cargo {
        kind: "Coal".to_owned(),
        count: 50,
    });
    couple(&mut cars, &library, false);
    let report = check(&cars, &library);
    assert_eq!(
        (report.mass, report.load, report.pulled),
        (120_000.0, 50_000.0, 90_000.0)
    );
    assert_eq!(
        (report.length, report.max_speed, report.power),
        (44.0, Some(100.0), 2000.0)
    );
    assert_eq!((report.worst(), report.joints.len()), (None, 2));
}

#[test]
fn what_is_wrong_with_a_train() {
    let library = library();
    let of_car = |change: &dyn Fn(&mut Car)| {
        let mut wagon = car("wagon", "a");
        change(&mut wagon);
        keys(&check(&[wagon], &library).cars[0].notices).join(" ")
    };
    let load = |kind: &str, count| {
        Some(Cargo {
            kind: kind.to_owned(),
            count,
        })
    };
    assert_eq!(of_car(&|car| car.load = load("coal", 61)), "train.overloaded");
    assert_eq!(of_car(&|car| car.load = load("sand", 1)), "train.other_load");
    assert_eq!(of_car(&|car| car.load = load("pantstate", 1)), "");
    assert_eq!(
        of_car(&|car| car.parameters = Some("BR".to_owned())),
        "train.no_brake_setting"
    );
    assert_eq!(
        of_car(&|car| car.model = "gone".to_owned()),
        "train.unknown_vehicle"
    );
    assert_eq!(of_car(&|car| car.model = "car".to_owned()), "train.not_rail");
    assert_eq!(
        of_car(&|car| car.crew = Crew::Front),
        "train.driver_without_engine"
    );

    assert_eq!(keys(&check(&[], &library).notices), ["train.empty"]);
    let twice = [car("wagon", "a"), car("wagon", "A")];
    let report = check(&twice, &library);
    assert_eq!(
        keys(&report.notices),
        ["train.same_name", "train.no_driver", "train.no_engine"]
    );
    assert_eq!(keys(&report.joints[0].notices), ["coupling.none"]);
    assert_eq!(report.worst(), Some(Level::Fault));
}

#[test]
fn a_unit_is_turned_as_a_whole() {
    let library = library();
    let mut cars = vec![
        car("electric", "a"),
        car("half", "b1"),
        car("half", "b2"),
        car("wagon", "c"),
    ];
    cars[2].turned = true;
    cars[1].crew = Crew::Front;
    couple(&mut cars, &library, false);
    assert_eq!(cars[1].coupling, 0xff);
    assert_eq!(units(&cars), [0..1, 1..3, 3..4]);
    turn(&mut cars, 1..3, &library);
    let names: Vec<_> = cars.iter().map(|car| (car.name.as_str(), car.turned)).collect();
    assert_eq!(names, [("a", false), ("b2", false), ("b1", true), ("c", false)]);
    assert_eq!((cars[1].coupling, cars[2].crew.clone()), (0xff, Crew::Rear));
    assert_eq!(cars[0].coupling & 0x3, 0x3);
    turn(&mut cars, 3..9, &library);
    turn(&mut cars, 0..0, &library);
}

#[test]
fn names_are_never_given_twice() {
    let taken = HashSet::from(["ep07-1".to_owned()]);
    assert_eq!(free_name("EP07-1", &taken), "EP07-1_1");
    assert_eq!(free_name("a skin", &taken), "a_skin");
    let mut cars = [car("wagon", ""), car("wagon", "x"), car("wagon", "X")];
    name_all(&mut cars, taken);
    assert_eq!(
        cars.each_ref().map(|car| car.name.as_str()),
        ["wagon", "x", "X_1"]
    );
}

fn train(file: &str, lines: (u32, u32)) -> Train {
    Train {
        file: file.to_owned(),
        lines,
        timetable: Some("express".to_owned()),
        track: "t1".to_owned(),
        offset: 12.5,
        velocity: 30.0,
        ..Train::default()
    }
}

fn some_cars() -> Vec<Car> {
    let mut cars = vec![
        car("electric", "Loco 1"),
        car("half", "h1"),
        car("half", "h2"),
        car("wagon", "w"),
    ];
    cars[0].crew = Crew::Front;
    cars[0].coupling = 0x23;
    cars[0].skin = Some("e-1".to_owned());
    cars[0].parameters = Some("BG.TA".to_owned());
    cars[1].coupling = 0xff;
    cars[2].turned = true;
    cars[2].coupling = 0x3;
    cars[2].gap = 0.25;
    cars[3].load = Some(Cargo {
        kind: "coal".to_owned(),
        count: 7,
    });
    cars[3].destination = Some("Old Town".to_owned());
    cars[3].coupling = 0x3;
    cars
}

/// What is written is read again by the reader of the game.
#[test]
fn a_changed_train_is_read_as_it_was_meant() {
    let scenario = "//$n Zażółć\ntime 10:30 6:00 18:00 endtime include maps/x.inc a end\n  TrainSet none t1 12.5 30 //$ kept\n\
        //$o The train\nnode -1 0 old dynamic made/x none x 0 headdriver 0 0 enddynamic\n EndTrainset FirstInit\nlast\n";
    let scenario = encode_1250(scenario);
    let train = train("a.scn", (3, 6));
    let place = TrainPlace {
        file: "A.scn".to_owned(),
        lines: (3, 6),
    };
    let written = with_train(
        &scenario,
        "a.scn",
        &place,
        None,
        &train_text(&train, &some_cars()),
    )
    .unwrap();
    let text = rsz_text::decode(&written);
    assert!(
        text.contains("Zażółć") && text.contains("//$o The train") && text.contains("FirstInit\nlast"),
        "{text}"
    );
    assert!(!text.contains(" old "), "{text}");

    let header = rsz_scenery::read_header(&written, "a.scn", &Diagnostics::default());
    let [trainset] = &header.trainsets[..] else {
        panic!("{:#?}", header.trainsets);
    };
    assert_eq!(
        (trainset.name.as_ref(), trainset.offset, trainset.velocity),
        ("express", 12.5, 30.0)
    );
    assert_eq!(trainset.description.as_deref(), Some("The train"));
    let read: Vec<_> = trainset
        .vehicles
        .iter()
        .map(|one| {
            (
                one.node.name.as_deref().unwrap_or_default().to_owned(),
                one.offset,
                one.turned,
                one.coupling,
                one.driver.to_string(),
            )
        })
        .collect();
    let row = |name: &str, turned, coupling, driver: &str| {
        (name.to_owned(), 0.0, turned, coupling, driver.to_owned())
    };
    let expected = [
        row("loco_1", false, 0x23, "headdriver"),
        row("h1", false, 0xff, "nobody"),
        row("h2", true, 0x3, "nobody"),
        row("w", false, 0, "nobody"),
    ];
    let lower: Vec<_> = read
        .into_iter()
        .map(|one| (one.0.to_lowercase(), one.1, one.2, one.3, one.4))
        .collect();
    assert_eq!(lower, expected);
    let last = &trainset.vehicles[3];
    assert_eq!(
        last.load.as_ref().map(|load| (load.kind.to_string(), load.count)),
        Some(("coal".to_owned(), 7))
    );
    assert_eq!(
        last.destination.as_ref().map(|text| text.to_lowercase()),
        Some("old_town".to_owned())
    );
    assert_eq!(
        trainset.vehicles[0]
            .parameters
            .as_ref()
            .map(|text| text.to_uppercase()),
        Some("BG.TA".to_owned())
    );
}

#[test]
fn a_train_of_an_included_file() {
    let scenario = b"a // include maps/t.scm end\ninclude maps\\T.scm end include maps/other.scm end\r\nb";
    let include = b"x\ntrainset none t 0 0\nendtrainset\ny";
    let place = TrainPlace {
        file: "maps/t.scm".to_owned(),
        lines: (2, 3),
    };
    let written = with_train(scenario, "a.scn", &place, Some(include), "NEW\n").unwrap();
    let text = String::from_utf8(written).unwrap();
    assert_eq!(
        text,
        "a // include maps/t.scm end\n\nx\nNEW\n\ny\n include maps/other.scm end\r\nb"
    );
    // something has changed since the list was made
    for lines in [(1, 3), (2, 9), (0, 0), (3, 2)] {
        let place = TrainPlace {
            lines,
            ..place.clone()
        };
        assert!(
            with_train(scenario, "a.scn", &place, Some(include), "NEW\n").is_err(),
            "{lines:?}"
        );
    }
    assert!(with_train(scenario, "a.scn", &place, None, "NEW\n").is_err());
    assert!(with_train(b"nothing", "a.scn", &place, Some(include), "NEW\n").is_err());
}

#[test]
fn kept_trains() {
    let folder = tempfile::tempdir().unwrap();
    let kept = Compositions::open(UserDir::open(&folder.path().join("trains"), &[]).unwrap());
    assert!(kept.list().is_empty());
    let first = kept.save("Zażółć 1", &some_cars()).unwrap();
    let second = kept.save("zażółć 2", &some_cars()[..1]).unwrap();
    assert_eq!([&first.id, &second.id], ["train-zazolc-1", "train-zazolc-2"]);
    assert_eq!(kept.get(&first.id).unwrap().cars, some_cars());
    // the same name again replaces it
    assert_eq!(kept.save(" ZAŻÓŁĆ 1", &[]).unwrap().id, first.id);
    assert_eq!(kept.list().len(), 2);
    kept.remove(&first.id).unwrap();
    assert!(
        kept.remove(&first.id).is_err() && kept.get("../../secret").is_err() && kept.save(" ", &[]).is_err()
    );
    std::fs::write(folder.path().join("trains/broken.json"), "{").unwrap();
    assert_eq!(kept.list(), [second]);
}

proptest::proptest! {
    #[test]
    fn changing_garbage_does_no_harm(text in ".{0,200}", first in 0_u32..6, last in 0_u32..6, file in "[ab.]{0,3}") {
        let place = TrainPlace { file, lines: (first, last) };
        let _ = with_train(text.as_bytes(), "a.", &place, Some(text.as_bytes()), "trainset");
    }

    #[test]
    fn a_word_is_one_word(text in ".{0,30}") {
        let word = change::word(&text);
        proptest::prop_assert!(!word.is_empty() && !word.contains("//") && word.split_whitespace().count() == 1);
    }
}
