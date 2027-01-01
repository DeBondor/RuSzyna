// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_traction_resistance_characterisation.cpp
use std::fmt::Write;

use rsz_scenery::{Node, PowerSource, Traction};

use super::*;

/// `std::mt19937`.
struct Mersenne([u32; 624], usize);

impl Mersenne {
    fn new(seed: u32) -> Self {
        let mut state = [seed; 624];
        for index in 1..624 {
            let last = state[index - 1];
            state[index] = 1_812_433_253_u32
                .wrapping_mul(last ^ last >> 30)
                .wrapping_add(index as u32);
        }
        Self(state, 624)
    }

    fn below(&mut self, bound: u32) -> u32 {
        if self.1 == 624 {
            for index in 0..624 {
                let next = self.0[index] & 0x8000_0000 | self.0[(index + 1) % 624] & 0x7fff_ffff;
                let twist = if next & 1 == 1 { 0x9908_b0df } else { 0 };
                self.0[index] = self.0[(index + 397) % 624] ^ next >> 1 ^ twist;
            }
            self.1 = 0;
        }
        let mut value = self.0[self.1];
        self.1 += 1;
        value ^= value >> 11;
        value ^= value << 7 & 0x9d2c_5680;
        value ^= value << 15 & 0xefc6_0000;
        (value ^ value >> 18) % bound
    }
}

/// `{:.5g}` of the C++.
fn general(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let short = |digits: &str| match digits.contains('.') {
        true => digits.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => digits.to_owned(),
    };
    let written = format!("{value:.4e}");
    let (digits, exponent) = written.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    if (-4..5).contains(&exponent) {
        return short(&format!("{value:.*}", (4 - exponent) as usize));
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", short(digits), exponent.abs())
}

const SOURCES: u32 = 3;

fn random_wires(random: &mut Mersenne) -> Wires {
    let mut wires = Wires::default();
    for _ in 0..SOURCES {
        wires.add_source(Source::make_up("source".into(), 3000.0, 1000.0));
    }
    let count = 1 + random.below(12);
    for _ in 0..count {
        let mut wire = Wire::new(&Traction::default(), Location::new("test", 1));
        wire.resistivity = random.below(4) as f32 * 0.0001;
        wire.along = DVec3::new(f64::from(random.below(60)), f64::from(random.below(3)), 0.0);
        wire.feed = random.below(5) as u8;
        for end in 0..2 {
            // the end of the neighbour is drawn here and the neighbour later on
            wire.links[end] = Some((WireId(0), random.below(2) as u8));
            wire.resistance[end] = if random.below(3) == 0 { 0.0 } else { -1.0 };
        }
        wires.wires.push(wire);
    }
    for number in 0..wires.wires.len() {
        let wire = &mut wires.wires[number];
        for end in 0..2 {
            let link = random.below(count + 3);
            wire.links[end] = wire.links[end]
                .filter(|_| link < count)
                .map(|(_, to)| (WireId(link), to));
            if random.below(6) == 0 {
                wire.power[end] = Some(SourceId(random.below(SOURCES)));
            }
        }
        if random.below(5) == 0 {
            wire.fed_by = Some(SourceId(random.below(SOURCES)));
        }
    }
    wires
}

#[test]
fn the_resistance_from_the_fed_spans_is_that_of_the_original() {
    let mut hash = 14_695_981_039_346_656_037_u64;
    let mut coloured = 0;
    for round in 0..6000_u32 {
        let mut wires = random_wires(&mut Mersenne::new(round + 11));
        let mut calls = Mersenne::new(round * 7 + 3);
        for _ in 0..1 + calls.below(4) {
            let index = calls.below(wires.wires.len() as u32) as usize;
            let direction = calls.below(3).checked_sub(1);
            let resistance = f64::from(calls.below(5)) * 0.01;
            let source = Some(SourceId(calls.below(SOURCES)));
            let sourced = calls.below(2) == 0;
            for end in 0..2 {
                let away = direction.is_none_or(|direction| direction ^ 1 == end)
                    && !(sourced && direction.is_some());
                let power = &mut wires.wires[index].power[end as usize];
                if power.is_none() && away {
                    *power = source;
                }
            }
            match direction {
                Some(end) => wires.spread(index, end as usize, resistance, source.filter(|_| sourced)),
                None => wires.spread_both(index),
            }
        }
        let mut text = String::new();
        let source_of =
            |source: Option<SourceId>| source.map_or("-".to_owned(), |source| source.0.to_string());
        for wire in &wires.wires {
            let [first, second] = wire.power.map(source_of);
            let [near, far] = wire.resistance.map(|resistance| general(f64::from(resistance)));
            writeln!(text, "span {first}{second} {} {near} {far}", wire.feed).unwrap();
            coloured += usize::from(matches!(wire.feed, 1..=3));
        }
        for byte in text.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211);
        }
    }
    assert!(coloured > 2000);
    assert_eq!(hash, 9_663_437_262_558_432_676);
}

/// A line of wires over the z axis and what feeds it.
#[derive(Default)]
struct Line(Vec<Entry>);

impl Line {
    fn item(&mut self, item: Item) {
        self.0.push(Entry {
            at: Location::new("line.scm", self.0.len() as u32 + 1),
            template: None,
            group: None,
            item,
            from: rsz_scenery::Includes::default(),
        });
    }

    fn source(&mut self, name: &str, kind: PowerSourceKind) {
        self.item(Item::PowerSource(PowerSource {
            node: named(name),
            nominal_voltage: 3300.0,
            internal_resistance: 0.2,
            max_current: 2000.0,
            fast_breaker_time: 1.0,
            fast_breaker_repeats: 3,
            slow_breaker_time: 60.0,
            kind,
            ..PowerSource::default()
        }));
    }

    fn wire(&mut self, name: &str, supply: &str, x: f64, from: f64, to: f64) -> &mut Traction {
        self.item(Item::Traction(Box::new(Traction {
            node: named(name),
            supply: supply.into(),
            nominal_voltage: 3000.0,
            max_current: 1500.0,
            resistivity: f64::from(0.0001_f32),
            contact: [from, to].map(|z| DVec3::new(x, 5.6, z)),
            ..Traction::default()
        })));
        match self.0.last_mut().map(|entry| &mut entry.item) {
            Some(Item::Traction(wire)) => wire,
            _ => unreachable!(),
        }
    }

    fn build(&self) -> (Wires, Vec<String>) {
        let diagnostics = Diagnostics::default();
        let wires = Wires::new(&self.0, &diagnostics);
        let told = diagnostics
            .list()
            .iter()
            .map(|told| told.message.clone())
            .collect();
        (wires, told)
    }
}

fn named(name: &str) -> Node {
    Node {
        name: Some(name.into()),
        ..Node::default()
    }
}

fn id(index: u32) -> WireId {
    WireId(index)
}

#[test]
fn power_goes_along_a_line() {
    let mut line = Line::default();
    line.source("odcinek", PowerSourceKind::Section);
    line.source("podstacja", PowerSourceKind::Supply);
    for index in 0..5 {
        let supply = if index == 0 { "podstacja" } else { "odcinek" };
        line.wire(
            "none",
            supply,
            0.0,
            60.0 * f64::from(index),
            60.0 * f64::from(index + 1),
        );
    }
    let (mut wires, told) = line.build();
    assert!(told.is_empty(), "{told:?}");
    assert_eq!(wires.wires()[2].links, [Some((id(1), 1)), Some((id(3), 0))]);
    let source = wires.find_source("podstacja");
    assert_eq!(wires.wires()[0].fed_by, source);
    // half a span, then one more for each
    let far = &wires.wires()[4];
    assert_eq!(far.power, [source, None]);
    assert!((far.resistance[0] - 0.021).abs() < 1e-6, "{far:?}");
    assert_eq!(far.feed, 1);
    assert_eq!(
        wires.wires().iter().map(|wire| wire.last).collect::<Vec<_>>(),
        [1, 2, 0, 2, 1]
    );
    // the voltage at the end of the line under load
    let mut voltage = wires.voltage(id(4), 0.0, 0.0);
    assert!((voltage - 3300.0).abs() < 0.1, "{voltage}");
    for _ in 0..200 {
        wires.update(0.02, &mut Vec::new());
        voltage = wires.voltage(id(4), voltage, 1000.0);
    }
    // 1000 A over 0.221 ohms
    assert!((voltage - (3300.0 - 221.0)).abs() < 0.1, "{voltage}");
}

#[test]
fn a_span_between_two_substations_takes_from_both() {
    let mut line = Line::default();
    line.source("odcinek", PowerSourceKind::Section);
    line.source("a", PowerSourceKind::Supply);
    line.source("b", PowerSourceKind::Supply);
    line.wire("none", "a", 0.0, 0.0, 50.0);
    line.wire("none", "odcinek", 0.0, 50.0, 1050.0);
    line.wire("none", "b", 0.0, 1050.0, 1100.0);
    let (mut wires, _) = line.build();
    let middle = &wires.wires()[1];
    assert_eq!(middle.power, [Some(SourceId(1)), Some(SourceId(2))]);
    assert_eq!(middle.feed, 3);
    let mut voltage = 3300.0;
    for _ in 0..200 {
        voltage = wires.voltage(id(1), voltage, 1000.0);
        wires.update(0.02, &mut Vec::new());
    }
    let currents = [1, 2].map(|source| wires.source_state(SourceId(source)).unwrap().current);
    assert!(
        (currents[0] - currents[1]).abs() < 1e-6 && currents[0] > 400.0,
        "{currents:?}"
    );
    // one breaker opens and there is no voltage at all
    let saved = wires.save();
    wires.set_voltage(SourceId(2), 9_000_000.0);
    let mut opened = Vec::new();
    wires.voltage(id(1), voltage, 1000.0);
    wires.update(0.02, &mut opened);
    assert_eq!(
        opened,
        [Opened {
            source: SourceId(2),
            seconds: 1.0
        }]
    );
    assert_eq!(wires.voltage(id(1), voltage, 1000.0), 0.0);
    // as it was
    wires.restore(&saved);
    assert_eq!(wires.save(), saved);
    let bytes = postcard::to_allocvec(&saved).unwrap();
    assert_eq!(postcard::from_bytes::<PowerState>(&bytes).unwrap(), saved);
    wires.restore(&PowerState::default());
    assert_eq!(wires.save(), PowerState::default());
}

#[test]
fn a_run_beside_a_fed_one_takes_its_power() {
    let mut line = Line::default();
    line.source("odcinek", PowerSourceKind::Section);
    line.source("podstacja", PowerSourceKind::Supply);
    line.wire("none", "podstacja", 0.0, 0.0, 60.0);
    line.wire("a", "odcinek", 0.0, 60.0, 120.0).parallel = Some("b".into());
    // the next run begins beside the end of the first one
    line.wire("b", "odcinek", 0.3, 65.0, 125.0);
    line.wire("none", "odcinek", 0.3, 125.0, 185.0);
    line.wire("none", "odcinek", 0.3, 185.0, 245.0);
    let (wires, told) = line.build();
    assert!(told.is_empty(), "{told:?}");
    let source = wires.find_source("podstacja");
    let [a, b] = ["a", "b"].map(|name| wires.wire(wires.find(name).unwrap()).unwrap());
    assert_eq!((a.power[0], b.power[0]), (source, source));
    assert!(
        b.resistance[0] < 0.0,
        "that of the end itself isn't known in the original"
    );
    assert!((wires.wires()[3].resistance[0] - a.resistance[0]).abs() < 1e-9);
    assert_eq!((a.parallel, b.parallel), (wires.find("b"), wires.find("a")));
    assert!(a.is_uncertain() && !wires.wires()[0].parallel.is_some());
}

#[test]
fn what_the_scenery_lacks() {
    let mut line = Line::default();
    line.source("x", PowerSourceKind::Section);
    line.source("y", PowerSourceKind::Section);
    line.wire("none", "brak", 0.0, 0.0, 60.0);
    line.wire("none", "brak", 0.0, 60.0, 120.0).parallel = Some("nic".into());
    line.wire("none", "none", 9.0, 0.0, 60.0).parallel = Some("*".into());
    line.wire("none", "x", 20.0, 0.0, 60.0);
    line.wire("none", "y", 20.0, 60.0, 120.0);
    let (mut wires, told) = line.build();
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(told[0].contains("there is no power source \"brak\"; one of 3000 V and 1500 A"));
    assert!(told[1].contains("a wire of another section at 20.00 5.60 60.00"));
    assert!(told[2].contains("no wire \"nic\""));
    // the one which made the source up isn't connected to it, the next one is
    assert_eq!(wires.sources().len(), 3);
    assert!(wires.sources()[2].made_up);
    assert_eq!(
        (wires.wires()[0].fed_by, wires.wires()[1].fed_by),
        (None, Some(SourceId(2)))
    );
    // a wire with no source at all has the voltage it says
    assert_eq!(wires.voltage(id(2), 3000.0, 100.0), 3000.0);
    // and one of a section nothing feeds has none
    assert_eq!(wires.voltage(id(3), 3000.0, 100.0), 0.0);
    assert_eq!(wires.voltage(id(99), 3000.0, 100.0), 0.0);
}

#[test]
fn a_ring_with_no_power_ends() {
    let mut line = Line::default();
    for (from, to) in [
        ((0.0, 0.0), (50.0, 0.0)),
        ((50.0, 0.0), (50.0, 50.0)),
        ((50.0, 50.0), (0.0, 0.0)),
    ] {
        let wire = line.wire("none", "none", 0.0, 0.0, 1.0);
        wire.contact = [from, to].map(|(x, z)| DVec3::new(x, 5.6, z));
    }
    let (mut wires, _) = line.build();
    assert!(
        wires
            .wires()
            .iter()
            .all(|wire| wire.links.iter().all(Option::is_some))
    );
    wires.spread(0, 0, 0.0, None);
    // points which aren't numbers
    line.wire("none", "none", f64::NAN, 0.0, f64::INFINITY);
    assert_eq!(line.build().0.wires().len(), 4);
}
