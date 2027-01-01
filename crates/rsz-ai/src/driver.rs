// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/driver.cpp, vehicle/Driver.h (TController)
//! A driver: what he keeps in mind, his turn in every step, the change between a person and the computer, and what he tells
//! about himself.
//!
//! He accompanies a person too: he looks ahead, knows the timetable, says what is to be done and what the computer would do,
//! and only leaves the controls alone.

use rsz_core::{ByEnd, End, Rng, VehicleId};
use rsz_vehicle::world::{Crew, Plan};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, TrainKind};
use serde::{Deserialize, Serialize};

use crate::handover;
use crate::hints::{Hint, Hints};
use crate::orders::Orders;
use crate::scene::Scene;
use crate::service::{Conductor, Duty, Service};
use crate::state::{
    Action, Assignment, BEYOND_SIGHT, Braking, Character, DrivingFlags, MOVEMENT, Margins, Obstacle, Power,
    REACTION_TIME, Speeds, StopReason, Timers, TrainFacts, least_speed,
};
use crate::table::SpeedTable;
use crate::table::limits::PointLimits;
use crate::told::{Reference, Told};

/// The most vehicles a train is gone along.
pub(crate) const LONGEST_TRAIN: usize = 10_000;

/// How often a driver in a hurry looks round \[s\] (`HardReactionTime`).
const HURRIED_REACTION_TIME: f64 = 0.2;
/// The acceleration of a calm one and of one in a hurry \[m/s2\].
const CALM_ACCELERATION: f64 = 0.85;
const HURRIED_ACCELERATION: f64 = 9.81;
/// The hardest he speeds a road vehicle up with \[m/s²\]: a small car from 0 to 50 km/h in about 5 s (`briskAcceleration`).
const BRISK_ACCELERATION: f64 = 3.0;
/// He looks back for a signal as far as this \[m\].
const LOOK_BACK: f64 = 1000.0;

/// A driver, a person or the computer (`TController`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Driver {
    /// A person drives (`AIControllFlag` the other way round).
    pub person: bool,
    /// The vehicle he sits in and brakes with (`pVehicle`, `occupied`).
    pub vehicle: VehicleId,
    /// The one whose engine he controls, another one in a multiple unit (`mvControlling`).
    pub controlling: VehicleId,
    /// The one with the pantographs (`pantographUnit`).
    pub pantographs: VehicleId,
    /// What he is doing.
    pub action: Action,
    /// Why the train stands.
    pub stop_reason: StopReason,
    /// What he keeps in mind.
    pub flags: DrivingFlags,
    /// How he drives.
    pub character: Character,
    /// His orders.
    pub assignment: Assignment,
    /// The speeds he goes by.
    pub speeds: Speeds,
    /// How near he draws up.
    pub margins: Margins,
    /// His clocks.
    pub timers: Timers,
    /// What lies ahead.
    pub table: SpeedTable,
    /// The limits at points past their signs.
    pub point_limits: PointLimits,
    /// The vehicle ahead.
    pub obstacle: Obstacle,
    /// How far a car is before a level crossing which a train keeps closed \[m\] (`closedCrossing`).
    pub closed_crossing: Option<f64>,
    /// His timetable.
    pub service: Service,
    /// The person who serves the train as its conductor. They are told of beside the drivers ([`crate::Drivers::set_conductors`]).
    #[serde(skip)]
    pub conductor: Option<Conductor>,
    /// His train.
    pub train: TrainFacts,
    /// How he brakes.
    pub braking: Braking,
    /// How he works the engine.
    pub power: Power,
    /// The steps to be done.
    pub hints: Hints,
    /// How far his vehicle had gone along the tracks at the last step \[m\], and how often it had been put down.
    seen: (f64, u8),
    /// His dice.
    pub(crate) dice: Rng,
}

impl Driver {
    /// Somebody sits down in a vehicle (the constructor of `TController`). `primary`: he drives, and isn't a passenger.
    pub fn new(
        scene: &mut Scene<'_, '_>,
        vehicle: VehicleId,
        person: bool,
        primary: bool,
        seed: u64,
    ) -> Self {
        let mut driver = Self {
            person,
            vehicle,
            controlling: vehicle,
            pantographs: vehicle,
            action: Action::default(),
            stop_reason: StopReason::default(),
            flags: DrivingFlags {
                primary,
                ..DrivingFlags::default()
            },
            character: Character::default(),
            assignment: Assignment::default(),
            speeds: Speeds::default(),
            margins: Margins::default(),
            timers: Timers::default(),
            table: SpeedTable::default(),
            point_limits: PointLimits::default(),
            obstacle: Obstacle::default(),
            closed_crossing: None,
            service: Service::default(),
            conductor: None,
            train: TrainFacts::of(vehicle),
            braking: Braking::default(),
            power: Power::default(),
            hints: Hints::default(),
            seen: (0.0, 0),
            dice: Rng::named(seed, &format!("{}:driver", scene.name(vehicle))),
        };
        let train = scene
            .around
            .vehicles
            .train(vehicle, End::Front, Couplings::COUPLER);
        if let (Some((first, _)), Some((last, _))) = (train.first(), train.last()) {
            driver.train.ends = ByEnd::new(*first, *last);
        }
        driver.take_controls(scene);
        driver.look_at_way(scene);
        driver.assignment.wanted_direction = scene
            .body(vehicle)
            .map_or(0, |body| body.state.cab.active.signum() as i8);
        if driver.is_car(scene) {
            driver.character.braking = 0.03;
            driver.character.distance = 5.0;
            driver.margins.over = 10.0;
            driver.margins.under = 2.0;
        } else {
            driver.character.braking = 0.06;
            driver.character.distance = 50.0;
            driver.margins.over = 5.0;
            driver.margins.under = 5.0;
        }
        driver.braking.threshold = driver.usual_threshold(scene);
        driver.calm_down(scene);
        driver
    }

    /// Goes on with the timetable and the orders somebody left who drove the train before, in this vehicle or in another one of it.
    pub(crate) fn go_on_with(&mut self, duty: Duty, same_vehicle: bool) {
        let ways = (self.assignment.direction, self.assignment.wanted_direction);
        self.service = duty.service;
        self.assignment = duty.assignment;
        if !same_vehicle {
            // those go by the ends and the counter of the vehicle
            (self.assignment.direction, self.assignment.wanted_direction) = ways;
            self.assignment.direction_before = None;
            self.service.stop_expires = None;
        }
        self.update_delay();
    }

    /// The deceleration he begins to brake for before he knows his brake, and in shunting \[m/s2\].
    pub(crate) fn usual_threshold(&self, scene: &Scene<'_, '_>) -> f64 {
        if self.is_emu(scene) {
            -0.55
        } else if self.is_dmu(scene) {
            -0.45
        } else {
            -0.2
        }
    }

    /// The kind of the vehicle he controls.
    fn kind(&self, scene: &Scene<'_, '_>) -> TrainKind {
        scene
            .body(self.controlling)
            .map_or(TrainKind::Generic, |body| body.definition.train_kind())
    }

    /// Whether he drives an electric multiple unit (`is_emu`).
    pub fn is_emu(&self, scene: &Scene<'_, '_>) -> bool {
        self.kind(scene) == TrainKind::Emu
    }

    /// Whether he drives a diesel multiple unit (`is_dmu`).
    pub fn is_dmu(&self, scene: &Scene<'_, '_>) -> bool {
        self.kind(scene) == TrainKind::Dmu
    }

    /// Whether his engine burns oil (`has_diesel_engine`).
    pub fn has_diesel_engine(&self, scene: &Scene<'_, '_>) -> bool {
        let engine = scene.body(self.controlling).map(|body| body.definition.engine());
        matches!(
            engine,
            Some(EngineKind::DieselElectric | EngineKind::DieselEngine)
        )
    }

    /// His speed the way he means to go \[km/h\], under 0 going back (`DirectionalVel`).
    pub fn directional_speed(&self, scene: &Scene<'_, '_>) -> f64 {
        scene.body(self.vehicle).map_or(0.0, |body| {
            let way = f64::from(self.assignment.direction) * body.velocity();
            body.speed()
                * if way > 0.0 {
                    1.0
                } else if way < 0.0 {
                    -1.0
                } else {
                    0.0
                }
        })
    }

    /// How patient he is (`SetDriverPsyche`).
    pub(crate) fn calm_down(&mut self, scene: &Scene<'_, '_>) {
        let on_road = self.is_car(scene);
        let hurried = self.character.aggressive && self.assignment.list.current() == Orders::OBEY_TRAIN;
        let (reaction, patience, acceleration) = match (hurried, on_road) {
            (true, true) => (HURRIED_REACTION_TIME, 1.0, 3.0),
            (true, false) => (HURRIED_REACTION_TIME, 61.0, HURRIED_ACCELERATION),
            (false, true) => (REACTION_TIME, 3.0, 2.0),
            (false, false) => (REACTION_TIME, 65.0, CALM_ACCELERATION),
        };
        self.character.reaction_time = reaction;
        self.timers.patience = patience;
        self.speeds.preferred_acceleration = acceleration;
    }

    /// The train stands for so many seconds (`WaitingSet`); one on the way is stopped.
    pub(crate) fn wait(&mut self, seconds: f64) {
        self.timers.stop = -seconds;
    }

    /// Other speeds to go at, now and from the next place on (`SetVelocity`).
    pub(crate) fn set_velocity(&mut self, scene: &Scene<'_, '_>, now: f64, next: f64, reason: StopReason) {
        self.timers.waiting = -self.timers.patience;
        if now == 0.0 {
            if reason != StopReason::None {
                self.stop_reason = reason;
            }
        } else {
            self.stop_reason = StopReason::None;
            let moves = Orders::MOVING.without(Orders::JUMP_TO_FIRST);
            let orders = self.assignment.list.current();
            let stands = scene.body(self.vehicle).is_some_and(|body| body.speed() < 1.0);
            if self.is_train(scene)
                && orders.any(moves.with(Orders::CONNECT).with(Orders::PREPARE_ENGINE))
                && self.flags.start_horn
                && !(self.flags.start_horn_done || self.flags.connect)
                && stands
                && !(0.0..1.0).contains(&now)
            {
                // once the brakes are off
                self.flags.start_horn_now = true;
            }
        }
        self.speeds.signal = now;
        self.speeds.next = next;
    }

    /// How much of the way since the last step counts, by the way he goes.
    pub(crate) fn look_at_way(&mut self, scene: &Scene<'_, '_>) {
        if let Some(vehicle) = scene.vehicle(self.vehicle) {
            let now = (vehicle.state.travelled, vehicle.state.placed);
            if now.1 == self.seen.1 {
                self.table.moved += (now.0 - self.seen.0) * f64::from(self.assignment.direction);
            }
            self.seen = now;
        }
    }

    /// He sits in another vehicle now.
    pub(crate) fn sit_in(&mut self, scene: &Scene<'_, '_>, vehicle: VehicleId) {
        self.vehicle = vehicle;
        if let Some(seat) = scene.vehicle(vehicle) {
            self.seen = (seat.state.travelled, seat.state.placed);
        }
    }

    /// The vehicles he goes by are still there; else those which are take their place. False: he has none any more.
    fn has_vehicles(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        if scene.vehicle(self.vehicle).is_none() {
            return false;
        }
        let ends = self.train.ends;
        let there = [
            self.controlling,
            self.pantographs,
            ends[End::Front],
            ends[End::Rear],
        ];
        if there.iter().any(|id| scene.vehicle(*id).is_none()) {
            self.train.ends = ByEnd::new(self.vehicle, self.vehicle);
            self.take_controls(scene);
            self.check_vehicles(scene, Orders::WAIT);
            self.table.clear();
        }
        true
    }

    /// His turn in a step (`Update`): his clocks go on, and every so often he looks round and acts.
    pub fn update(&mut self, scene: &mut Scene<'_, '_>, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 || !self.has_vehicles(scene) {
            return;
        }
        self.look_at_way(scene);
        if !self.flags.primary {
            // who doesn't lead does nothing, unless he pushes
            if self.flags.banks {
                self.update_banking(scene, dt);
            }
            return;
        }
        self.update_timers(scene, dt);
        self.update_logs(scene, dt);
        self.hold_acceleration(scene);
        let reaction = self.character.reaction_time.min(2.0);
        if self.timers.reaction < reaction {
            return;
        }
        self.timers.reaction -= reaction;
        self.update_hints(scene);
        self.look_at_shunt_button(scene);
        self.determine_consist_state(scene);
        self.tend_fire(scene);
        self.reckon_braking_distance(scene);
        self.reckon_margins(scene);
        let moves = scene
            .body(self.vehicle)
            .is_some_and(|body| body.speed() > MOVEMENT);
        let sight = if moves {
            400.0 + self.braking.distance
        } else {
            30.0 * self.character.distance
        };
        let range = sight.max(750.0);
        if self.flags.active {
            self.scan_route(scene, range);
        }
        self.scan_obstacles(scene, range);
        self.control_security_system(scene, reaction);
        if self.power.engine_active {
            self.control_wheelslip(scene);
            self.control_horns(scene);
            self.control_pantographs(scene);
            if self.timers.action > 0.0 {
                self.control_lights(scene);
                self.control_doors(scene);
                self.control_compartment_lights(scene);
            }
        }
        self.check_time_controllers(scene);
        self.take_vehicle_command(scene);
        self.handle_engine(scene);
        self.handle_orders(scene);
        self.reinspect_brakes(scene);
        self.pick_optimal_speed(scene, range);
        if self.power.engine_active {
            self.control_tractive_and_braking_force(scene);
        } else if self.brakes_without_engine(scene) {
            self.control_brake_pipe(scene);
            self.control_braking_force(scene);
        }
        self.hand_road_demand(scene);
        self.set_time_controllers(scene);
        self.leave_shunt_button(scene);
    }

    /// Looks back, with no way ahead; the last thing in picking the speed.
    pub(crate) fn look_back(&mut self, scene: &Scene<'_, '_>) {
        self.check_route_behind(scene, LOOK_BACK);
    }

    /// The computer takes the train over, or gives it to a person (`TakeControl`). `check`: looks the train over although
    /// nothing changes.
    pub fn take_control(&mut self, scene: &mut Scene<'_, '_>, computer: bool, check: bool) {
        if self.person != computer && !check {
            return;
        }
        if self.person == computer {
            scene.tell(self.vehicle, Told::DriverChanged { computer });
        }
        if computer {
            self.take_over(scene);
        } else {
            self.hand_over(scene, check);
        }
        self.show_crew(scene);
    }

    /// The computer drives a road vehicle no harder than a driver in traffic would, whatever force its data gives; a person has all
    /// of it (`AccelerationCap`). In REF nothing held it; this is from the newer MaSzyna (pull request 1040).
    fn hold_acceleration(&self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.around.vehicles.fleet_mut().vehicle_mut(self.controlling) else {
            return;
        };
        let by_road = motors.definition().category_flag() & 2 != 0;
        motors.state.security.acceleration_cap = if by_road && !self.person {
            BRISK_ACCELERATION
        } else {
            0.0
        };
    }

    /// The computer takes the train over.
    fn take_over(&mut self, scene: &mut Scene<'_, '_>) {
        self.person = false;
        // the lamps go by the driver from here on, and not by the dimmer
        self.show_crew(scene);
        scene.around.vehicles.forget_dimmer(self.vehicle);
        self.control_lights(scene);
        scene.command(
            self.vehicle,
            rsz_physics::VehicleCommand::CabActivisation { enforce: true },
        );
        // the person may have gone against the signals: all is looked at anew
        self.assignment.direction = 0;
        self.table.clear();
        if self.action == Action::Asleep {
            return;
        }
        if self.assignment.list.current().is_empty() {
            self.order_next(scene, Orders::PREPARE_ENGINE);
            if let Some(own) = scene.body(self.vehicle) {
                let end = if own.state.cab.active < 0 {
                    End::Rear
                } else {
                    End::Front
                };
                if own.state.electrics.lights.lit[end].any(rsz_vehicle::lights::HEAD_OF_TRAIN) {
                    // one on the way goes on without a signal, one which stands waits for it
                    self.flags.stop_here = own.speed() < 1.0;
                }
            }
        } else {
            self.prepare_engine(scene);
        }
        self.check_vehicles(scene, Orders::WAIT);
    }

    /// A person takes the train over.
    fn hand_over(&mut self, scene: &mut Scene<'_, '_>, check: bool) {
        if self.action == Action::Asleep || self.assignment.list.current().is_empty() {
            let none = Some(rsz_physics::types::LampSet::NONE);
            scene.around.vehicles.light_ends(self.vehicle, none, none);
        }
        let computer_drove = !self.person;
        if computer_drove {
            // what the computer holds, a person holds only while he presses it
            handover::release_controls(scene, self.vehicle, self.controlling);
            self.timers.warning = 0.0;
            self.hints.remove(Hint::HornOn);
            self.sync_lights_selector(scene);
        }
        self.person = true;
        self.show_crew(scene);
        self.hold_acceleration(scene);
        self.limit_curves(scene);
        if computer_drove {
            self.sync_lights_dimmer(scene);
        }
        if self.action == Action::Asleep {
            self.action = Action::Awake;
        }
        if check {
            self.check_vehicles(scene, Orders::WAIT);
        }
    }

    /// The next change of the speed limit ahead: the speed \[km/h\] and how far it is \[m\]; the limit of now if nothing worth
    /// telling changes in sight (`next_speed_limit`).
    pub fn next_speed_limit(&self) -> (i32, f64) {
        let speeds = &self.speeds;
        let desired = speeds.desired as i32;
        let mut next = desired;
        let mut distance = f64::MAX;
        if desired == 0 {
            // not allowed to move, there is nothing to look forward to
            return (next, distance);
        }
        let least = |one: i32, other: f64| least_speed(f64::from(one), f64::from(other as i32)) as i32;
        let runs = self
            .assignment
            .list
            .current()
            .any(Orders::OBEY_TRAIN.with(Orders::BANK));
        let timetable = self.service.run.max_speed;
        let own = match runs {
            true if timetable > 0.0 => timetable as i32,
            true => -1,
            false => self.assignment.shunt_speed as i32,
        };
        // first what holds past the end of the limit of now
        if speeds.limit_end.distance > 0.0 {
            next = least(own, speeds.limit_end.velocity);
            distance = speeds.limit_end.distance;
        }
        // then what is ahead, the lower one counting more
        let no_limit = speeds.limit_end.distance < 0.0;
        let ahead = least(own, speeds.next);
        let tells = if ahead == next {
            no_limit
        } else if ahead < next {
            f64::from(ahead) < speeds.desired || speeds.distance > distance
        } else {
            no_limit
        };
        if tells {
            next = ahead;
            distance = speeds.distance;
        }
        // not a limit whose end isn't seen, nor the vehicle ahead
        if distance >= BEYOND_SIGHT || speeds.distance == self.obstacle.distance.abs() {
            next = desired;
        }
        (next, distance)
    }

    /// What the computer would do now, worked out also while a person drives (`ai_reference`).
    pub fn reference(&self, scene: &Scene<'_, '_>) -> Reference {
        let (limit, distance) = self.next_speed_limit();
        let timetable = self.service.run.max_speed;
        Reference {
            target: self.speeds.desired,
            next_limit: (limit != self.speeds.desired as i32).then_some((f64::from(limit), distance)),
            acceleration: self.speeds.acceleration,
            braking_distance: self.braking.distance,
            timetable_speed: (timetable > 0.0).then_some(timetable),
            track_speed: scene
                .body(self.vehicle)
                .map_or(-1.0, |body| body.state.body.track.max_speed),
        }
    }

    /// How far short of a stop the head is to come to a stand \[m\]: a train before a signal in the middle of the 8 to 15 m it
    /// keeps, else half the least distance (`stopping_margin`).
    pub fn stopping_margin(&self) -> f64 {
        if self.assignment.list.current().any(Orders::OBEY_TRAIN) && !self.service.at_stop {
            self.margins.nearest + 3.5
        } else {
            0.5 * self.margins.nearest
        }
    }

    /// What the vehicles in the world have to know of him.
    pub fn crew(&self, scene: &Scene<'_, '_>) -> Crew {
        let drives = Orders::SHUNTING.with(Orders::OBEY_TRAIN);
        let orders = self.assignment.list.current();
        let plain_run = !self.person && orders.any(drives) && orders.without(drives).is_empty();
        Crew {
            person: self.person,
            primary: self.flags.primary,
            direction: self.assignment.direction,
            // his engine runs, and he has said what he asks for
            on_road: self.is_car(scene)
                && self.power.road_demand_given
                && self.power.engine_active
                && !self.person
                && self.flags.primary,
            ways: (self.table.points.iter())
                .filter_map(|point| Some((point.track()?, rsz_track::Over::from_number(point.route)?)))
                .collect(),
            plan: plain_run.then_some(Plan {
                velocity: self.speeds.desired,
                acceleration: self.speeds.acceleration + self.speeds.gravity_part,
                next_velocity: self.speeds.next,
                next_distance: self.speeds.distance,
                brakes: self.train.brake_pressure,
            }),
        }
    }

    /// Tells the vehicles in the world of him, if anything has changed.
    pub(crate) fn show_crew(&self, scene: &mut Scene<'_, '_>) {
        // a running train with no engine working goes by its forces however far from everybody it is: in the newer MaSzyna only
        scene
            .around
            .vehicles
            .set_engine_running(self.vehicle, self.power.engine_active);
        let crew = self.crew(scene);
        if scene
            .vehicle(self.vehicle)
            .is_some_and(|vehicle| vehicle.state.crew.as_ref() != Some(&crew))
        {
            scene.around.vehicles.set_crew(self.vehicle, Some(crew));
        }
    }
}
