// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (the operations of physics::Vehicle)
//! Which function does which command.

use rsz_brakes::BrakeStatus;

use super::relay::{put_command, send_ctrl_to_next};
use super::run::run_command;
use super::{CommandError, CommandResult, PendingCommand, VehicleCommand};
use crate::air::{self, levers, load_setting};
use crate::body::{damage, sand};
use crate::collisions::repair;
use crate::couplers::coupling::{self, Joining};
use crate::couplers::damage::repair_coupler;
use crate::diesel::steam;
use crate::event::Event;
use crate::fleet::Turn;
use crate::types::LoadExchange;
use crate::{cab, collisions, controllers, diesel, doors, electrics, load, road, security, traction};

/// How many universal buttons a cab has, of the brake and of the relays.
const UNIVERSAL_BUTTONS: usize = 3;
/// No vehicle is put at a speed over this \[m/s\]: what comes over the network could be anything.
const HIGHEST_SPEED: f64 = 1000.0;
/// How many buttons the speed control has.
const SPEED_BUTTONS: usize = 10;

/// A number from outside, which has to be one.
fn finite(value: f64, what: &'static str) -> Result<f64, CommandError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(CommandError::OutOfRange(what.into()))
    }
}

/// The same in single precision.
fn finite32(value: f32, what: &'static str) -> Result<f32, CommandError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(CommandError::OutOfRange(what.into()))
    }
}

/// A part of the whole, 0 to 1.
fn share(value: f64, what: &'static str) -> Result<f64, CommandError> {
    if (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(CommandError::OutOfRange(what.into()))
    }
}

/// A number of a button or of a device.
fn index(value: u8, count: usize, what: &'static str) -> Result<usize, CommandError> {
    let index = usize::from(value);
    if index < count {
        Ok(index)
    } else {
        Err(CommandError::OutOfRange(what.into()))
    }
}

/// A setting. Whether it was another one before.
fn set<T: PartialEq>(field: &mut T, value: T) -> CommandResult {
    let changed = *field != value;
    *field = value;
    Ok(changed)
}

/// Does a command, in the turn of the vehicle it is for. Everything which comes from outside is checked here, so that the
/// functions behind get numbers they can work with.
pub(crate) fn execute(turn: &mut Turn<'_, '_>, command: VehicleCommand) -> CommandResult {
    use VehicleCommand as C;
    match command {
        // the controllers
        C::IncMainCtrl { speed } => controllers::inc_main_ctrl(turn, speed),
        C::DecMainCtrl { speed } => controllers::dec_main_ctrl(turn, speed),
        C::IncScndCtrl { speed } => controllers::inc_scnd_ctrl(turn, speed),
        C::DecScndCtrl { speed } => controllers::dec_scnd_ctrl(turn, speed),
        C::SetMainCtrlPos { position } => {
            if !(0..=turn.definition().fiz.control.main_positions.max(0)).contains(&position) {
                return Err(CommandError::OutOfRange(
                    "position of the master controller".into(),
                ));
            }
            set(&mut turn.state_mut().controllers.main, position)
        }
        C::SetScndCtrlPos { position } => {
            if !(0..=turn.definition().fiz.control.second_positions.max(0)).contains(&position) {
                return Err(CommandError::OutOfRange(
                    "position of the second controller".into(),
                ));
            }
            set(&mut turn.state_mut().controllers.second, position)
        }
        C::SetAnPos { position } => set(
            &mut turn.state_mut().controllers.analog,
            share(position, "analogue controller")?,
        ),
        C::SetEimicAnalog { position } => set(
            &mut turn.state_mut().controllers.integrated.analog,
            share(position, "analogue controller")?,
        ),
        C::ShuntMode { on } => set(&mut turn.state_mut().controllers.shunt_mode, on),
        C::AutoRelaySwitch { on } => controllers::auto_relay_switch(turn, on),
        C::SpeedCtrlSwitch { on } => controllers::speed_ctrl_switch(turn, on),
        C::SpeedCtrlButton { button } => {
            controllers::speed_ctrl_button(turn, index(button, SPEED_BUTTONS, "button of the speed control")?)
        }
        C::SpeedCtrlInc => controllers::speed_ctrl_inc(turn),
        C::SpeedCtrlDec => controllers::speed_ctrl_dec(turn),
        C::SpeedCtrlPowerInc => controllers::speed_ctrl_power_inc(turn),
        C::SpeedCtrlPowerDec => controllers::speed_ctrl_power_dec(turn),
        C::DirectionForward => cab::direction_forward(turn),
        C::DirectionBackward => cab::direction_backward(turn),

        // the traction circuit
        C::CurrentSwitch { on } => traction::current_switch(turn, on),
        C::MaxCurrentSwitch { on, scope } => traction::max_current_switch(turn, on, scope),
        C::MinCurrentSwitch { on } => traction::min_current_switch(turn, on),
        C::FuseOn { scope } => traction::fuse_on(turn, scope),
        C::RelayReset { relays, scope } => traction::relay_reset(turn, relays, scope),
        C::UniversalResetButton { button, scope } => {
            traction::universal_reset_button(turn, index(button, UNIVERSAL_BUTTONS, "reset button")?, scope)
        }
        C::CutOffEngine => traction::cut_off_engine(turn),
        C::ForceLineContactorsOpen { on } => {
            set(&mut turn.state_mut().traction.main.contactors.forced_open, on)
        }
        C::EmergencyMotorsSwitch { on } => traction::emergency_motors_switch(turn, on),
        C::TractionModeSwitch { mode, scope } => traction::traction_mode_switch(turn, mode, scope),
        C::DynamicBrakeSwitch { on } => traction::dynamic_brake_switch(turn, on),
        C::IncDynamicBrakeLevel { speed } => {
            traction::inc_dynamic_brake_level(turn, finite32(speed, "speed of the controller")?)
        }
        C::DecDynamicBrakeLevel { speed } => {
            traction::dec_dynamic_brake_level(turn, finite32(speed, "speed of the controller")?)
        }
        C::DynamicBrakeLevelSet { position } => {
            traction::dynamic_brake_level_set(turn, finite(position, "position of the dynamic brake")?)
        }
        C::MotorBlowersSwitch { on, end, scope } => traction::motor_blowers_switch(turn, on, end, scope),
        C::MotorBlowersSwitchOff { on, end, scope } => {
            traction::motor_blowers_switch_off(turn, on, end, scope)
        }
        C::SetRVentForceOn { on } => set(&mut turn.state_mut().traction.resistor_fans_forced, on),
        C::SwitchInverter { index: number, on } => {
            let count = turn
                .state()
                .traction
                .induction
                .as_ref()
                .map_or(0, |drive| drive.inverters.len());
            traction::switch_inverter(turn, index(number, count, "inverter")?, on)
        }

        // the electrics
        C::BatterySwitch { on, scope } => electrics::battery_switch(turn, on, scope),
        C::MainSwitch { on, scope } => electrics::main_switch(turn, on, scope),
        C::ConverterSwitch { on, scope } => electrics::converter_switch(turn, on, scope),
        C::ConverterLocalSwitch { on } => set(&mut turn.state_mut().electrics.converter.allowed_locally, on),
        C::ConverterOverload => set(&mut turn.state_mut().electrics.converter.overloaded, true),
        C::HeatingSwitch { on, scope } => electrics::heating_switch(turn, on, scope),
        C::AllowHeating { on } => set(&mut turn.state_mut().electrics.heating.allowed, on),
        C::GensetSwitch { on, scope } => electrics::genset_switch(turn, on, scope),
        C::GensetFuel { litres } => electrics::genset_fuel(turn, finite(litres, "fuel")?),
        C::OperatePantographValve {
            end,
            operation,
            scope,
        } => electrics::operate_pantograph_valve(turn, end, operation, scope),
        C::OperatePantographsValve { operation, scope } => {
            electrics::operate_pantographs_valve(turn, operation, scope)
        }
        C::DropAllPantographs { on, scope } => electrics::drop_all_pantographs(turn, on, scope),
        C::PantographCompressorSwitch { on } => set(
            &mut turn.state_mut().electrics.pantograph_air.compressor_running,
            on,
        ),
        C::PantographsToMainReservoir { on } => set(
            &mut turn.state_mut().electrics.pantograph_air.connected_to_main,
            on,
        ),
        C::SetPantographPreset { end, preset } => {
            let presets = &turn.definition().fiz.control.switches.pantograph_presets;
            let given = usize::try_from(preset).is_ok_and(|preset| preset < presets.chars().count());
            if !given {
                return Err(CommandError::OutOfRange("preset of the pantographs".into()));
            }
            set(
                &mut turn.state_mut().electrics.pantograph_circuit.presets[end],
                preset,
            )
        }
        C::CompartmentLightsSwitch { on, scope } => electrics::compartment_lights_switch(turn, on, scope),
        C::CompartmentLightsSwitchOff { on, scope } => {
            electrics::compartment_lights_switch_off(turn, on, scope)
        }
        C::SetLightsPos { position } => set(&mut turn.state_mut().electrics.lights.position, position),
        C::SetLitLights { end, lamps } => set(&mut turn.state_mut().electrics.lights.lit[end], lamps),
        C::StepDimmerPosition { step } => electrics::step_dimmer_position(turn, step),
        C::SetDimmerPosition { position } => set(&mut turn.state_mut().electrics.lights.dimmer, position),

        // the diesel engine and the steam locomotive
        C::FuelPumpSwitch { on, scope } => diesel::fuel_pump_switch(turn, on, scope),
        C::FuelPumpSwitchOff { on, scope } => diesel::fuel_pump_switch_off(turn, on, scope),
        C::OilPumpSwitch { on, scope } => diesel::oil_pump_switch(turn, on, scope),
        C::OilPumpSwitchOff { on, scope } => diesel::oil_pump_switch_off(turn, on, scope),
        C::WaterPumpBreakerSwitch { on, scope } => diesel::water_pump_breaker_switch(turn, on, scope),
        C::WaterPumpSwitch { on, scope } => diesel::water_pump_switch(turn, on, scope),
        C::WaterPumpSwitchOff { on, scope } => diesel::water_pump_switch_off(turn, on, scope),
        C::WaterHeaterBreakerSwitch { on, scope } => diesel::water_heater_breaker_switch(turn, on, scope),
        C::WaterHeaterSwitch { on, scope } => diesel::water_heater_switch(turn, on, scope),
        C::WaterCircuitsLinkSwitch { on, scope } => diesel::water_circuits_link_switch(turn, on, scope),
        C::CoolingSwitch { which, on } => diesel::cooling_switch(turn, which, on),
        C::EmergencyExcitationSwitch { on } => diesel::emergency_excitation_switch(turn, on),
        C::DieselHeatSet { value } => diesel::heat_set(turn, finite32(value, "warmth of the engine")?),
        C::SteamControls(controls) => {
            let own = turn.own();
            Ok(steam::levers::set_levers(own.definition, own.state, &controls))
        }
        C::SteamLever { lever, value } => {
            let value = finite(value, "lever of the steam locomotive")?;
            let own = turn.own();
            Ok(steam::levers::move_lever(own.definition, own.state, lever, value))
        }
        C::SteamFireman { on } => match &mut turn.state_mut().diesel.steam {
            Some(steam) => set(&mut steam.fireman, on),
            None => Ok(false),
        },
        C::SteamStores { water, coal, sand } => {
            let water = finite(water, "water of the tender")?;
            let (coal, sand) = (finite(coal, "coal of the tender")?, finite(sand, "sand")?);
            Ok(steam::set_stores(turn, water, coal, sand))
        }

        // the air and the brakes
        C::BrakeLevelSet { position } => {
            air::brake_level_set(turn, finite(position, "position of the brake")?)
        }
        C::BrakeLevelAdd { delta } => air::brake_level_add(turn, finite(delta, "movement of the brake")?),
        C::SetHandleCapPosition { position } => {
            let position = finite(position, "position of the cap")?.clamp(-1.5, 2.0);
            set(&mut turn.state_mut().air.brakes.levers.handle_cap, position)
        }
        C::IncLocalBrakeLevel { speed } => {
            air::inc_local_brake_level(turn, finite32(speed, "speed of the independent brake")?)
        }
        C::DecLocalBrakeLevel { speed } => {
            air::dec_local_brake_level(turn, finite32(speed, "speed of the independent brake")?)
        }
        C::SetIndependentPosition { position } => set(
            &mut turn.state_mut().air.brakes.levers.independent,
            share(position, "independent brake")?,
        ),
        C::IncManualBrakeLevel { speed } => Ok(levers::inc_manual_brake_level(turn, speed)),
        C::DecManualBrakeLevel { speed } => Ok(levers::dec_manual_brake_level(turn, speed)),
        C::BrakeReleaser { on } => air::brake_releaser(turn, on),
        C::BrakeDelaySwitch { setting } => air::brake_delay_switch(turn, setting),
        C::IncBrakeMult => {
            let own = turn.own();
            Ok(load_setting::inc_brake_mult(own.definition, own.state))
        }
        C::DecBrakeMult => {
            let own = turn.own();
            Ok(load_setting::dec_brake_mult(own.definition, own.state))
        }
        C::SetBrakeOperatingMode { mode } => set(&mut turn.state_mut().air.brakes.operating_mode, mode),
        C::CutOutBrake { on, by_inspector } => {
            let brakes = &mut turn.state_mut().air.brakes;
            let changed = brakes.distributor.base().status.contains(BrakeStatus::CUT_OUT) != on;
            if on {
                // the distributor, cut off the brake pipe, has no air left to brake with and lets the cylinders go
                brakes.distributor.empty();
            }
            brakes.distributor.base_mut().status.set(BrakeStatus::CUT_OUT, on);
            brakes.cut_out_by_inspector = on && by_inspector;
            Ok(changed)
        }
        C::ClaimBrakeCutOut => set(&mut turn.state_mut().air.brakes.cut_out_by_inspector, false),
        C::EpFuseSwitch { on } => air::ep_fuse_switch(turn, on),
        C::SwitchEpBrake { on } => air::switch_ep_brake(turn, on),
        C::UniversalBrakeButton { button, on } => {
            air::universal_brake_button(turn, index(button, UNIVERSAL_BUTTONS, "button of the brake")?, on)
        }
        C::AntiSlippingButton => air::anti_slipping_button(turn),
        C::AlarmChainSwitch { on } => air::alarm_chain_switch(turn, on),
        C::SpringBrakeActivate { on } => air::spring_brake_activate(turn, on),
        C::SpringBrakeShutOff { on } => air::spring_brake_shut_off(turn, on),
        C::SpringBrakeRelease => air::spring_brake_release(turn),
        C::ReleaseSpringBrake => set(&mut turn.state_mut().air.brakes.spring.activate, false),
        C::FillMainReservoir { pressure } => {
            let volume = turn.definition().fiz.air.main_reservoir_volume;
            let pressure = finite(pressure, "pressure of the reservoir")?.clamp(0.0, 20.0);
            set(
                &mut turn.state_mut().air.supply.compressed_volume,
                pressure * volume,
            )
        }
        C::CompressorSwitch { on, scope } => air::compressor_switch(turn, on, scope),
        C::CompressorLocalSwitch { on } => {
            set(&mut turn.state_mut().air.supply.compressor.allowed_locally, on)
        }
        C::ChangeCompressorPreset { change, scope } => air::change_compressor_preset(turn, change, scope),
        C::SetEquivalentPipePressure { pressure } => {
            let pressure = finite(pressure, "pressure of the pipe")?;
            set(
                &mut turn.state_mut().air.brakes.equivalent_pipe_pressure,
                pressure,
            )
        }
        C::ResetPipeStabiliser => set(&mut turn.state_mut().air.brakes.stabiliser_speed, 0.0),

        // the body
        C::SandboxManual { on, scope } => Ok(sand::sandbox_manual(turn, on, scope)),
        C::Sandbox { on, scope } => Ok(sand::sandbox(turn, on, scope)),
        C::SandboxAutoAllow { on } => Ok(sand::sandbox_auto_allow(turn, on)),
        C::SetEquipmentFaults { faults } => {
            let changed = turn.state().body.faults != faults;
            damage::set_equipment_faults(turn, faults);
            Ok(changed)
        }
        C::SetTruckHunting { on } => set(&mut turn.state_mut().body.wheels.hunting, on),
        C::SetVelocity { velocity } => {
            if finite(velocity, "speed")?.abs() > HIGHEST_SPEED {
                return Err(CommandError::OutOfRange("speed".into()));
            }
            set(&mut turn.state_mut().body.velocity, velocity)
        }
        C::RepairDamage => {
            repair::repair_damage(turn);
            Ok(true)
        }

        // the couplers
        C::Attach {
            end,
            other,
            other_end,
            couplings,
            enforce,
            audible,
        } => {
            let joining = Joining {
                end,
                other,
                other_end,
                couplings,
                enforce,
                audible,
            };
            if other == turn.id() || turn.other(other).is_none() {
                return Err(CommandError::NoVehicle(other));
            }
            Ok(coupling::attach(turn, &joining))
        }
        C::Dettach { end } => Ok(coupling::detach(turn, end)),
        C::AutomaticCoupling { end, allowed } => {
            set(&mut turn.state_mut().couplers[end].automatic_allowed, allowed)
        }
        C::RepairCoupler { end } => Ok(repair_coupler(turn, end)),
        C::SetAdapter { end, adapter } => {
            if let Some(adapter) = &adapter {
                finite(adapter.length, "length of the adapter")?;
                finite(adapter.height, "height of the adapter")?;
            }
            Ok(coupling::set_adapter(turn, end, adapter))
        }

        // the doors and the load
        C::PermitDoors { side, on, scope } => doors::permit_doors(turn, side, on, scope),
        C::ChangeDoorPermitPreset { change, scope } => doors::change_door_permit_preset(turn, change, scope),
        C::PermitDoorStep { on, scope } => doors::permit_door_step(turn, on, scope),
        C::ChangeDoorControlMode { on, scope } => doors::change_door_control_mode(turn, on, scope),
        C::OperateDoors { side, open, scope } => doors::operate_doors(turn, side, open, scope),
        C::LockDoors { on, scope } => doors::lock_doors(turn, on, scope),
        C::SignalDeparture { on, scope } => doors::signal_departure(turn, on, scope),
        C::AssignLoad { name, amount } => Ok(load::assign_load(turn, &name, finite32(amount, "load")?)),
        C::LoadStep { amount } => load_step(turn, amount, true),
        C::UnloadStep { amount } => load_step(turn, amount, false),
        C::FinishLoadExchange => {
            turn.state_mut().load.exchange = LoadExchange::FINISHED;
            turn.emit(Event::LoadExchanged);
            Ok(true)
        }
        C::AcknowledgeLoadExchange => {
            // the exchange itself goes on
            let exchange = &mut turn.state_mut().load.exchange;
            let was = exchange.has(LoadExchange::FINISHED);
            exchange.remove(LoadExchange::FINISHED);
            Ok(was)
        }

        // the cab
        C::CabActivisation { enforce } => cab::cab_activisation(turn, enforce),
        C::CabDeactivisation { enforce } => cab::cab_deactivisation(turn, enforce),
        C::CabActivisationAuto { enforce } => cab::cab_activisation_auto(turn, enforce),
        C::CabDeactivisationAuto { enforce } => cab::cab_deactivisation_auto(turn, enforce),
        C::ChangeCab { direction } => cab::change_cab(turn, direction.signum()),
        C::SetCabOccupied { cab } => set(&mut turn.state_mut().cab.occupied, cab.signum()),
        C::PulleeModeSwitch { on } => cab::pullee_mode_switch(turn, on),
        C::SetWarningSignal { horns } => set(&mut turn.state_mut().cab.horns, horns),
        C::SetRadio { on } => set(&mut turn.state_mut().cab.radio, on),
        C::SetRadioFuse { on } => set(&mut turn.state_mut().cab.radio_fuse, on),
        C::SetSignalling { on } => set(&mut turn.state_mut().cab.brake_signalling, on),
        C::SetMirrorForbidden { on } => set(&mut turn.state_mut().cab.mirrors_forbidden, on),
        C::StepWiperSelector { wiper, step } => {
            let wiper = wiper
                .map(|wiper| index(wiper, cab::state::WIPER_SWITCHES, "wiper"))
                .transpose()?;
            cab::step_wiper_selector(turn, wiper, step)
        }
        C::ToggleWiperCutOff { wiper } => {
            cab::toggle_wiper_cut_off(turn, index(wiper, cab::state::WIPER_SWITCHES, "wiper")?)
        }
        C::HoldWiperHandle { wiper, held } => {
            cab::hold_wiper_handle(turn, index(wiper, cab::state::WIPER_SWITCHES, "wiper")?, held)
        }
        C::DragWiperHandle { wiper, position } => {
            let position = position
                .map(|position| finite(position, "position of the handle"))
                .transpose()?;
            cab::drag_wiper_handle(turn, index(wiper, cab::state::WIPER_SWITCHES, "wiper")?, position)
        }
        C::SetWiperReducer { wiper, setting } => {
            let setting = finite(setting, "setting of the reducer")?;
            cab::set_wiper_reducer(turn, index(wiper, cab::state::WIPER_SWITCHES, "wiper")?, setting)
        }
        C::SetOdometer(odometer) => {
            for km in [odometer.km, odometer.start, odometer.guess] {
                finite(km, "distance of the odometer")?;
            }
            set(&mut turn.state_mut().cab.odometer, *odometer)
        }
        C::ShowOdometer => set(&mut turn.state_mut().cab.odometer.shown, true),

        // the protection
        C::AtpRead(telegram) => security::atp_read(turn, &telegram),
        C::AtpRadio(message) => security::atp_radio(turn, &message),
        C::AtpDmi(request) => security::atp_dmi(turn, &request),
        C::AtpPersonDriving { person } => set(&mut turn.state_mut().security.person_driving, person),
        C::SecurityAcknowledgePress => security::acknowledge(turn, true),
        C::SecurityAcknowledgeRelease => security::acknowledge(turn, false),
        C::CabSignalReset => security::cab_signal_reset(turn),
        C::SecuritySystemReset => security::security_system_reset(turn),
        C::ShpEvent => security::shp_event(turn),
        C::SetCabSignalLock { on } => security::set_cab_signal_lock(turn, on),
        C::RadiostopSwitch { on } => security::radiostop_switch(turn, on),

        // collisions and derailments
        C::Derail { reason } => {
            collisions::derail(turn, reason);
            Ok(turn.state().body.damage.has(crate::types::Damage::DERAILED))
        }
        C::DerailFlank {
            side,
            acceleration,
            why,
        } => collisions::derail_flank(turn, side.signum(), finite(acceleration, "acceleration")?, &why),
        C::DerailAtSwitch { side, reason, why } => {
            collisions::derail_at_switch(turn, side.signum(), reason, &why)
        }
        C::DerailForked { side, why } => collisions::derail_forked(turn, side.signum(), &why),
        C::PullOff {
            side,
            acceleration,
            why,
        } => collisions::pull_off(turn, side.signum(), finite(acceleration, "acceleration")?, &why),
        C::WreckOnRoad { why } => collisions::wreck_on_road(turn, &why),
        C::CrushEnd { end, depth, why } => {
            collisions::crush_end(turn, end, finite(depth, "depth of the crush")?, &why)
        }
        C::Rerail => {
            repair::rerail(turn);
            Ok(true)
        }

        // road vehicles
        C::SetRoadSimple { on } => road::set_road_simple(turn, on),
        C::SetRoadDemand { demand, way } => road::set_road_demand(turn, demand, way.signum()),

        // the control cable
        C::PutCommand {
            text,
            value1,
            value2,
            location,
        } => {
            let (value1, value2) = (finite(value1, "first value")?, finite(value2, "second value")?);
            if !location.is_finite() {
                return Err(CommandError::OutOfRange("location of the event".into()));
            }
            put_command(turn, &text, value1, value2, location);
            Ok(turn.state().pending_command.command.is_some())
        }
        C::ClearPendingCommand => set(&mut turn.state_mut().pending_command, PendingCommand::default()),
        C::SendCtrlToNext {
            command,
            value,
            direction,
            couplings,
        } => {
            let (value, direction) = (finite(value, "value")?, finite(direction, "direction")?);
            Ok(send_ctrl_to_next(turn, command, value, direction, couplings))
        }
        C::RunCommand {
            command,
            value1,
            value2,
            couplings,
            argument,
        } => {
            let (value1, value2) = (finite(value1, "first value")?, finite(value2, "second value")?);
            Ok(run_command(turn, command, value1, value2, couplings, &argument))
        }
    }
}

fn load_step(turn: &mut Turn<'_, '_>, amount: f32, loading: bool) -> CommandResult {
    let amount = finite32(amount, "load")?;
    if amount < 0.0 {
        return Err(CommandError::OutOfRange("load".into()));
    }
    let own = turn.own();
    load::exchange_step(own.definition, own.state, own.settings, amount, loading);
    Ok(true)
}
