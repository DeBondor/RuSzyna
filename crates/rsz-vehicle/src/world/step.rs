// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (vehicle_table::update, update_staged), vehicle/dynamic/update.cpp (UpdateBeforeMovement, finishUpdate, moveByPhysics, UpdateKinematic, PlaceKinematic, updateAxleClatter, updateWheelAngles, updateMirrors, pants_up, roadSimpleEligible), vehicle/dynamic/neighbours.cpp (ABuBogies)
//! A frame of all the vehicles, in the order of the original with its update in stages: what comes before the movement for every
//! vehicle, then the movement of all of them, then what follows it for every vehicle, each time by their ids.

use rsz_core::glam::DVec3;
use rsz_core::{End, VehicleId};
use rsz_physics::body::sleep;
use rsz_physics::cab::mirrors_fold;
use rsz_physics::collisions::derail::{is_road_wreck, leaves_track};
use rsz_physics::types::{Damage, Operation, Scope, Side, WakeCause};
use rsz_physics::{Detail, Event, FrameTime, VehicleCommand, VehicleState};
use rsz_scenery::TrackKind;
use rsz_track::Network;
use rsz_vehicle_def::fiz::Couplings;

use super::kinematic::Pace;
use super::report::Sign;
use super::sweeping::sweep;
use super::trains::beyond;
use super::{Report, Surroundings, VehicleWorld, WorldVehicle};
use crate::joints::{self, Phase, Rails, Seen};
use crate::shake::{Ride, Strength};

/// Road vehicles nearer than this to somebody who watches always go by all the steps \[m\] (`VEHICLE_NEAR`).
const NEAR: f64 = 1000.0;
/// The bit of road vehicles in the categories of the original.
const ROAD: i32 = 2;
/// The light model of a road vehicle hands it back to the forces with so much room to the next one: this much \[m\], and what the
/// two may close in this time \[s\]. It takes it again with this many times more.
const NEAR_GAP: f64 = 1.0;
const NEAR_TIME: f64 = 0.5;
const TAKE_BACK: f64 = 2.0;
/// The rails are as warm as this until the weather is told \[°C\].
const USUAL_TEMPERATURE: f64 = 20.0;

/// Whether anything goes on in a frame.
fn runs(frame: FrameTime) -> bool {
    let total = frame.total();
    total > 0.0 && total.is_finite()
}

/// Whether a vehicle is stepped: awake, or with somebody in it.
fn is_stepped(state: &VehicleState) -> bool {
    state.body.awake || state.attended
}

/// An angle between two headings \[deg\], from -180 to 180.
fn turned(heading: f64, from: f64) -> f32 {
    let degrees = (heading - from).to_degrees();
    (degrees - 360.0 * (degrees / 360.0).round()) as f32
}

impl WorldVehicle {
    /// The joints by the wheels at a place along it, by the follower of their side of the vehicle (`axle_passed_joint`,
    /// `axle_passed_switch_end`).
    fn joints_at(&self, place: f64, network: &Network) -> Seen {
        let follower = &self.axles()[usize::from(place < 0.0)];
        let ahead = place - f64::copysign(0.5 * self.state.axle_distance, place);
        let phase = || {
            let track = follower.track()?;
            let rails = network.track(track)?;
            Some(Phase {
                distance: follower.joint_phase(network, ahead)?,
                rail: f64::from(rails.joint_distance),
                track,
                in_switch: rails.kind == TrackKind::Switch,
            })
        };
        Seen {
            phase: phase(),
            switch: follower.joint_of_switch(network, ahead),
        }
    }

    /// How loud the gap between the rails makes the wheels at a place along it.
    fn gap_volume(&self, place: f64, network: &Network) -> f64 {
        let follower = &self.axles()[usize::from(place < 0.0)];
        let warm = network.rail_temperature().unwrap_or(USUAL_TEMPERATURE);
        follower
            .track()
            .map_or(1.0, |track| network.joint_clatter(track, warm))
    }

    /// The bogies stay on the track as the body turns over them; off it they stay straight under it (`ABuBogies`).
    fn turn_bogies(&mut self) {
        let heading = self.state.frame.heading();
        for end in End::BOTH {
            self.state.moves.bogies[end] = if self.state.on_ground {
                0.0
            } else {
                turned(
                    heading,
                    f64::from(self.state.axles[end.index()].placement().heading),
                )
            };
        }
    }
}

impl VehicleWorld {
    /// The first part of a frame: who is next to whom, the wires over the pantographs, all steps of the forces, the vehicles which
    /// touch from the side, and the track and the weather for the movement. Nothing happens in a frame of no length.
    ///
    /// [`rsz_track::Wires::update`] is to be called before it.
    pub fn begin(&mut self, around: &mut Surroundings<'_>, frame: FrameTime) {
        if !runs(frame) {
            return;
        }
        let total = frame.total();
        self.ticks += 1;
        self.time += total;
        self.update_kinematic_trains(total, around.observers, around.network);
        self.choose_details(frame, around.observers);
        let going: Vec<(VehicleId, Pace)> = self
            .vehicles()
            .filter(|vehicle| vehicle.state.enabled)
            .map(|vehicle| (vehicle.id, self.pace(vehicle)))
            .filter(|(_, pace)| *pace != Pace::Idle)
            .collect();
        let ids: Vec<VehicleId> = going.iter().map(|(id, _)| *id).collect();
        let by_forces: Vec<VehicleId> = going
            .iter()
            .filter(|(_, pace)| *pace == Pace::Forces)
            .map(|(id, _)| *id)
            .collect();
        for (id, _) in going.iter().filter(|(_, pace)| *pace != Pace::Tick) {
            self.touch_wires(*id, around.wires, around.sway);
        }
        for (id, _) in going.iter().filter(|(_, pace)| *pace == Pace::Tick) {
            self.watch_supply(*id, around);
        }
        let stops = self.update_all_neighbours(&ids, around.network);
        self.meet_replicas(&ids, total);
        self.wake_neighbours(&ids);
        for (id, stops) in ids.iter().zip(&stops) {
            self.update_track_ends(*id, stops);
        }
        self.update_coupler_physics();
        for id in &by_forces {
            if let Some(vehicle) = self.vehicle_mut(*id) {
                vehicle.state.input.position = vehicle.state.frame.position;
                vehicle.state.input.air_pressure = around.weather.air_pressure;
                let input = vehicle.state.input;
                self.fleet.set_input(*id, input);
            }
        }
        self.keep_exchanging(&by_forces);
        self.fleet.begin_frame();
        let threads = self.threads.clone();
        threads.share(|| self.fleet.run_steps(frame));

        self.update_off_track_contacts(around.network, around.terrain, total);
        self.update_flank_contacts(around.network, total);
        self.update_road_contacts(around.network, around.terrain);

        for (id, _) in going.iter().filter(|(_, pace)| *pace == Pace::Shown) {
            self.take_track(*id, around);
        }
        for id in by_forces {
            // one which sleeps may be woken by a driver before its turn: it has the track from when it went to sleep then
            let fresh = |vehicle: &WorldVehicle| vehicle.state.input.track.id != vehicle.track();
            let stepped = self.fleet.vehicle(id).is_some_and(|body| is_stepped(&body.state));
            if stepped || self.vehicle(id).is_some_and(fresh) {
                self.take_track(id, around);
            }
        }
    }

    /// A vehicle which has passengers to let out or in at a stop stays awake until it is done. In the original one which sleeps
    /// held by its brakes stops halfway; only the commands of the load keep it awake there (`exchanging_load_by_command`).
    fn keep_exchanging(&mut self, ids: &[VehicleId]) {
        for id in ids {
            let exchanges = |vehicle: &WorldVehicle| !vehicle.state.exchange.is_over();
            if self.vehicle(*id).is_some_and(exchanges) {
                self.fleet
                    .with_turn(*id, |turn| sleep::switch_physics(turn, true, WakeCause::Other));
            }
        }
    }

    /// How finely each vehicle is stepped: road vehicles far from everybody take the frame in one step.
    fn choose_details(&mut self, frame: FrameTime, observers: &[DVec3]) {
        let coarse = self.settings.coarse_roads && !self.settings.networked && frame.steps > 1;
        let distant = |place: DVec3| {
            observers
                .iter()
                .all(|observer| place.distance_squared(*observer) > NEAR * NEAR)
        };
        let details: Vec<(VehicleId, Detail)> = self
            .vehicles()
            .map(|vehicle| {
                let road = vehicle.stock.definition.category_flag() & ROAD != 0;
                let detail = if self.pace(vehicle) != Pace::Forces {
                    Detail::Kinematic
                } else if coarse && road && vehicle.state.riders == 0 && distant(vehicle.state.frame.position)
                {
                    Detail::Coarse
                } else {
                    Detail::Full
                };
                (vehicle.id, detail)
            })
            .collect();
        for (id, detail) in details {
            self.fleet.set_detail(id, detail);
        }
    }

    /// What a vehicle gets before its movement, for each in the order of [`VehicleWorld::ids`]. With a time \[s\] its driver has his
    /// turn right after it, and gives his commands for so long. None: the vehicle rests, or its train is taken on in another step.
    pub fn prepare(&mut self, id: VehicleId, network: &Network, frame: FrameTime) -> Option<f64> {
        if !runs(frame) {
            return None;
        }
        let vehicle = self.vehicle(id)?;
        let track = vehicle.track().filter(|_| vehicle.state.enabled)?;
        match self.pace(vehicle) {
            Pace::Idle | Pace::Shown => None,
            Pace::Tick => {
                let time = vehicle.state.kinematics.time;
                let vehicle = self.vehicle_mut(id)?;
                vehicle.state.input.track.max_speed = network.velocity(track);
                let input = vehicle.state.input;
                self.fleet.set_input(id, input);
                (time > 0.0).then_some(time)
            }
            Pace::Forces => self.fleet.prepare_movement(id, frame).then(|| frame.total()),
        }
    }

    /// The last part of a frame: the movement of the vehicles by their physics and along the tracks, and all that follows it.
    /// Returns all that happened since the last time, that which commands and placings did in between included. The caller carries
    /// the effects of the tracks out in their order.
    pub fn finish(&mut self, around: &mut Surroundings<'_>, frame: FrameTime) -> Report {
        if runs(frame) {
            let total = frame.total();
            self.choose_road_model();
            let threads = self.threads.clone();
            let moves = threads.share(|| self.fleet.finish_frame(frame));
            let mut moves = moves.into_iter().peekable();
            let mut to_place = Vec::new();
            for id in self.ids() {
                let distance = moves
                    .next_if(|movement| movement.vehicle == id)
                    .map(|movement| movement.distance);
                let Some(vehicle) = self.vehicle(id) else { continue };
                match (self.pace(vehicle), distance) {
                    (Pace::Idle, _) => {}
                    (Pace::Shown, _) => self.follow_shown(id, total, around),
                    (Pace::Tick, _) => {
                        if self.go_without_forces(id, around) {
                            to_place.push(id);
                        }
                    }
                    (Pace::Forces, Some(distance)) => self.follow_movement(id, distance, total, around),
                    (Pace::Forces, None) => self.settle(id, total, around),
                }
            }
            for id in to_place {
                self.place_by_axles(id, around.network);
                self.locate(id);
                self.update_forks(id, around.network);
                if let Some(vehicle) = self.vehicle_mut(id) {
                    vehicle.turn_bogies();
                }
            }
            self.report_derailments(around.network);
            self.erase_disabled(around.network);
        }
        let events = self.fleet.take_events();
        let parted =
            |event: &Event| matches!(event, Event::ConsistChanged { .. } | Event::CouplerBroke { .. });
        self.count_sounds(&events);
        self.report.trains_changed |= events.iter().any(|event| parted(&event.event));
        self.report.events.extend(events);
        std::mem::take(&mut self.report)
    }

    /// A whole frame, with nothing to do for a driver in it.
    pub fn step(&mut self, around: &mut Surroundings<'_>, frame: FrameTime) -> Report {
        self.begin(around, frame);
        for id in self.ids() {
            self.prepare(id, around.network, frame);
        }
        self.finish(around, frame)
    }

    /// Which road vehicles go by the light model of their motion, once their drivers have acted (`roadSimpleEligible`).
    fn choose_road_model(&mut self) {
        let on_road = |vehicle: &&WorldVehicle| vehicle.stock.definition.category_flag() & ROAD != 0;
        let ids: Vec<VehicleId> = self.vehicles().filter(on_road).map(WorldVehicle::id).collect();
        for id in ids {
            let Some(state) = self.fleet.vehicle(id).map(|body| &body.state) else {
                continue;
            };
            let on = self.goes_simply(id);
            if is_stepped(state) && state.road.simple != on {
                self.order(id, VehicleCommand::SetRoadSimple { on });
            }
        }
    }

    fn goes_simply(&self, id: VehicleId) -> bool {
        let allowed = self.fleet.settings().simple_road_vehicles && !self.settings.networked;
        let (Some(vehicle), Some(body), true) = (self.vehicle(id), self.fleet.vehicle(id), allowed) else {
            return false;
        };
        let state = &body.state;
        let driven = vehicle
            .state
            .crew
            .as_ref()
            .is_some_and(|crew| crew.on_road && !crew.person);
        let category = i32::from(state.body.track.category);
        let fit = vehicle.state.riders == 0
            && driven
            && vehicle.state.enabled
            && state.body.awake
            && !is_road_wreck(state)
            && !state.body.damage.has(Damage::DERAILED)
            && !state.off_track.active
            && category & vehicle.stock.definition.category_flag() != 0;
        // going back against the way its driver goes: the light model goes along it only
        if !fit || state.body.velocity * f64::from(state.road.way) < -0.01 {
            return false;
        }
        let margin = if state.road.simple { 1.0 } else { TAKE_BACK };
        End::BOTH.into_iter().all(|end| {
            let clear = |neighbour: rsz_physics::Neighbour| {
                let other = self
                    .fleet
                    .vehicle(neighbour.vehicle)
                    .map_or(0.0, |other| other.state.body.velocity);
                let closing = state.body.velocity.abs() + other.abs();
                f64::from(neighbour.distance) >= margin * (NEAR_GAP + closing * NEAR_TIME)
            };
            state.couplers[end].coupled.is_none() && state.neighbours[end].is_none_or(clear)
        })
    }

    /// The turn of a vehicle whose train is taken on without its forces (`UpdateKinematic`). True: it is to be placed by its axles
    /// once all of them moved.
    fn go_without_forces(&mut self, id: VehicleId, around: &mut Surroundings<'_>) -> bool {
        let Some(vehicle) = self.vehicle(id) else {
            return false;
        };
        let time = vehicle.state.kinematics.time;
        if time <= 0.0 || vehicle.track().is_none() || !vehicle.state.enabled {
            return false;
        }
        let Some(distance) = self.fleet.move_kinematically(id, time) else {
            return false;
        };
        let off_track = self
            .fleet
            .vehicle(id)
            .is_some_and(|body| body.state.off_track.active);
        let mut place = false;
        if off_track {
            // not to go so off the track, but should it: on the ground
            self.move_off_track(id, distance, time, around.network, around.terrain);
        } else {
            let snow = around.weather.snowfall;
            if distance != 0.0 && self.settings.clears(&snow) {
                let ways = self.ways_of_axles(id, distance, around.network);
                sweep(around.network, &ways, &snow);
            }
            let mut effects = std::mem::take(&mut self.report.effects);
            self.move_axles(id, distance, around.network, &mut effects);
            self.watch_fork_entries(id, distance, around.network, &mut effects);
            self.report.effects = effects;
            place = distance != 0.0 || self.vehicle(id).is_some_and(|vehicle| vehicle.state.on_ground);
        }
        self.read_points(id, around);
        if self.vehicle(id).is_none_or(|vehicle| !vehicle.state.enabled) {
            return false;
        }
        self.follow_load(id, time);
        place
    }

    /// A vehicle beside its track, stopped along its axis, still slides down a slope, falls over, or comes to rest.
    fn settle(&mut self, id: VehicleId, total: f64, around: &mut Surroundings<'_>) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let state = &body.state;
        let settling = state.off_track.active && !state.off_track.is_at_rest() && !is_stepped(state);
        if settling && vehicle.state.enabled {
            self.move_off_track(id, 0.0, total, around.network, around.terrain);
        }
    }

    /// What follows the movement of a vehicle by its physics (`finishUpdate`).
    fn follow_movement(&mut self, id: VehicleId, distance: f64, total: f64, around: &mut Surroundings<'_>) {
        // derailed, it leaves the track and goes on the ground
        if self
            .fleet
            .with_own_turn(id, |turn| leaves_track(turn))
            .unwrap_or(false)
        {
            self.begin_off_track(id, around.network, around.terrain);
        }
        let off_track = self
            .fleet
            .vehicle(id)
            .is_some_and(|body| body.state.off_track.active);
        if off_track {
            self.move_off_track(id, distance, total, around.network, around.terrain);
        } else {
            self.let_ground_go(id);
            self.move_vehicle(id, distance, around.network);
        }
        self.read_points(id, around);
        if self.vehicle(id).is_none_or(|vehicle| !vehicle.state.enabled) {
            // it left the tracks, and is taken away at the end
            return;
        }
        self.clatter(id, distance, around.network);
        self.turn_wheels(id, total);
        let resumed = |vehicle: &mut WorldVehicle| std::mem::take(&mut vehicle.state.kinematics.resumed);
        if self.vehicle_mut(id).is_some_and(resumed) {
            self.resume_pantographs(id);
        }
        self.run_collectors(id, around, total);
        self.move_wipers(id, total);
        self.fold_mirrors(id, total);
        self.follow_compartments(id);
        self.raise_pantographs_again(id);
        self.follow_load(id, total);
    }

    /// Lets go of the ground a vehicle slid over, once it is back on the rails.
    fn let_ground_go(&mut self, id: VehicleId) {
        if let Some(vehicle) = self.vehicle_mut(id)
            && vehicle.terrain_gathered
        {
            vehicle.terrain = None;
            vehicle.terrain_gathered = false;
        }
    }

    /// The wheels over the joints of the rails, and the jolts of those on a damaged track (`updateAxleClatter`).
    pub(super) fn clatter(&mut self, id: VehicleId, distance: f64, network: &Network) {
        let same_way = self.follows_driver(id);
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return;
        };
        let Some(track) = vehicle.track() else { return };
        let (Some(source), Some(body)) = (network.track(track), self.fleet.vehicle(id)) else {
            return;
        };
        let rails = Rails {
            joint_distance: f64::from(source.joint_distance),
            quality: source.quality,
            damage: network.state(track).damage,
            kind: source.kind,
            surroundings: source.surroundings,
        };
        let (speed, max_speed) = (body.state.body.speed, body.definition().fiz.body.max_speed);
        let moved = if same_way { distance } else { -distance };
        let mut joints = std::mem::take(&mut vehicle.state.joints);
        let clatters = joints.step(
            &rails,
            moved,
            speed,
            |place| vehicle.joints_at(place, network),
            |place| vehicle.gap_volume(place, network),
        );
        vehicle.state.joints = joints;
        for clatter in clatters {
            let jolt = joints::jolt(&rails, clatter.axle, max_speed, speed);
            if rails.damage != 0 {
                self.fleet.with_own_turn(id, |turn| {
                    let body = &mut turn.state_mut().body;
                    body.vertical += jolt.vertical;
                    body.acceleration += jolt.horizontal;
                    body.lateral += jolt.horizontal;
                });
            }
            self.report.signs.push((id, Sign::Clatter(clatter)));
        }
    }

    pub(super) fn turn_wheels(&mut self, id: VehicleId, total: f64) {
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return;
        };
        let Some(state) = self.fleet.vehicle(id).map(|body| &body.state) else {
            return;
        };
        let body = &state.body;
        vehicle.turn_bogies();
        if body.speed != 0.0 {
            let wheels = &vehicle.stock.definition.fiz.wheels;
            vehicle
                .state
                .moves
                .wheels
                .turn(wheels, body.velocity, body.wheels.revolutions, total);
        }
        if vehicle.stock.definition.steam.is_some() {
            // its rods have to meet the pins of its wheels
            vehicle.state.moves.wheels.driving = state.traction.crank_angle.to_degrees();
        }
    }

    pub(super) fn fold_mirrors(&mut self, id: VehicleId, total: f64) {
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return;
        };
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let folds = mirrors_fold(body.definition(), &body.state);
        for side in [Side::Left, Side::Right] {
            let permitted = body.state.doors.sides[side].open_permit;
            if let Some(set_off) = vehicle.state.moves.mirrors[side].step(folds, permitted, total) {
                self.report.signs.push((id, Sign::Mirror(side, set_off)));
            }
        }
    }

    /// The lamps of the compartments follow their switch; without anybody to drive the train they go off.
    pub(super) fn follow_compartments(&mut self, id: VehicleId) {
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return;
        };
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let stock = &vehicle.stock;
        let state = &mut vehicle.state;
        let driven = state.is_driven();
        let before = state.section_lights.on;
        state
            .section_lights
            .follow(&stock.interior, &body.state, driven, &mut state.dice);
        let on = state.section_lights.on;
        if on != before {
            self.report.signs.push((id, Sign::CompartmentLights(on)));
        }
    }

    /// The pantographs which were up before the driver changed the cab go up again, in all the vehicles he controls (`pants_up`).
    fn raise_pantographs_again(&mut self, id: VehicleId) {
        if self
            .fleet
            .vehicle(id)
            .is_none_or(|body| !body.state.cab.inactive_pantographs_check)
        {
            return;
        }
        let mut controlled = vec![id];
        for end in End::BOTH {
            controlled.extend(beyond(&self.fleet, id, end, Couplings::CONTROL).map(|joint| joint.vehicle));
        }
        let is_up = |id: &VehicleId| {
            self.fleet.vehicle(*id).is_some_and(|body| {
                let pantographs = &body.state.electrics.pantographs;
                End::BOTH.into_iter().any(|end| pantographs[end].active)
            })
        };
        if controlled.iter().any(is_up) {
            for other in controlled {
                for end in End::BOTH {
                    let (operation, scope) = (Operation::Enable, Scope::Local);
                    self.order(
                        other,
                        VehicleCommand::OperatePantographValve {
                            end,
                            operation,
                            scope,
                        },
                    );
                }
            }
        }
        self.fleet
            .with_turn(id, |turn| turn.state_mut().cab.inactive_pantographs_check = false);
    }

    /// The exchange of the load at a stop goes on for so long \[s\] (`LoadUpdate`, `update_exchange`).
    ///
    /// The original counts one step of a frame here, whatever their number, so its people hurry less the fewer pictures there are;
    /// here a second is a second.
    fn follow_load(&mut self, id: VehicleId, time: f64) {
        if self
            .fleet
            .vehicle(id)
            .is_some_and(|body| !body.state.load.exchange.is_none())
        {
            self.order(id, VehicleCommand::AcknowledgeLoadExchange);
        }
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return;
        };
        vehicle
            .state
            .exchange
            .step(&mut self.fleet, id, vehicle.state.along, time);
    }

    /// Shakes the head of whoever looks from a vehicle, for a time \[s\] (`update_shake`): to be called for the vehicle a view is
    /// attached to, `inside` for one in it. It is in [`super::WorldState::shake`].
    ///
    /// Random jolts are drawn from the world seed, the vehicle id and `frame`, the number of the frame all machines of a session
    /// count alike, so they never disturb other vehicle state and everybody feels the same in the same frame, whenever they joined.
    pub fn shake(
        &mut self,
        id: VehicleId,
        strength: Strength,
        inside: bool,
        network: &Network,
        frame: u64,
        time: f64,
    ) {
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return;
        };
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let [front, rear] = vehicle.axles();
        let ride = Ride {
            bend: 0.5 * (front.uneven_bend(network) + rear.uneven_bend(network)),
            left: vehicle.state.frame.left,
            replaced: vehicle.uneven_underway(network).replaced_shakes(),
            inside,
            strength,
        };
        let stock = &vehicle.stock;
        let state = &mut vehicle.state;
        let engine = stock.definition.engine();
        let mut dice = rsz_core::Rng::named(
            self.seed.wrapping_add(frame.wrapping_mul(0x9e37_79b9_7f4a_7c15))
                ^ u64::from(id.0).wrapping_mul(0xbf58_476d_1ce4_e5b9),
            "shake",
        );
        state.shake.step(
            &stock.mmd.internal.shaking,
            engine,
            &body.state,
            &ride,
            &mut dice,
            time,
        );
    }

    /// Clears the cab shake of a vehicle once nobody rides in it.
    pub fn reset_shake(&mut self, id: VehicleId) {
        if let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) {
            vehicle.state.shake = crate::shake::Shake::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::near_eps;

    #[test]
    fn a_bogie_is_turned_by_the_short_way_round() {
        assert_eq!(turned(1.0, 1.0), 0.0);
        assert!(near_eps(
            f64::from(turned(3.1, -3.1)),
            (6.2_f64).to_degrees() - 360.0,
            1e-4
        ));
        assert!(near_eps(
            f64::from(turned(0.0, 0.1)),
            -(0.1_f64).to_degrees(),
            1e-5
        ));
    }
}
