// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/components/dieselgenerator.h, physics/components/dieselgovernor.h, physics/components/dieselcooling.h, physics/vehicle.h
//! A diesel engine with a generator: its keys of `Engine:`, `Cooling:`, `WWList:`, `WWListEmergency:`, `DEGenUI:`,
//! `DEGenUIEmergency:`, `DEGenUIShunt:`, `DEMotor:`, `DieselFullLoad:`, `DieselPartLoad:` and `DieselFillSteps:`.

use rsz_text::leading_f64;

use super::FizDef;
use super::circuit::{Circuit, SeriesMotor, traction_motor};
use super::line::Line;
use super::tables::Row;
use crate::macros::{data, words};

words! {
    /// What works the dynamic brake of a diesel-electric.
    pub enum DynamicBrakeControl {
        /// There is no such brake.
        None,
        /// The master controller.
        Controller "Controller",
        /// A lever of its own.
        Lever "Lever",
    }
}

data! {
    /// A diesel engine with a generator and electric motors.
    pub struct DieselElectric {
        /// `Flat`: the generator gives its power without the hyperbola of its own.
        pub flat: bool,
        /// The speed from which the power follows a hyperbola [m/s].
        pub hyperbola_speed: f64 = 1.0,
        /// The speed added to that of the vehicle in it [m/s].
        pub added_speed: f64 = 1.0,
        /// The factor of the power.
        pub power_factor: f64 = 1.0,
        /// The type of the relays of field shunting.
        pub relay_type: i32,
        /// What the positions of the controller give, from 0 on, 33 at the most.
        pub positions: Vec<GeneratorPosition>,
        /// The relays of field shunting by the current, of `relay_type` 3.
        pub current_relay: ShuntCurrentRelay,
        /// The relays of field shunting by the resistance the generator works on, of `relay_type` 4.
        pub resistance_relay: Option<ShuntResistanceRelay>,
        /// The generator by its curves.
        pub generator: DieselGenerator,
        /// The speed the excitation goes off above [km/h]; 0, no such relay.
        pub overspeed: f64,
        /// The excitation goes off while the security system brakes.
        pub security_excitation_off: bool,
        /// The engine is held idling while the security system brakes.
        pub security_engine_idle: bool,
        /// The driven axles left running on part of the motors; 0, it can't.
        pub emergency_axles: i32,
        /// What the positions of the controller give then; empty, the same as `positions`.
        pub emergency_positions: Vec<GeneratorPosition>,
        /// The governor of the engine by the balance of the moments.
        pub governor: Governor,
        /// The protections, the own needs and the starter of the engine.
        pub guard: EngineGuard,
        /// The cooling by the balance of the heat.
        pub cooling: Cooling,
        /// The dynamic brake.
        pub dynamic_brake: DieselDynamicBrake,
        /// The main circuit by its parts, if the file describes it so. It takes the place of the generator above.
        pub circuit: Option<Circuit>,
    }

    /// What a position of the controller gives.
    pub struct GeneratorPosition {
        /// The revolutions of the engine [1/min].
        pub rpm: f64,
        /// The most power [kW].
        pub power: f64,
        /// The most voltage [V].
        pub max_voltage: f64,
        /// The most current [A].
        pub max_current: f64,
        /// The figures of the shunt mode, if the row has them.
        pub shunt_mode: ShuntModeGenerator,
    }

    /// The generator at a position in the shunt mode; all 0 without it.
    pub struct ShuntModeGenerator {
        /// The least voltage [V].
        pub min_voltage: f64,
        /// The most voltage [V].
        pub max_voltage: f64,
        /// `sqrt(min_voltage^2 / 47.6)`.
        pub min_power: f64,
        /// The most power, not over `max_voltage^2 / 47.6`.
        pub max_power: f64,
    }

    /// The relays of field shunting which look at the current of the motors.
    pub struct ShuntCurrentRelay {
        /// The current of a motor the relay picks up at [A]; 0, there is none.
        pub block: f64,
        /// The current it drops out at [A].
        pub release: f64,
        /// How long going up a stage takes [s].
        pub delay: f64,
        /// How far under the speed of going up the speed of going down is [km/h].
        pub speed_hysteresis: f64,
    }

    /// The relays of field shunting which look at the voltage of the generator by its current, for two stages.
    pub struct ShuntResistanceRelay {
        /// They pick up over this resistance [ohm]; 0, the stage isn't there.
        pub pick_up: [f64; 2],
        /// They drop out under this resistance [ohm].
        pub drop_out: [f64; 2],
        /// How long a change of the stage takes [s].
        pub delay: f64 = 1.0,
        /// The current of the generator under which they hold what they have [A].
        pub least_current: f64 = 50.0,
    }

    /// A generator given by curves of the voltage by the current.
    pub struct DieselGenerator {
        /// The curves by the position of the controller: current [A] of all the motors and voltage [V], by the current.
        pub curves: Vec<Vec<(f64, f64)>>,
        /// The same for running on part of the motors.
        pub emergency_curves: Vec<Vec<(f64, f64)>>,
        /// The same with the field of the motors shunted, for a generator whose excitation the contactors of the shunting
        /// raise. A position without a curve here keeps that of `curves`.
        pub shunted_curves: Vec<Vec<(f64, f64)>>,
        /// The motors on it by their curve of magnetisation, in place of `MotorParamTable:` and of the two resistances
        /// below; not defined, those.
        pub motor: SeriesMotor,
        /// The shares of the current the field of that motor keeps at the stages of shunting, from the first one on. Past the
        /// last share a stage keeps that one.
        pub field_shares: Vec<f64>,
        /// The resistance of the circuit of a motor [ohm]; 0, `winding_resistance` by the motors.
        pub motor_circuit_resistance: f64,
        /// The resistance of the windings [ohm].
        pub winding_resistance: f64,
        /// The time of the exciter [s]; 0, the excitation follows at once.
        pub excitation_time: f64,
        /// The time of the field of the generator [s].
        pub field_time: f64,
        /// The time the load regulator takes over its whole range [s]; 0, there is none.
        pub load_regulator_time: f64,
    }

    /// A point of the engine at full fuel.
    pub struct FullLoadPoint {
        /// The revolutions [1/min].
        pub rpm: f64,
        /// The moment the fuel pump allows with the boost settled [N m].
        pub fuel_moment: f64,
        /// The moment the air burns without the boost [N m].
        pub air_moment: f64,
        /// The friction of the engine [N m].
        pub friction: f64,
    }

    /// The engine at a part of the fuel, at some revolutions.
    pub struct PartLoadPoint {
        /// The revolutions [1/min].
        pub rpm: f64,
        /// The moment at each of [`Governor::part_fills`] [N m].
        pub moments: Vec<f64>,
        /// The fuel at each of them and at the full one [g/kWh]; empty if it isn't given.
        pub consumption: Vec<f64>,
    }

    /// The setting of the governor at a position of the controller.
    pub struct FillStep {
        /// The revolutions its spring holds with no load [1/min].
        pub no_load_rpm: f64,
        /// The fill its stop lets the rack up to.
        pub rack_stop: f64 = 1.0,
    }

    /// The governor of the engine, and the engine by the balance of its moments.
    pub struct Governor {
        /// Whether the revolutions follow from the balance; without it they follow a ramp.
        pub enabled: bool,
        /// The moment of inertia of the engine with the generator [kg m2].
        pub inertia: f64 = 210.0,
        /// The gain.
        pub gain: f64 = 3.0,
        /// The time of the integral part [s].
        pub integral_time: f64 = 1.2,
        /// The time of the servo of the rack [s].
        pub rack_time: f64 = 0.12,
        /// The efficiency of the generator.
        pub generator_efficiency: f64 = 0.94,
        /// The power of the devices the engine drives [kW]; -1, not given.
        pub auxiliary_power: f64 = -1.0,
        /// The engine at full fuel, by the revolutions.
        pub full_load: Vec<FullLoadPoint>,
        /// The time of the boost [s]; 0, at once.
        pub turbo_time: f64,
        /// The boost of the turbocharger.
        pub boost_ratio: f64 = 1.0,
        /// The revolutions the starter turns the engine at [1/min]; 0, the engine starts with a jump.
        pub cranking_rpm: f64,
        /// How fast the starter gets there [s].
        pub cranking_time: f64 = 1.5,
        /// The droop of the revolutions set; 0, a governor which holds them.
        pub droop: f64,
        /// The dead band of the governor.
        pub dead_band: f64,
        /// The settings by the position of the controller, from 0 on.
        pub fill_steps: Vec<FillStep>,
        /// The fills of `part_load`, rising and under 1, four at the most.
        pub part_fills: Vec<f64>,
        /// The engine at a part of the fuel, by the revolutions.
        pub part_load: Vec<PartLoadPoint>,
        /// The power of the devices which grows with the cube of the revolutions [kW].
        pub auxiliary_cubic_power: f64,
        /// The power of the devices which grows with the square of the revolutions [kW].
        pub auxiliary_quadratic_power: f64,
        /// The power of the compressor on the shaft [kW].
        pub compressor_power: f64,
        /// The share of it the compressor takes running light.
        pub compressor_idle_share: f64 = 0.12,
    }

    /// The protections, the own needs and the starter of an engine.
    pub struct EngineGuard {
        /// The pressure of the oil under which there is no excitation [MPa]; 0, none.
        pub oil_excitation_pressure: f64,
        /// The temperature of the water over which the engine idles unloaded [deg C]; 0, none.
        pub water_load_off: f64,
        /// The temperature of the oil over which the engine idles unloaded [deg C]; 0, none.
        pub oil_load_off: f64,
        /// How far under them the relays drop out again [K].
        pub load_off_hysteresis: f64 = 5.0,
        /// The revolutions over which the engine stops [1/min]; 0, none.
        pub overspeed_rpm: f64,
        /// The power of the devices which grows with the cube of the revolutions [kW].
        pub auxiliary_cubic: f64,
        /// The power of the devices which grows with the revolutions [kW].
        pub auxiliary_linear: f64,
        /// The power of the compressor [kW].
        pub compressor_power: f64,
        /// The share of it the compressor takes running light.
        pub compressor_light_share: f64 = 0.15,
        /// The flux of the starter: the part of a straight line which grows with the current.
        pub starter_flux_a: f64,
        /// The flux of the starter: the current of its half.
        pub starter_flux_b: f64 = 700.0,
        /// The resistance of the circuit of the starter with the battery [ohm].
        pub starter_resistance: f64 = 0.034,
        /// The electromotive force of the battery [V].
        pub starter_battery_emf: f64 = 64.0,
        /// The moment the cold engine turns against [N m].
        pub cranking_moment: f64,
        /// How that moment falls with the temperature of the oil.
        pub cranking_oil_factor: f64 = 0.008,
        /// The longest the starter turns the engine [s].
        pub starter_time_limit: f64 = 20.0,
    }

    /// The cooling by the balance of the heat.
    pub struct Cooling {
        /// Whether the temperatures follow from it.
        pub enabled: bool,
        /// The share of the heat of the fuel which goes to the water.
        pub water_share: f64 = 0.25,
        /// The share which goes to the oil.
        pub oil_share: f64 = 0.14,
        /// The lower heating value of the fuel [J/kg].
        pub fuel_heat: f64 = 42.7e6,
        /// The heat capacity of the engine with its water [J/K].
        pub engine_capacity: f64 = 4.49e6,
        /// The heat capacity of the oil [J/K].
        pub oil_capacity: f64 = 2.20e6,
        /// The heat capacity of the water which cools the oil [J/K].
        pub oil_water_capacity: f64 = 1.59e6,
        /// The radiator of the engine [W/K].
        pub engine_radiator: f64 = 30.0e3,
        /// The radiator of the oil [W/K].
        pub oil_radiator: f64 = 40.0e3,
        /// The exchanger between the oil and its water [W/K].
        pub exchanger: f64 = 60.0e3,
        /// The water of a circuit at the rated revolutions [kg/s].
        pub water_flow: f64 = 20.8,
        /// The oil at the rated revolutions [kg/s].
        pub oil_flow: f64 = 13.6,
        /// The air of the fan [m3/s].
        pub fan_flow: f64 = 40.0,
        /// The air through the radiators with the fan standing [m3/s].
        pub natural_flow: f64 = 1.5,
        /// More of it with the speed of the vehicle [m3/s per m/s].
        pub ram_flow: f64 = 0.3,
        /// The revolutions of the fan at the rated ones of the engine [1/min].
        pub fan_rpm: f64 = 1395.0,
        /// The power of the fan there [kW].
        pub fan_power: f64 = 64.4,
        /// The time the coupling of the fan fills in [s].
        pub fan_time: f64 = 4.0,
        /// The rated revolutions of the engine [1/min].
        pub rated_rpm: f64 = 750.0,
        /// The water opens its shutters at this temperature [deg C].
        pub water_shutter_temperature: f64 = 75.0,
        /// The water runs the fan full at this temperature [deg C].
        pub water_fan_full_temperature: f64 = 85.0,
        /// The oil opens its shutters at this temperature [deg C].
        pub oil_shutter_temperature: f64 = 65.0,
        /// The oil runs the fan full at this temperature [deg C].
        pub oil_fan_full_temperature: f64 = 70.0,
        /// The shutters close that much under it [K].
        pub shutter_hysteresis: f64 = 5.0,
        /// The loss of the engine to the air of its room [W/K].
        pub engine_loss: f64 = 150.0,
        /// The loss of the oil [W/K].
        pub oil_loss: f64 = 50.0,
        /// The power of the water heater [kW].
        pub heater_power: f64 = 30.0,
    }

    /// The dynamic brake of a diesel-electric.
    pub struct DieselDynamicBrake {
        /// What works it.
        pub control: DynamicBrakeControl,
        /// The most force at the rims of the wheels of the whole vehicle [N].
        pub max_force: f64,
        /// The power the resistors take [W]; 0, no limit.
        pub max_power: f64,
        /// Below this speed there is no force [km/h].
        pub fade_low: f64,
        /// Above this speed there is the whole force [km/h].
        pub fade_high: f64,
        /// How fast the force follows the demand [1/s].
        pub rate: f64 = 0.5,
        /// The train brake of the locomotive lets off while the dynamic one works.
        pub blending: bool,
    }
}

/// `Engine:` of a diesel-electric.
pub(super) fn engine(def: &mut FizDef, line: &Line) {
    let electric = &mut def.diesel_electric;
    line.set(&mut def.engine.max_force, "Ftmax");
    electric.flat = line.text("Flat") == Some("1");
    // the defaults are divided too
    line.set(&mut electric.hyperbola_speed, "Vhyp");
    electric.hyperbola_speed /= 3.6;
    line.set(&mut electric.added_speed, "Vadd");
    electric.added_speed /= 3.6;
    line.set(&mut electric.power_factor, "Cr");
    line.set(&mut electric.relay_type, "RelayType");

    let relay = &mut electric.current_relay;
    line.set(&mut relay.block, "ShuntCurrentBlock");
    line.set(&mut relay.release, "ShuntCurrentRelease");
    line.set(&mut relay.delay, "ShuntDelay");
    line.set(&mut relay.speed_hysteresis, "ShuntSpeedHysteresis");
    line.set(&mut def.control.shunt_button_first, "ShuntButtonFirst");
    line.set(&mut def.control.shunt_button_last, "ShuntButtonLast");

    let generator = &mut electric.generator;
    line.set(&mut generator.motor_circuit_resistance, "MotorCircuitRes");
    line.set(&mut generator.winding_resistance, "WindingRes");
    line.not_negative(&mut generator.excitation_time, "GenExcitationTime");
    line.not_negative(&mut generator.field_time, "GenFieldTime");
    line.not_negative(&mut generator.load_regulator_time, "LoadRegulatorTime");

    line.set(&mut electric.overspeed, "OverspeedExcitationOff");
    line.set(&mut electric.security_excitation_off, "SecurityExcitationOff");
    line.set(&mut electric.security_engine_idle, "SecurityEngineIdle");
    line.set(&mut electric.emergency_axles, "PoweredAxlesEmergency");
    governor(&mut electric.governor, line);

    if line.text("ShuntMode") == Some("1") {
        def.engine.shunt_mode = true;
        def.engine.shunt_mode_ratio = 0.0;
        def.series.max_current_high = 2;
        def.series.max_current_low = 1;
    }
    if line.text("ShuntResistanceOn").is_some() {
        let mut relay = electric.resistance_relay.take().unwrap_or_default();
        relay.pick_up = stages(&line.list("ShuntResistanceOn", '|'));
        relay.drop_out = stages(&line.list("ShuntResistanceOff", '|'));
        line.not_negative(&mut relay.delay, "ShuntResistanceDelay");
        electric.resistance_relay = Some(relay);
    } else {
        line.unused(
            &["ShuntResistanceOff", "ShuntResistanceDelay"],
            "there is no ShuntResistanceOn",
        );
    }
    guard(&mut electric.guard, line);
    electric.cooling.enabled = line
        .text("CoolingModel")
        .is_some_and(|model| model.eq_ignore_ascii_case("heatbalance"));
    line.set(&mut def.heating.engine_rpm, "HeatingRPM");
    def.diesel.shaft_inertia = line.or("AIM", 1.25);
    line.set(&mut def.diesel.revolutions_decrease_rate, "RPMDecRate");
    dynamic_brake(def, line);
}

/// The numbers of both stages; one which isn't there is 0.
fn stages(texts: &[&str]) -> [f64; 2] {
    let read = |index: usize| {
        texts
            .get(index)
            .and_then(|text| leading_f64(text))
            .map(|(value, _)| value)
            .unwrap_or_default()
    };
    [read(0), read(1)]
}

fn governor(governor: &mut Governor, line: &Line) {
    line.set(&mut governor.enabled, "DieselTorqueModel");
    line.positive(&mut governor.inertia, "EngineInertia");
    line.positive(&mut governor.gain, "GovernorGain");
    line.positive(&mut governor.integral_time, "GovernorTi");
    line.not_negative(&mut governor.rack_time, "RackTime");
    line.positive(&mut governor.generator_efficiency, "GeneratorEff");
    line.not_negative(&mut governor.auxiliary_power, "AuxiliaryPower");
    line.not_negative(&mut governor.turbo_time, "TurboTime");
    line.not_negative(&mut governor.boost_ratio, "BoostRatio");
    line.not_negative(&mut governor.cranking_rpm, "CrankingRpm");
    line.positive(&mut governor.cranking_time, "CrankingTime");
    line.not_negative(&mut governor.droop, "GovernorDroop");
    line.not_negative(&mut governor.dead_band, "GovernorDeadBand");
    line.not_negative(&mut governor.auxiliary_cubic_power, "AuxiliaryCubicPower");
    line.not_negative(&mut governor.auxiliary_quadratic_power, "AuxiliaryQuadraticPower");
    line.not_negative(&mut governor.compressor_power, "CompressorShaftPower");
    line.not_negative(&mut governor.compressor_idle_share, "CompressorIdleShare");
}

fn guard(guard: &mut EngineGuard, line: &Line) {
    line.not_negative(&mut guard.oil_excitation_pressure, "OilExcitationPressure");
    line.not_negative(&mut guard.water_load_off, "LoadSheddingWaterTemperature");
    line.not_negative(&mut guard.oil_load_off, "LoadSheddingOilTemperature");
    line.not_negative(&mut guard.load_off_hysteresis, "LoadSheddingHysteresis");
    line.not_negative(&mut guard.overspeed_rpm, "EngineOverspeedRpm");
    line.not_negative(&mut guard.auxiliary_cubic, "OwnNeedsCubicPower");
    line.not_negative(&mut guard.auxiliary_linear, "OwnNeedsLinearPower");
    line.not_negative(&mut guard.compressor_power, "OwnNeedsCompressorPower");
    line.not_negative(&mut guard.compressor_light_share, "OwnNeedsCompressorLightShare");
    line.not_negative(&mut guard.starter_flux_a, "StarterFluxA");
    line.positive(&mut guard.starter_flux_b, "StarterFluxB");
    line.positive(&mut guard.starter_resistance, "StarterRes");
    line.not_negative(&mut guard.starter_battery_emf, "StarterBatteryEmf");
    line.not_negative(&mut guard.cranking_moment, "CrankingMoment");
    line.not_negative(&mut guard.cranking_oil_factor, "CrankingOilFactor");
    line.positive(&mut guard.starter_time_limit, "StarterTimeLimit");
}

/// `DEMotor:`: the keys of `TractionMotor:`, and the shares of the current its field keeps at the stages of shunting.
pub(super) fn generator_motor(def: &mut FizDef, line: &Line) {
    let generator = &mut def.diesel_electric.generator;
    traction_motor(&mut generator.motor, line);
    generator.field_shares.clear();
    for key in ["FieldShare1", "FieldShare2", "FieldShare3", "FieldShare4"] {
        let share = line.or(key, 0.0);
        if share <= 0.0 || share > 1.0 {
            if line.text(key).is_some() {
                line.at().warning(format!(
                    "DEMotor: {key}={share} isn't a share of the current over 0 and up to 1; the field has no stage from it on"
                ));
            }
            break;
        }
        generator.field_shares.push(share);
    }
}

/// The dynamic brake: none without `EDBrake`.
fn dynamic_brake(def: &mut FizDef, line: &Line) {
    let brake = &mut def.diesel_electric.dynamic_brake;
    let Some(control) = line.word("EDBrake") else {
        let keys = [
            "EDBrakeFmax",
            "EDBrakePmax",
            "EDBrakeV0",
            "EDBrakeV1",
            "EDBrakeRate",
            "EDBrakeBlending",
        ];
        line.unused(&keys, "there is no EDBrake");
        return;
    };
    brake.control = control;
    brake.max_force = line.or("EDBrakeFmax", 0.0) * 1000.0;
    brake.max_power = line.or("EDBrakePmax", 0.0) * 1000.0;
    line.set(&mut brake.fade_low, "EDBrakeV0");
    line.set(&mut brake.fade_high, "EDBrakeV1");
    line.set(&mut brake.rate, "EDBrakeRate");
    line.set(&mut brake.blending, "EDBrakeBlending");
    if brake.control == DynamicBrakeControl::Lever {
        def.brakes.dynamic.split_from_pneumatic = true;
    }
}

/// `Cooling:`
pub(super) fn cooling(def: &mut FizDef, line: &Line) {
    let cooling = &mut def.diesel_electric.cooling;
    line.not_negative(&mut cooling.water_share, "WaterShare");
    line.not_negative(&mut cooling.oil_share, "OilShare");
    line.positive(&mut cooling.fuel_heat, "FuelHeat");
    line.positive(&mut cooling.engine_capacity, "EngineCapacity");
    line.positive(&mut cooling.oil_capacity, "OilCapacity");
    line.positive(&mut cooling.oil_water_capacity, "OilWaterCapacity");
    line.not_negative(&mut cooling.engine_radiator, "EngineRadiator");
    line.not_negative(&mut cooling.oil_radiator, "OilRadiator");
    line.not_negative(&mut cooling.exchanger, "Exchanger");
    line.positive(&mut cooling.water_flow, "WaterFlow");
    line.positive(&mut cooling.oil_flow, "OilFlow");
    line.not_negative(&mut cooling.fan_flow, "FanFlow");
    line.not_negative(&mut cooling.natural_flow, "NaturalFlow");
    line.not_negative(&mut cooling.ram_flow, "RamFlow");
    line.not_negative(&mut cooling.fan_rpm, "FanRpm");
    line.not_negative(&mut cooling.fan_power, "FanPower");
    line.positive(&mut cooling.fan_time, "FanTime");
    line.positive(&mut cooling.rated_rpm, "RatedRpm");
    line.not_negative(&mut cooling.water_shutter_temperature, "WaterShutterTemperature");
    line.not_negative(&mut cooling.water_fan_full_temperature, "WaterFanFullTemperature");
    line.not_negative(&mut cooling.oil_shutter_temperature, "OilShutterTemperature");
    line.not_negative(&mut cooling.oil_fan_full_temperature, "OilFanFullTemperature");
    line.not_negative(&mut cooling.shutter_hysteresis, "ShutterHysteresis");
    line.not_negative(&mut cooling.engine_loss, "EngineLoss");
    line.not_negative(&mut cooling.oil_loss, "OilLoss");
    line.not_negative(&mut cooling.heater_power, "HeaterPower");
}

/// How many positions the controller may have in the tables of a generator.
const POSITIONS: usize = 33;

/// A row of `WWList:` or of `WWListEmergency:`, which has no shunt mode.
pub(super) fn position_row(
    table: &mut Vec<GeneratorPosition>,
    with_shunt_mode: bool,
    row: &mut Row,
    line: &mut usize,
) {
    if !row.has(4, "revolutions, power, most voltage and most current") {
        return;
    }
    let mut position = GeneratorPosition {
        rpm: row.number(),
        power: row.number(),
        max_voltage: row.number(),
        max_current: row.number(),
        ..Default::default()
    };
    if with_shunt_mode && row.len() >= 7 {
        let (min_voltage, max_voltage, max_power) =
            (row.number::<f64>(), row.number::<f64>(), row.number::<f64>());
        position.shunt_mode = ShuntModeGenerator {
            min_voltage,
            max_voltage,
            min_power: (min_voltage.powf(2.0) / 47.6).sqrt(),
            max_power: max_power.min(max_voltage.powf(2.0) / 47.6),
        };
    }
    row.place(table, line, POSITIONS, |slot| *slot = position);
}

/// A row of `DEGenUI:`, of `DEGenUIEmergency:` or of `DEGenUIShunt:`
pub(super) fn curve_row(curves: &mut Vec<Vec<(f64, f64)>>, row: &mut Row) {
    if !row.has(3, "position, current and voltage") {
        return;
    }
    let position: i32 = row.number();
    let point: (f64, f64) = (row.number(), row.number());
    let Some(position) = usize::try_from(position)
        .ok()
        .filter(|position| *position < POSITIONS)
    else {
        row.at().warning(format!(
            "DEGenUI: position {position} is out of the range 0-{}; the row is left out",
            POSITIONS - 1
        ));
        return;
    };
    if curves.len() <= position {
        curves.resize(position + 1, Vec::new());
    }
    if let Some(curve) = curves.get_mut(position) {
        let place = curve.partition_point(|(current, _)| *current <= point.0);
        curve.insert(place, point);
    }
}

/// A row of `DieselFullLoad:`
pub(super) fn full_load_row(governor: &mut Governor, row: &mut Row) {
    if !row.has(
        3,
        "revolutions, moment of the fuel, moment of the air and, if known, the friction",
    ) {
        return;
    }
    let point = FullLoadPoint {
        rpm: row.number(),
        fuel_moment: row.number(),
        air_moment: row.number(),
        friction: row.number_if_any().unwrap_or_default(),
    };
    if point.rpm <= 0.0 || point.fuel_moment <= 0.0 || point.air_moment <= 0.0 {
        row.at().warning(
            "DieselFullLoad: the revolutions and the moments have to be over 0; the row is left out",
        );
        return;
    }
    let place = governor.full_load.partition_point(|known| known.rpm <= point.rpm);
    governor.full_load.insert(place, point);
}

/// `DieselPartLoad:`, which gives the fills on its own line. The table given again takes the place of the first one.
pub(super) fn part_load(governor: &mut Governor, line: &Line) {
    governor.part_load.clear();
    governor.part_fills.clear();
    let mut last = 0.0;
    for key in ["Fill1", "Fill2", "Fill3", "Fill4"] {
        let fill = line.or(key, 0.0);
        if fill <= last || fill >= 1.0 {
            break;
        }
        governor.part_fills.push(fill);
        last = fill;
    }
    let left_out = ["Fill2", "Fill3", "Fill4"];
    let used = governor.part_fills.len().saturating_sub(1).min(left_out.len());
    line.unused(&left_out[used..], "the fills have to rise and to be under 1");
    if governor.part_fills.is_empty() {
        line.at()
            .warning("DieselPartLoad: expected Fill1 over 0 and under 1; the table is left out");
    }
}

/// A row of `DieselPartLoad:`
pub(super) fn part_load_row(governor: &mut Governor, row: &mut Row) {
    let fills = governor.part_fills.len();
    let numbers = row.numbers();
    let rpm = numbers.first().copied().unwrap_or_default();
    let moments = numbers.get(1..1 + fills);
    let (Some(moments), true) = (moments, fills > 0 && rpm > 0.0) else {
        row.at().warning(format!(
            "DieselPartLoad: expected revolutions over 0 and {fills} moments; the row is left out"
        ));
        return;
    };
    let point = PartLoadPoint {
        rpm,
        moments: moments.to_vec(),
        consumption: numbers.get(1 + fills..2 + 2 * fills).unwrap_or_default().to_vec(),
    };
    let place = governor.part_load.partition_point(|known| known.rpm <= rpm);
    governor.part_load.insert(place, point);
}

/// `DieselFillSteps:`. The table given again takes the place of the first one.
pub(super) fn fill_steps(governor: &mut Governor) {
    governor.fill_steps.clear();
}

/// A row of `DieselFillSteps:`
pub(super) fn fill_step_row(governor: &mut Governor, row: &mut Row) {
    let numbers = row.numbers();
    match numbers.as_slice() {
        [rpm, stop, ..] if *rpm > 0.0 && *stop > 0.0 && *stop <= 1.0 => {
            governor.fill_steps.push(FillStep { no_load_rpm: *rpm, rack_stop: *stop });
        }
        _ => row
            .at()
            .warning("DieselFillSteps: expected revolutions over 0 and a stop over 0 and at most 1; the row is left out"),
    }
}
