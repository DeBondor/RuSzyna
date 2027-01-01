// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/components/inductionmotor.h, physics/vehicle.h
//! Electric motors: `Circuit:`, `RList:`, `MotorParamTable:`, `ffList:`, `ffBrakeList:`, `PmaxList:` and the keys of
//! `Engine:` of induction motors.

use serde::{Deserialize, Serialize};

use super::FizDef;
use super::line::Line;
use super::tables::Row;
use super::types::{Curve, EngineKind};
use crate::macros::{data, words};

words! {
    /// The fans of the starting resistors.
    pub enum ResistorFans {
        /// None.
        None "no",
        /// Switched by the driver.
        Manual "yes",
        /// They come on by themselves.
        Automatic "automatic",
    }
}

data! {
    /// The circuit of direct current motors with starting resistors.
    pub struct Series {
        /// The resistance of the circuit [ohm].
        pub circuit_resistance: f64,
        /// The current the automatic relay moves on at, the low setting [A].
        pub min_current_low: i32,
        /// The current the automatic relay moves on at, the high setting [A].
        pub min_current_high: i32,
        /// The current the overload relay opens at, the low setting [A].
        pub max_current_low: i32,
        /// The current the overload relay opens at, the high setting [A].
        pub max_current_high: i32,
        /// The setting of the automatic relay to begin with [A].
        pub min_current: i32,
        /// The setting of the overload relay to begin with [A].
        pub max_current: i32,
        /// The electrodynamic brake of a multiple unit.
        pub tuhex: Tuhex,
        /// The resistance of the windings of a motor [ohm].
        pub winding_resistance: f64,
        /// How many positions of `resistors` there are, as given by `Size`.
        pub resistor_positions: i32,
        /// What the positions of the master controller do, from 0 on, 65 at the most; one which isn't there is all zeros. For a
        /// diesel engine: the fill, and in `motors` whether it drives.
        pub resistors: Vec<ResistorPosition>,
        /// The fans of the starting resistors.
        pub fans: ResistorFans,
        /// The most revolutions of the fans [1/s].
        pub fan_max_revolutions: f64 = 1.0,
        /// The current the automatic fans go off under [A].
        pub fan_cut_off: f64,
        /// The current the automatic fans come on over [A].
        pub fan_min_current: f64 = 50.0,
        /// How fast the fans gain speed [1/s2].
        pub fan_acceleration: f64 = 0.5,
        /// The curves of the motors by the stage of field shunting, or the gears of a diesel engine, from 0 on, 11 at the most;
        /// one which isn't there is all zeros.
        pub motor: Vec<MotorCurve>,
        /// The relays of field shunting by its stage, of a diesel-electric; as long as `motor` at the most.
        pub shunt_relays: Vec<ShuntRelay>,
    }

    /// The electrodynamic brake of a multiple unit which holds the sum of two currents.
    pub struct Tuhex {
        /// The sum of the currents it holds [A].
        pub sum: f64 = 750.0,
        /// How much the sum may differ [A].
        pub difference: f64 = 10.0,
        /// The least current of the excitation [A].
        pub min_excitation: f64 = 60.0,
        /// The most current of the excitation [A].
        pub max_excitation: f64 = 400.0,
        /// The sum at the first stage [A].
        pub sum1: f64 = 750.0,
        /// The sum at the second stage [A].
        pub sum2: f64 = 750.0,
        /// The sum at the third stage [A].
        pub sum3: f64 = 750.0,
        /// How many stages there are.
        pub stages: i32,
    }

    /// What a position of the master controller does.
    pub struct ResistorPosition {
        /// The position of the starting relay.
        pub relay: i32,
        /// The resistance [ohm]; the fill of a diesel engine.
        pub resistance: f64,
        /// The parallel branches of motors.
        pub branches: i32,
        /// The motors in a branch.
        pub motors: i32,
        /// The relay leaves this position by itself.
        pub auto_switch: bool,
        /// The stage of field shunting it goes with, if the second controller is a part of the main one.
        pub shunt_stage: i32,
    }

    /// The curves of a motor: M(I) = mfi * I * (1 - 1 / ((|I| / mIsat) + 1)) or alike, by the names of the original. For a diesel
    /// engine a gear.
    pub struct MotorCurve {
        /// The moment: the flux factor. For a gear: the speed to go up from it at.
        pub mfi: f64,
        /// The moment: the current of saturation [A]. For a gear: its ratio.
        pub m_isat: f64,
        /// The moment: the flux at no current. For a gear: the speed to go up from it at without power.
        pub mfi0: f64,
        /// The electromotive force: the flux factor. For a gear: the speed to go down from it at.
        pub fi: f64,
        /// The electromotive force: the current of saturation [A].
        pub isat: f64,
        /// The electromotive force: the flux at no current. For a gear: the speed to go down from it at without power.
        pub fi0: f64,
        /// The relay leaves this stage by itself.
        pub auto_switch: bool,
    }

    /// When the relays of field shunting move on: a current [A] or a speed [km/h], by the type of the relays.
    pub struct ShuntRelay {
        /// To go up over it.
        pub up: f64,
        /// To go down under it.
        pub down: f64,
    }

    /// Induction motors with their inverters.
    pub struct Induction {
        /// The motors.
        pub motor: InductionMotor,
        /// The inverters.
        pub inverter: Inverter,
        /// The traction.
        pub traction: InductionTraction,
        /// The electrodynamic brake.
        pub braking: InductionBraking,
        /// The most power [kW] by the speed [km/h].
        pub max_power: Curve,
        /// The share of the most power, from 0 to 1, by the voltage of the line [V] (`PvsU:`), level past its ends; empty, all of
        /// it at any voltage. In the newer original only.
        pub power_by_voltage: Curve,
        /// The frequency of the sound of the inverters by the speed, in the drive.
        pub frequencies: Vec<FrequencyPoint>,
        /// How many of `frequencies` there are, as given by `Size`.
        pub frequencies_size: i32,
        /// The frequency of the sound of the inverters by the speed, in the brake.
        pub braking_frequencies: Vec<FrequencyPoint>,
        /// How many of `braking_frequencies` there are, as given by `Size`.
        pub braking_frequencies_size: i32,
        /// The force follows the demand by a logarithm of it.
        pub log_force: bool,
        /// The limit of the current from the line the driver sets.
        pub line_current: LineCurrentLimit,
        /// The speeds the traction is cut off over.
        pub traction_cut: TractionCut,
        /// The supply systems of a multi-system vehicle (`SupplySystem1:` to `SupplySystem4:`), in the order of the file.
        pub supply_systems: Vec<SupplySystem>,
    }

    /// The limit of the current from the line the driver sets. In the newer original only.
    pub struct LineCurrentLimit {
        /// The highest setting [A]; 0, the vehicle has none to set.
        pub highest: f64,
        /// The lowest setting [A].
        pub lowest: f64,
        /// What of the setting the auxiliaries take, over the current of the drive with no load [A].
        pub reserve: f64,
    }

    /// The speeds the traction of induction motors is cut off over; each threshold works alone, 0 is none. In the newer
    /// original only.
    pub struct TractionCut {
        /// Over this speed there is no traction [km/h].
        pub speed: f64,
        /// Having been cut off, the traction comes back under this speed [km/h].
        pub reset_speed: f64,
        /// And only once the driver has asked for no power.
        pub reset_at_zero: bool,
        /// Over this speed there is no traction in the shunting mode of the drive [km/h]; 0, it has no such mode.
        pub shunt_speed: f64,
        /// The share of the force the shunting mode leaves.
        pub shunt_force_ratio: f64 = 1.0,
        /// Over this speed there is no traction on the genset [km/h].
        pub genset_speed: f64,
    }

    /// A supply system of a multi-system vehicle: the voltages it is picked at, and what of the drive is different on it. What
    /// isn't given stays as `Power:` and `Engine:` have it. In the newer original only.
    pub struct SupplySystem {
        /// The number of its section, 1 to 4.
        pub number: i32,
        /// Its nominal voltage [V].
        pub nominal_voltage: f64,
        /// The lowest voltage [V].
        pub min_voltage: f64,
        /// The highest voltage [V].
        pub max_voltage: f64,
        /// The voltage the line breaker opens over [V]; 0, by `max_voltage`.
        pub trip_voltage: f64,
        /// The most power of the traction [kW], over the table of it too.
        pub max_power: Option<f64>,
        /// The most current of the motors [A].
        pub max_current: Option<f64>,
        /// The current with no load [A].
        pub no_load_current: Option<f64>,
        /// The most voltage the inverters give in the drive [V].
        pub max_link_voltage: Option<f64>,
        /// The most voltage in the brake [V].
        pub braking_link_voltage: Option<f64>,
        /// The most power of the electrodynamic brake [kW].
        pub braking_power: Option<f64>,
        /// The most power of it on the resistors [kW].
        pub resistor_power: Option<f64>,
        /// Nothing goes back to the line.
        pub recuperation_off: Option<bool>,
        /// What of the limit of the line current the auxiliaries take [A].
        pub current_reserve: Option<f64>,
        /// From this voltage up the line takes no more energy back [V]; 0, `max_voltage`.
        pub recuperation_max_voltage: f64,
        /// The motors are switched from star to delta.
        pub delta: bool,
    }

    /// An induction motor.
    pub struct InductionMotor {
        /// The torque current per hertz of slip, at full flux.
        pub current_per_slip: f64,
        /// The most slip the drive allows [Hz].
        pub max_slip: f64,
        /// The pairs of poles.
        pub pole_pairs: f64,
        /// The voltage per hertz of full flux.
        pub volts_per_hertz: f64,
        /// The torque per unit of flux and torque current.
        pub torque_per_current: f64,
        /// The field current per unit of torque current.
        pub field_current_ratio: f64,
    }

    /// The inverters of induction motors.
    pub struct Inverter {
        /// How many there are.
        pub count: i32,
        /// The couplings needed to control them, as in [`super::Couplings`].
        pub control_couplings: i32 = 4,
        /// The most voltage they give the motors in the drive [V].
        pub max_voltage: f64,
        /// The most voltage in the brake [V].
        pub max_braking_voltage: f64,
        /// The voltage lost in them [V].
        pub voltage_drop: f64,
        /// The current with no load [A].
        pub no_load_current: f64,
        /// The voltage per hertz in the drive.
        pub volts_per_hertz: f64,
        /// The voltage per hertz in the brake.
        pub braking_volts_per_hertz: f64,
    }

    /// The traction of induction motors.
    pub struct InductionTraction {
        /// The force at a standstill [kN].
        pub starting_force: f64,
        /// How much of it each km/h takes away [kN/(km/h)].
        pub force_drop: f64,
        /// The most power [kW].
        pub max_power: f64,
        /// The most current of the motors [A].
        pub max_current: f64,
        /// The most power all the vehicles coupled in multiple take from the line together, their auxiliaries among it [kW]; 0, no
        /// limit (`TrainPmax`). In the newer original only.
        pub train_max_power: f64,
    }

    /// The electrodynamic brake of induction motors.
    pub struct InductionBraking {
        /// The most force [kN].
        pub max_force: f64,
        /// The most power [kW].
        pub max_power: f64,
        /// Below this speed it gives nothing [km/h].
        pub off_speed: f64,
        /// Above this speed it gives all it can [km/h].
        pub full_speed: f64,
        /// The share of the pressure in the cylinders it takes over; 0, the air brake cuts it off.
        pub cylinder_pressure_gain: f64,
        /// The deceleration the EP brake gives before the force goes elsewhere [m/s2].
        pub max_ep_deceleration: f64 = 1.5,
        /// The most power at the wheels with all of it going to the braking resistors [kW]: 0, there are none; without the key
        /// nothing limits it apart from `max_power`. This and what follows is in the newer original only.
        pub resistor_max_power: Option<f64>,
        /// Nothing goes back to the line.
        pub recuperation_off: bool,
        /// From this voltage up the line takes no more energy back [V]; 0, from the most voltage of the pantographs.
        pub recuperation_max_voltage: f64,
        /// The most force and the most power are those at the wheels, and the losses come off what goes back to the line.
        pub losses: bool,
        /// The most force by the setting of the brake delays (`EimEDLevel:`).
        pub levels: ElectrodynamicLevels,
        /// With some of the inverters out the others go on braking, each with its share of the force and of the power
        /// (`EDInverterLoss=Proportional`); without it one inverter out takes the brake off the whole vehicle.
        pub goes_on_with_inverters_out: bool,
        /// The most force [kN] by the speed [km/h] (`EDFList:`), level past its ends, within `max_force` and `max_power`.
        pub force_by_speed: Curve,
        /// The most force of the vehicle with the limit the driver switches on [kN]; 0, there is no such switch (`EDLimitPN`).
        pub driver_limit: f64,
        /// Under this pressure of the brake pipe the braking is an emergency one, by the air alone [bar]; 0, the electrodynamic
        /// brake works in it too (`EDEmergencyOff`).
        pub emergency_pressure: f64,
    }

    /// The most force of the electrodynamic brake by the setting of the brake delays [kN]; 0, the most the brake has.
    pub struct ElectrodynamicLevels {
        /// Goods.
        pub goods: f64,
        /// Passenger.
        pub passenger: f64,
        /// Rapid.
        pub rapid: f64,
    }
}

/// The frequency of the sound of the inverters at a speed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrequencyPoint {
    /// The speed [km/h].
    pub speed: f64,
    /// The frequency [Hz].
    pub frequency: f64,
}

/// `Circuit:`
pub(super) fn circuit(def: &mut FizDef, line: &Line) {
    let series = &mut def.series;
    line.set(&mut series.circuit_resistance, "CircuitRes");
    line.set(&mut series.min_current_low, "IminLo");
    line.set(&mut series.min_current_high, "IminHi");
    line.set(&mut series.max_current_low, "ImaxLo");
    line.set(&mut series.max_current_high, "ImaxHi");
    series.min_current = series.min_current_low;
    series.max_current = series.max_current_low;
    let tuhex = &mut series.tuhex;
    line.set(&mut tuhex.sum, "TUHEX_Sum");
    line.set(&mut tuhex.difference, "TUHEX_Diff");
    line.set(&mut tuhex.max_excitation, "TUHEX_MaxIw");
    line.set(&mut tuhex.min_excitation, "TUHEX_MinIw");
    line.set(&mut tuhex.sum1, "TUHEX_Sum1");
    line.set(&mut tuhex.sum2, "TUHEX_Sum2");
    line.set(&mut tuhex.sum3, "TUHEX_Sum3");
    tuhex.stages = line.or("TUHEX_Stages", 0);
}

/// `RList:`
pub(super) fn resistors(def: &mut FizDef, line: &Line) {
    let series = &mut def.series;
    line.size_within(&mut series.resistor_positions, "Size", (0, 64));
    series.fans = match line.text("RVent").map(str::to_ascii_lowercase).as_deref() {
        Some("automatic") => ResistorFans::Automatic,
        Some("yes") => ResistorFans::Manual,
        _ => ResistorFans::None,
    };
    if series.fans == ResistorFans::None {
        line.unused(&["RVentnmax", "RVentCutOff"], "there are no fans");
    } else {
        // with the default, which is in 1/s already, the original divides too
        line.set(&mut series.fan_max_revolutions, "RVentnmax");
        series.fan_max_revolutions /= 60.0;
        line.set(&mut series.fan_cut_off, "RVentCutOff");
    }
    line.set(&mut series.fan_min_current, "RVentMinI");
    line.set(&mut series.fan_acceleration, "RVentSpeed");
    let dynamic = &mut def.brakes.dynamic;
    line.set(&mut dynamic.resistance, "DynBrakeRes");
    line.set(&mut dynamic.resistance1, "DynBrakeRes1");
    line.set(&mut dynamic.resistance2, "DynBrakeRes2");
}

/// How many positions the master controller may have in the tables.
const RESISTOR_ROWS: usize = 65;

/// A row of `RList:`
pub(super) fn resistor_row(def: &mut FizDef, row: &mut Row, line: &mut usize) {
    if !row.has(
        5,
        "relay, resistance, branches, motors in a branch and automatic switching",
    ) {
        return;
    }
    let position = ResistorPosition {
        relay: row.number(),
        resistance: row.number(),
        branches: row.number(),
        motors: row.number(),
        auto_switch: row.flag(),
        shunt_stage: row.number_if_any().unwrap_or_default(),
    };
    row.place(&mut def.series.resistors, line, RESISTOR_ROWS, |slot| {
        *slot = position
    });
}

/// A row of `DList:`, which goes to the same table.
pub(super) fn diesel_position_row(def: &mut FizDef, row: &mut Row, line: &mut usize) {
    row.wants(3, "relay, fill and whether it drives");
    let (relay, fill, drives) = (row.number(), row.number(), row.number());
    row.place(&mut def.series.resistors, line, RESISTOR_ROWS, |slot| {
        slot.relay = relay;
        slot.resistance = fill;
        slot.motors = drives;
    });
}

/// How many stages of field shunting or gears there may be.
const MOTOR_ROWS: i32 = 11;

/// The number a row of a table of the motors begins with, if it is within the table.
fn motor_index(row: &mut Row) -> Option<usize> {
    let index: i32 = row.number();
    if (0..MOTOR_ROWS).contains(&index) {
        usize::try_from(index).ok()
    } else {
        row.at().warning(format!(
            "MotorParamTable: position {index} is out of the range 0-{}; the row is left out",
            MOTOR_ROWS - 1
        ));
        None
    }
}

/// The curve of the index, with empty ones before it if there are none.
fn slot<T: Clone + Default>(table: &mut Vec<T>, index: usize) -> Option<&mut T> {
    if table.len() <= index {
        table.resize(index + 1, T::default());
    }
    table.get_mut(index)
}

/// A row of `MotorParamTable:`; what it has depends on the engine.
pub(super) fn motor_row(def: &mut FizDef, row: &mut Row) {
    let (count, expected) = match def.engine.kind {
        EngineKind::ElectricSeriesMotor => (5, "stage, mfi, mIsat, fi and Isat"),
        EngineKind::DieselElectric => (7, "stage, mfi, mIsat, fi, Isat, up and down"),
        EngineKind::DieselEngine => (4, "gear, ratio, speed up and speed down"),
        _ => {
            row.at()
                .info("MotorParamTable: isn't used by an engine of this type");
            return;
        }
    };
    if !row.has(count, expected) {
        return;
    }
    let Some(index) = motor_index(row) else {
        return;
    };
    let Some(curve) = slot(&mut def.series.motor, index) else {
        return;
    };
    if def.engine.kind == EngineKind::DieselEngine {
        curve.m_isat = row.number();
        curve.fi = row.number();
        curve.mfi = row.number();
    } else {
        curve.mfi = row.number();
        curve.m_isat = row.number();
        curve.fi = row.number();
        curve.isat = row.number();
    }
    if def.engine.kind == EngineKind::DieselElectric {
        let relay = ShuntRelay {
            up: row.number(),
            down: row.number(),
        };
        if let Some(place) = slot(&mut def.series.shunt_relays, index) {
            *place = relay;
        }
    } else {
        curve.auto_switch = row.number_if_any::<i32>() == Some(1);
    }
}

/// A row of `MotorParamTable0:`
pub(super) fn motor_row0(def: &mut FizDef, row: &mut Row) {
    if !row.has(7, "stage, mfi, mIsat, mfi0, fi, Isat and fi0") {
        return;
    }
    let Some(index) = motor_index(row) else {
        return;
    };
    let mut next = || row.number();
    let mut curve = if def.engine.kind == EngineKind::DieselEngine {
        let (m_isat, fi0, fi, mfi0, mfi, isat) = (next(), next(), next(), next(), next(), next());
        MotorCurve {
            mfi,
            m_isat,
            mfi0,
            fi,
            isat,
            fi0,
            auto_switch: false,
        }
    } else {
        let (mfi, m_isat, mfi0, fi, isat, fi0) = (next(), next(), next(), next(), next(), next());
        MotorCurve {
            mfi,
            m_isat,
            mfi0,
            fi,
            isat,
            fi0,
            auto_switch: false,
        }
    };
    curve.auto_switch = row.number_if_any::<i32>() == Some(1);
    if let Some(place) = slot(&mut def.series.motor, index) {
        *place = curve;
    }
}

/// `Engine:` of induction motors.
pub(super) fn induction(def: &mut FizDef, line: &Line) {
    def.series.fan_max_revolutions = 1.0;
    line.set(&mut def.power.nominal_voltage, "Volt");

    let motors = &mut def.induction;
    let motor = &mut motors.motor;
    line.set(&mut motor.current_per_slip, "dfic");
    line.set(&mut motor.max_slip, "dfmax");
    line.set(&mut motor.pole_pairs, "p");
    line.set(&mut motor.volts_per_hertz, "cfu");
    line.set(&mut motor.torque_per_current, "cim");
    line.set(&mut motor.field_current_ratio, "icif");
    let inverter = &mut motors.inverter;
    line.set(&mut inverter.max_voltage, "Uzmax");
    line.set(&mut inverter.max_braking_voltage, "Uzh");
    line.set(&mut inverter.voltage_drop, "DU");
    line.set(&mut inverter.no_load_current, "I0");
    line.set(&mut inverter.volts_per_hertz, "fcfu");
    inverter.braking_volts_per_hertz = line.or("fcfuH", inverter.volts_per_hertz);
    let traction = &mut motors.traction;
    line.set(&mut traction.starting_force, "F0");
    line.set(&mut traction.force_drop, "a1");
    line.set(&mut traction.max_power, "Pmax");
    line.set(&mut traction.max_current, "Imax");
    line.set(&mut traction.train_max_power, "TrainPmax");
    let braking = &mut motors.braking;
    line.set(&mut braking.max_force, "Fh");
    line.set(&mut braking.max_power, "Ph");
    line.set(&mut braking.off_speed, "Vh0");
    line.set(&mut braking.full_speed, "Vh1");
    line.set(&mut braking.cylinder_pressure_gain, "abed");
    line.set(&mut braking.max_ep_deceleration, "edep");
    optional(line, &mut braking.resistor_max_power, "PhRes");
    line.set(&mut braking.recuperation_off, "RecupOff");
    line.not_negative(&mut braking.recuperation_max_voltage, "RecupVMax");
    line.set(&mut braking.losses, "EDLosses");
    if let Some(loss) = line.text("EDInverterLoss") {
        if loss.eq_ignore_ascii_case("proportional") {
            braking.goes_on_with_inverters_out = true;
        } else if !loss.eq_ignore_ascii_case("off") {
            line.at().warning(format!(
                "Engine: EDInverterLoss={loss}: expected Off or Proportional; Off is kept"
            ));
        }
    }
    line.not_negative(&mut braking.driver_limit, "EDLimitPN");
    line.not_negative(&mut braking.emergency_pressure, "EDEmergencyOff");
    line.set(&mut motors.log_force, "eimclf");
    line.set(&mut inverter.count, "InvNo");
    line.set(&mut inverter.control_couplings, "InvCtrCplFlag");
    line.set(&mut def.brakes.dynamic.passive_max_current, "Imaxrpc");
    line.set(&mut def.brakes.dynamic.fans_by_current, "ResistorFansByCurrent");
    line.set(&mut def.brakes.dynamic.fans_sustain_time, "BRVto");
    line.set(&mut def.diesel_electric.flat, "Flat");
    line_current(&mut motors.line_current, line);
    let cut = &mut motors.traction_cut;
    line.set(&mut cut.speed, "TractionCutSpeed");
    line.set(&mut cut.reset_speed, "TractionCutReset");
    line.set(&mut cut.reset_at_zero, "TractionCutZero");
    line.set(&mut cut.shunt_speed, "ShuntVmax");
    line.set(&mut cut.shunt_force_ratio, "ShuntForceRatio");
    if cut.reset_speed <= 0.0 || cut.reset_speed > cut.speed {
        cut.reset_speed = cut.speed;
    }
    cut.shunt_force_ratio = cut.shunt_force_ratio.clamp(0.0, 1.0);
    if traction.max_power > 0.0 && def.body.power > 0.0 && inverter.count == 0 {
        inverter.count = 1;
    }
    if !(0..=1000).contains(&inverter.count) {
        line.at().error(format!(
            "Engine: InvNo={}: expected 0 to 1000 inverters; taken as 1",
            inverter.count
        ));
        inverter.count = 1;
    }
}

/// A value at least 0, which isn't there without its key.
fn optional(line: &Line, target: &mut Option<f64>, key: &str) {
    // -1 stays only where the key isn't given or its value is wrong, which is told
    let mut value = target.unwrap_or(-1.0);
    line.not_negative(&mut value, key);
    *target = (value >= 0.0).then_some(value);
}

/// The limit of the line current of `Engine:`
fn line_current(limit: &mut LineCurrentLimit, line: &Line) {
    line.not_negative(&mut limit.highest, "LineCurrentLimit");
    if limit.highest <= 0.0 {
        line.unused(
            &["LineCurrentLimitMin", "LineCurrentReserve"],
            "there is no LineCurrentLimit",
        );
        return;
    }
    line.positive(&mut limit.lowest, "LineCurrentLimitMin");
    limit.lowest = limit.lowest.min(limit.highest);
    line.not_negative(&mut limit.reserve, "LineCurrentReserve");
}

/// `EimEDLevel:`
pub(super) fn braking_levels(def: &mut FizDef, line: &Line) {
    let levels = &mut def.induction.braking.levels;
    line.positive(&mut levels.goods, "G");
    line.positive(&mut levels.passenger, "P");
    line.positive(&mut levels.rapid, "R");
}

/// The voltage of the overvoltage trip \[V\]: the one given, or 200 V over the most voltage.
pub fn trip_voltage(given: f64, max_voltage: f64) -> f64 {
    if given > 0.0 { given } else { max_voltage + 200.0 }
}

/// `SupplySystem1:` to `SupplySystem4:`
pub(super) fn supply_system(def: &mut FizDef, number: i32, line: &Line) {
    let mut system = SupplySystem {
        number,
        ..SupplySystem::default()
    };
    line.positive(&mut system.nominal_voltage, "Volt");
    line.positive(&mut system.min_voltage, "MinV");
    line.positive(&mut system.max_voltage, "MaxVoltage");
    line.positive(&mut system.trip_voltage, "TripVoltage");
    // without one of these the drive can't run
    for (target, key) in [
        (&mut system.max_current, "Imax"),
        (&mut system.max_link_voltage, "Uzmax"),
        (&mut system.braking_link_voltage, "Uzh"),
    ] {
        let mut value = 0.0;
        line.positive(&mut value, key);
        *target = (value > 0.0).then_some(value);
    }
    optional(line, &mut system.max_power, "Pmax");
    optional(line, &mut system.no_load_current, "I0");
    optional(line, &mut system.braking_power, "Ph");
    optional(line, &mut system.resistor_power, "PhRes");
    optional(line, &mut system.current_reserve, "LineCurrentReserve");
    system.recuperation_off = line.get("RecupOff");
    line.positive(&mut system.recuperation_max_voltage, "RecupVMax");
    line.set(&mut system.delta, "Delta");

    let (least, nominal, most) = (system.min_voltage, system.nominal_voltage, system.max_voltage);
    let trip = system.trip_voltage;
    if !(least > 0.0 && nominal >= least && most >= nominal && (trip == 0.0 || trip >= most)) {
        line.at().warning(format!(
            "SupplySystem{number}: ignored: it needs MinV={least}, Volt={nominal} and MaxVoltage={most}, in this order from the lowest, and TripVoltage={trip} not under MaxVoltage"
        ));
        return;
    }
    // a section given again takes the place of the one before
    let systems = &mut def.induction.supply_systems;
    match systems.iter_mut().find(|known| known.number == number) {
        Some(known) => *known = system,
        None => systems.push(system),
    }
}

/// `ffList:`
pub(super) fn frequencies(def: &mut FizDef, line: &Line) {
    line.size_within(&mut def.induction.frequencies_size, "Size", (0, 33));
}

/// `ffBrakeList:`
pub(super) fn braking_frequencies(def: &mut FizDef, line: &Line) {
    line.size_within(&mut def.induction.braking_frequencies_size, "Size", (0, 33));
}

/// A row of `ffList:` or of `ffBrakeList:`
pub(super) fn frequency_row(table: &mut Vec<FrequencyPoint>, row: &mut Row, line: &mut usize) {
    if !row.has(2, "speed and frequency") {
        return;
    }
    let point = FrequencyPoint {
        speed: row.number(),
        frequency: row.number(),
    };
    row.place(table, line, 33, |slot| *slot = point);
}

/// A row of `PvsU:`: the voltage of the line and the share of the power.
pub(super) fn power_share_row(def: &mut FizDef, row: &mut Row) {
    drive_curve_row(&mut def.induction.power_by_voltage, 1.0, row);
}

/// A row of `EDFList:`: the speed and the most force of the electrodynamic brake.
pub(super) fn braking_force_row(def: &mut FizDef, row: &mut Row) {
    drive_curve_row(&mut def.induction.braking.force_by_speed, f64::MAX, row);
}

fn drive_curve_row(curve: &mut Curve, most: f64, row: &mut Row) {
    match row.numbers().as_slice() {
        [argument, value, ..] if *argument >= 0.0 && *value >= 0.0 && *value <= most => {
            curve.replace(*argument, *value);
        }
        _ => row
            .at()
            .warning("a row of PvsU: or EDFList: is left out, its numbers are missing or out of range"),
    }
}

/// A row of `PmaxList:`
pub(super) fn power_row(def: &mut FizDef, row: &mut Row) {
    if row.has(2, "speed and most power") {
        let (speed, power) = (row.number(), row.number());
        def.induction.max_power.add(speed, power, row);
    }
}
