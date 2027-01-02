// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_power_build_characterisation.cpp,
// tests/unit/test_catenary_power_insulator_bridge.cpp, tests/unit/test_catenary_power_overlap.cpp
use std::fmt::Write;

use rsz_core::glam::DVec3;

use super::{Mersenne, fnv};
use crate::catenary::circuit::{Breaker, Breaking, Circuit, Feed, Resistances};
use crate::catenary::entry::Switch;
use crate::catenary::wiring::{Bridge, Entrance, SpanLoad, Supplier, Wiring, wire};

const NAMES: [&str; 5] = ["A", "B", "C", "S", "Z"];
const PLACES: [f64; 7] = [0.0, 1.0, 2.0, 3.0, 50.0, 100.0, 101.5];

fn draw_span(draw: &mut Mersenne, count: usize, chains: bool) -> SpanLoad {
    let mut span = SpanLoad {
        power: NAMES[draw.below(5)].to_owned(),
        ..SpanLoad::default()
    };
    for end in &mut span.ends {
        let (x, y) = (PLACES[draw.below(7)], draw.below(3) as f64);
        *end = DVec3::new(x, y, draw.below(2) as f64 * 4.0);
    }
    for end in &mut span.next {
        let next = draw.chance(70).then(|| draw.below(count + 1));
        let other = draw.below(2);
        *end = next.map(|next| (next, other));
    }
    if draw.chance(35) {
        for _ in 0..draw.below(3) {
            span.parallel.extend(draw.below(count + 2).checked_sub(1));
        }
    }
    span.resistivity = [0.075e-3, 0.1e-3, 0.05e-3][draw.below(3)];
    if draw.chance(25) {
        span.gap = Some([0.3, 0.6]);
    } else if draw.chance(8) {
        span.gap = Some([0.6, 0.3]);
    } else if draw.chance(5) {
        span.gap = Some([0.0, 1.0]);
    }
    span.chain = if chains {
        draw.below(4).checked_sub(1)
    } else {
        None
    };
    span
}

fn switch(draw: &mut Mersenne) -> Switch {
    Switch::numbered(draw.below(3) as i32)
}

fn draw_supplier(draw: &mut Mersenne, count: usize) -> Supplier {
    let name = NAMES[draw.below(4)];
    let mut supplier = Supplier::default();
    supplier.feed.name = name.to_owned();
    supplier.feed.voltage = 3000.0 + 100.0 * draw.below(4) as f64;
    supplier.feed.internal = 0.1 + 0.1 * draw.below(3) as f64;
    supplier.cabin = draw.chance(if name == "S" { 80 } else { 10 });
    supplier.at = DVec3::new(PLACES[draw.below(7)], 0.0, 0.0);
    let entrances = if draw.chance(50) { draw.below(3) } else { 0 };
    for _ in 0..entrances {
        let span = draw.below(count + 2).wrapping_sub(1);
        supplier.entrances.push(Entrance {
            to: (span, draw.below(2)),
            state: switch(draw),
            outlet: draw.below(4).checked_sub(1),
        });
    }
    let outlets = if draw.chance(50) { draw.below(3) } else { 0 };
    for outlet in 0..outlets {
        let mut breaker = Breaker {
            name: format!("{name}.{}", outlet + 1),
            ..Breaker::default()
        };
        breaker.tripping.current = 100.0 * draw.below(3) as f64;
        supplier.outlets.push(breaker);
    }
    for _ in 0..draw.below(4) {
        let partner = ["", "A.1", "B.2", "S.1", "nowhere"][draw.below(5)];
        supplier.partners.push(partner.to_owned());
    }
    supplier
}

fn draw_state(draw: &mut Mersenne) -> Breaking {
    Breaking {
        open: draw.chance(50),
        locked: draw.chance(30),
        timer: draw.below(5) as f64,
        trips: draw.below(4) as i32,
    }
}

/// `{:.6e}` of the C++.
fn number(value: f64) -> String {
    let written = format!("{value:.6e}");
    let (digits, exponent) = written.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{digits}e{sign}{:02}", exponent.abs())
}

fn signed(value: Option<usize>) -> i64 {
    value.map_or(-1, |value| value as i64)
}

fn describe(wiring: &Wiring) -> String {
    let circuit = &wiring.circuit;
    let mut out = format!("nodes {}\n", circuit.nodes());
    for branch in circuit.branches() {
        let [a, b] = branch.ends;
        let _ = writeln!(
            out,
            "branch {a} {b} {} {}",
            number(branch.resistance),
            signed(branch.breaker)
        );
    }
    let bits = |bits: &[bool]| -> String { bits.iter().map(|bit| if *bit { '1' } else { '0' }).collect() };
    for feed in circuit.feeds() {
        let state = feed.breaker;
        let _ = writeln!(
            out,
            "source {} {} {} {} {} {} {}",
            feed.name,
            feed.node,
            number(feed.voltage),
            number(feed.internal),
            bits(&[
                state.open,
                state.locked,
                feed.conducting,
                feed.earth,
                feed.recuperation
            ]),
            number(state.timer),
            state.trips
        );
    }
    for breaker in circuit.breakers() {
        let state = breaker.state;
        let _ = writeln!(
            out,
            "breaker {} {} {} {} {} {}",
            breaker.name,
            number(breaker.tripping.current),
            signed(breaker.partner),
            bits(&[state.open, state.locked, breaker.shorted]),
            number(state.timer),
            state.trips
        );
    }
    for node in 0..circuit.nodes() {
        let _ = writeln!(
            out,
            "island {}{}",
            signed(circuit.island(node)),
            bits(&[
                circuit.is_powered(node),
                circuit.is_fed(node),
                circuit.is_earthed(node)
            ])
        );
    }
    for [before, after] in &wiring.branches {
        let _ = writeln!(out, "span {} {}", signed(*before), signed(*after));
    }
    for feed in circuit.feeds() {
        let _ = writeln!(out, "mapped {}", feed.name);
    }
    out
}

/// 4000 lines drawn at random come out as in the original: every node, branch, source and breaker.
#[test]
fn the_same_circuits_as_the_original() {
    let mut draw = Mersenne::new(20_261_219);
    let (mut hash, mut powered, mut breakers) = (14_695_981_039_346_656_037, 0, 0);
    for _ in 0..4000 {
        let count = draw.below(13);
        let chains = draw.chance(50);
        let spans: Vec<_> = (0..count).map(|_| draw_span(&mut draw, count, chains)).collect();
        let suppliers: Vec<_> = (0..draw.below(5))
            .map(|_| draw_supplier(&mut draw, count))
            .collect();
        let bridges: Vec<_> = (0..draw.below(4))
            .rev()
            .map(|number| {
                let [a, b] = [(); 2].map(|()| draw.below(count + 2).wrapping_sub(1));
                let ends = [(a, draw.below(2)), (b, draw.below(2))];
                Bridge {
                    name: format!("L{}", number + 1),
                    ends,
                    state: switch(&mut draw),
                    resistance: 0.0,
                }
            })
            .collect();
        let mut before = Circuit::default();
        for _ in 0..draw.below(4) {
            let name = NAMES[draw.below(4)].to_owned();
            let breaker = draw_state(&mut draw);
            before.add_feed(Feed {
                name,
                breaker,
                conducting: draw.chance(70),
                ..Feed::default()
            });
        }
        for _ in 0..draw.below(4) {
            let name = ["A.1", "A.2", "B.1", "B.2", "S.1"][draw.below(5)].to_owned();
            let state = draw_state(&mut draw);
            before.add_breaker(Breaker {
                name,
                state,
                shorted: draw.chance(30),
                ..Breaker::default()
            });
        }
        let wiring = wire(&spans, &suppliers, &bridges, Resistances::default(), &before);
        hash = fnv(&describe(&wiring), hash);
        powered += wiring
            .branches
            .iter()
            .filter(|branches| branches[0].is_some())
            .count();
        breakers += wiring.circuit.breakers().len();
    }
    assert!(powered > 3000 && breakers > 1000);
    assert_eq!(hash, 12_103_048_418_858_598_411);
}

fn substation() -> Supplier {
    let mut supplier = Supplier::default();
    supplier.feed.name = "S".to_owned();
    supplier
}

fn connect(spans: &[SpanLoad], bridges: &[Bridge]) -> Wiring {
    let resistances = Resistances::default();
    wire(spans, &[substation()], bridges, resistances, &Circuit::default())
}

/// A disconnector from a point to itself goes over the section insulator there.
#[test]
fn a_disconnector_over_a_section_insulator() {
    let bridged = |state| {
        let span = SpanLoad {
            power: "S".to_owned(),
            chain: Some(0),
            ends: [DVec3::ZERO, DVec3::X * 60.0],
            gap: Some([0.45, 0.55]),
            ..SpanLoad::default()
        };
        let bridge = Bridge {
            name: "od1".to_owned(),
            ends: [(0, 0), (0, 1)],
            state,
            resistance: 0.0,
        };
        let mut wiring = connect(&[span], &[bridge]);
        wiring.circuit.settle();
        wiring
    };
    let after = |wiring: &Wiring| wiring.circuit.branches()[wiring.branches[0][1].unwrap()].ends[1];
    let closed = bridged(Switch::Closed);
    assert!(closed.circuit.is_fed(after(&closed)) && !closed.circuit.is_earthed(after(&closed)));
    let open = bridged(Switch::Open);
    assert!(open.branches[0][0].is_some() && open.branches[0][1].is_none());
    assert_eq!(open.locate(0, 0.2).map(|(_, place)| place), Some(0.2 / 0.45));
    assert_eq!(open.locate(0, 0.8), None);
    let earthed = bridged(Switch::Earthed);
    assert!(earthed.circuit.is_earthed(after(&earthed)));
}

/// Two tracks beside each other, and a part of the first one behind an open disconnector: a source of the scenery feeds both
/// tracks, a substation only the nearer one, and neither the part which is cut off.
#[test]
fn a_source_of_the_scenery_feeds_each_part_but_not_one_which_is_cut_off() {
    let span = |chain, from, aside| SpanLoad {
        power: "S".to_owned(),
        chain: Some(chain),
        ends: [from, from + 60.0].map(|x| DVec3::new(x, 0.0, aside)),
        ..SpanLoad::default()
    };
    let spans = [span(0, 0.0, 0.0), span(1, 0.0, 4.0), span(2, 60.0, 0.0)];
    let disconnector = Bridge {
        name: "od1".to_owned(),
        ends: [(0, 1), (2, 0)],
        state: Switch::Open,
        resistance: 0.0,
    };
    for (each_part, fed) in [(false, [true, false, false]), (true, [true, true, false])] {
        let supplier = Supplier {
            each_part,
            ..substation()
        };
        let bridges = std::slice::from_ref(&disconnector);
        let wiring = wire(
            &spans,
            &[supplier],
            bridges,
            Resistances::default(),
            &Circuit::default(),
        );
        let branches: Vec<bool> = wiring
            .branches
            .iter()
            .map(|branches| branches[0].is_some())
            .collect();
        assert_eq!(branches, fed);
    }
}

/// A line of three chains, 6 km each, and a fourth one behind an open disconnector. A source with a place feeds its near end, so there is
/// little left at the far one. One without a place feeds each chain, and still not the one which is cut off.
#[test]
fn a_source_without_a_place_feeds_each_chain_where_it_is() {
    let span = |chain: usize| SpanLoad {
        power: "S".to_owned(),
        chain: Some(chain),
        ends: [0.0, 6000.0].map(|along| DVec3::new(6000.0 * chain as f64 + along, 0.0, 0.0)),
        ..SpanLoad::default()
    };
    let spans = [0, 1, 2, 3].map(span);
    let bridge = |after: usize, state| Bridge {
        name: format!("od{after}"),
        ends: [(after, 1), (after + 1, 0)],
        state,
        resistance: 0.0,
    };
    let bridges = [
        bridge(0, Switch::Closed),
        bridge(1, Switch::Closed),
        bridge(2, Switch::Open),
    ];
    let far = |placeless| {
        let supplier = Supplier {
            each_part: true,
            placeless,
            ..substation()
        };
        let resistances = Resistances::default();
        let mut wiring = wire(&spans, &[supplier], &bridges, resistances, &Circuit::default());
        assert_eq!(wiring.circuit.feeds().len(), 1, "one source with one breaker");
        let (branch, along) = wiring.locate(2, 1.0).expect("it is fed");
        assert_eq!(wiring.locate(3, 0.5), None, "behind the open disconnector");
        wiring.circuit.add_load(branch, 1000.0, along);
        wiring.circuit.solve(0.01);
        let feed = &wiring.circuit.feeds()[0];
        feed.output - wiring.circuit.voltage_at(branch, along, 1000.0)
    };
    // 18 km of 0.09 ohm a kilometre, against the 6 km of its own chain
    let (placed, placeless) = (far(false), far(true));
    assert!((1500.0..1700.0).contains(&placed), "{placed}");
    assert!((200.0..600.0).contains(&placeless), "{placeless}");
}

/// The poles of the two chains of an overlap stand 23 m apart: the nearest ends are joined all the same.
#[test]
fn an_overlap_on_poles_apart() {
    let span = |chain: usize, from: f64, to: f64| SpanLoad {
        power: "S".to_owned(),
        chain: Some(chain),
        ends: [from, to].map(|x| DVec3::new(x, 0.0, chain as f64 * 0.3)),
        ..SpanLoad::default()
    };
    let mut spans = vec![
        span(0, 0.0, 60.0),
        span(0, 60.0, 120.0),
        span(1, 83.0, 143.0),
        span(1, 143.0, 203.0),
    ];
    spans[0].next[1] = Some((1, 0));
    spans[1].next[0] = Some((0, 1));
    spans[2].next[1] = Some((3, 0));
    spans[3].next[0] = Some((2, 1));
    let apart = connect(&spans, &[]);
    assert!(apart.branches[0][0].is_some() && apart.branches[2][0].is_none());
    spans[1].parallel.push(2);
    spans[2].parallel.push(1);
    let joined = connect(&spans, &[]);
    assert!([0, 2, 3].iter().all(|span| joined.branches[*span][0].is_some()));
}
