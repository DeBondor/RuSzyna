// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/components/securitysystem.cpp, physics/vehicle.h
//! What the driver works: `Cntrl.` without the brakes, `UCList:`, `SpeedControl:`, `Security:`, `Switches:`, `AI:` and
//! `TurboPos:`.

use super::FizDef;
use super::body::TrainKind;
use super::brakes;
use super::line::Line;
use super::tables::Row;
use super::types::Start;
use crate::macros::{data, words};

words! {
    /// What blows a horn.
    pub enum HornSupply {
        /// Compressed air.
        Pneumatic "Pneumatic",
        /// Electricity.
        Electric "Electric",
    }

    /// What else the line contactors need to close.
    pub enum LineContactorsInterlock {
        /// Nothing.
        None,
        /// The converter running.
        Converter "Converter",
        /// The blowers of the motors running.
        MotorBlowers "MotorBlowers",
    }

    /// The relay which moves the controller up by itself.
    pub enum AutoRelay {
        /// None.
        None "no",
        /// It always works.
        Always "yes",
        /// The driver can switch it off.
        Optional "optional",
    }

    /// The kind of the master controller of a vehicle with induction motors.
    pub enum EimController {
        /// The position itself is the demand.
        Direct,
        /// The positions move the demand at a steady pace.
        Pace,
        /// That of the Elf: the positions move the demand towards the full brake, nothing or the full drive.
        Elf,
        /// By the positions of `UCList:`.
        List,
    }

    /// How the first position of `UCList:` is the emergency brake.
    pub enum UniversalEmergency {
        /// It isn't.
        None,
        /// It empties the brake pipe.
        BrakePipe "BrakePipe",
        /// The brakes of the unit brake with all they have, the brake pipe charged.
        Blending "Blending",
    }
}

data! {
    /// The controllers and the switches of the desk.
    pub struct Control {
        /// The highest speed on the dial of the tachometer [km/h].
        pub max_tacho_speed: f64,
        /// What blows the horns.
        pub horn: HornSupply,
        /// What blows the third horn.
        pub horn3: HornSupply,
        /// The last position of the master controller.
        pub main_positions: i32,
        /// The last position of the second controller.
        pub second_positions: i32,
        /// The second controller is a part of the main one.
        pub second_in_main: bool,
        /// The last position of the master controller at which the reverser can be moved.
        pub max_direction_change_position: i32,
        /// The relay which moves the controller up by itself.
        pub auto_relay: AutoRelay,
        /// The switch of the relay stops the field shunting only.
        pub field_shunt_switch: bool,
        /// The first position of the master controller on which the driver's button shunts the field of a diesel-electric, as on the
        /// SM42; 0, there is no such button (`ShuntButtonFirst` of `Engine:`, pull request 1157).
        pub shunt_button_first: i32,
        /// The last one (`ShuntButtonLast`).
        pub shunt_button_last: i32,
        /// Both controllers move together.
        pub coupled: bool,
        /// The contactors are worked by a camshaft.
        pub camshaft: bool,
        /// The kind of the controller of a vehicle with induction motors.
        pub eim_controller: EimController,
        /// The controller has a second zero for the drive and the brake.
        pub eim_additional_zeros: bool,
        /// The controller has a position of the emergency brake.
        pub eim_emergency: bool,
        /// The controller of the Elf has a position of the emergency brake under its position 0.
        pub eim_main_emergency: bool,
        /// The field can be shunted with the motors in series.
        pub shunt_in_series: bool,
        /// The field can be shunted only on positions without resistors.
        pub shunt_resistive_lock: bool,
        /// The delay of the first position [s].
        pub initial_delay: f64,
        /// The delay of a position on the way up [s].
        pub delay: f64,
        /// The delay of a position on the way down [s].
        pub down_delay: f64,
        /// The motors go over from series without opening their circuit.
        pub fast_serial_circuit: bool,
        /// How many parallel branches of motors there can be at most in driving backwards.
        pub backwards_branches: i32 = 1,
        /// The cab is activated by itself on moving to it.
        pub automatic_cab_activation: bool = true,
        /// What happens on leaving a cab, the sum of: 1 emergency brake, 2 mirrors, 4 pantographs up, 8 red markers, 16
        /// permit of the doors, 32 spring brake on, 64 spring brake off, 128 reverser to neutral.
        pub inactive_cab: i32,
        /// The state of the direction isn't shown while moving.
        pub hide_direction_when_moving: bool,
        /// The speed from which it isn't shown [km/h].
        pub hide_direction_speed: f64 = 1.0,
        /// The distance counter needs its button pressed twice.
        pub distance_counter_double_press: bool,
        /// How soon the second press has to follow [s].
        pub distance_counter_period: f64 = 1.0,
        /// The starting of the devices.
        pub starts: Starts,
        /// The universal controller, `UCList:`.
        pub universal: UniversalController,
        /// The cruise control.
        pub speed_control: SpeedControl,
        /// The vigilance device and the train protection.
        pub security: Security,
        /// `Switches:`
        pub switches: Switches,
        /// The hints for the driver of the computer.
        pub ai: AiHints,
        /// The position of the controller from which the turbocharger sounds.
        pub turbo_position: i32,
    }

    /// How the devices start, and their relays.
    pub struct Starts {
        /// The main circuit breaker.
        pub line_breaker: Start = Start::Manual,
        /// How long the main circuit initialises after it gets its power, before the breaker can close [s].
        pub line_breaker_init_time: f64,
        /// The pantographs can be raised only with the breaker closed.
        pub pantographs_require_line_breaker: bool,
        /// A brake pipe pressure at which an emergency brake opens the breaker under power [bar]; 0, none.
        pub emergency_brake_main_off: f64,
        /// The battery.
        pub battery: Start = Start::Manual,
        /// The switch of the battery is a single button.
        pub battery_button_impulse: bool,
        /// The button of the battery has to be held.
        pub battery_button_held: bool,
        /// For how long [s].
        pub battery_button_hold_time: f32 = 1.0,
        /// The converter.
        pub converter: Start = Start::Manual,
        /// The delay of the converter [s].
        pub converter_delay: f32,
        /// The overload relay of the converter drops out with the breaker open.
        pub converter_overload_with_line_breaker: bool,
        /// The overload relay of the converter.
        pub converter_overload_relay: Start = Start::Manual,
        /// The compressor of the pantographs.
        pub pantograph_compressor: Start = Start::Manual,
        /// The valve of that compressor turns by itself.
        pub pantograph_auto_valve: bool,
        /// The main valve of the pantographs.
        pub pantograph_ep_valve: Valve,
        /// The valve of each pantograph.
        pub pantograph_valve: Valve,
        /// The fuel pump.
        pub fuel_pump: Start = Start::Manual,
        /// The oil pump.
        pub oil_pump: Start = Start::Manual,
        /// The genset.
        pub genset: Start = Start::Manual,
        /// The water pump.
        pub water_pump: Start = Start::Manual,
        /// The blowers of the motors.
        pub motor_blowers: Start = Start::Manual,
        /// What else the line contactors need to close.
        pub line_contactors_interlock: LineContactorsInterlock,
        /// The pressure of the main reservoir at which the louvres of the blowers open [bar].
        pub louvres_pressure: f64 = 5.0,
        /// The lights of the compartments.
        pub compartment_lights: Start = Start::Manual,
        /// The ground relay.
        pub ground_relay: Start = Start::Manual,
    }

    /// An electropneumatic valve.
    pub struct Valve {
        /// How it is opened.
        pub start: Start = Start::Manual,
        /// It needs electricity.
        pub solenoid: bool = true,
        /// A spring closes it.
        pub spring: bool = true,
    }

    /// The controller of the positions of `UCList:`.
    pub struct UniversalController {
        /// The last position, as given by `Size`.
        pub size: i32,
        /// It works the train brake too.
        pub integrated_brake: bool,
        /// It works the brake of the vehicle too.
        pub integrated_local_brake: bool,
        /// It works the pneumatic brake too.
        pub integrated_pneumatic_brake: bool,
        /// The step the demand moves by; 0, it moves smoothly.
        pub step: f64,
        /// The position 0 is the emergency brake.
        pub emergency: UniversalEmergency,
        /// The position without power, for [`EimController::List`].
        pub no_power_position: i32,
        /// The positions from 0 on; one which isn't there is all zeros.
        pub positions: Vec<UniversalPosition>,
    }

    /// A position of the universal controller.
    pub struct UniversalPosition {
        /// What it does.
        pub mode: i32,
        /// The least demand.
        pub min: f64,
        /// The most demand.
        pub max: f64,
        /// The demand it goes to.
        pub target: f64,
        /// How fast the demand grows [1/s].
        pub speed_up: f64,
        /// How fast the demand falls [1/s].
        pub speed_down: f64,
        /// The position it springs back to.
        pub return_position: i32,
        /// The next position of a fast move up.
        pub next_fast: i32,
        /// The next position of a fast move down.
        pub previous_fast: i32,
    }

    /// The cruise control.
    pub struct SpeedControl {
        /// The vehicle has it.
        pub present: bool,
        /// It starts this long after a speed is chosen [s].
        pub delay: f64 = 2.0,
        /// The buttons change the speed by the time they are held.
        pub by_time: bool,
        /// What switches it off by itself; 1, moving the controller.
        pub auto_off: i32,
        /// The speeds of the buttons [km/h].
        pub buttons: [f64; 10] = [30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0, 120.0],
        /// It works over the setting of the controller.
        pub manual_override: bool = true,
        /// It brakes too.
        pub brake_intervention: bool,
        /// The power it starts with.
        pub initial_power: f64 = 1.0,
        /// The speed from which it may take the full power [km/h].
        pub full_power_velocity: f64 = -1.0,
        /// The speed from which it works [km/h].
        pub start_velocity: f64 = -1.0,
        /// The step of the speed [km/h].
        pub velocity_step: f64 = 5.0,
        /// The step of the power.
        pub power_step: f64 = 0.1,
        /// The least power.
        pub min_power: f64,
        /// The most power.
        pub max_power: f64 = 1.0,
        /// The least speed it can be set to [km/h].
        pub min_velocity: f64,
        /// The highest speed it can be set to [km/h].
        pub max_velocity: f64 = 120.0,
        /// What it adds to the speed it holds [km/h].
        pub offset: f64 = -0.5,
        /// The proportional gain of the drive.
        pub gain_p_drive: f64 = 0.5,
        /// The proportional gain of the brake.
        pub gain_p_brake: f64 = 0.5,
        /// The integral gain of the drive.
        pub gain_i_drive: f64,
        /// The integral gain of the brake.
        pub gain_i_brake: f64,
        /// The speed up to which it brakes [km/h].
        pub brake_intervention_velocity: f64 = 30.0,
        /// How fast the power may grow.
        pub power_up_speed: f64 = 1000.0,
        /// How fast the power may fall.
        pub power_down_speed: f64 = 1000.0,
    }

    /// The vigilance device, the cab signal and the train protection.
    pub struct Security {
        /// The section is there.
        pub given: bool,
        /// The vehicle has the vigilance device.
        pub vigilance: bool,
        /// The vehicle has the cab signal.
        pub cab_signal: bool,
        /// The vigilance device is a pedal to be held, and let go now and then.
        pub sifa: bool,
        /// The vigilance device is one held pressed: let go with the reverser out of neutral, it brakes, as that of the SM42. In REF
        /// `Passive` was no device; this is from the newer MaSzyna (pull request 1157).
        pub passive: bool,
        /// The cab signal is acknowledged by a button of its own.
        pub separate_acknowledge: bool,
        /// The vehicle can be stopped by radio.
        pub radio_stop: bool,
        /// The time without the button pressed until the lamp comes on [s].
        pub aware_delay: f64 = 30.0,
        /// The speed over which the vigilance device works [km/h].
        pub aware_min_speed: f64,
        /// From the lamp to the sound [s].
        pub sound_delay: f64 = 5.0,
        /// From the sound to the emergency brake [s].
        pub emergency_brake_delay: f64 = 5.0,
        /// How long the button may be held [s].
        pub max_hold_time: f64 = 1.5,
        /// Where the magnet is from the middle of the vehicle [m].
        pub magnet_location: f64,
        /// It works only with a cab active.
        pub cab_dependent: bool,
        /// The shunt mode switches the vigilance device off.
        pub off_in_shunt_mode: bool,
        /// Standing in neutral it resets itself every so often [s]; 0, it doesn't.
        pub stand_delay: f64,
        /// The speed under which it counts as standing [km/h].
        pub stand_max_speed: f64,
        /// The horns which sound in an emergency brake while moving, the sum of 1 and 2 for the low and the high one, 4 for the third.
        pub emergency_brake_horns: i32,
        /// The vehicle has the ETCS of level 1.
        pub etcs_level1: bool,
        /// The vehicle has the ETCS of level 2.
        pub etcs_level2: bool,
        /// From the brake of the ETCS to the traction gone [s].
        pub etcs_traction_cut_off: f64 = 1.0,
        /// The vehicle lowers the pantographs before the sections without power the ETCS tells it of, and raises them after.
        pub etcs_train_interface: bool,
    }

    /// The kinds of the switches of the desk.
    pub struct Switches {
        /// Of the pantographs, in lower case; `impulse` springs back.
        pub pantograph: String,
        /// Of the converter, in lower case.
        pub converter: String,
        /// Of the line contactors, in lower case.
        pub line_contactors: String,
        /// The relays each of the universal reset buttons resets, the sum of: 1 ground of the main circuit, 2 ground of the
        /// auxiliary one, 4 overload of the motors, 8 overload of the converter, 16 of the second converter, 32 of the
        /// ventilators, 64 of the heating, 128 of the electrodynamic brake.
        pub reset_buttons: [i32; 3],
        /// The dimmer of the headlights has the positions of `DimmerList:`.
        pub modern_dimmer: bool,
        /// The setups of the pantographs the selector goes through, each a character: 0 none, 1 front, 2 rear, 3 both.
        pub pantograph_presets: String = "0132".to_owned(),
    }

    /// Hints for the driver of the computer.
    pub struct AiHints {
        /// The pantographs to raise: 0 as it thinks, 1 front, 2 rear, 3 both.
        pub pantographs: i32,
        /// The same for shunting.
        pub shunting_pantographs: i32,
        /// The computer may change between the wire and the genset by itself; of use only with a genset.
        pub genset_takeover: bool,
        /// Both pantographs go up standing for long.
        pub pantographs_up_if_idle: bool = true,
        /// The deceleration it takes off with the brake of the vehicle.
        pub local_brake_factor: f64 = 1.05,
    }
}

impl Control {
    /// How many positions of the emergency brake the controller has under its position 0.
    pub fn eim_emergency_positions(&self) -> i32 {
        i32::from(self.eim_controller == EimController::Elf && self.eim_main_emergency)
    }

    /// How many positions of the emergency brake the controller of `UCList:` has: its first one, or none.
    pub fn universal_emergency_positions(&self) -> i32 {
        i32::from(
            self.eim_controller == EimController::List
                && self.universal.emergency != UniversalEmergency::None,
        )
    }
}

/// `Cntrl.`
pub(super) fn control(def: &mut FizDef, line: &Line) {
    brakes::control(def, line);
    controllers(&mut def.control, line);
    starts(def, line);
}

fn controllers(control: &mut Control, line: &Line) {
    line.set(&mut control.max_tacho_speed, "MaxTachoSpeed");
    control.horn = line.word("HornType").unwrap_or_default();
    control.horn3 = line.word("Horn3Type").unwrap_or(control.horn);

    line.size_within(&mut control.main_positions, "MCPN", (0, 63));
    line.set(&mut control.second_positions, "SCPN");
    control.second_in_main = line.or("SCIM", 0) != 0;
    line.set(&mut control.max_direction_change_position, "DirChangeMaxPos");
    control.auto_relay = match line.text("AutoRelay").map(str::to_ascii_lowercase).as_deref() {
        Some("optional") => AutoRelay::Optional,
        Some("yes") => AutoRelay::Always,
        _ => AutoRelay::None,
    };
    line.set(&mut control.field_shunt_switch, "FieldShuntSwitch");
    line.set(&mut control.coupled, "CoupledCtrl");
    line.set(&mut control.camshaft, "Camshaft");
    if let Some(kind) = line.get::<i32>("EIMCtrlType") {
        control.eim_controller = match kind {
            ..=0 => EimController::Direct,
            1 => EimController::Pace,
            2 => EimController::Elf,
            3.. => EimController::List,
        };
    }
    line.set(&mut control.eim_additional_zeros, "EIMCtrlAddZeros");
    line.set(&mut control.eim_emergency, "EIMCtrlEmergency");
    line.set(&mut control.eim_main_emergency, "EIMCtrlMainEmergency");
    let emergency_positions = control.eim_emergency_positions();
    let needed = 4 + emergency_positions;
    if emergency_positions > 0 && control.main_positions < needed {
        // the positions of the file are those without the emergency brake: the controller would have none of the power, and
        // the reverser would not move at neutral
        control.max_direction_change_position = control
            .max_direction_change_position
            .saturating_add(emergency_positions);
        line.at().error(format!(
            "Cntrl. EIMCtrlMainEmergency needs MCPN={needed}; DirChangeMaxPos taken as {}",
            control.max_direction_change_position
        ));
        control.main_positions = needed;
    }

    control.universal.emergency = line.word("UniCtrlEmergency").unwrap_or_default();

    line.set(&mut control.shunt_in_series, "ScndS");
    line.set(&mut control.shunt_resistive_lock, "ScndCtrlResistiveLock");
    line.set(&mut control.initial_delay, "IniCDelay");
    line.set(&mut control.delay, "SCDelay");
    control.down_delay = line.or("SCDDelay", control.delay);
    control.fast_serial_circuit = line.or("FSCircuit", false);
    line.set(&mut control.backwards_branches, "BackwardsBranchesAllowed");
    line.set(&mut control.automatic_cab_activation, "AutomaticCabActivation");
    line.set(&mut control.inactive_cab, "InactiveCabFlag");
    line.set(&mut control.hide_direction_when_moving, "HideDirStatusWhenMoving");
    line.set(&mut control.hide_direction_speed, "HideDirStatusSpeed");
    line.set(&mut control.distance_counter_double_press, "DCMB");
    line.set(&mut control.distance_counter_period, "DCDPP");
    let starts = &mut control.starts;
    line.set(&mut starts.battery_button_impulse, "IBTB");
    line.set(&mut starts.battery_button_held, "SBBBH");
    line.set(&mut starts.battery_button_hold_time, "BBHT");
}

/// `Cntrl.`: how the devices start, and their relays.
fn starts(def: &mut FizDef, line: &Line) {
    let emu = def.body.kind == TrainKind::Emu;
    let starts = &mut def.control.starts;
    line.set(&mut starts.line_breaker_init_time, "MainInitTime");
    starts.line_breaker = line.start("MainStart", Start::Manual);
    line.set(&mut starts.pantographs_require_line_breaker, "PantRequiresMain");
    line.set(&mut starts.emergency_brake_main_off, "EmergencyBrakeMainOff");
    starts.emergency_brake_main_off = starts.emergency_brake_main_off.max(0.0);
    starts.battery = line.start("BatteryStart", Start::Manual);
    starts.converter = line.start("ConverterStart", Start::Manual);
    line.set(&mut starts.converter_delay, "ConverterStartDelay");
    starts.converter_overload_with_line_breaker = line.or("ConverterOverloadWhenMainIsOff", emu);
    def.air.compressor.start = line.start("CompressorStart", Start::Manual);
    starts.pantograph_compressor = line.start("PantCompressorStart", Start::Manual);
    // every electric multiple unit once had it
    starts.pantograph_auto_valve = line.or("PantAutoValve", emu);
    // older definitions know nothing of this valve
    starts.pantograph_ep_valve.start = line.start("PantEPValveStart", Start::Automatic);
    line.set(&mut starts.pantograph_ep_valve.spring, "PantEPValveSpring");
    starts.pantograph_valve = Valve {
        start: line.start("PantValveStart", Start::Manual),
        solenoid: line.or("PantValveSolenoid", true),
        spring: line.or("PantValveSpring", true),
    };
    starts.fuel_pump = line.start("FuelStart", Start::Manual);
    starts.oil_pump = line.start("OilStart", Start::Manual);
    starts.genset = line.start("GensetStart", Start::Manual);
    starts.water_pump = line.start("WaterStart", Start::Manual);
    starts.motor_blowers = line.start("MotorBlowersStart", Start::Manual);
    starts.line_contactors_interlock = line.word("LineContactorsInterlock").unwrap_or_default();
    line.set(&mut starts.louvres_pressure, "LouvresOpenPressure");
    starts.compartment_lights = line.start("CompartmentLightsStart", Start::Automatic);
    starts.ground_relay = line.start(
        "GroundRelayStart",
        if emu { Start::Automatic } else { Start::Manual },
    );
    // the relay of a multiple unit is reset by switching the converter off
    let default = if emu { Start::Converter } else { Start::Manual };
    starts.converter_overload_relay = line.start("ConverterOverloadRelayStart", default);
}

/// `TurboPos:`
pub(super) fn turbo(def: &mut FizDef, line: &Line) {
    line.set(&mut def.control.turbo_position, "TurboPos");
}

/// `UCList:`
pub(super) fn universal(def: &mut FizDef, line: &Line) {
    let universal = &mut def.control.universal;
    line.set(&mut universal.size, "Size");
    line.set(&mut universal.integrated_brake, "IntegratedBrake");
    line.set(&mut universal.integrated_local_brake, "IntegratedLocBrake");
    line.set(&mut universal.integrated_pneumatic_brake, "IntegratedBrakePN");
    line.set(&mut universal.step, "CtrlValStep");
    universal.step = universal.step.max(0.0);
}

/// A row of `UCList:`
pub(super) fn universal_row(def: &mut FizDef, row: &mut Row, line: &mut usize) {
    // the original takes a short row as it is, with zeros for the rest
    row.wants(
        10,
        "number, mode, least, most and target demand, speeds up and down, return, next and previous position",
    );
    let _number: i32 = row.number();
    let position = UniversalPosition {
        mode: row.number(),
        min: row.number(),
        max: row.number(),
        target: row.number(),
        speed_up: row.number(),
        speed_down: row.number(),
        return_position: row.number(),
        next_fast: row.number(),
        previous_fast: row.number(),
    };
    row.place(&mut def.control.universal.positions, line, 33, |slot| {
        *slot = position
    });
}

/// `SpeedControl:`
pub(super) fn speed_control(def: &mut FizDef, line: &Line) {
    let second_positions = def.control.second_positions;
    let control = &mut def.control.speed_control;
    line.set(&mut control.present, "SpeedCtrl");
    // older definitions say it with the second controller only
    if def.engine.kind == super::EngineKind::ElectricInductionMotor && second_positions > 0 {
        control.present = true;
    }
    line.set(&mut control.delay, "SpeedCtrlDelay");
    control.by_time = line.text("SpeedCtrlType") == Some("Time");
    line.set(&mut control.auto_off, "SpeedCtrlATOF");
    let buttons = line.list("SpeedButtons", '|');
    if buttons.len() > control.buttons.len() {
        line.at()
            .warning("SpeedControl: SpeedButtons has more than 10 speeds; the rest is left out");
    }
    for (button, text) in control.buttons.iter_mut().zip(buttons) {
        *button = super::body::listed_f64(text, *button, "SpeedButtons", line.at());
    }
    line.set(&mut control.manual_override, "OverrideManual");
    line.set(&mut control.brake_intervention, "BrakeIntervention");
    line.set(&mut control.initial_power, "InitPwr");
    line.set(&mut control.full_power_velocity, "MaxPwrVel");
    line.set(&mut control.start_velocity, "StartVel");
    line.set(&mut control.velocity_step, "VelStep");
    line.set(&mut control.power_step, "PwrStep");
    line.set(&mut control.min_power, "MinPwr");
    line.set(&mut control.max_power, "MaxPwr");
    line.set(&mut control.min_velocity, "MinVel");
    line.set(&mut control.max_velocity, "MaxVel");
    line.set(&mut control.offset, "Offset");
    line.set(&mut control.gain_p_drive, "kPpos");
    line.set(&mut control.gain_p_brake, "kPneg");
    line.set(&mut control.gain_i_drive, "kIpos");
    line.set(&mut control.gain_i_brake, "kIneg");
    line.set(&mut control.brake_intervention_velocity, "BrakeIntMaxVel");
    line.set(&mut control.power_up_speed, "PowerUpSpeed");
    line.set(&mut control.power_down_speed, "PowerDownSpeed");
}

/// `Security:`
pub(super) fn security(def: &mut FizDef, line: &Line) {
    let security = &mut def.control.security;
    security.given = true;
    let systems = line.text("AwareSystem").unwrap_or_default();
    // a list of any form: only the names in it count
    security.vigilance |= systems.contains("Active");
    security.cab_signal |= systems.contains("CabSignal");
    security.sifa |= systems.contains("Sifa");
    security.passive |= systems.contains("Passive");
    security.separate_acknowledge |= systems.contains("SeparateAcknowledge");
    line.set(&mut security.aware_delay, "AwareDelay");
    security.aware_min_speed = line.or("AwareMinSpeed", 0.1 * def.body.max_speed);
    line.set(&mut security.sound_delay, "SoundSignalDelay");
    line.set(&mut security.emergency_brake_delay, "EmergencyBrakeDelay");
    line.set(&mut security.max_hold_time, "MaxHoldTime");
    line.set(&mut security.radio_stop, "RadioStop");
    line.set(&mut security.magnet_location, "MagnetLocation");
    line.set(&mut security.cab_dependent, "CabDependent");
    line.set(&mut security.off_in_shunt_mode, "AwareOffInShuntMode");
    line.set(&mut security.stand_delay, "StandAwareDelay");
    line.set(&mut security.stand_max_speed, "StandMaxSpeed");
    if security.stand_delay > 0.0 && security.stand_max_speed <= 0.0 {
        line.at().warning("Security: StandAwareDelay without StandMaxSpeed: the vigilance device never resets itself standing");
    }
    line.set(&mut security.emergency_brake_horns, "EmergencyBrakeWarningSignal");
    let protection = line
        .text("AtpSystems")
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    security.etcs_level1 = protection.contains("etcsl1");
    security.etcs_level2 = protection.contains("etcsl2");
    line.set(&mut security.etcs_traction_cut_off, "EtcsTractionCutOff");
    security.etcs_train_interface = line.or("EtcsTrainInterface", false);
}

/// `Switches:`
pub(super) fn switches(def: &mut FizDef, line: &Line) {
    let switches = &mut def.control.switches;
    for (switch, key) in [
        (&mut switches.pantograph, "Pantograph"),
        (&mut switches.converter, "Converter"),
        (&mut switches.line_contactors, "MotorConnectors"),
    ] {
        if let Some(kind) = line.text(key) {
            *switch = kind.to_lowercase();
        }
    }
    def.heating.switch_impulse = line
        .text("TrainHeating")
        .is_some_and(|kind| kind.eq_ignore_ascii_case("impulse"));
    line.set(&mut switches.reset_buttons[0], "RelayResetButton1");
    line.set(&mut switches.reset_buttons[1], "RelayResetButton2");
    line.set(&mut switches.reset_buttons[2], "RelayResetButton3");
    line.set(&mut switches.modern_dimmer, "ModernDimmer");
    switches.pantograph_presets = line
        .text("PantographPresets")
        .unwrap_or("0|1|3|2")
        .replace('|', "");
}

/// `AI:`
pub(super) fn ai(def: &mut FizDef, line: &Line) {
    let hints = &mut def.control.ai;
    line.set(&mut hints.pantographs, "Pantstate");
    line.set(&mut hints.shunting_pantographs, "ShuntPantstate");
    line.set(&mut hints.genset_takeover, "GensetTakeover");
    line.set(&mut hints.pantographs_up_if_idle, "IdlePantUp");
    line.set(&mut hints.local_brake_factor, "LocalBrakeAccFactor");
}

#[cfg(test)]
mod tests {
    //! The keys of the newer original.

    use super::super::tests::wagon;

    #[test]
    fn the_computer_may_take_the_genset_only_where_the_file_says_so() {
        assert!(wagon("AI: GensetTakeover=Yes\n").control.ai.genset_takeover);
        assert!(!wagon("AI: GensetTakeover=No\n").control.ai.genset_takeover);
        assert!(!wagon("").control.ai.genset_takeover);
    }

    #[test]
    fn a_vigilance_device_can_be_one_held_pressed() {
        let security = |systems: &str| {
            wagon(&format!("Security: AwareSystem={systems}\n"))
                .control
                .security
        };
        assert!(security("Passive").passive);
        assert!(security("Passive,CabSignal").cab_signal);
        assert!(!security("Active").passive);
    }
}
