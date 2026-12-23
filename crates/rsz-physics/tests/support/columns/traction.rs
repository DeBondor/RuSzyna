// SPDX-License-Identifier: MPL-2.0
//! The controllers, the main circuit, the motors and their blowers.

use rsz_core::End;

use super::{
    Column, alternator, columns, compound, compound_generator, exciter, groups, inverter, motor, places,
    regulator, selective, shared_with_diesels,
};

pub const ALONE: &[Column] = columns! {
    "anPos" => |v| v.state.controllers.analog;
    "autoRelayFlag" => |v| v.state.controllers.auto_relay;
    "delayCtrlFlag" => |v| v.state.controllers.waits_on_first;
    "dieselMainCircuit.circuit.blowersMissing" => |v| groups(v, |g| f64::from(g.blowers_missing));
    "dieselMainCircuit.circuit.excitation.coilCurrent" => |v| exciter(v, |c| c.excitation.coil_current);
    "dieselMainCircuit.circuit.excitation.effectiveStroke" => |v|
        exciter(v, |c| c.excitation.effective_stroke);
    "dieselMainCircuit.circuit.excitation.excitation" => |v| exciter(v, |c| c.excitation.excitation);
    "dieselMainCircuit.circuit.excitation.feedbackVoltage" => |v|
        exciter(v, |c| c.excitation.feedback_voltage);
    "dieselMainCircuit.circuit.excitation.separateCurrent" => |v|
        exciter(v, |c| c.excitation.separate_current);
    "dieselMainCircuit.circuit.excitation.seriesExcitation" => |v|
        exciter(v, |c| c.excitation.series_excitation);
    "dieselMainCircuit.circuit.excitation.shuntBranchCurrent" => |v|
        exciter(v, |c| c.excitation.shunt_branch_current);
    "dieselMainCircuit.circuit.excitation.shuntCurrent" => |v| exciter(v, |c| c.excitation.shunt_current);
    "dieselMainCircuit.circuit.excitation.stroke" => |v| exciter(v, |c| c.excitation.stroke);
    "dieselMainCircuit.circuit.excitation.voltage" => |v| exciter(v, |c| c.excitation.voltage);
    "dieselMainCircuit.circuit.excited" => |v| groups(v, |g| f64::from(g.excited));
    "dieselMainCircuit.circuit.generator.fieldCurrent" => |v| compound_generator(v, |g| g.field_current);
    "dieselMainCircuit.circuit.generator.shuntCurrent" => |v| compound_generator(v, |g| g.shunt_current);
    "dieselMainCircuit.circuit.generator.temperature" => |v| compound_generator(v, |g| g.temperature);
    "dieselMainCircuit.circuit.groups.armatureCurrents.0" => |v| groups(v, |g| g.groups.armature_currents[0]);
    "dieselMainCircuit.circuit.groups.armatureCurrents.1" => |v| groups(v, |g| g.groups.armature_currents[1]);
    "dieselMainCircuit.circuit.groups.armatureCurrents.2" => |v| groups(v, |g| g.groups.armature_currents[2]);
    "dieselMainCircuit.circuit.groups.armatureCurrents.3" => |v| groups(v, |g| g.groups.armature_currents[3]);
    "dieselMainCircuit.circuit.groups.bridgeCurrent" => |v| groups(v, |g| g.groups.bridge_current);
    "dieselMainCircuit.circuit.groups.bridgeTimer" => |v| groups(v, |g| g.groups.bridge_timer);
    "dieselMainCircuit.circuit.groups.currents.0" => |v| groups(v, |g| g.groups.currents[0]);
    "dieselMainCircuit.circuit.groups.currents.1" => |v| groups(v, |g| g.groups.currents[1]);
    "dieselMainCircuit.circuit.groups.currents.2" => |v| groups(v, |g| g.groups.currents[2]);
    "dieselMainCircuit.circuit.groups.currents.3" => |v| groups(v, |g| g.groups.currents[3]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.0" => |v|
        groups(v, |g| g.groups.field_temperatures[0]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.1" => |v|
        groups(v, |g| g.groups.field_temperatures[1]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.2" => |v|
        groups(v, |g| g.groups.field_temperatures[2]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.3" => |v|
        groups(v, |g| g.groups.field_temperatures[3]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.4" => |v|
        groups(v, |g| g.groups.field_temperatures[4]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.5" => |v|
        groups(v, |g| g.groups.field_temperatures[5]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.6" => |v|
        groups(v, |g| g.groups.field_temperatures[6]);
    "dieselMainCircuit.circuit.groups.fieldTemperatures.7" => |v|
        groups(v, |g| g.groups.field_temperatures[7]);
    "dieselMainCircuit.circuit.groups.groupFieldShares.0" => |v|
        groups(v, |g| g.groups.group_field_shares[0]);
    "dieselMainCircuit.circuit.groups.groupFieldShares.1" => |v|
        groups(v, |g| g.groups.group_field_shares[1]);
    "dieselMainCircuit.circuit.groups.groupFieldShares.2" => |v|
        groups(v, |g| g.groups.group_field_shares[2]);
    "dieselMainCircuit.circuit.groups.groupFieldShares.3" => |v|
        groups(v, |g| g.groups.group_field_shares[3]);
    "dieselMainCircuit.circuit.groups.lastVoltage" => |v| groups(v, |g| g.groups.voltage);
    "dieselMainCircuit.circuit.groups.slipping" => |v| groups(v, |g| f64::from(g.groups.slipping));
    "dieselMainCircuit.circuit.groups.slipVoltages.0" => |v| groups(v, |g| g.groups.slip_voltages[0]);
    "dieselMainCircuit.circuit.groups.slipVoltages.1" => |v| groups(v, |g| g.groups.slip_voltages[1]);
    "dieselMainCircuit.circuit.groups.slipVoltages.2" => |v| groups(v, |g| g.groups.slip_voltages[2]);
    "dieselMainCircuit.circuit.groups.slipVoltages.3" => |v| groups(v, |g| g.groups.slip_voltages[3]);
    "dieselMainCircuit.circuit.groups.temperatures.0" => |v| groups(v, |g| g.groups.temperatures[0]);
    "dieselMainCircuit.circuit.groups.temperatures.1" => |v| groups(v, |g| g.groups.temperatures[1]);
    "dieselMainCircuit.circuit.groups.temperatures.2" => |v| groups(v, |g| g.groups.temperatures[2]);
    "dieselMainCircuit.circuit.groups.temperatures.3" => |v| groups(v, |g| g.groups.temperatures[3]);
    "dieselMainCircuit.circuit.groups.temperatures.4" => |v| groups(v, |g| g.groups.temperatures[4]);
    "dieselMainCircuit.circuit.groups.temperatures.5" => |v| groups(v, |g| g.groups.temperatures[5]);
    "dieselMainCircuit.circuit.groups.temperatures.6" => |v| groups(v, |g| g.groups.temperatures[6]);
    "dieselMainCircuit.circuit.groups.temperatures.7" => |v| groups(v, |g| g.groups.temperatures[7]);
    "dieselMainCircuit.circuit.groups.tripped.0" => |v| groups(v, |g| f64::from(g.groups.tripped[0]));
    "dieselMainCircuit.circuit.groups.tripped.1" => |v| groups(v, |g| f64::from(g.groups.tripped[1]));
    "dieselMainCircuit.circuit.groups.tripped.2" => |v| groups(v, |g| f64::from(g.groups.tripped[2]));
    "dieselMainCircuit.circuit.groups.tripped.3" => |v| groups(v, |g| f64::from(g.groups.tripped[3]));
    "dieselMainCircuit.circuit.idleCauses.oilTemperature" => |v|
        groups(v, |g| f64::from(g.idle_causes.oil_temperature));
    "dieselMainCircuit.circuit.idleCauses.overcurrent" => |v|
        groups(v, |g| f64::from(g.idle_causes.overcurrent));
    "dieselMainCircuit.circuit.idleCauses.pipePressure" => |v|
        groups(v, |g| f64::from(g.idle_causes.pipe_pressure));
    "dieselMainCircuit.circuit.idleCauses.security" => |v| groups(v, |g| f64::from(g.idle_causes.security));
    "dieselMainCircuit.circuit.idleCauses.waterTemperature" => |v|
        groups(v, |g| f64::from(g.idle_causes.water_temperature));
    "dieselMainCircuit.circuit.last.current" => |v| groups(v, |g| g.last.current);
    "dieselMainCircuit.circuit.last.moments.0" => |v| groups(v, |g| g.last.moments[0]);
    "dieselMainCircuit.circuit.last.moments.1" => |v| groups(v, |g| g.last.moments[1]);
    "dieselMainCircuit.circuit.last.moments.2" => |v| groups(v, |g| g.last.moments[2]);
    "dieselMainCircuit.circuit.last.moments.3" => |v| groups(v, |g| g.last.moments[3]);
    "dieselMainCircuit.circuit.last.moments.4" => |v| groups(v, |g| g.last.moments[4]);
    "dieselMainCircuit.circuit.last.moments.5" => |v| groups(v, |g| g.last.moments[5]);
    "dieselMainCircuit.circuit.last.moments.6" => |v| groups(v, |g| g.last.moments[6]);
    "dieselMainCircuit.circuit.last.moments.7" => |v| groups(v, |g| g.last.moments[7]);
    "dieselMainCircuit.circuit.last.voltage" => |v| groups(v, |g| g.last.voltage);
    "dieselMainCircuit.circuit.oneGroup" => |v| exciter(v, |c| f64::from(c.one_group));
    "dieselMainCircuit.circuit.regulator.contact" => |v| regulator(v);
    "dieselMainCircuit.circuit.shaftPower" => |v| groups(v, |g| g.shaft_power);
    "dieselMainCircuit.circuit.shunting.closed.0" => |v| exciter(v, |c| f64::from(c.shunting.closed[0]));
    "dieselMainCircuit.circuit.shunting.closed.1" => |v| exciter(v, |c| f64::from(c.shunting.closed[1]));
    "dieselMainCircuit.circuit.shunting.heat" => |v| exciter(v, |c| c.shunting.heat);
    "dieselMainCircuit.circuit.shunting.nextTimer" => |v| exciter(v, |c| c.shunting.next_timer);
    "dieselMainCircuit.circuit.shunting.pickedUp" => |v| exciter(v, |c| f64::from(c.shunting.picked_up));
    "dieselMainCircuit.circuit.shunting.running" => |v| exciter(v, |c| f64::from(c.shunting.running));
    "dieselMainCircuit.circuit.shunting.timer" => |v| exciter(v, |c| c.shunting.timer);
    "dieselMainCircuit.circuit.shunting.tripped" => |v| exciter(v, |c| f64::from(c.shunting.tripped));
    "dieselMainCircuit.circuit.slipLatched" => |v| exciter(v, |c| f64::from(c.slip_latched));
    "dieselMainCircuit.circuit.voltageRelays.lowTime" => |v| alternator(v, |c| c.voltage_relays.low_time);
    "dieselMainCircuit.circuit.voltageRelays.sinceChange" => |v|
        alternator(v, |c| c.voltage_relays.since_change);
    "dieselMainCircuit.circuit.voltageRelays.stage" => |v|
        alternator(v, |c| f64::from(c.voltage_relays.stage));
    "dieselMainCircuit.circuit.weakening.firstDrop" => |v| compound(v, |c| f64::from(c.weakening.first_drop));
    "dieselMainCircuit.circuit.weakening.held" => |v| compound(v, |c| f64::from(c.weakening.held));
    "dieselMainCircuit.circuit.weakening.stage" => |v| compound(v, |c| f64::from(c.weakening.stage));
    "dieselMainCircuit.circuit.weakening.timer" => |v| compound(v, |c| c.weakening.timer);
    "dieselMainCircuit.excitation.emf" => |v| selective(v, |c| c.excitation.emf);
    "dieselMainCircuit.excitation.exciterVoltage" => |v| selective(v, |c| c.excitation.exciter_voltage);
    "dieselMainCircuit.excitation.fieldCurrent" => |v| selective(v, |c| c.excitation.field_current);
    "dieselMainCircuit.excitation.output" => |v| selective(v, |c| c.excitation.output);
    "dieselMainCircuit.motors.current" => |v| selective(v, |c| c.motors.current);
    "dieselMainCircuit.motors.generatorTemperature" => |v| selective(v, |c| c.motors.generator_temperature);
    "dieselMainCircuit.motors.temperatures.0" => |v|
        selective(v, |c| c.motors.temperatures.first().copied().unwrap_or_default());
    "dieselMainCircuit.motors.voltage" => |v| selective(v, |c| c.motors.voltage);
    "DirAbsolute" => |v| v.state.controllers.direction_absolute;
    "DirActive" => |v| v.state.controllers.direction;
    "eAngleValue" => |v| v.state.traction.crank_angle;
    "eim_localbrake" => |v| v.state.controllers.integrated.local_brake;
    "eimic" => |v| v.state.controllers.integrated.demand;
    "eimic_step_progress" => |v| v.state.controllers.integrated.step_progress;
    "eimicAnalog" => |v| v.state.controllers.integrated.analog;
    "eimicReal" => |v| v.state.controllers.integrated.effective;
    "eimicSpeedCtrlIntegral" => |v| v.state.controllers.speed_control.integral;
    "eimicSpeedCtrlValue" => |v| v.state.controllers.speed_control.limit;
    "EnginePower" => |v| v.state.traction.engine_power;
    "EngineVoltage" => |v| v.state.traction.engine_voltage;
    "enrot" => |v| v.state.traction.revolutions;
    "ft" => |v| v.state.traction.force;
    "FuseFlag" => |v| v.state.traction.fuse_blown;
    "Fw" => |v| v.state.traction.wheel_force;
    "Im" => |v| v.state.traction.motor_current;
    "Imax" => |v| v.state.traction.max_current;
    "inductionMotor.forceShare" => |v| motor(v, |m| m.force_share);
    "inductionMotor.inverterFrequency" => |v| motor(v, |m| m.switching_frequency);
    "inductionMotor.inverterRatio" => |v| motor(v, |m| m.inverter_ratio);
    "inductionMotor.inverters.0.Activate" => |v| inverter(v, 0, |i| f64::from(i.switched_on));
    "inductionMotor.inverters.0.Error" => |v| inverter(v, 0, |i| f64::from(i.error));
    "inductionMotor.inverters.0.Failure_Const" => |v| inverter(v, 0, |i| f64::from(i.failed));
    "inductionMotor.inverters.0.Failure_Drive" => |v| inverter(v, 0, |i| f64::from(i.fails_driving));
    "inductionMotor.inverters.0.IsActive" => |v| inverter(v, 0, |i| f64::from(i.active));
    "inductionMotor.inverters.0.Request" => |v| inverter(v, 0, |i| f64::from(i.request));
    "inductionMotor.inverters.1.Activate" => |v| inverter(v, 1, |i| f64::from(i.switched_on));
    "inductionMotor.inverters.1.Error" => |v| inverter(v, 1, |i| f64::from(i.error));
    "inductionMotor.inverters.1.Failure_Const" => |v| inverter(v, 1, |i| f64::from(i.failed));
    "inductionMotor.inverters.1.Failure_Drive" => |v| inverter(v, 1, |i| f64::from(i.fails_driving));
    "inductionMotor.inverters.1.IsActive" => |v| inverter(v, 1, |i| f64::from(i.active));
    "inductionMotor.inverters.1.Request" => |v| inverter(v, 1, |i| f64::from(i.request));
    "inductionMotor.state.absoluteMaxForce" => |v| motor(v, |m| m.state.absolute_max_force);
    "inductionMotor.state.criticalFrequency" => |v| motor(v, |m| m.state.critical_frequency);
    "inductionMotor.state.efficiency" => |v| motor(v, |m| m.state.efficiency);
    "inductionMotor.state.electricalPower" => |v| motor(v, |m| m.state.electrical_power);
    "inductionMotor.state.fieldCurrent" => |v| motor(v, |m| m.state.field_current);
    "inductionMotor.state.flux" => |v| motor(v, |m| m.state.flux);
    "inductionMotor.state.force" => |v| motor(v, |m| m.state.force);
    "inductionMotor.state.forceDemand" => |v| motor(v, |m| m.state.force_demand);
    "inductionMotor.state.fullForce" => |v| motor(v, |m| m.state.full_force);
    "inductionMotor.state.lineCurrent" => |v| motor(v, |m| m.state.line_current);
    "inductionMotor.state.linkVoltage" => |v| motor(v, |m| m.state.link_voltage);
    "inductionMotor.state.maxForce" => |v| motor(v, |m| m.state.max_force);
    "inductionMotor.state.mechanicalPower" => |v| motor(v, |m| m.state.mechanical_power);
    "inductionMotor.state.powerLimit" => |v| motor(v, |m| m.state.power_limit);
    "inductionMotor.state.slipFrequency" => |v| motor(v, |m| m.state.slip_frequency);
    "inductionMotor.state.slipShare" => |v| motor(v, |m| m.state.slip_share);
    "inductionMotor.state.supplyFrequency" => |v| motor(v, |m| m.state.supply_frequency);
    "inductionMotor.state.torque" => |v| motor(v, |m| m.state.torque);
    "inductionMotor.state.torqueCurrent" => |v| motor(v, |m| m.state.torque_current);
    "inductionMotor.state.voltage" => |v| motor(v, |m| m.state.voltage);
    "Itot" => |v| v.state.traction.total_current;
    "lineBreaker.closed" => |v| v.state.traction.main.line_breaker.closed;
    "lineBreaker.initCountdown" => |v| v.state.traction.main.line_breaker.init_countdown;
    "lineContactors.closed" => |v| v.state.traction.main.contactors.closed;
    "lineContactors.forcedOpen" => |v| v.state.traction.main.contactors.forced_open;
    "lineContactors.lastSwitchTime" => |v| v.state.traction.main.contactors.since_switch;
    "MainCtrlActualPos" => |v| v.state.controllers.main_actual;
    "mainCtrlPos" => |v| v.state.controllers.main;
    "motorDisconnector.on" => |v| v.state.controllers.disconnector.on;
    "motorMoment" => |v| v.state.traction.motor_moment;
    "Mw" => |v| v.state.traction.wheel_moment;
    "newSpeed" => |v| v.state.controllers.speed_control.new_speed;
    "protection.ground" => |v| v.state.traction.main.relays.ground_holds;
    "protection.noVoltage" => |v| v.state.traction.main.relays.undervoltage_holds;
    "protection.overvoltage" => |v| v.state.traction.main.relays.overvoltage_holds;
    "protection.pipeTripped" => |v| v.state.traction.main.relays.pipe_tripped;
    "protection.pressureSwitch" => |v| v.state.traction.main.relays.pressure_switch;
    "ResistorsFlag" => |v| v.state.traction.resistors_on;
    "RventRot" => |v| v.state.traction.resistor_fan_revolutions;
    "ScndCtrlActualPos" => |v| v.state.controllers.second_actual;
    "scndCtrlPos" => |v| v.state.controllers.second;
    "ShuntMode" => |v| v.state.controllers.shunt_mode;
    "ShuntModeAllow" => |v| v.state.controllers.shunt_mode_allowed;
    "shuntRelay.blocked" => |v| v.state.traction.shunt_current_relay.blocked;
    "shuntRelay.pending" => |v| v.state.traction.shunt_current_relay.pending;
    "shuntRelay.timer" => |v| v.state.traction.shunt_current_relay.timer;
    "shuntResistanceRelay.timer" => |v| v.state.traction.shunt_resistance_timer;
    "SpeedCtrlTimer" => |v| v.state.controllers.speed_control.timer;
    "SpeedCtrlUnit.BrakeIntervention" => |v| v.state.controllers.speed_control.brake_intervention;
    "SpeedCtrlUnit.BrakeInterventionBraking" => |v| v.state.controllers.speed_control.intervention_braking;
    "SpeedCtrlUnit.BrakeInterventionUnbraking" => |v|
        v.state.controllers.speed_control.intervention_releasing;
    "SpeedCtrlUnit.DesiredPower" => |v| v.state.controllers.speed_control.desired_power;
    "SpeedCtrlUnit.DesiredVelocity" => |v| v.state.controllers.speed_control.desired_speed;
    "SpeedCtrlUnit.IsActive" => |v| v.state.controllers.speed_control.active;
    "SpeedCtrlUnit.ManualStateOverride" => |v| v.state.controllers.speed_control.manual_override;
    "SpeedCtrlUnit.Parking" => |v| v.state.controllers.speed_control.parking;
    "SpeedCtrlUnit.Standby" => |v| v.state.controllers.speed_control.standby;
    "SpeedCtrlUnit.Start" => |v| v.state.controllers.speed_control.starting;
    "SpeedCtrlValue" => |v| v.state.controllers.speed_control.speed;
    "TotalCurrent" => |v| v.state.traction.line_current;
    "TUHEX_Active" => |v| v.state.traction.tuhex.active;
    "TUHEX_ResChange" => |v| v.state.traction.tuhex.resistors_change;
    "TUHEX_StageActual" => |v| v.state.traction.tuhex.stage;
    "TUHEX_Sum" => |v| v.state.traction.tuhex.sum;
    "Vadd" => |v| shared_with_diesels(v, if v.state.traction.induction.is_some() {
        v.state.traction.resistor_share
    } else {
        v.state.traction.brake_excitation
    });
    "Vhyp" => |v| shared_with_diesels(v, v.state.traction.overload_time);
    "wheelsetForceShared" => |v| v.state.traction.force_shares.given;
    "wheelsetForceShares.0" => |v| v.state.traction.force_shares.shares[0];
    "wheelsetForceShares.1" => |v| v.state.traction.force_shares.shares[1];
    "wheelsetForceShares.2" => |v| v.state.traction.force_shares.shares[2];
    "wheelsetForceShares.3" => |v| v.state.traction.force_shares.shares[3];
    "wheelsetForceShares.4" => |v| v.state.traction.force_shares.shares[4];
    "wheelsetForceShares.5" => |v| v.state.traction.force_shares.shares[5];
    "wheelsetForceShares.6" => |v| v.state.traction.force_shares.shares[6];
    "wheelsetForceShares.7" => |v| v.state.traction.force_shares.shares[7];
};

/// Of both ends.
pub const ENDS: &[Column] = places! { [End::Front, End::Rear]
    "MotorBlowers." ".is_active" => |v, end| v.state.traction.blowers[end].active;
    "MotorBlowers." ".is_disabled" => |v, end| v.state.traction.blowers[end].disabled;
    "MotorBlowers." ".is_enabled" => |v, end| v.state.traction.blowers[end].enabled;
    "MotorBlowers." ".revolutions" => |v, end| v.state.traction.blowers[end].revolutions;
    "MotorBlowers." ".stop_timer" => |v, end| v.state.traction.blowers[end].stop_timer;
};
