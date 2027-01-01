// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_signal_table.cpp, in what needs no scenery

use proptest::prelude::*;
use rsz_scenery::{Item, Scenery};
use rsz_text::{Diagnostics, MemoryFiles};

use super::*;
use crate::signalling::{PolishSignals, Scope};

fn table(signals: &[(&str, &str)]) -> SignalTable {
    let text: Vec<String> = (signals.iter())
        .map(|(name, words)| format!("node -1 0 {name} signal 0 0 0 0 {words} endsignal"))
        .collect();
    let mut files = MemoryFiles::default();
    files.insert("scenery/test.scn", text.join("\n"));
    let scenery = Scenery::read(&files, "test.scn", &Default::default(), &Diagnostics::default());
    let mut table = SignalTable::default();
    for entry in scenery.expect("the file is there").entries {
        if let Item::Signal(signal) = entry.item {
            assert!(table.add(&signal), "{:?}", signal.node.name);
        }
    }
    assert_eq!(table.placed.len(), signals.len(), "one can't be read");
    table
}

fn ask(table: &mut SignalTable, name: &str, alias: &str) -> bool {
    let place = table.find(name).expect("the signal");
    table.ask_by_alias(place, alias, 0.0).0
}

#[test]
fn a_signal_has_the_events_of_the_aspects_its_head_shows() {
    let table = table(&[
        ("a", "kind main lamps zpcpb traits shunting"),
        ("d", "kind distant lamps zp"),
        ("r", "kind repeater lamps pzb"),
    ]);
    let main = table.events_of("a");
    for event in ["s1", "s2", "s5", "s10", "s13", "sz1", "ms2", "m40", "uszk"] {
        assert!(main.contains(&event), "{event}");
    }
    for event in ["s10a", "os1", "w24"] {
        assert!(!main.contains(&event), "{event}");
    }
    assert!(table.events_of("d").contains(&"os2") && !table.events_of("d").contains(&"s2"));
    assert!(table.events_of("nobody").is_empty());
    // a repeater has no cell
    let ends = |kind| (cell_suffix(kind), reading_suffix(kind));
    assert_eq!(ends(SignalKind::Repeater), (None, None));
    assert_eq!(ends(SignalKind::Main), (Some("_sem_mem"), Some("_sem_info")));
    let of_disc = (Some("_sem_distmem"), Some("_sem_distinfo"));
    assert_eq!(ends(SignalKind::Distant), of_disc);
}

#[test]
fn the_cell_tells_the_indication_only_while_it_holds_what_the_signal_wrote() {
    let mut table = table(&[("a", "kind main lamps zpcpb aspect Sz cell SetVelocity 20 0")]);
    assert!(ask(&mut table, "a", "s10"));
    let held = |first, second| SignalCell::new("SetVelocity", first, second);
    let (told, head) = table
        .told_by("a_sem_mem", &held(40.0, -1.0))
        .expect("it is its own");
    assert_eq!(told.scope, Scope::UntilSwitchesCleared);
    assert_eq!(head.lamps, "zpcpb");
    // an event of the scenery wrote another speed to it
    assert_eq!(table.told_by("a_sem_mem", &held(60.0, -1.0)), None);
    for cell in ["a_sem_distmem", "b_sem_mem", "a", ""] {
        assert_eq!(table.told_by(cell, &held(40.0, -1.0)), None, "{cell}");
    }
    // the speed the signal writes in its own way is its own too
    assert!(ask(&mut table, "a", "sz1"));
    assert!(table.told_by("a_sem_mem", &held(20.0, 0.0)).is_some());
}

#[test]
fn the_aspects_described_which_a_signal_never_shows_are_told() {
    let words = "kind main lamps zpcpb aspect S2 lights 1 0 0 0 0 aspect sz lights 0 0 0 0 2 \
         aspect S10a lights 1 0 0 0 0 aspect dark lights 0 0 0 0 0";
    let table = table(&[("a", words)]);
    assert_eq!(table.unused_aspects("a"), ["S10a".into(), "sz".into()]);
    assert!(table.unused_aspects("b").is_empty());
}

#[test]
fn what_is_asked_of_a_signal_comes_back_out_of_its_cell() {
    let signals = [
        (
            "a",
            "kind main lamps zpcpb stripes z traits lefttrack shunting refersto b",
        ),
        ("b", "kind main lamps zpcpb"),
        ("k", "kind block lamps zcp"),
    ];
    let cells = ["a", "b", "k"].map(|name| (name, MemCellId(name.as_bytes()[0].into())));
    let begun = || {
        let mut table = table(&signals);
        for (name, cell) in cells {
            table.resolve(name, [None, Some(cell)], Vec::new(), Vec::new());
        }
        table
    };
    let mut before = begun();
    let script = [
        "s10 w24",
        "s2",
        "w24off sz1",
        "w24 s1 w24",
        "uszk",
        "ms2",
        "m40",
        "s7",
        "s2",
    ];
    for (step, aliases) in script.iter().enumerate() {
        let mut aliases = aliases.split(' ');
        assert!(aliases.all(|alias| ask(&mut before, "a", alias)), "{step}");
        assert!(ask(&mut before, "b", ["sz1", "s2", "s10"][step % 3]));
        assert!(ask(&mut before, "k", ["s5", "s1", "ciemny"][step % 3]));
        let mut after = begun();
        for (name, cell) in cells {
            after.take_over(cell, &written(before.state_of(name).expect("its state")));
        }
        for (name, _) in cells {
            assert_eq!(after.state_of(name), before.state_of(name), "{name} at {step}");
        }
        assert_eq!(after.next_out, before.next_out);
        // the original asks again, and comes to the same
        after.restore();
        for (name, _) in cells {
            let shown = |table: &SignalTable| table.state_of(name).expect("its state").shown.clone();
            assert_eq!(shown(&after), shown(&before), "{name} at {step}");
        }
    }
}

proptest! {
    /// It may come from a file or from the line.
    #[test]
    fn no_text_of_a_state_does_any_harm(text in "(s10|w24|sz1|-|x|[ -~]{0,4})( ([01-]|S1|S10|Sz|[0-9]{1,12}|\\PC{0,3})){0,7}", until: f64) {
        let head = Head::new(SignalKind::Main, "zpcpb");
        if let Some(state) = read(&Contents::new(text, [until, 0.0]), &PolishSignals, &head) {
            let again = read(&written(&state), &PolishSignals, &head);
            prop_assert_eq!(again, Some(state));
        }
    }
}
