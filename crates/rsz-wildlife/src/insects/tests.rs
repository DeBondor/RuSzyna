// SPDX-License-Identifier: MPL-2.0
use rsz_core::glam::DVec3;

use super::names::{Growth, of_material, of_model};
use super::*;
use crate::input::{Falling, Season, Sky};
use crate::stance::{Instance, Kind, Stance};

fn soil(cover: Cover) -> impl Fn(f64, f64) -> Option<Soil> {
    move |x, _| {
        // a slope of 1 : 10
        let normal = DVec3::new(-0.1, 1.0, 0.0).normalize();
        Some(Soil {
            height: 100.0 + x * 0.1,
            normal,
            cover,
        })
    }
}

fn settled(
    settings: MeadowSettings,
    sky: &Sky,
    soil: &dyn Fn(f64, f64) -> Option<Soil>,
    tufts: &[Tuft],
) -> Meadow {
    let mut meadow = Meadow::new(settings);
    for _ in 0..100 {
        meadow.update(DVec3::Y * 102.0, sky, soil, tufts);
    }
    meadow
}

fn count(shown: &[Instance], what: fn(&Kind) -> bool) -> usize {
    shown.iter().filter(|insect| what(&insect.kind)).count()
}

fn is_butterfly(kind: &Kind) -> bool {
    matches!(kind, Kind::Butterfly(_))
}

fn is_fly(kind: &Kind) -> bool {
    *kind == Kind::Fly
}

#[test]
fn names_of_grass_and_water() {
    for name in [
        "grass",
        "textures/ziemia/Trawa1",
        "kostkagrass",
        "l61_laka",
        "brzeg_rzeki",
        "pole_1",
        "polem",
    ] {
        assert_eq!(of_material(name), Some(Growth::Grass), "{name}");
    }
    for name in ["woda", "waterlilies", "maps\\staw2", "rzeki", "jezioro_x"] {
        assert_eq!(of_material(name), Some(Growth::Water), "{name}");
    }
    for name in [
        "nastawnia",
        "podstawa",
        "zastaw",
        "przekaznik",
        "polerowany",
        "grass_snow",
        "driver",
        "topola",
        "watertower",
        "field_plowed",
        "pole_orane",
        "przewody",
        "grass/asfalt",
        "",
        "żółć",
    ] {
        assert_eq!(of_material(name), None, "{name}");
    }
    assert_eq!(of_model("grass_l61"), Some(Growth::Grass));
    assert_eq!(of_model("rosliny/Sitowie3"), Some(Growth::Water));
    assert_eq!(of_model("rosliny/trawa_zima"), None);
    assert_eq!(of_model("dom"), None);
}

#[test]
fn insects_by_warmth_light_and_season() {
    let noon = Sky::default();
    let of = |sky: Sky| Abundance::of(&sky, 1.0, 100.0);
    let full = of(noon);
    // 40 clusters in the reach, a swarm in 400 square metres of grass and in 80 of water
    assert!((full.butterflies * std::f64::consts::PI * 1e4 - 40.0).abs() < 1e-9);
    assert!((full.swarms - 1.0 / 400.0).abs() < 1e-12);
    assert!((full.water - 1.0 / 80.0).abs() < 1e-12);
    for sky in [
        Sky {
            season: Season::Winter,
            ..noon
        },
        Sky {
            falling: Falling::Rain,
            ..noon
        },
        Sky {
            falling: Falling::Snow,
            ..noon
        },
        // the moon is up
        Sky { light: 0.02, ..noon },
        Sky {
            temperature: 5.0,
            ..noon
        },
    ] {
        assert!(!of(sky).any(), "{sky:?}");
    }
    let dusk = of(Sky {
        sun: 0.0,
        light: 0.15,
        ..noon
    });
    assert!(dusk.butterflies == 0.0 && dusk.swarms > 0.0);
    let cool = of(Sky {
        temperature: 9.0,
        ..noon
    });
    assert!(cool.butterflies == 0.0 && cool.swarms > 0.0);
    assert!(
        (of(Sky {
            season: Season::Spring,
            ..noon
        })
        .butterflies
            / full.butterflies
            - 0.7)
            .abs()
            < 1e-9
    );
    assert!(
        (of(Sky {
            season: Season::Autumn,
            ..noon
        })
        .swarms
            / full.swarms
            - 0.75)
            .abs()
            < 1e-9
    );
    assert!(
        (of(Sky {
            overcast: 1.0,
            ..noon
        })
        .butterflies
            / full.butterflies
            - 0.6)
            .abs()
            < 1e-9
    );
    assert!(!Abundance::of(&noon, 0.0, 100.0).any());
}

#[test]
fn a_meadow_has_about_as_many_as_it_should() {
    let sky = Sky::default();
    let plenty = MeadowSettings {
        places: 1000,
        insects: 8000,
        ..MeadowSettings::default()
    };
    let grass = settled(plenty, &sky, &soil(Cover::Grass(1.0)), &[]);
    let mut shown = Vec::new();
    grass.show(1234.0, &mut shown);
    // about 40 clusters of 4.5
    let butterflies = count(&shown, is_butterfly);
    assert!((100..260).contains(&butterflies), "{butterflies}");
    let water = settled(plenty, &sky, &soil(Cover::Water), &[]);
    let mut over_water = Vec::new();
    water.show(1234.0, &mut over_water);
    // 1257 square metres / 80 = 16 swarms of 6.5
    let flies = count(&over_water, is_fly);
    assert!((50..170).contains(&flies), "{flies}");
    assert_eq!(count(&over_water, is_butterfly), 0);
    assert!(flies > count(&shown, is_fly));
    let bare = settled(plenty, &sky, &soil(Cover::Bare), &[]);
    assert_eq!(bare.places().0, 0);
    let steep = |_: f64, _: f64| {
        let normal = DVec3::new(1.0, 1.0, 0.0).normalize();
        Some(Soil {
            height: 100.0,
            normal,
            cover: Cover::Grass(1.0),
        })
    };
    assert_eq!(settled(plenty, &sky, &steep, &[]).places().0, 0);
}

#[test]
fn insects_keep_over_the_ground_and_fly_smoothly() {
    let meadow = settled(
        MeadowSettings::default(),
        &Sky::default(),
        &soil(Cover::Grass(1.0)),
        &[],
    );
    let dt = 1.0 / 60.0;
    let mut last: Vec<Instance> = Vec::new();
    let mut angles = (f32::MAX, f32::MIN);
    // over the moment the clock starts anew, too
    for step in 0..600 {
        let mut shown = Vec::new();
        meadow.show(3595.0 + f64::from(step) * dt, &mut shown);
        assert!(!shown.is_empty() && shown.len() <= 500);
        for (index, insect) in shown.iter().enumerate() {
            let over = insect.position.y - (100.0 + insect.position.x * 0.1);
            assert!((0.6..3.0).contains(&over), "{over}");
            assert!(insect.scale <= 0.085);
            if let Stance::Wings(angle) = insect.stance {
                angles = (angles.0.min(angle), angles.1.max(angle));
            }
            if let Some(before) = last.get(index) {
                let speed = (insect.position - before.position).length() / dt;
                assert!(
                    speed < if insect.kind == Kind::Fly { 9.0 } else { 2.5 },
                    "{speed} {:?}",
                    insect.kind
                );
            }
        }
        last = shown;
    }
    assert!(angles.0 >= -0.36 && angles.1 <= 1.4 && angles.1 > 1.3);
}

#[test]
fn the_same_places_after_going_away_and_back() {
    let sky = Sky::default();
    let ground = soil(Cover::Grass(0.8));
    let mut meadow = Meadow::new(MeadowSettings::default());
    let mut places = |x: f64| {
        for _ in 0..100 {
            meadow.update(DVec3::new(x, 100.0 + x * 0.1, 0.0), &sky, &ground, &[]);
        }
        let mut shown = Vec::new();
        meadow.show(50.0, &mut shown);
        shown
    };
    let first = places(0.0);
    let away = places(5000.0);
    assert_eq!(places(0.0), first);
    assert_ne!(away, first);
}

#[test]
fn the_ground_is_asked_for_a_little_at_a_time_and_once() {
    use std::cell::Cell;
    let asked = Cell::new(0);
    let known = Cell::new(false);
    let soil = |_: f64, _: f64| {
        asked.set(asked.get() + 1);
        known.get().then_some(Soil {
            height: 0.0,
            normal: DVec3::Y,
            cover: Cover::Grass(1.0),
        })
    };
    let mut meadow = Meadow::new(MeadowSettings::default());
    let mut frame = |camera: DVec3| {
        let before = asked.get();
        meadow.update(camera, &Sky::default(), &soil, &[]);
        (asked.get() - before, meadow.places().0)
    };
    assert_eq!(frame(DVec3::ZERO), (48, 0));
    let all: i32 = 48 + (0..60).map(|_| frame(DVec3::ZERO).0).sum::<i32>();
    assert!(all >= 35 * 35, "{all}");
    // the terrain comes later
    known.set(true);
    let places = (0..120).map(|_| frame(DVec3::ZERO).1).max().unwrap();
    assert!(places > 10, "{places}");
    let still: i32 = (0..200).map(|_| frame(DVec3::ZERO).0).sum();
    assert_eq!(still, 0);
    assert!(frame(DVec3::X * 7.0).0 > 0);
}

#[test]
fn tufts_have_insects_on_bare_ground() {
    let tuft = |i: i32, reeds| Tuft {
        position: DVec3::new(f64::from(i % 30) * 1.1 - 15.0, 102.0, f64::from(i / 30) - 10.0),
        reeds,
    };
    let bare = soil(Cover::Bare);
    let shown = |reeds| {
        let tufts: Vec<_> = (0..600).map(|i| tuft(i, reeds)).collect();
        let mut shown = Vec::new();
        settled(MeadowSettings::default(), &Sky::default(), &bare, &tufts).show(0.0, &mut shown);
        shown
    };
    let (grass, reeds) = (shown(false), shown(true));
    assert!(
        count(&reeds, is_fly) > 2 * count(&grass, is_fly),
        "{} {}",
        reeds.len(),
        grass.len()
    );
    assert!(count(&grass, is_fly) > 0);
}

#[test]
fn moths_fly_about_lamps_on_warm_nights() {
    let night = Sky {
        sun: -20.0,
        light: 0.0,
        temperature: 15.0,
        ..Sky::default()
    };
    let lamps: Vec<_> = (0..400)
        .map(|i| Lamp {
            position: DVec3::new(
                f64::from(i % 20) * 7.0 - 70.0,
                6.0,
                f64::from(i / 20) * 7.0 - 70.0,
            ),
            direction: DVec3::NEG_Y,
        })
        .collect();
    let near = lamps.iter().filter(|lamp| lamp.position.length() <= 80.0).count();
    let mut moths = Moths::new(MothSettings {
        swarms: 200,
        ..MothSettings::default()
    });
    moths.update(DVec3::ZERO, &night, &lamps);
    let share = moths.count() as f64 / near as f64;
    assert!((0.3..0.5).contains(&share), "{share}");
    let mut shown = Vec::new();
    for step in 0..200 {
        shown.clear();
        moths.show(f64::from(step) * 0.37, &mut shown);
        assert_eq!(shown.len(), moths.count() * 10);
        for moth in &shown {
            let lamp = lamps
                .iter()
                .map(|lamp| moth.position - lamp.position)
                .min_by(|a, b| a.length().total_cmp(&b.length()))
                .unwrap();
            assert!(
                lamp.x.hypot(lamp.z) <= 0.5501 && lamp.y <= 0.0301 && lamp.y > -0.6,
                "{lamp}"
            );
        }
    }
    // the lamps go out, then only the farthest stay
    moths.update(DVec3::ZERO, &night, &[]);
    assert!(moths.count() * 3 < near);
    let mut few = Moths::new(MothSettings {
        swarms: 5,
        ..MothSettings::default()
    });
    few.update(DVec3::ZERO, &night, &lamps);
    assert_eq!(few.count(), 5);
    shown.clear();
    few.show(0.0, &mut shown);
    assert!(
        shown.iter().all(|moth| moth.position.length() < 30.0),
        "the nearest"
    );
    for sky in [
        Sky {
            temperature: 7.9,
            ..night
        },
        Sky {
            season: Season::Winter,
            ..night
        },
    ] {
        moths.update(DVec3::ZERO, &sky, &lamps);
        assert_eq!(moths.count(), 0);
    }
    let up: Vec<_> = lamps
        .iter()
        .map(|lamp| Lamp {
            direction: DVec3::X,
            ..*lamp
        })
        .collect();
    moths.update(DVec3::ZERO, &night, &up);
    assert_eq!(moths.count(), 0);
}

#[test]
fn a_lamp_of_two_lights_has_one_swarm() {
    let night = Sky {
        sun: -20.0,
        temperature: 15.0,
        ..Sky::default()
    };
    let position = (0..100)
        .map(|i| DVec3::new(f64::from(i), 5.0, 3.0))
        .find(|place| moths::has_swarm(*place, 0.4) && moths::has_swarm(*place + DVec3::X * 0.7, 0.4))
        .unwrap();
    let lamp = |position| Lamp {
        position,
        direction: DVec3::NEG_Y,
    };
    let mut moths = Moths::new(MothSettings::default());
    moths.update(
        position,
        &night,
        &[lamp(position), lamp(position + DVec3::X * 0.7)],
    );
    assert_eq!(moths.count(), 1);
}
