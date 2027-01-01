// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/groupedmotors/groupedmaincircuit.cpp, physics/components/sm41/maincircuit.cpp, physics/components/st43/maincircuit.cpp, physics/components/sp32/maincircuit.cpp
//! The sections of the main circuits and the rows of their lists.

use super::super::line::Line;
use super::super::tables::Row;
use super::super::types::Curve;
use super::*;

impl Circuit {
    fn motors_mut(&mut self) -> Option<&mut GroupedMotors> {
        match self {
            Self::Exciter(circuit) => Some(&mut circuit.motors),
            Self::Compound(circuit) => Some(&mut circuit.motors),
            Self::Alternator(circuit) => Some(&mut circuit.motors),
            Self::Selective(_) => None,
        }
    }

    /// Reads a section, or opens a list, which takes the place of the one given before. Tells whether it is of this circuit.
    pub(super) fn read_section(&mut self, section: Section, line: &Line) -> bool {
        match (&mut *self, section) {
            (Self::Selective(circuit), Section::Excitation) => circuit.read_excitation(line),
            (Self::Selective(circuit), Section::Motors) => circuit.read_motors(line),
            (Self::Selective(_), Section::ExcitationSettings) => {}

            (Self::Exciter(circuit), Section::MainGenerator) => main_generator(&mut circuit.generator, line),
            (Self::Exciter(circuit), Section::Exciter) => exciter(&mut circuit.exciter, line),
            (Self::Exciter(circuit), Section::PileRegulator) => pile_regulator(&mut circuit.exciter, line),
            (Self::Exciter(circuit), Section::FieldShunting) => field_shunting(&mut circuit.shunting, line),
            (Self::Exciter(circuit), Section::GeneratorMagnetisation) => {
                circuit.generator.magnetisation = Curve::default()
            }
            (Self::Exciter(circuit), Section::GeneratorIronLoss) => {
                circuit.generator.iron_loss = Curve::default()
            }
            (Self::Exciter(circuit), Section::ExciterMagnetisation) => {
                circuit.exciter.magnetisation = Curve::default()
            }
            (Self::Exciter(circuit), Section::TachoGenerator) => {
                circuit.exciter.tacho_flux = Curve::default()
            }
            (Self::Exciter(circuit), Section::ExcitationSteps) => circuit.exciter.steps.clear(),
            (Self::Exciter(circuit), Section::MotorGroups) => {
                motor_groups(&mut circuit.motors.groups, line);
                line.share(&mut circuit.one_group_rack, "OneGroupRack", false);
            }

            (Self::Compound(circuit), Section::MainGenerator) => main_generator(&mut circuit.generator, line),
            (Self::Compound(circuit), Section::FieldRegulator) => {
                field_regulator(&mut circuit.regulator, line)
            }
            (Self::Compound(circuit), Section::FieldWeakening) => {
                rheostat_weakening(&mut circuit.weakening, line)
            }
            (Self::Compound(circuit), Section::FieldRheostat) => circuit.regulator.steps.clear(),

            (Self::Alternator(circuit), Section::Alternator) => alternator(&mut circuit.alternator, line),
            (Self::Alternator(circuit), Section::FieldRegulator) => {
                let config = &mut circuit.regulator;
                field_regulator(config, line);
                line.set(&mut config.plates, "Plates");
                line.not_negative(&mut config.current_limit, "CurrentLimit");
                line.not_negative(&mut config.speed_band, "SpeedBand");
                line.set(&mut config.boost_protection, "BoostProtection");
            }
            (Self::Alternator(circuit), Section::FieldWeakening) => {
                voltage_weakening(&mut circuit.weakening, line)
            }
            (Self::Alternator(circuit), Section::RheostaticBrake) => {
                rheostatic_brake(&mut circuit.brake, line)
            }
            (Self::Alternator(circuit), Section::AlternatorLimit) => circuit.alternator.limit.clear(),

            // the exciter holds the revolutions itself, and has no schedule
            (Self::Exciter(_), Section::LoadSchedule) => return false,
            _ => {
                let Some(motors) = self.motors_mut() else {
                    return false;
                };
                match section {
                    Section::TractionMotor => traction_motor(&mut motors.motor, line),
                    Section::MotorGroups => motor_groups(&mut motors.groups, line),
                    Section::EmergencyContactor => emergency_contactor(&mut motors.emergency, line),
                    Section::LoadSchedule => motors.schedule.clear(),
                    _ => return false,
                }
            }
        }
        true
    }

    /// Reads a row of a list; that of a list of another circuit is passed over.
    pub(super) fn read_row(&mut self, list: Section, row: &mut Row) {
        match (self, list) {
            (Self::Selective(circuit), Section::ExcitationSettings) => circuit.read_setting(row),
            (Self::Exciter(circuit), Section::GeneratorMagnetisation) => point(&mut circuit.generator.magnetisation, row),
            (Self::Exciter(circuit), Section::GeneratorIronLoss) => point(&mut circuit.generator.iron_loss, row),
            (Self::Exciter(circuit), Section::ExciterMagnetisation) => point(&mut circuit.exciter.magnetisation, row),
            (Self::Exciter(circuit), Section::TachoGenerator) => point(&mut circuit.exciter.tacho_flux, row),
            (Self::Exciter(circuit), Section::ExcitationSteps) => match row.numbers().as_slice() {
                [contactors, excited, tap, bias, ..] if *tap >= 0.0 => circuit.exciter.steps.push(ExcitationStep {
                    contactors: *contactors != 0.0,
                    excited: *excited != 0.0,
                    tap_resistance: *tap,
                    bias_current: *bias,
                }),
                _ => row.at().warning(
                    "ExcitationSteps: expected contactors, excitation, the resistance of the tap from 0 on and the bias current; the row is left out",
                ),
            },
            (Self::Compound(circuit), Section::FieldRheostat) => {
                let resistance: f64 = row.number();
                if resistance < 0.0 {
                    row.at().warning("FieldRheostat: expected a resistance from 0 on; the row is left out");
                } else {
                    circuit.regulator.steps.push(resistance);
                }
            }
            (Self::Compound(circuit), Section::LoadSchedule) => circuit.motors.schedule.push(row.number::<f64>().max(0.0)),
            (Self::Alternator(circuit), Section::LoadSchedule) => circuit.motors.schedule.push(row.number::<f64>().max(0.0)),
            (Self::Alternator(circuit), Section::AlternatorLimit) => {
                if !row.has(2, "current and voltage") {
                    return;
                }
                let (current, voltage): (f64, f64) = (row.number(), row.number());
                let limit = &mut circuit.alternator.limit;
                let rises = limit.last().is_none_or(|(last, _)| current > *last);
                if current < 0.0 || voltage < 0.0 || !rises {
                    row.at().warning(
                        "AlternatorLimit: the currents have to rise from 0 on and the voltages can't be under 0; the row is left out",
                    );
                } else {
                    limit.push((current, voltage));
                }
            }
            _ => {}
        }
    }
}

fn point(curve: &mut Curve, row: &mut Row) {
    if row.has(2, "two numbers") {
        let (argument, value) = (row.number(), row.number());
        curve.add(argument, value, row);
    }
}

fn main_generator(config: &mut CompoundGenerator, line: &Line) {
    line.positive(&mut config.rated_speed, "RatedSpeed");
    line.positive(&mut config.gear_ratio, "GearRatio");
    line.positive(&mut config.gear_efficiency, "GearEff");
    line.set(&mut config.emf_residual, "EmfResidual");
    line.positive(&mut config.emf_saturation, "EmfSat");
    line.positive(&mut config.emf_knee, "EmfKnee");
    line.not_negative(&mut config.emf_slope, "EmfSlope");
    line.not_negative(&mut config.shunt_turns, "ShuntTurns");
    line.not_negative(&mut config.series_turns, "SeriesTurns");
    line.not_negative(&mut config.armature_resistance, "ArmatureRes");
    line.set(&mut config.armature_temperature, "ArmatureTemp");
    line.not_negative(&mut config.brush_drop, "BrushDrop");
    line.positive(&mut config.field_resistance, "FieldRes");
    line.set(&mut config.field_temperature, "FieldTemp");
    line.not_negative(&mut config.field_time, "FieldTime");
    line.not_negative(&mut config.damping_resistance, "DampingRes");
    line.not_negative(&mut config.fixed_resistance, "FixedRes");
    line.not_negative(&mut config.start_resistance1, "StartRes1");
    line.not_negative(&mut config.start_resistance2, "StartRes2");
    line.not_negative(&mut config.group_out_resistance, "GroupOutRes");
    line.positive(&mut config.field_voltage, "FieldVoltage");
    line.not_negative(&mut config.field_voltage_speed, "FieldVoltageSpeed");
    line.not_negative(&mut config.shunt_resistance, "ShuntRes");
    line.not_negative(&mut config.shunt_time, "ShuntTime");
    line.not_negative(&mut config.constant_loss, "ConstLoss");
    line.positive(&mut config.temperature_rise, "TempRise");
    line.positive(&mut config.rated_current, "RatedCurrent");
    line.positive(&mut config.thermal_time, "ThermalTime");
    line.not_negative(&mut config.armature_reaction_square, "ArmatureReactionSq");
    line.set(&mut config.windings_follow_armature, "WindingsFollowArmature");
    line.not_negative(&mut config.shunt_winding_resistance, "ShuntWindingRes");
    line.not_negative(&mut config.shunt_open_resistance, "ShuntOpenRes");
    line.not_negative(&mut config.series_winding_resistance, "SeriesWindingRes");
    line.not_negative(&mut config.heat_resistance, "HeatRes");
}

fn exciter(config: &mut Exciter, line: &Line) {
    line.positive(&mut config.gear_ratio, "GearRatio");
    line.positive(&mut config.rated_speed, "RatedSpeed");
    line.not_negative(&mut config.armature_resistance, "ArmatureRes");
    line.positive(&mut config.separate_resistance, "SeparateRes");
    line.positive(&mut config.shunt_resistance, "ShuntRes");
    line.not_negative(&mut config.shunt_turns, "ShuntTurns");
    line.not_negative(&mut config.series_conductance, "SeriesConductance");
    line.not_negative(&mut config.field_time, "FieldTime");
    line.not_negative(&mut config.rectifier_drop, "RectifierDrop");
    line.positive(&mut config.potentiometer, "Potentiometer");
    line.not_negative(&mut config.separate_series_resistor, "SeparateSeriesRes");
    line.not_negative(&mut config.slip_resistor, "SlipRes");
    line.not_negative(&mut config.shunt_series_resistor, "ShuntSeriesRes");
    line.positive(&mut config.feedback_resistor, "FeedbackRes");
    line.not_negative(&mut config.shunt_open_resistor, "ShuntOpenRes");
    line.positive(&mut config.efficiency, "Efficiency");
    line.positive(&mut config.battery_voltage, "BatteryVoltage");
    line.set(&mut config.slip_reset_position, "SlipResetPosition");
}

fn pile_regulator(config: &mut Exciter, line: &Line) {
    line.positive(&mut config.balance_current, "BalanceCurrent");
    line.positive(&mut config.travel_time, "TravelTime");
    line.not_negative(&mut config.compliance, "Compliance");
    line.positive(&mut config.pile_min_resistance, "PileMinRes");
    line.positive(&mut config.pile_max_resistance, "PileMaxRes");
    line.positive(&mut config.tacho_resistance, "TachoRes");
}

fn field_shunting(config: &mut FieldShunting, line: &Line) {
    line.not_negative(&mut config.pickup_current, "PickupCurrent");
    line.share(&mut config.return_share, "ReturnShare", true);
    line.not_negative(&mut config.delay, "Delay");
    line.not_negative(&mut config.next_delay, "NextDelay");
    line.not_negative(&mut config.trip_current, "TripCurrent");
    line.positive(&mut config.trip_time, "TripTime");
    line.positive(&mut config.thermal_time, "ThermalTime");
    line.not_negative(&mut config.trip_current_one_group, "TripCurrentOneGroup");
    line.share(&mut config.reset_heat, "ResetHeat", true);
    line.set(&mut config.engine_position, "EnginePosition");
}

fn field_regulator(config: &mut FieldRegulator, line: &Line) {
    line.positive(&mut config.travel_time, "TravelTime");
    line.positive(&mut config.rack_band, "RackBand");
    line.not_negative(&mut config.rack_dead_band, "RackDeadBand");
    line.positive(&mut config.slip_speed, "SlipSpeed");
    line.set(&mut config.first_position, "FirstPosition");
}

fn rheostat_weakening(config: &mut RheostatWeakening, line: &Line) {
    for (plate, key) in
        config
            .stage_plates
            .iter_mut()
            .zip(["StagePlate1", "StagePlate2", "StagePlate3", "StagePlate4"])
    {
        line.set(plate, key);
    }
    line.set(&mut config.block_plate, "BlockPlate");
    line.not_negative(&mut config.drop_current, "DropCurrent");
    line.not_negative(&mut config.drop_delay, "DropDelay");
    line.not_negative(&mut config.return_current, "ReturnCurrent");
}

fn voltage_weakening(config: &mut VoltageWeakening, line: &Line) {
    line.not_negative(&mut config.on_voltage, "OnVoltage");
    line.not_negative(&mut config.off_voltage, "OffVoltage");
    line.not_negative(&mut config.stage_delay, "StageDelay");
    line.not_negative(&mut config.off_delay, "OffDelay");
    if config.off_voltage > config.on_voltage {
        line.at().warning(format!(
            "FieldWeakening: OffVoltage={} over OnVoltage={} would take a stage out as it comes in; left out",
            config.off_voltage, config.on_voltage
        ));
        config.off_voltage = 0.0;
    }
}

fn rheostatic_brake(config: &mut RheostaticBrake, line: &Line) {
    line.not_negative(&mut config.resistance, "Resistance");
    line.not_negative(&mut config.field_current, "FieldCurrent");
    line.not_negative(&mut config.current_limit, "CurrentLimit");
    line.not_negative(&mut config.switch_delay, "SwitchDelay");
    line.not_negative(&mut config.fan_voltage, "FanVoltage");
    if !config.is_defined() {
        line.at().warning(
            "RheostaticBrake: needs Resistance and FieldCurrent over 0, the vehicle brakes without it",
        );
    }
}

fn alternator(config: &mut Alternator, line: &Line) {
    line.positive(&mut config.rated_speed, "RatedSpeed");
    line.positive(&mut config.gear_ratio, "GearRatio");
    line.not_negative(&mut config.max_voltage, "MaxVoltage");
    line.share(&mut config.efficiency, "Efficiency", false);
    if config.efficiency <= 0.0 {
        // it would take the whole power of the engine for no current
        line.at()
            .warning("Alternator: Efficiency has to be over 0, 1 taken");
        config.efficiency = 1.0;
    }
}

/// The keys of a series motor, which `DEMotor:` has too.
pub(in crate::fiz) fn traction_motor(config: &mut SeriesMotor, line: &Line) {
    line.not_negative(&mut config.froelich_slope, "FroelichSlope");
    line.not_negative(&mut config.froelich_bend, "FroelichBend");
    line.not_negative(&mut config.flux_residual, "FluxResidual");
    line.not_negative(&mut config.field_temperature_rise, "FieldTempRise");
    line.positive(&mut config.flux_saturation, "FluxSat");
    line.positive(&mut config.flux_knee, "FluxKnee");
    line.not_negative(&mut config.flux_slope, "FluxSlope");
    line.share(&mut config.armature_reaction, "ArmatureReaction", true);
    line.positive(&mut config.resistance, "Resistance");
    line.set(&mut config.resistance_temperature, "ResistanceTemp");
    line.share(&mut config.field_share, "FieldResShare", false);
    line.not_negative(&mut config.brush_drop, "BrushDrop");
    line.not_negative(&mut config.idle_loss, "IdleLoss");
    line.share(&mut config.iron_loss_share, "IronLossShare", false);
    line.not_negative(&mut config.load_loss, "LoadLoss");
    line.positive(&mut config.rated_speed, "RatedSpeed");
    line.positive(&mut config.rated_current, "RatedCurrent");
    line.positive(&mut config.inductance, "Inductance");
    line.positive(&mut config.temperature_rise, "TempRise");
    line.positive(&mut config.thermal_time, "ThermalTime");
}

fn motor_groups(config: &mut MotorGroups, line: &Line) {
    line.set(&mut config.groups, "Groups");
    line.set(&mut config.in_series, "InSeries");
    line.not_negative(&mut config.overcurrent, "Overcurrent");
    line.not_negative(&mut config.slip_voltage, "SlipVoltage");
    config.field_shares = vec![1.0];
    for key in ["FieldShare1", "FieldShare2", "FieldShare3", "FieldShare4"] {
        let share = line.or(key, 0.0);
        if share <= 0.0 || share > 1.0 {
            break;
        }
        config.field_shares.push(share);
    }
    line.set(&mut config.by_bogie, "ByBogie");
    line.not_negative(&mut config.field_shunt_resistance, "FieldShuntRes");
    line.not_negative(&mut config.lead_resistance, "LeadRes");
    line.not_negative(&mut config.bridge_resistance, "BridgeRes");
    line.not_negative(&mut config.bridge_current, "BridgeCurrent");
    line.not_negative(&mut config.bridge_delay, "BridgeDelay");
    line.not_negative(&mut config.blowers_speed, "BlowersSpeed");
    if !config.is_defined() {
        line.at().error(format!(
            "MotorGroups: {} groups of {} motors can't be made; expected at most 4 groups and 8 motors",
            config.groups, config.in_series
        ));
        config.groups = 0;
    }
}

fn emergency_contactor(config: &mut EmergencyContactor, line: &Line) {
    line.set(&mut config.without_blowers, "Blowers");
    line.set(&mut config.on_temperature, "Temperatures");
    line.set(&mut config.on_security, "Security");
    line.not_negative(&mut config.pipe_pressure, "PipePressure");
}
