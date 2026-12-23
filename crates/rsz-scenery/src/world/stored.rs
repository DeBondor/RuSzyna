// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsource.cpp, world/worldsourceprefab.cpp, simulation/simulationstateserializer.cpp
//! Files of the sceneries which aren't there, but are kept beside the packages.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;

use rsz_text::{FileBytes, Files};

use super::binary::{Fields, Kind, unpack};
use super::package::Header;
use super::template::Template;
use super::{Error, Listing, SOURCE, in_sceneries};

const FOLDER: &str = "files/";
const EXTENSION: &str = ".eu07";

/// Opens files as the ones it is made of do. For a file of `scenery/` which isn't there it gives what is kept of it: the
/// definition of a template which a package read before uses, or the stored file. A file which is there always wins.
///
/// A scenario whose packages have all of its maps can be there only as a stored one. `open("scenery/<name>.scn")` gives its
/// text, for [`read_header`](crate::read_header) too.
pub struct StoredFiles<'a> {
    files: &'a dyn Files,
    /// The definitions of the templates by their names, in lower case.
    noted: RefCell<HashMap<String, u64>>,
}

impl<'a> StoredFiles<'a> {
    /// Adds to the files what is kept of those which are gone.
    pub fn new(files: &'a dyn Files) -> Self {
        Self {
            files,
            noted: RefCell::default(),
        }
    }

    /// Remembers the definition a template is to be read from if its file isn't there. The first one stays; false if the new
    /// one is another. A package gives them in [`Package::templates`](super::Package::templates).
    pub fn note(&self, file: &str, definition: u64) -> bool {
        let name = file.replace('\\', "/").to_lowercase();
        *self.noted.borrow_mut().entry(name).or_insert(definition) == definition
    }

    /// The bytes kept of the file, `None` if there is nothing of it.
    fn kept(&self, path: &str) -> Result<Option<FileBytes>, Error> {
        let Some(name) = in_sceneries(path) else {
            return Ok(None);
        };
        let noted = self.noted.borrow().get(&name).copied();
        let mut fault = None;
        if let Some(definition) = noted {
            match Template::read(self.files, definition) {
                Ok(template) => {
                    for (file, nested) in &template.nested {
                        self.note(file, *nested);
                    }
                    return Ok(Some(FileBytes::new(template.text)));
                }
                // there may be a stored file yet
                Err(error) => fault = Some(error),
            }
        }
        let stored = format!("{SOURCE}{FOLDER}{name}{EXTENSION}");
        match self.files.open(&stored) {
            Ok(bytes) => self.read_stored(&name, bytes.as_slice()).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => match fault {
                Some(fault) if !fault.is_missing() => Err(fault),
                _ => Ok(None),
            },
            Err(source) => Err(Error::Open {
                path: stored.clone(),
                source,
            }),
        }
        .map_err(|error| error.of(stored))
    }

    /// `name` is the path the stored file is for.
    fn read_stored(&self, name: &str, bytes: &[u8]) -> Result<FileBytes, Error> {
        if Kind::of(bytes) == Some(Kind::Scenario) {
            return self.read_scenario(name, bytes);
        }
        let (_, fields) = unpack(bytes, Kind::File)?;
        let mut fields = Fields(&fields);
        fields.text()?;
        let content = fields.text()?.to_vec();
        fields.end()?;
        Ok(FileBytes::new(content))
    }

    /// Puts a stored scenario together: its texts, and those its packages stand for.
    fn read_scenario(&self, name: &str, bytes: &[u8]) -> Result<FileBytes, Error> {
        let (_, fields) = unpack(bytes, Kind::Scenario)?;
        let mut fields = Fields(&fields);
        if fields.name()?.replace('\\', "/").to_lowercase() != name {
            return Err(Error::Misplaced);
        }
        let mut text = Vec::new();
        // one package stands for little, but could be named any number of times: a scenario has a few hundred kB
        let mut standing: HashMap<String, Vec<u8>> = HashMap::new();
        const MOST_ADDED: usize = 1 << 26;
        let largest = fields.0.len() + MOST_ADDED;
        for _ in 0..fields.u64()? {
            match fields.u8()? {
                0 => text.extend(fields.text()?),
                1 => {
                    let package = fields.name()?;
                    if !standing.contains_key(&package) {
                        let folder = in_sceneries(&format!("{}{package}", crate::load::ROOT));
                        let folder = folder.ok_or(Error::Misplaced)?;
                        let header = Header::read(self.files, &format!("{}{folder}", crate::load::ROOT))
                            .map_err(|error| error.of(&package))?;
                        standing.insert(package.clone(), with_plain_line_ends(&header.stands_for));
                    }
                    text.extend(standing.get(&package).into_iter().flatten());
                }
                _ => return Err(Error::Fields),
            }
            if text.len() > largest {
                return Err(Error::Fields);
            }
        }
        fields.end()?;
        Ok(FileBytes::new(text))
    }
}

impl Files for StoredFiles<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        match self.files.open(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => match self.kept(path) {
                Ok(Some(bytes)) => Ok(bytes),
                Ok(None) => Err(error),
                Err(fault) => Err(io::Error::new(io::ErrorKind::InvalidData, fault)),
            },
            opened => opened,
        }
    }
}

/// The text with each `\r\n` as `\n`.
pub(super) fn with_plain_line_ends(text: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(text.len());
    let mut from = 0;
    for at in memchr::memmem::find_iter(text, b"\r\n") {
        plain.extend(&text[from..at]);
        from = at + 1;
    }
    plain.extend(&text[from..]);
    plain
}

/// The scenarios of the folder `scenery/` which are there only as stored ones, in the order of their names.
pub fn stored_scenarios(listing: &dyn Listing) -> Vec<String> {
    let stored = listing.files(&format!("{SOURCE}{FOLDER}"));
    let there = |name: &str| listing.state(&format!("{}{name}", crate::load::ROOT)).is_some();
    let mut scenarios: Vec<String> = stored
        .into_iter()
        .filter_map(|name| {
            let lower = name.to_ascii_lowercase();
            // a `$` in front marks the copy a launcher makes of a scenario to start it
            if !lower.ends_with(".scn.eu07") || lower.starts_with('$') {
                return None;
            }
            let scenario = name.get(..name.len() - EXTENSION.len())?;
            (!there(scenario)).then(|| scenario.to_owned())
        })
        .collect();
    scenarios.sort();
    scenarios
}
