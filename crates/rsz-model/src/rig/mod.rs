// SPDX-License-Identifier: MPL-2.0
//! What makes a model move: bones and skins, animation clips, channels, poses and how to mix them.
//!
//! There is one system for everything that moves by clips: the models of the original's development version (`.ng3d`, see
//! [`eu07m`](crate::eu07m)), and characters of our own. It is data and mathematics; nothing here draws or keeps time.
//!
//! # From a file to the screen
//!
//! ```
//! # use rsz_model::rig::*;
//! # use rsz_model::{Model, Submodel, Kind};
//! # let mut model = Model::default();
//! # let arm = model.add(None, Submodel::new("arm", Kind::Group));
//! # let mut rig = Rig::new(&model);
//! # rig.clips.push(Clip { name: "Wave".into(), duration: 2.0, looped: true, ..Clip::default() });
//! // `model` and `rig` come from `Rigged::load`, and are shared by all who look alike
//! let mut animator = Animator::default();      // one for each of them; it can be saved and sent
//! animator.play(&rig, "wave", 10.0, Play { fade: 0.3, ..Play::default() });
//!
//! // each frame, `now` being the time of the simulation in seconds
//! let now = 10.5;
//! let mut pose = Pose::new(&model);
//! animator.apply(&rig, now, &mut pose);
//! // here the pose may still be changed: the head looks somewhere, a hand holds the controller
//! let transforms = model.pose(&Default::default(), |id| pose.motion(id));
//! for (mesh, skin) in &rig.skins {
//!     let palette = rig.skeletons[skin.skeleton].palette(*mesh, &transforms);
//!     // `palette` goes to a storage buffer, `skin.weights` to a vertex buffer
//! }
//! ```
//!
//! In the vertex shader the matrix of a vertex is the sum of `palette[bones[i]] * weights[i]`. It comes before the transform
//! of the mesh, which is drawn as if it didn't bend. [`skin_vertices`] does the same on the processor and says how the normals go.
//!
//! # A model of our own
//!
//! A character is a [`Model`] whose bones are submodels: groups without anything to draw, each hanging on the one it moves with.
//! Its mesh is one more submodel, made in the pose the bones have in the model. Then
//!
//! 1. [`Rig::new`] takes the rest of the bones from the model,
//! 2. a [`Skeleton`] lists the bones, each with the inverse of its transform from the bone to the model: [`Rig::add_skeleton`]
//!    does it for the pose the model is in,
//! 3. [`Rig::skins`] gets the weights of the vertices of each mesh,
//! 4. [`Rig::clips`] and [`Rig::channels`] get the movements, made in the code or read from a file,
//! 5. [`Rig::release`] tells the model which submodels move, for the original's submodels don't unless told so.
//!
//! Names of clips and channels are found in any case. A clip should have only the submodels it moves, so that clips for the legs
//! and for the arms can play at once; where two move the same one, the one started later wins, or takes a share of it if it
//! was started with a `weight` or a [`Mask`]. The limits of the original are kept in mind where a model has to work there too:
//! it mixes no clips, so the last one started wins at once.

mod animator;
mod channel;
mod clip;
mod pose;
mod skeleton;

pub use animator::{Animator, Happened, Play, Playing};
pub use channel::{Binding, Channel, Driven, Joint, JointKind};
pub use clip::{Clip, ClipEvent, ClipPart, Marker, TurnTrack, VectorKeys, VectorTrack};
pub use pose::{Local, Mask, Pose, Trs};
pub use skeleton::{Bone, Skeleton, VertexWeights, at_rest, skin_vertices};

use rsz_core::glam::Mat4;

use crate::eu07m::Details;
use crate::model::{Model, SubmodelId};

/// How a mesh bends.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// Which of [`Rig::skeletons`].
    pub skeleton: usize,
    /// For each vertex of the mesh.
    pub weights: Vec<VertexWeights>,
}

/// All that makes a model move. It belongs to the model it was made for, and is shared by all its instances.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    rest: Vec<Trs>,
    /// The sets of bones.
    pub skeletons: Vec<Skeleton>,
    /// The meshes which bend.
    pub skins: Vec<(SubmodelId, Skin)>,
    /// The movements.
    pub clips: Vec<Clip>,
    /// The values which move things. All of them are applied, in this order.
    pub channels: Vec<Channel>,
    /// Parts of the model a clip can be kept to, see [`Play::mask`].
    pub masks: Vec<Mask>,
    /// The sizes, the coarser shapes and the named vertices of a model of the newer format.
    pub details: Details,
}

fn find<T>(table: &[T], name: &str, name_of: impl Fn(&T) -> &str) -> Option<usize> {
    table
        .iter()
        .position(|item| name_of(item).eq_ignore_ascii_case(name))
}

impl Rig {
    /// One without any movement, with the submodels at rest where the model has them.
    pub fn new(model: &Model) -> Self {
        let rest = model
            .iter()
            .map(|(_, submodel)| Trs::from_matrix(&submodel.transform));
        Self {
            rest: rest.map(Option::unwrap_or_default).collect(),
            ..Self::default()
        }
    }

    /// The transforms of the submodels at rest by their parts, by the places of the submodels in the table.
    pub fn rest(&self) -> &[Trs] {
        &self.rest
    }

    /// The parts of a submodel at rest as a file has them, which a matrix gives only nearly.
    pub(crate) fn set_rest(&mut self, id: SubmodelId, rest: Trs) {
        if let Some(place) = self.rest.get_mut(id.index()) {
            *place = rest;
        }
    }

    /// Makes a skeleton of submodels as they are in the model now, and gives its number for [`Skin::skeleton`]. The vertices
    /// of the meshes it bends have to be in the frame of the submodel `mesh`.
    pub fn add_skeleton(&mut self, model: &Model, mesh: SubmodelId, bones: &[SubmodelId]) -> usize {
        let transforms = model.rest_transforms();
        let transform = |id: SubmodelId| transforms.get(id.index()).copied().unwrap_or(Mat4::IDENTITY);
        let bones = bones.iter().map(|bone| Bone {
            submodel: *bone,
            inverse_bind: transform(*bone).inverse() * transform(mesh),
        });
        self.skeletons.push(Skeleton {
            bones: bones.collect(),
            root: None,
        });
        self.skeletons.len() - 1
    }

    /// The number of the first clip with the name, in any case.
    pub fn clip(&self, name: &str) -> Option<usize> {
        find(&self.clips, name, |clip| &clip.name)
    }

    /// The number of the first channel with the name, in any case.
    pub fn channel(&self, name: &str) -> Option<usize> {
        find(&self.channels, name, |channel| &channel.name)
    }

    /// Makes the submodels which a clip, a joint or a bone moves ones that can be moved: see
    /// [`Submodel::can_move`](crate::Submodel::can_move). A file which was read has it done.
    pub fn release(&self, model: &mut Model) {
        let clips = self
            .clips
            .iter()
            .flat_map(|clip| &clip.parts)
            .map(|part| part.submodel);
        let bindings = self.channels.iter().flat_map(|channel| &channel.bindings);
        let joints = bindings.filter_map(|binding| match &binding.driven {
            Driven::Joint(joint) => Some(joint.submodel),
            _ => None,
        });
        let bones = self.skeletons.iter().flat_map(|skeleton| &skeleton.bones);
        for id in clips.chain(joints).chain(bones.map(|bone| bone.submodel)) {
            if id.index() < model.len() {
                model[id].animated = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::Vec3;

    use super::*;
    use crate::model::{Kind, Submodel};

    #[test]
    fn names_are_found_in_any_case_and_the_first_one_wins() {
        let clip = |name: &str| Clip {
            name: name.into(),
            ..Clip::default()
        };
        let rig = Rig {
            clips: vec![clip("Pant1"), clip("pant2"), clip("PANT1")],
            ..Rig::default()
        };
        let found = ["pant1", "PANT2", "pant", "pant21"].map(|name| rig.clip(name));
        assert_eq!(found, [Some(0), Some(1), None, None]);
    }

    #[test]
    fn skeleton_of_a_model_is_at_rest_in_it() {
        let mut model = Model::default();
        let shifted = |name: &str, x: f32| {
            let mut submodel = Submodel::new(name, Kind::Group);
            submodel.transform = Mat4::from_translation(Vec3::new(x, 0.0, 0.0)) * Mat4::from_rotation_z(x);
            submodel
        };
        let mesh = model.add(None, shifted("skin", 3.0));
        let hip = model.add(None, shifted("hip", 1.0));
        let knee = model.add(Some(hip), shifted("knee", 0.5));
        let mut rig = Rig::new(&model);
        let skeleton = rig.add_skeleton(&model, mesh, &[hip, knee]);
        let palette = |model: &Model| rig.skeletons[skeleton].palette(mesh, &model.rest_transforms());
        assert!(at_rest(&palette(&model), 1e-5, 1.0));
        assert!(
            rig.rest()[knee.index()]
                .translation
                .abs_diff_eq(Vec3::new(0.5, 0.0, 0.0), 1e-6)
        );
        // a bone without a transform can be moved once the rig says so
        model[knee].transform = Mat4::IDENTITY;
        assert!(!model[knee].can_move());
        rig.release(&mut model);
        assert!(model[knee].can_move() && !model[mesh].animated);
        assert!(!at_rest(&palette(&model), 1e-5, 1.0));
    }
}
