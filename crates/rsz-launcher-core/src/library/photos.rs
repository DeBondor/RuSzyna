// SPDX-License-Identifier: MPL-2.0
//! The large pictures the game comes with for its menu, taken by its players: which there are, and which goes with a train.

use rsz_vfs::Vfs;
use serde::{Deserialize, Serialize};

/// Their folder in the game.
const FOLDER: &str = "textures/ui/backgrounds";
/// The formats which are taken.
const EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "bmp"];
/// The most which are listed.
const MOST: usize = 500;

/// A large picture.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Photo {
    /// Its file, for [`Request::Picture`](crate::launcher::Request::Picture).
    pub path: String,
    /// Where on it the train stands, in hundredths of its width and height: whatever is cut away, this stays.
    pub focus: (u8, u8),
}

/// Where a train stands on a picture nobody looked at: a little below the middle.
const USUAL_FOCUS: (u8, u8) = (50, 57);

/// What is known of a picture by its name.
struct Known {
    /// Its file without the ending.
    name: &'static str,
    /// The series on it. A train led by one of them gets it first.
    series: &'static [&'static str],
    /// It shows coaches or a platform.
    people: bool,
    /// It shows wagons or a yard.
    goods: bool,
    /// The line has wires.
    wires: bool,
    /// Where the train stands on it, in hundredths.
    focus: (u8, u8),
}

const fn known(
    name: &'static str,
    series: &'static [&'static str],
    [people, goods, wires]: [bool; 3],
    focus: (u8, u8),
) -> Known {
    Known {
        name,
        series,
        people,
        goods,
        wires,
        focus,
    }
}

/// The table entry of a picture, by the name of its file.
fn about(path: &str) -> Option<&'static Known> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    KNOWN.iter().find(|known| known.name.eq_ignore_ascii_case(name))
}

const ELF: &[&str] = &["en76", "en96", "22we", "21we", "34we", "elf"];
const IMPULS: &[&str] = &["impuls", "45we", "31we", "35we", "36we", "27we", "37we"];
const UNITS: &[&str] = &["en57", "en71", "ed72", "ew55"];
const VECTRON: &[&str] = &["vectron", "x4e", "x4ec", "eu46", "br193", "br191"];

/// The pictures of the game in its version of December 2026. Others are taken for any train.
const KNOWN: [Known; 37] = [
    known("1", &[], [false, true, true], (40, 62)),
    known("2", &[], [true, false, true], (50, 57)),
    known("3", &["e189", "es64f4"], [false, true, true], (50, 65)),
    known("4", &["eu44", "es64u4"], [true, false, true], (50, 57)),
    known("5", &["et42", "et40"], [false, true, true], (76, 58)),
    known("6", &[], [true, false, false], (40, 62)),
    known("7", ELF, [true, false, true], (46, 55)),
    known("8", &["su42", "sp42"], [true, false, false], (42, 48)),
    known(
        "9",
        &["e6act", "et43", "et25", "dragon"],
        [false, true, true],
        (46, 64),
    ),
    known("10", &["tem2", "sm48"], [false, true, false], (42, 62)),
    known("11", &[], [true, false, false], (42, 55)),
    known("12", UNITS, [true, false, true], (60, 62)),
    known("13", &["et41"], [false, true, true], (56, 60)),
    known("utk", &["et22"], [false, true, true], (62, 50)),
    known("bipa", &[], [true, false, false], (50, 57)),
    known("ep05", &["ep05", "eu05"], [true, false, true], (48, 60)),
    known("ep09", &["ep09"], [true, false, true], (46, 54)),
    known("l104", &[], [false, false, false], (42, 55)),
    known("cd754", &["754", "753", "750"], [true, false, false], (52, 55)),
    known("kible", UNITS, [true, false, true], (64, 60)),
    known("lk204", &["sm42", "6dg", "sm41"], [false, true, false], (48, 46)),
    known("impuls", IMPULS, [true, false, true], (62, 50)),
    known("rumuny", &["st43", "060da"], [true, true, false], (34, 60)),
    known("stonka", &["sm42", "6dg", "sm41"], [false, true, false], (62, 60)),
    known("mlynary", &[], [false, true, false], (58, 55)),
    known(
        "trivia2",
        &["ep07", "eu07", "ep08", "4e", "303e"],
        [true, false, true],
        (60, 64),
    ),
    known("vec_ell", VECTRON, [false, true, true], (42, 58)),
    known(
        "eu07-424",
        &["eu07", "ep07", "eu06", "ep08", "4e", "303e"],
        [true, false, true],
        (50, 57),
    ),
    known("vectrony", VECTRON, [true, false, true], (50, 57)),
    known("f11_editor", UNITS, [true, false, true], (60, 60)),
    known(
        "pl_trivia3",
        &["e189", "eu45", "es64f4"],
        [false, true, true],
        (46, 60),
    ),
    known(
        "marokanczyk",
        &["et22", "eu22", "201e"],
        [false, true, true],
        (56, 58),
    ),
    known(
        "galicja_promo",
        &["eu43", "e186", "e483", "traxx"],
        [false, true, true],
        (52, 58),
    ),
    known("vectron_wlochy", VECTRON, [true, true, true], (50, 60)),
    known("vectron_dystans", VECTRON, [false, false, true], (50, 57)),
    known("koleje_mazowieckie", UNITS, [true, false, true], (48, 60)),
    known("lk104_elektryfikacja", &[], [false, true, false], (50, 57)),
];

/// The large pictures of a game, in the order of their names.
pub fn photos(vfs: &Vfs) -> Vec<Photo> {
    let Ok(files) = vfs.files_in(FOLDER) else {
        return Vec::new();
    };
    let mut found: Vec<Photo> = files
        .filter(|file| {
            file.path()
                .extension()
                .is_some_and(|ending| EXTENSIONS.iter().any(|known| ending.eq_ignore_ascii_case(known)))
        })
        .map(|file| {
            let path = file.path().to_string();
            let focus = about(&path).map_or(USUAL_FOCUS, |known| known.focus);
            Photo { path, focus }
        })
        .collect();
    found.sort_by_key(|photo| photo.path.to_lowercase());
    found.truncate(MOST);
    found
}

/// What a picture has to go with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Subject<'a> {
    /// Everything which names the vehicle at the head: its series, its folder, its skin.
    pub vehicle: &'a str,
    /// The train carries people.
    pub people: bool,
    /// The train carries goods.
    pub goods: bool,
    /// It needs a wire.
    pub wires: bool,
    /// Tells trains apart for which several pictures are as good, so that each keeps its own.
    pub seed: u64,
}

/// Whether a series is in the names of a vehicle, from the beginning of a word: "104e" is no "4e", but "en57al" is an "en57".
fn names(vehicle: &str, series: &str) -> bool {
    vehicle.match_indices(series).any(|(at, _)| {
        let before = vehicle.get(..at).and_then(|before| before.chars().next_back());
        !before.is_some_and(char::is_alphanumeric)
    })
}

/// The picture for a train: one of its series if there is one, else one of its kind.
pub fn photo_for<'p>(photos: &'p [Photo], of: Subject<'_>) -> Option<&'p Photo> {
    let vehicle = of.vehicle.to_lowercase();
    let rank = |photo: &Photo| {
        let Some(known) = about(&photo.path) else {
            return 1;
        };
        if known.series.iter().any(|series| names(&vehicle, series)) {
            // a picture of the series with the right kind of train is better still
            return 8 + i32::from((of.people && known.people) || (of.goods && known.goods));
        }
        // a locomotive which is large on the picture belongs to its own series only
        let foreign = if known.series.is_empty() { 0 } else { 3 };
        let kind = i32::from(of.people == known.people) + i32::from(of.goods == known.goods);
        3 + 2 * i32::from(of.wires == known.wires) + kind - foreign
    };
    let best = photos.iter().map(rank).max()?;
    let equal: Vec<&Photo> = photos.iter().filter(|photo| rank(photo) == best).collect();
    equal.get((of.seed % equal.len().max(1) as u64) as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Photo> {
        let path = |name: &str| Photo {
            path: format!("{FOLDER}/{name}.png"),
            ..Photo::default()
        };
        KNOWN.iter().map(|known| path(known.name)).collect()
    }

    fn name(of: Subject<'_>) -> String {
        let photos = all();
        let photo = photo_for(&photos, of).unwrap();
        photo
            .path
            .rsplit('/')
            .next()
            .unwrap()
            .trim_end_matches(".png")
            .to_owned()
    }

    #[test]
    fn a_series_gets_its_picture() {
        for (vehicle, expected) in [
            ("EP09 pkp/ep09_v1 104E-046", &["ep09"][..]),
            ("pkp/sm42_v1 6Da SM42-1106", &["stonka", "lk204"]),
            ("PKP/ST43_V1", &["rumuny"]),
            (
                "pkp/en57_v2",
                &["12", "kible", "f11_editor", "koleje_mazowieckie"],
            ),
            ("pkp/et22_v3 201E", &["marokanczyk", "utk"]),
            ("pkp/4e_v1 EU07-217", &["eu07-424", "trivia2"]),
        ] {
            for seed in 0..9 {
                let found = name(Subject {
                    vehicle,
                    seed,
                    ..Subject::default()
                });
                assert!(expected.contains(&&*found), "{vehicle} got {found}");
            }
        }
    }

    #[test]
    fn others_get_one_of_their_kind_and_keep_it() {
        let of = |seed| Subject {
            vehicle: "pkp/su46_v2 303d",
            people: true,
            seed,
            ..Subject::default()
        };
        let found: std::collections::BTreeSet<String> = (0..20).map(|seed| name(of(seed))).collect();
        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["11", "6", "bipa"]);
        assert_eq!(name(of(7)), name(of(7)));
    }

    #[test]
    fn unknown_pictures_are_better_than_none() {
        let own = [Photo {
            path: "textures/ui/backgrounds/mine.jpg".to_owned(),
            ..Photo::default()
        }];
        assert_eq!(photo_for(&own, Subject::default()), own.first());
        assert_eq!(photo_for(&[], Subject::default()), None);
    }

    #[test]
    fn no_picture_is_named_twice() {
        let names: std::collections::BTreeSet<_> = KNOWN.iter().map(|known| known.name).collect();
        assert_eq!(names.len(), KNOWN.len());
        for series in KNOWN.iter().flat_map(|known| known.series) {
            assert_eq!(*series, series.to_lowercase());
        }
    }
}
