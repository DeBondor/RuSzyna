// SPDX-License-Identifier: MPL-2.0
//! Vehicles and trainsets.

use std::collections::HashMap;

use rsz_scenery::{Item, Options, PERMANENT_COUPLING, Trainset, Vehicle};

use crate::{faulty, item, read_files, read_text, says};

fn trainset(text: &str) -> Trainset {
    match item(text) {
        Item::Trainset(trainset) => *trainset,
        other => panic!("{other:?}"),
    }
}

/// A vehicle of a trainset by what follows its definition.
fn vehicle(rest: &str) -> Vehicle {
    let text =
        format!("trainset t tr 0 0 node -1 0 V dynamic Dir\\Sub skin Def {rest} enddynamic endtrainset");
    trainset(&text).vehicles.remove(0)
}

#[test]
fn a_trainset() {
    let text = "trainset Name Track 12.5 30\nassignment pl \"Do the work\" en \"work, please\" endassignment\n\
        node -1 0 A dynamic Dir\\Sub none Def 0 headdriver 3.ab 0 enddynamic\n\
        node -1 0 B dynamic dir skin def2 1.5 nobody 3 10 Coal enddynamic\n endtrainset";
    let trainset = trainset(text);
    assert_eq!(
        (
            &*trainset.name,
            &*trainset.track,
            trainset.offset,
            trainset.velocity
        ),
        ("name", "track", 12.5, 30.0)
    );
    assert!(!trainset.reversed);
    assert_eq!(trainset.lines, (1, 5));
    let assignments: Vec<_> = trainset
        .assignments
        .iter()
        .map(|a| (&*a.language, a.text.as_str()))
        .collect();
    assert_eq!(assignments, [("pl", "Do the work"), ("en", "work, please")]);
    let [first, second] = &trainset.vehicles[..] else {
        panic!()
    };
    assert_eq!(
        (&*first.folder, first.skin.as_deref(), &*first.definition),
        ("dir/sub", None, "def")
    );
    assert_eq!(
        (&*first.driver, first.coupling, first.parameters.as_deref()),
        ("headdriver", 3, Some("ab"))
    );
    assert_eq!(
        (first.offset, first.own_track.clone(), first.load.clone()),
        (0.0, None, None)
    );
    // too far from the vehicle behind it to be coupled
    assert_eq!(
        (second.offset, second.coupling, second.uncoupled()),
        (1.5, 0, true)
    );
    let load = second.load.as_ref().expect("it is loaded");
    assert_eq!((load.count, &*load.kind), (10, "coal"));
    assert_eq!(second.at.1, 4);
}

#[test]
fn couplings_loads_and_destinations() {
    assert_eq!(vehicle("0 nobody -7 0").coupling, 7 | PERMANENT_COUPLING);
    assert_eq!(vehicle("0.4 nobody 3 0").coupling, 3);
    let turned = vehicle("-1 nobody 3 0");
    assert_eq!((turned.offset, turned.turned, turned.coupling), (0.0, true, 3));
    // a load of none has no name
    assert_eq!(vehicle("0 nobody 3 0").load, None);
    let destination = vehicle("0 nobody 3 5 people destination Town extra words");
    assert_eq!(destination.destination.as_deref(), Some("town"));
    assert_eq!(destination.load.map(|load| load.count), Some(5));
    // without the count of a load
    assert_eq!(vehicle("0 nobody 3").load, None);
}

#[test]
fn a_word_too_many_does_not_swallow_the_next_vehicle() {
    // the original takes "enddynamic" for the destination, and the next vehicle goes with it
    let text = "trainset t tr 0 0 node -1 0 a dynamic d s v 0 nobody 40 L0 0 enddynamic node -1 0 b dynamic d s v 0 nobody 0 0 enddynamic endtrainset";
    let (item, faults) = faulty(text);
    let Item::Trainset(trainset) = item else { panic!() };
    assert_eq!(trainset.vehicles.len(), 2);
    assert!(says(&faults, "a word too many"), "{faults:?}");
}

#[test]
fn a_vehicle_of_no_trainset() {
    let Item::Vehicle(vehicle) =
        item("node 500 0 Car dynamic cars skin car Track_1 25 nobody 60 0 enddynamic")
    else {
        panic!()
    };
    let own = vehicle.own_track.as_ref().expect("it says where it is");
    assert_eq!(
        (&*own.track, own.velocity, vehicle.offset),
        ("track_1", 60.0, 25.0)
    );
    assert_eq!(vehicle.node.range_max, 500.0);
}

const VEHICLE: &str = "node -1 0 a dynamic d s v 0 nobody 0 0 enddynamic";

#[test]
fn faults_of_trainsets() {
    let reversed = trainset(&format!("trainset t tr 0 0 reversed {VEHICLE} endtrainset"));
    assert!(reversed.reversed);
    for (text, trainsets, fault) in [
        (
            format!("trainset t tr 0 0 {VEHICLE} reversed endtrainset"),
            1,
            "\"reversed\" belongs after",
        ),
        (
            format!("trainset t tr 0 0 {VEHICLE} trainset u tr 0 0 {VEHICLE} endtrainset"),
            2,
            "before the previous one ends",
        ),
        (format!("trainset t tr 0 0 {VEHICLE}"), 1, "no \"endtrainset\""),
        ("trainset t tr 0 0 endtrainset".to_owned(), 0, "without vehicles"),
        ("endtrainset".to_owned(), 0, "without a \"trainset\""),
        (
            "assignment pl text endassignment".to_owned(),
            0,
            "outside of a trainset",
        ),
    ] {
        let (scenery, faults) = read_text(&text);
        let found = scenery
            .items(|item| matches!(item, Item::Trainset(_)).then_some(()))
            .count();
        assert_eq!(found, trainsets, "{text}");
        assert!(says(&faults, fault), "{text}: {faults:?}");
    }
}

#[test]
fn the_launcher_can_change_a_trainset() {
    let text = format!(
        "FirstInit\ntrainset t tr 0 0\n{VEHICLE}\nendtrainset\ntrainset other tr 0 0 {VEHICLE} endtrainset"
    );
    let changed = format!("trainset mine tr 5 0 {VEHICLE} {VEHICLE} endtrainset");
    let read = |changed: &str| {
        let options = Options {
            trainsets: HashMap::from([(2, changed.to_owned())]),
            ..Options::default()
        };
        let (scenery, faults) = read_files(&[("test.scn", &text)], &options);
        assert_eq!(faults, Vec::<String>::new());
        let trainsets = scenery.items(|item| match item {
            Item::Trainset(trainset) => Some((trainset.name.to_string(), trainset.vehicles.len())),
            _ => None,
        });
        trainsets.collect::<Vec<_>>()
    };
    assert_eq!(read(&changed), [("mine".to_owned(), 2), ("other".to_owned(), 1)]);
    // or take it out
    assert_eq!(read(""), [("other".to_owned(), 1)]);
}
