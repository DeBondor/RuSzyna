// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/couplers.cpp (CouplerForce, CouplerStretchCheck, coupler_force_physical, coupler_stop_hit)
//! The force between two vehicles.

use rsz_core::End;
use rsz_dynamics::coupler::{EndParameters, PairInput, Stop};

use super::coupling::automatic_coupling;
use super::damage::damage_coupler;
use super::state::CouplerState;
use super::{TOUCHING, fitted, gap_change, physical_at, velocity_difference};

use crate::event::{CouplerSound, Event};
use crate::fleet::Turn;
use crate::settings::CollisionModel;
use crate::types::{CouplingSet, facing_sign, pull_sign};

/// The strength of the damping of the linear model (`CouplerTune`).
const COUPLER_TUNE: f64 = 0.1;
/// Vehicles farther apart than this at the start of a frame may couple by themselves again \[m\].
const PARTED: f32 = 0.05;

/// The coupler of the original: two springs and a damping. What it reads of the definition.
struct Linear {
    buffer_stiffness: f64,
    buffer_travel: f64,
    buffer_force: f64,
    draw_stiffness: f64,
    draw_travel: f64,
    draw_force: f64,
    beta: f64,
    adapter: bool,
}

fn linear(definition: &crate::VehicleDefinition, coupler: &CouplerState, end: End) -> Linear {
    let made = fitted(definition, end);
    Linear {
        buffer_stiffness: made.buffer_stiffness,
        buffer_travel: made.buffer_travel,
        buffer_force: made.buffer_force,
        draw_stiffness: made.draw_stiffness,
        draw_travel: made.draw_travel,
        draw_force: made.draw_force,
        beta: made.beta,
        adapter: coupler.adapter.is_some(),
    }
}

/// How far the buffers of a pair go in \[m\]. With an adapter only those of the automatic coupler count.
fn buffer_travel(one: &Linear, other: &Linear) -> f64 {
    if one.adapter || other.adapter {
        one.buffer_travel.min(other.buffer_travel)
    } else {
        one.buffer_travel + other.buffer_travel
    }
}

/// The force of the coupling at an end \[N\], pulling the vehicle towards its front if above 0 (`CouplerForce`). The vehicle
/// it is joined with is given the same force, as Newton has it, until its own turn.
pub fn coupler_force(turn: &mut Turn<'_, '_>, end: End, dt: f64) -> f64 {
    if physical_at(turn, end) {
        physical(turn, end, dt)
    } else {
        by_springs(turn, end, dt)
    }
}

fn by_springs(turn: &mut Turn<'_, '_>, end: End, dt: f64) -> f64 {
    let Some(neighbour) = turn.state().neighbours[end] else {
        return 0.0;
    };
    let Some(shown) = turn.neighbour(end) else {
        return 0.0;
    };
    let (other_id, other_end) = (shown.id, shown.end);
    let facing = facing_sign(end, other_end);
    let own = turn.state();
    let this = linear(turn.definition(), &own.couplers[end], end);
    let other = linear(shown.definition, shown.coupler(), other_end);

    let other_move = shown.state.body.moved * facing;
    let moved = own.body.moved;
    let opened = if end == End::Front {
        other_move - moved
    } else {
        moved - other_move
    };
    // the ends crushed for good let the buffers meet that much closer
    let crushed = own.couplers[end].crush + shown.coupler().crush;
    let raw_gap = f64::from(neighbour.distance) + 10.0 * opened;
    let gap = if raw_gap < 0.0 {
        (raw_gap + crushed).min(0.0)
    } else {
        raw_gap
    };
    let difference = velocity_difference(own, end, shown.state, other_end);
    let speed = own.body.speed;

    let coupler = &mut turn.state_mut().couplers[end];
    let coupled = !coupler.couplings.is_none();
    let faster = difference.abs();
    // with an adapter the buffers don't clash
    let sound = if gap < 0.0 && coupler.deflection > gap && difference < -0.1 && !this.adapter {
        Some((CouplerSound::BufferClash, faster > 5.0))
    } else if coupled && gap > 0.001 && coupler.deflection <= 0.001 && faster > 0.005 && speed > 1.0 {
        Some((CouplerSound::Stretch, faster > 0.035))
    } else {
        None
    };

    coupler.collides = false;
    coupler.deflection = 0.0;
    if !coupled && neighbour.distance > PARTED {
        coupler.automatic_allowed = true;
    }
    let mut force = 0.0;
    let mut stretched = false;
    let mut pressed = false;
    if coupled || neighbour.distance < 0.0 {
        let most_in = if this.adapter { 0.0 } else { -this.buffer_travel };
        coupler.deflection = clamp(gap, most_in, this.draw_travel);
        // the damping: of this coupler alone without a coupling, otherwise the mean of the two
        let (beta, scale) = if coupled {
            let scale = this.draw_force + this.buffer_force + other.draw_force + other.buffer_force;
            (0.5 * (this.beta + other.beta), 0.5 * scale * COUPLER_TUNE)
        } else {
            (this.beta, (this.draw_force + this.buffer_force) * COUPLER_TUNE)
        };
        let past_travel = gap.abs() - coupler.deflection.abs();
        let deflection = coupler.deflection;
        let spring = |stiffness: f64| {
            let elastic = -stiffness * deflection / 2.0 * pull_sign(end);
            let elastic = if past_travel > 0.0 {
                elastic
            } else {
                elastic * beta
            };
            elastic - scale * difference * beta
        };
        if gap > 0.0 {
            force = spring(this.draw_stiffness + other.draw_stiffness);
            coupler.collides |= gap > this.draw_travel + other.draw_travel;
            stretched = true;
        }
        if gap < 0.0 {
            force = spring(this.buffer_stiffness + other.buffer_stiffness);
            let travel = buffer_travel(&this, &other);
            coupler.collides |= -gap > travel;
            pressed = -gap >= travel.min(TOUCHING);
        }
    }
    if let Some((sound, loud)) = sound {
        turn.emit(Event::CouplerSound { end, sound, loud });
    }
    let force = held_by_mass(turn, end, force, -difference * force.signum(), dt);
    if stretched {
        stretch_check(turn, end, force, this.draw_force, dt);
    }
    if pressed {
        automatic_coupling(turn, end, other_id, other_end);
    }
    give_to_other(turn, end, force);
    force
}

/// A value held between two bounds; the upper one wins if a definition has them the wrong way round (`safe_clamp`).
fn clamp(value: f64, low: f64, high: f64) -> f64 {
    value.max(low).min(high)
}

/// The mass a pair moves apart and together with \[kg\], of a pair too light for the original; none for any other.
///
/// The original lets the couplers of a train at a hand trolley of 150 kg as well. Such a spring throws it farther in a step
/// than it was deflected, and back the farther, until both go at a million km/h; so do the hits of its buffers. The forces and
/// the hits of a pair as light as that are held within what a step can take. All other pairs keep those they have, and so do
/// road vehicles which run into each other, for cars are light and their hits are over in a step.
pub(crate) fn light_pair(turn: &Turn<'_, '_>, end: End) -> Option<f64> {
    /// Pairs from this on never need it: two wagons of 5 t, and none is lighter than 6 t. A loaded trolley is.
    const LIGHT: f64 = 2500.0;
    let other = turn.neighbour(end)?;
    let on_rails = turn.definition().is_rail() && other.definition.is_rail();
    if !on_rails && turn.state().couplers[end].couplings.is_none() {
        return None;
    }
    let (own, other) = (turn.state().body.mass.total, other.state.body.mass.total);
    let mass = own * other / (own + other);
    (mass < LIGHT).then_some(mass)
}

/// The force of a light pair as far as a step can take it: some of the deflection brought back, and of the speed \[m/s\] it
/// works against.
fn held_by_mass(turn: &Turn<'_, '_>, end: End, force: f64, against: f64, dt: f64) -> f64 {
    /// What a step may take of the speed and of the deflection.
    const SHARES: (f64, f64) = (0.25, 0.1);
    let Some(mass) = light_pair(turn, end) else {
        return force;
    };
    let deflection = turn.state().couplers[end].deflection;
    let most = mass * (SHARES.0 * against.max(0.0) + SHARES.1 * deflection.abs() / dt) / dt;
    force.clamp(-most, most)
}

/// The vehicle joined with the end has the same force, along its own axis: turned round once more when the two face each
/// other.
fn give_to_other(turn: &mut Turn<'_, '_>, end: End, force: f64) {
    if turn.state().couplers[end].couplings.is_none() {
        return;
    }
    let Some(neighbour) = turn.state().neighbours[end] else {
        return;
    };
    turn.on(neighbour.vehicle, |other| {
        other.state_mut().couplers[neighbour.end].force = -force * facing_sign(end, neighbour.end);
    });
}

/// A coupler pulled over its strength for more than a second breaks, the likelier the longer (`CouplerStretchCheck`).
fn stretch_check(turn: &mut Turn<'_, '_>, end: End, force: f64, strength: f64, dt: f64) {
    let coupler = &mut turn.state_mut().couplers[end];
    if force.abs() <= strength {
        coupler.stretch_duration = 0.0;
        return;
    }
    coupler.stretch_duration += dt as f32;
    let duration = coupler.stretch_duration;
    // the first second is a leeway for the glitches of the simulation. from then on the chance grows from 10 to 100 percent
    // a second over 10 s
    if turn.settings().crash_damage && duration > 1.0 && turn.random() < f64::from(duration * 0.1) * dt {
        damage_coupler(turn, end);
    }
}

fn physical(turn: &mut Turn<'_, '_>, end: End, dt: f64) -> f64 {
    /// The draw gear deflected more than this jerks the train \[m\].
    const STRETCH: f64 = 0.001;
    let Some(neighbour) = turn.state().neighbours[end] else {
        return 0.0;
    };
    let Some(shown) = turn.neighbour(end) else {
        return 0.0;
    };
    let (other_id, other_end) = (shown.id, shown.end);
    let own = turn.state();
    // the gap as it is now: the distance found at the start of the frame, and the movement of both vehicles since
    let gap = f64::from(neighbour.distance) + gap_change(own, end, own.body.moved, shown.state.body.moved);
    let gap_rate = gap_change(own, end, own.body.velocity, shown.state.body.velocity);
    let other = shown.coupler();
    let other_parameters: EndParameters = other.parameters;
    let coupled = !own.couplers[end].couplings.is_none();
    let adapter = own.couplers[end].adapter.is_some() || other.adapter.is_some();
    let travels = [
        fitted(turn.definition(), end),
        fitted(shown.definition, other_end),
    ]
    .map(|made| made.buffer_travel);
    let moves = own.body.speed > 1.0;
    let input = PairInput {
        gap,
        gap_rate,
        coupled,
        adapter,
        damage: turn.settings().crash_damage,
        crush: own.couplers[end].crush + other.crush,
    };

    let coupler = &mut turn.state_mut().couplers[end];
    if !coupled && neighbour.distance > PARTED {
        coupler.automatic_allowed = true;
    }
    let gap_before = coupler.pair.gap;
    let drawn_before = coupler.pair.draw_gear.deflection;
    let result = coupler
        .pair
        .update(&coupler.parameters, &other_parameters, &input);
    let drawn = coupler.pair.draw_gear.deflection;
    let rate = gap_rate.abs();
    let sound = if gap < 0.0 && gap < gap_before && gap_rate < -0.1 && !adapter {
        Some((CouplerSound::BufferClash, rate > 5.0))
    } else if coupled && moves && drawn > STRETCH && drawn_before <= STRETCH && rate > 0.005 {
        Some((CouplerSound::Stretch, rate > 0.035))
    } else {
        None
    };
    coupler.collides = coupler.pair.stop != Stop::None;
    // for the buffers drawn pressed in: twice the deflection of the buffers of this end
    coupler.deflection = if result.compression > 0.0 {
        -2.0 * result.buffers_deflection
    } else {
        gap.max(0.0)
    };
    // the link pulled past its yield force, which the drivers ease off on
    coupler.stretch_duration = if result.overloaded {
        coupler.stretch_duration + dt as f32
    } else {
        0.0
    };

    if let Some((sound, loud)) = sound {
        turn.emit(Event::CouplerSound { end, sound, loud });
    }
    if result.broken {
        damage_coupler(turn, end);
    }
    if !coupled && gap < 0.0 {
        let travel = if adapter {
            travels[0].min(travels[1])
        } else {
            travels[0] + travels[1]
        };
        if -gap >= travel.min(TOUCHING) {
            automatic_coupling(turn, end, other_id, other_end);
        }
    }
    // a pull draws this vehicle towards the other one
    let force = result.force * -pull_sign(end);
    let force = held_by_mass(turn, end, force, gap_rate * result.force.signum(), dt);
    give_to_other(turn, end, force);
    force
}

/// The hit of a pair whose springs went solid (`coupler_stop_hit`): what it does to the link. Returns whether the vehicles
/// take the hit; not when they part already, nor when the coupling broke.
pub fn stop_hit(turn: &mut Turn<'_, '_>, end: End) -> bool {
    let settings = turn.settings();
    let Some(neighbour) = turn.state().neighbours[end] else {
        return false;
    };
    let own_velocity = turn.state().body.velocity;
    let own_mass = turn.state().body.mass.total;
    let Some(shown) = turn.neighbour(end) else {
        return false;
    };
    // the draw gear went solid with the gap opening, the buffers with it closing
    let rate = gap_change(turn.state(), end, own_velocity, shown.state.body.velocity);
    let closing = match turn.state().couplers[end].pair.stop {
        Stop::None => return false,
        Stop::DrawGear => rate,
        Stop::Buffers => -rate,
    };
    if closing <= 0.0 {
        return false;
    }
    if !settings.crash_damage {
        return true;
    }
    let other_parameters = shown.coupler().parameters;
    let other_mass = shown.state.body.mass.total;
    let coupler = &mut turn.state_mut().couplers[end];
    let hit = coupler.pair.impact(
        &coupler.parameters,
        &other_parameters,
        closing,
        own_mass,
        other_mass,
    );
    let elongation = coupler.pair.elongation;
    // the other vehicle keeps the state of the pair alike
    turn.on(neighbour.vehicle, |other| {
        other.state_mut().couplers[neighbour.end].pair.elongation = elongation
    });
    // with the physical collisions the crush of the ends past the buffers is seen to by them
    if hit.broken || (hit.crushed && settings.collisions != CollisionModel::Physical) {
        damage_coupler(turn, end);
    }
    !hit.broken
}
