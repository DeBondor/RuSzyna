// SPDX-License-Identifier: MPL-2.0
//! What a hit does to one end of a vehicle where the other vehicle is moved by another machine, which does the same to its own: the ends
//! crush, the coupler breaks and the vehicle leaves the rails by the rules of a hit within one machine. The speeds are changed by the
//! caller, for a whole train at once.

use rsz_core::{End, PHYSICS_DT, VehicleId};
use rsz_dynamics::collision::{DRAW_GEAR_CRUSH, EndState, HitInput, hit};

use super::crush::crush_curve_at;
use super::crush_hit::{self, Crushed, Side};
use super::derail::derail;
use crate::couplers::damage::damage_coupler;
use crate::couplers::fitted;
use crate::event::MessageKind;
use crate::fleet::Turn;
use crate::numbers::max;
use crate::settings::CollisionModel;
use crate::types::{Damage, DerailReason, SAFE_COLLISION_SPEED, chance};

/// A hit as it was between the two ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blow {
    /// How fast they closed in \[m/s\].
    pub closing: f64,
    /// Of the other vehicle \[kg\].
    pub other_mass: f64,
    /// What takes part in it on this side and on the other: the trains \[kg\].
    pub trains: [f64; 2],
    /// The other vehicle.
    pub other: VehicleId,
    /// The share of the energy of the relative motion it takes.
    pub loss: f64,
}

/// Damages an end by a hit.
pub fn struck(turn: &mut Turn<'_, '_>, end: End, blow: &Blow) {
    let sound = blow.closing > 0.0
        && blow.closing.is_finite()
        && blow.other_mass > 0.0
        && blow.trains.iter().all(|mass| *mass > 0.0 && mass.is_finite());
    if !turn.settings().crash_damage || !sound {
        return;
    }
    if turn.settings().collisions == CollisionModel::Physical && turn.definition().is_rail() {
        crush(turn, end, blow);
    } else {
        by_speed(turn, end, blow);
    }
}

/// The end crushes by what the buffers of both don't take in. The other end counts as one like this: how it is made and how deep it was
/// crushed is known to its own machine.
fn crush(turn: &mut Turn<'_, '_>, end: End, blow: &Blow) {
    let side = Side::new(turn.id(), turn.definition(), turn.state(), end);
    let own = EndState {
        curve: crush_curve_at(turn.definition(), end),
        crush: side.crush,
    };
    let other = EndState { crush: 0.0, ..own };
    let [mass, other_mass] = blow.trains;
    let reduced = mass * other_mass / (mass + other_mass);
    let result = hit(
        &own,
        &other,
        &HitInput {
            velocity: blow.closing,
            mass1: mass,
            mass2: other_mass,
            restitution: max(1.0 - blow.loss, 0.0).sqrt(),
            stiffness: 0.5 * max(turn.state().couplers[end].parameters.link_stiffness, 1.0),
            // the whole of it at once: it takes less than a second
            dt: 1.0,
            budget: 0.5 * reduced * blow.closing * blow.closing - 2.0 * side.capacity(),
            ..HitInput::default()
        },
    );
    let Some(result) = result else { return };
    let told = Crushed {
        speed: blow.closing * 3.6,
        force: result.force / 1000.0,
    };
    let depth = crush_hit::deepen(turn, &side, result.crush1, &told, blow.other);
    if depth >= DRAW_GEAR_CRUSH && !turn.state().couplers[end].broken {
        damage_coupler(turn, end);
    }
    crush_hit::lose_running_gear(turn, end, &told);
}

/// The rule of the original: the coupler breaks by chance, and past 15 km/h, by the ratio of the masses, the vehicle derails.
fn by_speed(turn: &mut Turn<'_, '_>, end: End, blow: &Blow) {
    let mass = turn.state().body.mass.total;
    let reduced = mass * blow.other_mass / (mass + blow.other_mass);
    let force = reduced * blow.closing * (1.0 + max(1.0 - blow.loss, 0.0).sqrt()) / PHYSICS_DT;
    let strength = fitted(turn.definition(), end).buffer_force;
    if turn.chance(force, 5.0 * (strength + 1.0), chance::COUPLER_DAMAGE) {
        damage_coupler(turn, end);
    }
    let speed = blow.closing * 3.6;
    if speed <= SAFE_COLLISION_SPEED {
        return;
    }
    if !turn.state().body.damage.has(Damage::DERAILED) {
        turn.message(
            MessageKind::BadDriving,
            "physics.collision.collided",
            &[speed],
            Some(blow.other),
        );
    }
    if speed > SAFE_COLLISION_SPEED * (mass / blow.other_mass) {
        derail(turn, DerailReason::Collision);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Rig;
    use crate::settings::Settings;

    fn blow(closing: f64) -> Blow {
        Blow {
            closing,
            other_mass: 80_000.0,
            trains: [21_200.0, 400_000.0],
            other: VehicleId(9),
            loss: 0.5,
        }
    }

    fn after(model: CollisionModel, damage: bool, closing: f64) -> crate::VehicleState {
        let mut rig = Rig::new();
        let settings: &mut Settings = rig.fleet.settings_mut();
        settings.collisions = model;
        settings.crash_damage = damage;
        let id = rig.wagon("wagon");
        rig.fleet
            .with_turn(id, |turn| struck(turn, End::Front, &blow(closing)));
        rig.state(id).clone()
    }

    #[test]
    fn a_hard_hit_crushes_the_end_which_was_struck_and_no_other() {
        let hard = after(CollisionModel::Physical, true, 15.0);
        assert!(
            hard.couplers[End::Front].crush > 0.15,
            "{}",
            hard.couplers[End::Front].crush
        );
        assert!(hard.couplers[End::Front].broken);
        assert_eq!(hard.couplers[End::Rear].crush, 0.0);
        let soft = after(CollisionModel::Physical, true, 1.0);
        assert_eq!(soft.couplers[End::Front].crush, 0.0);
        assert!(!soft.couplers[End::Front].broken);
    }

    #[test]
    fn by_the_rule_of_the_original_a_light_vehicle_derails() {
        let derailed = |closing| {
            after(CollisionModel::Old, true, closing)
                .body
                .damage
                .has(Damage::DERAILED)
        };
        assert!(derailed(10.0));
        assert!(!derailed(1.0));
    }

    #[test]
    fn nothing_breaks_where_nothing_may() {
        for model in [CollisionModel::Physical, CollisionModel::Old] {
            let state = after(model, false, 30.0);
            assert!(!state.couplers[End::Front].broken && !state.body.damage.has(Damage::DERAILED));
        }
        // numbers which make no sense do nothing
        let state = after(CollisionModel::Old, true, f64::NAN);
        assert!(!state.body.damage.has(Damage::DERAILED));
    }
}
