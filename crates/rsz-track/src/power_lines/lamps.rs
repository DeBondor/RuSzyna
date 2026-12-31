// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_model.cpp (takeLuminaire), world/powerline_pole.cpp (lampOf,
// moduleThere, fitModel)
//! The lamps of poles which are drawn with a model of the game.
//!
//! The original writes a new model of the pole which takes that of the lamp in. Here the lamps are instances of their own models, and the
//! pole keeps the arm.

use std::collections::HashMap;

use rsz_core::glam::{DMat4, DVec3};
use rsz_core::math;
use rsz_model::{Kind, LoadOptions, Model, Passes, SubmodelId, t3d};
use rsz_text::{Diagnostics, Files, Location, Reader, Severity};

use super::catalog::{LampLook, PowerCatalog};
use super::fit::{LampFit, TO_TEXT};
use crate::catenary::powerline::{Arm, Lamp, LampSpec, PoleSpec, PowerLines, colour_of};
use crate::catenary::solid::{Material, Shape};

/// A model of the scenery has so many lights; the lamps after them are boxes.
const MOST_LIGHTS: usize = 8;
/// The light is so far under the lamp, metres.
const UNDER: f64 = 0.01;
/// A part moved by less than that isn't moved, metres.
const MOVED: f32 = 1e-6;

/// A model of a lamp.
#[derive(Clone, Debug, PartialEq)]
pub struct LampModel {
    /// What the catalogue says of it.
    pub look: LampLook,
    /// The model, its `y` up.
    pub model: Model,
    /// Shown with the light on. They are hidden in the model.
    pub lit: Vec<SubmodelId>,
    /// Shown with the light off.
    pub dark: Vec<SubmodelId>,
    /// Where its light is, in the axes of the end of the arm. None: under the middle of the body.
    lamp: Option<DVec3>,
}

impl LampModel {
    /// The folder a texture is looked for in which the model names without one, after `textures/` itself.
    pub fn texture_folder(&self) -> String {
        let folder = self
            .look
            .model
            .rfind('/')
            .map_or("", |end| &self.look.model[..=end]);
        format!("textures/{folder}")
    }

    /// From the axes of the model to those of the end of the arm.
    fn hung(&self) -> DMat4 {
        let fit = self.look.fit.as_ref().map_or(DMat4::IDENTITY, LampFit::transform);
        fit * TO_TEXT
    }
}

/// A lamp of a pole in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampInstance {
    /// The pole, by its number in [`PowerLines::poles`]; its `lights` say whether the lamp is lit.
    pub pole: usize,
    /// The number of the lamp on it, which is that of its light in the shape of the pole too.
    pub lamp: usize,
    /// The model, by its number in [`LampModels::models`].
    pub model: usize,
    /// From the model to the world.
    pub at: DMat4,
}

/// The lamps with a model of the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LampModels {
    /// The models, each once.
    pub models: Vec<LampModel>,
    /// Of each shape of a pole ([`PowerLines::models`]): the lamp, its model, and where that is against the foot of the pole.
    places: Vec<Vec<(usize, usize, DMat4)>>,
}

/// The end of an arm: along the lamp, across it, and up.
struct Mount {
    end: DVec3,
    along: DVec3,
    up: DVec3,
}

impl Mount {
    /// Out of the light the pole was made with, which is under the middle of the box.
    fn of(arm: &Arm, lamp: &Lamp, spec: &LampSpec, light: DVec3, up: DVec3) -> Self {
        let heading = spec.heading.rem_euclid(360.0).round() + spec.turn.round();
        let heading = heading.to_radians();
        let pitch = (arm.tilt + spec.tilt.map_or(lamp.tilt[0], f64::round)).to_radians();
        let level = DVec3::new(math::sin(heading), 0.0, math::cos(heading));
        let along = level * math::cos(pitch) + DVec3::Y * math::sin(pitch);
        let [length, _, height] = lamp.size;
        Self {
            end: light - along * (0.5 * length) + up * (height + UNDER),
            along,
            up,
        }
    }

    fn matrix(&self) -> DMat4 {
        let across = self.up.cross(self.along);
        DMat4::from_cols(
            self.along.extend(0.0),
            across.extend(0.0),
            self.up.extend(0.0),
            self.end.extend(1.0),
        )
    }
}

impl LampModels {
    /// Loads the models the lamps of the poles are drawn with, takes the boxes which stood for them out of the shapes of the poles, and
    /// puts their lights where the models have them. A lamp whose model isn't there or can't be hung stays a box, which is told.
    pub fn hang(
        lines: &mut PowerLines,
        catalog: &PowerCatalog,
        files: &dyn Files,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut hung = Self {
            places: vec![Vec::new(); lines.models.len()],
            ..Self::default()
        };
        let mut known: HashMap<String, Option<usize>> = HashMap::new();
        for shape in 0..lines.models.len() {
            let Some(pole) = lines.shapes.iter().position(|of| *of == Some(shape)) else {
                continue;
            };
            let pole = &lines.poles[pole].what;
            let mut taken = Vec::new();
            for (index, spec) in pole.lamps.iter().enumerate().take(MOST_LIGHTS - 1) {
                let Some(look) = catalog.look(&spec.lamp) else {
                    continue;
                };
                let model = *known.entry(spec.lamp.clone()).or_insert_with(|| {
                    let loaded = load(look, files, diagnostics);
                    let loaded = loaded.map_err(|why| {
                        let code = &spec.lamp;
                        let text = format!("the luminaire \"{code}\" is drawn as a box: {why}");
                        let at = Location::new(format!("models/{}", look.model), 0);
                        diagnostics.report(Severity::Warning, at, text);
                    });
                    hung.models.push(loaded.ok()?);
                    Some(hung.models.len() - 1)
                });
                let parts = catalog
                    .catalog
                    .arm(&spec.arm)
                    .zip(catalog.catalog.lamp(&spec.lamp));
                let (Some(model), Some((arm, lamp))) = (model, parts) else {
                    continue;
                };
                taken.push((index, model, arm, lamp));
            }
            let codes: Vec<Option<Material>> = pole.lamps.iter().map(|spec| glass(catalog, spec)).collect();
            for built in &mut lines.models[shape] {
                let mut places = Vec::new();
                for (index, model, arm, lamp) in &taken {
                    let Some(light) = built.lights.get_mut(*index) else {
                        continue;
                    };
                    let mount = Mount::of(arm, lamp, &pole.lamps[*index], light.at, -light.direction);
                    let of_model = &hung.models[*model];
                    let [length, _, height] = lamp.size;
                    let under = DVec3::new(0.65 * length, 0.0, -(0.5 * height + UNDER));
                    light.at = mount.matrix().transform_point3(of_model.lamp.unwrap_or(under));
                    places.push((*index, *model, mount.matrix() * of_model.hung()));
                }
                let gone: Vec<usize> = taken.iter().map(|(index, ..)| *index).collect();
                take_boxes(&mut built.shapes, &codes, &gone);
                hung.places[shape] = places;
            }
        }
        hung
    }

    /// Those of a pole against its foot, not turned: the lamp, its model and the transform from the model.
    pub fn of_shape(&self, shape: usize) -> &[(usize, usize, DMat4)] {
        self.places.get(shape).map_or(&[], Vec::as_slice)
    }

    /// All lamps which are models, in the world.
    pub fn instances<'l>(&'l self, lines: &'l PowerLines) -> impl Iterator<Item = LampInstance> + 'l {
        let poles = lines.poles.iter().zip(&lines.shapes).enumerate();
        poles.flat_map(move |(pole, (of, shape))| {
            let foot = foot(&of.what);
            let places = shape.map_or(&[][..], |shape| self.of_shape(shape));
            places.iter().map(move |(lamp, model, at)| LampInstance {
                pole,
                lamp: *lamp,
                model: *model,
                at: foot * *at,
            })
        })
    }
}

fn foot(pole: &PoleSpec) -> DMat4 {
    DMat4::from_rotation_translation(pole.turn(), pole.at)
}

/// What the glass of the box of a lamp is made of.
fn glass(catalog: &PowerCatalog, spec: &LampSpec) -> Option<Material> {
    let lamp = catalog.catalog.lamp(&spec.lamp)?;
    let colour = lamp
        .colour
        .map_or_else(|| colour_of(lamp.temperature), |colour| colour.map(f64::from));
    Some(Material::LampGlass(colour.map(|part| part.round() as u8)))
}

/// Takes the boxes of some lamps out of a pole. Nothing but lamps is of painted steel and of glass there, and each lamp has as much of it as
/// the others, in their order.
fn take_boxes(shapes: &mut Vec<Shape>, glasses: &[Option<Material>], gone: &[usize]) {
    for shape in shapes.iter_mut() {
        let of: Vec<usize> = match shape.material {
            Material::PaintedSteel => (0..glasses.len()).collect(),
            Material::LampGlass(_) => (0..glasses.len())
                .filter(|lamp| glasses[*lamp].as_ref() == Some(&shape.material))
                .collect(),
            _ => continue,
        };
        let count = of.len();
        let each = [shape.vertices.len(), shape.indices.len()];
        if count == 0 || each.iter().any(|all| !all.is_multiple_of(count)) {
            continue;
        }
        let [corners, indices] = each.map(|all| all / count);
        let old = std::mem::take(&mut shape.vertices);
        let old_indices = std::mem::take(&mut shape.indices);
        for (place, _) in of.iter().enumerate().filter(|(_, lamp)| !gone.contains(lamp)) {
            let first = (place * corners) as u32;
            let new = shape.vertices.len() as u32;
            shape
                .vertices
                .extend_from_slice(&old[place * corners..(place + 1) * corners]);
            let own = &old_indices[place * indices..(place + 1) * indices];
            shape
                .indices
                .extend(own.iter().map(|corner| corner.saturating_sub(first) + new));
        }
    }
    shapes.retain(|shape| !shape.indices.is_empty());
}

fn load(look: &LampLook, files: &dyn Files, diagnostics: &Diagnostics) -> Result<LampModel, String> {
    let options = LoadOptions::scenery();
    let text = format!("models/{}.t3d", look.model);
    let model = if files.open(&text).is_err() {
        // a binary one, which takes no parameters
        let path = format!("models/{}", look.model);
        Model::load(files, &path, &options, diagnostics).map_err(|error| error.to_string())?
    } else if look.fit.is_some() {
        t3d::read(files, &text, &options, diagnostics).map_err(|error| error.to_string())?
    } else {
        // a module is given where it hangs, a number for its names, and a texture
        let words = [&*text, &*look.skin];
        if words
            .iter()
            .any(|word| word.contains([' ', '\t', ';', '"', '\n']))
        {
            return Err("its model and its skin have to be single words".to_owned());
        }
        let module = format!("{MOUNT}include {text} mount 1 01 {} end\n", look.skin);
        t3d::read_from(
            Reader::from_text(files, "", &text, &module, diagnostics),
            &options,
        )
    };
    let mut found = LampModel {
        look: look.clone(),
        lit: Vec::new(),
        dark: Vec::new(),
        lamp: None,
        model,
    };
    match &look.fit {
        Some(fit) => {
            let measure = fit.measure(&found.model).ok_or("its model has no points")?;
            found.lamp = Some(measure.lamp);
            for (name, parts) in [(&fit.lit, &mut found.lit), (&fit.unlit, &mut found.dark)] {
                if !name.is_empty() {
                    let part = found.model.find(name);
                    parts.push(part.ok_or_else(|| format!("its model has no part \"{name}\""))?);
                }
            }
            // the lamp of the catalogue gives the light
            let own: Vec<SubmodelId> = (found.model.iter())
                .filter(|(_, submodel)| {
                    matches!(submodel.kind, Kind::Light(_)) && submodel.children().is_empty()
                })
                .map(|(id, _)| id)
                .collect();
            for id in own {
                (found.model[id].passes, found.model[id].visible) = (Passes::None, false);
            }
        }
        None => {
            if found
                .model
                .iter()
                .all(|(_, submodel)| submodel.geometry().is_none())
            {
                return Err("there is no shape in its model".to_owned());
            }
            let starts = |id: &SubmodelId, start: &str| {
                let name = found.model[*id].name.to_lowercase();
                name.starts_with(start)
            };
            let all: Vec<SubmodelId> = found.model.iter().map(|(id, _)| id).collect();
            found.lit = all.iter().copied().filter(|id| starts(id, "light_on")).collect();
            found.dark = all.iter().copied().filter(|id| starts(id, "light_off")).collect();
            found.lamp = glare(&found.model, &found.lit);
        }
    }
    for id in &found.lit {
        found.model[*id].visible = false;
    }
    Ok(found)
}

/// What a module hangs on.
const MOUNT: &str = "Parent: none\nType: Mesh\nName: mount\nAnim: false\nAmbient: 255 255 255\nDiffuse: 255 255 255\nSpecular: 0 0 0\n\
    SelfIllum: false\nWire: false\nWireSize: 1\nOpacity: 100\nMap: none\nMaxDistance: -1\nMinDistance: 0\n\
    Transform:\n 1 0 0 0\n 0 1 0 0\n 0 0 1 0\n 0 0 0 1\nNumVerts: 0\n\n";

/// Where the lamp of a module is: the middle of the places of the parts right under its lit ones, where some are moved.
fn glare(model: &Model, lit: &[SubmodelId]) -> Option<DVec3> {
    let places = model.rest_transforms();
    let place = |id: SubmodelId| TO_TEXT.transform_point3(places[id.index()].w_axis.truncate().as_dvec3());
    let parts = lit
        .iter()
        .flat_map(|id| model[*id].children().iter().map(move |child| (*id, *child)));
    let moved: Vec<DVec3> = parts
        .map(|(parent, child)| place(child) - place(parent))
        .filter(|at| at.length() >= f64::from(MOVED))
        .collect();
    (!moved.is_empty()).then(|| moved.iter().sum::<DVec3>() / moved.len() as f64)
}
