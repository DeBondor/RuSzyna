// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_suspension_characterisation.cpp,
// tests/unit/test_catenary_disconnector_entry.cpp, tests/unit/test_catenary_isolated_hidden.cpp,
// tests/unit/test_catenary_insulator_name.cpp
use std::fmt::Write;

use proptest::prelude::*;
use rsz_core::glam::DVec3;

use super::compare;
use crate::catenary::entry::{Isolation, Plan, Switch};

fn read(text: &str) -> (Plan, Vec<String>) {
    named(text, "test")
}

fn named(text: &str, name: &str) -> (Plan, Vec<String>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut faults = Vec::new();
    (Plan::read(&words, name, true, &mut faults), faults)
}

fn point(at: DVec3) -> String {
    format!("({} {} {})", at.x, at.y, at.z)
}

fn maybe(at: Option<DVec3>) -> String {
    format!("{}{}", at.is_some(), point(at.unwrap_or_default()))
}

fn list(names: &[String]) -> String {
    format!("[{}]", names.join(" "))
}

fn pairs(pairs: &[(String, String)]) -> String {
    let pairs: Vec<String> = pairs.iter().map(|(a, b)| format!("{a}>{b}")).collect();
    format!("[{}]", pairs.join(" "))
}

/// The text the test of the original makes of what it read.
fn dump(plan: &Plan, faults: &[String]) -> String {
    let mut out = format!("skin='{}'\n", plan.skin);
    let head = |head: &super::super::entry::Head| {
        format!("'{}' range={}/{}", head.name, head.range_max, head.range_min)
    };
    for entry in &plan.suspensions {
        let pole = entry.pole.clone();
        let _ = writeln!(
            out,
            "suspension {} support='{}' scheme={}/{} messenger={} contact={} insulators='{}' overrides={} skin='{}'\n  \
             at={} attach={} rope={} pole={}'{}'{} umbrella='{}' shared={} spread={}",
            head(&entry.head),
            entry.support,
            entry.card,
            entry.execution,
            list(&entry.holds[0]),
            list(&entry.holds[1]),
            entry.insulators,
            pairs(&entry.overrides),
            entry.skin,
            maybe(entry.at),
            maybe(entry.attach),
            maybe(entry.rope),
            pole.is_some(),
            pole.as_ref().map_or("", |pole| &pole.kind),
            point(pole.as_ref().map_or(DVec3::ZERO, |pole| pole.at)),
            entry.umbrella,
            entry.shared_pole,
            maybe(entry.spread),
        );
    }
    for line in &plan.chains {
        let [a, b, c, d] = line.hangers;
        let _ = writeln!(
            out,
            "chain {} power='{}' voltage={} current={} resistivity={} material='{}' thickness={} state={} type='{}' hangers=({a} {b} {c} {d})\n  \
             parallel='{}' anchors='{}'/'{}' contact anchors='{}'/'{}' middle='{}' device='{}' heights=({} {}) messenger_from={} suspensions={}",
            head(&line.head),
            line.power,
            line.voltage,
            line.current,
            line.resistivity,
            line.material,
            line.thickness,
            line.state,
            line.kind,
            line.parallel,
            line.anchors[0],
            line.anchors[1],
            line.contact_anchors[0],
            line.contact_anchors[1],
            line.middle,
            line.middle_device,
            line.middle_heights[0],
            line.middle_heights[1],
            pairs(&line.messenger_from),
            list(&line.suspensions),
        );
    }
    for line in &plan.gantries {
        let _ = writeln!(
            out,
            "gantry {} beam='{}' high={} side={} skin='{}' masts='{}'{} '{}'{}",
            head(&line.head),
            line.beam,
            line.high,
            line.side,
            line.skin,
            line.masts[0],
            point(line.points[0]),
            line.masts[1],
            point(line.points[1]),
        );
    }
    for line in &plan.anchors {
        let _ = writeln!(
            out,
            "anchor {} device='{}' network='{}' pole='{}'{} on='{}' toward={} distance={} color='{}' top_color='{}'\n  \
             elongation={} missing={} ground={} height={} rope_height={} insulators='{}' skin='{}'",
            head(&line.head),
            line.device,
            line.kind,
            line.pole.kind,
            point(line.pole.at),
            line.on,
            point(line.toward),
            line.distance,
            line.colours[0],
            line.colours[1],
            line.elongation,
            line.missing,
            line.ground,
            line.height,
            line.rope_height,
            line.insulators,
            line.skin,
        );
    }
    for fault in faults {
        let _ = writeln!(out, "error: {fault}");
    }
    out
}

fn golden(text: &str, name: &str) {
    let (input, expected) = text.split_once("EXPECTED\n").unwrap();
    let (plan, faults) = named(input.strip_prefix("INPUT").unwrap(), name);
    // of a value an anchor lacks the original says as well that it isn't a number
    let mut lines: Vec<&str> = expected.lines().collect();
    lines.dedup_by(|next, before| before.replace("a value", "a number") == *next && before != next);
    compare(&dump(&plan, &faults), &lines.join("\n"));
}

#[test]
fn suspensions_as_the_original_reads_them() {
    golden(include_str!("golden/suspensions.txt"), "suspensions.inc");
}

#[test]
fn chains_as_the_original_reads_them() {
    golden(include_str!("golden/chains.txt"), "chains.inc");
}

#[test]
fn portals_as_the_original_reads_them() {
    golden(include_str!("golden/gantries.txt"), "gantries.inc");
}

#[test]
fn anchors_as_the_original_reads_them() {
    golden(include_str!("golden/anchors.txt"), "anchors.inc");
}

#[test]
fn what_is_electric() {
    let text = "node 300 0 d1 disconnector number 19 state open card 0611 on s1 height 7.5 other_side from c1 s1 to c2 s2 from_at 2.5 to_at -3 enddisconnector
        node 300 0 d2 disconnector state earthed from c1 s1 to cable - enddisconnector
        node 300 0 d3 disconnector from c1 s1 to c2 s2 from_at 300 enddisconnector
        node 300 0 none disconnector from c1 s1 enddisconnector
        node 2000 0 sub1 substation at 1 2 3 voltage 3600 internal 0.15 recuperation outlet o1 disconnector d1 trip 2800 reclose 2 lockout 30 repeat 2 partner sub2.o1 outlet o2 endsubstation
        node 2000 0 cab1 substation cabin at 4 5 6 outlet o3 endsubstation
        node 2000 0 sub3 substation at 1 2 voltage x internal 0 outlet o4 trip x bogus endsubstation";
    let (plan, faults) = read(text);
    let [first, second] = &plan.disconnectors[..] else {
        panic!("{faults:?}");
    };
    assert_eq!(
        (first.state, first.leads, first.other_side),
        (Switch::Open, [2.5, -3.0], true)
    );
    assert_eq!(
        (second.state, second.is_feeder(), second.leads),
        (Switch::Earthed, true, [1.5, 1.5])
    );
    let [station, cabin] = &plan.substations[..] else {
        panic!("{faults:?}");
    };
    assert_eq!(
        (station.at, station.voltage, station.internal),
        (DVec3::new(1.0, 2.0, 3.0), 3600.0, 0.15)
    );
    let [o1, o2] = &station.outlets[..] else { panic!() };
    assert_eq!((&*o1.disconnector, &*o1.partner, o1.repeat), ("d1", "sub2.o1", 2));
    assert_eq!(
        (station.trip(o1), station.trip(o2), cabin.trip(&cabin.outlets[0])),
        (2800.0, 3000.0, 2400.0)
    );
    let told = |of: &str| faults.iter().filter(|fault| fault.contains(of)).count();
    assert_eq!((told("\"d3\""), told("\"sub3\"")), (1, 6));
    assert!(told("needs a name") == 1, "{faults:#?}");
}

#[test]
fn ends_and_insulators_of_a_chain() {
    let text = "node 100 0 s1 suspension support a messenger m endsuspension
        node 100 0 s2 suspension support a messenger m endsuspension
        node -1 0 c chain power z isolated start at 9.5 hidden isolated end insulator s1 resin - at 9.4 name izo1
        insulator s2 ceramic other connection s1 0652 feed at 3 connection s1 0642 d shared start on shared s1 off dismantled wires
        suspensions s1 s2 endchain";
    let (plan, faults) = read(text);
    assert_eq!(faults, [""; 0]);
    let chain = &plan.chains[0];
    let hidden = Isolation {
        at: Some(9.5),
        hidden: true,
    };
    assert_eq!(chain.isolated, [Some(hidden), Some(Isolation::default())]);
    let [first, second] = &chain.insulators[..] else {
        panic!()
    };
    assert_eq!(
        (first.at, &*first.name, &*first.power, first.ceramic),
        (Some(9.4), "izo1", "", false)
    );
    assert_eq!((second.at, &*second.power, second.ceramic), (None, "other", true));
    let [feeder, direct] = &chain.connections[..] else {
        panic!()
    };
    assert_eq!(
        (feeder.feeder, feeder.at, direct.feeder, direct.at),
        (true, Some(3.0), false, None)
    );
    assert_eq!(
        chain.shared,
        [("start".to_owned(), true), ("s1".to_owned(), false)]
    );
}

#[test]
fn ropes_along_the_poles() {
    let text = "node 500 0 e1 earthing line l2 wires worn from p1 to p9 start anchor end none holder p3 arm long away nojumper raise 0.25 shift -0.125 holder p4 bare endearthing
        node 500 0 e2 earthing poles p1 p2 p3 holder p2 limiter near holder p7 arm endearthing
        node 500 0 e3 earthing start bogus wires shiny endearthing
        node 500 0 e4 earthing from p1 endearthing
        node 500 0 e6 earthing from p1 to p2 poles p3 endearthing";
    let (plan, faults) = read(text);
    let [first, second] = &plan.earthings[..] else {
        panic!("{faults:?}")
    };
    assert_eq!(
        (first.wires, &*first.kinds[0], &*first.kinds[1]),
        (Some(1), "anchor", "")
    );
    let holder = first.holder("p3");
    assert_eq!(
        (holder.arm, holder.away, holder.raise, holder.shift),
        (Some(true), true, 0.25, -0.125)
    );
    assert!(first.holder("p4").bare && !first.holder("p5").bare);
    assert_eq!(second.poles.len(), 3);
    // the holder of a pole which isn't there is told, the rope is kept
    assert!(faults.iter().any(|fault| fault.contains("p7")));
}

#[test]
fn an_origin_moves_every_point() {
    let text = "node 100 0 a suspension scheme 1110 1 at 1 2 3 rope 1 4 3 pole p 5 0 3 endsuspension
        node 100 0 k anchor pole p 1 0 0 toward 9 0 0 endanchor
        node 100 0 g gantry beam b mast m 1 0 0 mast m 2 0 0 endgantry
        node 100 0 s substation at 7 7 7 endsubstation";
    let (mut plan, _) = read(text);
    plan.shift(DVec3::new(100.0, 0.0, 0.0));
    let entry = &plan.suspensions[0];
    assert_eq!((entry.at.unwrap().x, entry.rope.unwrap().x), (101.0, 101.0));
    assert_eq!((entry.pole.as_ref().unwrap().at.x, entry.attach), (105.0, None));
    assert_eq!(
        (plan.anchors[0].pole.at.x, plan.anchors[0].toward.x),
        (101.0, 109.0)
    );
    assert_eq!(
        (plan.gantries[0].points[1].x, plan.substations[0].at.x),
        (102.0, 107.0)
    );
}

proptest! {
    #[test]
    fn garbage_is_told_and_nothing_breaks(words in prop::collection::vec(prop_oneof![
        3 => prop::sample::select(vec![
            "node", "suspension", "chain", "gantry", "anchor", "earthing", "disconnector", "substation", "endchain", "endanchor",
            "endsuspension", "endgantry", "endearthing", "enddisconnector", "endsubstation", "at", "pole", "mast", "tip", "guy",
            "outlet", "trip", "holder", "raise", "middle_ground", "sign", "we4a", "back", "poles", "insulator", "isolated",
            "connection", "hangers", "from", "to", "state", "skin", "suspensions", "scheme", "foundation",
        ]).prop_map(str::to_owned),
        2 => (-1e9..1e9_f64).prop_map(|value| value.to_string()),
        1 => prop::sample::select(vec!["1", "2", "22", "nan", "inf", "1e999", "-0", "60"]).prop_map(str::to_owned),
        1 => "\\PC{0,6}",
    ], 0..200)) {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let mut faults = Vec::new();
        let mut plan = Plan::read(&words, "garbage", false, &mut faults);
        plan.check_chains("garbage", &mut faults);
        prop_assert!(plan.chains.len() <= words.len());
    }
}

/// What the entries of NEW have since #1050 (test_catenary_pole_number.cpp) is read without a fault.
#[test]
fn the_keys_of_the_newer_entries() {
    let (plan, faults) = read(
        "node 500 0 s1 suspension scheme 1130 3 at 1 2 3 pole 1611 1 2 3 number 328 6 foundation_lift -0.5 sign2 we4a 2 above endsuspension
         node 500 0 s2 suspension scheme 1130 3 at 1 2 3 pole 1611 4 5 6 number 12 3 manual lean 1 sign we4b sign2 we4a above dismantled bare endsuspension
         node 800 5 g1 gantry beam 3017 level low side 1 reversed mast 1611 1 2 3 mast 1612 4 5 6 number 5 22 manual endgantry
         node 800 5 g2 gantry beam 3017 number 7 1 mast 1611 1 2 3 mast 1612 4 5 6 endgantry
         node 1000 0 an1 anchor device 0461 pole 1611 1 2 3 toward 4 5 6 number 75 12 file net/other.inc shift -1.6 foundation_lift 1 safety up safety down endanchor
         node -1 0 c chain suspensions s1 s2 power p dismantled bare endchain",
    );
    assert_eq!(faults, [""; 0]);
    assert_eq!(
        (plan.suspensions.len(), plan.gantries.len(), plan.anchors.len()),
        (2, 2, 1)
    );
    assert_eq!(plan.suspensions[1].lean, 1.0);
    assert_eq!(plan.gantries[1].masts[1], "1612");
    // a list of a chain without its power yet ends at a property; with it, whatever follows is a name
    assert_eq!(plan.chains[0].suspensions, ["s1", "s2"]);
}

#[test]
fn faults_of_the_newer_keys() {
    let plate = "\"number\" needs the km of the line (0-9999) and the number of the support on it (1-999), then optionally \"manual\"";
    let foundation = "\"foundation_lift\" needs one number of metres, up to 3: the cast foundation raised (+) or lowered (-) against the pole";
    let sign = "\"sign2\" needs an indicator (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), then optionally the texture variant and \"above\"";
    for (key, fault) in [
        ("number 328", plate),
        ("number 328 0", plate),
        ("number 328 1000", plate),
        ("number x 6", plate),
        ("number +3 6", plate),
        ("number 328 6 auto", plate),
        ("number 10000 6", plate),
        ("foundation_lift 3.5", foundation),
        ("sign2 we7", sign),
        ("sign2 we1 back", sign),
        ("sign2 we1 above above", sign),
    ] {
        let text =
            format!("node 500 0 s1 suspension scheme 1130 3 at 1 2 3 pole 1611 1 2 3 {key} endsuspension");
        let (plan, faults) = read(&text);
        let expected = format!("Bad catenary file \"test\", suspension \"s1\": {fault}");
        assert_eq!(
            (plan.suspensions.len(), &faults[..]),
            (0, &[expected][..]),
            "{key}"
        );
    }
    for (key, fault) in [
        ("number 328 0", plate),
        (
            "foundation_lift -4",
            "\"foundation_lift\" goes up to 3 m either way",
        ),
        (
            "safety left",
            "\"safety\" takes up or down: the way the arms 4600 of the device go",
        ),
    ] {
        let text = format!("node 1000 0 a anchor pole 1611 1 2 3 toward 4 5 6 {key} endanchor");
        let (plan, faults) = read(&text);
        let expected = format!("Bad catenary file \"test\", suspension \"a\": {fault}");
        assert_eq!((plan.anchors.len(), &faults[..]), (0, &[expected][..]), "{key}");
    }
}
