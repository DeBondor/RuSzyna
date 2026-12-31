// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/clip.cpp, model/AnimModel.cpp
//! Values with a name which move joints and set clips: how far a door is open, how high a pantograph is.

use rsz_core::glam::{Mat4, Vec3};

use super::clip::Clip;
use super::pose::{Local, Pose, Trs};
use crate::eu07m::ComponentId;
use crate::model::SubmodelId;

/// How something can move against its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JointKind {
    /// Not at all.
    Fixed,
    /// It turns about the axis; its value is in radians.
    Hinge,
    /// It turns about any axis. A single value can't move it.
    Ball,
    /// It is shifted along the axis; its value is in metres.
    Slider,
    /// It is shifted along the axis as it turns about it; its value is in radians.
    Screw,
}

/// A submodel which one value moves against its parent.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    /// Which one.
    pub submodel: SubmodelId,
    /// In which way.
    pub kind: JointKind,
    /// In the frame of the submodel, of any length but 0.
    pub axis: Vec3,
    /// The least and the greatest value.
    pub limits: Option<(f32, f32)>,
    /// How far a screw goes in a turn, m.
    pub pitch: f32,
    /// The value it has in the model.
    pub rest: f32,
    /// Its transform in the model.
    pub transform: Mat4,
}

/// Within the two, whichever is the greater one. A value which is no number becomes the least.
fn clamp(value: f32, (one, other): (f32, f32)) -> f32 {
    value.max(one.min(other)).min(one.max(other))
}

impl Joint {
    /// The transform against the parent at a value, kept within the limits.
    pub fn at(&self, value: f32) -> Mat4 {
        let value = self.limits.map_or(value, |limits| clamp(value, limits)) - self.rest;
        let Some(axis) = self.axis.try_normalize().filter(|_| value.is_finite()) else {
            return self.transform;
        };
        match self.kind {
            JointKind::Fixed | JointKind::Ball => self.transform,
            JointKind::Hinge => self.transform * Mat4::from_axis_angle(axis, value),
            JointKind::Slider => self.transform * Mat4::from_translation(axis * value),
            JointKind::Screw => {
                let shift = axis * (value / std::f32::consts::TAU * self.pitch);
                self.transform * Mat4::from_translation(shift) * Mat4::from_axis_angle(axis, value)
            }
        }
    }
}

/// What a channel moves.
#[derive(Clone, Debug, PartialEq)]
pub enum Driven {
    /// A joint.
    Joint(Joint),
    /// A clip by its number, which is put at a time: 0 is its start and 1 its end.
    Clip(usize),
    /// The variants of a model: the value is the number of the state, see [`Rigged::shown`](crate::eu07m::Rigged::shown).
    Variants(ComponentId),
    /// A light slot: the value is its state, see [`Rigged::shown`](crate::eu07m::Rigged::shown).
    LightSlot(ComponentId),
}

/// What a channel moves, and how far.
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// What.
    pub driven: Driven,
    /// By what the value of the channel is multiplied.
    pub scale: f32,
    /// What is added to it then.
    pub offset: f32,
}

impl Binding {
    /// The value for what is moved, given that of the channel.
    pub fn value(&self, channel: f32) -> f32 {
        channel * self.scale + self.offset
    }
}

/// A value with a name which moves things.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// What the game or an event calls it.
    pub name: String,
    /// The least and the greatest value.
    pub range: (f32, f32),
    /// The value to begin with.
    pub initial: f32,
    /// What it moves.
    pub bindings: Vec<Binding>,
}

impl Channel {
    /// The value kept within the range.
    pub fn clamp(&self, value: f32) -> f32 {
        clamp(value, self.range)
    }

    /// Puts the submodels where the channel has them at a value.
    pub fn apply(&self, value: f32, clips: &[Clip], pose: &mut Pose, rest: &[Trs]) {
        for binding in &self.bindings {
            let value = binding.value(value);
            match &binding.driven {
                Driven::Joint(joint) => pose.set(joint.submodel, Local::Matrix(joint.at(value))),
                Driven::Clip(clip) => {
                    if let Some(clip) = clips.get(*clip) {
                        let time = clamp(value, (0.0, 1.0)) * clip.duration;
                        clip.apply(time, 1.0, None, pose, rest);
                    }
                }
                Driven::Variants(_) | Driven::LightSlot(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::*;

    fn joint(kind: JointKind, axis: Vec3) -> Joint {
        Joint {
            submodel: SubmodelId(0),
            kind,
            axis,
            limits: None,
            pitch: 0.0,
            rest: 0.0,
            transform: Mat4::IDENTITY,
        }
    }

    #[test]
    fn hinge_turns_from_its_place_within_its_limits() {
        let mut hinge = joint(JointKind::Hinge, Vec3::new(2.0, 0.0, 0.0));
        hinge.transform = Mat4::from_translation(Vec3::new(0.0, 0.0, 2.0));
        let turned = hinge.at(FRAC_PI_2);
        // the place first: it stays at z = 2, its +z turned to -y
        assert_eq!(turned.w_axis.z, 2.0);
        assert!((turned.transform_vector3(Vec3::Z).y + 1.0).abs() < 1e-6);
        hinge.limits = Some((0.5, -0.5));
        assert!((hinge.at(3.0).transform_vector3(Vec3::Z).y + 0.5_f32.sin()).abs() < 1e-6);
        // nothing sensible comes of these, so nothing moves
        hinge.limits = None;
        assert_eq!(hinge.at(f32::NAN), hinge.transform);
        hinge.axis = Vec3::ZERO;
        assert_eq!(hinge.at(1.0), hinge.transform);
        assert_eq!(joint(JointKind::Fixed, Vec3::X).at(1.0), Mat4::IDENTITY);
        assert_eq!(joint(JointKind::Ball, Vec3::X).at(1.0), Mat4::IDENTITY);
    }

    #[test]
    fn slider_and_screw_go_along_their_axis() {
        let mut slider = joint(JointKind::Slider, Vec3::Y);
        assert_eq!(slider.at(0.25).w_axis.y, 0.25);
        // made half out: there at the value 0.1
        slider.rest = 0.1;
        assert_eq!(slider.at(0.1).w_axis.y, 0.0);
        assert!((slider.at(0.0).w_axis.y + 0.1).abs() < 1e-7);
        // a screw of 0.012 m a turn goes 0.006 m in half a turn
        let mut screw = joint(JointKind::Screw, Vec3::Z);
        screw.pitch = 0.012;
        let half = screw.at(PI);
        assert!((half.w_axis.z - 0.006).abs() < 1e-7);
        assert!((half.transform_vector3(Vec3::X).x + 1.0).abs() < 1e-6);
    }

    #[test]
    fn value_stays_in_the_range_whichever_way_it_is_told() {
        let channel = Channel {
            name: String::new(),
            range: (1.0, -1.0),
            initial: 0.0,
            bindings: Vec::new(),
        };
        assert_eq!(
            [5.0, -5.0, 0.25].map(|value| channel.clamp(value)),
            [1.0, -1.0, 0.25]
        );
    }
}
