// SPDX-License-Identifier: MPL-2.0
//! The texture of the cab: a palette, the faces of the instruments and the labels under the switches.

use crate::image::{Image, Rgba, solid};
use crate::math::{cos, rad, sin};
use crate::mesh::Paint;
use crate::palette::{COLOURS, piece};

/// The texture is a square of so many pixels.
const SIDE: i64 = 512;
/// The faces are squares of so many pixels in the right half.
const FACE: i64 = 128;
/// The labels are so large, below everything else.
const LABEL: (i64, i64) = (102, 24);
const LABELS_FROM: i64 = 392;
/// The needle turns by this angle from one end of its scale to the other, and rests at the first.
pub const SWEEP: f64 = 270.0;

/// The face of an instrument.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub key: &'static str,
    unit: &'static str,
    /// The value at the end of the scale, and the steps with a number.
    pub full: f64,
    step: f64,
}

/// All faces.
pub const FACES: [Face; 8] = [
    Face {
        key: "speed",
        unit: "KM/H",
        full: 160.0,
        step: 20.0,
    },
    Face {
        key: "current",
        unit: "A",
        full: 800.0,
        step: 200.0,
    },
    Face {
        key: "voltage",
        unit: "KV",
        full: 4.0,
        step: 1.0,
    },
    Face {
        key: "battery",
        unit: "V",
        full: 160.0,
        step: 40.0,
    },
    Face {
        key: "pipe",
        unit: "BAR",
        full: 10.0,
        step: 2.0,
    },
    Face {
        key: "cylinder",
        unit: "BAR",
        full: 6.0,
        step: 1.0,
    },
    Face {
        key: "tank",
        unit: "BAR",
        full: 12.0,
        step: 3.0,
    },
    Face {
        key: "clock",
        unit: "",
        full: 0.0,
        step: 0.0,
    },
];

/// The labels: a key, what it says in Polish and in English.
pub const LABELS: [(&str, &str, &str); 24] = [
    ("security", "CZUWAK", "VIGILANCE"),
    ("breaker_close", "WYŁ. SZYBKI ZAŁ.", "BREAKER ON"),
    ("breaker_open", "WYŁ. SZYBKI WYŁ.", "BREAKER OFF"),
    ("contactors", "STYCZNIKI WYŁ.", "MOTORS OFF"),
    ("fuse", "NADMIAROWY", "OVERLOAD RESET"),
    ("releaser", "LUZOWANIE", "RELEASE"),
    ("sand", "PIASEK", "SAND"),
    ("antislip", "PRZECIWPOŚLIZG", "ANTI-SLIP"),
    ("horn", "SYRENA", "HORN"),
    ("battery", "BATERIA", "BATTERY"),
    ("pant_front", "PANTOGRAF 1", "PANTOGRAPH 1"),
    ("pant_rear", "PANTOGRAF 2", "PANTOGRAPH 2"),
    ("converter", "PRZETWORNICA", "CONVERTER"),
    ("compressor", "SPRĘŻARKA", "COMPRESSOR"),
    ("heating", "OGRZEWANIE", "TRAIN HEATING"),
    ("lamp_top", "REFLEKTOR", "TOP LAMP"),
    ("lamp_left", "LAMPA LEWA", "LEFT LAMP"),
    ("lamp_right", "LAMPA PRAWA", "RIGHT LAMP"),
    ("end_left", "KOŃCOWA LEWA", "LEFT TAIL"),
    ("end_right", "KOŃCOWA PRAWA", "RIGHT TAIL"),
    ("cab_light", "ŚWIATŁO KABINY", "CAB LIGHT"),
    ("desk_light", "ŚWIATŁO PULPITU", "DESK LIGHT"),
    ("door_left", "DRZWI LEWE", "LEFT DOORS"),
    ("door_right", "DRZWI PRAWE", "RIGHT DOORS"),
];

fn square(i: usize) -> (i64, i64) {
    (SIDE / 2 + (i as i64 % 2) * FACE, i as i64 / 2 * 98)
}

/// The face of an instrument.
pub fn face(key: &str) -> Paint {
    let i = FACES.iter().position(|f| f.key == key).unwrap_or(0);
    let (x, y) = square(i);
    // the dial is round and as wide as its square is high
    let (x, y) = ((x + (FACE - 96) / 2) as f64, y as f64);
    piece((SIDE as f64, SIDE as f64), [x, y, x + 96.0, y + 96.0])
}

/// A label.
pub fn label(key: &str) -> Paint {
    let i = LABELS.iter().position(|l| l.0 == key).unwrap_or(0) as i64;
    let (x, y) = ((i % 5 * LABEL.0) as f64, (LABELS_FROM + i / 5 * LABEL.1) as f64);
    piece(
        (SIDE as f64, SIDE as f64),
        [
            x + 1.0,
            y + 1.0,
            x + LABEL.0 as f64 - 1.0,
            y + LABEL.1 as f64 - 1.0,
        ],
    )
}

/// The picture with everything.
pub fn picture() -> Image {
    let mut p = Image::new(SIDE as usize, SIDE as usize, solid(COLOURS[47]));
    let cell = SIDE / 16;
    for (i, c) in COLOURS.iter().enumerate() {
        p.rect(
            (i % 8) as i64 * cell,
            (i / 8) as i64 * cell,
            cell,
            cell,
            solid(*c),
        );
    }
    let (black, white) = (solid([22, 23, 26]), solid([238, 238, 230]));
    for (i, f) in FACES.iter().enumerate() {
        let (x, y) = square(i);
        let (cx, cy) = (x + FACE / 2, y + 48);
        p.rect(x, y, FACE, 98, solid(COLOURS[38]));
        p.disc(cx, cy, 47, solid([110, 112, 116]));
        p.disc(cx, cy, 44, black);
        if f.key == "clock" {
            clock(&mut p, (cx, cy), white);
        } else {
            scale(&mut p, f, (cx, cy), white);
        }
    }
    for (i, (_, polish, english)) in LABELS.iter().enumerate() {
        let i = i as i64;
        let (x, y) = (i % 5 * LABEL.0, LABELS_FROM + i / 5 * LABEL.1);
        p.rect(x, y, LABEL.0, LABEL.1, black);
        for (row, text) in [polish, english].into_iter().enumerate() {
            let left = x + (LABEL.0 - text.chars().count() as i64 * 6) / 2;
            p.text(left, y + 1 + row as i64 * 11, 1, text, white);
        }
    }
    p
}

fn ray(p: &mut Image, (cx, cy): (i64, i64), degrees: f64, from: i64, to: i64, thick: i64, c: Rgba) {
    let (s, k) = (sin(rad(degrees)), cos(rad(degrees)));
    for r in from * 2..to * 2 {
        let r = r as f64 * 0.5;
        let (x, y) = (cx as f64 + s * r, cy as f64 - k * r);
        p.rect(x.round() as i64, y.round() as i64, thick, thick, c);
    }
}

fn scale(p: &mut Image, f: &Face, centre: (i64, i64), c: Rgba) {
    let steps = (f.full / f.step).round() as i64;
    for i in 0..=steps * 5 {
        let angle = SWEEP * (i as f64 / (steps * 5) as f64 - 0.5);
        let long = i % 5 == 0;
        ray(
            p,
            centre,
            angle,
            if long { 35 } else { 39 },
            43,
            if long { 2 } else { 1 },
            c,
        );
        if long {
            let text = format!("{}", (f.step * (i / 5) as f64).round() as i64);
            let (x, y) = (
                centre.0 as f64 + sin(rad(angle)) * 26.0,
                centre.1 as f64 - cos(rad(angle)) * 26.0,
            );
            // the letters have two empty rows above them
            let left = x.round() as i64 - text.len() as i64 * 3;
            p.text(left, y.round() as i64 - 6, 1, &text, c);
        }
    }
    let left = centre.0 - f.unit.len() as i64 * 3;
    p.text(left, centre.1 + 28, 1, f.unit, c);
}

fn clock(p: &mut Image, centre: (i64, i64), c: Rgba) {
    for i in 0..60 {
        let long = i % 5 == 0;
        ray(
            p,
            centre,
            f64::from(i) * 6.0,
            if long { 34 } else { 40 },
            43,
            if long { 2 } else { 1 },
            c,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_into_the_picture() {
        let last = FACES.len() - 1;
        assert!(square(last).1 + 98 <= LABELS_FROM);
        assert!(LABELS_FROM + (LABELS.len() as i64 + 4) / 5 * LABEL.1 <= SIDE);
        for (_, a, b) in LABELS {
            assert!(
                a.chars().count().max(b.chars().count()) as i64 * 6 <= LABEL.0,
                "{a}"
            );
        }
    }

    #[test]
    fn scales_end_on_a_number() {
        for f in FACES.iter().filter(|f| f.step > 0.0) {
            assert_eq!(f.full % f.step, 0.0, "{}", f.key);
        }
    }
}
