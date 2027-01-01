// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/components/dieselengine.h
//! The section `Engine:`, what the diesel engines have in common, and the tables of the diesel engine which drives the
//! wheels: `DList:`, `DMList:`, `V2NList:` and `HTCList:`.

use std::f64::consts::PI;

use rsz_text::leading_i64;

use super::body::TrainKind;
use super::line::Line;
use super::tables::Row;
use super::types::{Curve, EngineKind};
use super::{FizDef, dieselelectric, electric};
use crate::macros::data;

data! {
    /// What every engine has.
    pub struct Engine {
        /// Its kind.
        pub kind: EngineKind,
        /// The breakers of the coupled vehicles close together.
        pub joint_start: bool = true,
        /// The gear between the motor and the wheels.
        pub transmission: Transmission,
        /// The highest revolutions of the motor [1/s].
        pub max_revolutions: f64,
        /// The most force of the drive [N].
        pub max_force: f64,
        /// The blowers of the motors.
        pub motor_blowers: MotorBlowers,
        /// What opens the main circuit while braking.
        pub pressure_switch: PressureSwitch,
        /// The shunt mode can be chosen.
        pub shunt_mode: bool,
        /// The factor of the gear of the shunt mode of a diesel engine; 0 for the others.
        pub shunt_mode_ratio: f64,
        /// The speed of the clutch as a gear goes in.
        pub engage_up_speed: f64 = 0.5,
        /// The speed of the clutch as a gear goes out.
        pub engage_down_speed: f64 = 0.9,
    }

    /// The gear between the motor and the wheels.
    pub struct Transmission {
        /// The teeth on the side of the motor.
        pub motor_teeth: i32,
        /// The teeth on the side of the wheels.
        pub wheel_teeth: i32,
        /// The ratio.
        pub ratio: f64 = 1.0,
        /// The efficiency.
        pub efficiency: f64 = 1.0,
    }

    /// The blowers of the motors.
    pub struct MotorBlowers {
        /// Their revolutions: a share of those of the engine, or how many if it is under 0.
        pub speed: f32,
        /// How long they run after the motors [s].
        pub sustain_time: f32,
        /// They start over this speed [km/h]; -1, always.
        pub min_start_velocity: f32 = -1.0,
    }

    /// The switch which opens the main circuit while braking.
    pub struct PressureSwitch {
        /// The vehicle has it.
        pub present: bool = true,
        /// It watches the brake cylinders too.
        pub watches_cylinders: bool = true,
        /// It opens under this pressure of the brake pipe [bar].
        pub pipe_off: f64 = 3.6,
        /// It lets go over this pressure [bar].
        pub pipe_on: f64 = 3.6,
        /// It takes only the excitation away.
        pub excitation_only: bool,
    }

    /// A diesel engine.
    pub struct Diesel {
        /// The most moment [N m].
        pub max_moment: f64 = 1.0,
        /// The revolutions of the most moment [1/s].
        pub max_moment_revolutions: f64 = 1.0,
        /// The moment at the highest revolutions [N m].
        pub max_revolutions_moment: f64 = 2.0,
        /// The highest revolutions [1/s].
        pub max_revolutions: f64 = 2.0,
        /// The fill at the most moment.
        pub nominal_fill: f64,
        /// The moment [N m] by the revolutions [1/s], in place of the figures above.
        pub moment_curve: Curve,
        /// The highest revolutions [1/s] by the speed of the vehicle [km/h].
        pub speed_revolutions: Curve,
        /// The moment the engine at a stand turns against [N m].
        pub standing_moment: f64,
        /// The revolutions the limiter works at [1/s].
        pub cutoff_revolutions: f64,
        /// The least revolutions [1/s].
        pub min_revolutions: f64,
        /// The least revolutions driving with the hydraulic transmission [1/s].
        pub hydraulic_min_revolutions: f64,
        /// How much those grow with the demand [1/s].
        pub hydraulic_min_revolutions_factor: f64,
        /// The revolutions with the retarder working [1/s].
        pub retarder_revolutions: f64,
        /// How fast the governor raises the revolutions [1/s2].
        pub governor_acceleration: f64 = 999.0,
        /// The least speed without a slipping clutch [km/h].
        pub full_engage_velocity: f64,
        /// The speed the torque converter lets go at [km/h].
        pub converter_release_velocity: f64 = 3.0,
        /// The moment of inertia of the shaft [kg m2].
        pub shaft_inertia: f64 = 1.0,
        /// How fast the revolutions fall [1/s2].
        pub revolutions_decrease_rate: f64 = 2.0,
        /// The fuel burnt at the nominal power [g/kWh].
        pub nominal_fuel_rate: f64 = 250.0,
        /// The fuel burnt [l] in a revolution at the full fill, which follows from it.
        pub fuel_consumption: f64,
        /// The fuel burnt for the work of a diesel-electric [g/kWh].
        pub specific_fuel_consumption: f64 = 210.0,
        /// The fuel burnt idling [kg/h].
        pub idle_fuel_consumption: f64 = 12.0,
        /// The diameter of the clutch [m].
        pub clutch_diameter: f64 = 0.5,
        /// The most force on the clutch [N].
        pub clutch_max_force: f64 = 6000.0,
        /// The friction of the clutch.
        pub clutch_friction: f64 = 0.5,
        /// The time the starter turns the engine before it fires and smokes [s].
        pub smoke_delay: f64,
        /// The least working pressure of the oil [MPa].
        pub min_oil_pressure: f32,
        /// The pressure of the oil at the highest revolutions [MPa].
        pub max_oil_pressure: f32 = 0.65,
        /// The torque converter, if there is one.
        pub torque_converter: Option<TorqueConverter>,
        /// The table of the torque converter: the gain by the ratio of the speeds.
        pub converter_curve: Curve,
        /// The heating up and the cooling.
        pub heat: Heat,
        /// The water heater keeps the water over this temperature [deg C]; -1, there is none.
        pub heater_min_temperature: f32 = -1.0,
        /// The water heater goes off at this temperature [deg C].
        pub heater_max_temperature: f32 = -1.0,
    }

    /// A hydraulic torque converter.
    pub struct TorqueConverter {
        /// The most gain of the torque.
        pub max_torque_ratio: f64 = 2.0,
        /// The ratio of the speeds at which it works as a coupling.
        pub coupling_point: f64 = 0.85,
        /// The torque the lockup clutch takes [N m].
        pub lockup_torque: f64 = 3000.0,
        /// How fast the lockup clutch goes in [1/s].
        pub lockup_rate: f64 = 1.0,
        /// How fast the lockup clutch goes out [1/s].
        pub unlock_rate: f64 = 1.0,
        /// How fast it fills [1/s].
        pub fill_rate_increase: f64 = 1.0,
        /// How fast it empties [1/s].
        pub fill_rate_decrease: f64 = 1.0,
        /// The torque by the square of the input speed.
        pub torque_in_in: f64 = 4.5,
        /// The torque by the difference of the speeds.
        pub torque_in_out: f64,
        /// The torque by the square of the output speed.
        pub torque_out_out: f64,
        /// The ratio of the speeds the lockup clutch goes in at.
        pub lockup_speed: f64 = 1.0,
        /// The ratio of the speeds the lockup clutch goes out at.
        pub unlock_speed: f64 = 1.0,
        /// The hydraulic retarder, if there is one.
        pub retarder: Option<Retarder>,
    }

    /// A hydraulic brake.
    pub struct Retarder {
        /// Where it is: 0 behind the gears, 1 between the converter and the gears, 2 before the converter.
        pub placement: i32,
        /// The torque by the square of the input speed.
        pub torque_in_in: f64 = 1.0,
        /// The most torque [N m].
        pub max_torque: f64 = 1.0,
        /// The most power [kW].
        pub max_power: f64 = 1.0,
        /// How fast it fills [1/s].
        pub fill_rate_increase: f64 = 1.0,
        /// How fast it empties [1/s].
        pub fill_rate_decrease: f64 = 1.0,
        /// The least speed it works at [km/h].
        pub min_velocity: f64 = 1.0,
        /// The least speed of braking the clutch stays in at [km/h].
        pub engage_velocity: f64 = 1.0,
        /// It has a clutch.
        pub has_clutch: bool,
        /// How fast it gains speed with the clutch in.
        pub clutch_speed: f64 = 10.0,
        /// It works with the brake of the vehicle.
        pub with_individual: bool,
    }

    /// The heating up and the cooling of a diesel engine.
    pub struct Heat {
        /// There is a second water circuit.
        pub auxiliary_circuit: bool,
        /// The revolutions of the fan: a share of those of the engine, or how many if it is under 0.
        pub fan_speed: f64 = 0.075,
        /// The angles of the blades of the fan; 4 is that of the SM31, 0 a fan of one speed.
        pub fan_stages: i32,
        /// `HeatKW` of the model of the heat.
        pub kw: f64 = 0.35,
        /// `HeatKV` of the model of the heat.
        pub kv: f64 = 0.6,
        /// `HeatKFE` of the model of the heat.
        pub kfe: f64 = 1.0,
        /// `HeatKFS` of the model of the heat.
        pub kfs: f64 = 80.0,
        /// `HeatKFO` of the model of the heat.
        pub kfo: f64 = 25.0,
        /// `HeatKFO2` of the model of the heat.
        pub kfo2: f64 = 25.0,
        /// The factor of the heat an engine of another power gives.
        pub power_factor: f32 = 1.0,
        /// The main water circuit.
        pub water: HeatCircuit,
        /// The second water circuit.
        pub auxiliary_water: HeatCircuit,
        /// The oil.
        pub oil: HeatCircuit,
        /// The temperature the engine is too hot over [deg C]; -1, none.
        pub engine_max_temperature: f32 = -1.0,
    }

    /// The temperatures of a circuit of a diesel engine [deg C]; -1 stands for none.
    pub struct HeatCircuit {
        /// The lowest one it may work at.
        pub min: f32 = -1.0,
        /// The highest one it may work at.
        pub max: f32 = -1.0,
        /// The cooling comes on.
        pub cooling: f32 = -1.0,
        /// The cooling goes off; without it, 8 degrees under `cooling`.
        pub cooling_off: f32 = -1.0,
        /// The fluid starts to flow.
        pub flow: f32 = -1.0,
        /// The radiator has shutters.
        pub shutters: bool,
    }
}

/// `Engine:`
pub(super) fn engine(def: &mut FizDef, line: &Line) {
    def.engine.kind = line.word("EngineType").unwrap_or_default();
    line.set(&mut def.engine.joint_start, "JointEngineStart");
    if let Some(teeth) = line.text("Trans") {
        transmission(&mut def.engine.transmission, teeth, line);
    } else {
        line.unused(&["TransEff"], "there is no Trans");
    }

    match def.engine.kind {
        EngineKind::ElectricSeriesMotor => {
            line.set(&mut def.power.nominal_voltage, "Volt");
            line.set(&mut def.series.winding_resistance, "WindingRes");
            if def.series.winding_resistance == 0.0 {
                def.series.winding_resistance = 0.01;
            }
            line.set(&mut def.engine.max_revolutions, "nmax");
            def.engine.max_revolutions /= 60.0;
        }
        EngineKind::WheelsDriven | EngineKind::Dumb => {
            line.set(&mut def.engine.max_force, "Ftmax");
        }
        EngineKind::DieselEngine => diesel(def, line),
        EngineKind::DieselElectric => dieselelectric::engine(def, line),
        EngineKind::ElectricInductionMotor => electric::induction(def, line),
        EngineKind::None | EngineKind::SteamEngine | EngineKind::Main => {}
    }
    if def.engine.kind.is_diesel() {
        diesel_shared(&mut def.diesel, line);
    }

    let blowers = &mut def.engine.motor_blowers;
    line.set(&mut blowers.speed, "MotorBlowersSpeed");
    line.set(&mut blowers.sustain_time, "MotorBlowersSustainTime");
    line.set(&mut blowers.min_start_velocity, "MotorBlowersStartVelocity");
    let switch = &mut def.engine.pressure_switch;
    switch.present = line.or("PressureSwitch", def.body.kind != TrainKind::Emu);
    line.set(&mut switch.watches_cylinders, "PressureSwitchBrakeCylinder");
    line.set(&mut switch.pipe_off, "PressureSwitchOff");
    switch.pipe_on = line.or("PressureSwitchOn", switch.pipe_off);
    line.set(&mut switch.excitation_only, "PressureSwitchExcitation");
}

/// The gear given as the teeth on both sides, `18:79`.
fn transmission(transmission: &mut Transmission, teeth: &str, line: &Line) {
    let count = |text: &str| {
        leading_i64(text)
            .and_then(|(count, _)| i32::try_from(count).ok())
            .unwrap_or_default()
    };
    let mut sides = teeth.split(':');
    let (motor, wheel) = (
        sides.next().map(count).unwrap_or_default(),
        sides.next().map(count),
    );
    if wheel.is_none() || sides.next().is_some() {
        line.at().error(format!(
            "Engine: Trans={teeth}: expected the teeth of the motor and of the wheels, as 18:79"
        ));
    }
    if let Some(wheel) = wheel {
        (transmission.motor_teeth, transmission.wheel_teeth) = (motor, wheel);
    }
    // a gear without the second number would stop the wheels
    transmission.ratio = match wheel {
        Some(wheel) if motor > 0 => f64::from(wheel) / f64::from(motor),
        _ => 1.0,
    };
    line.set(&mut transmission.efficiency, "TransEff");
}

/// `Engine:` of a diesel engine which drives the wheels.
fn diesel(def: &mut FizDef, line: &Line) {
    let diesel = &mut def.diesel;
    line.set(&mut diesel.min_revolutions, "nmin");
    diesel.min_revolutions /= 60.0;
    line.set(&mut diesel.hydraulic_min_revolutions, "nmin_hdrive");
    diesel.hydraulic_min_revolutions /= 60.0;
    if diesel.hydraulic_min_revolutions == 0.0 {
        diesel.hydraulic_min_revolutions = diesel.min_revolutions;
    }
    line.set(&mut diesel.hydraulic_min_revolutions_factor, "nmin_hdrive_factor");
    diesel.hydraulic_min_revolutions_factor /= 60.0;
    line.set(&mut diesel.retarder_revolutions, "nmin_retarder");
    diesel.retarder_revolutions /= 60.0;
    if diesel.retarder_revolutions == 0.0 {
        diesel.retarder_revolutions = diesel.min_revolutions;
    }
    line.set(&mut def.engine.max_revolutions, "nmax");
    def.engine.max_revolutions /= 60.0;
    diesel.cutoff_revolutions = line.or("nmax_cutoff", 0.0) / 60.0;
    // the default is divided too
    line.set(&mut diesel.governor_acceleration, "nreg_acc");
    diesel.governor_acceleration /= 60.0;
    diesel.shaft_inertia = line.or("AIM", 1.0);
    line.set(&mut diesel.revolutions_decrease_rate, "RPMDecRate");
    def.engine.engage_up_speed = line.or("EUS", 0.5);
    def.engine.engage_down_speed = line.or("EDS", 0.9);

    if let Some(ratio) = line.get::<f64>("ShuntMode") {
        def.engine.shunt_mode = true;
        // the greater the number, the slower the vehicle goes
        def.engine.shunt_mode_ratio = if ratio == 0.0 {
            line.at()
                .error("Engine: ShuntMode=0: expected a ratio other than 0; taken as 1");
            1.0
        } else if ratio < 1.0 {
            1.0 / ratio
        } else {
            ratio
        };
    }

    const CONVERTER_KEYS: &[&str] = &[
        "TC_TMMax",
        "TC_CP",
        "TC_LT",
        "TC_LR",
        "TC_ULR",
        "TC_FRI",
        "TC_FRD",
        "TC_TII",
        "TC_TIO",
        "TC_TOO",
        "TC_LS",
        "TC_ULS",
        "MaxVelANS",
        "IsRetarder",
    ];
    if line.or("IsTC", diesel.torque_converter.is_some()) {
        let mut converter = diesel.torque_converter.take().unwrap_or_default();
        torque_converter(&mut converter, line);
        diesel.torque_converter = Some(converter);
        line.set(&mut diesel.converter_release_velocity, "MaxVelANS");
    } else {
        diesel.torque_converter = None;
        line.unused(CONVERTER_KEYS, "there is no IsTC=Yes");
        line.unused(RETARDER_KEYS, "there is no IsTC=Yes");
    }
}

const RETARDER_KEYS: &[&str] = &[
    "R_Place",
    "R_TII",
    "R_MT",
    "R_MP",
    "R_FRI",
    "R_FRD",
    "R_MinVel",
    "R_EngageVel",
    "R_IsClutch",
    "R_ClutchSpeed",
    "R_WithIndividual",
];

fn torque_converter(converter: &mut TorqueConverter, line: &Line) {
    line.set(&mut converter.max_torque_ratio, "TC_TMMax");
    line.set(&mut converter.coupling_point, "TC_CP");
    line.set(&mut converter.lockup_torque, "TC_LT");
    line.set(&mut converter.lockup_rate, "TC_LR");
    line.set(&mut converter.unlock_rate, "TC_ULR");
    line.set(&mut converter.fill_rate_increase, "TC_FRI");
    line.set(&mut converter.fill_rate_decrease, "TC_FRD");
    line.set(&mut converter.torque_in_in, "TC_TII");
    line.set(&mut converter.torque_in_out, "TC_TIO");
    line.set(&mut converter.torque_out_out, "TC_TOO");
    line.set(&mut converter.lockup_speed, "TC_LS");
    line.set(&mut converter.unlock_speed, "TC_ULS");

    if !line.or("IsRetarder", converter.retarder.is_some()) {
        converter.retarder = None;
        line.unused(RETARDER_KEYS, "there is no IsRetarder=Yes");
        return;
    }
    let mut retarder = converter.retarder.take().unwrap_or_default();
    line.set(&mut retarder.placement, "R_Place");
    line.set(&mut retarder.torque_in_in, "R_TII");
    line.set(&mut retarder.max_torque, "R_MT");
    line.set(&mut retarder.max_power, "R_MP");
    line.set(&mut retarder.fill_rate_increase, "R_FRI");
    line.set(&mut retarder.fill_rate_decrease, "R_FRD");
    line.set(&mut retarder.min_velocity, "R_MinVel");
    line.set(&mut retarder.engage_velocity, "R_EngageVel");
    line.set(&mut retarder.has_clutch, "R_IsClutch");
    line.set(&mut retarder.clutch_speed, "R_ClutchSpeed");
    line.set(&mut retarder.with_individual, "R_WithIndividual");
    converter.retarder = Some(retarder);
}

/// `Engine:` of both kinds of diesels.
fn diesel_shared(diesel: &mut Diesel, line: &Line) {
    line.set(&mut diesel.min_oil_pressure, "OilMinPressure");
    line.set(&mut diesel.max_oil_pressure, "OilMaxPressure");
    diesel.smoke_delay = line.or("SmokeDelay", 0.0_f64).max(0.0);
    line.set(&mut diesel.specific_fuel_consumption, "FuelSFC");
    line.set(&mut diesel.idle_fuel_consumption, "FuelIdle");
    let heat = &mut diesel.heat;
    line.set(&mut heat.kw, "HeatKW");
    line.set(&mut heat.kv, "HeatKV");
    line.set(&mut heat.kfe, "HeatKFE");
    line.set(&mut heat.kfs, "HeatKFS");
    line.set(&mut heat.kfo, "HeatKFO");
    line.set(&mut heat.kfo2, "HeatKFO2");
    line.set(&mut heat.water.min, "WaterMinTemperature");
    line.set(&mut heat.water.max, "WaterMaxTemperature");
    line.set(&mut heat.water.flow, "WaterFlowTemperature");
    line.set(&mut heat.water.cooling, "WaterCoolingTemperature");
    line.set(&mut heat.water.cooling_off, "WaterCoolingOffTemperature");
    line.set(&mut heat.water.shutters, "WaterShutters");
    line.set(&mut heat.auxiliary_circuit, "WaterAuxCircuit");
    line.set(&mut heat.auxiliary_water.min, "WaterAuxMinTemperature");
    line.set(&mut heat.auxiliary_water.max, "WaterAuxMaxTemperature");
    line.set(&mut heat.auxiliary_water.cooling, "WaterAuxCoolingTemperature");
    line.set(
        &mut heat.auxiliary_water.cooling_off,
        "WaterAuxCoolingOffTemperature",
    );
    line.set(&mut heat.auxiliary_water.shutters, "WaterAuxShutters");
    line.set(&mut heat.oil.min, "OilMinTemperature");
    line.set(&mut heat.oil.max, "OilMaxTemperature");
    line.set(&mut heat.engine_max_temperature, "EngineMaxTemperature");
    line.set(&mut heat.fan_speed, "WaterCoolingFanSpeed");
    line.set(&mut heat.fan_stages, "CoolingFanStages");
    line.set(&mut diesel.heater_min_temperature, "HeaterMinTemperature");
    line.set(&mut diesel.heater_max_temperature, "HeaterMaxTemperature");
    let power = line.or("NominalCoolingPower", 1235.0_f32);
    heat.power_factor = if power == 0.0 {
        line.at()
            .error("Engine: NominalCoolingPower=0: expected a power over 0; taken as 1235");
        1.0
    } else {
        1235.0 / power
    };
}

/// The keys of `MotorParamTable:`, which only a diesel engine has.
pub(super) fn clutch(def: &mut FizDef, line: &Line) {
    if def.engine.kind == EngineKind::DieselEngine {
        line.set(&mut def.diesel.full_engage_velocity, "minVelfullengage");
        line.set(&mut def.diesel.clutch_diameter, "engageDia");
        line.set(&mut def.diesel.clutch_max_force, "engageMaxForce");
        line.set(&mut def.diesel.clutch_friction, "engagefriction");
    } else {
        let keys = [
            "minVelfullengage",
            "engageDia",
            "engageMaxForce",
            "engagefriction",
        ];
        line.unused(&keys, "the engine is no DieselEngine");
    }
}

/// `DList:`
pub(super) fn diesel_list(def: &mut FizDef, line: &Line) {
    let diesel = &mut def.diesel;
    line.set(&mut diesel.max_moment, "Mmax");
    line.set(&mut diesel.max_moment_revolutions, "nMmax");
    line.set(&mut diesel.max_revolutions_moment, "Mnmax");
    line.set(&mut diesel.max_revolutions, "nmax");
    line.set(&mut diesel.nominal_fill, "nominalfill");
    line.set(&mut diesel.standing_moment, "Mstand");
    line.set(&mut diesel.nominal_fuel_rate, "NomFuelConsRate");
    if diesel.max_moment_revolutions == diesel.max_revolutions {
        // the moment is computed with their difference below the line
        diesel.max_moment_revolutions = diesel.max_revolutions - 1.0 / 60.0;
    }
    // kW, and as much kWh in an hour
    let power =
        diesel.max_revolutions * (diesel.max_revolutions_moment - diesel.standing_moment) * PI * 2.0 * 0.001;
    let fuel_density = 850.0; // g/l
    diesel.fuel_consumption = if diesel.max_revolutions == 0.0 {
        line.at()
            .error("DList: nmax=0: expected revolutions over 0; the engine burns no fuel");
        0.0
    } else {
        diesel.nominal_fuel_rate * power / fuel_density / diesel.max_revolutions
    };
}

/// A row of `DMList:`
pub(super) fn moment_row(def: &mut FizDef, row: &mut Row) {
    if row.has(2, "revolutions per minute and moment") {
        let (revolutions, moment) = (row.number::<f64>(), row.number());
        def.diesel.moment_curve.add(revolutions / 60.0, moment, row);
    }
}

/// A row of `V2NList:`
pub(super) fn revolutions_row(def: &mut FizDef, row: &mut Row) {
    if row.has(2, "speed and most revolutions per minute") {
        let (speed, revolutions) = (row.number(), row.number::<f64>());
        def.diesel.speed_revolutions.add(speed, revolutions / 60.0, row);
    }
}

/// A row of `HTCList:`
pub(super) fn converter_row(def: &mut FizDef, row: &mut Row) {
    if row.has(2, "ratio of the speeds and gain of the torque") {
        let (ratio, gain) = (row.number(), row.number());
        def.diesel.converter_curve.add(ratio, gain, row);
    }
}
