// SPDX-License-Identifier: MPL-2.0
//! What the renderer has to be told for its effects: the air, what flies in it, what lies on the ground, the glass of the cab, the light of
//! rooms, and the animals. Each part keeps what it needs from picture to picture and takes the rest from the scene.

pub mod air;
pub mod arms;
pub mod beasts;
pub mod glass;
pub mod ground;
pub mod known;
pub mod lights;
pub mod shelter;
pub mod smoke;
pub mod ways;
pub mod wipers;

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::Pose;
use rsz_core::glam::{DVec3, Vec3};
use rsz_render::frame::{Frame as Picture, Instance, Lamp, Shelter};
use rsz_render::lamps::{DarkPlaces, LampEffectInput};
use rsz_render::nature::Pusher;
use rsz_render::particles::{Emitter, ParticleInput};
use rsz_render::picture::{Carried, PictureInput};
use rsz_render::sky_volume::CloudLayer;
use rsz_render::upscaling::UpscalingInput;
use rsz_render::windscreen::WindscreenInput;
use rsz_render::{ModelId, Quality, Renderer};

use super::Source;
use super::objects::Objects;
use super::trains::Trains;
use crate::content::Content;
use crate::content::footing::Floor;
use crate::content::models::ModelInfo;
use crate::world::scene::{Scene, WeatherScene};
use beasts::Beasts;
use glass::{Glass, GlassOfCab};
use ground::Ground;
use known::Known;
use lights::Lights;
use shelter::Shelters;
use smoke::Smoke;

/// Vehicles nearer than this are mirrored where they are and not where they were, metres.
const CARRIED: f64 = 80.0;
/// The most of them the renderer takes.
const MOST_CARRIED: usize = 8;
/// Vehicles nearer than this bend the grass, metres.
const PUSHES: f64 = 60.0;

/// What a round needs of the stage.
pub(super) struct Round<'r> {
    pub content: &'r Content,
    pub scene: &'r Scene,
    pub eye: DVec3,
    /// Seconds of the world since the last picture.
    pub dt: f32,
    /// The time of the picture, [`Picture::time`].
    pub time: f64,
    /// Brightness of the scene, about 1.25 at noon.
    pub luminance: f32,
    pub objects: &'r Objects,
    pub trains: &'r Trains,
    pub infos: &'r HashMap<ModelId, Arc<ModelInfo>>,
    pub known: &'r HashMap<ModelId, Arc<Known>>,
    /// The glass of the cabs which are there.
    pub glass: &'r HashMap<ModelId, Arc<GlassOfCab>>,
    /// The renderer works out by itself where it is dark.
    pub finds_dark_places: bool,
    /// What the floor under a place is made of, and its height.
    pub floor: &'r dyn Fn(DVec3) -> Option<Floor>,
    pub height: &'r dyn Fn(DVec3) -> Option<f64>,
}

/// Work for other threads which the effects ask for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    /// The tracks and roads around the camera.
    pub ways: bool,
    /// The marks of the insects on the glass.
    pub marks: bool,
}

/// All of it.
pub struct Effects {
    pub(super) ground: Ground,
    pub(super) glass: Glass,
    /// The box the wipers of our own are made of.
    arm: Option<ModelId>,
    smoke: Smoke,
    lights: Lights,
    shelters: Shelters,
    beasts: Beasts,
    layers: Vec<CloudLayer>,
    carried: Vec<Carried>,
    pushers: Vec<Pusher>,
    /// Another number whenever something which stands still came or went.
    still: u64,
}

impl Effects {
    /// Nothing of it yet.
    pub fn new(seed: u64, quality: Quality) -> Self {
        Self {
            ground: Ground::default(),
            glass: Glass::default(),
            arm: None,
            smoke: Smoke::default(),
            lights: Lights::default(),
            shelters: Shelters::default(),
            beasts: Beasts::new(seed, quality),
            layers: Vec::new(),
            carried: Vec::new(),
            pushers: Vec::new(),
            still: 0,
        }
    }

    /// Another level of quality.
    pub fn set_quality(&mut self, quality: Quality) {
        self.beasts.set_quality(quality);
    }

    /// Something of the scenery which stands still came, went or was changed.
    pub fn still_changed(&mut self) {
        self.still += 1;
    }

    /// Goes on to a scene. Adds the animals, the lamps of rooms and the roofs to what the stage has.
    pub(super) fn update(
        &mut self,
        renderer: &mut Renderer,
        sources: &mut HashMap<ModelId, Source>,
        round: &Round<'_>,
        instances: &mut Vec<Instance>,
        lamps: &mut Vec<Lamp>,
        boxes: &mut Vec<Shelter>,
    ) -> Wanted {
        self.layers = air::layers(&round.scene.weather);
        self.smoke.update(round);
        self.lights.update(round);
        lamps.extend_from_slice(self.lights.lamps());
        self.shelters.update(round, boxes);
        self.beasts.update(renderer, sources, round, instances);
        self.follow_vehicles(round);
        let lights = &self.lights;
        let marks = self.glass.update(round, |vehicle| {
            if vehicle.works.in_tunnel {
                return 1.0;
            }
            // where hardly any sky is seen from, hardly any rain comes
            ((0.7 - lights.sky(vehicle)) / 0.4).clamp(0.0, 1.0)
        });
        if let Some((model, transform)) = self.glass.marks() {
            instances.push(Instance {
                shadows: false,
                ..Instance::new(super::ids::SWITCH | super::ids::VEHICLE, model, transform)
            });
        }
        if let Some((boxes, cab)) = self.glass.boxes() {
            let model = *self.arm.get_or_insert_with(|| {
                let resources = &mut renderer.resources;
                let material = resources.material(arms::material());
                let model = resources.model(arms::MODEL);
                resources.supply_model(model, arms::unit_box(material));
                model
            });
            let first = super::ids::SWITCH | super::ids::VEHICLE | 1;
            instances.extend(arms::instances(boxes, first, model, cab));
        }
        Wanted {
            ways: self.ground.update(round),
            marks,
        }
    }

    fn follow_vehicles(&mut self, round: &Round<'_>) {
        self.carried.clear();
        self.pushers.clear();
        let mut near: Vec<(f64, usize)> = Vec::new();
        for (number, vehicle) in round.scene.vehicles.iter().enumerate() {
            let away = vehicle.motion.pose.position.distance(round.eye);
            if away < CARRIED && vehicle.motion.velocity.length_squared() > 1e-4 {
                near.push((away, number));
            }
            if away < PUSHES {
                self.pushers.push(pusher(vehicle));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let vehicles = near.iter().take(MOST_CARRIED);
        self.carried.extend(vehicles.map(|(_, number)| {
            let vehicle = &round.scene.vehicles[*number];
            let (width, height) = vehicle.kind.cross();
            let half = DVec3::new(width, height, vehicle.kind.length()) * 0.5;
            Carried {
                id: u64::from(vehicle.id.0),
                transform: vehicle.motion.pose.matrix(),
                centre: Vec3::Y * half.y as f32,
                half: half.as_vec3(),
            }
        }));
    }

    /// The sources of smoke, to be lent to [`Effects::put_into`].
    pub fn emitters(&self) -> Vec<Emitter<'_>> {
        self.smoke.emitters()
    }

    /// The model of the marks insects left on the glass of the cab.
    pub fn marks_on_glass(&self) -> Option<ModelId> {
        self.glass.marks().map(|(model, _)| model)
    }

    /// The animals.
    pub fn beasts(&self) -> &Beasts {
        &self.beasts
    }

    /// What flies: also the arcs which struck, for their sounds.
    pub fn smoke(&self) -> &Smoke {
        &self.smoke
    }

    /// Fills in all inputs of the effects. `work`: milliseconds the game itself worked on the last picture.
    pub fn put_into<'p>(
        &'p self,
        picture: Picture<'p>,
        weather: &WeatherScene,
        work: f32,
        emitters: &'p [Emitter<'p>],
        glass: &'p HashMap<ModelId, Arc<GlassOfCab>>,
    ) -> Picture<'p> {
        let of_cab = self.glass.model(glass).and_then(|model| glass.get(&model));
        let mut nature = picture.nature;
        nature.pushers = &self.pushers;
        Picture {
            shade: self.lights.shade(),
            picture: PictureInput {
                carried: &self.carried,
            },
            sky_volume: air::input(weather, &self.layers),
            particles: ParticleInput {
                emitters,
                passing: self.smoke.passing(),
                arcs: self.smoke.arcs(),
                temperature: weather.temperature,
            },
            ground: self.ground.input(weather),
            lamp_effects: LampEffectInput {
                cab: self.lights.cab(),
                still_version: self.still,
                meter: Some(self.lights.meter()),
            },
            windscreen: WindscreenInput {
                cab: self.glass.input(of_cab),
            },
            nature,
            upscaling: UpscalingInput {
                work,
                ..UpscalingInput::default()
            },
            ..picture
        }
    }
}

/// Whether the renderer finds dark places by itself.
pub(super) fn finds_dark_places(renderer: &Renderer) -> bool {
    renderer.gpu.takes_effects() && renderer.settings().lamp_effects.dark_places != DarkPlaces::Off
}

/// The box of a vehicle which bends the grass beside it with the air it drags along.
fn pusher(vehicle: &crate::world::scene::VehicleScene) -> Pusher {
    let pose: Pose = vehicle.motion.pose;
    let (width, height) = vehicle.kind.cross();
    let half = DVec3::new(width, height, vehicle.kind.length()) * 0.5;
    Pusher {
        centre: pose.to_parent(DVec3::Y * half.y),
        rotation: pose.rotation,
        half: half.as_vec3(),
        velocity: vehicle.motion.velocity.as_vec3(),
        weight: 0.0,
    }
}
