// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/screens.cpp, vehicle/cab/train.cpp (GetTrainState), vehicle/cab/update.cpp (updateUnitStates), vehicle/cab/setup.cpp (pyscreen:)
//! The screens of a cab: when each wants a new picture, the points touched on it, and all that its script is told.

use std::collections::BTreeMap;

use rsz_core::{End, VehicleId};
use rsz_physics::electrics::lights::dimmer_position;
use rsz_physics::electrics::main_switch::is_main_circuit_initialised;
use rsz_physics::electrics::sources::genset_selected;
use rsz_physics::types::{CouplingSet, Side};
use rsz_physics::{Fleet, Vehicle};
use rsz_protection::etcs_screen_values;
use rsz_pyhost::state::{
    self, CabState, Car, Compressor, DieselState, Drive, Driver, InductionState, Inverter, Journey, World,
};
use rsz_vehicle_def::cab::{CabDef, Control, ScreenDef};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, SourceKind};
use rsz_vehicle_def::screens::{Language, Screen};

use crate::cab::{Cab, CabSettings};
use crate::parts::CabParts;
use crate::units::{self, cab_end};

/// More points than anybody touches between two pictures.
const MOST_TOUCHES: usize = 64;
/// The buttons of a cab for its own purposes.
const UNIVERSALS: usize = state::UNIVERSAL_BUTTONS;

/// A screen of the cab somebody is in.
#[derive(Clone, Debug, PartialEq)]
pub struct CabScreen {
    /// How it is drawn.
    pub screen: Screen,
    /// The time between two pictures \[s\]; none for a screen which is drawn once.
    interval: Option<f64>,
    /// How long ago the last one was asked for.
    waited: f64,
    /// It wants a picture.
    is_due: bool,
    touches: Vec<[f32; 2]>,
}

impl CabScreen {
    fn new(screen: &Screen, of_cab: i32, settings: &CabSettings) -> Self {
        // under -1: that time and no other
        let milliseconds = match screen.interval.unwrap_or(0) {
            0 => Some(settings.screen_interval.max(of_cab)),
            own if own > 0 => Some(own.max(settings.screen_interval)),
            -1 => None,
            own => Some(own.saturating_neg()),
        };
        // that of a script of Lua or of WebAssembly is in pictures of the game, which its host counts
        let interval = match screen.language {
            Language::Python => milliseconds.map(|time| f64::from(time) * 0.001),
            _ => Some(0.0),
        };
        Self {
            screen: screen.clone(),
            interval,
            waited: 0.0,
            is_due: true,
            touches: Vec::new(),
        }
    }

    /// Whether it wants a new picture.
    pub fn is_due(&self) -> bool {
        self.is_due
    }

    /// Somebody touched it: a point from 0 to 1, to the right and down.
    pub fn touch(&mut self, point: [f32; 2]) {
        if self.touches.len() < MOST_TOUCHES && point.iter().all(|part| part.is_finite()) {
            self.touches.push(point);
        }
    }

    /// Its picture is being made: takes the points touched since the last one.
    pub fn draw(&mut self) -> Vec<[f32; 2]> {
        self.is_due = false;
        self.waited = 0.0;
        std::mem::take(&mut self.touches)
    }

    /// How long it has waited \[s\], and the points touched on it.
    pub(crate) fn memory(&self) -> (f64, Vec<[f32; 2]>) {
        (self.waited, self.touches.clone())
    }

    /// Waits as it did. It still wants a picture, for whoever draws it has none.
    pub(crate) fn remember(&mut self, (waited, touches): &(f64, Vec<[f32; 2]>)) {
        self.waited = *waited;
        for point in touches {
            self.touch(*point);
        }
    }
}

/// The screens of a cab whose submodels are there.
pub(crate) fn screens_of(cab: &CabDef, parts: &CabParts, settings: &CabSettings) -> Vec<CabScreen> {
    let of_cab = cab.screen_interval.unwrap_or(0);
    let is_there =
        |definition: &&ScreenDef| definition.screen.target == "none" || parts.has(&definition.screen.target);
    let screens = cab.screens.iter().filter(is_there);
    screens
        .map(|definition| CabScreen::new(&definition.screen, of_cab, settings))
        .collect()
}

/// What the scripts are told besides the state of the vehicles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenFacts {
    /// What the driver knows of the line, from `rsz-ai`. The length of the train is filled in.
    pub driver: Driver,
    /// The timetable.
    pub journey: Journey,
    /// The world outside.
    pub world: World,
    /// How many doors the vehicles have, as their `.mmd` say (`animations.doors`).
    pub door_counts: BTreeMap<VehicleId, i32>,
}

impl Cab {
    /// The screens.
    pub fn screens(&self) -> &[CabScreen] {
        &self.screens
    }

    /// The same, to touch them and to take what is due.
    pub fn screens_mut(&mut self) -> &mut [CabScreen] {
        &mut self.screens
    }

    pub(crate) fn update_screens(&mut self, dt: f64) {
        for screen in &mut self.screens {
            screen.waited += dt;
            if screen.interval.is_some_and(|interval| screen.waited > interval) {
                screen.is_due = true;
            }
        }
    }

    /// All that the scripts of the screens are told (`GetTrainState`); its `values()` have the names of the original.
    pub fn screen_state(&self, fleet: &Fleet, facts: &ScreenFacts) -> CabState {
        let units = self.units;
        let find = |id: VehicleId| fleet.vehicle(id);
        let (Some(occupied), Some(controlled), Some(collecting)) = (
            find(units.occupied),
            find(units.controlled),
            find(units.pantographs),
        ) else {
            return CabState::default();
        };
        let (state, drive) = (&occupied.state, &controlled.state);
        let mut driver = facts.driver;
        driver.train_length = self.consist.length;
        CabState {
            name: occupied.name().to_owned(),
            cab: state.cab.occupied,
            active_cab: state.cab.active,
            is_master: state.cab.master,
            power: self.screen_power(occupied, controlled, collecting),
            controllers: self.screen_controllers(occupied, controlled),
            speed_control: state::SpeedControl {
                speed: state.controllers.speed_control.speed,
                power: state.controllers.speed_control.desired_power,
                is_active: state.controllers.speed_control.active,
                is_standby: state.controllers.speed_control.standby,
            },
            brakes: state::Brakes {
                hand: state.air.brakes.levers.hand_brake,
                independent_pressure: drive.air.brakes.independent_handle.control_pressure(),
                electrodynamic_pressure: state.air.brakes.distributor.electrodynamic_pressure(),
                emergency: state.air.brakes.alarm_chain,
                delay: state.air.brakes.delay_setting.bits().into(),
                mode: state.air.brakes.operating_mode.bits().into(),
                is_pipe_locked: state.air.brakes.pipe_lock.locked,
            },
            devices: self.screen_devices(fleet, occupied),
            motion: state::Motion {
                speed: state.body.speed.abs(),
                traction_force: state.traction.force.abs(),
                is_slipping: state.body.wheels.slipping,
                is_sanding: state.body.sand.dosing,
                distance: state.body.distance,
                odometer: state.cab.odometer.km,
            },
            genset: screen_genset(controlled),
            supply: screen_supply(controlled),
            cars: self.screen_cars(fleet, &facts.door_counts),
            driver,
            journey: facts.journey.clone(),
            world: facts.world.clone(),
            etcs: etcs_screen_values(&state.security.protection.atp),
        }
    }

    fn screen_power(&self, occupied: &Vehicle, controlled: &Vehicle, collecting: &Vehicle) -> state::Power {
        let (state, drive) = (&occupied.state, &controlled.state);
        let breaker = &drive.traction.main.line_breaker;
        let pantographs = &collecting.state.electrics;
        state::Power {
            has_24v: state.electrics.low_voltage.power_24v,
            has_110v: state.electrics.low_voltage.power_110v,
            line_breaker: state::LineBreaker {
                is_closed: breaker.closed,
                is_initialised: is_main_circuit_initialised(breaker),
                time_left: breaker.init_countdown,
                time: controlled.definition().fiz.control.starts.line_breaker_init_time,
            },
            high_voltage: self.meters.high_voltage.into(),
            converter_overload: drive.electrics.converter.overloaded,
            compressor: drive.air.supply.compressor.running,
            pantograph_compressor: pantographs.pantograph_air.compressor_running,
            pantograph_pressure: pantographs.pantograph_air.pressure.abs(),
            traction_voltage: pantographs.pantograph_circuit.supply_voltage.abs(),
            motor_voltage: drive.traction.engine_voltage.abs(),
            motor_current: drive.traction.motor_current.abs(),
            fuse: drive.traction.fuse_blown,
            ep_fuse: state.air.brakes.ep_fuse,
            energy_drawn: state.electrics.energy.drawn,
            energy_returned: state.electrics.energy.returned,
        }
    }

    fn screen_controllers(&self, occupied: &Vehicle, controlled: &Vehicle) -> state::Controllers {
        let (state, drive) = (&occupied.state, &controlled.state);
        let force = drive
            .traction
            .induction
            .as_ref()
            .map_or(0.0, |motor| motor.state.full_force);
        state::Controllers {
            direction: state.controllers.direction,
            main: drive.controllers.main,
            main_positions: controlled.definition().fiz.control.main_positions,
            main_actual: drive.controllers.main_actual,
            second: drive.controllers.second,
            second_actual: drive.controllers.second_actual,
            dynamic_brake: drive.air.brakes.electrodynamic.controller,
            train_brake: drive.air.brakes.levers.handle_smooth,
            independent_brake: drive.air.brakes.levers.independent,
            new_speed: state.controllers.speed_control.new_speed,
            demand: state.controllers.integrated.effective,
            full_force: force,
        }
    }

    fn screen_devices(&self, fleet: &Fleet, occupied: &Vehicle) -> state::Devices {
        let state = &occupied.state;
        let lights = &state.electrics.lights;
        let security = &state.security.protection.security;
        let mut universal = [false; UNIVERSALS];
        for (number, pressed) in (0_u8..).zip(universal.iter_mut()) {
            let gauge = self.panel.gauge(Control::Universal(number));
            *pressed = gauge.is_some_and(|gauge| gauge.value() > 0.5);
        }
        state::Devices {
            lights: End::BOTH.map(|end| lights.lit[end].0.into()),
            train_lights: self.train_lights(fleet),
            is_dimmer_off: dimmer_position(occupied.definition(), state).off,
            compartment_lights: lights.compartments.active || lights.compartments.disabled,
            vigilance: security.is_vigilance_blinking(),
            cab_signal: security.is_cab_signal_lit(),
            distance_counter: self.distance_counter.into(),
            instrument_light: self.instrument_light,
            universal,
            radio: state.cab.radio,
            radio_fuse: state.cab.radio_fuse,
            radio_channel: self.radio_channel,
            radio_volume: self.radio_volume.into(),
            door_lock: state.doors.lock_enabled,
            door_step: state.doors.step_enabled,
            door_permits: [Side::Left, Side::Right].map(|side| state.doors.sides[side].open_permit),
        }
    }

    /// The lamps lit at the two ends of the train, that ahead of the cab first.
    fn train_lights(&self, fleet: &Fleet) -> [i32; 2] {
        let ahead = cab_end(self.place.number());
        let train = units::train(fleet, self.vehicle, ahead, Couplings::COUPLER);
        let lit = |member: Option<&units::Member>, end: End| {
            let member = member?;
            let lights = &fleet.vehicle(member.vehicle)?.state.electrics.lights;
            Some(
                lights.lit[if member.same_way { end } else { end.other() }]
                    .0
                    .into(),
            )
        };
        [
            lit(train.first(), ahead).unwrap_or(0),
            lit(train.last(), ahead.other()).unwrap_or(0),
        ]
    }

    fn screen_cars(&self, fleet: &Fleet, door_counts: &BTreeMap<VehicleId, i32>) -> Vec<Car> {
        let first = fleet
            .vehicle(self.vehicle)
            .map_or(End::Front, |vehicle| cab_end(vehicle.state.cab.occupied));
        let train = units::train(fleet, self.vehicle, first, Couplings::CONTROL);
        let known = train.iter().filter_map(|member| {
            let vehicle = fleet.vehicle(member.vehicle)?;
            let on = if member.same_way { first.other() } else { first };
            Some(Car {
                door_count: door_counts.get(&member.vehicle).copied().unwrap_or(0),
                ..screen_car(vehicle, on)
            })
        });
        known.collect()
    }
}

/// `on` is the end of the vehicle towards the next one.
fn screen_car(vehicle: &Vehicle, on: End) -> Car {
    let (definition, state) = (vehicle.definition(), &vehicle.state);
    let (air, doors) = (&state.air, &state.doors);
    let [left, right] = [Side::Left, Side::Right].map(|side| &doors.sides[side]);
    let compressor = &definition.fiz.air.compressor;
    let has_pantographs = definition.fiz.power.engine.kind == SourceKind::CurrentCollector;
    let is_diesel = matches!(
        definition.engine(),
        EngineKind::DieselEngine | EngineKind::DieselElectric
    );
    let row = usize::try_from(state.controllers.main).ok();
    let row = row.and_then(|main| definition.fiz.series.resistors.get(main));
    let traction = &state.traction;
    Car {
        name: vehicle.name().to_owned(),
        type_name: definition.type_name.clone(),
        is_joined_to_next: state.couplers[on].couplings.any(Couplings::PERMANENT),
        brake_cylinder: air.brakes.cylinder_pressure,
        brake_pipe: air.brake_pipe.pressure,
        main_pipe: air.main_pipe.pressure,
        control_reservoir: air.brakes.control_reservoir_pressure,
        auxiliary_reservoir: air.brakes.distributor.base().auxiliary_pressure(),
        spring_brake: air.brakes.spring.pressure,
        is_spring_brake_on: air.brakes.spring.active,
        is_spring_brake_shut: !air.brakes.spring.connected,
        mass: (state.body.mass.total - definition.fiz.body.rotating_mass) * 0.001,
        doors: [left.position > 0.0, right.position > 0.0],
        steps: [left.step_position > 0.0, right.step_position > 0.0],
        door_count: 0,
        is_slipping: state.body.wheels.slipping,
        pantographs: has_pantographs.then(|| End::BOTH.map(|end| state.electrics.pantographs[end].active)),
        compressor: Compressor {
            is_allowed: air.supply.compressor.allowed || units::has_automatic_compressor(definition),
            is_running: air.supply.compressor.running,
        },
        has_compressor: compressor.speed > 0.000_01,
        drive: Drive {
            line_breaker: traction.main.line_breaker.closed,
            battery_voltage: state.electrics.low_voltage.battery_voltage,
            fuse: traction.fuse_blown,
            battery: state.electrics.low_voltage.battery_on,
            converter: state.electrics.converter.running,
            heating: state.electrics.heating.on,
            current: traction.total_current,
            voltage: traction.engine_voltage,
        },
        induction: traction
            .induction
            .as_ref()
            .filter(|_| definition.fiz.induction.traction.max_power > 1.0)
            .map(|motor| InductionState {
                force: motor.state.max_force,
                full_force: motor.state.full_force,
                field_current: motor.state.field_current,
                motor_voltage: motor.state.voltage,
                inverters: motor
                    .inverters
                    .iter()
                    .map(|inverter| Inverter {
                        is_active: inverter.active,
                        has_failed: inverter.error,
                        is_allowed: inverter.switched_on,
                    })
                    .collect(),
            }),
        diesel: is_diesel.then(|| DieselState {
            engine_revolutions: traction.revolutions * 60.0,
            axle_revolutions: state.body.wheels.revolutions,
            wanted_fill: row.map_or(0.0, |row| row.resistance),
            fill: state.diesel.engine.fill,
            wanted_clutch: row.map_or(0.0, |row| row.motors.into()),
            clutch: state.diesel.engine.clutch_pressure,
            water_temperature: state.diesel.heat.water_temperature.into(),
            oil_pressure: state.diesel.oil_pump.pressure.into(),
            engine_temperature: state.diesel.heat.engine_temperature.into(),
            retarder_fill: state.diesel.retarder.fill,
        }),
    }
}

fn screen_genset(controlled: &Vehicle) -> state::Genset {
    let definition = controlled.definition().fiz.power.genset.as_ref();
    let genset = &controlled.state.electrics.genset;
    state::Genset {
        is_fitted: definition.is_some(),
        is_running: genset.active,
        is_starting: genset.cranking,
        revolutions: genset.sound_rpm(),
        voltage: genset.voltage,
        power: genset.output,
        fuel: genset.fuel_level,
        fuel_capacity: definition.map_or(0.0, |definition| definition.fuel_capacity),
        fault: genset.fault as i32,
        is_selected: genset_selected(&controlled.state),
    }
}

fn screen_supply(controlled: &Vehicle) -> state::Supply {
    let traction = &controlled.state.traction;
    let system = controlled.definition().supply_system(traction.supply_system);
    state::Supply {
        current_limit: traction.line_current_limit,
        nominal_voltage: system.map_or(0.0, |system| system.nominal_voltage),
    }
}

#[cfg(test)]
mod tests;
