// SPDX-License-Identifier: MPL-2.0
//! Finds what the player did from the records of a black box, one after another.

use std::collections::{HashMap, HashSet, VecDeque};

use rsz_core::glam::Vec3;

use super::log::{DriveLog, Happening, LoggedEvent, MOST_EVENTS, Outcome, Stop, station_name};
use super::trace::TracePoint;
use crate::blackbox::{
    CabDevices, CabEdition, CabFlags, CabSample, Coupling, CouplingFlags, DerailPhase, Derailment, Driver,
    Engine, HornRequest, Look, PassingFlags, Record, SecurityFlags, SignalPassed, Station, StationKind,
    VehicleNo,
};

/// Samples farther apart than this are a gap, not driving \[s\].
const GAP: f64 = 0.5;
/// So much above the limit is free \[km/h\]: a needle can't be read better.
const TOLERANCE: f32 = 5.0;
/// A change of the acceleration above this is a jolt \[m/s3\]: standing passengers lose their balance. A stop from 1.25 m/s2
/// without easing the brakes does it.
const JOLT: f64 = 2.5;
/// A braking above this for a second is hard \[m/s2\]. A full service braking of a train is about 1.
const HARD_BRAKING: f64 = 1.3;
const HARD_BRAKING_TIME: f64 = 1.0;
/// What happens again within this time is one event \[s\].
const QUIET: f64 = 3.0;
/// The brake pipe is emptied below this only by an emergency braking, a full service braking leaves some 3.4 \[bar\] ...
const EMPTY_PIPE: f32 = 2.5;
/// ... and it had been filled above this before.
const FULL_PIPE: f32 = 4.0;
/// An emergency braking so soon after one of the train protection is that one \[s\].
const PROTECTION_TIME: f64 = 10.0;
/// Two vehicles which meet faster than this meet hard \[km/h\].
const HARD_COUPLING: f32 = 5.0;
/// A horn a little before the place counts, and so long after it, besides the time it is to sound \[s\].
const HORN_BEFORE: f64 = 2.0;
const HORN_AFTER: f64 = 8.0;
/// No engine gives more \[kW\]: a figure above it is a fault of the recording.
const MOST_POWER: f32 = 50_000.0;
/// The longest train which is followed.
const LONGEST_TRAIN: usize = 1000;

/// Which event goes on.
#[derive(Clone, Copy, Debug)]
struct Open {
    /// Its place in the list, if it still found one.
    index: Option<usize>,
    /// When it was last so.
    last: f64,
}

/// Follows a drive. Give it every record, in order.
#[derive(Clone, Debug, Default)]
pub struct DriveWatch {
    log: DriveLog,
    /// The name, the type and the number of the train of each vehicle.
    vehicles: HashMap<VehicleNo, [String; 3]>,
    /// The way driven in each vehicle \[km\].
    driven: HashMap<VehicleNo, f64>,
    /// What each coupler holds.
    held: HashMap<(VehicleNo, u8), (VehicleNo, u8)>,
    /// The velocity of each vehicle as it was listed last, and before that \[km/h\].
    velocities: HashMap<VehicleNo, [(f64, Vec3); 2]>,
    /// The names of the signals of the map.
    signals: HashMap<u32, String>,
    sample: Option<CabSample>,
    /// The time and the speed of the last second \[m/s\].
    window: VecDeque<(f64, f64)>,
    /// The time of the recording and the second of the day then.
    clock: (f64, f64),
    train: String,
    timetable: usize,
    /// The vehicle the last timetable is of.
    timetable_of: Option<VehicleNo>,
    /// The timetable and the row of each stop of the log.
    rows: Vec<(usize, u16)>,
    /// The stop the train stands at.
    standing: Option<usize>,
    speeding: Option<Open>,
    jolt: Option<Open>,
    hard_braking: Option<Open>,
    hard_braking_since: Option<f64>,
    pipe_full: bool,
    protection_braked: Option<f64>,
    horn_heard: Option<f64>,
    /// Until when the horn has to sound.
    horns: VecDeque<f64>,
}

impl DriveWatch {
    /// Nothing is driven yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The drive as it is up to now.
    pub fn log(&self) -> DriveLog {
        let mut log = self.log.clone();
        let longest = self
            .driven
            .iter()
            .max_by(|(one, a), (other, b)| a.total_cmp(b).then(other.cmp(one)));
        let vehicle = longest
            .map(|(vehicle, _)| *vehicle)
            .or(self.sample.as_ref().map(|sample| sample.vehicle));
        if let Some([name, kind, train]) = vehicle.and_then(|vehicle| self.vehicles.get(&vehicle)) {
            log.vehicle.clone_from(name);
            log.vehicle_kind.clone_from(kind);
            if log.trains.is_empty() && !train.is_empty() {
                log.trains.push(train.clone());
            }
        }
        log
    }

    /// Takes a record in.
    pub fn take(&mut self, record: &Record) {
        if let Some(time) = record.time() {
            self.log.duration = self.log.duration.max(time);
        }
        match record {
            Record::Info(info) => {
                self.log.scenery = info.scenery.trim_start_matches('$').to_owned();
                self.log.began = finite(info.second_of_day);
                self.clock = (0.0, self.log.began);
            }
            Record::Signal(signal) => {
                self.signals.insert(signal.number.0, signal.name.clone());
            }
            Record::Vehicle(vehicle) => {
                let about = [&vehicle.name, &vehicle.kind, &vehicle.train].map(Clone::clone);
                self.vehicles.insert(vehicle.number, about);
            }
            Record::VehicleRemoved(removed) => {
                for side in 0..2 {
                    self.let_go(removed.vehicle, side);
                }
                self.velocities.remove(&removed.vehicle);
            }
            Record::Clock(clock) => self.clock = (clock.time, finite(clock.second_of_day)),
            Record::Cab(sample) => self.sampled(sample),
            Record::Look(look) => self.looked(look),
            Record::Coupling(coupling) => self.coupled(coupling),
            Record::Timetable(timetable) => {
                self.timetable += 1;
                self.train.clone_from(&timetable.train);
                self.timetable_of = Some(timetable.vehicle);
            }
            Record::Station(station) => self.at_station(station),
            Record::SignalPassed(passed) => self.passed(passed),
            Record::HornRequest(request) => self.asked_for_horn(request),
            Record::Derailment(derailment) => self.derailed(derailment),
            Record::End(_) => {
                self.horns.clear();
                self.log.complete = true;
            }
            _ => {}
        }
    }

    fn second_of_day(&self, time: f64) -> f64 {
        let (then, second) = self.clock;
        (second + time - then).rem_euclid(86_400.0)
    }

    fn way(&self) -> f64 {
        self.log.kilometres + self.log.computer_kilometres
    }

    fn add(&mut self, time: f64, what: Happening) -> Option<usize> {
        if self.log.events.len() >= MOST_EVENTS {
            self.log.events_left_out = self.log.events_left_out.saturating_add(1);
            return None;
        }
        self.log.events.push(LoggedEvent {
            time,
            second_of_day: self.second_of_day(time),
            km: self.way(),
            what,
        });
        Some(self.log.events.len() - 1)
    }

    /// The vehicles coupled into one train with this one.
    fn train_of(&self, vehicle: VehicleNo) -> HashSet<VehicleNo> {
        let mut train = HashSet::from([vehicle]);
        let mut open = vec![vehicle];
        while let Some(vehicle) = open.pop() {
            for side in 0..2 {
                if let Some((other, _)) = self.held.get(&(vehicle, side))
                    && train.len() < LONGEST_TRAIN
                    && train.insert(*other)
                {
                    open.push(*other);
                }
            }
        }
        train
    }

    /// The player drives the train this vehicle is in, at this time. The records of a train name the vehicle at its head, which
    /// needn't be the one the player sits in.
    fn drives(&self, vehicle: VehicleNo, time: f64) -> bool {
        self.sample.as_ref().is_some_and(|sample| {
            sample.driver == Driver::Human
                && time - sample.time <= 1.5
                && self.train_of(sample.vehicle).contains(&vehicle)
        })
    }

    /// Notes the train whose timetable is known as one that was driven. Who only looked into a train did not drive it.
    fn drove(&mut self, vehicle: VehicleNo) {
        let trains = &self.log.trains;
        if self.train.is_empty() || trains.contains(&self.train) || trains.len() >= 100 {
            return;
        }
        let its_own = |of: VehicleNo| self.train_of(vehicle).contains(&of);
        if self.timetable_of.is_some_and(its_own) {
            self.log.trains.push(self.train.clone());
        }
    }

    fn sampled(&mut self, sample: &CabSample) {
        if !sample.speed_kmh.is_finite() {
            return;
        }
        let before = self.sample.replace(sample.clone());
        let step = before.as_ref().map(|before| sample.time - before.time);
        let step = step.filter(|step| *step > 0.0 && *step <= GAP);
        let same = before
            .as_ref()
            .is_some_and(|before| before.vehicle == sample.vehicle);
        let (Some(before), Some(step), true) = (before, step, same) else {
            self.interrupted(sample);
            return;
        };
        let speed = f64::from(sample.speed_kmh.abs());
        let way = (speed + f64::from(before.speed_kmh.abs())) / 2.0 / 3600.0 * step;
        match sample.driver {
            Driver::Human => {
                self.log.kilometres += way;
                *self.driven.entry(sample.vehicle).or_default() += way;
                if speed > 0.5 {
                    self.log.moving_seconds += step;
                    self.drove(sample.vehicle);
                }
                self.log.top_speed_kmh = self.log.top_speed_kmh.max(sample.speed_kmh.abs());
                self.check_energy(sample, step);
                self.check_speed(sample, step);
                self.check_protection(sample, &before);
                self.check_brake_pipe(sample);
                self.check_comfort(sample);
            }
            Driver::Computer => {
                self.log.computer_kilometres += way;
                self.interrupted(sample);
            }
            _ => self.interrupted(sample),
        }
        self.log.trace.add(TracePoint {
            km: self.way(),
            speed_kmh: sample.speed_kmh.abs(),
            limit_kmh: limit(sample),
        });
        self.check_departure(sample);
        self.check_horn(sample);
    }

    /// Nothing goes on from before.
    fn interrupted(&mut self, sample: &CabSample) {
        self.window.clear();
        self.speeding = None;
        self.hard_braking = None;
        self.hard_braking_since = None;
        self.pipe_full = sample.brake_pipe >= FULL_PIPE;
    }

    fn check_energy(&mut self, sample: &CabSample, step: f64) {
        let known =
            sample.edition >= CabEdition::Engine && !matches!(sample.engine, Engine::None | Engine::Steam);
        let power = sample.engine_power.abs();
        if !known || !power.is_finite() || power > MOST_POWER {
            return;
        }
        let energy = f64::from(power) * step / 3600.0;
        // the figure of the original has no sign: the handle of a unit tells that its motors brake
        if sample.integrated_controller < 0.0 {
            self.log.braking_kwh += energy;
        } else {
            *self.log.energy_kwh.get_or_insert(0.0) += energy;
        }
    }

    fn check_speed(&mut self, sample: &CabSample, step: f64) {
        let time = sample.time;
        let over = limit(sample)
            .map(|limit| sample.speed_kmh.abs() - limit)
            .filter(|over| *over > TOLERANCE);
        let Some(over) = over else {
            self.speeding = self.speeding.filter(|open| time - open.last <= QUIET);
            return;
        };
        self.log.speeding_seconds += step;
        let index = match self.speeding {
            Some(open) => open.index,
            None => self.add(
                time,
                Happening::Speeding {
                    most_kmh: 0.0,
                    seconds: 0.0,
                },
            ),
        };
        self.speeding = Some(Open { index, last: time });
        if let Some(Happening::Speeding { most_kmh, seconds }) = self.event(index) {
            *most_kmh = most_kmh.max(over);
            *seconds += step;
        }
    }

    fn event(&mut self, index: Option<usize>) -> Option<&mut Happening> {
        self.log.events.get_mut(index?).map(|event| &mut event.what)
    }

    fn check_protection(&mut self, sample: &CabSample, before: &CabSample) {
        // a braking without a lamp is a protection without power, in a cab which isn't started: nobody's fault
        let braking = |sample: &CabSample| {
            let lamp = sample.security.has(SecurityFlags::VIGILANCE)
                || sample.security.has(SecurityFlags::CAB_SIGNAL);
            sample.security.has(SecurityFlags::BRAKING) && lamp
        };
        let beeping = |sample: &CabSample| {
            sample
                .security
                .has(SecurityFlags::VIGILANCE | SecurityFlags::VIGILANCE_BEEPING)
                || sample.security.has(SecurityFlags::CAB_SIGNAL_BEEPING)
        };
        if beeping(sample) && !beeping(before) {
            self.log.protection_reminders += 1;
        }
        if braking(sample) {
            if !braking(before) {
                self.log.protection_brakings += 1;
                self.add(sample.time, Happening::ProtectionBraking);
            }
            self.protection_braked = Some(sample.time);
        }
    }

    /// The train protection braked a moment ago.
    fn protected(&self, time: f64) -> bool {
        self.protection_braked
            .is_some_and(|braked| time - braked <= PROTECTION_TIME)
    }

    fn check_brake_pipe(&mut self, sample: &CabSample) {
        if sample.brake_pipe >= FULL_PIPE {
            self.pipe_full = true;
        } else if self.pipe_full && sample.brake_pipe < EMPTY_PIPE {
            self.pipe_full = false;
            let others = sample.flags.has(CabFlags::RADIO_STOP) || sample.flags.has(CabFlags::ALARM_CHAIN);
            let speed_kmh = sample.speed_kmh.abs();
            if speed_kmh > 1.0 && !others && !self.protected(sample.time) {
                self.log.emergency_brakings += 1;
                self.add(sample.time, Happening::EmergencyBraking { speed_kmh });
            }
        }
    }

    /// The speeds tell the acceleration, not its own field: that one has the pull of gravity in it.
    fn check_comfort(&mut self, sample: &CabSample) {
        let (time, speed) = (sample.time, f64::from(sample.speed_kmh) / 3.6);
        self.window.push_back((time, speed));
        while self.window.front().is_some_and(|(then, _)| time - then > 1.15) {
            self.window.pop_front();
        }
        let ago = |from: f64, to: f64| {
            let fits = |(then, _): &&(f64, f64)| (from..to).contains(&(time - then));
            self.window.iter().rev().find(fits).copied()
        };
        let (Some((middle, at_middle)), Some((first, at_first))) = (ago(0.45, 0.65), ago(0.95, 1.15)) else {
            return;
        };
        let now = (speed - at_middle) / (time - middle);
        let then = (at_middle - at_first) / (middle - first);
        let jerk = (now - then).abs() / ((time - first) / 2.0);
        let deceleration = -now * if at_middle < 0.0 { -1.0 } else { 1.0 };
        // an emergency braking is counted for itself
        if self.protected(time) || sample.brake_pipe < EMPTY_PIPE {
            self.hard_braking = None;
            self.hard_braking_since = None;
            return;
        }
        if jerk > JOLT {
            let index = match self.jolt.filter(|open| time - open.last <= QUIET) {
                Some(open) => open.index,
                None => {
                    self.log.jolts += 1;
                    self.add(time, Happening::Jolt { jerk: 0.0 })
                }
            };
            self.jolt = Some(Open { index, last: time });
            if let Some(Happening::Jolt { jerk: most }) = self.event(index) {
                *most = most.max(jerk as f32);
            }
        }
        if deceleration <= HARD_BRAKING {
            self.hard_braking_since = None;
            self.hard_braking = self.hard_braking.filter(|open| time - open.last <= QUIET);
            return;
        }
        let since = *self.hard_braking_since.get_or_insert(time);
        if time - since < HARD_BRAKING_TIME {
            return;
        }
        let index = match self.hard_braking {
            Some(open) => open.index,
            None => {
                self.log.hard_brakings += 1;
                self.add(time, Happening::HardBraking { deceleration: 0.0 })
            }
        };
        self.hard_braking = Some(Open { index, last: time });
        if let Some(Happening::HardBraking { deceleration: most }) = self.event(index) {
            *most = most.max(deceleration as f32);
        }
    }

    fn looked(&mut self, look: &Look) {
        for state in &look.vehicles {
            let (sin, cos) = state.heading.sin_cos();
            let now = (look.time, Vec3::new(sin, 0.0, cos) * state.speed_kmh);
            let known = self.velocities.entry(state.vehicle).or_insert([now; 2]);
            let [last, _] = *known;
            *known = [now, last];
        }
    }

    fn let_go(&mut self, vehicle: VehicleNo, side: u8) {
        if let Some(other) = self.held.remove(&(vehicle, side)) {
            self.held.remove(&other);
        }
    }

    fn coupled(&mut self, coupling: &Coupling) {
        let one = (coupling.vehicle, coupling.side);
        self.let_go(one.0, one.1);
        let Some(other) = coupling
            .other
            .filter(|_| coupling.flags.has(CouplingFlags::COUPLER))
        else {
            return;
        };
        let there = (other, coupling.other_side);
        self.let_go(there.0, there.1);
        self.held.insert(one, there);
        self.held.insert(there, one);
        let new =
            !coupling.previous_flags.has(CouplingFlags::COUPLER) || coupling.previous_other != coupling.other;
        // those at the beginning are what the trains were made of
        if !new || coupling.time <= 0.01 || !self.drives(other, coupling.time) {
            return;
        }
        // the look which sees the coupling lists the vehicles as they are after it
        let before = |vehicle: VehicleNo| {
            let states = self.velocities.get(&vehicle)?;
            states
                .iter()
                .find(|(time, _)| *time < coupling.time - 0.01)
                .map(|(_, velocity)| *velocity)
        };
        let (Some(mine), Some(theirs)) = (before(coupling.vehicle), before(other)) else {
            return;
        };
        let speed_kmh = mine.distance(theirs);
        if speed_kmh > HARD_COUPLING {
            self.log.hard_couplings += 1;
            self.add(coupling.time, Happening::HardCoupling { speed_kmh });
        }
    }

    fn passed(&mut self, passed: &SignalPassed) {
        // the stop of the automatic block may be passed slowly, and has no mark of a signal passed at stop
        let free =
            passed.flags.has(PassingFlags::AUTOMATIC_BLOCK) || !passed.flags.has(PassingFlags::AT_STOP);
        if free || !self.drives(passed.vehicle, passed.time) {
            return;
        }
        let name = passed
            .signal
            .and_then(|signal| self.signals.get(&signal.0))
            .filter(|name| !name.is_empty());
        let signal = name.unwrap_or(&passed.event).clone();
        self.log.signals_passed += 1;
        self.add(passed.time, Happening::SignalPassed { signal });
    }

    fn derailed(&mut self, derailment: &Derailment) {
        let off = matches!(derailment.phase, DerailPhase::Derailed | DerailPhase::LeftTrack);
        if off && !self.log.derailed && self.drives(derailment.vehicle, derailment.time) {
            self.log.derailed = true;
            let speed_kmh = derailment.speed_kmh.abs();
            self.add(derailment.time, Happening::Derailed { speed_kmh });
        }
    }

    fn at_station(&mut self, station: &Station) {
        if !self.drives(station.vehicle, station.time) {
            return;
        }
        let row = (self.timetable, station.row);
        let known = self.rows.iter().rposition(|known| *known == row);
        let name = station_name(&station.station);
        let planned = |minutes: Option<f32>| {
            minutes
                .map(|minutes| f64::from(minutes) * 60.0)
                .filter(|time| time.is_finite())
        };
        let mut stop = Stop {
            train: self.train.clone(),
            station: name.clone(),
            outcome: Outcome::Stopped,
            planned_arrival: planned(station.arrival),
            planned_departure: planned(station.departure),
            arrived: None,
            departed: None,
            short_of_stop: None,
        };
        match (
            station.kind,
            known.and_then(|index| self.log.stops.get_mut(index)),
        ) {
            (StationKind::Stopped, None) => {
                stop.arrived = Some(self.second_of_day(station.time));
                stop.short_of_stop =
                    Some(station.distance - station.stop_at).filter(|metres| metres.is_finite());
            }
            (StationKind::Missed, Some(stop)) => {
                if stop.outcome == Outcome::Stopped {
                    stop.outcome = Outcome::LeftEarly;
                    self.add(station.time, Happening::LeftEarly { station: name });
                }
                return;
            }
            (StationKind::Missed, None) => {
                stop.outcome = Outcome::Missed;
                self.add(station.time, Happening::MissedStop { station: name });
            }
            _ => return,
        }
        if self.log.stops.len() < 10_000 {
            self.standing = (stop.outcome == Outcome::Stopped).then_some(self.log.stops.len());
            self.log.stops.push(stop);
            self.rows.push(row);
        }
    }

    fn check_departure(&mut self, sample: &CabSample) {
        if sample.speed_kmh.abs() <= 2.0 {
            return;
        }
        let now = self.second_of_day(sample.time);
        if let Some(stop) = self
            .standing
            .take()
            .and_then(|index| self.log.stops.get_mut(index))
        {
            stop.departed = Some(now);
        }
    }

    fn asked_for_horn(&mut self, request: &HornRequest) {
        if !self.drives(request.vehicle, request.time)
            || !request.duration.is_finite()
            || self.horns.len() >= 100
        {
            return;
        }
        self.log.horns_asked += 1;
        if self
            .horn_heard
            .is_none_or(|heard| request.time - heard > HORN_BEFORE)
        {
            let duration = f64::from(request.duration).clamp(1.0, 60.0);
            self.horns.push_back(request.time + duration + HORN_AFTER);
        }
    }

    fn check_horn(&mut self, sample: &CabSample) {
        if sample.devices.has(CabDevices::HORN) {
            self.horn_heard = Some(sample.time);
            self.horns.clear();
        }
        while self.horns.front().is_some_and(|until| sample.time > *until) {
            self.horns.pop_front();
            self.log.horns_missed += 1;
            self.add(sample.time, Happening::NoHorn);
        }
    }
}

/// The limit which holds for the train: that of the track or of the timetable, whichever is lower.
fn limit(sample: &CabSample) -> Option<f32> {
    let computer = &sample.computer;
    let limits = [computer.track_limit_kmh, computer.timetable_limit_kmh];
    // 0 is a track which is closed or not measured, not a speed
    let limits = limits.into_iter().flatten().filter(|limit| *limit > 0.0);
    limits
        .min_by(f32::total_cmp)
        .filter(|_| sample.flags.has(CabFlags::COMPUTER_VALID))
}

fn finite(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}
