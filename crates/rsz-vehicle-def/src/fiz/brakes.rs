// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/components/braking.h
//! The brakes: `Brake:`, `Blending:`, `DCEMUED:`, `SpringBrake:`, `BrakePressTable` and the brake keys of `Cntrl.`.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use super::FizDef;
use super::air;
use super::line::Line;
use super::tables::Row;
use crate::macros::{Words, data, words};

words! {
    /// The kind of the train brake.
    pub enum BrakeSystem {
        /// The vehicle brakes only itself.
        Individual "Individual",
        /// Air alone.
        Pneumatic "Pneumatic",
        /// Air, and the electropneumatic brake.
        ElectroPneumatic "ElectroPneumatic",
    }

    /// The kind of the brake the vehicle has for itself.
    pub enum LocalBrakeKind {
        /// None.
        None,
        /// Worked by hand.
        Manual "ManualBrake",
        /// Worked by air.
        Pneumatic "PneumaticBrake",
        /// Worked by oil.
        Hydraulic "HydraulicBrake",
    }

    /// How the electrodynamic brake is switched on.
    pub enum DynamicBrakeKind {
        /// The vehicle has none.
        None,
        /// Always on while moving.
        Passive "Passive",
        /// By a switch.
        Switch "Switch",
        /// By the reverser.
        Reversal "Reversal",
        /// By the brake of the train.
        Automatic "Automatic",
    }

    /// The friction pair of the brakes, without the magnetic rail brake.
    pub enum FrictionPair {
        /// Not given; counts as cast iron P10.
        P10,
        /// Cast iron P10, one block on a side of a wheel.
        P10Bg "P10-Bg",
        /// Cast iron P10, two blocks.
        P10Bgu "P10-Bgu",
        /// Phosphoric cast iron P10y, one block.
        P10yBg "P10yBg",
        /// Phosphoric cast iron P10y, two blocks.
        P10yBgu "P10yBgu",
        /// Composite Frenoplast FR513.
        Fr513 "FR513",
        /// Composite Frenoplast FR510.
        Fr510 "FR510",
        /// Composite Cosid.
        Cosid "Cosid",
        /// Discs of the first kind.
        Disc1 "Disk1" "Disk1+Mg",
        /// Discs of the second kind.
        Disc2 "Disk2",
    }

    /// Which settings of the brake delay the vehicle has: G goods, P passenger, R rapid, Mg the magnetic rail brake.
    pub enum BrakeDelays {
        /// None.
        None,
        /// G, P and R.
        Gpr "GPR",
        /// P and R.
        Pr "PR",
        /// G and P.
        Gp "GP",
        /// R alone.
        R "R",
        /// P alone.
        P "P",
        /// G alone.
        G "G",
        /// G, P, R and Mg.
        GprMg "GPR+Mg",
        /// P, R and Mg.
        PrMg "PR+Mg",
    }

    /// Which modes the brake can work in: PN pneumatic, EP electropneumatic, MED blended with the electrodynamic one.
    pub enum BrakeModes {
        /// Not given.
        None,
        /// PN.
        Pn "PN",
        /// PN and EP.
        PnEp "PNEP",
        /// PN, EP and MED.
        PnEpMed "PNEPMED",
    }

    /// The anti-slip brake.
    pub enum AntiSlipBrake {
        /// None.
        None,
        /// Worked by the driver.
        Manual "manual",
        /// Comes in by itself.
        Automatic "automatic",
        /// It is there, but neither of the two; the original keeps it as 128.
        Present "yes",
    }
}

impl FrictionPair {
    /// The number of the original for the pair (`bp_*`), without the magnetic rail brake (128).
    pub fn id(self) -> u8 {
        match self {
            Self::P10 => 0,
            Self::P10Bgu => 1,
            Self::P10Bg => 2,
            Self::Disc1 => 9,
            Self::Disc2 => 10,
            Self::Fr513 => 11,
            Self::Cosid => 12,
            Self::P10yBg => 15,
            Self::P10yBgu => 16,
            Self::Fr510 => 17,
        }
    }
}

impl BrakeDelays {
    /// The sum of the numbers of the settings (`bdelay_*`): G 1, P 2, R 4, Mg 8.
    pub fn flags(self) -> i32 {
        match self {
            Self::None => 0,
            Self::G => 1,
            Self::P => 2,
            Self::R => 4,
            Self::Gp => 1 + 2,
            Self::Pr => 2 + 4,
            Self::Gpr => 1 + 2 + 4,
            Self::PrMg => 2 + 4 + 8,
            Self::GprMg => 1 + 2 + 4 + 8,
        }
    }

    /// The only setting there is, 0 if there are more of them or none: the setting a vehicle starts with.
    pub fn only(self) -> i32 {
        match self {
            Self::G | Self::P | Self::R => self.flags(),
            _ => 0,
        }
    }
}

impl BrakeModes {
    /// The sum of the numbers of the modes (`bom_*`): PS 1, PN 2, EP 4, MED 8.
    pub fn flags(self) -> i32 {
        match self {
            Self::None => 0,
            Self::Pn => 1 + 2,
            Self::PnEp => 1 + 2 + 4,
            Self::PnEpMed => 1 + 2 + 4 + 8,
        }
    }
}

/// The model of a distributor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(non_camel_case_types, missing_docs)] // the names of the devices
pub enum DistributorKind {
    #[default]
    NoValve,
    W,
    W_Lu_VI,
    W_Lu_L,
    W_Lu_XR,
    K,
    Kg,
    Kp,
    Kss,
    Kkg,
    Kkp,
    Kks,
    Hikg1,
    Hikss,
    Hikp1,
    KE,
    SW,
    EStED,
    NESt3,
    ESt3,
    LSt,
    ESt4,
    ESt3AL2,
    EP1,
    EP2,
    M483,
    CV1_L_TR,
    CV1,
    CV1_R,
    /// A name the original doesn't know.
    Other,
}

impl DistributorKind {
    /// The model of the name. The text of an ESt valve holds its parameters too, so an unknown name with "ESt" in it is
    /// an ESt3.
    pub fn from_name(name: &str) -> Self {
        const NAMES: &[(&str, DistributorKind)] = {
            use DistributorKind::*;
            &[
                ("W", W),
                ("W_Lu_L", W_Lu_L),
                ("W_Lu_XR", W_Lu_XR),
                ("W_Lu_VI", W_Lu_VI),
                ("K", K),
                ("Kg", Kg),
                ("Kp", Kp),
                ("Kss", Kss),
                ("Kkg", Kkg),
                ("Kkp", Kkp),
                ("Kks", Kks),
                ("Hikp1", Hikp1),
                ("Hikss", Hikss),
                ("Hikg1", Hikg1),
                ("KE", KE),
                ("SW", SW),
                ("EStED", EStED),
                ("NESt3", NESt3),
                ("ESt3", ESt3),
                ("LSt", LSt),
                ("ESt4", ESt4),
                ("ESt3AL2", ESt3AL2),
                ("EP1", EP1),
                ("EP2", EP2),
                ("M483", M483),
                ("CV1_L_TR", CV1_L_TR),
                ("CV1", CV1),
                ("CV1_R", CV1_R),
            ]
        };
        match NAMES.iter().find(|(known, _)| *known == name) {
            Some((_, kind)) => *kind,
            None if name.contains("ESt") => Self::ESt3,
            None => Self::Other,
        }
    }

    /// The family of the model.
    pub fn subsystem(self) -> BrakeSubsystem {
        match self {
            Self::W | Self::W_Lu_L | Self::W_Lu_VI | Self::W_Lu_XR => BrakeSubsystem::W,
            Self::ESt3 | Self::ESt3AL2 | Self::ESt4 | Self::EP2 | Self::EP1 => BrakeSubsystem::ESt,
            Self::KE => BrakeSubsystem::KE,
            Self::CV1 | Self::CV1_L_TR => BrakeSubsystem::Dako,
            Self::LSt | Self::EStED => BrakeSubsystem::LSt,
            _ => BrakeSubsystem::None,
        }
    }
}

/// The family of a distributor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeSubsystem {
    /// None, or one the original leaves without a family.
    #[default]
    None,
    /// Westinghouse.
    W,
    /// Oerlikon.
    ESt,
    /// Knorr KE.
    KE,
    /// Oerlikon LSt, of locomotives.
    LSt,
    /// Dako.
    Dako,
}

words! {
    /// The model of a driver's valve.
    #[allow(non_camel_case_types, missing_docs)] // the names of the devices
    pub enum HandleKind {
        NoHandle,
        West "Westinghouse",
        FV4a "FV4a",
        M394 "M394",
        FVE408 "FVE408",
        FVel6 "FVel6",
        D2 "D2",
        Knorr "Knorr",
        FD1 "FD1",
        Test "test",
        St113 "St113",
        MHZ_EN57 "MHZ_EN57",
        MHZ_K5P "MHZ_K5P",
        MHZ_K8P "MHZ_K8P",
        MHZ_6P "MHZ_6P",
    }
}

data! {
    /// The air brake, the hand brake and what drives them.
    pub struct Brakes {
        /// The kind of the train brake.
        pub system: BrakeSystem,
        /// The model of the distributor.
        pub distributor: DistributorKind,
        /// The family of the distributor.
        pub subsystem: BrakeSubsystem,
        /// The size of the distributor.
        pub distributor_size: i32,
        /// The name of the distributor as given; for an ESt valve it holds its parameters.
        pub distributor_parameters: String,
        /// The driver's valve of the train brake.
        pub handle: HandleKind,
        /// The driver's valve of the independent brake.
        pub independent_handle: HandleKind,
        /// The independent brake works as that of the Traxx.
        pub independent_traxx: bool,
        /// The settings of the driver's valve.
        pub handle_settings: HandleSettings,
        /// The kind of the brake the vehicle has for itself.
        pub local: LocalBrakeKind,
        /// The pressures at the positions of the driver's valve; at one which isn't there they are 0.
        pub pressure_table: BTreeMap<i32, BrakePressure> = BTreeMap::from([(-2, BrakePressure::CUT_OFF)]),
        /// The anti-slip brake.
        pub anti_slip: AntiSlipBrake,
        /// What the three universal brake buttons do, the sum of the numbers of the actions.
        pub universal_buttons: [i32; 3],
        /// The most force of a block [kN].
        pub max_force: f64,
        /// The highest pressure in the brake cylinders [bar].
        pub max_cylinder_pressure: CylinderPressures,
        /// The force the pressure in the cylinder gives [kN/bar].
        pub pressure_to_force: f64,
        /// The force of the magnetic rail brake [N].
        pub track_brake_force: f64,
        /// What rubs on what.
        pub friction_pair: FrictionPair,
        /// The vehicle has the magnetic rail brake besides.
        pub magnetic_rail_brake: bool,
        /// The brake blocks on an axle: 0, 1, 2 or 4.
        pub blocks_per_axle: i32,
        /// The mass at which the pressure in the cylinders is the highest [kg].
        pub max_pressure_mass: f64 = 1.0,
        /// The working pressure of the brake pipe [bar]. Without `HiPP` in the file it is 5, and the original moves it by
        /// up to 9 millibars at random either way for each vehicle: see `pipe_pressure_given`.
        pub pipe_high_pressure: f64,
        /// The file gives the working pressure of the brake pipe.
        pub pipe_pressure_given: bool,
        /// The pressure of the brake pipe with the brakes applied fully [bar].
        pub pipe_low_pressure: f64,
        /// The volume of all the brake cylinders [m3].
        pub cylinder_volume: f64,
        /// The volume of the valve [l].
        pub valve_volume: f64,
        /// The brake cylinders.
        pub cylinders: Cylinders,
        /// The brake has an empty and a loaded setting.
        pub load_dependent: bool,
        /// The ratio of the force of the rapid setting at high speed.
        pub rapid_ratio: f64 = 1.0,
        /// The speed the rapid brake switches at [km/h].
        pub rapid_speed: f64 = 55.0,
        /// The speed the rapid step of an LSt valve comes in over [km/h]; 0 stands for 55.
        pub rapid_on_speed: f64,
        /// The speed the rapid step of an LSt valve goes out under [km/h]; 0 stands for `rapid_on_speed`.
        pub rapid_off_speed: f64,
        /// The cross-section of the brake pipe [cm2].
        pub pipe_section: f64,
        /// The emergency brake cuts the driver's valve off.
        pub emergency_cuts_off_handle: bool,
        /// The times of applying and releasing: goods on, goods off, passenger on, passenger off [s].
        pub delays: [f64; 4],
        /// The positions of the driver's valve.
        pub handle_positions: i32,
        /// The vehicle has a hand brake.
        pub hand_brake: bool,
        /// The settings of the brake delay there are.
        pub available_delays: BrakeDelays,
        /// The modes the brake can work in.
        pub available_modes: BrakeModes,
        /// The releaser works only with the controller at a position of no power.
        pub releaser_only_at_no_power: bool,
        /// The emergency valve.
        pub emergency_valve: EmergencyValve,
        /// The lock of the brake pipe.
        pub pipe_lock: PipeLock,
        /// The electrodynamic brake.
        pub dynamic: DynamicBrake,
        /// The blending of the brakes of a multiple unit.
        pub blending: Blending,
        /// The electrodynamic brake of a multiple unit with direct current motors.
        pub emu_dynamic: EmuDynamicBrake,
        /// The holding brake.
        pub holding: HoldingBrake,
        /// The spring brake.
        pub spring: SpringBrake,
    }

    /// The settings of a driver's valve.
    pub struct HandleSettings {
        /// The overcharge is let in by itself at the filling position.
        pub automatic_overload: bool,
        /// The overcharge is let in by a button.
        pub manual_overload: bool,
        /// A parameter which means something else for each valve.
        pub parameter1: f64,
        /// A parameter which means something else for each valve.
        pub parameter2: f64,
        /// The most the overcharge raises the pressure [bar].
        pub overload_max_pressure: f64 = 1.0,
        /// How fast the pressure of the overcharge falls [bar/s].
        pub overload_pressure_decrease: f64 = 0.002,
    }

    /// The pressures at a position of the driver's valve.
    pub struct BrakePressure {
        /// In the brake pipe [bar].
        pub pipe: f64,
        /// In the brake cylinders [bar].
        pub cylinder: f64,
        /// How fast the air flows.
        pub flow_speed: f64,
        /// The brake it works.
        pub system: BrakeSystem = BrakeSystem::Pneumatic,
    }

    /// The highest pressure in the brake cylinders by the setting [bar].
    pub struct CylinderPressures {
        /// Of the independent brake.
        pub local: f64,
        /// Empty.
        pub tare: f64,
        /// Partly loaded.
        pub medium: f64,
        /// Loaded.
        pub loaded: f64,
        /// Of the anti-slip brake.
        pub anti_slip: f64,
    }

    /// The brake cylinders and the rigging.
    pub struct Cylinders {
        /// How many there are.
        pub count: i32,
        /// Their radius [m].
        pub radius: f64,
        /// Their stroke [m].
        pub stroke: f64,
        /// The ratio of the rigging: always, empty, loaded.
        pub lever_ratio: [f64; 3],
        /// The force of the return springs [kN].
        pub spring_force: f64,
        /// The resistance of the slack adjuster [kN].
        pub slack_adjuster_force: f64,
        /// The efficiency of the rigging.
        pub rigging_efficiency: f64,
    }

    /// The valve which empties the brake pipe when the air of the main reservoir runs low.
    pub struct EmergencyValve {
        /// It opens above this pressure [bar].
        pub on_pressure: f64,
        /// It closes below this pressure [bar].
        pub off_pressure: f64,
        /// Its area.
        pub area: f64,
    }

    /// The lock of the brake pipe, which has to be released after an emergency brake.
    pub struct PipeLock {
        /// It locks below this pressure [bar]; -1, it is not there.
        pub on_pressure: f64 = -1.0,
        /// It lets go above this pressure [bar].
        pub off_pressure: f64 = -1.0,
        /// The position of the driver's valve which releases it.
        pub unlock_position: f64 = -3.0,
    }

    /// The electrodynamic brake.
    pub struct DynamicBrake {
        /// How it is switched on.
        pub kind: DynamicBrakeKind,
        /// The ammeters it shows on.
        pub ammeters: i32 = 2,
        /// Its controller is apart from that of the independent air brake.
        pub split_from_pneumatic: bool,
        /// The positions of its controller.
        pub controller_positions: i32 = 10,
        /// The braking resistor [ohm].
        pub resistance: f64 = 5.8,
        /// The braking resistor of the first mode [ohm].
        pub resistance1: f64 = 5.8,
        /// The braking resistor of the second mode [ohm].
        pub resistance2: f64 = 5.8,
        /// How long the fans still cool the resistor after it stops [s].
        pub fans_sustain_time: i32,
        /// The most current of the resistor cooled without the fans [A].
        pub passive_max_current: i32,
    }

    /// The blending of the electrodynamic and the electropneumatic brake (`Blending:`).
    pub struct Blending {
        /// The top speed the momentary force of the EP brake is computed for [km/h].
        pub max_speed: f64,
        /// The lowest speed the momentary force of the EP brake is computed for [km/h].
        pub min_speed: f64,
        /// The speed the available force of the EP brake is computed for [km/h].
        pub reference_speed: f64,
        /// The most deceleration of the service braking [m/s2].
        pub max_deceleration: f64 = 9.81,
        /// The force of the EP brake is corrected while the ED brake isn't available.
        pub ep_correction: bool,
        /// How long that correction lasts [s].
        pub ep_correction_time: f64 = 7.0,
        /// The braking force is corrected by the load on the axles.
        pub load_correction: bool,
        /// Below this demand only the EP brake brakes.
        pub min_ed_demand: f64,
        /// The factor of the force of the ED brake.
        pub ed_force_factor: f64 = 1.0,
        /// The delay of the ED brake the first time [s].
        pub ed_first_delay: f64,
        /// The delay of the ED brake the times after [s].
        pub ed_next_delay: f64,
    }

    /// The electrodynamic brake of a multiple unit with direct current motors (`DCEMUED:`).
    pub struct EmuDynamicBrake {
        /// The ends whose neighbour is asked whether the ED brake of the unit works: 1 front, 2 rear, 3 both.
        pub checked_coupler: i32,
        /// The top speed the EP brake of a trailer works at with the ED brake of the unit on [km/h].
        pub ep_max_speed: f64,
        /// The current the EP brake of a motor car stops working at with its ED brake on [A].
        pub ep_min_current: f64,
        /// The delay of the EP brake while the ED brake brakes [s].
        pub ep_delay: f64,
    }

    /// The brake which holds a standing vehicle.
    pub struct HoldingBrake {
        /// The deceleration it holds the vehicle with [m/s2]; 0, there is none.
        pub deceleration: f64,
        /// It waits for the demand of power this long [s].
        pub release_delay: f64,
    }

    /// The spring brake (`SpringBrake:`), and what the keys of `Cntrl.` say of it.
    pub struct SpringBrake {
        /// The vehicle has it.
        pub present: bool,
        /// The volume of its cylinder.
        pub volume: f64 = 1.0,
        /// The most force of the spring on the blocks [kN].
        pub max_force: f64,
        /// The most pressure with the brake switched off [bar].
        pub max_set_pressure: f64,
        /// The pressure that arms the cylinder [bar].
        pub reset_pressure: f64,
        /// The least pressure at which the spring has no force [bar].
        pub min_force_pressure: f64 = 0.1,
        /// The brake comes on at this pressure [bar].
        pub pressure_on: f64 = -2.0,
        /// The brake goes off at this pressure [bar].
        pub pressure_off: f64 = -1.0,
        // the original reads ValveOnArea to the filling valve, which releases the brake, and the other way round
        /// The area of the filling valve, which releases the brake (`ValveOnArea`).
        pub valve_off_area: f64,
        /// The area of the emptying valve, which applies the brake (`ValveOffArea`).
        pub valve_on_area: f64,
        /// The area of the bypass to the cylinders of the air brake; over 0 they are connected.
        pub valve_pneumatic_area: f64,
        /// The couplings the command needs to pass on, as in [`super::Couplings`].
        pub control_couplings: i32 = 127,
        /// Switching it on releases the parking brake.
        pub releases_parking: bool,
        /// The same with a door open.
        pub releases_parking_with_door_open: bool,
        /// It cuts the drive off.
        pub cuts_off_drive: bool = true,
        /// Driving over this speed with the brake on gives the emergency brake [km/h]; -1, never.
        pub drive_emergency_speed: f64 = -1.0,
    }
}

impl BrakePressure {
    /// The position the driver's valve is cut off at.
    const CUT_OFF: Self = Self { pipe: -1.0, cylinder: -1.0, flow_speed: 0.0, system: BrakeSystem::Pneumatic };
}

impl Brakes {
    /// How much the brake pipe falls from released to fully applied brakes [bar].
    pub fn pipe_pressure_range(&self) -> f64 {
        self.pipe_high_pressure - self.pipe_low_pressure
    }
}

/// `Brake:`
pub(super) fn brake(def: &mut FizDef, line: &Line) {
    let brakes = &mut def.brakes;
    line.set(&mut brakes.distributor_parameters, "BrakeValve");
    brakes.distributor = DistributorKind::from_name(&brakes.distributor_parameters);
    brakes.subsystem = brakes.distributor.subsystem();
    if brakes.distributor == DistributorKind::Other && !brakes.distributor_parameters.is_empty() {
        let name = &brakes.distributor_parameters;
        line.at().warning(format!("Brake: BrakeValve={name} is no known distributor; the brake will not work"));
    }
    line.set(&mut brakes.blocks_per_axle, "NBpA");
    line.set(&mut brakes.max_force, "MBF");
    line.set(&mut brakes.distributor_size, "Size");
    line.set(&mut brakes.track_brake_force, "TBF");
    brakes.track_brake_force *= 1000.0;

    line.set(&mut brakes.max_cylinder_pressure.loaded, "MaxBP");
    if brakes.max_cylinder_pressure.loaded > 0.0 {
        line.set(&mut brakes.cylinders.count, "BCN");
        if brakes.cylinders.count > 0 {
            cylinders(brakes, line);
        } else {
            line.unused(CYLINDER_KEYS, "BCN isn't over 0");
        }
    } else {
        brakes.pressure_to_force = 0.0;
        line.unused(&["BCN"], "MaxBP isn't over 0");
        line.unused(CYLINDER_KEYS, "MaxBP isn't over 0");
    }

    let given = line.get("HiPP");
    brakes.pipe_pressure_given = given.is_some();
    brakes.pipe_high_pressure = given.unwrap_or(5.0);
    brakes.pipe_low_pressure = line.or("LoPP", brakes.pipe_high_pressure.min(3.5));

    line.set(&mut brakes.emergency_valve.off_pressure, "MinEVP");
    line.set(&mut brakes.emergency_valve.on_pressure, "MaxEVP");
    line.set(&mut brakes.emergency_valve.area, "EVArea");
    line.set(&mut brakes.universal_buttons[0], "UBB1");
    line.set(&mut brakes.universal_buttons[1], "UBB2");
    line.set(&mut brakes.universal_buttons[2], "UBB3");
    brakes.pipe_lock.on_pressure = line.or("LPOn", -1.0);
    brakes.pipe_lock.off_pressure = line.or("LPOff", -1.0);
    brakes.pipe_lock.unlock_position = line.or("HandlePipeUnlockPos", -3.0);
    line.set(&mut brakes.emergency_cuts_off_handle, "EmergencyCutsOffHandle");
    // goes by the engine known so far: with `Engine:` after `Brake:` the default is no
    brakes.releaser_only_at_no_power = line.or("ReleaserPowerPosLock", def.engine.kind.is_diesel());

    air::brake_keys(&mut def.air, line);
}

const CYLINDER_KEYS: &[&str] = &[
    "MaxLBP",
    "TareMaxBP",
    "MedMaxBP",
    "MaxASBP",
    "BCR",
    "BCD",
    "BCS",
    "BSA",
    "BRE",
    "BCM",
    "BCMlo",
    "BCMHi",
    "BVV",
    "BM",
    "RM",
    "RV",
    "RapidOnSpeed",
    "RapidOffSpeed",
];

/// `Brake:` of a vehicle with brake cylinders: their pressures and sizes, the rigging and what rubs.
fn cylinders(brakes: &mut Brakes, line: &Line) {
    let pressures = &mut brakes.max_cylinder_pressure;
    line.set(&mut pressures.local, "MaxLBP");
    if pressures.local < 0.01 {
        pressures.local = pressures.loaded;
    }
    line.set(&mut pressures.tare, "TareMaxBP");
    line.set(&mut pressures.medium, "MedMaxBP");
    line.set(&mut pressures.anti_slip, "MaxASBP");
    if pressures.anti_slip < 0.01 {
        pressures.anti_slip = 0.0;
    }

    let cylinders = &mut brakes.cylinders;
    line.set(&mut cylinders.radius, "BCR");
    line.set(&mut cylinders.stroke, "BCD");
    line.set(&mut cylinders.spring_force, "BCS");
    line.set(&mut cylinders.slack_adjuster_force, "BSA");
    cylinders.rigging_efficiency = line.or("BRE", 1.0);
    line.set(&mut cylinders.lever_ratio[0], "BCM");
    line.set(&mut cylinders.lever_ratio[1], "BCMlo");
    line.set(&mut cylinders.lever_ratio[2], "BCMHi");

    brakes.pressure_to_force = 100.0 * PI * cylinders.radius.powf(2.0);
    brakes.load_dependent = cylinders.lever_ratio[1] > 0.0 || pressures.tare > 0.0;
    brakes.cylinder_volume = PI * cylinders.radius.powf(2.0) * cylinders.stroke * f64::from(cylinders.count);
    line.set(&mut brakes.valve_volume, "BVV");

    brakes.friction_pair = line.word("BM").unwrap_or_default();
    brakes.magnetic_rail_brake = line.text("BM") == Some("Disk1+Mg");
    brakes.rapid_ratio = line.or("RM", 1.0);
    brakes.rapid_speed = line.or("RV", 55.0);
    line.set(&mut brakes.rapid_on_speed, "RapidOnSpeed");
    line.set(&mut brakes.rapid_off_speed, "RapidOffSpeed");
}

/// The brake keys of `Cntrl.`
pub(super) fn control(def: &mut FizDef, line: &Line) {
    let brakes = &mut def.brakes;
    brakes.system = line.word("BrakeSystem").unwrap_or_default();
    if brakes.system == BrakeSystem::Individual {
        line.unused(TRAIN_BRAKE_KEYS, "the brake is an individual one");
    } else {
        train_brake(brakes, line);
    }
    brakes.local = line.word("LocalBrake").unwrap_or_default();
    line.set(&mut brakes.hand_brake, "ManualBrake");

    let dynamic = &mut brakes.dynamic;
    dynamic.kind = line.word("DynamicBrake").unwrap_or_default();
    line.set(&mut dynamic.ammeters, "DBAM");
    line.set(&mut dynamic.split_from_pneumatic, "SplitEDPneumaticBrake");
    dynamic.controller_positions = line.get("DBPN").filter(|positions| *positions >= 1).unwrap_or(10);

    line.set(&mut brakes.independent_traxx, "LocalBrakeTraxx");
    line.set(&mut brakes.holding.deceleration, "SBD");
    line.set(&mut brakes.holding.release_delay, "SBDReleaseDelay");
    let spring = &mut brakes.spring;
    line.set(&mut spring.releases_parking, "ReleaseParkingBySpringBrake");
    line.set(&mut spring.releases_parking_with_door_open, "ReleaseParkingBySpringBrakeWhenDoorIsOpen");
    line.set(&mut spring.cuts_off_drive, "SpringBrakeCutsOffDrive");
    line.set(&mut spring.drive_emergency_speed, "SpringBrakeDriveEmergencyVel");
}

const TRAIN_BRAKE_KEYS: &[&str] = &[
    "BCPN",
    "BDelay1",
    "BDelay2",
    "BDelay3",
    "BDelay4",
    "BrakeDelays",
    "BrakeOpModes",
    "BrakeHandle",
    "HAO",
    "HMO",
    "HGDP1",
    "HGDP2",
    "OMP",
    "OPD",
    "LocBrakeHandle",
    "MaxBPMass",
    "ASB",
];

/// `Cntrl.` of a vehicle with a train brake.
fn train_brake(brakes: &mut Brakes, line: &Line) {
    line.set(&mut brakes.handle_positions, "BCPN");
    for (delay, key) in brakes.delays.iter_mut().zip(["BDelay1", "BDelay2", "BDelay3", "BDelay4"]) {
        line.set(delay, key);
    }
    brakes.available_delays = line.word("BrakeDelays").unwrap_or_default();
    brakes.available_modes = line.word("BrakeOpModes").unwrap_or_default();

    brakes.handle = line.word("BrakeHandle").unwrap_or_default();
    if brakes.handle == HandleKind::FD1 {
        line.at().warning("Cntrl. BrakeHandle=FD1 is a valve of the independent brake; taken as none");
        brakes.handle = HandleKind::NoHandle;
    }
    let settings = &mut brakes.handle_settings;
    line.set(&mut settings.automatic_overload, "HAO");
    line.set(&mut settings.manual_overload, "HMO");
    line.set(&mut settings.parameter1, "HGDP1");
    line.set(&mut settings.parameter2, "HGDP2");
    line.set(&mut settings.overload_max_pressure, "OMP");
    line.set(&mut settings.overload_pressure_decrease, "OPD");

    brakes.independent_handle = line.word("LocBrakeHandle").unwrap_or_default();
    if !matches!(
        brakes.independent_handle,
        HandleKind::NoHandle | HandleKind::FD1 | HandleKind::Knorr | HandleKind::West
    ) {
        line.at().warning("Cntrl. LocBrakeHandle: expected one of FD1, Knorr, Westinghouse; taken as none");
        brakes.independent_handle = HandleKind::NoHandle;
    }

    // tonnes, but only if it is given: the default stays 1 kg
    if let Some(mass) = line.get::<f64>("MaxBPMass") {
        brakes.max_pressure_mass = mass * 1000.0;
    }

    let anti_slip = line.text("ASB").map(str::to_ascii_lowercase).unwrap_or_default();
    match AntiSlipBrake::from_word(&anti_slip) {
        Some(AntiSlipBrake::Present) => brakes.anti_slip = AntiSlipBrake::Present,
        Some(kind) if brakes.handle_positions > 0 => brakes.anti_slip = kind,
        Some(_) => line.at().info("Cntrl. ASB isn't used: BCPN isn't over 0"),
        None if anti_slip.is_empty() || anti_slip == "no" || anti_slip == "none" => {}
        None => line.at().warning(format!("Cntrl. ASB={anti_slip}: expected one of Manual, Automatic, Yes")),
    }
}

/// `Blending:`
pub(super) fn blending(def: &mut FizDef, line: &Line) {
    let blending = &mut def.brakes.blending;
    // the original hands its default over as a text of six decimals
    let max_speed = (def.body.max_speed * 1e6).round() / 1e6;
    blending.max_speed = line.or("MED_Vmax", max_speed);
    blending.min_speed = line.or("MED_Vmin", 0.0);
    blending.reference_speed = line.or("MED_Vref", max_speed);
    blending.max_deceleration = line.or("MED_amax", 9.81);
    line.set(&mut blending.ep_correction, "MED_EPVC");
    line.set(&mut blending.load_correction, "MED_Ncor");
    line.set(&mut blending.min_ed_demand, "MED_MinBrakeReqED");
    line.set(&mut blending.ed_force_factor, "MED_FrEDFactor");
    line.set(&mut blending.ed_first_delay, "MED_FirstDelayED");
    line.set(&mut blending.ed_next_delay, "MED_ScndDelayED");
}

/// `DCEMUED:`
pub(super) fn emu_dynamic(def: &mut FizDef, line: &Line) {
    def.brakes.emu_dynamic = EmuDynamicBrake {
        checked_coupler: line.or("CouplerCheck", 0),
        ep_max_speed: line.or("EP_max_Vel", 0.0),
        ep_min_current: line.or("EP_min_Im", 0.0),
        ep_delay: line.or("EP_delay", 0.0),
    };
}

/// `SpringBrake:`
pub(super) fn spring(def: &mut FizDef, line: &Line) {
    let spring = &mut def.brakes.spring;
    spring.present = true;
    spring.volume = line.or("Volume", 1.0);
    line.set(&mut spring.max_force, "MBF");
    line.set(&mut spring.max_set_pressure, "MaxSP");
    line.set(&mut spring.reset_pressure, "ResetP");
    line.set(&mut spring.min_force_pressure, "MinFP");
    line.set(&mut spring.pressure_off, "PressOff");
    line.set(&mut spring.pressure_on, "PressOn");
    line.set(&mut spring.valve_off_area, "ValveOnArea");
    line.set(&mut spring.valve_on_area, "ValveOffArea");
    line.set(&mut spring.valve_pneumatic_area, "ValvePNBArea");
    line.set(&mut spring.control_couplings, "MTC");
}

/// A row of the table of the pressures: position, pipe, cylinder, flow, kind.
pub(super) fn pressure_row(def: &mut FizDef, row: &mut Row) {
    if !row.has(5, "position, pipe pressure, cylinder pressure, flow speed and kind of the brake") {
        return;
    }
    let position = row.number();
    let mut pressure = BrakePressure {
        pipe: row.number(),
        cylinder: row.number(),
        flow_speed: row.number(),
        system: BrakeSystem::Individual,
    };
    let system = row.word();
    if let Some(system) = BrakeSystem::from_word(system) {
        pressure.system = system;
    }
    def.brakes.pressure_table.insert(position, pressure);
}
