// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/banking.cpp
//! The driver of a bank engine: the order `Bank` in a train another driver leads. He leaves the train to the leader and only works
//! his power controller, by [`crate::banking_rules`]. In REF `Bank` was an order like `Obey_train`, and the two drivers took the
//! train from each other (pull request 1225).

use rsz_brakes::HandlePosition;
use rsz_core::{End, VehicleId};
use rsz_physics::{VehicleCommand as C, VehicleState};
use rsz_vehicle_def::fiz::Couplings;

use crate::banking_rules::{Action, View, allowed_push, decide, leader_pulls};
use crate::driver::Driver;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::{NO_MOVEMENT, least_speed};

/// The end a vehicle is coupled by, for one at the end of its train; none for one alone or inside it (`train_end`).
fn train_end(state: &VehicleState) -> Option<End> {
    let coupled = |end: &End| state.couplers[*end].couplings != Couplings(0);
    let mut ends = End::BOTH.into_iter().filter(coupled);
    let end = ends.next()?;
    ends.next().is_none().then_some(end)
}

impl Driver {
    /// `Bank` is being carried out, or is what comes after getting the engine ready and coupling it to the train
    /// (`has_bank_order`).
    pub(crate) fn has_bank_order(&self) -> bool {
        let list = &self.assignment.list;
        let ahead = list.all().iter().skip(list.position());
        let first = ahead
            .copied()
            .find(|order| !matches!(*order, Orders::PREPARE_ENGINE | Orders::CONNECT));
        first == Some(Orders::BANK)
    }

    /// He leaves the train to another driver and works the power controller alone from now on (`begin_banking`).
    pub(crate) fn begin_banking(&mut self, scene: &mut Scene<'_, '_>) {
        self.flags.primary = false;
        if self.person {
            // a person works the bank engine as they like, only the train isn't theirs
            self.flags.banks = false;
            return;
        }
        self.leave_brakes(scene);
        self.flags.banks = true;
    }

    /// The brakes are another driver's: his own one off, and his valve cut off from the pipe.
    pub(crate) fn leave_brakes(&mut self, scene: &mut Scene<'_, '_>) {
        self.zero_local_brake(scene);
        let cut_off = scene.body(self.vehicle).map(|own| {
            let handle = &own.state.air.brakes.handle;
            handle.position(HandlePosition::CutOff)
        });
        if let Some(position) = cut_off {
            scene.command(self.vehicle, C::BrakeLevelSet { position });
        }
        let handle = scene
            .body(self.vehicle)
            .map_or(0, |own| own.state.air.brakes.levers.handle);
        self.brake_level_set(f64::from(handle));
    }

    /// Who leads the train as it is now: its vehicles may have been uncoupled since he looked it over (`bank_leader`).
    fn bank_leader(&self, scene: &Scene<'_, '_>) -> Option<VehicleId> {
        End::BOTH.into_iter().find_map(|end| {
            // from him on towards one end, then the other
            let train = scene.around.vehicles.train(self.vehicle, end, Couplings::COUPLER);
            let before = train
                .iter()
                .map(|(id, _)| *id)
                .take_while(|id| *id != self.vehicle);
            let before: Vec<VehicleId> = before.collect();
            let leads = |id: &VehicleId| scene.others.get(id).is_some_and(|other| other.flags.primary);
            before.into_iter().rev().find(leads)
        })
    }

    /// The direction which takes the bank engine the way the train of its leader goes, 0 while that has none (`bank_direction`).
    fn bank_direction(&self, scene: &Scene<'_, '_>, leader: VehicleId) -> i8 {
        let front = |id: VehicleId| {
            let vehicle = scene.vehicle(id)?;
            Some(vehicle.end(End::Front) - vehicle.end(End::Rear))
        };
        let way = scene
            .body(leader)
            .map_or(0, |body| body.state.controllers.direction_absolute);
        let (Some(ahead), Some(own)) = (front(leader), front(self.vehicle)) else {
            return 0;
        };
        match way {
            0 => 0,
            _ if (ahead * f64::from(way)).dot(own) >= 0.0 => 1,
            _ => -1,
        }
    }

    /// His turn in a step, in the place of [`Driver::update`] of who leads a train (`update_banking`).
    pub(crate) fn update_banking(&mut self, scene: &mut Scene<'_, '_>, dt: f64) {
        if self.person {
            return;
        }
        self.update_timers(scene, dt);
        self.update_logs(scene, dt);
        let reaction = self.character.reaction_time.min(2.0);
        if self.timers.reaction < reaction {
            return;
        }
        self.timers.reaction -= reaction;
        self.update_hints(scene);

        let stands = |scene: &Scene<'_, '_>| {
            let own = scene.body(self.vehicle);
            own.is_none_or(|own| own.speed() < NO_MOVEMENT)
        };
        let (leader, standing) = (self.bank_leader(scene), stands(scene));
        let Some(leader) = leader.filter(|_| self.has_bank_order() || !standing) else {
            // let go of the train, or told to do something else, once the train stands
            self.end_banking(scene);
            return;
        };
        if self.assignment.list.current() == Orders::CONNECT {
            // coupled a moment ago: what is left of it
            self.do_connect(scene);
        }
        // the train may have changed at its other end
        self.check_vehicles(scene, Orders::WAIT);
        self.determine_consist_state(scene);
        self.control_security_system(scene, reaction);
        let direction = self.bank_direction(scene, leader);
        if direction != 0 && standing {
            self.assignment.direction = direction;
        }
        self.handle_engine(scene);
        if self.power.engine_active {
            self.control_wheelslip(scene);
            self.control_pantographs(scene);
            self.control_bank_power(scene, leader, direction);
        }
        self.set_time_controllers(scene);
    }

    /// What he goes by ([`View`]), with these speeds of the leader.
    fn bank_view(&self, scene: &Scene<'_, '_>, leader: VehicleId) -> Option<View> {
        let own = scene.body(self.vehicle)?;
        let leader = scene.others.get(&leader)?;
        let motors = scene.body(leader.controlling)?;
        let pipe = own.state.air.brakes.handle.running_pressure() - own.state.air.brake_pipe.pressure;
        let mut view = View {
            velocity: own.speed(),
            limit: least_speed(leader.speeds.desired, self.train.max_speed),
            // the force on the wheels tells it of the computer and of a person alike, whatever the kind of the controller
            leader_pulls: leader_pulls(motors.state.traction.force, motors.velocity()),
            cylinder: own.state.air.brakes.cylinder_pressure,
            pipe_drop: pipe.max(0.0),
            push: 0.0,
            push_allowed: 0.0,
        };
        let joined = train_end(own.state).filter(|end| {
            let couplings = own.state.couplers[*end].couplings;
            couplings.has(Couplings::BRAKE_HOSE)
        });
        if let Some(end) = joined {
            let power = scene.body(self.controlling)?.definition.power();
            let buffers = &own.definition.fiz.couplers[end];
            let sign = if end == End::Front { -1.0 } else { 1.0 };
            view.push = sign * own.state.couplers[end].force;
            view.push_allowed = allowed_push(
                self.train.mass,
                -self.train.gravity,
                power,
                motors.definition.power(),
                buffers.buffer_force,
            );
        }
        Some(view)
    }

    /// The power controller of the bank engine (`bank_power`).
    fn control_bank_power(&mut self, scene: &mut Scene<'_, '_>, leader: VehicleId, direction: i8) {
        let Some(view) = self.bank_view(scene, leader) else {
            return;
        };
        // the steps of the controller go by it
        self.speeds.desired = view.limit;
        let (Some(own), Some(motors)) = (scene.body(self.vehicle), scene.body(self.controlling)) else {
            return;
        };
        let reverser = own.state.controllers.direction_absolute;
        let stopped = own.state.security.protection.radio_stop_state().is_braking();
        let slips = motors.state.body.wheels.slipping;
        // the reverser set against the train, told to come off, no brake pipe to follow the leader by, or nothing to push
        if direction == 0
            || i32::from(direction) != reverser
            || view.push_allowed <= 0.0
            || !self.has_bank_order()
            || stopped
        {
            self.cue(scene, Hint::ControllerToZero, 0.0);
            return;
        }
        if slips {
            // `control_wheelslip` sees to it
            return;
        }
        let action = decide(&view);
        // the drives with induction motors go by this
        self.speeds.acceleration = match action {
            Action::Push => self.speeds.preferred_acceleration,
            _ => 0.0,
        };
        match action {
            Action::Push => self.cue(scene, Hint::PowerMore, 0.0),
            Action::Ease => self.cue(scene, Hint::PowerLess, 0.0),
            Action::PowerOff => self.cue(scene, Hint::ControllerToZero, 0.0),
            Action::Hold => {}
        }
    }

    /// The train stands and his orders changed, or its leader is gone: the bank engine comes off, and its driver leads it again
    /// (`end_banking`).
    fn end_banking(&mut self, scene: &mut Scene<'_, '_>) {
        self.zero_speed(scene, true);
        let leader = self.bank_leader(scene);
        if leader.is_some() {
            // one inside the train can't come off it, and two drivers can't lead: he stays with the power off, and tries again
            let end_of = |scene: &Scene<'_, '_>| train_end(scene.body(self.vehicle)?.state);
            let Some(end) = end_of(scene) else { return };
            scene.around.vehicles.detach(self.vehicle, end);
            if end_of(scene).is_some() {
                return;
            }
        }
        self.flags.banks = false;
        self.flags.primary = true;
        // the uncoupling is done, what comes after it is left
        self.assignment.wanted_direction = self.assignment.direction;
        let list = &self.assignment.list;
        if list.current() == Orders::CHANGE_DIRECTION && list.following() == Orders::DISCONNECT {
            self.next_order(scene, false);
        }
        if self.assignment.list.current() == Orders::DISCONNECT {
            self.next_order(scene, false);
        }
        self.check_vehicles(scene, Orders::WAIT);
        if let Some(mut other) = leader.and_then(|id| scene.others.remove(&id)) {
            other.check_vehicles(scene, Orders::WAIT);
            scene.others.insert(other.vehicle, other);
        }
    }
}
