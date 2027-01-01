// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp and world/animals.cpp in what the animals are told of
//! The animals as they are drawn: deer and boars of the world, and the birds and insects each computer has of its own.

use std::collections::HashMap;

use rsz_core::Frame;
use rsz_core::glam::DVec3;
use rsz_render::animals::Animals;
use rsz_render::frame::Instance as Drawn;
use rsz_render::{ModelId, Quality, Renderer};
use rsz_wildlife::insects::names::{Growth, of_model};
use rsz_wildlife::insects::{Cover, Lamp, Soil, Tuft};
use rsz_wildlife::{
    Ambient, Budget, Clip, Falling, Instance, Kind, Level, Nearby, Points, Season, Sky, Train, Wire,
};

use super::Round;
use crate::content::footing::Floor;
use crate::content::models::{material_folder, model_file};
use crate::stage::{Source, ids};
use crate::world::scene::WeatherScene;

/// What stands and hangs around is looked for so often, seconds.
const LOOK: f32 = 1.0;
/// Grass and lamps are looked for this near, wires this far along the line, metres.
const TUFTS: f64 = 90.0;
const LAMPS: f64 = 120.0;
const WIRES: f64 = 250.0;
/// Lamps are on below this brightness.
const DARK: f32 = 0.325;

/// The first number of their instances. No vehicle, model or person has one of these.
const NUMBERS: u64 = ids::PERSON | ids::SWITCH;

/// The animals from picture to picture.
pub struct Beasts {
    ambient: Ambient,
    figures: Animals,
    /// The models of the installation were looked for.
    looked: bool,
    all: Vec<Instance>,
    tufts: Vec<Tuft>,
    lamps: Vec<Lamp>,
    wires: Vec<Wire>,
    look_in: f32,
}

impl Beasts {
    /// None yet, and as many of the small ones as a quality allows.
    pub fn new(seed: u64, quality: Quality) -> Self {
        Self {
            ambient: Ambient::new(seed, &budget(quality)),
            figures: Animals::new(NUMBERS),
            looked: false,
            all: Vec::new(),
            tufts: Vec::new(),
            lamps: Vec::new(),
            wires: Vec::new(),
            look_in: 0.0,
        }
    }

    /// How many there were in the last picture, the insects among them.
    pub fn count(&self) -> usize {
        self.all.len()
    }

    /// Another level of quality.
    pub fn set_quality(&mut self, quality: Quality) {
        self.ambient = Ambient::new(1, &budget(quality));
    }

    /// Goes on to a scene and adds what is seen of the animals.
    pub(super) fn update(
        &mut self,
        renderer: &mut Renderer,
        sources: &mut HashMap<ModelId, Source>,
        round: &Round<'_>,
        instances: &mut Vec<Drawn>,
    ) {
        self.look_in -= round.dt;
        if self.look_in <= 0.0 {
            self.look_in = LOOK;
            self.look_around(round);
        }
        let sky = sky_of(&round.scene.weather);
        let mut all = std::mem::take(&mut self.all);
        all.clear();
        all.extend_from_slice(&round.scene.animals);
        if round.dt > 0.0 {
            self.live(round, &sky);
        }
        self.ambient.show(&mut all);
        let seen = |animal: &Instance| {
            let far = match animal.kind {
                Kind::Deer | Kind::Boar => 1500.0,
                _ => 700.0,
            };
            animal.position.distance(round.eye) < far
        };
        all.retain(seen);
        self.find_models(renderer, sources, round);
        let first = instances.len();
        self.figures
            .show(&mut renderer.resources, round.time, &all, instances);
        // the shadow of a fly is nothing but work. Those whose figures aren't ready yet are left out, so they are told by their numbers
        for drawn in &mut instances[first..] {
            let animal = all.get((drawn.id - NUMBERS) as usize);
            drawn.shadows = animal
                .is_none_or(|animal| !matches!(animal.kind, Kind::Butterfly(_) | Kind::Moth(_) | Kind::Fly));
        }
        self.all = all;
    }

    /// Takes the models of the installation for the movements it has them for.
    fn find_models(
        &mut self,
        renderer: &mut Renderer,
        sources: &mut HashMap<ModelId, Source>,
        round: &Round<'_>,
    ) {
        if std::mem::replace(&mut self.looked, true) {
            return;
        }
        for clip in Clip::ALL {
            let name = clip.baked().model;
            // a sparrow and a raven have two movements in one model, which only the turn tells apart, as it does for all
            let Some(path) = model_file(&round.content.files, name) else {
                continue;
            };
            let model = renderer.resources.model(&path);
            let source = || Source::Scenery(path.as_str().into(), material_folder(name).into());
            sources.entry(model).or_insert_with(source);
            self.figures.use_model(clip, model);
        }
    }

    fn look_around(&mut self, round: &Round<'_>) {
        let places = &round.content.places.models;
        let near = |reach: f64| {
            let numbers = round.objects.near(round.eye, reach);
            numbers.filter_map(|number| Some((number, places.get(number)?)))
        };
        self.tufts.clear();
        for (_, place) in near(TUFTS) {
            if let Some(growth) = place.path.as_deref().and_then(of_model) {
                self.tufts.push(Tuft {
                    position: place.transform.w_axis.truncate(),
                    reeds: growth == Growth::Water,
                });
            }
        }
        self.lamps.clear();
        if round.luminance < DARK {
            for (_, place) in near(LAMPS) {
                let model = place.path.as_deref().and_then(|path| round.objects.model(path));
                let Some(known) = model.and_then(|model| round.known.get(&model)) else {
                    continue;
                };
                for (at, way, light) in &known.lamps {
                    // off for good or red for the trains; those which go by the dark are on now
                    let state = light.and_then(|light| place.lights.get(light)).copied();
                    if state.is_some_and(|state| state.abs() < 1.0) {
                        continue;
                    }
                    self.lamps.push(Lamp {
                        position: place.transform.transform_point3(at.as_dvec3()),
                        direction: place
                            .transform
                            .transform_vector3(way.as_dvec3())
                            .normalize_or(DVec3::NEG_Y),
                    });
                }
            }
        }
        self.wires.clear();
        for wire in round.content.wires.iter().filter(|wire| wire.visible) {
            let [start, end] = wire.contact;
            if start.distance(round.eye).min(end.distance(round.eye)) < WIRES {
                self.wires.push(Wire { start, end });
            }
        }
    }

    fn live(&mut self, round: &Round<'_>, sky: &Sky) {
        let riding = match round.scene.player.map(|player| player.frame) {
            Some(Frame::Vehicle(id)) => round.scene.vehicle(id),
            _ => None,
        };
        let mut ahead = Vec::new();
        let train = riding.map(|vehicle| {
            let pose = vehicle.motion.pose;
            let front = pose.rotation * DVec3::Z;
            let along = vehicle.motion.velocity.dot(front);
            let way = if along < 0.0 { -front } else { front };
            ahead.extend((0..=20).map(|step| pose.position + way * (f64::from(step) * 50.0)));
            (vehicle, pose.position, way, along.abs())
        });
        let points = Points {
            points: &ahead,
            step: 50.0,
            plain: 1000.0,
        };
        let train = train.map(|(vehicle, position, way, speed)| Train {
            horn: vehicle.works.horn,
            ..Train::new(vehicle.id.0, position, way, speed, &points)
        });
        let soil = |x: f64, z: f64| {
            let place = DVec3::new(x, round.eye.y + 3.0, z);
            let cover = match (round.floor)(place) {
                Some(Floor::Grass) => Cover::Grass(1.0),
                Some(_) => Cover::Bare,
                None => return None,
            };
            Some(Soil {
                height: (round.height)(place)?,
                normal: DVec3::Y,
                cover,
            })
        };
        let nearby = Nearby {
            camera: round.eye,
            sky,
            train: train.as_ref(),
            wires: &self.wires,
            lamps: &self.lamps,
            tufts: &self.tufts,
            soil: &soil,
        };
        self.ambient.update(f64::from(round.dt), &nearby);
    }
}

fn budget(quality: Quality) -> Budget {
    Budget::of(match quality {
        Quality::Low => Level::Low,
        Quality::Medium => Level::Medium,
        Quality::High => Level::High,
        Quality::Ultra => Level::Ultra,
    })
}

/// The weather as far as an animal cares.
pub fn sky_of(weather: &WeatherScene) -> Sky {
    Sky {
        season: match weather.season {
            rsz_weather::Season::Winter => Season::Winter,
            rsz_weather::Season::Spring => Season::Spring,
            rsz_weather::Season::Summer => Season::Summer,
            rsz_weather::Season::Autumn => Season::Autumn,
        },
        falling: if weather.snow > 0.0 {
            Falling::Snow
        } else if weather.rain > 0.0 {
            Falling::Rain
        } else {
            Falling::Nothing
        },
        sun: weather.air.sun.into(),
        light: weather.air.light.into(),
        overcast: weather.overcast.into(),
        temperature: weather.temperature.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_animals_are_told_of_the_weather() {
        let mut weather = WeatherScene::default();
        (weather.air.sun, weather.air.light) = (30.0, 1.0);
        assert!(sky_of(&weather).birds_fly());
        (weather.rain, weather.overcast) = (0.9, 1.9);
        assert_eq!(sky_of(&weather).falling, Falling::Rain);
        assert!(!sky_of(&weather).birds_fly(), "not in a heavy rain");
    }
}
