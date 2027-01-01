// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/obstacles.cpp
//! What is in the way: the vehicle ahead, a level crossing closed for a car, the signal which holds the train; and the signals
//! behind a train which shunts, which may let it go back.

use rsz_core::glam::DVec3;
use rsz_core::{End, TrackId, VehicleId};
use rsz_physics::couplers::coupling::distance_between;
use rsz_scenery::TrackKind;

use crate::command::{Reading, SignKind};
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::{Scene, SignId};
use crate::state::{Obstacle, StopReason};
use crate::table::update::Advice;

/// Vehicles nearer than this are measured from end to end, not along the tracks \[m\].
const NEAR: f64 = 100.0;
const NEAR_ON_ROAD: f64 = 50.0;
/// The most tracks of a look back.
const MOST_TRACKS: usize = 10_000;

/// The product of two vectors in the plan.
fn plan_dot(one: DVec3, other: DVec3) -> f64 {
    one.x * other.x + one.z * other.z
}

/// A look along the tracks for a signal, from an end of the train away from it.
struct Lookout {
    /// The vehicle at that end.
    vehicle: VehicleId,
    /// Out of its train that way: from this end of the vehicle on.
    from: End,
    /// Signals for who goes the way the look goes, else those for who comes against it.
    same_way: bool,
    /// Which side of the vehicle's end a signal has to lie on: ahead of it by the way of the train, or behind it.
    ahead: bool,
    /// Vehicles of others on the tracks end the look.
    until_occupied: bool,
}

impl Driver {
    /// A signal on a track (`CheckTrackEventBackward`), read from a cell and on the right side of the train; of several the one
    /// nearest to its end, where REF took the first of the list whatever its distance (pull request 1207).
    fn signal_on(
        &self,
        scene: &Scene<'_, '_>,
        track: TrackId,
        forwards: bool,
        look: &Lookout,
    ) -> Option<(SignId, Reading)> {
        let vehicle = scene.vehicle(look.vehicle)?;
        let front = vehicle.state.frame.front;
        let way = if vehicle.state.along { front } else { -front };
        // told from the end the look doesn't begin at
        let end = vehicle.end(look.from.other());
        let towards_end = forwards == look.same_way;
        scene
            .around
            .signs
            .of_track(track, towards_end)
            .into_iter()
            .filter_map(|event| {
                let reading = scene
                    .around
                    .signs
                    .read(event)
                    .filter(|reading| reading.cell.is_some())?;
                let is_ahead = plan_dot(way, reading.position - end) > 0.0;
                (is_ahead == look.ahead).then_some((event, reading))
            })
            .min_by(|(_, one), (_, other)| {
                let far = |reading: &Reading| (reading.position - end).length_squared();
                far(one).total_cmp(&far(other))
            })
    }

    /// Goes along the tracks looking for a signal (`BackwardTraceRoute`), up to a track which can't be gone along or has the
    /// vehicles of others.
    fn look_for_signal(
        &self,
        scene: &Scene<'_, '_>,
        range: f64,
        look: &Lookout,
    ) -> Option<(SignId, Reading)> {
        let network = scene.around.network;
        let axle = scene.vehicle(look.vehicle)?.axle();
        let mut track = axle.track()?;
        let mut forwards = axle.forwards() == (look.from == End::Front);
        let length = |id: TrackId| crate::table::scan::length_as_set(network, id, 0);
        let mut ahead = if forwards {
            length(track) - axle.distance()
        } else {
            axle.distance()
        };
        let mut gone = 0.0;
        let mut whole = false;
        for _ in 0..MOST_TRACKS {
            if network.velocity(track) == 0.0 {
                return None;
            }
            let part = if whole {
                0.0
            } else if forwards {
                ahead
            } else {
                -ahead
            };
            if look.until_occupied && self.is_occupied_by_others(scene, track, part) {
                return None;
            }
            if let Some(found) = self.signal_on(scene, track, forwards, look) {
                return Some(found);
            }
            if gone >= range {
                return None;
            }
            gone += ahead;
            let set = network.state(track).set & 1;
            let is_switch = network
                .track(track)
                .is_some_and(|track| track.kind == TrackKind::Switch);
            let (link, turns) = network.onward(track, if is_switch { set } else { 0 }, u8::from(forwards))?;
            if link.track == track {
                return None;
            }
            track = link.track;
            forwards ^= turns;
            ahead = length(track);
            whole = true;
        }
        None
    }

    /// Whether a signal which faces the other way lies within a distance ahead of the rear of the train: shunting past the end of
    /// the station the train is to pass it before it turns round.
    pub(crate) fn is_signal_facing_back(&self, scene: &Scene<'_, '_>, range: f64) -> bool {
        let rear = self.train.ends[End::Rear];
        let Some(vehicle) = scene.vehicle(rear) else {
            return false;
        };
        let look = Lookout {
            vehicle: rear,
            // ahead of the last vehicle, through the train
            from: vehicle.rearward().other(),
            same_way: false,
            ahead: true,
            until_occupied: false,
        };
        self.look_for_signal(scene, range, &look).is_some()
    }

    /// Whether a vehicle of another train stands on a track (`IsOccupiedByAnotherConsist`); `ahead` is how much of the track
    /// counts, from the side of its end over 0 and of its start under 0, all of it for 0.
    fn is_occupied_by_others(&self, scene: &Scene<'_, '_>, track: TrackId, ahead: f64) -> bool {
        let network = scene.around.network;
        let length = crate::table::scan::length_as_set(network, track, 0);
        network
            .state(track)
            .vehicles
            .iter()
            .filter_map(|id| scene.vehicle(*id))
            .any(|vehicle| {
                if vehicle.state.owner == Some(self.vehicle) {
                    return false;
                }
                let there = vehicle.axle().distance();
                ahead == 0.0 || (if ahead > 0.0 { length - there } else { there }) < ahead.abs()
            })
    }

    /// Whether a signal behind the train lets it go back (`BackwardScan`), or has a command for it.
    fn scan_backwards(&self, scene: &Scene<'_, '_>, range: f64) -> Advice {
        let shunting = Orders::SHUNTING.with(Orders::CONNECT);
        let orders = self.assignment.list.current();
        if !orders.without(shunting).is_empty() {
            return Advice::None;
        }
        let head = self.train.ends[End::Front];
        let Some((vehicle, rear)) = scene.vehicle(head).zip(scene.vehicle(self.train.ends[End::Rear])) else {
            return Advice::None;
        };
        let look = Lookout {
            vehicle: head,
            from: vehicle.rearward(),
            same_way: true,
            ahead: false,
            until_occupied: true,
        };
        let Some((_, reading)) = self.look_for_signal(scene, range, &look) else {
            return Advice::None;
        };
        // the way back; what lies the other way from the rear end isn't passed yet
        let front = vehicle.state.frame.front;
        let back = if vehicle.state.along { -front } else { front };
        if plan_dot(back, reading.position - rear.end(rear.rearward())) < 0.0 {
            return Advice::None;
        }
        let velocity = reading.values[0];
        let mut draws_up = false;
        if reading.kind == SignKind::SetVelocity {
            // shunting up to a signal at stop is fine, and to couple also past one which lets trains go
            draws_up = orders.any(if velocity == 0.0 {
                shunting
            } else {
                Orders::CONNECT
            });
            if !draws_up {
                return if velocity > 0.0 {
                    Advice::SetVelocity
                } else {
                    Advice::None
                };
            }
        }
        if (orders.is_empty() || orders.any(shunting))
            && (draws_up || reading.kind == SignKind::ShuntVelocity)
        {
            // no need for it while the way ahead is free, nor is a stop behind of any use
            return if self.speeds.next > 0.0 || velocity == 0.0 {
                Advice::None
            } else {
                Advice::ShuntVelocity
            };
        }
        if reading.to_take {
            Advice::TakeCommand
        } else {
            Advice::None
        }
    }

    /// Looks for the vehicle ahead, and for a car for a closed level crossing (`scan_obstacles`).
    pub(crate) fn scan_obstacles(&mut self, scene: &mut Scene<'_, '_>, range: f64) {
        let direction = self.assignment.direction;
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        // the order of the train is that of the way it is to go: while it goes the other way its rear end is ahead
        let forwards = own.velocity().trunc() as i64 * i64::from(direction) >= 0;
        let first = self.train.ends[if forwards { End::Front } else { End::Rear }];
        let (Some(body), Some(vehicle), Some(seat)) = (
            scene.body(first),
            scene.vehicle(first),
            scene.vehicle(self.vehicle),
        ) else {
            self.obstacle = Obstacle::default();
            return;
        };
        let to_front = if body.velocity().abs() > 0.5 {
            body.velocity() > 0.0
        } else if seat.state.along == vehicle.state.along {
            direction >= 0
        } else {
            direction <= 0
        };
        let end = if to_front { End::Front } else { End::Rear };
        let on_road = self.is_car(scene);
        let range = range.max(if on_road { 250.0 } else { 1000.0 });
        let network = scene.around.network;
        let vehicles = &scene.around.vehicles;
        self.obstacle = vehicles
            .find_ahead(first, end, range, false, network)
            .map_or_else(Obstacle::default, |found| {
                let mut distance = f64::from(found.distance as f32);
                if distance < if on_road { NEAR_ON_ROAD } else { NEAR } {
                    let fleet = vehicles.fleet();
                    if let Some((own, other)) = fleet.vehicle(first).zip(fleet.vehicle(found.vehicle)) {
                        distance = f64::from(distance_between(own, other, fleet.settings()) as f32);
                    }
                }
                Obstacle {
                    vehicle: Some(found.vehicle),
                    end: found.end,
                    distance,
                }
            });
        self.closed_crossing = if on_road {
            scene
                .around
                .vehicles
                .find_closed_crossing(first, end, range, network)
        } else {
            None
        };
    }

    /// Reads the table and does what it asks for (`check_route_ahead`).
    pub(crate) fn check_route_ahead(&mut self, scene: &mut Scene<'_, '_>, range: f64) {
        let drives = Orders::SHUNTING.with(Orders::OBEY_TRAIN).with(Orders::BANK);
        let advice = self.read_table(scene);
        let free = self.assignment.list.current().without(drives).is_empty();
        let speeds = [self.speeds.signal, self.speeds.next];
        match advice {
            Advice::Ready => {
                // the stop lets the train go: what lies beyond it counts now
                self.check_table(scene, range);
                self.read_table(scene);
                if self.speeds.next != 0.0 && self.flags.stop_closer {
                    self.speeds.signal = -1.0;
                }
            }
            Advice::SetVelocity => {
                if free && self.speeds.signal.abs() >= 1.0 {
                    self.put_command(scene, "SetVelocity", speeds, None, StopReason::Command);
                }
            }
            Advice::ShuntVelocity => {
                if free {
                    self.put_command(scene, "ShuntVelocity", speeds, None, StopReason::Command);
                } else if self.assignment.couplings.0 != 0 {
                    self.set_velocity(scene, speeds[0], speeds[1], StopReason::None);
                }
            }
            Advice::TakeCommand => {
                let stands = scene.body(self.vehicle).is_some_and(|body| body.speed() < 0.1);
                if !(free && stands) {
                    return;
                }
                let cell = self
                    .table
                    .sign
                    .and_then(|sign| scene.around.signs.read(sign))
                    .and_then(|sign| sign.cell);
                let Some(command) = cell.and_then(|cell| scene.around.signs.take(cell)) else {
                    return;
                };
                self.put_command(scene, &command.text, command.values, None, StopReason::Command);
            }
            Advice::None | Advice::Nothing => {}
        }
    }

    /// With no way ahead he looks whether he can go back (`check_route_behind`).
    pub(crate) fn check_route_behind(&mut self, scene: &Scene<'_, '_>, range: f64) {
        if self.speeds.next != 0.0 {
            return;
        }
        if self.flags.signal_found
            && self.speeds.signal_next != 0.0
            && self.speeds.distance > self.margins.farthest
        {
            // the signal ahead lets him go on, up to one farther on which holds him: he goes up to that one first
            // (pull request 1336; REF turned round at once)
            return;
        }
        if self.flags.connect {
            return;
        }
        let orders = self.assignment.list.current();
        if !orders.without(Orders::SHUNTING.with(Orders::CONNECT)).is_empty() {
            return;
        }
        if orders.any(Orders::CONNECT) && self.obstacle.distance < self.speeds.first_signal.min(2000.0) {
            // what he is to couple with is ahead
            return;
        }
        let behind = self.scan_backwards(scene, range);
        if behind == Advice::None {
            return;
        }
        if behind == Advice::TakeCommand {
            // taken without moving there
            self.flags.stop_here = true;
        }
        self.assignment.wanted_direction = -self.assignment.direction;
        // on top of what he does, so that nothing else is lost
        self.assignment
            .list
            .set_current(orders.with(Orders::CHANGE_DIRECTION));
    }

    /// How far the vehicle ahead is \[m\], 10 km with none (`TrackObstacle`).
    pub fn obstacle_distance(&self) -> f64 {
        self.obstacle.distance
    }
}
