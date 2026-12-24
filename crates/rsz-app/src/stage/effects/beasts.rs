// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp and world/animals.cpp in what the animals are told of
//! The animals as they are drawn: deer and boars of the world, and the birds and insects each computer has of its own.

use std::collections::HashMap;

use rsz_core::Frame;
use rsz_core::glam::{DVec3, Vec2, Vec3, Vec4};
use rsz_render::frame::Instance as Drawn;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::{MaterialId, ModelId, PreparedModel, Quality, Renderer};
use rsz_wildlife::figure::{Mesh, shape};
use rsz_wildlife::insects::names::{Growth, of_model};
use rsz_wildlife::insects::{Cover, Lamp, Soil, Tuft};
use rsz_wildlife::{
    Ambient, Budget, Falling, Instance, Kind, Level, Nearby, Points, Season, Sky, Stance, Train, Wire,
};

use super::Round;
use crate::content::footing::Floor;
use crate::stage::{Source, ids};
use crate::world::scene::WeatherScene;

/// Shapes a second of a beast and of a bird.
const BEAST_RATE: f32 = 20.0;
const BIRD_RATE: f32 = 40.0;
/// The positions of the wings of an insect, over the way from the lowest to the highest, radians.
const WINGS: [f32; 3] = [8.0, -0.44, 1.4];
/// Colours of a channel in the picture of all colours, and the side of that picture.
const SHADES: u32 = 16;
const SIDE: u32 = 64;
/// What stands and hangs around is looked for so often, seconds.
const LOOK: f32 = 1.0;
/// Grass and lamps are looked for this near, wires this far along the line, metres.
const TUFTS: f64 = 90.0;
const LAMPS: f64 = 120.0;
const WIRES: f64 = 250.0;
/// Lamps are on below this brightness.
const DARK: f32 = 0.325;

/// A shape of an animal: what it is, the clip and its variant, and the moment.
pub type Pose = (Kind, u8, u8, u16);

/// The animals from picture to picture.
pub struct Beasts {
    ambient: Ambient,
    shapes: HashMap<Pose, ModelId>,
    colours: Option<MaterialId>,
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
            shapes: HashMap::new(),
            colours: None,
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
        for (number, animal) in (0_u64..).zip(&all) {
            let big = matches!(animal.kind, Kind::Deer | Kind::Boar);
            let away = animal.position.distance(round.eye);
            if !animal.position.is_finite() || away > if big { 1500.0 } else { 700.0 } {
                continue;
            }
            let pose = pose_of(animal.kind, animal.stance);
            let model = self.model(renderer, sources, pose);
            instances.push(Drawn {
                shadows: !matches!(animal.kind, Kind::Butterfly(_) | Kind::Moth(_) | Kind::Fly),
                ..Drawn::new(
                    ids::PERSON | ids::SWITCH | number,
                    model,
                    animal.matrix(DVec3::ZERO),
                )
            });
        }
        self.all = all;
    }

    fn model(
        &mut self,
        renderer: &mut Renderer,
        sources: &mut HashMap<ModelId, Source>,
        pose: Pose,
    ) -> ModelId {
        if let Some(known) = self.shapes.get(&pose) {
            return *known;
        }
        let resources = &mut renderer.resources;
        let colours = *self.colours.get_or_insert_with(|| {
            let canvas = resources.canvas(SIDE, SIDE);
            resources.paint(canvas, &all_colours());
            resources.material(MaterialDesc {
                features: Features::MATTE | Features::TWO_SIDED,
                colour: Some(Vec4::ONE),
                opacity: Some(0.5),
                ..MaterialDesc::of_texture(canvas).with(Role::Diffuse, canvas)
            })
        });
        let id = resources.model(&format!("animal/{pose:?}"));
        sources.insert(id, Source::Beast(pose, colours));
        // at once, or a running animal would be missing for a moment at each new shape
        resources.supply_model(id, model_of(pose, colours));
        self.shapes.insert(pose, id);
        id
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
        for wire in &round.content.wires {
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

/// The shape nearest to a stance.
fn pose_of(kind: Kind, stance: Stance) -> Pose {
    match stance {
        Stance::Wings(angle) => {
            let [count, low, high] = WINGS;
            let share = ((angle - low) / (high - low)).clamp(0.0, 1.0);
            (kind, u8::MAX, 0, (share * (count - 1.0)).round() as u16)
        }
        Stance::Clip {
            clip,
            variant,
            seconds,
        } => {
            let length = clip.length() as f32;
            let seconds = if clip.repeats() {
                seconds.rem_euclid(length)
            } else {
                seconds.clamp(0.0, length)
            };
            let number = rsz_wildlife::Clip::ALL.iter().position(|other| *other == clip);
            (
                kind,
                number.unwrap_or(0) as u8,
                variant,
                (seconds * rate(kind)).round() as u16,
            )
        }
    }
}

fn rate(kind: Kind) -> f32 {
    match kind {
        Kind::Sparrow | Kind::Raven => BIRD_RATE,
        _ => BEAST_RATE,
    }
}

fn stance_of((kind, clip, variant, moment): Pose) -> Stance {
    match rsz_wildlife::Clip::ALL.get(usize::from(clip)) {
        Some(clip) => Stance::Clip {
            clip: *clip,
            variant,
            seconds: f32::from(moment) / rate(kind),
        },
        None => {
            let [count, low, high] = WINGS;
            Stance::Wings(low + (high - low) * f32::from(moment) / (count - 1.0))
        }
    }
}

/// The model of a shape. Each triangle has one colour, found in the picture of all colours.
pub fn model_of(pose: Pose, colours: MaterialId) -> PreparedModel {
    let mut mesh = Mesh::default();
    shape(pose.0, stance_of(pose), &mut mesh);
    let mut vertices = Vec::with_capacity(mesh.indices.len());
    for corners in mesh.indices.as_chunks::<3>().0 {
        let corners = corners.map(|corner| {
            mesh.vertices
                .get(usize::from(corner))
                .copied()
                .unwrap_or_default()
        });
        let mean = corners
            .iter()
            .map(|corner| Vec3::from(corner.color))
            .sum::<Vec3>()
            / 3.0;
        let uv = place_of(mean);
        vertices.extend(corners.map(|corner| MeshVertex {
            position: corner.position.into(),
            normal: corner.normal.into(),
            uv,
        }));
    }
    let indices: Vec<u32> = (0..vertices.len() as u32).collect();
    let mut model = PreparedModel::default();
    model.add_mesh(&vertices, &indices, colours);
    model
}

/// Where a linear colour is in the picture of all colours.
fn place_of(colour: Vec3) -> Vec2 {
    let shade = |value: f32| (value.clamp(0.0, 1.0).powf(1.0 / 2.2) * (SHADES - 1) as f32).round() as u32;
    let number = shade(colour.x) + SHADES * (shade(colour.y) + SHADES * shade(colour.z));
    let (column, row) = (number % SIDE, number / SIDE);
    Vec2::new(column as f32 + 0.5, row as f32 + 0.5) / SIDE as f32
}

/// The picture with [`SHADES`] of each of red, green and blue, the top row first; `v` counts from the bottom.
fn all_colours() -> Vec<u8> {
    let mut texels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for row in (0..SIDE).rev() {
        for column in 0..SIDE {
            let number = row * SIDE + column;
            let shade = |step: u32| (number / step % SHADES * 255 / (SHADES - 1)) as u8;
            texels.extend([shade(1), shade(SHADES), shade(SHADES * SHADES), 255]);
        }
    }
    texels
}

#[cfg(test)]
mod tests {
    use rsz_wildlife::Clip;

    use super::*;

    #[test]
    fn a_colour_is_found_again() {
        let texels = all_colours();
        for colour in [Vec3::ZERO, Vec3::ONE, Vec3::new(0.3, 0.1, 0.02)] {
            let place = place_of(colour) * SIDE as f32;
            let (column, row) = (place.x as usize, SIDE as usize - 1 - place.y as usize);
            let at = (row * SIDE as usize + column) * 4;
            let found = Vec3::from_slice(&[0, 1, 2].map(|part| f32::from(texels[at + part]) / 255.0));
            let wanted = colour.powf(1.0 / 2.2);
            assert!(found.distance(wanted) < 0.06, "{colour}: {found} {wanted}");
        }
    }

    #[test]
    fn a_stance_has_the_shape_nearest_to_it() {
        let stance = Stance::Clip {
            clip: Clip::DeerFlight,
            variant: 3,
            seconds: 1.234,
        };
        let pose = pose_of(Kind::Deer, stance);
        let Stance::Clip {
            clip,
            variant,
            seconds,
        } = stance_of(pose)
        else {
            panic!("it is a clip")
        };
        assert_eq!((clip, variant), (Clip::DeerFlight, 3));
        assert!((seconds - 1.234).abs() < 0.03);
        let Stance::Wings(angle) = stance_of(pose_of(Kind::Fly, Stance::Wings(0.5))) else {
            panic!("it has wings")
        };
        assert!((angle - 0.5).abs() < 0.15);
    }
}
