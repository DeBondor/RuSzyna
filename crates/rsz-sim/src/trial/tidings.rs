// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/movement.cpp, vehicle/dynamic/{vehicletable,roadcontacts}.cpp, world/{Track,TrackBuckle,bufferstops,catenary_scene}.cpp, vehicle/ai/{orders,routescan}.cpp, vehicle/aipower.cpp, physics/derailment.cpp, simulation/simulationsnapshotworld.cpp, utilities/datanumber.h, audio/audio.cpp
//! What the simulation found and what it tells of switches, tracks and drivers, in the words of the log of the original.
//!
//! Every line here follows from something the simulation knows or did; where it knows less than the original, the line is shorter.

use std::collections::{BTreeMap, BTreeSet};

use rsz_ai::Told;
use rsz_core::{End, TrackId, VehicleId};
use rsz_dynamics::derailment::trusted_speed;
use rsz_physics::settings::{BufferStops, CollisionModel};
use rsz_text::{Diagnostic, Severity};
use rsz_track::buckle::Lobes;
use rsz_vehicle::world::tidings::end_name;
use rsz_vehicle::world::{PastFork, Tiding};
use rsz_vehicle_def::mmd::Mmd;
use rsz_vehicle_def::sound::SoundDef;
use rsz_vfs::Vfs;

use crate::happening::Happening;
use crate::load::Content;
use crate::sim::Simulation;

/// The bit of `debuglog` with which each buffer stop is listed.
pub(super) const LISTS_TRACKS: u32 = 4;
/// The bit of `debuglog` with which the drivers tell which tracks they look over.
pub(super) const TELLS_ROUTES: u32 = 8;
/// What made a track end a buffer stop, where the scenery says so.
const MARKED: &str = "the attribute";
/// The endings of recordings, in the order they are looked for.
const RECORDINGS: [&str; 5] = ["ogg", "flac", "wav", "opus", "mp3"];

/// What was told once and isn't told again.
#[derive(Default)]
pub(super) struct Once {
    refused: BTreeSet<TrackId>,
    loose: BTreeSet<TrackId>,
}

fn name_of(simulation: &Simulation, id: VehicleId) -> &str {
    let vehicle = simulation.vehicles().vehicle(id);
    vehicle.map_or("(none)", |vehicle| vehicle.name())
}

fn track_name(simulation: &Simulation, track: TrackId) -> &str {
    let track = simulation.network().track(track);
    track.and_then(|track| track.name.as_deref()).unwrap_or("(none)")
}

/// The words between the name of a switch and that of the vehicle on it.
fn under(run_through: bool) -> &'static str {
    if run_through {
        "\", run through before, under "
    } else {
        "\" thrown under "
    }
}

impl Once {
    /// What the tracks and the vehicles on them tell.
    pub fn say(&mut self, simulation: &Simulation, happening: &Happening) -> Option<String> {
        match happening {
            Happening::Tiding(vehicle, tiding) => self.tiding(simulation, *vehicle, tiding),
            Happening::SwitchRefused { track, refused } => {
                let name = track_name(simulation, *track);
                self.refused.insert(*track).then(|| {
                    if *refused {
                        format!("switch {name} was run through: out of use until checked, its throws refused")
                    } else {
                        format!(
                            "derailment monitor: switch {name} was run through, physics.derailment new refuses its throws"
                        )
                    }
                })
            }
            Happening::Buckled {
                track,
                buckle,
                by_heat,
                event,
            } => {
                let program = simulation.events().program();
                let cause = match event.and_then(|event| program.event_name(event)) {
                    Some(event) => format!("event {event}"),
                    None if *by_heat => "the heat".to_owned(),
                    None => "a script".to_owned(),
                };
                Some(buckled(track_name(simulation, *track), buckle.as_ref(), &cause))
            }
            _ => None,
        }
    }

    fn tiding(&mut self, simulation: &Simulation, vehicle: VehicleId, tiding: &Tiding) -> Option<String> {
        let own = name_of(simulation, vehicle);
        Some(match *tiding {
            Tiding::BogiesForked {
                switch,
                run_through,
                trailing,
                way,
                ahead,
            } => format!(
                "Switch \"{}{}{own}: running forked, its {} bogie took way {way}, the {} one way {ahead}",
                track_name(simulation, switch),
                under(run_through),
                end_name(trailing),
                end_name(trailing.other())
            ),
            Tiding::CoupledForked {
                switch,
                run_through,
                end,
                other,
                way,
                ahead,
            } => format!(
                "Switch \"{}{}{own}: running forked, it took way {way}, {} coupled at its {} way {ahead}",
                track_name(simulation, switch),
                under(run_through),
                name_of(simulation, other),
                end_name(end)
            ),
            Tiding::LooseBlades {
                switch,
                over,
                gave_way,
            } => {
                let name = track_name(simulation, switch);
                if gave_way {
                    format!(
                        "Switch \"{name}\", run through before, gave way under {own} running onto it from its points: its blades pushed \
                         over to way {over}"
                    )
                } else if self.loose.insert(switch) {
                    format!(
                        "derailment monitor: {own} ran onto switch \"{name}\" from its points, run through before: physics.derailment new \
                         pushes its loose blades over to way {over} under it, its axles after the first one run forked"
                    )
                } else {
                    return None;
                }
            }
            Tiding::PastFork { switch, fork, speed } => {
                let other = PastFork::other(&fork).map_or("", |other| name_of(simulation, other));
                let why = fork.describe(track_name(simulation, switch), other, speed);
                format!("derailment monitor: {own} derailed running forked, {why}")
            }
            Tiding::Parted { other, depth } => format!(
                "{} {own} and {} no longer in contact, overlapped by up to {depth:.2} m",
                if acts(simulation) {
                    "road collision:"
                } else {
                    "road collision monitor:"
                },
                name_of(simulation, other)
            ),
        })
    }
}

fn acts(simulation: &Simulation) -> bool {
    simulation.rules().physics.collisions == CollisionModel::Physical
}

/// A track which buckled, or was straightened again.
fn buckled(track: &str, buckle: Option<&Lobes>, cause: &str) -> String {
    let Some(lobes) = buckle.filter(|lobes| lobes.active()) else {
        return format!("Track \"{track}\" straightened ({cause})");
    };
    format!(
        "Track \"{track}\" buckled ({cause}): {:.0} mm to the {} at {:.1} m, main lobe {:.1} m, curvature up to 1/{:.0} m",
        (1000.0 * lobes.amplitude).abs(),
        if lobes.amplitude > 0.0 { "right" } else { "left" },
        lobes.centre,
        lobes.length,
        1.0 / lobes.peak_bend()
    )
}

/// What a driver tells, which the log of the original has as well.
pub(super) fn driver(simulation: &Simulation, by: VehicleId, told: &Told) -> Option<String> {
    let own = name_of(simulation, by);
    Some(match told {
        Told::PowerStall { wire } => {
            let place = simulation.vehicles().vehicle(by)?.state.frame.position;
            format!(
                "AI [{own}]: can't start, {} (at {:.2}, {:.2}, {:.2}); it waits for the voltage",
                if *wire {
                    "no voltage in the overhead wire at its raised pantographs"
                } else {
                    "no overhead wire above its raised pantographs"
                },
                place.x,
                place.y,
                place.z
            )
        }
        Told::Uncoupled => format!("Uncoupling [{own}]: uncoupled"),
        Told::SwitchThrown(track) if simulation.rules().drivers.tells_route => format!(
            "Speed table for {own} detected switch change at {} (generating fresh trace)",
            track_name(simulation, *track)
        ),
        Told::Traced(track) => format!(
            "Speed table for {own} tracing through track {}",
            track_name(simulation, *track)
        ),
        _ => return None,
    })
}

/// What the criteria of derailment say of a vehicle which stays on the rails. `what` goes before it: `held`, or what the monitor sees.
pub(super) fn criteria(simulation: &Simulation, id: VehicleId, what: &str, numbers: &[f64]) -> String {
    let world = simulation.vehicles();
    let body = world.fleet().vehicle(id);
    let track = body.and_then(|body| body.state.derailment.reported_track.flatten());
    let name = track.map_or("(none)", |track| track_name(simulation, track));
    let limit = track.map_or(-1.0, |track| simulation.network().velocity(track));
    let at = |place: usize| numbers.get(place).copied().unwrap_or_default();
    let report = format!(
        "at {:.0} km/h on track {name}, curve radius {:.0} m, cant {:.0} mm: lateral acceleration {:.2} m/s2, wheel unloading {:.2}, Y/Q \
         {:.2}",
        at(0),
        at(1),
        at(2),
        at(3),
        at(4),
        at(5)
    );
    let own = name_of(simulation, id);
    if what.is_empty() {
        let trusted = trusted_speed(limit).unwrap_or_default();
        format!(
            "derailment monitor: data: {own} held on the rails on track {name} under its trusted speed of {trusted:.0} km/h (speed limit \
             {limit:.0} km/h, too high for the curve: a defect of the scenery): {report}"
        )
    } else {
        format!("derailment monitor: {own} {what} {report}")
    }
}

/// What the scenery is found to have as the run begins.
pub(super) fn scene(simulation: &Simulation, content: &Content, debug_log: u32) -> Vec<String> {
    let mut lines = Vec::new();
    lines.extend(content.report.faults.iter().filter_map(bad_data));
    lines.extend(catenary(content));
    let world = simulation.vehicles();
    let physics = &simulation.rules().physics;
    let stops = world.fleet().buffer_stops();
    if physics.buffer_stops != BufferStops::Off && !stops.is_empty() {
        if debug_log & LISTS_TRACKS != 0 {
            lines.extend(stops.iter().map(|stop| {
                format!(
                    "bufferstop: {} end {}: {}, by {}, its face {:.2} m before the end",
                    stop.track,
                    stop.end + 1,
                    stop.stop.kind.name(),
                    stop.source,
                    stop.stop.setback
                )
            }));
        }
        let marked = stops.iter().filter(|stop| stop.source == MARKED).count();
        lines.push(format!(
            "bufferstop: {} buffer stops, {marked} marked on their tracks, {} by the models at the ends",
            stops.len(),
            stops.len() - marked
        ));
    }
    if physics.collisions != CollisionModel::Old {
        if physics.flank_collisions {
            lines.push(format!(
                "flank contacts: the fouling zones of {} switches",
                world.flank_zones().len()
            ));
        }
        if physics.road_collisions {
            let (rails, roads) = world.road_zones().counts();
            lines.push(format!(
                "road collisions: the crossing zones of {rails} level crossings and {roads} crossings of roads"
            ));
        }
    }
    lines.extend(recordings(simulation, &content.files));
    lines
}

/// A suspension of the newer lines is whole when it says where its wires go, or when the model and the wires it names are there
/// (`catenary_scene_resolve`).
fn catenary(content: &Content) -> Option<String> {
    let line = content.line.as_ref()?;
    let whole = |held: &rsz_track::catenary::scene::Held| {
        let entry = &held.entry;
        let is_wire = |name: &String| content.wires.find(name).is_some();
        entry.at.is_some()
            || content.model_names.contains_key(entry.support.as_str())
                && entry.holds.iter().flatten().all(is_wire)
    };
    let linked = line.suspensions.iter().filter(|held| whole(held)).count();
    Some(format!(
        "Catenary: {linked} of {} suspension(s) linked to supports and traction pieces",
        line.suspensions.len()
    ))
}

/// The recordings of the vehicles, each once, as they are looked for where the game looks for them. One which isn't there isn't told
/// here: the check of the content has it.
fn recordings(simulation: &Simulation, files: &Vfs) -> Vec<String> {
    let mut found = BTreeSet::new();
    for vehicle in simulation.vehicles().vehicles() {
        let mmd = &vehicle.stock.mmd;
        for name in sounds(mmd).flat_map(SoundDef::files) {
            found.extend(recording(files, &mmd.folder, name));
        }
    }
    found
        .into_iter()
        .map(|file| format!("sound: loading file: {file}"))
        .collect()
}

fn sounds(mmd: &Mmd) -> impl Iterator<Item = &SoundDef> {
    let devices = mmd.sounds.devices.values().map(|device| &device.sound);
    let clatter = mmd.sounds.wheel_clatter.iter().map(|clatter| &clatter.sound);
    devices.chain(clatter).chain(mmd.cab_sounds.values())
}

/// The path of a recording: beside the vehicle, by its whole path, or among the sounds of the game.
fn recording(files: &Vfs, folder: &str, name: &str) -> Option<String> {
    let name = name.replace('\\', "/").to_lowercase();
    let name = name.trim_start_matches('/');
    let dot = name.rfind('.').filter(|dot| !name[*dot..].contains('/'));
    let name = &name[..dot.unwrap_or(name.len())];
    if name.is_empty() {
        return None;
    }
    let whole = name.contains('/').then(|| name.to_owned());
    [
        Some(format!("{folder}{name}")),
        whole,
        Some(format!("sounds/{name}")),
    ]
    .into_iter()
    .flatten()
    .find_map(|path| {
        let with = |ending: &&str| format!("{path}.{ending}");
        RECORDINGS
            .iter()
            .map(with)
            .find(|path| files.find(path).is_some())
    })
}

/// A fault of the content which is a word where a number belongs, as the original has it (`data_number::read_or`).
fn bad_data(fault: &Diagnostic) -> Option<String> {
    if fault.severity == Severity::Info {
        return None;
    }
    let place = format!("file \"{}\" (line {})", fault.at.file, fault.at.line);
    let quoted = |text: &str| text.split('"').nth(1).map(str::to_owned);
    if let Some(key) = fault
        .message
        .strip_suffix("` has no number to read; it is left out")
    {
        let key = key.trim_start_matches('`');
        return Some(format!(
            "Bad data: the key \"{key}\" in {place} has no number to read, the entry is left out"
        ));
    }
    if fault.message.starts_with("expected the colour of a light as") {
        let word = quoted(&fault.message)?;
        return Some(format!(
            "Bad data: the colour of a light \"{word}\" in {place} isn't a number, the light keeps its colour"
        ));
    }
    let (what, found) = fault
        .message
        .strip_prefix("expected a number for ")?
        .split_once(", found \"")?;
    let word = found.trim_end_matches('"');
    Some(format!(
        "Bad data: {what} \"{word}\" in {place} isn't a number, 0 used instead"
    ))
}

/// Which ends are coupled, by the names of the vehicles, with the kind of the coupling.
type Links = BTreeMap<(String, String), i32>;

fn links(simulation: &Simulation) -> Links {
    let world = simulation.vehicles();
    let mut links = Links::new();
    for vehicle in world.vehicles() {
        let Some(body) = world.fleet().vehicle(vehicle.id()) else {
            continue;
        };
        for end in End::BOTH {
            let coupler = &body.state.couplers[end];
            let Some(other) = coupler.coupled else { continue };
            let mut ends = [
                format!("{} {}", vehicle.name(), end_name(end)),
                format!("{} {}", name_of(simulation, other.vehicle), end_name(other.end)),
            ];
            ends.sort();
            links.insert(ends.into(), coupler.couplings.0 as i32);
        }
    }
    links
}

/// What a snapshot has coupled otherwise than the scenery makes its trains (`report_couplings`); none if it is the same.
pub(super) fn couplings(made: &Simulation, restored: &Simulation) -> Option<String> {
    let (made, now) = (links(made), links(restored));
    let parted = made.keys().filter(|ends| !now.contains_key(*ends)).count();
    let joined = now.keys().filter(|ends| !made.contains_key(*ends)).count();
    let changed = now
        .iter()
        .filter(|(ends, kind)| made.get(*ends).is_some_and(|before| before != *kind))
        .count();
    (parted + joined + changed > 0)
        .then(|| format!("couplings: {parted} parted, {joined} joined, {changed} changed"))
}

#[cfg(test)]
mod tests {
    use rsz_text::Location;

    use super::*;

    fn fault(message: &str) -> Diagnostic {
        Diagnostic {
            severity: Severity::Error,
            at: Location::new("scenery/a.scn", 12),
            message: message.to_owned(),
            phrase: None,
            included_from: Vec::new(),
            count: 1,
        }
    }

    #[test]
    fn a_word_for_a_number_reads_as_in_the_original() {
        let said = |message| bad_data(&fault(message));
        assert_eq!(
            said("`pitch-:` has no number to read; it is left out").unwrap(),
            "Bad data: the key \"pitch-:\" in file \"scenery/a.scn\" (line 12) has no number to read, the entry is left out"
        );
        assert_eq!(
            said("expected a number for the state of a light, found \"half\"").unwrap(),
            "Bad data: the state of a light \"half\" in file \"scenery/a.scn\" (line 12) isn't a number, 0 used instead"
        );
        assert!(
            said("expected the colour of a light as RRGGBB, found \"green\"")
                .unwrap()
                .starts_with("Bad data: the colour of a light \"green\" in file")
        );
        assert_eq!(said("the track has no end"), None);
    }

    #[test]
    fn a_buckle_is_told_with_its_side_and_its_shape() {
        let lobes = Lobes {
            amplitude: -0.6,
            length: 8.0,
            centre: 50.0,
        };
        let said = buckled("t", Some(&lobes), "event hot");
        assert!(
            said.starts_with("Track \"t\" buckled (event hot): 600 mm to the left at 50.0 m, main lobe 8.0 m, curvature up to 1/"),
            "{said}"
        );
        assert_eq!(
            buckled("t", None, "event cold"),
            "Track \"t\" straightened (event cold)"
        );
    }
}
