// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/blackboxrecorder.cpp
//! The black box and the driving log of a player, filled from the running simulation.

mod sample;

use std::io;
use std::path::{Path, PathBuf};

use rsz_ai::{Driver, Telling, Told};
use rsz_core::glam::DVec3;
use rsz_core::{End, MemCellId, PlayerId, TrackId, VehicleId, math};
use rsz_dynamics::derailment::{Outcome, Reason};
use rsz_events::{Events, Passage};
use rsz_physics::offtrack::LeavingCause;
use rsz_physics::{VehicleCommand, VehicleState};
use rsz_record::blackbox::{
    BlackBox, Coupled, CouplingFlags, DerailCause, Due, HornPoint, Limits, LocalTime, Map, MapSignal,
    MapTrack, OffTrack, Passed, PassingFlags, Player as Watched, Recorder, SeenAspect, SeenVehicle, Start,
    State, StationKind, StopPoint, Surroundings, TimeOfDay, Timetable, TimetableRow, View, Visit, Ways,
    stop_heading,
};
use rsz_record::drive::{DriveLog, Score};
use rsz_record::tape::Tapes;
use rsz_scenery::timetable::{STOP_POINT, station_ascii};
use rsz_scenery::{TrackKind, Way};
use rsz_track::Network;
use rsz_vehicle::odometer::{self, Day as OdometerDay, Store as OdometerStore};
use rsz_vehicle::world::WorldVehicle;

use crate::happening::Happening;
use crate::people::Folk;
use crate::sim::desks::Desks;
use crate::sim::railway::Railway;
use crate::sim::sky::Sky;
use sample::sample;

/// The memory cells of signals end so.
const SIGNAL: &str = "_sem_mem";
/// More steps along a track aren't worth their bytes.
const MOST_POINTS: usize = 64;

/// Where the records go.
enum Medium {
    /// To a file.
    File(Box<BlackBox>),
    /// Nowhere: only the driving log is kept.
    Memory(Box<Recorder>),
}

struct Recording {
    player: PlayerId,
    medium: Medium,
    signals: Vec<MemCellId>,
    switches: Vec<TrackId>,
    view: Option<View>,
    odometers: OdometerStore,
    day: OdometerDay,
}

/// What stays of a drive.
#[derive(Default)]
pub struct Records {
    recording: Option<Recording>,
    tapes: Option<Tapes>,
}

/// How a recording begins.
#[derive(Clone, Debug)]
pub struct Begin {
    /// Whose drive it is.
    pub player: PlayerId,
    /// The folder the file goes to. None: no file, but the driving log all the same.
    pub folder: Option<PathBuf>,
    /// The clock of the computer, for the name of the file.
    pub local: LocalTime,
    /// The version of the game.
    pub version: String,
    /// Saved vehicle odometers from previous sessions to restore onto vehicles, if any.
    pub odometers: Option<OdometerStore>,
}

/// How a recording ended.
#[derive(Clone, Debug)]
pub struct Ended {
    /// The drive.
    pub log: DriveLog,
    /// Its score. None for a drive too short to have one.
    pub score: Option<Score>,
    /// The file, if there is one.
    pub path: Option<PathBuf>,
    /// How the writing went.
    pub state: Option<State>,
    /// Updated vehicle odometers from this drive, ready to be saved to the player's folder.
    pub odometers: OdometerStore,
}

impl Recording {
    fn recorder(&mut self) -> &mut Recorder {
        match &mut self.medium {
            Medium::File(file) => file.recorder(),
            Medium::Memory(recorder) => recorder,
        }
    }

    fn advance(&mut self, dt: f64) -> Due {
        match &mut self.medium {
            Medium::File(file) => file.advance(dt),
            Medium::Memory(recorder) => {
                // nobody reads the bytes
                recorder.take_bytes().clear();
                recorder.advance(dt)
            }
        }
    }
}

impl Records {
    /// Whether anything is recorded.
    pub fn is_on(&self) -> bool {
        self.recording.is_some()
    }

    /// The drive as it is up to now.
    pub fn log(&mut self) -> Option<DriveLog> {
        Some(self.recording.as_mut()?.recorder().watch().log())
    }

    /// Where the player looks from, for the black box.
    pub fn look_from(&mut self, view: View) {
        if let Some(recording) = &mut self.recording {
            recording.view = Some(view);
        }
    }

    /// The logs `<vehicle>.dat` go to a folder from now on; the drivers have to write them
    /// ([`rsz_ai::Settings::physics_log`]).
    pub fn begin_tapes(&mut self, folder: &Path) -> io::Result<()> {
        self.tapes = Some(Tapes::new(folder)?);
        Ok(())
    }

    /// Closes these logs. What went wrong with which.
    pub fn end_tapes(&mut self) -> Vec<(String, String)> {
        self.tapes.take().map(Tapes::close).unwrap_or_default()
    }

    /// Ends the recording.
    pub fn end(&mut self) -> Option<Ended> {
        let recording = self.recording.take()?;
        let odometers = recording.odometers;
        let (recorder, path, state) = match recording.medium {
            Medium::File(file) => {
                let path = file.path().to_owned();
                let (recorder, state) = file.finish();
                (recorder, Some(path), Some(state))
            }
            Medium::Memory(recorder) => (*recorder, None, None),
        };
        let log = recorder.watch().log();
        Some(Ended {
            score: Score::of(&log),
            log,
            path,
            state,
            odometers,
        })
    }

    /// Snapshots every kept vehicle's current odometer into the active recording's store.
    pub(crate) fn collect_odometers(&mut self, rail: &Railway) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        for vehicle in rail.vehicles.vehicles() {
            let Some(body) = rail.vehicles.fleet().vehicle(vehicle.id()) else {
                continue;
            };
            let odo = &body.state.cab.odometer;
            if odometer::is_kept(body.definition().has_cab(), odo) {
                recording.odometers.record(vehicle.name(), odo, recording.day);
            }
        }
    }

    /// What a player did with a key.
    pub(crate) fn command(
        &mut self,
        player: PlayerId,
        vehicle: Option<VehicleId>,
        name: &str,
        pressed: bool,
        value: [f64; 2],
    ) {
        if let Some(recording) = self.recording.as_mut().filter(|own| own.player == player) {
            recording.recorder().command(vehicle, name, pressed, value);
        }
    }

    pub(crate) fn step(
        &mut self,
        dt: f64,
        rail: &Railway,
        events: &Events,
        sky: &Sky,
        folk: &Folk,
        desks: &Desks,
    ) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        for happening in &rail.out {
            match happening {
                Happening::Accident(rsz_vehicle::world::Notice::Derailed { vehicle, notice }) => {
                    let Some((own, state)) = seen(rail, *vehicle) else {
                        continue;
                    };
                    let overturned = state.derailment.outcome == Outcome::Overturned;
                    recording.recorder().derailed(
                        *vehicle,
                        notice,
                        overturned,
                        own.state.frame.position,
                        heading_of(own.state.frame.front),
                        (state.body.velocity * 3.6) as f32,
                    );
                }
                Happening::Removed(vehicle) => recording.recorder().vehicle_removed(*vehicle),
                _ => {}
            }
        }
        let due = recording.advance(dt);
        let player = recording.player;
        let vehicle = desks.of_player(player);
        if due.cab
            && let Some(vehicle) = vehicle
            && let Some(sample) = sample(rail, desks, vehicle)
        {
            recording.recorder().cab(vehicle, sample);
        }
        if due.camera
            && let Some(view) = recording.view
        {
            recording.recorder().camera(view);
        }
        if due.look {
            let (signals, switches) = (recording.signals.clone(), recording.switches.clone());
            look(
                rail,
                events,
                sky,
                folk,
                (player, vehicle),
                (&signals, &switches),
                |now| {
                    recording.recorder().look(now);
                },
            );
            self.collect_odometers(rail);
        }
    }

    /// Passes on what a driver told.
    pub(crate) fn hear(&mut self, telling: &Telling, rail: &Railway, events: &Events) {
        if let (Told::PhysicsLog(line), Some(tapes)) = (&telling.what, &mut self.tapes) {
            let name = rail
                .vehicles
                .vehicle(telling.by)
                .map_or("", |vehicle| vehicle.name());
            if let Err(error) = tapes.add(name, line) {
                tracing::warn!("the log of {name}: {error}");
            }
            return;
        }
        let Some(recording) = &mut self.recording else {
            return;
        };
        let recorder = recording.recorder();
        match &telling.what {
            Told::DriverChanged { computer } => {
                let driver = if *computer {
                    rsz_record::blackbox::Driver::Computer
                } else {
                    rsz_record::blackbox::Driver::Human
                };
                recorder.driver_changed(telling.by, driver);
            }
            Told::SignalPassed(passed) => {
                let (event, sign) = match passed.event {
                    rsz_ai::scene::SignId::Event(event) => (
                        events.program().event_name(event).map_or("", |name| &**name),
                        events.sign(event),
                    ),
                    rsz_ai::scene::SignId::Road(..) => return,
                };
                let mut flags = PassingFlags(0);
                for (is_so, flag) in [
                    (passed.shunting, PassingFlags::SHUNT),
                    (passed.at_stop, PassingFlags::AT_STOP),
                    (passed.automatic_block, PassingFlags::AUTOMATIC_BLOCK),
                ] {
                    if is_so {
                        flags.0 |= flag.0;
                    }
                }
                recorder.signal_passed(
                    telling.by,
                    &Passed {
                        cell: sign.and_then(|sign| sign.cell),
                        event,
                        position: sign.map(|sign| sign.position).unwrap_or_default(),
                        speeds: passed.speeds.map(|speed| speed as f32),
                        train_speed_kmh: passed.train_speed as f32,
                        overrun: passed.overrun as f32,
                        flags,
                    },
                );
            }
            Told::Station(visit) => {
                let kind = match visit.kind {
                    rsz_ai::told::StationVisit::Stopped => StationKind::Stopped,
                    rsz_ai::told::StationVisit::Passed => StationKind::Passed,
                    rsz_ai::told::StationVisit::Missed => StationKind::Missed,
                    rsz_ai::told::StationVisit::Ready => StationKind::Ready,
                };
                let timetable = rail.drivers.get(telling.by).and_then(timetable_of);
                recorder.station(
                    telling.by,
                    &Visit {
                        kind,
                        row: visit.row as u16,
                        station: &visit.station,
                        position: visit.position,
                        distance: visit.distance as f32,
                        stop_at: visit.stop_at as f32,
                        train_length: visit.train_length as f32,
                        platform: visit.platform as f32,
                        arrival: visit.arrival.map(|minutes| minutes as f32),
                        departure: visit.departure.map(|minutes| minutes as f32),
                    },
                    timetable.as_ref().map(|timetable| (telling.by, timetable)),
                );
            }
            Told::HornRequested {
                time,
                horns,
                position,
            } => recorder.horn_requested(telling.by, *time as f32, horns.0.into(), *position),
            _ => {}
        }
    }
}

impl crate::Simulation {
    /// Begins to record the drive of a player. A recording which runs is ended first.
    ///
    /// If [`Begin::odometers`] is provided, every placed vehicle's odometer is seeded from it (or legacy Python-screen files)
    /// while preserving any distance already driven in this simulation.
    pub fn begin_recording(&mut self, begin: &Begin) -> io::Result<()> {
        let _ = self.end_recording();
        let day = OdometerDay::of(
            i32::from(begin.local.year),
            u32::from(begin.local.month),
            u32::from(begin.local.day),
        )
        .unwrap_or_else(|| OdometerDay::of_unix_time(0));
        let odometers = if let Some(store) = &begin.odometers {
            let updates: Vec<_> = self
                .rail
                .vehicles
                .vehicles()
                .filter_map(|vehicle| {
                    let body = self.rail.vehicles.fleet().vehicle(vehicle.id())?;
                    let folder = self
                        .content
                        .depot
                        .of_stock(&vehicle.stock)
                        .map(|kind| kind.key.folder.clone());
                    let legacy = legacy_odometer(&self.content.files, folder.as_deref(), vehicle.name());
                    let mut odo = odometer::starting_state(store, vehicle.name(), legacy);
                    let current = &body.state.cab.odometer;
                    if current.moved() {
                        odo.run((current.km - current.start) * 1000.0);
                    }
                    odo.shown = current.shown;
                    Some((vehicle.id(), odo))
                })
                .collect();
            for (id, odo) in updates {
                let _ = self
                    .rail
                    .vehicles
                    .command(id, VehicleCommand::SetOdometer(Box::new(odo)));
            }
            store.clone()
        } else {
            OdometerStore::default()
        };
        let (map, signals, switches) = map_of(&self.rail.network, &self.events);
        let vehicle = self.desks.of_player(begin.player);
        let name = vehicle.and_then(|id| self.rail.vehicles.vehicle(id));
        let start = Start {
            scenery: self.content.scenery.clone(),
            vehicle: name.map_or("ghostview", |vehicle| vehicle.name()).to_owned(),
            version: begin.version.clone(),
        };
        let mut medium: Option<io::Result<Medium>> = None;
        look(
            &self.rail,
            &self.events,
            &self.sky,
            &self.folk,
            (begin.player, vehicle),
            (&signals, &switches),
            |now| {
                medium = Some(match &begin.folder {
                    Some(folder) => {
                        BlackBox::create(folder, Limits::default(), &start, begin.local, &map, now)
                            .map(|file| Medium::File(Box::new(file)))
                    }
                    None => {
                        let recorder = Recorder::new(&start, begin.local, &map, now);
                        Ok(Medium::Memory(Box::new(recorder)))
                    }
                });
            },
        );
        let Some(medium) = medium else { return Ok(()) };
        self.records.recording = Some(Recording {
            player: begin.player,
            medium: medium?,
            signals,
            switches,
            view: None,
            odometers,
            day,
        });
        Ok(())
    }

    /// Collects final odometer readings from all vehicles and ends the active recording.
    pub fn end_recording(&mut self) -> Option<Ended> {
        self.records.collect_odometers(&self.rail);
        self.records.end()
    }
}

/// Checks for legacy Python-screen odometer files (unit file in vehicle folder, else shared file in `scripts/`).
fn legacy_odometer(files: &rsz_vfs::Vfs, vehicle_folder: Option<&str>, vehicle: &str) -> Option<f64> {
    let legacy = odometer::legacy_files(vehicle);
    if let (Some(folder), Some(rel)) = (vehicle_folder, legacy.in_vehicle_folder) {
        let path = format!("{folder}{rel}");
        if let Ok(bytes) = files.read(&path)
            && let Some(km) = odometer::read_legacy(&String::from_utf8_lossy(&bytes))
        {
            return Some(km);
        }
    }
    let scripts_path = legacy.in_scripts.map(|rel| format!("scripts/{rel}"))?;
    let bytes = files.read(&scripts_path).ok()?;
    odometer::read_legacy(&String::from_utf8_lossy(&bytes))
}

/// The heading as the format has it: from +z towards +x \[rad\]. That of the tracks, `Frame::heading`, goes the other way round.
fn heading_of(front: DVec3) -> f32 {
    math::atan2(front.x, front.z) as f32
}

/// How far a vehicle off the track is from its axis \[m\], left of it above 0 (`off_track_offset`). The axles stay on the track beside
/// it, and tell where that goes.
pub(crate) fn off_axis(vehicle: &WorldVehicle) -> f64 {
    let [front, rear] = vehicle.axles().each_ref().map(|axle| axle.placement().position);
    let along = DVec3::new(front.x - rear.x, 0.0, front.z - rear.z).normalize_or(DVec3::Z);
    let off = vehicle.state.frame.position - 0.5 * (front + rear);
    off.dot(DVec3::new(along.z, 0.0, -along.x))
}

fn seen(rail: &Railway, id: VehicleId) -> Option<(&WorldVehicle, &VehicleState)> {
    let body = rail.vehicles.fleet().vehicle(id)?;
    Some((rail.vehicles.vehicle(id)?, &body.state))
}

/// The map of the recording: the tracks, the signals, the stop points and the places to blow the horn at.
fn map_of(network: &Network, events: &Events) -> (Map, Vec<MemCellId>, Vec<TrackId>) {
    let mut map = Map {
        tracks: Vec::new(),
        signals: Vec::new(),
        stop_points: Vec::new(),
        horn_points: Vec::new(),
    };
    let (mut signals, mut switches) = (Vec::new(), Vec::new());
    let program = events.program();
    let mut headings = Vec::new();
    for (number, track) in network.tracks().iter().enumerate() {
        if track.way != Way::Rail {
            continue;
        }
        let id = TrackId::from(number);
        let points = |path: u8| {
            let path = track.path(path);
            let steps = ((path.length() / 25.0) as usize).clamp(1, MOST_POINTS);
            (0..=steps)
                .map(|step| {
                    path.point_at(path.length() * step as f64 / steps as f64)
                        .as_vec3()
                })
                .collect::<Vec<_>>()
        };
        let ways = if track.kind == TrackKind::Switch {
            switches.push(id);
            Ways::Switch([points(0), points(1)])
        } else {
            Ways::Plain(points(0))
        };
        map.tracks.push(MapTrack {
            track: id,
            name: track.name.as_deref().unwrap_or_default().to_owned(),
            ways,
        });
        // which way the trains go a stop point is for
        for (passage, way) in [(Passage::ByEnd, 1.0), (Passage::ByStart, -1.0)] {
            for event in program.track_events(id, passage, true) {
                let Some(sign) = events.sign(*event) else { continue };
                if sign.command.starts_with(STOP_POINT) {
                    let path = track.path(0);
                    let at = path.nearest_distance(sign.position);
                    let step = 0.25 * path.length();
                    let from = (at - 0.5 * step).clamp(0.0, path.length() - step);
                    let along = (path.point_at(from + step) - path.point_at(from)) * way;
                    headings.push((sign.position, along.x.atan2(along.z) as f32));
                }
            }
        }
    }
    let mut stops = Vec::new();
    let mut add_stop = |text: &str, position, values: [f64; 2]| {
        let Some(station) = text.strip_prefix(STOP_POINT) else {
            return;
        };
        stops.push(StopPoint {
            number: stops.len() as u32,
            station: station_ascii(station),
            position,
            stop_at: values[0] as f32,
            platform: values[1] as f32,
            heading: stop_heading(&headings, position),
        });
    };
    for number in 0..program.event_count() {
        let event = number.into();
        let Some(sign) = events.sign(event).filter(|sign| sign.cell.is_none()) else {
            continue;
        };
        add_stop(sign.command, sign.position, sign.values);
        if &**sign.command == "Warning_signal" {
            map.horn_points.push(HornPoint {
                number: map.horn_points.len() as u32,
                name: program
                    .event_name(event)
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                position: sign.position,
                duration: sign.values[0] as f32,
                tone: sign.values[1] as f32,
            });
        }
    }
    for number in 0..program.cell_count() {
        let id = MemCellId::from(number);
        let (Some(cell), Some(position)) = (events.cell(id), program.cell_position(id)) else {
            continue;
        };
        add_stop(&cell.text, position, cell.values);
        if let Some(name) = program.cell_name(id).and_then(|name| name.strip_suffix(SIGNAL)) {
            map.signals.push(MapSignal {
                cell: id,
                name: name.to_owned(),
                position,
            });
            signals.push(id);
        }
    }
    map.stop_points = stops;
    (map, signals, switches)
}

fn driver_of(rail: &Railway, id: VehicleId) -> rsz_record::blackbox::Driver {
    match rail.drivers.get(id) {
        None => rsz_record::blackbox::Driver::None,
        Some(driver) if driver.person => rsz_record::blackbox::Driver::Human,
        Some(_) => rsz_record::blackbox::Driver::Computer,
    }
}

fn timetable_of(driver: &Driver) -> Option<Timetable> {
    let run = &driver.service.run;
    if run.count() == 0 {
        return None;
    }
    let timetable = &run.timetable;
    let minutes = |clock: Option<rsz_scenery::timetable::Clock>| clock.map(|clock| clock.minutes() as f32);
    let rows = timetable.stops.iter().map(|stop| TimetableRow {
        station: stop.station.ascii.clone(),
        km: stop.km,
        limit_kmh: stop.speed,
        arrival: minutes(stop.arrival),
        departure: minutes(stop.departure),
        technical: stop.technical,
    });
    Some(Timetable {
        time: 0.0,
        vehicle: rsz_record::blackbox::VehicleNo::MIN,
        train: timetable.train.clone(),
        category: timetable.category.clone(),
        from: timetable.from.ascii.clone(),
        to: timetable.to.ascii.clone(),
        limit_kmh: Some(run.max_speed as f32).filter(|speed| *speed > 0.0),
        rows: rows.collect(),
    })
}

/// The cause of the motion off the track.
///
/// A vehicle hit from the side moves as one pulled off; one derailment has one cause all the way, so that one is a collision
/// (`blackbox::cause_of` of the newer original, MaSzyna-EU07/maszyna#1352; before, the cause changed as it left the track).
fn leaving_cause(cause: LeavingCause, reason: Reason) -> DerailCause {
    match cause {
        LeavingCause::PulledOff if reason == Reason::FlankCollision => DerailCause::Collision,
        LeavingCause::Overturned => DerailCause::Overturned,
        LeavingCause::EndOfTrack => DerailCause::EndOfTrack,
        LeavingCause::PulledOff => DerailCause::PulledOff,
        LeavingCause::Collision | LeavingCause::Road => DerailCause::Collision,
        LeavingCause::OffRails => DerailCause::FlangeClimbed,
    }
}

/// Lends the recorder all it wants to see of the world.
fn look(
    rail: &Railway,
    events: &Events,
    sky: &Sky,
    folk: &Folk,
    (player, vehicle): (PlayerId, Option<VehicleId>),
    (signals, switches): (&[MemCellId], &[TrackId]),
    show: impl FnOnce(&Surroundings<'_>),
) {
    let trains: Vec<_> = rail
        .vehicles
        .vehicles()
        .filter(|vehicle| vehicle.state.enabled)
        .filter_map(|vehicle| Some((vehicle, &rail.vehicles.fleet().vehicle(vehicle.id())?.state)))
        .collect();
    let vehicles: Vec<SeenVehicle<'_>> = trains
        .iter()
        .map(|(vehicle, state)| {
            let id = vehicle.id();
            let body = &vehicle.stock.definition.fiz.body;
            let coupled = |end: End| {
                let coupler = &state.couplers[end];
                let other = coupler.coupled.filter(|_| coupler.couplings.0 != 0)?;
                Some(Coupled {
                    other: other.vehicle,
                    other_side: other.end.index() as u8,
                    flags: CouplingFlags(coupler.couplings.0 as u8),
                })
            };
            let lying = state.off_track.is_lying();
            let overturned = state.derailment.outcome == Outcome::Overturned;
            let train = rail
                .drivers
                .get(id)
                .map_or("", |driver| driver.service.run.name());
            SeenVehicle {
                id,
                name: vehicle.name(),
                kind: &vehicle.stock.type_name,
                train: if train == "none" { "" } else { train },
                length: body.length as f32,
                width: body.width as f32,
                category: vehicle.stock.definition.category_flag() as u8,
                position: vehicle.state.frame.position,
                heading: heading_of(vehicle.state.frame.front),
                speed_kmh: (state.body.velocity * 3.6) as f32,
                driver: driver_of(rail, id),
                couplers: End::BOTH.map(coupled),
                coupler_positions: End::BOTH.map(|end| vehicle.end(end)),
                derailed: vehicle
                    .state
                    .derailment
                    .as_ref()
                    .map(|notice| (notice, overturned)),
                off_track: state.off_track.active.then(|| OffTrack {
                    at_rest: state.off_track.is_at_rest(),
                    cause: leaving_cause(state.off_track.reason, state.derailment.reason),
                    offset: off_axis(vehicle) as f32,
                    roll: state.off_track.roll() as f32,
                    travelled: state.off_track.travelled as f32,
                    lying,
                }),
            }
        })
        .collect();
    let switches: Vec<(TrackId, u8)> = switches
        .iter()
        .map(|track| (*track, rail.network.state(*track).set & 1))
        .collect();
    let signals: Vec<SeenAspect<'_>> = signals
        .iter()
        .filter_map(|cell| {
            let contents = events.cell(*cell)?;
            Some(SeenAspect {
                cell: *cell,
                speed: contents.values[0] as f32,
                next_speed: contents.values[1] as f32,
                command: &contents.text,
            })
        })
        .collect();
    let clock = sky.world().clock();
    let leader = vehicle.and_then(|vehicle| rail.vehicles.driver_in_charge(vehicle).or(Some(vehicle)));
    let timetable = leader
        .and_then(|leader| rail.drivers.get(leader))
        .and_then(timetable_of);
    let is_in = vehicle.is_some_and(|vehicle| {
        folk.aboard(vehicle)
            .any(|walker| walker == crate::people::walker_of(player))
    });
    let cab = vehicle
        .and_then(|vehicle| rail.vehicles.fleet().vehicle(vehicle))
        .map_or(0, |body| body.state.cab.occupied as i8);
    show(&Surroundings {
        time: TimeOfDay {
            year: clock.date().year.clamp(0, i32::from(u16::MAX)) as u16,
            year_day: clock.year_day(),
            second: clock.seconds(),
        },
        player: Watched {
            vehicle,
            in_cab: is_in,
            cab,
        },
        timetable: timetable.as_ref(),
        vehicles: &vehicles,
        switches: &switches,
        signals: &signals,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_go_from_north_to_east_as_the_format_says() {
        let quarter = std::f32::consts::FRAC_PI_2;
        assert_eq!(heading_of(DVec3::Z), 0.0);
        assert!((heading_of(DVec3::X) - quarter).abs() < 1e-6);
        assert!((heading_of(-DVec3::X) + quarter).abs() < 1e-6);
    }

    /// `tests/unit/test_blackbox_cause.cpp`.
    #[test]
    fn a_derailment_in_a_collision_has_one_cause_all_the_way() {
        let of = |cause, reason| leaving_cause(cause, reason);
        assert_eq!(
            of(LeavingCause::PulledOff, Reason::FlankCollision),
            DerailCause::Collision
        );
        assert_eq!(
            of(LeavingCause::Road, Reason::RoadCollision),
            DerailCause::Collision
        );
        assert_eq!(
            of(LeavingCause::Collision, Reason::Overriding),
            DerailCause::Collision
        );
        assert_eq!(
            of(LeavingCause::PulledOff, Reason::PulledOff),
            DerailCause::PulledOff
        );
        assert_eq!(of(LeavingCause::PulledOff, Reason::None), DerailCause::PulledOff);
        assert_eq!(
            of(LeavingCause::OffRails, Reason::FlangeClimb),
            DerailCause::FlangeClimbed
        );
        assert_eq!(
            of(LeavingCause::EndOfTrack, Reason::EndOfTrack),
            DerailCause::EndOfTrack
        );
    }
}
