// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/consist.cpp
//! The train of a driver: which vehicles it has, whose engine he controls, which way it goes.
//! The reverser and the cabs are in [`crate::turning`], the inspector of the brakes in [`crate::inspection`], how it stands now in
//! [`crate::condition`].

use rsz_core::{ByEnd, End, VehicleId};
use rsz_physics::VehicleCommand as C;
use rsz_physics::types::{LampSet, Scope};
use rsz_vehicle_def::fiz::{BrakeSubsystem, Couplings, Start};

use crate::brake_setting::inspects_train;
use crate::driver::Driver;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::{NO_MOVEMENT, least_speed};
use crate::told::Told;

impl Driver {
    /// Finds the vehicle whose engine he controls and the one with the pantographs (`ControllingSet`).
    pub(crate) fn take_controls(&mut self, scene: &Scene<'_, '_>) {
        self.controlling = scene.around.vehicles.find_powered(self.vehicle);
        self.pantographs = scene
            .around
            .vehicles
            .find_pantographs(self.vehicle)
            .unwrap_or(self.controlling);
        self.braking.system = self.brake_system(scene);
    }

    /// The way the vehicle is to go: by the reverser, else by the cab (`CheckDirection`).
    fn way_of_controls(&self, scene: &Scene<'_, '_>) -> i32 {
        scene
            .body(self.vehicle)
            .map_or(0, |own| match own.state.controllers.direction_absolute {
                0 => own.state.cab.active,
                direction => direction,
            })
    }

    /// The reverser or the cab may be others now (`DirectionChange`).
    pub(crate) fn direction_change(&mut self, scene: &mut Scene<'_, '_>) {
        let direction = self.way_of_controls(scene).signum() as i8;
        if direction != self.assignment.direction {
            self.assignment.direction = direction;
            self.check_vehicles(scene, Orders::CHANGE_DIRECTION);
        }
    }

    /// The way of a train just put on the tracks, which may go backwards (`DirectionInitial`).
    pub(crate) fn direction_initial(&mut self, scene: &mut Scene<'_, '_>) {
        scene.command(self.vehicle, C::CabActivisationAuto { enforce: false });
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let velocity = own.velocity();
        if own.speed() > NO_MOVEMENT {
            let forward = velocity * f64::from(own.state.cab.active) >= 0.0;
            self.assignment.wanted_direction = if velocity > 0.0 { 1 } else { -1 };
            self.assignment.direction = self.assignment.wanted_direction;
            self.direction_forward(scene, forward);
        }
        self.check_vehicles(scene, Orders::WAIT);
    }

    /// The lamps at the head and at the tail of the train (`Lights`).
    pub(crate) fn lights(&mut self, scene: &mut Scene<'_, '_>, at_head: LampSet, at_tail: LampSet) {
        let vehicles = &mut scene.around.vehicles;
        vehicles.light_ends(self.train.ends[End::Front], Some(at_head), None);
        vehicles.light_ends(self.train.ends[End::Rear], None, Some(at_tail));
    }

    /// Looks his train over: how many vehicles there are, who leads them, and makes them ready (`CheckVehicles`). `work` tells
    /// what has just been done, if anything: [`Orders::CONNECT`], [`Orders::DISCONNECT`], [`Orders::CHANGE_DIRECTION`].
    pub fn check_vehicles(&mut self, scene: &mut Scene<'_, '_>, work: Orders) {
        let head_end = if self.way_of_controls(scene) >= 0 {
            End::Front
        } else {
            End::Rear
        };
        let train = scene
            .around
            .vehicles
            .train(self.vehicle, head_end, Couplings::COUPLER);
        let train: Vec<VehicleId> = train.into_iter().map(|(id, _)| id).collect();
        let (Some(head), Some(tail)) = (train.first().copied(), train.last().copied()) else {
            return;
        };
        let (leads, banks) = self.is_leader(scene, &train);
        self.count(scene, &train);
        if banks {
            self.begin_banking(scene);
        }
        if leads {
            self.flags.primary = true;
        }
        self.take_controls(scene);
        if self.flags.primary {
            // the order of the train goes by the way he drives, as the vehicles are told now
            scene.around.vehicles.take_train(self.vehicle, head_end);
            self.show_crew(scene);
            self.prepare_vehicles(scene, &train);
            if work == Orders::CONNECT && leads {
                self.join_controls(scene);
            }
            let other_work = Orders::SHUNTING
                .with(Orders::DISCONNECT)
                .with(Orders::CONNECT)
                .with(Orders::CHANGE_DIRECTION);
            if self.assignment.list.current().any(other_work) {
                self.forget_brake_test();
            }
            // not as he couples: the wagons keep their hand brakes until the next order
            let orders = self.assignment.list.current();
            if inspects_train(orders, work == Orders::CONNECT) {
                self.auto_rewident(scene);
            }
            self.flags.push_pull = scene
                .around
                .vehicles
                .are_connected(head, tail, Couplings::CONTROL);
            if scene
                .body(self.vehicle)
                .is_some_and(|own| own.definition.fiz.lights.preset_positions > 0)
            {
                scene.around.vehicles.set_lamps(self.vehicle);
            }
            if self.power.engine_active {
                self.see_to_train(scene);
            }
            if matches!(work, Orders::CONNECT | Orders::DISCONNECT) {
                // the distances are from another head now, and to another rear
                self.table.direction = 0;
            }
        }
        // another train takes other curves
        self.limit_curves(scene);
    }

    /// Whether he leads the train: with a direction and his brake cut in he sends the others in it to sleep, else one who leads
    /// already goes on leading. Who is told to bank leaves the train to one who isn't. Also whether he banks for another one now.
    fn is_leader(&mut self, scene: &mut Scene<'_, '_>, train: &[VehicleId]) -> (bool, bool) {
        let (mut leads, mut banks) = (true, false);
        let has_bank_order = self.has_bank_order();
        for id in train {
            let Some(other) = scene
                .others
                .get(id)
                .filter(|other| *id != self.vehicle && other.flags.primary)
            else {
                continue;
            };
            let other_has_bank_order = other.has_bank_order();
            if has_bank_order && !other_has_bank_order {
                leads = false;
                banks = true;
                continue;
            }
            if other_has_bank_order && !has_bank_order {
                // and one who leads the train keeps it, however his controls are set
                if let Some(mut other) = scene.others.remove(id) {
                    other.begin_banking(scene);
                    other.show_crew(scene);
                    scene.others.insert(*id, other);
                }
                continue;
            }
            let strong = scene.body(self.vehicle).is_some_and(|own| {
                own.state.controllers.direction_absolute != 0 && own.state.air.brakes.levers.handle >= -1
            });
            if !(self.flags.primary && strong) {
                leads = false;
                continue;
            }
            let Some(mut other) = scene.others.remove(id) else {
                continue;
            };
            other.flags.primary = false;
            other.leave_brakes(scene);
            other.show_crew(scene);
            scene.others.insert(*id, other);
        }
        (leads, banks)
    }

    /// The length, the mass and the highest speed of the train.
    fn count(&mut self, scene: &Scene<'_, '_>, train: &[VehicleId]) {
        self.train.ends = ByEnd::new(train[0], train[train.len() - 1]);
        self.train.vehicles = train.len() as u32;
        self.train.length = 0.0;
        self.train.mass = 0.0;
        self.train.max_speed = -1.0;
        self.flags.oerlikons = true;
        for body in train.iter().filter_map(|id| scene.body(*id)) {
            self.train.length += body.definition.length();
            self.train.mass += body.state.body.mass.total;
            self.train.max_speed = least_speed(self.train.max_speed, body.definition.fiz.body.max_speed);
            let valve = body.definition.fiz.brakes.subsystem;
            if !matches!(valve, BrakeSubsystem::ESt | BrakeSubsystem::LSt) {
                self.flags.oerlikons = false;
            }
        }
    }

    /// The batteries and the heating of the vehicles nobody controls, their signs, their lamps.
    fn prepare_vehicles(&mut self, scene: &mut Scene<'_, '_>, train: &[VehicleId]) {
        let powered =
            |scene: &Scene<'_, '_>, id| scene.body(id).is_some_and(|body| body.definition.power() > 1.0);
        self.train.engines = u32::from(powered(scene, train[0]));
        let scope = Scope::Local;
        // unless the generator set can't feed it
        let heats = !self.power.genset.heating_off;
        let mut strays = Vec::new();
        for id in train.iter().copied() {
            if id != self.vehicle {
                if scene
                    .around
                    .vehicles
                    .are_connected(id, self.vehicle, Couplings::CONTROL)
                {
                    self.train.engines += u32::from(powered(scene, id));
                } else {
                    // the doors need it
                    scene.command(
                        id,
                        C::BatterySwitch {
                            on: true,
                            scope: Scope::Consist,
                        },
                    );
                    if scene
                        .body(id)
                        .is_some_and(|body| body.definition.fiz.heating.power > 0.0)
                    {
                        scene.command(id, C::AllowHeating { on: heats });
                        scene.command(id, C::ConverterSwitch { on: true, scope });
                    }
                }
            }
            if scene
                .vehicle(id)
                .is_some_and(|vehicle| vehicle.state.destination.station == "none")
            {
                strays.push(id);
            }
            if !self.person {
                scene
                    .around
                    .vehicles
                    .light_ends(id, Some(LampSet::NONE), Some(LampSet::NONE));
            }
        }
        if !strays.is_empty() {
            let timetable = &self.service.run.timetable;
            let (station, train) = (timetable.to.ascii.clone(), timetable.train.clone());
            scene.tell(
                self.vehicle,
                Told::Destination {
                    vehicles: Some(strays),
                    station,
                    train,
                },
            );
        }
    }

    /// The vehicles just coupled take the reverser and the lights of the compartments over.
    fn join_controls(&mut self, scene: &mut Scene<'_, '_>) {
        let controlled = scene
            .previous(self.vehicle, Couplings::CONTROL)
            .or(scene.next(self.vehicle, Couplings::CONTROL));
        if controlled.is_some() {
            self.sync_consist_reversers(scene);
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        if own.definition.fiz.control.starts.compartment_lights == Start::Manual {
            let lights = &own.state.electrics.lights.compartments;
            let (on, off, scope) = (lights.enabled, lights.disabled, Scope::Consist);
            scene.command(self.vehicle, C::CompartmentLightsSwitchOff { on: off, scope });
            scene.command(self.vehicle, C::CompartmentLightsSwitch { on, scope });
        }
    }

    /// The lamps, the locks of the doors and the heating of the train.
    fn see_to_train(&mut self, scene: &mut Scene<'_, '_>) {
        self.control_lights(scene);
        let orders = self.assignment.list.current();
        if self.is_train(scene) && orders.any(Orders::DISCONNECT) && !self.person {
            // the vehicles left behind aren't left with their lamps lit
            let forwards = scene
                .body(self.vehicle)
                .is_some_and(|own| own.state.controllers.direction >= 0);
            let vehicles = &mut scene.around.vehicles;
            if forwards {
                vehicles.light_ends(self.train.ends[End::Rear], None, Some(LampSet::NONE));
            } else {
                vehicles.light_ends(self.train.ends[End::Front], Some(LampSet::NONE), None);
            }
        }
        self.cue(scene, Hint::DoorLocksOn, 0.0);
        let heated = self.heated_coaches(scene);
        self.switch_engine_heating(scene, &heated);
    }

    /// The vehicles with heaters which nobody drives from here.
    fn heated_coaches(&self, scene: &Scene<'_, '_>) -> Vec<VehicleId> {
        let (own, vehicles) = (self.vehicle, &scene.around.vehicles);
        scene
            .from_head(self.train.ends[End::Front])
            .into_iter()
            .filter(|id| {
                *id != own
                    && scene
                        .body(*id)
                        .is_some_and(|body| body.definition.fiz.heating.power > 0.0)
                    && !vehicles.are_connected(*id, own, Couplings::CONTROL)
            })
            .collect()
    }

    /// The heating of the coaches and of the engine, without waiting for the next look at the train (`control_train_heating`).
    pub(crate) fn control_train_heating(&mut self, scene: &mut Scene<'_, '_>) {
        let heated = self.heated_coaches(scene);
        let on = !self.power.genset.heating_off;
        for id in &heated {
            scene.command(*id, C::AllowHeating { on });
        }
        self.switch_engine_heating(scene, &heated);
    }

    /// The heating the engine feeds the train with, or its own in a multiple unit, on where the train needs it
    /// (`switch_engine_heating`).
    fn switch_engine_heating(&mut self, scene: &mut Scene<'_, '_>, heated: &[VehicleId]) {
        let (own, vehicles) = (self.vehicle, &scene.around.vehicles);
        let orders = self.assignment.list.current();
        let hauls = self.train.passenger && self.train.vehicles > self.train.engines;
        let has_heaters = !heated.is_empty();
        // a coach without the line, at the end or farther on, leaves those before it heated. REF asks for the line from one end of
        // the train to the other; this is from the newer MaSzyna (eu07/maszyna#590)
        let joined = self.train.engines != 1
            || heated
                .iter()
                .any(|id| vehicles.are_connected(*id, own, Couplings::HEATING));
        // nor where he switched it off, for the generator set to have something left for the traction
        let needed = !self.power.genset.heating_off
            && (self.is_emu(scene)
                || self.is_dmu(scene)
                || (orders.any(Orders::OBEY_TRAIN.with(Orders::BANK)) && joined && hauls && has_heaters));
        let allowed = scene
            .body(self.controlling)
            .is_some_and(|body| body.state.electrics.heating.allowed);
        if allowed != needed {
            self.cue(
                scene,
                if needed {
                    Hint::TrainHeatingOn
                } else {
                    Hint::TrainHeatingOff
                },
                0.0,
            );
        }
    }
}
