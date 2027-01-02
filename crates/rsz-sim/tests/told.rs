// SPDX-License-Identifier: MPL-2.0
//! What a run in test mode tells in the log of switches, tracks and events, in the words of the original.

use std::path::Path;
use std::sync::Arc;

use rsz_record::trial::TestOptions;
use rsz_sim::trial::{TrialConfig, run_scenery};
use rsz_vfs::{Layer, LayerSource, Vfs};

const WAGON: &str = include_str!("fixtures/steam/wagon.fiz");
const SCRIPT: &str =
    "eu07.events.event_create('throw', 0, 0, function() eu07.events.writelog('the script ran') end)";

/// A line with a switch to a side track, a wagon running towards it, and a track with a stop at its end.
fn scenery(events: &str) -> String {
    let straight = |name: &str, [x, z]: [f64; 2], [to_x, to_z]: [f64; 2], more: &str| {
        format!(
            "node -1 0 {name} track normal 100 1.435 0.15 25 20 0 flat unvis
            {x} 0 {z} 0 0 0 0 0 0 0 {to_x} 0 {to_z} 0 0 {more} endtrack\n"
        )
    };
    let mut text = String::from("time 10:00 6:00 19:30 endtime\n");
    text += &straight("before", [0.0, 0.0], [0.0, 100.0], "");
    text += "node -1 0 points track switch 33.23 1.435 0.15 25 20 0 flat unvis
        0 0 100 0 0 0 0 0 0 0 0 0 133.23 0 0
        0 0 100 0 0 0 11.07 -1.2223 0 -11 1.8349 0 133.1295 0 300 eventall1 throw eventall2 throw endtrack\n";
    text += &straight("main", [0.0, 133.23], [0.0, 533.0], "");
    text += &straight("side", [1.8349, 133.1295], [32.0, 733.0], "");
    text += &straight("stub", [200.0, 0.0], [200.0, 100.0], "");
    text += events;
    text += "FirstInit
        trainset none before 60 36
        node -1 0 runner dynamic a none wagon 0 nobody 0 0 enddynamic
        endtrainset\n";
    text
}

/// The log of twelve seconds. The bogies of the wagon are 14 m apart.
fn log(events: &str, ini: &[&str]) -> String {
    let folder = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let path = folder.path().join(Path::new(path));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("scenery/line.scn", &scenery(events));
    write("scenery/line.lua", SCRIPT);
    let wagon = WAGON.replace(" Ad=0 ", " Ad=14 ");
    assert_ne!(wagon, WAGON);
    write("dynamic/a/wagon.fiz", &wagon);
    write("dynamic/a/wagon.mmd", "models: wagon.t3d\nendmodels\n");
    let layer = Layer::scan(LayerSource::installation(folder.path())).unwrap();
    let config = TrialConfig {
        scenery: "line.scn".into(),
        options: TestOptions {
            enabled: true,
            timeout: Some(12.0),
            wall_timeout: Some(120.0),
            no_assets: true,
        },
        ini: ini.iter().map(|line| (*line).to_owned()).collect(),
        physics_log: false,
        black_box: false,
        ..TrialConfig::default()
    };
    run_scenery(Vfs::new(vec![Arc::new(layer)]).unwrap(), &config).log
}

#[track_caller]
fn has(log: &str, words: &str) {
    assert!(log.contains(words), "no \"{words}\" in\n{log}");
}

#[test]
fn a_wagon_over_a_switch_thrown_under_it_runs_forked() {
    // as the front bogie is on the switch and the rear one isn't yet
    let throw = |way: u8| {
        format!(
            "event throw multiple 0 none none endevent\nevent onstart_throw switch 5.1 points {way} endevent\n"
        )
    };
    let told = log(&throw(1), &["physics.derailment monitor"]);
    has(
        &told,
        "Switch \"points\" thrown under runner: running forked, its rear bogie took way 1, the front one way 0",
    );
    has(
        &told,
        "derailment monitor: runner derailed running forked, its bogies on the two ways of switch \"points\"",
    );
    assert!(!told.contains("Bad driving"), "{told}");

    let physical = log(&throw(1), &["physics.derailment new"]);
    has(
        &physical,
        "Bad driving: runner derailed running forked, its bogies on the two ways of switch \"points\"",
    );
    assert!(!physical.contains("derailment monitor"), "{physical}");

    let without = log(&throw(0), &[]);
    assert!(!without.contains("running forked"), "{without}");
}

#[test]
fn events_tell_what_they_buckle_and_which_command_they_give() {
    let events = "event throw multiple 0 none bend order endevent
        event bend trackbuckle 0 main 30 endevent
        event order putvalues 0 none 0 0 0 Crew:nobody 1 2.5 endevent\n";
    let told = log(events, &[]);
    has(&told, "Track \"main\" buckled (event bend): 30 mm to the ");
    has(&told, "Type: PutValues - [Crew:nobody] [1.00] [2.50]");
}

#[test]
fn the_start_tells_of_buffer_stops_and_zones_as_they_are_set() {
    let none = "event throw updatevalues 0 none none 0 0 endevent\n";
    let flank = "flank contacts: the fouling zones of 1 switches";
    let roads = "road collisions: the crossing zones of 0 level crossings and 0 crossings of roads";
    let told = log(none, &["physics.collisions new", "physics.collisions.road yes"]);
    has(&told, flank);
    has(&told, roads);
    let old = log(none, &["physics.collisions old", "physics.bufferstops off"]);
    for words in [flank, roads, "bufferstop:"] {
        assert!(!old.contains(words), "{old}");
    }
}

#[test]
fn a_script_beside_the_scenery_is_found() {
    let told = log("lua line.lua\n", &[]);
    has(&told, "the script ran");
    assert!(!told.contains("not found"), "{told}");
}
