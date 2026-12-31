// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sweep_characterisation.cpp
//! Paths put down one after another, as a track is built.

use rsz_core::glam::DVec3;
use rsz_scenery::Stretch;

use super::super::SweepDefinition;

/// The end of a line, and which way it goes there.
#[derive(Clone)]
pub struct Line {
    at: DVec3,
    pub heading: f64,
}

impl Line {
    pub fn new(at: DVec3, heading: f64) -> Self {
        Self { at, heading }
    }

    /// `radius`: 0 straight, above 0 to the left of the line (+x at the heading 0), below to the right.
    pub fn go(&mut self, length: f64, radius: f64) -> Stretch {
        self.climbing(length, radius, [0.0; 2], 0.0)
    }

    pub fn canted(&mut self, length: f64, radius: f64, roll: [f32; 2]) -> Stretch {
        self.climbing(length, radius, roll, 0.0)
    }

    pub fn climbing(&mut self, length: f64, radius: f64, roll: [f32; 2], grade: f64) -> Stretch {
        let (angle, chord, control) = if radius == 0.0 {
            (0.0, length, length / 3.0)
        } else {
            let angle = length / radius;
            let chord = 2.0 * radius * (0.5 * angle).sin();
            (angle, chord, 4.0 / 3.0 * (0.25 * angle).tan() * radius)
        };
        let middle = self.heading + 0.5 * angle;
        let next = self.heading + angle;
        let toward = |heading: f64| DVec3::new(heading.sin(), grade, heading.cos());
        let way = DVec3::new(middle.sin() * chord, grade * length, middle.cos() * chord);
        let piece = Stretch {
            start: self.at,
            control1: toward(self.heading) * control,
            control2: toward(next) * -control,
            end: self.at + way,
            roll,
            radius: 0.0,
        };
        self.at = piece.end;
        self.heading = next;
        piece
    }
}

pub fn platform_by(pieces: &[Stretch]) -> SweepDefinition {
    SweepDefinition {
        model: "platform.t3d".into(),
        widen: true,
        lateral: 1.725,
        height: 0.55,
        pieces: pieces.to_vec(),
        ..SweepDefinition::default()
    }
}
