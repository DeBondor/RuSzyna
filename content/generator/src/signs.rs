// SPDX-License-Identifier: MPL-2.0
//! The signs: one picture with all of them, and where each is.

use crate::image::{Image, Rgba, solid};
use crate::mesh::Paint;

const WHITE: Rgba = solid([240, 240, 236]);
const BLACK: Rgba = solid([24, 24, 26]);
const BLUE: Rgba = solid([24, 62, 122]);
const YELLOW: Rgba = solid([240, 196, 36]);
const GREEN: Rgba = solid([20, 108, 66]);
const RED: Rgba = solid([190, 30, 28]);

/// The sides of the picture.
const SIZE: (i64, i64) = (512, 512);

/// A sign: what it is called, its size in pixels, its ground and its letters, and the lines on it.
struct Sign {
    key: &'static str,
    size: (i64, i64),
    colours: (Rgba, Rgba),
    lines: &'static [&'static str],
}

const fn sign(
    key: &'static str,
    size: (i64, i64),
    colours: (Rgba, Rgba),
    lines: &'static [&'static str],
) -> Sign {
    Sign {
        key,
        size,
        colours,
        lines,
    }
}

const INFO: (Rgba, Rgba) = (BLUE, WHITE);
const PLAIN: (Rgba, Rgba) = (WHITE, BLACK);
const POST: (i64, i64) = (32, 32);
const TWO: (i64, i64) = (128, 64);

/// All signs, sorted by height so that they fill the picture well.
const SIGNS: [Sign; 39] = [
    sign("TESTOWO", (256, 64), INFO, &["TESTOWO"]),
    sign("PROBOWICE", (256, 64), INFO, &["PRÓBOWICE"]),
    sign("ROZKLAD", TWO, PLAIN, &["ROZKŁAD JAZDY", "TIMETABLE"]),
    sign("WYJSCIE", TWO, (GREEN, WHITE), &["WYJŚCIE", "EXIT"]),
    sign("PERON1", TWO, INFO, &["PERON 1", "PLATFORM 1"]),
    sign("POCZEKALNIA", TWO, INFO, &["POCZEKALNIA", "WAITING ROOM"]),
    sign("KLADKA", TWO, INFO, &["PRZEJŚCIE GÓRĄ", "USE THE BRIDGE"]),
    sign("ZAKAZ", TWO, (WHITE, RED), &["WSTĘP WZBRONIONY", "NO ENTRY"]),
    sign(
        "UWAGA",
        TWO,
        (YELLOW, BLACK),
        &["UWAGA, POCIĄG", "BEWARE OF TRAINS"],
    ),
    sign("KASA", TWO, INFO, &["KASA", "TICKETS"]),
    sign(
        "NAPIECIE",
        TWO,
        (YELLOW, RED),
        &["WYSOKIE NAPIĘCIE", "HIGH VOLTAGE"],
    ),
    sign("WC", TWO, INFO, &["TOALETA", "TOILET"]),
    sign("SKLEP", TWO, (RED, WHITE), &["SKLEP", "SHOP"]),
    sign("PODSTACJA", TWO, PLAIN, &["PODSTACJA", "SUBSTATION"]),
    sign(
        "PLAN",
        TWO,
        PLAIN,
        &[
            "101  10.05",
            "102  11.20",
            "103  12.05",
            "104  13.20",
            "105  14.05",
        ],
    ),
    sign("PRZEJAZD", (64, 64), (YELLOW, BLACK), &["", "STOP", ""]),
    sign("DOM12", POST, INFO, &["12"]),
    sign("DOM14", POST, INFO, &["14"]),
    sign("V4", POST, (YELLOW, BLACK), &["4"]),
    sign("V6", POST, (YELLOW, BLACK), &["6"]),
    sign("V7", POST, (YELLOW, BLACK), &["7"]),
    sign("V8", POST, (YELLOW, BLACK), &["8"]),
    sign("W4", POST, PLAIN, &["W4"]),
    sign("KM0,0", POST, PLAIN, &["0", "0"]),
    sign("KM0,5", POST, PLAIN, &["0", "5"]),
    sign("KM1,0", POST, PLAIN, &["1", "0"]),
    sign("KM1,5", POST, PLAIN, &["1", "5"]),
    sign("KM2,0", POST, PLAIN, &["2", "0"]),
    sign("KM2,5", POST, PLAIN, &["2", "5"]),
    sign("KM3,0", POST, PLAIN, &["3", "0"]),
    sign("KM3,5", POST, PLAIN, &["3", "5"]),
    sign("A", POST, (RED, WHITE), &["A"]),
    sign("B1", POST, (RED, WHITE), &["B1"]),
    sign("B2", POST, (RED, WHITE), &["B2"]),
    sign("C1", POST, (RED, WHITE), &["C1"]),
    sign("C2", POST, (RED, WHITE), &["C2"]),
    sign("D", POST, (RED, WHITE), &["D"]),
    sign("TM", POST, (BLUE, WHITE), &["TM"]),
    sign("O", POST, (RED, WHITE), &["O"]),
];

/// The places of the signs, in the order of the list: left, top, width, height.
fn places() -> Vec<[i64; 4]> {
    let (mut x, mut y, mut row) = (0, 0, 0);
    SIGNS
        .iter()
        .map(|s| {
            if x + s.size.0 > SIZE.0 {
                (x, y, row) = (0, y + row, 0);
            }
            let place = [x, y, s.size.0, s.size.1];
            x += s.size.0;
            row = row.max(s.size.1);
            place
        })
        .collect()
}

/// The picture with all signs.
pub fn picture() -> Image {
    let mut out = Image::new(SIZE.0 as usize, SIZE.1 as usize, solid([128; 3]));
    for (s, [x, y, w, h]) in SIGNS.iter().zip(places()) {
        let (ground, letters) = s.colours;
        out.rect(x, y, w, h, ground);
        out.frame([x + 1, y + 1, w - 2, h - 2], 1, letters);
        let n = s.lines.len() as i64;
        let height = (h - 6) / n;
        // all lines as large as the longest one can be
        let longest = s.lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as i64;
        let size = ((w - 8) / (longest * 6)).min(height / 11).max(1);
        for (i, line) in s.lines.iter().enumerate() {
            let left = x + (w - (line.chars().count() as i64 * 6 - 1) * size) / 2;
            let top = y + 3 + height * i as i64 + (height - 11 * size) / 2;
            out.text(left, top, size, line, letters);
        }
    }
    out
}

/// The paint which shows a sign. An unknown one is a mistake in the generator; the tests ask for all that are used.
pub fn paint(key: &str) -> Paint {
    let i = SIGNS.iter().position(|s| s.key == key);
    let [x, y, w, h] = i.and_then(|i| places().get(i).copied()).unwrap_or([0, 0, 1, 1]);
    // half a pixel inside, so that the neighbours don't show
    let u = |p: i64, d: f64| (p as f64 + d) / SIZE.0 as f64;
    let t = |p: i64, d: f64| 1.0 - (p as f64 + d) / SIZE.1 as f64;
    Paint::Piece([u(x, 0.5), t(y + h, -0.5), u(x + w, -0.5), t(y, 0.5)])
}

/// How wide a sign is for its height.
pub fn shape(key: &str) -> f64 {
    let found = SIGNS.iter().find(|s| s.key == key);
    found.map_or(1.0, |s| s.size.0 as f64 / s.size.1 as f64)
}

/// Whether there is such a sign.
pub fn known(key: &str) -> bool {
    SIGNS.iter().any(|s| s.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_fit_and_do_not_overlap() {
        let places = places();
        for (i, a) in places.iter().enumerate() {
            assert!(a[0] + a[2] <= SIZE.0 && a[1] + a[3] <= SIZE.1, "{}", SIGNS[i].key);
            for b in &places[i + 1..] {
                let apart =
                    a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn texts_fit_on_their_signs() {
        for s in &SIGNS {
            for line in s.lines {
                assert!(
                    line.chars().count() as i64 * 6 <= s.size.0 - 8 + 1,
                    "{}: {line}",
                    s.key
                );
            }
        }
    }
}
