// SPDX-License-Identifier: MPL-2.0
//! What a conductor sees and can do in the train they are in or stand beside: whether they are on duty, its doors by their sides, and the
//! signal to go.

use rsz_core::{End, Frame, PlayerId, VehicleId};
use rsz_launcher_core::text::Message;
use rsz_physics::types::Side;
use rsz_sim::{Action, Conducting, Refusal, Simulation, walker_of};
use rsz_vehicle_def::fiz::Couplings;

use super::hands::{HandThing, refusal};
use crate::text::{say, say_with};

/// A door this far open lets nobody say that it is shut.
const SHUT: f64 = 0.02;
/// Faster than this a train counts as moving, m/s, as `rsz-sim` has it.
const STANDING: f64 = 0.1;

/// The train and all that can be done.
#[derive(Clone, Debug, PartialEq)]
pub struct ConductorFacts {
    /// The vehicle the sides are named by: that of the driver, or the one they are in.
    pub vehicle: VehicleId,
    /// The name of the train, or of the vehicle where it has none.
    pub name: String,
    /// The player is on duty.
    pub serves: bool,
    /// What can be done: the duty, the doors, the signal.
    pub things: Vec<HandThing>,
}

/// How the doors of a side stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stand {
    vehicles: usize,
    open: usize,
    released: usize,
    /// The crew has something to do with them.
    by_crew: bool,
}

impl Stand {
    fn words(self) -> Message {
        if self.open > 0 {
            let (open, all) = (self.open.to_string(), self.vehicles.to_string());
            say_with("conductor.doors_open", &[("open", &open), ("all", &all)])
        } else if self.released > 0 {
            say("conductor.doors_released")
        } else {
            say("conductor.doors_shut")
        }
    }
}

/// The vehicle a player is in, or stands beside.
fn at_train(simulation: &Simulation, me: PlayerId) -> Option<VehicleId> {
    let who = walker_of(me);
    let id = match simulation.folk().walker(who)?.frame {
        Frame::Vehicle(id) => id,
        Frame::World => simulation.beside(who)?.0,
    };
    let known = simulation.vehicles().vehicle(id)?;
    known.is_rail().then_some(id)
}

fn doors(simulation: &Simulation, base: VehicleId, side: Side) -> Stand {
    let world = simulation.vehicles();
    let mut stand = Stand::default();
    for (id, same_way) in world.train(base, End::Front, Couplings::COUPLER) {
        let Some(body) = world.fleet().vehicle(id) else {
            continue;
        };
        let config = &body.definition().fiz.doors;
        if config.range == 0.0 {
            continue;
        }
        let side = if same_way { side } else { side.other() };
        let now = world.doors(id, side);
        stand.vehicles += 1;
        stand.open += usize::from(now.openness > SHUT);
        stand.by_crew |= config.permit_needed || config.open_control.is_remote();
        stand.released += usize::from(config.permit_needed && now.permitted);
    }
    stand
}

/// Minutes and seconds of a wait.
fn wait(seconds: f64) -> String {
    let seconds = seconds.max(0.0).ceil() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The things at the train a player is in or beside. Nothing nowhere near one.
pub fn conductor(simulation: &Simulation, me: PlayerId) -> Option<ConductorFacts> {
    let own = at_train(simulation, me)?;
    let world = simulation.vehicles();
    let leader = simulation.leader_of(own);
    let base = leader.map_or(own, |driver| driver.vehicle);
    let body = world.fleet().vehicle(base)?;
    let service = leader.map(|driver| &driver.service);
    let run = service.map(|service| &service.run).filter(|run| run.count() > 0);
    let name = run.map_or_else(
        || {
            world
                .vehicle(base)
                .map_or_else(String::new, |vehicle| vehicle.name().to_uppercase())
        },
        |run| run.name().to_owned(),
    );
    let serves = simulation.conductor_of(base);
    let is_me = serves.is_some_and(|own| own.player == me);
    let moves = body.state.body.velocity.abs() > STANDING;

    let mut things = Vec::new();
    let mut add = |name: Message, state: Message, does: &str, what: Conducting, against: Option<Message>| {
        let action = Action::Conduct { vehicle: base, what };
        let checked = simulation
            .may(me, &action)
            .and_then(|()| simulation.can_reach(me, &action));
        things.push(HandThing {
            name,
            state,
            does: say(does),
            action,
            refused: checked.err().map(refusal).or(against),
        });
    };

    let duty = say("conductor.duty");
    match serves {
        Some(_) if is_me => add(
            duty,
            say("conductor.duty_mine"),
            "conductor.leave",
            Conducting::Serve(false),
            None,
        ),
        Some(other) => {
            let known = simulation.folk().player(other.player);
            let name = known.map_or("?", |player| player.name.as_str());
            let words = say_with("conductor.duty_other", &[("name", name)]);
            add(
                duty,
                words.clone(),
                "conductor.take",
                Conducting::Serve(true),
                Some(words),
            );
        }
        None => add(
            duty,
            say("conductor.duty_nobody"),
            "conductor.take",
            Conducting::Serve(true),
            None,
        ),
    }

    // left and right as the train goes
    let left = if body.state.cab.occupied < 0 {
        Side::Right
    } else {
        Side::Left
    };
    let along = world.vehicle(base).is_none_or(|vehicle| vehicle.state.along);
    let stands = [("conductor.left", left), ("conductor.right", left.other())];
    let stands = stands.map(|(key, side)| (key, side, doors(simulation, base, side)));
    let has_doors = stands.iter().any(|(.., stand)| stand.vehicles > 0);
    let is_open = stands.iter().any(|(.., stand)| stand.open > 0);
    if has_doors {
        for (key, side, stand) in stands {
            let platform =
                service.is_some_and(|service| service.at_stop && service.platforms.at(side, along));
            let name = say(key);
            let name = if platform {
                crate::text::say_with_message("conductor.platform", "side", &name)
            } else {
                name
            };
            let against = if !stand.by_crew {
                Some(say("conductor.by_passengers"))
            } else if moves {
                Some(refusal(Refusal::Moving))
            } else {
                None
            };
            add(
                name,
                stand.words(),
                "conductor.open",
                Conducting::OpenDoors(side),
                against,
            );
        }
        let is_released = stands.iter().any(|(.., stand)| stand.released > 0);
        let state = if is_open {
            "conductor.some_open"
        } else if is_released {
            "conductor.doors_released"
        } else {
            "conductor.doors_shut"
        };
        add(
            say("conductor.all"),
            say(state),
            "conductor.close",
            Conducting::CloseDoors,
            None,
        );
    }

    let waits = simulation.seconds_to_signal(base);
    let row = service.map(|service| service.run.index);
    let given = serves.and_then(|own| own.signal).is_some_and(|signal| {
        // at the next stop another one is to be given
        row.is_some_and(|row| signal == row || signal + 1 == row && !service.is_some_and(|own| own.at_stop))
    });
    let state = match waits {
        Some(seconds) => say_with("conductor.signal_in", &[("time", &wait(seconds))]),
        None if given => say("conductor.signal_given"),
        None if is_open => say("conductor.signal_doors"),
        None => say("conductor.signal_may"),
    };
    let against = if !is_me {
        Some(refusal(Refusal::NotConductor))
    } else if moves {
        Some(say("conductor.on_the_way"))
    } else if waits.is_some() {
        Some(state.clone())
    } else {
        None
    };
    add(
        say("conductor.signal"),
        state,
        "conductor.give",
        Conducting::Signal,
        against,
    );
    Some(ConductorFacts {
        vehicle: base,
        name,
        serves: is_me,
        things,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_told_in_minutes_and_seconds() {
        assert_eq!(wait(79.2), "1:20");
        assert_eq!(wait(9.0), "0:09");
        assert_eq!(wait(-3.0), "0:00");
    }

    #[test]
    fn doors_are_told_by_the_worst_of_them() {
        let shut = Stand {
            vehicles: 4,
            ..Stand::default()
        };
        assert_eq!(shut.words(), say("conductor.doors_shut"));
        let released = Stand { released: 1, ..shut };
        assert_eq!(released.words(), say("conductor.doors_released"));
        let open = Stand { open: 3, ..released };
        assert!(open.words().pl.contains("3 z 4"), "{:?}", open.words());
    }
}
