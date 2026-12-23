// SPDX-License-Identifier: MPL-2.0
//! Guesses at what may have been meant by the name of something which isn't there.

use std::collections::HashMap;

use rayon::prelude::*;
use rsz_model::TEXTURE_EXTENSIONS;
use rsz_vfs::Vfs;

use crate::fault::{Fault, Hint, Kind};
use crate::find::strip_extension;

/// Names shorter than that are like too many others.
const SHORTEST: usize = 4;
/// The most names of a scenery to look for others like them.
const MOST_NAMES: usize = 200;

/// The files of a kind, by their names without folders and extensions.
struct Files {
    by_name: HashMap<String, Vec<String>>,
    by_folder: HashMap<String, Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Family {
    Models,
    Textures,
    Sounds,
    Vehicles,
    Texts,
}

impl Family {
    fn of_extension(extension: &str) -> Option<Self> {
        Some(match extension {
            "e3d" | "t3d" => Self::Models,
            "mat" => Self::Textures,
            "ogg" | "flac" | "wav" | "opus" | "mp3" => Self::Sounds,
            "fiz" => Self::Vehicles,
            "inc" | "ctr" | "scm" | "txt" => Self::Texts,
            other if TEXTURE_EXTENSIONS.contains(&other) => Self::Textures,
            _ => return None,
        })
    }

    fn of_kind(kind: Kind) -> Option<Self> {
        Some(match kind {
            Kind::MissingModel => Self::Models,
            Kind::MissingTexture | Kind::MissingSkin => Self::Textures,
            Kind::MissingSound => Self::Sounds,
            Kind::MissingVehicle => Self::Vehicles,
            Kind::MissingInclude | Kind::MissingTimetable => Self::Texts,
            _ => return None,
        })
    }
}

/// Gives hints to the faults about missing files which don't have one.
pub(crate) fn add_hints(vfs: &Vfs, faults: &mut [Fault]) {
    if !faults
        .iter()
        .any(|fault| fault.hint.is_none() && Family::of_kind(fault.kind).is_some())
    {
        return;
    }
    let mut families: HashMap<Family, Files> = HashMap::new();
    for file in vfs.walk("").into_iter().flatten() {
        let path = file.path();
        let Some(family) = path.extension().and_then(Family::of_extension) else {
            continue;
        };
        let stem = strip_extension(path.key()).to_owned();
        let (folder, name) = stem.rsplit_once('/').unwrap_or(("", &stem));
        let files = families.entry(family).or_insert_with(|| Files {
            by_name: HashMap::new(),
            by_folder: HashMap::new(),
        });
        let folder = files.by_folder.entry(folder.to_owned()).or_default();
        folder.push(name.to_owned());
        let place = files.by_name.entry(name.to_owned()).or_default();
        place.push(path.as_str().to_owned());
    }
    faults.par_iter_mut().for_each(|fault| {
        let files = Family::of_kind(fault.kind).and_then(|family| families.get(&family));
        if let (None, Some(files)) = (&fault.hint, files) {
            fault.hint = files.hint(fault);
        }
    });
}

impl Files {
    fn hint(&self, fault: &Fault) -> Option<Hint> {
        let target = fault.target.replace('\\', "/").to_lowercase();
        let target = strip_extension(&target);
        let (folder, name) = target.rsplit_once('/').unwrap_or(("", target));
        if let Some(places) = self.by_name.get(name) {
            // the one which shares most with the place it is asked from
            let from = fault.at.file.to_lowercase();
            let nearest = places.iter().max_by_key(|path| {
                (
                    shared_start(&path.to_lowercase(), &from),
                    std::cmp::Reverse(*path),
                )
            })?;
            return Some(Hint::Elsewhere(nearest.clone()));
        }
        let own = fault.at.file.to_lowercase();
        let own = own.rsplit_once('/').map_or("", |(folder, _)| folder);
        let folders = [
            join(&fault.detail.to_lowercase(), folder),
            join("models", folder),
            join("textures", folder),
            join("sounds", folder),
            join("scenery", folder),
            join("dynamic", folder),
            join(own, folder),
        ];
        folders
            .iter()
            .filter_map(|folder| self.by_folder.get(folder))
            .find_map(|names| nearest(name, names.iter().map(String::as_str)))
            .map(|name| match folder {
                "" => Hint::Similar(name.to_owned()),
                folder => Hint::Similar(format!("{folder}/{name}")),
            })
    }
}

fn join(base: &str, folder: &str) -> String {
    let base = base.trim_end_matches('/');
    match (base, folder) {
        ("", other) | (other, "") => other.to_owned(),
        _ => format!("{base}/{folder}"),
    }
}

fn shared_start(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count()
}

/// Gives names much like those which are missing, for as many of them as doesn't take long.
pub(crate) struct Names<'n> {
    known: Vec<&'n str>,
    left: usize,
}

impl<'n> Names<'n> {
    pub fn new(known: impl IntoIterator<Item = &'n str>) -> Self {
        let mut known: Vec<&str> = known.into_iter().collect();
        known.sort_unstable();
        Self {
            known,
            left: MOST_NAMES,
        }
    }

    pub fn hint(&mut self, name: &str) -> Option<Hint> {
        self.left = self.left.checked_sub(1)?;
        nearest(name, self.known.iter().copied()).map(|name| Hint::Similar(name.to_owned()))
    }
}

/// The name nearest to the one given, if there is one near enough.
pub(crate) fn nearest<'n>(name: &str, known: impl IntoIterator<Item = &'n str>) -> Option<&'n str> {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    if name.len() < SHORTEST {
        return None;
    }
    let digits = |text: &[char]| -> String { text.iter().filter(|c| c.is_ascii_digit()).collect() };
    let own_digits = digits(&name);
    let mut best: Option<(usize, &str)> = None;
    let mut row = Vec::new();
    for other in known {
        // in most names one letter is one byte; this only spares work
        if other.len() + 4 < name.len() || other.len() > 2 * name.len() + 4 {
            continue;
        }
        let letters: Vec<char> = other.to_lowercase().chars().collect();
        let limit = best.map_or(2, |(distance, _)| distance.saturating_sub(1));
        let limit = if name.len() < 8 { limit.min(1) } else { limit };
        // another number is another thing: `track12` isn't a slip for `track13`
        if letters == name || digits(&letters) != own_digits {
            continue;
        }
        if let Some(distance) = distance(&name, &letters, limit, &mut row) {
            best = Some((distance, other));
            if distance <= 1 {
                break;
            }
        }
    }
    best.map(|(_, name)| name)
}

/// How many letters have to be put in, taken out or changed, if it's no more than the limit.
fn distance(a: &[char], b: &[char], limit: usize, row: &mut Vec<usize>) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    row.clear();
    row.extend(0..=b.len());
    for (i, x) in a.iter().enumerate() {
        let mut corner = i;
        let mut left = i + 1;
        let mut least = left;
        if let Some(first) = row.first_mut() {
            *first = left;
        }
        for (y, cell) in b.iter().zip(row.iter_mut().skip(1)) {
            let changed = corner + usize::from(x != y);
            corner = *cell;
            left = changed.min(corner + 1).min(left + 1);
            *cell = left;
            least = least.min(left);
        }
        if least > limit {
            return None;
        }
    }
    row.last().copied().filter(|&distance| distance <= limit)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_text::Location;

    use super::*;
    use crate::testing::Game;

    #[test]
    fn slips_are_found_and_other_numbers_are_not() {
        let known = ["semafor_a", "semafor_b1", "peron"];
        assert_eq!(nearest("semafor_a2", known), None);
        assert_eq!(nearest("semafr_a", known), Some("semafor_a"));
        assert_eq!(nearest("SEMAFOR-A", known), Some("semafor_a"));
        assert_eq!(nearest("per", known), None);
        assert_eq!(nearest("peroon", known), Some("peron"));
        assert_eq!(nearest("something", known), None);
    }

    #[test]
    fn files_elsewhere_and_alike_are_told() {
        let game = Game::new(&[
            ("models/a/house.e3d", ""),
            ("models/b/house.e3d", ""),
            ("models/b/church.t3d", ""),
        ]);
        let hint = |target: &str| {
            let mut faults = [Fault::new(
                Kind::MissingModel,
                Location::new("scenery/x.scn", 1),
                target,
            )];
            add_hints(&game.vfs(), &mut faults);
            faults[0].hint.clone()
        };
        assert_eq!(
            hint("c/house"),
            Some(Hint::Elsewhere("models/a/house.e3d".into()))
        );
        assert_eq!(hint("b/churh"), Some(Hint::Similar("b/church".into())));
        assert_eq!(hint("b/tower"), None);
    }

    proptest! {
        #[test]
        fn distances_agree_with_the_slow_way(a in "[ab]{0,7}", b in "[abc]{0,7}") {
            fn slow(a: &[char], b: &[char]) -> usize {
                match (a.split_first(), b.split_first()) {
                    (None, _) => b.len(),
                    (_, None) => a.len(),
                    (Some((x, a1)), Some((y, b1))) if x == y => slow(a1, b1),
                    (Some((_, a1)), Some((_, b1))) => 1 + slow(a1, b).min(slow(a, b1)).min(slow(a1, b1)),
                }
            }
            let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
            let right = slow(&a, &b);
            prop_assert_eq!(distance(&a, &b, 2, &mut Vec::new()), (right <= 2).then_some(right));
        }
    }
}
