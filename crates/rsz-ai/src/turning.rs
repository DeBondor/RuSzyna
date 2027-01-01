// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/consist.cpp (Activation, OrderDirectionChange, DirectionForward, ZeroDirection, sync_consist_reversers)
//! The reverser, and the change of the cab as the train turns round.

use rsz_brakes::{BrakeSystem, HandlePosition};
use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_vehicle_def::fiz::{Couplings, EngineKind, TrainKind};

use crate::driver::Driver;
use crate::hints::done::motors_on;
use crate::orders::Orders;
use crate::scene::Scene;

/// A train over this mass shunts in the gear for shunting \[kg\].
const HEAVY_FOR_ROAD_GEAR: f64 = 224_000.0;
/// Slower than this the reverser may be moved \[km/h\].
const ALMOST_STANDING: f64 = 0.5;

impl Driver {
    /// The reverser as seen from the active cab, that of his vehicle (`DirActive`).
    fn reverser(&self, scene: &Scene<'_, '_>) -> i32 {
        scene
            .body(self.vehicle)
            .map_or(0, |own| own.state.controllers.direction)
    }

    /// Goes to the cab, or to the vehicle, at the end the train is to go to, and sets the controls there (`Activation`). A driver
    /// who sits there already changes places with him.
    pub(crate) fn activation(&mut self, scene: &mut Scene<'_, '_>) {
        self.assignment.direction = self.assignment.wanted_direction;
        if self.assignment.direction == 0 {
            return;
        }
        let first = self.vehicle;
        let ahead = if self.assignment.direction < 0 {
            End::Rear
        } else {
            End::Front
        };
        let spring_brake = scene
            .body(first)
            .is_some_and(|own| own.state.air.brakes.spring.activate);
        self.set_speed_control(scene, 0.0);
        scene.command(self.controlling, C::DecScndCtrl { speed: 2 });
        self.zero_speed(scene, false);
        self.zero_direction(scene);
        let active = scene.body(first).map_or(0, |own| own.state.cab.active);
        scene.command(first, C::SetCabOccupied { cab: active });
        scene.command(first, C::CabDeactivisation { enforce: false });
        let goes_on = scene
            .body(first)
            .is_some_and(|own| own.state.couplers[ahead].couplings.has(Couplings::CONTROL));
        if goes_on {
            self.leave_desk(scene, spring_brake);
        }
        self.go_to_end(scene, ahead);
        if self.vehicle != first {
            self.take_controls(scene);
            let has_valve = scene.body(self.vehicle).is_some_and(|own| {
                own.definition.fiz.brakes.handle_positions > 0
                    && own.definition.brakes.system != BrakeSystem::Individual
            });
            if has_valve {
                scene.command(self.vehicle, C::ResetPipeStabiliser);
            }
            self.follow_handle(scene);
        }
        let geared = scene.body(self.controlling).is_some_and(|motors| {
            motors.definition.engine() == EngineKind::DieselEngine
                && motors.state.controllers.shunt_mode_allowed
        });
        if geared {
            // before the reverser is set the gear may be changed
            let on =
                self.assignment.list.current().any(Orders::SHUNTING) || self.train.mass > HEAVY_FOR_ROAD_GEAR;
            scene.command(self.controlling, C::CurrentSwitch { on });
        }
        let cab = i32::from(self.assignment.direction);
        scene.command(self.vehicle, C::SetCabOccupied { cab });
        scene.command(self.vehicle, C::CabActivisation { enforce: false });
        self.direction_forward(scene, true);
        scene.command(self.vehicle, C::SpringBrakeActivate { on: spring_brake });
        self.check_vehicles(scene, Orders::WAIT);
        self.table.clear();
    }

    /// The brakes of a desk he leaves for another one of the train: let go, and the valve cut off.
    fn leave_desk(&mut self, scene: &mut Scene<'_, '_>, spring_brake: bool) {
        self.zero_local_brake(scene);
        if spring_brake {
            scene.command(self.vehicle, C::SpringBrakeActivate { on: false });
        }
        let position = scene.body(self.vehicle).map(|own| {
            let handle = &own.state.air.brakes.handle;
            handle.position(HandlePosition::CutOff)
        });
        if let Some(position) = position {
            scene.command(self.vehicle, C::BrakeLevelSet { position });
        }
        self.follow_handle(scene);
    }

    /// What he takes the handle of the train brake for is where it stands.
    fn follow_handle(&mut self, scene: &Scene<'_, '_>) {
        if let Some(own) = scene.body(self.vehicle) {
            self.brake_level_set(f64::from(own.state.air.brakes.levers.handle));
        }
    }

    /// To the last vehicle that way which the control cable joins with his, as in an EN57 or an ET41.
    fn go_to_end(&mut self, scene: &mut Scene<'_, '_>, ahead: End) {
        let from = self.vehicle;
        let train = scene.around.vehicles.train(from, ahead, Couplings::CONTROL);
        let Some(to) = train.first().map(|(id, _)| *id).filter(|to| *to != from) else {
            return;
        };
        // a command which waits there could turn him round again
        scene.command(to, C::ClearPendingCommand);
        if scene.way(to) != scene.way(from) {
            self.assignment.direction = -self.assignment.direction;
        }
        let there = scene.others.remove(&to);
        let occupied = scene.body(to).map_or(0, |body| body.state.cab.occupied);
        scene.command(from, C::SetCabOccupied { cab: occupied });
        self.sit_in(scene, to);
        scene.around.vehicles.set_crew(from, None);
        if let Some(mut other) = there {
            other.sit_in(scene, from);
            other.take_controls(scene);
            other.follow_handle(scene);
            other.show_crew(scene);
            scene.others.insert(from, other);
        }
        self.show_crew(scene);
    }

    /// The reverser forward (1) or backward (-1) by the ends of his vehicle, as soon as the train stands (`OrderDirectionChange`).
    pub(crate) fn order_direction_change(&mut self, scene: &mut Scene<'_, '_>, direction: i8) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let (speed, cab) = (own.speed(), own.state.cab.active);
        let wanted = i32::from(direction);
        if speed < ALMOST_STANDING {
            match wanted * cab {
                -1 => self.direction_forward(scene, false),
                1 => self.direction_forward(scene, true),
                _ => {}
            }
            if direction == 0 {
                self.speeds.for_driver = -1.0;
            }
        } else {
            // the train is to stop first
            self.speeds.for_driver = 0.0;
        }
        if self.reverser(scene) == 0 && self.speeds.for_driver < speed {
            self.inc_brake(scene);
        }
        let cab = scene.body(self.vehicle).map_or(0, |own| own.state.cab.active);
        if self.reverser(scene) == wanted * cab {
            self.speeds.for_driver = -1.0;
        }
        if self.is_emu(scene) && self.reverser(scene) > 0 {
            scene.command(self.vehicle, C::DirectionForward);
        }
    }

    /// The reverser forward or backward as seen from the cab, with the controller at 0 (`DirectionForward`).
    pub(crate) fn direction_forward(&mut self, scene: &mut Scene<'_, '_>, forward: bool) {
        self.zero_speed(scene, true);
        let motors = scene.body(self.controlling).map(|motors| {
            let highest = motors.definition.fiz.control.max_direction_change_position;
            (motors.state.controllers.main, highest)
        });
        if let Some((_, highest)) = motors.filter(|(position, highest)| position > highest) {
            scene.command(self.controlling, C::SetMainCtrlPos { position: highest });
        }
        let command = if forward {
            C::DirectionForward
        } else {
            C::DirectionBackward
        };
        let is_there = |reverser: i32| if forward { reverser > 0 } else { reverser < 0 };
        while !is_there(self.reverser(scene)) && scene.command(self.vehicle, command.clone()) {
            // the table is made anew
            self.table.direction = 0;
        }
        let is_sn61 = scene
            .body(self.vehicle)
            .is_some_and(|own| own.definition.train_kind() == TrainKind::Sn61);
        if is_sn61 {
            // or its engine would stop
            self.to_idle(scene);
        }
    }

    /// The controller of an engine up to where it drives, however little (`mastercontrollersetidle`).
    pub(crate) fn to_idle(&self, scene: &mut Scene<'_, '_>) {
        while scene
            .body(self.controlling)
            .is_some_and(|motors| motors_on(&motors) == 0)
            && scene.command(self.controlling, C::IncMainCtrl { speed: 1 })
        {}
    }

    /// The reverser to neutral (`ZeroDirection`).
    pub(crate) fn zero_direction(&mut self, scene: &mut Scene<'_, '_>) {
        while self.reverser(scene) > 0 && scene.command(self.vehicle, C::DirectionBackward) {}
        while self.reverser(scene) < 0 && scene.command(self.vehicle, C::DirectionForward) {}
    }

    /// The reversers of all vehicles as that of the driver (`sync_consist_reversers`): moved all the way to the other side and
    /// back, for only a movement goes along the train.
    ///
    /// Unlike the newer original a trolley worked by hand is left alone. Its reverser back also counts the active cab down, and
    /// forward doesn't bring it back, so this movement would leave the driver without a cab and the trolley would never move. It
    /// has no other reversers to take along.
    pub(crate) fn sync_consist_reversers(&mut self, scene: &mut Scene<'_, '_>) {
        if scene
            .body(self.vehicle)
            .is_some_and(|own| own.definition.engine() == EngineKind::WheelsDriven)
        {
            return;
        }
        let before = self.reverser(scene);
        let high_start = self.is_emu(scene)
            && scene.body(self.vehicle).is_some_and(|own| {
                own.definition.engine() != EngineKind::ElectricInductionMotor
                    && own.state.traction.min_current == own.definition.fiz.series.min_current_high
            });
        let (away, back) = if before >= 0 {
            (C::DirectionBackward, C::DirectionForward)
        } else {
            (C::DirectionForward, C::DirectionBackward)
        };
        for _ in 0..3 {
            scene.command(self.vehicle, away.clone());
        }
        while self.reverser(scene) != before && scene.command(self.vehicle, back.clone()) {}
        if before > 0 && high_start {
            scene.command(self.vehicle, C::DirectionForward);
        }
    }
}
