// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Sweep.cpp (template_reader, sweep_node::items)
//! The models a sweep is made of: one, or those a template (`.inc`) places.

use std::sync::Arc;

use rsz_core::glam::{DMat4, DVec3};
use rsz_model::Model;
use rsz_text::{Diagnostics, Files, Location, Reader, Severity};

use super::definition::SweepDefinition;

/// The most models of a template. The original has no such limit.
const MOST_MODELS: usize = 10_000;

/// Finds a model by its name. It is up to it to tell of one which isn't there.
pub type FindModel<'a> = dyn Fn(&str) -> Option<Arc<Model>> + 'a;

/// A model of what is laid along the curve, placed in the space of that.
#[derive(Clone, Debug)]
pub(super) struct SweepItem {
    pub model: Arc<Model>,
    pub skin: Option<Arc<str>>,
    pub transform: DMat4,
}

/// The models of a sweep. A template is looked for in `scenery/`; one which can't be opened is told of.
pub(super) fn items(
    definition: &SweepDefinition,
    find: &FindModel<'_>,
    files: &dyn Files,
    at: &Location,
    diagnostics: &Diagnostics,
) -> Vec<SweepItem> {
    let name = &definition.model;
    let extension = name.len().checked_sub(4).and_then(|start| name.get(start..));
    if !extension.is_some_and(|end| end.eq_ignore_ascii_case(".inc")) {
        let single = find(name).map(|model| SweepItem {
            model,
            skin: definition.skin.as_deref().map(Arc::from),
            transform: DMat4::IDENTITY,
        });
        return single.into_iter().collect();
    }
    match Reader::open(files, "scenery/", name, diagnostics) {
        Ok(reader) => {
            let reader = reader.with_parameters(definition.parameters.clone());
            Template::new(reader, find).read()
        }
        Err(fault) => {
            let message = format!("can't open the template \"{name}\" of a sweep: {fault}");
            diagnostics.report(Severity::Error, at.clone(), message);
            Vec::new()
        }
    }
}

/// The statements of a template which place its models, with the origins and the turns they are in.
struct Template<'a> {
    reader: Reader<'a>,
    find: &'a FindModel<'a>,
    offsets: Vec<DVec3>,
    rotation: DVec3,
}

impl<'a> Template<'a> {
    fn new(reader: Reader<'a>, find: &'a FindModel<'a>) -> Self {
        Self {
            reader,
            find,
            offsets: Vec::new(),
            rotation: DVec3::ZERO,
        }
    }

    fn word(&mut self) -> Option<String> {
        self.reader.token().map(|token| token.text.to_owned())
    }

    fn number(&mut self, what: &str) -> f64 {
        self.reader.read(what).unwrap_or(0.0)
    }

    fn point(&mut self, what: &str) -> DVec3 {
        let [x, y, z] = [(); 3].map(|()| self.number(what));
        DVec3::new(x, y, z)
    }

    fn offset(&self) -> DVec3 {
        self.offsets.last().copied().unwrap_or_default()
    }

    fn read(mut self) -> Vec<SweepItem> {
        let mut items = Vec::new();
        while items.len() < MOST_MODELS {
            let Some(word) = self.word() else {
                break;
            };
            match word.as_str() {
                "origin" => {
                    let offset = self.offset() + self.point("the origin");
                    self.offsets.push(offset);
                }
                "endorigin" => {
                    self.offsets.pop();
                }
                "rotate" => self.rotation = self.point("the rotation"),
                "node" => items.extend(self.node()),
                _ => {}
            }
        }
        items
    }

    fn node(&mut self) -> Option<SweepItem> {
        self.number("the range of the node");
        let nearest = self.number("the range of the node");
        self.word();
        let kind = self.word()?;
        if kind == "model" {
            return self.model().filter(|_| nearest >= 0.0);
        }
        // whatever else the template has isn't laid along the curve
        let end = format!("end{kind}");
        while let Some(word) = self.word() {
            if word == end || matches!(word.as_str(), "end" | "endtri" | "endline") {
                break;
            }
        }
        None
    }

    fn model(&mut self) -> Option<SweepItem> {
        let location = self.point("the place of the model");
        let yaw = self.number("the angle of the model");
        let name = self.word()?.replace('\\', "/");
        let skin = self.word().map(|skin| skin.replace('\\', "/"));
        while self.word().is_some_and(|word| word != "endmodel") {}
        let turn = self.rotation;
        // as the scenery places a model in an origin turned by a `rotate`
        let place = DMat4::from_rotation_y(turn.y.to_radians()).transform_vector3(location) + self.offset();
        let transform = DMat4::from_translation(place)
            * DMat4::from_rotation_y((turn.y + yaw).to_radians())
            * DMat4::from_rotation_x(turn.x.to_radians())
            * DMat4::from_rotation_z(turn.z.to_radians());
        Some(SweepItem {
            model: (self.find)(&name)?,
            skin: skin
                .filter(|skin| !skin.is_empty() && skin != "none" && !skin.starts_with('*'))
                .map(Arc::from),
            transform,
        })
    }
}
