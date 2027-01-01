// SPDX-License-Identifier: MPL-2.0
//! Ground up to the horizon (src/nature/far.rs), and the world laid on a globe (src/globe.rs).

mod common;

use std::sync::Arc;

use common::*;
use glam::{DVec2, DVec3, Vec2, Vec3};
use rsz_render::frame::Fog;
use rsz_render::mesh::MeshVertex;
use rsz_render::nature::*;
use rsz_render::*;

const RED: [u8; 4] = [200, 40, 40, 255];
const BLUE: [u8; 4] = [40, 60, 200, 255];
const SIZE: (u32, u32) = (160, 90);

/// Level ground between two distances to the north, so many metres wide on both sides, in cells of a given length. A globe bends corners, not
/// what is between them.
fn strip(from: f32, to: f32, wide: f32, cell: f32) -> (Vec<Vec3>, Vec<u32>) {
    let rows = ((to - from) / cell).ceil() as u32;
    let columns = (2.0 * wide / cell).ceil() as u32;
    let (mut points, mut indices) = (Vec::new(), Vec::new());
    for row in 0..=rows {
        let z = from + (to - from) * row as f32 / rows as f32;
        for column in 0..=columns {
            points.push(Vec3::new(
                wide * (2.0 * column as f32 / columns as f32 - 1.0),
                0.0,
                z,
            ));
            if row < rows && column < columns {
                let at = row * (columns + 1) + column;
                let next = at + columns + 1;
                indices.extend([at, next, next + 1, at, next + 1, at + 1]);
            }
        }
    }
    (points, indices)
}

/// A tile with one part for each strip, at a height.
fn far(stage: &mut Stage, height: f64, strips: &[(f32, f32)], wide: f32, cell: f32) -> FarTile {
    let (mut points, mut indices, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    for &(from, to) in strips {
        let (first, begin) = (points.len() as u32, indices.len() as u32);
        let (own, triangles) = strip(from, to, wide, cell);
        points.extend(
            own.iter()
                .map(|point| FarPoint::new(point.to_array(), [0.0, 1.0, 0.0])),
        );
        indices.extend(triangles.iter().map(|index| first + index));
        parts.push(FarPart {
            indices: begin..indices.len() as u32,
            centre: DVec3::new(0.0, height, f64::from(from + to) * 0.5),
            radius: wide.hypot((to - from) * 0.5),
        });
    }
    let ground = FarGround {
        origin: DVec3::new(0.0, height, 0.0),
        corner: DVec2::splat(-65_536.0),
        side: 131_072.0,
        points,
        indices,
        parts,
        layers: vec![GroundLayer {
            material: stage.colour(RED),
            size: 8.0,
            rotation: 0.0,
        }],
        of_heights: false,
        paint_side: 0,
        weights: Vec::new(),
    };
    assert!(ground.is_sound());
    FarTile {
        id: 7,
        version: 1,
        shown: (1 << strips.len()) - 1,
        under: 0,
        ground: Arc::new(ground),
    }
}

fn frame(tiles: &[FarTile], height: f64, down: f64) -> Frame<'_> {
    Frame {
        camera: Camera {
            near: 0.1,
            ..Camera::looking_at(
                DVec3::new(0.0, height, 0.0),
                DVec3::new(0.0, height - down, 100.0),
            )
        },
        sky: noon(),
        // clear air, so that colours are still themselves far away
        fog: Fog {
            visibility: 1e7,
            ..Fog::default()
        },
        nature: NatureInput {
            far: tiles,
            ..NatureInput::default()
        },
        ..Frame::default()
    }
}

/// So many pixels of a column from the bottom up are of a colour.
fn column(picture: &Picture, is_it: impl Fn([i32; 3]) -> bool) -> Vec<bool> {
    (0..picture.height)
        .rev()
        .map(|y| is_it(picture.pixel(picture.width / 2, y)))
        .collect()
}

/// The highest pixel of the middle column, from the bottom, which something changed. Clear air takes the colour of what is far, so that can't be
/// asked for.
fn top_of(with: &Picture, without: &Picture) -> f64 {
    let x = with.width / 2;
    let differs = |y: &usize| {
        let (a, b) = (with.pixel(x, *y), without.pixel(x, *y));
        a.iter().zip(b).any(|(a, b)| (a - b).abs() > 5)
    };
    let highest = (0..with.height).find(differs).expect("it is seen");
    (with.height - 1 - highest) as f64
}

#[test]
fn far_ground_goes_on_where_the_near_one_ends() {
    let Some(mut stage) = Stage::new(SIZE, plain_settings()) else {
        return;
    };
    // it also lies under the near ground, and even a bit higher: the near one is seen all the same
    let mut tile = far(
        &mut stage,
        0.4,
        &[(0.0, 500.0), (500.0, 1000.0), (1000.0, 90_000.0)],
        60_000.0,
        1000.0,
    );
    let near = stage.colour(BLUE);
    let near = stage.model("near", floor(500.0), near);
    let near = [thing(1, near, at(0.0, 0.0, 0.0))];
    tile.under = 1;
    let tiles = [tile.clone()];
    let shown = Frame {
        instances: &near,
        ..frame(&tiles, 60.0, 15.0)
    };
    let picture = stage.shoot(&shown);
    picture.save("far ground");
    let blue = column(&picture, is_blue).iter().filter(|is| **is).count();
    let red = column(&picture, is_red);
    assert!(blue > 10, "the near ground is seen: {blue}");
    let first = red.iter().position(|is| *is).expect("the far ground is seen");
    assert!(
        (blue..=blue + 1).contains(&first),
        "without a gap: {blue} {first}"
    );
    // up to the horizon, which lies 8.5 degrees over the middle
    let horizon = 45.0 + 45.0 * (0.15 / 22.5_f64.to_radians().tan());
    let nothing = stage.shoot(&Frame {
        nature: NatureInput::default(),
        ..shown
    });
    let last = top_of(&picture, &nothing);
    assert!((last - horizon).abs() < 3.0, "{last} {horizon}");
    assert!(stage.motion(80, 60).length() < 1e-5, "nothing of it moves");

    // a hole in the near ground shows what is under it
    let holed = stage.shoot(&Frame {
        instances: &[],
        ..shown
    });
    assert!(is_red(holed.pixel(80, 85)));
    // a part which isn't shown isn't drawn
    let without = [FarTile { shown: 0b011, ..tile }];
    let cut = stage.shoot(&frame(&without, 60.0, 15.0));
    let shorter = top_of(&cut, &nothing);
    assert!(shorter < last - 2.0, "{shorter} {last}");
}

#[test]
fn it_is_seen_beyond_65_km_and_things_near_by_keep_their_order() {
    let Some(mut stage) = Stage::new(SIZE, plain_settings()) else {
        return;
    };
    // from a great height, where the haze leaves something of it
    let tiles = [far(&mut stage, 0.0, &[(66_000.0, 120_000.0)], 60_000.0, 1000.0)];
    let (under, over) = (
        stage.plate(Vec2::splat(2.0), BLUE),
        stage.plate(Vec2::splat(1.0), [40, 200, 60, 255]),
    );
    let things = [
        thing(1, under, at(0.0, 9000.0, 20.0)),
        // 2 mm before the other one
        thing(2, over, at(0.0, 9000.0, 19.998)),
    ];
    let shown = Frame {
        instances: &things,
        ..frame(&tiles, 9000.0, 0.0)
    };
    let picture = stage.shoot(&shown);
    picture.save("far ground beyond 65 km");
    assert!(is_green(picture.middle()), "{:?}", picture.middle());
    let without = stage.shoot(&Frame {
        nature: NatureInput::default(),
        ..shown
    });
    // 120 km away it ends 4.3 degrees under the level, 66 km away it begins 7.8 degrees under it. So much air leaves little of its
    // colour, but more than the grain
    let changed: Vec<usize> = (0..90)
        .filter(|y| {
            let (a, b) = (picture.pixel(20, *y), without.pixel(20, *y));
            a.iter().zip(b).any(|(a, b)| (a - b).abs() > 2)
        })
        .collect();
    assert!(changed.len() >= 5, "{changed:?}");
    assert!(changed.iter().all(|y| (52..62).contains(y)), "{changed:?}");
}

#[test]
fn a_tile_which_went_leaves_nothing() {
    let Some(mut stage) = Stage::new(SIZE, plain_settings()) else {
        return;
    };
    let before = stage.shoot(&frame(&[], 60.0, 15.0));
    let tiles = [far(&mut stage, 0.0, &[(0.0, 5000.0)], 5000.0, 250.0)];
    let with = stage.shoot(&frame(&tiles, 60.0, 15.0));
    assert!(with.changed(&before, 20) > 2000);
    let after = stage.shoot(&frame(&[], 60.0, 15.0));
    // but for the grain, which goes on with the time
    assert!(after.difference(&before) <= 1);
}

/// Ground of a scenery as near ground is drawn.
fn meadow(stage: &mut Stage, to: f32) -> ModelId {
    let (points, indices) = strip(-20.0, to, to, 10.0);
    let vertex = |position: &Vec3| MeshVertex {
        position: *position,
        normal: Vec3::Y,
        uv: Vec2::ZERO,
    };
    let material = stage.colour(BLUE);
    stage.model("meadow", (points.iter().map(vertex).collect(), indices), material)
}

#[test]
fn a_flat_scenery_stays_the_same_to_the_bit() {
    // another stage each time: the grain of a picture goes by its number
    let shoot = |setting: bool, globe: Option<f64>| {
        let settings = Settings {
            globe: setting,
            ..plain_settings()
        };
        let mut stage = Stage::new(SIZE, settings)?;
        let meadow = meadow(&mut stage, 900.0);
        let post = stage.plate(Vec2::new(4.0, 30.0), RED);
        let things = [
            thing(1, meadow, at(0.0, 0.0, 0.0)),
            thing(2, post, at(10.0, 0.0, 800.0)),
        ];
        Some(stage.shoot(&Frame {
            instances: &things,
            globe,
            ..frame(&[], 3.0, 0.0)
        }))
    };
    let Some(plain) = shoot(false, None) else {
        return;
    };
    let other = |setting, globe| shoot(setting, globe).expect("there was a card");
    // without the setting a globe is nothing, and with it a flat scenery is as it was
    assert_eq!(other(false, Some(5000.0)).difference(&plain), 0);
    assert_eq!(other(true, None).difference(&plain), 0);
    assert!(other(true, Some(5000.0)).changed(&plain, 20) > 50);
}

#[test]
fn what_is_far_goes_down_behind_the_ground_of_a_globe() {
    let settings = Settings {
        globe: true,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new(SIZE, settings) else {
        return;
    };
    let radius = 5000.0;
    let meadow = meadow(&mut stage, 900.0);
    let post = stage.plate(Vec2::new(40.0, 30.0), RED);
    let red = |stage: &mut Stage, distance: f64, globe| {
        let things = [
            thing(1, meadow, at(0.0, 0.0, 0.0)),
            thing(2, post, at(0.0, 0.0, distance)),
        ];
        let picture = stage.shoot(&Frame {
            instances: &things,
            globe,
            ..frame(&[], 3.0, 0.0)
        });
        picture.save(&format!("globe {distance} {globe:?}"));
        assert!(stage.motion(80, 44).length() < 1e-5, "nothing moves");
        let rows = column(&picture, is_red);
        (rows.iter().filter(|is| **is).count() as f64, picture)
    };
    // pixels of a metre a metre away
    let scale = 45.0 / 22.5_f64.to_radians().tan();
    for distance in [300.0_f64, 800.0] {
        let (flat, _) = red(&mut stage, distance, None);
        assert!((flat - 30.0 / distance * scale).abs() < 1.6, "{distance}: {flat}");
        let (seen, _) = red(&mut stage, distance, Some(radius));
        // the way to the horizon, and what the globe hides behind it
        let horizon = (2.0 * radius * 3.0_f64).sqrt();
        let hidden = (distance - horizon).max(0.0).powi(2) / (2.0 * radius);
        let expected = (30.0 - hidden).max(0.0) / distance * scale;
        assert!(
            (seen - expected).abs() < 1.8,
            "{distance}: {seen} for {expected}, flat {flat}"
        );
    }
    // 30 m high, and the globe hides 48 of them
    assert_eq!(red(&mut stage, 860.0, Some(2500.0)).0, 0.0);
}

#[test]
fn far_ground_is_bent_with_the_rest() {
    let settings = Settings {
        globe: true,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new(SIZE, settings) else {
        return;
    };
    let tiles = [far(&mut stage, 0.0, &[(0.0, 60_000.0)], 60_000.0, 250.0)];
    let radius = 200_000.0;
    let picture = stage.shoot(&Frame {
        globe: Some(radius),
        ..frame(&tiles, 1000.0, 20.0)
    });
    let nothing = stage.shoot(&frame(&[], 1000.0, 20.0));
    picture.save("far ground on a globe");
    // the horizon is under the level by the square root of 2 h / r
    let dip = (2.0 * 1000.0 / radius).sqrt();
    let angle = 0.2_f64.atan() - dip;
    let expected = 45.0 + 45.0 * angle.tan() / 22.5_f64.to_radians().tan();
    let top = top_of(&picture, &nothing);
    assert!((top - expected).abs() < 3.0, "{top} {expected}");
}
