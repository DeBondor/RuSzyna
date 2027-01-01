// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_pole.cpp (setLights), world/powerline_model.cpp (takeLuminaire)
//! The lamps on the poles of power lines: their lights, and the models of the game they are drawn with where the catalogue names one. Such a
//! model is on the card once lit and once dark, and stands where its pole has it; the other one takes its place when the lamp goes on.

use std::collections::HashSet;
use std::sync::Arc;

use rsz_core::glam::DMat4;
use rsz_model::eu07m::Rigged;
use rsz_model::rig::Rig;
use rsz_model::{Model, Surface};
use rsz_render::SectionId;
use rsz_render::frame::Lamp;
use rsz_track::power_lines::LampModel;

use crate::content::materials::Materials;
use crate::content::models::{LIGHTS, LoadedModel, ModelInfo};
use crate::stage::ids;
use crate::stage::lights::{Around, Lights};
use crate::world::scene::ModelChange;

/// Names the materials of the skin of a lamp. No file is called that.
const OF_SKIN: &str = "|skin of the lamp ";

/// A lamp drawn with a model of the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// The number of its model.
    pub model: usize,
    /// From the model to the world.
    pub at: DMat4,
    /// Which light of the pole it is lit with.
    pub light: usize,
}

/// The lamps of a pole.
#[derive(Clone, Debug, PartialEq)]
pub struct OnPole {
    /// The number of the pole.
    pub pole: usize,
    /// Their lights as bright as they get, each with its number.
    pub lights: Vec<(usize, Lamp)>,
    /// Those with a model.
    pub bodies: Vec<Body>,
}

impl OnPole {
    /// The number of the light of a lamp: those drawn with a model have one each, all boxes together have the first.
    pub fn light_of(lamp: usize, has_model: bool) -> usize {
        if has_model { lamp + 1 } else { 0 }
    }

    /// How many lights it has, used or not.
    fn count(&self) -> usize {
        self.lights
            .iter()
            .map(|(number, _)| number + 1)
            .max()
            .unwrap_or(0)
    }
}

/// The states of the lights of a pole, as the entry or an event gives them, and how far they are lit.
#[derive(Clone, Debug, Default)]
struct Light {
    first: f32,
    /// What an event made of them, and since when they flash.
    changed: Option<Arc<[f32]>>,
    flash_since: Option<Arc<[Option<f64>]>>,
    lights: Lights,
}

impl Light {
    /// Those which are on, one bit for each.
    fn lit(&self, count: usize) -> u32 {
        (0..count.min(LIGHTS)).fold(0, |lit, number| {
            lit | u32::from(self.lights.level(number) > 0.0) << number
        })
    }
}

/// The lights of all poles.
#[derive(Default)]
pub struct PoleLights(Vec<Light>);

impl PoleLights {
    /// With the states the poles have in the scenery.
    pub fn new(states: impl Iterator<Item = f64>) -> Self {
        let light = |state: f64| Light {
            first: state as f32,
            ..Light::default()
        };
        Self(states.map(light).collect())
    }

    /// Gives those of a pole the states an event made, or without one those of its entry.
    pub fn change(&mut self, pole: usize, change: Option<&ModelChange>) {
        if let Some(light) = self.0.get_mut(pole) {
            light.changed = change.and_then(|change| change.lights.clone());
            light.flash_since = change.and_then(|change| change.flash_since.clone());
        }
    }

    /// How bright one of a pole is, 0 to 1.
    fn level(&self, pole: usize, number: usize) -> f32 {
        self.0.get(pole).map_or(0.0, |light| light.lights.level(number))
    }

    /// Lets time pass for so many of a pole. Whether any went on or off.
    fn step(&mut self, pole: usize, count: usize, around: Around, dt: f32) -> bool {
        let Some(light) = self.0.get_mut(pole) else {
            return false;
        };
        let before = light.lit(count);
        let first = [light.first; LIGHTS];
        let states = light.changed.as_deref().unwrap_or(&first);
        if let Some(since) = light.flash_since.as_deref() {
            light.lights.switched(since);
        }
        light.lights.step(states, count, true, around, dt);
        before != light.lit(count)
    }
}

/// The lamps of a square which is on the card.
#[derive(Default)]
pub struct SquareLamps {
    on: Vec<OnPole>,
    section: Option<SectionId>,
    /// The bodies have to be put onto the card again.
    stale: bool,
}

impl SquareLamps {
    /// Of a square which was made. The bodies which are on the card stay until [`put`](Self::put).
    pub fn replace(&mut self, on: Vec<OnPole>) {
        self.stale = self.section.is_some() || on.iter().any(|pole| !pole.bodies.is_empty());
        self.on = on;
    }

    /// Takes them away. What is left is the section of the bodies.
    pub fn take(&mut self) -> Option<SectionId> {
        std::mem::take(self).section
    }

    /// Lets time pass. Whether the bodies have to be put onto the card again.
    pub fn step(&mut self, lights: &mut PoleLights, around: Around, dt: f32) -> bool {
        for pole in &self.on {
            self.stale |= lights.step(pole.pole, pole.count(), around, dt) && !pole.bodies.is_empty();
        }
        self.stale
    }

    /// The lights which are on.
    pub fn lights<'s>(&'s self, lights: &'s PoleLights) -> impl Iterator<Item = Lamp> + 's {
        self.on.iter().flat_map(|pole| {
            pole.lights.iter().filter_map(|(number, lamp)| {
                let level = lights.level(pole.pole, *number);
                (level > 0.0).then(|| Lamp {
                    colour: lamp.colour * level,
                    ..*lamp
                })
            })
        })
    }

    /// The bodies as they are now, each with the number of its instance and whether it is lit.
    pub fn bodies(&self, lights: &PoleLights, mut take: impl FnMut(u64, &Body, bool)) {
        for pole in &self.on {
            for (number, body) in pole.bodies.iter().enumerate() {
                let is_lit = lights.level(pole.pole, body.light) > 0.0;
                let id = ids::LAMP | (pole.pole as u64) << 8 | number as u64 & 255;
                take(id, body, is_lit);
            }
        }
    }

    /// The bodies are on the card. Returns where they were before.
    pub fn put(&mut self, section: Option<SectionId>) -> Option<SectionId> {
        self.stale = false;
        std::mem::replace(&mut self.section, section)
    }
}

/// The model of a lamp as it is when it is lit, or dark.
fn shown(lamp: &LampModel, is_lit: bool) -> Model {
    let mut model = lamp.model.clone();
    for (parts, visible) in [(&lamp.lit, is_lit), (&lamp.dark, !is_lit)] {
        for id in parts {
            model[*id].visible = visible;
        }
    }
    let skin = &lamp.look.skin;
    let ids: Vec<_> = model.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Surface::Skin(number) = &model[id].surface
            && !skin.is_empty()
        {
            model[id].surface = Surface::Material(format!("{OF_SKIN}{}", number.index()));
        }
    }
    model
}

/// The model with its materials, for the card.
pub fn load(lamp: &LampModel, is_lit: bool, materials: &Materials) -> LoadedModel {
    let model = shown(lamp, is_lit);
    let folder = lamp.texture_folder();
    let mut seen = HashSet::new();
    let names: Vec<String> = model
        .iter()
        .filter_map(|(_, submodel)| match &submodel.surface {
            Surface::Material(name) => Some(name.clone()),
            _ => None,
        })
        .filter(|name| seen.insert(name.clone()))
        .collect();
    let found = names.into_iter().map(|name| {
        let spec = match name.strip_prefix(OF_SKIN).map(str::parse::<usize>) {
            Some(number) => {
                let mut skins = materials.skins(&folder, &lamp.look.skin);
                number.ok().and_then(|number| skins.get_mut(number)?.take())
            }
            None => materials.find(&folder, &name),
        };
        (name, spec)
    });
    let found: Vec<_> = found.collect();
    let has_holes = |spec: &Arc<_>| materials.has_holes(spec);
    let cut_out = found
        .iter()
        .filter(|(_, spec)| spec.as_ref().is_some_and(has_holes))
        .map(|(name, _)| name.clone())
        .collect();
    let rigged = Rigged {
        rig: Rig::new(&model),
        model,
        components: Vec::new(),
        light_vertices: Vec::new(),
    };
    LoadedModel {
        info: Arc::new(ModelInfo::rigged(&rigged)),
        model: rigged.into(),
        materials: found,
        leaves: None,
        cut_out,
        grown: None,
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::{DVec3, Vec3};
    use rsz_render::frame::LampShape;

    use super::*;

    const DAY: Around = Around {
        luminance: 1.0,
        overcast: 0.0,
        hour: 12,
        time: 0.0,
        moment: 0.0,
    };
    const NIGHT: Around = Around {
        luminance: 0.05,
        hour: 23,
        ..DAY
    };

    fn on_pole(pole: usize, bodies: usize) -> OnPole {
        let light = Lamp {
            position: DVec3::ZERO,
            colour: Vec3::ONE,
            radius: 0.1,
            range: 45.0,
            shape: LampShape::Point,
            shadows: false,
            beam: 0.0,
        };
        let body = |model| Body {
            model,
            at: DMat4::IDENTITY,
            light: OnPole::light_of(model, true),
        };
        OnPole {
            pole,
            lights: (0..2)
                .map(|lamp| (OnPole::light_of(lamp, lamp < bodies), light))
                .collect(),
            bodies: (0..bodies).map(body).collect(),
        }
    }

    #[test]
    fn lamps_go_on_at_dusk_and_their_models_with_them() {
        // on at dusk, always on, off
        let mut lights = PoleLights::new([3.0, 1.0, 0.0].into_iter());
        let mut square = SquareLamps::default();
        square.replace(vec![on_pole(0, 1), on_pole(1, 0), on_pole(2, 1)]);
        assert!(square.step(&mut lights, DAY, 0.1), "they aren't on the card yet");
        assert!(square.put(None).is_none());
        assert_eq!(square.lights(&lights).count(), 2);
        assert!(!square.step(&mut lights, DAY, 0.1), "nothing has changed");
        assert!(square.step(&mut lights, NIGHT, 0.1));
        assert_eq!(square.lights(&lights).count(), 4);
        let mut lit = Vec::new();
        square.bodies(&lights, |id, body, is_lit| lit.push((id, body.model, is_lit)));
        assert_eq!(lit.len(), 2);
        assert_eq!([lit[0].2, lit[1].2], [true, false]);
        assert_ne!(lit[0].0, lit[1].0);
        // an event puts out the lamp with a model, whose light is the second one, and leaves the box as it was
        let change = ModelChange {
            lights: Some([3.0, 0.0].into_iter().collect()),
            ..ModelChange::default()
        };
        lights.change(0, Some(&change));
        square.put(None);
        for _ in 0..40 {
            square.step(&mut lights, NIGHT, 0.1);
        }
        assert_eq!(square.lights(&lights).count(), 3);
        lit.clear();
        square.bodies(&lights, |id, body, is_lit| lit.push((id, body.model, is_lit)));
        assert!(!lit[0].2, "its model is dark");
        // a square of boxes alone has nothing to put anywhere
        let mut boxes = SquareLamps::default();
        boxes.replace(vec![on_pole(1, 0)]);
        assert!(!boxes.step(&mut lights, DAY, 0.1));
    }
}
