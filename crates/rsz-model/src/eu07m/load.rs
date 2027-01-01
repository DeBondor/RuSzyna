// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp (TModel3d::LoadFromFile), model/eu07m/eu07m_store.cpp (family_store)
//! Loading a model by its name, whichever format it is in.

use std::io;

use rsz_text::{Diagnostics, Files, Location, Severity};

use super::store::{BlockId, BlockSource, Store};
use super::{Error, Rigged, read};
use crate::load::{LoadError, LoadOptions, open};
use crate::model::Model;
use crate::rig::Rig;

/// Why there is no model.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RiggedError {
    /// The `.ng3d` file is broken, and there is no other one.
    #[error("{path}: {source}")]
    Broken {
        /// The file.
        path: String,
        /// Why.
        source: Error,
    },
    /// There is no model of any format, or none which can be read.
    #[error(transparent)]
    Load(#[from] LoadError),
}

/// The store beside a model, opened when it is asked for: most models have none.
struct Beside<'f> {
    files: &'f dyn Files,
    path: String,
    store: std::cell::OnceCell<Option<Store>>,
    diagnostics: &'f Diagnostics,
}

impl Beside<'_> {
    fn open(&self) -> Option<Store> {
        let fault = match self.files.open(&self.path) {
            Ok(file) => match Store::open(file) {
                Ok(store) => return Some(store),
                Err(fault) => fault.to_string(),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => error.to_string(),
        };
        let at = Location::new(self.path.as_str(), 0);
        self.diagnostics.report(Severity::Error, at, fault);
        None
    }
}

impl BlockSource for Beside<'_> {
    fn block(&self, id: BlockId) -> Option<Vec<u8>> {
        self.store.get_or_init(|| self.open()).as_ref()?.block(id)
    }
}

impl Rigged {
    /// Loads the model `path`, named without its extension: the `.ng3d` file if there is one, else what [`Model::load`] gives,
    /// with nothing that moves it. A broken `.ng3d` file is reported, and the others are tried in its place. The geometry which
    /// a family of models shares is taken from the [`Store`] in their folder.
    pub fn load(
        files: &dyn Files,
        path: &str,
        options: &LoadOptions<'_>,
        diagnostics: &Diagnostics,
    ) -> Result<Rigged, RiggedError> {
        let own = format!("{path}.ng3d");
        let fault = match open(&own, files.open(&own))? {
            None => None,
            Some(bytes) => {
                let folder = path.rfind(['/', '\\']).map_or("", |end| &path[..=end]);
                let store = Beside {
                    files,
                    path: format!("{folder}{}", Store::FILE_NAME),
                    store: Default::default(),
                    diagnostics,
                };
                match read(bytes.as_slice(), &own, options, Some(&store), diagnostics) {
                    Ok(mut rigged) => {
                        rigged
                            .model
                            .assign_level_distances_with(path, options.far_supports);
                        return Ok(rigged);
                    }
                    Err(fault) => Some(fault),
                }
            }
        };
        let model = match (Model::load(files, path, options, diagnostics), fault) {
            (Ok(model), None) => model,
            (Ok(model), Some(fault)) => {
                let message = format!("{fault}; the model of the older format is loaded in its place");
                diagnostics.report(Severity::Error, Location::new(own, 0), message);
                model
            }
            (Err(LoadError::NotFound { .. }), Some(source)) => {
                return Err(RiggedError::Broken { path: own, source });
            }
            (Err(error), _) => return Err(error.into()),
        };
        Ok(Self {
            rig: Rig::new(&model),
            model,
            components: Vec::new(),
            light_vertices: Vec::new(),
        })
    }
}
