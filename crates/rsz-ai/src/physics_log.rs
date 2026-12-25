// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/physicslog.cpp, vehicle/ai/situation.cpp (update_logs)
//! The log of the physics of a vehicle: a line goes out as [`crate::told::Told::PhysicsLog`], in the format of the files
//! `physicslog/<vehicle>.dat`.

use std::fmt::Write;

use rsz_core::{End, VehicleId};
use rsz_vehicle::world::VehicleWorld;
use serde::{Deserialize, Serialize};

use crate::driver::Driver;
use crate::scene::Scene;
use crate::told::Told;

/// Between two lines \[s\] (`deltalog`).
const LINE_EVERY: f64 = 0.05;

/// The first line of a log. The columns stay where they are for those who read them; a new one goes to the end.
pub const HEADER: &str = "Time[s] Velocity[m/s] Acceleration[m/ss] Coupler.Dist[m] Coupler.Force[N] TractionForce[kN] \
FrictionForce[kN] BrakeForce[kN] BrakePress[MPa] PipePress[MPa] MotorCurrent[A] MCP SCP BCP LBP Direction Command CVal1 CVal2 \
Security Wheelslip EngineTemp[Deg] OilTemp[Deg] WaterTemp[Deg] WaterAuxTemp[Deg] VehicleVelocity[km/h]";

/// Whose physics is logged (`WriteLogFlag`, `WriteTrainLogFlag`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicsLog {
    /// Nobody's.
    #[default]
    Off,
    /// The drivers of rail vehicles who lead their trains (`physicslog.trains`).
    Trains,
    /// Everybody's (`physicslog`).
    All,
}

impl Driver {
    /// A line every 0.05 s, if the log is on (`update_logs`).
    pub(crate) fn update_logs(&mut self, scene: &mut Scene<'_, '_>, dt: f64) {
        let on = match scene.around.settings.physics_log {
            PhysicsLog::Off => false,
            PhysicsLog::Trains => self.is_train(scene) && self.flags.primary,
            PhysicsLog::All => true,
        };
        if !on {
            // turned on it begins now, and doesn't make up for the time before
            self.timers.log = 0.0;
            return;
        }
        self.timers.log += dt;
        if self.timers.log > LINE_EVERY {
            self.timers.log -= LINE_EVERY;
            if let Some(line) = self.physics_line(scene.around.vehicles) {
                scene.tell(self.vehicle, Told::PhysicsLog(line));
            }
        }
    }

    /// The line of now, by the columns of [`HEADER`] (`physicslog_line`). None: his vehicle isn't there.
    pub fn physics_line(&self, vehicles: &VehicleWorld) -> Option<String> {
        physics_line(vehicles, self.vehicle, self.controlling, self.timers.elapsed)
    }
}

/// The line of a vehicle whose motors are in another one, or in itself, at a time \[s\], by the columns of [`HEADER`].
pub fn physics_line(
    vehicles: &VehicleWorld,
    vehicle: VehicleId,
    controlling: VehicleId,
    time: f64,
) -> Option<String> {
    let own = vehicles.fleet().vehicle(vehicle)?;
    let motors = vehicles.fleet().vehicle(controlling)?;
    let (state, drive) = (&own.state, &motors.state);
    let (body, brakes) = (&state.body, &state.air.brakes);
    let rear = &state.couplers[End::Rear];
    let command = &state.pending_command;
    let name = if command.text.is_empty() {
        "none"
    } else {
        &command.text
    };
    let heat = &drive.diesel.heat;
    let mut line = String::with_capacity(320);
    // writing into a text can't fail
    let mut put = |text: std::fmt::Arguments<'_>| _ = line.write_fmt(text);
    for value in [
        time,
        (11.31 * own.definition().wheel_diameter() * body.wheels.revolutions).abs(),
        drive.body.acceleration,
        rear.deflection,
        rear.force,
        state.traction.force,
        body.mass.rolling,
        body.forces.braking,
        brakes.cylinder_pressure,
        state.air.brake_pipe.pressure,
        drive.traction.motor_current,
    ] {
        put(format_args!("{value:.4} "));
    }
    let controllers = &drive.controllers;
    put(format_args!("{} {} ", controllers.main, controllers.second));
    let (handle, independent) = (brakes.levers.handle_smooth, brakes.levers.independent);
    put(format_args!(
        "{handle:.4} {independent:.4} {} ",
        controllers.direction
    ));
    put(format_args!(
        "{name} {:.4} {:.4} ",
        command.value1, command.value2
    ));
    let blinks = drive.security.protection.security.is_blinking();
    let slips = drive.body.wheels.slipping;
    put(format_args!("{} {} ", u8::from(blinks), u8::from(slips)));
    for value in [
        heat.engine_temperature,
        heat.oil_temperature,
        heat.gauge,
        heat.auxiliary_gauge,
    ] {
        put(format_args!("{value:.4} "));
    }
    // the second column is the speed of the wheels, 0 while they are locked
    put(format_args!("{:.4}", body.velocity * 3.6));
    Some(line)
}
