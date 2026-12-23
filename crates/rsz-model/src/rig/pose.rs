// SPDX-License-Identifier: MPL-2.0
//! Where the submodels of a model are, each against its parent, and how to mix such poses.

use rsz_core::glam::{Mat3, Mat4, Quat, Vec3};

use crate::animation::Motion;
use crate::model::{Model, SubmodelId};

/// A transform against the parent by its parts: the thing is scaled, then turned, then shifted. Only by the parts can two
/// transforms be mixed so that a turning limb stays as long as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trs {
    /// The shift, m.
    pub translation: Vec3,
    /// The turn, of unit length.
    pub rotation: Quat,
    /// Along each axis.
    pub scale: Vec3,
}

impl Default for Trs {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Trs {
    /// Nothing is moved.
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// The transform as a matrix.
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    /// The parts of a matrix. A mirror goes into the scale along `x`. `None` if the matrix makes things flat, for then nobody
    /// can say how they are turned. What is skewed can't be told by the parts, and comes back straight.
    pub fn from_matrix(matrix: &Mat4) -> Option<Self> {
        let axes = Mat3::from_mat4(*matrix);
        let mut scale = Vec3::new(axes.x_axis.length(), axes.y_axis.length(), axes.z_axis.length());
        if axes.determinant() < 0.0 {
            scale.x = -scale.x;
        }
        if scale.cmpeq(Vec3::ZERO).any() || !matrix.is_finite() {
            return None;
        }
        let turn = Mat3::from_cols(
            axes.x_axis / scale.x,
            axes.y_axis / scale.y,
            axes.z_axis / scale.z,
        );
        let rotation = Quat::from_mat3(&turn).normalize();
        rotation.is_finite().then_some(Self {
            translation: matrix.w_axis.truncate(),
            rotation,
            scale,
        })
    }

    /// Between the two: 0 is this one, 1 the other. The turn goes the shorter way round.
    pub fn blend(&self, other: &Self, share: f32) -> Self {
        Self {
            translation: self.translation.lerp(other.translation, share),
            rotation: self.rotation.slerp(other.rotation, share).normalize(),
            scale: self.scale.lerp(other.scale, share),
        }
    }

    /// This one with what makes `moved` of `rest` done to it as well, or a share of that.
    pub fn add(&self, rest: &Self, moved: &Self, share: f32) -> Self {
        let turn = rest.rotation.inverse() * moved.rotation;
        let ratio = |moved: f32, rest: f32| if rest == 0.0 { 1.0 } else { moved / rest };
        let scale = Vec3::new(
            ratio(moved.scale.x, rest.scale.x),
            ratio(moved.scale.y, rest.scale.y),
            ratio(moved.scale.z, rest.scale.z),
        );
        Self {
            translation: self.translation + (moved.translation - rest.translation) * share,
            rotation: (self.rotation * Quat::IDENTITY.slerp(turn, share)).normalize(),
            scale: self.scale * Vec3::ONE.lerp(scale, share),
        }
    }
}

/// What a pose does with one submodel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Local {
    /// Nothing: it is where the model has it.
    #[default]
    Rest,
    /// This takes the place of its transform.
    Parts(Trs),
    /// This does, and it may be one which can't be told by its parts. It has to be taken apart to be mixed with another.
    Matrix(Mat4),
}

impl Local {
    fn parts(&self, rest: &Trs) -> Trs {
        match self {
            Local::Rest => *rest,
            Local::Parts(parts) => *parts,
            Local::Matrix(matrix) => Trs::from_matrix(matrix).unwrap_or(*rest),
        }
    }
}

/// Where the submodels of a model are, each against its parent. Those it says nothing of stay where the model has them.
///
/// A pose is made by an [`Animator`](super::Animator), by a [`Clip`](super::Clip) alone, or by hand, one submodel after
/// another. [`Model::pose`] makes matrices of it: `model.pose(&surroundings, |id| pose.motion(id))`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    locals: Vec<Local>,
}

impl Pose {
    /// Everything at rest.
    pub fn new(model: &Model) -> Self {
        Self {
            locals: vec![Local::Rest; model.len()],
        }
    }

    /// Puts everything back at rest, so that the same memory can be used for the next frame.
    pub fn reset(&mut self) {
        self.locals.fill(Local::Rest);
    }

    /// What the pose does with the submodel.
    pub fn get(&self, id: SubmodelId) -> Local {
        self.locals.get(id.index()).copied().unwrap_or_default()
    }

    /// Says where the submodel is. One which isn't of the model is passed over.
    pub fn set(&mut self, id: SubmodelId, local: Local) {
        if let Some(place) = self.locals.get_mut(id.index()) {
            *place = local;
        }
    }

    /// What [`Model::pose`] has to be told.
    pub fn motion(&self, id: SubmodelId) -> Motion {
        match self.get(id) {
            Local::Rest => Motion::None,
            Local::Parts(parts) => Motion::Replace(parts.matrix()),
            Local::Matrix(matrix) => Motion::Replace(matrix),
        }
    }

    /// Mixes another transform of a submodel in: a share of 1 takes the place of what was there, 0 does nothing.
    pub fn blend_one(&mut self, id: SubmodelId, other: Local, share: f32, rest: &Trs) {
        let Some(local) = self.locals.get_mut(id.index()) else {
            return;
        };
        if share >= 1.0 {
            *local = other;
        } else if share > 0.0 {
            *local = Local::Parts(local.parts(rest).blend(&other.parts(rest), share));
        }
    }

    /// Mixes in what another pose moves; what it leaves at rest stays as it is here. `rest` has the submodels at rest, see
    /// [`Rig::rest`](super::Rig::rest).
    pub fn blend(&mut self, other: &Pose, share: f32, mask: Option<&Mask>, rest: &[Trs]) {
        for (id, local, rest) in other.moved(rest) {
            let share = share * mask.map_or(1.0, |mask| mask.share(id));
            self.blend_one(id, local, share, rest);
        }
    }

    /// Does what makes the other pose of the rest on top of this one: a breath, a nod, a lean, whatever else the body does.
    pub fn add(&mut self, other: &Pose, share: f32, mask: Option<&Mask>, rest: &[Trs]) {
        for (id, moved, rest) in other.moved(rest) {
            let share = share * mask.map_or(1.0, |mask| mask.share(id));
            if let Some(local) = self.locals.get_mut(id.index())
                && share > 0.0
            {
                *local = Local::Parts(local.parts(rest).add(rest, &moved.parts(rest), share));
            }
        }
    }

    fn moved<'p>(&'p self, rest: &'p [Trs]) -> impl Iterator<Item = (SubmodelId, Local, &'p Trs)> {
        let locals = self.locals.iter().zip(rest).enumerate();
        locals
            .filter(|(_, (local, _))| **local != Local::Rest)
            .map(|(at, (local, rest))| (SubmodelId(at as u32), *local, rest))
    }
}

/// How much of a pose each submodel takes: the arms may wave while the legs walk.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    shares: Vec<f32>,
}

impl Mask {
    /// None of the submodels takes any.
    pub fn none(model: &Model) -> Self {
        Self {
            shares: vec![0.0; model.len()],
        }
    }

    /// The submodel and everything below it take this share, in place of what they took before.
    pub fn with(mut self, model: &Model, top: SubmodelId, share: f32) -> Self {
        let mut below = vec![false; model.len()];
        for (id, submodel) in model.iter() {
            // parents come first in the table
            let inside = id == top || submodel.parent().is_some_and(|parent| below[parent.index()]);
            below[id.index()] = inside;
            if inside && let Some(taken) = self.shares.get_mut(id.index()) {
                *taken = share;
            }
        }
        self
    }

    /// How much the submodel takes, 0 to 1.
    pub fn share(&self, id: SubmodelId) -> f32 {
        self.shares.get(id.index()).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::*;
    use crate::model::{Kind, Submodel};

    fn about_x(radians: f32) -> Trs {
        Trs {
            rotation: Quat::from_rotation_x(radians),
            ..Trs::IDENTITY
        }
    }

    /// A body with a leg and an arm, and a hand on the arm.
    fn body() -> (Model, [SubmodelId; 4]) {
        let mut model = Model::default();
        let body = model.add(None, Submodel::new("body", Kind::Group));
        let leg = model.add(Some(body), Submodel::new("leg", Kind::Group));
        let arm = model.add(Some(body), Submodel::new("arm", Kind::Group));
        let hand = model.add(Some(arm), Submodel::new("hand", Kind::Group));
        (model, [body, leg, arm, hand])
    }

    #[test]
    fn matrix_is_taken_apart_and_put_together() {
        for scale in [Vec3::ONE, Vec3::new(2.0, 0.5, 3.0), Vec3::new(-1.0, 2.0, 1.0)] {
            let parts = Trs {
                translation: Vec3::new(1.0, -2.0, 3.0),
                rotation: Quat::from_rotation_y(2.5) * Quat::from_rotation_x(-1.0),
                scale,
            };
            let matrix = parts.matrix();
            let again = Trs::from_matrix(&matrix).unwrap();
            assert!(again.matrix().abs_diff_eq(matrix, 1e-5), "{again:?}");
            assert!((again.rotation.length() - 1.0).abs() < 1e-6);
        }
        // a mirror along another axis is one along x and a turn
        let mirror = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0));
        let parts = Trs::from_matrix(&mirror).unwrap();
        assert!(parts.scale.x < 0.0 && parts.matrix().abs_diff_eq(mirror, 1e-6));
        let flat = Mat4::from_scale(Vec3::new(1.0, 0.0, 1.0));
        assert_eq!(Trs::from_matrix(&flat), None);
        assert_eq!(Trs::from_matrix(&(Mat4::IDENTITY * f32::NAN)), None);
    }

    #[test]
    fn blending_turns_the_shorter_way() {
        let half = about_x(0.0).blend(&about_x(FRAC_PI_2), 0.5);
        assert!(
            half.rotation
                .abs_diff_eq(Quat::from_rotation_x(FRAC_PI_2 / 2.0), 1e-5)
        );
        // from 170 to -170 degrees is 20 degrees, not 340
        let near = |degrees: f32| about_x(degrees.to_radians());
        let half = near(170.0).blend(&near(-170.0), 0.5);
        assert!((half.rotation * Vec3::Y).abs_diff_eq(Vec3::NEG_Y, 1e-4));
    }

    #[test]
    fn mask_keeps_the_legs_out_of_it() {
        let (model, [body, leg, arm, hand]) = body();
        let rest = vec![Trs::IDENTITY; 4];
        let mut wave = Pose::new(&model);
        for id in [leg, arm, hand] {
            wave.set(id, Local::Parts(about_x(1.0)));
        }
        let mask = Mask::none(&model).with(&model, arm, 1.0).with(&model, hand, 0.5);
        let mut pose = Pose::new(&model);
        pose.blend(&wave, 1.0, Some(&mask), &rest);
        assert_eq!((pose.get(body), pose.get(leg)), (Local::Rest, Local::Rest));
        assert_eq!(pose.get(arm), Local::Parts(about_x(1.0)));
        let Local::Parts(turned) = pose.get(hand) else {
            panic!()
        };
        assert!(turned.rotation.abs_diff_eq(Quat::from_rotation_x(0.5), 1e-5));
    }

    #[test]
    fn adding_does_the_same_from_another_place() {
        let (model, [body, ..]) = body();
        let shifted = |x: f32, turn: f32| Trs {
            translation: Vec3::new(x, 0.0, 0.0),
            ..about_x(turn)
        };
        let mut rest = vec![Trs::IDENTITY; 4];
        rest[body.index()] = shifted(1.0, 0.2);
        let mut breath = Pose::new(&model);
        breath.set(body, Local::Parts(shifted(1.5, 0.3)));
        let mut pose = Pose::new(&model);
        pose.set(body, Local::Parts(shifted(4.0, PI)));
        pose.add(&breath, 0.5, None, &rest);
        let Local::Parts(result) = pose.get(body) else {
            panic!()
        };
        assert!((result.translation.x - 4.25).abs() < 1e-6);
        assert!(result.rotation.dot(Quat::from_rotation_x(PI + 0.05)).abs() > 1.0 - 1e-6);
        // the whole of a pose added to the rest is the pose
        let mut pose = Pose::new(&model);
        pose.add(&breath, 1.0, None, &rest);
        assert!(matches!(pose.get(body), Local::Parts(result)
            if result.matrix().abs_diff_eq(shifted(1.5, 0.3).matrix(), 1e-6)));
    }

    #[test]
    fn pose_moves_the_model() {
        let (mut model, [_, _, arm, hand]) = body();
        (model[arm].animated, model[hand].transform) = (true, Mat4::from_translation(Vec3::Z));
        let mut pose = Pose::new(&model);
        pose.set(arm, Local::Parts(about_x(FRAC_PI_2)));
        let transforms = model.pose(&Default::default(), |id| pose.motion(id));
        let place = transforms[hand.index()].w_axis.truncate();
        assert!(place.abs_diff_eq(Vec3::NEG_Y, 1e-6), "{place}");
        // what isn't of the model is passed over
        pose.set(SubmodelId(99), Local::Rest);
        assert_eq!(pose.motion(SubmodelId(99)), Motion::None);
    }
}
