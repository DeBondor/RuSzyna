// SPDX-License-Identifier: MPL-2.0
//! Draws the sky, the fog and what falls from the clouds, and looks at the pixels.

mod common;

use common::*;
use glam::{DVec3, Vec2, Vec3};
use rsz_render::frame::{Fog, Instance, Shade, Surrounding, Weather};
use rsz_render::*;

const RED: [u8; 4] = [200, 20, 20, 255];
const WHITE: [u8; 4] = [230, 230, 230, 255];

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

#[test]
fn a_june_night_is_dark_and_not_orange() {
    // half past eleven in the evening of a summer day in Poland, the sun 13 degrees under the horizon, and the dusk before it
    let Some(mut stage) = Stage::new(
        (160, 90),
        Settings {
            auto_exposure: true,
            ..plain_settings()
        },
    ) else {
        return;
    };
    let ground = stage.colour([110, 120, 90, 255]);
    let ground = stage.model("ground", floor(4000.0), ground);
    let instances = [thing(1, ground, at(0.0, -2.0, 0.0))];
    let mut before = f32::MAX;
    for hours in [18.5, 19.5, 20.5, 21.5, 22.7] {
        let mut sky = noon();
        sky.moment.hours = hours;
        let elevation = sky.bodies().sun.elevation;
        let picture = stage.shoot(&Frame {
            camera: Camera {
                fov: 1.0,
                ..Camera::looking_at(DVec3::ZERO, DVec3::new(0.5, 0.15, 1.0))
            },
            sky,
            instances: &instances,
            ..Frame::default()
        });
        picture.save(&format!("dusk {hours}"));
        let (low, high) = (picture.average(0..160, 46..52), picture.average(0..160, 0..10));
        let middle = picture.pixel(80, 48);
        println!("{hours} h, sun at {elevation:.1}: horizon {low:.0} {middle:?}, above {high:.0}");
        assert!(low <= before + 1.0, "it gets darker: {low} after {before}");
        before = low;
        if elevation < -12.0 {
            assert!(
                low < 200.0 && high < 80.0,
                "{hours}: {low} at the horizon, {high} above"
            );
            assert!(low > high * 1.5, "the last glow is still seen");
        }
    }
}
