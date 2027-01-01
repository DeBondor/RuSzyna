// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/movement.cpp (watch_fork_entries, update_forks, split_at, fork_past, coupled_axle)
//! Running forked: a switch thrown under a vehicle leads its bogies on two tracks, or two coupled vehicles.
//!
//! The vehicle goes on as long as its bogies can turn far enough under it, and the buffer heads meet. Then it derails.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{ByEnd, End, TrackId, VehicleId, math};
use rsz_dynamics::derailment::Reason;
use rsz_physics::settings::DerailmentModel;
use rsz_physics::types::Damage;
use rsz_physics::{Fleet, VehicleCommand};
use rsz_scenery::Way;
use rsz_track::fork::{self, RunThroughModel, RunThroughRules, Strain};
use rsz_track::{Effect, Follower, Network};
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use super::VehicleWorld;
use super::tidings::{PastFork, Tiding};
use super::trains::joined;
use crate::num::plan;

/// A switch with two of its paths taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Watch {
    switch: TrackId,
    /// Its end was told, or done.
    told: bool,
}

/// The switches a vehicle has one of its axles this side of and one that.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Forks {
    /// Its own axles.
    bogies: Option<Watch>,
    /// The vehicle coupled to each end.
    ends: ByEnd<Option<Watch>>,
}

impl Forks {
    /// Whether it runs forked at all.
    pub fn is_empty(&self) -> bool {
        self.bogies.is_none() && self.ends.0.iter().all(Option::is_none)
    }

    /// Whether the two axles of the vehicle go two ways of a switch.
    pub fn are_bogies_apart(&self, [front, rear]: &[Follower; 2]) -> bool {
        self.bogies.is_some() && !same_way(front, rear)
    }
}

/// How the tracks take a vehicle running through a switch.
pub(super) fn run_through_rules(settings: &rsz_physics::Settings) -> RunThroughRules {
    let model = match settings.derailment {
        DerailmentModel::Off | DerailmentModel::Old => RunThroughModel::Legacy,
        DerailmentModel::Monitor => RunThroughModel::Monitor,
        DerailmentModel::Physical => RunThroughModel::Physical,
    };
    model.rules(settings.run_through_damage)
}

/// Whether two axles go the same way.
fn same_way(one: &Follower, other: &Follower) -> bool {
    one.track() == other.track() && one.path() == other.path()
}

/// The way the axle ahead took over a switch: its own if it is on the switch still, the one it remembers if it is past it.
fn path_ahead(ahead: &Follower, switch: TrackId) -> Option<u8> {
    if ahead.track() == Some(switch) {
        Some(ahead.path())
    } else {
        ahead.memory().path_of(switch)
    }
}

/// Whether a vehicle still on its rails is pushed off them by what happens to it.
fn derails(fleet: &Fleet, id: VehicleId) -> bool {
    fleet.vehicle(id).is_some_and(|vehicle| {
        !fleet.settings().debug
            && vehicle.definition().is_rail()
            && !vehicle.state.body.damage.has(Damage::DERAILED)
    })
}

impl VehicleWorld {
    /// The rules for switches run through, for the events which throw them: [`Network::throw_by`].
    pub fn run_through_rules(&self) -> RunThroughRules {
        run_through_rules(self.fleet.settings())
    }

    /// The axle of the vehicle coupled to an end which is next to that end.
    fn coupled_axle(&self, id: VehicleId, end: End) -> Option<(VehicleId, End, &Follower)> {
        let joint = joined(&self.fleet, id, end, Couplings::COUPLER)?;
        let other = self.vehicle(joint.vehicle)?;
        Some((joint.vehicle, joint.end, &other.state.axles[joint.end.index()]))
    }

    /// After a vehicle has moved by a distance along its front: watches the switches it has come onto from their points with an
    /// axle going another way than the one ahead of it (`watch_fork_entries`).
    pub(super) fn watch_fork_entries(
        &mut self,
        id: VehicleId,
        distance: f64,
        network: &mut Network,
        effects: &mut Vec<Effect>,
    ) {
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let entries = ByEnd(vehicle.state.axles.each_mut().map(Follower::take_facing));
        if distance == 0.0 || entries.0.iter().all(Option::is_none) {
            return;
        }
        // going forwards the front axle leads, and the vehicle coupled there is ahead of it
        let leads = if distance > 0.0 { End::Front } else { End::Rear };
        if let Some(switch) = entries[leads]
            && network.state(switch).run_through
        {
            self.split_at(id, switch, network, effects);
        }
        let Some(vehicle) = self.vehicle(id) else { return };
        let axles = &vehicle.state.axles;
        let (leading, trailing) = (&axles[leads.index()], &axles[leads.other().index()]);
        let bogies = entries[leads.other()].and_then(|switch| {
            let ahead = path_ahead(leading, switch);
            let way = trailing.path();
            let told = Tiding::BogiesForked {
                switch,
                run_through: network.state(switch).run_through,
                trailing: leads.other(),
                way,
                ahead: ahead.unwrap_or_default(),
            };
            fork::forked(Some(way), ahead).then_some((switch, told))
        });
        let coupled = entries[leads].and_then(|switch| {
            let (other, _, axle) = self.coupled_axle(id, leads)?;
            let ahead = path_ahead(axle, switch);
            let way = leading.path();
            let told = Tiding::CoupledForked {
                switch,
                run_through: network.state(switch).run_through,
                end: leads,
                other,
                way,
                ahead: ahead.unwrap_or_default(),
            };
            fork::forked(Some(way), ahead).then_some((switch, told))
        });
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let forks = &mut vehicle.state.forks;
        let watch = |switch| Watch { switch, told: false };
        if let Some((switch, _)) = bogies {
            forks.bogies = Some(watch(switch));
        }
        if let Some((switch, _)) = coupled {
            forks.ends[leads] = Some(watch(switch));
        }
        let told = [bogies, coupled].into_iter().flatten();
        self.report.tidings.extend(told.map(|(_, told)| (id, told)));
    }

    /// After the bodies are placed again: whether a vehicle running forked can still go on so (`update_forks`).
    pub(super) fn update_forks(&mut self, id: VehicleId, network: &Network) {
        let Some(vehicle) = self.vehicle(id) else { return };
        if vehicle.state.forks.is_empty() {
            return;
        }
        let mut forks = vehicle.state.forks.clone();
        let (frame, [front, rear]) = (vehicle.state.frame, &vehicle.state.axles);
        let side_of = |way: DVec3| if way.dot(frame.left) >= 0.0 { 1 } else { -1 };
        let heading = frame.heading();
        let mut strained: Vec<(Watch, i32, PastFork)> = Vec::new();
        // the bogies on the two ways: the body between them turns them under it
        if forks.bogies.is_some() && same_way(front, rear) {
            forks.bogies = None;
        }
        if let Some(watch) = forks.bogies.as_mut().filter(|watch| !watch.told) {
            let headings = [front, rear].map(|axle| f64::from(axle.placement().heading));
            let turns = headings.map(|track| fork::turn(track, heading));
            let given = vehicle.stock.definition.fiz.wheels.min_curve_radius;
            let tightest = if given > 0.0 { given } else { fork::MINIMUM_CURVE };
            let strain = Strain::of_bogies(turns[0], turns[1], vehicle.state.axle_distance, tightest);
            if strain.past() {
                // to the side the farther turned bogie heads, along the way of the vehicle
                let farther = End::BOTH[usize::from(turns[0].abs() < turns[1].abs())];
                let heads = headings[farther.index()];
                let mut way = DVec3::new(-math::sin(heads), 0.0, math::cos(heads));
                if way.dot(frame.front) < 0.0 {
                    way = -way;
                }
                watch.told = self.tells_forked(id);
                let past = PastFork::Bogies {
                    farther,
                    turned: strain.value,
                    limit: strain.limit,
                    pivots: vehicle.state.axle_distance,
                    tightest,
                };
                strained.push((*watch, side_of(way), past));
            }
        }
        // the coupled vehicles on the two ways: their ends part sideways
        for end in End::BOTH {
            if forks.ends[end].is_none() {
                continue;
            }
            let Some((other, other_end, axle)) = self.coupled_axle(id, end) else {
                forks.ends[end] = None;
                continue;
            };
            if same_way(&vehicle.state.axles[end.index()], axle) {
                forks.ends[end] = None;
                continue;
            }
            let Some(other) = self.vehicle(other) else {
                continue;
            };
            let Some(watch) = forks.ends[end].as_mut().filter(|watch| !watch.told) else {
                continue;
            };
            let (own, theirs) = (vehicle.end(end), other.end(other_end));
            let (at, there): (DVec2, DVec2) = (plan(own), plan(theirs));
            let offset = fork::end_offset(at, heading, there, other.state.frame.heading());
            let strain = Strain::of_coupling(offset);
            if strain.past() {
                watch.told = self.tells_forked(id);
                let past = PastFork::Ends {
                    end,
                    other: other.id,
                    apart: strain.value,
                    limit: strain.limit,
                };
                strained.push((*watch, side_of(own - theirs), past));
            }
        }
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.forks = forks;
        }
        for (watch, side, past) in strained {
            self.fork_past(id, watch, side, &past, network);
        }
    }

    /// Whether a fork past its limit is done with: it is only told by the monitor, and nothing at all by the old models, where a
    /// train runs on forked.
    fn tells_forked(&self, id: VehicleId) -> bool {
        let model = self.fleet.settings().derailment;
        derails(&self.fleet, id) && matches!(model, DerailmentModel::Physical | DerailmentModel::Monitor)
    }

    /// The vehicle leaves the rails (`fork_past`).
    fn fork_past(&mut self, id: VehicleId, watch: Watch, side: i32, past: &PastFork, network: &Network) {
        if !self.tells_forked(id) {
            return;
        }
        let body = self.fleet.vehicle(id);
        let speed = body.map_or(0.0, |body| body.state.body.velocity.abs() * 3.6);
        if self.fleet.settings().derailment == DerailmentModel::Monitor {
            let told = Tiding::PastFork {
                switch: watch.switch,
                fork: *past,
                speed,
            };
            self.report.tidings.push((id, told));
            return;
        }
        let switch = network
            .track(watch.switch)
            .and_then(|track| track.name.as_deref());
        let other = past.other().and_then(|other| self.vehicle(other));
        let why = past.describe(
            switch.unwrap_or("(none)"),
            other.map_or("", |other| other.name()),
            speed,
        );
        // the loose blades of a switch run through before put it on the two ways: split by the switch
        let command = if network.state(watch.switch).run_through && self.run_through_rules().splits {
            VehicleCommand::DerailAtSwitch {
                side,
                reason: Reason::SplitSwitch,
                why: format!("running forked on a switch run through before, {why}"),
            }
        } else {
            VehicleCommand::DerailForked { side, why }
        };
        self.harm(id, command);
    }

    /// A vehicle runs from the points onto a switch which was run through before: the flange of its leading wheel pushes the loose
    /// blades over, and the axles after it take the other way (`split_at`).
    fn split_at(&mut self, id: VehicleId, switch: TrackId, network: &mut Network, effects: &mut Vec<Effect>) {
        let on_rails = network.track(switch).is_some_and(|track| track.way == Way::Rail);
        let rules = self.run_through_rules();
        if on_rails && derails(&self.fleet, id) && (rules.splits || rules.tells_damage) {
            let over = fork::pushed_over(network.state(switch).set & 1);
            let told = Tiding::LooseBlades {
                switch,
                over,
                gave_way: rules.splits,
            };
            self.report.tidings.push((id, told));
            if rules.splits {
                network.throw(switch, i32::from(over), -1.0, -1.0, effects);
            }
        }
    }

    /// Does a vehicle harm. One another machine moves suffers it there, and what came of it is told.
    pub(super) fn harm(&mut self, id: VehicleId, command: VehicleCommand) {
        if self.vehicle(id).is_some_and(|vehicle| !vehicle.is_replica()) {
            self.order(id, command);
        }
    }

    /// Gives the physics a command of the world itself. It can't be refused but for a vehicle which has gone.
    pub(super) fn order(&mut self, id: VehicleId, command: VehicleCommand) -> bool {
        self.wake_parked(id);
        self.fleet.command(id, command).unwrap_or(false)
    }
}
