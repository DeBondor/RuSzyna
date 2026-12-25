// SPDX-License-Identifier: MPL-2.0
//! What somebody on foot can do with their hands at the vehicle they stand beside: its coupler, the hoses, the cocks, the hand brake.
//! Each thing says how it is, and why it can't be done if so.

use rsz_brakes::{BrakeDelays, BrakeStatus, DistributorKind};
use rsz_core::{End, Frame, PlayerId, VehicleId};
use rsz_launcher_core::text::Message;
use rsz_sim::{Action, Refusal, Simulation, walker_of};
use rsz_vehicle_def::fiz::{CouplerKind, Couplings};

use crate::text::{say, say_with};

/// Faster than this a vehicle counts as moving for who works at it, m/s, as `rsz-sim` has it.
const STANDING: f64 = 0.1;
/// The notches of a hand brake turned at a time.
const TURN: i8 = 5;

/// The hoses and cables which are parted one by one, with the keys of their names.
const LINES: [(Couplings, &str); 6] = [
    (Couplings::BRAKE_HOSE, "hands.brake_hose"),
    (Couplings::MAIN_HOSE, "hands.main_hose"),
    (Couplings::CONTROL, "hands.control"),
    (Couplings::HIGH_VOLTAGE, "hands.high_voltage"),
    (Couplings::GANGWAY, "hands.gangway"),
    (Couplings::HEATING, "hands.heating"),
];

/// Something which can be done.
#[derive(Clone, Debug, PartialEq)]
pub struct HandThing {
    /// What it is called.
    pub name: Message,
    /// How it is now.
    pub state: Message,
    /// What the button says.
    pub does: Message,
    /// What to ask of the world.
    pub action: Action,
    /// Why it can't be done.
    pub refused: Option<Message>,
}

/// The vehicle and all that can be done there.
#[derive(Clone, Debug, PartialEq)]
pub struct HandFacts {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// Its name.
    pub name: String,
    /// The end one stands at.
    pub end: End,
    /// The name of the vehicle coupled there.
    pub neighbour: Option<String>,
    /// How far the next vehicle is, where nothing is coupled, metres.
    pub gap: Option<f64>,
    /// What can be done, the coupler first.
    pub things: Vec<HandThing>,
}

/// A refusal in words.
pub fn refusal(why: Refusal) -> Message {
    let [en, pl] = why.text();
    Message {
        key: why.key().to_owned(),
        pl: pl.to_owned(),
        en: en.to_owned(),
    }
}

fn on_off(on: bool) -> Message {
    say(if on { "hands.joined" } else { "hands.parted" })
}

/// What stands against working at a coupler.
fn against(simulation: &Simulation, me: PlayerId, action: &Action, vehicle: VehicleId) -> Option<Refusal> {
    let checked = simulation
        .may(me, action)
        .and_then(|()| simulation.can_reach(me, action));
    if let Err(why) = checked {
        return Some(why);
    }
    let body = simulation.vehicles().fleet().vehicle(vehicle)?;
    let needs_rest = matches!(
        action,
        Action::Couple { .. }
            | Action::Uncouple { .. }
            | Action::Disconnect { .. }
            | Action::Adapter { .. }
            | Action::BrakeSetting { .. }
    );
    let end = match action {
        Action::Couple { end, .. } | Action::Uncouple { end, .. } | Action::Disconnect { end, .. } => *end,
        _ => {
            let moves = needs_rest && body.state.body.velocity.abs() > STANDING;
            return moves.then_some(Refusal::Moving);
        }
    };
    if body.state.body.velocity.abs() > STANDING {
        return Some(Refusal::Moving);
    }
    let couplings = body.state.couplers[end].couplings;
    match action {
        Action::Couple { .. } if body.state.neighbours[end].is_none() => Some(Refusal::NobodyThere),
        Action::Uncouple { .. } | Action::Disconnect { .. } if couplings.0 == 0 => Some(Refusal::NobodyThere),
        Action::Uncouple { .. } | Action::Disconnect { .. } if couplings.has(Couplings::PERMANENT) => {
            Some(Refusal::Permanent)
        }
        _ => None,
    }
}

/// The name of a setting of the kind of train.
fn setting_name(setting: BrakeDelays) -> &'static str {
    let base = setting & (BrakeDelays::G | BrakeDelays::P | BrakeDelays::R);
    if setting.contains(BrakeDelays::M) {
        "hands.setting_rapid_magnetic"
    } else if base == BrakeDelays::G {
        "hands.setting_goods"
    } else if base == BrakeDelays::P {
        "hands.setting_passenger"
    } else if base == BrakeDelays::R {
        "hands.setting_rapid"
    } else {
        "hands.setting_none"
    }
}

/// The next setting of the kind of train a vehicle has, round to the first.
fn next_setting(available: BrakeDelays, now: BrakeDelays) -> Option<BrakeDelays> {
    let all = [
        BrakeDelays::G,
        BrakeDelays::P,
        BrakeDelays::R,
        BrakeDelays::R | BrakeDelays::M,
    ];
    let has: Vec<BrakeDelays> = all.into_iter().filter(|one| available.contains(*one)).collect();
    let place = has.iter().position(|one| *one == now);
    let next = has.get(place.map_or(0, |place| (place + 1) % has.len().max(1)))?;
    (*next != now).then_some(*next)
}

/// The things at the vehicle a player stands beside. Nothing inside of one, and nowhere near any.
pub fn hands(simulation: &Simulation, me: PlayerId) -> Option<HandFacts> {
    let who = walker_of(me);
    if simulation.folk().walker(who)?.frame != Frame::World {
        return None;
    }
    let (vehicle, end) = simulation.beside(who)?;
    let world = simulation.vehicles();
    let known = world.vehicle(vehicle).filter(|vehicle| vehicle.is_rail())?;
    let body = world.fleet().vehicle(vehicle)?;
    let coupler = &body.state.couplers[end];
    let neighbour = body.state.neighbours[end];
    let coupled = coupler.coupled.filter(|_| coupler.couplings.0 != 0);
    let name_of = |id: VehicleId| world.vehicle(id).map(|vehicle| vehicle.name().to_uppercase());
    let mut things = Vec::new();
    let mut add = |name: Message, state: Message, does: &str, action: Action| {
        let refused = against(simulation, me, &action, vehicle).map(refusal);
        things.push(HandThing {
            name,
            state,
            does: say(does),
            action,
            refused,
        });
    };

    let has = |what: Couplings| coupler.couplings.has(what);
    let own = &body.definition().fiz.couplers[end];
    let other = neighbour.and_then(|neighbour| {
        let other = world.fleet().vehicle(neighbour.vehicle)?;
        Some(other.definition().fiz.couplers[neighbour.end].allowed)
    });
    let shared = Couplings(own.allowed.0 & other.map_or(0, |other| other.0));
    let joined = coupled.is_some() && has(Couplings::COUPLER);
    let state = if coupler.broken {
        say("hands.broken")
    } else {
        on_off(joined)
    };
    if joined {
        add(
            say("hands.coupler"),
            state,
            "hands.uncouple",
            Action::Uncouple { vehicle, end },
        );
    } else {
        add(
            say("hands.coupler"),
            state,
            "hands.couple",
            Action::Couple { vehicle, end },
        );
    }
    let mut may_join = joined;
    for (what, key) in LINES {
        if has(what) {
            let action = Action::Disconnect { vehicle, end, what };
            add(say(key), on_off(true), "hands.part", action);
        } else if shared.has(what) && std::mem::take(&mut may_join) {
            // they are joined in their order, so only the next one has a button
            add(
                say(key),
                on_off(false),
                "hands.join",
                Action::Couple { vehicle, end },
            );
        }
    }
    let takes_adapter = own.kind != CouplerKind::Automatic && neighbour.is_some() && !joined;
    if coupler.adapter.is_some() || takes_adapter {
        let on = coupler.adapter.is_some();
        let (state, does) = if on {
            ("hands.adapter_on", "hands.take_off")
        } else {
            ("hands.adapter_off", "hands.put_on")
        };
        let attach = !on;
        add(
            say("hands.adapter"),
            say(state),
            does,
            Action::Adapter { vehicle, end, attach },
        );
    }

    let brakes = &body.state.air.brakes;
    let fiz = &body.definition().fiz.brakes;
    if fiz.hand_brake {
        let most = rsz_physics::types::HAND_BRAKE_NOTCHES;
        let share = f64::from(brakes.levers.hand_brake) / f64::from(most) * 100.0;
        let state = say_with("hands.hand_brake_at", &[("share", &format!("{share:.0}"))]);
        if brakes.levers.hand_brake < most {
            let action = Action::HandBrake {
                vehicle,
                notches: TURN,
            };
            add(say("hands.hand_brake"), state.clone(), "hands.tighten", action);
        }
        if brakes.levers.hand_brake > 0 {
            let action = Action::HandBrake {
                vehicle,
                notches: -TURN,
            };
            add(say("hands.hand_brake"), state, "hands.loosen", action);
        }
    }
    let status = brakes.distributor.base().status;
    if body.definition().brakes.distributor != DistributorKind::NoValve {
        let pulled = status.contains(BrakeStatus::RELEASER);
        add(
            say("hands.releaser"),
            say(if pulled {
                "hands.releaser_pulled"
            } else {
                "hands.releaser_rests"
            }),
            if pulled { "hands.let_go" } else { "hands.pull" },
            Action::Releaser {
                vehicle,
                pull: !pulled,
            },
        );
        let out = status.contains(BrakeStatus::CUT_OUT);
        add(
            say("hands.cock"),
            say(if out { "hands.cut_out" } else { "hands.cut_in" }),
            if out {
                "hands.cut_in_does"
            } else {
                "hands.cut_out_does"
            },
            Action::CutOutBrake { vehicle, out: !out },
        );
    }
    if let Some(setting) = next_setting(body.definition().brakes.available_delays, brakes.delay_setting) {
        add(
            say("hands.setting"),
            say(setting_name(brakes.delay_setting)),
            "hands.change",
            Action::BrakeSetting { vehicle, setting },
        );
    }
    Some(HandFacts {
        vehicle,
        name: known.name().to_uppercase(),
        end,
        neighbour: coupled.and_then(|coupled| name_of(coupled.vehicle)),
        gap: neighbour
            .filter(|_| coupled.is_none())
            .map(|neighbour| (f64::from(neighbour.distance) * 10.0).round() / 10.0),
        things,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lever_of_the_kind_of_train_goes_round() {
        let (g, p, r) = (BrakeDelays::G, BrakeDelays::P, BrakeDelays::R);
        assert_eq!(next_setting(g | p | r, g), Some(p));
        assert_eq!(next_setting(g | p | r, r), Some(g));
        assert_eq!(next_setting(g | p, BrakeDelays::NONE), Some(g));
        assert_eq!(next_setting(p, p), None);
        assert_eq!(next_setting(BrakeDelays::NONE, g), None);
        assert_eq!(setting_name(r | BrakeDelays::M), "hands.setting_rapid_magnetic");
    }

    #[test]
    fn every_refusal_has_its_words() {
        assert_eq!(refusal(Refusal::TooFar).pl, "To jest za daleko.");
    }
}
