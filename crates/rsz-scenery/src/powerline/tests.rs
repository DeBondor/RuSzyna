// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_powerline_line.cpp, tests/unit/test_powerline_poleentry.cpp, tests/unit/test_powerline_span.cpp

use rsz_core::glam::Vec3;
use rsz_text::{Diagnostics, MemoryFiles};

use super::*;
use crate::{Options, Scenery};

const LINE: &str = "node 1000 0 Wire powerline conductor AsXSn4x70 diameter 31.2 mass 941 cores 4 section 70 modulus 59000 \
    expansion 2.3e-05 stress 15.4 temperature -5 colour 30 30 300 point 10 8.5 -4.25 pole s1 point 50 8.75 -4.25 pole S2 \
    anchor point 88.5 8.2 2 endpowerline ";
const POLE: &str = "node 1000 0 S1 powerpole 12.5 7.25 -40 90 family spun code E12/10 depth 2 fitting clamp ABC-bracket \
    lamp W1-150/5 SGS102-150 90 lamp W1-150/5 SET-0-15 180 tilt 10 roll -3 turn 4 material elektryczne/slup_beton lean 0.75 -0.25 \
    lights 3.5 endpowerpole ";
const WIRE: &str =
    "conductor x diameter 1 mass 1 cores 1 section 1 modulus 1 expansion 1 stress 1 temperature 0 ";

fn items(text: &str) -> Vec<Item> {
    let mut files = MemoryFiles::default();
    files.insert("scenery/t.scn", text);
    let scenery = Scenery::read(&files, "t.scn", &Options::default(), &Diagnostics::default()).unwrap();
    scenery.entries.into_iter().map(|entry| entry.item).collect()
}

fn line(text: &str) -> PowerLine {
    PowerLine::of(&items(text)[0]).unwrap().unwrap()
}

#[test]
fn a_line_is_read_in_the_units_of_the_simulator() {
    let items = items(&format!(
        "origin 1000 0 -2000 rotate 0 90 0 {LINE} endorigin {POLE}"
    ));
    let line = PowerLine::of(&items[0]).unwrap().unwrap();
    let wire = &line.conductor;
    assert_eq!((wire.code.as_str(), wire.cores, wire.load), ("AsXSn4x70", 4, 1.0));
    for (value, expected) in [
        (wire.diameter, 0.0312),
        (wire.mass, 0.941),
        (wire.section, 70e-6),
        (wire.modulus, 59e9),
        (wire.stress, 15.4e6),
        (wire.temperature, -5.0),
    ] {
        assert!((value / expected - 1.0).abs() < 1e-12, "{value}");
    }
    assert_eq!(
        (line.colour, line.node.name.as_deref()),
        ([30, 30, 255], Some("wire"))
    );
    let [first, second, third] = line.points.as_slice() else {
        panic!()
    };
    // moved, but not turned
    assert_eq!(first.position, DVec3::new(1010.0, 8.5, -2004.25));
    assert_eq!((first.pole.as_deref(), first.anchor), (Some("s1"), false));
    assert_eq!((second.pole.as_deref(), second.anchor), (Some("S2"), true));
    assert_eq!((third.pole.as_deref(), third.anchor), (None, false));
    assert!(PowerLine::of(&items[1]).is_none() && PowerPole::of(&items[0]).is_none());
}

#[test]
fn a_pole_is_read() {
    let items = items(&format!("origin -500 0 300 {POLE} endorigin"));
    let pole = PowerPole::of(&items[0]).unwrap().unwrap();
    assert_eq!(pole.position, DVec3::new(-487.5, 7.25, 260.0));
    assert_eq!((pole.yaw, pole.lean), (90.0, DVec2::new(0.75, -0.25)));
    assert_eq!(
        (pole.family, pole.code.as_str(), pole.depth),
        (PoleFamily::Spun, "E12/10", Some(2.0))
    );
    assert_eq!(pole.fitting, Some(Fitting::Clamp("ABC-bracket".into())));
    assert_eq!(
        (pole.material.as_deref(), pole.lights),
        (Some("elektryczne/slup_beton"), 3.5)
    );
    assert_eq!((pole.lamps[0].heading, pole.lamps[0].tilt), (90.0, None));
    let lamp = &pole.lamps[1];
    assert_eq!((lamp.tilt, lamp.roll, lamp.turn), (Some(10.0), -3.0, 4.0));
}

#[test]
fn broken_ones_say_why() {
    let line = |text: &str| {
        let items = items(&format!("node -1 0 a powerline {text} endpowerline"));
        PowerLine::of(&items[0]).unwrap().unwrap_err().to_string()
    };
    for (text, reason) in [
        (format!("{WIRE} point 0 0 0"), "two points"),
        (
            "conductor x diameter 1 mass 1 cores 1 point 0 0 0 point 1 0 0".into(),
            "incomplete",
        ),
        (
            WIRE.replace("cores 1", "cores 2.5") + "point 0 0 0 point 1 0 0",
            "whole number",
        ),
        (WIRE.replace("mass 1", "mass q"), "isn't a number"),
        (
            "point 0 0 0 point 10 0 0".into(),
            "conductor of the power line is missing",
        ),
        (format!("{WIRE} tower 3"), "\"tower\""),
        (format!("{WIRE} point 0 x 0"), "isn't a number"),
        (format!("{WIRE} point 1 2"), "the place of a point"),
        (
            format!("{WIRE} point 0 0 0 point 1 0 0 pole"),
            "the pole of a point",
        ),
        (format!("{WIRE} point 0 0 0 point 1 0 0 colour 1 2"), "a colour"),
        ("conductor".into(), "the code of the conductor"),
    ] {
        assert!(line(&text).contains(reason), "{text}: {}", line(&text));
    }
    let pole = |text: &str| {
        let items = items(&format!("node -1 0 a powerpole {text} endpowerpole"));
        PowerPole::of(&items[0]).unwrap().unwrap_err().to_string()
    };
    for (text, reason) in [
        ("1 2 x 0 family spun code c", "the place of the pole"),
        ("1 2 3", "the turn"),
        ("1 2 3 0 family wooden code c", "steel"),
        ("1 2 3 0 family spun code c fitting hook h", "fitting"),
        ("1 2 3 0 family spun code c lamp a l north", "heading"),
        ("1 2 3 0 family spun code c lamp a l 0 tilt x", "tilt"),
        ("1 2 3 0 family spun code c lean 1", "lean"),
        ("1 2 3 0 family spun code c tower 3", "\"tower\""),
        ("1 2 3 0 model m family spun", "the code of the pole is missing"),
    ] {
        assert!(pole(text).contains(reason), "{text}: {}", pole(text));
    }
}

#[test]
fn a_conductor_keeps_the_equation_of_state() {
    let wire = line(LINE).conductor;
    let state = |length: f64, stress: f64, temperature: f64, load: f64| {
        let weight = wire.mass * 9.80665 * load / (wire.section * 4.0) * length;
        stress - wire.modulus * weight * weight / (24.0 * stress * stress)
            + wire.expansion * wire.modulus * temperature
    };
    // in a very short span the weight doesn't matter
    let short = wire.stress_at(0.5, wire.temperature, wire.load);
    assert!((short / wire.stress - 1.0).abs() < 1e-4);
    for length in [20.0, 40.0, 60.0, 90.0] {
        let reference = state(length, wire.stress, wire.temperature, 1.0);
        for temperature in [-25.0, -5.0, 10.0, 40.0] {
            let stress = wire.stress_at(length, temperature, 1.0);
            assert!((state(length, stress, temperature, 1.0) / reference - 1.0).abs() < 1e-6);
        }
    }
    let sag = |temperature| {
        let parameter = wire.parameter(wire.stress_at(40.0, temperature, 1.0));
        -span_curve(40.0, 0.0, parameter, 3)[1].y
    };
    assert!(sag(10.0) > 0.2 && sag(40.0) > sag(10.0) && sag(40.0) < 1.5);
}

#[test]
fn a_catenary_goes_from_support_to_support() {
    for (length, rise, parameter) in [(50.0, 0.0, 500.0), (80.0, 12.0, 300.0), (30.0, -40.0, 100.0)] {
        let curve = span_curve(length, rise, parameter, 33);
        assert_eq!(curve.len(), 33);
        assert_eq!((curve[0], curve[32]), (DVec2::ZERO, DVec2::new(length, rise)));
        assert!(curve[31].distance(curve[32]) < (length + f64::abs(rise)) / 16.0);
        assert!(curve[16].y < rise / 2.0);
    }
    // a small sag is that of a parabola
    let sag = -span_curve(40.0, 0.0, 1000.0, 3)[1].y;
    assert!((sag / (40.0 * 40.0 / 8000.0) - 1.0).abs() < 1e-3);
    for broken in [
        (0.0, 0.0, 1.0),
        (10.0, 0.0, 0.0),
        (10.0, 0.0, -5.0),
        (f64::NAN, 0.0, 1.0),
        (10.0, f64::INFINITY, 1.0),
        (1e6, 0.0, 1.0),
    ] {
        assert!(
            span_curve(broken.0, broken.1, broken.2, 9).is_empty(),
            "{broken:?}"
        );
    }
}

#[test]
fn a_tension_section_has_one_stress() {
    let mut line = line(LINE);
    let mut stresses = |points: &[(f64, bool)]| {
        line.points = points
            .iter()
            .map(|(x, anchor)| LinePoint {
                position: DVec3::new(*x, 8.0, 0.0),
                anchor: *anchor,
                pole: None,
            })
            .collect();
        line.stresses(15.0)
    };
    let whole = stresses(&[(0.0, false), (30.0, false), (70.0, false), (120.0, false)]);
    assert_eq!((whole.len(), whole[0]), (3, whole[2]));
    let parted = stresses(&[(0.0, true), (30.0, true), (70.0, false), (120.0, false)]);
    assert!(parted[0] != parted[1] && parted[1] == parted[2]);
    let alone = stresses(&[(0.0, false), (30.0, false)]);
    assert_eq!(parted[0], alone[0]);
    // two points on one pole don't hang, and don't count
    let doubled = stresses(&[(0.0, false), (30.0, true), (30.0, true), (70.0, false)]);
    assert_eq!((doubled[0], doubled[1]), (alone[0], 0.0));
    assert!(stresses(&[(0.0, false)]).is_empty());
}

#[test]
fn a_tube_is_as_thick_as_the_conductor_and_faces_out() {
    let mut line = line(LINE);
    line.points[0].position = DVec3::new(0.0, 8.0, 0.0);
    line.points[1].position = DVec3::new(30.0, 9.0, 40.0);
    let stress = line.stresses(15.0)[0];
    let points = line.span(0, stress, 21);
    assert_eq!((points[0], points.len()), (line.points[0].position, 21));
    assert!(points[20].distance(line.points[1].position) < 1e-9);
    let diameter = line.conductor.diameter;
    let made = tube(&points, diameter, 6);
    assert_eq!(made.vertices.len(), 20 * 6 * 6);
    let position = |vertex: &crate::Vertex| Vec3::from(vertex.position);
    let radius = position(&made.vertices[0]).length();
    assert!((f64::from(radius) / (diameter / 2.0) - 1.0).abs() < 1e-4);
    for triangle in made.vertices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.each_ref().map(position);
        let normal: Vec3 = triangle.iter().map(|vertex| Vec3::from(vertex.normal)).sum();
        assert!((b - a).cross(c - a).dot(normal) > 0.0);
    }
    assert!(line.span(0, 0.0, 21).is_empty() && line.span(0, -stress, 21).is_empty());
    assert!(line.span(9, stress, 21).is_empty());
    assert_eq!(tube(&[], diameter, 6), Tube::default());
}
