// SPDX-License-Identifier: MPL-2.0
//! What the application hands over for each picture. Everything in it is plain data; positions are in the frame of the world.

use std::sync::Arc;

use glam::{DMat4, DQuat, DVec3, Mat4, Vec2, Vec3};

use crate::avatar::Avatar;
use crate::camera::Camera;
use crate::dust::LineDust;
use crate::fireworks::Shell;
use crate::ground::GroundInput;
use crate::ids::{MaterialId, ModelId, TextureId};
use crate::lamps::LampEffectInput;
use crate::nature::NatureInput;
use crate::overlay::Overlay;
use crate::particles::ParticleInput;
use crate::picture::PictureInput;
use crate::rays::RayInput;
use crate::sky::Sky;
use crate::sky_volume::SkyVolumeInput;
use crate::upscaling::UpscalingInput;
use crate::windscreen::WindscreenInput;

/// One picture.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// Where it is taken from.
    pub camera: Camera,
    /// Seconds since some moment, for waves, clouds and drops. It must not jump back.
    pub time: f64,
    /// Seconds since the last picture.
    pub elapsed: f32,
    /// The world stands still, as in a pause: nothing falls, blows or melts, though there are pictures all the time and the eye goes on
    /// getting used to the light.
    pub stands: bool,
    /// Sun, moon, stars, clouds.
    pub sky: Sky,
    /// How far one sees.
    pub fog: Fog,
    /// What falls and what lies.
    pub weather: Weather<'a>,
    /// What is over the camera.
    pub shade: Shade,
    /// Things which move, and all others which are not in the [`Scenery`](crate::Scenery).
    pub instances: &'a [Instance],
    /// Lights which are not a part of a model: headlights, the lamps of a cab.
    pub lamps: &'a [Lamp],
    /// Wires and cables which move.
    pub wires: &'a [Wire],
    /// People.
    pub avatars: &'a [Avatar],
    /// What is drawn over the picture, in pixels of the output.
    pub overlay: Option<&'a Overlay>,
    /// The picture has nothing to do with the last one: a cut of the camera, another vehicle, the end of loading. Nothing of the last
    /// frames is blended in, and nothing moved.
    pub cut: bool,
    /// The scenery lies on a globe with this radius up to its height 0, metres; all places are those on its plane. It counts only with
    /// [`Settings::globe`](crate::Settings::globe).
    pub globe: Option<f64>,
    /// Correction of the exposure, in steps of twice the light.
    pub exposure: f32,
    /// For ambient occlusion, reflections, motion blur.
    pub picture: PictureInput<'a>,
    /// For the upscaler.
    pub upscaling: UpscalingInput<'a>,
    /// For clouds, fog and shafts of light.
    pub sky_volume: SkyVolumeInput<'a>,
    /// For smoke, steam, dust, sparks.
    pub particles: ParticleInput<'a>,
    /// For grass, terrain, trees.
    pub nature: NatureInput<'a>,
    /// For snow, puddles, lakes.
    pub ground: GroundInput<'a>,
    /// For glare, shadows of lamps, dark places.
    pub lamp_effects: LampEffectInput<'a>,
    /// For the glass of a cab.
    pub windscreen: WindscreenInput<'a>,
    /// How dust and snow lie on the overhead lines.
    pub line_dust: Option<&'a LineDust>,
    /// For reflections followed by rays.
    pub rays: RayInput,
    /// For the eye of a headset, if the picture is for one.
    pub eye: crate::EyeInput<'a>,
    /// The shells of fireworks in the air.
    pub fireworks: &'a [Shell],
}

impl Default for Frame<'_> {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            time: 0.0,
            elapsed: 1.0 / 60.0,
            stands: false,
            sky: Sky::default(),
            fog: Fog::default(),
            weather: Weather::default(),
            shade: Shade::default(),
            instances: &[],
            lamps: &[],
            wires: &[],
            avatars: &[],
            overlay: None,
            cut: false,
            globe: None,
            exposure: 0.0,
            picture: PictureInput::default(),
            upscaling: UpscalingInput::default(),
            sky_volume: SkyVolumeInput::default(),
            particles: ParticleInput::default(),
            nature: NatureInput::default(),
            ground: GroundInput::default(),
            lamp_effects: LampEffectInput::default(),
            windscreen: WindscreenInput::default(),
            line_dust: None,
            rays: RayInput::default(),
            eye: crate::EyeInput::default(),
            fireworks: &[],
        }
    }
}

/// How far one sees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// Distance at which the haze leaves a twentieth of the light, metres.
    pub visibility: f32,
    /// Fog lying on the ground, if there is any.
    pub ground: Option<GroundFog>,
    /// Height of the ground the fog lies on, in the world, metres.
    pub level: f64,
}

impl Default for Fog {
    fn default() -> Self {
        Self {
            visibility: 20_000.0,
            ground: None,
            level: 0.0,
        }
    }
}

/// Fog lying on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundFog {
    /// Distance one sees in it, metres.
    pub visibility: f32,
    /// How high it reaches, metres.
    pub thickness: f32,
}

/// What falls from the sky and what of it lies on things.
#[derive(Clone, Copy, Debug, Default)]
pub struct Weather<'a> {
    /// Rain falling now: 0 none, 1 a downpour.
    pub rain: f32,
    /// Snow falling now: 0 none, 1 a snowstorm.
    pub snow: f32,
    /// Water on surfaces in the open: 0 dry, 1 streaming.
    pub wetness: f32,
    /// Snow lying on surfaces turned up, 0 to 1.
    pub snow_cover: f32,
    /// Wind, metres per second, along `x` and `z` of the world.
    pub wind: Vec2,
    /// The gusts it carries over the land. `None`: the renderer carries a field of its own, and what falls has none.
    pub gusts: Option<Gusts>,
    /// Places the rain does not get into: cabs, coaches, halls.
    pub dry: &'a [Shelter],
}

/// The field of gusts of `rsz_weather::wind`, the same on every computer of a session.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gusts {
    /// How far the wind has carried it, metres along `x` and `z` of the world, 0 to 256.
    pub carried: Vec2,
    /// The wind at the camera with the gust which goes over it, metres per second.
    pub here: Vec2,
}

/// A box the rain does not get into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelter {
    /// Its middle, in the world.
    pub centre: DVec3,
    /// How it is turned.
    pub rotation: DQuat,
    /// Half of its sides, metres.
    pub half: Vec3,
}

/// What takes the light of the sky away around the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    /// Share of the sun: 0.2 in a tunnel, 0.4 in a canyon, 1 in the open.
    pub sun: f32,
    /// Share of the light of the sky.
    pub sky: f32,
}

impl Default for Shade {
    fn default() -> Self {
        Self { sun: 1.0, sky: 1.0 }
    }
}

/// A model somewhere in the world.
#[derive(Clone, Debug)]
pub struct Instance {
    /// The same in all frames the thing is in, and no other's: its place in the last frame is found by it.
    pub id: u64,
    /// What is drawn.
    pub model: ModelId,
    /// From the frame of the model to the world.
    pub transform: DMat4,
    /// From the frames of the submodels to that of the model, as [`rsz_model::Model::pose`] gives them. `None`: nothing moves.
    pub pose: Option<Arc<[Mat4]>>,
    /// The materials of the skins.
    pub skins: [Option<MaterialId>; 4],
    /// What the application says about some of the submodels.
    pub states: Arc<[SubmodelState]>,
    /// Which light and weather gets to it.
    pub place: Surrounding,
    /// It casts shadows.
    pub shadows: bool,
    /// How much of it is there: 1 all, 0 nothing. Between them it is drawn through a sieve.
    pub presence: f32,
    /// Where in its movement it is, if that is kept in textures (the shader `vat`). `None`: by its place, or by its turn, as the material
    /// says.
    pub moment: Option<Moment>,
    /// Which of the looks of its materials it has, if they have several ([`Resources::vary`](crate::Resources::vary)): this and the number
    /// of the group of the submodel, over and over again.
    pub variant: u32,
    /// How high the rails are in the world, for a part of an overhead line: dust and snow lie on it ([`dust`](crate::dust)) where its
    /// material has textures for the normals and the gloss.
    pub rail: Option<f64>,
}

/// A moment of a movement kept in textures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    /// Which of the clips the textures have: its number and a half, as a share of all of them.
    pub clip: f32,
    /// How far into the clip it is at the time 0 of the frame, as a share of it. The time goes on from there with the speed of the material
    /// (`vat_speed`), if its `vat_random` is 1.
    pub phase: f32,
}

impl Instance {
    /// A thing in the open with nothing special about it.
    pub fn new(id: u64, model: ModelId, transform: DMat4) -> Self {
        Self {
            id,
            model,
            transform,
            pose: None,
            skins: [None; 4],
            states: Arc::from([]),
            place: Surrounding::Open,
            shadows: true,
            presence: 1.0,
            moment: None,
            variant: 0,
            rail: None,
        }
    }
}

/// Which light and weather gets to a thing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Surrounding {
    /// All of it.
    #[default]
    Open,
    /// It is inside of a vehicle or a house: neither rain nor snow. A share of the light outside comes in through the windows.
    Inside,
}

/// What the application says about a submodel. What is `None` stays as the model has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubmodelState {
    /// Which submodel: [`rsz_model::SubmodelId::index`].
    pub submodel: u32,
    /// Shown or not, with all under it.
    pub visible: Option<bool>,
    /// How strongly it shines, whatever the light around: 0 is not at all.
    pub emission: Option<f32>,
    /// Its colour, as authored (sRGB).
    pub colour: Option<Vec3>,
    /// How opaque it is, 0 to 1. Only for the submodels drawn with the translucent ones.
    pub opacity: Option<f32>,
    /// A picture in place of its texture: the screen of a cab, drawn by a script. It shines with the strength of `emission`, 1 if
    /// that is not given, and is seen just as it was drawn, whatever the light around.
    pub screen: Option<TextureId>,
}

/// A light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// In the world.
    pub position: DVec3,
    /// Its linear colour times its strength: a white wall 1 m in front of a lamp of strength 1 shows 1.
    pub colour: Vec3,
    /// Radius of the shining body, metres.
    pub radius: f32,
    /// The light ends here, metres.
    pub range: f32,
    /// Where it shines.
    pub shape: LampShape,
    /// Things cast shadows in it, if the quality allows for one more.
    pub shadows: bool,
    /// How well its beam is seen in fog and rain, 0 to 1.
    pub beam: f32,
}

/// Where a lamp shines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LampShape {
    /// To all sides.
    Point,
    /// Into a cone.
    Cone {
        /// Along its axis.
        direction: Vec3,
        /// Half of the angle it is at its full in, radians.
        inner: f32,
        /// Half of the angle it ends at.
        outer: f32,
    },
    /// The beam of a headlight: a cone which gets weaker with the distance more slowly than a bare lamp does.
    Beam {
        /// Along its axis.
        direction: Vec3,
        /// Half of its angle, radians.
        outer: f32,
    },
    /// All lamps at an end of a train together, which light what is ahead by the picture of their beams
    /// ([`Renderer::set_light_pictures`](crate::Renderer::set_light_pictures)). It is thrown from far behind the train, so the beam
    /// is as wide as the train and hardly gets wider.
    Headlights {
        /// Along their axis.
        direction: Vec3,
        /// Half of the angle of their beam in the air, radians.
        outer: f32,
        /// The place the picture is thrown from: so far behind the lamp, and so much higher, metres.
        back: f32,
        /// See `back`.
        up: f32,
        /// Which of them are lit: the left one, the one high up, the right one.
        lit: [bool; 3],
    },
}

impl Default for Lamp {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            colour: Vec3::ONE,
            radius: 0.05,
            range: 30.0,
            shape: LampShape::Point,
            shadows: false,
            beam: 0.0,
        }
    }
}

impl Lamp {
    /// A headlight. `strength` is about 1 for dipped lights and 2 for full ones.
    pub fn headlight(position: DVec3, direction: Vec3, colour: Vec3, strength: f32) -> Self {
        Self {
            position,
            colour: colour * strength,
            radius: 0.1,
            range: 400.0,
            shape: LampShape::Beam {
                direction,
                outer: 22_f32.to_radians(),
            },
            shadows: true,
            beam: 1.0,
        }
    }
}

/// A straight piece of a wire, a cable or a rail far away. It is never thinner than a pixel; when it should be, it gets paler, so
/// that it doesn't flicker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
    /// One end, in the world.
    pub from: DVec3,
    /// The other end.
    pub to: DVec3,
    /// Its thickness, metres.
    pub thickness: f32,
    /// Its linear colour.
    pub colour: Vec3,
    /// It is drawn from this distance on, metres: for rails, which are models closer than that.
    pub nearest: f32,
    /// Whether it casts a shadow of the sun. Only the wires of a frame do, near the camera.
    pub casts: WireCasts,
}

/// Whether a [`Wire`] casts a shadow of the sun.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WireCasts {
    /// It casts none.
    #[default]
    Nothing,
    /// It is seen, and so is its shadow.
    Shadow,
    /// Its shadow alone is seen: the wire itself is a model there.
    ShadowAlone,
}

impl Default for Wire {
    fn default() -> Self {
        Self {
            from: DVec3::ZERO,
            to: DVec3::ZERO,
            thickness: 0.012,
            colour: Vec3::new(0.03, 0.025, 0.02),
            nearest: 0.0,
            casts: WireCasts::Nothing,
        }
    }
}
