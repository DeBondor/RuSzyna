// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/offtrack.cpp, vehicle/dynamic/update.cpp (track_without_rails)
//! A derailed vehicle on the ground beside its track: what the world gives the motion of [`rsz_physics::offtrack`], and what comes
//! of it for the vehicles coupled to it.

use std::sync::Arc;

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{ByEnd, End, TrackId, VehicleId, math};
use rsz_dynamics::derailment::{
    CLIMBING_LIMIT, Notice, OFF_RAILS_FRICTION, Reason, TrackDamage, WINDOW, contact_spacing, rails_missing,
};
use rsz_physics::collisions::derail::centre_of_gravity;
use rsz_physics::offtrack::contact::{BUFFER_HEIGHT, BUFFER_LENGTH, EndForce, EndPoint, force_on, meet};
use rsz_physics::offtrack::departure::{draw_scatter, pull_ratio, seed_of, stopping_distance};
use rsz_physics::offtrack::ground::{Formation, MeshGround, Site, Triangle};
use rsz_physics::offtrack::state::BodyShape;
use rsz_physics::offtrack::{self, Ground, Start};
use rsz_physics::types::Damage;
use rsz_physics::{VehicleCommand, VehicleState};
use rsz_scenery::Way;
use rsz_track::{Follower, Network};

use super::VehicleWorld;
use super::frame::Frame;
use super::report::Notice as Told;
use super::surroundings::Terrain;
use super::vehicle::{Sliding, WorldVehicle};
use crate::num::{keep, left_of, level_unit};

/// The most triangles of ground taken for a vehicle, the nearest ones.
const MOST_TRIANGLES: usize = 400_000;
/// The farthest the ground is gathered \[m\].
const FARTHEST: f64 = 600.0;
/// How near the edge of its ground a vehicle comes before more is gathered \[m\].
const EDGE: f64 = 30.0;
/// The least the axles go along the track with a vehicle on the ground \[m\]: one rocking in place would set off the events of the
/// end of a track in every frame.
const AXLES_STEP: f64 = 0.1;

impl WorldVehicle {
    /// An end where it meets the one coupled to it: the middle of its buffer beam, the way it faces. Off the track, over its base on
    /// the ground as it stands: rolled over, its ends go with it as far as the coupling holds them, and the buffers of the side it
    /// rolled to miss those of an upright one (`end_point_of`).
    pub(super) fn end_point(&self, state: &VehicleState, end: End) -> EndPoint {
        let motion = &state.off_track;
        let axis = self.state.frame.level_front();
        let middle = if motion.active {
            motion.position
        } else {
            self.state.frame.position
        };
        EndPoint {
            point: middle
                + DVec3::Y * BUFFER_HEIGHT
                + axis * (end.sign() * 0.5 * self.stock.definition.length()),
            outward: axis * end.sign(),
            roll: if motion.active { motion.tipped() } else { 0.0 },
            crush: state.couplers[end].crush,
        }
    }

    /// The axle which leads while its bogies are on two ways of a switch.
    fn forked_leading_axle(&self, velocity: f64) -> Option<&Follower> {
        let leading = usize::from(velocity < 0.0);
        self.state
            .forks
            .are_bogies_apart(&self.state.axles)
            .then(|| &self.state.axles[leading])
    }

    /// The direction of the track under the vehicle, level, the way its front faces (`track_front`).
    fn track_front(&self, velocity: f64, network: &Network) -> DVec3 {
        let [front, rear] = self.state.axles.each_ref().map(|axle| axle.placement().position);
        let chord = level_unit(front - rear, DVec3::Z);
        // forked, the line between the axles is a chord across the two ways: the track of the leading axle instead
        if let Some(leading) = self.forked_leading_axle(velocity) {
            let way = leading.path_direction(network, 1.0);
            if way.length() > 0.5 {
                return if way.dot(chord) >= 0.0 { way } else { -way };
            }
        }
        chord
    }

    /// The bed of the track it slides over (`track_bed`).
    fn track_bed(&self, velocity: f64, network: &Network) -> Formation {
        let [front, rear] = self.state.axles.each_ref().map(|axle| axle.placement().position);
        let mut bed = Formation {
            point: self
                .forked_leading_axle(velocity)
                .map_or(0.5 * (front + rear), |leading| leading.placement().position),
            direction: self.track_front(velocity, network),
            ..Formation::default()
        };
        let half_width = self
            .axle()
            .track()
            .and_then(|track| network.track(track))
            .map(|track| {
                let side = track.look.as_ref().map_or(0.9, |look| look.width);
                0.5 * f64::from(track.width).abs() + f64::from(side).abs()
            });
        if let Some(half_width) = half_width {
            // the ballast out of the rails, as wide as the track is drawn
            bed.half_width = keep(half_width, 1.2, 3.5);
        }
        if !self.is_rail() {
            // a road: its surface is where the wheels are, with no ballast under them, and past its sides a slope of 1:3, the
            // gentlest of those of embankments: a car sliding across 1:1.5 at the friction of its tyres would trip over
            bed.depth = 0.0;
            bed.slope = 3.0;
            if let Some(half_width) = half_width {
                bed.half_width = half_width.max(1.2);
            }
        }
        bed
    }

    /// The outer side of the curve under it: 1 to its left, -1 to its right, 0 on a straight track (`outward_side`).
    fn outward_side(&self, acceleration: f64, network: &Network) -> i32 {
        let [front, rear] = &self.state.axles;
        // the track as designed turns from the rear axle to the front one: the outside of its curve, or its inside where a
        // buckle bends the line the other way more than the curve does
        let design = math::sin(f64::from(rear.placement().heading) - f64::from(front.placement().heading));
        if design.abs() >= 1e-4 {
            let outside = if design > 0.0 { -1 } else { 1 };
            return if acceleration < 0.0 { -outside } else { outside };
        }
        // a straight track: the path under the vehicle as it is, a buckle on it, turns from the rear axle to the front one
        let turn = front
            .path_direction(network, 1.0)
            .dot(left_of(rear.path_direction(network, 1.0)));
        // under a tenth of a milliradian it is a straight track; turning left, the outside of the curve is on the right
        if turn.abs() < 1e-4 {
            0
        } else if turn > 0.0 {
            -1
        } else {
            1
        }
    }

    /// The room its body takes on the ground, for its motion there (`begin_off_track`).
    pub(super) fn sliding_shape(&self, state: &VehicleState) -> BodyShape {
        let definition = &self.stock.definition;
        let made = &definition.fiz.body;
        let (length, base) = (definition.length(), self.state.axle_distance.max(1.0));
        let mass = state.body.mass.total;
        if self.is_rail() {
            return BodyShape {
                length,
                width: self.body_width(),
                // a height up to 2 m in the definition is that of the floor, the older meaning of the key
                height: if made.height > 2.0 { made.height } else { 4.0 },
                centre_of_gravity: centre_of_gravity(definition, state),
                contact_spacing: contact_spacing(definition.gauge()),
                base,
                mass,
                ..BodyShape::default()
            };
        }
        // a road vehicle has no buffers, which the footprint takes off the length, and may be under 2 m high
        let width = if made.width > 0.5 { made.width } else { 1.8 };
        let height = if made.height > 0.5 { made.height } else { 1.5 };
        BodyShape {
            length: length + 2.0 * BUFFER_LENGTH,
            width,
            height,
            // with these a car of 1.45 m has a static stability factor of 1.3, one of the middling ones
            contact_spacing: 0.85 * width,
            centre_of_gravity: 0.38 * height,
            base,
            mass,
            ..BodyShape::default()
        }
    }

    /// Where the rails are missing under it: a derailer closed, or a track laid without them.
    pub(super) fn track_without_rails(&self, network: &Network) -> Option<TrackId> {
        let damage = |track: TrackId| TrackDamage(network.state(track).damage);
        if let Some(track) = self
            .track()
            .filter(|track| damage(*track).has(TrackDamage::NO_RAIL))
        {
            return Some(track);
        }
        self.axles().iter().filter_map(Follower::track).find(|id| {
            network
                .track(*id)
                .is_some_and(|track| rails_missing(damage(*id), track.way == Way::Rail, track.made))
        })
    }

    /// The bodies of the ground it stands on and the ground of the scenery around it.
    fn site(&self, velocity: f64, network: &Network) -> Site<'_> {
        Site {
            terrain: self.terrain.as_deref().map(|ground| ground as &dyn Ground),
            bed: self.track_bed(velocity, network),
        }
    }
}

/// The push of the buffers on an end \[N\], negative the pull of its coupling.
fn compression_of(state: &VehicleState, end: End) -> f64 {
    let force = state.couplers[end].force;
    if end == End::Front { -force } else { force }
}

impl VehicleWorld {
    /// Gathers the ground a vehicle may slide over (`gather_off_track_terrain`).
    fn gather_ground(&mut self, id: VehicleId, terrain: &dyn Terrain) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let velocity = body.state.body.velocity;
        let motion = &body.state.off_track;
        let length = vehicle.stock.definition.length();
        let (position, heading) = if motion.active {
            (motion.pose.position, motion.heading)
        } else {
            (vehicle.state.frame.position, vehicle.state.frame.level_front())
        };
        // as far as it may slide, and some
        let slide = stopping_distance(velocity, OFF_RAILS_FRICTION, 0.0).unwrap_or(0.0);
        let reach = (slide + length + 50.0).min(FARTHEST);
        let stop = position + heading * f64::copysign((reach - length - 50.0).max(0.0), velocity);
        let plan = |point: DVec3| DVec2::new(point.x, point.z);
        // the ground of another vehicle, where it covers the way this one goes
        let margin = DVec2::splat(length + EDGE);
        let low = plan(position).min(plan(stop)) - margin;
        let high = plan(position).max(plan(stop)) + margin;
        let shared = self
            .vehicles()
            .filter(|other| !other.state.sliding.own_ground)
            .filter_map(|other| other.terrain.as_ref())
            .find(|ground| ground.covers_area(low, high))
            .map(Arc::clone);
        let mut own = false;
        let ground = shared.or_else(|| {
            let around = DVec2::splat(reach);
            let (low, high) = (plan(position) - around, plan(position) + around);
            let mut triangles = Vec::new();
            terrain.triangles(low, high, &mut triangles);
            if triangles.len() > MOST_TRIANGLES {
                // a scenery dense enough to make it slow: the triangles nearest to it are enough
                let distance = |triangle: &Triangle| {
                    let middle = (triangle[0] + triangle[1] + triangle[2]) / 3.0;
                    (middle.x - position.x).abs().max((middle.z - position.z).abs())
                };
                triangles.select_nth_unstable_by(MOST_TRIANGLES, |one, other| {
                    distance(one).total_cmp(&distance(other))
                });
                triangles.truncate(MOST_TRIANGLES);
                own = true;
            }
            // a scenery without ground: level with the top of the ballast
            (!triangles.is_empty())
                .then(|| Arc::new(MeshGround::new(&triangles, low, high, MeshGround::CELL)))
        });
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        vehicle.terrain = ground;
        vehicle.terrain_gathered = true;
        let sliding = &mut vehicle.state.sliding;
        sliding.gathered = sliding.total;
        sliding.cropped = false;
        sliding.own_ground = own;
    }

    /// Lets go of the ground a vehicle at rest doesn't need any more, but for that under it (`crop_off_track_terrain`).
    fn crop_ground(&mut self, id: VehicleId) {
        let Some(position) = self
            .fleet
            .vehicle(id)
            .map(|body| body.state.off_track.pose.position)
        else {
            return;
        };
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let Some(ground) = vehicle
            .terrain
            .as_ref()
            .filter(|_| !vehicle.state.sliding.cropped)
        else {
            return;
        };
        let reach = DVec2::splat(0.5 * vehicle.stock.definition.length() + 40.0);
        let middle = DVec2::new(position.x, position.z);
        vehicle.terrain = Some(Arc::new(ground.cropped(middle - reach, middle + reach)));
        vehicle.state.sliding.cropped = true;
        vehicle.state.sliding.own_ground = true;
    }

    /// A derailed vehicle leaves its track for the ground beside it (`begin_off_track`).
    pub(super) fn begin_off_track(&mut self, id: VehicleId, network: &Network, terrain: &dyn Terrain) {
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.sliding = Sliding::default();
        }
        // the ground as far as it may slide, and some
        self.gather_ground(id, terrain);
        let seed = self.seed as u32;
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let state = &body.state;
        let velocity = state.body.velocity;
        let start = Start {
            position: vehicle.state.frame.position,
            front: vehicle.state.frame.front,
            line: vehicle.track_front(velocity, network),
            speed: velocity,
            reason: state.derailment.cause,
            outward: match state.derailment.side {
                0 => vehicle.outward_side(state.derailment.acceleration, network),
                side => side,
            },
            acceleration: state.derailment.acceleration,
        };
        let shape = vehicle.sliding_shape(state);
        // each vehicle its own way of going off, from the seed of the run: the same seed, the same way
        let mut scatter = draw_scatter(seed_of(seed, vehicle.name.as_bytes()));
        if !vehicle.is_rail() {
            // the wheels of a road vehicle roll on the asphalt, there is nothing to dig into
            scatter.dig_in = -1.0;
        }
        let ground = vehicle.terrain.clone();
        let site = Site {
            terrain: ground.as_deref().map(|ground| ground as &dyn Ground),
            bed: vehicle.track_bed(velocity, network),
        };
        let from = self.fleet.with_turn(id, |turn| {
            offtrack::begin(turn, &start, &shape, &site, &scatter);
            turn.state().off_track.pose.position
        });
        if let (Some(vehicle), Some(from)) = (self.vehicle_mut(id), from) {
            vehicle.state.sliding.from = from;
        }
    }

    /// Moves a vehicle on the ground, by the distance its physics went and the time it took (`move_off_track`).
    pub(super) fn move_off_track(
        &mut self,
        id: VehicleId,
        distance: f64,
        time: f64,
        network: &mut Network,
        terrain: &dyn Terrain,
    ) {
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        vehicle.state.sliding.total += time;
        let sliding = &vehicle.state.sliding;
        // near the edge of the ground gathered, the ground further on; not more than once a second, whatever happens
        let look = distance != 0.0 && sliding.total - sliding.gathered >= 1.0;
        let near_edge = |ground: &MeshGround, at: DVec3| {
            let (low, high) = (ground.minimum(), ground.maximum());
            at.x - EDGE < low.x || at.x + EDGE > high.x || at.z - EDGE < low.y || at.z + EDGE > high.y
        };
        let edge = look
            && (vehicle.terrain.as_ref())
                .is_some_and(|ground| near_edge(ground, vehicle.state.frame.position));
        if edge || !vehicle.terrain_gathered {
            self.gather_ground(id, terrain);
        }
        let ends = self.end_forces(id);
        let Some(vehicle) = self.vehicle(id) else { return };
        let ground = vehicle.terrain.clone();
        let velocity = self
            .fleet
            .vehicle(id)
            .map_or(0.0, |body| body.state.body.velocity);
        let site = Site {
            terrain: ground.as_deref().map(|ground| ground as &dyn Ground),
            ..vehicle.site(velocity, network)
        };
        let moved = self.fleet.with_turn(id, |turn| {
            let reversals = turn.state().off_track.reversals;
            turn.state_mut().off_track.load_ends(&ends);
            offtrack::step(turn, time, distance, velocity, &site);
            let state = turn.state_mut();
            if state.off_track.reversals.wrapping_sub(reversals) % 2 != 0 {
                // the body turned about against the way it goes: it goes rear first, its speed the other way along it
                state.body.velocity = -state.body.velocity;
            }
            (
                state.body.velocity,
                state.off_track.pose.position,
                state.off_track.is_at_rest(),
            )
        });
        let Some((velocity, position, at_rest)) = moved else {
            return;
        };
        // the axles go along the track as far as the vehicle went along it, for the track nearest to it: the vehicles on it find
        // it there, and the events of the track are passed. From where it was the last time, so the moves out of the other bodies
        // between the frames go into the axles too
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let along = vehicle.track_front(velocity, network);
        let sliding = &mut vehicle.state.sliding;
        sliding.axles += (position - sliding.from).dot(along);
        sliding.from = position;
        if sliding.axles.abs() >= AXLES_STEP {
            let by = std::mem::take(&mut sliding.axles);
            let mut effects = std::mem::take(&mut self.report.effects);
            self.move_axles(id, by, network, &mut effects);
            self.report.effects = effects;
            // off the rails it runs on no way of a switch: those its axles went over are not watched for forked running
            if let Some(vehicle) = self.vehicle_mut(id) {
                vehicle.state.axles.iter_mut().for_each(|axle| {
                    axle.take_facing();
                });
            }
        }
        self.place_off_track(id);
        if at_rest {
            self.crop_ground(id);
        }
        self.pull_neighbours(id, time);
    }

    /// Stands the body where its motion on the ground has it (`place_off_track`).
    pub(super) fn place_off_track(&mut self, id: VehicleId) {
        let Some(pose) = self
            .fleet
            .vehicle(id)
            .map(|body| body.state.off_track.pose.clone())
        else {
            return;
        };
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        vehicle.state.before = vehicle.state.frame.position;
        vehicle.state.frame = Frame::on_ground(&pose);
        vehicle.state.on_ground = true;
    }

    /// The buffers and the couplings of the ends of a vehicle push and pull it, at an angle to it where the one coupled there is.
    fn end_forces(&self, id: VehicleId) -> ByEnd<EndForce> {
        let force = |end| {
            let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
            let neighbour = body.state.neighbours[end]?;
            let compression = compression_of(&body.state, end);
            if compression == 0.0 {
                return None;
            }
            let (other, other_body) = (
                self.vehicle(neighbour.vehicle)?,
                self.fleet.vehicle(neighbour.vehicle)?,
            );
            let meeting = meet(
                &vehicle.end_point(&body.state, end),
                &other.end_point(&other_body.state, neighbour.end),
            );
            Some(force_on(&meeting, compression))
        };
        ByEnd(End::BOTH.map(|end| force(end).unwrap_or_default()))
    }

    /// A vehicle on the ground pulls those coupled to it off the rails (`pull_neighbours`).
    fn pull_neighbours(&mut self, id: VehicleId, time: f64) {
        for end in End::BOTH {
            let pull = self.pull_at(id, end);
            let Some(vehicle) = self.vehicle_mut(id) else {
                return;
            };
            let climbed = &mut vehicle.state.sliding.pulled[end];
            let Some(pull) = pull else {
                climbed.reset();
                continue;
            };
            // the flange climbs the rail over the distance the wheels of the vehicle pulled run along it, whatever this one does
            if !climbed.update(pull.ratio >= CLIMBING_LIMIT, pull.speed * time, WINDOW) {
                continue;
            }
            climbed.reset();
            self.harm(
                pull.vehicle,
                VehicleCommand::PullOff {
                    side: pull.side,
                    acceleration: pull.acceleration,
                    why: "pulled by a vehicle off the track".to_owned(),
                },
            );
        }
    }

    /// How the vehicle coupled to an end of one on the ground is pulled across its rails. None: there is none, or it is off them
    /// already.
    fn pull_at(&self, id: VehicleId, end: End) -> Option<Pull> {
        let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
        if body.state.couplers[end].couplings.0 == 0 {
            return None;
        }
        let neighbour = body.state.neighbours[end]?;
        let (other, other_body) = (
            self.vehicle(neighbour.vehicle)?,
            self.fleet.vehicle(neighbour.vehicle)?,
        );
        let state = &other_body.state;
        if state.off_track.active || state.body.damage.has(Damage::DERAILED) {
            return None;
        }
        // the coupling pulls the end of the other vehicle towards the beam of this one, the buffers push it along the bisector of
        // the bend between them: at an angle to its axis, the part across it on its leading wheels
        let compression = compression_of(state, neighbour.end);
        let meeting = meet(
            &other.end_point(state, neighbour.end),
            &vehicle.end_point(&body.state, end),
        );
        let force = force_on(&meeting, compression).force;
        let axis = other.state.frame.level_front();
        let across = force.dot(left_of(axis));
        let angle = math::atan2(across.abs(), force.dot(axis).abs());
        let made = &other.stock.definition.fiz;
        let mass = state.body.mass.total - made.body.rotating_mass;
        Some(Pull {
            vehicle: neighbour.vehicle,
            ratio: pull_ratio(math::hypot(force.x, force.z), angle, mass, made.wheels.axles),
            speed: state.body.velocity.abs(),
            // the way the force across it goes: towards this one pulled, away from it pushed
            side: if across >= 0.0 { 1 } else { -1 },
            acceleration: if mass > 0.0 { across.abs() / mass } else { 0.0 },
        })
    }

    /// Tells the scenery of the vehicles which derailed since the last time (`report_derailments`).
    pub(super) fn report_derailments(&mut self, network: &Network) {
        for id in self.ids() {
            let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
                continue;
            };
            let derailed = body.state.body.damage.has(Damage::DERAILED);
            if derailed == vehicle.state.derailment.is_some() {
                continue;
            }
            let notice = derailed.then(|| new_derailment(vehicle, &body.state, network));
            if let Some(notice) = &notice {
                self.report.notices.push(Told::Derailed {
                    vehicle: id,
                    notice: notice.clone(),
                });
            }
            if let Some(vehicle) = self.vehicle_mut(id) {
                vehicle.state.derailment = notice;
            }
        }
    }
}

/// What pulls a vehicle off its rails.
struct Pull {
    vehicle: VehicleId,
    /// Y/Q of its leading wheel.
    ratio: f64,
    speed: f64,
    side: i32,
    acceleration: f64,
}

/// What derailed a vehicle, where, at the speed it had then (`new_derailment`).
fn new_derailment(vehicle: &WorldVehicle, state: &VehicleState, network: &Network) -> Notice {
    // damaged by something else, a command of the scenery say, it is Other
    let known = state.derailment.reason != Reason::None;
    let mut track = vehicle.axle().track();
    // off the rails where they are missing: a derailer closed is under the leading axle, and the one the vehicle is counted by may
    // not have got to it yet
    if state.derailment.reason == Reason::EndOfTrack
        && let Some(missing) = vehicle.track_without_rails(network)
    {
        track = Some(missing);
    }
    // run off the end of a track it is on the piece made past that end: the track it ran off
    if let Some(made) = track.filter(|track| network.track(*track).is_some_and(|track| track.made))
        && let Some((before, _)) = network.onward(made, 0, 0)
    {
        track = Some(before.track);
    }
    let name = track
        .and_then(|track| network.track(track))
        .and_then(|track| track.name.as_ref());
    Notice {
        vehicle: vehicle.name.clone(),
        reason: if known {
            state.derailment.reason
        } else {
            Reason::Other
        },
        track: name.map(ToString::to_string).unwrap_or_default(),
        velocity: if known {
            state.derailment.speed
        } else {
            state.body.velocity.abs() * 3.6
        },
    }
}
