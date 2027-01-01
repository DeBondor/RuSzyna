// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (report_derailment, report_buffer_stop, report_run_through), world/Event.cpp in what events do to the world
//! The tracks, the wires, the vehicles and their drivers together, as the events see them and act on them.

use std::collections::BTreeSet;
use std::sync::Arc;

use rsz_ai::command::Reading;
use rsz_ai::scene::SignId;
use rsz_ai::{Around, Clock, Drivers, EventSigns, Orders, Settings as DriverSettings};
use rsz_core::glam::DVec3;
use rsz_core::{End, MemCellId, TrackId, VehicleId};
use rsz_events::{Contents, Effect, Events, Note, SceneNode, TrainFacts, VehicleFacts, World};
use rsz_physics::{Event, VehicleCommand};
use rsz_protection::CellContent;
use rsz_scenery::{Animation, DisconnectorState, Name};
use rsz_track::catenary::{Supply, Switch};
use rsz_track::road::Traffic;
use rsz_track::wayside::Told as SignTold;
use rsz_track::{Network, SourceId, Wires};
use rsz_vehicle::world::{Notice, Report, Strike, VehicleWorld};
use rsz_vehicle_def::fiz::Couplings;

use super::timetables::Files;
use crate::happening::Happening;
use crate::load::Content;
use crate::objects::Objects;
use crate::trial::words;

/// The bits of the second number of the cell of an insulated section which tell whether it is taken.
const TAKEN_BITS: i32 = 0xff;
/// So many hits with trains of other machines wait for the session at most.
const MOST_STRIKES: usize = 64;
/// The radio-stop is heard so far \[m\].
pub const RADIO_STOP_REACH: f64 = 2000.0;

/// What the drivers have to know of a frame besides the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Outlook {
    pub clock: Clock,
    pub brightness: f64,
    pub grip: f64,
}

impl Default for Outlook {
    fn default() -> Self {
        Self {
            clock: Clock::default(),
            brightness: 1.0,
            grip: 1.0,
        }
    }
}

/// What is done after the events of a step, since the drivers read the events while they do it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Later {
    Command {
        vehicle: VehicleId,
        command: Contents,
        position: DVec3,
    },
    Crew {
        request: rsz_events::crew::Request,
        activator: Option<VehicleId>,
    },
    Timetable {
        vehicle: VehicleId,
        text: String,
        speed: f64,
        minutes: i32,
    },
}

/// All of the railway but its events.
pub(crate) struct Railway {
    pub content: Arc<Content>,
    pub network: Network,
    pub wires: Wires,
    /// The current of the lines made by types, if the scenery has any.
    pub supply: Option<Supply>,
    pub vehicles: VehicleWorld,
    pub drivers: Drivers,
    pub driver_settings: DriverSettings,
    pub traffic: Traffic,
    pub objects: Objects,
    pub outlook: Outlook,
    /// Vehicles players sit in.
    pub manned: BTreeSet<VehicleId>,
    /// This machine leads the scenery: it runs the events. Else only what moves here is its own.
    pub leads: bool,
    pub later: Vec<Later>,
    /// Effects of the tracks which came of the events.
    pub launched: Vec<rsz_track::Effect>,
    pub out: Vec<Happening>,
    /// What the events did, for the other machines.
    pub told: Option<Vec<Effect>>,
    /// Memory cells whose commands drivers here took, for the machine which leads.
    pub took: Vec<MemCellId>,
    /// Trains here which ran into trains of other machines, for the session to decide.
    pub strikes: Vec<Strike>,
    /// What the events do, in the words of the log of the original, while somebody wants it: the test mode.
    pub log: Option<Vec<String>>,
}

impl World for Railway {
    fn vehicles_on(&self, track: TrackId) -> Vec<VehicleId> {
        self.network.state(track).vehicles.clone()
    }

    fn has_driver(&self, vehicle: VehicleId) -> bool {
        self.vehicles.has_driver(vehicle)
    }

    fn driver_in_charge(&self, vehicle: VehicleId) -> Option<VehicleId> {
        self.vehicles.driver_in_charge(vehicle)
    }

    fn vehicle(&self, vehicle: VehicleId) -> VehicleFacts {
        let Some(facts) = self.vehicles.facts(vehicle) else {
            return VehicleFacts::default();
        };
        VehicleFacts {
            name: facts.name.into(),
            kind: facts.type_name.into(),
            load: facts.load.into(),
            load_amount: facts.load_amount.into(),
            load_limit: facts.load_limit.into(),
            destination: facts.destination.into(),
            direction: if facts.along { 1 } else { -1 },
            power: facts.power,
        }
    }

    fn train(&self, driver: VehicleId) -> Option<TrainFacts> {
        self.drivers.train_facts(driver)
    }

    fn seconds_until_departure(&self, driver: VehicleId, hour: i32, minute: f64) -> f64 {
        self.drivers.seconds_until_departure(driver, hour, minute)
    }

    fn same_train(&self, one: VehicleId, other: VehicleId) -> bool {
        self.vehicles.same_train(one, other)
    }

    fn apply(&mut self, effect: Effect) {
        if let Some(told) = &mut self.told {
            told.push(effect.clone());
        }
        self.carry_out(effect);
    }

    fn note(&mut self, note: Note<'_>) {
        match note {
            Note::TooManyEvents => {
                tracing::warn!("too many events run in one step, the rest waits for the next one");
            }
            Note::Launched { event, by } => self.out.push(Happening::Launched { event, by }),
            Note::CantShow { event, signal } => {
                let event = self.content.program.event_name(event).map_or("", |name| &**name);
                let words =
                    format!("Bad event: \"{event}\", the signal \"{signal}\" can't show that aspect now");
                tracing::warn!("{words}");
                if let Some(log) = &mut self.log {
                    log.push(words);
                }
            }
            _ => {}
        }
        if let Some(log) = &mut self.log {
            match note {
                Note::Launched { event, by } => {
                    let name = self.content.program.event_name(event).map_or("", |name| &**name);
                    let by = by.and_then(|by| self.vehicles.vehicle(by));
                    let by = by.map(|vehicle| format!(" by {}", vehicle.name()));
                    log.push(format!("EVENT LAUNCHED{}: {name}", by.unwrap_or_default()));
                }
                Note::Cell { name, contents } => {
                    let name = name.map_or("", |name| &**name);
                    log.push(words::cell(name, &contents.text, contents.values));
                }
                Note::Put(command) => log.push(words::put(&command.text, command.values)),
                _ => {}
            }
        }
    }
}

impl Railway {
    /// Does what an event asks for. What it does to drivers waits till all events of the step ran.
    pub fn carry_out(&mut self, effect: Effect) {
        self.objects.record(&effect);
        match effect {
            Effect::DriverCommand {
                vehicle,
                command,
                position,
            } => self.later.push(Later::Command {
                vehicle,
                command,
                position,
            }),
            Effect::VehicleCommand {
                vehicle,
                command,
                position,
            } => {
                if !self.moves_elsewhere(vehicle) {
                    put_command(&mut self.vehicles, vehicle, &command, position);
                }
            }
            Effect::Crew { request, activator } => self.later.push(Later::Crew { request, activator }),
            Effect::Switch {
                track,
                state,
                speed,
                lag,
            } => self.throw(track, state, speed, lag),
            Effect::TrackVelocity { track, velocity } => self.network.set_velocity(track, velocity),
            Effect::TrackBuckle { track, buckle } => {
                // where the track has no word of the place, it is drawn by the seed of the session: the same everywhere
                if self.network.buckle(track, &buckle, &mut self.launched) {
                    let launched = |happening: &Happening| match happening {
                        Happening::Launched { event, .. } => Some(*event),
                        _ => None,
                    };
                    self.out.push(Happening::Buckled {
                        track,
                        buckle: self.network.state(track).buckle,
                        by_heat: false,
                        event: self.out.iter().rev().find_map(launched),
                    });
                }
            }
            Effect::Disconnector { name, state } => {
                let switch = match state {
                    DisconnectorState::Closed => Switch::Closed,
                    DisconnectorState::Open => Switch::Open,
                    DisconnectorState::Earthed => Switch::Earthed,
                };
                // the lever is worked elsewhere: which way it goes on is seen by where it came from
                if !self.leads
                    && let Some(before) = self.supply.as_ref().and_then(|supply| supply.state_of(&name))
                {
                    self.objects.worked(&name, before);
                }
                if !self
                    .supply
                    .as_mut()
                    .is_some_and(|supply| supply.switch(&name, switch))
                {
                    tracing::warn!("an event switches the disconnector \"{name}\", which isn't there");
                }
                self.out.push(Happening::Disconnector { name, state });
            }
            Effect::Sound { sound, play } => self.out.push(Happening::Sound { sound, play }),
            Effect::Skin { model, .. } | Effect::Lights { model, .. } => {
                self.out.push(Happening::Model(model));
            }
            Effect::Animate { model, animation } => {
                if self.leads {
                    self.objects.animate(model, &animation);
                }
                self.out.push(match animation {
                    Animation::Rotate { .. } | Animation::Translate { .. } => Happening::Model(model),
                    animation => Happening::Clip { model, animation },
                });
            }
            Effect::Voltage { source, voltage } => {
                self.wires.set_voltage(SourceId(source.0), voltage.into());
            }
            Effect::Visible {
                node: SceneNode::Model(model),
                ..
            } => self.out.push(Happening::Model(model)),
            Effect::Visible { .. } => {}
            Effect::Friction(friction) => {
                let mut settings = *self.vehicles.settings();
                settings.friction = friction;
                self.vehicles.set_settings(settings);
            }
            Effect::Message(text) => self.out.push(Happening::Message(text)),
            Effect::Timetable {
                vehicle,
                text,
                speed,
                minutes,
            } => self.later.push(Later::Timetable {
                vehicle,
                text,
                speed,
                minutes,
            }),
        }
    }

    /// Throws a switch, or locks and releases a turntable, as an event does.
    pub fn throw(&mut self, track: TrackId, state: i32, speed: Option<f32>, lag: Option<f32>) {
        let rules = self.vehicles.run_through_rules();
        let known = self.network.state(track);
        let before = known.set;
        let damaged = known.run_through && (state & 1) as u8 != before;
        if damaged && (rules.refuses_throws || rules.tells_damage) {
            let refused = rules.refuses_throws;
            self.out.push(Happening::SwitchRefused { track, refused });
        }
        // 0 and below 0: as before
        let (speed, lag) = (speed.unwrap_or(0.0), lag.unwrap_or(-1.0));
        self.network
            .throw_by(track, state, speed, lag, &rules, &mut self.launched);
        let path = self.network.state(track).set;
        if path != before {
            self.out.push(Happening::Switch { track, path });
        }
    }

    /// Lets drivers do something, with all they look at around them.
    pub fn with_drivers<R>(
        &mut self,
        events: &mut Events,
        work: impl FnOnce(&mut Drivers, &mut Around<'_>) -> R,
    ) -> R {
        let written = events.written_signals().cloned();
        let mut signs = EventSigns::new(events)
            .with_roads(&self.content.roads, &self.traffic)
            .with_wires(&self.wires);
        if let Some(written) = &written {
            signs = signs.with_written(&**written);
        }
        let mut signs = Listening {
            signs,
            took: Vec::new(),
        };
        let timetables = Files {
            files: &self.content.files,
            minutes_later: (self.content.hours_later * 60.0).round() as i32,
        };
        let Outlook {
            clock,
            brightness,
            grip,
        } = self.outlook;
        let mut around = Around {
            vehicles: &mut self.vehicles,
            network: &self.network,
            signs: &mut signs,
            timetables: &timetables,
            settings: self.driver_settings,
            clock,
            brightness,
            grip,
        };
        let result = work(&mut self.drivers, &mut around);
        let Listening { signs, took } = signs;
        for effect in signs.effects {
            self.apply(effect);
        }
        if !self.leads {
            self.took.extend(took);
        }
        result
    }

    /// Does what waited for the end of the events, in its order.
    pub fn catch_up(&mut self, events: &mut Events) {
        // what a driver does with a command may set off another one; there are only so many cells to be read
        for _ in 0..16 {
            if self.later.is_empty() {
                return;
            }
            for later in std::mem::take(&mut self.later) {
                self.do_later(events, later);
            }
        }
        tracing::warn!("commands of events set off each other without end, the rest is dropped");
        self.later.clear();
    }

    fn do_later(&mut self, events: &mut Events, later: Later) {
        match later {
            Later::Command {
                vehicle,
                command,
                position,
            } => self.command_driver(events, vehicle, &command, position),
            Later::Timetable {
                vehicle,
                text,
                speed,
                minutes,
            } => {
                if let Err(why) = self.give_timetable(events, vehicle, &text, speed, minutes) {
                    tracing::warn!("a timetable of a script: {why}");
                }
            }
            Later::Crew { request, activator } => {
                let manned = std::mem::take(&mut self.manned);
                let named = match &request.vehicle {
                    Some(name) => self.vehicles.find(name),
                    None => activator,
                };
                let in_charge = self.log.as_ref().and(named).map(|driver| {
                    let owned = self.vehicles.vehicles();
                    owned
                        .filter(|vehicle| vehicle.state.owner == Some(driver))
                        .count()
                });
                let decision = self.with_drivers(events, |drivers, around| {
                    drivers.change_crew(around, &request, activator, &manned)
                });
                self.manned = manned;
                tracing::debug!(?decision, "a command of an event about a driver");
                if let (Some(log), Some(decision)) = (&mut self.log, decision) {
                    let own = activator
                        .and_then(|id| self.vehicles.vehicle(id))
                        .map(|own| own.name());
                    let name = request.vehicle.as_deref().or(own).unwrap_or_default();
                    log.push(format!("Crew: [{name}] {}", words::crew(decision)));
                    if let (rsz_events::crew::Decision::Remove, Some(count)) = (decision, in_charge) {
                        log.push(words::in_charge(name, count));
                    }
                }
            }
        }
    }

    /// A command for the driver of a vehicle, or for the vehicle itself where nobody drives.
    pub fn command_driver(
        &mut self,
        events: &mut Events,
        vehicle: VehicleId,
        command: &Contents,
        position: DVec3,
    ) {
        if self.moves_elsewhere(vehicle) {
            // it is told the machine which moves it, with all other effects
            return;
        }
        let taken = self.with_drivers(events, |drivers, around| {
            drivers.command(around, vehicle, command, Some(position))
        });
        if !taken {
            put_command(&mut self.vehicles, vehicle, command, position);
        }
    }

    pub fn moves_elsewhere(&self, vehicle: VehicleId) -> bool {
        let known = self.vehicles.vehicle(vehicle);
        known.is_some_and(|vehicle| vehicle.is_replica())
    }

    /// Carries out what came of the movement of the vehicles and of the tracks: the effects first, then the events, then the
    /// notices.
    pub fn take_report(&mut self, events: &mut Events, report: Report) {
        // where buffers caught or a coupler broke, the driver counts his train again
        let mut recount = BTreeSet::new();
        for event in &report.events {
            match event.event {
                // whose vehicle it is which caught, else who sits in it (`updateCouplingState`); nobody of a wagon just met
                Event::ConsistChanged { .. } => {
                    let owner = self
                        .vehicles
                        .vehicle(event.vehicle)
                        .and_then(|own| own.state.owner);
                    let known = owner.unwrap_or(event.vehicle);
                    let driver = self.drivers.get(known).map(|_| known);
                    recount.extend(driver.or_else(|| self.leader_near(event.vehicle)));
                }
                Event::CouplerBroke { .. } => recount.extend(self.leader_near(event.vehicle)),
                _ => {}
            }
        }
        for effect in report.effects {
            self.take_effect(events, effect);
        }
        for event in report.events {
            self.out.push(Happening::Vehicle(event));
        }
        for notice in report.notices {
            self.announce(events, notice);
        }
        for (vehicle, sign) in report.signs {
            self.out.push(Happening::Sign(vehicle, sign));
        }
        for (vehicle, tiding) in report.tidings {
            self.out.push(Happening::Tiding(vehicle, tiding));
        }
        // without a session nobody asks for them, and there are none
        self.strikes.extend(report.strikes);
        self.strikes.truncate(MOST_STRIKES);
        for vehicle in report.removed {
            self.out.push(Happening::Removed(vehicle));
        }
        for id in recount {
            self.with_drivers(events, |drivers, around| {
                drivers.look_over(around, id, Orders::CONNECT)
            });
        }
    }

    /// The driver who leads the train a vehicle is in now.
    pub fn leader_near(&self, id: VehicleId) -> Option<VehicleId> {
        let train = self.vehicles.train(id, End::Front, Couplings::COUPLER);
        let leads = |id: &VehicleId| self.drivers.get(*id).is_some_and(|driver| driver.flags.primary);
        train.into_iter().map(|(id, _)| id).find(leads)
    }

    /// Carries out the effects of the tracks which came of the events themselves.
    pub fn take_launched(&mut self, events: &mut Events) {
        for _ in 0..16 {
            if self.launched.is_empty() {
                return;
            }
            for effect in std::mem::take(&mut self.launched) {
                self.take_effect(events, effect);
            }
        }
    }

    fn take_effect(&mut self, events: &mut Events, effect: rsz_track::Effect) {
        match effect {
            rsz_track::Effect::Event {
                event,
                vehicle,
                behind,
            } if self.leads => {
                let now = events.state().moment().now;
                let waiting = behind.and_then(|behind| events.queued_time(behind));
                let delay = waiting.map_or(0.0, |time| rsz_events::delay_behind(time, now));
                events.launch_later(self, event, vehicle, delay);
            }
            rsz_track::Effect::Section { section, busy } if self.leads => {
                let cell = self.network.sections().get(section.index());
                if let Some(cell) = cell.and_then(|section| section.cell) {
                    mark_section(events, cell, busy);
                }
            }
            rsz_track::Effect::Moved { track } => {
                self.put_back(track);
                self.tell_heat(track);
                self.out.push(Happening::TrackMoved(track));
            }
            // the vehicles have seen to the switches they ran through, the drivers look at the current by themselves, and the
            // machine which leads the scenery sees to its events
            rsz_track::Effect::Event { .. }
            | rsz_track::Effect::Section { .. }
            | rsz_track::Effect::Overhead { .. }
            | rsz_track::Effect::RunThrough { .. }
            | rsz_track::Effect::Derailed { .. } => {}
        }
    }

    /// A track which moved and no event did it was buckled by the heat.
    fn tell_heat(&mut self, track: TrackId) {
        let buckle = self.network.state(track).buckle;
        let is_told = |happening: &Happening| matches!(happening, Happening::Buckled { track: told, .. } if *told == track);
        if buckle.is_some() && !self.out.iter().any(is_told) {
            self.out.push(Happening::Buckled {
                track,
                buckle,
                by_heat: true,
                event: None,
            });
        }
    }

    /// What stands on a turntable turns with it.
    fn put_back(&mut self, track: TrackId) {
        if self
            .network
            .track(track)
            .is_none_or(|track| track.table.is_none())
        {
            return;
        }
        for id in self.network.state(track).vehicles.clone() {
            let Some(place) = self.vehicles.train_place(id, &self.network) else {
                continue;
            };
            let half = self
                .vehicles
                .vehicle(id)
                .map_or(0.0, |vehicle| 0.5 * vehicle.stock.definition.length());
            if place.track == track {
                let end = place.along + half;
                self.vehicles
                    .move_to(&mut self.network, id, track, end, place.reversed);
            }
        }
    }

    fn announce(&mut self, events: &mut Events, notice: Notice) {
        if self.leads {
            let content = notice.content();
            let contents = Contents::new(content.text, content.values);
            for name in notice.names() {
                events.announce(self, &name, &contents, Some(notice.vehicle()));
            }
        }
        self.out.push(Happening::Accident(notice));
    }

    /// The radio-stop reaches every train within 2 km whose radio is on (`basic_region::RadioStop`).
    pub fn radio_stop(&mut self, events: &mut Events, position: DVec3) {
        self.hear_radio_stop(events, position);
        self.out.push(Happening::RadioStop { position });
    }

    /// The same for one somebody else gave: nobody is told of it once more.
    pub fn hear_radio_stop(&mut self, events: &mut Events, position: DVec3) {
        let near: Vec<VehicleId> = self
            .vehicles
            .own_vehicles()
            .filter(|vehicle| vehicle.state.frame.position.distance(position) <= RADIO_STOP_REACH)
            .map(|vehicle| vehicle.id())
            .collect();
        for id in near {
            self.with_drivers(events, |drivers, around| drivers.radio_stop(around, id));
        }
    }
}

/// The signs as the drivers read them, with an ear for the commands they take.
struct Listening<'a> {
    signs: EventSigns<'a>,
    took: Vec<MemCellId>,
}

impl rsz_ai::Signs for Listening<'_> {
    fn of_track(&self, track: TrackId, towards_end: bool) -> Vec<SignId> {
        self.signs.of_track(track, towards_end)
    }

    fn read(&self, sign: SignId) -> Option<Reading> {
        self.signs.read(sign)
    }

    fn changes_speed(&self, track: TrackId) -> bool {
        self.signs.changes_speed(track)
    }

    fn name(&self, sign: SignId) -> Option<Name> {
        self.signs.name(sign)
    }

    fn take(&mut self, cell: MemCellId) -> Option<Contents> {
        self.took.push(cell);
        self.signs.take(cell)
    }

    fn has_wire_over(&self, base: DVec3, front: DVec3, half_width: f64) -> bool {
        self.signs.has_wire_over(base, front, half_width)
    }
}

/// The second number of the cell of an insulated section tells whether it is taken.
fn mark_section(events: &mut Events, cell: MemCellId, busy: bool) {
    let value = events.cell(cell).map_or(0.0, |cell| cell.values[1]) as i32;
    let value = if busy { value | 1 } else { value & !TAKEN_BITS };
    events.write_cell(cell, None, [None, Some(f64::from(value))]);
}

/// A command by its name for a vehicle itself.
pub(crate) fn put_command(
    vehicles: &mut VehicleWorld,
    vehicle: VehicleId,
    command: &Contents,
    position: DVec3,
) {
    let [value1, value2] = command.values;
    let command = VehicleCommand::PutCommand {
        text: command.text.to_string(),
        value1,
        value2,
        location: position,
    };
    if let Err(error) = vehicles.command(vehicle, command) {
        tracing::debug!("{error}");
    }
}

/// The signs of the scenery as the track side of the train protection reads them.
pub(crate) struct Trackside<'a>(pub &'a Events);

impl rsz_track::wayside::Signs for Trackside<'_> {
    fn sign(&self, event: rsz_core::EventId) -> Option<SignTold<'_>> {
        let sign = self.0.sign(event)?;
        Some(SignTold {
            command: (&**sign.command).into(),
            values: sign.values,
            position: sign.position,
            from_cell: sign.cell.is_some(),
        })
    }

    fn children(&self, event: rsz_core::EventId) -> Vec<rsz_core::EventId> {
        self.0
            .program()
            .children(event)
            .map(|child| child.event)
            .collect()
    }

    fn cell_named(&self, name: &str) -> Option<SignTold<'_>> {
        let cell = self.0.program().cell(name)?;
        let contents = self.0.cell(cell)?;
        Some(SignTold {
            command: (&*contents.text).into(),
            values: contents.values,
            position: self.0.program().cell_position(cell)?,
            from_cell: true,
        })
    }

    fn cell(&self, cell: MemCellId) -> Option<CellContent> {
        let contents = self.0.cell(cell)?;
        Some(CellContent {
            text: contents.text.to_string(),
            value1: contents.values[0],
            value2: contents.values[1],
        })
    }
}
