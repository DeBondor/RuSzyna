// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/georeference.cpp, editor/editorGeoMap.cpp, editor/editorGeoreference.hpp
//! Where a scenery made after the real land lies on the map: the origin of its world in PUWG 1992 (EPSG:2180), which the
//! editors of sceneries write as `//$g PUWG1992 <easting> <northing>`. The x of the world runs to the west and its z to the
//! north of the origin.
//!
//! A scenery without the line is not on the map: its climate is that of the station which stands in, and the live weather
//! leaves it alone.

use rsz_core::glam::DVec3;
use rsz_core::math::{cos, pow, sin, tan};
use rsz_scenery::Georeference;
use rsz_text::Files;
use serde::{Deserialize, Serialize};

use crate::conditions::Place;
use crate::sky::Observer;

// the ellipsoid GRS 80 and the projection
const SEMI_MAJOR: f64 = 6_378_137.0;
const FLATTENING: f64 = 1.0 / 298.257_222_101;
const SCALE: f64 = 0.9993;
const FALSE_EASTING: f64 = 500_000.0;
const FALSE_NORTHING: f64 = -5_300_000.0;
const CENTRAL_MERIDIAN: f64 = 19.0;
/// The square of the eccentricity.
const E2: f64 = 2.0 * FLATTENING - FLATTENING * FLATTENING;
const EP2: f64 = E2 / (1.0 - E2);

/// How far into a file of the scenery its mark is looked for \[lines\].
const MARKED_LINES: usize = 200;
/// How many files are looked into: the scenery and those it includes.
const MARKED_FILES: usize = 8;

/// The point 0, 0 of the world of a scenery on the map, PUWG 1992 metres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    /// To the east.
    pub east: f64,
    /// To the north.
    pub north: f64,
}

impl Origin {
    /// The origin of a scenery which has one in Poland: the system reaches no further.
    pub fn new(georeference: Georeference) -> Option<Self> {
        match georeference {
            Georeference::Puwg1992 { east, north } => Some(Self { east, north }).filter(|o| o.in_poland()),
            Georeference::Eu07 { .. } => None,
        }
    }

    fn in_poland(self) -> bool {
        (140_000.0..=890_000.0).contains(&self.east) && (120_000.0..=800_000.0).contains(&self.north)
    }

    /// Looks for the mark in the first 200 lines of a scenery and of up to 7 files it includes near its top, as they stand:
    /// not commented out, nor moved or turned. `folder` is that of the scenery, with its slash, `scenery` the file in it.
    ///
    /// The first mark of the system PUWG 1992 counts; `None` when there is none, or when it isn't in Poland.
    pub fn find(files: &dyn Files, folder: &str, scenery: &str) -> Option<Self> {
        let mut names = vec![scenery.to_owned()];
        let mut index = 0;
        while let Some(name) = names.get(index) {
            // a file which isn't there marks nothing
            let bytes = files.open(&format!("{folder}{name}")).ok();
            let bytes = bytes.as_ref().map_or(&[][..], |bytes| bytes.as_slice());
            let mut scanner = IncludeScanner::default();
            for line in bytes.split(|byte| *byte == b'\n').take(MARKED_LINES) {
                let line = String::from_utf8_lossy(line);
                if let Some(origin) = mark(&line) {
                    return Some(origin).filter(|origin| origin.in_poland());
                }
                if index == 0
                    && names.len() < MARKED_FILES
                    && let Some(included) = scanner.take(&line)
                {
                    names.push(included);
                }
            }
            index += 1;
        }
        None
    }

    /// The place on the Earth of a point of the world \[m\].
    pub fn place(self, world: DVec3) -> Observer {
        to_degrees(self.east - world.x, self.north + world.z)
    }
}

impl From<Observer> for Place {
    fn from(place: Observer) -> Self {
        Self {
            latitude: place.latitude as f32,
            longitude: place.longitude as f32,
        }
    }
}

/// The origin of a line with a mark of the system PUWG 1992.
fn mark(line: &str) -> Option<Origin> {
    let (_, text) = line.split_once("//$g")?;
    match Georeference::from_text(text)? {
        Georeference::Puwg1992 { east, north } => Some(Origin { east, north }),
        Georeference::Eu07 { .. } => None,
    }
}

/// The place of a point in PUWG 1992 \[m\].
pub fn to_degrees(east: f64, north: f64) -> Observer {
    let x = east - FALSE_EASTING;
    let mu = (north - FALSE_NORTHING)
        / SCALE
        / (SEMI_MAJOR * (1.0 - E2 / 4.0 - 3.0 * E2 * E2 / 64.0 - 5.0 * E2 * E2 * E2 / 256.0));
    let root = (1.0 - E2).sqrt();
    let e1 = (1.0 - root) / (1.0 + root);
    // the latitude at which the central meridian is as long
    let foot = mu
        + (3.0 * e1 / 2.0 - 27.0 * pow(e1, 3.0) / 32.0) * sin(2.0 * mu)
        + (21.0 * e1 * e1 / 16.0 - 55.0 * pow(e1, 4.0) / 32.0) * sin(4.0 * mu)
        + (151.0 * pow(e1, 3.0) / 96.0) * sin(6.0 * mu)
        + (1097.0 * pow(e1, 4.0) / 512.0) * sin(8.0 * mu);
    let (sine, cosine, tangent) = (sin(foot), cos(foot), tan(foot));
    let c = EP2 * cosine * cosine;
    let t = tangent * tangent;
    let n = SEMI_MAJOR / (1.0 - E2 * sine * sine).sqrt();
    let r = SEMI_MAJOR * (1.0 - E2) / pow(1.0 - E2 * sine * sine, 1.5);
    let d = x / (n * SCALE);
    let latitude = foot
        - (n * tangent / r)
            * (d * d / 2.0 - (5.0 + 3.0 * t + 10.0 * c - 4.0 * c * c - 9.0 * EP2) * pow(d, 4.0) / 24.0
                + (61.0 + 90.0 * t + 298.0 * c + 45.0 * t * t - 252.0 * EP2 - 3.0 * c * c) * pow(d, 6.0)
                    / 720.0);
    let longitude = (d - (1.0 + 2.0 * t + c) * pow(d, 3.0) / 6.0
        + (5.0 - 2.0 * c + 28.0 * t - 3.0 * c * c + 8.0 * EP2 + 24.0 * t * t) * pow(d, 5.0) / 120.0)
        / cosine;
    Observer {
        latitude: latitude.to_degrees(),
        longitude: CENTRAL_MERIDIAN + longitude.to_degrees(),
    }
}

/// The point in PUWG 1992 \[m\] (east, north) of a place.
pub fn to_puwg(place: Observer) -> (f64, f64) {
    let phi = place.latitude.to_radians();
    let (sine, cosine, tangent) = (sin(phi), cos(phi), tan(phi));
    let n = SEMI_MAJOR / (1.0 - E2 * sine * sine).sqrt();
    let t = tangent * tangent;
    let c = EP2 * cosine * cosine;
    let a = (place.longitude - CENTRAL_MERIDIAN).to_radians() * cosine;
    let (e4, e6) = (E2 * E2, E2 * E2 * E2);
    let m = SEMI_MAJOR
        * ((1.0 - E2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * phi
            - (3.0 * E2 / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * sin(2.0 * phi)
            + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * sin(4.0 * phi)
            - (35.0 * e6 / 3072.0) * sin(6.0 * phi));
    let x = SCALE
        * n
        * (a + (1.0 - t + c) * pow(a, 3.0) / 6.0
            + (5.0 - 18.0 * t + t * t + 72.0 * c - 58.0 * EP2) * pow(a, 5.0) / 120.0);
    let y = SCALE
        * (m + n
            * tangent
            * (a * a / 2.0
                + (5.0 - t + 9.0 * c + 4.0 * c * c) * pow(a, 4.0) / 24.0
                + (61.0 - 58.0 * t + t * t + 600.0 * c - 330.0 * EP2) * pow(a, 6.0) / 720.0));
    (FALSE_EASTING + x, FALSE_NORTHING + y)
}

/// Reads a scenery line by line as its reader would as far as the includes go: what is commented out isn't read, and an
/// include inside `origin ... endorigin` or under a `rotate` other than zero is placed elsewhere than the scenery, so the
/// origin it gives isn't the scenery's.
#[derive(Default)]
struct IncludeScanner {
    in_block_comment: bool,
    rotated: bool,
    origins: u32,
    rotation_left: u8,
}

impl IncludeScanner {
    /// The file the line includes, unless it includes it moved or turned. Every line is to be given, in order.
    fn take(&mut self, line: &str) -> Option<String> {
        let line = self.uncommented(line);
        let mut included = None;
        let mut words = line.split_ascii_whitespace().enumerate();
        while let Some((index, word)) = words.next() {
            if self.rotation_left > 0 {
                self.rotation_left -= 1;
                self.rotated |= rsz_text::leading_f64(word).is_some_and(|(angle, _)| angle != 0.0);
            } else if word.eq_ignore_ascii_case("origin") {
                self.origins = self.origins.saturating_add(1);
            } else if word.eq_ignore_ascii_case("endorigin") {
                self.origins = self.origins.saturating_sub(1);
            } else if word.eq_ignore_ascii_case("rotate") {
                (self.rotation_left, self.rotated) = (3, false);
            } else if index == 0
                && word.eq_ignore_ascii_case("include")
                && self.origins == 0
                && !self.rotated
                && let Some((_, name)) = words.next()
            {
                included = Some(name.replace('\\', "/"));
            }
        }
        included
    }

    fn uncommented(&mut self, line: &str) -> String {
        let mut text = String::new();
        let mut rest = line;
        while !rest.is_empty() {
            if self.in_block_comment {
                let Some((_, after)) = rest.split_once("*/") else {
                    break;
                };
                (self.in_block_comment, rest) = (false, after);
                continue;
            }
            let Some(slash) = rest.find("//").into_iter().chain(rest.find("/*")).min() else {
                text.push_str(rest);
                break;
            };
            text.push_str(&rest[..slash]);
            if rest[slash..].starts_with("//") {
                break;
            }
            text.push(' ');
            (self.in_block_comment, rest) = (true, &rest[slash + 2..]);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_text::MemoryFiles;

    use super::*;

    fn take(scanner: &mut IncludeScanner, line: &str) -> String {
        scanner.take(line).unwrap_or_default()
    }

    // the cases of tests/unit/test_georeference.cpp
    #[test]
    fn a_plain_include_is_looked_into() {
        let mut scanner = IncludeScanner::default();
        assert_eq!(take(&mut scanner, "include a.inc end"), "a.inc");
        assert_eq!(
            take(&mut scanner, "\t INCLUDE IRT\\irt_sceneria.inc end\r"),
            "IRT/irt_sceneria.inc"
        );
        assert_eq!(take(&mut scanner, "node -1 0 none include b.inc"), "");
    }

    #[test]
    fn a_commented_out_include_is_not_looked_into() {
        let mut scanner = IncludeScanner::default();
        for line in [
            "// include a.inc end",
            "/* include a.inc end */",
            "/* the old ones",
            "include a.inc end",
        ] {
            assert_eq!(take(&mut scanner, line), "");
        }
        assert_eq!(take(&mut scanner, "*/ include b.inc end"), "b.inc");
        assert_eq!(take(&mut scanner, "// no block starts here /*"), "");
        assert_eq!(take(&mut scanner, "include c.inc end // */"), "c.inc");
    }

    #[test]
    fn a_moved_or_turned_include_is_not_looked_into() {
        let mut scanner = IncludeScanner::default();
        take(&mut scanner, "origin 100 0 200");
        take(&mut scanner, "origin 1 0 2");
        assert_eq!(take(&mut scanner, "include a.inc end"), "");
        take(&mut scanner, "endorigin");
        assert_eq!(take(&mut scanner, "include a.inc end"), "");
        take(&mut scanner, "endorigin");
        assert_eq!(take(&mut scanner, "include a.inc end"), "a.inc");
        take(&mut scanner, "rotate 0 90");
        take(&mut scanner, "0");
        assert_eq!(take(&mut scanner, "include a.inc end"), "");
        take(&mut scanner, "rotate 0 0 0");
        assert_eq!(take(&mut scanner, "include a.inc end"), "a.inc");
    }

    #[test]
    fn the_mark_is_found_in_the_scenery_or_in_what_it_includes() {
        let find = |scenery: &str, included: &str| {
            let mut files = MemoryFiles::default();
            files.insert("scenery/a.scn", scenery);
            files.insert("scenery/b.inc", included);
            Origin::find(&files, "scenery/", "a.scn")
        };
        let origin = Some(Origin {
            east: 488_000.0,
            north: 320_000.0,
        });
        assert_eq!(find("//$g PUWG1992 488 320", ""), origin);
        assert_eq!(
            find(
                "//$g EU07-424 514 441\ninclude b.inc end",
                "//$g PUWG1992 488000 320000\r\n"
            ),
            origin
        );
        assert_eq!(
            find(
                "include missing.inc end\ninclude b.inc end",
                "//$g PUWG1992 488 320"
            ),
            origin
        );
        assert_eq!(find("//$g UTM34 488 320", ""), None);
        // out of Poland, and too far down
        assert_eq!(find("//$g PUWG1992 5 5", ""), None);
        assert_eq!(
            find(&format!("{}//$g PUWG1992 488 320", "\n".repeat(200)), ""),
            None
        );
    }

    #[test]
    fn places_go_to_the_map_and_back() {
        // the central meridian is 500 km east
        let (east, _) = to_puwg(Observer {
            latitude: 52.0,
            longitude: 19.0,
        });
        assert!((east - 500_000.0).abs() < 1e-6);
        for (latitude, longitude) in [(49.2, 14.3), (52.23, 21.01), (54.7, 23.9), (50.06, 19.94)] {
            let (east, north) = to_puwg(Observer { latitude, longitude });
            let back = to_degrees(east, north);
            let off = (
                (back.latitude - latitude).abs(),
                (back.longitude - longitude).abs(),
            );
            // the series is cut off: a centimetre at the edges of the country
            assert!(off.0 < 2e-7 && off.1 < 2e-7, "{latitude} {longitude}: {off:?}");
        }
        // a kilometre to the west of the origin is a kilometre along the x of the world
        let origin = Origin {
            east: 500_000.0,
            north: 500_000.0,
        };
        let west = origin.place(DVec3::new(1000.0, 0.0, 0.0));
        assert!(west.longitude < 19.0);
        assert!(origin.place(DVec3::new(0.0, 0.0, 1000.0)).latitude > origin.place(DVec3::ZERO).latitude);
    }

    proptest! {
        #[test]
        fn garbage_is_no_place_or_one_in_poland(text in "(//\\$g|PUWG1992|include|b.inc|end|/\\*|\\*/|ź|-?[0-9]{1,7}|1e99|nan|\n| ){0,40}") {
            let mut files = MemoryFiles::default();
            files.insert("a.scn", text.clone());
            files.insert("b.inc", text);
            if let Some(origin) = Origin::find(&files, "", "a.scn") {
                prop_assert!(origin.in_poland());
            }
        }
    }
}
