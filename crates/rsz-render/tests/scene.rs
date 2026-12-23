// SPDX-License-Identifier: MPL-2.0
//! Draws small scenes and looks at the pixels: what is seen, what hides what, how it is lit.

mod common;

use std::sync::Arc;

use common::*;
use glam::{DMat4, DVec3, Vec2, Vec3};
use rsz_render::frame::{Fog, Instance, Lamp, LampShape, Shade, SubmodelState, Surrounding, Weather, Wire};
use rsz_render::mesh::PrepareOptions;
use rsz_render::*;

const RED: [u8; 4] = [200, 20, 20, 255];
const GREEN: [u8; 4] = [20, 160, 20, 255];
const BLUE: [u8; 4] = [20, 40, 200, 255];
const WHITE: [u8; 4] = [230, 230, 230, 255];

#[test]
fn things_are_where_they_should_be() {
    let Some(mut stage) = Stage::new((96, 64), plain_settings()) else {
        return;
    };
    let [red, green, blue] = [RED, GREEN, BLUE].map(|colour| stage.plate(Vec2::splat(1.0), colour));
    // west is on the left when one looks north
    let instances = [
        thing(1, red, at(3.0, 1.0, 10.0)),
        thing(2, green, at(-3.0, 1.0, 10.0)),
        thing(3, blue, at(0.0, -2.0, 10.0)),
    ];
    let picture = stage.shoot(&Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    });
    // 45 degrees from the bottom to the top: 64 pixels are 8.28 m at 10 m
    let pixel = |x: f32, y: f32| picture.pixel((48.0 - x * 7.73) as usize, (32.0 - y * 7.73) as usize);
    assert!(is_red(pixel(3.0, 1.0)), "{:?}", pixel(3.0, 1.0));
    assert!(is_green(pixel(-3.0, 1.0)), "{:?}", pixel(-3.0, 1.0));
    assert!(is_blue(pixel(0.0, -2.0)), "{:?}", pixel(0.0, -2.0));
    let sky = pixel(0.0, 3.5);
    assert!(sky[2] > sky[0] && sky[2] > 100, "the sky is blue: {sky:?}");
}

#[test]
fn the_nearer_thing_hides_the_farther_one_also_far_away() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let (red, green) = (
        stage.plate(Vec2::splat(4000.0), RED),
        stage.plate(Vec2::splat(4000.0), GREEN),
    );
    for distance in [1.0, 100.0, 3000.0] {
        // a thousandth of the distance between them
        let (near, far) = (at(0.0, 0.0, distance), at(0.0, 0.0, distance * 1.001));
        for (red_at, green_at) in [(near, far), (far, near)] {
            let instances = [thing(1, red, red_at), thing(2, green, green_at)];
            let fog = Fog {
                visibility: 1e6,
                ..Fog::default()
            };
            let picture = stage.shoot(&Frame {
                camera: north(),
                sky: noon(),
                fog,
                instances: &instances,
                ..Frame::default()
            });
            for (x, y) in [(32, 32), (20, 40), (45, 22)] {
                let pixel = picture.pixel(x, y);
                assert_eq!(pixel[0] > pixel[1], red_at == near, "{distance} m: {pixel:?}");
            }
        }
    }
}

#[test]
fn glass_is_drawn_from_the_back_to_the_front() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let red = stage.plate(Vec2::splat(3.0), [220, 20, 20, 150]);
    let blue = stage.plate(Vec2::splat(3.0), [20, 20, 220, 150]);
    let wall = stage.plate(Vec2::splat(9.0), WHITE);
    let mut shoot = |red_at: f64, blue_at: f64, turned: bool| {
        let mut instances = vec![
            thing(1, red, at(0.0, 0.0, red_at)),
            thing(2, blue, at(0.0, 0.0, blue_at)),
            thing(3, wall, at(0.0, 0.0, 20.0)),
        ];
        if turned {
            instances.reverse();
        }
        stage
            .shoot(&Frame {
                camera: north(),
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            })
            .middle()
    };
    let red_first = shoot(5.0, 7.0, false);
    let blue_first = shoot(7.0, 5.0, false);
    assert!(red_first[0] > red_first[2] + 10, "{red_first:?}");
    assert!(blue_first[2] > blue_first[0] + 10, "{blue_first:?}");
    // the order they are given in doesn't matter
    let turned = shoot(5.0, 7.0, true);
    // but for the noise which hides the steps of the colours
    assert!(
        (0..3).all(|channel| (turned[channel] - red_first[channel]).abs() < 3),
        "{turned:?} {red_first:?}"
    );
    // the wall is seen through one pane
    let one = shoot(-5.0, 5.0, false);
    assert!(one[0] > 40 && one[2] > one[0], "{one:?}");
}

/// The ground from above, with a plate which floats over its middle.
fn shadow_scene(settings: Settings) -> Option<Picture> {
    let mut stage = Stage::new((96, 96), settings)?;
    let grey = stage.colour([110, 110, 110, 255]);
    let ground = stage.model("ground", floor(60.0), grey);
    let roof = stage.model("roof", floor(3.0), grey);
    // the camera sees the ground past the plate
    let camera = Camera::looking_at(DVec3::new(0.0, 14.0, -20.0), DVec3::new(0.0, 0.0, 0.0));
    let instances = [
        thing(1, ground, DMat4::IDENTITY),
        thing(2, roof, at(0.0, 5.0, 0.0)),
    ];
    Some(stage.shoot(&Frame {
        camera,
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    }))
}

#[test]
fn things_cast_shadows() {
    let Some(shaded) = shadow_scene(plain_settings()) else {
        return;
    };
    let Some(open) = shadow_scene(Settings {
        shadow_cascades: 0,
        ..plain_settings()
    }) else {
        return;
    };
    shaded.save("shadow");
    let darker: Vec<_> = (0..96 * 96)
        .map(|index| (index % 96, index / 96))
        .filter(|&(x, y)| open.brightness(x, y) > shaded.brightness(x, y) * 3 / 2)
        .collect();
    // a plate of 6 by 6 m, 24 m away, seen at 35 degrees: some 28 x 16 pixels
    assert!(
        (200..900).contains(&darker.len()),
        "{} pixels in the shadow",
        darker.len()
    );
    let middle = darker
        .iter()
        .map(|&(x, y)| Vec2::new(x as f32, y as f32))
        .sum::<Vec2>()
        / darker.len() as f32;
    // the sun is in the south at noon, behind the camera: the shadow lies behind the plate
    assert!((middle.x - 48.0).abs() < 14.0, "{middle}");
}

#[test]
fn nothing_shakes_a_hundred_kilometres_away() {
    // the texels of the maps of the shadows lie elsewhere on the ground there, so their edges may differ
    let settings = Settings {
        shadow_cascades: 0,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((96, 64), settings) else {
        return;
    };
    let models = [RED, GREEN, WHITE].map(|colour| stage.plate(Vec2::new(0.5, 2.0), colour));
    let ground = {
        let white = stage.colour(WHITE);
        stage.model("ground", floor(50.0), white)
    };
    let mut shoot = |origin: DVec3| {
        let place = |x: f64, y: f64, z: f64| DMat4::from_translation(origin + DVec3::new(x, y, z));
        let mut instances: Vec<Instance> = (0..12)
            .map(|index| {
                let (index, turn) = (f64::from(index), DMat4::from_rotation_y(0.3 * f64::from(index)));
                thing(
                    index as u64,
                    models[index as usize % 3],
                    place(index * 0.7 - 4.0, 0.0, 6.0 + index) * turn,
                )
            })
            .collect();
        instances.push(thing(99, ground, place(0.0, -1.5, 0.0)));
        let camera = Camera::looking_at(
            origin + DVec3::new(0.3, 1.0, 0.1),
            origin + DVec3::new(0.0, 0.0, 10.0),
        );
        let fog = Fog {
            level: origin.y,
            ..Fog::default()
        };
        stage.shoot(&Frame {
            camera,
            sky: noon(),
            fog,
            instances: &instances,
            cut: true,
            ..Frame::default()
        })
    };
    let (here, there) = (shoot(DVec3::ZERO), shoot(DVec3::new(102_400.0, 0.0, -65_536.0)));
    assert!(
        here.changed(&there, 2) < 4,
        "{} pixels differ",
        here.changed(&there, 2)
    );
}

#[test]
fn a_wire_far_away_is_never_broken() {
    for anti_aliasing in [AntiAliasing::None, AntiAliasing::Samples(4)] {
        let Some(mut stage) = Stage::new(
            (160, 90),
            Settings {
                anti_aliasing,
                ..plain_settings()
            },
        ) else {
            return;
        };
        for distance in [20.0, 200.0, 800.0] {
            let wires = [Wire {
                from: DVec3::new(distance * 2.0, distance * 0.11, distance),
                to: DVec3::new(-distance * 2.0, distance * 0.23, distance),
                ..Wire::default()
            }];
            let frame = Frame {
                camera: north(),
                sky: noon(),
                ..Frame::default()
            };
            let empty = stage.shoot(&frame);
            let picture = stage.shoot(&Frame {
                wires: &wires,
                ..frame
            });
            // how much darker the picture is along the wire: a wire thinner than a pixel is pale, but the same everywhere
            let columns: Vec<i32> = (4..156)
                .map(|x| {
                    (0..90)
                        .map(|y| (empty.brightness(x, y) - picture.brightness(x, y)).max(0))
                        .sum()
                })
                .collect();
            let (least, most) = (
                columns.iter().min().copied().unwrap_or(0),
                columns.iter().max().copied().unwrap_or(0),
            );
            assert!(
                least > 0 && least * 4 >= most,
                "{distance} m, {anti_aliasing:?}: {least} to {most}"
            );
        }
    }
}

#[test]
fn lamps_light_what_is_near_them() {
    let Some(mut stage) = Stage::new((96, 64), plain_settings()) else {
        return;
    };
    let white = stage.colour(WHITE);
    let ground = stage.model("ground", floor(60.0), white);
    let instances = [thing(1, ground, DMat4::IDENTITY)];
    let camera = Camera::looking_at(DVec3::new(0.0, 12.0, -14.0), DVec3::ZERO);
    let frame = Frame {
        camera,
        sky: night(),
        instances: &instances,
        ..Frame::default()
    };
    let dark = stage.shoot(&frame);
    let green = Lamp {
        position: DVec3::new(0.0, 2.0, 0.0),
        colour: Vec3::new(0.0, 4.0, 0.0),
        range: 8.0,
        ..Lamp::default()
    };
    let lit = stage.shoot(&Frame {
        lamps: &[green],
        ..frame
    });
    lit.save("lamp");
    assert!(dark.brightness(48, 32) < 60, "{:?}", dark.middle());
    assert!(is_green(lit.middle()), "{:?}", lit.middle());
    assert!(
        (lit.brightness(3, 3) - dark.brightness(3, 3)).abs() < 4,
        "the light ends at its range"
    );

    // a cone to the west lights the left half only
    let shape = LampShape::Cone {
        direction: Vec3::new(1.0, -0.6, 0.0),
        inner: 0.3,
        outer: 0.5,
    };
    let cone = stage.shoot(&Frame {
        lamps: &[Lamp { shape, ..green }],
        ..frame
    });
    let (left, right) = (cone.average(0..44, 0..64), cone.average(52..96, 0..64));
    assert!(left > right + 5.0, "{left} {right}");

    // a wall between the lamp and the ground
    let roof = stage.model("roof", floor(0.8), white);
    let mut with_roof = instances.to_vec();
    with_roof.push(thing(2, roof, at(0.0, 1.0, 0.0)));
    let shape = LampShape::Cone {
        direction: Vec3::NEG_Y,
        inner: 0.9,
        outer: 1.0,
    };
    let mut covered = |shadows: bool| {
        stage.shoot(&Frame {
            instances: &with_roof,
            lamps: &[Lamp {
                shape,
                shadows,
                ..green
            }],
            ..frame
        })
    };
    let (open, shaded) = (covered(false), covered(true));
    assert!(
        open.changed(&shaded, 20) > 60,
        "{} pixels in the shadow of the lamp",
        open.changed(&shaded, 20)
    );
}

#[test]
fn hundreds_of_lamps_light_their_own_places() {
    let Some(mut stage) = Stage::new(
        (128, 128),
        Settings {
            lamps: 400,
            ..plain_settings()
        },
    ) else {
        return;
    };
    let white = stage.colour(WHITE);
    let ground = stage.model("ground", floor(100.0), white);
    let instances = [thing(1, ground, DMat4::IDENTITY)];
    let colours = [Vec3::X, Vec3::Y, Vec3::Z];
    let lamps: Vec<Lamp> = (0..400)
        .map(|index| Lamp {
            position: DVec3::new(
                f64::from(index % 20) * 8.0 - 76.0,
                1.0,
                f64::from(index / 20) * 8.0 - 76.0,
            ),
            colour: colours[(index % 20 + index / 20) as usize % 3] * 3.0,
            range: 5.0,
            ..Lamp::default()
        })
        .collect();
    let camera = Camera::looking_at(DVec3::new(0.0, 193.0, 0.0), DVec3::ZERO);
    let picture = stage.shoot(&Frame {
        camera,
        sky: night(),
        lamps: &lamps,
        instances: &instances,
        ..Frame::default()
    });
    picture.save("lamps");
    let mut wrong = 0;
    for (index, lamp) in lamps.iter().enumerate() {
        // from straight above, with north on top: 160 m are 128 pixels
        let (x, y) = (64.0 - lamp.position.x * 0.8, 64.0 - lamp.position.z * 0.8);
        let pixel = picture.pixel(x as usize, y as usize);
        let channel = (index % 20 + index / 20) % 3;
        wrong += usize::from((0..3).any(|other| other != channel && pixel[other] * 3 > pixel[channel] * 2));
    }
    assert_eq!(wrong, 0, "of 400 lamps");
}

#[test]
fn fog_hides_far_things() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let red = stage.plate(Vec2::splat(100.0), RED);
    let instances = [thing(1, red, at(0.0, 0.0, 400.0))];
    let mut shoot = |visibility: f32| {
        let fog = Fog {
            visibility,
            ..Fog::default()
        };
        stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            fog,
            instances: &instances,
            ..Frame::default()
        })
    };
    let (clear, thin, thick) = (shoot(1e6), shoot(1500.0), shoot(200.0));
    assert!(is_red(clear.middle()), "{:?}", clear.middle());
    let contrast = |picture: &Picture| {
        let (plate, beside) = (picture.pixel(32, 31), picture.pixel(62, 31));
        (0..3)
            .map(|channel| (plate[channel] - beside[channel]).abs())
            .sum::<i32>()
    };
    let all = [&clear, &thin, &thick].map(contrast);
    assert!(all[0] > all[1] * 3 / 2 && all[1] > all[2] + 20, "{all:?}");
    // nothing is left of the plate at twice the visibility: it has the colour of the sky at the horizon beside it
    assert!(all[2] < 24, "{all:?}");
}

#[test]
fn the_sky_goes_with_the_time() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let up = Camera::looking_at(DVec3::ZERO, DVec3::new(0.3, 1.0, 0.0));
    let day = stage.shoot(&Frame {
        camera: up,
        sky: noon(),
        ..Frame::default()
    });
    let dark = stage.shoot(&Frame {
        camera: up,
        sky: night(),
        ..Frame::default()
    });
    let (blue, black) = (day.middle(), dark.middle());
    assert!(blue[2] > blue[0] + 20 && blue[2] > 120, "{blue:?}");
    assert!(black.iter().sum::<i32>() < 60, "{black:?}");
    let covered = sky::Sky {
        overcast: 1.0,
        ..noon()
    };
    let grey = stage
        .shoot(&Frame {
            camera: up,
            sky: covered,
            ..Frame::default()
        })
        .middle();
    assert!((grey[2] - grey[0]).abs() < 25, "{grey:?}");

    // the sun is where the ephemeris has it, and it is the brightest thing in the sky
    let sun = noon().bodies().sun.direction.as_dvec3();
    let at_sun = Camera {
        fov: 0.1,
        ..Camera::looking_at(DVec3::ZERO, sun)
    };
    let disc = stage.shoot(&Frame {
        camera: at_sun,
        sky: noon(),
        ..Frame::default()
    });
    disc.save("sun");
    assert!(disc.brightness(32, 32) > 740, "{:?}", disc.middle());
    assert!(
        disc.brightness(32, 32) > disc.brightness(2, 2),
        "{:?}",
        disc.pixel(2, 2)
    );

    // stars: single bright pixels in the night
    let camera = Camera { fov: 1.2, ..up };
    let with = stage.shoot(&Frame {
        camera,
        sky: night(),
        ..Frame::default()
    });
    stage.renderer.set_settings(Settings {
        stars: 0,
        ..plain_settings()
    });
    let without = stage.shoot(&Frame {
        camera,
        sky: night(),
        ..Frame::default()
    });
    assert!(
        with.changed(&without, 8) > 5,
        "{} pixels with stars",
        with.changed(&without, 8)
    );
}

#[test]
fn the_moon_is_seen_where_it_is() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    // the night of a full moon
    let sky = sky::Sky {
        moment: sky::Moment {
            year: 2024,
            month: 1,
            day: 25,
            hours: 22.0,
        },
        ..sky::Sky::default()
    };
    let moon = sky.bodies().moon.direction.as_dvec3();
    let camera = Camera {
        fov: 0.2,
        ..Camera::looking_at(DVec3::ZERO, moon)
    };
    let picture = stage.shoot(&Frame {
        camera,
        sky,
        ..Frame::default()
    });
    picture.save("moon");
    assert!(
        picture.brightness(32, 32) > picture.brightness(2, 2) * 3 / 2,
        "{:?} {:?}",
        picture.middle(),
        picture.pixel(2, 2)
    );
}

#[test]
fn snow_lies_on_top_and_water_darkens() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let brown = stage.colour([90, 60, 30, 255]);
    let ground = stage.model("ground", floor(40.0), brown);
    let wall = stage.model("wall", plate(Vec2::new(4.0, 4.0)), brown);
    let instances = [
        thing(1, ground, at(0.0, -2.0, 0.0)),
        thing(2, wall, at(0.0, 2.0, 12.0)),
    ];
    let mut shoot = |weather: Weather<'_>, sheltered: bool| {
        let instances = instances.clone().map(|instance| Instance {
            place: if sheltered {
                Surrounding::Inside
            } else {
                Surrounding::Open
            },
            ..instance
        });
        stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            weather,
            instances: &instances,
            ..Frame::default()
        })
    };
    let dry = shoot(Weather::default(), false);
    let snow = Weather {
        snow_cover: 1.0,
        ..Weather::default()
    };
    let white = shoot(snow, false);
    assert!(
        white.brightness(32, 58) > dry.brightness(32, 58) * 3 / 2,
        "{:?} {:?}",
        white.pixel(32, 58),
        dry.pixel(32, 58)
    );
    assert!(
        (white.brightness(32, 22) - dry.brightness(32, 22)).abs() < 30,
        "none lies on the wall"
    );
    let inside = shoot(snow, true);
    let dry_inside = shoot(Weather::default(), true);
    assert!(inside.changed(&dry_inside, 4) < 5, "none lies inside");
    let wet = shoot(
        Weather {
            wetness: 1.0,
            ..Weather::default()
        },
        false,
    );
    assert!(wet.changed(&dry, 4) > 300, "the ground is wet");
}

#[test]
fn rain_falls_but_not_in_the_cab() {
    let Some(mut stage) = Stage::new(
        (128, 128),
        Settings {
            precipitation: 20_000,
            ..plain_settings()
        },
    ) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(30.0), [30, 30, 30, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 15.0))];
    let covered = sky::Sky {
        overcast: 1.5,
        ..noon()
    };
    let frame = Frame {
        camera: north(),
        sky: covered,
        instances: &instances,
        ..Frame::default()
    };
    let dry = stage.shoot(&frame);
    for falling in [
        Weather {
            rain: 1.0,
            ..Weather::default()
        },
        Weather {
            snow: 1.0,
            ..Weather::default()
        },
    ] {
        let wet = stage.shoot(&Frame {
            weather: falling,
            ..frame
        });
        wet.save(if falling.rain > 0.0 { "rain" } else { "snow" });
        assert!(wet.changed(&dry, 6) > 100, "{} pixels", wet.changed(&dry, 6));
        // a hall over everything up to the wall
        let hall = frame::Shelter {
            centre: DVec3::ZERO,
            rotation: glam::DQuat::IDENTITY,
            half: Vec3::splat(60.0),
        };
        let under = stage.shoot(&Frame {
            weather: Weather {
                dry: &[hall],
                ..falling
            },
            ..frame
        });
        assert!(under.changed(&dry, 6) < 5, "{} pixels", under.changed(&dry, 6));
    }
}

#[test]
fn a_tunnel_takes_the_light() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let white = stage.plate(Vec2::splat(9.0), WHITE);
    let instances = [thing(1, white, at(0.0, 0.0, 10.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    let open = stage.shoot(&frame).middle();
    let tunnel = stage
        .shoot(&Frame {
            shade: Shade { sun: 0.0, sky: 0.05 },
            ..frame
        })
        .middle();
    assert!(tunnel[0] * 3 < open[0], "{tunnel:?} {open:?}");
}

/// A model of the crate for models with a plate near, another one far, and a lamp glass which may shine.
fn model_with_levels() -> rsz_model::Model {
    use rsz_model::{Geometry, Kind, Model, Passes, Submodel, Vertex};
    let mesh = |shift: f32, normal: Vec3| {
        let corner = |x: f32, y: f32| Vertex {
            position: Vec3::new(x + shift, y, 0.0),
            normal,
            uv: Vec2::ZERO,
            tangent: glam::Vec4::new(1.0, 0.0, 0.0, 1.0),
        };
        let square = [
            corner(1.0, -1.0),
            corner(-1.0, -1.0),
            corner(-1.0, 1.0),
            corner(1.0, -1.0),
            corner(-1.0, 1.0),
            corner(1.0, 1.0),
        ];
        Kind::Mesh(Geometry::new(square.to_vec(), None).expect("a square"))
    };
    let mut model = Model::default();
    let mut add = |name: &str, shift: f32, colour: Vec3, range: (f32, f32)| {
        let mut submodel = Submodel::new(name, mesh(shift, Vec3::NEG_Z));
        submodel.passes = Passes::Opaque;
        submodel.diffuse = colour;
        (submodel.min_distance_squared, submodel.max_distance_squared) =
            (range.0 * range.0, range.1 * range.1);
        model.add(None, submodel);
    };
    add("near", 0.0, Vec3::X, (0.0, 50.0));
    add("far", 0.0, Vec3::Y, (50.0, 1000.0));
    add("lamp", 2.0, Vec3::ONE, (0.0, 1000.0));
    model
}

#[test]
fn levels_of_detail_change_with_the_distance() {
    let Some(mut stage) = Stage::new((256, 256), plain_settings()) else {
        return;
    };
    let prepared = PreparedModel::new(
        &model_with_levels(),
        &material::ModelMaterials::default(),
        &PrepareOptions::default(),
    );
    let model = stage.supply("levels", prepared);
    let mut shoot = |distance: f64, detail: f32| {
        stage.renderer.set_settings(Settings {
            detail_distance: detail,
            ..plain_settings()
        });
        let instances = [thing(1, model, at(0.0, 0.0, distance))];
        stage
            .shoot(&Frame {
                camera: north(),
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            })
            .middle()
    };
    assert!(is_red(shoot(20.0, 1.0)), "{:?}", shoot(20.0, 1.0));
    assert!(is_green(shoot(80.0, 1.0)), "{:?}", shoot(80.0, 1.0));
    assert!(
        is_red(shoot(80.0, 2.0)),
        "with twice the distances the near one is still there"
    );
    let sky = shoot(1200.0, 1.0);
    assert!(!is_green(sky) && !is_red(sky), "too far for all: {sky:?}");
}

#[test]
fn submodels_are_hidden_moved_and_lit() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let prepared = PreparedModel::new(
        &model_with_levels(),
        &material::ModelMaterials::default(),
        &PrepareOptions::default(),
    );
    let model = stage.supply("states", prepared);
    let mut shoot = |sky, states: Vec<SubmodelState>, pose: Option<Vec<glam::Mat4>>| {
        let instance = Instance {
            states: Arc::from(states),
            pose: pose.map(Arc::from),
            ..Instance::new(1, model, at(0.0, 0.0, 10.0))
        };
        stage.shoot(&Frame {
            camera: north(),
            sky,
            instances: &[instance],
            ..Frame::default()
        })
    };
    let (body, lamp) = ((32, 32), (32 - 15, 32));
    let day = shoot(noon(), vec![], None);
    assert!(is_red(day.pixel(body.0, body.1)));
    let hidden = shoot(
        noon(),
        vec![SubmodelState {
            submodel: 0,
            visible: Some(false),
            ..Default::default()
        }],
        None,
    );
    assert!(
        !is_red(hidden.pixel(body.0, body.1)),
        "{:?}",
        hidden.pixel(body.0, body.1)
    );
    let painted = shoot(
        noon(),
        vec![SubmodelState {
            submodel: 0,
            colour: Some(Vec3::Z),
            ..Default::default()
        }],
        None,
    );
    assert!(
        is_blue(painted.pixel(body.0, body.1)),
        "{:?}",
        painted.pixel(body.0, body.1)
    );

    let shining = SubmodelState {
        submodel: 2,
        emission: Some(1.0),
        ..Default::default()
    };
    let (off, on) = (shoot(night(), vec![], None), shoot(night(), vec![shining], None));
    assert!(
        on.brightness(lamp.0, lamp.1) > off.brightness(lamp.0, lamp.1) + 200,
        "the lamp shines at night"
    );
    assert!(
        on.brightness(body.0, body.1) < 100,
        "and only the lamp: {:?}",
        on.pixel(body.0, body.1)
    );

    let up = glam::Mat4::from_translation(Vec3::Y * 2.5);
    let moved = shoot(
        noon(),
        vec![],
        Some(vec![up, glam::Mat4::IDENTITY, glam::Mat4::IDENTITY]),
    );
    assert!(
        !is_red(moved.pixel(32, 32)) && is_red(moved.pixel(32, 32 - 19)),
        "{:?}",
        moved.pixel(32, 32 - 19)
    );
}
