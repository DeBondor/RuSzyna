// SPDX-License-Identifier: MPL-2.0
//! A train another machine moves, shown here on the same tracks.

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, Pose, TrackId, VehicleId, math};
use rsz_physics::offtrack::body::ON_ITS_SIDE;
use rsz_physics::types::BySide;
use rsz_physics::{VehicleCommand, VehicleDefinition, VehicleState};
use rsz_track::{Network, Run, Train};
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use super::heard::{DoorMoves, Heard};
use crate::animation::doors::openness;
use crate::num::keep;
use crate::steam;
use crate::world::frame::Frame;
use crate::world::vehicle::{DoorPlaces, WorldVehicle};
use crate::world::{Surroundings, VehicleWorld};

/// A train farther than this from where it should be isn't brought there by a nudge \[m\], and is put there anew ...
const ASTRAY: f64 = 3.0;
/// ... once it was so for this many frames on end: a switch thrown behind it may only make it look so.
const PATIENCE: u8 = 30;
/// Nearer than this \[m\] it is wrong by no more than what the line rounds, to whole millimetres and to others with each report: put
/// right at once it would tremble ...
const ROUNDED: f64 = 0.003;
/// ... so only this share of it is, in each frame.
const SOFTLY: f64 = 0.1;
/// It doesn't go farther than this in a frame \[m\]: it is put down there.
const JUMP: f64 = 500.0;
/// The farthest anything of a scenery is \[m\].
const FARTHEST: f64 = 1e7;
/// The fastest a train is shown to go \[m/s\].
pub(super) const FASTEST: f64 = 500.0;
/// How long the doors take to follow what is told of them \[s\]: about the time between two reports.
const DOOR_TIME: f64 = 0.15;
/// The fastest a vehicle beside its track is taken to go by the places told of it \[m/s\].
const FASTEST_WRECK: f64 = 60.0;
/// The least time between two of those places \[s\]: news may come in bunches.
const LEAST_BETWEEN: f64 = 0.02;
/// No news of such a vehicle for so long \[s\]: it stands.
const SILENCE: f64 = 0.5;
/// So long after a vehicle of this machine was in one of another machine the last time, it can hit it again \[s\].
const SAME_HIT: f64 = 1.5;

/// Where a train is and how it moves, by one of its vehicles, the reference one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainPlace {
    /// The track the middle of the reference vehicle is on.
    pub track: TrackId,
    /// How far from the start of that track \[m\].
    pub along: f64,
    /// The front of the reference vehicle looks to the start of the track.
    pub reversed: bool,
    /// Another number each time the train was put somewhere, and `travelled` began anew.
    pub run: u8,
    /// How far it has gone since \[m\], less when it went backwards.
    pub travelled: f64,
    /// The middle of the reference vehicle in the world \[m\].
    pub position: DVec3,
    /// Positive to the front of the reference vehicle \[m/s\].
    pub speed: f64,
    /// \[m/s2\]
    pub acceleration: f64,
}

/// Where a train is to be shown.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShownPlace {
    /// Where it was told to be. Its speed and its acceleration aren't used.
    pub anchor: TrainPlace,
    /// How far it has gone by now, as in [`TrainPlace::travelled`] \[m\].
    pub travelled: f64,
    /// How fast it is seen to go \[m/s\].
    pub speed: f64,
    /// \[m/s2\]
    pub acceleration: f64,
}

impl ShownPlace {
    /// Whether its numbers make sense, and its track is there.
    pub(super) fn is_sound(&self, network: &Network) -> bool {
        let anchor = &self.anchor;
        let numbers = [
            self.travelled,
            self.speed,
            self.acceleration,
            anchor.along,
            anchor.travelled,
        ];
        numbers
            .iter()
            .all(|value| value.is_finite() && value.abs() < FARTHEST)
            && network.track(anchor.track).is_some()
    }
}

/// What a vehicle moved by another machine goes by here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(in crate::world) struct Replica {
    /// The run and the distance it was last shown at, where it is the reference vehicle of its train.
    shown: Option<(u8, f64)>,
    /// How far it went since the last frame \[m\].
    moved: f64,
    /// How many frames on end it was somewhere else than told.
    astray: u8,
    /// Where its doors and their steps are on that machine.
    pub doors: BySide<DoorPlaces>,
    /// Somebody leads its train.
    pub driven: bool,
    /// Where it was told to be beside its track the last time, and when \[s\].
    #[serde(skip)]
    laid: Option<(f64, DVec3)>,
    /// When a vehicle of this machine was in it the last time \[s\].
    #[serde(skip)]
    touched: Option<f64>,
    /// What is heard of its devices on that machine.
    #[serde(skip)]
    pub heard: Heard,
    /// The counts of its sounds came once.
    #[serde(skip)]
    pub is_counted: bool,
}

impl DoorPlaces {
    /// Where the doors of a vehicle are.
    pub fn of(definition: &VehicleDefinition, state: &VehicleState) -> BySide<Self> {
        BySide(state.doors.sides.0.each_ref().map(|door| Self {
            door: openness(door.position, definition.fiz.doors.range, door.open) as f32,
            step: door.step_position,
        }))
    }
}

/// Moves a value to a target by a share of the way, and onto it at last.
fn follow(value: &mut f32, target: f32, share: f32) {
    let next = *value + (target - *value) * share;
    *value = if (next - target).abs() < 0.001 {
        target
    } else {
        next
    };
}

/// The doors go on to where they are on the other machine.
fn move_doors(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    targets: &BySide<DoorPlaces>,
    moves: &BySide<DoorMoves>,
    time: f64,
) {
    let share = (time / DOOR_TIME).min(1.0) as f32;
    let doors = &definition.fiz.doors;
    for (door, moves) in state.doors.sides.0.iter_mut().zip(&moves.0) {
        // not by where they are here: they are said to close while they still wait and warn
        (door.opening, door.closing) = (moves.opening, moves.closing);
        (door.step_unfolding, door.step_folding) = (moves.unfolding, moves.folding);
    }
    if doors.range == 0.0 {
        return;
    }
    for (door, target) in state.doors.sides.0.iter_mut().zip(&targets.0) {
        let place = target.door * doors.range;
        follow(&mut door.position, place, share);
        follow(&mut door.step_position, target.step, share);
        door.door_closed = door.position <= 0.0;
        door.closed = door.door_closed && door.step_position <= 0.0;
        door.open = door.position >= doors.range;
    }
}

impl WorldVehicle {
    /// Another machine moves it.
    pub fn is_replica(&self) -> bool {
        self.state.replica.is_some()
    }
}

impl VehicleWorld {
    /// Another machine moves a vehicle from now on, or this one does again. The whole train is to be told so.
    pub fn set_replica(&mut self, id: VehicleId, on: bool) {
        let body = self.fleet.vehicle(id);
        let doors = body
            .map(|body| DoorPlaces::of(body.definition(), &body.state))
            .unwrap_or_default();
        let heard = body.map(|body| Heard::of(&body.state)).unwrap_or_default();
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        if on == vehicle.is_replica() {
            return;
        }
        let driven = vehicle.state.is_driven();
        vehicle.state.replica = on.then(|| Replica {
            doors,
            driven,
            heard,
            ..Replica::default()
        });
        // what a derailed one slid over isn't known to the other machine
        vehicle.terrain_gathered = false;
    }

    /// Where a place on the axis of a vehicle is on the tracks, so far ahead of its front axle \[m\], and which way its front looks
    /// there.
    fn place_on_track(&self, id: VehicleId, ahead: f64, network: &Network) -> Option<(TrackId, f64, bool)> {
        let vehicle = self.vehicle(id)?;
        let mut axle = vehicle.axles()[0].clone();
        axle.track()?;
        let crew = vehicle.state.crew.as_ref();
        let mut wish = |_: &Network, crossing: TrackId| crew.and_then(|crew| crew.way_over(crossing));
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
        // what the probe adds is where it went along, but the axle itself stands there now
        let left = axle.probe(network, ahead, &mut run, &mut Vec::new());
        let track = axle.track()?;
        let beyond = if ahead < 0.0 { -left } else { left } * axle.direction();
        Some((track, axle.distance() + beyond, !axle.forwards()))
    }

    /// Where a train is, told by one of its vehicles: to be sent to the other machines. None for one which isn't on the tracks.
    pub fn train_place(&self, reference: VehicleId, network: &Network) -> Option<TrainPlace> {
        let (vehicle, body) = (self.vehicle(reference)?, self.fleet.vehicle(reference)?);
        let state = &vehicle.state;
        let (track, along, reversed) = self.place_on_track(reference, -0.5 * state.axle_distance, network)?;
        Some(TrainPlace {
            track,
            along,
            reversed,
            run: state.placed,
            travelled: state.travelled,
            position: state.frame.position,
            speed: body.state.body.velocity,
            acceleration: body.state.body.smooth_acceleration,
        })
    }

    /// Shows a train of another machine where it is by now, its vehicles one behind the other as they are coupled here. To be
    /// called before every frame. False: the reference vehicle isn't there or isn't a replica, or the place makes no sense.
    ///
    /// What the tracks do as the train goes over them, the switches it runs through and the events it sets off included, comes with
    /// the next report as ever: the machine which leads the scenery carries it out, the others leave it.
    pub fn show_train(&mut self, reference: VehicleId, shown: &ShownPlace, network: &mut Network) -> bool {
        if !shown.is_sound(network) {
            return false;
        }
        let anchor = &shown.anchor;
        let Some(replica) = self.vehicle(reference).and_then(|vehicle| vehicle.state.replica) else {
            return false;
        };
        let since = shown.travelled - anchor.travelled;
        let distance = replica
            .shown
            .filter(|(run, _)| *run == anchor.run)
            .map(|(_, before)| shown.travelled - before);
        let mut astray = replica.astray;
        let mut placed = false;
        match distance.filter(|distance| distance.abs() < JUMP && astray < PATIENCE) {
            Some(distance) => {
                self.move_shown_train(reference, distance, network);
                match self.stray(reference, anchor, since, network) {
                    Some(error) if error.abs() < ASTRAY => {
                        if error != 0.0 {
                            let share = if error.abs() < ROUNDED { SOFTLY } else { 1.0 };
                            self.move_shown_train(reference, -error * share, network);
                        }
                        astray = 0;
                    }
                    _ => astray += 1,
                }
            }
            None => {
                self.put_train(reference, anchor, since, network);
                (astray, placed) = (0, true);
            }
        }
        let speed = keep(shown.speed, -FASTEST, FASTEST);
        self.fleet
            .set_consist_motion(reference, speed, shown.acceleration);
        if let Some(replica) = self
            .vehicle_mut(reference)
            .and_then(|vehicle| vehicle.state.replica.as_mut())
        {
            replica.shown = Some((anchor.run, shown.travelled));
            replica.astray = astray;
            if placed {
                replica.moved = 0.0;
            }
        }
        true
    }

    /// The vehicles of a train another machine moves, from a vehicle on: that one, those ahead of it and those behind it, each
    /// with whether it is turned as it is.
    fn shown_train(&self, reference: VehicleId) -> Vec<(VehicleId, bool)> {
        let train = self.train(reference, End::Front, Couplings::COUPLER);
        let shown = |(id, _): &(VehicleId, bool)| self.vehicle(*id).is_some_and(WorldVehicle::is_replica);
        train.into_iter().filter(shown).collect()
    }

    /// Moves a train of another machine by a distance along the reference vehicle \[m\].
    fn move_shown_train(&mut self, reference: VehicleId, distance: f64, network: &mut Network) {
        if distance == 0.0 {
            return;
        }
        for (id, same_way) in self.shown_train(reference) {
            // one beside the track has its place told by itself
            if self
                .fleet
                .vehicle(id)
                .is_none_or(|body| body.state.off_track.active)
            {
                continue;
            }
            let own = if same_way { distance } else { -distance };
            self.move_vehicle(id, own, network);
            self.locate(id);
            if let Some(replica) = self
                .vehicle_mut(id)
                .and_then(|vehicle| vehicle.state.replica.as_mut())
            {
                replica.moved += own;
            }
            self.fleet
                .with_turn(id, |turn| turn.state_mut().body.distance += own.abs() / 1000.0);
        }
    }

    /// How far a train is ahead of where it should be \[m\]: from the place it was told at it has gone `since`. None: it is
    /// somewhere else altogether.
    fn stray(&self, reference: VehicleId, anchor: &TrainPlace, since: f64, network: &Network) -> Option<f64> {
        let half = 0.5 * self.vehicle(reference)?.state.axle_distance;
        let (track, along, reversed) = self.place_on_track(reference, -half - since, network)?;
        let error = along - anchor.along;
        (track == anchor.track && reversed == anchor.reversed).then_some(if reversed {
            -error
        } else {
            error
        })
    }

    /// Puts a whole train down where another machine has it.
    fn put_train(&mut self, reference: VehicleId, anchor: &TrainPlace, since: f64, network: &mut Network) {
        // to the end of the track
        let forwards = if anchor.reversed { -1.0 } else { 1.0 };
        let train = self.shown_train(reference);
        let Some(at) = train.iter().position(|(id, _)| *id == reference) else {
            return;
        };
        let length = |world: &Self, id: VehicleId| {
            world
                .vehicle(id)
                .map_or(0.0, |vehicle| vehicle.stock.definition.length())
        };
        let middle = anchor.along + forwards * since;
        // the middles of the others, one after another from the reference vehicle on, and the gaps left out: they are straightened
        // by nobody, but a coupled pair is within centimetres
        let mut places = vec![(reference, true, middle)];
        for (step, row) in [
            (1.0, train[..at].iter().rev().collect::<Vec<_>>()),
            (-1.0, train[at + 1..].iter().collect()),
        ] {
            let mut last = (reference, middle);
            for (id, same_way) in row {
                let apart = 0.5 * (length(self, last.0) + length(self, *id));
                let place = last.1 + step * forwards * apart;
                places.push((*id, *same_way, place));
                last = (*id, place);
            }
        }
        for (id, same_way, place) in places {
            // one beside the track stays there till it is told to stand on its axles
            if self
                .fleet
                .vehicle(id)
                .is_some_and(|body| body.state.off_track.active)
            {
                continue;
            }
            let end = place + 0.5 * length(self, id);
            self.stand_on_track(id, network, anchor.track, end, same_way != anchor.reversed);
            if let Some(replica) = self
                .vehicle_mut(id)
                .and_then(|vehicle| vehicle.state.replica.as_mut())
            {
                replica.moved = 0.0;
            }
        }
    }

    /// Shows a derailed vehicle of another machine where it lies, and whether it rests there, or, with None, lets it stand on its
    /// axles again. False: there is none such, or the place makes no sense.
    pub fn show_off_track(&mut self, id: VehicleId, laid: Option<(&Pose, bool)>, network: &Network) -> bool {
        let now = self.time;
        let shape = self
            .vehicle(id)
            .zip(self.fleet.vehicle(id))
            .map(|(vehicle, body)| vehicle.sliding_shape(&body.state));
        let Some(vehicle) = self.vehicle_mut(id).filter(|vehicle| vehicle.is_replica()) else {
            return false;
        };
        let Some((pose, rests)) = laid else {
            if let Some(replica) = &mut vehicle.state.replica {
                replica.laid = None;
            }
            self.order(id, VehicleCommand::Rerail);
            self.place_by_axles(id, network);
            self.locate(id);
            return true;
        };
        let turn = pose.rotation;
        if !pose.position.is_finite()
            || pose.position.length() > FARTHEST
            || !turn.is_finite()
            || turn.length() < 0.5
        {
            return false;
        }
        let frame = Frame::of_pose(&Pose {
            position: pose.position,
            rotation: turn.normalize(),
        });
        let state = &mut vehicle.state;
        state.before = state.frame.position;
        state.frame = frame;
        state.on_ground = true;
        // how fast it goes isn't told, but where it was before is
        let before = (state.replica.as_mut()).and_then(|replica| replica.laid.replace((now, frame.position)));
        let velocity = match before {
            _ if rests => Some(DVec3::ZERO),
            Some((then, place)) if now > then => {
                let gone = (frame.position - place) / (now - then).max(LEAST_BETWEEN);
                Some(DVec3::new(gone.x, 0.0, gone.z).clamp_length_max(FASTEST_WRECK))
            }
            // two at once
            Some(_) => None,
            None => Some(DVec3::ZERO),
        };
        let over = math::atan2(-frame.left.y, frame.up.y);
        self.fleet.with_turn(id, |turn| {
            let state = turn.state_mut();
            let crushed = [
                state.off_track.pose.crushed_front,
                state.off_track.pose.crushed_rear,
            ];
            let motion = &mut state.off_track;
            if let Some(shape) = shape.filter(|_| !motion.active) {
                motion.shape = shape;
            }
            motion.active = true;
            motion.position = frame.position;
            motion.axis = frame.level_front();
            motion.side = if over < 0.0 { -1 } else { 1 };
            motion.tipping = over.abs().min(ON_ITS_SIDE);
            // a replica has no motion of its own, so this only says whether it still slides
            motion.grounded = rests;
            if let Some(velocity) = velocity {
                motion.speed = velocity.length();
                motion.heading = motion.axis;
                if motion.speed > 0.0 {
                    // along the front of the body, or against it with a speed under 0
                    motion.heading = velocity / motion.speed;
                    if motion.heading.dot(motion.axis) < 0.0 {
                        (motion.heading, motion.speed) = (-motion.heading, -motion.speed);
                    }
                }
            }
            motion.pose = frame.body(ByEnd(crushed));
            state.body.location = frame.position;
        });
        true
    }

    /// A vehicle of this machine is in one of another machine, which can't give way before that machine hears of it: whether it is a
    /// hit of its own. The frames after it belong to the same one, or a train would be braked anew in each of them.
    pub(in crate::world) fn is_hit_anew(&mut self, replica: VehicleId) -> bool {
        let now = self.time;
        let state = self
            .vehicle_mut(replica)
            .and_then(|vehicle| vehicle.state.replica.as_mut());
        let before = state.and_then(|replica| replica.touched.replace(now));
        before.is_none_or(|before| now - before > SAME_HIT)
    }

    /// One nobody tells of any more stands still.
    fn stop_shown(&mut self, id: VehicleId) {
        let now = self.time;
        let is_old = |vehicle: &WorldVehicle| {
            let laid = vehicle.state.replica.as_ref().and_then(|replica| replica.laid);
            laid.is_some_and(|(then, _)| now - then > SILENCE)
        };
        if self.vehicle(id).is_some_and(is_old) {
            self.fleet
                .with_turn(id, |turn| turn.state_mut().off_track.speed = 0.0);
        }
    }

    /// What moves on a vehicle of another machine in a frame.
    pub(in crate::world) fn follow_shown(
        &mut self,
        id: VehicleId,
        total: f64,
        around: &mut Surroundings<'_>,
    ) {
        let Some(replica) = self
            .vehicle_mut(id)
            .and_then(|vehicle| vehicle.state.replica.as_mut())
        else {
            return;
        };
        let (moved, doors) = (std::mem::take(&mut replica.moved), replica.doors);
        let moves = replica.heard.doors;
        self.stop_shown(id);
        let shape = self
            .vehicle(id)
            .map(|vehicle| vehicle.track_shape(around.network));
        self.fleet.with_own_turn(id, |turn| {
            let gauge = turn.definition().gauge();
            let has_cylinders = turn.definition().steam.is_some();
            let state = turn.state_mut();
            let velocity = state.body.velocity;
            if let Some(shape) = shape {
                // the squeal of a curve goes by its radius
                state.body.shape = shape;
                let tilt = rsz_core::GRAVITY * shape.superelevation / gauge;
                state.body.lateral = if shape.radius.abs() > 0.01 {
                    velocity * velocity / shape.radius + tilt
                } else {
                    tilt
                };
            }
            // match the physics decay of vertical joint jolts before the joints of this frame add theirs
            for _ in 0..2 {
                state.body.vertical = if state.body.vertical.abs() < 0.01 {
                    0.0
                } else {
                    state.body.vertical * 0.5
                };
            }
            let revolutions = state.traction.revolutions;
            if has_cylinders {
                steam::turn_cranks(state, total);
            } else if revolutions != 0.0 {
                state.traction.crank_angle =
                    (state.traction.crank_angle + revolutions * total).rem_euclid(std::f64::consts::TAU);
            }
        });
        self.read_points(id, around);
        self.clatter(id, moved, around.network);
        self.turn_wheels(id, total);
        self.run_collectors(id, around, total);
        self.fleet.with_turn(id, |turn| {
            let own = turn.own();
            move_doors(own.definition, own.state, &doors, &moves, total);
        });
        self.move_wipers(id, total);
        self.fold_mirrors(id, total);
        self.follow_compartments(id);
    }
}
