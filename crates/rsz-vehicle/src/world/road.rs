// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/roadcontacts.cpp, vehicle/dynamic/neighbours.cpp (FindClosedCrossing)
//! Road vehicles hit by trains at the level crossings and by one another at the junctions, and the crossings closed by a train
//! which comes.

use std::f64::consts::FRAC_PI_2;

use rsz_core::glam::DVec3;
use rsz_core::{End, TrackId, VehicleId, math};
use rsz_dynamics::derailment::CLIMBING_LIMIT;
use rsz_physics::VehicleCommand;
use rsz_physics::collisions::crush::end_gives_at;
use rsz_physics::collisions::derail::leaves_track;
use rsz_physics::offtrack::contact::{
    BUFFER_LENGTH, CONTACT_CORRECTION, CONTACT_SLOP, Contact, Footprint, collide, footprint_of,
};
use rsz_physics::offtrack::departure::pull_ratio;
use rsz_physics::settings::CollisionModel;
use rsz_physics::types::Damage;
use rsz_scenery::TrackKind;
use rsz_track::Network;
use serde::{Deserialize, Serialize};

use super::report::Sign;
use super::surroundings::Terrain;
use super::tidings::Tiding;
use super::{VehicleWorld, WorldVehicle};
use crate::road::contact::{self, Body, CLOSING_FLOOR, Motion, Share};
use crate::road::crossing_yield::{self, LOOK_RANGE};
use crate::road::way_crossing::Rules;
use crate::road::zones::RoadZones;

/// Slower than this a vehicle runs into nobody \[m/s\].
const MOVING: f64 = 0.01;
/// Between two looks at the same crossing \[s\]: a train at 160 km/h comes 44 m nearer meanwhile.
const RECHECK: f64 = 1.0;
/// The most tracks looked along to each side of a crossing: some sceneries have them a few metres long.
const MOST_RAILS: usize = 200;
/// The most tracks looked along for a closed crossing ahead of a road vehicle.
const MOST_ROADS: usize = 100;
/// Pushed across so many times harder than a flange climbs at, the wheels jump the rail at once.
const JUMP: f64 = 3.0;

/// Two vehicles which touch, the one of the lower id first.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Meeting {
    pair: (VehicleId, VehicleId),
    /// How deep they were in each other at most \[m\].
    depth: f64,
    seen: bool,
}

/// The vehicles which touch on a road.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Contacts(Vec<Meeting>);

/// A level crossing of [`RoadZones::crossings`], as the drivers of the road vehicles find it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrossingGate {
    /// A train is on it or comes soon.
    pub closed: bool,
    /// When that was looked at \[s\].
    looked: Option<f64>,
}

pub(super) fn gates(zones: &RoadZones) -> Vec<CrossingGate> {
    vec![CrossingGate::default(); zones.crossings().len()]
}

impl WorldVehicle {
    /// Its body for the contacts on a road (`contactPrintOf`), its ends crushed by so much. Up to 2 m the height of a rail vehicle
    /// is that of its floor.
    pub(super) fn contact_print(&self, crushed: rsz_core::ByEnd<f64>) -> Footprint {
        let made = &self.stock.definition.fiz.body;
        if self.is_rail() {
            let height = if made.height > 2.0 { made.height } else { 4.0 };
            return footprint_of(
                &self.state.frame.body(crushed),
                made.length,
                self.body_width(),
                height,
            );
        }
        // a road vehicle has no buffers, which the footprint takes off its length
        let whole = rsz_core::ByEnd::default();
        footprint_of(
            &self.state.frame.body(whole),
            made.length + 2.0 * BUFFER_LENGTH,
            if made.width > 0.5 { made.width } else { 1.8 },
            if made.height > 0.5 { made.height } else { 1.5 },
        )
    }

    /// The two near enough to touch: their bounding circles meet.
    fn is_within_reach(&self, other: &Self) -> bool {
        let (own, theirs) = (&self.stock.definition.fiz.body, &other.stock.definition.fiz.body);
        let apart = other.state.frame.position - self.state.frame.position;
        let reach = 0.5 * (own.length + theirs.length) + own.width.max(theirs.width) + 1.0;
        DVec3::new(apart.x, 0.0, apart.z).length() <= reach
    }

    /// A road vehicle and a rail vehicle going along each other: a car behind a tram in its street, a road beside the rails near
    /// a crossing. They don't meet here.
    fn goes_along(&self, other: &Self) -> bool {
        let parallel = self
            .state
            .frame
            .level_front()
            .dot(other.state.frame.level_front())
            .abs();
        self.is_rail() != other.is_rail() && parallel > math::cos(Rules::default().angle)
    }
}

impl VehicleWorld {
    /// Whether the hits of road vehicles do anything (`RoadWreckMeets`).
    fn road_hits_act(&self) -> bool {
        let settings = self.fleet.settings();
        settings.collisions == CollisionModel::Physical
            && settings.road_collisions
            && settings.crash_damage
            && !settings.debug
    }

    /// On rails or on a road, and not derailed. A wreck sliding off its lane meets the others in the contacts off the track.
    fn is_on_its_track(&self, id: VehicleId) -> bool {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return false;
        };
        vehicle.state.enabled
            && vehicle.stock.definition.category_flag() & 3 != 0
            && !body.state.off_track.active
            && !body.state.body.damage.has(Damage::DERAILED)
    }

    /// A road vehicle on its lane which a derailed one or another wreck can run into.
    pub(super) fn is_road_target(&self, id: VehicleId) -> bool {
        self.road_hits_act()
            && self.vehicle(id).is_some_and(|vehicle| !vehicle.is_rail())
            && self.is_on_its_track(id)
    }

    fn speed_of(&self, id: VehicleId) -> f64 {
        self.fleet
            .vehicle(id)
            .map_or(0.0, |body| body.state.body.velocity)
    }

    /// Coupled to each other or found next to each other along the track: their ends meet in the collisions of the physics.
    fn are_in_line(&self, first: VehicleId, second: VehicleId) -> bool {
        let sees = |one: VehicleId, other: VehicleId| {
            self.fleet.vehicle(one).is_some_and(|body| {
                End::BOTH.iter().any(|end| {
                    body.state.neighbours[*end].is_some_and(|found| found.vehicle == other)
                        || body.state.couplers[*end]
                            .coupled
                            .is_some_and(|coupled| coupled.vehicle == other)
                })
            })
        };
        sees(first, second) || sees(second, first)
    }

    /// The vehicles near each other where a road crosses, each pair once, in the same order in every run.
    fn road_pairs(&self, network: &Network) -> Vec<(VehicleId, VehicleId)> {
        let mut pairs = Vec::new();
        for vehicle in self.vehicles() {
            let id = vehicle.id;
            if self.speed_of(id).abs() <= MOVING || !self.is_on_its_track(id) {
                continue;
            }
            // two road vehicles only at junctions
            let roads = self.settings.road_junctions || vehicle.is_rail();
            let [front, rear] = vehicle.axles();
            for track in [vehicle.track(), front.track(), rear.track()]
                .into_iter()
                .flatten()
            {
                let near = self.road_zones.of_track(track).iter();
                for other in near.flat_map(|track| &network.state(*track).vehicles) {
                    let Some(other) = self.vehicle(*other).filter(|other| other.id != id) else {
                        continue;
                    };
                    if (roads || other.is_rail()) && vehicle.is_within_reach(other) {
                        pairs.push((id.min(other.id), id.max(other.id)));
                    }
                }
            }
        }
        pairs.sort_unstable();
        pairs.dedup();
        pairs
    }

    /// The hits of the road vehicles in a frame (`updateRoadContacts`).
    pub(super) fn update_road_contacts(&mut self, network: &Network, terrain: &dyn Terrain) {
        let settings = self.fleet.settings();
        if settings.collisions == CollisionModel::Old
            || !settings.road_collisions
            || self.road_zones.is_empty()
        {
            return;
        }
        let pairs = self.road_pairs(network);
        self.road_contacts
            .0
            .iter_mut()
            .for_each(|meeting| meeting.seen = false);
        for (first, second) in pairs {
            self.meet_on_road(first, second, network, terrain);
        }
        let report = &mut self.report;
        self.road_contacts.0.retain(|meeting| {
            if !meeting.seen {
                let (first, other) = meeting.pair;
                let depth = meeting.depth;
                report.tidings.push((first, Tiding::Parted { other, depth }));
            }
            meeting.seen
        });
    }

    /// Two vehicles near each other on a road (`roadContact`).
    fn meet_on_road(
        &mut self,
        first: VehicleId,
        second: VehicleId,
        network: &Network,
        terrain: &dyn Terrain,
    ) {
        let (Some(one), Some(other)) = (self.vehicle(first), self.vehicle(second)) else {
            return;
        };
        // two on the rails meet by their buffers and at the switches, not here
        if one.is_rail() && other.is_rail()
            || !self.is_on_its_track(first)
            || !self.is_on_its_track(second)
            || self.are_in_line(first, second)
            || one.goes_along(other)
        {
            return;
        }
        let (Some(body), Some(other_body)) = (self.road_body(first), self.road_body(second)) else {
            return;
        };
        let Some(hit) = collide(&body.print, &other_body.print) else {
            return;
        };
        let (speed, other_speed) = (self.speed_of(first), self.speed_of(second));
        let closing = -(other_body.guide * other_speed - body.guide * speed).dot(hit.normal);
        let pair = (first, second);
        let known = self
            .road_contacts
            .0
            .iter()
            .position(|meeting| meeting.pair == pair);
        let at = match known {
            Some(at) => at,
            // in each other without closing in: placed so by the scenery, or touching
            None if closing < CLOSING_FLOOR => return,
            None => {
                self.report.signs.push((first, Sign::Hit(second, closing)));
                self.road_contacts.0.push(Meeting {
                    pair,
                    depth: 0.0,
                    seen: true,
                });
                self.road_contacts.0.len() - 1
            }
        };
        let meeting = &mut self.road_contacts.0[at];
        meeting.seen = true;
        meeting.depth = meeting.depth.max(hit.depth);
        // with no damage by crashes the vehicles go through each other
        if closing < CLOSING_FLOOR || !self.road_hits_act() {
            return;
        }
        // one of another machine is thrown aside there and stands in the way here till that is told, while the one of this machine
        // has its share already
        for (id, other) in [(first, second), (second, first)] {
            if self.vehicle(id).is_some_and(WorldVehicle::is_replica)
                && self.vehicle(other).is_some_and(|other| !other.is_replica())
                && !self.is_hit_anew(id)
            {
                return;
            }
        }
        let outcome = contact::respond(&hit, &body, &other_body);
        self.take_road_share(first, &outcome.first, network, terrain);
        self.take_road_share(second, &outcome.second, network, terrain);
        // a wreck meets the other one in the contacts off the track from now on
        if !self.is_on_its_track(first) || !self.is_on_its_track(second) {
            self.road_contacts.0.retain(|meeting| meeting.pair != pair);
        }
    }

    /// A vehicle as a hit on a road takes it (`roadBodyOf`).
    fn road_body(&self, id: VehicleId) -> Option<Body> {
        let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
        let (definition, state) = (&vehicle.stock.definition, &body.state);
        let crushed = rsz_core::ByEnd(End::BOTH.map(|end| state.couplers[end].crush));
        Some(Body {
            rail: vehicle
                .is_rail()
                .then(|| End::BOTH.map(|end| end_gives_at(definition, state, end))),
            mass: state.body.mass.total,
            print: vehicle.contact_print(crushed),
            guide: vehicle.state.frame.level_front(),
            motion: Motion::Guided(state.body.velocity),
        })
    }

    /// A vehicle takes its share of a hit: along its track, or as a wreck off its lane (`takeHit`, `takeRoadShare`).
    fn take_road_share(&mut self, id: VehicleId, share: &Share, network: &Network, terrain: &dyn Terrain) {
        let Some(vehicle) = self.vehicle(id) else { return };
        let along = share.velocity.dot(vehicle.state.frame.level_front());
        if vehicle.is_rail() {
            self.push(id, along);
            self.damage_by_road_vehicle(id, share);
            return;
        }
        if share.wrecked {
            let why = "hit on a road".to_owned();
            self.harm(id, VehicleCommand::WreckOnRoad { why });
            if self
                .fleet
                .with_turn(id, |turn| leaves_track(turn))
                .unwrap_or(false)
            {
                self.begin_off_track(id, network, terrain);
                self.kick(id, share.velocity, share.yaw_rate);
                return;
            }
        }
        self.push(id, along);
    }

    /// Makes a vehicle on its track faster or slower at once \[m/s\].
    pub(super) fn push(&mut self, id: VehicleId, by: f64) {
        // one of another machine is pushed there
        if self.vehicle(id).is_some_and(|vehicle| !vehicle.is_replica()) {
            self.fleet
                .with_turn(id, |turn| turn.state_mut().body.velocity += by);
        }
    }

    /// Changes the motion of a vehicle off its track at once.
    pub(super) fn kick(&mut self, id: VehicleId, velocity: DVec3, yaw_rate: f64) {
        if self.vehicle(id).is_none_or(WorldVehicle::is_replica) {
            return;
        }
        self.fleet.with_turn(id, |turn| {
            let state = turn.state_mut();
            state.off_track.kick(velocity, yaw_rate);
            state.body.velocity = state.off_track.speed;
        });
    }

    /// The end of a rail vehicle crushed, and its wheels off the rail if it was pushed across hard enough (`damageRailVehicle`).
    fn damage_by_road_vehicle(&mut self, id: VehicleId, share: &Share) {
        if let (Some(end), true) = (share.end, share.crush > 0.0) {
            let why = "a road vehicle".to_owned();
            self.harm(
                id,
                VehicleCommand::CrushEnd {
                    end,
                    depth: share.crush,
                    why,
                },
            );
        }
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let made = &body.definition().fiz;
        let mass = body.state.body.mass.total - made.body.rotating_mass;
        if mass <= 0.0 || body.state.body.damage.has(Damage::DERAILED) {
            return;
        }
        let across = share.across.abs();
        if pull_ratio(across, FRAC_PI_2, mass, made.wheels.axles) >= JUMP * CLIMBING_LIMIT {
            self.harm(
                id,
                VehicleCommand::DerailFlank {
                    side: if share.across >= 0.0 { 1 } else { -1 },
                    acceleration: across / mass,
                    why: "pushed across by a road vehicle".to_owned(),
                },
            );
        }
    }

    /// A vehicle off its track runs into a road vehicle on its lane (`roadWreckContact`). The normal of the contact goes out of the
    /// first into the second.
    pub(super) fn hit_road_vehicle(
        &mut self,
        (loose, loose_print): (VehicleId, &Footprint),
        car: VehicleId,
        hit: &Contact,
        network: &Network,
        terrain: &dyn Terrain,
    ) {
        let (Some(loose_body), Some(car_body)) = (self.road_body(loose), self.road_body(car)) else {
            return;
        };
        let Some(motion) = self.fleet.vehicle(loose).map(|body| &body.state.off_track) else {
            return;
        };
        // the end of a rail vehicle doesn't give here: only its motion is asked for
        let loose_body = Body {
            rail: loose_body.rail.map(|_| [0.0; 2]),
            print: *loose_print,
            guide: loose_print.axis,
            motion: Motion::Loose {
                velocity: motion.velocity(),
                yaw_rate: motion.yaw_rate,
            },
            ..loose_body
        };
        let outcome = contact::respond(hit, &loose_body, &car_body);
        if outcome.closing >= CLOSING_FLOOR {
            self.kick(loose, outcome.first.velocity, outcome.first.yaw_rate);
            self.take_road_share(car, &outcome.second, network, terrain);
        }
        // moved out of the car, as out of a vehicle on the rails
        let correction = CONTACT_CORRECTION * (hit.depth - CONTACT_SLOP).max(0.0);
        if correction > 0.0 {
            self.nudge(loose, -hit.normal * correction);
        }
    }

    /// Moves a vehicle off its track out of another body.
    pub(super) fn nudge(&mut self, id: VehicleId, by: DVec3) {
        // one of another machine is where that machine tells
        if self.vehicle(id).is_none_or(WorldVehicle::is_replica) {
            return;
        }
        self.fleet
            .with_turn(id, |turn| turn.state_mut().off_track.nudge(by));
        self.place_off_track(id);
    }

    /// The level crossings of the scenery, and whether each is closed as it was last looked at.
    pub fn level_crossings(
        &self,
    ) -> impl Iterator<Item = (&crate::road::zones::LevelCrossing, &CrossingGate)> {
        self.road_zones.crossings().iter().zip(&self.gates)
    }

    /// Whether a train is on a level crossing or comes soon (`CrossingClosed`). Looked at anew once a second.
    fn is_crossing_closed(&mut self, index: usize, network: &Network) -> bool {
        let time = self.time;
        let (Some(crossing), Some(gate)) = (self.road_zones.crossings().get(index), self.gates.get(index))
        else {
            return false;
        };
        if gate
            .looked
            .is_some_and(|looked| (0.0..RECHECK).contains(&(time - looked)))
        {
            return gate.closed;
        }
        let half_road = 0.5 * (crossing.on_rail[1] - crossing.on_rail[0]).abs();
        let mut trains = Vec::new();
        let mut gather = |rail: TrackId| {
            for id in &network.state(rail).vehicles {
                let Some(vehicle) = self.vehicle(*id) else {
                    continue;
                };
                let frame = &vehicle.state.frame;
                let velocity = frame.level_front() * self.speed_of(*id);
                let length = vehicle.stock.definition.length();
                trains.push(crossing_yield::train_at(
                    crossing.point,
                    half_road,
                    frame.position,
                    length,
                    velocity,
                ));
            }
        };
        gather(crossing.rail);
        let length = network
            .track(crossing.rail)
            .map_or(0.0, |rail| rail.path(0).length());
        for side in [1_u8, 0] {
            let (mut rail, mut end) = (crossing.rail, side);
            let mut covered = if side == 1 {
                length - crossing.on_rail[1]
            } else {
                crossing.on_rail[0]
            };
            for _ in 0..MOST_RAILS {
                if covered >= LOOK_RANGE {
                    break;
                }
                let Some((link, _)) = network.onward(rail, network.state(rail).set, end) else {
                    break;
                };
                if link.track == crossing.rail {
                    break;
                }
                (rail, end) = (link.track, 1 - (link.end & 1));
                gather(rail);
                covered += network
                    .track(rail)
                    .map_or(0.0, |track| track.path(link.path).length());
            }
        }
        let closed = crossing_yield::closed(trains);
        self.gates[index] = CrossingGate {
            closed,
            looked: Some(time),
        };
        closed
    }

    /// How far the nearest level crossing a train keeps closed is ahead of an end of a road vehicle \[m\], for its driver to stop
    /// before it (`FindClosedCrossing`). None within the range.
    pub fn find_closed_crossing(
        &mut self,
        id: VehicleId,
        end: End,
        range: f64,
        network: &Network,
    ) -> Option<f64> {
        let settings = self.fleet.settings();
        let yields = self.settings.road_yield
            && settings.road_collisions
            && settings.collisions == CollisionModel::Physical;
        if !yields || self.road_zones.is_empty() {
            return None;
        }
        let vehicle = self.vehicle(id)?;
        let front = vehicle.end(end);
        let heading = vehicle.state.frame.level_front() * end.sign();
        // but past a crossroads along the road (MaSzyna #1458): the heading of a vehicle which is to turn there says nothing of
        // what lies beyond. How far its end is from its axle then
        let reach = crossing_yield::ahead(vehicle.axle().placement().position, heading, front);
        let mut crossed = false;
        for leg in self
            .way_ahead(id, end, range, network)
            .into_iter()
            .take(MOST_ROADS)
        {
            let crossings: Vec<_> = self
                .road_zones
                .crossings_of(leg.track)
                .map(|(index, crossing)| (index, crossing.on_road))
                .collect();
            let track = network.track(leg.track);
            let at_crossroads = track.is_some_and(|track| track.kind == TrackKind::Cross);
            let beyond = crossed && !at_crossroads;
            crossed |= at_crossroads;
            let place = |distance: f64| {
                let path = track?.path(0);
                if beyond {
                    let along = if leg.forwards {
                        distance
                    } else {
                        path.length() - distance
                    };
                    return Some(leg.start + along - reach);
                }
                Some(crossing_yield::ahead(front, heading, path.point_at(distance)))
            };
            let mut nearest: Option<f64> = None;
            for (index, on_road) in crossings {
                let edges = crossing_yield::edges_of(leg.forwards, on_road[0], on_road[1]);
                let (Some(entry), Some(exit)) = (place(edges.entry), place(edges.exit)) else {
                    continue;
                };
                // behind already, or open
                if exit < 0.0 || !self.is_crossing_closed(index, network) {
                    continue;
                }
                nearest = Some(nearest.map_or(entry, |nearest| nearest.min(entry)));
            }
            if nearest.is_some() {
                return nearest;
            }
        }
        None
    }
}
