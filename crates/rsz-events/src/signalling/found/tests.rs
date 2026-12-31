// SPDX-License-Identifier: MPL-2.0
//! Signals found in small sceneries written the ways the templates are.

use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::Events;
use crate::link::Options;
use crate::signalling::{
    Authority, Expectation, IntentKind, PolishSignals, Shunting, SpeedLimit, scenery_routes,
};
use crate::testing::{Yard, link, step_to};

/// A semaphore of five lamps, whose stop another signal may be told of and whose aspects another one may choose.
fn semaphore(name: &str, more: &str) -> String {
    let aspect = |alias: &str, lamps: &str, command: &str| {
        format!(
            "event {name}_{alias} multiple 0 none {name}_l_{alias} {name}_i_{alias} endevent
            event {name}_l_{alias} lights 0 {name} {lamps} endevent
            event {name}_i_{alias} updatevalues 0 {name}_sem_mem {command} endevent "
        )
    };
    let aspects = [
        ("s1", "0 0 1 0 0", "SetVelocity 0 0"),
        ("s2", "1 0 0 0 0", "SetVelocity -1 -1"),
        ("s3", "2 0 0 0 0", "SetVelocity -1 100"),
        ("s5", "0 1 0 0 0", "SetVelocity -1 0"),
        ("s10", "1 0 0 1 0", "SetVelocity 40 -1"),
        ("s13", "0 1 0 1 0", "SetVelocity 40 0"),
        ("ms2", "0 0 0 0 1", "ShuntVelocity 25 0"),
        ("sz1", "0 0 1 0 2", "SetVelocity 40 0"),
    ];
    let aspects = aspects.map(|(alias, lamps, command)| aspect(alias, lamps, command));
    format!(
        "node -1 0 {name} model 0 0 0 0 semafor.t3d none lights 0 0 1 0 0 endmodel
        node -1 0 {name}_sem_mem memcell 0 0 0 SetVelocity 0 0 none endmemcell
        event {name}_sem_info getvalues 0 {name}_sem_mem endevent
        {} {more} ",
        aspects.concat()
    )
}

/// A warning disc of two lamps.
fn disc(name: &str) -> String {
    format!(
        "node -1 0 {name} model 0 0 0 0 tarcza.t3d none lights 0 1 endmodel
        node -1 0 {name}_sem_distmem memcell 0 0 0 SetProximityVelocity 500 0 none endmemcell
        event {name}_os1 multiple 0 none {name}_l1 {name}_i1 endevent
        event {name}_l1 lights 0 {name} 0 1 endevent
        event {name}_i1 updatevalues 0 {name}_sem_distmem SetProximityVelocity 500 0 endevent
        event {name}_os2 multiple 0 none {name}_l2 {name}_i2 endevent
        event {name}_l2 lights 0 {name} 1 0 endevent
        event {name}_i2 updatevalues 0 {name}_sem_distmem SetProximityVelocity 500 -1 endevent "
    )
}

fn found(text: &str) -> (Program, FoundSignals) {
    let program = link(text, Options::default());
    let signals = FoundSignals::of(&program, &PolishSignals);
    (program, signals)
}

fn get<'a>(signals: &'a FoundSignals, name: &str) -> &'a FoundSignal {
    &signals.all()[signals
        .find(name)
        .unwrap_or_else(|| panic!("there is no signal {name}"))]
}

#[test]
fn a_semaphore_is_understood_by_its_lamps() {
    let (_, signals) = found(&semaphore("st_a", ""));
    let signal = get(&signals, "st_a");
    assert_eq!(signals.all().len(), 1);
    assert_eq!(
        (signal.head.kind, &*signal.head.lamps),
        (SignalKind::Main, "zpcpb")
    );
    assert!(signal.head.shunting && signal.is_understood());
    assert!(signal.doubts.is_empty(), "{:?}", signal.doubts);
    let aspects: Vec<&str> = signal
        .events
        .iter()
        .filter_map(|event| Some(&*event.aspect()?.name))
        .collect();
    assert_eq!(aspects, ["Ms2", "S1", "S10", "S13", "S2", "S3", "S5", "Sz"]);
    assert_eq!(signal.event_of("S13").map(|event| &*event.alias), Some("s13"));
    assert!(signal.event_of("S4").is_none());
}

#[test]
fn lamps_tell_the_substitute_signal_from_one_with_the_same_speeds() {
    let (program, signals) = found(&semaphore("a", ""));
    let signal = get(&signals, "a");
    let model = InstanceId(0);
    assert_eq!(program.models.len(), 1);
    let shown = |cell: &Contents, lit: [f32; 5]| {
        let mut lamps = [0.0; 8];
        lamps[..5].copy_from_slice(&lit);
        signal.shown(&PolishSignals, Some(cell), |id| (id == model).then_some(lamps))
    };
    let slow = Contents::new("SetVelocity", [40.0, 0.0]);
    let aspect = |shown: Option<Shown>| {
        let shown = shown.expect("it shows something");
        (shown.aspect.map(|aspect| aspect.name.to_string()), shown.told)
    };
    let (name, told) = aspect(shown(&slow, [0.0, 1.0, 0.0, 1.0, 0.0]));
    assert_eq!(name.as_deref(), Some("S13"));
    assert_eq!(told.ahead, Expectation::Stop);
    let (name, told) = aspect(shown(&slow, [0.0, 0.0, 1.0, 0.0, 2.0]));
    assert_eq!((name.as_deref(), told.train), (Some("Sz"), Authority::OnSight));
    // the lamps say something else than the cell, which is what trains go by
    let (name, told) = aspect(shown(&slow, [1.0, 0.0, 0.0, 0.0, 0.0]));
    assert_eq!(name, None);
    assert_eq!(
        (told.train, told.speed, told.ahead),
        (Authority::Proceed, Some(SpeedLimit::Kmh(40)), Expectation::Stop)
    );
    let other = Contents::new("Load=", [1.0, 0.0]);
    assert_eq!(shown(&other, [0.0; 5]), None);
}

#[test]
fn signals_know_the_next_one_by_what_they_ask_and_tell() {
    // `b` chooses its aspect by the cell of `c` and tells its disc; `c` tells the block signal before it
    let chooses = "event b_s4 multiple 0 none b-s2 b-s5 t_os2 endevent
        event b-s2 multiple 0 c_sem_mem b_l_s2 b_i_s2 condition memcompare * -1 * endevent
        event b-s5 multiple 0 c_sem_mem b_l_s5 b_i_s5 condition memcompare * 0 * endevent";
    let text = semaphore("b", chooses)
        + &semaphore("c", "event c_uszk multiple 0 none c_l_s1 c_i_s1 d_s5 endevent")
        + &semaphore("d", "")
        + &disc("t");
    let (_, signals) = found(&text);
    let place = |name: &str| signals.find(name).expect("it is there");
    assert_eq!(get(&signals, "b").next, [place("c")]);
    assert_eq!(get(&signals, "d").next, [place("c")]);
    assert_eq!(get(&signals, "t").belongs_to, Some(place("b")));
    let picking = get(&signals, "b")
        .events
        .iter()
        .find(|event| event.picks)
        .expect("it picks");
    assert!(picking.outcome.lights.is_empty(), "which one runs isn't known");
    // the parts of it are aspects of their own, not to be called from outside
    let inner = get(&signals, "b")
        .events
        .iter()
        .filter(|event| event.is_inner)
        .count();
    assert_eq!(inner, 0, "b_s2 and b_s5 are there to be called");
}

#[test]
fn the_kinds_are_told_by_the_names_and_the_stop() {
    let block = "node -1 0 k model 0 0 0 0 sbl.t3d none lights 1 0 0 endmodel
        node -1 0 k_sem_mem memcell 0 0 0 SetVelocity -1 -1 none endmemcell
        event k_s1 multiple 1 none k-s1 endevent
        event k-s1 multiple 1 k_sem_mem k_l1 k_i1 condition memcompare * -1 * endevent
        event k_l1 lights 0 k 0 1 0 endevent
        event k_i1 updatevalues 0 k_sem_mem SetVelocity 0 20 endevent
        event k_s2 multiple 2 k_sem_mem k_l2 k_i2 condition memcompare * -1 0 endevent
        event k_l2 lights 0 k 1 0 0 endevent
        event k_i2 updatevalues 0 k_sem_mem SetVelocity -1 -1 endevent
        event k_s5 multiple 2 k_sem_mem k_l5 k_i5 condition memcompare * 0 20 endevent
        event k_l5 lights 0 k 0 0 1 endevent
        event k_i5 updatevalues 0 k_sem_mem SetVelocity -1 0 endevent ";
    let shunting = "node -1 0 m model 0 0 0 0 tm.t3d none lights 1 0 endmodel
        node -1 0 m_sem memcell 0 0 0 ShuntVelocity 0 0 none endmemcell
        event m_ms1 multiple 0 none m_l1 m_i1 endevent
        event m_l1 lights 0 m 1 0 endevent
        event m_i1 updatevalues 0 m_sem ShuntVelocity 0 0 endevent
        event m_ms2 multiple 0 none m_l2 m_i2 endevent
        event m_l2 lights 0 m 0 1 endevent
        event m_i2 updatevalues 0 m_sem ShuntVelocity 25 0 endevent ";
    let arms = "node -1 0 r_sem_mem memcell 0 0 0 SetVelocity 0 0 none endmemcell
        event r_sr1 updatevalues 0 r_sem_mem SetVelocity 0 0 endevent
        event r_sr2 updatevalues 0 r_sem_mem SetVelocity -1 -1 endevent
        event r_sr3 updatevalues 0 r_sem_mem SetVelocity 40 -1 endevent ";
    let repeater = "node -1 0 p model 0 0 0 0 sp.t3d none lights 1 0 1 endmodel
        event p_sp1 lights 0 p 1 0 1 endevent
        event p_sp2 lights 0 p 0 1 1 endevent
        event p_sp3 lights 0 p 0 2 1 endevent
        event p_sp4 lights 0 p 2 0 1 endevent ";
    // things which are only called so, a signal nobody knows the aspects of, and lamps of a lamp post
    let others = "node -1 0 zeg_s1 model 0 0 0 0 zegar.t3d none endmodel
        event zeg_s1 lights 0 zeg_s1 1 endevent
        event lampa_off lights 0 zeg_s1 0 endevent
        node -1 0 mav_sem_mem memcell 0 0 0 SetVelocity 0 0 none endmemcell
        event mav_megallj updatevalues 0 mav_sem_mem SetVelocity 0 0 endevent ";
    let text = [block, shunting, arms, repeater, others, &disc("t")].concat();
    let (_, signals) = found(&text);
    let heads: Vec<_> = signals
        .all()
        .iter()
        .map(|signal| {
            (
                &*signal.name,
                signal.head.kind,
                signal.head.lamps.as_str(),
                signal.head.arms,
            )
        })
        .collect();
    assert_eq!(
        heads,
        [
            ("k", SignalKind::Block, "zcp", 0),
            ("m", SignalKind::Shunting, "nb", 0),
            ("p", SignalKind::Repeater, "pzb", 0),
            ("r", SignalKind::Main, "", 2),
            ("t", SignalKind::Distant, "zp", 0),
            ("mav", SignalKind::Main, "", 0),
        ]
    );
    let odd: Vec<_> = (signals.all().iter())
        .filter(|signal| !signal.doubts.is_empty())
        .map(|signal| (&*signal.name, signal.doubts.iter().copied().collect::<Vec<_>>()))
        .collect();
    assert_eq!(odd, [("mav", vec![Doubt::NoAspects])]);
    assert!(!get(&signals, "mav").is_understood());
    let k = get(&signals, "k");
    let stop = Contents::new("SetVelocity", [0.0, 20.0]);
    let red = |_: InstanceId| Some([0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let shown = k.shown(&PolishSignals, Some(&stop), red).expect("it stops");
    assert_eq!(shown.told.train, Authority::StopThenOnSight);
}

#[test]
fn a_disc_with_lights_may_be_called_by_the_shaped_one() {
    let text = disc("t").replace("_os", "_od");
    let (_, signals) = found(&text);
    let disc = get(&signals, "t");
    assert_eq!(disc.event_of("Os1").map(|event| &*event.alias), Some("os1"));
    assert!(disc.doubts.is_empty(), "{:?}", disc.doubts);
}

#[test]
fn a_scenery_which_differs_from_the_instruction_is_told_of() {
    let text = semaphore("a", "").replace("SetVelocity 40 0 endevent", "SetVelocity 20 0 endevent");
    let (_, signals) = found(&text);
    let doubts: Vec<_> = get(&signals, "a").doubts.iter().copied().collect();
    assert_eq!(doubts, [Doubt::OddCell]);
}

#[test]
fn what_a_cell_alone_tells() {
    let told = |command: &str, values| Indication::of_cell(command, values);
    let stop = told("SetVelocity", [0.0, 0.0]).expect("a signal");
    assert_eq!((stop.train, stop.lets_on()), (Authority::Stop, false));
    let line = told("setvelocity", [-1.0, 600.0]).expect("a signal");
    assert_eq!(
        (line.speed, line.ahead),
        (Some(SpeedLimit::Line), Expectation::LineSpeed)
    );
    let shunting = told("ShuntVelocity", [25.0, 0.0]).expect("a signal");
    assert_eq!(
        (
            shunting.shunting,
            shunting.shunting_speed,
            shunting.lets_trains_on()
        ),
        (Shunting::Permitted, Some(25), false)
    );
    assert!(shunting.lets_on());
    assert!(!told("ShuntVelocity", [0.0, 0.0]).expect("a signal").lets_on());
    let crossing = told("PointVelocity", [20.0, 300.0]).expect("a disc");
    assert_eq!(crossing.crossing_speed, Some(20));
    assert!(told("none", [0.0, 0.0]).is_none());
}

#[test]
fn the_routes_of_a_scenery_and_their_conditions() {
    let text = semaphore("a", "")
        + "node -1 0 zw1 track switch 34 1.435 0.25 25 20 0 flat unvis
            0 0 0 0 0 0 0 0 0 0 0 0 34 0 0
            0 0 0 0 0 0 0 0 0 0 3 0 34 0 190 endtrack
        node -1 0 blokada memcell 0 0 0 none 0 0 none endmemcell
        event zw1_p switch 0 zw1 0 endevent
        event zw1_m switch 0 zw1 1 endevent
        event zw1_x multiple 0 none zw1_m endevent
        event droga multiple 0 blokada zw1_m a_s13 condition memcompare * * 0 endevent
        event jazda multiple 0 zw1 a_s5 condition trackfree endevent
        event reczna multiple 0 none a_s5 endevent
        event stop multiple 0 blokada a_s1 condition memcompare * * 1 endevent ";
    let (program, signals) = found(&text);
    let id = |name: &str| program.event(name).expect("it is there");
    let track = rsz_core::TrackId(0);
    assert_eq!(
        switch_events(&program).get(&track),
        Some(&[Some(id("zw1_p")), Some(id("zw1_m"))])
    );
    let routes = scenery_routes(&program, &signals);
    let known: HashMap<EventId, &crate::signalling::SceneryRoute> =
        routes.iter().map(|route| (route.event, route)).collect();
    assert_eq!(known.len(), 2, "{routes:?}");
    let route = known[&id("droga")];
    assert_eq!(route.switches, [(track, 1)]);
    let [cleared] = route.clears[..] else {
        panic!("{route:?}")
    };
    assert_eq!((cleared.signal, cleared.kind), (0, IntentKind::Proceed));
    assert_eq!(&*signals.all()[0].events[cleared.by].alias, "s13");

    let mut events = Events::new(Arc::new(program), 1);
    let way = events.program().event("droga").expect("it is there");
    let free = events.program().event("jazda").expect("it is there");
    assert!(events.would_run(way, |_| false));
    assert!(events.would_run(free, |_| false) && !events.would_run(free, |_| true));
    let cell = events.program().cell("blokada").expect("it is there");
    events.write_cell(cell, None, [None, Some(1.0)]);
    assert!(!events.would_run(way, |_| false));
}

#[test]
fn what_an_event_does_is_what_was_read_of_it() {
    let text = semaphore("a", "");
    let program = Arc::new(link(&text, Options::default()));
    let signals = FoundSignals::of(&program, &PolishSignals);
    let signal = get(&signals, "a");
    for event in &signal.events {
        let mut events = Events::new(Arc::clone(&program), 1);
        let mut yard = Yard::default();
        step_to(&mut events, &mut yard, 0.1);
        events.launch(&mut yard, event.event, None);
        step_to(&mut events, &mut yard, 1.0);
        let mut lamps = [0.0; 8];
        for effect in &yard.effects {
            if let crate::Effect::Lights { lights, .. } = effect {
                for (own, new) in lamps.iter_mut().zip(lights) {
                    *own = new.unwrap_or(*own);
                }
            }
        }
        let cell = signal.cell.and_then(|cell| events.cell(cell));
        let shown = signal.shown(&PolishSignals, cell, |_| Some(lamps));
        let shown = shown.and_then(|shown| shown.aspect);
        assert_eq!(shown.as_ref(), event.aspect(), "{}", event.alias);
    }
}
