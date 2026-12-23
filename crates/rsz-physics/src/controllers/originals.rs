// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/vehicle.cpp, tests/unit/fiz.cpp
//! The vehicles the unit tests of the original are made with, for the tests which need a real one. Their definitions are read
//! from the sources of the original in `RSZ_CPP_DIR` and never copied here: without them there are none.

use std::path::PathBuf;
use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_text::{Diagnostics, NoFiles};
use rsz_vehicle_def::fiz::read_fiz_text;

use crate::definition::VehicleDefinition;
use crate::rig::Rig;
use crate::vehicle::Placement;

/// The lines the tables of a definition end with.
const ENDS: [(&str, &str); 23] = [
    ("MotorParamTable", "END-MPT"),
    ("MotorParamTable0", "END-MPT"),
    ("RList", "END-RL"),
    ("UCList", "END-UCL"),
    ("DList", "END-DL"),
    ("DMList", "END-DML"),
    ("HTCList", "END-HTCL"),
    ("PmaxList", "END-PML"),
    ("V2NList", "END-V2NL"),
    ("ffList", "endff"),
    ("ffBrakeList", "endff"),
    ("ffEDList", "endff"),
    ("WWList", "END-WWL"),
    ("WWListEmergency", "END-WWLE"),
    ("DEGenUI", "END-DGU"),
    ("DEGenUIEmergency", "END-DGUE"),
    ("DieselFullLoad", "END-DFL"),
    ("DieselPartLoad", "END-DPL"),
    ("DieselFillSteps", "END-DFS"),
    ("WiperList", "endwl"),
    ("DimmerList", "endDimmerList"),
    ("LightsList", "endL"),
    ("CompressorList", "endCL"),
];

/// The part of JSON the definitions are written in; numbers stay as they are written.
#[derive(Clone, Debug)]
enum Json {
    Word(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

struct Reader<'a>(std::iter::Peekable<std::str::Chars<'a>>);

impl Reader<'_> {
    fn next(&mut self) -> char {
        while self.0.next_if(|letter| letter.is_whitespace()).is_some() {}
        *self.0.peek().expect("a whole file")
    }

    fn skip(&mut self, letter: char) -> bool {
        self.next();
        self.0.next_if_eq(&letter).is_some()
    }

    fn quoted(&mut self) -> String {
        assert!(self.skip('"'), "a text");
        let mut text = String::new();
        while let Some(letter) = self.0.next() {
            match letter {
                '"' => return text,
                '\\' => text.extend(self.0.next()),
                other => text.push(other),
            }
        }
        panic!("a text without its end");
    }

    fn value(&mut self) -> Json {
        match self.next() {
            '"' => Json::Word(self.quoted()),
            '[' => {
                self.skip('[');
                let mut list = Vec::new();
                while !self.skip(']') {
                    list.push(self.value());
                    self.skip(',');
                }
                Json::List(list)
            }
            '{' => {
                self.skip('{');
                let mut map = Vec::new();
                while !self.skip('}') {
                    let key = self.quoted();
                    assert!(self.skip(':'), "a value after {key}");
                    map.push((key, self.value()));
                    self.skip(',');
                }
                Json::Map(map)
            }
            _ => {
                let mut word = String::new();
                while let Some(letter) = self
                    .0
                    .next_if(|letter| !letter.is_whitespace() && !",]}".contains(*letter))
                {
                    word.push(letter);
                }
                Json::Word(match word.as_str() {
                    "true" => "Yes".to_owned(),
                    "false" => "No".to_owned(),
                    _ => word,
                })
            }
        }
    }
}

/// A definition of the unit tests of the original.
#[derive(Clone, Debug)]
pub(crate) struct Original {
    /// The type of the vehicle, empty for the ones made up for the tests.
    pub name: String,
    sections: Vec<(String, Json)>,
}

impl Original {
    /// `definition::fiz`; none without the sources.
    pub fn fiz(path: &str) -> Option<Self> {
        let name = path.rsplit('/').next().unwrap_or(path);
        Self::read(&format!("fiz/{path}"), name)
    }

    /// `definition::load`; none without the sources.
    pub fn load(name: &str) -> Option<Self> {
        Self::read(name, "")
    }

    fn read(path: &str, name: &str) -> Option<Self> {
        let sources = std::env::var_os("RSZ_CPP_DIR").map(PathBuf::from)?;
        let file = sources.join("tests/unit/data").join(format!("{path}.json"));
        let text = std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let Json::Map(mut sections) = Reader(text.chars().peekable()).value() else {
            panic!("{path} isn't a definition");
        };
        sections.retain(|(section, _)| !section.starts_with('_'));
        Some(Self {
            name: name.to_owned(),
            sections,
        })
    }

    /// `definition::set`
    pub fn set(mut self, section: &str, key: &str, value: &str) -> Self {
        let value = Json::Word(value.to_owned());
        if !self.sections.iter().any(|(name, _)| name == section) {
            self.sections.push((section.to_owned(), Json::Map(Vec::new())));
        }
        for (name, keys) in &mut self.sections {
            let Json::Map(keys) = keys else { continue };
            if name != section {
                continue;
            }
            match keys.iter_mut().find(|(known, _)| known == key) {
                Some((_, old)) => *old = value.clone(),
                None => keys.push((key.to_owned(), value.clone())),
            }
        }
        self
    }

    /// `definition::text`
    fn text(&self) -> String {
        let mut text = String::new();
        for (name, keys) in &self.sections {
            let Json::Map(keys) = keys else { continue };
            let dot = matches!(
                name.as_str(),
                "Param" | "BuffCoupl" | "BuffCoupl1" | "BuffCoupl2" | "Cntrl"
            );
            text += name;
            text.push(if dot { '.' } else { ':' });
            for (key, value) in keys {
                if let Json::Word(value) = value {
                    text += &format!(" {key}={value}");
                }
            }
            text.push('\n');
            let rows = keys.iter().find(|(key, _)| key == "rows");
            if let Some((_, Json::List(rows))) = rows {
                for row in rows {
                    let Json::List(row) = row else { continue };
                    for word in row {
                        if let Json::Word(word) = word {
                            text += word;
                            text.push(' ');
                        }
                    }
                    text.push('\n');
                }
                if let Some((_, end)) = ENDS.iter().find(|(known, _)| known == name) {
                    text += end;
                    text.push('\n');
                }
            }
        }
        text
    }

    /// The definition as the vehicle takes it.
    pub fn definition(&self) -> Arc<VehicleDefinition> {
        let name = if self.name.is_empty() { "test" } else { &self.name };
        let faults = Diagnostics::default();
        let fiz = read_fiz_text(&NoFiles, "", &format!("{name}.fiz"), &self.text(), &faults);
        VehicleDefinition::new(name, fiz).expect("a definition which can be driven")
    }

    /// Alone on a line, with somebody in a cab or nobody (`test::vehicle`).
    pub fn placed(&self, cab: i32) -> (Rig, VehicleId) {
        let mut rig = Rig::new();
        let vehicle = self.add_to(&mut rig, "test", cab);
        (rig, vehicle)
    }

    /// Behind the last vehicle of a line.
    pub fn add_to(&self, rig: &mut Rig, name: &str, cab: i32) -> VehicleId {
        let placement = Placement {
            cab,
            ..Placement::default()
        };
        rig.add(name, self.definition(), &placement, 0.0, false)
    }
}
