// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/movement.cpp (Move, pickEventAxle, move_axles, place_by_axles), world/Track.cpp (mark_run_through)
//! A vehicle along the tracks: its two axles go, and its body stands between them.

use rsz_core::{TrackId, VehicleId};
use rsz_dynamics::derailment::Reason;
use rsz_physics::types::{Damage, DerailReason};
use rsz_physics::{VehicleCommand, VehicleState};
use rsz_scenery::{Surroundings, TrackKind};
use rsz_track::{Effect, Follower, Network, Run, Train, fork};

use super::VehicleWorld;
use super::crew::{Crew, wished};
use super::frame::Frame;
use super::report::Notice;
use super::vehicle::WorldVehicle;
use crate::num::lerp;

/// Below this the axle which sets off the events stays the same, for a vehicle which only trembles \[km/h\].
const TREMBLES: f64 = 2.0;
/// No vehicle goes farther than this at once \[m\]: a state which was spoilt would have the tracks go on past their ends for
/// ever. 1000 km/h in a frame of a second.
const FARTHEST: f64 = 300.0;
/// The light in a cutting, and in a tunnel.
const CANYON: f32 = 0.65;
const TUNNEL: f32 = 0.2;

/// What the tracks want to know of a vehicle.
pub(super) fn train_of(state: &VehicleState, vehicle: &WorldVehicle) -> Train {
    Train {
        speed_kmh: state.body.speed,
        braking: state.air.brakes.cylinder_pressure > 0.5,
        // the original counts the pantographs of a train as its driver takes it
        pantographs: vehicle.state.owner.is_some() && vehicle.stock.definition.has_collectors(),
    }
}

impl VehicleWorld {
    /// Moves a vehicle by a distance along its front, over the switches and off the end of the track if need be, and places its
    /// body (`Move`).
    pub(super) fn move_vehicle(&mut self, id: VehicleId, distance: f64, network: &mut Network) {
        let mut effects = std::mem::take(&mut self.report.effects);
        self.move_axles(id, distance, network, &mut effects);
        // a switch thrown under the train: did the axles that ran onto it take the way of those ahead of them
        self.watch_fork_entries(id, distance, network, &mut effects);
        self.report.effects = effects;
        let on_ground = self.vehicle(id).is_some_and(|vehicle| vehicle.state.on_ground);
        // not reckoned again for a standing one; but for one which has just come back onto the rails
        if distance != 0.0 || on_ground {
            self.place_by_axles(id, network);
            // the vehicle running forked, with its place and heading known
            self.update_forks(id, network);
        }
    }

    /// Moves the axles only (`move_axles`).
    pub(super) fn move_axles(
        &mut self,
        id: VehicleId,
        distance: f64,
        network: &mut Network,
        effects: &mut Vec<Effect>,
    ) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let distance = if distance.is_nan() {
            0.0
        } else {
            distance.clamp(-FARTHEST, FARTHEST)
        };
        let state = &vehicle.state;
        let velocity = body.state.body.velocity;
        // the vehicle can only go over to its other axle while both are on one track. The rear one in the direction of the
        // movement sets off the events, so that the driver isn't past a signal before he has seen it change
        let active = if state.axles[0].track() == state.axles[1].track() && body.state.body.speed > TREMBLES {
            usize::from(velocity >= 0.0)
        } else {
            // what another machine sends may be anything
            state.active_axle & 1
        };
        let train = train_of(&body.state, vehicle);
        let (on_rails, cab_occupied) = (vehicle.is_rail(), body.state.cab.occupied != 0);
        let driver = state.crew.as_ref().is_some_and(|crew| crew.primary);
        let intended = self.intended(vehicle);
        // only roads have crossings with ways to pick
        let beside = if on_rails {
            Vec::new()
        } else {
            self.ways_beside(id, network)
        };

        let guide = self.guide_of(vehicle).cloned();

        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let state = &mut vehicle.state;
        state.active_axle = active;
        state.travelled += distance;
        state.unread += distance;
        let first_effect = effects.len();
        let crew = state.crew.as_ref();
        let mut wish = |network: &Network, crossing: TrackId| wished(crew, guide.as_ref(), network, crossing);
        // the axle ahead goes first
        for axle in if distance > 0.0 { [0, 1] } else { [1, 0] } {
            let mut others = beside.clone();
            if !on_rails {
                others.splice(0..0, over_crossing(&state.axles[1 - axle], network));
            }
            let mut run = Run {
                vehicle: id,
                train,
                primary: axle == active,
                on_rails,
                driver,
                cab_occupied,
                intended,
                others: &others,
                wish: &mut wish,
            };
            // false for one which came into a portal, or which has no track to be on
            state.enabled &= state.axles[axle].advance(network, distance, &mut run, effects);
        }
        if let Some(track) = state.axles[active].track() {
            state.registered = Some(track);
        }
        // what a vehicle suffers is decided by the machine which moves it
        if effects.len() > first_effect && state.replica.is_none() {
            let caused: Vec<Effect> = effects[first_effect..].to_vec();
            self.suffer(id, &caused, network);
        }
    }

    /// The driver a road vehicle without one of its own follows into the bays for the buses.
    pub(super) fn guide_of(&self, vehicle: &WorldVehicle) -> Option<&Crew> {
        if vehicle.is_rail() || vehicle.state.crew.is_some() {
            return None;
        }
        self.vehicle(vehicle.state.owner?)?.state.crew.as_ref()
    }

    /// Which way the driver of the train means a vehicle of it to go: positive to its front. None without one.
    fn intended(&self, vehicle: &WorldVehicle) -> Option<f64> {
        let owner = self.vehicle(vehicle.state.owner?)?;
        let direction = f64::from(owner.state.crew.as_ref()?.direction);
        Some(if owner.state.along == vehicle.state.along {
            direction
        } else {
            -direction
        })
    }

    /// The ways the vehicles before and behind take over the crossings they are on.
    fn ways_beside(&self, id: VehicleId, network: &Network) -> Vec<(TrackId, u8)> {
        let coupler = rsz_vehicle_def::fiz::Couplings::COUPLER;
        [self.previous(id, coupler), self.next(id, coupler)]
            .into_iter()
            .flatten()
            .filter_map(|other| self.vehicle(other))
            .flat_map(|other| &other.state.axles)
            .filter_map(|axle| over_crossing(axle, network))
            .collect()
    }

    /// What the tracks did to a vehicle on its way.
    fn suffer(&mut self, id: VehicleId, effects: &[Effect], network: &Network) {
        for effect in effects {
            match effect {
                Effect::Derailed { vehicle, .. } if *vehicle == id => {
                    // the wheels can't push the nose of the frog over, the vehicle runs off the rails at it
                    let reason = DerailReason::TrailedSwitch;
                    self.order(id, VehicleCommand::Derail { reason });
                }
                Effect::RunThrough { track, vehicle } if *vehicle == id => {
                    self.ran_through(id, *track, network)
                }
                _ => {}
            }
        }
    }

    /// A vehicle ran through a switch set the other way: the scenery is told, and one too fast for its blades and its lock
    /// derails (`mark_run_through`).
    fn ran_through(&mut self, id: VehicleId, switch: TrackId, network: &Network) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let speed = body.state.body.speed;
        let derailed = body.state.body.damage.has(Damage::DERAILED);
        let name = network.track(switch).and_then(|track| track.name.as_ref());
        self.report.notices.push(Notice::RunThrough {
            vehicle: id,
            name: vehicle.name.clone(),
            track: switch,
            switch: name.map(ToString::to_string).unwrap_or_default(),
            speed,
            set: network.state(switch).set & 1,
        });
        let derails = fork::run_through_derails(speed) && self.run_through_rules().derails;
        if derails && !derailed && !self.fleet.settings().debug {
            self.order(
                id,
                VehicleCommand::DerailAtSwitch {
                    side: 0,
                    reason: Reason::RunThrough,
                    why: "ran through a switch set the other way".to_owned(),
                },
            );
        }
    }

    /// Stands the body between the axles (`place_by_axles`).
    pub(super) fn place_by_axles(&mut self, id: VehicleId, network: &Network) {
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let offset = [body.state.body.offset_across, body.state.body.offset_up];
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let state = &mut vehicle.state;
        state.on_ground = false;
        let [front, rear] = &state.axles;
        if let Some(frame) = Frame::on_axles(front.placement(), rear.placement(), offset) {
            state.before = state.frame.position;
            state.frame = frame;
        }
        state.shade = shade(front, rear, state.axle_distance, state.shade, network);
    }
}

/// The way an axle takes over the crossing it is on.
fn over_crossing(axle: &Follower, network: &Network) -> Option<(TrackId, u8)> {
    let track = axle.track()?;
    (network.track(track)?.kind == TrackKind::Cross).then(|| (track, axle.path()))
}

/// How much light a vehicle gets from the sky, between the surroundings of its axles.
fn shade(front: &Follower, rear: &Follower, axle_distance: f64, now: f32, network: &Network) -> f32 {
    let around = |axle: &Follower| {
        axle.track()
            .and_then(|track| network.track(track))
            .map(|track| track.surroundings)
    };
    let light = |around| match around {
        Surroundings::Canyon => Some(CANYON),
        Surroundings::Tunnel => Some(TUNNEL),
        _ => None,
    };
    let (Some(ahead), Some(behind)) = (around(front), around(rear)) else {
        return now;
    };
    match (ahead, behind) {
        // 0 is the usual light: a value the original has for it alone
        (Surroundings::Flat, Surroundings::Flat) => 0.0,
        (one, other) if one == other => light(one).unwrap_or(now),
        (to, from) => {
            let gone = if front.forwards() {
                front.distance()
            } else {
                front.length(network) - front.distance()
            };
            let share = gone / axle_distance;
            lerp(
                f64::from(light(from).unwrap_or(1.0)),
                f64::from(light(to).unwrap_or(1.0)),
                share,
            ) as f32
        }
    }
}
