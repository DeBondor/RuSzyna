// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp (TModel3d::LoadFromFile)
//! Loading a model by its name.

use std::io;

use rsz_text::{Diagnostics, Files, Location, Severity};
use thiserror::Error;

use crate::model::Model;
use crate::{e3d, t3d};

/// What the model is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// A vehicle, its interior or a part of it.
    Vehicle,
    /// Anything that stands in the scenery.
    Scenery,
}

/// What a model is loaded for, which decides which submodels start hidden and which are ready to be moved.
#[derive(Clone, Copy)]
pub struct LoadOptions<'a> {
    /// The lit parts of lamps start hidden, and their names are not the same everywhere.
    pub role: Role,
    /// Which submodels will be moved, by their names. The original skips the motions of a submodel whose file doesn't say it is
    /// animated, unless the `.mmd` file of the vehicle names it, and this is the place to say so: of a text model it
    /// decides also how the axes are turned.
    pub moves: &'a (dyn Fn(&str) -> bool + Sync),
    /// The supports of overhead lines are seen twice as far ([`Model::assign_level_distances_with`]).
    pub far_supports: bool,
    /// Generates simplified levels of detail for `.e3d` and `.t3d` meshes (`gfx.models.simplify` > 0). Off by default.
    pub simplify: bool,
}

impl LoadOptions<'static> {
    /// For a thing of the scenery, in which only what its file says moves.
    pub fn scenery() -> Self {
        Self {
            role: Role::Scenery,
            moves: &|_| false,
            far_supports: false,
            simplify: false,
        }
    }
}

impl<'a> LoadOptions<'a> {
    /// For a vehicle, with the submodels its `.mmd` file animates.
    pub fn vehicle(moves: &'a (dyn Fn(&str) -> bool + Sync)) -> Self {
        Self {
            role: Role::Vehicle,
            moves,
            far_supports: false,
            simplify: false,
        }
    }
}

/// Why there is no model.
#[derive(Debug, Error)]
pub enum LoadError {
    /// Neither a binary nor a text model has that name.
    #[error("there is neither {path}.e3d nor {path}.t3d")]
    NotFound {
        /// The path without the extension.
        path: String,
    },
    /// The file can't be opened.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// Why.
        source: io::Error,
    },
    /// The binary model is broken, and there is no text one.
    #[error("{path}: {source}")]
    Binary {
        /// The file.
        path: String,
        /// Why.
        source: e3d::Error,
    },
    /// The text model has no submodels.
    #[error("{path}: there are no submodels")]
    Empty {
        /// The file.
        path: String,
    },
}

impl Model {
    /// Loads the model `path`, named without its extension: the binary file if there is one, else the text file. A broken
    /// binary file is reported, and the text one is tried in its place. What is odd but doesn't stop the loading goes to the
    /// diagnostics.
    pub fn load(
        files: &dyn Files,
        path: &str,
        options: &LoadOptions<'_>,
        diagnostics: &Diagnostics,
    ) -> Result<Model, LoadError> {
        let (mut model, binary) = Self::load_file(files, path, options, diagnostics)?;
        model.assign_level_distances_with(path, options.far_supports);
        if options.simplify {
            model.simplify_meshes(binary);
        }
        Ok(model)
    }

    fn load_file(
        files: &dyn Files,
        path: &str,
        options: &LoadOptions<'_>,
        diagnostics: &Diagnostics,
    ) -> Result<(Model, bool), LoadError> {
        let (binary_path, text_path) = (format!("{path}.e3d"), format!("{path}.t3d"));
        let fault = match open(&binary_path, files.open(&binary_path))? {
            None => None,
            Some(bytes) => match e3d::read(bytes.as_slice(), &binary_path, options, diagnostics) {
                Ok(model) => return Ok((model, true)),
                Err(fault) => Some(fault),
            },
        };
        let text = open(&text_path, t3d::read(files, &text_path, options, diagnostics))?;
        let model = match (text, fault) {
            (Some(model), None) => model,
            (Some(model), Some(fault)) => {
                let message = format!("{fault}; {text_path} is loaded in its place");
                diagnostics.report(Severity::Error, Location::new(binary_path, 0), message);
                model
            }
            (None, None) => return Err(LoadError::NotFound { path: path.into() }),
            (None, Some(source)) => {
                let path = binary_path;
                return Err(LoadError::Binary { path, source });
            }
        };
        if model.is_empty() {
            return Err(LoadError::Empty { path: text_path });
        }
        Ok((model, false))
    }
}

/// Tells a file which isn't there from one which can't be opened.
pub(crate) fn open<T>(path: &str, opened: io::Result<T>) -> Result<Option<T>, LoadError> {
    match opened {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(LoadError::Io {
            path: path.into(),
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use rsz_text::MemoryFiles;

    use super::*;
    use crate::e3d::Precision;
    use crate::model::{Kind, Submodel};

    fn text(name: &str) -> String {
        format!(
            "Parent: none Type: Group Name: {name} Anim: false Diffuse: 0 0 0 SelfIllum: false
             MaxDistance: 0 MinDistance: 0 Transform: 1 0 0 0  0 1 0 0  0 0 1 0  0 0 0 1"
        )
    }

    /// `gfx.catenary.far_supports`: chosen with the options, it holds for the poles and nothing else.
    #[test]
    fn supports_are_seen_from_further_away_when_it_is_wished() {
        let mut files = MemoryFiles::default();
        for folder in ["slupy", "przewody"] {
            let path = format!("models/siec_trakcyjna/{folder}/one.t3d");
            files.insert(&path, text("part_LOD0"));
        }
        let most = |folder: &str, far_supports| {
            let options = LoadOptions {
                far_supports,
                ..LoadOptions::scenery()
            };
            let path = format!("models/siec_trakcyjna/{folder}/one");
            let model = Model::load(&files, &path, &options, &Diagnostics::default()).expect("it is there");
            let (_, part) = model.iter().next().expect("it has one part");
            part.max_distance_squared.sqrt()
        };
        // its last level is seen until the whole vanishes
        assert_eq!((most("slupy", false), most("slupy", true)), (500.0, 2000.0));
        assert_eq!((most("przewody", false), most("przewody", true)), (500.0, 500.0));
    }

    #[test]
    fn binary_model_comes_first_and_a_broken_one_gives_way() {
        let mut binary = Model::default();
        binary.add(None, Submodel::new("binary", Kind::Group));
        let bytes = e3d::write(&binary, Precision::Full).unwrap();
        let mut files = MemoryFiles::default();
        files.insert("both.e3d", &bytes);
        files.insert("both.t3d", text("text"));
        files.insert("broken.e3d", &bytes[..40]);
        files.insert("broken.t3d", text("text"));
        files.insert("alone.e3d", b"E3D1");
        files.insert("empty.t3d", "// nothing");
        let load = |path: &str| {
            let diagnostics = Diagnostics::default();
            let model = Model::load(&files, path, &LoadOptions::scenery(), &diagnostics);
            let name = model.map(|model| model.iter().next().unwrap().1.name.clone());
            (name.map_err(|error| error.to_string()), diagnostics.has_errors())
        };
        assert_eq!(load("both"), (Ok("binary".into()), false));
        assert_eq!(load("broken"), (Ok("text".into()), true));
        assert!(
            load("alone")
                .0
                .unwrap_err()
                .starts_with("alone.e3d: not a binary model")
        );
        assert_eq!(load("empty").0.unwrap_err(), "empty.t3d: there are no submodels");
        assert_eq!(
            load("nothing").0.unwrap_err(),
            "there is neither nothing.e3d nor nothing.t3d"
        );
    }

    #[test]
    fn levels_of_the_overhead_line_are_set_by_the_path() {
        let mut files = MemoryFiles::default();
        files.insert("models/siec_trakcyjna/wire.t3d", text("wire_LOD1"));
        let options = LoadOptions::scenery();
        let model = Model::load(
            &files,
            "models/siec_trakcyjna/wire",
            &options,
            &Diagnostics::default(),
        )
        .unwrap();
        assert_eq!(model[model.roots()[0]].min_distance_squared, 400.0);
    }
}
