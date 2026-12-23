// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/scenarioindex.cpp
//! The index of a scenario: what a launcher shows of it, kept beside its packages for the time when the files of its maps
//! aren't there.

use std::io;

use memchr::memchr;
use rsz_text::{Diagnostics, Files, NoFiles, Reader, decode};
use serde::{Deserialize, Serialize};

use crate::header::{Header, Mark, read_header, read_statements};
use crate::input::some_name;
use crate::load::ROOT;
use crate::vehicle::{Load, Trainset, Vehicle};
use crate::{Name, Node, world};

/// The version of the format this program reads.
const VERSION: i32 = 1;

/// A statement of a scenario which a launcher reads: `time`, `atmo` or `config`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneryStatement {
    /// Its line, counted from 1.
    pub line: u32,
    /// Its words from the keyword to its end, as written, with one space between them.
    pub text: String,
}

/// A trainset, and the file it is in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneryTrainset {
    /// The file from the folder of the sceneries: the scenario, or a file it includes, as the directive names it.
    pub file: String,
    /// The trainset, with the names of vehicles, folders and skins as written. In an index made by the original its last line
    /// may be one too far.
    pub trainset: Trainset,
}

/// A file a scenario includes, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileText {
    /// Its name as the directive has it, from the folder of the sceneries.
    pub file: String,
    /// What is in it.
    pub bytes: Vec<u8>,
}

/// What a launcher shows of a scenario, and what it needs to change its trainsets.
///
/// [`ScenarioIndex::read`] gives the one kept beside the packages: one small file, whatever the scenario includes.
/// [`ScenarioIndex::make`] makes one from the scenario and the files it includes, for a scenario without an index. Neither
/// reads any of the maps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScenarioIndex {
    /// The file of the scenario, from the folder of the sceneries.
    pub scenario: String,
    /// Its comments which begin with `//$` and a letter.
    pub marks: Vec<Mark>,
    /// Its settings.
    pub statements: Vec<SceneryStatement>,
    /// Its trainsets, then those of each file it includes without parameters.
    pub trainsets: Vec<SceneryTrainset>,
    /// The files its packages have, from the folder of the sceneries. A launcher takes them as being there.
    pub held: Vec<String>,
    /// The files it includes which have trainsets.
    pub texts: Vec<FileText>,
    /// The files it and its packages read from the stored ones when they aren't there. `None`: the index doesn't tell.
    pub stored: Option<Vec<String>>,
}

/// Why an index can't be used.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    /// The file is there but can't be opened.
    #[error("can't open {path}")]
    Open {
        /// Its path.
        path: String,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// It was made by a later version of the original.
    #[error("the index is of version {version}, newer than this build reads ({known})", known = VERSION)]
    Newer {
        /// Its version.
        version: i32,
    },
    /// A line isn't as it should be.
    #[error("line {line}: a bad {what}")]
    Line {
        /// Counted from 1.
        line: u32,
        /// The key of the line.
        what: String,
    },
}

impl ScenarioIndex {
    /// Where the index of a scenario is, from the folder of the game: for `l053.scn` it is
    /// `scenery/source/l053.scenario.eu07`.
    pub fn path(scenario: &str) -> String {
        let name = scenario.strip_suffix(".scn").unwrap_or(scenario);
        format!("{}{name}.scenario.eu07", world::SOURCE)
    }

    /// Reads the index of the scenario, a file of the folder `scenery/`. `None` if there is no index.
    pub fn read(files: &dyn Files, scenario: &str) -> Result<Option<Self>, IndexError> {
        let path = Self::path(scenario);
        match files.open(&path) {
            Ok(bytes) => Self::parse(bytes.as_slice()).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(IndexError::Open { path, source }),
        }
    }

    /// Reads the text of an index. Lines with keys it doesn't know are of later versions, and are passed over.
    pub fn parse(bytes: &[u8]) -> Result<Self, IndexError> {
        let mut index = Self::default();
        let mut lines = Lines { rest: bytes, line: 0 };
        while let Some(line) = lines.next() {
            if line.is_empty() || line.starts_with(b"//") {
                continue;
            }
            let line = decode(line);
            let (key, values) = line.split_once('\t').unwrap_or((&line, ""));
            if index.read_line(key, values, &mut lines)?.is_none() {
                return Err(IndexError::Line {
                    line: lines.line,
                    what: key.chars().take(20).collect(),
                });
            }
        }
        Ok(index)
    }

    /// `None` if there is something wrong with the values.
    fn read_line(
        &mut self,
        key: &str,
        values: &str,
        lines: &mut Lines<'_>,
    ) -> Result<Option<()>, IndexError> {
        match key {
            "version" => {
                let version = number(values);
                if let Some(version) = version.filter(|version| *version > VERSION) {
                    return Err(IndexError::Newer { version });
                }
                return Ok(version.map(|_| ()));
            }
            "scenario" => self.scenario = values.to_owned(),
            "held" => self.held.push(values.to_owned()),
            "storedfiles" => self.stored = Some(Vec::new()),
            "stored" => return Ok(self.stored.as_mut().map(|stored| stored.push(values.to_owned()))),
            "mark" | "statement" => {
                let Some((line, text)) = values.split_once('\t') else {
                    return Ok(None);
                };
                let Some(line) = number(line) else { return Ok(None) };
                if key == "mark" {
                    self.marks.extend(Mark::new(line, text));
                } else {
                    let text = text.to_owned();
                    self.statements.push(SceneryStatement { line, text });
                }
            }
            "trainset" => {
                let trainset = read_trainset(values);
                return Ok(trainset.map(|trainset| self.trainsets.push(trainset)));
            }
            "description" => {
                let last = self.trainsets.last_mut();
                return Ok(last.map(|last| {
                    last.trainset.description = Some(values.trim_end().to_owned());
                }));
            }
            "vehicle" => {
                let vehicle = self.trainsets.last_mut().and_then(|last| {
                    let vehicle = read_vehicle(values, last)?;
                    last.trainset.vehicles.push(vehicle);
                    Some(())
                });
                return Ok(vehicle);
            }
            "text" => {
                let text = values.split_once('\t').and_then(|(file, size)| {
                    let bytes = lines.take(number(size)?)?.to_vec();
                    let file = file.to_owned();
                    Some(FileText { file, bytes })
                });
                return Ok(text.map(|text| self.texts.push(text)));
            }
            _ => {}
        }
        Ok(Some(()))
    }

    /// Makes the index of the scenario from its file and the files it includes. Of those which can't be opened nothing is
    /// said, and `held` and `stored` stay empty: only who makes packages knows them.
    pub fn make(files: &dyn Files, scenario: &str, diagnostics: &Diagnostics) -> io::Result<Self> {
        let path = format!("{ROOT}{scenario}");
        let bytes = files.open(&path)?;
        let header = read_header(bytes.as_slice(), &path, diagnostics);
        let of = |file: &str, trainsets: Vec<Trainset>| {
            let file = file.to_owned();
            trainsets.into_iter().map(move |trainset| SceneryTrainset {
                file: file.clone(),
                trainset,
            })
        };
        let mut index = Self {
            scenario: scenario.to_owned(),
            statements: statements(&decode(bytes.as_slice())),
            trainsets: of(scenario, header.trainsets).collect(),
            marks: header.marks,
            ..Self::default()
        };
        let same =
            |a: &str, b: &str| a.replace('\\', "/").to_lowercase() == b.replace('\\', "/").to_lowercase();
        for file in &header.includes {
            if index.texts.iter().any(|text| same(&text.file, file)) {
                continue;
            }
            let path = format!("{ROOT}{file}").replace('\\', "/");
            let Ok(bytes) = files.open(&path) else { continue };
            let trainsets = read_header(bytes.as_slice(), &path, diagnostics).trainsets;
            if trainsets.is_empty() {
                continue;
            }
            index.trainsets.extend(of(file, trainsets));
            index.texts.push(FileText {
                file: file.to_string(),
                bytes: bytes.as_slice().to_vec(),
            });
        }
        Ok(index)
    }

    /// The same as [`read_header`] gives from the file of the scenario. Of the files it includes only those with trainsets
    /// are there.
    pub fn header(&self, diagnostics: &Diagnostics) -> Header {
        let file = format!("{ROOT}{}", self.scenario);
        let mut header = Header::default();
        for statement in &self.statements {
            let found = read_statements(&statement.text, &file, diagnostics);
            header.time = found.time.or(header.time);
            header.atmosphere = found.atmosphere.or(header.atmosphere);
            header.config.extend(found.config);
        }
        let own = self.trainsets.iter().filter(|own| own.file == self.scenario);
        header.trainsets = own.map(|own| own.trainset.clone()).collect();
        header.includes = self.texts.iter().map(|text| Name::from(&*text.file)).collect();
        for mark in &self.marks {
            header.add_mark(mark.clone());
        }
        header
    }
}

/// Goes through a text line by line, and takes parts of it whole.
struct Lines<'t> {
    rest: &'t [u8],
    line: u32,
}

impl<'t> Lines<'t> {
    fn next(&mut self) -> Option<&'t [u8]> {
        if self.rest.is_empty() {
            return None;
        }
        let end = memchr(b'\n', self.rest).unwrap_or(self.rest.len());
        let (line, rest) = self.rest.split_at(end);
        self.rest = rest.get(1..).unwrap_or_default();
        self.line = self.line.saturating_add(1);
        Some(line)
    }

    /// So many bytes, and the end of the line after them.
    fn take(&mut self, size: usize) -> Option<&'t [u8]> {
        let (taken, rest) = self.rest.split_at_checked(size)?;
        self.rest = rest.strip_prefix(b"\n").unwrap_or(rest);
        let lines = memchr::memchr_iter(b'\n', taken).count();
        self.line = self.line.saturating_add(u32::try_from(lines).unwrap_or(u32::MAX));
        Some(taken)
    }
}

/// A number with nothing around it.
fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
    text.parse().ok().filter(|_| !text.starts_with('+'))
}

fn float(text: &str) -> Option<f32> {
    number(text).filter(|number: &f32| number.is_finite())
}

fn read_trainset(values: &str) -> Option<SceneryTrainset> {
    let values: Vec<&str> = values.splitn(8, '\t').collect();
    let [file, first, last, name, track, offset, velocity, reversed] = values[..] else {
        return None;
    };
    let trainset = Trainset {
        name: name.into(),
        track: track.into(),
        offset: float(offset)?,
        velocity: float(velocity)?,
        reversed: match reversed {
            "0" => false,
            "1" => true,
            _ => return None,
        },
        lines: (number(first)?, number(last)?),
        ..Trainset::default()
    };
    Some(SceneryTrainset {
        file: file.to_owned(),
        trainset,
    })
}

fn read_vehicle(values: &str, of: &SceneryTrainset) -> Option<Vehicle> {
    let values: Vec<&str> = values.splitn(10, '\t').collect();
    let [
        name,
        folder,
        skin,
        definition,
        offset,
        driver,
        coupling,
        parameters,
        count,
        kind,
    ] = values[..]
    else {
        return None;
    };
    let count = number(count)?;
    let mut vehicle = Vehicle {
        node: Node {
            range_max: -1.0,
            range_min: 0.0,
            name: some_name(name.into()),
        },
        folder: folder.replace('\\', "/").into(),
        skin: some_name(skin.replace('\\', "/").into()),
        definition: definition.replace('\\', "/").into(),
        own_track: None,
        offset: 0.0,
        turned: false,
        driver: driver.to_lowercase().into(),
        coupling: 0,
        parameters: some_name(parameters.into()),
        load: (count != 0 && kind != "none").then(|| Load {
            count,
            kind: kind.to_lowercase().into(),
        }),
        destination: None,
        at: (format!("{ROOT}{}", of.file).into(), of.trainset.lines.0),
    };
    // the original keeps a negative coupling as the bits of the number
    let coupling: u32 = number(coupling)?;
    vehicle.set_written(float(offset)?.into(), i64::from(coupling.cast_signed()));
    Some(vehicle)
}

/// The statements a launcher reads, word by word.
fn statements(text: &str) -> Vec<SceneryStatement> {
    let nothing = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "", text, &nothing).keep_includes();
    let mut found = Vec::new();
    while let Some(token) = reader.token_cased() {
        let keyword = token.text.to_lowercase();
        if !matches!(&*keyword, "time" | "atmo" | "config") {
            continue;
        }
        let (line, mut text) = (token.line, token.text.to_owned());
        let end = format!("end{keyword}");
        while let Some(token) = reader.token_cased() {
            text = text + " " + token.text;
            if token.text.to_lowercase() == end {
                break;
            }
        }
        found.push(SceneryStatement { line, text });
    }
    found
}
