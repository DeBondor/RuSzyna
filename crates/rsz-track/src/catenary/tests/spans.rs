// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_network_characterisation.cpp,
// tests/unit/test_catenary_y_low_height.cpp, tests/unit/test_catenary_findings.cpp
use std::fmt::Write;

use rsz_core::glam::DVec3;
use rsz_text::MemoryFiles;

use super::compare;
use crate::catenary::cable::{SpanInput, solve_span};
use crate::catenary::crossing::{crossings, limiters};
use crate::catenary::span::{
    Clamp, Element, Piece, SpanPoints, SpanShape, StitchPlan, StitchSide, build, solve_points,
};
use crate::catenary::types::{LineType, Metal, Types, WireData};

fn number(value: f64) -> String {
    let rounded = (value * 1e4).round() / 1e4;
    format!("{}", if rounded == 0.0 { 0.0 } else { rounded })
}

fn place(at: DVec3) -> String {
    format!("({} {} {})", number(at.x), number(at.y), number(at.z))
}

const TABLES: &str = "// the wires and the spacing of the hangers
wire Djp100 0.89 12.0 100 120
wire C120 1.06 14.0 117 // without a modulus
wire L10 0.09 4.1
wire Bz35 0.31 7.5 -1 -1
wire light 0 3
wire half 0.5
# a note
length T1 50 1 2 3
spacing T1 50 5 10 10 10 10 5
spacing T1 60 5 10 10 10 10 10 5
spacing T1 40 5 10 10 5
spacing T2 0 5 5
spacing T2 5 5
";

fn least(without: &str) -> String {
    let lines = [
        "contact_wire_num: 1\n",
        "catenary_wire_num: 1\n",
        "contact_wire: Djp100\n",
        "catenary_wire: C120\n",
        "catenary_tension: 1590\n",
        "height: 1.4\n",
        "hanger_table: T1\n",
    ];
    let kept = lines
        .iter()
        .filter(|line| line.split(':').next() != Some(without));
    kept.copied().collect()
}

fn dump_type(line: &LineType) -> String {
    let wire = |wire: &WireData| {
        let values = [
            wire.mass,
            wire.diameter * 1e3,
            wire.area * 1e6,
            wire.modulus * 1e-9,
        ];
        values.map(number).join("/")
    };
    let metal = match line.metal {
        Metal::Copper => 0,
        Metal::Steel => 1,
        Metal::Bronze => 2,
    };
    let mut out = format!(
        "  {} code={} contact {}x{} tension={} spacing={} messenger {}x{} tension={} stack={} metal={metal}\n",
        line.symbol,
        line.code,
        line.contacts,
        number(line.contact.mass),
        number(line.contact_tension),
        number(line.contact_spacing),
        line.messengers,
        number(line.messenger.mass),
        number(line.messenger_tension),
        number(line.stack),
    );
    let _ = write!(
        out,
        "  height={} hanger_mass={} y tension={} mass={} junction={} drop={} offset={} lengths",
        number(line.height),
        number(line.hanger_mass),
        number(line.stitch_tension),
        number(line.stitch.mass),
        number(line.stitch_drop),
        number(line.stitch_hanger_drop),
        number(line.stitch_plan),
    );
    for (span, length) in &line.stitch_lengths {
        let _ = write!(out, " {}:{}", number(*span), number(*length));
    }
    let wires = [&line.contact, &line.messenger, &line.stitch, &line.hanger]
        .map(wire)
        .join(" ");
    let _ = write!(out, "\n  wires {wires} table={}\n", line.hangers);
    out
}

#[test]
fn types_as_the_original_reads_them() {
    let full = "{\n  traction_code: 7\n contact_wire_num: 2 // two of them\n catenary_wire_num: 2\n contact_wire: Djp100\n catenary_wire: C120\n catenary_wire_metal: steel\n catenary_tension: 3180\n contact_tension: 1900\n contact_wire_spacing: 0.04\n catenary_stack: 0.3\n hanger_mass: 0.35\n height: 1.7\n y_hanger_correction: 0.02\n y_junction_drop: 0.25\n y_plan_offset: 0.4\n hanger_wire: Bz35\n y_tension: 210\n y_wire: Bz35\n y_length: 55 14 65 18 0 12\n hanger_table: T1\n}\n";
    let letters = "contact_wire_num: one\ncatenary_wire_num: two\ncontact_wire: nowhere\ncatenary_wire:\ncatenary_tension: much\nheight: high\nhanger_table: T9\ntraction_code: x\ncontact_tension: y\ny_tension: z\ny_length: 1 2\n";
    let rest = least("contact_wire_num").replace("catenary_wire_num: 1\n", "");
    let entries = [
        ("least", least("")),
        ("full", full.to_owned()),
        (
            "bronze",
            least("") + "catenary_wire_metal: bronze\ny_tension: 0\ny_wire: nowhere\n",
        ),
        (
            "copper",
            least("") + "catenary_wire_metal: copper\nhanger_wire:\ntraction_code:\n",
        ),
        ("gold", least("") + "catenary_wire_metal: gold\n"),
        ("empty", String::new()),
        ("letters", letters.to_owned()),
        ("no_table", least("hanger_table")),
        ("counts", rest + "contact_wire_num: 3\ncatenary_wire_num: 0\n"),
        ("slack", least("catenary_tension") + "catenary_tension: 0\n"),
        (
            "y_odd",
            least("") + "y_tension: 210\ny_wire: Bz35\ny_length: 55 14 65\n",
        ),
        ("y_bare", least("") + "y_tension: 210\n"),
        (
            "y_tight",
            least("") + "y_tension: 1590\ny_wire: Bz35\ny_length: 55 14\n",
        ),
        ("hanger", least("") + "hanger_wire: nowhere\n"),
    ];
    let mut files = MemoryFiles::default();
    files.insert("<folder>/traction_tables.txt", TABLES);
    for (symbol, text) in &entries {
        files.insert(&format!("<folder>/traction_{symbol}.txt"), text);
    }
    let mut out = String::new();
    let symbols = entries
        .iter()
        .map(|(symbol, _)| *symbol)
        .chain(["missing", "missing"]);
    let mut seen = std::collections::HashSet::new();
    for (index, symbol) in symbols.enumerate() {
        let mut faults = Vec::new();
        let types = Types::read(&files, "<folder>/", [symbol], &mut faults);
        // the registry of the original keeps what it read and tells a fault once
        faults.retain(|fault| index == 0 || !fault.contains("traction_tables.txt\" (line"));
        faults.retain(|fault| seen.insert(fault.clone()));
        let found = types.find(symbol).map_or("  none\n".to_owned(), dump_type);
        let _ = write!(out, "== {symbol}\n{found}");
        for fault in faults {
            let _ = writeln!(out, "  error {fault}");
        }
    }
    let types = Types::read(&files, "<folder>/", [], &mut Vec::new());
    for length in [50.0, 50.4, 38.0, 44.0, 56.0, 72.0, 9.0] {
        let gaps: Vec<String> = types.gaps("T1", length).into_iter().map(number).collect();
        let _ = writeln!(out, "gaps {}: {}", number(length), gaps.join(" "));
    }
    compare(&out, include_str!("golden/types.txt"));
}

fn plain() -> LineType {
    LineType {
        contacts: 1,
        messenger_tension: 15_900.0,
        height: 1.4,
        ..LineType::default()
    }
}

fn with_stitch() -> LineType {
    LineType {
        contacts: 2,
        stitch_tension: 2100.0,
        stitch: WireData {
            mass: 0.31,
            ..WireData::default()
        },
        stitch_hanger_drop: 0.02,
        stitch_lengths: vec![(30.0, 12.0)],
        contact_spacing: 0.04,
        ..plain()
    }
}

fn with_two_ropes() -> LineType {
    LineType {
        contact_spacing: 0.0,
        messengers: 2,
        messenger_tension: 31_800.0,
        stitch_tension: 15_900.0,
        stitch: WireData {
            mass: 1.06,
            ..WireData::default()
        },
        stack: 0.3,
        stitch_drop: 0.25,
        contact_tension: 19_000.0,
        ..with_stitch()
    }
}

fn points(length: f64) -> SpanPoints {
    let (x, z) = (0.8 * length, 0.6 * length);
    SpanPoints {
        contact: [DVec3::new(10.0, 5.6, 20.0), DVec3::new(10.0 + x, 5.7, 20.0 + z)],
        messenger: [DVec3::new(10.1, 7.0, 19.9), DVec3::new(10.0 + x, 7.2, 20.2 + z)],
        ..SpanPoints::default()
    }
}

fn beyond(side: &StitchSide, turn: f64) -> StitchSide {
    let mut junction = 2.0 * side.axis - side.junction;
    junction.x += turn;
    junction.z -= turn;
    StitchSide {
        reach: 5.0,
        junction,
        ..*side
    }
}

fn dump_span(name: &str, line: &LineType, gaps: &[f64], points: &SpanPoints, planned: bool) -> String {
    let solved = match solve_points(line, gaps, points, [true; 2]) {
        Ok(solved) => solved,
        Err(fault) => return format!("== {name} solved=false {fault}\n"),
    };
    let mut out = format!("== {name} solved=true\n");
    let mut plans = [None; 2];
    if planned {
        for (end, turn) in [(0, 0.6), (1, -0.4)] {
            let mine = StitchSide::of(&solved, points, end).unwrap();
            plans[end] = Some(StitchPlan::new(line, &mine, &beyond(&mine, turn)));
        }
    }
    let shape = build(line, &solved, points, 0.05, plans);
    for piece in &shape.pieces {
        let kind = match piece.element {
            Element::Contact => 0,
            Element::Messenger => 1,
            Element::Stitch => 2,
            Element::Hanger => 3,
            Element::Link => 4,
        };
        let _ = writeln!(out, "  {kind} {} {}", place(piece.ends[0]), place(piece.ends[1]));
    }
    for fitting in &shape.fittings {
        let (kind, spread) = match fitting.clamp {
            Clamp::Rope | Clamp::Stitch => (0, 0.0),
            Clamp::Contact => (1, 0.0),
            Clamp::Junction => (2, 0.0),
            Clamp::Link => (3, 0.0),
            Clamp::Spacer(spread) => (4, spread),
        };
        let on = if fitting.clamp == Clamp::Stitch { " y" } else { "" };
        let (at, along) = (place(fitting.at), place(fitting.along));
        let _ = writeln!(out, "  fitting {kind} {at} {along} {}{on}", number(spread));
    }
    out
}

#[test]
fn spans_without_stitch_wires() {
    let mut spread = points(28.0);
    spread.spread = [0.1, 0.08];
    let mut free = points(25.0);
    free.spread[1] = 0.1;
    let mut low = points(40.0);
    low.messenger[0].y = 5.7;
    low.messenger[1].y = 5.75;
    let even = [5.0, 10.0, 10.0, 10.0, 5.0];
    let out = [
        dump_span("one wire", &plain(), &[5.0, 10.0, 5.0], &points(20.0), false),
        dump_span(
            "two wires of another spread at the ends",
            &with_stitch(),
            &[4.0, 10.0, 10.0, 4.0],
            &spread,
            false,
        ),
        dump_span(
            "two wires of another spread without hangers",
            &with_stitch(),
            &[],
            &free,
            false,
        ),
        dump_span(
            "the messenger wire at the contact wire",
            &plain(),
            &even,
            &low,
            false,
        ),
        dump_span("too short", &plain(), &[], &points(0.5), false),
    ];
    compare(&out.concat(), include_str!("golden/plain.txt"));
}

#[test]
fn spans_with_stitch_wires() {
    let even = [5.0, 10.0, 10.0, 10.0, 5.0];
    let long = [3.0, 12.0, 12.5, 12.5, 12.0, 3.0];
    let out = [
        dump_span("Y ropes", &with_stitch(), &even, &points(40.0), false),
        dump_span("Y ropes in plan", &with_stitch(), &long, &points(55.0), true),
    ];
    compare(&out.concat(), include_str!("golden/rope.txt"));
}

#[test]
fn spans_with_two_messengers() {
    let even = [5.0, 10.0, 10.0, 10.0, 5.0];
    let mut anchored = points(30.0);
    anchored.second[1] = Some(DVec3::new(34.0, 6.5, 38.3));
    let mut both = anchored;
    both.second[0] = Some(DVec3::new(10.2, 6.6, 19.8));
    let line = with_two_ropes();
    let name = "two messenger wires, the lower one anchored at the end";
    let out = [
        dump_span("two messenger wires", &line, &even, &points(40.0), false),
        dump_span("two messenger wires to an anchor", &line, &[], &both, false),
        dump_span(name, &line, &[], &anchored, false),
    ];
    compare(&out.concat(), include_str!("golden/tworope.txt"));
}

fn wires(lines: &[[[f64; 3]; 2]]) -> SpanShape {
    let messenger = Piece {
        element: Element::Messenger,
        ends: [DVec3::new(0.0, 5.6, -5.0), DVec3::new(0.0, 5.6, 5.0)],
    };
    let wires = lines.iter().map(|ends| Piece {
        element: Element::Contact,
        ends: ends.map(DVec3::from),
    });
    SpanShape {
        pieces: [messenger].into_iter().chain(wires).collect(),
        fittings: Vec::new(),
    }
}

#[test]
fn wires_over_a_switch() {
    let lower = wires(&[
        [[0.0, 5.6, 0.0], [20.0, 5.6, 0.0]],
        [[20.0, 5.6, 0.0], [60.0, 5.6, 0.0]],
        [[0.0, 5.6, 0.08], [60.0, 5.6, 0.08]],
        [[3.0, 5.6, 1.0], [3.0, 5.7, 1.0]],
    ]);
    let pair = wires(&[
        [[0.0, 5.61, -1.0], [18.0, 5.62, 1.0]],
        [[0.7, 5.61, -1.0], [18.7, 5.62, 1.0]],
    ]);
    let back = wires(&[
        [[10.0, 5.605, -0.5], [15.0, 5.615, 0.5]],
        [[15.0, 5.615, 0.5], [25.0, 5.59, -0.5]],
    ]);
    let joint = wires(&[[[20.0, 5.61, -1.0], [20.0, 5.61, 1.0]]]);
    let far = wires(&[
        [[10.0, 5.61, -1.0], [12.0, 5.61, 1.0]],
        [[50.0, 5.61, -1.0], [52.0, 5.61, 1.0]],
    ]);
    let none = wires(&[
        [[10.0, 5.7, -1.0], [12.0, 5.7, 1.0]],
        [[70.0, 5.61, -1.0], [72.0, 5.61, 1.0]],
        [[0.0, 5.61, 0.04], [60.0, 5.61, 0.04]],
    ]);
    let cases = [
        ("two wires over two", &lower, &pair),
        ("the two wires under", &pair, &lower),
        ("a wire over and back", &lower, &back),
        ("over the joint of two pieces", &lower, &joint),
        ("two wires far from each other", &lower, &far),
        ("too high, beside and level", &lower, &none),
    ];
    let mut out = String::new();
    for (name, mine, other) in cases {
        let mut found = Vec::new();
        crossings(mine, other, 0.03, &mut found);
        let _ = writeln!(out, "== {name}");
        for crossing in &found {
            let gap = number(crossing.gap);
            let _ = writeln!(
                out,
                "  point {} {} gap={gap}",
                place(crossing.at),
                place(crossing.along)
            );
        }
        for limiter in limiters(&found) {
            let _ = writeln!(
                out,
                "  group {} {} gap={} spread={} last={}",
                place(limiter.at),
                place(limiter.along),
                number(limiter.gap),
                limiter.last.is_some(),
                place(limiter.last.unwrap_or_default()),
            );
        }
    }
    compare(&out, include_str!("golden/crossings.txt"));
}

fn yws() -> LineType {
    LineType {
        messenger_tension: 15_760.0,
        hanger_mass: 0.35,
        stitch_tension: 2000.0,
        stitch: WireData {
            mass: 0.23,
            ..WireData::default()
        },
        stitch_lengths: vec![(42.0, 16.0), (0.0, 7.0)],
        ..LineType::default()
    }
}

#[test]
fn a_low_support_has_the_shortest_stitch_wire() {
    let line = yws();
    let lengths = [(60.0, 1.70), (60.0, 1.0), (60.0, 0.95), (30.0, 0.8)];
    let found = lengths.map(|(span, height)| line.stitch_length_at(span, height));
    assert_eq!(found, [16.0, 16.0, 7.0, 7.0]);
    let heavy = LineType {
        stitch_lengths: vec![(51.0, 22.0)],
        ..yws()
    };
    assert_eq!(heavy.stitch_length_at(40.0, 0.9), 0.0);
}

#[test]
fn a_support_can_have_a_stitch_wire_of_its_own_length() {
    let mut input = SpanInput {
        length: 60.0,
        gaps: vec![3.0, 3.0, 8.0, 8.0, 8.0, 8.0, 8.0, 8.0, 3.0, 3.0],
        heights: [1.70; 2],
        stitched: [true; 2],
        stitches: [None; 2],
    };
    let reach = |input: &SpanInput| {
        solve_span(&yws(), input, 4.0)
            .unwrap()
            .halves
            .map(|half| half.reach)
    };
    assert_eq!(reach(&input), [8.0, 8.0]);
    input.stitches[0] = Some(7.0);
    assert_eq!(reach(&input), [3.5, 8.0]);
    let hung = solve_span(&yws(), &input, 4.0).unwrap().hangers;
    let on = |first: bool| {
        hung.iter()
            .filter(|hanger| hanger.on_stitch && (hanger.x < 30.0) == first)
            .count()
    };
    assert_eq!((on(true), on(false)), (1, 2));
    input.stitches[0] = Some(0.0);
    let none = solve_span(&yws(), &input, 4.0).unwrap();
    assert!(none.stitch[0].is_empty() && none.halves[1].reach == 8.0);
}

#[test]
fn droppers_chosen_for_another_length_are_fitted() {
    let gaps = [5.0, 10.0, 10.0, 10.0, 10.0, 5.0];
    let held = SpanPoints {
        contact: [DVec3::ZERO, DVec3::X * 52.0],
        messenger: [DVec3::Y * 1.4, DVec3::new(52.0, 1.4, 0.0)],
        ..SpanPoints::default()
    };
    let solved = solve_points(&plain(), &gaps, &held, [false; 2]).unwrap();
    let places: Vec<f64> = solved.hangers.iter().map(|hanger| hanger.x).collect();
    assert_eq!(places.len(), 5);
    assert!((places[0] - 5.2).abs() < 1e-9 && (places[4] - 46.8).abs() < 1e-9);
}

/// Every type RuSzyna knows by itself can be hung in every usual span, with its messenger over the contact wire.
#[test]
fn own_types_hang() {
    let types = Types::own();
    let symbols = [
        "C95-C",
        "C95-2C",
        "C120-2C",
        "YC120-2C",
        "YwsC120-2C",
        "YC150-2C150",
        "2C120-2C",
        "KB70-C",
        "SKB70-C",
    ];
    for symbol in symbols {
        let line = types.find(symbol).unwrap_or_else(|| panic!("{symbol}"));
        for length in [24.0, 47.3, 60.0, 72.0] {
            let held = SpanPoints {
                contact: [DVec3::ZERO, DVec3::X * length],
                messenger: [DVec3::Y * line.height, DVec3::new(length, line.height, 0.0)],
                ..SpanPoints::default()
            };
            let gaps = types.gaps(&line.hangers, length);
            let solved = solve_points(line, &gaps, &held, [true; 2]).unwrap();
            let lowest = solved.messenger.iter().map(|point| point.y).fold(9.0, f64::min);
            assert!(lowest > 0.15, "{symbol} {length} {lowest}");
            assert_eq!(solved.hangers.len() + 1, gaps.len());
            assert_eq!(
                solved.halves[0].reach > 0.0,
                line.stitch_tension > 0.0,
                "{symbol} {length}"
            );
        }
    }
}
