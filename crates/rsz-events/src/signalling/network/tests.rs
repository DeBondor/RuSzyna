// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_signalling_network.cpp

use super::*;
use crate::signalling::{Intent, PolishSignals, SignalKind, SpeedLimit};

fn light(name: &str, kind: SignalKind, lamps: &str) -> SignalDefinition {
    let head = Head {
        shunting: kind == SignalKind::Main,
        ..Head::new(kind, lamps)
    };
    SignalDefinition::new(name, head)
}

fn proceed(speed: SpeedLimit) -> SignalRequest {
    Intent::proceed(speed).into()
}

fn shown<'a>(signals: &'a SignalNetwork, name: &str) -> &'a str {
    &signals.find(name).unwrap().shown.name
}

fn cell(command: &str, first: f64, second: f64) -> Option<SignalCell> {
    Some(SignalCell::new(command, first, second))
}

fn referring(name: &str, kind: SignalKind, lamps: &str, to: &str) -> SignalDefinition {
    SignalDefinition {
        refers_to: to.into(),
        ..light(name, kind, lamps)
    }
}

/// An entry A with its warning disc and its repeater, and the exit B after it. `next` is the signal A names, if any.
fn station(next: &str) -> SignalNetwork<'static> {
    let mut signals = SignalNetwork::new(&PolishSignals);
    // the disc before the signal it belongs to, as a scenery may have them
    assert!(signals.add(referring("ToA", SignalKind::Distant, "zp", "A")));
    assert!(signals.add(referring("A", SignalKind::Main, "zpcpb", next)));
    assert!(signals.add(light("B", SignalKind::Main, "zpcpb")));
    assert!(signals.add(referring("IA", SignalKind::Repeater, "pzb", "A")));
    signals
}

fn names(changed: &[Name]) -> Vec<&str> {
    let mut names: Vec<&str> = changed.iter().map(|name| &**name).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_signal_follows_the_one_it_names_and_its_disc_and_repeater_follow_it() {
    let mut signals = station("B");
    let all = |signals: &SignalNetwork| ["A", "ToA", "IA"].map(|name| shown(signals, name).to_owned());
    assert_eq!(all(&signals), ["S1", "Os1", "Sp1"]);
    assert!(signals.ask("A", proceed(SpeedLimit::Kmh(40)), 0.0));
    assert_eq!(all(&signals), ["S13", "Os4", "Sp4"]);
    assert!(signals.ask("B", proceed(SpeedLimit::Line), 1.0));
    assert_eq!(shown(&signals, "A"), "S10");
    assert!(signals.ask("B", proceed(SpeedLimit::Kmh(40)), 2.0));
    assert_eq!(shown(&signals, "A"), "S12");
    assert!(signals.ask("B", SignalRequest::default(), 3.0));
    assert_eq!(shown(&signals, "A"), "S13");
}

#[test]
fn a_head_which_does_not_tell_of_the_next_signal_is_not_held_at_stop_by_it() {
    let mut signals = station("");
    // the exit without an orange lamp, as ss3zcbi: it can't show S5
    let mut exit = referring("E", SignalKind::Main, "zcb", "B");
    exit.head.dependent_on_next = false;
    signals.add(exit);
    assert_eq!(shown(&signals, "B"), "S1");
    assert!(signals.ask_by_alias("E", "s2", 0.0));
    assert_eq!(shown(&signals, "E"), "S2");
    assert!(signals.ask("E", proceed(SpeedLimit::Line), 1.0));
    assert_eq!(shown(&signals, "E"), "S2");
    assert!(signals.ask("B", proceed(SpeedLimit::Line), 2.0));
    assert_eq!(shown(&signals, "E"), "S2");
}

#[test]
fn the_events_of_the_templates_ask_for_their_aspect_and_for_an_intent_where_the_signal_names_another() {
    let mut signals = station("");
    assert!(signals.ask_by_alias("A", "s10", 0.0));
    assert_eq!(shown(&signals, "A"), "S10");
    assert_eq!(signals.cell("A"), cell("SetVelocity", 40.0, -1.0));
    assert_eq!(signals.cell("ToA"), cell("SetProximityVelocity", 500.0, 40.0));
    assert_eq!(signals.cell("IA"), None);
    // whatever B shows, as A doesn't name it
    assert!(signals.ask_by_alias("B", "s2", 0.0));
    assert_eq!(shown(&signals, "A"), "S10");

    // it names B, at stop
    let mut named = station("B");
    assert!(named.ask_by_alias("A", "s10", 0.0));
    assert_eq!(shown(&named, "A"), "S13");
    assert_eq!(named.cell("A"), cell("SetVelocity", 40.0, 0.0));
    assert!(named.ask_by_alias("A", "s2", 1.0));
    assert_eq!(shown(&named, "A"), "S5");
    // no aspect of a signal, one it has no stripe for, and no such signal: it stays at what it showed
    for (name, event) in [("A", "dzwiek"), ("A", "s10a"), ("C", "s2")] {
        assert!(!signals.ask_by_alias(name, event, 2.0));
    }
    assert_eq!(shown(&signals, "A"), "S10");
}

#[test]
fn a_signal_naming_one_which_is_not_there_shows_what_its_event_asks_for() {
    let mut signals = station("missing");
    assert!(signals.ask_by_alias("A", "s2", 0.0));
    assert_eq!((shown(&signals, "A"), shown(&signals, "ToA")), ("S2", "Os2"));
}

#[test]
fn the_speed_of_the_shunting_goes_into_the_cell_and_the_signal_before_announces_the_stop() {
    let mut signals = station("B");
    assert!(signals.ask("A", proceed(SpeedLimit::Line), 0.0));
    assert!(signals.ask_by_alias("B", "ms2", 0.0));
    assert_eq!(signals.cell("B"), cell("ShuntVelocity", 25.0, 0.0));
    assert_eq!(shown(&signals, "A"), "S5");
    signals.take_changed();
    // the aspect is the same and the cell isn't
    assert!(signals.ask_by_alias("B", "m40", 1.0));
    assert_eq!(signals.cell("B"), cell("ShuntVelocity", 40.0, 0.0));
    assert_eq!(names(&signals.take_changed()), ["B"]);
    assert!(signals.take_changed().is_empty());
}

#[test]
fn signals_of_the_block_naming_each_other_follow_what_is_asked_of_one_on_a_loop_too() {
    let mut signals = SignalNetwork::new(&PolishSignals);
    const NAMES: [&str; 5] = ["1", "2", "3", "4", "5"];
    for (name, next) in NAMES.iter().zip(NAMES.iter().cycle().skip(1)) {
        let mut block = referring(name, SignalKind::Block, "zcp", next);
        block.head.four_aspect_block = true;
        assert!(signals.add(block));
    }
    for name in NAMES {
        assert!(signals.ask(name, proceed(SpeedLimit::Line), 0.0));
    }
    let line = |signals: &SignalNetwork| NAMES.map(|name| shown(signals, name).to_owned());
    assert_eq!(line(&signals), ["S2"; 5]);
    assert!(signals.ask("4", SignalRequest::default(), 1.0));
    assert_eq!(line(&signals), ["S2", "S3", "S5", "S1", "S2"]);
    assert_eq!(signals.cell("4"), cell("SetVelocity", 0.0, 20.0));
    assert_eq!(signals.cell("2"), cell("SetVelocity", -1.0, 100.0));
    assert!(signals.ask("5", SignalRequest::default(), 2.0));
    assert!(signals.ask("4", proceed(SpeedLimit::Line), 2.0));
    assert_eq!(line(&signals), ["S2", "S2", "S3", "S5", "S1"]);
    assert!(signals.ask("5", proceed(SpeedLimit::Line), 3.0));
    assert_eq!(line(&signals), ["S2"; 5]);
}

#[test]
fn the_substitute_signal_goes_out_after_ninety_seconds() {
    let mut signals = station("");
    assert!(signals.ask_by_alias("A", "sz1", 10.0));
    assert_eq!(shown(&signals, "A"), "Sz");
    assert_eq!(signals.cell("A"), cell("SetVelocity", 40.0, 0.0));
    assert_eq!(signals.lights("A"), [0, 0, 1, 0, 2]);
    signals.update(99.9);
    assert_eq!(shown(&signals, "A"), "Sz");
    signals.update(100.0);
    assert_eq!(shown(&signals, "A"), "S1");
    // a fault which lights all the lamps
    assert!(signals.ask_by_alias("A", "sz2", 100.0));
    assert_eq!(signals.cell("A"), cell("SetVelocity", 40.0, 0.0));
    assert_eq!(signals.lights("A"), [1, 1, 1, 2, 2]);
    assert_eq!(shown(&signals, "ToA"), "Os1");
    signals.update(190.0);
    assert_eq!(signals.lights("A"), [0, 0, 1, 0, 0]);
    // something else was asked meanwhile
    assert!(signals.ask_by_alias("A", "sz1", 200.0));
    assert!(signals.ask_by_alias("A", "s10", 210.0));
    signals.update(300.0);
    assert_eq!(shown(&signals, "A"), "S10");
}

#[test]
fn the_events_of_the_automatic_block_work_only_from_the_aspect_before() {
    let mut signals = SignalNetwork::new(&PolishSignals);
    signals.add(light("1", SignalKind::Block, "zcp"));
    for (event, aspect) in [
        // the green comes only after the orange
        ("s2", "S1"),
        ("s5", "S5"),
        ("s2", "S2"),
        ("s5", "S2"),
        // a dark one is lit by the orange and not by its stop
        ("ciemny", ""),
        ("s1", ""),
        ("s5", "S5"),
    ] {
        assert!(signals.ask_by_alias("1", event, 0.0));
        assert_eq!(shown(&signals, "1"), aspect, "{event}");
    }
}

#[test]
fn a_dark_signal_and_what_a_template_has_of_its_own() {
    let mut signals = station("");
    signals.add(referring("D", SignalKind::Main, "zpcpb", "A"));
    assert!(signals.ask("D", proceed(SpeedLimit::Line), 0.0));
    assert!(signals.ask_by_alias("A", "uszk", 0.0));
    assert_eq!(shown(&signals, "A"), "");
    assert_eq!(signals.lights("A"), [0; 5]);
    assert_eq!(signals.cell("A"), cell("SetVelocity", 0.0, 0.0));
    assert_eq!((shown(&signals, "ToA"), shown(&signals, "D")), ("Os1", "S5"));

    let mut own = light("C", SignalKind::Main, "zpcpb");
    let different = AspectOverride {
        cell: cell("SetVelocity", 20.0, 0.0),
        lights: vec![0, 0, 0, 0, 2],
    };
    own.overrides.insert("Sz".into(), different);
    signals.add(own);
    assert!(signals.ask_by_alias("C", "sz1", 0.0));
    assert_eq!(signals.cell("C"), cell("SetVelocity", 20.0, 0.0));
    assert_eq!(signals.lights("C"), [0, 0, 0, 0, 2]);
}

#[test]
fn a_signal_is_added_once_and_a_change_is_told_once() {
    let mut signals = station("");
    assert!(!signals.add(light("A", SignalKind::Main, "zc")));
    assert_eq!(names(&signals.take_changed()), ["A", "B", "IA", "ToA"]);
    assert!(signals.ask("A", proceed(SpeedLimit::Line), 0.0));
    assert_eq!(names(&signals.take_changed()), ["A", "IA", "ToA"]);
    assert!(!signals.ask("C", SignalRequest::default(), 0.0));
    assert!(signals.find("C").is_none() && signals.lights("C").is_empty());
}

#[test]
fn the_indicator_of_the_other_track_stays_lit_until_the_stop_or_its_own_event() {
    let mut signals = SignalNetwork::new(&PolishSignals);
    let mut exit = light("A", SignalKind::Main, "zpcpb");
    assert_eq!(SignalAlias::read("w24", &PolishSignals, &exit.head), None);
    exit.head.left_track_indicator = true;
    signals.add(exit);
    for (event, lit) in [
        ("s10", false),
        ("w24", true),
        ("s2", true),
        ("w24off", false),
        // lit at stop it waits for the signal to be cleared
        ("s1", false),
        ("w24", false),
        ("s10", true),
        ("s1", false),
        ("s10", false),
    ] {
        assert!(signals.ask_by_alias("A", event, 0.0));
        assert_eq!(signals.indication_of("A").unwrap().left_track, lit, "{event}");
    }
    // it doesn't light the substitute signal anew
    assert!(signals.ask_by_alias("A", "sz1", 0.0));
    assert!(signals.ask_by_alias("A", "w24", 50.0));
    signals.update(90.0);
    assert_eq!(shown(&signals, "A"), "S1");
}

#[test]
fn the_names_of_older_templates() {
    let mut signals = station("");
    assert!(signals.ask_by_alias("A", "ms2", 0.0));
    assert!(signals.ask_by_alias("A", "ms1", 0.0));
    assert_eq!(shown(&signals, "A"), "S1");
    let mut last = light("1", SignalKind::Block, "zcp");
    last.head.last_automatic = true;
    signals.add(last);
    assert!(signals.ask_by_alias("1", "s5", 0.0));
    assert!(signals.ask_by_alias("1", "os2", 0.0));
    assert_eq!(shown(&signals, "1"), "S2");
    // a disc with one orange lamp shows Os4 for Os2
    signals.add(light("2", SignalKind::Distant, "p"));
    assert!(signals.ask_by_alias("2", "os2", 0.0));
    assert_eq!(shown(&signals, "2"), "Os4");
    // two green lamps
    signals.add(light("3", SignalKind::Main, "zcz"));
    assert!(signals.ask_by_alias("3", "s10", 0.0));
    assert_eq!(shown(&signals, "3"), "S-odw1");
}
