// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/blackboxrecorder.cpp
//! The black box and the driving log of a player, filled from the running simulation.

use std::io;
use std::path::{Path, PathBuf};

use rsz_ai::{Driver, Orders, Telling, Told};
use rsz_core::{End, MemCellId, PlayerId, TrackId, VehicleId};
use rsz_dynamics::derailment::Notice;
use rsz_events::{Events, Passage};
use rsz_physics::VehicleState;
use rsz_physics::types::{BySide, Side};
use rsz_record::blackbox::{
    BlackBox, CabDevices, CabFlags, CabSample, ComputerReference, Coupled, CouplingFlags, DerailCause, Due,
    Engine, HornPoint, Lights, Limits, LocalTime, Map, MapSignal, MapTrack, Movement, OffTrack, Passed,
    PassingFlags, Player as Watched, Recorder, SecurityFlags, SeenAspect, SeenVehicle, Start, State,
    StationKind, StopPoint, Surroundings, TimeOfDay, Timetable, TimetableRow, View, Visit, Ways, stop_heading,
};
use rsz_record::drive::{DriveLog, Score};
use rsz_record::tape::Tapes;
use rsz_scenery::timetable::{STOP_POINT, station_ascii};
use rsz_scenery::{TrackKind, Way};
use rsz_track::Network;
use rsz_vehicle::world::WorldVehicle;
use rsz_vehicle_def::fiz::EngineKind;

use crate::happening::Happening;
use crate::people::Folk;
use crate::sim::desks::Desks;
use crate::sim::railway::Railway;
use crate::sim::sky::Sky;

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
        })
    }

    /// What a player did with a key.
    pub(crate) fn command(&mut self, player: PlayerId, vehicle: Option<VehicleId>, name: &str, pressed: bool, value: [f64; 2]) {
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
                    let Some((own, state)) = seen(rail, *vehicle) else { continue };
                    let overturned = state.off_track.is_lying();
                    recording.recorder().derailed(
                        *vehicle,
                        notice,
                        overturned,
                        own.state.frame.position,
                        own.state.frame.heading() as f32,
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
            && let Some(view) = recording.view.clone()
        {
            recording.recorder().camera(view);
        }
        if due.look {
            let (signals, switches) = (recording.signals.clone(), recording.switches.clone());
            look(rail, events, sky, folk, (player, vehicle), (&signals, &switches), |now| {
                recording.recorder().look(now);
            });
        }
    }

    /// Passes on what a driver told.
    pub(crate) fn hear(&mut self, telling: &Telling, rail: &Railway, events: &Events) {
        if let (Told::PhysicsLog(line), Some(tapes)) = (&telling.what, &mut self.tapes) {
            let name = rail.vehicles.vehicle(telling.by).map_or("", |vehicle| vehicle.name());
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
                    rsz_record::blackbox::Driver::Person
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
    pub fn begin_recording(&mut self, begin: &Begin) -> io::Result<()> {
        self.records.end();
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
        });
        Ok(())
    }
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
                .map(|step| path.point_at(path.length() * step as f64 / steps as f64).as_vec3())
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
                name: program.event_name(event).map(ToString::to_string).unwrap_or_default(),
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
        Some(driver) if driver.person => rsz_record::blackbox::Driver::Person,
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

/// The cause as the format has it, closest to what derailed the vehicle.
fn cause_of(notice: &Notice, overturned: bool) -> DerailCause {
    use rsz_dynamics::derailment::Reason;
    match notice.why {
        Reason::Overturned => DerailCause::Overturned,
        Reason::Buckle if overturned => DerailCause::Overturned,
        Reason::EndOfTrack => DerailCause::EndOfTrack,
        Reason::PulledOff => DerailCause::PulledOff,
        Reason::Collision | Reason::Overriding | Reason::PushedOff => DerailCause::Collision,
        _ => DerailCause::FlangeClimbed,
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
            let train = rail.drivers.get(id).map_or("", |driver| driver.service.run.name());
            SeenVehicle {
                id,
                name: vehicle.name(),
                kind: &vehicle.stock.type_name,
                train: if train == "none" { "" } else { train },
                length: body.length as f32,
                width: body.width as f32,
                category: vehicle.stock.definition.category_flag() as u8,
                position: vehicle.state.frame.position,
                heading: vehicle.state.frame.heading() as f32,
                speed_kmh: (state.body.velocity * 3.6) as f32,
                driver: driver_of(rail, id),
                couplers: End::BOTH.map(coupled),
                coupler_positions: End::BOTH.map(|end| vehicle.end(end)),
                derailed: vehicle.state.derailment.as_ref().map(|notice| (notice, lying)),
                off_track: state.off_track.active.then(|| OffTrack {
                    at_rest: state.off_track.is_at_rest(),
                    cause: vehicle
                        .state
                        .derailment
                        .as_ref()
                        .map_or(DerailCause::FlangeClimbed, |notice| cause_of(notice, lying)),
                    offset: state.body.offset_across as f32,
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
        folk.aboard(vehicle).any(|walker| walker == crate::people::walker_of(player))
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

fn small(value: i32) -> i8 {
    value.clamp(i32::from(i8::MIN), i32::from(i8::MAX)) as i8
}

/// A look at the train a player drives.
fn sample(rail: &Railway, desks: &Desks, id: VehicleId) -> Option<CabSample> {
    let (vehicle, occupied) = seen(rail, id)?;
    let leader = rail.vehicles.driver_in_charge(id).unwrap_or(id);
    let owner = rail.drivers.get(leader).or_else(|| rail.drivers.get(id));
    let controlling_id = owner.map_or(id, |owner| owner.controlling);
    let (engine, controlling) = seen(rail, controlling_id).unwrap_or((vehicle, occupied));
    let powered_id = rail.vehicles.find_powered(id);
    let powered = seen(rail, powered_id);
    let train = rail
        .vehicles
        .train(id, End::Front, rsz_vehicle_def::fiz::Couplings::COUPLER);
    let ends = {
        // the head is where the driver of the train goes to
        let mut ends = [train.first().copied(), train.last().copied()];
        if !vehicle.state.along {
            ends.reverse();
        }
        ends.map(|end| end.map_or(id, |(id, _)| id))
    };
    let outward = |of: VehicleId, head: bool| {
        let own = rail.vehicles.vehicle(of);
        let along = own.is_none_or(|own| own.state.along);
        if head == along { End::Front } else { End::Rear }
    };
    let lit = |of: VehicleId, head: bool| {
        seen(rail, of).map_or(Lights(0), |(_, state)| {
            Lights(state.electrics.lights.lit[outward(of, head)].0)
        })
    };
    let equipped = |of: VehicleId, head: bool| {
        rail.vehicles
            .vehicle(of)
            .map_or(Lights(0), |own| Lights(own.stock.look.lamps(outward(of, head)).0))
    };
    let mut sample = CabSample::new(0.0, rsz_record::blackbox::VehicleNo::MIN);
    sample.position = vehicle.state.frame.position;
    sample.speed_kmh = (occupied.body.velocity * 3.6) as f32;
    if let Some((own, state)) = powered {
        let same_way = if own.state.along == vehicle.state.along { 1.0 } else { -1.0 };
        let diameter = own.stock.definition.fiz.wheels.diameter;
        let turns = state.body.wheels.revolutions;
        sample.wheel_speed_kmh = (same_way * std::f64::consts::PI * diameter * turns * 3.6) as f32;
    }
    sample.acceleration = controlling.body.acceleration as f32;
    sample.lateral_acceleration = occupied.body.lateral as f32;
    if let Some(owner) = owner {
        let orders = owner.assignment.list.current();
        sample.movement = if orders.any(Orders::OBEY_TRAIN) {
            Movement::Train
        } else if orders.any(Orders::SHUNT.with(Orders::LOOSE_SHUNT).with(Orders::CONNECT)) {
            Movement::Shunting
        } else {
            Movement::Idle
        };
    }
    sample.odometer_km = occupied.body.distance as f32;
    sample.driver = driver_of(rail, id);
    let security = &controlling.security.protection.security;
    let outputs = &controlling.security.outputs;
    sample.flags = CabFlags(all_of(&[
        (true, CabFlags::IN_CAB.0),
        (owner.is_some_and(|owner| owner.flags.active), CabFlags::COMPUTER_VALID.0),
        (security.is_blinking(), CabFlags::ALERTER_BLINKING.0),
        (security.is_beeping(), CabFlags::ALERTER_BEEPING.0),
        (controlling.body.wheels.slipping, CabFlags::WHEEL_SLIP.0),
        (
            occupied.security.protection.radio_stop_state().is_braking(),
            CabFlags::RADIO_STOP.0,
        ),
        (occupied.air.brakes.alarm_chain, CabFlags::ALARM_CHAIN.0),
    ]));
    sample.security = SecurityFlags(all_of(&[
        (security.is_vigilance_blinking(), SecurityFlags::VIGILANCE.0),
        (outputs.cab_signal_lamp, SecurityFlags::CAB_SIGNAL.0),
        (security.is_beeping(), SecurityFlags::VIGILANCE_BEEPING.0),
        (security.is_cab_signal_beeping(), SecurityFlags::CAB_SIGNAL_BEEPING.0),
        (security.is_braking(), SecurityFlags::BRAKING.0),
    ]));
    sample.main_controller = small(controlling.controllers.main);
    sample.secondary_controller = small(controlling.controllers.second);
    sample.reverser = small(controlling.controllers.direction);
    let brakes = &occupied.air.brakes;
    sample.train_brake = brakes.levers.handle_smooth as f32;
    sample.local_brake = brakes.levers.independent as f32;
    sample.brake_cylinder = brakes.cylinder_pressure as f32;
    sample.brake_pipe = occupied.air.brake_pipe.pressure as f32;
    sample.motor_current = controlling.traction.motor_current as f32;
    sample.devices = devices_of(occupied, controlling);
    sample.main_reservoir = controlling.air.supply.main_reservoir_pressure as f32;
    sample.voltage = controlling.traction.engine_voltage as f32;
    sample.engine_rpm = (controlling.traction.revolutions.abs() * 60.0) as f32;
    (sample.lights_head, sample.lights_tail) = (lit(ends[0], true), lit(ends[1], false));
    (sample.equipped_head, sample.equipped_tail) = (equipped(ends[0], true), equipped(ends[1], false));
    sample.cab = small(occupied.cab.occupied);
    sample.engine = match engine.stock.definition.fiz.engine.kind {
        EngineKind::ElectricSeriesMotor => Engine::Electric,
        EngineKind::ElectricInductionMotor => Engine::ElectricInduction,
        EngineKind::DieselEngine => Engine::Diesel,
        EngineKind::DieselElectric => Engine::DieselElectric,
        EngineKind::SteamEngine => Engine::Steam,
        _ => Engine::None,
    };
    sample.brake_delay = brakes.delay_setting.bits();
    let channel = desks.get(id).map_or(1, |desk| desk.cab.radio_channel());
    sample.radio_channel = channel.clamp(0, 255) as u8;
    sample.driver_valve = brakes.handle.control_pressure() as f32;
    sample.feed_pipe = occupied.air.main_pipe.pressure as f32;
    let diesel = &controlling.diesel;
    sample.oil_pressure = diesel.oil_pump.pressure;
    sample.water_temperature = diesel.heat.water_temperature;
    sample.oil_temperature = diesel.heat.oil_temperature;
    sample.engine_temperature = diesel.heat.engine_temperature;
    sample.speed_control_kmh = controlling.controllers.speed_control.desired_speed as f32;
    sample.engine_power = controlling.traction.engine_power as f32;
    sample.hand_brake = small(brakes.levers.hand_brake);
    sample.brake_mode = brakes.operating_mode.bits();
    sample.horn = occupied.cab.horns.0;
    sample.integrated_controller = controlling.controllers.integrated.demand as f32;
    sample.clutch = diesel.engine.clutch as f32;
    sample.converter_fill = diesel.converter.fill as f32;
    sample.train_brake_cylinder = train
        .iter()
        .filter_map(|(id, _)| seen(rail, *id))
        .map(|(_, state)| state.air.brakes.cylinder_pressure as f32)
        .fold(sample.brake_cylinder, f32::max);
    if let Some(owner) = owner.filter(|owner| owner.flags.active) {
        sample.computer = computer(owner, occupied);
    }
    Some(sample)
}

/// What the computer would do ([`Driver::reference`], which wants the whole world around it).
fn computer(owner: &Driver, occupied: &VehicleState) -> ComputerReference {
    let (limit, distance) = owner.next_speed_limit();
    let is_new = limit != owner.speeds.desired as i32;
    let timetable = owner.service.run.max_speed;
    let track = occupied.body.track.max_speed;
    ComputerReference {
        target_kmh: owner.speeds.desired as f32,
        next_limit_kmh: is_new.then_some(limit as f32),
        next_limit_distance: is_new.then_some(distance as f32),
        acceleration: owner.speeds.acceleration as f32,
        braking_distance: owner.braking.distance as f32,
        timetable_limit_kmh: (timetable > 0.0).then_some(timetable as f32),
        track_limit_kmh: (track >= 0.0).then_some(track as f32),
    }
}

/// The bits of all which are so.
fn all_of<T: Copy + Default + std::ops::BitOr<Output = T>>(bits: &[(bool, T)]) -> T {
    let set = bits.iter().filter(|(is_so, _)| *is_so);
    set.fold(T::default(), |all, (_, bit)| all | *bit)
}

/// The switches of the train: those of the vehicle of the player, and those of the one with the motors.
fn devices_of(occupied: &VehicleState, controlling: &VehicleState) -> CabDevices {
    use CabDevices as D;
    let electrics = &controlling.electrics;
    let main = &controlling.traction.main;
    let doors = &occupied.doors;
    let BySide(_) = &doors.sides;
    let (left, right) = (&doors.sides[Side::Left], &doors.sides[Side::Right]);
    let blowers = &controlling.traction.blowers;
    let battery = occupied.electrics.low_voltage.battery_on || electrics.low_voltage.battery_on;
    let speed_control = controlling.controllers.speed_control.active;
    CabDevices(all_of(&[
        (battery, D::BATTERY.0),
        (main.line_breaker.closed, D::MAIN_BREAKER.0),
        (electrics.pantographs[End::Front].active, D::PANTOGRAPH_FRONT.0),
        (electrics.pantographs[End::Rear].active, D::PANTOGRAPH_REAR.0),
        (electrics.converter.running, D::CONVERTER.0),
        (controlling.air.supply.compressor.running, D::COMPRESSOR.0),
        (main.contactors.closed, D::LINE_CONTACTORS.0),
        (controlling.traction.fuse_blown, D::OVERLOAD_RELAY.0),
        (controlling.body.sand.dosing, D::SANDING.0),
        (!occupied.cab.horns.is_none(), D::HORN.0),
        (!left.closed, D::DOORS_LEFT.0),
        (!right.closed, D::DOORS_RIGHT.0),
        (occupied.cab.radio, D::RADIO.0),
        (electrics.heating.on, D::HEATING.0),
        (occupied.air.brakes.spring.active, D::SPRING_BRAKE.0),
        (controlling.controllers.shunt_mode, D::SHUNT_MODE.0),
        (occupied.cab.departure_signal, D::DEPARTURE_SIGNAL.0),
        (left.open_permit, D::DOOR_PERMIT_LEFT.0),
        (right.open_permit, D::DOOR_PERMIT_RIGHT.0),
        (doors.step_enabled, D::DOOR_STEP.0),
        (doors.lock_enabled, D::DOOR_LOCK.0),
        (doors.locked, D::DOORS_LOCKED.0),
        (occupied.air.brakes.distributor.base().releaser(), D::BRAKE_RELEASER.0),
        (controlling.diesel.fuel_pump.active, D::FUEL_PUMP.0),
        (controlling.diesel.oil_pump.active, D::OIL_PUMP.0),
        (blowers[End::Front].active || blowers[End::Rear].active, D::MOTOR_BLOWERS.0),
        (controlling.diesel.heat.engine_is_hot, D::ENGINE_HOT.0),
        (speed_control, D::SPEED_CONTROL.0),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_add_up() {
        assert_eq!(all_of(&[(true, 1_u8), (false, 2), (true, 4)]), 5);
        assert_eq!(all_of::<u32>(&[]), 0);
        assert_eq!((small(300), small(-300), small(7)), (127, -128, 7));
    }
}
