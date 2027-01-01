// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp in the meaning of the keys, rendering/common/sceneblock.cpp
// in the steps of the contact shadows
//! What the finer settings of the picture, [`fine::PICTURE`], mean here: for the renderer, for the small animals and for the screens.

use rsz_launcher_core::settings::fine;
use rsz_render::lamps::DarkPlaces;
use rsz_render::picture::WhiteBalance;
use rsz_render::{Quality, Settings as Rendered};
use rsz_wildlife::{Budget, Level};

/// The time the shutter is open when the motion blur is switched on and nothing more is said, seconds. That of the original.
const SHUTTER: f32 = 0.01;
/// The fringes of a lens when they are switched on, as a share of the way from the middle of the picture.
const FRINGES: f32 = 0.004;

/// The words behind a key, if it is there.
fn words<'a>(text: &'a str, key: &str) -> Option<Vec<&'a str>> {
    let found = fine::pairs(text).filter(|(own, _)| *own == key);
    found.last().map(|(_, words)| words)
}

fn number(words: &[&str]) -> f32 {
    words
        .first()
        .and_then(|word| word.parse().ok())
        .unwrap_or_default()
}

/// The place of a level: 0 for none, 1 for low.
fn level(word: &str) -> usize {
    ["no", "low", "medium", "high", "ultra"]
        .iter()
        .position(|own| *own == word)
        .unwrap_or_default()
}

fn quality(place: usize) -> Quality {
    [
        Quality::Low,
        Quality::Low,
        Quality::Medium,
        Quality::High,
        Quality::Ultra,
    ][place.min(4)]
}

/// Lays them over the settings of the renderer. What the player says with a setting of its own comes after them.
pub fn over(text: &str, made: &mut Rendered) {
    // in the order of the list, in which what has a level comes before its parts
    for (key, _) in fine::PICTURE {
        if let Some(words) = words(text, key) {
            set(made, key, &words);
        }
    }
}

fn set(made: &mut Rendered, key: &str, words: &[&str]) {
    let word = words.first().copied().unwrap_or_default();
    let on = word == "yes";
    let number = number(words);
    let place = level(word);
    // what is switched on at a level which leaves it out is as at High
    let high = || Rendered::of(Quality::High);
    let Rendered {
        picture,
        sky_volume: air,
        particles,
        nature,
        ground,
        lamp_effects: lamps,
        contact,
        look,
        rays,
        ..
    } = made;
    match key {
        "gfx.cabprobe" => lamps.cab_light = [0, 64, 128, 256][place.min(3)],
        "gfx.cabprobe.interval" => lamps.cab_light_interval = number as u32,
        "gfx.clouds" => {
            let own = Rendered::of(quality(place)).sky_volume;
            air.clouds = place > 0;
            if place > 0 {
                air.cloud_divisor = own.cloud_divisor;
                air.cloud_steps = own.cloud_steps;
                air.cloud_light_steps = own.cloud_light_steps;
                air.cloud_detail = own.cloud_detail;
            }
            made.clouds = place > 0;
        }
        "gfx.clouds.distance" => air.cloud_distance = number,
        "gfx.clouds.interleave" => air.cloud_interleave = on,
        "gfx.clouds.shadows" if !on => air.cloud_shade = 0,
        "gfx.clouds.shadows" if air.cloud_shade == 0 => air.cloud_shade = high().sky_volume.cloud_shade,
        "gfx.clouds.shadows.range" => air.cloud_shade_range = number,
        "gfx.clouds.shadows.size" if air.cloud_shade > 0 => air.cloud_shade = number as u32,
        "gfx.contactshadows" => {
            (contact.steps, contact.lamp_steps, contact.lamps) =
                [(0, 0, 0), (8, 0, 0), (12, 8, 2), (16, 12, 4)][place.min(3)];
        }
        "gfx.contactshadows.length" => contact.length = number,
        "gfx.contactshadows.range" => contact.range = number,
        "gfx.extraeffects" => made.parallax = on,
        "gfx.fog" => air.fog = word == "volumetric",
        "gfx.fog.lights" => air.fog_lamps = number,
        "gfx.fog.quality" => air.fog_cells = Rendered::of(quality(place)).sky_volume.fog_cells,
        "gfx.fog.range" => air.fog_distance = number,
        "gfx.fog.shadows" => air.fog_shadows = on,
        "gfx.fog.temporal.share" => air.fog_share = number,
        "gfx.grass" => nature.grass = on,
        "gfx.grass.crops" => nature.crops = number,
        // 1 is as the kinds say in either, and the levels here go above it
        "gfx.grass.density" => nature.grass_density *= number,
        "gfx.grass.distance" => {
            nature.grass_distance = number;
            nature.grass_reach = nature.grass_reach.max(number);
        }
        "gfx.grass.fadedistance" => nature.grass_reach = number.max(nature.grass_distance),
        "gfx.grass.far" => nature.far_grass = on,
        // blades are always lit as blades here, so what is left of it are the shades of the plants
        "gfx.grass.light" => nature.plant_shade = on,
        "gfx.lights.glare.fade" => lamps.glare_fade = on,
        "gfx.lights.range" => made.lamp_distance = number,
        "gfx.lights.shadows" => {
            let own = Rendered::of(quality(place + usize::from(place > 0))).lamp_effects;
            lamps.shadow_maps = if place > 0 { own.shadow_maps } else { 0 };
            lamps.shadow_size = own.shadow_size;
            lamps.shadow_faces = own.shadow_faces;
            lamps.shadow_interval = own.shadow_interval;
            lamps.shadow_samples = own.shadow_samples;
        }
        "gfx.lights.shadows.lamps" => lamps.shadow_maps = (number as u32).min(16),
        "gfx.lights.shadows.lamps.range" => lamps.shadow_distance = number,
        "gfx.lights.shadows.lamps.size" => lamps.shadow_size = number as u32,
        "gfx.particles.soft" => particles.soft = number,
        "gfx.postfx.ao" if !on => picture.occlusion_directions = 0,
        "gfx.postfx.ao" if picture.occlusion_directions == 0 => {
            picture.occlusion_directions = high().picture.occlusion_directions;
        }
        "gfx.postfx.ao.cab" => picture.occlusion_inside = number,
        "gfx.postfx.ao.quality" => {
            // how many directions and how many steps, and not whether
            if picture.occlusion_directions > 0 {
                picture.occlusion_directions = number as u32;
            }
            picture.occlusion_steps = self::number(words.get(1..).unwrap_or_default()) as u32;
        }
        "gfx.postfx.ao.radius" => picture.occlusion_radius = number,
        "gfx.postfx.ao.strength" => picture.occlusion_strength = number,
        "gfx.postfx.autoexposure" => made.auto_exposure = on,
        "gfx.postfx.chromaticaberration.enabled" => picture.fringes = if on { FRINGES } else { 0.0 },
        "gfx.postfx.motionblur.enabled" => picture.motion_blur = if on { SHUTTER } else { 0.0 },
        "gfx.raytracing.range" => rays.range = number,
        "gfx.reflections.fidelity" => rays.fidelity = number as u32,
        "gfx.reflections.range_instances" => rays.scenery_range = number,
        "gfx.reflections.range_vehicles" => rays.vehicle_range = number,
        "gfx.postfx.motionblur.shutter" if picture.motion_blur > 0.0 => picture.motion_blur = number,
        "gfx.postfx.whitebalance" => {
            picture.white = if on {
                WhiteBalance::WARM
            } else {
                WhiteBalance::NEUTRAL
            };
        }
        "gfx.postfx.whitebalance.temperature" if picture.white != WhiteBalance::NEUTRAL => {
            picture.white.temperature = number;
        }
        "gfx.postfx.whitebalance.tint" if picture.white != WhiteBalance::NEUTRAL => {
            picture.white.tint = number
        }
        "gfx.shadow.rank.cutoff" => made.shadow_rank = number as i32,
        "gfx.shadow.smallcasters" => look.small_casters = number,
        "gfx.skyvisibility" => {
            lamps.dark_places = [
                DarkPlaces::Off,
                DarkPlaces::Near,
                DarkPlaces::Far,
                DarkPlaces::Fine,
            ][place.min(3)];
        }
        "gfx.skyvisibility.fog" => air.fog_dark = on,
        "gfx.smoke" if !on => particles.puffs = 0,
        // against the 1 of the original, which the levels here have their own number for
        "gfx.smoke.fidelity" => particles.density = (particles.density * number).min(4.0),
        "gfx.snow" => {
            ground.drifts = word == "drifts";
            if word == "no" {
                ground.marks_size = 0;
                air.snow_haze = 0;
            } else {
                ground.cover = true;
            }
        }
        "gfx.snow.wake" if word == "no" => (particles.wake_distance, air.snow_haze) = (0.0, 0),
        "gfx.snow.wake" if word == "max" => {
            particles.wake_distance *= 2.0;
            air.snow_haze *= 2;
        }
        "gfx.ssr" => picture.reflection_steps = [0, 16, 32, 64][place.min(3)],
        "gfx.ssr.range" => picture.reflection_range = number,
        "gfx.ssr.roughness" => picture.reflection_roughness = number,
        "gfx.stars" if !on => made.stars = 0,
        "gfx.water.realistic" => (ground.lakes, ground.lake_bend) = (on, on && ground.lake_bend),
        _ => {}
    }
}

/// How many small animals there are: those of a level, and over them what the player says.
pub fn animals(text: &str, quality: Quality) -> Budget {
    let mut budget = Budget::of(match quality {
        Quality::Low => Level::Low,
        Quality::Medium => Level::Medium,
        Quality::High => Level::High,
        Quality::Ultra => Level::Ultra,
    });
    for (key, _) in fine::PICTURE {
        let Some(words) = words(text, key) else { continue };
        let (number, off) = (number(&words), words.first() == Some(&"no"));
        let Budget {
            sparrows,
            ravens,
            meadow,
            moths,
        } = &mut budget;
        match *key {
            "insects" if off => meadow.density = 0.0,
            "insects.density" if meadow.density > 0.0 => meadow.density = number.into(),
            "insects.range" => meadow.range = number.into(),
            "moths" if off => moths.share = 0.0,
            "moths.range" => moths.range = number.into(),
            "moths.share" if moths.share > 0.0 => moths.share = number.into(),
            "ravens" if off => ravens.flocks = 0,
            "ravens.flocksize" => ravens.flock_size = number as u32,
            "ravens.interval" => ravens.interval = number.into(),
            "ravens.maxflocks" if ravens.flocks > 0 => ravens.flocks = number as u32,
            "sparrows" if off => sparrows.birds = 0,
            "sparrows.crosschance" => sparrows.cross_chance = number.into(),
            "sparrows.crossinterval" => sparrows.cross_interval = number.into(),
            "sparrows.flushchance" => sparrows.flush_chance = number.into(),
            _ => {}
        }
    }
    budget
}

/// The frames from one picture of a screen drawn by a script to the next: in the cab of the player, and on other vehicles. What isn't said is
/// nothing.
pub fn screens(text: &str) -> [Option<i32>; 2] {
    ["screens.cabframes", "screens.externalframes"]
        .map(|key| words(text, key).map(|words| number(&words) as i32))
}

/// How finely tracks are bent, against the usual.
pub fn splines(text: &str) -> Option<f32> {
    words(text, "splinefidelity").map(|words| number(&words))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_launcher_core::settings::fine::Takes;

    fn of(level: Quality, text: &str) -> String {
        let mut made = Rendered::of(level);
        over(text, &mut made);
        format!(
            "{made:?}{:?}{:?}{:?}",
            animals(text, level),
            screens(text),
            splines(text)
        )
    }

    #[test]
    fn every_finer_setting_does_something() {
        // some are parts of what has to be on first
        let with = |key: &str| match key {
            "gfx.postfx.motionblur.shutter" => "gfx.postfx.motionblur.enabled yes; ",
            key if key.starts_with("gfx.postfx.whitebalance.") => "gfx.postfx.whitebalance yes; ",
            _ => "",
        };
        for (key, takes) in fine::PICTURE {
            let values: Vec<String> = match takes {
                Takes::Switch => vec!["yes".into(), "no".into()],
                Takes::Number(least, most) => vec![least.to_string(), most.to_string()],
                Takes::Two(one, two) => vec!["1 1".into(), format!("{one} {two}")],
                Takes::Word(words) => words.iter().map(|word| (*word).to_owned()).collect(),
            };
            for level in [Quality::High, Quality::Ultra] {
                let usual = of(level, with(key));
                let made: Vec<String> = values
                    .iter()
                    .map(|value| of(level, &format!("{}{key} {value}", with(key))))
                    .collect();
                assert!(made.iter().any(|made| *made != usual), "{key} changes nothing");
            }
        }
    }

    #[test]
    fn a_part_does_not_switch_on_what_is_off() {
        let mut made = Rendered::of(Quality::High);
        over(
            "gfx.postfx.ao.quality 8 16; gfx.postfx.ao no; gfx.clouds.shadows.size 2048; gfx.clouds.shadows no",
            &mut made,
        );
        assert_eq!(
            (made.picture.occlusion_directions, made.picture.occlusion_steps),
            (0, 16)
        );
        assert_eq!(made.sky_volume.cloud_shade, 0);
        let none = animals(
            "insects.density 3; insects no; ravens no; moths no; sparrows no",
            Quality::Ultra,
        );
        assert_eq!((none.meadow.density, none.moths.share), (0.0, 0.0));
        assert_eq!((none.ravens.flocks, none.sparrows.birds), (0, 0));
    }

    #[test]
    fn levels_are_those_of_the_original() {
        let mut made = Rendered::of(Quality::Low);
        over(
            "gfx.contactshadows medium; gfx.ssr high; gfx.skyvisibility low; gfx.clouds medium",
            &mut made,
        );
        assert_eq!(
            (made.contact.steps, made.contact.lamp_steps, made.contact.lamps),
            (12, 8, 2)
        );
        assert_eq!(made.picture.reflection_steps, 64);
        assert_eq!(made.lamp_effects.dark_places, DarkPlaces::Near);
        assert!(made.clouds && made.sky_volume.clouds);
        // what nobody spoke of is that of the level
        assert_eq!(made.ground, Rendered::of(Quality::Low).ground);
    }
}
