// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/timetableflags.cpp
//! How a train is served, for the driver to know: trams and underground trains have no conductor and no brake test.

use serde::{Deserialize, Serialize};

/// What a timetable says about the service. What it leaves out is up to the vehicles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceFlags {
    /// `drzwi_centralne`: the driver opens all the doors, also those the passengers could open.
    pub central_doors: Option<bool>,
    /// `stopien`: the doorsteps are put out before the doors open.
    pub doorstep: Option<bool>,
    /// `kierownik`: there is a conductor, who gives the signal to go.
    pub conductor: Option<bool>,
    /// `proba_hamulca`: the driver tries the brakes on the way.
    pub brake_test: Option<bool>,
}

impl ServiceFlags {
    /// Whether the timetable says nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Reads one entry, `key=value` with `tak`, `nie`, `1` or `0`. False if it isn't a flag. A flag with another value is
    /// reported and changes nothing.
    pub(super) fn read(&mut self, entry: &str, report: &mut dyn FnMut(String)) -> bool {
        let Some((key, value)) = entry.split_once('=') else {
            return false;
        };
        let key = key.to_ascii_lowercase();
        let flag = match key.as_str() {
            "drzwi_centralne" => &mut self.central_doors,
            "stopien" => &mut self.doorstep,
            "kierownik" => &mut self.conductor,
            "proba_hamulca" => &mut self.brake_test,
            _ => return false,
        };
        match value.to_ascii_lowercase().as_str() {
            "tak" | "1" => *flag = Some(true),
            "nie" | "0" => *flag = Some(false),
            _ => report(format!(
                "unknown value of {key} in \"{entry}\", expected tak or nie"
            )),
        }
        true
    }

    /// Takes the flags out of what a station has. Gives the rest of the list.
    pub(super) fn take_from(&mut self, ware: &str, report: &mut dyn FnMut(String)) -> String {
        if !ware.contains('=') {
            return ware.to_owned();
        }
        let mut rest = String::new();
        for entry in ware.split(',') {
            if self.read(entry, report) {
                continue;
            }
            if entry.contains('=') {
                report(format!("unknown flag \"{entry}\" in station ware \"{ware}\""));
            }
            if !rest.is_empty() {
                rest.push(',');
            }
            rest.push_str(entry);
        }
        rest
    }
}
