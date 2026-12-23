// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/scenery_list.cpp, launcher/vehicle_picker.cpp
//! Putting a train together: its vehicles with their skins, loads, crews and couplings, and what is wrong with it.

mod change;
mod check;
mod coupling;
mod saved;
mod settings;

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub use change::{TrainPlace, train_text, with_train};
pub use check::{CarReport, TrainReport, check};
pub use coupling::{Coupling, Joint, couple, couplings, joint};
pub use saved::{Compositions, SavedTrain, not_saved};
pub use settings::{BrakeSetting, BrakeState, CarSettings, LoadSetting};

use crate::library::{Library, SkinEntry, VehicleType};

/// Who is in a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Crew {
    /// Nobody.
    #[default]
    Nobody,
    /// A driver in the front cab.
    Front,
    /// A driver in the rear cab.
    Rear,
    /// A passenger, who only looks.
    Passenger,
    /// A word of the scenery this program doesn't know.
    Other(String),
}

impl Crew {
    /// By the word of a scenery.
    pub fn from_word(word: &str) -> Self {
        match word.to_ascii_lowercase().as_str() {
            "nobody" | "" => Self::Nobody,
            "headdriver" => Self::Front,
            "reardriver" => Self::Rear,
            "passenger" => Self::Passenger,
            _ => Self::Other(word.to_owned()),
        }
    }

    /// The word of a scenery.
    pub fn word(&self) -> &str {
        match self {
            Self::Nobody => "nobody",
            Self::Front => "headdriver",
            Self::Rear => "reardriver",
            Self::Passenger => "passenger",
            Self::Other(word) => word,
        }
    }

    /// Whether somebody drives.
    pub fn drives(&self) -> bool {
        matches!(self, Self::Front | Self::Rear)
    }
}

/// The load of a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cargo {
    /// What it is.
    pub kind: String,
    /// How much, in the units of the load.
    pub count: i32,
}

/// A vehicle of a train.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Car {
    /// Its name, which no other vehicle of the scenery may have.
    pub name: String,
    /// Its folder in `dynamic/`.
    pub folder: String,
    /// Its skin.
    pub skin: Option<String>,
    /// The name of its definition.
    pub model: String,
    /// The gap to the vehicle ahead, m.
    pub gap: f64,
    /// It stands the other way round.
    pub turned: bool,
    /// Who is in it.
    pub crew: Crew,
    /// What it is coupled with to the vehicle behind it, as bits: see [`Coupling`].
    pub coupling: u32,
    /// How its brakes, wheels and so on are set: see [`CarSettings`].
    pub parameters: Option<String>,
    /// Its load.
    pub load: Option<Cargo>,
    /// What its destination board says.
    pub destination: Option<String>,
}

impl Car {
    /// A vehicle with one of its skins, for a train which has these names already.
    pub fn new(vehicle: &VehicleType, skin: &SkinEntry, taken: &HashSet<String>) -> Self {
        Self {
            name: free_name(&skin.name, taken),
            folder: vehicle.folder.clone(),
            skin: Some(skin.name.clone()),
            model: vehicle.model.clone(),
            ..Self::default()
        }
    }

    /// The bits of a coupling given as a number in a scenery: a negative one is that of a unit.
    pub(crate) fn coupling_from_number(number: i32) -> u32 {
        if number < 0 {
            number.unsigned_abs() | rsz_scenery::PERMANENT_COUPLING
        } else {
            number.unsigned_abs()
        }
    }

    /// How it is prepared.
    pub fn settings(&self) -> CarSettings {
        self.parameters
            .as_deref()
            .map(CarSettings::parse)
            .unwrap_or_default()
    }

    /// Prepares it in another way.
    pub fn set_settings(&mut self, settings: &CarSettings) {
        self.parameters = Some(settings.text()).filter(|text| !text.is_empty());
    }
}

/// A name like the one wanted which isn't taken yet. Names are compared without regard to case, as the game does.
pub fn free_name(wanted: &str, taken: &HashSet<String>) -> String {
    let last = wanted.rsplit(['/', '\\']).next().unwrap_or(wanted);
    let mut wanted = change::word(last);
    if wanted == "none" {
        wanted = "vehicle".to_owned();
    }
    let mut name = wanted.clone();
    let mut number = 1_u32;
    while taken.contains(&name.to_lowercase()) {
        name = format!("{wanted}_{number}");
        number += 1;
    }
    name
}

/// Gives every vehicle a name of its own. Those which have one keep it.
pub fn name_all(cars: &mut [Car], mut taken: HashSet<String>) {
    for car in cars {
        if car.name.trim().is_empty() || taken.contains(&car.name.to_lowercase()) {
            let wanted = if car.name.trim().is_empty() {
                car.skin.as_ref().unwrap_or(&car.model)
            } else {
                &car.name
            };
            car.name = free_name(wanted, &taken);
        }
        taken.insert(car.name.to_lowercase());
    }
}

/// The names of all vehicles of a scenery but those of the train at `except`, in lower case.
pub fn names_in(scenery: &crate::library::Scenery, except: Option<(&str, u32)>) -> HashSet<String> {
    let others = scenery.trains.iter().filter(|train| {
        except.is_none_or(|(file, line)| train.lines.0 != line || !train.file.eq_ignore_ascii_case(file))
    });
    others
        .flat_map(|train| &train.cars)
        .map(|car| car.name.to_lowercase())
        .collect()
}

/// The runs of vehicles which usual shunting doesn't part, as `first..end`: the sections of a multiple unit.
pub fn units(cars: &[Car]) -> Vec<std::ops::Range<usize>> {
    let mut units = Vec::new();
    let mut first = 0;
    for (place, car) in cars.iter().enumerate() {
        if car.coupling & Coupling::PERMANENT == 0 || place + 1 == cars.len() {
            units.push(first..place + 1);
            first = place + 1;
        }
    }
    units
}

/// Turns a run of vehicles round: the last one stands first, each the other way round, coupled among themselves as before.
/// What the run is coupled with at its ends is chosen anew.
pub fn turn(cars: &mut [Car], run: std::ops::Range<usize>, library: &Library) {
    let end = run.end;
    let start = run.start;
    let Some(part) = cars.get_mut(run) else {
        return;
    };
    let inner: Vec<u32> = part.iter().map(|car| car.coupling).collect();
    part.reverse();
    for (place, car) in part.iter_mut().enumerate() {
        car.turned = !car.turned;
        // the joint behind a vehicle was the one ahead of it
        car.coupling = inner
            .len()
            .checked_sub(place + 2)
            .and_then(|before| inner.get(before))
            .copied()
            .unwrap_or(0);
        car.gap = 0.0;
        // the driver looks the same way as before
        car.crew = match &car.crew {
            Crew::Front => Crew::Rear,
            Crew::Rear => Crew::Front,
            other => other.clone(),
        };
    }
    for joint in [start.checked_sub(1), end.checked_sub(1)].into_iter().flatten() {
        coupling::couple_at(cars, joint, library);
    }
}

#[cfg(test)]
mod tests;
