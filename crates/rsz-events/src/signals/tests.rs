// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_signal_table.cpp, but for the regions, and for the export

use std::collections::BTreeMap;

use super::*;
use crate::link::Options;
use crate::signalling::{FoundSignals, PolishSignals, SignalKind};
use crate::state::Mismatch;
use crate::testing::{Yard, link, start, step, step_to};
use crate::{Problem, Substitutes};

/// A scenery with these signals, the models they light and the events they tell.
fn scenery(signals: &[(&str, &str)], models: &[&str], events: &[&str]) -> String {
    let signals = signals
        .iter()
        .map(|(name, words)| format!("node -1 0 {name} signal 1 0 2 0 {words} endsignal"));
    let models = models
        .iter()
        .map(|name| format!("node -1 0 {name} model 0 0 0 0 a.t3d none endmodel"));
    let events = events
        .iter()
        .map(|name| format!("event {name} message 0 none {name} endevent"));
    signals.chain(models).chain(events).collect::<Vec<_>>().join("\n")
}

/// The scenery as it runs, with what was lit so far.
struct Running {
    events: Events,
    world: Yard,
    lit: BTreeMap<String, [Option<f32>; 8]>,
}

impl Running {
    fn new(text: &str) -> Self {
        let events = start(text);
        let mut world = Yard::default();
        world.effects.extend_from_slice(events.program().setup());
        let mut running = Self {
            events,
            world,
            lit: BTreeMap::new(),
        };
        running.look();
        running
    }

    fn look(&mut self) {
        for effect in self.world.effects.drain(..) {
            if let Effect::Lights { model, lights } = effect {
                let name = self.events.program().models[model.index()].0.as_ref();
                let own = self.lit.entry(name.expect("its name").to_string()).or_default();
                for (own, new) in own.iter_mut().zip(lights) {
                    *own = new.or(*own);
                }
            }
        }
    }

    /// Sets an event off and lets it run. Returns the events which went off after it.
    fn run(&mut self, event: &str) -> Vec<String> {
        self.world.launched.clear();
        assert!(self.events.launch_named(&mut self.world, event, None), "{event}");
        let now = self.events.state().moment().now;
        for after in [0.01, 0.02, 0.03] {
            step(&mut self.events, &mut self.world, now + after);
        }
        self.look();
        let program = self.events.program();
        let launched = self.world.launched.iter().skip(1);
        let names = launched.map(|(event, _)| program.event_name(EventId(*event)));
        names.map(|name| name.expect("its name").to_string()).collect()
    }

    fn cell(&self, name: &str) -> (&str, [f64; 2]) {
        let cell = self.events.program().cell(name).expect("the cell");
        let holds = self.events.cell(cell).expect("it holds something");
        (&holds.text, holds.values)
    }

    fn lamps(&self, model: &str) -> Vec<f32> {
        let lamps = self.lit.get(model).unwrap_or_else(|| panic!("{model} isn't lit"));
        lamps.iter().map_while(|lamp| *lamp).collect()
    }

    fn shown(&self, name: &str) -> &str {
        let signals = self.events.written_signals().expect("there are signals");
        &signals.state_of(name).expect("the signal").shown.name
    }
}

fn problems(text: &str) -> Vec<String> {
    let program = link(text, Options::default());
    program.faults().iter().map(ToString::to_string).collect()
}

const A: &str =
    "kind main lamps zpcpb stripes z traits shunting refersto b model lamps Head_A model stripes stripe_a";

#[test]
fn a_signal_writes_and_lights_what_the_events_of_its_template_did() {
    let text = scenery(
        &[
            ("a", A),
            ("b", "kind main lamps zxcpb model lamps b"),
            ("to_a", "kind distant lamps zp distance 700 refersto a"),
        ],
        &["head_a", "stripe_a", "b"],
        &[],
    );
    let mut running = Running::new(&text);
    assert!(running.events.program().faults().is_empty());
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [0.0, 0.0]));
    let disc = running.cell("to_a_sem_distmem");
    assert_eq!(disc, ("SetProximityVelocity", [700.0, 0.0]));
    assert_eq!(running.lamps("head_a"), [0.0, 0.0, 1.0, 0.0, 0.0]);
    // the stripe is a model of its own, and a place without a lamp has no light
    assert_eq!(running.lamps("stripe_a"), [0.0]);
    assert_eq!(running.lamps("b"), [0.0, 1.0, 0.0, 0.0]);
    // drivers read both ahead
    let program = Arc::clone(running.events.program());
    for reading in ["a_sem_info", "b_sem_info", "to_a_sem_distinfo"] {
        let event = program.event(reading).expect("it is there");
        assert!(program.is_passive(event), "{reading}");
        assert_eq!(program.event_delay(event), Some(1.0));
    }

    running.run("a_s2");
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [-1.0, 0.0]));
    assert_eq!(running.lamps("head_a"), [0.0, 1.0, 0.0, 0.0, 0.0]);
    let disc = running.cell("to_a_sem_distmem");
    assert_eq!(disc, ("SetProximityVelocity", [700.0, -1.0]));
    // a shows what the signal it refers to does
    running.run("b_s2");
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [-1.0, -1.0]));
    assert_eq!(running.lamps("head_a"), [1.0, 0.0, 0.0, 0.0, 0.0]);
    running.run("a_ms2");
    assert_eq!(running.cell("a_sem_mem"), ("ShuntVelocity", [25.0, 0.0]));
    // what it can do no stripe gives
    assert_eq!(program.event("b_s10a"), None);
}

#[test]
fn a_signal_of_the_block_starts_at_proceed() {
    let mut running = Running::new(&scenery(&[("a", "kind block lamps zcp")], &[], &[]));
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [-1.0, -1.0]));
    running.run("a_s1");
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [0.0, 20.0]));
    // the green comes only after the orange
    running.run("a_s2");
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [0.0, 20.0]));
}

#[test]
fn a_signal_lights_each_model_with_its_part_and_tells_of_those_which_are_not_there() {
    let b = "kind main lamps zpcpb traits lefttrack model lamps head model lefttrack w24 model lamps missing";
    let text = scenery(&[("a", "kind main lamps zpcpb"), ("b", b)], &["head", "w24"], &[]);
    assert_eq!(
        problems(&text),
        ["the signal \"b\" can't find the model \"missing\""]
    );
    let mut running = Running::new(&text);
    assert_eq!((running.lit.len(), running.lamps("w24")), (2, vec![0.0]));
    running.run("b_s10");
    running.run("b_w24");
    assert_eq!(running.lamps("w24"), [1.0]);
    assert_eq!(running.lamps("head"), [1.0, 0.0, 0.0, 1.0, 0.0]);
    running.run("b_s1");
    assert_eq!(running.lamps("w24"), [0.0]);
}

const DISCS: [&str; 8] = [
    "disc_os1", "disc_os2", "disc_os3", "disc_os4", "rep_sp1", "rep_sp2", "rep_sp3", "rep_sp4",
];

#[test]
fn a_signal_sets_off_the_event_of_the_disc_it_tells() {
    let a = "kind main lamps zpcpb stripes z traits shunting lefttrack tells disc tells rep tells none tells lost";
    let last = "kind repeater lamps pzb tells rep";
    let text = scenery(&[("a", a), ("last", last)], &[], &DISCS);
    // a name which leads nowhere is told of, a parameter left out isn't
    assert_eq!(
        problems(&text),
        ["the signal \"a\" tells \"lost\" what it shows, which is no warning disc nor repeater"]
    );
    let mut running = Running::new(&text);
    // the scenery places its discs itself
    step_to(&mut running.events, &mut running.world, 0.5);
    assert!(running.world.launched.is_empty());
    for (event, number) in [
        ("s2", 2),
        ("s5", 2),
        ("s7", 3),
        ("s10", 4),
        ("sz1", 1),
        ("ms2", 1),
        ("s1", 1),
        ("uszk", 1),
    ] {
        let told = [format!("disc_os{number}"), format!("rep_sp{number}")];
        assert_eq!(running.run(&format!("a_{event}")), told, "{event}");
    }
    assert!(running.run("a_s10").len() == 2 && running.run("a_w24").is_empty());
    // a repeater passes on what it is told by os1 to os4, and keeps what it is told by sp1 to sp4
    assert!(running.run("last_sp2").is_empty());
    assert_eq!(running.run("last_os3"), ["rep_sp3"]);
}

#[test]
fn a_warning_disc_passes_on_what_it_announces() {
    let text = scenery(&[("d", "kind distant lamps zp tells rep")], &[], &DISCS);
    let mut running = Running::new(&text);
    for (event, told) in [("os1", 1), ("os2", 2), ("os3", 3), ("os4", 4), ("uszk", 1)] {
        assert_eq!(running.run(&format!("d_{event}")), [format!("rep_sp{told}")]);
    }
}

#[test]
fn a_disc_of_a_script_is_told_as_well() {
    let text = scenery(&[("a", "kind main lamps zcb tells disc")], &[], &[]) + "\nlua any.lua";
    let mut running = Running::new(&text);
    let program = Arc::clone(running.events.program());
    assert!(program.faults().is_empty(), "the scripts have to say");
    let wanted: Vec<_> = program.wanted_of_scripts().map(|(name, _)| &**name).collect();
    assert_eq!(wanted, ["disc_os1"]);
    running.run("a_s2");
    let heard = running.events.take_heard();
    let is_told =
        |heard: &crate::Heard| matches!(heard, crate::Heard::Called { name, .. } if &**name == "disc_os2");
    assert!(heard.iter().any(is_told), "{heard:?}");
}

#[test]
fn the_faults_of_signals_are_told() {
    let text = scenery(
        &[
            ("a", "kind main lamps zc aspect S5 lights 1 1 1"),
            ("a", "kind main lamps zc"),
            ("s", "kind main arms 2"),
        ],
        &[],
        &["a_s1"],
    );
    let text = format!("node -1 0 s_sem_mem memcell 0 0 0 x 1 2 none endmemcell\n{text}");
    let program = link(&text, Options::default());
    let found: Vec<&Problem> = program.faults().iter().map(|fault| &fault.problem).collect();
    let expected = [
        &Problem::UnusedAspect("S5".into()),
        &Problem::RepeatedSignal,
        &Problem::ArmsStay,
        &Problem::RepeatedCell,
        &Problem::RepeatedName,
    ];
    assert_eq!(found, expected);
    let faults = rsz_text::Diagnostics::default();
    program.report(&faults);
    let warnings = faults
        .take()
        .into_iter()
        .filter(|fault| fault.severity == rsz_text::Severity::Warning);
    assert_eq!(warnings.count(), 2, "the arms and the repeated event");
}

#[test]
fn an_aspect_the_signal_cannot_show_is_told_and_changes_nothing() {
    let mut running = Running::new(&scenery(&[("a", "kind main lamps zcb")], &[], &[]));
    running.run("a_s2");
    let before = running.events.state().clone();
    // none of its events asks for that
    let event = running.events.program().event("a_s1").expect("it");
    running.events.ask_signal(&mut running.world, event, 0, "s10");
    assert_eq!(running.world.refused, ["a"]);
    assert_eq!((running.shown("a"), running.events.state()), ("S2", &before));
}

#[test]
fn the_substitute_signal_goes_out_by_itself_and_the_disc_hears_of_it() {
    let signals = [("a", "kind main lamps zpcpb model lamps head tells disc")];
    let mut running = Running::new(&scenery(&signals, &["head"], &DISCS[..4]));
    running.run("a_sz1");
    assert_eq!(running.lamps("head"), [0.0, 0.0, 1.0, 0.0, 2.0]);
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [40.0, 0.0]));
    // the lamps tell it from a signal which lets a train go slowly to the next one at stop
    let known = Substitutes::of(running.events.program());
    let cell = running.events.program().cell("a_sem_mem").expect("its cell");
    assert!(known.is_shown(cell, |_| running.lit.get("head").copied()));
    running.world.launched.clear();
    step_to(&mut running.events, &mut running.world, 89.9);
    assert_eq!(running.shown("a"), "Sz");
    step_to(&mut running.events, &mut running.world, 90.5);
    running.look();
    assert_eq!(running.shown("a"), "S1");
    assert_eq!(running.lamps("head"), [0.0, 0.0, 1.0, 0.0, 0.0]);
    assert_eq!(running.world.launched.len(), 1);
    assert!(!known.is_shown(cell, |_| running.lit.get("head").copied()));
}

#[test]
fn a_state_goes_on_to_the_bit_and_a_line_of_cells_follows() {
    let text = scenery(
        &[
            ("a", A),
            ("b", "kind main lamps zpcpb"),
            ("k", "kind block lamps zcp"),
        ],
        &["head_a", "stripe_a"],
        &[],
    );
    let mut running = Running::new(&text);
    assert_eq!(running.events.state().changed_cells(), 0);
    for event in ["a_s10", "b_sz1", "k_s1"] {
        running.run(event);
    }
    // as a file or the line has it
    let bytes = postcard::to_allocvec(running.events.state()).expect("it can be written");
    let state: State = postcard::from_bytes(&bytes).expect("it can be read");
    let program = Arc::clone(running.events.program());
    let mut later = Running::new(&text);
    later.events = Events::from_state(Arc::clone(&program), state.clone()).expect("the same scenery");
    // one who is only told of the cells
    let mut follower = Events::new(Arc::clone(&program), 7);
    for number in 0..program.cell_count() {
        let holds = running.events.cell(number.into()).expect("a cell").clone();
        follower.write_cell(number.into(), Some(&holds.text), holds.values.map(Some));
    }
    for name in ["a", "b", "k"] {
        let of = |events: &Events| {
            events
                .written_signals()
                .and_then(|all| all.state_of(name).cloned())
        };
        assert_eq!(of(&later.events), of(&running.events), "{name}");
        assert_eq!(of(&follower), of(&running.events), "{name}");
    }
    for running in [&mut running, &mut later] {
        running.run("a_s2");
        running.run("k_s5");
        step_to(&mut running.events, &mut running.world, 95.0);
    }
    assert_eq!(running.events.state(), later.events.state());
    assert_eq!(later.shown("b"), "S1");
    // the state of a signal is no matter of the scenery: nobody writes it by hand, and the log leaves it out
    let hidden = program.cell("a:asked").expect("it is kept");
    assert!(program.is_hidden(hidden) && !program.is_hidden(program.cell("a_sem_mem").expect("it")));
    let text = "x".into();
    assert!(
        !running
            .events
            .update_cell(&mut running.world, hidden, Some(&text), [None; 2], false)
    );
    // one which makes no sense leaves the signal as it is
    let mut broken = state;
    broken.cells.entry(hidden).or_default().contents.text = text;
    let read = Events::from_state(program, broken);
    assert!(!matches!(read, Err(Mismatch::OtherScenery | Mismatch::Damaged)));
}

#[test]
fn a_changed_scenery_shows_its_signals_anew() {
    let text = scenery(&[("a", "kind main lamps zpcpb model lamps head")], &["head"], &[]);
    let mut running = Running::new(&text);
    running.run("a_s10");
    let cell = running.events.program().cell("a_sem_mem").expect("its cell");
    running
        .events
        .write_cell(cell, Some(&"SetVelocity".into()), [Some(33.0), Some(44.0)]);
    running.lit.clear();
    running.events.restore_signals(&mut running.world);
    running.look();
    assert_eq!(running.cell("a_sem_mem"), ("SetVelocity", [40.0, -1.0]));
    assert_eq!(running.lamps("head"), [1.0, 0.0, 0.0, 1.0, 0.0]);
}

#[test]
fn whoever_looks_for_the_signals_of_a_scenery_finds_them() {
    let text = scenery(
        &[
            (
                "a",
                "kind main lamps zpcpb traits shunting lefttrack refersto b tells rep model lamps head",
            ),
            ("b", "kind block lamps zcp"),
            ("to_a", "kind distant lamps zp refersto a"),
            ("rep", "kind repeater lamps pzb"),
        ],
        &["head"],
        &[],
    );
    let program = link(&text, Options::default());
    let found = FoundSignals::of(&program, &PolishSignals);
    let names: Vec<&str> = found.all().iter().map(|signal| &*signal.name).collect();
    assert_eq!(names, ["a", "b", "rep", "to_a"]);
    let of = |name: &str| &found.all()[found.find(name).expect(name)];
    let a = of("a");
    assert!(a.is_understood() && a.doubts.is_empty());
    assert_eq!(
        (a.head.kind, a.cell),
        (SignalKind::Main, program.cell("a_sem_mem"))
    );
    assert!(a.cell.is_some() && of("rep").cell.is_none());
    assert_eq!(a.next, [found.find("b").expect("b")]);
    // it says itself whether it is an exit
    assert!(!a.head.exit_to_automatic_block);
    let own = found.find("a");
    assert_eq!((of("to_a").belongs_to, of("rep").belongs_to), (own, own));
    // by the green b it picks between S2 and S5, and the stop is the stop
    let event = |alias: &str| {
        a.events
            .iter()
            .find(|event| &*event.alias == alias)
            .expect("the event")
    };
    assert!(event("s2").picks && event("s10").picks && !event("s1").picks && !event("sz1").picks);
    assert_eq!(event("s1").event, program.event("a_s1").expect("it"));
    assert_eq!(event("s1").outcome.values, [Some(0.0), Some(0.0)]);
    let b = of("b");
    assert!(b.events.iter().all(|event| !event.picks));
}
