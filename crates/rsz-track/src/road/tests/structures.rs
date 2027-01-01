// SPDX-License-Identifier: MPL-2.0
//! Bays for the buses and bridges on laid roads: what they change of what is seen, and how they go on from piece to piece.

use super::super::barrier::Ending;
use super::*;
use crate::mesh::Vertex;

const PLAIN: &str = "surface asphalt side right shoulder 1 gravel";
/// From 76 to 132 m of its piece: 24 m in, 20 m along, 12 m out, 3 m deep.
const BAY: &str = "busbay right:110:24:20:12:3:2.5:none";

fn shape(roads: &Roads, road: usize) -> Vec<RoadMesh> {
    roads.road_shape(road, &|_| 1.0, DVec3::ZERO)
}

fn of<'m>(meshes: &'m [RoadMesh], material: &str) -> Vec<&'m Vertex> {
    let own = |mesh: &&RoadMesh| mesh.cover == Cover::Material(material.into());
    let own = meshes.iter().filter(own);
    own.flat_map(|mesh| &mesh.vertices).collect()
}

/// How far to the right of the axis, which goes along z, a material gets near a place.
fn reach(meshes: &[RoadMesh], material: &str, z: f32) -> f32 {
    (of(meshes, material).iter())
        .filter(|vertex| (vertex.position.z - z).abs() < 0.02)
        .map(|vertex| -vertex.position.x)
        .fold(f32::NEG_INFINITY, f32::max)
}

/// Two pieces along z which meet at 120 m; the second is laid the other way if `turned`.
fn two(first: &str, second: &str, turned: bool) -> Roads {
    let mut layout = Layout::default();
    road(&mut layout, "a", [0.0, 0.0], [0.0, 120.0], first);
    let ends = [[0.0, 120.0], [0.0, 200.0]];
    let [from, to] = if turned { [ends[1], ends[0]] } else { ends };
    road(&mut layout, "b", from, to, second);
    build(&layout).1
}

#[test]
fn a_bay_leads_the_edge_away_and_goes_on_along_the_next_piece() {
    for turned in [false, true] {
        // what is on the right of the road is on the left of a piece laid the other way
        let second = if turned {
            PLAIN.replace("right", "left")
        } else {
            PLAIN.into()
        };
        let roads = two(&format!("{PLAIN} {BAY}"), &second, turned);
        let meshes = [shape(&roads, 0), shape(&roads, 1)];
        let asphalt = |piece: usize, z: f32| reach(&meshes[piece], "asphalt", z);
        assert_eq!(asphalt(0, 76.0), 3.5);
        assert!((asphalt(0, 100.0) - 6.5).abs() < 1e-4);
        // the two meet in the middle of the bay, and it is closed 12 m on
        assert!((asphalt(0, 120.0) - 6.5).abs() < 1e-4);
        assert!((asphalt(1, 120.0) - 6.5).abs() < 1e-4);
        assert!((asphalt(1, 132.0) - 3.5).abs() < 1e-4);
        // the shoulder goes round it: 1 m wide, and its bank 1 m more
        assert!((reach(&meshes[1], "gravel", 120.0) - 8.5).abs() < 1e-4);
        assert!((reach(&meshes[0], "gravel", 0.0) - 5.5).abs() < 1e-4);
    }
}

#[test]
fn a_road_without_bays_and_bridges_is_what_it_was() {
    let roads = two(PLAIN, PLAIN, false);
    assert!(roads.bays(0).is_empty() && roads.with_bays.is_empty());
    let alone = road_shape(&roads.roads()[0].definition, &|_| 1.0, DVec3::ZERO);
    assert_eq!(shape(&roads, 0), alone);
}

#[test]
fn a_barrier_is_led_down_at_a_bay_of_its_piece_or_of_the_next_one() {
    let rail = "barrier right:wbeam:1:0:-1:flare:12:cap:4:none";
    let roads = two(&format!("{rail} {BAY}"), rail, false);
    let lines = roads.barriers(0);
    let [own] = &lines[..] else { panic!("{lines:?}") };
    assert_eq!((own.from, own.to), (0.0, 76.0));
    assert_eq!(
        (own.ends[1].beyond, own.ends[1].style, own.posted),
        (Some(0.0), Ending::Ramp, [true, true])
    );
    let lines = roads.barriers(1);
    let [next] = &lines[..] else { panic!("{lines:?}") };
    assert_eq!(
        (next.from, next.to, next.ends[0].style),
        (12.0, 80.0, Ending::Ramp)
    );
    // the bay is on the next piece alone: from 130 to 186 m of the road
    let bay = "busbay right:44:24:20:12:3:2.5:none";
    let roads = two(rail, &format!("{rail} {bay}"), false);
    let lines = roads.barriers(0);
    assert_eq!(
        (lines[0].to, lines[0].ends[1].beyond, lines[0].ends[1].style),
        (120.0, Some(10.0), Ending::Ramp)
    );
}

#[test]
fn a_bridge_has_no_bank_and_goes_on_along_the_next_piece() {
    // its deck is of a material of its own, to tell it from the rest
    let first = format!("{PLAIN} bridge 60:-1:slab:3:1:6:8:6:steel:beton");
    for turned in [false, true] {
        let side = if turned {
            PLAIN.replace("right", "left")
        } else {
            PLAIN.into()
        };
        let range = if turned { "40:-1" } else { "0:40" };
        let second = format!("{side} bridge {range}:slab:2:1:6:8:6:steel:beton");
        let roads = two(&first, &second, turned);
        let meshes = [shape(&roads, 0), shape(&roads, 1)];
        // the shoulder goes on, the bank ends with the ground
        assert!((reach(&meshes[0], "gravel", 30.0) - 5.5).abs() < 1e-4);
        assert!((reach(&meshes[0], "gravel", 90.0) - 4.5).abs() < 1e-4);
        assert!((reach(&meshes[1], "gravel", 190.0) - 5.5).abs() < 1e-4);
        // the deck gets 0.4 m past the shoulder
        assert!((reach(&meshes[0], "beton", 90.0) - 4.9).abs() < 1e-4);
        let lowest = |piece: usize, from: f32, to: f32| {
            (of(&meshes[piece], "beton").iter())
                .filter(|vertex| (from..to).contains(&vertex.position.z))
                .map(|vertex| vertex.position.y)
                .fold(f32::INFINITY, f32::min)
        };
        // an abutment at each end, and a single pier where the pieces meet, put by the first by its name
        assert_eq!((lowest(0, 59.0, 62.0), lowest(1, 158.0, 161.0)), (-6.0, -6.0));
        assert_eq!((lowest(0, 119.0, 121.0), lowest(1, 119.0, 121.0)), (-8.0, -1.0));
    }
}

#[test]
fn a_bridge_of_a_road_with_a_bay_is_wider_there() {
    let roads = two(
        &format!("{PLAIN} {BAY} bridge 0:-1:girders:4:1.4:6:8:6:wall:beton"),
        PLAIN,
        false,
    );
    let meshes = shape(&roads, 0);
    assert!((reach(&meshes, "beton", 100.0) - 7.9).abs() < 1e-4);
    assert!((reach(&meshes, "beton", 40.0) - 4.9).abs() < 1e-4);
}
