// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The cables between chains and to feeders. The numbers are those `connector_cable` of the original gives.

use rsz_core::glam::DVec3;

use super::scene::{build, whole_line};
use crate::catenary::joint::{Node, cable};
use crate::catenary::{Detail, Weather, WireShape};

fn check(nodes: &[Node], known: &[[f64; 3]]) {
    let points = cable(nodes, DVec3::Z);
    assert_eq!(points.len(), 53);
    for (at, known) in points.iter().step_by(5).zip(known) {
        assert!(at.distance(DVec3::from_array(*known)) < 2e-6, "{at} {known:?}");
    }
}

#[test]
fn a_cable_goes_from_the_wires_over_the_messenger_to_the_feeder() {
    let nodes = [
        Node::wire(DVec3::new(0.02, 5.6, 90.0), 0.0),
        Node::wire(DVec3::new(-0.02, 5.6, 90.0), 0.05),
        Node::rope(DVec3::new(0.0, 7.1, 90.0), 0.0),
        Node::rope(DVec3::new(3.1, 8.9, 91.0), 0.25),
    ];
    let known = [
        [0.020000, 5.620450, 89.980000],
        [0.013750, 5.651434, 90.147746],
        [-0.003730, 5.661117, 90.187667],
        [-0.018281, 5.638524, 90.094518],
        [-0.019140, 5.683243, 89.904277],
        [-0.011865, 6.214849, 89.809624],
        [-0.003125, 6.853489, 89.850189],
        [0.000000, 7.081830, 90.020000],
        [0.721244, 7.623392, 90.367069],
        [2.121595, 8.447660, 90.572553],
        [3.065799, 8.895455, 90.883439],
    ];
    check(&nodes, &known);
}

#[test]
fn a_cable_hangs_between_the_messengers_of_two_chains() {
    let nodes = [
        Node::wire(DVec3::new(0.1, 5.6, 30.0), 0.0),
        Node::rope(DVec3::new(0.1, 7.2, 30.0), 0.0),
        Node::rope(DVec3::new(1.4, 7.3, 30.0), -0.5),
        Node::wire(DVec3::new(1.4, 5.62, 30.0), 0.0),
    ];
    let known = [
        [0.100000, 5.620450, 29.980000],
        [0.100000, 5.864415, 30.147702],
        [0.100000, 6.546756, 30.187609],
        [0.100000, 7.114739, 30.094493],
        [0.155859, 6.981627, 29.901580],
        [0.628759, 6.762379, 29.803555],
        [1.196875, 6.915634, 29.845566],
        [1.400000, 7.281830, 30.020000],
        [1.400000, 6.901138, 30.148413],
        [1.400000, 6.159792, 30.160087],
        [1.400000, 5.658883, 30.055021],
    ];
    check(&nodes, &known);
    assert!(cable(&nodes[..1], DVec3::Z).is_empty());
}

/// The cable of card 0650 ends at the feeder on the poles, in the span it is in and in no other.
#[test]
fn a_feeder_is_joined_in_its_span() {
    let feeder = "node -1 0 f earthing line AFL120-1 from s0 to s8 endearthing";
    let joined = |joint: &str| {
        let text = whole_line(9).replace("suspensions s0", &format!("{joint} suspensions s0")) + feeder;
        build(&text, 10.0).0
    };
    let shape_of = |line: &crate::catenary::Catenary, span: usize| {
        let shape = WireShape::new(line, &Weather::default());
        let shapes = line.span_shape(span, &shape, DVec3::ZERO, Detail::Near);
        let all = shapes.iter().flat_map(|shape| &shape.vertices);
        let points: Vec<_> = all.map(|vertex| vertex.position.as_dvec3()).collect();
        points
    };
    let (plain, with) = (joined(""), joined("connection s2 0650 f at 20"));
    let feeder = &with.ropes().spans[2];
    let [from, to] = feeder.ends;
    // on the rope, which hangs under the line from pole to pole
    let on = |at: &DVec3| (at.with_y(0.0).distance(from.lerp(to, 20.0 / 60.0).with_y(0.0)) * 1e3) as u64;
    let place = feeder
        .points()
        .windows(2)
        .flat_map(|pair| (0..=50).map(|part| pair[0].lerp(pair[1], f64::from(part) / 50.0)))
        .min_by_key(on);
    let place = place.unwrap();
    let near = |points: &[DVec3]| points.iter().filter(|at| at.distance(place) < 0.15).count();
    // who draws the wires as lines has the cable too
    let shape = WireShape::new(&with, &Weather::default());
    let rest = with.span_rest(3, &shape, DVec3::ZERO, Detail::Near);
    let rest: Vec<_> = rest
        .iter()
        .flat_map(|shape| &shape.vertices)
        .map(|vertex| vertex.position.as_dvec3())
        .collect();
    assert!(near(&rest) > 0);
    // the span after s2: the first one goes from the anchor
    let (before, after) = (shape_of(&plain, 3), shape_of(&with, 3));
    assert!(after.len() > before.len());
    assert_eq!(near(&before), 0);
    assert!(near(&after) > 0);
    assert_eq!(shape_of(&plain, 4), shape_of(&with, 4));
    // without the feeder there is nothing to join
    let lost = joined("connection s2 0650 nothing at 20");
    assert_eq!(shape_of(&lost, 3), before);
}
