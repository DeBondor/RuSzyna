// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp in the names, the ranges and the meaning of the keys
//! The finer settings of the original, by the keys of its `eu07.ini`: too many and too special for a row each, so they are written into one
//! field as `key value; key value`. Here is which there are and what they take; what they mean is up to who reads them.

/// What a finer setting takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Takes {
    /// Yes or no.
    Switch,
    /// A number from, to.
    Number(f64, f64),
    /// Two whole numbers, each from 1 to.
    Two(u32, u32),
    /// One of these words.
    Word(&'static [&'static str]),
}

/// Off, or a level. `yes` is the middle one, as in the original, and a number is its place.
const LEVEL: Takes = Takes::Word(&["no", "low", "medium", "high"]);
const LEVEL_TO_ULTRA: Takes = Takes::Word(&["no", "low", "medium", "high", "ultra"]);

/// Those of the picture.
pub const PICTURE: &[(&str, Takes)] = &[
    ("gfx.cabprobe", LEVEL),
    ("gfx.cabprobe.interval", Takes::Number(1.0, 120.0)),
    ("gfx.clouds", LEVEL_TO_ULTRA),
    ("gfx.clouds.distance", Takes::Number(5000.0, 200_000.0)),
    ("gfx.clouds.interleave", Takes::Switch),
    ("gfx.clouds.shadows", Takes::Switch),
    ("gfx.clouds.shadows.range", Takes::Number(1000.0, 100_000.0)),
    ("gfx.clouds.shadows.size", Takes::Number(64.0, 2048.0)),
    ("gfx.contactshadows", LEVEL),
    ("gfx.contactshadows.length", Takes::Number(0.05, 5.0)),
    ("gfx.contactshadows.range", Takes::Number(1.0, 1000.0)),
    ("gfx.extraeffects", Takes::Switch),
    ("gfx.fog", Takes::Word(&["analytic", "volumetric"])),
    ("gfx.fog.lights", Takes::Number(0.0, 10.0)),
    (
        "gfx.fog.quality",
        Takes::Word(&["low", "medium", "high", "ultra"]),
    ),
    ("gfx.fog.range", Takes::Number(100.0, 10_000.0)),
    ("gfx.fog.shadows", Takes::Switch),
    ("gfx.fog.temporal.share", Takes::Number(0.02, 1.0)),
    ("gfx.grass", Takes::Switch),
    ("gfx.grass.crops", Takes::Number(0.0, 4.0)),
    ("gfx.grass.density", Takes::Number(0.0, 4.0)),
    ("gfx.grass.distance", Takes::Number(5.0, 500.0)),
    ("gfx.grass.fadedistance", Takes::Number(5.0, 600.0)),
    ("gfx.grass.far", Takes::Switch),
    ("gfx.grass.light", Takes::Switch),
    ("gfx.lights.glare.fade", Takes::Switch),
    ("gfx.lights.range", Takes::Number(0.0, 2000.0)),
    ("gfx.lights.shadows", LEVEL),
    ("gfx.lights.shadows.lamps", Takes::Number(0.0, 32.0)),
    ("gfx.lights.shadows.lamps.range", Takes::Number(0.0, 1000.0)),
    ("gfx.lights.shadows.lamps.size", Takes::Number(128.0, 2048.0)),
    ("gfx.particles.soft", Takes::Number(0.0, 4.0)),
    ("gfx.postfx.ao", Takes::Switch),
    ("gfx.postfx.ao.cab", Takes::Number(0.0, 1.0)),
    ("gfx.postfx.ao.quality", Takes::Two(8, 16)),
    ("gfx.postfx.ao.radius", Takes::Number(0.1, 10.0)),
    ("gfx.postfx.ao.strength", Takes::Number(0.0, 4.0)),
    ("gfx.postfx.autoexposure", Takes::Switch),
    ("gfx.postfx.chromaticaberration.enabled", Takes::Switch),
    ("gfx.postfx.motionblur.enabled", Takes::Switch),
    ("gfx.postfx.motionblur.shutter", Takes::Number(0.0, 0.1)),
    ("gfx.postfx.whitebalance", Takes::Switch),
    (
        "gfx.postfx.whitebalance.temperature",
        Takes::Number(4000.0, 25_000.0),
    ),
    ("gfx.postfx.whitebalance.tint", Takes::Number(-1.0, 1.0)),
    ("gfx.raytracing.range", Takes::Number(10.0, 5000.0)),
    ("gfx.reflections.fidelity", Takes::Number(0.0, 2.0)),
    ("gfx.reflections.range_instances", Takes::Number(0.0, 10_000.0)),
    ("gfx.reflections.range_vehicles", Takes::Number(0.0, 10_000.0)),
    ("gfx.shadow.rank.cutoff", Takes::Number(1.0, 3.0)),
    ("gfx.shadow.smallcasters", Takes::Number(0.0, 16.0)),
    ("gfx.skyvisibility", LEVEL),
    ("gfx.skyvisibility.fog", Takes::Switch),
    ("gfx.smoke", Takes::Switch),
    ("gfx.smoke.fidelity", Takes::Number(1.0, 4.0)),
    ("gfx.snow", Takes::Word(&["no", "surfaces", "drifts"])),
    ("gfx.snow.wake", Takes::Word(&["no", "medium", "max"])),
    ("gfx.ssr", LEVEL),
    ("gfx.ssr.range", Takes::Number(10.0, 2000.0)),
    ("gfx.ssr.roughness", Takes::Number(0.0, 1.0)),
    ("gfx.stars", Takes::Switch),
    ("gfx.water.realistic", Takes::Switch),
    ("insects", Takes::Switch),
    ("insects.density", Takes::Number(0.0, 3.0)),
    ("insects.range", Takes::Number(10.0, 100.0)),
    ("moths", Takes::Switch),
    ("moths.range", Takes::Number(0.0, 500.0)),
    ("moths.share", Takes::Number(0.0, 1.0)),
    ("ravens", Takes::Switch),
    ("ravens.flocksize", Takes::Number(2.0, 20.0)),
    ("ravens.interval", Takes::Number(5.0, 600.0)),
    ("ravens.maxflocks", Takes::Number(1.0, 10.0)),
    ("screens.cabframes", Takes::Number(1.0, 600.0)),
    ("screens.externalframes", Takes::Number(1.0, 600.0)),
    ("sparrows", Takes::Switch),
    ("sparrows.crosschance", Takes::Number(0.0, 1.0)),
    ("sparrows.crossinterval", Takes::Number(0.0, 100_000.0)),
    ("sparrows.flushchance", Takes::Number(0.0, 1.0)),
    ("splinefidelity", Takes::Number(1.0, 4.0)),
];

/// Those of the rules of a drive.
pub const RULES: &[(&str, Takes)] = &[
    ("ai.brakesetting.cw1", Takes::Switch),
    ("ai.powerlessahead", Takes::Switch),
    ("ai.signalscope", Takes::Switch),
    ("catenary.arcing", Takes::Switch),
    ("controlcoupling.enginecheck", Takes::Switch),
    ("couplerphysics", Takes::Word(&["no", "yes", "all"])),
    ("driverfigure.followsdirection", Takes::Switch),
    ("physics.bufferstops", Takes::Word(&["off", "marked", "auto"])),
    ("physics.collisions", Takes::Word(&["old", "new", "monitor"])),
    ("physics.collisions.flank", Takes::Switch),
    ("physics.collisions.road", Takes::Switch),
    ("physics.collisions.road.junctions", Takes::Switch),
    ("physics.collisions.road.yield", Takes::Switch),
    (
        "physics.derailment",
        Takes::Word(&["off", "old", "new", "monitor"]),
    ),
    ("physics.derailment.trustlimits", Takes::Switch),
    ("physics.snow", Takes::Switch),
    ("physics.trackbuckling", Takes::Word(&["off", "scenery", "auto"])),
    ("physics.weather.adhesion", Takes::Switch),
    ("physics.weather.airdensity", Takes::Switch),
    ("physics.weather.arcbrightness", Takes::Number(0.0, 4.0)),
    ("physics.weather.arcs", Takes::Switch),
    ("physics.weather.brakeicecastiron", Takes::Number(0.2, 1.0)),
    ("physics.weather.brakeicecomposite", Takes::Number(0.2, 1.0)),
    ("physics.weather.brakeicedisc", Takes::Number(0.2, 1.0)),
    ("physics.weather.brakes", Takes::Switch),
    ("physics.weather.brakewetcastiron", Takes::Number(0.3, 1.0)),
    ("physics.weather.brakewetcomposite", Takes::Number(0.3, 1.0)),
    ("physics.weather.brakewetdisc", Takes::Number(0.3, 1.0)),
    ("physics.weather.breakglaze", Takes::Number(0.0, 2.0)),
    ("physics.weather.breakrimehard", Takes::Number(0.0, 2.0)),
    ("physics.weather.breakrimesoft", Takes::Number(0.0, 2.0)),
    ("physics.weather.breaktime", Takes::Number(0.01, 0.5)),
    ("physics.weather.breakwetsnow", Takes::Number(0.0, 2.0)),
    ("physics.weather.emulsion", Takes::Number(0.3, 1.0)),
    ("physics.weather.glaze", Takes::Switch),
    ("physics.weather.ice", Takes::Number(0.1, 1.0)),
    ("physics.weather.leaves", Takes::Number(0.0, 2.0)),
    ("physics.weather.leavesdry", Takes::Number(0.1, 1.0)),
    ("physics.weather.leaveswet", Takes::Number(0.05, 1.0)),
    ("physics.weather.minimum", Takes::Number(0.05, 0.5)),
    ("physics.weather.pantographs", Takes::Switch),
    ("physics.weather.passrecovery", Takes::Number(30.0, 7200.0)),
    ("physics.weather.rimehard", Takes::Switch),
    ("physics.weather.rimesoft", Takes::Switch),
    ("physics.weather.sand", Takes::Number(0.0, 1.0)),
    ("physics.weather.snow", Takes::Number(0.1, 1.0)),
    ("physics.weather.trailingshare", Takes::Number(0.0, 1.0)),
    ("physics.weather.wet", Takes::Number(0.3, 1.0)),
    ("physics.weather.wetsnow", Takes::Switch),
    ("physics.weather.wind", Takes::Switch),
    ("physics.weather.windyaw", Takes::Number(0.0, 4.0)),
    ("physics.weather.wirediameter", Takes::Number(0.008, 0.02)),
    ("physics.weather.wireicebreaks", Takes::Number(0.0, 4.0)),
    ("physics.weather.wireshadows", Takes::Switch),
    ("physics.weather.wiretension", Takes::Number(3000.0, 30_000.0)),
    ("physics.weather.wirewind", Takes::Switch),
];

/// Yes or no in the words of the original.
pub(super) fn switch(word: &str) -> Option<bool> {
    match word.to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" | "on" => Some(true),
        "no" | "false" | "0" | "off" => Some(false),
        _ => None,
    }
}

/// The entries of such a field: the keys and the words behind each. What has no words is there as well.
pub fn pairs(text: &str) -> impl Iterator<Item = (&str, Vec<&str>)> {
    text.split(';').filter_map(|entry| {
        let mut words = entry.split_whitespace();
        Some((words.next()?, words.collect()))
    })
}

impl Takes {
    /// The words as they are kept, a number in its range. `None` when they don't fit.
    fn checked(self, words: &[&str]) -> Option<String> {
        let first = words.first()?;
        let number = |word: &str| word.parse::<f64>().ok().filter(|number| number.is_finite());
        match (self, words.len()) {
            (Self::Switch, 1) => {
                // the original has more words for the kind of the shade in corners
                let on = switch(first).or(matches!(*first, "gtao" | "ssao").then_some(true))?;
                Some(if on { "yes" } else { "no" }.to_owned())
            }
            (Self::Number(least, most), 1) => Some(number(first)?.clamp(least, most).to_string()),
            (Self::Two(one, two), 2) => {
                let side = |word: &str, most: u32| Some(number(word)?.round().clamp(1.0, f64::from(most)));
                Some(format!("{} {}", side(first, one)?, side(words[1], two)?))
            }
            (Self::Word(known), 1) => {
                let word = first.to_ascii_lowercase();
                let found = known.iter().find(|known| **known == word).copied();
                let meant = || {
                    let on = switch(&word);
                    let place = word.parse::<usize>().ok();
                    match *known {
                        // in the original a number is the place of a level, and `yes` the middle one
                        ["no", ..] if place.is_some() => known.get(place?).copied(),
                        ["no", "low", ..] if on == Some(true) => Some("medium"),
                        ["low", ..] => known.get(place?.checked_sub(1)?).copied(),
                        ["no", "surfaces", ..] if on == Some(true) => Some("drifts"),
                        ["no", "medium", ..] if on == Some(true) => Some("medium"),
                        ["analytic", on_word] => Some(match (on, &*word) {
                            (Some(false), _) | (_, "old") => "analytic",
                            _ => on_word,
                        }),
                        // what isn't "off" and "auto" is the scenery's business
                        ["off", "scenery", ..] => Some(if on? { "scenery" } else { "off" }),
                        [off @ "off", .., last] => match on? {
                            false => Some(off),
                            true if last == "auto" => Some("auto"),
                            true => Some("new"),
                        },
                        ["old", new, ..] => Some(if on? { new } else { "old" }),
                        ["no", ..] if on == Some(false) => Some("no"),
                        _ => None,
                    }
                };
                found.or_else(meant).map(str::to_owned)
            }
            _ => None,
        }
    }
}

/// The field as it is kept: each key once, the last entry of it, with its value in range. `Err` with the entry which is wrong.
pub(super) fn checked(known: &[(&str, Takes)], text: &str) -> Result<String, String> {
    let mut kept: Vec<(String, String)> = Vec::new();
    for (key, words) in pairs(text) {
        let wrong = || format!("{key} {}", words.join(" "));
        let key = key.to_ascii_lowercase();
        let (_, takes) = known.iter().find(|(own, _)| *own == key).ok_or_else(wrong)?;
        let value = takes.checked(&words).ok_or_else(wrong)?;
        kept.retain(|(own, _)| *own != key);
        kept.push((key, value));
    }
    let entries: Vec<String> = kept.iter().map(|(key, value)| format!("{key} {value}")).collect();
    Ok(entries.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_kept_once_and_in_range() {
        let text = " gfx.fog.range 99999 ;; GFX.SSR yes; gfx.ssr 3;gfx.postfx.ao.quality 20 0; gfx.fog old;gfx.snow.wake yes";
        assert_eq!(
            checked(PICTURE, text).unwrap(),
            "gfx.fog.range 10000; gfx.ssr high; gfx.postfx.ao.quality 8 1; gfx.fog analytic; gfx.snow.wake medium"
        );
        assert_eq!(checked(PICTURE, "").unwrap(), "");
        for wrong in [
            "gfx.nothing 1",
            "gfx.ssr",
            "gfx.ssr best",
            "gfx.fog.range far",
            "gfx.grass yes no",
            "gfx.ssr 7",
        ] {
            assert!(checked(PICTURE, wrong).is_err(), "{wrong}");
        }
        assert_eq!(
            checked(
                RULES,
                "physics.bufferstops yes; physics.collisions 1; physics.derailment no; couplerphysics 1"
            )
            .unwrap(),
            "physics.bufferstops auto; physics.collisions new; physics.derailment off; couplerphysics yes"
        );
    }

    #[test]
    fn what_is_kept_is_taken_again_and_no_key_stands_twice() {
        for (known, count) in [(PICTURE, PICTURE.len()), (RULES, RULES.len())] {
            for (key, takes) in known {
                let values: Vec<String> = match takes {
                    Takes::Switch => vec!["yes".into(), "no".into()],
                    Takes::Number(least, most) => vec![least.to_string(), most.to_string()],
                    Takes::Two(one, two) => vec![format!("{one} {two}")],
                    Takes::Word(words) => words.iter().map(|word| (*word).to_owned()).collect(),
                };
                for value in values {
                    let text = format!("{key} {value}");
                    assert_eq!(checked(known, &text), Ok(text.clone()));
                }
            }
            let mut names: Vec<_> = known.iter().map(|(key, _)| key).collect();
            assert!(names.is_sorted());
            names.dedup();
            assert_eq!(names.len(), count);
        }
    }

    proptest::proptest! {
        #[test]
        fn garbage_does_no_harm(text in ".{0,200}") {
            for known in [PICTURE, RULES] {
                if let Ok(kept) = checked(known, &text) {
                    proptest::prop_assert_eq!(checked(known, &kept), Ok(kept.clone()));
                }
            }
        }
    }
}
