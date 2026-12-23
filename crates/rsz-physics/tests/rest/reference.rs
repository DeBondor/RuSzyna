// SPDX-License-Identifier: MPL-2.0
//! The doors, the cabs, the devices and the hits against the original: `tests/reference/run.sh` runs the scenarios `others_*`
//! through tools/cpp-reference first and tells where the results are.

use std::path::Path;

use rsz_brakes::distributors::InitialState;
use rsz_core::End;
use rsz_physics::Vehicle;
use rsz_physics::types::Side;
use rsz_vehicle_def::fiz::TrainKind;

use crate::support::folder;
use crate::support::replay::{Column, replay};

fn flag(on: bool) -> f64 {
    f64::from(u8::from(on))
}

/// A number in single precision as its shortest text reads, which is how the original wrote it down.
fn single(number: f32) -> f64 {
    number.to_string().parse().unwrap_or(f64::NAN)
}

/// All that part of a vehicle keeps, and the movement.
const COLUMNS: &[Column] = &[
    ("Vel", |v| v.state.body.speed),
    ("travelSpeed", |v| v.state.body.velocity),
    ("accS", |v| v.state.body.acceleration),
    ("accSVBased", |v| v.state.body.smooth_acceleration),
    ("accN", |v| v.state.body.lateral),
    ("physicActivation", |v| flag(v.state.body.awake)),
    ("FStand", |v| v.state.body.forces.resisting),
    ("FTrain", |v| v.state.body.forces.driving),
    ("FTotal", |v| v.state.body.forces.total),
    ("brakingForce", |v| v.state.body.forces.braking),
    ("totalMass", |v| v.state.body.mass.total),
    ("nrotValue", |v| v.state.body.wheels.revolutions),
    ("slippingWheels", |v| flag(v.state.body.wheels.slipping)),
    ("wheelFlat", |v| v.state.body.wheels.flat),
    ("distCounter", |v| v.state.body.distance),
    ("DamageFlag", |v| f64::from(v.state.body.damage.0)),
    ("sandDose", |v| flag(v.state.body.sand.dosing)),
    ("SandDoseManual", |v| flag(v.state.body.sand.manual)),
    ("SandDoseAutoAllow", |v| flag(v.state.body.sand.automatic_allowed)),
    ("CabActive", |v| f64::from(v.state.cab.active)),
    ("cabOccupied", |v| f64::from(v.state.cab.occupied)),
    ("cabMaster", |v| flag(v.state.cab.master)),
    ("AutomaticCabActivation", |v| {
        flag(v.state.cab.automatic_activation)
    }),
    ("pulleeMode", |v| flag(v.state.cab.pullee_mode)),
    ("departureSignalOn", |v| flag(v.state.cab.departure_signal)),
    ("signalling", |v| flag(v.state.cab.brake_signalling)),
    ("radio", |v| flag(v.state.cab.radio)),
    ("mirrorForbidden", |v| flag(v.state.cab.mirrors_forbidden)),
    ("InactiveCabFlag", |v| f64::from(v.state.cab.inactive_actions.0)),
    ("warningSignal", |v| f64::from(v.state.cab.horns.0)),
    ("EmergencyBrakeWarningSignal", |v| {
        f64::from(v.state.cab.emergency_horns.0)
    }),
    ("Odometer.km", |v| v.state.cab.odometer.km),
    ("Odometer.start", |v| v.state.cab.odometer.start),
    ("DirActive", |v| f64::from(v.state.controllers.direction)),
    ("DirAbsolute", |v| {
        f64::from(v.state.controllers.direction_absolute)
    }),
    ("mainCtrlPos", |v| f64::from(v.state.controllers.main)),
    ("scndCtrlPos", |v| f64::from(v.state.controllers.second)),
    ("eimic", |v| v.state.controllers.integrated.demand),
    ("CommandIn.Value1", |v| v.state.pending_command.value1),
    ("CommandIn.Value2", |v| v.state.pending_command.value2),
    ("Doors.is_locked", |v| flag(v.state.doors.locked)),
    ("Doors.lock_enabled", |v| flag(v.state.doors.lock_enabled)),
    ("Doors.step_enabled", |v| flag(v.state.doors.step_enabled)),
    ("Doors.instances.0.open_permit", |v| {
        flag(v.state.doors.sides[Side::Right].open_permit)
    }),
    ("Doors.instances.0.local_open", |v| {
        flag(v.state.doors.sides[Side::Right].local_open)
    }),
    ("Doors.instances.0.local_close", |v| {
        flag(v.state.doors.sides[Side::Right].local_close)
    }),
    ("Doors.instances.0.remote_open", |v| {
        flag(v.state.doors.sides[Side::Right].remote_open)
    }),
    ("Doors.instances.0.remote_close", |v| {
        flag(v.state.doors.sides[Side::Right].remote_close)
    }),
    ("Doors.instances.0.auto_timer", |v| {
        single(v.state.doors.sides[Side::Right].auto_timer)
    }),
    ("Doors.instances.0.close_delay", |v| {
        single(v.state.doors.sides[Side::Right].close_delay)
    }),
    ("Doors.instances.0.open_delay", |v| {
        single(v.state.doors.sides[Side::Right].open_delay)
    }),
    ("Doors.instances.0.position", |v| {
        single(v.state.doors.sides[Side::Right].position)
    }),
    ("Doors.instances.0.step_position", |v| {
        single(v.state.doors.sides[Side::Right].step_position)
    }),
    ("Doors.instances.0.is_closed", |v| {
        flag(v.state.doors.sides[Side::Right].closed)
    }),
    ("Doors.instances.0.is_closing", |v| {
        flag(v.state.doors.sides[Side::Right].closing)
    }),
    ("Doors.instances.0.is_opening", |v| {
        flag(v.state.doors.sides[Side::Right].opening)
    }),
    ("Doors.instances.0.is_open", |v| {
        flag(v.state.doors.sides[Side::Right].open)
    }),
    ("Doors.instances.0.is_door_closed", |v| {
        flag(v.state.doors.sides[Side::Right].door_closed)
    }),
    ("Doors.instances.1.open_permit", |v| {
        flag(v.state.doors.sides[Side::Left].open_permit)
    }),
    ("Doors.instances.1.local_open", |v| {
        flag(v.state.doors.sides[Side::Left].local_open)
    }),
    ("Doors.instances.1.local_close", |v| {
        flag(v.state.doors.sides[Side::Left].local_close)
    }),
    ("Doors.instances.1.remote_open", |v| {
        flag(v.state.doors.sides[Side::Left].remote_open)
    }),
    ("Doors.instances.1.remote_close", |v| {
        flag(v.state.doors.sides[Side::Left].remote_close)
    }),
    ("Doors.instances.1.auto_timer", |v| {
        single(v.state.doors.sides[Side::Left].auto_timer)
    }),
    ("Doors.instances.1.close_delay", |v| {
        single(v.state.doors.sides[Side::Left].close_delay)
    }),
    ("Doors.instances.1.open_delay", |v| {
        single(v.state.doors.sides[Side::Left].open_delay)
    }),
    ("Doors.instances.1.position", |v| {
        single(v.state.doors.sides[Side::Left].position)
    }),
    ("Doors.instances.1.step_position", |v| {
        single(v.state.doors.sides[Side::Left].step_position)
    }),
    ("Doors.instances.1.is_closed", |v| {
        flag(v.state.doors.sides[Side::Left].closed)
    }),
    ("Doors.instances.1.is_closing", |v| {
        flag(v.state.doors.sides[Side::Left].closing)
    }),
    ("Doors.instances.1.is_opening", |v| {
        flag(v.state.doors.sides[Side::Left].opening)
    }),
    ("Doors.instances.1.is_open", |v| {
        flag(v.state.doors.sides[Side::Left].open)
    }),
    ("Doors.instances.1.is_door_closed", |v| {
        flag(v.state.doors.sides[Side::Left].door_closed)
    }),
    ("derailOutcome", |v| f64::from(v.state.derailment.outcome as u8)),
    ("derailedBy", |v| f64::from(v.state.derailment.reason as u8)),
    ("derailVelocity", |v| v.state.derailment.speed),
    ("derailCause", |v| f64::from(v.state.derailment.cause as u8)),
    ("derailAcceleration", |v| v.state.derailment.acceleration),
    ("derailSide", |v| f64::from(v.state.derailment.side)),
    ("collisionDerail", |v| {
        f64::from(v.state.derailment.collision as u8)
    }),
    ("derailmentDistance", |v| v.state.derailment.distance),
    ("derailmentreportsValue", |v| {
        f64::from(v.state.derailment.reports)
    }),
    ("crushreportsValue", |v| {
        f64::from(v.state.derailment.crush_reports)
    }),
    ("Couplers.0.CForce", |v| v.state.couplers[End::Front].force),
    ("Couplers.0.Dist", |v| v.state.couplers[End::Front].deflection),
    ("Couplers.0.CouplingFlag", |v| {
        f64::from(v.state.couplers[End::Front].couplings.0)
    }),
    ("Couplers.0.AutomaticCouplingAllowed", |v| {
        flag(v.state.couplers[End::Front].automatic_allowed)
    }),
    ("Couplers.0.closing", |v| v.state.couplers[End::Front].closing),
    ("Couplers.0.CheckCollision", |v| {
        flag(v.state.couplers[End::Front].collides)
    }),
    ("Couplers.0.broken", |v| flag(v.state.couplers[End::Front].broken)),
    ("Couplers.0.crush", |v| v.state.couplers[End::Front].crush),
    ("Couplers.0.crush_monitored", |v| {
        flag(v.state.couplers[End::Front].crush_monitored)
    }),
    ("Couplers.0.hit_force", |v| v.state.couplers[End::Front].hit_force),
    ("Couplers.0.hit_duration", |v| {
        v.state.couplers[End::Front].hit_duration
    }),
    ("Couplers.0.hit_handled", |v| {
        flag(v.state.couplers[End::Front].hit_handled)
    }),
    ("Couplers.0.inside_reported", |v| {
        flag(v.state.couplers[End::Front].inside_reported)
    }),
    ("Couplers.0.contact.m_absorbed", |v| {
        v.state.couplers[End::Front].contact.absorbed()
    }),
    ("Couplers.0.contact.m_crushed", |v| {
        v.state.couplers[End::Front].contact.crush_work()
    }),
    ("Couplers.1.CForce", |v| v.state.couplers[End::Rear].force),
    ("Couplers.1.Dist", |v| v.state.couplers[End::Rear].deflection),
    ("Couplers.1.CouplingFlag", |v| {
        f64::from(v.state.couplers[End::Rear].couplings.0)
    }),
    ("Couplers.1.AutomaticCouplingAllowed", |v| {
        flag(v.state.couplers[End::Rear].automatic_allowed)
    }),
    ("Couplers.1.closing", |v| v.state.couplers[End::Rear].closing),
    ("Couplers.1.CheckCollision", |v| {
        flag(v.state.couplers[End::Rear].collides)
    }),
    ("Couplers.1.broken", |v| flag(v.state.couplers[End::Rear].broken)),
    ("Couplers.1.crush", |v| v.state.couplers[End::Rear].crush),
    ("Couplers.1.crush_monitored", |v| {
        flag(v.state.couplers[End::Rear].crush_monitored)
    }),
    ("Couplers.1.hit_force", |v| v.state.couplers[End::Rear].hit_force),
    ("Couplers.1.hit_duration", |v| {
        v.state.couplers[End::Rear].hit_duration
    }),
    ("Couplers.1.hit_handled", |v| {
        flag(v.state.couplers[End::Rear].hit_handled)
    }),
    ("Couplers.1.inside_reported", |v| {
        flag(v.state.couplers[End::Rear].inside_reported)
    }),
    ("Couplers.1.contact.m_absorbed", |v| {
        v.state.couplers[End::Rear].contact.absorbed()
    }),
    ("Couplers.1.contact.m_crushed", |v| {
        v.state.couplers[End::Rear].contact.crush_work()
    }),
    ("SecuritySystem.vigilance_timer", |v| {
        v.state.security.protection.security.snapshot()[0]
    }),
    ("SecuritySystem.alert_timer", |v| {
        v.state.security.protection.security.snapshot()[1]
    }),
    ("SecuritySystem.press_timer", |v| {
        v.state.security.protection.security.snapshot()[2]
    }),
    ("SecuritySystem.velocity", |v| {
        v.state.security.protection.security.snapshot()[3]
    }),
    ("SecuritySystem.cabsignal_active", |v| {
        v.state.security.protection.security.snapshot()[4]
    }),
    ("SecuritySystem.pressed", |v| {
        v.state.security.protection.security.snapshot()[5]
    }),
    ("SecuritySystem.enabled", |v| {
        v.state.security.protection.security.snapshot()[6]
    }),
    ("SecuritySystem.cabsignal_lock", |v| {
        v.state.security.protection.security.snapshot()[7]
    }),
    ("SecuritySystem.vigilance_suspended", |v| {
        v.state.security.protection.security.snapshot()[8]
    }),
    ("SecuritySystem.power", |v| {
        v.state.security.protection.security.snapshot()[9]
    }),
    ("radioStopFlag", |v| {
        flag(v.state.security.protection.radio_stop_state().is_braking())
    }),
    ("brakePipe.pressure", |v| v.state.air.brake_pipe.pressure),
    ("brakes.cylinderPressure", |v| {
        v.state.air.brakes.cylinder_pressure
    }),
    ("brakes.alarmChain", |v| flag(v.state.air.brakes.alarm_chain)),
    ("epFuse", |v| flag(v.state.air.brakes.ep_fuse)),
    ("brakes.spring.activate", |v| {
        flag(v.state.air.brakes.spring.activate)
    }),
    ("brakes.spring.shutOff", |v| {
        flag(!v.state.air.brakes.spring.connected)
    }),
    ("brakes.handBrakePosition", |v| {
        f64::from(v.state.air.brakes.levers.hand_brake)
    }),
    ("air.compressor.allow", |v| {
        flag(v.state.air.supply.compressor.allowed)
    }),
    ("lowVoltage.power24vAvailable", |v| {
        flag(v.state.electrics.low_voltage.power_24v)
    }),
    ("lowVoltage.batteryOn", |v| {
        flag(v.state.electrics.low_voltage.battery_on)
    }),
    ("CompartmentLights.is_enabled", |v| {
        flag(v.state.electrics.lights.compartments.enabled)
    }),
    ("CompartmentLights.is_active", |v| {
        flag(v.state.electrics.lights.compartments.active)
    }),
];

/// Whether the hits of the original smash a coupler, by chance.
const CHANCES: &[&str] = &["Couplers.0.broken", "Couplers.1.broken", "DamageFlag"];

/// Gives a vehicle what the dice of the original gave it, the pressures of the released and of the fully braked pipe, and the
/// air which comes of them.
fn as_drawn(vehicle: &mut Vehicle, value: &dyn Fn(&str) -> Option<f64>) {
    let of = |name: &str| value(name).unwrap_or_else(|| panic!("no {name}"));
    let definition = vehicle.definition().clone();
    let mut distributor = definition.brakes.make_distributor();
    let state = &mut vehicle.state;
    let individual = &mut state.individual;
    individual.pipe_high_pressure = of("brakes.config.pipeHighPressure");
    individual.pipe_low_pressure = of("brakes.config.pipeLowPressure");
    let brakes = &mut state.air.brakes;
    let pressure = if brakes.cylinder_pressure == 0.0 {
        individual.pipe_high_pressure
    } else {
        individual.pipe_low_pressure
    };
    distributor.init(&InitialState {
        pipe: pressure,
        pipe_high: individual.pipe_high_pressure,
        pipe_low: individual.pipe_low_pressure,
        cylinder: brakes.cylinder_pressure,
        delay: brakes.delay_setting,
    });
    *brakes.distributor = distributor;
    brakes.handle.init(pressure);
    // the original gives the fast independent valve to the electric multiple units alone, see "needed elsewhere"
    if definition.fiz.body.kind == TrainKind::Dmu {
        let most = definition.fiz.brakes.max_cylinder_pressure.local;
        *brakes.independent_handle = definition.brakes.make_independent_handle(most, false);
    }
    for (name, value) in [
        (
            "brakes.controlReservoirPressure",
            &mut brakes.control_reservoir_pressure,
        ),
        ("brakes.pipeLimiterPressure", &mut brakes.pipe_limiter_pressure),
        (
            "brakes.equivalentPipePressure",
            &mut brakes.equivalent_pipe_pressure,
        ),
    ] {
        *value = of(name);
    }
    brakes.levers.handle = of("brakes.handlePosition") as i32;
    brakes.levers.handle_real = of("brakes.handlePositionReal");
    brakes.levers.handle_smooth = brakes.levers.handle_real;
    let pipe = &mut state.air.brake_pipe;
    pipe.pressure = of("brakePipe.pressure");
    pipe.reservoir.fill(pipe.pressure);
}

fn as_the_original(scenario: &str, share: f64) {
    compare(scenario, share, &[]);
}

/// The same without the columns the dice of the original decide.
fn compare(scenario: &str, share: f64, by_chance: &[&str]) {
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), folder("RSZ_REF_PHYSICS")) else {
        println!("RSZ_MASZYNA_DIR or RSZ_REF_PHYSICS isn't set");
        return;
    };
    let scenarios = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    let columns: Vec<Column> = COLUMNS
        .iter()
        .filter(|(name, _)| !by_chance.contains(name))
        .copied()
        .collect();
    let outcome = replay(scenario, &scenarios, &results, &installation, &columns, as_drawn);
    outcome.print(scenario);
    outcome.assert_within(share);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_run_into_each_other() {
    as_the_original("others_hits", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn in_frames_of_one_step() {
    as_the_original("others_hits_steps", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_the_physical_couplers() {
    as_the_original("others_hits_couplers", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_the_old_collisions() {
    compare("others_hits_old", 1e-9, CHANCES);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_monitor_only_tells() {
    compare("others_hits_monitor", 1e-9, CHANCES);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn curves_throw_trains_off_the_rails() {
    as_the_original("others_derailed", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn by_the_old_draw() {
    as_the_original("others_derailed_old", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_monitor_of_the_derailments() {
    as_the_original("others_derailed_monitor", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn doors_of_every_kind() {
    // of the numbers in single precision, two texts are as short now and then
    as_the_original("others_doors", 1e-7);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn cabs_and_the_cable() {
    as_the_original("others_cabs", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_vigilance_devices() {
    as_the_original("others_vigilance", 1e-9);
}
#[test]
#[ignore = "needs a MaSzyna installation"]
fn road_vehicles_make_wrecks_of_each_other() {
    as_the_original("others_road", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn road_vehicles_with_the_old_collisions() {
    compare("others_road_old", 1e-9, CHANCES);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn trains_push_each_other_off_the_track() {
    as_the_original("others_pushed", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_same_with_the_physical_couplers() {
    as_the_original("others_pushed_couplers", 1e-9);
}
