// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp, world/sparrows.cpp, world/ravens.cpp
//! What comes out: animals with a place, a direction and a stance. The clips are the animations the original has models for,
//! with the same lengths, so that a caller with such models can use them, and one without takes [`crate::figure`].

use rsz_core::glam::{DMat4, DQuat, DVec3};
use rsz_core::math;
use serde::{Deserialize, Serialize};

use crate::motion::fraction;

/// A kind of a butterfly, with the number of its picture in an atlas of 8 columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Species {
    Peacock = 0,
    BrimstoneMale = 1,
    RedAdmiral = 2,
    BrimstoneFemale = 3,
    OldWorldSwallowtail = 4,
    ScarceSwallowtail = 5,
    SmallTortoiseshell = 6,
    PurpleEmperor = 7,
    LargeBlue = 8,
    Camberwell = 9,
    Apollo = 10,
    Comma = 11,
    ScarceCopper = 12,
}

impl Species {
    /// All of them, by their numbers.
    pub const ALL: [Species; 13] = [
        Species::Peacock,
        Species::BrimstoneMale,
        Species::RedAdmiral,
        Species::BrimstoneFemale,
        Species::OldWorldSwallowtail,
        Species::ScarceSwallowtail,
        Species::SmallTortoiseshell,
        Species::PurpleEmperor,
        Species::LargeBlue,
        Species::Camberwell,
        Species::Apollo,
        Species::Comma,
        Species::ScarceCopper,
    ];
}

/// What an animal is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Deer,
    Boar,
    Sparrow,
    Raven,
    Butterfly(Species),
    Fly,
    /// A moth of one of three kinds, 0 the palest and the commonest.
    Moth(u8),
}

/// A movement of an animal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Clip {
    /// A deer grazes, over and over; its head is raised from 4.5 to 9.3 s.
    DeerGrazing,
    /// It raises its head in alarm; variant `k` begins where the grazing is after `0.75 k` seconds.
    DeerStartled,
    /// It looks round at the train (the variant is one of [`LOOKS`]), bounds away and stops.
    DeerFlight,
    /// A boar roots, over and over; its head is raised from 4.7 to 6.4 s.
    BoarRooting,
    /// It raises its head in alarm; variant `k` begins where the rooting is after `0.5 k` seconds.
    BoarStartled,
    /// It looks at the train (the variant is one of [`LOOKS`]), treads on the spot while it is turned, and sets off.
    BoarStart,
    /// Two strides of a gallop, over and over.
    BoarGallop,
    /// It slows down from the start of a stride, stops and begins to root.
    BoarStop,
    /// A small bird beats its wings five times and folds them, over and over.
    SparrowBounding,
    /// It beats them without a break.
    SparrowBeating,
    /// A big bird beats its wings twice, over and over.
    RavenBeating,
    /// It glides.
    RavenGliding,
}

/// How far the head is turned in the variants of [`Clip::DeerFlight`] and [`Clip::BoarStart`], degrees, more than 0 to the left.
pub const LOOKS: [f64; 6] = [50.0, 80.0, 110.0, -50.0, -80.0, -110.0];

/// A model with an animation baked into textures (shader `vat` with `vat_random -1`), which has a clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Baked {
    /// Its name under `models/`, without an extension.
    pub model: &'static str,
    /// Frames a second.
    pub fps: f64,
    /// Frames of one clip.
    pub frames: f64,
    /// The clips the model has, one after another.
    pub clips: u8,
    /// Which of them the first variant is.
    pub first: u8,
}

impl Clip {
    /// All of them.
    pub const ALL: [Clip; 12] = [
        Clip::DeerGrazing,
        Clip::DeerStartled,
        Clip::DeerFlight,
        Clip::BoarRooting,
        Clip::BoarStartled,
        Clip::BoarStart,
        Clip::BoarGallop,
        Clip::BoarStop,
        Clip::SparrowBounding,
        Clip::SparrowBeating,
        Clip::RavenBeating,
        Clip::RavenGliding,
    ];

    /// The model the original plays the clip with.
    pub const fn baked(self) -> Baked {
        let (model, fps, frames, clips, first) = match self {
            Clip::DeerGrazing => ("animals/jelen_je", 20.0, 240.0, 1, 0),
            Clip::DeerStartled => ("animals/jelen_zryw", 30.0, 15.0, 16, 0),
            Clip::DeerFlight => ("animals/jelen_skok", 30.0, 168.0, 6, 0),
            Clip::BoarRooting => ("animals/dzik_ryje", 20.0, 160.0, 1, 0),
            Clip::BoarStartled => ("animals/dzik_zryw", 30.0, 15.0, 16, 0),
            Clip::BoarStart => ("animals/dzik_start", 30.0, 51.0, 6, 0),
            Clip::BoarGallop => ("animals/dzik_galop", 30.0, 15.0, 1, 0),
            Clip::BoarStop => ("animals/dzik_stop", 30.0, 63.0, 1, 0),
            Clip::SparrowBounding => ("animals/wrobel_lot", 60.0, 33.0, 2, 0),
            Clip::SparrowBeating => ("animals/wrobel_lot", 60.0, 33.0, 2, 1),
            Clip::RavenBeating => ("animals/kruk_lot", 60.0, 40.0, 2, 0),
            Clip::RavenGliding => ("animals/kruk_lot", 60.0, 40.0, 2, 1),
        };
        Baked {
            model,
            fps,
            frames,
            clips,
            first,
        }
    }

    /// Its length, seconds.
    pub const fn length(self) -> f64 {
        let baked = self.baked();
        baked.frames / baked.fps
    }

    /// Whether it goes on from its start when it ends. The others hold their end.
    pub const fn repeats(self) -> bool {
        !matches!(
            self,
            Clip::DeerStartled | Clip::DeerFlight | Clip::BoarStartled | Clip::BoarStart | Clip::BoarStop
        )
    }
}

/// How an animal holds itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Stance {
    /// It is `seconds` into variant `variant` of a clip.
    Clip { clip: Clip, variant: u8, seconds: f32 },
    /// Its two wings are raised by so many radians over its sides (an insect).
    Wings(f32),
}

/// An animal to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub kind: Kind,
    /// The ground under a deer or a boar, the middle of a bird or an insect.
    pub position: DVec3,
    /// Which way it looks: radians about the vertical from `+z` towards `+x`, its left.
    pub yaw: f64,
    /// How far it leans back (its head up), radians.
    pub pitch: f64,
    /// How far it banks to its left, radians.
    pub roll: f64,
    /// 1 for a deer, a boar and a bird; half the span of the wings of an insect, metres, 0.02 for a fly.
    pub scale: f32,
    pub stance: Stance,
}

impl Instance {
    /// The turn from its own frame (`x` left, `y` up, `z` front) to the world.
    pub fn rotation(&self) -> DQuat {
        DQuat::from_rotation_y(self.yaw)
            * DQuat::from_rotation_x(-self.pitch)
            * DQuat::from_rotation_z(-self.roll)
    }

    /// From its own frame to the world, or to what `origin` is the zero of.
    pub fn matrix(&self, origin: DVec3) -> DMat4 {
        DMat4::from_scale_rotation_translation(
            DVec3::splat(f64::from(self.scale)),
            self.rotation(),
            self.position - origin,
        )
    }

    /// The turn about the vertical, degrees, for a model of [`Clip::baked`] (which looks along `-z`), drawn at the time `clock`
    /// of its shader: the whole tenths of a degree are the heading, and the fraction of the tenth tells the shader the clip and
    /// the moment. `None` for what has no clip.
    pub fn baked_turn(&self, clock: f64) -> Option<f32> {
        let Stance::Clip {
            clip,
            variant,
            seconds,
        } = self.stance
        else {
            return None;
        };
        let baked = clip.baked();
        let phase = fraction((f64::from(seconds) - clock) * baked.fps / baked.frames);
        let number = f64::from(baked.first) + f64::from(variant);
        let spin = (number + 0.25 + 0.5 * phase) / f64::from(baked.clips);
        let heading = DVec3::new(math::sin(self.yaw), 0.0, math::cos(self.yaw));
        let turn = math::atan2(-heading.x, -heading.z).to_degrees();
        Some((((turn * 10.0).floor() + spin) / 10.0) as f32)
    }
}

/// The yaw of a heading; see [`Instance::yaw`].
pub(crate) fn yaw_of(heading: DVec3) -> f64 {
    math::atan2(heading.x, heading.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(yaw: f64, stance: Stance) -> Instance {
        Instance {
            kind: Kind::Deer,
            position: DVec3::ZERO,
            yaw,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            stance,
        }
    }

    #[test]
    fn it_leans_back_and_banks_to_the_left() {
        let deer = instance(0.0, Stance::Wings(0.0));
        assert!((Instance { pitch: 0.2, ..deer }.rotation() * DVec3::Z).y > 0.19);
        assert!((Instance { roll: 0.2, ..deer }.rotation() * DVec3::X).y < -0.19);
        let turned = Instance { yaw: 0.5, ..deer }.rotation() * DVec3::Z;
        assert!((yaw_of(turned) - 0.5).abs() < 1e-12);
    }

    /// What the shader does with the turn: the clip and the moment out of the fraction of a tenth of a degree.
    fn read(turn: f32, baked: Baked, clock: f64) -> (u8, f64) {
        let spin = fraction(f64::from(turn) * 10.0) * f64::from(baked.clips);
        let phase = (fraction(spin) - 0.25) * 2.0;
        (
            spin as u8,
            fraction(phase + clock * baked.fps / baked.frames) * baked.frames / baked.fps,
        )
    }

    #[test]
    fn the_turn_of_a_baked_model_tells_the_clip_and_the_moment() {
        for (clip, variant, seconds) in [
            (Clip::DeerGrazing, 0, 7.5),
            (Clip::DeerFlight, 4, 2.0),
            (Clip::RavenGliding, 0, 0.3),
        ] {
            let stance = Stance::Clip {
                clip,
                variant,
                seconds,
            };
            let turn = instance(2.0, stance).baked_turn(1234.5).unwrap();
            // the model looks along -z, so its turn is half a turn off the yaw
            assert!(
                (f64::from(turn) - (2.0_f64.to_degrees() - 180.0)).abs() < 0.1,
                "{turn}"
            );
            let baked = clip.baked();
            let (read_clip, read_seconds) = read(turn, baked, 1234.5);
            assert_eq!(read_clip, baked.first + variant);
            // the fraction of a tenth of a degree isn't much of a float
            assert!(
                (read_seconds - f64::from(seconds)).abs() < 0.02 * clip.length(),
                "{read_seconds}"
            );
        }
        assert!(instance(0.0, Stance::Wings(0.1)).baked_turn(0.0).is_none());
    }

    #[test]
    fn lengths_of_the_clips() {
        assert_eq!(Clip::DeerGrazing.length(), 12.0);
        assert_eq!(Clip::BoarRooting.length(), 8.0);
        assert_eq!(Clip::BoarGallop.length(), 0.5);
        assert_eq!(Clip::SparrowBounding.length(), 0.55);
    }
}
