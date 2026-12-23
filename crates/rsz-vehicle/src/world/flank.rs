// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (update_flank_contacts, gather_flank_pairs, flank_contact, foul_of)
//! Vehicles on the two ways of a switch which run into each other from the side.

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, TrackId, VehicleId};
use rsz_physics::offtrack::contact::{Footprint, collide, footprint_of};
use rsz_physics::settings::CollisionModel;
use rsz_physics::types::Damage;
use rsz_physics::{VehicleCommand, VehicleState};
use rsz_track::Network;
use serde::{Deserialize, Serialize};

use super::neighbours::placed;
use super::report::Sign;
use super::{VehicleWorld, WorldVehicle};
use crate::flank::fouling::NOMINAL;
use crate::flank::{Body, Climb, Load, ends_meet, respond};
use crate::num::left_of;

/// Slower than this a vehicle runs into nobody \[m/s\].
const MOVING: f64 = 0.01;
/// How far from the axis of a way the room of a vehicle on it reaches at its fouling point \[m\]: half the spacing of the axes
/// there.
const FOUL_ROOM: f64 = 0.5 * NOMINAL;

/// Two vehicles which touch, the one of the lower id first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Touch {
    pair: (u32, u32),
    /// How far the wheels of each climbed the rail.
    climbed: [Climb; 2],
    seen: bool,
}

/// The vehicles which touch from the side.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Contacts(Vec<Touch>);

impl WorldVehicle {
    /// Its body as it stands: off the track by its motion there, on the track upright on it (`footprint_of`).
    pub(super) fn body_print(&self, state: &VehicleState) -> Footprint {
        if state.off_track.active {
            // the length of its shape: of a road vehicle with no buffers longer than its definition
            let shape = &state.off_track.shape;
            return footprint_of(&state.off_track.pose, shape.length, shape.width, shape.height);
        }
        let made = &self.stock.definition.fiz.body;
        // its ends as crushed as those of one off the track: the room a crushed end left is no contact of the bodies
        let crushed = ByEnd(End::BOTH.map(|end| state.couplers[end].crush));
        let height = if made.height > 2.0 { made.height } else { 4.0 };
        footprint_of(
            &self.state.frame.body(crushed),
            made.length,
            self.body_width(),
            height,
        )
    }

    fn flank_body(&self, state: &VehicleState, print: Footprint) -> Body {
        let made = &self.stock.definition.fiz;
        Body {
            mass: state.body.mass.total,
            wheel_mass: state.body.mass.total - made.body.rotating_mass,
            axles: if made.wheels.axles > 0 {
                made.wheels.axles
            } else {
                4
            },
            pivots: made.wheels.bogie_distance,
            print,
            guide: self.state.frame.level_front(),
            speed: state.body.velocity,
        }
    }
}

/// The corners of a body, level.
fn corners(print: &Footprint) -> [DVec3; 4] {
    let (along, across) = (
        print.axis * print.half_length,
        left_of(print.axis) * print.half_width,
    );
    [along + across, along - across, across - along, -along - across].map(|corner| print.centre + corner)
}

impl VehicleWorld {
    /// On rails, not off them (`on_rails`).
    fn is_on_rails(&self, id: VehicleId) -> bool {
        self.vehicle(id)
            .is_some_and(|vehicle| vehicle.state.enabled && vehicle.is_rail())
            && self
                .fleet
                .vehicle(id)
                .is_some_and(|body| !body.state.off_track.active)
    }

    /// Coupled to each other, or, with `neighbours`, the ones the search along the track found: their ends meet, not their sides
    /// (`joined`).
    fn are_joined(&self, first: VehicleId, second: VehicleId, neighbours: bool) -> bool {
        let sees = |one: VehicleId, other: VehicleId| {
            self.fleet.vehicle(one).is_some_and(|body| {
                End::BOTH.iter().any(|end| {
                    body.state.couplers[*end]
                        .coupled
                        .is_some_and(|coupled| coupled.vehicle == other)
                        || neighbours
                            && body.state.neighbours[*end].is_some_and(|found| found.vehicle == other)
                })
            })
        };
        sees(first, second) || neighbours && sees(second, first)
    }

    /// The moving vehicles at the fouling points of the switches with those on the other way, each pair once, in the same order in
    /// every run (`gather_flank_pairs`).
    fn flank_pairs(&self, network: &Network) -> Vec<(VehicleId, VehicleId)> {
        let mut pairs = Vec::new();
        for vehicle in self.vehicles() {
            let moving = |id| {
                self.fleet
                    .vehicle(id)
                    .is_some_and(|body| body.state.body.velocity.abs() > MOVING)
            };
            if !moving(vehicle.id) || !self.is_on_rails(vehicle.id) {
                continue;
            }
            for axle in vehicle.axles() {
                let Some(track) = axle.track() else { continue };
                for zone in self.flank_zones.of_track(track) {
                    // the way of the switch the vehicle is on: of its track, on the switch of its axle
                    let way = zone.path.unwrap_or(axle.path());
                    let on_switch = network.state(zone.switch).vehicles.iter().filter(|other| {
                        self.vehicle(**other)
                            .is_some_and(|other| other.path_on(zone.switch) != Some(way))
                    });
                    let beside = self.flank_zones.tracks_of(zone.switch, 1 - (way & 1));
                    let beside = beside.iter().flat_map(|track| &network.state(*track).vehicles);
                    for other in on_switch
                        .chain(beside)
                        .copied()
                        .filter(|other| *other != vehicle.id)
                    {
                        pairs.push((vehicle.id.min(other), vehicle.id.max(other)));
                    }
                }
            }
        }
        pairs.sort_unstable();
        pairs.dedup();
        pairs
    }

    /// The contacts from the side in a frame \[s\] (`update_flank_contacts`).
    pub(super) fn update_flank_contacts(&mut self, network: &Network, time: f64) {
        let settings = self.fleet.settings();
        if settings.collisions == CollisionModel::Old || !settings.flank_collisions || time <= 0.0 {
            return;
        }
        // else only told, they go through each other as before
        let acting = settings.collisions == CollisionModel::Physical;
        let pairs = self.flank_pairs(network);
        self.flank_contacts
            .0
            .iter_mut()
            .for_each(|touch| touch.seen = false);
        for (first, second) in pairs {
            self.meet_from_the_side(first, second, time, acting);
        }
        self.flank_contacts.0.retain(|touch| touch.seen);
    }

    /// Two vehicles near the fouling point of a switch (`flank_contact`).
    fn meet_from_the_side(&mut self, first: VehicleId, second: VehicleId, time: f64, acting: bool) {
        if !self.is_on_rails(first) || !self.is_on_rails(second) || self.are_joined(first, second, acting) {
            return;
        }
        let (Some(one), Some(other)) = (self.vehicle(first), self.vehicle(second)) else {
            return;
        };
        if ends_meet(&placed(one), &placed(other)) {
            return;
        }
        // the bounding circles first
        let (own, theirs) = (&one.stock.definition.fiz.body, &other.stock.definition.fiz.body);
        let apart = other.state.frame.position - one.state.frame.position;
        let reach = 0.5 * (own.length + theirs.length) + own.width.max(theirs.width) + 1.0;
        if DVec3::new(apart.x, 0.0, apart.z).length() > reach {
            return;
        }
        let (Some(body), Some(other_body)) = (self.fleet.vehicle(first), self.fleet.vehicle(second)) else {
            return;
        };
        let (print, other_print) = (one.body_print(&body.state), other.body_print(&other_body.state));
        let Some(hit) = collide(&print, &other_print) else {
            return;
        };
        let (body, other_body) = (
            one.flank_body(&body.state, print),
            other.flank_body(&other_body.state, other_print),
        );
        let response = respond(&hit, &body, &other_body, time);
        let pair = (first.0, second.0);
        let at = match self.flank_contacts.0.iter().position(|touch| touch.pair == pair) {
            Some(at) => at,
            // side by side without closing in: placed so by the scenery, or tracks too close together
            None if response.force <= 0.0 => return,
            None => {
                // which of the two hit the other: the one with its end in the contact, of two such or none the faster one
                let strikes = if response.first.corner == response.second.corner {
                    body.speed.abs() >= other_body.speed.abs()
                } else {
                    response.first.corner
                };
                let (striker, struck) = if strikes { (first, second) } else { (second, first) };
                self.report
                    .signs
                    .push((striker, Sign::Hit(struck, response.closing)));
                self.flank_contacts.0.push(Touch {
                    pair,
                    ..Touch::default()
                });
                self.flank_contacts.0.len() - 1
            }
        };
        self.flank_contacts.0[at].seen = true;
        if !acting {
            return;
        }
        for (id, load, mass) in [
            (first, &response.first, body.mass),
            (second, &response.second, other_body.mass),
        ] {
            if load.along != 0.0 && mass > 0.0 {
                self.push(id, load.along * time / mass);
            }
        }
        for (side, (id, load)) in [(first, &response.first), (second, &response.second)]
            .into_iter()
            .enumerate()
        {
            let mut climb = self.flank_contacts.0[at].climbed[side];
            self.climb_off(id, &mut climb, load, time);
            self.flank_contacts.0[at].climbed[side] = climb;
        }
    }

    /// A vehicle whose wheels climbed the rail in the contact leaves the rails (`climb_off`).
    fn climb_off(&mut self, id: VehicleId, climb: &mut Climb, load: &Load, time: f64) {
        let settings = self.fleet.settings();
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        if body.state.body.damage.has(Damage::DERAILED) || !settings.crash_damage || settings.debug {
            *climb = Climb::default();
            return;
        }
        if !climb.update(load, body.state.body.velocity.abs() * time) {
            return;
        }
        *climb = Climb::default();
        let mass = body.state.body.mass.total - body.definition().fiz.body.rotating_mass;
        self.harm(
            id,
            VehicleCommand::DerailFlank {
                side: if load.across >= 0.0 { 1 } else { -1 },
                acceleration: if mass > 0.0 { load.across.abs() / mass } else { 0.0 },
                why: "hit from the side at a switch".to_owned(),
            },
        );
    }

    /// The vehicles which stand foul of a switch, short of its fouling point: with each the switch, and how far they reach into
    /// the room of its other way \[m\] (`log_foul_vehicles`). For the check of a scenery.
    pub fn foul_vehicles(&self) -> Vec<(VehicleId, TrackId, f64)> {
        let mut foul: Vec<(VehicleId, TrackId, f64)> = Vec::new();
        for vehicle in self.vehicles().filter(|vehicle| self.is_on_rails(vehicle.id)) {
            let Some(body) = self.fleet.vehicle(vehicle.id) else {
                continue;
            };
            let corners = corners(&vehicle.body_print(&body.state));
            for axle in vehicle.axles() {
                let Some(track) = axle.track() else { continue };
                for zone in self.flank_zones.of_track(track) {
                    let way = zone.path.unwrap_or(axle.path()) & 1;
                    let nearest = corners
                        .iter()
                        .map(|corner| self.flank_zones.clearance(zone.switch, 1 - way, *corner))
                        .fold(f64::MAX, f64::min);
                    if nearest >= FOUL_ROOM {
                        continue;
                    }
                    let depth = FOUL_ROOM - nearest;
                    match foul
                        .iter_mut()
                        .find(|known| (known.0, known.1) == (vehicle.id, zone.switch))
                    {
                        Some(known) => known.2 = known.2.max(depth),
                        None => foul.push((vehicle.id, zone.switch, depth)),
                    }
                }
            }
        }
        foul
    }
}
