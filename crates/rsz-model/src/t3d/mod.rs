// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp
//! Text models, `.t3d`.
//!
//! The file is a list of submodels, each beginning with `Parent:` and the name of the submodel it hangs on, or `none`. What
//! follows is told apart by its place rather than by its key, so a key which isn't the expected one is only a warning.
//!
//! The axes of the file are those of the exporters: `z` up. They are turned to those of the scenery as the model is read.

mod mesh;
mod submodel;

use std::collections::HashMap;
use std::io;

use rsz_core::glam::{Mat4, Vec3, Vec4};
use rsz_text::{Diagnostics, Files, FromToken, Parsed, Reader, Severity};

use crate::load::LoadOptions;
use crate::model::{Kind, Model, SubmodelId};

/// Reads a text model. The files it includes are named from the folder of the game. A fault is reported and the reading
/// goes on with the next submodel, so there may be no submodels at all.
pub fn read(
    files: &dyn Files,
    path: &str,
    options: &LoadOptions<'_>,
    diagnostics: &Diagnostics,
) -> io::Result<Model> {
    let reader = Reader::open(files, "", path, diagnostics)?;
    Ok(read_from(reader, options))
}

/// Reads a text model from a reader made by the caller.
pub fn read_from(reader: Reader<'_>, options: &LoadOptions<'_>) -> Model {
    let mut model = parse(Words { reader }, options);
    for submodel in &mut model.submodels {
        // before the turn, which goes another way for those which move
        submodel.animated |= (options.moves)(&submodel.name);
    }
    let mut model = in_drawing_order(model);
    turn_axes(&mut model);
    model
}

/// The submodel broke off: the text ended or another submodel began. It was reported.
struct Broken;

/// The reader, minding that a submodel doesn't run into the next one.
struct Words<'a> {
    reader: Reader<'a>,
}

/// The key every submodel begins with.
const BEGINNING: &str = "parent:";

impl Words<'_> {
    /// The next token as a value. A token which isn't one is reported and gives nothing.
    fn value<T: FromToken>(&mut self, what: &str) -> Result<Option<T>, Broken> {
        let Some(token) = self.reader.token() else {
            return Err(self.broken(what));
        };
        if let Parsed::Exact(value) = T::from_token(token.text) {
            return Ok(Some(value));
        }
        if token.text == BEGINNING {
            return Err(self.broken(what));
        }
        self.reader.put_back();
        Ok(self.reader.read(what))
    }

    /// A number, 0 if there is something else.
    fn number(&mut self, what: &str) -> Result<f32, Broken> {
        Ok(self.value(what)?.unwrap_or_default())
    }

    fn vec3(&mut self, what: &str) -> Result<Vec3, Broken> {
        Ok(Vec3::new(
            self.number(what)?,
            self.number(what)?,
            self.number(what)?,
        ))
    }

    fn vec4(&mut self, what: &str) -> Result<Vec4, Broken> {
        Ok(self.vec3(what)?.extend(self.number(what)?))
    }

    /// The next token, in lower case.
    fn word(&mut self, what: &str) -> Result<String, Broken> {
        match self.reader.token().map(|token| token.text.to_owned()) {
            Some(word) if word != BEGINNING => Ok(word),
            _ => Err(self.broken(what)),
        }
    }

    /// Takes the key which comes now. The original passes over any other one as well.
    fn key(&mut self, expected: &str) -> Result<(), Broken> {
        let word = self.word(expected)?;
        if word != expected {
            self.report(
                Severity::Warning,
                format!("expected \"{expected}\", found \"{word}\", taken for it"),
            );
        }
        Ok(())
    }

    /// Reports that something is missing, and leaves the beginning of the next submodel to be read, if that is what was found.
    fn broken(&mut self, what: &str) -> Broken {
        self.reader.put_back();
        let found = match self.reader.peek() {
            Some(_) => "the next submodel begins",
            None => "the text ends",
        };
        self.report(Severity::Error, format!("expected {what}, but {found}"));
        Broken
    }

    /// Passes over what is left of the submodel.
    fn skip_submodel(&mut self) {
        while let Some(token) = self.reader.token() {
            if token.text == BEGINNING {
                self.reader.put_back();
                return;
            }
        }
    }

    fn report(&self, severity: Severity, message: String) {
        self.reader.report(severity, message);
    }
}

/// Reads the submodels in the order of the file. What hangs on one is then listed in that order too, which isn't the order
/// it is drawn in.
fn parse(mut words: Words<'_>, options: &LoadOptions<'_>) -> Model {
    let mut model = Model::default();
    // the scale of the transforms down to each submodel, and the submodels by their names in lower case
    let mut scales: Vec<f32> = Vec::new();
    let mut names: HashMap<String, Vec<SubmodelId>> = HashMap::new();
    while let Some(word) = words.reader.token().map(|token| token.text.to_owned()) {
        if word != BEGINNING {
            words.report(
                Severity::Error,
                format!(
                    "expected \"{BEGINNING}\", found \"{word}\"; all up to the next submodel is left out"
                ),
            );
            words.skip_submodel();
            continue;
        }
        let Some(parent_name) = words.reader.text("the name of the parent") else {
            break;
        };
        if model.len() == Model::MAX_SUBMODELS {
            words.report(Severity::Error, "too many submodels, the rest is left out".into());
            break;
        }
        let place = words.reader.location();
        let parent = match names.get(&parent_name.to_ascii_lowercase()).map(Vec::as_slice) {
            None => None,
            Some([only]) => Some(*only),
            Some(_) => find(&model, &parent_name),
        };
        let scale = parent.map_or(1.0, |parent| scales[parent.index()]);
        let (submodel, scale) = submodel::read(&mut words, scale, options);
        if parent.is_none() && parent_name != "none" {
            let message = format!(
                "submodel \"{}\" hangs on \"{parent_name}\", which isn't among the submodels before it; it hangs on nothing now",
                submodel.name
            );
            words.reader.diagnostics().report(Severity::Error, place, message);
        }
        let name = submodel.name.to_ascii_lowercase();
        let id = model.add(parent, submodel);
        scales.push(scale);
        if !name.is_empty() {
            names.entry(name).or_default().push(id);
        }
    }
    model
}

/// [`Model::find`] among submodels which are still in the order of the file. The original puts each new one before those which
/// hang on the same one already.
fn find(model: &Model, name: &str) -> Option<SubmodelId> {
    let mut waiting: Vec<&[SubmodelId]> = vec![&model.roots];
    while let Some(list) = waiting.pop() {
        for &id in list.iter().rev() {
            if model[id].name.eq_ignore_ascii_case(name) {
                return Some(id);
            }
            waiting.push(&model[id].children);
        }
    }
    None
}

/// Puts the submodels in the order they are drawn in: the later in the file, the sooner.
fn in_drawing_order(mut model: Model) -> Model {
    let mut ordered = Model::default();
    // those which hang on the same one were listed first to last, so the last is taken first
    let mut waiting: Vec<(SubmodelId, Option<SubmodelId>)> =
        model.roots.iter().map(|&root| (root, None)).collect();
    while let Some((id, parent)) = waiting.pop() {
        let submodel = &mut model[id];
        let children = std::mem::take(&mut submodel.children);
        let placeholder = crate::model::Submodel::new("", Kind::Group);
        let new_id = ordered.add(parent, std::mem::replace(submodel, placeholder));
        waiting.extend(children.into_iter().map(|child| (child, Some(new_id))));
    }
    ordered
}

/// Turns the axes: `x` the other way, `y` and `z` one for the other. A submodel which moves or has a transform has it put into
/// that, which turns all below it as well; of the others the vertices themselves are turned.
fn turn_axes(model: &mut Model) {
    let turn = Mat4::from_cols(Vec4::NEG_X, Vec4::Z, Vec4::Y, Vec4::W);
    let turned = |vector: Vec3| Vec3::new(-vector.x, vector.z, vector.y);
    let mut waiting: Vec<SubmodelId> = model.roots.clone();
    while let Some(id) = waiting.pop() {
        let submodel = &mut model[id];
        if submodel.can_move() {
            submodel.transform = turn * submodel.transform;
            continue;
        }
        match &mut submodel.kind {
            Kind::Mesh(geometry) => {
                for vertex in &mut geometry.vertices {
                    vertex.position = turned(vertex.position);
                    vertex.normal = turned(vertex.normal);
                    vertex.tangent = turned(vertex.tangent.truncate()).extend(vertex.tangent.w);
                }
            }
            Kind::Stars(stars) => {
                for star in stars {
                    star.position = turned(star.position);
                }
            }
            Kind::Group | Kind::Light(_) | Kind::Text => {}
        }
        waiting.extend(&model[id].children);
    }
}

#[cfg(test)]
mod tests;
