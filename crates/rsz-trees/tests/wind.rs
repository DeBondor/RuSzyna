// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_trees.cpp
//! The sway of a tree in the wind.

use rsz_core::glam::{DVec2, Vec2, Vec3, Vec4};
use rsz_trees::*;

fn species_named(id: &str) -> Species {
    builtin_species_by_id(id).unwrap_or_else(|| panic!("missing builtin species {id}"))
}

fn tree_of(species: &Species, seed: u32, share: f32) -> Instance {
    Instance {
        seed,
        height: species.height_min + (species.height_max - species.height_min) * share,
        ..Instance::default()
    }
}

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn wind_sway_bounded_periodic_and_gust_field() {
    let mut winds = Vec::new();
    for speed in [0.0_f32, 0.04, 0.5, 3.0, 8.0, 10.0, 12.65, 13.0, 20.0, 27.0, 40.0] {
        for turn in [0.0_f32, 1.1, 2.3, 4.0, 5.5] {
            winds.push(Vec3::new(
                speed * rsz_core::math::cos(f64::from(turn)) as f32,
                0.0,
                speed * rsz_core::math::sin(f64::from(turn)) as f32,
            ));
        }
    }
    let mut reach_most = 0.0_f32;
    for id in [
        "dab_szypulkowy",
        "brzoza_brodawkowata",
        "swierk_pospolity",
        "tarnina",
    ] {
        let species = species_named(id);
        for share in [0.0_f32, 1.0] {
            let tree = tree_of(&species, 11, share);
            let mesh = build_mesh(&grow(&species, &tree), &species, &tree, 0, 1.0, false, false);
            let height = mesh
                .parts
                .iter()
                .flat_map(|p| p.vertices.iter())
                .map(|v| v.position.y)
                .fold(0.0_f32, f32::max);
            for (idx, v) in mesh.parts.iter().flat_map(|p| p.vertices.iter()).enumerate() {
                let ud = sway_of(v.position.y, v.flex, v.phase, height, species.stiffness);
                let reach = sway_reach(ud);
                assert!(reach.is_finite());
                reach_most = reach_most.max(reach);
                if idx % 31 != 0 {
                    continue;
                }
                let time = (idx % 613) as f32 * 1.027;
                let place = Vec2::new((idx % 97) as f32 * 13.7 - 600.0, (idx % 89) as f32 * 9.1);
                for &wind in &winds {
                    for gust in [-1.0_f32, 0.0, 0.37, 1.0] {
                        let shift = sway_shift(ud, wind, time, place, gust);
                        assert!(shift.is_finite());
                        assert!(shift.length() <= reach + 1e-4);
                    }
                }
            }
        }
    }
    assert!(reach_most > 0.2 && reach_most < 6.0);
    assert_eq!(sway_reach(Vec4::new(0.0, 0.0, 0.0, 1.0)), 0.0);
    assert_eq!(
        sway_shift(
            Vec4::new(0.0, 0.0, 0.0, 1.0),
            Vec3::new(20.0, 0.0, 0.0),
            3.0,
            Vec2::ZERO,
            -1.0
        ),
        Vec3::ZERO
    );

    let leaf = Vec4::new(0.4, 0.05, 0.37, 2.0);
    let wind = Vec3::new(6.0, 0.0, -8.0);
    let shift = sway_shift(leaf, wind, 12.0, Vec2::new(31.0, -7.0), -1.0);
    assert!(shift.length() > 0.01 && shift.dot(wind) > 0.0);
    for time in [0.0_f32, 1.0, 77.7, 400.0] {
        let here = sway_shift(leaf, wind, time, Vec2::new(31.0, -7.0), -1.0);
        let there = sway_shift(
            leaf,
            wind,
            time,
            Vec2::new(31.0 + 64.0 * 3.0, -7.0 - 64.0 * 11.0),
            -1.0,
        );
        assert!(here.distance(there) < 2e-3);
        let nudged = sway_shift(leaf, wind, time, Vec2::new(31.0004, -7.0003), -1.0);
        assert!(here.distance(nudged) < 2e-3);
        let wrapped = sway_shift(leaf, wind, time + SWAY_PERIOD, Vec2::new(31.0, -7.0), -1.0);
        assert!(here.distance(wrapped) < 5e-3);
    }

    // Wind gust field
    let (mut lowest, mut highest) = (1.0_f32, 0.0_f32);
    let period = GUST_PERIOD as f32;
    for x in 0..64 {
        for z in 0..64 {
            let place = Vec2::new(x as f32 * 4.03, z as f32 * 3.97);
            let g = wind_gust(place);
            assert!((0.0..=1.0).contains(&g));
            lowest = lowest.min(g);
            highest = highest.max(g);
            assert!((wind_gust(place + Vec2::new(period * 3.0, -period * 7.0)) - g).abs() < 2e-3);
        }
    }
    assert!(lowest < 0.05 && highest > 0.95);
    let blowing = Vec3::new(3.0, 0.0, -4.0);
    let start = DVec2::new(250.0, 2.0);
    let mut scroll = start;
    for _ in 0..600 {
        scroll = wind_gust_carried(scroll, blowing, 1.0 / 60.0);
        assert!(scroll.x >= 0.0 && scroll.x < GUST_PERIOD);
        assert!(scroll.y >= 0.0 && scroll.y < GUST_PERIOD);
    }
    let upwind = Vec2::new(40.0, 60.0);
    let downwind = upwind + Vec2::new(blowing.x, blowing.z) * 10.0;
    assert!(approx(
        wind_gust(downwind - scroll.as_vec2()),
        wind_gust(upwind - start.as_vec2()),
        0.01
    ));
    assert_eq!(wind_gust_carried(start, Vec3::ZERO, 10.0), start);

    let lull = sway_shift(leaf, wind, 12.0, Vec2::new(31.0, -7.0), 0.0);
    let gusting = sway_shift(leaf, wind, 12.0, Vec2::new(31.0, -7.0), 1.0);
    assert!(gusting.dot(wind) > lull.dot(wind) * 2.0);
}
