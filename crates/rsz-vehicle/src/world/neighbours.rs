// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/neighbours.cpp, vehicle/dynamic/consist.cpp (find_vehicle, update_neighbours)
//! The vehicles ahead and behind, found by going along the tracks.

use rayon::prelude::*;
use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, TrackId, VehicleId};
use rsz_physics::couplers::coupling::distance_between;
use rsz_physics::offtrack::contact::meet;
use rsz_physics::settings::CollisionModel;
use rsz_physics::{Neighbour, VehicleState};
use rsz_scenery::{TrackKind, Way};
use rsz_track::{Follower, Network, Over, Run, Track, Train};

use super::VehicleWorld;
use super::buffer_stops::StopPlace;
use super::crew::wished;
use super::cross_ways;
use super::vehicle::WorldVehicle;
use crate::flank::{self, Placed};

/// How far a vehicle looks for others at least \[m\], and how much farther than it goes in a second: the distance between the outer
/// axles of the two, with a margin.
const LEAST_SCAN: f64 = 10.0;
const SCAN_MARGIN: f64 = 40.0;
/// The distances within which the gap is measured between the ends themselves, not along the tracks \[m\].
const NEAR: f32 = 100.0;
const NEAR_ON_ROAD: f32 = 50.0;
/// Fewer vehicles than these aren't worth a thread of their own.
pub(super) const SIDE_BY_SIDE: usize = 32;
/// The kind of a road vehicle, as the bits of the original.
const ROAD: i32 = 2;

/// A stretch of the way ahead: a track gone over by one of its paths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Leg {
    pub track: TrackId,
    pub path: u8,
    /// To the end of the path.
    pub forwards: bool,
    /// Along the path where the way comes in, and where it goes on \[m\].
    pub from: f64,
    pub to: f64,
    /// How far that is from the axle \[m\].
    pub start: f64,
}

/// A vehicle found along the tracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// The end of it which looks at the one which searched.
    pub end: End,
    /// Between the axles the two are told by \[m\]: not between their ends.
    pub distance: f64,
}

pub(super) fn placed(vehicle: &WorldVehicle) -> Placed {
    Placed {
        position: vehicle.state.frame.position,
        front: vehicle.state.frame.front,
        length: vehicle.stock.definition.length(),
    }
}

/// Whether two vehicles on a road go past each other: each keeps to its side of it.
fn pass_on_road(one: &VehicleState, other: &VehicleState, widths: f64, same_way: bool) -> bool {
    let offset = if same_way {
        one.body.offset_across - other.body.offset_across
    } else {
        one.body.offset_across + other.body.offset_across
    };
    2.0 * offset.abs() > widths
}

/// How far ahead along a stretch of the way the axle of another vehicle on its track is \[m\], below 0 behind, and the end of the
/// vehicle which looks back along it. On a crossroads it may be on another way, which may run against this one and starts
/// elsewhere: it is placed on this one by the end the two have in common (`meet`).
fn place_on_leg(other: &WorldVehicle, track: &Track, leg: &Leg) -> (f64, End) {
    let there = other.axle().distance();
    if track.kind == TrackKind::Cross && other.axle().track() == Some(leg.track) {
        let way = Over {
            path: leg.path,
            forwards: leg.forwards,
        };
        let length = track.path(leg.path).length();
        let path = other.axle().path();
        let on_path = (path, there, track.path(path).length());
        if let Some(seen) = cross_ways::seen_from(track.roads(), (way, length), on_path) {
            let from = if leg.forwards { leg.from } else { length - leg.from };
            return (seen.along - from, other.end_towards(!seen.along_path));
        }
    }
    let ahead = if leg.forwards {
        there - leg.from
    } else {
        leg.from - there
    };
    (ahead, other.end_towards(!leg.forwards))
}

impl VehicleWorld {
    /// The way from an axle of a vehicle out of one of its ends, as the vehicle would go it now, at least so far \[m\]. The way ends
    /// where the tracks do.
    pub(super) fn way_ahead(&self, id: VehicleId, end: End, range: f64, network: &Network) -> Vec<Leg> {
        let Some(vehicle) = self.vehicle(id) else {
            return Vec::new();
        };
        let mut axle = vehicle.axle().clone();
        if axle.track().is_none() {
            return Vec::new();
        }
        let crew = vehicle.state.crew.as_ref();
        let guide = self.guide_of(vehicle);
        let mut wish = |network: &Network, crossing: TrackId| wished(crew, guide, network, crossing);
        let mut run = Run {
            vehicle: id,
            train: Train::default(),
            primary: false,
            on_rails: vehicle.is_rail(),
            driver: false,
            cab_occupied: false,
            intended: None,
            others: &[],
            wish: &mut wish,
        };
        let mut passages = Vec::new();
        let forwards = vehicle.axle().forwards() == (end == End::Front);
        axle.probe(network, end.sign() * range, &mut run, &mut passages);
        let mut start = 0.0;
        passages
            .iter()
            .enumerate()
            .map(|(index, passage)| {
                let leg = Leg {
                    track: passage.track,
                    path: passage.path,
                    // onto the next ones it comes by their start or by their end
                    forwards: if index == 0 { forwards } else { passage.from == 0.0 },
                    from: passage.from,
                    to: passage.to,
                    start,
                };
                start += (passage.to - passage.from).abs();
                leg
            })
            .collect()
    }

    /// The nearest vehicle along the tracks out of an end of this one (`find_vehicle`). `in_line` leaves out those which lie beside
    /// the track and those on the other way of a switch, which it doesn't meet with its end.
    pub fn find_ahead(
        &self,
        id: VehicleId,
        end: End,
        range: f64,
        in_line: bool,
        network: &Network,
    ) -> Option<Found> {
        self.find_on_way(
            id,
            end,
            &self.way_ahead(id, end, range, network),
            in_line,
            network,
        )
    }

    fn find_on_way(
        &self,
        id: VehicleId,
        end: End,
        way: &[Leg],
        in_line: bool,
        network: &Network,
    ) -> Option<Found> {
        way.iter()
            .find_map(|leg| self.find_on_leg(id, end, leg, in_line, network))
    }

    /// The nearest vehicle on a stretch of the way (`ABuFindObject`).
    fn find_on_leg(
        &self,
        id: VehicleId,
        end: End,
        leg: &Leg,
        in_line: bool,
        network: &Network,
    ) -> Option<Found> {
        let track = network.track(leg.track)?;
        if track.bus_fork {
            return self.find_on_fork(id, end, leg, in_line, network);
        }
        let standing = &network.state(leg.track).vehicles;
        if standing.is_empty() {
            return None;
        }
        let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
        let settings = self.fleet.settings();
        // on a switch the vehicles on its other way beside this one are left to the contacts from the side
        let byway = in_line
            && track.kind == TrackKind::Switch
            && settings.collisions == CollisionModel::Physical
            && settings.flank_collisions;
        let mut nearest: Option<Found> = None;
        let mut reach = track.path(leg.path).length();
        for other_id in standing.iter().copied().filter(|other| *other != id) {
            let (Some(other), Some(other_body)) = (self.vehicle(other_id), self.fleet.vehicle(other_id))
            else {
                continue;
            };
            let off_track = body.state.off_track.active || other_body.state.off_track.active;
            if in_line && off_track && !vehicle.in_line_with(other) {
                continue;
            }
            if byway
                && flank::passes_by(
                    Some(leg.path),
                    other.path_on(leg.track),
                    &placed(vehicle),
                    &placed(other),
                )
            {
                continue;
            }
            // and the end of it which looks back along the way
            let (ahead, facing) = place_on_leg(other, track, leg);
            if ahead <= 0.0 || ahead >= reach {
                continue;
            }
            if track.way != Way::Rail {
                let widths = vehicle.stock.definition.fiz.body.width + other.stock.definition.fiz.body.width;
                if pass_on_road(&body.state, &other_body.state, widths, facing != end) {
                    continue;
                }
            }
            reach = ahead;
            nearest = Some(Found {
                vehicle: other_id,
                end: facing,
                distance: leg.start + ahead,
            });
        }
        nearest
    }

    /// The gap between two ends which look at each other, between the faces of what is on them.
    fn gap_between(&self, id: VehicleId, end: End, other: VehicleId, other_end: End) -> Option<Neighbour> {
        let (body, other_body) = (self.fleet.vehicle(id)?, self.fleet.vehicle(other)?);
        let distance = distance_between(body, other_body, self.fleet.settings()) as f32;
        let mut neighbour = Neighbour::along(other, other_end, distance);
        if body.state.off_track.active || other_body.state.off_track.active {
            // off the track the bodies turn against each other: the ends meet where they are
            let (own, theirs) = (self.vehicle(id)?, self.vehicle(other)?);
            let meeting = meet(
                &own.end_point(&body.state, end),
                &theirs.end_point(&other_body.state, other_end),
            );
            // pressed into each other the buffers give along the bisector of the bend, apart the coupling between the beams
            let direction = if meeting.gap < 0.0 {
                meeting.push
            } else {
                meeting.pull
            };
            neighbour.distance = meeting.gap as f32;
            neighbour.off_track = true;
            neighbour.own_share = -direction.dot(own.state.frame.level_front());
            neighbour.other_share = direction.dot(theirs.state.frame.level_front());
        }
        for state in [&body.state.couplers[end], &other_body.state.couplers[other_end]] {
            let adapter = state.adapter.map_or(0.0, |adapter| adapter.length);
            neighbour.distance = (f64::from(neighbour.distance) - adapter) as f32;
        }
        Some(neighbour)
    }

    /// What is next to an end: what is coupled there, or else the nearest vehicle along the tracks. And the buffer stop on the same
    /// way, whatever stands before it.
    fn around_end(
        &self,
        id: VehicleId,
        end: End,
        network: &Network,
    ) -> (Option<Neighbour>, Option<StopPlace>) {
        let Some(body) = self.fleet.vehicle(id) else {
            return (None, None);
        };
        if let Some(coupled) = body.state.couplers[end].coupled {
            return (self.gap_between(id, end, coupled.vehicle, coupled.end), None);
        }
        let range = body.state.body.velocity.abs().max(LEAST_SCAN) + SCAN_MARGIN;
        let way = self.way_ahead(id, end, range, network);
        let found = self.find_on_way(id, end, &way, true, network);
        let neighbour = found.and_then(|found| self.neighbour_of(id, end, found));
        (neighbour, self.stop_on_way(&way))
    }

    fn neighbour_of(&self, id: VehicleId, end: End, found: Found) -> Option<Neighbour> {
        let on_road = self.vehicle(found.vehicle)?.stock.definition.category_flag() == ROAD;
        let distance = found.distance as f32;
        if distance < if on_road { NEAR_ON_ROAD } else { NEAR } {
            self.gap_between(id, end, found.vehicle, found.end)
        } else {
            Some(Neighbour::along(found.vehicle, found.end, distance))
        }
    }

    /// Finds the neighbours of a vehicle anew (`update_neighbours`).
    pub(super) fn update_neighbours(&mut self, id: VehicleId, network: &Network) {
        let found = ByEnd(End::BOTH.map(|end| self.around_end(id, end, network).0));
        self.fleet.set_neighbours(id, found);
    }

    /// Finds the neighbours of these vehicles anew. Each only looks, so they do it side by side. Returns the buffer stops on the ways
    /// out of the ends of each, for [`VehicleWorld::update_track_ends`]: to look along the tracks is what costs, so it is done once.
    pub(super) fn update_all_neighbours(
        &mut self,
        of: &[VehicleId],
        network: &Network,
    ) -> Vec<ByEnd<Option<StopPlace>>> {
        let world = &*self;
        let found: Vec<_> = self.threads.share(|| {
            of.par_iter()
                .with_min_len(SIDE_BY_SIDE)
                .map(|id| End::BOTH.map(|end| world.around_end(*id, end, network)))
                .collect()
        });
        let mut stops = Vec::with_capacity(found.len());
        for (id, found) in of.iter().zip(found) {
            self.fleet
                .set_neighbours(*id, ByEnd(found.map(|(neighbour, _)| neighbour)));
            stops.push(ByEnd(found.map(|(_, stop)| stop)));
        }
        stops
    }

    /// The vehicle whose middle is nearest to a point, within a reach \[m\].
    pub fn nearest_vehicle(&self, point: DVec3, reach: f64) -> Option<VehicleId> {
        self.vehicles()
            .filter(|vehicle| !vehicle.state.waiting)
            .map(|vehicle| (vehicle.state.frame.position.distance_squared(point), vehicle.id))
            .filter(|(distance, _)| *distance < reach * reach)
            .min_by(|one, other| one.0.total_cmp(&other.0))
            .map(|(_, id)| id)
    }

    /// The end of a vehicle nearest to a point, within a reach \[m\]: whose coupler somebody standing there works on. The original
    /// takes the first one within 5 m.
    pub fn nearest_end(&self, point: DVec3, reach: f64) -> Option<(VehicleId, End)> {
        self.vehicles()
            .filter(|vehicle| !vehicle.state.waiting)
            .flat_map(|vehicle| {
                End::BOTH.map(|end| (vehicle.end(end).distance_squared(point), vehicle.id, end))
            })
            .filter(|(distance, ..)| *distance < reach * reach)
            .min_by(|one, other| one.0.total_cmp(&other.0))
            .map(|(_, id, end)| (id, end))
    }
}

impl VehicleWorld {
    /// The same on the fork of a lane beside a bay for the buses, over the way of it into the bay or that of the lane (`FindOnFork`):
    /// one on the other way is passed by where the two are far enough apart.
    fn find_on_fork(
        &self,
        id: VehicleId,
        end: End,
        leg: &Leg,
        in_line: bool,
        network: &Network,
    ) -> Option<Found> {
        /// Between the sides of the two \[m\].
        const MARGIN: f64 = 0.2;
        let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
        let fork = network.track(leg.track)?;
        let (origin, length, against) = fork.on_fork(leg.path, leg.from);
        // the way of the traffic, or back along it
        let onwards = leg.forwards != against;
        let mut reach = if onwards { length - origin } else { origin };
        let width = vehicle.stock.definition.fiz.body.width;
        let mut nearest = None;
        let mut consider = |other_id: VehicleId, axle: &Follower| {
            let (Some(other), Some(other_body)) = (self.vehicle(other_id), self.fleet.vehicle(other_id))
            else {
                return;
            };
            let off_track = body.state.off_track.active || other_body.state.off_track.active;
            if other_id == id || (in_line && off_track && !vehicle.in_line_with(other)) {
                return;
            }
            let (along, _, turned) = fork.on_fork(axle.path(), axle.distance());
            let ahead = if onwards { along - origin } else { origin - along };
            let faces_onwards = axle.forwards() != turned;
            let facing = if faces_onwards == onwards {
                End::Rear
            } else {
                End::Front
            };
            let widths = width + other.stock.definition.fiz.body.width;
            if ahead <= 0.0
                || ahead >= reach
                || pass_on_road(&body.state, &other_body.state, widths, facing != end)
            {
                return;
            }
            if axle.path() != leg.path {
                let way = fork.path(leg.path);
                let corner = other.end(facing);
                let away = corner - way.point(way.nearest(corner));
                if away.x.hypot(away.z) > 0.5 * widths + MARGIN {
                    return;
                }
            }
            reach = ahead;
            nearest = Some(Found {
                vehicle: other_id,
                end: facing,
                distance: leg.start + ahead,
            });
        };
        for other in &network.state(leg.track).vehicles {
            if let Some(vehicle) = self.vehicle(*other) {
                consider(*other, vehicle.axle());
            }
        }
        if onwards {
            // those which took the other way, but have their rear on the fork still
            let other_way = 1 - (leg.path & 1);
            let (_, _, turned) = fork.on_fork(other_way, 0.0);
            let next = network.onward(leg.track, other_way, u8::from(!turned));
            for other in next
                .into_iter()
                .flat_map(|(link, _)| &network.state(link.track).vehicles)
            {
                let trailing = self
                    .vehicle(*other)
                    .map(|vehicle| &vehicle.axles()[1 - (vehicle.state.active_axle & 1)]);
                if let Some(axle) = trailing.filter(|axle| axle.track() == Some(leg.track)) {
                    consider(*other, axle);
                }
            }
        }
        nearest
    }
}
