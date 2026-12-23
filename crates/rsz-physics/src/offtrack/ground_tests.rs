// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_derail_motion.cpp
//! The ground a vehicle off the rails slides on, with the numbers of the tests of the original.

use glam::{DVec2, DVec3};
use proptest::prelude::*;

use super::ground::{Formation, MeshGround, Site};
use super::motion_tests::near;
use super::{FlatGround, Ground};

#[test]
fn the_triangles_of_the_terrain() {
    let v = DVec3::new;
    // a square 10 m wide at 2 m rising to 4 m along x, and a roof over half of it at 10 m
    let triangles = [
        [v(0.0, 2.0, 0.0), v(10.0, 4.0, 0.0), v(10.0, 4.0, 10.0)],
        [v(0.0, 2.0, 0.0), v(10.0, 4.0, 10.0), v(0.0, 2.0, 10.0)],
        [v(0.0, 10.0, 0.0), v(5.0, 10.0, 0.0), v(0.0, 10.0, 10.0)],
    ];
    let terrain = MeshGround::new(&triangles, DVec2::splat(-5.0), DVec2::splat(15.0), 2.0);
    assert_eq!(terrain.len(), 3);
    near(terrain.height(5.0, 5.0, 8.0).unwrap(), 3.0);
    near(terrain.height(7.5, 2.5, 8.0).unwrap(), 3.5);
    // under the roof the ground, over it the roof
    near(terrain.height(1.0, 1.0, 8.0).unwrap(), 2.2);
    near(terrain.height(1.0, 1.0, 12.0).unwrap(), 10.0);
    assert_eq!(terrain.height(12.0, 5.0, 8.0), None);
    assert_eq!(terrain.height(50.0, 5.0, 8.0), None);
    assert!(terrain.covers(14.0, -4.0));
    assert!(!terrain.covers(16.0, 0.0));
    let covers = |a, b, c, d| terrain.covers_area(DVec2::new(a, b), DVec2::new(c, d));
    assert!(covers(-5.0, -5.0, 15.0, 15.0));
    assert!(covers(0.0, 2.0, 10.0, 12.0));
    assert!(!covers(0.0, 2.0, 10.0, 16.0));
    assert!(!covers(-6.0, 0.0, 0.0, 1.0));
    // cut down to the ground under a vehicle at rest
    let under = terrain.cropped(DVec2::new(6.0, 0.0), DVec2::new(9.0, 4.0));
    assert_eq!(under.len(), 2);
    near(under.height(7.5, 2.5, 8.0).unwrap(), 3.5);
    assert!(under.covers(6.0, 4.0));
    assert!(!under.covers(5.0, 2.0));
    assert_eq!(under.height(5.0, 2.0, 8.0), None);
    assert_eq!(terrain.cropped(DVec2::splat(0.5), DVec2::ONE).len(), 3);
    assert!(terrain.cropped(DVec2::splat(20.0), DVec2::splat(30.0)).is_empty());
}

#[test]
fn the_bed_of_the_track_lies_over_the_terrain() {
    let bed = Formation {
        point: DVec3::new(0.0, 10.0, 0.0),
        ..Formation::default()
    };
    near(bed.height(1.5, 100.0), 9.8);
    near(bed.height(-2.0, -50.0), 9.8);
    near(bed.height(3.5, 0.0), 9.8 - 1.0);
    let low = FlatGround(7.0);
    let embankment = Site {
        terrain: Some(&low),
        bed,
    };
    near(embankment.height(0.0, 0.0, 12.0).unwrap(), 9.8);
    near(embankment.height(4.0, 0.0, 12.0).unwrap(), 9.8 - 2.0 / 1.5);
    near(embankment.height(20.0, 0.0, 12.0).unwrap(), 7.0);
    let bare = Site { terrain: None, bed };
    near(bare.height(20.0, 0.0, 12.0).unwrap(), 9.8);
    // an embankment higher than the toe of the bed: the slope goes on down to the field
    let deep = FlatGround(4.8);
    let high = Site {
        terrain: Some(&deep),
        bed,
    };
    near(high.height(8.0, 0.0, 12.0).unwrap(), 9.8 - 6.0 / 1.5);
    near(high.height(20.0, 0.0, 12.0).unwrap(), 4.8);
    assert!(bed.reaches(2.0 + 3.0 * 1.5, 0.0));
    assert!(!bed.reaches(2.0 + 3.0 * 1.5 + 0.1, 0.0));
}

#[test]
fn where_the_terrain_has_no_ground_there_is_none_past_the_bed() {
    let bed = Formation {
        point: DVec3::new(0.0, 10.0, 0.0),
        ..Formation::default()
    };
    let v = |x, z| DVec3::new(x, 8.8, z);
    let field = [
        [v(-20.0, -20.0), v(20.0, -20.0), v(20.0, 20.0)],
        [v(-20.0, -20.0), v(20.0, 20.0), v(-20.0, 20.0)],
    ];
    let terrain = MeshGround::new(&field, DVec2::splat(-20.0), DVec2::splat(20.0), MeshGround::CELL);
    let ground = Site {
        terrain: Some(&terrain),
        bed,
    };
    near(ground.height(10.0, 0.0, 12.0).unwrap(), 8.8);
    near(ground.height(3.0, 0.0, 12.0).unwrap(), 9.8 - 1.0 / 1.5);
    // past the field, on the slope of the bed: the slope, down to its toe
    near(ground.height(4.0, 30.0, 12.0).unwrap(), 9.8 - 2.0 / 1.5);
    assert_eq!(ground.height(100.0, 0.0, 12.0), None);
    assert_eq!(ground.height(30.0, 30.0, 12.0), None);
}

proptest! {
    #[test]
    fn no_terrain_is_too_much(
        corners in prop::collection::vec(prop::array::uniform3(
            prop::array::uniform3(prop_oneof![Just(f64::NAN), Just(1e300), -1e6_f64..1e6])), 0..40),
        low in prop::array::uniform2(prop_oneof![Just(f64::INFINITY), Just(-1e12), -1e6_f64..1e6]),
        size in prop::array::uniform2(prop_oneof![Just(f64::NAN), Just(1e12), -10.0_f64..1e5]),
        x in -1e6_f64..1e6,
    ) {
        let triangles: Vec<_> = corners.iter().map(|triangle| triangle.map(DVec3::from_array)).collect();
        let low = DVec2::from_array(low);
        let ground = MeshGround::new(&triangles, low, low + DVec2::from_array(size), 8.0);
        if let Some(height) = ground.height(x, x, 1e300) {
            prop_assert!(height.is_finite());
        }
    }
}
