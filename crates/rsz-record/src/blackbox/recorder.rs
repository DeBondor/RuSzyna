// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/blackboxrecorder.cpp
//! Decides what is written of a session and when: the player's train often, everything else only when it changed.

use std::collections::HashMap;

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{MemCellId, TrackId, VehicleId};
use rsz_dynamics::derailment::{Notice, Reason};

use super::flags::{CameraMode, CouplingFlags, DerailCause, DerailPhase, Driver, TrackKind};
use super::view::Ways;
pub use super::view::{
    Coupled, Due, Map, MapSignal, MapTrack, OffTrack, Passed, Player, SeenAspect, SeenVehicle, Start,
    Surroundings, TimeOfDay, View, Visit,
};
use super::wire::{SignalNo, VehicleNo};
use super::{
    CabSample, Camera, Clock, Command, Coupling, Derailment, DriverChange, End, HornRequest, Info, LocalTime,
    Look, PlayerVehicle, Record, Signal, SignalAspect, SignalPassed, Station, SwitchState, Timetable, Track,
    Vehicle, VehicleRemoved, VehicleState, encode_header,
};
use crate::drive::DriveWatch;

/// Seconds between the samples of the player's train.
pub const CAB_INTERVAL: f64 = 0.1;
/// Seconds between the looks around.
pub const LOOK_INTERVAL: f64 = 1.0;
/// Seconds between the looks which list all vehicles.
pub const KEYFRAME_INTERVAL: f64 = 60.0;
const CAMERA_INTERVAL: f64 = 0.5;

/// The camera is written again once it moved more than this \[m\] or turned more than this \[rad\].
const CAMERA_MOVE: f64 = 0.5;
const CAMERA_TURN: f32 = 0.05;
/// A vehicle is listed again once it moved more than this \[m\] or changed its speed more than this \[km/h\].
const LIST_MOVE: f32 = 0.1;
const LIST_SPEED: f32 = 0.5;

/// What is known of a vehicle.
#[derive(Debug)]
struct Entry {
    number: VehicleNo,
    /// Its record has all there is to tell; an event may come from a vehicle no look has seen yet.
    described: bool,
    listed: Option<VehicleState>,
    /// The couplers as they were told last.
    couplers: [Option<Coupled>; 2],
    couplers_known: bool,
    /// 0 on the track, 1 told of leaving it, 2 told of coming to rest.
    off_track: u8,
    derailed: bool,
}

#[derive(Debug)]
struct SignalEntry {
    number: SignalNo,
    told: Option<(f32, f32, String)>,
}

/// Turns what the simulation gives into records. It does no input or output: the bytes are taken with
/// [`take_bytes`](Self::take_bytes), or by a [`BlackBox`](super::BlackBox) which writes them.
#[derive(Debug)]
pub struct Recorder {
    bytes: Vec<u8>,
    written: u64,
    watch: DriveWatch,
    time: f64,
    cab_due: f64,
    camera_due: f64,
    look_due: f64,
    keyframe_due: f64,
    keyframe: bool,
    vehicles: HashMap<VehicleId, Entry>,
    next_vehicle: VehicleNo,
    switches: HashMap<TrackId, (u32, Option<u8>)>,
    signals: HashMap<MemCellId, SignalEntry>,
    player: Option<Player>,
    /// The number of the train and the count of stations of the timetable told last, and the player's vehicle then.
    timetable: Option<(String, usize)>,
    timetable_vehicle: Option<VehicleId>,
    camera: Option<Camera>,
}

impl Recorder {
    /// Begins a recording with the map and all there is at this moment.
    pub fn new(start: &Start, started: LocalTime, map: &Map, now: &Surroundings<'_>) -> Self {
        let mut recorder = Self {
            bytes: Vec::new(),
            written: 0,
            watch: DriveWatch::new(),
            time: 0.0,
            cab_due: 0.0,
            camera_due: 0.0,
            look_due: LOOK_INTERVAL,
            keyframe_due: KEYFRAME_INTERVAL,
            keyframe: true,
            vehicles: HashMap::new(),
            next_vehicle: VehicleNo::MIN,
            switches: HashMap::new(),
            signals: HashMap::new(),
            player: None,
            timetable: None,
            timetable_vehicle: None,
            camera: None,
        };
        encode_header(&mut recorder.bytes);
        recorder.written = recorder.bytes.len() as u64;
        recorder.write(Info {
            scenery: start
                .scenery
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_owned(),
            started: started.to_string(),
            year: now.time.year,
            year_day: now.time.year_day,
            second_of_day: now.time.second,
            start_vehicle: start.vehicle.clone(),
            version: start.version.clone(),
            cab_interval: CAB_INTERVAL as f32,
            look_interval: LOOK_INTERVAL as f32,
            keyframe_interval: KEYFRAME_INTERVAL as f32,
        });
        recorder.write_map(map);
        for vehicle in now.vehicles {
            recorder.describe(vehicle);
        }
        recorder.look(now);
        recorder
    }

    fn write(&mut self, record: impl Into<Record>) {
        let record = record.into();
        let before = self.bytes.len();
        record.encode(&mut self.bytes);
        self.written += (self.bytes.len() - before) as u64;
        self.watch.take(&record);
    }

    fn write_map(&mut self, map: &Map) {
        for (number, track) in (0..).zip(&map.tracks) {
            let mut write = |kind, way, points: &Vec<Vec3>| {
                self.write(Track {
                    number,
                    name: track.name.clone(),
                    kind,
                    way,
                    category: 1,
                    points: points.clone(),
                });
            };
            match &track.ways {
                Ways::Plain(points) => write(TrackKind::Plain, 0, points),
                Ways::Switch([straight, branch]) => {
                    write(TrackKind::SwitchWay, 0, straight);
                    write(TrackKind::SwitchWay, 1, branch);
                    self.switches.insert(track.track, (number, None));
                }
            }
        }
        for (number, signal) in (0..).map(SignalNo).zip(&map.signals) {
            self.write(Signal {
                number,
                name: signal.name.clone(),
                position: signal.position,
            });
            // of two signals with one cell the first one is told of
            self.signals
                .entry(signal.cell)
                .or_insert(SignalEntry { number, told: None });
        }
        for (number, point) in (0..).zip(&map.stop_points) {
            self.write(Record::StopPoint(super::StopPoint {
                number,
                ..point.clone()
            }));
        }
        for (number, point) in (0..).zip(&map.horn_points) {
            self.write(Record::HornPoint(super::HornPoint {
                number,
                ..point.clone()
            }));
        }
    }

    /// Lets the time go on and tells what is due now. `delta` is the time of the simulation, 0 while it is paused.
    pub fn advance(&mut self, delta: f64) -> Due {
        if delta.is_finite() && delta > 0.0 {
            self.time += delta;
        }
        let now = self.time;
        let due = |at: &mut f64, interval: f64| {
            let due = now >= *at;
            if due {
                *at = (*at + interval).max(now);
            }
            due
        };
        let cab = due(&mut self.cab_due, CAB_INTERVAL);
        let camera = due(&mut self.camera_due, CAMERA_INTERVAL);
        let look = due(&mut self.look_due, LOOK_INTERVAL);
        if look {
            self.keyframe = due(&mut self.keyframe_due, KEYFRAME_INTERVAL);
        }
        Due { cab, camera, look }
    }

    /// Seconds of the simulation since the recording began.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// The bytes written so far, taken or not.
    pub fn size(&self) -> u64 {
        self.written
    }

    /// The driving log of the player as it is now.
    pub fn watch(&self) -> &DriveWatch {
        &self.watch
    }

    /// The bytes which came since they were taken last. Clear them when they are written.
    pub fn take_bytes(&mut self) -> &mut Vec<u8> {
        &mut self.bytes
    }

    /// A sample of the player's train. Its time and the number of its vehicle are filled in here.
    pub fn cab(&mut self, vehicle: VehicleId, sample: CabSample) {
        let vehicle = self.number(vehicle);
        self.write(CabSample {
            time: self.time,
            vehicle,
            ..sample
        });
    }

    /// Where the player looks from. From the cab and in the views of the train the camera goes with the train, so only another
    /// view counts; the free camera is written as it moves and turns.
    pub fn camera(&mut self, view: View) {
        let camera = Camera {
            time: self.time,
            mode: view.mode,
            view: view.view,
            vehicle: view.vehicle.and_then(|vehicle| self.known(vehicle)),
            position: view.position,
            heading: view.heading,
            pitch: view.pitch,
        };
        if let Some(last) = &self.camera {
            let same = (camera.mode, camera.view, camera.vehicle) == (last.mode, last.view, last.vehicle);
            let attached = matches!(camera.mode, CameraMode::Cab | CameraMode::External);
            let turn = (camera.heading - last.heading).rem_euclid(std::f32::consts::TAU);
            let still = camera.position.distance(last.position) <= CAMERA_MOVE
                && turn.min(std::f32::consts::TAU - turn) <= CAMERA_TURN
                && (camera.pitch - last.pitch).abs() <= CAMERA_TURN;
            if same && (attached || still) {
                return;
            }
        }
        self.camera = Some(camera.clone());
        self.write(camera);
    }

    /// The number of a vehicle, given on first sight.
    fn number(&mut self, vehicle: VehicleId) -> VehicleNo {
        if let Some(entry) = self.vehicles.get(&vehicle) {
            return entry.number;
        }
        let number = self.add(vehicle, false);
        // the next look tells the rest; a later record of the same number takes the place of this one
        self.write(Vehicle {
            number,
            name: String::new(),
            kind: String::new(),
            train: String::new(),
            length: 0.0,
            width: 0.0,
            category: 1,
        });
        number
    }

    fn add(&mut self, vehicle: VehicleId, described: bool) -> VehicleNo {
        let number = self.next_vehicle;
        self.next_vehicle = number.saturating_add(1);
        self.vehicles.insert(
            vehicle,
            Entry {
                number,
                described,
                listed: None,
                couplers: [None; 2],
                couplers_known: false,
                off_track: 0,
                derailed: false,
            },
        );
        number
    }

    fn describe(&mut self, seen: &SeenVehicle<'_>) -> VehicleNo {
        let number = match self.vehicles.get_mut(&seen.id) {
            Some(entry) if entry.described => return entry.number,
            Some(entry) => {
                entry.described = true;
                entry.number
            }
            None => self.add(seen.id, true),
        };
        self.write(Vehicle {
            number,
            name: seen.name.to_owned(),
            kind: seen.kind.to_owned(),
            train: seen.train.to_owned(),
            length: seen.length,
            width: seen.width,
            category: seen.category,
        });
        number
    }

    /// The number of a vehicle which is on the scenery.
    fn known(&self, vehicle: VehicleId) -> Option<VehicleNo> {
        self.vehicles.get(&vehicle).map(|entry| entry.number)
    }

    /// Looks around: writes the time of day, and of all else what changed since the last look.
    pub fn look(&mut self, now: &Surroundings<'_>) {
        self.write(Clock {
            time: self.time,
            year: now.time.year,
            year_day: now.time.year_day,
            second_of_day: now.time.second,
        });
        for vehicle in now.vehicles {
            self.describe(vehicle);
        }
        let player = Player {
            in_cab: now.player.in_cab && now.player.vehicle.is_some(),
            cab: if now.player.vehicle.is_some() {
                now.player.cab
            } else {
                0
            },
            ..now.player
        };
        if self.player != Some(player) {
            self.player = Some(player);
            let vehicle = player.vehicle.map(|vehicle| self.number(vehicle));
            self.write(PlayerVehicle {
                time: self.time,
                vehicle,
                in_cab: player.in_cab,
                cab: player.cab,
            });
        }
        if let Some(vehicle) = player.vehicle {
            let couplers = now
                .vehicles
                .iter()
                .map(|vehicle| (vehicle.id, vehicle.couplers))
                .collect();
            self.look_at_timetable(vehicle, now.timetable, &couplers);
        }
        self.look_at_vehicles(now.vehicles);
        for vehicle in now.vehicles {
            self.look_at_couplers(vehicle);
        }
        for vehicle in now.vehicles {
            self.look_at_derailment(vehicle);
        }
        for (track, way) in now.switches {
            if let Some((number, told)) = self.switches.get_mut(track)
                && *told != Some(*way)
            {
                *told = Some(*way);
                let track = *number;
                self.write(SwitchState {
                    time: self.time,
                    track,
                    way: *way,
                });
            }
        }
        for aspect in now.signals {
            self.look_at_signal(aspect);
        }
        self.keyframe = false;
    }

    fn look_at_signal(&mut self, aspect: &SeenAspect<'_>) {
        let Some(entry) = self.signals.get_mut(&aspect.cell) else {
            return;
        };
        let same = |(speed, next_speed, command): &(f32, f32, String)| {
            *speed == aspect.speed && *next_speed == aspect.next_speed && command == aspect.command
        };
        if entry.told.as_ref().is_some_and(same) {
            return;
        }
        entry.told = Some((aspect.speed, aspect.next_speed, aspect.command.to_owned()));
        let signal = entry.number;
        self.write(SignalAspect {
            time: self.time,
            signal,
            speed: aspect.speed,
            next_speed: aspect.next_speed,
            command: aspect.command.to_owned(),
        });
    }

    /// Writes the timetable if it is another one than before, or the player is in another train.
    fn look_at_timetable(
        &mut self,
        vehicle: VehicleId,
        timetable: Option<&Timetable>,
        couplers: &HashMap<VehicleId, [Option<Coupled>; 2]>,
    ) {
        let same_train = self
            .timetable_vehicle
            .is_some_and(|before| coupled(couplers, vehicle, before));
        if !same_train {
            self.timetable = None;
        }
        self.timetable_vehicle = Some(vehicle);
        // it is cleared at the end of the way, where the train stays the one it was
        let Some(timetable) = timetable.filter(|timetable| !timetable.rows.is_empty()) else {
            return;
        };
        let told =
            |(train, rows): &(String, usize)| *train == timetable.train && *rows == timetable.rows.len();
        if self.timetable.as_ref().is_some_and(told) {
            return;
        }
        self.timetable = Some((timetable.train.clone(), timetable.rows.len()));
        let vehicle = self.number(vehicle);
        self.write(Timetable {
            time: self.time,
            vehicle,
            ..timetable.clone()
        });
    }

    fn look_at_vehicles(&mut self, vehicles: &[SeenVehicle<'_>]) {
        let mut listed = Vec::new();
        for seen in vehicles {
            let Some(entry) = self.vehicles.get_mut(&seen.id) else {
                continue;
            };
            let state = VehicleState {
                vehicle: entry.number,
                position: seen.position.as_vec3(),
                heading: seen.heading,
                speed_kmh: seen.speed_kmh,
                driver: seen.driver,
            };
            let changed = entry.listed.as_ref().is_none_or(|last| {
                state.position.distance(last.position) > LIST_MOVE
                    || (state.speed_kmh - last.speed_kmh).abs() > LIST_SPEED
                    || state.driver != last.driver
            });
            if self.keyframe || changed {
                entry.listed = Some(state.clone());
                listed.push(state);
            }
        }
        if self.keyframe || !listed.is_empty() {
            self.write(Look {
                time: self.time,
                keyframe: self.keyframe,
                vehicles: listed,
            });
        }
    }

    /// At the first look what is coupled, then each change. Both vehicles see it, the one with the lower number tells it.
    fn look_at_couplers(&mut self, seen: &SeenVehicle<'_>) {
        for (side, (now, position)) in (0_u8..).zip(seen.couplers.into_iter().zip(seen.coupler_positions)) {
            let now = now.filter(|coupled| coupled.flags != CouplingFlags(0));
            let Some(entry) = self.vehicles.get_mut(&seen.id) else {
                return;
            };
            let (number, known) = (entry.number, entry.couplers_known);
            let Some(last) = entry.couplers.get_mut(usize::from(side)) else {
                return;
            };
            let before = std::mem::replace(last, now);
            if side == 1 {
                entry.couplers_known = true;
            }
            if before == now {
                continue;
            }
            let counterpart = now.or(before).and_then(|coupled| self.known(coupled.other));
            if counterpart.is_some_and(|other| other < number) {
                continue;
            }
            let before = before.filter(|_| known);
            self.write(Coupling {
                time: self.time,
                vehicle: number,
                side,
                other: now.and_then(|coupled| self.known(coupled.other)),
                other_side: now.map_or(0, |coupled| coupled.other_side),
                flags: now.map_or(CouplingFlags(0), |coupled| coupled.flags),
                previous_flags: before.map_or(CouplingFlags(0), |coupled| coupled.flags),
                previous_other: before.and_then(|coupled| self.known(coupled.other)),
                position,
            });
        }
    }

    fn look_at_derailment(&mut self, seen: &SeenVehicle<'_>) {
        // the derailment itself first, if it came before the recording did; forgotten once back on the rails
        if let Some((notice, overturned)) = seen.derailed {
            self.derailed(
                seen.id,
                notice,
                overturned,
                seen.position,
                seen.heading,
                seen.speed_kmh,
            );
        } else if let Some(entry) = self.vehicles.get_mut(&seen.id) {
            entry.derailed = false;
        }
        let Some(entry) = self.vehicles.get_mut(&seen.id) else {
            return;
        };
        let Some(motion) = seen.off_track else {
            entry.off_track = 0;
            return;
        };
        let told = entry.off_track;
        let reached = if motion.at_rest { 2 } else { 1 };
        entry.off_track = told.max(reached);
        let vehicle = entry.number;
        // seen first at rest, it left the track before
        for phase in told + 1..=reached {
            self.write(Derailment {
                time: self.time,
                vehicle,
                phase: if phase == 1 {
                    DerailPhase::LeftTrack
                } else {
                    DerailPhase::AtRest
                },
                cause: motion.cause,
                position: seen.position,
                heading: seen.heading,
                speed_kmh: seen.speed_kmh,
                offset: motion.offset,
                roll: motion.roll,
                travelled: motion.travelled,
                lying: motion.lying,
                reason_code: seen.derailed.map_or(0, |(notice, _)| notice.reason.code()),
                track: seen
                    .derailed
                    .map(|(notice, _)| notice.track.clone())
                    .unwrap_or_default(),
            });
        }
    }

    /// A vehicle derailed, by any model. Told once, until it is back on the rails.
    pub fn derailed(
        &mut self,
        vehicle: VehicleId,
        notice: &Notice,
        overturned: bool,
        position: DVec3,
        heading: f32,
        speed_kmh: f32,
    ) {
        let number = self.number(vehicle);
        let Some(entry) = self.vehicles.get_mut(&vehicle) else {
            return;
        };
        if std::mem::replace(&mut entry.derailed, true) {
            return;
        }
        self.write(Derailment {
            time: self.time,
            vehicle: number,
            phase: DerailPhase::Derailed,
            cause: cause_of(notice.reason, overturned),
            position,
            heading,
            // as it derailed, along its front as it moves now
            speed_kmh: (notice.velocity as f32).abs().copysign(speed_kmh),
            offset: 0.0,
            roll: 0.0,
            travelled: 0.0,
            lying: false,
            reason_code: notice.reason.code(),
            track: notice.track.clone(),
        });
    }

    /// A command of the player: only when a control is pressed and let go, not while it repeats. `vehicle` is none for a
    /// command to the whole simulation.
    pub fn command(&mut self, vehicle: Option<VehicleId>, name: &str, pressed: bool, parameters: [f64; 2]) {
        let vehicle = vehicle.map(|vehicle| self.number(vehicle));
        let [first, second] = parameters;
        self.write(Command {
            time: self.time,
            vehicle,
            pressed,
            first,
            second,
            name: name.to_owned(),
        });
    }

    /// A person or the computer took over a vehicle.
    pub fn driver_changed(&mut self, vehicle: VehicleId, driver: Driver) {
        let vehicle = self.number(vehicle);
        self.write(DriverChange {
            time: self.time,
            vehicle,
            driver,
        });
    }

    /// A train passed a signal. `vehicle` leads it.
    pub fn signal_passed(&mut self, vehicle: VehicleId, passed: &Passed<'_>) {
        let vehicle = self.number(vehicle);
        let [speed, next_speed] = passed.speeds;
        self.write(SignalPassed {
            time: self.time,
            vehicle,
            signal: passed
                .cell
                .and_then(|cell| self.signals.get(&cell))
                .map(|entry| entry.number),
            event: passed.event.to_owned(),
            position: passed.position,
            speed,
            next_speed,
            train_speed_kmh: passed.train_speed_kmh,
            overrun: passed.overrun,
            flags: passed.flags,
        });
    }

    /// A train is at a station of its timetable, `vehicle` leads it. `player` is the player's vehicle with its timetable now: a
    /// train which has just got its next one may come to its first station before the next look, and the timetable has to be
    /// written first.
    pub fn station(
        &mut self,
        vehicle: VehicleId,
        visit: &Visit<'_>,
        player: Option<(VehicleId, &Timetable)>,
    ) {
        if let Some((player, timetable)) = player {
            let couplers = self
                .vehicles
                .iter()
                .map(|(id, entry)| (*id, entry.couplers))
                .collect();
            self.look_at_timetable(player, Some(timetable), &couplers);
        }
        let vehicle = self.number(vehicle);
        self.write(Station {
            time: self.time,
            vehicle,
            kind: visit.kind,
            row: visit.row,
            station: visit.station.to_owned(),
            position: visit.position,
            distance: visit.distance,
            stop_at: visit.stop_at,
            train_length: visit.train_length,
            platform: visit.platform,
            arrival: visit.arrival,
            departure: visit.departure,
        });
    }

    /// A train was told to sound the horn for so long \[s\] in this tone (bits: 1 low, 2 high).
    pub fn horn_requested(&mut self, vehicle: VehicleId, duration: f32, tone: f32, position: DVec3) {
        let vehicle = self.number(vehicle);
        self.write(HornRequest {
            time: self.time,
            vehicle,
            duration,
            tone,
            position,
        });
    }

    /// A vehicle is taken off the scenery. Its id may be given to another one later, which gets a number of its own.
    pub fn vehicle_removed(&mut self, vehicle: VehicleId) {
        if self.timetable_vehicle == Some(vehicle) {
            self.timetable_vehicle = None;
        }
        if let Some(entry) = self.vehicles.remove(&vehicle) {
            self.write(VehicleRemoved {
                time: self.time,
                vehicle: entry.number,
            });
        }
    }

    /// Writes the end of the recording.
    pub(super) fn end(&mut self) {
        self.write(End { time: self.time });
    }
}

/// Whether two vehicles are of one train, through whatever stands between them.
fn coupled(couplers: &HashMap<VehicleId, [Option<Coupled>; 2]>, from: VehicleId, to: VehicleId) -> bool {
    if from == to {
        return true;
    }
    (0..2_usize).any(|start| {
        let (mut vehicle, mut side) = (from, start);
        // going on away from the first vehicle: through the coupler opposite to the one each was reached by
        for _ in 0..1000 {
            let Some(next) = couplers
                .get(&vehicle)
                .and_then(|sides| sides.get(side).copied().flatten())
            else {
                return false;
            };
            if next.other == to {
                return true;
            }
            vehicle = next.other;
            side = 1 - usize::from(next.other_side.min(1));
        }
        false
    })
}

/// The cause of the motion off the track closest to what derailed the vehicle: a buckle as the vehicle went.
fn cause_of(reason: Reason, overturned: bool) -> DerailCause {
    match reason {
        Reason::Overturned => DerailCause::Overturned,
        Reason::Buckle if overturned => DerailCause::Overturned,
        Reason::EndOfTrack => DerailCause::EndOfTrack,
        Reason::PulledOff => DerailCause::PulledOff,
        // the last two since MaSzyna-EU07/maszyna#1352
        Reason::Collision
        | Reason::Overriding
        | Reason::PushedOff
        | Reason::FlankCollision
        | Reason::RoadCollision => DerailCause::Collision,
        _ => DerailCause::FlangeClimbed,
    }
}
