// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/airsupply.h, physics/components/braking.h
//! The compressor, the pipes along the train and the brakes: what they keep from step to step.

use rsz_brakes::distributors::DistributorSetup;
use rsz_brakes::{
    AnyDistributor, AnyHandle, BrakeDelays, BrakeStatus, ConsistBlending, DistributorKind, HandleKind,
    HandleParams, OperatingModes, Reservoir,
};
use serde::{Deserialize, Serialize};

use crate::types::state_macro::state;

state! {
    /// A pipe along the train (`TrainPipe`): the brake pipe or the main reservoir pipe.
    pub struct TrainPipe {
        /// The air of the length of the pipe under this vehicle.
        pub reservoir: Reservoir,
        /// Its pressure over the air around \[bar\] (`Pressure`).
        pub pressure: f64,
        /// The step has left the exchange through the hoses to be done (`CouplersPending`).
        pub couplers_pending: bool,
    }

    /// The compressor (`AirCompressor`).
    pub struct Compressor {
        /// It works.
        pub running: bool,
        /// Switched on.
        pub allowed: bool,
        /// The switch on the vehicle itself is on (`allowLocal`).
        pub allowed_locally: bool = true,
        /// The governor stopped it: the pressure went over the top and not yet under the bottom (`governorLock`).
        pub governor_locked: bool,
        /// The second compressor helps it (`secondRunning`).
        pub second_running: bool,
        /// How long it has had its power \[s\] (`powerTime`).
        pub power_time: f64,
        /// The position of the switch of its presets (`listPosition`).
        pub preset: i32,
        /// It starts under this pressure of the main reservoir \[bar\]: that of the definition, or of the cab in use
        /// (`minPressure`).
        pub min_pressure: f64,
        /// It stops over this pressure \[bar\] (`maxPressure`).
        pub max_pressure: f64,
        /// A fault keeps it from starting, as if both pressures were far under zero (`SetFault`).
        pub faulty: bool,
    }

    /// The compressor and the main reservoir (`AirSupply`).
    pub struct AirSupply {
        /// The compressor.
        pub compressor: Compressor,
        /// The air in the main reservoir \[l at 1 bar\] (`CompressedVolume`).
        pub compressed_volume: f64,
        /// The pressure of the main reservoir \[bar\] (`MainReservoirPressure`).
        pub main_reservoir_pressure: f64,
    }

    /// The valve which empties the brake pipe with the main reservoir too low (`EmergencyValve`).
    pub struct EmergencyValve {
        /// It is open.
        pub open: bool,
        /// The air which went through it in the last step.
        pub flow: f64,
    }

    /// The lock of the brake pipe (`PipeLock`).
    pub struct PipeLock {
        /// The pipe is locked.
        pub locked: bool,
        /// The button which unlocks it is pressed.
        pub unlock_pressed: bool,
    }

    /// The electrodynamic brake (`ElectrodynamicBrake`).
    pub struct ElectrodynamicBrake {
        /// It brakes (`DynamicBrakeFlag`).
        pub on: bool,
        /// It works, in a multiple unit (`DynamicBrakeEMUStatus`).
        pub unit_works: bool = true,
        /// The position of its own controller, 0 to 1 (`DynamicBrakeCtrlPos`).
        pub controller: f64,
        /// The resistance the brake works on now \[ohm\]; starts with that of the definition (`DynamicBrakeRes`).
        pub resistance: f64 = 5.8,
        /// The fans of the braking resistor run.
        pub resistor_fans: bool,
        /// How long they have run past the need \[s\].
        pub resistor_fans_timer: f64,
    }

    /// The blending of the electrodynamic and the electropneumatic brake (`BrakeBlending`).
    pub struct Blending {
        /// How long the force of the EP brake has been corrected \[s\] (`MED_EPVC_CurrentTime`).
        pub ep_correction_timer: f64,
        /// The count of the delay of the ED brake \[s\] (`MED_ED_DelayTimer`).
        pub ed_delay_timer: f64,
        /// The ED brake fades with the time and not with the speed, as the lead vehicle has it (`edFading`).
        pub ed_fading: bool,
        /// How long ago the lead vehicle said so \[s\] (`edFadingAge`).
        pub ed_fading_age: f64,
    }

    /// The spring brake (`SpringBrake`).
    pub struct SpringBrake {
        /// The air which holds the spring back.
        pub cylinder: Reservoir = Reservoir::new(1.0),
        /// Switched on in service (`Activate`).
        pub activate: bool,
        /// Connected; off, it is shut off for a fault (`ShuttOff`), as it also is in a vehicle without one.
        pub connected: bool,
        /// The rod of the emergency release is pulled (`Release`).
        pub release: bool,
        /// Ready to brake: the spring is tensioned (`IsReady`).
        pub ready: bool,
        /// It brakes (`IsActive`).
        pub active: bool,
        /// The pressure in its cylinder \[bar\] (`SBP`).
        pub pressure: f64,
    }

    /// The positions of the levers of the brakes.
    pub struct BrakeLevers {
        /// The position of the driver's valve, -2 cut off (`BrakeCtrlPos`).
        pub handle: i32 = -2,
        /// The same with the parts between the positions (`fBrakeCtrlPos`).
        pub handle_real: f64,
        /// The position of the cap of an FV4a (`BrakeCtrlPos2`).
        pub handle_cap: f64,
        /// The position the driver's valve is heading for smoothly (`BrakeCtrlPosR`).
        pub handle_smooth: f64 = -2.0,
        /// The pressure of the pipe the table of the definition has for the position of the handle, as it was last moved \[bar\]
        /// (`actualPressure`): 0 of a handle still cut off as the vehicle was put down, whatever the table says.
        pub table_pressure: f64,
        /// The independent brake, 0 to 1 (`LocalBrakePosA`).
        pub independent: f64,
        /// The independent brake asked for through the electropneumatic one of a unit, 0 to 1 (`LocalBrakePosAEIM`).
        pub independent_eim: f64,
        /// The notch of the hand brake, 0 to 20 (`ManualBrakePos`).
        pub hand_brake: i32,
    }

    /// Everything about the brakes of the vehicle (`Braking`).
    pub struct BrakeState {
        /// The distributor with its reservoirs and cylinders (`Hamulec`).
        pub distributor: Box<AnyDistributor> =
            Box::new(AnyDistributor::new(DistributorKind::NoValve, &DistributorSetup::default())),
        /// The driver's valve (`Handle`).
        pub handle: Box<AnyHandle> = Box::new(AnyHandle::new(HandleKind::NoHandle, &HandleParams::default())),
        /// The valve of the independent brake (`LocHandle`).
        pub independent_handle: Box<AnyHandle> =
            Box::new(AnyHandle::new(HandleKind::NoHandle, &HandleParams::default())),
        /// The levers.
        pub levers: BrakeLevers,
        /// The pressure in the brake cylinders \[bar\] (`BrakePress`).
        pub cylinder_pressure: f64,
        /// How fast it changes, over about a second \[bar/s\].
        pub cylinder_pressure_rate: f64,
        /// The pressure the independent brake gives the cylinders \[bar\] (`LocBrakePress`).
        pub independent_cylinder_pressure: f64,
        /// The pressure the brake pipe gives the cylinders \[bar\] (`PipeBrakePress`).
        pub pipe_cylinder_pressure: f64,
        /// The pressure in the control reservoir \[bar\] (`CntrlPipePress`). It starts with the pressure of the brake pipe.
        pub control_reservoir_pressure: f64,
        /// The pressure of the brake pipe over the train, as the vehicle with the driver measures it \[bar\]
        /// (`EqvtPipePress`).
        pub equivalent_pipe_pressure: f64,
        /// The pressure the stabiliser of the driver's valve holds \[bar\] (`LimPipePress`).
        pub pipe_limiter_pressure: f64,
        /// How fast the stabiliser lets the pressure go (`ActFlowSpeed`).
        pub stabiliser_speed: f64,
        /// The air in the auxiliary reservoir (`Volume`).
        pub reservoir_air: f64,
        /// The air which went into the cylinders in the step (`dpBrake`).
        pub brake_flow: f64,
        /// The air which went out of the brake pipe (`dpPipe`).
        pub pipe_flow: f64,
        /// The air which went through the driver's valve (`dpMainValve`).
        pub handle_flow: f64,
        /// The air which went through the valve of the independent brake (`dpLocalValve`).
        pub independent_flow: f64,
        /// The emergency valve.
        pub emergency_valve: EmergencyValve,
        /// The lock of the brake pipe.
        pub pipe_lock: PipeLock,
        /// The buttons with a freely chosen meaning are pressed (`UniversalBrakeButtonActive`).
        pub universal_buttons: [bool; 3],
        /// The load setting: the index of the highest pressure of the cylinders, 1 empty, 2 half, 3 loaded; 0, the brake
        /// has none (`LoadFlag`).
        pub load_setting: i32,
        /// The ratio of the levers of the rigging for that setting (`BrakeCylMult[0]`).
        pub lever_ratio: f64,
        /// What the brake is doing (`BrakeStatus`).
        pub status: BrakeStatus,
        /// The alarm chain is pulled (`AlarmChainFlag`).
        pub alarm_chain: bool,
        /// The delay it is set to (`BrakeDelayFlag`).
        pub delay_setting: BrakeDelays,
        /// The AI cut the brake out while checking the train.
        pub cut_out_by_inspector: bool,
        /// The mode the driver chose (`BrakeOpModeFlag`).
        pub operating_mode: OperatingModes,
        /// The force of one brake shoe \[N\] (`UnitBrakeForce`).
        pub unit_force: f64,
        /// How long since the wheels slipped \[s\] (`AntiSlipTimer`).
        pub anti_slip_timer: f64,
        /// The fuse of the electropneumatic brake is in (`EpFuse`).
        pub ep_fuse: bool = true,
        /// The EP brake asked for, 0 to 1 (`EpForce`).
        pub ep_force: f64,
        /// The driver asked for the test of the SHP (`s_CAtestebrake`).
        pub cab_signal_test: bool,
        /// The electrodynamic brake.
        pub electrodynamic: ElectrodynamicBrake,
        /// The blending.
        pub blending: Blending,
        /// The blending over the whole train, of the vehicle it is driven from (`brakeBlending`).
        pub consist_blending: ConsistBlending,
        /// How long power has been asked for without a break, for the holding brake to let go \[s\].
        pub holding_release_timer: f64,
        /// How much of their force the motors may give with the holding brake on, 0 to 1, as the lead vehicle has it
        /// (`HoldingBrake::tractionLimit`).
        pub holding_traction_limit: f64 = 1.0,
        /// The spring brake.
        pub spring: SpringBrake,
    }

    /// The air of the vehicle.
    pub struct AirState {
        /// The compressor and the main reservoir.
        pub supply: AirSupply,
        /// The brake pipe.
        pub brake_pipe: TrainPipe,
        /// The main reservoir pipe.
        pub main_pipe: TrainPipe,
        /// The air of the springs the body stands on \[l of free air\], of a vehicle which has them (`AirSuspension`).
        pub suspension_air: f64,
        /// The brakes.
        pub brakes: BrakeState,
    }
}

/// Which of the two pipes along the train.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PipeKind {
    /// The brake pipe (`brakePipe`).
    Brake,
    /// The main reservoir pipe (`mainPipe`).
    Main,
}

impl AirState {
    /// One of the pipes.
    pub fn pipe(&self, kind: PipeKind) -> &TrainPipe {
        match kind {
            PipeKind::Brake => &self.brake_pipe,
            PipeKind::Main => &self.main_pipe,
        }
    }

    /// One of the pipes, to change it.
    pub fn pipe_mut(&mut self, kind: PipeKind) -> &mut TrainPipe {
        match kind {
            PipeKind::Brake => &mut self.brake_pipe,
            PipeKind::Main => &mut self.main_pipe,
        }
    }
}

impl Blending {
    /// What the lead vehicle has the electrodynamic brake of this one do, in each of its steps (`SetFading`).
    pub(crate) fn set_fading(&mut self, fading: bool) {
        self.ed_fading = fading;
        self.ed_fading_age = 0.0;
    }

    /// A vehicle no lead one has reached for a second, its control coupling gone say, has its brake fade with the speed again
    /// (`AgeFading`).
    pub(crate) fn age_fading(&mut self, dt: f64) {
        if self.ed_fading {
            self.ed_fading_age += dt;
            self.ed_fading = self.ed_fading_age <= 1.0;
        }
    }
}
