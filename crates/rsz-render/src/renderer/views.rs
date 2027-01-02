// SPDX-License-Identifier: MPL-2.0
//! Several pictures of the world in one frame: mirrors, side windows on other monitors, both eyes of a headset.
//!
//! The first picture is that of the frame. The others take over what does not depend on the place it is seen from: textures and models,
//! the maps of the shadows, the light, smoke and rain where they are. What a picture remembers of the last one, for blending, reflections
//! and what is hidden, each keeps for itself under its number ([`ExtraView::id`]).

use glam::DVec3;

use crate::camera::Camera;
use crate::effects::{Effects, Setup};
use crate::ids::TextureId;
use crate::kept::Kept;
use crate::lamps::Glare;
use crate::overlay::Overlay;
use crate::picture::Picture;
use crate::post::Sight;
use crate::shadows::{Drawn, ShadowMap};
use crate::sky_volume::SkyVolume;
use crate::upscaling::Upscaling;

use super::canvases::Canvases;
use super::{Past, Target};

/// Another picture of the world in the same frame, for [`Renderer::render_views`](crate::Renderer::render_views).
#[derive(Clone, Copy, Debug)]
pub struct ExtraView<'a> {
    /// The same in each frame, and no other's: what is remembered of the last picture is found by it.
    pub id: u64,
    /// Where it is taken from. For a mirror [`Camera::in_mirror`], for the eyes of a headset [`Camera::of_slopes`], for a monitor
    /// which is a window beside the first one [`Camera::through_window`].
    pub camera: Camera,
    /// Where it is drawn to.
    pub target: ViewTarget<'a>,
    /// What is drawn over it.
    pub overlay: Option<&'a Overlay>,
    /// Side of the picture it is drawn in against the first one's share: 1 for an eye, less for a small mirror.
    pub scale: f32,
    /// Share of the distances things are drawn to: 1 for an eye, less for a small mirror.
    pub range: f32,
    /// It gets used to its own light. Otherwise it is exposed as the first one, which is right for all that is seen together with it.
    pub own_exposure: bool,
    /// It has nothing to do with its last picture.
    pub cut: bool,
    /// For the eye of a headset, if it is one.
    pub eye: crate::EyeInput<'a>,
}

impl<'a> ExtraView<'a> {
    /// A picture like the first one.
    pub fn new(id: u64, camera: Camera, target: ViewTarget<'a>) -> Self {
        Self {
            id,
            camera,
            target,
            overlay: None,
            scale: 1.0,
            range: 1.0,
            own_exposure: false,
            cut: false,
            eye: crate::EyeInput::default(),
        }
    }
}

/// Where a picture is drawn to.
#[derive(Clone, Copy, Debug)]
pub enum ViewTarget<'a> {
    /// A window or any other picture.
    Picture(Target<'a>),
    /// A canvas of [`Resources::canvas`](crate::Resources::canvas), which a model shows as its
    /// [`screen`](crate::frame::SubmodelState::screen): a mirror, or the screen of a camera outside. It is seen there from the next frame on.
    Canvas(TextureId),
}

/// Farther from the first camera than this a view has maps of the shadows of its own, metres.
const SHARED: f64 = 20.0;
/// Frames after which what is remembered of a picture nobody asks for any more is thrown away.
pub(super) const KEPT: u64 = 120;

impl ExtraView<'_> {
    /// Whether the maps of the shadows of the first camera serve this one.
    pub(super) fn shares(&self, first: &Camera) -> bool {
        self.camera.position.distance(first.position) < SHARED
    }

    /// Whether it looks another way than the first camera, so that the maps of the shadows have to lie all around.
    pub(super) fn looks_elsewhere(&self, first: &Camera) -> bool {
        let ahead = |camera: &Camera| camera.rotation * DVec3::NEG_Z;
        ahead(&self.camera).dot(ahead(first)) < 0.94
    }
}

/// What belongs to a picture and not to the world.
#[derive(Debug, Default)]
pub(super) struct ViewState {
    pub canvases: Option<Canvases>,
    pub kept: Kept,
    pub past: Option<Past>,
    pub sight: Option<Sight>,
    picture: Picture,
    sky_volume: SkyVolume,
    upscaling: Upscaling,
    glare: Glare,
    /// The last frame it was in.
    pub seen: u64,
}

impl ViewState {
    /// For other settings.
    pub fn set(&mut self, setup: &Setup<'_>) {
        use crate::effects::Effect;
        self.picture.set(setup);
        self.sky_volume.set(setup);
        self.upscaling.be_beside();
        self.upscaling.set(setup);
        self.glare.set(setup);
    }

    /// Changes places with those of the effects.
    pub fn swap(&mut self, effects: &mut Effects) {
        std::mem::swap(&mut self.picture, &mut effects.picture);
        std::mem::swap(&mut self.sky_volume, &mut effects.sky_volume);
        std::mem::swap(&mut self.upscaling, &mut effects.upscaling);
        std::mem::swap(&mut self.glare, &mut effects.lamps.glare);
    }
}

/// The maps of the shadows of the first picture, for the others.
#[derive(Debug, Default)]
pub(super) struct SharedMaps {
    pub camera: DVec3,
    pub sun: Vec<ShadowMap>,
    pub lamps: Vec<ShadowMap>,
    /// Which of the lamps of the frame, counted with the arcs, has which map.
    pub of_lamp: Vec<(usize, usize)>,
    pub drawn: Drawn,
}

impl SharedMaps {
    /// Both kinds as they are read from another place.
    pub fn seen_from(&self, camera: DVec3) -> (Vec<ShadowMap>, Vec<ShadowMap>) {
        let moved = glam::Mat4::from_translation((camera - self.camera).as_vec3());
        let shifted = |maps: &[ShadowMap]| {
            maps.iter()
                .map(|map| ShadowMap {
                    lookup: map.lookup * moved,
                    ..*map
                })
                .collect()
        };
        (shifted(&self.sun), shifted(&self.lamps))
    }
}
