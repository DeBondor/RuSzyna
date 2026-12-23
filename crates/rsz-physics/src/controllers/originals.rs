// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/vehicle.cpp, tests/unit/fiz.cpp
//! The vehicles the unit tests of the original are made with. The definitions of real ones are read from the sources of the
//! original in `RSZ_CPP_DIR` and never copied here: without them there are none. The others are made up of [`Original::wagon`].

use std::path::PathBuf;
use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_text::{Diagnostics, NoFiles};
use rsz_vehicle_def::fiz::read_fiz_text;

use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::rig::Rig;
use crate::state::VehicleState;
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

    /// The passenger wagon the original makes up its vehicles from (tests/unit/data/wagon.json).
    pub fn wagon() -> Self {
        let lines = [
            "Param Category=train M=42200 Vmax=120",
            "Dimensions L=26.8 H=4.7 W=2.88 Cx=0.15",
            "Wheels D=0.96 Tw=1.435 Axle=2'2' Ad=2.5 Bd=19.5 Rmin=80 BearingType=Roll",
            "Brake BrakeValve=KE NBpA=6 MBF=15 MaxBP=3.8 TareMaxBP=2.3 BCN=12 BCR=0.127 BCD=0.04 BCM=1.5 BCS=1.2 BSA=0 \
             BM=Disk1 BVV=125",
            "BuffCoupl CType=Screw kB=9200 DmaxB=0.11 FmaxB=320 kC=4500 DmaxC=0.1 FmaxC=850 beta=0.58 AllowedFlag=115",
            "Cntrl BrakeSystem=Pneumatic LocalBrake=ManualBrake BrakeDelays=P MaxBPMass=63",
        ];
        let empty = Self {
            name: String::new(),
            sections: Vec::new(),
        };
        lines.iter().fold(empty, |wagon, line| {
            let (section, keys) = line.split_once(' ').expect("a section with its keys");
            wagon.keys(section, keys)
        })
    }

    fn read(path: &str, name: &str) -> Option<Self> {
        let sources = std::env::var_os("RSZ_CPP_DIR").map(PathBuf::from)?;
        let file = sources.join("tests/unit/data").join(format!("{path}.json"));
        let text =
            std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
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

    /// `definition::set` for keys as they stand in a line of a definition.
    pub fn keys(self, section: &str, keys: &str) -> Self {
        keys.split_whitespace().fold(self, |definition, key| {
            let (key, value) = key.split_once('=').expect("a key with its value");
            definition.set(section, key, value)
        })
    }

    /// The rows of a table, each as it stands in a definition, and their number as its size.
    pub fn rows(self, section: &str, rows: &[String]) -> Self {
        let words = |row: &String| {
            let words = row.split_whitespace();
            Json::List(words.map(|word| Json::Word(word.to_owned())).collect())
        };
        let list = Json::List(rows.iter().map(words).collect());
        let mut changed = self.set(section, "Size", &rows.len().to_string());
        for (name, keys) in &mut changed.sections {
            if let Json::Map(keys) = keys
                && name == section
            {
                keys.retain(|(key, _)| key != "rows");
                keys.push(("rows".to_owned(), list.clone()));
            }
        }
        changed
    }

    /// Whether it has the section.
    pub fn has(&self, section: &str) -> bool {
        self.sections.iter().any(|(name, _)| name == section)
    }

    /// `definition::text`
    pub fn text(&self) -> String {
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

/// One vehicle, whose parts are worked by hand.
pub(crate) struct Bench {
    pub rig: Rig,
    pub id: VehicleId,
}

impl Bench {
    pub fn new(definition: &Original, cab: i32) -> Self {
        let (rig, id) = definition.placed(cab);
        Self { rig, id }
    }

    pub fn state(&mut self) -> &mut VehicleState {
        &mut self.rig.vehicle_mut(self.id).state
    }

    pub fn definition(&self) -> &VehicleDefinition {
        self.rig.fleet.vehicle(self.id).expect("the vehicle").definition()
    }

    /// Works on the vehicle as in its turn of a step.
    pub fn turn<R>(&mut self, work: impl FnOnce(&mut Turn<'_, '_>) -> R) -> R {
        self.rig.fleet.with_turn(self.id, work).expect("the vehicle")
    }

    /// The same a number of times.
    pub fn turns(&mut self, count: usize, mut work: impl FnMut(&mut Turn<'_, '_>)) {
        for _ in 0..count {
            self.turn(&mut work);
        }
    }
}

/// Whether two numbers are the same but for a share of them, as doctest's `Approx` takes it.
#[track_caller]
pub(crate) fn assert_near(value: f64, wanted: f64, share: f64) {
    let room = share * (1.0 + value.abs().max(wanted.abs()));
    assert!((value - wanted).abs() < room, "{value} instead of {wanted}");
}
