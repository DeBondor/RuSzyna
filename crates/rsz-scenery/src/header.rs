// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/scenarioindex.cpp, launcher/scenery_scanner.cpp, environment/georeference.cpp
//! What a launcher shows of a scenery: its description, its pictures and its trains. Only the `.scn` file itself is read,
//! so all the sceneries of an installation take a fraction of a second.

use rsz_text::{Case, Diagnostics, NoFiles, Reader, decode};
use serde::{Deserialize, Serialize};

use crate::input::Input;
use crate::settings::{Atmosphere, Time};
use crate::vehicle::{Trainset, Vehicle};
use crate::{Name, Node};

/// A comment which begins with `//$` and a letter. They tell launchers and editors about the scenery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// Its line, counted from 1.
    pub line: u32,
    /// `n`, `d`, `o`...
    pub letter: char,
    /// What follows the letter and a space.
    pub text: String,
}

impl Mark {
    /// Takes apart what follows `//$`. `None` if nothing does.
    pub(crate) fn new(line: u32, text: &str) -> Option<Self> {
        let mut characters = text.trim_end_matches('\r').chars();
        let letter = characters.next()?;
        let text = characters.as_str();
        Some(Self {
            line,
            letter,
            text: text.strip_prefix([' ', '\t']).unwrap_or(text).to_owned(),
        })
    }
}

/// A document which comes with a scenery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The language of it: `pl`, `en`...
    pub language: String,
    /// The file, from the folder of the game.
    pub file: String,
    /// What to call it.
    pub label: String,
}

/// Where the point 0, 0 of a scenery is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Georeference {
    /// In Poland, in the system PUWG 1992, metres.
    Puwg1992 {
        /// To the east.
        east: f64,
        /// To the north.
        north: f64,
    },
    /// In the grid the made-up sceneries share, kilometres.
    Eu07 {
        /// To the east.
        east: f64,
        /// To the north.
        north: f64,
    },
}

impl Georeference {
    /// Reads what follows `//$g`: the system and two numbers.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut words = text.split_ascii_whitespace();
        let system = words.next()?;
        let [east, north] =
            [words.next()?, words.next()?].map(|word| rsz_text::leading_f64(word).map(|(number, _)| number));
        let (east, north) = (east?, north?);
        if system.contains("1992") {
            // in kilometres as a rule, but the editor of the original writes metres
            let unit = if east < 10_000.0 && north < 10_000.0 {
                1000.0
            } else {
                1.0
            };
            return Some(Self::Puwg1992 {
                east: east * unit,
                north: north * unit,
            });
        }
        (system == "EU07-424").then_some(Self::Eu07 { east, north })
    }
}

/// What the `.scn` file of a scenery says about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Header {
    /// `//$n`: the title.
    pub title: Option<String>,
    /// `//$d`: the description, line by line.
    pub description: Vec<String>,
    /// `//$l`: the group of sceneries it belongs to.
    pub category: Option<String>,
    /// `//$i`: a picture in `scenery/images/`.
    pub image: Option<String>,
    /// `//$f`: documents.
    pub links: Vec<Link>,
    /// `//$g`: where it is.
    pub georeference: Option<Georeference>,
    /// `//$a`: it is an old one.
    pub old: bool,
    /// All of the marks, also those above and those for the trainsets. Some sceneries have `//$o` outside of any
    /// trainset, which only stands here.
    pub marks: Vec<Mark>,
    /// The trainsets, with the names of vehicles, folders and skins as written.
    pub trainsets: Vec<Trainset>,
    /// When it begins.
    pub time: Option<Time>,
    /// Its fog and clouds.
    pub atmosphere: Option<Atmosphere>,
    /// Settings of the game, word by word.
    pub config: Vec<String>,
    /// The files it includes without parameters. Some have trainsets, which [`read_header`] finds as well.
    pub includes: Vec<Name>,
}

/// Reads the header of a scenery, or the trainsets of a file it includes. Nothing else is opened.
pub fn read_header(bytes: &[u8], file: &str, diagnostics: &Diagnostics) -> Header {
    let text = decode(bytes);
    let mut header = read_statements(&text, file, diagnostics);
    header.read_marks(&text);
    header
}

pub(crate) fn read_statements(text: &str, file: &str, diagnostics: &Diagnostics) -> Header {
    let mut header = Header::default();
    let reader = Reader::from_text(&NoFiles, "", file, text, diagnostics).keep_includes();
    let mut input = Input::new(reader);
    while input.next() {
        match input.word.as_str() {
            "trainset" => {
                let trainset = read_trainset(&mut input);
                header.trainsets.push(trainset);
            }
            "time" => header.time = Time::read(&mut input).or(header.time),
            "atmo" => header.atmosphere = Some(Atmosphere::read(&mut input)),
            "config" => header.config.extend(input.words_until("endconfig", Case::Kept)),
            "include" => {
                let name = input.file_name("the name of an included file", Case::Kept);
                if input.next()
                    && input.is("end")
                    && header
                        .includes
                        .iter()
                        .all(|other| !other.eq_ignore_ascii_case(&name))
                {
                    header.includes.push(name);
                }
            }
            _ => {}
        }
    }
    header
}

/// Reads a trainset up to its end, or to the beginning of the next one.
fn read_trainset(input: &mut Input<'_>) -> Trainset {
    let mut trainset = Trainset::read(input);
    while input.next() {
        trainset.lines.1 = input.location().line;
        match input.word.as_str() {
            "endtrainset" => return trainset,
            "trainset" => {
                input.put_back();
                break;
            }
            "reversed" => trainset.reversed = true,
            "assignment" => {
                let assignments = Trainset::read_assignment(input);
                trainset.add_assignments(assignments);
            }
            "node" => {
                let at = input.location();
                let node = Node::read(input, Case::Kept);
                if input.is("dynamic") {
                    trainset
                        .vehicles
                        .push(Vehicle::read(node, false, &at, Case::Kept, input));
                }
            }
            _ => {}
        }
    }
    input.warning("a trainset without \"endtrainset\"");
    trainset
}

impl Header {
    /// The title, or the name of the file without its extension.
    pub fn title_or<'h>(&'h self, file: &'h str) -> &'h str {
        let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        self.title.as_deref().unwrap_or(stem)
    }

    fn read_marks(&mut self, text: &str) {
        for (index, line) in text.split('\n').enumerate() {
            let number = u32::try_from(index).unwrap_or(u32::MAX).saturating_add(1);
            if let Some(mark) = line.strip_prefix("//$").and_then(|mark| Mark::new(number, mark)) {
                self.add_mark(mark);
            }
        }
    }

    pub(crate) fn add_mark(&mut self, mark: Mark) {
        self.read_mark(&mark);
        self.marks.push(mark);
    }

    fn read_mark(&mut self, mark: &Mark) {
        // a letter alone means something only for `a`; an empty line is a part of the description too
        let text = Some(mark.text.trim())
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        match mark.letter {
            'n' => self.title = text.or(self.title.take()),
            'l' => self.category = text.or(self.category.take()),
            'i' => self.image = text.or(self.image.take()),
            'd' => self.description.push(mark.text.trim_end().to_owned()),
            'a' => self.old = true,
            'g' => self.georeference = self.georeference.or_else(|| Georeference::from_text(&mark.text)),
            'f' => {
                let mut words = mark.text.trim().splitn(3, char::is_whitespace);
                let mut word = || words.next().unwrap_or_default().trim().to_owned();
                let link = Link {
                    language: word(),
                    file: word().replace('\\', "/"),
                    label: word(),
                };
                if !link.file.is_empty() {
                    self.links.push(link);
                }
            }
            'o' => {
                for trainset in &mut self.trainsets {
                    if (trainset.lines.0..=trainset.lines.1).contains(&mark.line) {
                        trainset.description = Some(mark.text.trim_end().to_owned());
                    }
                }
            }
            _ => {}
        }
    }
}
