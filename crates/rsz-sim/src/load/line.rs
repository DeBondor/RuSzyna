// SPDX-License-Identifier: MPL-2.0
//! The overhead lines made by types, which newer sceneries have: how they hang, what feeds them. Whoever draws them reads them with the
//! same function, so that the wire which is seen is the one the pantographs touch.

use rsz_scenery::{Entry, Item};
use rsz_text::{Diagnostics, Location, Severity};
use rsz_track::catenary::{Catenary, Plans, Resistances, Supply, Supports, Types};
use rsz_vfs::Vfs;

/// The folder of the tables of the lines.
const TABLES: &str = "data/";
/// The resistances of the lines and of the track.
const POWER: &str = "data/traction_power.txt";

/// The lines of a scenery, put together at the temperature it begins with \[degrees C\]. None for one which has only the older wires,
/// or no wires at all.
pub fn read_line(
    files: &Vfs,
    entries: &[Entry],
    temperature: f64,
    diagnostics: &Diagnostics,
) -> Option<Catenary> {
    let plans = Plans::read(entries, files, diagnostics);
    let mut faults = Vec::new();
    let types = Types::read(files, TABLES, plans.types(), &mut faults);
    let traction = entries
        .iter()
        .filter(|entry| matches!(entry.item, Item::Traction(_)))
        .count();
    let mut supports = Supports::read(files, TABLES);
    if !plans.is_empty() {
        faults.extend(supports.read_parts(files, TABLES));
    }
    let line = Catenary::new(plans, types, supports, traction, temperature, diagnostics);
    if line.spans.is_empty() {
        return None;
    }
    // the older sceneries name their wires after no type, and needn't hear of the tables which aren't there
    for fault in faults {
        diagnostics.report(Severity::Warning, Location::new(TABLES, 0), fault);
    }
    Some(line)
}

/// The current of the lines.
pub(crate) fn supply(files: &Vfs, line: &Catenary, entries: &[Entry], diagnostics: &Diagnostics) -> Supply {
    let resistances = Resistances::read(files, POWER);
    Supply::new(
        line,
        entries.iter().chain(line.entries()),
        resistances,
        diagnostics,
    )
}
