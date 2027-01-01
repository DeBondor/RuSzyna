// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_disconnector_cable.cpp
//! A cable between two disconnectors: a line with no feeder of its own takes the current from the track beside it while both are
//! closed, through no breaker.

use std::fmt::Write as _;

use rsz_core::glam::DVec3;
use rsz_text::{Diagnostics, MemoryFiles};

use super::scene::{build_files, supports};
use crate::catenary::circuit::{Circuit, Resistances};
use crate::catenary::entry::Switch;
use crate::catenary::scene::Catenary;
use crate::catenary::supply::Supply;
use crate::catenary::wiring::{Bridge, SpanLoad, Supplier, Wiring, wire};

/// A track fed from the substation `S` and a line with no feeder of its own, a cable of 0.02 ohm between them.
fn bypassed(state: Switch) -> Wiring {
    let span = |power: &str, chain: usize, aside: f64| SpanLoad {
        power: power.to_owned(),
        chain: Some(chain),
        ends: [DVec3::new(0.0, 6.0, aside), DVec3::new(60.0, 6.0, aside)],
        ..SpanLoad::default()
    };
    let mut source = Supplier::default();
    source.feed.name = "S".to_owned();
    source.feed.internal = 0.2;
    let link = Bridge {
        name: "211-212".to_owned(),
        ends: [(0, 1), (1, 0)],
        state,
        resistance: 0.02,
    };
    let spans = [span("S", 0, 0.0), span("none", 1, 20.0)];
    wire(
        &spans,
        &[source],
        &[link],
        Resistances::default(),
        &Circuit::default(),
    )
}

#[test]
fn closed_it_feeds_the_line_beside_through_its_resistance() {
    let mut wiring = bypassed(Switch::Closed);
    let (branch, position) = wiring.locate(1, 0.5).unwrap();
    wiring.circuit.add_load(branch, 1000.0, position);
    wiring.circuit.solve(0.1);
    let (track, there) = wiring.locate(0, 1.0).unwrap();
    let before = wiring.circuit.voltage_at(track, there, 0.0);
    let after = wiring.circuit.voltages()[wiring.circuit.branches()[branch].ends[0]];
    // 1000 A over the 0.02 ohm of the cable and the contacts
    assert!((before - after - 20.5).abs() < 0.02 * 20.5, "{before} {after}");
}

#[test]
fn open_it_leaves_the_line_beside_without_current() {
    let wiring = bypassed(Switch::Open);
    assert!(wiring.branches[0][0].is_some() && wiring.branches[1][0].is_none());
}

/// Two lines 30 m apart, the second with no feeder, in two files, with these disconnectors in each of them.
fn lines(first: &str, second: &str) -> (Catenary, Diagnostics) {
    let mut files = MemoryFiles::default();
    for (file, name, x, more) in [("a.txt", "a", 0.0, first), ("b.txt", "b", 30.0, second)] {
        let mut text = String::new();
        supports(&mut text, name, 4, x, 0.0);
        let names: String = (0..4).map(|index| format!("{name}{index} ")).collect();
        let power = if name == "a" { "one" } else { "none" };
        let _ = writeln!(
            text,
            "node -1 0 {name}line chain power {power} type C120-2C suspensions {names} endchain {more}"
        );
        files.insert(&format!("scenery/{file}"), &text);
    }
    build_files(&files, &["a.txt", "b.txt"], 10.0)
}

fn cabled(name: &str, line: &str, to: &str, state: &str) -> String {
    format!(
        "node -1 0 {name} disconnector number 211 state {state} from {line}line {line}1 to cable {to} enddisconnector "
    )
}

#[test]
fn a_cable_has_two_ends_written_in_either_of_the_disconnectors() {
    let first = cabled("k211", "a", "k212", "closed")
        + &cabled("k212", "a", "-", "closed")
        + &cabled("k10", "a", "-", "closed")
        + &cabled("k213", "a", "k212", "closed")
        + &cabled("k214", "a", "nowhere", "closed");
    let (line, _) = lines(&first, "");
    // the end of the fourth is taken already, and the last one has no such disconnector
    assert_eq!(line.cable_ends(), [Some(1), Some(0), None, None, None]);
    // the one of the same file goes before one of that name in another
    let second = cabled("k212", "b", "-", "closed") + &cabled("k400", "b", "k212", "closed");
    let (line, _) = lines(&first, &second);
    assert_eq!(line.cable_ends()[..2], [Some(1), Some(0)]);
    assert_eq!(line.cable_ends()[5..], [Some(6), Some(5)]);
}

const STATION: &str = "node -1 0 one substation at 5 0 0 outlet w trip 2500 endsubstation ";

/// The volts in the middle of both lines with some amperes at the second one.
fn volts(supply: &mut Supply, line: &Catenary, amperes: f64) -> [f64; 2] {
    let wires = [0, 1].map(|chain: usize| line.wire_of(line.chains[chain].spans[1].unwrap()).unwrap());
    for _ in 0..3 {
        supply.voltage(wires[1], 0.0, amperes);
        supply.update(0.01);
    }
    [
        supply.voltage(wires[0], 0.0, 0.0),
        supply.voltage(wires[1], 0.0, amperes),
    ]
    .map(Option::unwrap)
}

#[test]
fn a_cable_across_two_files_feeds_while_both_are_closed() {
    let first = STATION.to_owned() + &cabled("k211", "a", "k212", "closed");
    let second = cabled("k212", "b", "-", "closed");
    let (line, _) = lines(&first, &second);
    let told = Diagnostics::default();
    let mut supply = Supply::new(&line, line.entries(), Resistances::default(), &told);
    assert!(told.take().is_empty());
    let [before, after] = volts(&mut supply, &line, 1000.0);
    // 30 m of two cables of 500 mm2, aluminium, and the contacts
    let ohms = 30.0 * Resistances::default().aluminium / 1000.0 + 5.0e-4;
    assert!(
        (before - after - 1000.0 * ohms).abs() < 0.2,
        "{before} {after} {ohms}"
    );
    for name in ["k211", "k212"] {
        supply.switch(name, Switch::Open);
        supply.update(0.01);
        let [before, after] = volts(&mut supply, &line, 0.0);
        assert!(before > 3200.0 && after == 0.0, "{name}: {before} {after}");
        supply.switch(name, Switch::Closed);
    }
    // an earthed one shorts its own side alone
    supply.switch("k212", Switch::Earthed);
    supply.update(0.01);
    let [before, after] = volts(&mut supply, &line, 0.0);
    assert!(before > 3200.0 && after == 0.0, "{before} {after}");
    assert!(!supply.breaker("one.w").unwrap().state.open);
}

#[test]
fn what_is_wrong_with_a_cable_is_told() {
    let told = |first: &str, second: &str| {
        let (line, _) = lines(&(STATION.to_owned() + first), second);
        let told = Diagnostics::default();
        let supply = Supply::new(&line, line.entries(), Resistances::default(), &told);
        let all: Vec<String> = told.take().into_iter().map(|one| one.message).collect();
        (all.join("\n"), supply.cut_off())
    };
    let (text, cut) = told(&cabled("k211", "a", "nowhere", "closed"), "");
    assert!(
        text.contains("isn't a disconnector with a free end of a cable"),
        "{text}"
    );
    assert_eq!(cut, 0);
    let (text, cut) = told(
        &cabled("k211", "a", "k212", "open"),
        &cabled("k212", "b", "-", "closed"),
    );
    assert!(text.contains("3 of 6 spans"), "{text}");
    assert_eq!(cut, 3);
    let (text, _) = told(
        "node -1 0 two substation at 5 0 0 outlet w disconnector gone endsubstation",
        "",
    );
    assert!(
        text.contains("\"two.w\" goes through disconnector \"gone\""),
        "{text}"
    );
    let feeder = "node -1 0 two substation at 5 0 0 outlet w disconnector k211 endsubstation ".to_owned();
    let (text, _) = told(
        &(feeder + &cabled("k211", "a", "k212", "closed")),
        &cabled("k212", "b", "-", "closed"),
    );
    assert!(
        text.contains("can't go to another disconnector as well"),
        "{text}"
    );
}
