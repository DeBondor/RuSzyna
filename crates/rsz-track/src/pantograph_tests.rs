// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_ai_wire.cpp
use rsz_core::math;
use rsz_scenery::{Entry, Item, Traction};
use rsz_text::{Diagnostics, Location};

use super::*;
use crate::approx;

/// A vehicle going along +z on a level track, the base of its pantograph 4 m over the origin.
const SLIDE: Slide = Slide {
    base: DVec3::new(0.0, 4.0, 0.0),
    front: DVec3::Z,
    up: DVec3::Y,
    left: DVec3::X,
    half_width: 0.5,
    horn: 0.3,
    height: 2.0,
};

fn wires(spans: &[[DVec3; 2]]) -> Wires {
    let entry = |contact: &[DVec3; 2]| Entry {
        at: Location::new("wires.scm", 1),
        template: None,
        group: None,
        item: Item::Traction(Box::new(Traction {
            supply: "none".into(),
            contact: *contact,
            ..Traction::default()
        })),
        from: rsz_scenery::Includes::default(),
    };
    let entries: Vec<_> = spans.iter().map(entry).collect();
    Wires::new(&entries, &Diagnostics::default())
}

fn span(from: DVec3, along: DVec3) -> Wire {
    wires(&[[from, from + along]]).wires()[0].clone()
}

/// A span of 100 m along the track.
fn along(offset: f64, height: f64, middle: f64) -> Option<Contact> {
    SLIDE.meet(&span(
        DVec3::new(offset, height, middle - 50.0),
        DVec3::new(0.0, 0.0, 100.0),
    ))
}

#[test]
fn a_span_over_the_middle_of_the_slide() {
    let contact = along(0.0, 6.0, 0.0).unwrap();
    assert!(approx(contact.vertical, 2.0, 1e-5) && approx(contact.horizontal, -0.5, 1e-5));
    assert!(contact.is_within(&(1.0..=3.0)));
}

#[test]
fn a_span_at_the_edge_of_the_slide() {
    let edge = along(0.5, 6.0, 0.0).unwrap();
    assert!(edge.horizontal.abs() < 1e-9);
    assert!(edge.is_within(&(1.0..=3.0)) && along(-0.5, 6.0, 0.0).unwrap().is_within(&(1.0..=3.0)));
    let beyond = along(0.6, 6.0, 0.0).unwrap();
    assert!(approx(beyond.horizontal, 0.1, 1e-5) && !beyond.is_within(&(1.0..=3.0)));
}

#[test]
fn a_span_at_the_heights_asked_for() {
    let contact = along(0.0, 6.0, 0.0).unwrap();
    assert!(!contact.is_within(&(3.0..=9.0)) && !contact.is_within(&(0.0..=1.5)));
    assert!(contact.is_within(&(2.0..=2.0)));
    let below = along(0.0, 3.0, 0.0).unwrap();
    assert!(approx(below.vertical, -1.0, 1e-5) && !below.is_within(&(0.0..=9.0)));
}

#[test]
fn a_span_ahead_or_behind_isnt_met() {
    assert!(along(0.0, 6.0, 60.0).is_none() && along(0.0, 6.0, -60.0).is_none());
    // a thousandth of the length past its end still is
    assert!(along(0.0, 6.0, 50.05).is_some() && along(0.0, 6.0, -50.05).is_some());
    assert!(along(0.0, 6.0, 50.2).is_none());
}

#[test]
fn a_skewed_span_is_met_where_it_crosses_the_plane() {
    let ahead = Slide {
        base: SLIDE.base + DVec3::Z * 25.0,
        ..SLIDE
    };
    let zigzag = ahead
        .meet(&span(DVec3::new(-0.3, 6.0, -50.0), DVec3::new(0.6, 0.0, 100.0)))
        .unwrap();
    assert!(approx(zigzag.horizontal, 0.15 - 0.5, 1e-5) && zigzag.is_within(&(1.0..=3.0)));
    let sloping = ahead
        .meet(&span(DVec3::new(0.0, 6.0, -50.0), DVec3::new(0.0, -1.0, 100.0)))
        .unwrap();
    assert!(approx(sloping.vertical, 1.25, 1e-5));
    // one across the track lies in the plane of the pantograph, and is out of reach a step along the track
    let across = span(DVec3::new(-5.0, 6.0, 0.0), DVec3::new(10.0, 0.0, 0.0));
    let contact = SLIDE.meet(&across).unwrap();
    assert!(contact.vertical.is_finite() && !contact.is_within(&(0.0..=9.0)));
    let step = Slide {
        base: SLIDE.base + DVec3::Z,
        ..SLIDE
    };
    assert!(step.meet(&across).is_none());
}

#[test]
fn a_vehicle_turned_round_meets_the_same() {
    let wire = span(DVec3::new(0.3, 6.0, -50.0), DVec3::new(0.0, 0.0, 100.0));
    let back = Slide {
        front: -SLIDE.front,
        left: -SLIDE.left,
        ..SLIDE
    };
    let (there, back) = (SLIDE.meet(&wire).unwrap(), back.meet(&wire).unwrap());
    assert_eq!(
        (there.vertical, there.horizontal),
        (back.vertical, back.horizontal)
    );
}

/// The random vehicles and spans of the original, far from the origin.
fn random(mut seed: u32, mut check: impl FnMut(Slide, Wire, f64)) {
    let mut next = move |low: f64, high: f64| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        low + (high - low) * f64::from(seed >> 8) / f64::from(1 << 24)
    };
    for _ in 0..2000 {
        let heading = next(0.0, std::f64::consts::TAU);
        let cant = next(-0.1, 0.1);
        let (sin, cos) = (math::sin(heading), math::cos(heading));
        let front = DVec3::new(sin, next(-0.03, 0.03), cos);
        let up = DVec3::new(math::sin(cant) * cos, math::cos(cant), -math::sin(cant) * sin);
        let position = DVec3::new(
            next(-20000.0, 20000.0),
            next(100.0, 300.0),
            next(-20000.0, 20000.0),
        );
        let towards = heading + next(-0.05, 0.05);
        let along = DVec3::new(
            60.0 * math::sin(towards),
            next(-0.5, 0.5),
            60.0 * math::cos(towards),
        );
        let aside = DVec3::new(next(-1.0, 1.0), next(5.0, 7.0), next(-1.0, 1.0));
        let from = position + aside - along * next(-0.2, 1.2);
        let slide = Slide {
            base: position + up * 4.2,
            front,
            up,
            left: up.cross(front),
            half_width: next(0.4, 0.7),
            ..SLIDE
        };
        let mut wire = span(from, along);
        wire.along = along;
        check(slide, wire, next(-1.5, 1.5));
    }
}

#[test]
fn the_wind_moves_the_contact() {
    let mut met = 0;
    random(54321, |slide, wire, shift| {
        let Some(contact) = slide.meet(&wire) else { return };
        met += 1;
        assert_eq!(slide.moved(contact, DVec3::ZERO), contact);
        assert_eq!(
            contact.offset,
            (wire.ends[0] + contact.parameter * wire.along) - slide.base
        );
        assert!((-0.001..=1.001).contains(&contact.parameter));
        let blown = slide.moved(contact, slide.left * shift);
        assert!(approx(blown.vertical, contact.vertical, 1e-9));
        let aside = contact.offset.dot(slide.left) + shift * slide.left.length_squared();
        assert!(approx(blown.horizontal, aside.abs() - slide.half_width, 1e-9));
    });
    assert!((200..1800).contains(&met), "{met}");
}

/// Spans of 60 m one after another over a track, and one crossing it on a bridge.
fn line() -> Wires {
    let over = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
    let mut spans: Vec<_> = (0..40)
        .map(|index| {
            let z = 60.0 * f64::from(index);
            let side = if index % 2 == 0 { 0.2 } else { -0.2 };
            [over(side, 5.6, z), over(-side, 5.6, z + 60.0)]
        })
        .collect();
    spans.push([over(-20.0, 12.0, 100.0), over(20.0, 12.0, 100.5)]);
    wires(&spans)
}

fn slide(x: f64, z: f64) -> Slide {
    Slide {
        base: DVec3::new(x, 4.0, z),
        height: 1.5,
        ..SLIDE
    }
}

#[test]
fn a_pantograph_goes_along_the_wire() {
    let wires = line();
    let mut held = None;
    for step in 1..2390 {
        let z = f64::from(step);
        let touch = wires.touch(&slide(0.0, z), held, true, &still);
        let (wire, height) = touch.wire.unwrap();
        assert!(!touch.broken && (height - 1.6).abs() < 1e-9, "{z}: {touch:?}");
        // the span is the one over it, but where two meet
        assert!(
            (f64::from(wire.0) * 60.0 - z + 30.0).abs() < 30.1,
            "{z}: {wire:?}"
        );
        held = Some(wire);
    }
    assert_eq!(
        wires.touch(&slide(0.0, 2500.0), held, true, &still),
        Touch::default()
    );
    // farther than thirty spans away: found by looking around
    let far = wires.touch(&slide(0.0, 2100.0), Some(WireId(2)), true, &still);
    assert_eq!(far.wire.map(|(wire, _)| wire.0), Some(34));
}

#[test]
fn the_horns_and_the_wind() {
    let wires = line();
    let find =
        |x: f64, sway: &dyn Fn(&Wire, f64) -> DVec3| wires.touch(&slide(x, 330.0), None, true, sway).wire;
    // the wire is over the middle here
    assert!(find(0.5, &still).is_some_and(|(_, height)| (height - 1.6).abs() < 1e-9));
    // a horn of 0.3 m: at the half of it, half of 15 cm more
    assert!(find(0.65, &still).is_some_and(|(_, height)| (height - 1.675).abs() < 1e-9));
    assert!(find(0.85, &still).is_none());
    let wind = |wire: &Wire, parameter: f64| wire.across() * -4.0 * parameter * (1.0 - parameter);
    assert_eq!(wires.wires()[0].across().x.round(), -1.0);
    assert!(find(0.0, &wind).is_none() && find(1.0, &wind).is_some());
}

#[test]
fn a_wire_under_the_slide_breaks_the_pantograph() {
    let wires = line();
    let high = Slide {
        height: 1.8,
        ..slide(0.0, 130.0)
    };
    let touch = wires.touch(&high, None, true, &still);
    assert!(touch.broken && touch.wire.is_none());
    // unless the player would rather not have it
    assert!(wires.touch(&high, None, false, &still).wire.is_some());
    // 5 m to the side there is only the wire over the bridge
    assert!(wires.touch(&slide(5.0, 90.0), None, true, &still).wire.is_none());
    let across = Slide {
        front: DVec3::X,
        left: -DVec3::Z,
        ..slide(5.0, 100.3125)
    };
    assert_eq!(
        wires
            .touch(&across, None, true, &still)
            .wire
            .map(|(wire, _)| wire.0),
        Some(40)
    );
}

#[test]
fn where_there_is_wire_over_a_track() {
    let mut wires = line();
    let covered =
        |wires: &Wires, z: f64| wires.is_covered(DVec3::new(0.0, 0.0, z), DVec3::Z, 0.6, 4.5..=6.5, &still);
    assert!(covered(&wires, 10.0) && covered(&wires, 2399.0) && !covered(&wires, 2401.0));
    wires.wires[0].damage = 128;
    assert!(!covered(&wires, 10.0) && covered(&wires, 70.0));
    assert!(!wires.is_covered(DVec3::ZERO, DVec3::Y, 0.6, 0.0..=9.0, &still));
}
