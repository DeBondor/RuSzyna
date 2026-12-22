// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp (TSubModel::RaAnimation),
// simulation/simulation.cpp, vehicle/Gauge.cpp
//! How submodels move, as functions of what moves them. Nothing here remembers anything.

use rsz_core::glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

use crate::model::{Model, SubmodelId};

/// How a submodel moves on its own, by what its file says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Animation {
    /// It doesn't.
    #[default]
    None,
    /// The hand of the seconds, which jumps.
    SecondsJump,
    /// The hand of the minutes, which jumps.
    MinutesJump,
    /// The hand of the hours, which jumps.
    HoursJump,
    /// The hand of the hours of a clock of 24 hours, which jumps.
    Hours24Jump,
    /// The hand of the seconds, which glides.
    Seconds,
    /// The hand of the minutes, which glides.
    Minutes,
    /// The hand of the hours, which glides.
    Hours,
    /// The hand of the hours of a clock of 24 hours, which glides.
    Hours24,
    /// It turns to face the camera: see [`billboard`].
    Billboard,
    /// It sways.
    Wind,
    /// It turns with the sky.
    Sky,
    /// The drums of a counter hang on it: see [`counter_motion`].
    Counter,
    /// The drums of a digital clock hang on it: see [`digital_clock_motion`].
    DigitalClock,
    /// It is made to be moved by somebody, or the file asks for something the original doesn't know.
    Other,
}

impl Animation {
    /// By the word a text model has for it, in lower case. `false` is none.
    pub fn from_word(word: &str) -> Self {
        match word {
            "false" => Animation::None,
            "seconds_jump" => Animation::SecondsJump,
            "minutes_jump" => Animation::MinutesJump,
            "hours_jump" => Animation::HoursJump,
            "hours24_jump" => Animation::Hours24Jump,
            "seconds" => Animation::Seconds,
            "minutes" => Animation::Minutes,
            "hours" => Animation::Hours,
            "hours24" => Animation::Hours24,
            "billboard" => Animation::Billboard,
            "wind" => Animation::Wind,
            "sky" => Animation::Sky,
            "digital" => Animation::Counter,
            "digiclk" => Animation::DigitalClock,
            _ => Animation::Other,
        }
    }

    /// The number a binary model has for it.
    pub(crate) fn code(self) -> i32 {
        match self {
            Animation::None => 0,
            Animation::SecondsJump => 4,
            Animation::MinutesJump => 5,
            Animation::HoursJump => 6,
            Animation::Hours24Jump => 7,
            Animation::Seconds => 8,
            Animation::Minutes => 9,
            Animation::Hours => 10,
            Animation::Hours24 => 11,
            Animation::Billboard => 12,
            Animation::Wind => 13,
            Animation::Sky => 14,
            Animation::Counter => 15,
            Animation::DigitalClock => 16,
            Animation::Other => 17,
        }
    }

    pub(crate) fn from_code(code: i32) -> Self {
        match code {
            0 => Animation::None,
            4 => Animation::SecondsJump,
            5 => Animation::MinutesJump,
            6 => Animation::HoursJump,
            7 => Animation::Hours24Jump,
            8 => Animation::Seconds,
            9 => Animation::Minutes,
            10 => Animation::Hours,
            11 => Animation::Hours24,
            12 => Animation::Billboard,
            13 => Animation::Wind,
            14 => Animation::Sky,
            15 => Animation::Counter,
            16 => Animation::DigitalClock,
            // 1 to 3 are the ones the game sets as it runs
            _ => Animation::Other,
        }
    }

    /// The turn it makes at that moment, about the `y` axis of the submodel, degrees. 0 for those which are moved by
    /// something else.
    ///
    /// The hour hands which jump go at half and at a quarter of their pace, as in the original: 15 and 3.75 degrees an hour.
    pub fn degrees(self, now: &Surroundings) -> f32 {
        let time = &now.time;
        let (hour, minute, second) = (time.hour as f32, time.minute as f32, time.second as f32);
        match self {
            Animation::SecondsJump => second * 6.0,
            Animation::MinutesJump => minute * 6.0,
            Animation::HoursJump => hour * 30.0 * 0.5,
            Animation::Hours24Jump => hour * 15.0 * 0.25,
            Animation::Seconds => time.seconds() as f32 * 6.0,
            Animation::Minutes => minute * 6.0 + time.seconds() as f32 * 0.1,
            Animation::Hours => 2.0 * time.day_degrees() as f32,
            Animation::Hours24 => time.day_degrees() as f32,
            Animation::Wind => 1.5 * (std::f64::consts::PI * time.seconds() / 6.0).sin() as f32,
            Animation::Sky => now.latitude_degrees as f32 - (time.day_degrees() % 360.0) as f32,
            Animation::None
            | Animation::Billboard
            | Animation::Counter
            | Animation::DigitalClock
            | Animation::Other => 0.0,
        }
    }
}

/// The time a clock shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockTime {
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 59.
    pub second: u8,
    /// 0 to 999.
    pub millisecond: u16,
}

impl ClockTime {
    /// The time this many seconds after some midnight.
    pub fn from_seconds(seconds: f64) -> Self {
        let milliseconds = (seconds * 1000.0).rem_euclid(86_400_000.0) as u32 % 86_400_000;
        Self {
            hour: (milliseconds / 3_600_000) as u8,
            minute: (milliseconds / 60_000 % 60) as u8,
            second: (milliseconds / 1000 % 60) as u8,
            millisecond: (milliseconds % 1000) as u16,
        }
    }

    /// The seconds of the minute, with the milliseconds.
    pub fn seconds(&self) -> f64 {
        f64::from(self.millisecond) * 0.001 + f64::from(self.second)
    }

    /// The part of the day which is over, a whole day being 360 degrees.
    pub fn day_degrees(&self) -> f64 {
        f64::from(self.hour) * 15.0 + f64::from(self.minute) * 0.25 + self.seconds() / 240.0
    }

    /// The turn of a drum of a digital clock, degrees. The drums are, from 0 to 5: seconds, tens of seconds, minutes, tens
    /// of minutes, hours, tens of hours.
    pub fn drum_degrees(&self, drum: u8) -> f32 {
        let value = [self.second, self.minute, self.hour][usize::from(drum / 2).min(2)];
        36.0 * f32::from(if drum.is_multiple_of(2) {
            value % 10
        } else {
            value / 10
        })
    }
}

/// What the submodels which move on their own go by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surroundings {
    /// The time of the day.
    pub time: ClockTime,
    /// The latitude, for the sky.
    pub latitude_degrees: f64,
}

/// What somebody makes a submodel do: a control of a cab, a wheel, an event of the scenery. It takes the place of the
/// [`Animation`] of the submodel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Motion {
    /// Nothing: it moves on its own, if it does.
    #[default]
    None,
    /// A turn about an axis.
    Rotate {
        /// In the frame of the submodel, of any length but 0.
        axis: Vec3,
        /// Counter-clockwise, looking against the axis.
        degrees: f32,
    },
    /// A shift, then turns about the axes in the order `x`, `y`, `z`, each about the axis turned by those before it.
    RotateXyz {
        /// The turn about each axis.
        degrees: Vec3,
        /// The shift, m.
        offset: Vec3,
    },
    /// A shift, m.
    Translate(Vec3),
    /// Any transform, on top of that of the submodel.
    Transform(Mat4),
    /// A transform which takes the place of that of the submodel.
    Replace(Mat4),
}

impl Motion {
    /// A turn about the `y` axis, as those of gauges, clocks and counters are.
    pub fn turn(degrees: f32) -> Self {
        Motion::Rotate {
            axis: Vec3::Y,
            degrees,
        }
    }

    /// The transform from the frame of the submodel to that of its parent, given the one it has at rest.
    pub fn apply(&self, rest: Mat4) -> Mat4 {
        match *self {
            Motion::None => rest,
            Motion::Rotate { axis, degrees } => match axis.try_normalize() {
                Some(axis) => rest * Mat4::from_axis_angle(axis, degrees.to_radians()),
                None => rest,
            },
            Motion::RotateXyz { degrees, offset } => {
                rest * Mat4::from_translation(offset)
                    * Mat4::from_rotation_x(degrees.x.to_radians())
                    * Mat4::from_rotation_y(degrees.y.to_radians())
                    * Mat4::from_rotation_z(degrees.z.to_radians())
            }
            Motion::Translate(offset) => rest * Mat4::from_translation(offset),
            Motion::Transform(transform) => rest * transform,
            Motion::Replace(transform) => transform,
        }
    }
}

/// How a drum of a digital clock is turned: a child of a submodel with [`Animation::DigitalClock`] whose name begins with
/// a digit from 0 to 5, see [`ClockTime::drum_degrees`].
pub fn digital_clock_motion(name: &str, time: &ClockTime) -> Motion {
    match name.as_bytes().first() {
        Some(digit @ b'0'..=b'5') => Motion::turn(-time.drum_degrees(digit - b'0')),
        _ => Motion::None,
    }
}

/// How a drum of a mechanical counter is turned: a child of the counter whose name begins with a digit, 0 for the ones, 1 for
/// the tens and so on up to 9.
pub fn counter_motion(name: &str, value: f32) -> Motion {
    let Some(place @ b'0'..=b'9') = name.as_bytes().first() else {
        return Motion::None;
    };
    let shown = format!("000000000{}", value.floor() as i32);
    let from_end = usize::from(place - b'0') + 1;
    let character = shown.as_bytes()[shown.len() - from_end];
    // the sign of a negative number turns its drum as well, by the place of the character in the code table
    Motion::turn(-36.0 * (f32::from(character) - f32::from(b'0')))
}

/// The matrix from the frame of a submodel with [`Animation::Billboard`] to that of the eye, given the one it would have if it
/// didn't turn: the submodel keeps its place and turns about the vertical to face the eye.
pub fn billboard(model_view: &Mat4) -> Mat4 {
    let place = model_view.w_axis.truncate();
    Mat4::from_translation(place) * Mat4::from_rotation_y(place.x.atan2(place.z))
}

impl Model {
    /// The transforms from the frames of the submodels to that of the model, by the places of the submodels in the table,
    /// with everything at rest.
    pub fn rest_transforms(&self) -> Vec<Mat4> {
        self.chain(|_, rest| rest)
    }

    /// The same with the submodels moved: by `motion` where it gives one, on their own otherwise. A submodel which
    /// [can't move](crate::Submodel::can_move) stays where it is. A [`billboard`] is left at rest, for it needs the camera.
    pub fn pose(&self, now: &Surroundings, motion: impl Fn(SubmodelId) -> Motion) -> Vec<Mat4> {
        self.chain(|id, rest| {
            let submodel = &self[id];
            if !submodel.can_move() {
                return rest;
            }
            let mut asked = motion(id);
            if asked == Motion::None
                && let Some(parent) = submodel.parent()
                && self[parent].animation == Animation::DigitalClock
            {
                asked = digital_clock_motion(&submodel.name, &now.time);
            }
            if asked == Motion::None {
                asked = match submodel.animation.degrees(now) {
                    0.0 => Motion::None,
                    degrees => Motion::turn(degrees),
                };
            }
            asked.apply(rest)
        })
    }

    fn chain(&self, local: impl Fn(SubmodelId, Mat4) -> Mat4) -> Vec<Mat4> {
        let mut transforms: Vec<Mat4> = Vec::with_capacity(self.len());
        for (id, submodel) in self.iter() {
            let own = local(id, submodel.transform);
            // parents come first in the table
            let parent = submodel.parent().map(|parent| transforms[parent.index()]);
            transforms.push(parent.map_or(own, |parent| parent * own));
        }
        transforms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Submodel};

    fn at(hour: u8, minute: u8, second: u8, millisecond: u16) -> Surroundings {
        Surroundings {
            time: ClockTime {
                hour,
                minute,
                second,
                millisecond,
            },
            latitude_degrees: 52.0,
        }
    }

    #[test]
    fn hands_turn_with_the_time() {
        let now = at(15, 30, 45, 500);
        for (animation, degrees) in [
            (Animation::SecondsJump, 270.0),
            (Animation::MinutesJump, 180.0),
            (Animation::HoursJump, 225.0),
            (Animation::Hours24Jump, 56.25),
            (Animation::Seconds, 273.0),
            (Animation::Minutes, 184.55),
            (Animation::Hours, 465.379_17),
            (Animation::Hours24, 232.689_58),
            (Animation::Sky, 52.0 - 232.689_58),
            (Animation::Counter, 0.0),
        ] {
            let found = animation.degrees(&now);
            assert!(
                (found - degrees).abs() < 1e-3,
                "{animation:?}: {found}, not {degrees}"
            );
        }
        assert!((Animation::Wind.degrees(&at(1, 2, 3, 0)) - 1.5).abs() < 1e-6);
        assert!((Animation::Wind.degrees(&at(1, 2, 9, 0)) + 1.5).abs() < 1e-6);
    }

    #[test]
    fn codes_and_words_go_there_and_back() {
        for code in [0, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17] {
            assert_eq!(Animation::from_code(code).code(), code);
        }
        assert_eq!(Animation::from_code(2), Animation::Other);
        assert_eq!(Animation::from_word("wind"), Animation::Wind);
        assert_eq!(Animation::from_word("true"), Animation::Other);
        assert_eq!(Animation::from_word("false"), Animation::None);
    }

    #[test]
    fn time_is_cut_into_its_parts() {
        let time = ClockTime::from_seconds(86_400.0 * 2.0 + 23.0 * 3600.0 + 59.0 * 60.0 + 58.25);
        assert_eq!(time, at(23, 59, 58, 250).time);
        assert_eq!(ClockTime::from_seconds(-1.0), at(23, 59, 59, 0).time);
        assert_eq!(ClockTime::from_seconds(f64::NAN), ClockTime::default());
        assert_eq!(
            [0, 1, 2, 3, 4, 5].map(|drum| time.drum_degrees(drum) / 36.0),
            [8.0, 5.0, 9.0, 5.0, 3.0, 2.0]
        );
    }

    #[test]
    fn drums_show_the_digits() {
        let shown = |name: &str, value| match counter_motion(name, value) {
            Motion::Rotate { degrees, .. } => Some(degrees / -36.0),
            _ => None,
        };
        let digits = ["0_ones", "1", "2", "3", "9"].map(|name| shown(name, 1234.9).unwrap());
        assert_eq!(digits, [4.0, 3.0, 2.0, 1.0, 0.0]);
        assert_eq!(shown("0", 1_234_567_890.0), Some(6.0)); // the nearest number a float has ends with ...936
        assert_eq!(shown("dial", 5.0), None);
        assert_eq!((shown("0", -5.0), shown("1", -5.0)), (Some(5.0), Some(-3.0)));
        let time = at(12, 34, 56, 0).time;
        assert_eq!(digital_clock_motion("2x", &time), Motion::turn(-144.0));
        assert_eq!(digital_clock_motion("6", &time), Motion::None);
    }

    #[test]
    fn motions_are_applied_in_the_order_of_the_original() {
        let rest = Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0));
        let point = |motion: Motion| motion.apply(rest).transform_point3(Vec3::X);
        let close = |a: Vec3, b: Vec3| assert!((a - b).length() < 1e-5, "{a} {b}");
        close(point(Motion::turn(90.0)), Vec3::new(10.0, 0.0, -1.0));
        close(point(Motion::Translate(Vec3::Y)), Vec3::new(11.0, 1.0, 0.0));
        // about z first as the point sees it, then about x
        let degrees = Vec3::new(90.0, 0.0, 90.0);
        close(
            point(Motion::RotateXyz {
                degrees,
                offset: Vec3::Z,
            }),
            Vec3::new(10.0, 0.0, 2.0),
        );
        close(point(Motion::Replace(Mat4::IDENTITY)), Vec3::X);
        close(
            point(Motion::Transform(Mat4::from_scale(Vec3::splat(2.0)))),
            Vec3::new(12.0, 0.0, 0.0),
        );
        let nowhere = Motion::Rotate {
            axis: Vec3::ZERO,
            degrees: 30.0,
        };
        close(point(nowhere), Vec3::new(11.0, 0.0, 0.0));
    }

    #[test]
    fn billboard_faces_the_eye() {
        let model_view = Mat4::from_translation(Vec3::new(3.0, 1.0, -3.0)) * Mat4::from_rotation_x(1.0);
        let turned = billboard(&model_view);
        assert_eq!(turned.transform_point3(Vec3::ZERO), Vec3::new(3.0, 1.0, -3.0));
        // its z axis runs along the line of sight
        let axis = turned.transform_vector3(Vec3::Z);
        assert!((axis - Vec3::new(1.0, 0.0, -1.0).normalize()).length() < 1e-6);
    }

    #[test]
    fn pose_goes_down_the_tree() {
        let mut model = Model::default();
        let mut clock = Submodel::new("clock", Kind::Group);
        clock.animation = Animation::DigitalClock;
        clock.transform = Mat4::from_translation(Vec3::Y);
        let clock = model.add(None, clock);
        let mut drum = Submodel::new("0", Kind::Group);
        let still = model.add(Some(clock), drum.clone());
        drum.animated = true;
        let turned = model.add(Some(clock), drum.clone());
        let below = model.add(Some(turned), Submodel::new("mark", Kind::Group));
        drum.name = "hand".into();
        drum.animation = Animation::SecondsJump;
        let hand = model.add(None, drum);

        let now = at(0, 0, 15, 0);
        let pose = model.pose(&now, |_| Motion::None);
        let x = |pose: &[Mat4], id: SubmodelId| pose[id.index()].transform_point3(Vec3::X);
        assert!(
            (x(&pose, still) - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-6,
            "it isn't made to be moved"
        );
        assert!(
            (x(&pose, turned) - Vec3::new(-1.0, 1.0, 0.0)).length() < 1e-6,
            "180 degrees for a 5"
        );
        assert_eq!(pose[below.index()], pose[turned.index()]);
        assert!((x(&pose, hand) - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-6);

        let moved = model.pose(&now, |_| Motion::Translate(Vec3::Z));
        assert_eq!(x(&moved, hand), Vec3::new(1.0, 0.0, 1.0));
        assert_eq!(
            x(&moved, turned),
            Vec3::new(1.0, 1.0, 2.0),
            "moved with its parent and on its own"
        );
        assert_eq!(
            model.rest_transforms()[turned.index()],
            Mat4::from_translation(Vec3::Y)
        );
    }
}
