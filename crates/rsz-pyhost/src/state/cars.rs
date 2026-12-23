// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/update.cpp, vehicle/cab/train.cpp
//! The vehicles coupled for multiple control, as the screens of a unit show them.
//!
//! The names count in two ways: `eimp_pn3_bp` is the brake pipe of the third vehicle, `eimp_c3_im` the current of the
//! third vehicle with motors, and `eimp_u3_pf` the pantograph of the third unit, a unit being the vehicles which are
//! never taken apart.

use super::CabState;
use crate::values::Values;

/// The vehicles the scripts are told of.
const CARS: usize = 20;
/// The vehicles with motors, and the units.
const MOTORS: usize = 8;
/// The most inverters of a vehicle.
const INVERTERS: usize = 64;

/// An inverter of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inverter {
    /// It works.
    pub is_active: bool,
    /// It is out of order.
    pub has_failed: bool,
    /// It may work.
    pub is_allowed: bool,
}

/// The motors of a vehicle fed by inverters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InductionState {
    /// The force the motors give now, kN; below 0 when braking.
    pub force: f64,
    /// The whole force at this speed, kN.
    pub full_force: f64,
    /// The current which makes the field, A.
    pub field_current: f64,
    /// The voltage of the motors, V.
    pub motor_voltage: f64,
    /// The inverters.
    pub inverters: Vec<Inverter>,
}

/// The engine of a vehicle, when it is a diesel one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DieselState {
    /// Revolutions of the engine in a minute.
    pub engine_revolutions: f64,
    /// Those of the axles, in a second.
    pub axle_revolutions: f64,
    /// The filling asked for, 0 to 1.
    pub wanted_fill: f64,
    /// The filling there is.
    pub fill: f64,
    /// How far the clutch is to be closed.
    pub wanted_clutch: f64,
    /// How far it is.
    pub clutch: f64,
    /// The water, °C.
    pub water_temperature: f64,
    /// The pressure of the oil.
    pub oil_pressure: f64,
    /// The engine, °C.
    pub engine_temperature: f64,
    /// The filling of the retarder.
    pub retarder_fill: f64,
}

/// What a vehicle with motors has whatever moves them. A vehicle without them has none of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    /// The line breaker is closed.
    pub line_breaker: bool,
    /// The voltage of the battery, V.
    pub battery_voltage: f64,
    /// The overload relay has tripped.
    pub fuse: bool,
    /// The battery is on.
    pub battery: bool,
    /// The converter runs.
    pub converter: bool,
    /// The heating of the train is on.
    pub heating: bool,
    /// The current the vehicle takes, A.
    pub current: f64,
    /// The voltage it gets, V.
    pub voltage: f64,
}

/// A compressor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Compressor {
    /// It may run: by the driver's will, or because it starts by itself.
    pub is_allowed: bool,
    /// It runs.
    pub is_running: bool,
}

/// A vehicle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Car {
    /// Its name.
    pub name: String,
    /// Its type; the last letter tells the vehicles of a unit apart (`4ea`, `4eb`).
    pub type_name: String,
    /// It isn't to be taken apart from the next one, so both are of one unit.
    pub is_joined_to_next: bool,
    /// The pressure of the brake cylinder.
    pub brake_cylinder: f64,
    /// That of the brake pipe.
    pub brake_pipe: f64,
    /// That of the main pipe.
    pub main_pipe: f64,
    /// That of the control reservoir.
    pub control_reservoir: f64,
    /// That of the auxiliary reservoir.
    pub auxiliary_reservoir: f64,
    /// That of the spring brake.
    pub spring_brake: f64,
    /// The spring brake is on.
    pub is_spring_brake_on: bool,
    /// The spring brake is shut off.
    pub is_spring_brake_shut: bool,
    /// The mass with the load, t, without what turning wheels add.
    pub mass: f64,
    /// The doors at the left and at the right are open, be it a little.
    pub doors: [bool; 2],
    /// The steps there are out.
    pub steps: [bool; 2],
    /// How many doors it has.
    pub door_count: i32,
    /// Its wheels slip.
    pub is_slipping: bool,
    /// The front and the rear pantograph are up; nothing for a vehicle which takes no current by them.
    pub pantographs: Option<[bool; 2]>,
    /// Its compressor.
    pub compressor: Compressor,
    /// Whether it has one of its own.
    pub has_compressor: bool,
    /// What it has when there are motors.
    pub drive: Drive,
    /// Motors fed by inverters.
    pub induction: Option<InductionState>,
    /// A diesel engine.
    pub diesel: Option<DieselState>,
}

/// What a vehicle with motors shows.
#[derive(Clone, Copy, Default)]
struct Motor {
    /// `fr`, `frt`, `frb`, `pr`, `prt`, `prb`, `im`, `vm`, `ihv`, `uhv`
    induction: [f64; 10],
    /// `enrot`…
    diesel: [f64; 10],
    drive: Drive,
}

/// What the names are made of.
pub(super) struct Unit<'a> {
    cars: &'a [Car],
    /// The unit each of the cars is in, from 1.
    units: Vec<usize>,
    unit_count: usize,
    motors: [Motor; MOTORS],
    motor_count: usize,
    /// Those of all the motors together, in the same order as in a [`Motor`].
    whole: [f64; 10],
    pantographs: [[bool; 2]; MOTORS],
    compressors: [Compressor; MOTORS],
}

/// A value, its part above 0, and that below.
fn split(value: f64) -> [f64; 3] {
    [value, value.max(0.0), -value.min(0.0)]
}

impl<'a> Unit<'a> {
    pub fn of(state: &'a CabState) -> Self {
        let cars = state.cars.get(..CARS).unwrap_or(&state.cars);
        let mut unit = Self {
            cars,
            units: Vec::with_capacity(cars.len()),
            unit_count: 1,
            motors: [Motor::default(); MOTORS],
            motor_count: 0,
            whole: [0.0; 10],
            pantographs: Default::default(),
            compressors: Default::default(),
        };
        for (index, car) in cars.iter().enumerate() {
            let number = unit.unit_count;
            unit.units.push(number);
            if let Some(both) = unit.compressors.get_mut(number - 1) {
                both.is_allowed |= car.compressor.is_allowed;
                both.is_running |= car.has_compressor && car.compressor.is_running;
            }
            if let (Some(up), Some(both)) = (car.pantographs, unit.pantographs.get_mut(number - 1)) {
                both[0] |= up[0];
                both[1] |= up[1];
            }
            unit.add_motors(car);
            if !car.is_joined_to_next && index + 1 < state.cars.len() {
                unit.unit_count += 1;
            }
        }
        let [demand, power, brake] = split(state.controllers.demand);
        let (traction, braking) = (
            power * state.controllers.full_force,
            brake * state.controllers.full_force,
        );
        unit.whole[..6].copy_from_slice(&[traction - braking, traction, braking, demand, power, brake]);
        unit
    }

    /// Takes the next place among those with motors. The original gives a vehicle with inverters and a diesel engine
    /// two.
    fn next_motor(&mut self, drive: Drive) -> Option<&mut Motor> {
        let motor = self.motors.get_mut(self.motor_count)?;
        self.motor_count += 1;
        motor.drive = drive;
        Some(motor)
    }

    fn add_motors(&mut self, car: &Car) {
        if let Some(induction) = &car.induction
            && let Some(motor) = self.next_motor(car.drive)
        {
            let (force, share) = (
                split(induction.force),
                split(induction.force / induction.full_force.max(1.0)),
            );
            motor.induction[..3].copy_from_slice(&force);
            motor.induction[3..6].copy_from_slice(&share);
            motor.induction[6..].copy_from_slice(&[
                induction.field_current,
                induction.motor_voltage,
                car.drive.current,
                car.drive.voltage,
            ]);
            self.whole[6] += car.drive.current;
        }
        if let Some(diesel) = &car.diesel
            && let Some(motor) = self.next_motor(car.drive)
        {
            motor.diesel = [
                diesel.engine_revolutions,
                diesel.axle_revolutions,
                diesel.wanted_fill,
                diesel.fill,
                diesel.wanted_clutch,
                diesel.clutch,
                diesel.water_temperature,
                diesel.oil_pressure,
                diesel.engine_temperature,
                diesel.retarder_fill,
            ];
        }
    }

    /// How much of the electrodynamic brake is asked for, 0 to 1.
    pub fn motor_brake(&self) -> f64 {
        self.whole[5]
    }

    pub fn set(&self, values: &mut Values) {
        self.set_motors(values);
        self.set_inverters(values);
        self.set_cars(values);
        for (name, count) in [
            ("car_no", self.cars.len()),
            ("power_no", self.motor_count),
            ("unit_no", self.unit_count),
        ] {
            values.set(name, i32::try_from(count).unwrap_or(i32::MAX));
        }
    }

    fn set_motors(&self, values: &mut Values) {
        for (name, value) in ["fd", "fdt", "fdb", "pd", "pdt", "pdb", "itothv", "1", "2", "3"]
            .iter()
            .zip(self.whole)
        {
            values.set(format!("eimp_t_{name}"), value);
        }
        for (index, motor) in self.motors.iter().enumerate() {
            let number = index + 1;
            let names = ["fr", "frt", "frb", "pr", "prt", "prb", "im", "vm", "ihv", "uhv"];
            for (name, value) in names.iter().zip(motor.induction) {
                values.set(format!("eimp_c{number}_{name}"), value);
            }
            let names = [
                "enrot",
                "nrot",
                "fill_des",
                "fill_real",
                "clutch_des",
                "clutch_real",
                "water_temp",
                "oil_press",
                "engine_temp",
                "retarder_fill",
            ];
            for (name, value) in names.iter().zip(motor.diesel) {
                values.set(format!("diesel_param_{number}_{name}"), value);
            }
            let drive = &motor.drive;
            values.set(format!("eimp_c{number}_cv"), drive.battery_voltage);
            for (name, value) in [
                ("ms", drive.line_breaker),
                ("fuse", drive.fuse),
                ("batt", drive.battery),
                ("conv", drive.converter),
                ("heat", drive.heating),
            ] {
                values.set(format!("eimp_c{number}_{name}"), value);
            }
            let (pantographs, compressor) = (self.pantographs[index], self.compressors[index]);
            for (name, value) in [
                ("pf", pantographs[0]),
                ("pr", pantographs[1]),
                ("comp_a", compressor.is_allowed),
                ("comp_w", compressor.is_running),
            ] {
                values.set(format!("eimp_u{number}_{name}"), value);
            }
        }
        let compressors = self.cars.iter().enumerate().filter(|(_, car)| car.has_compressor);
        values.set(
            "compressors_no",
            i32::try_from(compressors.clone().count()).unwrap_or(i32::MAX),
        );
        for (place, (index, car)) in compressors.enumerate() {
            let number = place + 1;
            values.set(format!("compressors_{number}_allow"), car.compressor.is_allowed);
            values.set(format!("compressors_{number}_work"), car.compressor.is_running);
            // counted from 0, unlike everything else
            values.set(
                format!("compressors_{number}_car_no"),
                i32::try_from(index).unwrap_or(i32::MAX),
            );
        }
    }

    /// The inverters have only the names there is something for, unlike everything else.
    fn set_inverters(&self, values: &mut Values) {
        let with_inverters = self
            .cars
            .iter()
            .filter_map(|car| car.induction.as_ref())
            .take(MOTORS);
        for (index, induction) in with_inverters.enumerate() {
            let number = index + 1;
            let inverters = induction
                .inverters
                .get(..INVERTERS)
                .unwrap_or(&induction.inverters);
            values.set(
                format!("eimp_c{number}_invno"),
                i32::try_from(inverters.len()).unwrap_or(i32::MAX),
            );
            for (index, inverter) in inverters.iter().enumerate() {
                let label = format!("eimp_c{number}_inv{}", index + 1);
                values.set(format!("{label}_act"), inverter.is_active);
                values.set(format!("{label}_error"), inverter.has_failed);
                values.set(format!("{label}_allow"), inverter.is_allowed);
            }
        }
    }

    fn set_cars(&self, values: &mut Values) {
        let none = Car::default();
        for index in 0..CARS {
            let number = index + 1;
            let car = self.cars.get(index).unwrap_or(&none);
            for (name, value) in [
                ("bc", car.brake_cylinder),
                ("bp", car.brake_pipe),
                ("sp", car.main_pipe),
                ("cp", car.control_reservoir),
                ("rp", car.auxiliary_reservoir),
                ("mass", car.mass),
                ("spring", car.spring_brake),
            ] {
                values.set(format!("eimp_pn{number}_{name}"), value);
            }
            values.set(format!("brakes_{number}_spring_active"), car.is_spring_brake_on);
            values.set(
                format!("brakes_{number}_spring_shutoff"),
                car.is_spring_brake_shut,
            );
            values.set(format!("doors_{number}"), car.doors[0] || car.doors[1]);
            values.set(format!("doors_l_{number}"), car.doors[0]);
            values.set(format!("doors_r_{number}"), car.doors[1]);
            values.set(format!("doorstep_l_{number}"), car.steps[0]);
            values.set(format!("doorstep_r_{number}"), car.steps[1]);
            values.set(format!("doors_no_{number}"), car.door_count);
            let unit = self.units.get(index).copied().unwrap_or(0);
            let letter = car
                .type_name
                .chars()
                .next_back()
                .map(String::from)
                .unwrap_or_default();
            values.set(format!("code_{number}"), format!("{unit}{letter}"));
            values.set(format!("car_name{number}"), car.name.as_str());
            values.set(format!("slip_{number}"), car.is_slipping);
        }
    }
}
