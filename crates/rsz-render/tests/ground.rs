// SPDX-License-Identifier: MPL-2.0
//! What lies on the ground and on things: src/ground.

mod common;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod installation;
#[path = "ground/scene.rs"]
mod scene;

use common::*;
use glam::{DVec3, Vec2, Vec3};
use rsz_render::frame::{Instance, Weather};
use rsz_render::ground::*;
use rsz_render::mesh::MeshVertex;
use rsz_render::*;
use scene::*;

#[test]
fn more_snow_covers_more_of_the_ground() {
    let Some(mut stage) = Stage::new((160, 90), plain_settings()) else {
        return;
    };
    let soil = stage.colour([90, 70, 50, 255]);
    let ground = stage.model("ground", floor(60.0), soil);
    let wall = stage.plate(Vec2::new(3.0, 1.0), [90, 70, 50, 255]);
    let instances = [
        thing(1, ground, at(0.0, 0.0, 0.0)),
        thing(2, wall, at(0.0, 1.0, 14.0)),
    ];
    let camera = Camera::looking_at(DVec3::new(0.0, 6.0, 0.0), DVec3::new(0.0, 0.0, 14.0));
    let mut white = |snow_cover| {
        let picture = stage.shoot(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            weather: Weather {
                snow_cover,
                ..Weather::default()
            },
            ..Frame::default()
        });
        picture.save(&format!("snow cover {snow_cover}"));
        // snow is a little blue, the soil is brown
        let is_white = |[r, g, b]: [i32; 3]| r > 90 && b + 12 > g && b + 25 > r;
        let below = (40..90).flat_map(|y| (0..160).map(move |x| (x, y)));
        below.filter(|&(x, y)| is_white(picture.pixel(x, y))).count()
    };
    let covers = [0.0, 0.3, 0.6, 1.0].map(&mut white);
    assert_eq!(covers[0], 0, "{covers:?}");
    assert!(covers.is_sorted(), "{covers:?}");
    assert!(covers[1] < 6000 && covers[3] > 6000, "{covers:?}");
    assert!(covers[3] < 8000, "the wall stays bare: {covers:?}");
}

/// Plain settings with these effects as the best cards have them.
fn settings() -> Settings {
    Settings {
        ground: GroundSettings::default(),
        ..plain_settings()
    }
}

/// Looks straight down on a place of the yard from 20 m and gives how high the picture is there and around, over [`HERE`].
struct Plumb {
    stage: Stage,
    yard: Yard,
}

const SIDE: usize = 128;

impl Plumb {
    fn new() -> Option<Self> {
        let mut stage = Stage::new((SIDE as u32, SIDE as u32), settings())?;
        let yard = yard(&mut stage);
        Some(Self { stage, yard })
    }

    fn above(x: f64, z: f64) -> Camera {
        Camera {
            fov: 0.4,
            ..from_to([x, 20.0, z], [x, 0.0, z])
        }
    }

    fn draw(&mut self, camera: Camera, ground: GroundInput<'_>) {
        self.stage.shoot(&Frame {
            camera,
            sky: winter(),
            ground: GroundInput {
                ways: &self.yard.ways,
                ..ground
            },
            ..Frame::default()
        });
    }

    /// Heights of the pixels of the last frame, metres.
    fn heights(&self) -> Vec<f64> {
        let pictures = self.stage.renderer.pictures().expect("a frame was drawn");
        let bytes = self.stage.layer(pictures.depth, 4);
        let depths = bytes.as_chunks::<4>().0;
        depths
            .iter()
            .map(|bytes| 20.0 - 0.1 / f64::from(f32::from_le_bytes(*bytes)))
            .collect()
    }

    fn height(&mut self, x: f64, z: f64, ground: GroundInput<'_>) -> f64 {
        self.draw(Self::above(x, z), ground);
        self.heights()[SIDE * SIDE / 2 + SIDE / 2]
    }
}

fn lying(snow: Snow) -> GroundInput<'static> {
    GroundInput {
        snow: Some(snow),
        ..GroundInput::default()
    }
}

fn even(depth: f32) -> GroundInput<'static> {
    lying(Snow {
        depth,
        ..Snow::default()
    })
}

#[test]
fn snow_lies_as_deep_as_it_is_said_but_not_under_roofs_nor_on_rails() {
    let Some(mut yard) = Plumb::new() else { return };
    let mut deep = |x, z, depth| yard.height(x, z, even(depth)) - yard.height(x, z, GroundInput::default());
    let open = deep(-24.0, 0.0, 0.2);
    assert!((open - 0.2).abs() < 0.03, "{open}");
    let roof = deep(-15.5, 10.0, 0.2);
    assert!((roof - 0.2).abs() < 0.03, "on the roof {roof}");
    // between the sleepers the bed is filled up to 3 cm under the heads of the rails, whatever fell
    let bed = deep(0.0, 0.3, 0.4);
    assert!(
        (bed - f64::from(RAIL - 0.03)).abs() < 0.02,
        "between the rails {bed}"
    );
    let rail = deep(0.7525, 0.3, 0.4);
    assert!(rail.abs() < 0.01, "on the rail {rail}");
    let road = deep(-7.5, 0.0, 0.4);
    assert!(road.abs() < 0.06, "on the road {road}");
}

#[test]
fn a_track_nobody_clears_is_buried() {
    let Some(mut yard) = Plumb::new() else { return };
    let bare = yard.height(0.7525, 0.3, GroundInput::default());
    for (snow, buried) in [(0.05, false), (0.35, true)] {
        yard.yard.ways[0].snow = Some(snow);
        let over = yard.height(0.7525, 0.3, even(0.4)) - bare;
        assert_eq!(over > 0.05, buried, "{snow} m came onto it: {over}");
    }
}

#[test]
fn the_wind_lays_the_snow_behind_what_stands_in_its_way() {
    let Some(mut yard) = Plumb::new() else { return };
    // the wind blows to the east, over the barrier onto the track
    let snow = |wind: Vec2| {
        lying(Snow {
            depth: 0.2,
            drift: 1.0,
            drift_wind: wind,
            ..Snow::default()
        })
    };
    let (lee, luff) = ((9.0, 27.0), (-40.0, 27.0));
    let ground = yard.height(lee.0, lee.1, GroundInput::default());
    let behind = yard.height(lee.0, lee.1, snow(Vec2::new(10.0, 0.0))) - ground;
    let calm = yard.height(lee.0, lee.1, snow(Vec2::ZERO)) - ground;
    assert!(
        behind > 2.0 * calm,
        "{behind} m behind the wall, {calm} m in a calm"
    );
    let ground = yard.height(luff.0, luff.1, GroundInput::default());
    let open = yard.height(luff.0, luff.1, snow(Vec2::new(10.0, 0.0))) - ground;
    assert!(open < 0.2 && open > 0.05, "open ground gives some away: {open}");
}

#[test]
fn a_map_made_on_the_way_is_that_made_at_once() {
    let Some(mut yard) = Plumb::new() else { return };
    let snow = lying(Snow {
        drift_wind: Vec2::new(10.0, 0.0),
        ..drifted(0.2)
    });
    let ways = yard.yard.ways.clone();
    // 90 m to the north in steps of 1 m, which takes several maps, and then a while for the last one
    for step in 0..110 {
        yard.stage.draw(&Frame {
            camera: Plumb::above(9.0, f64::from(step.min(90)) - 63.0),
            sky: winter(),
            cut: step == 0,
            ground: GroundInput { ways: &ways, ..snow },
            ..Frame::default()
        });
    }
    let on_the_way = yard.heights();
    yard.draw(Plumb::above(9.0, 27.0), snow);
    let at_once = yard.heights();
    let apart = on_the_way
        .iter()
        .zip(&at_once)
        .map(|(a, b)| (a - b).abs())
        .sum::<f64>()
        / at_once.len() as f64;
    assert!(apart < 0.01, "{apart} m on average");
}

#[test]
fn a_plough_clears_the_way_until_new_snow_falls() {
    let Some(mut yard) = Plumb::new() else { return };
    let (x, z) = (-24.0, 0.0);
    let place = |z: f64| HERE + DVec3::new(x, 0.0, z);
    let marks = [Mark {
        from: place(-10.0),
        to: place(10.0),
        half_width: 1.0,
        kind: MarkKind::Plough,
    }];
    let bare = yard.height(x, z, GroundInput::default());
    let mut snow = Snow {
        depth: 0.2,
        brought: 0.2,
        ..Snow::default()
    };
    let ploughed = GroundInput {
        marks: &marks,
        ..lying(snow)
    };
    let cleared = yard.height(x, z, ploughed) - bare;
    assert!(cleared < 0.03, "{cleared}");
    // it is still there when the camera has been far away
    yard.height(140.0, 100.0, lying(snow));
    let later = yard.height(x, z, lying(snow)) - bare;
    assert!(later < 0.03, "{later}");
    // 6 cm more, which do not fill it yet, then a lot
    snow.brought += 0.06;
    yard.draw(Plumb::above(x, z), lying(snow));
    let mut white = yard.stage.read();
    let (inside, outside) = (white.average(60..68, 60..68), white.average(2..8, 60..68));
    assert!(
        (inside - outside).abs() < 90.0,
        "{inside} {outside}: snow lies on it again"
    );
    snow.brought += 0.3;
    yard.draw(Plumb::above(x, z), lying(snow));
    white = yard.stage.read();
    let full = yard.heights()[SIDE * SIDE / 2 + SIDE / 2] - bare;
    assert!((full - 0.2).abs() < 0.03, "{full}");
    let (inside, outside) = (white.average(60..68, 60..68), white.average(2..8, 60..68));
    assert!(
        (inside - outside).abs() < 12.0,
        "{inside} {outside}: nothing is left of it"
    );
}

#[test]
fn feet_leave_marks() {
    let Some(mut stage) = Stage::new((320, 180), settings()) else {
        return;
    };
    let yard = yard(&mut stage);
    let marks = marks_in_the_yard();
    let mut shoot = |marks| {
        stage.shoot(&Frame {
            camera: from_to([-3.4, 1.6, -3.2], [-3.4, 0.1, -0.6]),
            sky: winter(),
            ground: GroundInput {
                ways: &yard.ways,
                marks,
                ..even(0.18)
            },
            ..Frame::default()
        })
    };
    let without = shoot(&[]);
    let with = shoot(&marks);
    let changed = without.changed(&with, 25);
    assert!(changed > 500, "{changed} pixels");
}

fn wet(film: f32, standing: f32) -> GroundInput<'static> {
    GroundInput {
        water: Some(SurfaceWater {
            film,
            standing: Some(standing),
            ice: 0.0,
        }),
        ..GroundInput::default()
    }
}

#[test]
fn puddles_stand_on_the_road_and_not_under_the_roof() {
    let Some(mut stage) = Stage::new((320, 180), settings()) else {
        return;
    };
    let yard = yard(&mut stage);
    let mut shoot = |camera, rain, ground: GroundInput<'_>| {
        stage.shoot(&Frame {
            camera,
            sky: noon(),
            weather: Weather {
                rain,
                ..Weather::default()
            },
            ground: GroundInput {
                ways: &yard.ways,
                ..ground
            },
            ..Frame::default()
        })
    };
    let road = from_to([-7.5, 1.7, -8.0], [-7.5, 0.0, 6.0]);
    let bright = |picture: &Picture| {
        (100..180)
            .flat_map(|y| (110..210).map(move |x| (x, y)))
            .filter(|&(x, y)| picture.brightness(x, y) > 330)
            .count()
    };
    let puddles = [0.0, 0.3, 0.6, 1.0].map(|standing| bright(&shoot(road, 0.0, wet(0.05, standing))));
    assert!(puddles[0] == 0 && puddles.is_sorted(), "{puddles:?}");
    assert!(puddles[3] > 300 && puddles[3] < 7000, "{puddles:?}");
    // from below the roof the ground there is as dry as ever, the ground before it is not
    let under = Camera {
        fov: 0.5,
        ..from_to([-15.5, 2.5, 7.0], [-15.5, 0.0, 10.0])
    };
    let (dry, soaked) = (
        shoot(under, 0.0, GroundInput::default()),
        shoot(under, 0.0, wet(1.0, 1.0)),
    );
    assert!(dry.changed(&soaked, 3) < 60, "{} pixels", dry.changed(&soaked, 3));
    let open = from_to([-26.0, 2.5, 7.0], [-26.0, 0.0, 10.0]);
    let (dry, soaked) = (
        shoot(open, 0.0, GroundInput::default()),
        shoot(open, 0.0, wet(1.0, 1.0)),
    );
    assert!(
        dry.changed(&soaked, 10) > 30_000,
        "{} pixels",
        dry.changed(&soaked, 10)
    );
}

#[test]
fn what_dries_gets_smaller_from_its_edges() {
    let Some(mut stage) = Stage::new((160, 160), settings()) else {
        return;
    };
    let yard = yard(&mut stage);
    let mut shoot = |film| {
        stage.shoot(&Frame {
            camera: from_to([-7.5, 9.0, 0.0], [-7.5, 0.0, 0.0]),
            sky: noon(),
            ground: GroundInput {
                ways: &yard.ways,
                ..wet(film, 0.0)
            },
            ..Frame::default()
        })
    };
    let dry = shoot(0.0);
    let dark: Vec<Vec<bool>> = [0.75, 0.5, 0.25]
        .map(|film| {
            let picture = shoot(film);
            (0..160 * 160)
                .map(|index| {
                    let (x, y) = (index % 160, index / 160);
                    let (now, before) = (picture.pixel(x, y), dry.pixel(x, y));
                    (0..3).any(|channel| (now[channel] - before[channel]).abs() > 3)
                })
                .collect()
        })
        .to_vec();
    let counts: Vec<usize> = dark
        .iter()
        .map(|picture| picture.iter().filter(|wet| **wet).count())
        .collect();
    assert!(
        counts[0] > counts[1] && counts[1] > counts[2] && counts[2] > 100,
        "{counts:?}"
    );
    // what is wet now was wet before: patches shrink and never wander
    for pair in dark.windows(2) {
        let new = pair[0]
            .iter()
            .zip(&pair[1])
            .filter(|(before, now)| **now && !**before);
        assert!(new.count() < 300, "{counts:?}");
    }
}

#[test]
fn rain_draws_rings_in_puddles() {
    let Some(mut stage) = Stage::new((320, 180), settings()) else {
        return;
    };
    let yard = yard(&mut stage);
    let mut moved = |rain| {
        let frame = |time| Frame {
            camera: Camera {
                fov: 0.5,
                ..from_to([-7.5, 0.9, -1.5], [-7.5, 0.0, 1.0])
            },
            sky: noon(),
            time,
            weather: Weather {
                rain,
                ..Weather::default()
            },
            ground: GroundInput {
                ways: &yard.ways,
                ..wet(1.0, 1.0)
            },
            ..Frame::default()
        };
        // no drops in the air
        stage.renderer.set_settings(Settings {
            precipitation: 0,
            ..settings()
        });
        let first = stage.shoot(&frame(0.0));
        stage.time += 0.2;
        first.changed(&stage.shoot(&frame(0.0)), 4)
    };
    assert_eq!(moved(0.0), 0);
    let rings = moved(1.0);
    assert!(rings > 100, "{rings}");
}

#[test]
fn a_lake_hides_its_bottom_the_more_the_deeper_it_is() {
    let Some(mut stage) = Stage::new((320, 180), settings()) else {
        return;
    };
    let water = lake(&mut stage);
    let mut shoot = |instances: &[Instance]| {
        stage.shoot(&Frame {
            camera: from_to([0.0, 14.0, -12.0], [0.0, 0.0, 6.0]),
            sky: noon(),
            instances,
            ..Frame::default()
        })
    };
    let (bottom, picture) = (shoot(&[]), shoot(&[water]));
    // how much of the pattern of the bottom is left in rows from the bank to the deep
    let pattern = |picture: &Picture, y: usize| {
        (1..320)
            .map(|x| (picture.brightness(x, y) - picture.brightness(x - 1, y)).abs())
            .sum::<i32>() as f32
    };
    let left = [170, 110, 60, 20].map(|y| pattern(&picture, y) / pattern(&bottom, y));
    assert!((left[0] - 1.0).abs() < 0.1, "the bank is dry: {left:?}");
    assert!(left[1] < 0.9 && left[2] < left[1] && left[3] < 0.5, "{left:?}");
    // blue and green are left of the light, red is not
    let [r, g, b] = picture.pixel(160, 30);
    assert!(g > r && b > r, "{r} {g} {b}");
}

#[test]
fn snow_moves_with_the_ground_and_not_by_itself() {
    let Some(mut stage) = Stage::new((160, 90), settings()) else {
        return;
    };
    let yard = yard(&mut stage);
    let mut motion = |ground: GroundInput<'_>| {
        for step in 0..3 {
            let mut camera = from_to([-24.0, 2.0, 0.0], [-24.0, 0.0, 8.0]);
            camera.position.x += f64::from(step) * 0.1;
            stage.draw(&Frame {
                camera,
                sky: winter(),
                cut: step == 0,
                ground: GroundInput {
                    ways: &yard.ways,
                    ..ground
                },
                ..Frame::default()
            });
        }
        stage.motion(80, 60)
    };
    let (bare, snow) = (motion(GroundInput::default()), motion(even(0.05)));
    assert!(bare.length() > 0.003, "{bare}");
    // the snow is 5 cm nearer to a camera 2 m high
    assert!((snow - bare).length() < bare.length() * 0.06, "{bare} {snow}");
}

#[test]
fn it_is_not_seen_that_the_effects_are_there_when_nobody_asks() {
    let Some(mut stage) = Stage::new((160, 90), plain_settings()) else {
        return;
    };
    let _yard = yard(&mut stage);
    let weather = Weather {
        snow_cover: 0.5,
        wetness: 0.7,
        ..Weather::default()
    };
    let frame = Frame {
        camera: over_the_yard(),
        sky: winter(),
        weather,
        ..Frame::default()
    };
    let plain = stage.shoot(&frame);
    stage.renderer.set_settings(settings());
    let there = stage.shoot(&frame);
    assert!(plain.changed(&there, 1) < 20, "{}", plain.changed(&there, 1));
}

#[test]
fn everything_works_with_every_level_and_kind_of_anti_aliasing() {
    let Some(mut stage) = Stage::new((160, 90), settings()) else {
        return;
    };
    let yard = yard(&mut stage);
    let marks = marks_in_the_yard();
    let mut whites = Vec::new();
    for (quality, anti_aliasing) in [
        (Quality::Medium, AntiAliasing::None),
        (Quality::High, AntiAliasing::Samples(4)),
        (Quality::Ultra, AntiAliasing::Temporal),
    ] {
        stage.renderer.set_settings(Settings {
            anti_aliasing,
            surface_targets: anti_aliasing != AntiAliasing::None,
            ground: GroundSettings::of(quality),
            ..plain_settings()
        });
        let picture = stage.shoot(&Frame {
            camera: over_the_yard(),
            sky: winter(),
            ground: GroundInput {
                ways: &yard.ways,
                marks: &marks,
                ..lying(drifted(0.2))
            },
            ..Frame::default()
        });
        whites.push(picture.average(0..160, 40..90));
    }
    let (least, most) = whites
        .iter()
        .fold((f32::MAX, 0.0_f32), |(a, b), &white| (a.min(white), b.max(white)));
    assert!(most - least < most * 0.06, "{whites:?}");
}

/// Pictures to look at, of everything there is. They are drawn only for somebody who wants them.
#[test]
fn pictures() {
    if std::env::var_os("RSZ_RENDER_PICTURES").is_none() {
        return;
    }
    let settings = Settings {
        upload_bytes: 1 << 30,
        ..Settings::default()
    };
    let Some(mut stage) = Stage::new((1280, 720), settings) else {
        return;
    };
    let yard = yard(&mut stage);
    let shoot =
        |stage: &mut Stage, name: &str, camera: Camera, weather: Weather<'_>, ground: GroundInput<'_>| {
            let frame = Frame {
                camera,
                sky: winter(),
                instances: &yard.instances,
                weather,
                ground: GroundInput {
                    ways: &yard.ways,
                    ..ground
                },
                ..Frame::default()
            };
            stage.shoot(&frame).save(name);
        };
    let still = Weather::default();
    let snow = |snow| GroundInput {
        snow: Some(snow),
        ..GroundInput::default()
    };
    shoot(
        &mut stage,
        "yard bare",
        over_the_yard(),
        still,
        GroundInput::default(),
    );
    for (name, depth) in [("1 cm", 0.01), ("4 cm", 0.04), ("20 cm", 0.2)] {
        let lying = Snow {
            depth,
            ..Snow::default()
        };
        shoot(
            &mut stage,
            &format!("yard {name}"),
            over_the_yard(),
            still,
            snow(lying),
        );
    }
    shoot(
        &mut stage,
        "yard drifts",
        over_the_yard(),
        still,
        snow(drifted(0.25)),
    );
    let side = from_to([-9.0, 2.0, 0.0], [-15.0, 0.6, 14.0]);
    shoot(&mut stage, "yard roof", side, still, snow(drifted(0.25)));
    let water = |film, standing, ice| GroundInput {
        water: Some(SurfaceWater {
            film,
            standing: Some(standing),
            ice,
        }),
        ..GroundInput::default()
    };
    let rain = Weather {
        rain: 0.6,
        ..Weather::default()
    };
    let road = from_to([-7.5, 1.7, -8.0], [-8.0, 0.0, 6.0]);
    shoot(&mut stage, "road rain", road, rain, water(1.0, 0.9, 0.0));
    shoot(&mut stage, "road drying", road, still, water(0.5, 0.7, 0.0));
    shoot(&mut stage, "road nearly dry", road, still, water(0.1, 0.4, 0.0));
    shoot(&mut stage, "road ice", road, still, water(0.1, 0.8, 1.0));

    // marks, seen before and after more snow has fallen
    let marks = marks_in_the_yard();
    let mut lying = Snow {
        depth: 0.18,
        ..Snow::default()
    };
    let marked = |lying| GroundInput {
        marks: &marks,
        ..snow(lying)
    };
    let feet = from_to([-3.4, 1.6, -3.2], [-3.4, 0.1, -0.6]);
    shoot(&mut stage, "marks feet", feet, still, marked(lying));
    let near = from_to([-2.9, 1.7, -6.0], [-4.0, 0.0, 3.0]);
    shoot(&mut stage, "marks", near, still, marked(lying));
    lying.brought += 0.1;
    shoot(&mut stage, "marks filled", near, still, snow(lying));
    let to_the_sun = from_to([-3.4, 1.6, 6.0], [0.4, 0.4, 0.0]);
    shoot(&mut stage, "glints", to_the_sun, still, snow(lying));
    let storm = Snow {
        blowing: 0.8,
        plaster: 0.8,
        plaster_wind: Vec2::new(3.0, 9.0),
        ..drifted(0.3)
    };
    let gale = Weather {
        snow: 0.8,
        wind: Vec2::new(3.0, 14.0),
        ..Weather::default()
    };
    shoot(&mut stage, "storm", over_the_yard(), gale, snow(storm));
    let kerb = from_to([-3.6, 2.0, 1.0], [-4.8, 0.1, 6.0]);
    shoot(&mut stage, "storm kerb", kerb, still, snow(storm));
    let puddle = from_to([-7.5, 0.9, -1.5], [-7.5, 0.0, 1.0]);
    shoot(&mut stage, "rings", puddle, rain, water(1.0, 1.0, 0.0));
    let old = Snow {
        depth: 0.07,
        fresh: 0.0,
        wetness: 1.0,
        ..Snow::default()
    };
    shoot(&mut stage, "slush", over_the_yard(), still, snow(old));
}

/// A lake with a sloping bank and stones on its bottom.
#[test]
fn pictures_of_a_lake() {
    if std::env::var_os("RSZ_RENDER_PICTURES").is_none() {
        return;
    }
    let settings = Settings {
        upload_bytes: 1 << 30,
        ..Settings::default()
    };
    let Some(mut stage) = Stage::new((1280, 720), settings) else {
        return;
    };
    let water = lake(&mut stage);
    let camera = from_to([2.0, 1.8, -9.0], [-4.0, -0.5, 10.0]);
    let mut shoot = |name: &str, weather: Weather<'_>, ground: GroundInput<'_>, sky| {
        let frame = Frame {
            camera,
            sky,
            instances: std::slice::from_ref(&water),
            weather,
            ground,
            ..Frame::default()
        };
        stage.shoot(&frame).save(name);
    };
    let wind = |speed| Weather {
        wind: Vec2::new(speed, 0.0),
        ..Weather::default()
    };
    shoot("lake calm", wind(0.0), GroundInput::default(), noon());
    shoot("lake wind", wind(12.0), GroundInput::default(), noon());
    let rain = Weather {
        rain: 0.8,
        ..wind(3.0)
    };
    shoot("lake rain", rain, GroundInput::default(), noon());
    for (name, ice, depth) in [("half", 0.5, 0.0), ("ice", 1.0, 0.0), ("snow", 1.0, 0.1)] {
        let ground = GroundInput {
            lakes: Lakes {
                ice,
                ..Lakes::default()
            },
            snow: Some(Snow {
                depth,
                drift: 0.6,
                ..Snow::default()
            }),
            ..GroundInput::default()
        };
        shoot(&format!("lake {name}"), wind(2.0), ground, winter());
    }
}

/// How long the card works on it, at 1920x1080, by the level of quality. Best with `--release` and nothing else running:
/// `cargo test -p rsz-render --test ground -- --ignored --nocapture how_long`.
#[test]
#[ignore = "it measures and checks nothing"]
fn how_long_it_takes() {
    let Some(mut stage) = Stage::new((1920, 1080), settings()) else {
        return;
    };
    let gpu = stage.renderer.gpu.clone();
    let yard = yard(&mut stage);
    let marks = marks_in_the_yard();
    let snowy = GroundInput {
        ways: &yard.ways,
        ..lying(drifted(0.25))
    };
    let rainy = GroundInput {
        ways: &yard.ways,
        ..wet(1.0, 0.8)
    };
    let rain = Weather {
        rain: 0.7,
        ..Weather::default()
    };
    let pond = lake(&mut stage);
    for (scene, ground, weather, instances) in [
        (
            "nothing",
            GroundInput::default(),
            Weather::default(),
            &[] as &[Instance],
        ),
        ("snow", snowy, Weather::default(), &[]),
        ("rain", rainy, rain, &[]),
        (
            "lake",
            GroundInput::default(),
            Weather::default(),
            std::slice::from_ref(&pond),
        ),
    ] {
        let levels = [
            ("off", GroundSettings::nothing()),
            ("medium", GroundSettings::of(Quality::Medium)),
            ("high", GroundSettings::of(Quality::High)),
            ("ultra", GroundSettings::of(Quality::Ultra)),
        ];
        for (name, own) in levels {
            stage.renderer.set_settings(Settings {
                ground: own,
                precipitation: 0,
                upload_bytes: 1 << 30,
                ..Settings::default()
            });
            stage.renderer.measure(true);
            let mut all: Vec<Times> = Vec::new();
            for number in 0..150_u32 {
                // 130 km/h, so that the map follows
                let mut camera = over_the_yard();
                camera.position.z += f64::from(number) * 0.6 - 45.0;
                stage.draw(&Frame {
                    camera,
                    sky: winter(),
                    weather,
                    instances,
                    cut: number == 0,
                    ground: GroundInput {
                        marks: if number == 0 { &marks } else { &[] },
                        ..ground
                    },
                    ..Frame::default()
                });
                gpu.device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .expect("the card answers");
                if let Some(times) = stage.renderer.times()
                    && number > 20
                    && all.last().is_none_or(|last| last.frame < times.frame)
                {
                    all.push(times.clone());
                }
            }
            let of = |what: &dyn Fn(&Times) -> f32| {
                let mut found: Vec<f32> = all.iter().map(what).collect();
                found.sort_by(f32::total_cmp);
                let last = found.last().copied().unwrap_or(0.0);
                (found.get(found.len() / 2).copied().unwrap_or(0.0), last)
            };
            let whole = of(&|times| times.whole);
            let own = of(&|times| times.of("ground"));
            let map = of(&|times| times.of("ground: map"));
            let models = of(&|times| times.of("models"));
            println!(
                "{scene}, {name}: frame {:.2} ms, models {:.2}, transparent {:.2}, ground {:.2}, at most {:.2}, of it the map at most {:.2}",
                whole.0,
                models.0,
                of(&|times| times.of("transparent")).0,
                own.0,
                own.1,
                map.1
            );
        }
    }
}

/// Real things in the snow: a vehicle, and the trees and the water of the installation.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn real_things_hold_snow_and_water() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
        return;
    };
    let folder = std::path::PathBuf::from(&root);
    let Some(mut stage) = Stage::new((1280, 720), settings()) else {
        return;
    };
    let mut loader = installation::Loader::new(&root);
    let mut yard = yard(&mut stage);
    let mut put = |stage: &mut Stage, path: &str, materials: &str, x: f64, y: f64, z: f64| {
        let found = loader.model(&mut stage.renderer.resources, path, materials);
        let Ok((model, _)) = found else {
            return false;
        };
        let place = HERE + DVec3::new(x, y, z);
        yard.instances.push(thing(
            1000 + yard.instances.len() as u64,
            model,
            at(place.x, place.y, place.z),
        ));
        true
    };
    // the first models of each kind there are
    let first = |from: &str, count: usize| -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder.join(from))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|it| it == "e3d"))
            .map(|entry| {
                format!(
                    "{from}/{}",
                    entry.path().file_stem().unwrap_or_default().to_string_lossy()
                )
            })
            .collect();
        names.sort();
        names.truncate(count);
        names
    };
    let mut there = 0;
    there += usize::from(put(&mut stage, "models/forest/logs_10m", "", 7.0, 0.0, 26.0));
    there += usize::from(put(&mut stage, "models/bud/dom1tynk01", "", -24.0, 0.0, 14.0));
    let vehicle = std::fs::read_dir(folder.join("dynamic/pkp"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("ep09"))
        .map(|entry| format!("dynamic/pkp/{}", entry.file_name().to_string_lossy()))
        .min();
    if let Some(from) = vehicle {
        for model in first(&from, 1) {
            there += usize::from(put(&mut stage, &model, &format!("{from}/"), 0.0, 0.43, 16.0));
        }
    }
    // trees as the sceneries have them: a texture on two planes which cross
    for (number, letter) in ["a", "b", "c", "d"].into_iter().enumerate() {
        let name = format!("l61_plants/drzewo1024{letter}");
        let Some(material) = loader.material(&mut stage.renderer.resources, "textures/", &name) else {
            continue;
        };
        let mut cross = plate(Vec2::splat(4.0));
        for corner in cross.0.clone() {
            let turned = |v: Vec3| Vec3::new(v.z, v.y, -v.x);
            cross.0.push(MeshVertex {
                position: turned(corner.position),
                normal: turned(corner.normal),
                ..corner
            });
        }
        cross.1.extend([4, 5, 6, 4, 6, 7]);
        let model = stage.model(&name, cross, material);
        let place = HERE + DVec3::new(7.5, 3.9, 5.0 + number as f64 * 5.0);
        yard.instances
            .push(thing(2000 + number as u64, model, at(place.x, place.y, place.z)));
        there += 1;
    }
    let pond = loader.material(&mut stage.renderer.resources, "textures/", "@water03");
    if let Some(material) = pond {
        let model = stage.model("pond", floor(1.8), material);
        yard.instances
            .push(thing(5000, model, at(HERE.x + 9.0, HERE.y - 0.25, HERE.z)));
        there += 1;
    }
    println!("{there} things are there");
    assert!(there > 0);
    let mut shoot = |name: &str, camera: Camera, weather: Weather<'_>, ground: GroundInput<'_>| {
        let frame = Frame {
            camera,
            sky: winter(),
            weather,
            instances: &yard.instances,
            ground: GroundInput {
                ways: &yard.ways,
                ..ground
            },
            ..Frame::default()
        };
        for _ in 0..4 {
            stage.draw(&frame);
            loader.serve(&mut stage.renderer.resources);
        }
        let picture = stage.shoot(&frame);
        picture.save(name);
        picture
    };
    let camera = from_to([3.6, 3.0, -8.0], [1.0, 2.0, 12.0]);
    let bare = shoot("real bare", camera, Weather::default(), GroundInput::default());
    let snow = shoot("real snow", camera, Weather::default(), lying(drifted(0.15)));
    let rain = Weather {
        rain: 0.5,
        ..Weather::default()
    };
    let soaked = shoot("real rain", camera, rain, wet(1.0, 0.8));
    let (white, dull) = (snow.changed(&bare, 40), soaked.changed(&bare, 8));
    println!("of 921600 pixels {white} change with snow, {dull} with rain");
    assert!(white > 200_000 && dull > 100_000);
    let over = from_to([6.4, 1.6, -4.5], [9.0, -0.4, 0.5]);
    shoot("real pond", over, Weather::default(), GroundInput::default());
}
