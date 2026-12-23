// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp, world/scenarioindex.cpp
//! Vehicles and trainsets: `node ... dynamic` and `trainset`.

use rsz_text::{Case, Location, leading_i64};
use serde::{Deserialize, Serialize};

use crate::input::{Input, some_name};
use crate::{Name, Node};

/// The coupling of two sections of one unit, which usual shunting doesn't part.
pub const PERMANENT_COUPLING: u32 = 0x80;
/// The coupling of a vehicle of no trainset: the coupler and the brake pipe.
const LOOSE_COUPLING: &str = "3";
/// A gap this large between two vehicles leaves them uncoupled, metres.
const COUPLED_GAP: f64 = 0.5;

/// The load of a vehicle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Load {
    /// How much, in the units of the load.
    pub count: i32,
    /// What.
    pub kind: Name,
}

/// Where a vehicle of no trainset stands, and how fast it goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnTrack {
    /// The name of the track.
    pub track: Name,
    /// km/h.
    pub velocity: f32,
}

/// A vehicle as the scenery sets it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vehicle {
    /// Its name.
    pub node: Node,
    /// The folder in `dynamic/`.
    pub folder: Name,
    /// The skin; nothing for the textures of the model.
    pub skin: Option<Name>,
    /// The name of the definition of the vehicle, without its extension.
    pub definition: Name,
    /// Only for a vehicle of no trainset.
    pub own_track: Option<OwnTrack>,
    /// In a trainset the gap to the vehicle ahead, metres. Outside of one the distance from the start of the track.
    pub offset: f64,
    /// It stands the other way round. The offset is 0 then.
    pub turned: bool,
    /// Who is in it: `headdriver`, `reardriver`, `passenger`, `nobody`...
    pub driver: Name,
    /// What it is coupled with to the vehicle behind it, as bits, and [`PERMANENT_COUPLING`].
    pub coupling: u32,
    /// What follows the coupling after a dot: the settings of the brakes, of the wheels and so on.
    pub parameters: Option<Name>,
    /// Its load.
    pub load: Option<Load>,
    /// What its destination board says.
    pub destination: Option<Name>,
    /// Where the scenery sets it.
    pub at: (Name, u32),
}

impl Vehicle {
    /// Reads what follows the head of the node. `loose`: outside of a trainset.
    pub(crate) fn read(node: Node, loose: bool, at: &Location, case: Case, input: &mut Input<'_>) -> Self {
        let folder = input.file_name("the folder of a vehicle", case);
        let skin = some_name(input.file_name("the skin of a vehicle", case));
        let definition = input.file_name("the definition of a vehicle", case);
        let track = loose.then(|| input.name("the track of a vehicle"));
        let offset: f64 = input.value("the offset of a vehicle");
        let driver = input.name("the driver of a vehicle");
        let coupling = match loose {
            true => LOOSE_COUPLING.into(),
            false => input.name_in("the coupling of a vehicle", case),
        };
        let own_track = track.map(|track| OwnTrack {
            track,
            velocity: input.value("the speed of a vehicle"),
        });
        let (coupling, parameters) = match coupling.split_once('.') {
            Some((coupling, parameters)) => (leading_i64(coupling), some_name(parameters.into())),
            None => (leading_i64(&coupling), None),
        };
        let mut vehicle = Self {
            node,
            folder,
            skin,
            definition,
            own_track,
            offset: 0.0,
            turned: false,
            driver,
            coupling: 0,
            parameters,
            load: None,
            destination: None,
            at: (at.file.clone(), at.line),
        };
        vehicle.set_written(offset, coupling.map_or(0, |(coupling, _)| coupling));
        vehicle.read_rest(input);
        vehicle
    }

    /// Takes the offset and the coupling as sceneries write them.
    pub(crate) fn set_written(&mut self, offset: f64, coupling: i64) {
        self.turned = offset == -1.0;
        self.offset = if self.turned { 0.0 } else { offset };
        self.coupling = match coupling {
            _ if !self.turned && offset.abs() > COUPLED_GAP => 0,
            0.. => coupling as u32,
            // a negative one is of a unit
            _ => coupling.unsigned_abs() as u32 | PERMANENT_COUPLING,
        };
    }

    /// The load and the destination, up to `enddynamic`.
    fn read_rest(&mut self, input: &mut Input<'_>) {
        let start = input.location();
        input.next();
        if input.is("enddynamic") {
            return;
        }
        let count: i32 = input.value_of_word("the load of a vehicle");
        if count != 0 {
            let kind = input.name("what a vehicle is loaded with");
            // a count of nothing doesn't count
            if &*kind == "enddynamic" {
                return;
            }
            self.load = Some(Load { count, kind });
        }
        // any word here announces the destination, "destination" as a rule
        if input.next() && !input.is("enddynamic") {
            let destination = input.name("the destination of a vehicle");
            if &*destination == "enddynamic" {
                input.warning("a word too many at the end of a vehicle");
                return;
            }
            self.destination = Some(destination);
            input.next();
            while !input.is("enddynamic") && !input.word.is_empty() {
                input.next();
            }
        }
        if input.word.is_empty() {
            input.missing_end(start, "enddynamic");
        }
    }

    /// Whether it is left uncoupled from the vehicle behind it.
    pub fn uncoupled(&self) -> bool {
        self.coupling == 0
    }
}

/// A task for the player, in one language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    /// The language: `pl`, `en`...
    pub language: Name,
    /// The text.
    pub text: String,
}

/// Vehicles set on a track one behind the other.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trainset {
    /// The name of its timetable, or a speed limit in km/h, or `none`.
    pub name: Name,
    /// The track it is set on.
    pub track: Name,
    /// Where the front of the first vehicle is, metres from the start of the track.
    pub offset: f32,
    /// km/h.
    pub velocity: f32,
    /// `reversed`: it faces the start of the track, not the end.
    pub reversed: bool,
    /// From the first to the last.
    pub vehicles: Vec<Vehicle>,
    /// What the player is to do with it, the first text of each language.
    pub assignments: Vec<Assignment>,
    /// The first and the last line of it in its file.
    pub lines: (u32, u32),
    /// The text of the `//$o` comment inside of it. Only from [`Header`](crate::Header).
    pub description: Option<String>,
}

impl Trainset {
    /// Reads the four words after `trainset`.
    pub(crate) fn read(input: &mut Input<'_>) -> Self {
        let line = input.location().line;
        Self {
            name: input.name("the name of a trainset"),
            track: input.name("the track of a trainset"),
            offset: input.value("the offset of a trainset"),
            velocity: input.value("the speed of a trainset"),
            lines: (line, line),
            ..Self::default()
        }
    }

    /// Adds texts. Of two in one language the first stays.
    pub(crate) fn add_assignments(&mut self, assignments: Vec<Assignment>) {
        for assignment in assignments {
            if self
                .assignments
                .iter()
                .all(|other| other.language != assignment.language)
            {
                self.assignments.push(assignment);
            }
        }
    }

    /// Reads the pairs of a language and a text after `assignment`.
    pub(crate) fn read_assignment(input: &mut Input<'_>) -> Vec<Assignment> {
        let start = input.location();
        let mut assignments: Vec<Assignment> = Vec::new();
        loop {
            if !input.next() {
                input.missing_end(start, "endassignment");
                break;
            }
            if input.is("endassignment") {
                break;
            }
            let language = input.name_of_word("a language");
            input.next_cased();
            if input.word.is_empty() {
                continue;
            }
            assignments.push(Assignment {
                language,
                text: input.word.clone(),
            });
        }
        assignments
    }
}
