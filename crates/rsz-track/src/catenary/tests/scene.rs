// SPDX-License-Identifier: MPL-2.0
use std::fmt::Write;

use rsz_core::glam::DVec3;
use rsz_core::math;
use rsz_scenery::{Entry, Item, Node, PowerSource};
use rsz_text::{Diagnostics, Location, MemoryFiles};

use crate::Wires;
use crate::catenary::entry::Switch;
use crate::catenary::powerline::{Catalog, PowerLines};
use crate::catenary::{Catenary, Detail, Plans, Resistances, Supply, Supports, Types, Weather, WireShape};
use crate::pantograph::{Slide, still};

/// The files of a scenery made for a test: `net.txt` with the entries.
fn files(text: &str) -> MemoryFiles {
    let mut files = MemoryFiles::default();
    files.insert("scenery/net.txt", text);
    files
}

pub fn build(text: &str, temperature: f64) -> (Catenary, Diagnostics) {
    build_from(&files(text), temperature)
}

/// Of `scenery/net.txt` and the types in `data/`.
pub fn build_from(files: &MemoryFiles, temperature: f64) -> (Catenary, Diagnostics) {
    build_files(files, &["net.txt"], temperature)
}

/// Of several files in `scenery/`.
pub fn build_files(files: &MemoryFiles, names: &[&str], temperature: f64) -> (Catenary, Diagnostics) {
    let diagnostics = Diagnostics::default();
    let entry = |name: &&str| Entry {
        at: Location::new("test.scn", 1),
        from: rsz_scenery::Includes::default(),
        template: None,
        group: None,
        item: Item::Catenary {
            file: (*name).into(),
            place: Default::default(),
        },
    };
    let entries: Vec<Entry> = names.iter().map(entry).collect();
    let plans = Plans::read(&entries, files, &diagnostics);
    let mut faults = Vec::new();
    let types = Types::read(files, "data/", plans.types(), &mut faults);
    let at = Location::new("data", 0);
    for fault in faults {
        diagnostics.report(rsz_text::Severity::Error, at.clone(), fault);
    }
    let mut supports = Supports::read(files, "data/");
    assert_eq!(supports.read_parts(files, "data/"), [""; 0]);
    let line = Catenary::new(plans, types, supports, 0, temperature, &diagnostics);
    (line, diagnostics)
}

fn quiet(text: &str, temperature: f64) -> Catenary {
    let (line, diagnostics) = build(text, temperature);
    let told: Vec<String> = diagnostics.list().iter().map(|item| item.to_string()).collect();
    assert_eq!(told, [""; 0]);
    line
}

/// A straight chain of supports every 60 m along `z` from `from`, zigzag 0.2 m, poles 2.7 m beside.
pub fn supports(out: &mut String, name: &str, count: usize, x: f64, from: f64) {
    for index in 0..count {
        let z = from + 60.0 * index as f64;
        let (at, card) = if index % 2 == 0 {
            (x + 0.2, 1124)
        } else {
            (x - 0.2, 1113)
        };
        let _ = writeln!(
            out,
            "node -1 0 {name}{index} suspension scheme {card} 1 at {at} 5.6 {z} pole 1611-12 {} 0 {z} endsuspension",
            x + 2.7
        );
    }
}

fn names(name: &str, count: usize) -> String {
    (0..count).map(|index| format!("{name}{index} ")).collect()
}

/// One track with weights at both ends, held fast in the middle.
pub fn whole_line(count: usize) -> String {
    let mut text = String::new();
    supports(&mut text, "s", count, 0.0, 0.0);
    let last = 60.0 * (count - 1) as f64;
    let _ = write!(
        text,
        "node -1 0 a anchor device 0461 network YC120-2C pole 1611-12 2.7 0 -50 toward 0 5.6 0 endanchor
         node -1 0 b anchor device 0461 network YC120-2C pole 1611-12 2.7 0 {} toward 0 5.6 {last} endanchor
         node -1 0 main chain power pt voltage 3000 type YC120-2C anchor_start a anchor_end b middle s{} suspensions {} endchain\n",
        last + 50.0,
        count / 2,
        names("s", count),
    );
    text
}

#[test]
fn a_line_is_put_together() {
    let line = quiet(&whole_line(9), 10.0);
    assert_eq!((line.spans.len(), line.entries().len()), (10, 10));
    let chain = &line.chains[0];
    assert!(chain.spans.iter().all(Option::is_some));
    let span = &line.spans[1].traction;
    assert_eq!(span.node.name.as_deref(), Some("main_2"));
    assert_eq!(
        span.contact,
        [DVec3::new(0.2, 5.6, 0.0), DVec3::new(-0.2, 5.6, 60.0)]
    );
    // over the contact wire by the height of the type
    assert_eq!(span.messenger[0], DVec3::new(0.2, 7.3, 0.0));
    assert!((span.resistivity - 0.075e-3).abs() < 1e-12);
    // the droppers end before an anchor
    assert_eq!((line.spans[0].traction.sections, span.sections), (0, 15));
    let wires = Wires::new(line.entries(), &Diagnostics::default());
    assert!((wires.wires().iter().skip(1).take(8)).all(|wire| wire.links.iter().all(Option::is_some)));
    assert_eq!(line.span_of(line.wire_of(3).unwrap()), Some(3));
}

/// The same line written in the scenery itself, with capitals in its names: what refers to them finds them.
#[test]
fn a_line_in_the_scenery_itself_is_joined_by_names_with_capitals() {
    let text = whole_line(9)
        .replace("node -1 0 s", "node -1 0 Tor1_S")
        .replace("middle s", "middle Tor1_S")
        .replace(
            "anchor_start a anchor_end b",
            "anchor_start Kot_A anchor_end Kot_B",
        )
        .replace("node -1 0 a ", "node -1 0 Kot_A ")
        .replace("node -1 0 b ", "node -1 0 Kot_B ");
    let (head, list) = text.split_once("suspensions ").expect("the chain has them");
    let text = format!(
        "{head}suspensions {}",
        list.replace('s', "Tor1_S").replace("Tor1_Suspen", "suspen")
    );
    let mut files = MemoryFiles::default();
    files.insert("scenery/test.scn", &text);
    let diagnostics = Diagnostics::default();
    let scenery =
        rsz_scenery::Scenery::read(&files, "test.scn", &rsz_scenery::Options::default(), &diagnostics)
            .expect("it is there");
    let plans = Plans::read(&scenery.entries, &files, &diagnostics);
    let types = Types::read(&files, "data/", plans.types(), &mut Vec::new());
    let line = Catenary::new(
        plans,
        types,
        Supports::read(&files, "data/"),
        0,
        10.0,
        &diagnostics,
    );
    let told: Vec<String> = diagnostics.list().iter().map(|item| item.to_string()).collect();
    assert_eq!(told, [""; 0]);
    assert_eq!(line.spans.len(), 10);
    assert!(line.chains[0].spans.iter().all(Option::is_some));
}

/// With 700 m to the middle and 20 degrees more the wires are 0.24 m longer: the weights go down four times as much, as in the
/// table of the device.
#[test]
fn weights_follow_the_temperature() {
    let line = |temperature| quiet(&whole_line(9), temperature);
    let device = |line: &Catenary| line.anchors[0].device.unwrap().tension;
    let (cold, set, warm) = (device(&line(-20.0)), device(&line(10.0)), device(&line(30.0)));
    assert_eq!((set.pulley, set.weights_at), (1.75, 2.25));
    let way: f64 = 240.0 + math::hypot(50.0, 2.5);
    let longer = way * 17e-6 * 20.0;
    assert!((warm.pulley - (1.75 - longer)).abs() < 1e-4, "{}", warm.pulley);
    assert!((warm.weights_at - (2.25 - 4.0 * longer)).abs() < 4e-4);
    assert!(cold.weights_at > set.weights_at && !cold.grounded);
    // 1373 + 1434 daN over 4 are 26.5 weights of 27 kg
    assert_eq!((set.weights, set.share), (26, 1.0));
}

#[test]
fn brackets_turn_with_the_wires() {
    let line = quiet(&whole_line(9), 40.0);
    let moved = |name: &str| line.suspensions[line.names[&(0, name.to_owned())]].moved[1].z;
    assert_eq!(moved("s4"), 0.0);
    // away from the middle by its distance
    let expected = 240.0 * 17e-6 * 30.0;
    assert!((moved("s8") - expected).abs() < 2e-3 && (moved("s0") + expected).abs() < 2e-3);
    assert!(moved("s6") > 0.4 * expected && moved("s6") < 0.6 * expected);
    // the spans go to the wires where they are now
    let last = line.spans[8].traction.contact[1].z;
    assert!((last - (480.0 + moved("s8"))).abs() < 1e-3);
}

#[test]
fn a_line_short_of_weights_hangs_lower() {
    let text = whole_line(9).replace("toward 0 5.6 0 endanchor", "toward 0 5.6 0 missing 10 endanchor");
    let line = quiet(&text, 10.0);
    let tension = line.anchors[0].device.unwrap().tension;
    assert_eq!(tension.weights, 16);
    assert!(
        tension.shortening > 0.02 && tension.weights_at > 2.25,
        "{tension:?}"
    );
    let share = 16.0 / 26.0;
    // up to the middle, whole newtons of ten
    assert_eq!(
        line.spans[2].traction.tension,
        [(1373.0_f64 * share).round(), (1434.0_f64 * share).round()]
    );
    assert_eq!(line.spans[7].traction.tension, [0.0; 2]);
    let shape = WireShape::new(&line, &Weather::default());
    // sag0 (H0 - H) / (H + Hc) of the original
    let weight = (1.06 + 2.0 * 0.89) * 9.80665;
    let sag = weight * 3600.0 / (8.0 * 13_730.0);
    let expected = sag * (13_730.0 * (1.0 - share)) / ((13_730.0 + 14_340.0) * share);
    assert!(
        (shape.drop(2, 0.5) - expected).abs() < 1e-3,
        "{} {expected}",
        shape.drop(2, 0.5)
    );
}

#[test]
fn ice_and_heat_change_the_wire_a_pantograph_follows() {
    let line = quiet(&whole_line(9), 10.0);
    let calm = WireShape::new(&line, &Weather::default());
    assert!(calm.drop(3, 0.5).abs() < 1e-9);
    let iced = Weather {
        ice: 0.01,
        ..Weather::default()
    };
    let iced = WireShape::new(&line, &iced);
    // 10 mm around three wires are some 17.5 N/m, carried by 28 kN
    let load: f64 = [0.012, 0.012, 0.014]
        .iter()
        .map(|d| 900.0 * 9.80665 * std::f64::consts::PI * 0.01 * (d + 0.01))
        .sum();
    let expected = load * 3600.0 / 8.0 / 28_070.0;
    assert!(
        (iced.drop(3, 0.5) - expected).abs() < 1e-3,
        "{} {expected}",
        iced.drop(3, 0.5)
    );
    assert!((iced.drop(3, 0.25) / iced.drop(3, 0.5) - 0.75).abs() < 1e-9);
    // weights keep the tension at any temperature
    let hot = Weather {
        temperature: 40.0,
        ..Weather::default()
    };
    assert!(WireShape::new(&line, &hot).drop(3, 0.5).abs() < 1e-9);
    let fixed = quiet(&whole_line(9).replace("device 0461", "device 0403"), 10.0);
    let frost = Weather {
        temperature: -20.0,
        ..Weather::default()
    };
    let (hot, cold) = (WireShape::new(&fixed, &hot), WireShape::new(&fixed, &frost));
    assert!(
        hot.drop(3, 0.5) > 0.03 && cold.drop(3, 0.5) < -0.03,
        "{} {}",
        hot.drop(3, 0.5),
        cold.drop(3, 0.5)
    );
    // 60 N in the middle of 60 m
    assert!((calm.lift(3, 0.5, 60.0) - 60.0 * 15.0 / 28_070.0).abs() < 1e-5);
    assert_eq!(calm.lift(3, 0.0, 60.0), 0.0);
    // what is drawn is as low as what the pantograph follows
    let middle = |shape: &WireShape| {
        let hung = line.hang(3, shape).unwrap();
        hung.shape
            .point(&hung.points, crate::catenary::span::Element::Contact, 30.0)
            .unwrap()
            .y
    };
    assert!((middle(&calm) - middle(&iced) - iced.drop(3, 0.5)).abs() < 1e-3);
}

/// A pantograph finds the wire of a chain, and the shape of it.
#[test]
fn a_pantograph_follows_a_chain() {
    let line = quiet(&whole_line(9), 10.0);
    let wires = Wires::new(line.entries(), &Diagnostics::default());
    let slide = |z: f64| Slide {
        base: DVec3::new(0.0, 3.8, z),
        front: DVec3::Z,
        up: DVec3::Y,
        left: DVec3::X,
        half_width: 0.8,
        horn: 0.3,
        height: 1.8,
    };
    let iced = WireShape::new(
        &line,
        &Weather {
            ice: 0.01,
            ..Weather::default()
        },
    );
    let mut held = None;
    for step in 0..480 {
        let z = f64::from(step) + 0.5;
        let touch = wires.touch(&slide(z), held, true, &still);
        let (wire, height) = touch.wire.unwrap_or_else(|| panic!("{z}"));
        assert!((height - 1.8).abs() < 1e-6, "{z} {height}");
        let bent = wires.touch(&slide(z), held, false, &|wire, along| iced.offset(wire, along));
        let span = line.span_of(wire).unwrap();
        let along = (z / 60.0).fract();
        let expected = 1.8 - iced.drop(span, along);
        assert!((bent.wire.unwrap().1 - expected).abs() < 1e-6, "{z}");
        held = Some(wire);
    }
}

/// Two chains which overlap for a span: joined, or insulated and joined by a disconnector.
fn overlap(isolated: &str) -> String {
    let mut text = String::new();
    supports(&mut text, "a", 6, 0.0, 0.0);
    supports(&mut text, "b", 6, 0.4, 240.0);
    let _ = write!(
        text,
        "node -1 0 ka anchor device 0461 pole 1611-12 2.7 0 350 toward 0 5.6 300 endanchor
         node -1 0 kb anchor device 0461 pole 1611-12 3.1 0 190 toward 0.4 5.6 240 endanchor
         node -1 0 first chain power one type C120-2C anchor_end ka {isolated} suspensions {} endchain
         node -1 0 second chain power one type C120-2C anchor_start kb suspensions {} endchain
         node -1 0 one substation at 5 0 0 outlet w trip 2500 endsubstation
         node -1 0 od1 disconnector state open from first a2 to second b2 enddisconnector\n",
        names("a", 6),
        names("b", 6),
    );
    text
}

fn supply(line: &Catenary) -> (Supply, Diagnostics) {
    let diagnostics = Diagnostics::default();
    let supply = Supply::new(line, line.entries(), Resistances::default(), &diagnostics);
    (supply, diagnostics)
}

/// The volts at a span after some steps with a load there.
fn volts(supply: &mut Supply, line: &Catenary, span: usize, amperes: f64) -> f64 {
    let wire = line.wire_of(span).unwrap();
    for _ in 0..3 {
        supply.voltage(wire, 0.5, amperes);
        supply.update(0.01);
    }
    supply.voltage(wire, 0.5, amperes).unwrap()
}

#[test]
fn an_overlap_joins_two_chains() {
    let line = quiet(&overlap(""), 10.0);
    // the last whole span of the first chain and the first one of the second run beside each other
    let beside = line.spans.iter().filter(|span| span.beside.is_some()).count();
    assert!(beside >= 2, "{beside}");
    let (mut supply, _) = supply(&line);
    let far = line.chains[1].spans[4].unwrap();
    let volts = volts(&mut supply, &line, far, 1000.0);
    // 0.2 ohm inside the substation, and some 500 m of 0.06 ohm a kilometre
    assert!((3040.0..3090.0).contains(&volts), "{volts}");
    assert!((supply.feed("one").unwrap().current - 1000.0).abs() < 1.0);
    let wires = Wires::new(line.entries(), &Diagnostics::default());
    assert!(
        wires
            .wires()
            .iter()
            .filter(|wire| wire.parallel.is_some())
            .count()
            >= 2
    );
}

#[test]
fn a_disconnector_feeds_an_insulated_section() {
    let line = quiet(&overlap("isolated end"), 10.0);
    let (mut supply, _) = supply(&line);
    let far = line.chains[1].spans[4].unwrap();
    // the substation has one cable, to the first chain
    assert_eq!(volts(&mut supply, &line, far, 100.0), 0.0);
    assert!(supply.switch("OD1", Switch::Closed) && !supply.switch("od2", Switch::Closed));
    supply.update(0.01);
    assert!(volts(&mut supply, &line, far, 100.0) > 3200.0);
    let saved = supply.save();
    assert_eq!(saved.switches.len(), 1);
    let (mut other, _) = self::supply(&line);
    other.restore(&saved);
    other.update(0.01);
    assert!(volts(&mut other, &line, far, 100.0) > 3200.0);
    // an earthed one shorts nothing but its own side, and the breaker stays closed
    supply.switch("od1", Switch::Earthed);
    supply.update(0.01);
    assert_eq!(volts(&mut supply, &line, far, 100.0), 0.0);
    assert!(!supply.breaker("one.w").unwrap().state.open);
    let first = line.wire_of(0).unwrap();
    assert_eq!(supply.part(first, 0.5), Some(("one".to_owned(), false)));
}

#[test]
fn a_breaker_opens_and_closes_again() {
    let line = quiet(&overlap(""), 10.0);
    let (mut supply, _) = supply(&line);
    let wire = line.wire_of(0).unwrap();
    supply.voltage(wire, 0.5, 4000.0);
    supply.update(0.01);
    assert!(supply.breaker("one.w").unwrap().state.open);
    supply.update(0.01);
    assert_eq!(supply.voltage(wire, 0.5, 0.0), Some(0.0));
    let saved = supply.save();
    assert!(saved.breakers["one.w"].0.open);
    for _ in 0..110 {
        supply.update(0.01);
    }
    assert!(!supply.breaker("one.w").unwrap().state.open);
    assert!(supply.voltage(wire, 0.5, 0.0).unwrap() > 3200.0);
}

#[test]
fn a_line_nobody_feeds_has_its_nominal_voltage() {
    let line = quiet(&whole_line(5), 10.0);
    let (mut supply, _) = supply(&line);
    let wire = line.wire_of(2).unwrap();
    assert!(supply.is_nominal(wire));
    supply.update(0.01);
    assert_eq!(supply.voltage(wire, 0.5, 5000.0), Some(3000.0));
}

/// The two tracks of a line, not joined, which name the same supply.
#[test]
fn a_power_source_of_the_scenery_feeds_every_part_which_names_it() {
    let mut text = String::new();
    supports(&mut text, "a", 4, 0.0, 0.0);
    supports(&mut text, "b", 4, 30.0, 0.0);
    for (name, chain) in [("a", "first"), ("b", "second")] {
        let _ = writeln!(
            text,
            "node -1 0 {chain} chain power pt type C120-2C suspensions {} endchain",
            names(name, 4)
        );
    }
    let line = quiet(&text, 10.0);
    let mut source = PowerSource {
        nominal_voltage: 3580.0,
        internal_resistance: 0.2,
        ..PowerSource::default()
    };
    source.node.name = Some("pt".into());
    let entry = Entry {
        at: Location::new("test.scn", 1),
        from: rsz_scenery::Includes::default(),
        template: None,
        group: None,
        item: Item::PowerSource(source),
    };
    let mut supply = Supply::new(&line, [&entry], Resistances::default(), &Diagnostics::default());
    for chain in &line.chains {
        let volts = volts(&mut supply, &line, chain.spans[1].unwrap(), 0.0);
        assert!((volts - 3580.0).abs() < 1.0, "{volts}");
    }
}

#[test]
fn a_section_insulator_parts_a_chain() {
    let text = whole_line(9).replace(
        "suspensions s0",
        "insulator s3 resin other insulator s5 ceramic - at 20 suspensions s0",
    ) + "node -1 0 pt substation at 3 0 0 endsubstation node -1 0 other substation at 3 0 290 voltage 3400 endsubstation";
    let line = quiet(&text, 10.0);
    let span = &line.spans[4].traction;
    let [from, to] = span.contact_gap.unwrap();
    assert!((0.5 * (from + to) - 30.0).abs() < 0.01 && (to - from - 2.906).abs() < 0.001);
    let gap = line.spans[6].traction.messenger_gap.unwrap();
    assert!((0.5 * (gap[0] + gap[1]) - 20.0).abs() < 0.01 && (gap[1] - gap[0] - 1.1).abs() < 0.001);
    // the wires aren't drawn there, nor a dropper
    let hung = line.hang(4, &WireShape::new(&line, &Weather::default())).unwrap();
    for piece in &hung.shape.pieces {
        for end in piece.ends {
            let at = end.z - 180.0;
            assert!(
                at <= from + 1e-3
                    || at >= to - 1e-3
                    || piece.element == crate::catenary::span::Element::Messenger
            );
        }
    }
    let (mut supply, _) = supply(&line);
    supply.update(0.01);
    let at = |supply: &mut Supply, span: usize, along: f64| {
        supply
            .voltage(line.wire_of(span).unwrap(), along, 0.0)
            .unwrap()
            .round()
    };
    assert_eq!(
        (at(&mut supply, 4, 0.2), at(&mut supply, 4, 0.8)),
        (3300.0, 3400.0)
    );
    // its cable goes in between the two insulators, and past the other one there is nothing
    assert_eq!((at(&mut supply, 5, 0.5), at(&mut supply, 7, 0.5)), (3400.0, 0.0));
}

/// Past several insulators the nearest one counts, whatever their order, and one without a source gives back that of the chain.
#[test]
fn the_source_past_section_insulators() {
    for insulators in [
        "insulator s2 resin other insulator s4 resin - insulator s6 resin third",
        "insulator s6 resin third insulator s4 resin - insulator s2 resin other",
    ] {
        let text = whole_line(9).replace("suspensions s0", &format!("{insulators} suspensions s0"));
        let line = quiet(&text, 10.0);
        let chain = &line.chains[0];
        let first = chain.entry.point_of("s0").unwrap();
        let sources: Vec<_> = (0..8)
            .map(|span| &*line.spans[chain.spans[first + span].unwrap()].traction.supply)
            .collect();
        let own = &*chain.entry.power;
        // the span with the insulator is still that before it
        let expected = [own, own, own, "other", "other", own, own, "third"];
        assert_eq!(sources, expected, "{insulators}");
    }
}

/// A substation is found whatever the case of its name, and so is a source of the scenery.
#[test]
fn a_source_is_found_by_its_name_in_any_case() {
    let text = whole_line(5).replace("power pt", "power pT")
        + "node -1 0 Pt substation at 3 0 0 voltage 3400 endsubstation";
    let line = quiet(&text, 10.0);
    let (mut supply, _) = supply(&line);
    assert!(!supply.is_nominal(line.wire_of(2).unwrap()));
    assert!((volts(&mut supply, &line, 2, 0.0) - 3400.0).abs() < 1.0);
    assert!(supply.feed("PT").is_some());
}

#[test]
fn dismantled_lines_have_no_wire_for_a_pantograph() {
    for (word, wired) in [
        ("wires", false),
        ("looted", false),
        ("messenger_only", true),
        ("poles", false),
    ] {
        let text = whole_line(9).replace("suspensions s0", &format!("dismantled {word} suspensions s0"));
        let line = quiet(&text, 10.0);
        assert!(line.entries().is_empty(), "{word}");
        let shape = WireShape::new(&line, &Weather::default());
        assert_eq!(
            line.span_lines(3, &shape, DVec3::ZERO).is_empty(),
            !wired,
            "{word}"
        );
        let brackets = (0..9).filter(|index| !line.bracket(*index, DVec3::ZERO, Detail::Far).is_empty());
        let count = brackets.count();
        assert!(
            if word == "poles" { count == 0 } else { count > 2 },
            "{word} {count}"
        );
        assert_eq!(line.poles().instances.len(), 11, "{word}");
    }
}

/// Every shape has its triangles turned outwards, and nothing is out of place.
#[test]
fn shapes_are_whole() {
    let mut text = whole_line(9).replace(
        "suspensions s0",
        "insulator s2 resin - insulator s6 ceramic - connection s1 0648 side suspensions s0",
    );
    supports(&mut text, "t", 4, 3.6, 60.0);
    text += "node -1 0 side chain power pt type 2C120-2C suspensions t0 t1 t2 t3 endchain
        node 500 0 g gantry beam E124 mast 3033-2 -4 0 90 mast 3033-2 9 0 90 guy 1 270 6 0 35 1 0 endgantry
        node 500 0 h suspension scheme 1241 3 at -1 5.6 90 pole 4840-5 1.5 7.4 90 endsuspension
        node 500 0 e earthing from s0 to s8 holder s3 arm endearthing
        node 500 0 f earthing line AFL6-35 from t0 to t3 endearthing
        node 500 0 w suspension scheme 1110 1 at 20 5.6 90 pole 1701 22.5 0 90 arrester 0.3 guy 0 8 0 22 0 0 endsuspension
        node 500 0 od disconnector card 0661 state open from main s1 to side t1 enddisconnector";
    let line = quiet(&text, 10.0);
    let shape = WireShape::new(&line, &Weather::default());
    let near = DVec3::new(0.0, 5.0, 200.0);
    let mut parts: Vec<(String, Vec<_>)> = Vec::new();
    for detail in Detail::ALL {
        for (index, model) in line.poles().models.iter().enumerate() {
            parts.push((format!("pole {index}"), model.shapes[detail as usize].clone()));
        }
        for span in 0..line.spans.len() {
            parts.push((
                format!("span {span}"),
                line.span_shape(span, &shape, near, detail),
            ));
        }
        for held in 0..line.suspensions.len() {
            parts.push((format!("bracket {held}"), line.bracket(held, near, detail)));
            parts.push((
                format!("fixtures {held}"),
                line.fixtures(held, &|_| Switch::Open, near, detail),
            ));
            parts.push((format!("stays {held}"), line.guy_shape(held, near, detail)));
        }
        for anchor in 0..line.anchors.len() {
            parts.push((
                format!("device {anchor}"),
                line.device_shape(anchor, near, detail),
            ));
        }
        parts.push(("portal".to_owned(), line.gantry_shape(0, near, detail)));
        let ropes = line.ropes();
        assert_eq!((ropes.spans.len(), ropes.holders.len()), (8 + 9, 9 + 12));
        parts.extend(
            ropes
                .spans
                .iter()
                .map(|span| ("rope".to_owned(), span.shape(near, detail))),
        );
        parts.extend(
            ropes
                .holders
                .iter()
                .map(|item| ("holder".to_owned(), item.shape(near, detail))),
        );
    }
    for (name, shapes) in &parts {
        for shape in shapes {
            let (mut turned, mut count) = (0, 0);
            for corners in shape.indices.as_chunks::<3>().0 {
                let corners = [0, 1, 2].map(|corner| shape.vertices[corners[corner] as usize]);
                let [a, b, c] = corners.map(|corner| corner.position.as_dvec3());
                assert!(
                    [a, b, c].iter().all(|at| at.is_finite() && at.length() < 1000.0),
                    "{name}"
                );
                let face = (b - a).cross(c - a);
                let normal: DVec3 = corners.iter().map(|corner| corner.normal.as_dvec3()).sum();
                // single precision can't tell the side of the smallest ones
                if face.length() > 1e-6 {
                    count += 1;
                    turned += usize::from(face.dot(normal) <= 0.0);
                }
            }
            assert!(
                shape.indices.len() % 3 == 0 && !shape.indices.is_empty(),
                "{name}"
            );
            assert!(
                turned == 0,
                "{name} {:?}: {turned} of {count} turned",
                shape.material
            );
        }
    }
    assert!(parts.iter().filter(|(_, shapes)| !shapes.is_empty()).count() > 80);
}

/// A wire which crosses over another one 1 cm higher has a piece of wire on the lower one which holds both together.
#[test]
fn wires_which_cross_are_held_together() {
    let mut text = String::new();
    supports(&mut text, "s", 3, 0.0, 0.0);
    text += "node -1 0 x suspension scheme 1110 1 at -2 5.61 0 pole 1611-12 -5 0 0 endsuspension
        node -1 0 y suspension scheme 1110 1 at 2 5.61 60 pole 1611-12 5 0 60 endsuspension
        node -1 0 main chain power p type C95-C suspensions s0 s1 s2 endchain
        node -1 0 over chain power p type C95-C suspensions x y endchain";
    let line = quiet(&text, 10.0);
    let lower = line.chains[0].spans[0].unwrap();
    let upper = line.chains[1].spans[0].unwrap();
    assert_eq!(
        (line.spans[lower].beside, line.spans[upper].beside),
        (Some(upper), Some(lower))
    );
    let shape = WireShape::new(&line, &Weather::default());
    let triangles = |line: &Catenary, span| -> usize {
        let shapes = line.span_shape(span, &shape, DVec3::ZERO, Detail::Middle);
        shapes.iter().map(|shape| shape.indices.len() / 3).sum()
    };
    let apart = quiet(&text.replace("5.61", "5.70"), 10.0);
    let more = |span| triangles(&line, span) as i64 - triangles(&apart, span) as i64;
    assert_eq!(more(upper), 0);
    // a tube with six sides, and two clamps
    assert_eq!(more(lower), 6 * 2 + 2 * 4 + 2 * 12);
}

#[test]
fn what_is_missing_is_told() {
    let text = "node -1 0 s0 suspension scheme 1110 1 at 0 5.6 0 pole 1611-12 3 0 0 endsuspension
        node -1 0 s0 suspension scheme 1110 1 at 0 5.6 9 pole 1611-12 3 0 9 endsuspension
        node -1 0 k anchor on s7 pole x 0 0 0 toward 0 5 5 endanchor
        node -1 0 c chain power p type C95-C anchor_end k suspensions s0 endchain
        node -1 0 d disconnector from c s0 to nowhere s0 enddisconnector";
    let (line, diagnostics) = build(text, 10.0);
    let (_, more) = supply(&line);
    diagnostics.merge(&more);
    let told: Vec<String> = diagnostics.list().iter().map(|item| item.to_string()).collect();
    let has = |part: &str| told.iter().any(|text| text.contains(part));
    assert!(line.spans.is_empty(), "{told:#?}");
    assert!(
        has("duplicate suspension name") && has("suspension \"s7\"") && has("no place"),
        "{told:#?}"
    );
    assert!(has("disconnector \"d\" points at"), "{told:#?}");
    let (_, diagnostics) = {
        let text = "node -1 0 s0 suspension scheme 1110 1 at 0 5.6 0 pole p 3 0 0 endsuspension
            node -1 0 s1 suspension scheme 1110 1 at 0 5.6 60 pole p 3 0 60 endsuspension
            node -1 0 c chain power p suspensions s0 s1 endchain";
        build(text, 10.0)
    };
    assert!(diagnostics.is_empty());
}

#[test]
fn nodes_of_a_scenery_make_a_line_too() {
    let words = |text: &str| text.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    let node = |kind: &str, name: &str, text: &str| Entry {
        at: Location::new("a.scm", 3),
        from: rsz_scenery::Includes::default(),
        template: None,
        group: None,
        item: Item::Other {
            kind: kind.into(),
            node: Node {
                range_max: -1.0,
                range_min: 0.0,
                name: Some(name.into()),
            },
            place: Default::default(),
            words: words(text),
        },
    };
    // the chain comes before what it names
    let entries = [
        node("chain", "c", "power p type C95-C suspensions a b"),
        node("suspension", "a", "scheme 1110 1 at 0 5.6 0 pole 1611-12 3 0 0"),
        node("suspension", "b", "scheme 1110 1 at 0 5.6 60 pole 1611-12 3 0 60"),
        node(
            "powerline",
            "l",
            "conductor x diameter 9 mass 140 cores 1 section 40 modulus 80000 expansion 1.9e-5 stress 60 temperature 10 point 0 8 0 point 40 8 0",
        ),
        node("powerline", "bad", "conductor x diameter"),
    ];
    let diagnostics = Diagnostics::default();
    let plans = Plans::read(&entries, &MemoryFiles::default(), &diagnostics);
    assert!(diagnostics.is_empty() && !plans.is_empty());
    let line = Catenary::new(plans, Types::own(), Supports::default(), 5, 10.0, &diagnostics);
    assert_eq!(line.spans.len(), 1);
    assert_eq!(line.wire_of(0).map(|wire| wire.0), Some(5));
    let lines = PowerLines::new(&entries, &Catalog::default(), &diagnostics);
    assert_eq!((lines.lines.len(), diagnostics.len()), (1, 1));
}

/// An overlap of four poles: no pole has both chains, and the common earthing goes on all the same (#1050).
#[test]
fn an_earthing_goes_through_an_overlap() {
    let text = overlap("")
        + "node -1 0 e earthing from a0 to b5 endearthing
           node -1 0 back earthing from b4 to a1 endearthing";
    let line = quiet(&text, 10.0);
    let ropes = line.ropes();
    let of = |number: usize| ropes.spans.iter().filter(move |span| span.earthing == number);
    // the pairs a4-a5 and b0-b1 hang over the same 60 m, so the way goes from one line of poles to the other there
    let ends: Vec<f64> = of(0).flat_map(|span| span.ends).map(|end| end.z).collect();
    assert_eq!((ends.first(), ends.last()), (Some(&0.0), Some(&540.0)));
    assert!(ends.is_sorted());
    assert!(of(1).count() >= 6);
    // a chain which is taken down overlaps with nothing
    let text = text.replacen("chain power one", "chain dismantled wires power one", 1);
    assert_eq!(quiet(&text, 10.0).ropes().spans.len(), 0);
}

/// A support without a pole breaks the earthing along a chain.
#[test]
fn an_earthing_needs_every_pole() {
    let text = whole_line(5) + "node -1 0 e earthing from s0 to s4 endearthing";
    assert_eq!(quiet(&text, 10.0).ropes().spans.len(), 4);
    let text = text.replace(
        "pole 1611-12 2.7 0 120 endsuspension",
        "attach 2.7 0 120 endsuspension",
    );
    assert_eq!(quiet(&text, 10.0).ropes().spans.len(), 0);
}
