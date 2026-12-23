// SPDX-License-Identifier: MPL-2.0
//! A whole recording in memory, for a map which plays it back and for the checks of test runs.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::Path;

use super::read::{Fault, Item, RecordReader};
use super::{
    CabSample, Camera, Clock, Command, Coupling, Derailment, DriverChange, HornPoint, HornRequest, Info,
    PlayerVehicle, Record, Signal, SignalAspect, SignalNo, SignalPassed, Station, StopPoint, SwitchState,
    Timetable, Track, Vehicle, VehicleNo, VehicleState,
};

/// Between two samples farther apart than this the player's train isn't known \[s\].
const GAP: f64 = 1.0;

/// What a black box holds, as far as it was read. The lists are in the order of the file, which is that of the time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    /// What was recorded.
    pub info: Option<Info>,
    /// The tracks; the two ways of a switch have one number.
    pub tracks: Vec<Track>,
    /// The signals.
    pub signals: Vec<Signal>,
    /// The stop points.
    pub stop_points: Vec<StopPoint>,
    /// The horn points.
    pub horn_points: Vec<HornPoint>,
    /// The vehicles, also those which are gone.
    pub vehicles: BTreeMap<VehicleNo, Vehicle>,
    /// When vehicles were taken away.
    pub removed: HashMap<VehicleNo, f64>,
    /// The samples of the player's train.
    pub cab: Vec<CabSample>,
    /// Where each vehicle was, whenever it was listed.
    pub states: HashMap<VehicleNo, Vec<(f64, VehicleState)>>,
    /// The switches.
    pub switches: HashMap<u32, Vec<SwitchState>>,
    /// What the signals told.
    pub aspects: HashMap<SignalNo, Vec<SignalAspect>>,
    /// The timetables the player had.
    pub timetables: Vec<Timetable>,
    /// Trains at stations.
    pub stations: Vec<Station>,
    /// The commands of the player.
    pub commands: Vec<Command>,
    /// Who took over.
    pub driver_changes: Vec<DriverChange>,
    /// The signals passed.
    pub signals_passed: Vec<SignalPassed>,
    /// Where the player was.
    pub player: Vec<PlayerVehicle>,
    /// The time of day.
    pub clocks: Vec<Clock>,
    /// The horn asked for.
    pub horn_requests: Vec<HornRequest>,
    /// The couplings.
    pub couplings: Vec<Coupling>,
    /// The derailments.
    pub derailments: Vec<Derailment>,
    /// Where the player looked from.
    pub cameras: Vec<Camera>,
    /// The time of the last look around.
    pub last_look: f64,
    /// The latest time there is.
    pub duration: f64,
    /// The end was written: the recording wasn't cut short.
    pub complete: bool,
    /// Records of kinds of a later version.
    pub unknown: usize,
    /// Records which are too short.
    pub malformed: usize,
    offset: u64,
}

/// The last one at or before the time.
fn last_at<T>(list: &[T], time: f64, time_of: impl Fn(&T) -> f64) -> Option<(usize, &T)> {
    let index = list.partition_point(|one| time_of(one) <= time).checked_sub(1)?;
    list.get(index).map(|one| (index, one))
}

impl Recording {
    /// Reads a file.
    pub fn read(path: &Path) -> Result<Self, Fault> {
        let mut recording = Self::default();
        recording.read_more(path)?;
        Ok(recording)
    }

    /// Reads what was added to the file since the last time, for a session which is still going on, and tells how many records
    /// came.
    pub fn read_more(&mut self, path: &Path) -> Result<usize, Fault> {
        let mut file = File::open(path)?;
        let mut reader = if self.offset == 0 {
            match RecordReader::new(BufReader::new(file))? {
                Some(reader) => reader,
                None => return Ok(0),
            }
        } else {
            file.seek(SeekFrom::Start(self.offset))?;
            RecordReader::from_offset(BufReader::new(file), self.offset)
        };
        let mut count = 0;
        loop {
            // what came before a fault is kept
            let item = reader.next_item();
            self.offset = reader.offset();
            let Some(item) = item? else {
                return Ok(count);
            };
            count += 1;
            match item {
                Item::Record(record) => self.take(record),
                Item::Unknown { .. } => self.unknown += 1,
                Item::Malformed { .. } => self.malformed += 1,
            }
        }
    }

    /// Adds a record.
    pub fn take(&mut self, record: Record) {
        if let Some(time) = record.time() {
            self.duration = self.duration.max(time);
        }
        match record {
            Record::Info(info) => self.info = Some(info),
            Record::Track(track) => self.tracks.push(track),
            Record::Signal(signal) => self.signals.push(signal),
            Record::StopPoint(point) => self.stop_points.push(point),
            Record::HornPoint(point) => self.horn_points.push(point),
            Record::Vehicle(vehicle) => {
                self.vehicles.insert(vehicle.number, vehicle);
            }
            Record::VehicleRemoved(removed) => {
                self.removed.insert(removed.vehicle, removed.time);
            }
            Record::Cab(sample) => self.cab.push(sample),
            Record::Look(look) => {
                self.last_look = look.time;
                for state in look.vehicles {
                    self.states
                        .entry(state.vehicle)
                        .or_default()
                        .push((look.time, state));
                }
            }
            Record::SwitchState(state) => self.switches.entry(state.track).or_default().push(state),
            Record::SignalAspect(aspect) => self.aspects.entry(aspect.signal).or_default().push(aspect),
            Record::Timetable(timetable) => self.timetables.push(timetable),
            Record::Camera(camera) => self.cameras.push(camera),
            Record::Command(command) => self.commands.push(command),
            Record::DriverChange(change) => self.driver_changes.push(change),
            Record::SignalPassed(passed) => self.signals_passed.push(passed),
            Record::PlayerVehicle(player) => self.player.push(player),
            Record::Clock(clock) => self.clocks.push(clock),
            Record::Station(station) => self.stations.push(station),
            Record::HornRequest(request) => self.horn_requests.push(request),
            Record::Coupling(coupling) => self.couplings.push(coupling),
            Record::Derailment(derailment) => self.derailments.push(derailment),
            Record::End(_) => self.complete = true,
        }
    }

    /// The number of the vehicle with this name, whatever the case of its letters.
    pub fn vehicle_named(&self, name: &str) -> Option<VehicleNo> {
        let name = name.to_lowercase();
        // of two with one name the later one, as the runner of the original has it
        let mut vehicles = self.vehicles.values().rev();
        vehicles
            .find(|vehicle| vehicle.name.to_lowercase() == name)
            .map(|vehicle| vehicle.number)
    }

    /// The sample of the player's train at or before the time.
    pub fn cab_at(&self, time: f64) -> Option<&CabSample> {
        last_at(&self.cab, time, |sample| sample.time)
            .map(|(_, sample)| sample)
            .filter(|sample| time - sample.time <= GAP)
    }

    /// The second of the day at the time.
    pub fn second_of_day_at(&self, time: f64) -> f64 {
        let (then, second) = match last_at(&self.clocks, time, |clock| clock.time) {
            Some((_, clock)) => (clock.time, clock.second_of_day),
            None => (0.0, self.info.as_ref().map_or(0.0, |info| info.second_of_day)),
        };
        (second + time - then).rem_euclid(86_400.0)
    }

    /// The way a switch was set to at the time.
    pub fn switch_at(&self, track: u32, time: f64) -> Option<u8> {
        let states = self.switches.get(&track)?;
        last_at(states, time, |state| state.time).map(|(_, state)| state.way)
    }

    /// What a signal told at the time.
    pub fn aspect_at(&self, signal: SignalNo, time: f64) -> Option<&SignalAspect> {
        let aspects = self.aspects.get(&signal)?;
        last_at(aspects, time, |aspect| aspect.time).map(|(_, aspect)| aspect)
    }

    /// Where every vehicle was at the time. A vehicle is listed only when it moved, so between two listings far apart it stood
    /// at the first place until the look before the second one.
    pub fn vehicles_at(&self, time: f64) -> Vec<VehicleState> {
        let interval = self
            .info
            .as_ref()
            .map(|info| f64::from(info.look_interval))
            .filter(|interval| *interval > 0.0);
        let interval = interval.unwrap_or(1.0);
        let mut found: Vec<_> = self
            .states
            .iter()
            .filter(|(vehicle, _)| self.removed.get(vehicle).is_none_or(|removed| *removed > time))
            .filter_map(|(_, states)| {
                let (index, (then, state)) = last_at(states, time, |(time, _)| *time)?;
                let Some((next_time, next)) = states.get(index + 1) else {
                    return Some(state.clone());
                };
                let from = then.max(next_time - interval * 1.5);
                let share = ((time - from) / (next_time - from).max(1e-9)).clamp(0.0, 1.0) as f32;
                Some(between(state, next, share))
            })
            .collect();
        found.sort_by_key(|state| state.vehicle);
        found
    }
}

/// A state between two others, `share` of the way to the second one.
fn between(first: &VehicleState, second: &VehicleState, share: f32) -> VehicleState {
    use std::f32::consts::{PI, TAU};
    let turn = (second.heading - first.heading + PI).rem_euclid(TAU) - PI;
    VehicleState {
        vehicle: first.vehicle,
        position: first.position.lerp(second.position, share),
        heading: first.heading + turn * share,
        speed_kmh: first.speed_kmh + (second.speed_kmh - first.speed_kmh) * share,
        driver: if share < 0.5 { first.driver } else { second.driver },
    }
}
