// SPDX-License-Identifier: MPL-2.0
//! The letters and the colours of `docs/DESIGN.md`: the same as those of the launcher, so that both look like one program.

use rsz_core::glam::Vec4;

use crate::ui::canvas::colour;
use crate::ui::font::Face;

/// The colours: one neutral ramp in the air of a clear sky, and the lamps of signals. A test counts them out of the lightness each
/// has in OKLCH, and how well letters can be read on them.
pub mod palette {
    /// A window, and what darkens the picture under letters.
    pub const GROUND: u32 = 0x0f_1318;
    /// Fields, and what floats.
    pub const RAISED: u32 = 0x1a_1f24;
    /// Under the pointer.
    pub const HOVER: u32 = 0x22_272c;
    /// The chosen row.
    pub const CHOSEN: u32 = 0x2d_3238;
    /// Between the rows of a table.
    pub const LINE: u32 = 0x31_363b;
    /// Text, the main button, and what is on.
    pub const INK: u32 = 0xed_f0f4;
    /// The second text.
    pub const SOFT: u32 = 0xb8_bbbe;
    /// Captions of values, and the edges of what can be used.
    pub const QUIET: u32 = 0x9c_9fa2;
    /// A lamp: all is well.
    pub const CLEAR: u32 = 0x5e_e38b;
    /// A lamp: mind this.
    pub const CAUTION: u32 = 0xff_b846;
    /// A lamp: a fault, or something is lost.
    pub const STOP: u32 = 0xfd_736a;
}

/// The glass of signals as they are drawn, the same as in the launcher.
pub mod glass {
    /// The head of a signal.
    pub const HEAD: u32 = 0x10_1318;
    /// Its post.
    pub const POST: u32 = 0x6b_737c;
    /// A bulb which is out.
    pub const DARK: u32 = 0x2b_2f35;
    /// Red.
    pub const RED: u32 = 0xff_4a3d;
    /// Green.
    pub const GREEN: u32 = 0x3d_e58a;
    /// Orange.
    pub const ORANGE: u32 = 0xff_a62b;
    /// White.
    pub const WHITE: u32 = 0xf8_f6ee;
    /// Blue.
    pub const BLUE: u32 = 0x4a_a3ff;
}

/// A kind of letters: which, how large, and how high a row of them is, pixels at a scale of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Role {
    /// Their width and weight.
    pub face: Face,
    /// Their size.
    pub size: f32,
    /// From one row to the next.
    pub line: f32,
}

const fn role(face: Face, size: f32, line: f32) -> Role {
    Role { face, size, line }
}

impl Role {
    /// The speed, which is read out of the corner of the eye.
    pub const SPEED: Self = role(Face::Display, 40.0, 40.0);
    /// The name of the duty.
    pub const BOARD: Self = role(Face::Display, 50.0, 54.0);
    /// The title of a page.
    pub const TITLE: Self = role(Face::Display, 32.0, 38.0);
    /// The heading of a group, a way to go in a menu.
    pub const HEADING: Self = role(Face::Strong, 20.0, 26.0);
    /// One sentence below a board.
    pub const LEAD: Self = role(Face::Medium, 17.0, 24.0);
    /// Text to read.
    pub const TEXT: Self = role(Face::Sans, 15.0, 22.0);
    /// Words on a control or in a row.
    pub const CONTROL: Self = role(Face::Medium, 15.0, 20.0);
    /// Times, numbers, and stations in a table.
    pub const DATA: Self = role(Face::Data, 15.0, 20.0);
    /// Captions and other small words.
    pub const NOTE: Self = role(Face::Medium, 13.0, 18.0);

    /// The chosen or the most important one among its like.
    pub const fn strong(self) -> Self {
        let face = match self.face {
            Face::Sans | Face::Medium | Face::Strong => Face::Strong,
            Face::Data | Face::DataStrong => Face::DataStrong,
            Face::Display => Face::Display,
        };
        Self { face, ..self }
    }
}

/// A colour which goes from one to another, `part` 0 to 1.
pub fn between(from: u32, to: u32, part: f32) -> Vec4 {
    colour(from, 1.0).lerp(colour(to, 1.0), part.clamp(0.0, 1.0))
}

/// How well one colour can be told from another, 1 to 21, as the WCAG count it.
#[cfg(test)]
pub fn contrast(one: Vec4, other: Vec4) -> f32 {
    let light = |colour: Vec4| {
        let part = |value: f32| {
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(colour.x) + 0.7152 * part(colour.y) + 0.0722 * part(colour.z)
    };
    let (one, other) = (light(one), light(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::palette as p;
    use super::*;

    /// A colour of OKLCH, as `launcher/src/theme.rs` counts it.
    #[allow(clippy::excessive_precision, clippy::unreadable_literal)] // the numbers of the definition
    fn oklch(lightness: f32, chroma: f32, hue: f32) -> u32 {
        let (b, a) = hue.to_radians().sin_cos();
        let (a, b) = (a * chroma, b * chroma);
        let cube = |value: f32| value * value * value;
        let l = cube(lightness + 0.3963377774 * a + 0.2158037573 * b);
        let m = cube(lightness - 0.1055613458 * a - 0.0638541728 * b);
        let s = cube(lightness - 0.0894841775 * a - 1.2914855480 * b);
        let channel = |linear: f32| {
            let linear = linear.clamp(0.0, 1.0);
            let value = if linear <= 0.003_130_8 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            };
            (value * 255.0).round() as u32
        };
        let red = channel(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s);
        let green = channel(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s);
        let blue = channel(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s);
        red << 16 | green << 8 | blue
    }

    #[test]
    fn the_colours_are_those_of_the_launcher() {
        // the hue and the strength of `Air::default()`; letters take half of it
        let (hue, chroma) = (250.0, 0.012);
        for (found, lightness, chroma, hue) in [
            (p::GROUND, 0.185, chroma, hue),
            (p::RAISED, 0.235, chroma, hue),
            (p::HOVER, 0.27, chroma, hue),
            (p::CHOSEN, 0.315, chroma, hue),
            (p::LINE, 0.33, chroma, hue),
            (p::INK, 0.955, chroma * 0.5, hue),
            (p::SOFT, 0.79, chroma * 0.5, hue),
            (p::QUIET, 0.70, chroma * 0.5, hue),
            (p::CLEAR, 0.82, 0.17, 152.0),
            (p::CAUTION, 0.83, 0.15, 75.0),
            (p::STOP, 0.72, 0.17, 26.0),
        ] {
            let expected = oklch(lightness, chroma, hue);
            for shift in [16, 8, 0] {
                let part = |colour: u32| (colour >> shift & 0xff) as i32;
                let away = (part(found) - part(expected)).abs();
                assert!(away <= 1, "{found:06x} for {expected:06x}");
            }
        }
    }

    #[test]
    fn letters_can_be_read_on_every_ground() {
        for ground in [p::GROUND, p::RAISED, p::HOVER, p::CHOSEN] {
            let on = |letters: u32| contrast(colour(letters, 1.0), colour(ground, 1.0));
            for letters in [p::INK, p::SOFT, p::QUIET, p::CLEAR, p::CAUTION, p::STOP] {
                assert!(
                    on(letters) >= 4.5,
                    "{letters:06x} on {ground:06x}: {}",
                    on(letters)
                );
            }
        }
        assert!(contrast(colour(p::GROUND, 1.0), colour(p::INK, 1.0)) > 12.0);
    }
}
