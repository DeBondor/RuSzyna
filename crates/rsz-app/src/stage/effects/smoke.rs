// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/particles.cpp, vehicle/smoke.cpp, vehicle/dynamic/weather.cpp (what a vehicle throws up)
//! What flies: the smoke of engines and chimneys, what trains whirl up, and the arcs at the pantographs.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::Frame;
use rsz_core::glam::{DVec3, Vec3};
use rsz_render::ModelId;
use rsz_render::frame::Shelter;
use rsz_render::particles::{
    ARC_FILE, ArcSettings, Arcing, ElectricArc, Emitter, EmitterTemplate, Passing, Strip, Struck, WireWeather,
};
use rsz_render::sky_volume::{SnowHaze, Stir};
use rsz_text::Diagnostics;
use rsz_vehicle::snow_wake;
use rsz_vehicle_def::fiz::EngineKind;
use rsz_vfs::Vfs;

use super::Round;
use super::known::Known;
use crate::stage::ids;
use crate::stage::trains::shelter;
use crate::world::scene::{VehicleModel, VehicleScene, WeatherScene};

/// Vehicles nearer than this stir the air, metres.
const STIRS: f64 = 250.0;
/// Pantographs nearer than this are looked at, metres.
const ARCS: f64 = 1500.0;
/// Chimneys are looked for anew so often, seconds: models come and go.
const LOOK: f32 = 1.0;
/// Snow thinner than this doesn't fly, metres.
const THIN: f32 = 0.01;
/// From the camera to the corners of the map of the snow in the air, metres.
const HAZE_SIGHT: f64 = 543.0;

/// A source of smoke as it is now.
#[derive(Clone, Debug)]
struct Source {
    id: u64,
    template: Arc<EmitterTemplate>,
    place: DVec3,
    rate: f32,
    opacity: f32,
    speed: f32,
    colour: Option<Vec3>,
    axis: Vec3,
    vehicle_speed: Option<f32>,
}

/// All that flies through the air.
#[derive(Debug)]
pub struct Smoke {
    templates: HashMap<String, Option<Arc<EmitterTemplate>>>,
    chimneys: Vec<Source>,
    engines: Vec<Source>,
    passing: Vec<Passing>,
    arcing: Arcing,
    struck: Vec<Struck>,
    look_in: f32,
    /// The snow in the air over the tracks, and where the camera was.
    snow: SnowHaze,
    eye: DVec3,
    /// The vehicle the player is in, whose air is clear of it.
    ridden: Option<Shelter>,
}

impl Smoke {
    /// With the arcs as the installation wants them.
    pub fn new(files: &Vfs, diagnostics: &Diagnostics) -> Self {
        Self {
            templates: HashMap::new(),
            chimneys: Vec::new(),
            engines: Vec::new(),
            passing: Vec::new(),
            arcing: Arcing::new(0).with_settings(arcs_of(files, diagnostics)),
            struck: Vec::new(),
            look_in: 0.0,
            snow: SnowHaze::default(),
            eye: DVec3::ZERO,
            ridden: None,
        }
    }
}

/// The numbers of the arcs, out of the file of the installation if it has one.
fn arcs_of(files: &Vfs, diagnostics: &Diagnostics) -> ArcSettings {
    let bytes = files.find(ARC_FILE).and_then(|file| file.read().ok());
    bytes.map_or(ArcSettings::USUAL, |bytes| {
        ArcSettings::parse(&String::from_utf8_lossy(&bytes), diagnostics)
    })
}

/// The colour of what comes out of the chimney of a steam locomotive, from white steam to the smoke of coal.
fn colour_of(darkness: f32) -> Vec3 {
    EmitterTemplate::STEAM
        .colour
        .lerp(EmitterTemplate::COAL_SMOKE.colour, darkness.clamp(0.0, 1.0))
}

/// The description of a source, which each name has a file for.
fn template(
    templates: &mut HashMap<String, Option<Arc<EmitterTemplate>>>,
    files: &Vfs,
    name: &str,
) -> Option<Arc<EmitterTemplate>> {
    if let Some(known) = templates.get(name) {
        return known.clone();
    }
    let path = EmitterTemplate::file(name);
    let bytes = files.find(&path).and_then(|file| file.read().ok());
    let made = bytes.map(|bytes| {
        let diagnostics = Diagnostics::default();
        let made = EmitterTemplate::parse(name, &String::from_utf8_lossy(&bytes), &diagnostics);
        Arc::new(made)
    });
    if made.is_none() {
        tracing::warn!("{path} isn't there, so nothing smokes at {name}");
    }
    templates.insert(name.to_owned(), made.clone());
    made
}

impl Smoke {
    /// Goes on to a scene.
    pub(super) fn update(&mut self, round: &Round<'_>) {
        self.look_in -= round.dt;
        if self.look_in <= 0.0 {
            self.look_in = LOOK;
            self.look_for_chimneys(round);
        }
        self.engines.clear();
        self.passing.clear();
        for vehicle in &round.scene.vehicles {
            let away = vehicle.motion.pose.position.distance(round.eye);
            self.add_engine(round, vehicle);
            if away < STIRS {
                self.passing.push(passing(vehicle, &round.scene.weather));
            }
        }
        self.step_arcs(round);
        self.step_snow(round);
    }

    /// The snow in the air goes on: where there is none to fly there is nothing to do.
    fn step_snow(&mut self, round: &Round<'_>) {
        if !round.draws_snow_haze {
            self.snow.clear();
            return;
        }
        let weather = &round.scene.weather;
        let went = round.eye.distance(std::mem::replace(&mut self.eye, round.eye));
        let flies =
            weather.air.snow.depth >= THIN || round.scene.vehicles.iter().any(|it| it.works.snow > 0.0);
        if (!flies && self.snow.is_empty()) || round.dt <= 0.0 {
            return;
        }
        let reach = SnowHaze::reach(
            HAZE_SIGHT.min(2.0 * f64::from(weather.visibility)),
            went / f64::from(round.dt),
        );
        let stirs = |vehicle: &VehicleScene| {
            let away = vehicle.motion.pose.position.distance(round.eye) - 0.5 * vehicle.kind.length();
            if away >= reach {
                return None;
            }
            let by = passing(vehicle, weather);
            (by.snow > 0.0).then_some(Stir {
                middle: by.middle,
                front: by.front,
                speed: by.speed,
                size: by.size,
                strength: by.snow,
            })
        };
        let stirs: Vec<Stir> = round.scene.vehicles.iter().filter_map(stirs).collect();
        self.snow.step(&stirs, weather.wind, round.dt);
        self.ridden = match round.scene.player.map(|player| player.frame) {
            Some(Frame::Vehicle(id)) => round.scene.vehicle(id),
            _ => None,
        }
        .map(|vehicle| shelter(&vehicle.kind, &vehicle.motion.pose));
    }

    /// The snow in the air over the tracks, if there is any.
    pub fn snow_haze(&self) -> Option<&SnowHaze> {
        (!self.snow.is_empty()).then_some(&self.snow)
    }

    /// The box of the vehicle the player is in.
    pub fn ridden(&self) -> Option<Shelter> {
        self.ridden
    }

    fn look_for_chimneys(&mut self, round: &Round<'_>) {
        self.chimneys.clear();
        for (place, model) in round.objects.standing() {
            let Some(known) = round.known.get(&model).filter(|known| !known.smoke.is_empty()) else {
                continue;
            };
            let Some(stands) = round.content.places.models.get(place) else {
                continue;
            };
            for (number, (name, at)) in known.smoke.iter().enumerate() {
                let Some(template) = template(&mut self.templates, &round.content.files, name) else {
                    continue;
                };
                self.chimneys.push(Source {
                    id: ids::OBJECT | ids::PERSON | (place as u64) << 6 | number as u64,
                    rate: template.spawn_rate,
                    template,
                    place: stands.transform.transform_point3(at.as_dvec3()),
                    opacity: 1.0,
                    speed: 1.0,
                    colour: None,
                    axis: Vec3::Y,
                    vehicle_speed: None,
                });
            }
        }
    }

    fn add_engine(&mut self, round: &Round<'_>, vehicle: &VehicleScene) {
        let exhaust = vehicle.works.exhaust;
        if exhaust.rate <= 0.0 || exhaust.opacity <= 0.0 {
            return;
        }
        let Some(known) = main_model(round, vehicle).filter(|known| !known.smoke.is_empty()) else {
            return;
        };
        let pose = vehicle.motion.pose;
        for (number, (name, at)) in known.smoke.iter().enumerate() {
            let Some(template) = template(&mut self.templates, &round.content.files, name) else {
                continue;
            };
            self.engines.push(Source {
                id: ids::VEHICLE | u64::from(vehicle.id.0) << 10 | 0x300 | number as u64,
                rate: template.spawn_rate * exhaust.rate,
                template,
                place: pose.to_parent(at.as_dvec3()),
                opacity: exhaust.opacity,
                speed: exhaust.speed,
                colour: exhaust.darkness.map(colour_of),
                axis: (pose.rotation * DVec3::Y).as_vec3(),
                vehicle_speed: Some(vehicle.motion.velocity.length() as f32),
            });
        }
    }

    fn step_arcs(&mut self, round: &Round<'_>) {
        let weather = &round.scene.weather;
        let mut strips = Vec::new();
        let mut feels_ice = false;
        for vehicle in &round.scene.vehicles {
            let works = &vehicle.works;
            let pose = vehicle.motion.pose;
            if works.strips.is_empty() || pose.position.distance(round.eye) > ARCS {
                continue;
            }
            feels_ice |= works.feels_ice;
            let on_wire = works.strips.iter().filter(|strip| strip.touching).count();
            for (number, strip) in works.strips.iter().enumerate() {
                strips.push(Strip {
                    id: u64::from(vehicle.id.0) << 4 | number as u64 & 15,
                    position: pose.to_parent(strip.place),
                    touching: strip.touching,
                    kept_off: strip.arc > 0.0,
                    joined: on_wire > usize::from(strip.touching),
                    filter: vehicle.kind.def.fiz.engine.kind == EngineKind::ElectricInductionMotor,
                    current: strip.current,
                    wire: strip.wire.map_or(0, |(wire, _)| wire),
                    supply: strip.wire.and_then(|(_, supply)| supply),
                    sheltered: works.in_tunnel,
                });
            }
        }
        // where the physics lets the ice break the contact, the arcs come from those breaks and not from dice of our own
        let icing = if feels_ice {
            0.0
        } else {
            WireWeather {
                temperature: weather.temperature,
                visibility: weather.visibility,
                overcast: weather.overcast,
                ice: Some(weather.air.snow.wire_ice_total()),
            }
            .icing(self.arcing.settings())
        };
        self.struck = self.arcing.step(&strips, icing, round.dt);
    }

    /// The sources of smoke, for the renderer.
    pub fn emitters(&self) -> Vec<Emitter<'_>> {
        let chimneys = self.chimneys.iter().map(|source| Emitter {
            burning: true,
            ..source.emitter()
        });
        chimneys.chain(self.engines.iter().map(Source::emitter)).collect()
    }

    /// The vehicles which stir the air.
    pub fn passing(&self) -> &[Passing] {
        &self.passing
    }

    /// The arcs which burn.
    pub fn arcs(&self) -> &[ElectricArc] {
        self.arcing.arcs()
    }

    /// How they look.
    pub fn arcing(&self) -> &ArcSettings {
        self.arcing.settings()
    }

    /// The arcs which struck in the last picture, by the number of the vehicle times 16 and that of the pantograph, for their sounds.
    pub fn struck(&self) -> &[Struck] {
        &self.struck
    }
}

impl Source {
    fn emitter(&self) -> Emitter<'_> {
        Emitter {
            rate: self.rate,
            opacity: self.opacity,
            speed: self.speed,
            colour: self.colour,
            axis: self.axis,
            vehicle_speed: self.vehicle_speed,
            ..Emitter::new(self.id, &self.template, self.place)
        }
    }
}

/// What is known of the model a vehicle is seen by from outside.
fn main_model<'r>(round: &'r Round<'_>, vehicle: &VehicleScene) -> Option<&'r Known> {
    let model: ModelId = round.trains.model_of(vehicle, VehicleModel::Main)?;
    round.known.get(&model).map(|known| &**known)
}

/// What a vehicle does to the air around it.
fn passing(vehicle: &VehicleScene, weather: &WeatherScene) -> Passing {
    let pose = vehicle.motion.pose;
    let front = (pose.rotation * DVec3::Z).as_vec3();
    let speed = vehicle.motion.velocity.as_vec3().dot(front);
    let (width, height) = vehicle.kind.cross();
    let size = Vec3::new(vehicle.kind.length() as f32, width as f32, height as f32);
    let (air, works) = (&weather.air, &vehicle.works);
    let open = if works.in_tunnel { 0.0 } else { 1.0 };
    let snow = if works.snow > 0.0 || air.snow.depth < THIN {
        works.snow
    } else {
        // where the physics keeps no snow on the tracks, the train lifts what lies beside them
        snow_wake::strength(&snow_wake::Conditions {
            speed: f64::from(speed),
            snow: snow_wake::lifted(0.0, f64::from(air.snow.depth)),
            loose: air.snow.fresh,
            wetness: air.snow.wetness,
        })
    };
    let bare = (1.0 - air.snow.depth / THIN).clamp(0.0, 1.0);
    Passing {
        snow: snow * open,
        leaves: air.leaves * open * bare,
        dust: air.dirt * (1.0 - air.water) * bare,
        water: air.water * open * bare,
        ..Passing::new(u64::from(vehicle.id.0), pose.position, front, speed, size)
    }
}
