// SPDX-License-Identifier: MPL-2.0
//! What a driver sees of the world and acts on. No other module of the crate asks the other crates for places, vehicles and
//! signs, so that what a driver needs of them can be read here.

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, MemCellId, TrackId, VehicleId};
use rsz_events::signalling::{Head, Indication, SignalCell, SignalTable};
use rsz_events::{Contents, Effect, Events, Passage};
use rsz_physics::{Vehicle, VehicleCommand, VehicleDefinition, VehicleState};
use rsz_scenery::Name;
use rsz_scenery::timetable::{Timetable, Unread};
use rsz_track::road::{OrderId, RoadOrder, Roads, Traffic};
use rsz_track::{Network, Wires, still};
use rsz_vehicle::world::{VehicleWorld, WorldVehicle};
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use crate::command::Reading;
use crate::driver::Driver;
use crate::physics_log::PhysicsLog;
use crate::signal_scope;
use crate::told::{Telling, Told};

/// What a driver reads ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SignId {
    /// An event of the scenery: a signal or a sign.
    Event(EventId),
    /// An order for who goes along a lane: a junction to give way at, a closed crossing (`road_order`).
    Road(TrackId, OrderId),
}

/// The signs along the tracks, and the memory cells behind them.
pub trait Signs {
    /// What a driver reads ahead on a track: its passive events, of those set off on leaving it by its end, or by its start; and
    /// what is ordered at the end of a lane.
    fn of_track(&self, track: TrackId, towards_end: bool) -> Vec<SignId>;

    /// What a sign says now. Nothing for one which isn't for reading.
    fn read(&self, sign: SignId) -> Option<Reading>;

    /// Whether events change the speed limit of a track: a driver looks at such a one again and again.
    fn changes_speed(&self, track: TrackId) -> bool;

    /// The name of the event, for reports.
    fn name(&self, sign: SignId) -> Option<Name>;

    /// A driver whose train stands before a cell takes the command it has. The cell doesn't give it again.
    fn take(&mut self, cell: MemCellId) -> Option<Contents>;

    /// Whether there is a wire a pantograph could be raised to: the base of its arms, the front of its vehicle, and half the width
    /// of its strip \[m\] (`wire_over`). Without the wires none is there.
    fn has_wire_over(&self, base: DVec3, front: DVec3, half_width: f64) -> bool {
        let _ = (base, front, half_width);
        false
    }
}

/// The signals written as statements of the scenery (`node ... signal ... endsignal`).
pub trait WrittenSignals: std::fmt::Debug {
    /// What the signal of a memory cell (`<signal>_sem_mem`, `<signal>_sem_distmem`) tells, with its head, while the cell holds
    /// what the signal wrote there: an event of the scenery may write to the cell too, and then that counts
    /// (`SignalTable::ToldBy`). None for a cell of no signal.
    fn told_by(&self, cell: &str, held: &SignalCell) -> Option<(Indication, Head)>;
}

impl WrittenSignals for SignalTable {
    fn told_by(&self, cell: &str, held: &SignalCell) -> Option<(Indication, Head)> {
        SignalTable::told_by(self, cell, held)
    }
}

/// How high over its base a pantograph reaches for the wire, more than any does \[m\] (`pantographReach`).
const PANTOGRAPH_REACH: f64 = 3.5;

/// [`Signs`] of the events of a scenery.
///
/// A command taken from a cell can set off the event `<cell>:sent`. What that one does at once is gathered in `effects`, for the
/// caller to carry out after the drivers.
#[derive(Debug)]
pub struct EventSigns<'a> {
    /// The events.
    pub events: &'a mut Events,
    /// What was done to the world.
    pub effects: Vec<Effect>,
    /// The roads of newer sceneries, whose junctions and crossings hold the cars.
    pub roads: Option<(&'a Roads, &'a Traffic)>,
    /// The wires, for who looks for one over his pantographs.
    pub wires: Option<&'a Wires>,
    /// The signals written as statements, for where their speeds end.
    pub written: Option<&'a dyn WrittenSignals>,
}

impl<'a> EventSigns<'a> {
    /// Of these events.
    pub fn new(events: &'a mut Events) -> Self {
        Self {
            events,
            effects: Vec::new(),
            roads: None,
            wires: None,
            written: None,
        }
    }

    /// With these wires over the tracks.
    pub fn with_wires(mut self, wires: &'a Wires) -> Self {
        self.wires = Some(wires);
        self
    }

    /// With these signals written as statements.
    pub fn with_written(mut self, signals: &'a dyn WrittenSignals) -> Self {
        self.written = Some(signals);
        self
    }

    /// What the signal a sign reads tells, if it is written as a statement.
    fn told_by(&self, sign: &rsz_events::Sign<'_>) -> Option<(Indication, Head)> {
        let name = self.events.program().cell_name(sign.cell?)?;
        let held = SignalCell {
            command: sign.command.clone(),
            values: sign.values,
        };
        self.written?.told_by(name, &held)
    }

    /// With these roads and what goes on there.
    pub fn with_roads(mut self, roads: &'a Roads, traffic: &'a Traffic) -> Self {
        self.roads = Some((roads, traffic));
        self
    }

    fn orders(&self, lane: TrackId) -> impl Iterator<Item = RoadOrder> {
        let roads = self.roads.iter();
        roads.flat_map(move |(roads, traffic)| roads.orders(traffic, lane))
    }
}

/// A world which only listens: an event set off here waits in the queue, or changes cells.
struct Gather<'a>(&'a mut Vec<Effect>);

impl rsz_events::World for Gather<'_> {
    fn vehicles_on(&self, _: TrackId) -> Vec<VehicleId> {
        Vec::new()
    }
    fn has_driver(&self, _: VehicleId) -> bool {
        false
    }
    fn driver_in_charge(&self, _: VehicleId) -> Option<VehicleId> {
        None
    }
    fn apply(&mut self, effect: Effect) {
        self.0.push(effect);
    }
}

impl Signs for EventSigns<'_> {
    fn of_track(&self, track: TrackId, towards_end: bool) -> Vec<SignId> {
        let program = self.events.program();
        let passage = if towards_end {
            Passage::ByEnd
        } else {
            Passage::ByStart
        };
        let events = program.track_events(track, passage, true);
        let passive = events.iter().copied().filter(|event| program.is_passive(*event));
        // a lane is gone along one way only
        let orders = self.orders(track).filter(|_| towards_end);
        passive
            .map(SignId::Event)
            .chain(orders.map(|order| SignId::Road(track, order.id)))
            .collect()
    }

    fn read(&self, sign: SignId) -> Option<Reading> {
        match sign {
            SignId::Event(event) => self.events.sign(event).map(|sign| {
                let told = self.told_by(&sign);
                Reading {
                    speed_end: told.map_or_else(Default::default, |(told, head)| {
                        signal_scope::end_of(&told, &head)
                    }),
                    ..Reading::of(&sign)
                }
            }),
            SignId::Road(lane, id) => {
                let order = self.orders(lane).find(|order| order.id == id)?;
                Some(Reading::of_order(&order))
            }
        }
    }

    fn changes_speed(&self, track: TrackId) -> bool {
        self.events.program().changing_velocity().contains(&track)
    }

    fn name(&self, sign: SignId) -> Option<Name> {
        match sign {
            SignId::Event(event) => self.events.program().event_name(event).cloned(),
            SignId::Road(..) => None,
        }
    }

    fn take(&mut self, cell: MemCellId) -> Option<Contents> {
        self.events.take_command(&mut Gather(&mut self.effects), cell)
    }

    fn has_wire_over(&self, base: DVec3, front: DVec3, half_width: f64) -> bool {
        let heights = 0.0..=PANTOGRAPH_REACH;
        (self.wires).is_some_and(|wires| wires.is_covered(base, front, half_width, heights, &still))
    }
}

/// The signal of departure somebody recorded for a train: `<timetable>.ogg` beside the scenery, or `<timetable>radio.ogg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartureCall {
    /// It is given by radio, and heard in the cabs on its channel; else by the conductor beside the train.
    pub by_radio: bool,
}

/// The timetables of the installation.
pub trait Timetables {
    /// Reads a timetable by the name a scenery gives it, moved by the time the player chose ([`Timetable::moved`]).
    fn timetable(&self, name: &str) -> Result<Timetable, Box<Unread>>;

    /// The signal of departure recorded for it, if there is one.
    fn departure_call(&self, name: &str) -> Option<DepartureCall> {
        let _ = name;
        None
    }
}

/// The time of the day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    /// 0 to 23.
    pub hour: i32,
    /// 0 to 59.
    pub minute: i32,
    /// 0 to 60.
    pub second: f64,
}

impl Clock {
    /// The minutes of the hour with a fraction, by the seconds as the original counts them: a little more than a sixtieth each.
    pub fn minutes(self) -> f64 {
        f64::from(self.minute) + self.second * 0.0167
    }
}

/// The settings the drivers go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Somebody couples and uncouples, puts on adapters and the lamps of the end of the train for a person too (`ai.trainman`).
    pub trainman: bool,
    /// The brakes of a train are set by the rules of the brake instruction, else as in earlier versions (`ai.brakesetting.cw1`).
    pub brakes_by_the_rules: bool,
    /// Whose physics is logged.
    pub physics_log: PhysicsLog,
    /// They tell of every track they look over (`debuglog`, its bit 8).
    pub tells_route: bool,
    /// They keep to the speed of a signal written as a statement as far as its aspect says, else as to any other signal
    /// (`ai.signalscope`).
    pub signal_scope: bool,
    /// They shut the current off before a section run without power, else once on it (`ai.powerlessahead`).
    pub powerless_ahead: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            trainman: true,
            brakes_by_the_rules: true,
            physics_log: PhysicsLog::Off,
            tells_route: false,
            signal_scope: true,
            powerless_ahead: true,
        }
    }
}

/// What the simulation gives the drivers for a step.
pub struct Around<'a> {
    /// The vehicles, which they look at and give their commands.
    pub vehicles: &'a mut VehicleWorld,
    /// The tracks.
    pub network: &'a Network,
    /// The signs.
    pub signs: &'a mut dyn Signs,
    /// The timetables.
    pub timetables: &'a dyn Timetables,
    /// Their settings.
    pub settings: Settings,
    /// What time it is.
    pub clock: Clock,
    /// How light it is, from 0 to 1 (`fLuminance`).
    pub brightness: f64,
    /// How much of their usual grip the rails and the roads have in this weather, 1 dry (`FrictionWeatherFactor`).
    pub grip: f64,
}

impl Around<'_> {
    /// Whether it is so wet or icy that drivers keep more distance.
    pub fn is_slippery(&self) -> bool {
        self.grip < 1.0
    }
}

/// What a driver works with while it is his turn.
pub struct Scene<'s, 'a> {
    /// The world.
    pub around: &'s mut Around<'a>,
    /// All other drivers, by the vehicles they sit in.
    pub others: &'s mut BTreeMap<VehicleId, Box<Driver>>,
    /// What the drivers tell.
    pub told: &'s mut Vec<Telling>,
}

/// A vehicle as a driver looks at it: its definition and its state.
#[derive(Clone, Copy, Debug)]
pub struct Body<'a> {
    /// What never changes.
    pub definition: &'a VehicleDefinition,
    /// What does.
    pub state: &'a VehicleState,
}

impl Body<'_> {
    /// Its speed without a direction \[km/h\] (`Vel`).
    pub fn speed(&self) -> f64 {
        self.state.body.speed
    }

    /// Its speed towards its front \[m/s\] (`V()`).
    pub fn velocity(&self) -> f64 {
        self.state.body.velocity
    }
}

impl<'a> From<&'a Vehicle> for Body<'a> {
    fn from(vehicle: &'a Vehicle) -> Self {
        Self {
            definition: vehicle.definition(),
            state: &vehicle.state,
        }
    }
}

impl Scene<'_, '_> {
    /// A vehicle in the physics.
    pub fn body(&self, id: VehicleId) -> Option<Body<'_>> {
        self.around.vehicles.fleet().vehicle(id).map(Body::from)
    }

    /// A vehicle in the world.
    pub fn vehicle(&self, id: VehicleId) -> Option<&WorldVehicle> {
        self.around.vehicles.vehicle(id)
    }

    /// The name of a vehicle.
    pub fn name(&self, id: VehicleId) -> String {
        self.vehicle(id)
            .map(|vehicle| vehicle.name().to_owned())
            .unwrap_or_default()
    }

    /// Gives a vehicle a command. Returns whether it did something; one which can't be done does nothing.
    pub fn command(&mut self, id: VehicleId, command: VehicleCommand) -> bool {
        self.around.vehicles.command(id, command).unwrap_or(false)
    }

    /// 1 for a vehicle with its front to the head of its train, -1 for one turned round (`DirectionGet`).
    pub fn way(&self, id: VehicleId) -> i8 {
        if self.vehicle(id).is_none_or(|vehicle| vehicle.state.along) {
            1
        } else {
            -1
        }
    }

    /// The vehicles from one on towards the tail of its train, itself first (`Next()` over and over).
    pub fn from_head(&self, head: VehicleId) -> Vec<VehicleId> {
        let mut train = vec![head];
        while let Some(next) = train.last().and_then(|last| self.next(*last, Couplings(!0))) {
            if train.contains(&next) {
                break;
            }
            train.push(next);
        }
        train
    }

    /// The next vehicle towards the tail, by any of the couplings (`Next`).
    pub fn next(&self, id: VehicleId, by: Couplings) -> Option<VehicleId> {
        self.around.vehicles.next(id, by)
    }

    /// The next vehicle towards the head (`Prev`).
    pub fn previous(&self, id: VehicleId, by: Couplings) -> Option<VehicleId> {
        self.around.vehicles.previous(id, by)
    }

    /// Where the middle of a vehicle is (`GetPosition`).
    pub fn position(&self, id: VehicleId) -> DVec3 {
        self.vehicle(id)
            .map_or(DVec3::ZERO, |vehicle| vehicle.state.frame.position)
    }

    /// The high voltage which comes to a vehicle from the others of its train \[V\] (`GetTrainsetHighVoltage`).
    pub fn trainset_voltage(&mut self, id: VehicleId) -> f64 {
        let fleet = self.around.vehicles.fleet_mut();
        fleet
            .with_turn(id, |turn| rsz_physics::electrics::trainset_high_voltage(turn))
            .unwrap_or(0.0)
    }

    /// Tells something.
    pub fn tell(&mut self, by: VehicleId, what: Told) {
        self.told.push(Telling { by, what });
    }
}
