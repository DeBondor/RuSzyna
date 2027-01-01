// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/force.cpp
//! The power for the acceleration he wants: the relays, the pull, the start uphill, and what the driver of a car asks for. The
//! brakes are in [`crate::braking`], the brake pipe in [`crate::brake_pipe`].

use rsz_core::End;
use rsz_dynamics::road_motion::{Demand, Driver as RoadDriver};
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::{field_shunting, positions};
use rsz_physics::traction::circuits::CircuitView;
use rsz_vehicle_def::fiz::{BrakeSystem, Couplings, EngineKind, LocalBrakeKind};

use crate::controls::CUT_OFF;
use crate::driver::Driver;
use crate::hints::Hint;
use crate::notching::{OVERSPEED_BACK_INTERVAL, Step, by_speed};
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::{MOST_FAILS, NO_ACCELERATION, NO_MOVEMENT, UPHILL_GRAVITY};
use crate::uphill_start::{self, Situation, TopUpAction};

impl Driver {
    /// Power, brakes, relays, the releaser and the pipe (`control_tractive_and_braking_force`).
    pub(crate) fn control_tractive_and_braking_force(&mut self, scene: &mut Scene<'_, '_>) {
        if self.character.fails > MOST_FAILS {
            self.character.aggressive = false;
            if self.character.fails > MOST_FAILS * 2 {
                self.calm_down(scene);
            }
        }
        self.control_relays(scene);
        self.control_motor_connectors(scene);
        self.control_motor_current(scene);
        self.control_overspeed_relay(scene);

        let (Some(own), Some(motors)) = (scene.body(self.vehicle), scene.body(self.controlling)) else {
            return;
        };
        let stopped = own.state.security.protection.radio_stop_state().is_braking();
        let slips = motors.state.body.wheels.slipping;
        if stopped && own.speed() > NO_MOVEMENT {
            // nobody fights the radio-stop
            self.cue(scene, Hint::ControllerToZero, 0.0);
            return;
        }
        if slips {
            // `control_wheelslip` sees to it
            return;
        }
        self.control_brake_pipe(scene);
        self.control_tractive_force(scene);
        self.control_braking_force(scene);
    }

    /// What the train brake needs before it can brake (`control_brake_pipe`): the handle out of the position which cuts it off, the
    /// releaser let go and the filling of the pipe at an end. None of it needs the engine.
    pub(crate) fn control_brake_pipe(&mut self, scene: &mut Scene<'_, '_>) {
        if self.braking.handle == CUT_OFF {
            self.cue(scene, Hint::TrainBrakeRelease, 0.0);
        }
        self.control_releaser(scene);
        self.control_main_pipe(scene);
    }

    /// The switch of the field shunting of a diesel-electric which has one: off, the field stays full (`control_field_shunting`).
    pub(crate) fn control_field_shunting(&mut self, scene: &mut Scene<'_, '_>) {
        let off = scene.body(self.controlling).is_some_and(|motors| {
            motors.definition.engine() == EngineKind::DieselElectric
                && field_shunting::has_switch(motors.definition)
                && !motors.state.controllers.auto_relay
        });
        if !self.person && off {
            scene.command(self.controlling, C::AutoRelaySwitch { on: true });
        }
    }

    /// Relays which tripped are reset (`control_relays`).
    fn control_relays(&mut self, scene: &mut Scene<'_, '_>) {
        self.control_field_shunting(scene);
        if self.timers.action < 0.0 {
            return;
        }
        if self.train.motors_overloaded {
            self.cue(scene, Hint::ControllerToZero, 0.0);
            self.cue(scene, Hint::MotorRelayReset, 0.0);
            self.character.fails += 1;
        }
        if self.train.ground_relay_open {
            self.cue(scene, Hint::ControllerToZero, 0.0);
            self.cue(scene, Hint::GroundRelayReset, 0.0);
            self.character.fails += 1;
        }
    }

    /// The second position didn't take: back to 0 (`control_motor_connectors`).
    fn control_motor_connectors(&mut self, scene: &mut Scene<'_, '_>) {
        let electric = scene.body(self.controlling).is_some_and(|motors| {
            matches!(
                motors.definition.engine(),
                EngineKind::ElectricSeriesMotor | EngineKind::DieselElectric
            )
        });
        if self.power.try_again && (electric || self.is_emu(scene)) {
            self.cue(scene, Hint::ControllerToZero, 0.0);
            self.power.try_again = false;
        }
    }

    /// The ammeter of a diesel-electric whose main circuit has overcurrent relays: a position back before one trips
    /// (`control_motor_current`).
    fn control_motor_current(&mut self, scene: &mut Scene<'_, '_>) {
        let share = scene
            .around
            .vehicles
            .train(self.vehicle, End::Front, Couplings::CONTROL)
            .into_iter()
            .filter_map(|(id, _)| {
                let body = scene.body(id)?;
                let circuit = CircuitView::new(body.definition, body.state.traction.circuit.as_ref()?)?;
                let threshold = circuit.overcurrent_threshold();
                (threshold > 0.0).then(|| circuit.greatest_motor_current().abs() / threshold)
            })
            .fold(0.0, f64::max);
        self.power.ammeter.update(share, self.timers.elapsed);
        if self.person || self.power.ammeter.advice() != Step::Down {
            return;
        }
        // not under the first position: its current is the circuit's own
        let goes_back = scene.body(self.controlling).is_some_and(|motors| {
            motors.definition.engine() == EngineKind::DieselElectric
                && positions::power_position(motors.definition, motors.state) > 1
        });
        if goes_back {
            scene.command(self.controlling, C::DecMainCtrl { speed: 1 });
        }
    }

    /// What the speed leaves of the controller on a diesel-electric with an overspeed relay on its excitation
    /// (`overspeed_relay_advice`).
    pub(crate) fn overspeed_relay_advice(&self, scene: &Scene<'_, '_>) -> Step {
        scene
            .body(self.controlling)
            .filter(|motors| motors.definition.engine() == EngineKind::DieselElectric)
            .map_or(Step::Up, |motors| {
                let relay = motors.definition.fiz.diesel_electric.overspeed;
                by_speed(motors.speed(), self.train.acceleration, relay)
            })
    }

    /// Near the speed of that relay he takes a position at a time off, down to 0 if it takes that (`control_overspeed_relay`).
    fn control_overspeed_relay(&mut self, scene: &mut Scene<'_, '_>) {
        if self.person || self.overspeed_relay_advice(scene) != Step::Down {
            return;
        }
        let at_zero = scene
            .body(self.controlling)
            .is_none_or(|motors| positions::is_no_power(motors.definition, motors.state));
        if at_zero {
            return;
        }
        let now = self.timers.elapsed;
        // one later than now is from before the time went back
        let last = self.power.overspeed_step_time.filter(|last| *last <= now);
        if last.is_some_and(|last| now - last < OVERSPEED_BACK_INTERVAL) {
            return;
        }
        scene.command(self.controlling, C::DecMainCtrl { speed: 1 });
        self.power.overspeed_step_time = Some(now);
    }

    /// More or less power (`control_tractive_force`).
    fn control_tractive_force(&mut self, scene: &mut Scene<'_, '_>) {
        self.control_uphill_start(scene);
        let speed = self.directional_speed(scene);
        if self.wants_more_power(scene, speed) {
            self.increase_tractive_force(scene);
        }
        if !self.flags.press {
            let cruises = scene
                .body(self.controlling)
                .is_some_and(|motors| motors.state.controllers.speed_control.active);
            let simple = scene.body(self.vehicle).is_some_and(|own| own.state.road.simple);
            let margin = if cruises && self.speeds.desired > 5.0 {
                3.0
            } else {
                0.0
            };
            let gains = if self.train.gravity < -0.01 {
                self.is_too_fast_uphill()
            } else {
                self.train.acceleration > self.speeds.acceleration + 10.05
            };
            if self.speeds.acceleration <= NO_ACCELERATION || simple {
                self.cue(scene, Hint::ControllerToZero, 0.0);
            } else if speed > self.speeds.desired + margin || gains || self.train.coupler_stretched {
                self.cue(scene, Hint::PowerLess, 0.0);
            }
        }
        self.control_handles(scene);
        self.speed_set(scene);
    }

    /// Whether he takes more power, going at `speed` \[km/h\].
    fn wants_more_power(&self, scene: &Scene<'_, '_>, speed: f64) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        let speeds = &self.speeds;
        let start = &self.braking.uphill;
        let full_power = own.definition.fiz.control.speed_control.full_power_velocity;
        let cruises = own.state.controllers.speed_control.active && speed < full_power;
        // or a train would get stuck on a track with a limit of 1 km/h
        let limit = if speeds.desired == 1.0 {
            speeds.desired
        } else {
            speeds.desired - self.margins.under
        };
        let margin = if self.is_car(scene) {
            self.margins.nearest
        } else {
            self.margins.farthest
        };
        // near a place it doesn't go faster than that lets it; uphill to a stop it needs power to hold its speed
        let has_room = || {
            speeds.distance > margin
                || speed + 1.0 < speeds.next
                || (speeds.next == 0.0
                    && self.assignment.list.current().any(Orders::OBEY_TRAIN)
                    && speeds.acceleration >= 0.0
                    && self.train.gravity < UPHILL_GRAVITY
                    && speeds.distance > self.margins.nearest)
        };
        speeds.acceleration > NO_ACCELERATION
            && (self.train.acceleration < speeds.acceleration || cruises)
            && !self.flags.press
            && uphill_start::may_add_power(start.is_releasing(), start.pull, start.holding_force)
            && !start.topping_up
            && speed < limit
            && has_room()
    }

    fn is_too_fast_uphill(&self) -> bool {
        let wanted = self.speeds.acceleration;
        // holding the speed on the way to a stop asks for no more of it
        wanted < 0.0
            || (self.speeds.next == 0.0
                && self.speeds.distance <= self.margins.farthest
                && self.train.acceleration > wanted + 0.05)
    }

    /// Takes a position more, once nothing holds the train (`increase_tractive_force`).
    fn increase_tractive_force(&mut self, scene: &mut Scene<'_, '_>) {
        // against a train stretched past its strength he doesn't pull harder
        if self.timers.action < 0.0 || self.train.coupler_stretched {
            return;
        }
        let spring_brake = scene
            .body(self.vehicle)
            .is_some_and(|own| own.state.air.brakes.spring.activate);
        if spring_brake {
            self.cue(scene, Hint::SpringBrakeOff, 0.0);
        }
        let doors = self.train.is_any_door_open() || self.train.is_any_door_permitted();
        if self.speeds.desired > 0.0 && doors {
            self.close_doors(scene);
            if self.timers.action < 0.0 {
                return;
            }
        }
        let is = |what: fn(&rsz_physics::VehicleState) -> bool| {
            scene.body(self.vehicle).is_some_and(|own| what(own.state))
        };
        let (signal, simple) = (is(|own| own.cab.departure_signal), is(|own| own.road.simple));
        if signal {
            self.cue(scene, Hint::DepartureSignalOff, 0.0);
        }
        // the light model of a car goes by what he asks for, not by the controllers
        if !simple {
            self.cue(scene, Hint::PowerMore, 0.0);
        }
    }

    /// The start of a heavy train uphill (`control_uphill_start`): the train brake holds it, the locomotive lets its own go, takes
    /// power, and lets the train go once the power holds it. Letting all go first would let it roll back.
    fn control_uphill_start(&mut self, scene: &mut Scene<'_, '_>) {
        let speed = self.directional_speed(scene);
        let uphill = self.braking.system == BrakeSystem::Pneumatic
            && self.is_train(scene)
            && !self.is_emu(scene)
            && !self.is_dmu(scene)
            && self.train.gravity < UPHILL_GRAVITY;
        if !uphill {
            self.braking.uphill.end();
            return;
        }
        let way = self.assignment.direction;
        let sign = if way >= 0 { 1.0 } else { -1.0 };
        let vehicles = scene.from_head(self.train.ends[End::Front]);
        let pull = vehicles
            .iter()
            .filter_map(|id| {
                let along = if scene.way(*id) == way { 1.0 } else { -1.0 };
                Some((scene.body(*id)?.state.traction.force * along * sign).max(0.0))
            })
            .sum();
        let start = &mut self.braking.uphill;
        start.pull = pull;
        start.holding_force = self.train.mass * -self.train.gravity;
        let now = Situation {
            standing: speed.abs() < NO_MOVEMENT,
            speed,
            train_speed: self.train.velocity,
            speed_up: self.speeds.acceleration > NO_ACCELERATION,
            speed_asked: self.speeds.desired > 0.0,
            brake_applied: self.braking.handle > 0.0,
            pull,
            grade_force: start.holding_force,
            released: self.train.released,
            charged: self.train.charged,
        };
        let time = self.timers.elapsed;
        if !start.is_active() {
            if !uphill_start::begins(&now) {
                return;
            }
            start.begin(time);
        }
        if !now.speed_up || uphill_start::rolls_back(&now) {
            // it isn't to go any more, or the rules for one which slips back take over
            start.end();
            return;
        }
        start.topping_up = false;
        if start.is_releasing() {
            // not before the brakes are off: what is left of them would take the power off, and the train roll back
            if uphill_start::is_released(&now, time - start.release_time) {
                start.end();
            }
            return;
        }
        let topping_up = self.top_up_brake(scene, &vehicles);
        self.braking.uphill.topping_up = topping_up;
        if topping_up {
            return;
        }
        let braked = scene.body(self.vehicle).is_some_and(|own| {
            own.definition.fiz.brakes.local != LocalBrakeKind::Manual
                && own.state.air.brakes.levers.independent > 0.0
        });
        if braked {
            self.cue(scene, Hint::IndependentBrakeRelease, 0.0);
        }
        let start = &mut self.braking.uphill;
        if uphill_start::power_holds(&now, time - start.start_time) {
            start.release(time);
        }
    }

    /// The train brake further until it holds the train without that of the locomotive (`uphill_brake_top_up`). Whether it isn't
    /// there yet.
    fn top_up_brake(&mut self, scene: &Scene<'_, '_>, vehicles: &[rsz_core::VehicleId]) -> bool {
        let wagons: Vec<f64> = vehicles
            .iter()
            .filter_map(|id| scene.body(*id))
            .filter(|body| body.definition.power() < 0.01)
            .map(|body| body.state.body.forces.braking)
            .collect();
        if wagons.is_empty() {
            return false;
        }
        let application_time = self.brake_delay(scene, true);
        let (handle, held) = (self.braking.handle, self.timers.brake_held);
        let start = &mut self.braking.uphill;
        let action = uphill_start::top_up(
            &mut start.top_up,
            wagons.iter().sum(),
            start.holding_force,
            handle,
            held,
            application_time,
        );
        if action == TopUpAction::None {
            return false;
        }
        // the time for the power counts from when the brake holds
        start.start_time = self.timers.elapsed;
        if action == TopUpAction::Step {
            self.brake_level_add(self.braking.level_step);
        }
        true
    }

    /// What the driver of a road vehicle asks for, given to the vehicle until his next look (`handRoadDemand`): the light model of
    /// the physics goes by it.
    pub(crate) fn hand_road_demand(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.is_car(scene) {
            return;
        }
        let speeds = &self.speeds;
        let acceleration = speeds.acceleration + speeds.gravity_part;
        let mut allowed = speeds.desired.max(0.0);
        if speeds.distance <= self.margins.nearest {
            allowed = allowed.min(speeds.next.max(0.0));
        }
        let driver = RoadDriver {
            engine: self.power.engine_active,
            asks: acceleration > NO_ACCELERATION,
            pressing: self.flags.press,
            waiting: self.timers.action < 0.0,
            doors: self.train.is_any_door_open() || self.train.is_any_door_permitted(),
        };
        let demand = Demand {
            speed: allowed / 3.6,
            acceleration,
            power: driver.gives_power(),
        };
        let way = i32::from(self.assignment.direction);
        scene.command(self.vehicle, C::SetRoadDemand { demand, way });
        self.power.road_demand_given |= self.power.engine_active;
    }
}
