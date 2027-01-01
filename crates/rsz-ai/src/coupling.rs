// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/orders.cpp
//! Coupling and uncoupling, one look after another, and pushing vehicles without coupling them.

use rsz_core::End;
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::VehicleCommand as C;
use rsz_physics::couplers::{self, coupling::compatible_coupling};
use rsz_physics::types::CouplingSet;
use rsz_vehicle_def::fiz::Couplings;

use crate::driver::Driver;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::told::Told;

/// Within this of vehicles ahead coupling begins \[m\].
const COUPLING_BEGINS: f64 = 20.0;

impl Driver {
    /// Lets the brakes of the vehicles go which he pushes without having coupled them (`UpdateLooseShunt`).
    pub(crate) fn release_vehicles_ahead(&mut self, scene: &mut Scene<'_, '_>) {
        let stands = scene.body(self.vehicle).is_some_and(|body| body.speed() < 1.0);
        let pushes = self.obstacle.distance < 1.0 && self.speeds.acceleration > 0.1 && stands;
        let Some(first) = self.obstacle.vehicle.filter(|_| pushes && !self.person) else {
            return;
        };
        let to_head = scene.previous(first, Couplings(!0)).is_some();
        let mut vehicles = vec![first];
        while let Some(next) = vehicles.last().and_then(|last| {
            if to_head {
                scene.previous(*last, Couplings(!0))
            } else {
                scene.next(*last, Couplings(!0))
            }
        }) {
            if vehicles.contains(&next) {
                break;
            }
            vehicles.push(next);
        }
        for id in vehicles {
            if scene
                .body(id)
                .is_some_and(|body| body.state.air.brakes.cylinder_pressure > 0.2)
            {
                scene.command(id, C::BrakeLevelSet { position: 0.0 });
                scene.command(id, C::BrakeReleaser { on: true });
            }
        }
    }

    /// Couples with the vehicles ahead (`UpdateConnect`).
    pub(crate) fn do_connect(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.flags.connect {
            if self.obstacle.distance <= COUPLING_BEGINS && self.assignment.coupling_end.is_none() {
                // kept, should a person do something else meanwhile
                let head = self.train.ends[End::Front];
                let end = if scene.way(head) > 0 {
                    End::Front
                } else {
                    End::Rear
                };
                self.assignment.coupling_end = Some((head, end));
                self.flags.connect = true;
            }
            return;
        }
        let Some((vehicle, end)) = self.assignment.coupling_end else {
            self.flags.connect = false;
            return;
        };
        let wanted = self.assignment.couplings;
        let joined =
            |scene: &Scene<'_, '_>| scene.body(vehicle).map(|body| body.state.couplers[end].couplings);
        let expected = {
            let fleet = scene.around.vehicles.fleet();
            let Some(own) = fleet.vehicle(vehicle) else {
                self.assignment.coupling_end = None;
                self.flags.connect = false;
                return;
            };
            let other =
                own.state.neighbours[end].and_then(|there| Some((fleet.vehicle(there.vehicle)?, there.end)));
            other.map_or(wanted, |(other, other_end)| {
                // the control cable isn't joined between vehicles which don't understand each other
                compatible_coupling(
                    fleet.settings(),
                    (own.definition(), end),
                    (other.definition(), other_end),
                    wanted,
                )
            })
        };
        if joined(scene) != Some(expected) {
            self.try_to_couple(scene, vehicle, end);
        }
        if joined(scene) == Some(expected) {
            self.check_vehicles(scene, Orders::CONNECT);
            self.assignment.couplings = Couplings(0);
            self.assignment.coupling_end = None;
            self.flags.connect = false;
            self.next_order(scene, true);
        }
    }

    /// Couples an end with what stands there, with an adapter on it where the couplers differ (`updateConnectAttach`).
    fn try_to_couple(&mut self, scene: &mut Scene<'_, '_>, vehicle: rsz_core::VehicleId, end: End) {
        let Some(own) = scene.body(vehicle) else { return };
        let Some(there) = own.state.neighbours[end].filter(|there| there.distance < 10.0) else {
            return;
        };
        let Some(other) = scene.body(there.vehicle) else {
            return;
        };
        let kind = couplers::kind(own.definition, &own.state.couplers[end], end);
        let other_kind = couplers::kind(other.definition, &other.state.couplers[there.end], there.end);
        let fits = kind == CouplerType::Automatic || other_kind != CouplerType::Automatic;
        if !fits {
            self.cue(scene, Hint::AdapterAttach, end.index() as f32);
        }
        if (!self.person || scene.around.settings.trainman) && fits && there.distance < 2.0 {
            let couplings = self.assignment.couplings;
            let attach = C::Attach {
                end,
                other: there.vehicle,
                other_end: there.end,
                couplings,
                enforce: false,
                audible: true,
            };
            scene.command(vehicle, attach);
        }
    }

    /// How many vehicles hang behind his, itself counted, up to a number; a unit is one (`unit_count`).
    fn units_behind(&self, scene: &Scene<'_, '_>, enough: u32) -> u32 {
        let mut units = 1;
        let mut vehicle = self.vehicle;
        for _ in 0..crate::driver::LONGEST_TRAIN {
            let Some((body, own)) = scene.body(vehicle).zip(scene.vehicle(vehicle)) else {
                break;
            };
            let couplings = body.state.couplers[own.rearward()].couplings;
            if couplings.0 == 0 {
                break;
            }
            if !couplings.any(Couplings::PERMANENT) {
                units += 1;
            }
            let Some(next) = scene.next(vehicle, Couplings(!0)) else {
                break;
            };
            vehicle = next;
            if units >= enough {
                break;
            }
        }
        units
    }

    /// Uncouples the vehicles which aren't to be taken (`UpdateDisconnect`): the train stops, its brakes are put on, the engine
    /// turns round and presses the buffers, the vehicle is uncoupled, and the engine turns back.
    pub(crate) fn do_disconnect(&mut self, scene: &mut Scene<'_, '_>) {
        if let Some(keep) = self.assignment.keep_vehicles {
            if self.person && self.units_behind(scene, keep.saturating_add(2)) <= keep.saturating_add(1) {
                // done already, in whatever way
                self.assignment.keep_vehicles = None;
                return;
            }
            if self.assignment.direction != self.assignment.wanted_direction {
                self.cue(scene, Hint::ControllerUnlockReverser, 0.0);
                self.cue(scene, Hint::DirectionOther, 0.0);
            }
            if self.flags.press && self.assignment.direction == self.assignment.wanted_direction {
                self.press_and_uncouple(scene, keep);
            }
            if !self.flags.press {
                self.brake_to_uncouple(scene);
            }
        }
        if self.assignment.keep_vehicles.is_none() {
            self.finish_uncoupling(scene);
        }
    }

    /// `updateDisconnectBrake`
    fn brake_to_uncouple(&mut self, scene: &mut Scene<'_, '_>) {
        self.assignment
            .direction_before
            .get_or_insert(self.assignment.direction);
        if self.train.braked {
            self.assignment.wanted_direction = -self.assignment.direction;
            self.flags.press = true;
        } else {
            self.cue(scene, Hint::TrainBrakeApply, 0.0);
        }
    }

    /// `updateDisconnectUncouple`
    fn press_and_uncouple(&mut self, scene: &mut Scene<'_, '_>, keep: u32) {
        self.cue(scene, Hint::IndependentBrakeRelease, 0.0);
        self.cue(scene, Hint::BuffersCompress, 0.0);
        let Some((vehicle, end)) = self.find_to_uncouple(scene, keep) else {
            self.assignment.keep_vehicles = None;
            return;
        };
        if !self.person || scene.around.settings.trainman {
            scene.around.vehicles.detach(vehicle, end);
        }
        let is_free = |body: &crate::scene::Body<'_>| body.state.couplers[end].couplings.0 == 0;
        if !scene.body(vehicle).is_some_and(|body| is_free(&body)) {
            // he goes on pressing
            return;
        }
        scene.tell(self.vehicle, Told::Uncoupled);
        self.assignment.keep_vehicles = None;
        self.check_vehicles(scene, Orders::DISCONNECT);
        let head = scene.body(self.train.ends[End::Front]);
        if head.is_some_and(|head| head.state.couplers[end].adapter.is_some()) {
            self.cue(scene, Hint::AdapterRemove, end.index() as f32);
        }
    }

    /// The vehicle to be uncoupled and its end, counted from his own towards the head, for the engine pushes now; the brakes of
    /// those between are let go (`findVehicleToUncouple`). A unit counts as one vehicle.
    fn find_to_uncouple(&self, scene: &mut Scene<'_, '_>, keep: u32) -> Option<(rsz_core::VehicleId, End)> {
        let mut vehicle = self.vehicle;
        let mut left = keep;
        for _ in 0..crate::driver::LONGEST_TRAIN {
            let end = if scene.way(vehicle) > 0 {
                End::Front
            } else {
                End::Rear
            };
            let couplings = scene.body(vehicle)?.state.couplers[end].couplings;
            if couplings.any(Couplings::PERMANENT) {
                left = left.saturating_add(1);
            }
            if vehicle != self.vehicle {
                scene.command(vehicle, C::BrakeReleaser { on: true });
            }
            if left == 0 {
                return Some((vehicle, end));
            }
            vehicle = scene.previous(vehicle, Couplings(!0))?;
            left -= 1;
        }
        None
    }

    /// `updateDisconnectFinish`
    fn finish_uncoupling(&mut self, scene: &mut Scene<'_, '_>) {
        if let Some(before) = self.assignment.direction_before.take() {
            self.assignment.wanted_direction = before;
        }
        if self.assignment.direction != self.assignment.wanted_direction {
            self.cue(scene, Hint::ControllerUnlockReverser, 0.0);
            self.cue(scene, Hint::DirectionOther, 0.0);
        }
        if self.assignment.direction == self.assignment.wanted_direction {
            self.flags.press = false;
            self.next_order(scene, true);
            self.table.clear();
            self.flags.start_horn = false;
        }
    }
}
