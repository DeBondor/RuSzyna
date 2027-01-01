// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/consistbraking.cpp
//! The braking of a consist driven by induction motors as a whole: its electrodynamic (ED) brakes blended with the
//! electropneumatic (EP) ones, the MED of the .fiz, and the holding brake (`ConsistBrakeBlending`).
//!
//! The vehicle with the driver holds a [`ConsistBlending`]. In each step it
//! 1. sets its controller: without power of its own it takes the position of the one it follows ([`followed_position`]), and
//!    the setting of its speed control; then it works out the setting of the controller and of the speed control;
//! 2. calls [`ConsistBlending::update`] with what it and the vehicles of the consist read now, in their order from the
//!    occupied cab;
//! 3. sets what it gives: the [`LeadOutput`] on itself, with the two of the shunting mode on all, and each [`UnitOutput`]
//!    on its vehicle.
//!
//! A part of the calculation is in `f32`, as in the original, which changes the bits.

mod data;
#[cfg(test)]
mod tests;

pub use data::{
    BlendingFigures, BlendingSettings, BrakeRigging, HoldingBrake, LeadDoors, LeadInput, LeadOutput,
    LeadSpringBrake, UnitInput, UnitOutput,
};

use crate::flags::{BrakeDelays, OperatingModes};
use crate::flow::{max, min};
use crate::kinds::HandleKind;
use serde::{Deserialize, Serialize};

/// The position of a controller with `positions` positions which follows another one, standing at `followed` of
/// `followed_positions`: a driving trailer has the controller of the vehicle it drives.
pub fn followed_position(followed: i32, followed_positions: i32, positions: i32) -> i32 {
    let position = i64::from(followed) * i64::from(positions) / i64::from(followed_positions.max(1));
    position.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

/// The blending of the brakes of a consist (`ConsistBrakeBlending`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConsistBlending {
    /// The force demanded of the ED brake in the step before, N, over which it grows only with a delay (`lastEdDemand`).
    last_ed_demand: f64,
    /// The handing over of the ED brake to the EP one, while it goes on.
    ed_fade: Option<EdFade>,
    figures: BlendingFigures,
}

/// The ED brake being handed over to the EP one by the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct EdFade {
    /// How long it has been, s (`edFadeTime`).
    time: f64,
    /// The force of the ED brakes of the consist as it began, N (`edFadeForce`).
    force: f64,
}

/// The state shared by the parts of a step (`Step`). Forces in N.
#[derive(Default)]
struct Step {
    /// The mass now, kg (`masa`), and the one the deceleration is worked out for (`masamax`).
    mass: f64,
    max_mass: f64,
    axles: u64,
    max_pneumatic: f64,
    max_ed: f64,
    full_ed: f64,
    ed: f64,
    /// The setting of the controller (`eimic`), and how much of the braking it asks for (`LBR`).
    controller: f64,
    braking: f64,
    /// The Traxx-like independent brake (`eim_lb`).
    local_brake: f64,
    max_deceleration: f64,
    door_open: bool,
    demand: f64,
    ed_demand: f64,
    pneumatic_demand: f64,
    saturated: u32,
    /// The most of the speeds over which the ED brakes of the consist give all they can, km/h (`fadeSpeed`).
    fade_speed: f64,
    /// What the demand leaves to the ED brakes, before their delays and the handing over (`wantedED`).
    wanted_ed: f64,
}

impl ConsistBlending {
    /// The sums of the last step.
    pub fn figures(&self) -> &BlendingFigures {
        &self.figures
    }

    /// The force demanded of the ED brake in the last step, N.
    pub fn last_ed_demand(&self) -> f64 {
        self.last_ed_demand
    }

    /// How long the ED brake has been handed over to the EP one, s, while it is.
    pub fn ed_fade_time(&self) -> Option<f64> {
        self.ed_fade.map(|fade| fade.time)
    }

    /// A step of `dt` seconds. `consist` has the lead vehicle too; `outputs` is cleared and gets one for each vehicle.
    pub fn update(
        &mut self,
        lead: &LeadInput,
        consist: &[UnitInput],
        dt: f64,
        outputs: &mut Vec<UnitOutput>,
    ) -> LeadOutput {
        let mut output = LeadOutput {
            shunt_mode: lead.shunt_mode,
            shunt_mode_allowed: lead.shunt_mode_allowed,
            ed_delay_timer: lead.ed_delay_timer,
            ..LeadOutput::default()
        };
        let mut step = Step::default();
        set_control(&mut step, lead, &mut output);
        sum_forces(&mut step, consist);
        compute_deceleration(&mut step, lead, consist);
        update_shunt_mode(&mut step, lead, &mut output);
        self.compute_demand(&mut step, lead, &mut output, dt);
        self.compute_ed_demand(&mut step, lead, &mut output, dt);
        distribute_forces(&mut step, lead, output.ed_fading, consist, outputs, dt);

        self.figures = BlendingFigures {
            mass: step.mass * 0.001,
            axles: step.axles,
            max_deceleration: step.max_deceleration,
            demand: step.demand * 0.001,
            max_pneumatic: step.max_pneumatic * 0.001,
            max_ed: step.max_ed * 0.001,
            full_ed: step.full_ed * 0.001,
            ed: step.ed * 0.001,
            ed_demand: step.ed_demand * 0.001,
            pneumatic_demand: step.pneumatic_demand * 0.001,
            saturated: step.saturated,
        };
        self.last_ed_demand = step.ed_demand;
        output.max_deceleration = step.max_deceleration;
        output
    }

    /// The part of the demand the ED brake takes, brought in with a delay, and the rest left to the pneumatic one.
    fn compute_ed_demand(&mut self, step: &mut Step, lead: &LeadInput, output: &mut LeadOutput, dt: f64) {
        let settings = &lead.unit.settings;
        let allowed = if lead.handle == HandleKind::MHZ_EN57 {
            lead.operating_mode.contains(OperatingModes::MED)
        } else {
            lead.ep_fuse
        };
        if step.braking > settings.min_ed_demand && allowed {
            step.ed_demand = min(step.demand, step.max_ed);
        }
        step.wanted_ed = step.ed_demand;
        if step.ed_demand > self.last_ed_demand {
            // the count goes from minus the delay up to over zero, when the demand may grow for one step
            if output.ed_delay_timer <= 0.0 {
                output.ed_delay_timer += dt;
                if output.ed_delay_timer <= 0.0 {
                    step.ed_demand = min(step.ed_demand, self.last_ed_demand);
                }
            } else {
                step.ed_demand = min(step.ed_demand, self.last_ed_demand);
                output.ed_delay_timer = if step.ed > 0.0 {
                    -settings.ed_next_delay
                } else {
                    -settings.ed_first_delay
                };
            }
        }
        if emergency_loop(lead) || (lead.controller_in_emergency && lead.cylinder_pressure_gain < 0.001) {
            step.ed_demand = 0.0;
            step.wanted_ed = 0.0;
        }
        let counted = self.fade_ed(step, lead, output, dt);
        step.pneumatic_demand = step.demand - counted * settings.ed_force_factor;
    }

    /// The ED brake handed over to the EP one before a stop by the time: its demand lowered, and the force of it the EP brake
    /// counts on, N (`FadeElectrodynamic`).
    fn fade_ed(&mut self, step: &mut Step, lead: &LeadInput, output: &mut LeadOutput, dt: f64) -> f64 {
        /// How much faster than where it is handed over the ED brake comes back, km/h, so that a unit held at that speed on a
        /// falling grade doesn't change its brakes all the time.
        const COMEBACK: f64 = 2.0;
        let settings = &lead.unit.settings;
        let band = if self.ed_fade.is_some() { COMEBACK } else { 0.0 };
        if settings.ed_fade_rate <= 0.0 || step.wanted_ed <= 0.0 || lead.unit.speed > step.fade_speed + band {
            self.ed_fade = None;
            return step.ed;
        }
        let fade = self.ed_fade.get_or_insert(EdFade {
            time: 0.0,
            force: step.ed,
        });
        output.ed_fading = true;
        let rate = settings.ed_fade_rate * step.mass;
        let left = |time: f64| max(0.0, fade.force - rate * max(0.0, time));
        step.ed_demand = min(step.ed_demand, left(fade.time - settings.ed_fade_delay));
        // the EP brake is ahead by the delay, so that its cylinders fill in the meantime
        let counted = min(step.ed, left(fade.time));
        fade.time += dt;
        counted
    }

    /// The braking force demanded of the whole consist.
    fn compute_demand(&self, step: &mut Step, lead: &LeadInput, output: &mut LeadOutput, dt: f64) {
        step.demand = step.max_deceleration * step.braking * step.mass;
        if emergency_loop(lead) || lead.emergency_valve_flow > 0.0 {
            step.demand = step.max_deceleration * step.mass;
        }
        // not while the ED brake is handed over: the EP one has to give the whole demand until it comes back
        let by_share = lead.force_share_control && self.ed_fade.is_none();
        if lead.controller_in_emergency {
            // the friction brakes without the limit of the service braking
            step.demand = max(step.demand, step.max_pneumatic / step.max_mass * step.mass);
        } else if by_share && lead.unit.speed > lead.ed_full_speed && step.max_ed > 0.0 {
            // the second one is never over zero, so nothing is demanded: such a drive goes by the share of its force, which it
            // gets as its ED position, and the air stays out of it
            step.demand = min(step.braking * step.max_ed, step.full_ed);
        }
        let mut holding = lead.holding_brake;
        let released = holding.release(step.controller, dt) && !lead.rolls_back;
        output.holding_timer = holding.release_timer;
        if (output.shunt_mode && !released) || step.door_open {
            let spring = lead.spring_brake;
            let deceleration = if spring.active && spring.replaces_holding {
                0.0
            } else {
                holding.deceleration
            };
            step.demand = max(step.demand, deceleration * step.mass);
        }
        // under way the brake is out of it, and the motors follow the demand at once
        output.traction_limit = if output.shunt_mode {
            holding.traction_allowed()
        } else {
            1.0
        };
    }
}

/// The emergency position of a vehicle whose ED brake the air brake cuts off: full service braking by the air alone.
fn emergency_loop(lead: &LeadInput) -> bool {
    lead.handle_in_emergency && lead.cylinder_pressure_gain < 0.001
}

/// The demand of the integrated controller.
fn set_control(step: &mut Step, lead: &LeadInput, output: &mut LeadOutput) {
    step.controller = min(lead.controller, lead.speed_control);
    output.controller = step.controller;
    output.consist_power = max(0.0, step.controller);
    step.braking = max(-step.controller, 0.0);
    // the AI asks with the handle for a share of the braking, not for its three positions: that goes to the motors, or straight to
    // the air where they have a lever of their own
    step.local_brake = match (lead.unit.traxx_independent_brake, lead.ai_driving) {
        (true, false) => lead.local_brake,
        (true, true) if lead.ed_lever => max(0.0, min(lead.independent_position, 1.0)),
        _ => 0.0,
    };
}

/// The most force of the pneumatic brake of a vehicle, N, with `full_force` kN on all its blocks and `force_per_block` kN
/// on each. The original works the coefficient of friction out with the force on a block in place of the speed and the
/// speed in place of the force (`GetFC` takes the speed first); the braking of every consist comes from that, so it stays.
fn pneumatic_force(unit: &UnitInput, full_force: f64, force_per_block: f64, speed: f64) -> f64 {
    full_force * (unit.friction.coefficient(speed, force_per_block) * unit.weather_factor) * 1000.0
}

/// The masses and the most braking forces, summed over the consist.
fn sum_forces(step: &mut Step, consist: &[UnitInput]) {
    for unit in consist {
        step.max_mass += unit.max_pressure_mass
            + if unit.max_pressure_mass > 1.0 {
                0.0
            } else {
                unit.empty_mass
            }
            + unit.rotating_mass;
        // of a vehicle without blocks the original divides by none of them, and the brakes of all the others are lost in it
        if unit.rigging.blocks() > 0.0 {
            let full = unit.rigging.full_force();
            step.max_pneumatic += pneumatic_force(
                unit,
                full,
                full / unit.rigging.blocks(),
                unit.settings.reference_speed,
            );
        }
        if unit.drive_ready && unit.ed_max_force * f64::from(unit.powered_axles) > 0.0 {
            step.max_ed += unit.ed_max_force * 1000.0 * unit.ed_share;
        }
        if unit.ed_max_force * f64::from(unit.powered_axles) > 0.0 {
            step.fade_speed = max(step.fade_speed, unit.ed_full_speed);
        }
        // not a sum in the original: that of the last vehicle counts
        step.full_ed = min(unit.full_drive_force, 0.0) * 1000.0;
        step.ed -= min(unit.drive_force, 0.0) * 1000.0;
        step.mass += unit.total_mass;
        step.axles += u64::from(unit.rigging.axles);
    }
}

/// The most deceleration of the service braking.
fn compute_deceleration(step: &mut Step, lead: &LeadInput, consist: &[UnitInput]) {
    if consist.is_empty() {
        return; // never in the original, which would divide by no mass
    }
    let rapid = lead.available_delays.contains(BrakeDelays::P | BrakeDelays::R)
        && lead.delay.contains(BrakeDelays::P);
    step.max_deceleration = if rapid { lead.rapid_ratio } else { 1.0 }
        * min(
            step.max_pneumatic / step.max_mass,
            lead.unit.settings.max_deceleration,
        );
}

/// The shunting mode, in which the holding brake works: from a stop until over twice the speed it comes in at, with the doors
/// closed.
fn update_shunt_mode(step: &mut Step, lead: &LeadInput, output: &mut LeadOutput) {
    let spring = lead.spring_brake;
    step.door_open = lead.doors.open() && !(spring.replaces_holding_with_open_door && spring.active);

    let holding_speed = lead.holding_brake.speed;
    if lead.unit.speed < holding_speed
        && (step.controller < 0.0 || step.door_open || lead.electrodynamic_pressure != 0.0)
    {
        output.shunt_mode = true;
    }
    if output.shunt_mode {
        output.shunt_mode_allowed = !step.door_open && step.braking < 0.01;
    }
    if lead.unit.speed > 2.0 * holding_speed && !step.door_open {
        output.shunt_mode = false;
        output.shunt_mode_allowed = lead.cylinder_pressure > 0.2 && step.braking < 0.01;
    }
}

/// The ED and the EP forces shared out: the ED one by what the vehicles can give, the EP one by their axles, but no more
/// than a deceleration of the mass of each.
fn distribute_forces(
    step: &mut Step,
    lead: &LeadInput,
    ed_fading: bool,
    consist: &[UnitInput],
    outputs: &mut Vec<UnitOutput>,
    dt: f64,
) {
    let ed_share = if step.max_ed > 0.0 {
        (step.ed_demand / step.max_ed) as f32
    } else {
        0.0
    };
    outputs.clear();
    outputs.extend(consist.iter().map(|unit| UnitOutput {
        ed_position: if lead.force_share_control && !lead.controller_in_emergency && !ed_fading {
            step.braking
        } else {
            f64::from(ed_share)
        },
        ep_force: (step.pneumatic_demand * f64::from(unit.rigging.axles)) as f32 / step.axles as f32,
        ..UnitOutput::default()
    }));
    spread_over_limits(step, consist, outputs);
    for (unit, output) in consist.iter().zip(outputs) {
        set_independent_position(step, unit, output, dt);
    }
}

/// The EP force over what a vehicle takes moved on to those still under it, until none is over. Each turn but the last
/// leaves a vehicle more which takes no more, so it ends.
fn spread_over_limits(step: &mut Step, consist: &[UnitInput], outputs: &mut [UnitOutput]) {
    loop {
        let mut again = false;
        let mut excess = 0.0_f32;
        for (unit, output) in consist.iter().zip(outputs.iter_mut()) {
            let ed = min(unit.drive_force, 0.0);
            let limit = unit.total_mass * unit.max_ep_deceleration;
            let force = f64::from(output.ep_force);
            if force > 0.01 && force > limit + ed * 1000.0 && !output.saturated {
                let mut over = (-ed * 1000.0 + force - limit * 0.999) as f32;
                output.saturated = true;
                again = true;
                step.saturated += 1;
                if output.ep_force < over {
                    over = output.ep_force;
                }
                output.ep_force -= over;
                if output.ep_force < 0.0 {
                    output.ep_force = 0.0;
                }
                excess += over;
            }
        }
        let share = excess / (consist.len() as f32 - step.saturated as f32);
        for output in outputs.iter_mut().filter(|output| !output.saturated) {
            output.ep_force += share;
        }
        if !again {
            break;
        }
    }
}

/// The valve of the independent brake of a vehicle set for its share of the EP force.
fn set_independent_position(step: &Step, unit: &UnitInput, output: &mut UnitOutput, dt: f64) {
    let settings = &unit.settings;
    let full = unit.rigging.full_force() as f32;
    output.ep_correction_timer = if step.ed > 0.1 {
        0.0
    } else {
        unit.ep_correction_timer + dt
    };
    let corrected = settings.ep_correction
        && (settings.ep_correction_time < 0.0 || output.ep_correction_timer < settings.ep_correction_time);
    let speed = if corrected {
        min(max(unit.speed, settings.min_speed), settings.max_speed)
    } else {
        settings.reference_speed
    } as f32;
    let force_per_block = f64::from(full / unit.rigging.blocks() as f32);
    let most = pneumatic_force(unit, f64::from(full), force_per_block, f64::from(speed)) as f32;
    let position = f64::from(output.ep_force / most);
    output.ep_position = if position > 0.009 {
        // the pressure the springs and the slack adjuster take comes on top
        match unit.rigging.idle_share() {
            Some(idle) => {
                let idle = idle as f32;
                f64::from(idle) + f64::from(1.0 - idle) * position
            }
            None => position,
        }
    } else {
        0.0
    };
    if unit.traxx_independent_brake {
        output.local_brake = Some(step.local_brake);
        output.ep_position = max(output.ep_position, step.local_brake);
    }
}
