// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/train.cpp, vehicle/cab/update.cpp
//! What the screens of a cab are told of the vehicle, its train, its driver and the world.
//!
//! [`CabState`] is filled by those who simulate; [`CabState::values`] makes the names the scripts know of it. A
//! script which asks for a name that isn't there fails, so all the names are always there, also those of devices the
//! vehicle hasn't.

mod cars;
mod timetable;

pub use cars::{Car, Compressor, DieselState, Drive, InductionState, Inverter};
pub use timetable::set_timetable;

use rsz_protection::ScreenValue;
use rsz_scenery::timetable::Timetable;

use crate::values::{Value, Values};

/// The buttons a cab may have for its own purposes. The fourth is the light of the instruments.
pub const UNIVERSAL_BUTTONS: usize = 30;

impl From<ScreenValue> for Value {
    fn from(value: ScreenValue) -> Self {
        match value {
            ScreenValue::Flag(value) => Self::Bool(value),
            ScreenValue::Integer(value) => Self::Integer(value.into()),
            ScreenValue::Number(value) => Self::Float(value),
            ScreenValue::Text(value) => Self::Text(value),
        }
    }
}

/// The line breaker of the vehicle which is controlled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineBreaker {
    /// Whether it is closed.
    pub is_closed: bool,
    /// Whether it can be closed as far as it is itself concerned.
    pub is_initialised: bool,
    /// Seconds it still needs to be ready.
    pub time_left: f64,
    /// Seconds it needs altogether.
    pub time: f64,
}

/// Electricity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Power {
    /// The low voltage is there: 24 V.
    pub has_24v: bool,
    /// The voltage of the converter is there: 110 V.
    pub has_110v: bool,
    /// The line breaker.
    pub line_breaker: LineBreaker,
    /// The high voltage the cab shows, V.
    pub high_voltage: f64,
    /// The relay of the converter and the heating has tripped.
    pub converter_overload: bool,
    /// The compressor runs.
    pub compressor: bool,
    /// The small compressor of the pantographs runs.
    pub pantograph_compressor: bool,
    /// The pressure of the pantographs.
    pub pantograph_pressure: f64,
    /// The voltage at the pantographs, V.
    pub traction_voltage: f64,
    /// The voltage of the motors, V.
    pub motor_voltage: f64,
    /// The current of the motors, A.
    pub motor_current: f64,
    /// The overload relay of the motors has tripped.
    pub fuse: bool,
    /// The fuse of the electropneumatic brake is in.
    pub ep_fuse: bool,
    /// Energy taken from the wire, kWh.
    pub energy_drawn: f64,
    /// Energy given back, kWh.
    pub energy_returned: f64,
}

/// The levers of the driver, and what follows them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controllers {
    /// The reverser: -1 back, 0 none, 1 ahead.
    pub direction: i32,
    /// The position of the master controller.
    pub main: i32,
    /// The number of its positions.
    pub main_positions: i32,
    /// The position the switch group has reached.
    pub main_actual: i32,
    /// The position of the second controller.
    pub second: i32,
    /// The one which has been reached.
    pub second_actual: i32,
    /// The controller of the electrodynamic brake.
    pub dynamic_brake: f64,
    /// The handle of the train brake.
    pub train_brake: f64,
    /// The handle of the brake of the locomotive.
    pub independent_brake: f64,
    /// The speed about to be set for the cruise control, km/h.
    pub new_speed: f64,
    /// What the controller of an engine with induction motors asks for: from -1, all the brake, to 1, all the power.
    pub demand: f64,
    /// The whole force of the motors at this speed, kN.
    pub full_force: f64,
}

/// The cruise control.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpeedControl {
    /// The speed set, km/h.
    pub speed: f64,
    /// The power it may use, 0 to 1.
    pub power: f64,
    /// It is on.
    pub is_active: bool,
    /// It waits to be on again.
    pub is_standby: bool,
}

/// The brakes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Brakes {
    /// The hand brake, 0 when released.
    pub hand: i32,
    /// The pressure the brake of the locomotive gives.
    pub independent_pressure: f64,
    /// The pressure of the electrodynamic brake in distributors which have one, else 0.
    pub electrodynamic_pressure: f64,
    /// The emergency brake is pulled.
    pub emergency: bool,
    /// The delay which is set, as the numbers of the original: 1 G, 2 P, 4 R, 128 with the magnetic brake.
    pub delay: i32,
    /// The mode which is set, as the numbers of the original: 1 PS, 2 PN, 4 EP, 8 MED.
    pub mode: i32,
    /// The brake pipe is locked.
    pub is_pipe_locked: bool,
}

/// What else there is in the cab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices {
    /// The lights lit at the front and the rear of the vehicle, as the bits of the original.
    pub lights: [i32; 2],
    /// The same of the whole train, as seen from the cab.
    pub train_lights: [i32; 2],
    /// The dimmer switches the lights off.
    pub is_dimmer_off: bool,
    /// The lights of the compartments are on, or disabled: the original doesn't tell the two apart.
    pub compartment_lights: bool,
    /// The lamp of the vigilance blinks (CA).
    pub vigilance: bool,
    /// The lamp of the signal in the cab blinks (SHP).
    pub cab_signal: bool,
    /// The way counted since the button was pressed, m; below 0 when it isn't counted.
    pub distance_counter: f64,
    /// The light of the instruments.
    pub instrument_light: bool,
    /// The buttons which are pressed.
    pub universal: [bool; UNIVERSAL_BUTTONS],
    /// The radio is on.
    pub radio: bool,
    /// Its fuse is in.
    pub radio_fuse: bool,
    /// Its channel.
    pub radio_channel: i32,
    /// Its volume, 0 to 1.
    pub radio_volume: f64,
    /// The doors are locked.
    pub door_lock: bool,
    /// The steps come out.
    pub door_step: bool,
    /// The doors at the left and at the right may be opened.
    pub door_permits: [bool; 2],
}

/// How the vehicle moves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// The speed, km/h.
    pub speed: f64,
    /// The force of the motors, N.
    pub traction_force: f64,
    /// The wheels slip.
    pub is_slipping: bool,
    /// Sand is given.
    pub is_sanding: bool,
    /// The way since the start of the game, km.
    pub distance: f64,
    /// The way of all its life, km.
    pub odometer: f64,
}

/// The engine with a generator of a vehicle for two kinds of power.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Genset {
    /// The vehicle has one.
    pub is_fitted: bool,
    /// It runs.
    pub is_running: bool,
    /// It is being started.
    pub is_starting: bool,
    /// Its revolutions in a minute.
    pub revolutions: f64,
    /// Its voltage, V.
    pub voltage: f64,
    /// Its power, kW.
    pub power: f64,
    /// Its fuel, l.
    pub fuel: f64,
    /// Its tank, l.
    pub fuel_capacity: f64,
    /// What is wrong with it, as the numbers of the original; 0 for nothing.
    pub fault: i32,
    /// The motors take its power and not that of the wire.
    pub is_selected: bool,
}

/// What the supply of a locomotive with induction motors is set to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Supply {
    /// The limit of the line current which is set, A; 0 for none.
    pub current_limit: f64,
    /// The nominal voltage of the supply system in use, V; 0 for a vehicle with one system only.
    pub nominal_voltage: f64,
}

/// What the driver knows: the player's own, or the one who would drive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Driver {
    /// The speed to go, km/h.
    pub wanted_speed: f64,
    /// The limit of the line.
    pub road_speed: f64,
    /// That of the last board with a limit.
    pub last_limit: f64,
    /// That of the last signal.
    pub last_signal: f64,
    /// That of the next signal.
    pub next_signal: f64,
    /// The next one of all.
    pub next_speed: f64,
    /// How far away, m.
    pub distance: f64,
    /// The train stands at a stop of its timetable.
    pub is_at_stop: bool,
    /// The length of the train, m.
    pub train_length: f64,
}

/// The timetable of the train and how far it has come.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Journey {
    /// What it is to do.
    pub timetable: Timetable,
    /// The stop it is at or goes to, from 1; 0 before the first.
    pub stop: usize,
    /// The first stop which is shown.
    pub first_shown: usize,
}

/// The world outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    /// The file of the scenery.
    pub scenery: String,
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// The second.
    pub second: u8,
    /// The temperature of the air, °C.
    pub air_temperature: f64,
    /// The light of the day, 0 to 1.
    pub luminance: f64,
    /// The clouds, 0 to 2; what is above 1 darkens the day.
    pub overcast: f64,
}

/// All that the screens of a cab are told, the parameters of the `.mmd` and the points touched apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CabState {
    /// The name of the vehicle.
    pub name: String,
    /// The cab the driver is in: 1 the front one, -1 the rear one, 0 between them.
    pub cab: i32,
    /// The cab which controls, 0 for none.
    pub active_cab: i32,
    /// This cab is the first of the train.
    pub is_master: bool,
    /// Electricity.
    pub power: Power,
    /// The levers.
    pub controllers: Controllers,
    /// The cruise control.
    pub speed_control: SpeedControl,
    /// The brakes.
    pub brakes: Brakes,
    /// What else there is in the cab.
    pub devices: Devices,
    /// How the vehicle moves.
    pub motion: Motion,
    /// The engine with a generator.
    pub genset: Genset,
    /// What its supply is set to.
    pub supply: Supply,
    /// The vehicles coupled with the line for multiple control, from that at the end where the driver is.
    pub cars: Vec<Car>,
    /// What the driver knows.
    pub driver: Driver,
    /// The timetable.
    pub journey: Journey,
    /// The world outside.
    pub world: World,
    /// The ETCS, from `rsz_protection::etcs_screen_values`. Without it `etcs` is false, and that is all.
    pub etcs: Vec<(&'static str, ScreenValue)>,
}

fn yes_or_no(values: &mut Values, pairs: &[(&str, bool)]) {
    for &(name, value) in pairs {
        values.set(name, value);
    }
}

fn whole(values: &mut Values, pairs: &[(&str, i32)]) {
    for &(name, value) in pairs {
        values.set(name, value);
    }
}

fn numbers(values: &mut Values, pairs: &[(&str, f64)]) {
    for &(name, value) in pairs {
        values.set(name, value);
    }
}

impl CabState {
    /// The names and values the scripts get.
    pub fn values(&self) -> Values {
        let mut values = Values::default();
        let cars = cars::Unit::of(self);
        self.set_controls(&mut values, &cars);
        self.set_devices(&mut values);
        self.set_movement(&mut values);
        cars.set(&mut values);
        set_timetable(&mut values, &self.journey);
        self.set_world(&mut values);
        values
    }

    fn set_controls(&self, values: &mut Values, cars: &cars::Unit) {
        let Self {
            power,
            controllers,
            speed_control,
            brakes,
            ..
        } = self;
        values.set("name", self.name.as_str());
        let breaker = &power.line_breaker;
        yes_or_no(
            values,
            &[
                ("master", self.is_master),
                ("battery", power.has_24v),
                ("linebreaker", breaker.is_closed),
                (
                    "main_init",
                    breaker.time_left < breaker.time && breaker.time_left > 0.0,
                ),
                (
                    "main_ready",
                    !breaker.is_closed && power.high_voltage > 0.0 && breaker.is_initialised,
                ),
                ("converter", power.has_110v),
                ("converter_overload", power.converter_overload),
                ("compress", power.compressor),
                ("pant_compressor", power.pantograph_compressor),
                ("speedctrlactive", speed_control.is_active),
                ("speedctrlstandby", speed_control.is_standby),
                ("manual_brake", brakes.hand > 0),
                (
                    "dir_brake",
                    brakes.independent_pressure > 0.2 || cars.motor_brake() > 0.01,
                ),
                ("indir_brake", brakes.electrodynamic_pressure > 0.2),
                ("emergency_brake", brakes.emergency),
                ("pipelock", brakes.is_pipe_locked),
                ("fuse", power.fuse),
                ("epfuse", power.ep_fuse),
            ],
        );
        whole(
            values,
            &[
                ("cab", self.cab),
                ("cabactive", self.active_cab),
                ("direction", controllers.direction),
                ("mainctrl_pos", controllers.main),
                ("mainctrl_pos_count", controllers.main_positions),
                ("main_ctrl_actual_pos", controllers.main_actual),
                ("scndctrl_pos", controllers.second),
                ("scnd_ctrl_actual_pos", controllers.second_actual),
                ("brake_delay_flag", brakes.delay),
                ("brake_op_mode_flag", brakes.mode),
            ],
        );
        numbers(
            values,
            &[
                ("dynamicbrake_pos", controllers.dynamic_brake),
                ("brakectrl_pos", controllers.train_brake),
                ("localbrake_pos", controllers.independent_brake),
                ("new_speed", controllers.new_speed),
                ("speedctrl", speed_control.speed),
                ("speedctrlpower", speed_control.power),
                ("pantpress", power.pantograph_pressure.abs()),
                ("traction_voltage", power.traction_voltage.abs()),
                ("voltage", power.motor_voltage.abs()),
                ("im", power.motor_current.abs()),
                ("power_drawn", power.energy_drawn),
                ("power_returned", power.energy_returned),
            ],
        );
    }

    fn set_devices(&self, values: &mut Values) {
        let devices = &self.devices;
        yes_or_no(
            values,
            &[
                ("off_from_dimmer", devices.is_dimmer_off),
                ("lights_compartments", devices.compartment_lights),
                ("ca", devices.vigilance),
                ("shp", devices.cab_signal),
                ("radio", devices.radio),
                ("radio_fuse", devices.radio_fuse),
                ("door_lock", devices.door_lock),
                ("door_step", devices.door_step),
                ("door_permit_left", devices.door_permits[0]),
                ("door_permit_right", devices.door_permits[1]),
            ],
        );
        whole(
            values,
            &[
                ("lights_front", devices.lights[0]),
                ("lights_rear", devices.lights[1]),
                ("lights_train_front", devices.train_lights[0]),
                ("lights_train_rear", devices.train_lights[1]),
                ("radio_channel", devices.radio_channel),
            ],
        );
        numbers(
            values,
            &[
                ("distance_counter", devices.distance_counter),
                ("radio_volume", devices.radio_volume),
            ],
        );
        for (index, &is_pressed) in devices.universal.iter().enumerate() {
            let is_on = if index == 3 {
                devices.instrument_light
            } else {
                is_pressed
            };
            values.set(format!("universal{index}"), is_on);
        }
        if self.etcs.is_empty() {
            values.set("etcs", false);
        }
        for (name, value) in &self.etcs {
            values.set(*name, value.clone());
        }
    }

    fn set_movement(&self, values: &mut Values) {
        let Self {
            motion,
            genset,
            supply,
            driver,
            ..
        } = self;
        yes_or_no(
            values,
            &[
                ("slipping_wheels", motion.is_slipping),
                ("sanding", motion.is_sanding),
                ("genset_fitted", genset.is_fitted),
                ("genset_running", genset.is_running),
                ("genset_starting", genset.is_starting),
                ("train_atpassengerstop", driver.is_at_stop),
            ],
        );
        whole(
            values,
            &[
                ("genset_fault", genset.fault),
                ("traction_mode", genset.is_selected.into()),
            ],
        );
        numbers(
            values,
            &[
                ("velocity", motion.speed.abs()),
                ("tractionforce", motion.traction_force.abs()),
                ("odometer", motion.distance),
                ("odometer_total", motion.odometer),
                ("genset_rpm", genset.revolutions),
                ("genset_voltage", genset.voltage),
                ("genset_power", genset.power),
                ("genset_fuel", genset.fuel),
                ("genset_fuel_capacity", genset.fuel_capacity),
                ("line_current_limit", supply.current_limit),
                ("supply_voltage_nominal", supply.nominal_voltage),
                ("velocity_desired", driver.wanted_speed),
                ("velroad", driver.road_speed),
                ("vellimitlast", driver.last_limit),
                ("velsignallast", driver.last_signal),
                ("velsignalnext", driver.next_signal),
                ("velnext", driver.next_speed),
                ("actualproximitydist", driver.distance),
                ("train_length", driver.train_length),
            ],
        );
    }

    fn set_world(&self, values: &mut Values) {
        let world = &self.world;
        values.set("scenario", world.scenery.as_str());
        whole(
            values,
            &[
                ("hours", world.hour.into()),
                ("minutes", world.minute.into()),
                ("seconds", world.second.into()),
            ],
        );
        let light = world.luminance - (world.overcast - 1.0).max(0.0);
        numbers(
            values,
            &[("air_temperature", world.air_temperature), ("light_level", light)],
        );
    }
}

#[cfg(test)]
mod tests;
