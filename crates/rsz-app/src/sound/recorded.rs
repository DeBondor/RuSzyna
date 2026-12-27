// SPDX-License-Identifier: MPL-2.0
//! The recordings the game carries for what an installation has no sound of: steps on every floor, cloth, the arc of a pantograph, the
//! shutter and the press of a button. All of them are real, and free to give on: `assets/sounds/SOURCES.md` says whose each is.

use rsz_audio::{SampleId, SoundBank};

/// The files of a set, numbered from 1.
type Files = &'static [&'static [u8]];

macro_rules! files {
    ($set:literal: $($number:literal)*) => {
        ($set, &[$(include_bytes!(concat!("../../assets/sounds/", $set, "_", $number, ".opus")) as &[u8]),*] as Files)
    };
}

/// Every set by its name.
const SETS: &[(&str, Files)] = &[
    files!("arc": 1 2 3 4),
    files!("cloth": 1 2 3 4 5),
    files!("earth_land": 1 2 3 4 5),
    files!("earth_push": 1 2 3 4 5),
    files!("earth_run": 1 2 3 4 5 6 7),
    files!("earth_walk": 1 2 3 4 5 6 7 8 9 10),
    files!("grass_land": 1 2 3 4),
    files!("grass_run": 1 2 3 4 5 6 7),
    files!("grass_walk": 1 2 3 4 5 6 7 8 9 10),
    files!("gravel_land": 1 2 3 4 5),
    files!("gravel_push": 1 2 3 4 5),
    files!("gravel_run": 1 2 3 4 5 6 7),
    files!("gravel_walk": 1 2 3 4 5 6 7 8 9),
    files!("metal_land": 1 2 3 4),
    files!("metal_run": 1 2 3 4 5 6 7),
    files!("metal_walk": 1 2 3 4 5 6 7 8),
    files!("press": 1),
    files!("rubber_land": 1 2 3 4),
    files!("rubber_run": 1 2 3 4 5 6 7),
    files!("rubber_walk": 1 2 3 4 5 6 7 8 9 10),
    files!("shutter": 1),
    files!("snow_land": 1 2 3 4),
    files!("snow_run": 1 2 3 4 5 6 7),
    files!("snow_walk": 1 2 3 4 5 6 7 8 9),
    files!("stone_land": 1 2 3 4 5 6),
    files!("stone_run": 1 2 3 4 5 6 7),
    files!("stone_walk": 1 2 3 4 5 6 7 8 9),
    files!("wet_land": 1 2 3 4),
    files!("wet_run": 1 2 3 4 5 6 7),
    files!("wet_walk": 1 2 3 4 5 6 7 8 9),
    files!("wood_land": 1 2 3 4),
    files!("wood_run": 1 2 3 4 5 6 7),
    files!("wood_walk": 1 2 3 4 5 6 7 8 9 10),
];

/// The name a recording has in the bank, by its set and its number from 0. A file of this name in `sounds/` takes its place.
pub fn name(set: &str, number: usize) -> String {
    format!("ruszyna_{set}_{}", number + 1)
}

/// The recordings of a set, none if there is no such set. They are decoded on the threads of the bank.
pub fn samples(bank: &mut SoundBank, set: &str) -> Vec<SampleId> {
    let files = SETS.iter().find(|(own, _)| *own == set).map(|(_, files)| *files);
    let files = files.unwrap_or_default().iter().enumerate();
    files
        .map(|(number, file)| bank.given(&name(set, number), file, "opus"))
        .collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::sound::footfalls::{Fall, Underfoot};
    use rsz_audio::{Sample, decode};
    use std::path::Path;

    /// A recording, from -1 to 1, 48 000 samples a second.
    pub(crate) fn decoded(file: &[u8]) -> Vec<f32> {
        match decode(file.to_vec(), "opus", 30.0).expect("a sound") {
            Sample::Pcm(pcm) => {
                assert_eq!(pcm.rate, 48_000);
                pcm.samples.iter().map(|one| f32::from(*one) / 32_768.0).collect()
            }
            Sample::Long(_) => panic!("none is that long"),
        }
    }

    fn of(set: &str) -> Vec<Vec<f32>> {
        let (_, files) = SETS
            .iter()
            .find(|(own, _)| *own == set)
            .unwrap_or_else(|| panic!("no {set}"));
        files.iter().map(|file| decoded(file)).collect()
    }

    /// The strength of the loudest fifth of a second without what is too low to be heard well, dB.
    fn loudness(sound: &[f32]) -> f32 {
        let (mut low, pull) = (0.0, 1.0 - (-std::f32::consts::TAU * 120.0 / 48_000.0).exp());
        let heard = sound.iter().map(|one| {
            low += pull * (one - low);
            (one - low).powi(2)
        });
        let heard: Vec<f32> = heard.chain(std::iter::repeat_n(0.0, 9600)).collect();
        let loudest = heard.chunks(480).collect::<Vec<_>>();
        let strongest = loudest
            .windows(20)
            .map(|part| part.iter().flat_map(|own| own.iter()).sum::<f32>() / 9600.0)
            .fold(0.0, f32::max);
        10.0 * strongest.log10()
    }

    /// The likeness of two sounds as they stand, 1 for the same.
    fn likeness(one: &[f32], other: &[f32]) -> f32 {
        let of = |one: &[f32], other: &[f32]| one.iter().zip(other).map(|(a, b)| a * b).sum::<f32>();
        of(one, other) / (of(one, one) * of(other, other)).sqrt()
    }

    #[test]
    fn every_floor_has_enough_different_steps() {
        for floor in Underfoot::ALL {
            for (fall, least) in [(Fall::Walk, 8), (Fall::Run, 6), (Fall::Land, 4)] {
                let set = floor.set(fall).expect("every floor has it");
                let all = of(&set);
                assert!(all.len() >= least, "{set}: {}", all.len());
                for (number, one) in all.iter().enumerate() {
                    for other in &all[..number] {
                        assert!(likeness(one, other) < 0.9, "{set} has a step twice");
                    }
                }
            }
        }
    }

    #[test]
    fn none_is_silent_or_clipped_and_those_of_a_set_are_as_loud() {
        for (set, files) in SETS {
            let mut levels = Vec::new();
            for (number, file) in files.iter().enumerate() {
                let (sound, name) = (decoded(file), name(set, number));
                let peak = sound.iter().fold(0.0_f32, |most, one| most.max(one.abs()));
                assert!((0.1..0.99).contains(&peak), "{name}: {peak}");
                assert!((0.09..0.75).contains(&(sound.len() as f32 / 48_000.0)), "{name}");
                // it is there at once: a step which waits comes after the foot
                let begins = sound
                    .iter()
                    .position(|one| one.abs() > 0.02 * peak)
                    .expect("it is heard");
                assert!(begins < 48_000 * 12 / 1000, "{name} waits for {begins} samples");
                let end = sound[sound.len() - 48..]
                    .iter()
                    .fold(0.0_f32, |most, one| most.max(one.abs()));
                assert!(end < 0.02 * peak.max(0.5), "{name} is cut off: {end}");
                let middle = sound.iter().sum::<f32>() / sound.len() as f32;
                assert!(middle.abs() < 0.003, "{name} is off its middle: {middle}");
                levels.push(loudness(&sound));
            }
            let least = levels.iter().fold(f32::MAX, |least, one| least.min(*one));
            let most = levels.iter().fold(f32::MIN, |most, one| most.max(*one));
            assert!(most - least < 4.0, "{set}: {levels:?}");
            assert!((-36.0..-15.0).contains(&least), "{set}: {levels:?}");
        }
    }

    #[test]
    fn all_files_are_used_and_told_of() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sounds");
        let sources = std::fs::read_to_string(folder.join("SOURCES.md")).expect("the list of the recordings");
        let mut bytes = 0;
        let mut found = 0;
        for entry in std::fs::read_dir(&folder).expect("the folder").flatten() {
            let name = entry.file_name().into_string().expect("a name");
            let Some(own) = name.strip_suffix(".opus") else {
                assert!(
                    ["LICENSE", "SOURCES.md"].contains(&name.as_str()),
                    "what is {name}?"
                );
                continue;
            };
            let (set, number) = own.rsplit_once('_').expect("a set and a number");
            let number: usize = number.parse().expect("a number");
            let (_, files) = SETS
                .iter()
                .find(|(own, _)| *own == set)
                .unwrap_or_else(|| panic!("{name} is unused"));
            assert!((1..=files.len()).contains(&number), "{name} is unused");
            // a line of the table of the sets, with an address
            let row = sources
                .lines()
                .find(|line| line.starts_with('|') && line.contains(&format!("`{set}`")));
            let row = row.unwrap_or_else(|| panic!("nobody says whose {set} is"));
            assert!(row.contains("https://") && row.contains("CC0 1.0"), "{row}");
            bytes += entry.metadata().expect("its size").len();
            found += 1;
        }
        assert_eq!(found, SETS.iter().map(|(_, files)| files.len()).sum::<usize>());
        assert!(bytes < 3 << 20, "{bytes}");
    }
}
