// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_traction_tail.cpp
//! The overhead line.

use rsz_core::glam::DVec3;
use rsz_scenery::{Item, Options, PowerSource, PowerSourceKind, Traction, WireMaterial};

use crate::{entries, faulty, item, read_files, says};

const SPAN: &str =
    "node -1 0 Span traction Supply 3000 1500 0.01 cu 12 0 0 5 0 60 5 0 0 6.5 0 60 6.5 0 0.8 10 2 0.1 vis";

fn span(tail: &str) -> Traction {
    match item(&format!("{SPAN} {tail} endtraction")) {
        Item::Traction(span) => *span,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_span() {
    let span = span("");
    assert_eq!(
        (span.node.name.as_deref(), &*span.supply),
        (Some("span"), "supply")
    );
    assert_eq!((span.nominal_voltage, span.max_current), (3000.0, 1500.0));
    // 0.01 ohm/km stands for a more sensible 0.075
    assert!((span.resistivity - 0.075e-3).abs() < 1e-9);
    assert_eq!(
        (span.material, span.wire_thickness, span.damage),
        (WireMaterial::Copper, 12.0, 0)
    );
    assert_eq!(
        span.contact,
        [DVec3::new(0.0, 5.0, 0.0), DVec3::new(60.0, 5.0, 0.0)]
    );
    assert_eq!(
        span.messenger,
        [DVec3::new(0.0, 6.5, 0.0), DVec3::new(60.0, 6.5, 0.0)]
    );
    assert!((span.sag - 0.7).abs() < 1e-12);
    assert_eq!(
        (span.sections, span.wires, span.wire_offset, span.visible),
        (6, 2, 0.1, true)
    );
    assert_eq!((span.parallel, span.line_type, span.pull), (None, None, None));
}

#[test]
fn the_tail_of_a_span() {
    let moved = format!(
        "origin 10 0 -20 {SPAN} parallel Other_Span type YwsC120-2C tension 1000 900 rope2 start 1 2 3 rope2 end 4.5 5 6 \
         spread start 0.04 pull 0.1 0.9 gap contact 10 12 gap messenger 11 13 noy start noy end endtraction endorigin"
    );
    let Item::Traction(span) = item(&moved) else {
        panic!()
    };
    assert_eq!(span.parallel.as_deref(), Some("other_span"));
    assert_eq!(span.line_type.as_deref(), Some("YwsC120-2C"));
    assert_eq!(span.tension, [1000.0, 900.0]);
    // the points get the origin of the scenery, as the points of the span do
    assert_eq!(span.ends[0].second_messenger, Some(DVec3::new(11.0, 2.0, -17.0)));
    assert_eq!(span.ends[1].second_messenger, Some(DVec3::new(14.5, 5.0, -14.0)));
    assert_eq!((span.ends[0].spread, span.ends[1].spread), (0.04, 0.0));
    assert!(span.ends[0].no_stitch && span.ends[1].no_stitch);
    assert_eq!(span.pull, Some([0.1, 0.9]));
    assert_eq!(
        (span.contact_gap, span.messenger_gap),
        (Some([10.0, 12.0]), Some([11.0, 13.0]))
    );
    assert_eq!(span.contact[0], DVec3::new(10.0, 5.0, -20.0));
}

#[test]
fn a_tail_written_by_hand() {
    // the tension of the messenger alone keeps the 0 of the contact wires
    assert_eq!(span("tension 1200 0").tension, [1200.0, 0.0]);
    // "noy" with nothing after it but the end of the node: the next node is still read
    let two = entries(&format!("{SPAN} noy endtraction {SPAN} noy type X endtraction"));
    assert_eq!(two.len(), 2);
    let Item::Traction(second) = &two[1].item else {
        panic!()
    };
    assert_eq!(second.line_type.as_deref(), Some("X"));
    assert!(!second.ends[0].no_stitch && !second.ends[1].no_stitch);
    let (_, faults) = faulty(&format!("{SPAN} parallel x"));
    assert!(says(&faults, "before the \"endtraction\""), "{faults:?}");
}

#[test]
fn power_sources() {
    let source = |end: &str| match item(&format!(
        "node -1 0 P tractionpowersource 1 2 3 3300 0 0.05 4000 0.5 3 10 {end} end"
    )) {
        Item::PowerSource(source) => source,
        other => panic!("{other:?}"),
    };
    let supply = source("");
    let expected = PowerSource {
        node: supply.node.clone(),
        position: DVec3::new(1.0, 2.0, 3.0),
        nominal_voltage: 3300.0,
        frequency: 0.0,
        // too little of it can't be
        internal_resistance: 0.2,
        max_current: 4000.0,
        fast_breaker_time: 0.5,
        fast_breaker_repeats: 3,
        slow_breaker_time: 10.0,
        kind: PowerSourceKind::Supply,
    };
    assert_eq!(supply, expected);
    assert_eq!(source("recuperation").kind, PowerSourceKind::Recuperation);
    assert_eq!(source("section").kind, PowerSourceKind::Section);
}

#[test]
fn the_overhead_line_can_be_left_out() {
    let text = format!(
        "{SPAN} endtraction node -1 0 P tractionpowersource 1 2 3 3300 0 0.05 4000 0.5 3 10 end include tr/wire.inc end \
         catenary line.txt endcatenary node -1 0 c memcell 0 0 0 x 0 0 none endmemcell"
    );
    let options = Options {
        overhead_line: false,
        ..Options::default()
    };
    let wire = format!("{SPAN} endtraction");
    let files = [("test.scn", text.as_str()), ("tr/wire.inc", wire.as_str())];
    let (scenery, faults) = read_files(&files, &options);
    let kinds: Vec<_> = scenery.entries.iter().map(|entry| entry.item.kind()).collect();
    assert_eq!((kinds, faults), (vec!["memcell", "firstinit"], vec![]));
    let (scenery, _) = read_files(&files, &Options::default());
    assert_eq!(
        scenery
            .items(|item| matches!(item, Item::Traction(_)).then_some(()))
            .count(),
        2
    );
}
