// SPDX-License-Identifier: MPL-2.0
//! Trains of two machines which run into each other, seen from the simulation of one of them.
//!
//! The physics here works the hit out for the own train against the other one as it is shown, which is where the other machine has it at the
//! present. What that did to the own train is measured by its momentum, and told to the session ([`rsz_net::contact`]). The verdict which
//! comes back is the same for both machines, and what is missing to it, or too much, is given to the whole own train.

use rsz_core::{End, VehicleId};
use rsz_net::contact::{Contact, Ends, Struck, Verdict};
use rsz_physics::VehicleCommand;
use rsz_physics::couplers::velocity_difference;

use crate::sim::Simulation;
use crate::sim::placing::train_of;

/// Ends nearer than this are watched \[m\].
const NEAR: f64 = 15.0;
/// More slowly than this trains meet to be coupled, and there is nothing to be agreed on \[m/s\].
const GENTLE: f64 = 0.3;
/// A hit is told of after so many frames, or as soon as the ends part ...
const FRAMES: u32 = 4;
/// ... and the same two ends hit each other again so many frames later at the soonest.
const AGAIN: u32 = 75;
/// So many frames after the verdict nothing but the verdict counts. The other train is still shown as it was before it came there.
const VERDICT_HOLDS: u32 = 25;
/// Ends this far from each other touch no more \[m\].
const APART: f64 = 0.05;
/// The hit of two ends gives them back this share of their speed at most.
const MOST_BOUNCE: f64 = 1.0;

/// An own end with the end of another machine's train before it.
#[derive(Clone, Copy, Debug)]
struct Meeting {
    ends: Ends,
    /// The momentum of the own train towards the other one after the last frame, and how much it changed in it by itself \[N s\].
    momentum: f64,
    trend: f64,
    /// How fast the ends close in \[m/s\].
    closing: f64,
    hit: Option<Hit>,
    seen: bool,
}

#[derive(Clone, Copy, Debug)]
struct Hit {
    /// How fast the ends closed in before they touched \[m/s\].
    closing: f64,
    /// What it did to the own train up to now, pushing it away from its end \[N s\].
    felt: f64,
    frames: u32,
    is_told: bool,
    /// The frame the verdict came in.
    settled: Option<u32>,
}

/// What came of a frame for a meeting.
#[derive(Clone, Copy, Debug, PartialEq)]
enum News {
    Nothing,
    /// A hit is to be told of: how fast the ends closed in, and what the own train has felt.
    Hit(f64, f64),
    /// So much more than the verdict was felt, which is to be taken back.
    TooMuch(f64),
}

/// The ends of the own trains which other trains come near to.
#[derive(Debug, Default)]
pub(super) struct Contacts {
    meetings: Vec<Meeting>,
}

/// The mass of a train \[kg\], and its momentum the way an end of one of its vehicles looks \[N s\].
fn train(simulation: &Simulation, vehicle: VehicleId, end: End) -> (f64, f64) {
    let (mut mass, mut momentum) = (0.0, 0.0);
    for (id, same_way) in train_of(&simulation.rail, vehicle) {
        if let Some(body) = simulation.vehicles().fleet().vehicle(id) {
            let own = body.state.body.mass.total;
            let way = if same_way { end.sign() } else { -end.sign() };
            mass += own;
            momentum += own * body.state.body.velocity * way;
        }
    }
    (mass, momentum)
}

impl Contacts {
    /// Looks at the own trains after a frame. `time` is that of the world. Gives the hits which are to be told of.
    pub fn look(&mut self, simulation: &mut Simulation, time: f64) -> Vec<Contact> {
        self.meetings.iter_mut().for_each(|meeting| meeting.seen = false);
        let vehicles = simulation.vehicles();
        let mut contacts = Vec::new();
        let mut too_much = Vec::new();
        for own in vehicles.own_vehicles() {
            let id = own.id();
            let Some(body) = vehicles.fleet().vehicle(id) else {
                continue;
            };
            // cars hit each other by rules of their own
            if own.stock.definition.category_flag() != 1 {
                continue;
            }
            for end in End::BOTH {
                let Some(neighbour) = &body.state.neighbours[end] else {
                    continue;
                };
                let distance = f64::from(neighbour.distance);
                let is_free = body.state.couplers[end].couplings.0 == 0;
                let is_shown = |id| vehicles.vehicle(id).is_some_and(|vehicle| vehicle.is_replica());
                if !is_free || distance > NEAR || !is_shown(neighbour.vehicle) {
                    continue;
                }
                let Some(other) = vehicles.fleet().vehicle(neighbour.vehicle) else {
                    continue;
                };
                let ends = Ends {
                    vehicle: id,
                    end,
                    other: neighbour.vehicle,
                    other_end: neighbour.end,
                };
                let closing = end.sign() * velocity_difference(&body.state, end, &other.state, neighbour.end);
                let (_, momentum) = train(simulation, id, end);
                match self.meeting(ends, momentum, closing, distance) {
                    News::Nothing => {}
                    News::Hit(closing, felt) => contacts.push(Contact {
                        ends,
                        time,
                        closing,
                        mass: body.state.body.mass.total,
                        other_mass: other.state.body.mass.total,
                        felt,
                    }),
                    News::TooMuch(impulse) => too_much.push((id, end, impulse)),
                }
            }
        }
        self.meetings.retain(|meeting| meeting.seen);
        for (vehicle, end, impulse) in too_much {
            self.push(simulation, vehicle, end, -impulse);
        }
        contacts
    }

    /// Goes on with one of them.
    fn meeting(&mut self, ends: Ends, momentum: f64, closing: f64, distance: f64) -> News {
        let Some(known) = self.meetings.iter_mut().find(|meeting| meeting.ends == ends) else {
            self.meetings.push(Meeting {
                ends,
                momentum,
                trend: 0.0,
                closing,
                hit: None,
                seen: true,
            });
            return News::Nothing;
        };
        known.seen = true;
        let before = *known;
        (known.momentum, known.closing) = (momentum, closing);
        // brakes turn round with the train, gravity doesn't; which of them it was matters little for so short a time
        let trend = if before.trend * before.momentum < 0.0 {
            -before.trend.abs().copysign(before.momentum)
        } else {
            before.trend
        };
        let felt = (before.momentum + trend - momentum).max(0.0);
        let Some(hit) = &mut known.hit else {
            if distance <= 0.0 && before.closing > GENTLE {
                known.hit = Some(Hit {
                    closing: before.closing,
                    felt,
                    frames: 1,
                    is_told: false,
                    settled: None,
                });
            } else {
                known.trend = momentum - before.momentum;
            }
            return News::Nothing;
        };
        hit.frames += 1;
        let touches = distance <= APART;
        match hit.settled {
            None if touches => hit.felt += felt,
            Some(at) if touches && hit.frames - at < VERDICT_HOLDS => return News::TooMuch(felt),
            _ => {}
        }
        if !hit.is_told && (hit.frames >= FRAMES || closing <= 0.0) {
            hit.is_told = true;
            return News::Hit(hit.closing, hit.felt);
        }
        if hit.frames > AGAIN {
            (known.hit, known.trend) = (None, 0.0);
        }
        News::Nothing
    }

    /// The verdict: what of it is still missing goes to the own train.
    pub fn settle(&mut self, simulation: &mut Simulation, verdict: &Verdict, struck: Struck) {
        let (vehicle, end) = (struck.vehicle, struck.end);
        let hit = self
            .meetings
            .iter_mut()
            .filter(|meeting| (meeting.ends.vehicle, meeting.ends.end) == (vehicle, end))
            .find_map(|meeting| meeting.hit.as_mut());
        let left = match hit {
            Some(hit) if hit.settled.is_some() => return,
            Some(hit) => {
                hit.settled = Some(hit.frames);
                hit.is_told = true;
                // what was felt since it was told counts as well, or before it could be told at all
                verdict.impulse - hit.felt
            }
            None => struck.left,
        };
        self.push(simulation, vehicle, end, left);
    }

    /// Pushes a whole train away from an end of one of its vehicles by an impulse \[N s\], against it if that is negative.
    fn push(&mut self, simulation: &mut Simulation, vehicle: VehicleId, end: End, impulse: f64) {
        let (mass, momentum) = train(simulation, vehicle, end);
        if mass <= 0.0 || !impulse.is_finite() || impulse == 0.0 {
            return;
        }
        let change = -impulse / mass * end.sign();
        for (id, same_way) in train_of(&simulation.rail, vehicle) {
            let Some(body) = simulation.vehicles().fleet().vehicle(id) else {
                continue;
            };
            let velocity = body.state.body.velocity + if same_way { change } else { -change };
            let order = VehicleCommand::SetVelocity { velocity };
            if let Err(error) = simulation.rail.vehicles.command(id, order) {
                tracing::warn!("{error}");
            }
        }
        for meeting in &mut self.meetings {
            if (meeting.ends.vehicle, meeting.ends.end) == (vehicle, end) {
                meeting.momentum = momentum - impulse;
            }
        }
    }
}

/// How hard it was, for everybody, by what the machine which saw it first has felt \[N s\]. What can't be is put right by the masses and the
/// speeds.
pub(super) fn verdict(simulation: &Simulation, contact: &Contact) -> f64 {
    let whole = |vehicle, end| train(simulation, vehicle, end).0;
    let (own, other) = (
        whole(contact.ends.vehicle, contact.ends.end),
        whole(contact.ends.other, contact.ends.other_end),
    );
    let plain = contact.plain_impulse();
    if own <= 0.0 || other <= 0.0 {
        return plain;
    }
    let most = own * other / (own + other) * contact.closing * (1.0 + MOST_BOUNCE);
    let least = 0.5 * plain.min(most);
    if (least..=most).contains(&contact.felt) {
        contact.felt
    } else {
        plain.min(most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDS: Ends = Ends {
        vehicle: VehicleId(1),
        end: End::Front,
        other: VehicleId(2),
        other_end: End::Rear,
    };

    #[test]
    fn what_a_train_feels_is_what_it_lost_beside_its_brakes() {
        let mut contacts = Contacts::default();
        // 100 t at 5 m/s, which brakes by 1000 N s in a frame
        assert_eq!(contacts.meeting(ENDS, 500_000.0, 5.0, 0.3), News::Nothing);
        assert_eq!(contacts.meeting(ENDS, 499_000.0, 5.0, 0.1), News::Nothing);
        assert_eq!(contacts.meeting(ENDS, 400_000.0, 3.0, -0.02), News::Nothing);
        // they part: it is over
        let told = contacts.meeting(ENDS, 197_000.0, -0.5, -0.01);
        assert_eq!(told, News::Hit(5.0, 98_000.0 + 202_000.0));
        // the same one isn't told twice, and what is felt on the way counts
        assert_eq!(contacts.meeting(ENDS, 146_000.0, -0.5, 0.01), News::Nothing);
        assert_eq!(contacts.meeting(ENDS, 145_000.0, -0.5, 0.2), News::Nothing);
        let hit = contacts.meetings[0].hit.as_mut().expect("it isn't settled");
        assert_eq!(hit.felt, 350_000.0);
        // after the verdict the picture of the other train pushes no more
        hit.settled = Some(hit.frames);
        assert_eq!(
            contacts.meeting(ENDS, 100_000.0, -0.5, 0.0),
            News::TooMuch(44_000.0)
        );
        for _ in 0..AGAIN {
            contacts.meeting(ENDS, 100_000.0, -0.5, 0.2);
        }
        assert!(contacts.meetings[0].hit.is_none());
    }

    #[test]
    fn buffers_which_only_touch_are_no_hit() {
        let mut contacts = Contacts::default();
        for distance in [0.02, 0.0, -0.01, -0.02, -0.02, -0.02, -0.02] {
            assert_eq!(contacts.meeting(ENDS, 20_000.0, 0.2, distance), News::Nothing);
        }
    }
}
