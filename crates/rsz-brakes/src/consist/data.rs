// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/consistbraking.cpp, physics/components/braking.h, physics/components/pneumatics.cpp (UpdateStopBrakeRelease)
//! What the blending of the brakes of a consist is told of the vehicles, and what it tells them.

use crate::flags::{BrakeDelays, OperatingModes};
use crate::flow::{max, min};
use crate::friction::FrictionPair;
use crate::kinds::HandleKind;
use serde::{Deserialize, Serialize};

/// The brake of a vehicle between the air and the blocks, from its definition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrakeRigging {
    /// The force of the piston of a cylinder for a bar in it, kN (`pressureToForce`).
    pub pressure_to_force: f64,
    /// The highest pressure in the cylinders, bar (`maxCylinderPressure[0]`).
    pub max_pressure: f64,
    /// The force of the return springs, kN.
    pub spring_force: f64,
    /// The ratio of the levers (`leverRatio[0]`).
    pub lever_ratio: f64,
    /// The resistance of the slack adjuster, kN.
    pub slack_adjuster_force: f64,
    /// How many cylinders there are.
    pub cylinder_count: u32,
    /// The efficiency of the levers.
    pub efficiency: f64,
    /// How many axles there are, driven or not.
    pub axles: u32,
    /// How many blocks there are on an axle (`NBpA`).
    pub blocks_per_axle: u32,
}

impl BrakeRigging {
    /// The force on all the blocks with the highest pressure in the cylinders, kN (`Nmax`).
    pub fn full_force(&self) -> f64 {
        ((self.pressure_to_force * self.max_pressure - self.spring_force) * self.lever_ratio
            - self.slack_adjuster_force)
            * f64::from(self.cylinder_count)
            * self.efficiency
    }

    /// How many blocks there are.
    pub(super) fn blocks(&self) -> f64 {
        f64::from(self.axles) * f64::from(self.blocks_per_axle)
    }

    /// The share of the highest pressure which only overcomes the springs and the slack adjuster. None for a definition
    /// without what it is worked out from.
    pub(super) fn idle_share(&self) -> Option<f64> {
        (self.pressure_to_force * self.lever_ratio * self.max_pressure != 0.0).then(|| {
            (self.slack_adjuster_force / self.lever_ratio + self.spring_force)
                / (self.pressure_to_force * self.max_pressure)
        })
    }
}

/// How a vehicle blends its brakes: the `MED_*` keys of a .fiz.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlendingSettings {
    /// The highest speed the momentary force of the EP brake is worked out for, km/h (`MED_Vmax`).
    pub max_speed: f64,
    /// The lowest one, km/h (`MED_Vmin`).
    pub min_speed: f64,
    /// The speed its available force is worked out for, km/h (`MED_Vref`).
    pub reference_speed: f64,
    /// The most deceleration of the service braking, m/s^2 (`MED_amax`).
    pub max_deceleration: f64,
    /// The force of the EP brake is corrected by the speed while there is no electrodynamic one (`MED_EPVC`).
    pub ep_correction: bool,
    /// How long, s; under zero for good (`MED_EPVC_Time`).
    pub ep_correction_time: f64,
    /// The demand up to which only the EP brake works, 0 to 1 (`MED_MinBrakeReqED`).
    pub min_ed_demand: f64,
    /// What the force of the electrodynamic brake counts for (`MED_FrEDFactor`).
    pub ed_force_factor: f64,
    /// The delay of the electrodynamic brake coming in, s (`MED_FirstDelayED`).
    pub ed_first_delay: f64,
    /// The delay of each growth of it after that, s (`MED_ScndDelayED`).
    pub ed_next_delay: f64,
    /// Before a stop the electrodynamic brake is handed over to the EP one by the time and not by the speed: the deceleration
    /// it gives up in a second, m/s^3 (`EdFadeRate`, in the newer original only, feat/36wea-physics); 0, by the speed.
    pub ed_fade_rate: f64,
    /// How long before the electrodynamic brake the EP one starts then, for its cylinders to fill, s (`EdFadeDelay`).
    pub ed_fade_delay: f64,
}

impl Default for BlendingSettings {
    /// What a definition which says nothing of them gives.
    fn default() -> Self {
        Self {
            max_speed: 0.0,
            min_speed: 0.0,
            reference_speed: 0.0,
            max_deceleration: 9.81,
            ep_correction: false,
            ep_correction_time: 7.0,
            min_ed_demand: 0.0,
            ed_force_factor: 1.0,
            ed_first_delay: 0.0,
            ed_next_delay: 0.0,
            ed_fade_rate: 0.0,
            ed_fade_delay: 0.0,
        }
    }
}

/// The holding brake: it holds the consist standing and lets go once power is demanded.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HoldingBrake {
    /// The deceleration it holds with, m/s^2 (`SBD`).
    pub deceleration: f64,
    /// How long power has to be demanded before it lets go, s (`SBDReleaseDelay`).
    pub release_delay: f64,
    /// How long it has been demanded without a break, s.
    pub release_timer: f64,
    /// It comes in under this speed and is off again over twice of it, km/h (`HoldingSpeed`).
    pub speed: f64,
    /// It lets go only once the motors of the train give this many times the force the grade pulls it back with
    /// (`HoldingRelease`, [`LeadInput::rolls_back`]); 0, whatever they give.
    pub release_force: f64,
}

impl Default for HoldingBrake {
    /// What a definition which says nothing of it gives.
    fn default() -> Self {
        Self {
            deceleration: 0.0,
            release_delay: 0.0,
            release_timer: 0.0,
            speed: 0.5,
            release_force: 0.0,
        }
    }
}

impl HoldingBrake {
    /// How much of their force the motors may give with the brake on, 0 to 1: none until power has been demanded for the
    /// delay, then more by the second. Without a delay, or with a brake which waits for the motors, all of it
    /// (`TractionAllowed`, in the newer original only, eu07/maszyna#576).
    pub fn traction_allowed(&self) -> f64 {
        /// The share they get back in a second.
        const RISE: f64 = 0.4;
        if self.release_delay > 0.0 && self.release_force <= 0.0 {
            min(max((self.release_timer - self.release_delay) * RISE, 0.0), 1.0)
        } else {
            1.0
        }
    }

    /// Whether the brake lets go in a step with this demand, over zero for power (`UpdateStopBrakeRelease`). No demand
    /// starts the count again.
    pub fn release(&mut self, demand: f64, dt: f64) -> bool {
        if demand <= 0.0 {
            self.release_timer = 0.0;
            return false;
        }
        // the step in which the demand comes is its time 0, so without a delay the brake lets go at once
        let released = self.release_timer >= self.release_delay;
        self.release_timer += dt;
        released
    }
}

/// What the blending reads of a vehicle of the consist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UnitInput {
    /// The brake between the air and the blocks.
    pub rigging: BrakeRigging,
    /// What rubs.
    pub friction: FrictionPair,
    /// The share of the friction the weather leaves ([`crate::DistributorBase::weather_factor`]).
    pub weather_factor: f64,
    /// How it blends.
    pub settings: BlendingSettings,
    /// The mass the highest pressure is given from, kg (`MaxBPMass=`); up to 1 for a definition without it.
    pub max_pressure_mass: f64,
    /// The mass of the empty vehicle, kg.
    pub empty_mass: f64,
    /// The mass which its rotating parts add, kg (`Mred`).
    pub rotating_mass: f64,
    /// The mass now, kg.
    pub total_mass: f64,
    /// The speed, km/h, without a sign.
    pub speed: f64,
    /// It has an independent brake as the Traxx (`LocHandleTimeTraxx`).
    pub traxx_independent_brake: bool,
    /// The most force of the electrodynamic brake, kN (`Fh`).
    pub ed_max_force: f64,
    /// The speed over which it gives all it can, km/h (`Vh1`).
    pub ed_full_speed: f64,
    /// How many axles are driven.
    pub powered_axles: u32,
    /// The most the EP brake may decelerate it before the force goes to the others, m/s^2 (`edep`).
    pub max_ep_deceleration: f64,
    /// The drive can brake: the line breaker is closed, a direction is set, and it isn't an emergency braking by the air alone.
    pub drive_ready: bool,
    /// The share of its most force the inverters at work can brake with: 1 with all of them; with some out theirs, or none, by
    /// the vehicle (`BrakingShare`).
    pub ed_share: f64,
    /// The force of the drive at its present setting, kN, under zero in braking (`Fmax`).
    pub drive_force: f64,
    /// The same at a full setting, kN (`Fful`).
    pub full_drive_force: f64,
    /// How long the force of the EP brake has been corrected, s: what [`UnitOutput::ep_correction_timer`] was.
    pub ep_correction_timer: f64,
}

/// What the blending sets on a vehicle of the consist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UnitOutput {
    /// How much its electrodynamic brake is to give, 0 to 1 (`anPos`).
    pub ed_position: f64,
    /// Where the valve of its independent brake stands for the EP brake, from 0 (`independentPositionEim`). Over 1 when
    /// it is asked for more than the highest pressure gives.
    pub ep_position: f64,
    /// The setting of its Traxx-like independent brake, for a vehicle with one (`eim_localbrake`).
    pub local_brake: Option<f64>,
    /// How long the force of the EP brake has been corrected, s; given back in the next step.
    pub ep_correction_timer: f64,
    /// The force its EP brake is asked for, N.
    pub ep_force: f32,
    /// It takes no more of the EP force.
    pub saturated: bool,
}

/// The doors of the vehicle with the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadDoors {
    /// Those of the left and of the right side are closed, with their steps.
    pub closed: [bool; 2],
    /// The doors open only with a permit.
    pub permit_needed: bool,
    /// The sides have it.
    pub permitted: [bool; 2],
}

impl Default for LeadDoors {
    /// Closed.
    fn default() -> Self {
        Self {
            closed: [true; 2],
            permit_needed: false,
            permitted: [false; 2],
        }
    }
}

impl LeadDoors {
    /// They are open, or may be opened any moment.
    pub fn open(&self) -> bool {
        self.closed != [true; 2] || (self.permit_needed && self.permitted != [false; 2])
    }
}

/// The spring brake of the vehicle with the driver.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadSpringBrake {
    /// It brakes.
    pub active: bool,
    /// It takes the place of the holding brake (`ReleaseParkingBySpringBrake`).
    pub replaces_holding: bool,
    /// It does so with a door open too (`ReleaseParkingBySpringBrakeWhenDoorIsOpen`).
    pub replaces_holding_with_open_door: bool,
}

/// What the blending reads of the vehicle with the driver, beside what it reads of every one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LeadInput {
    /// What it reads of it as of every vehicle. The vehicle is among those of the consist too.
    pub unit: UnitInput,
    /// The setting of the integrated controller, -1 for full braking to 1 for full power (`eimic`).
    pub controller: f64,
    /// The setting the speed control wants; the lower one counts (`eimicSpeedCtrl`).
    pub speed_control: f64,
    /// The AI drives, which works the Traxx-like independent brake itself.
    pub ai_driving: bool,
    /// The setting of that brake, 0 to 1 (`eim_localbrake`).
    pub local_brake: f64,
    /// Its motors have a brake lever of their own (`SplitEDPneumaticBrake`), so a Traxx-like independent brake the AI sets goes
    /// straight to the air.
    pub ed_lever: bool,
    /// Where the lever of the independent brake stands, 0 to 1 (`IndependentPosition`).
    pub independent_position: f64,
    /// The controller stands in an emergency brake position which leaves the brake pipe charged (`IsMainCtrlEmergencyLoop`).
    pub controller_in_emergency: bool,
    /// The delay settings of its distributor.
    pub available_delays: BrakeDelays,
    /// The one set.
    pub delay: BrakeDelays,
    /// The ratio of the rapid brake (`RM=`).
    pub rapid_ratio: f64,
    /// The model of the driver's valve.
    pub handle: HandleKind,
    /// The mode of the train brake.
    pub operating_mode: OperatingModes,
    /// The fuse of the EP brake is on.
    pub ep_fuse: bool,
    /// The driver's valve is in the emergency position ([`crate::HandlePosition::Emergency`]).
    pub handle_in_emergency: bool,
    /// The air through the emergency valve in the last step.
    pub emergency_valve_flow: f64,
    /// The share of the pressure in the cylinders its electrodynamic brake follows (`abed`); with 0 the air brake cuts
    /// that one off.
    pub cylinder_pressure_gain: f64,
    /// The speed over which its electrodynamic brake gives all it can, km/h (`Vh1`).
    pub ed_full_speed: f64,
    /// The drive is set by the share of its force and not by the force (`ScndS`).
    pub force_share_control: bool,
    /// What its train brake alone asks for, bar ([`crate::Distributor::electrodynamic_pressure`]).
    pub electrodynamic_pressure: f64,
    /// The pressure in its cylinders, bar.
    pub cylinder_pressure: f64,
    /// Its doors.
    pub doors: LeadDoors,
    /// Its spring brake.
    pub spring_brake: LeadSpringBrake,
    /// Its holding brake, with what [`LeadOutput::holding_timer`] was.
    pub holding_brake: HoldingBrake,
    /// The motors of the train don't give what [`HoldingBrake::release_force`] asks for yet.
    pub rolls_back: bool,
    /// The holding brake works: what [`LeadOutput::shunt_mode`] was.
    pub shunt_mode: bool,
    /// What [`LeadOutput::shunt_mode_allowed`] was.
    pub shunt_mode_allowed: bool,
    /// The count of the delay of the electrodynamic brake, s: what [`LeadOutput::ed_delay_timer`] was.
    pub ed_delay_timer: f64,
}

/// What the blending sets on the vehicle with the driver, beside what it sets on every one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LeadOutput {
    /// The most deceleration of the service braking of the consist, m/s^2, which the driver goes by.
    pub max_deceleration: f64,
    /// The setting of the controller which counts (`eimicReal`).
    pub controller: f64,
    /// The power demanded, 0 to 1, to send down the consist (`integratedController`).
    pub consist_power: f64,
    /// The shunting mode, in which the holding brake works (`ShuntMode`). For every vehicle of the consist.
    pub shunt_mode: bool,
    /// `ShuntModeAllow`, for every vehicle of the consist.
    pub shunt_mode_allowed: bool,
    /// The count of the holding brake, s.
    pub holding_timer: f64,
    /// The count of the delay of the electrodynamic brake, s.
    pub ed_delay_timer: f64,
    /// How much of their force the motors may give, 0 to 1, for every vehicle of the consist (`tractionLimit`).
    pub traction_limit: f64,
    /// The electrodynamic brake is handed over by the time, for every vehicle of the consist (`edFading`): what it is asked for
    /// has the fading in it.
    pub ed_fading: bool,
}

/// The sums of the last step, for the debug screen and for whoever writes a log of the braking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlendingFigures {
    /// The mass of the consist, t (`masa`).
    pub mass: f64,
    /// Its axles (`Osie`).
    pub axles: u64,
    /// The most deceleration of the service braking, m/s^2 (`amax`).
    pub max_deceleration: f64,
    /// The force demanded, kN (`Fzad`).
    pub demand: f64,
    /// The most force of the pneumatic brake, kN (`FmaxPN`).
    pub max_pneumatic: f64,
    /// The most force of the electrodynamic brake, kN (`FmaxED`).
    pub max_ed: f64,
    /// The force of the electrodynamic brake of the last vehicle at a full setting, kN, zero or under it (`FfulED`).
    pub full_ed: f64,
    /// The force of the electrodynamic brake now, kN (`FrED`).
    pub ed: f64,
    /// The force demanded of the electrodynamic brake, kN (`FzadED`).
    pub ed_demand: f64,
    /// The force demanded of the pneumatic brake, kN (`FzadPN`).
    pub pneumatic_demand: f64,
    /// How many vehicles take no more of the EP force (`nPrzekrF`).
    pub saturated: u32,
}
