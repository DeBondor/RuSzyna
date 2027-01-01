// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/crewchange.cpp, vehicle/crew.cpp (secure), vehicle/ai/consist.cpp (MoveTo), vehicle/dynamic/lifecycle.cpp (create_controller)
//! All drivers of a simulation: their turns, the commands which come to them, and who sits in which vehicle.

use std::collections::{BTreeMap, BTreeSet};

use rsz_brakes::HandlePosition;
use rsz_core::glam::DVec3;
use rsz_core::{End, TrackId, VehicleId};
use rsz_events::crew::{Decision, Found, Request, decide};
use rsz_events::{Contents, TrainFacts as EventTrainFacts};
use rsz_physics::commands::WireCommand;
use rsz_physics::controllers::positions;
use rsz_physics::types::HAND_BRAKE_NOTCHES;
use rsz_physics::{VehicleCommand as C, types::INDEPENDENT_BRAKE_STEPS};
use rsz_vehicle::world::placing::{Order, Seat};
use rsz_vehicle_def::fiz::{BrakeSystem, Couplings, LocalBrakeKind};
use serde::{Deserialize, Serialize};

use crate::driver::Driver;
use crate::handover;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::scene::{Around, Scene};
use crate::service::{Conductor, Duty};
use crate::state::StopReason;
use crate::told::Telling;

/// So many moves are kept for whoever asks for them, and no more where nobody does.
const MOST_MOVES: usize = 256;

/// The drivers, by the vehicles they sit in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Drivers {
    by_vehicle: BTreeMap<VehicleId, Box<Driver>>,
    /// What their dice come from.
    seed: u64,
    /// What they told since somebody asked.
    #[serde(skip)]
    told: Vec<Telling>,
    /// The duties of trains nobody leads since the person who did got up, by the vehicles they sat in. Saved beside the drivers.
    #[serde(skip)]
    duties: BTreeMap<VehicleId, Duty>,
    /// The persons who serve trains as their conductors, one a train. Saved beside the drivers, and told of beside them in a session.
    #[serde(skip)]
    conductors: Vec<Conductor>,
    /// Where the computer went from one vehicle to another since somebody asked.
    #[serde(skip)]
    moves: Vec<(VehicleId, VehicleId)>,
}

impl Drivers {
    /// Nobody yet. The seed decides all their chances.
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            ..Self::default()
        }
    }

    /// The driver in a vehicle.
    pub fn get(&self, vehicle: VehicleId) -> Option<&Driver> {
        self.by_vehicle.get(&vehicle).map(|driver| &**driver)
    }

    /// The driver in a vehicle, for a panel of the debug mode or a saved game. What is changed here isn't checked.
    pub fn get_mut(&mut self, vehicle: VehicleId) -> Option<&mut Driver> {
        self.by_vehicle.get_mut(&vehicle).map(|driver| &mut **driver)
    }

    /// All of them, by their vehicles.
    pub fn iter(&self) -> impl Iterator<Item = &Driver> {
        self.by_vehicle.values().map(|driver| &**driver)
    }

    /// The driver who leads the train a vehicle is in: its own if he does, else the one the train belongs to.
    pub fn in_charge(&self, around: &Around<'_>, vehicle: VehicleId) -> Option<&Driver> {
        let own = self.get(vehicle).filter(|driver| driver.flags.primary);
        own.or_else(|| self.get(around.vehicles.vehicle(vehicle)?.state.owner?))
    }

    /// What persons who got up left to the next driver, by the vehicles they sat in.
    pub fn duties(&self) -> &BTreeMap<VehicleId, Duty> {
        &self.duties
    }

    /// Puts the duties of a saved game back.
    pub fn set_duties(&mut self, duties: BTreeMap<VehicleId, Duty>) {
        self.duties = duties;
    }

    /// The persons who serve trains as their conductors.
    pub fn conductors(&self) -> &[Conductor] {
        &self.conductors
    }

    /// These persons serve trains now, and nobody else.
    pub fn set_conductors(&mut self, conductors: Vec<Conductor>) {
        self.conductors = conductors;
    }

    /// The person who serves the train a vehicle is in.
    pub fn conductor_of(&self, around: &Around<'_>, vehicle: VehicleId) -> Option<Conductor> {
        let serves = |own: &&Conductor| around.vehicles.same_train(own.vehicle, vehicle);
        self.conductors.iter().find(serves).copied()
    }

    /// The duty waiting in the train a vehicle is in, and the vehicle it was left in.
    pub fn duty_of_train(&self, around: &Around<'_>, vehicle: VehicleId) -> Option<(VehicleId, &Duty)> {
        if self.duties.is_empty() {
            return None;
        }
        let train = around.vehicles.train(vehicle, End::Front, Couplings::COUPLER);
        let mut own = std::iter::once(vehicle).chain(train.into_iter().map(|(id, _)| id));
        own.find_map(|id| Some((id, self.duties.get(&id)?)))
    }

    /// What they told since this was last asked for, in the order they told it.
    pub fn take_told(&mut self) -> Vec<Telling> {
        std::mem::take(&mut self.told)
    }

    /// From which vehicle to which the computer went since this was last asked for, to drive on from the other end of its train: a person
    /// who looks on at its desk goes with it (`ChangeCab`, `MoveToVehicle`).
    pub fn take_moves(&mut self) -> Vec<(VehicleId, VehicleId)> {
        std::mem::take(&mut self.moves)
    }

    /// Lets one driver act, with all others within reach. He may sit in another vehicle afterwards.
    pub(crate) fn with<R>(
        &mut self,
        around: &mut Around<'_>,
        vehicle: VehicleId,
        work: impl FnOnce(&mut Driver, &mut Scene<'_, '_>) -> R,
    ) -> Option<R> {
        let mut driver = self.by_vehicle.remove(&vehicle)?;
        let mut scene = Scene {
            around,
            others: &mut self.by_vehicle,
            told: &mut self.told,
        };
        let result = work(&mut driver, &mut scene);
        driver.show_crew(&mut scene);
        if driver.vehicle != vehicle && !driver.person && self.moves.len() < MOST_MOVES {
            self.moves.push((vehicle, driver.vehicle));
        }
        self.by_vehicle.insert(driver.vehicle, driver);
        Some(result)
    }

    /// Whether a step is done, for the driver in a vehicle (`IsHintMet`). One which nobody has to wait for is; without a driver none is.
    pub fn is_step_done(
        &mut self,
        around: &mut Around<'_>,
        vehicle: VehicleId,
        hint: Hint,
        parameter: f32,
    ) -> bool {
        let Some(driver) = self.by_vehicle.remove(&vehicle) else {
            return false;
        };
        let scene = Scene {
            around,
            others: &mut self.by_vehicle,
            told: &mut self.told,
        };
        let parameter = driver.kept_parameter(&scene, hint, parameter);
        let done = driver.is_done(&scene, hint, parameter);
        self.by_vehicle.insert(vehicle, driver);
        done.unwrap_or(true)
    }

    /// The turn of the driver in a vehicle, after [`rsz_vehicle::world::VehicleWorld::prepare`] of it. `dt` is the time of the
    /// frame \[s\].
    pub fn update(&mut self, around: &mut Around<'_>, vehicle: VehicleId, dt: f64) {
        if around.vehicles.vehicle(vehicle).is_none() {
            // gone with his vehicle, through a portal
            self.by_vehicle.remove(&vehicle);
            return;
        }
        let conductor = self.conductor_of(around, vehicle);
        self.with(around, vehicle, |driver, scene| {
            driver.conductor = conductor;
            driver.update(scene, dt);
        });
    }

    /// Forgets those whose vehicles are gone.
    pub fn forget_gone(&mut self, around: &Around<'_>) {
        self.by_vehicle
            .retain(|vehicle, _| around.vehicles.vehicle(*vehicle).is_some());
        self.duties
            .retain(|vehicle, _| around.vehicles.vehicle(*vehicle).is_some());
    }

    /// Gives the vehicle of a scenery its crew, by the word the scenery has for it (`create_controller`). A driver outside of a
    /// trainset gets his orders at once: give the [`Order`] of [`rsz_vehicle::world::VehicleWorld::place_alone`].
    pub fn seat(&mut self, around: &mut Around<'_>, vehicle: VehicleId, seat: Seat, person: bool) -> bool {
        let primary = match seat {
            Seat::HeadCab | Seat::RearCab => true,
            Seat::Rider => false,
            Seat::Nobody | Seat::Other => return false,
        };
        self.sit_down(around, vehicle, person, primary)
    }

    fn sit_down(&mut self, around: &mut Around<'_>, vehicle: VehicleId, person: bool, primary: bool) -> bool {
        if around.vehicles.vehicle(vehicle).is_none() {
            return false;
        }
        // the computer gets its orders from the scenery, a person goes on where the last one got up
        let duty = if person && primary {
            let left = self.duty_of_train(around, vehicle).map(|(id, _)| id);
            left.and_then(|id| Some((id, self.duties.remove(&id)?)))
        } else {
            None
        };
        let mut scene = Scene {
            around,
            others: &mut self.by_vehicle,
            told: &mut self.told,
        };
        let mut driver = Driver::new(&mut scene, vehicle, person, primary, self.seed);
        if let Some((from, duty)) = duty {
            let occupied = scene.body(vehicle).map_or(0, |body| body.state.cab.occupied);
            // back in the same cab it is as they left it, with its screens; in another one it has to be switched on first
            let is_back = from == vehicle && duty.cab != 0 && duty.cab == occupied;
            driver.go_on_with(duty, from == vehicle);
            if is_back {
                scene.command(vehicle, C::CabActivisation { enforce: false });
            }
        }
        driver.show_crew(&mut scene);
        self.by_vehicle.insert(vehicle, Box::new(driver));
        true
    }

    /// The first order of a train put on the tracks: its timetable and its speed.
    pub fn begin(&mut self, around: &mut Around<'_>, order: &Order) -> bool {
        self.with(around, order.driver, |driver, scene| {
            driver.direction_initial(scene);
            let text = format!("Timetable:{}", order.timetable);
            driver.put_command(scene, &text, [order.velocity, 0.0], None, StopReason::Command)
        })
        .unwrap_or(false)
    }

    /// A command of an event, a script or a player for the driver in a vehicle ([`rsz_events::Effect::DriverCommand`]). What isn't
    /// for drivers goes on to his vehicle. Returns false when nobody drives there: the command is for the vehicle then.
    pub fn command(
        &mut self,
        around: &mut Around<'_>,
        vehicle: VehicleId,
        command: &Contents,
        place: Option<DVec3>,
    ) -> bool {
        let done = self.with(around, vehicle, |driver, scene| {
            if !driver.put_command(scene, &command.text, command.values, place, StopReason::Command) {
                let [value1, value2] = command.values;
                let location = place.unwrap_or_else(|| scene.position(driver.vehicle));
                scene.command(
                    driver.vehicle,
                    C::PutCommand {
                        text: command.text.to_string(),
                        value1,
                        value2,
                        location,
                    },
                );
            }
        });
        done.is_some()
    }

    /// The radio-stop reaches a vehicle (`RadioStop`).
    pub fn radio_stop(&mut self, around: &mut Around<'_>, vehicle: VehicleId) {
        self.with(around, vehicle, Driver::radio_stop);
    }

    /// Gives a train to the computer, or to a person (`TakeControl`).
    pub fn take_control(
        &mut self,
        around: &mut Around<'_>,
        vehicle: VehicleId,
        computer: bool,
        check: bool,
    ) -> bool {
        self.with(around, vehicle, |driver, scene| {
            driver.take_control(scene, computer, check)
        })
        .is_some()
    }

    /// A person comes into the cab of a vehicle, or leaves it, and changed the train: the driver looks it over.
    /// `coupled` or uncoupled something, or neither.
    pub fn look_over(&mut self, around: &mut Around<'_>, vehicle: VehicleId, work: Orders) {
        self.with(around, vehicle, |driver, scene| {
            driver.check_vehicles(scene, work)
        });
    }

    /// A person sat down at the desk: the vehicles they control have their reversers as this one (`sync_consist_reversers` at the end of
    /// `Init`). Not for who only rides along: the one who leads the train has set them.
    pub fn sync_reversers(&mut self, around: &mut Around<'_>, vehicle: VehicleId) {
        self.with(around, vehicle, |driver, scene| {
            if driver.person && driver.flags.primary {
                driver.sync_consist_reversers(scene);
            }
        });
    }

    /// A person moved the reverser: the train goes another way now (`DirectionChange`).
    pub fn direction_changed(&mut self, around: &mut Around<'_>, vehicle: VehicleId) {
        self.with(around, vehicle, Driver::direction_change);
    }

    /// A driver goes to another vehicle, as a person does who changes the cab (`MoveTo`). There is only one in a cab: the
    /// computer there leaves it, and with him his duties; a person there stays, and the computer who came goes. Returns whether
    /// he sits there now.
    pub fn move_to(&mut self, around: &mut Around<'_>, from: VehicleId, to: VehicleId) -> bool {
        if from == to {
            return self.by_vehicle.contains_key(&from);
        }
        if around.vehicles.vehicle(to).is_none() || !self.by_vehicle.contains_key(&from) {
            return false;
        }
        let mut leads = false;
        if let Some(there) = self.by_vehicle.get(&to) {
            if there.person {
                if self.by_vehicle.get(&from).is_some_and(|driver| !driver.person) {
                    self.by_vehicle.remove(&from);
                    around.vehicles.set_crew(from, None);
                }
                return false;
            }
            leads = there.flags.primary;
            self.by_vehicle.remove(&to);
        }
        around.vehicles.set_crew(from, None);
        self.with(around, from, |driver, scene| {
            driver.flags.primary |= leads;
            driver.sit_in(scene, to);
            driver.take_controls(scene);
        });
        true
    }

    /// The way a driver picked over a crossing of roads (`RouteWish`), 0 for none.
    pub fn route_over(&self, vehicle: VehicleId, crossing: TrackId) -> i8 {
        self.get(vehicle)
            .map_or(0, |driver| driver.table.route_over(crossing))
    }

    /// Carries out the command of an event which puts a driver into a vehicle or takes one off it (`Crew:`). `players` are the
    /// vehicles persons sit in. Returns what was decided, for the log; None when there is no such vehicle.
    pub fn change_crew(
        &mut self,
        around: &mut Around<'_>,
        request: &Request,
        activator: Option<VehicleId>,
        players: &BTreeSet<VehicleId>,
    ) -> Option<Decision> {
        let vehicle = match &request.vehicle {
            Some(name) => around.vehicles.find(name)?,
            None => activator?,
        };
        let own = around
            .vehicles
            .vehicle(vehicle)
            .filter(|vehicle| vehicle.state.enabled)?;
        let driver = self.get(vehicle);
        let train = around.vehicles.train(vehicle, End::Front, Couplings::COUPLER);
        let found = Found {
            // only a rail vehicle can be without one
            cab: own.stock.definition.has_cab() || own.stock.definition.category_flag() != 1,
            driver: driver.is_some(),
            computer: driver.is_some_and(|driver| !driver.person),
            occupied: players.contains(&vehicle),
            driven_from_elsewhere: train.iter().any(|(other, _)| {
                *other != vehicle && self.get(*other).is_some_and(|driver| driver.flags.primary)
            }),
        };
        let decision = decide(request, found);
        match decision {
            Decision::AddFront => self.add_driver(around, vehicle, 1),
            Decision::AddRear => self.add_driver(around, vehicle, -1),
            Decision::Remove => self.remove_driver(around, vehicle),
            _ => {}
        }
        Some(decision)
    }

    /// The computer sits down in a vehicle, as one of a scenery outside of any trainset (`add_driver`): without a timetable, it
    /// waits for orders if the vehicle stands, and drives on if it rolls.
    fn add_driver(&mut self, around: &mut Around<'_>, vehicle: VehicleId, cab: i32) {
        let _ = around.vehicles.command(vehicle, C::SetCabOccupied { cab });
        self.sit_down(around, vehicle, false, true);
        let along = around
            .vehicles
            .vehicle(vehicle)
            .is_some_and(|vehicle| vehicle.state.along);
        let velocity = around
            .vehicles
            .fleet()
            .vehicle(vehicle)
            .map_or(0.0, |body| body.state.body.velocity * 3.6);
        let order = Order {
            driver: vehicle,
            timetable: String::new(),
            velocity: if along { -velocity } else { velocity },
        };
        self.begin(around, &order);
    }

    /// Another machine told who leads a train it moves from a vehicle, a person or the computer, and by which timetable and orders; or that
    /// nobody does any more. A timetable which has only its name is the one known already.
    pub fn show(&mut self, around: &mut Around<'_>, vehicle: VehicleId, leader: Option<(bool, Duty)>) {
        let Some((person, mut duty)) = leader else {
            if self.by_vehicle.remove(&vehicle).is_some() {
                around.vehicles.set_crew(vehicle, None);
                around.vehicles.leave_train(vehicle);
            }
            return;
        };
        if self.get(vehicle).is_none() {
            if !self.sit_down(around, vehicle, person, true) {
                return;
            }
            let body = around.vehicles.fleet().vehicle(vehicle);
            let looks_back = body.is_some_and(|body| body.state.cab.occupied < 0);
            let head = if looks_back { End::Rear } else { End::Front };
            around.vehicles.take_train(vehicle, head);
        }
        let Some(driver) = self.by_vehicle.get_mut(&vehicle) else {
            return;
        };
        let (told, known) = (&mut duty.service.run, &mut driver.service.run);
        if told.timetable.stops.is_empty() && told.name() == known.name() {
            std::mem::swap(&mut told.timetable, &mut known.timetable);
        }
        driver.person = person;
        driver.flags.primary = true;
        driver.go_on_with(duty, true);
    }

    /// Takes the duties waiting in these vehicles along to another machine.
    pub fn duties_of(&self, vehicles: impl Iterator<Item = VehicleId>) -> Vec<(VehicleId, Duty)> {
        vehicles
            .filter_map(|id| Some((id, self.duties.get(&id)?.clone())))
            .collect()
    }

    /// The duties waiting in these vehicles are the ones another machine knows of, and no others.
    pub fn take_duties(&mut self, vehicles: impl Iterator<Item = VehicleId>, duties: Vec<(VehicleId, Duty)>) {
        for id in vehicles {
            self.duties.remove(&id);
        }
        self.duties.extend(duties);
    }

    /// The computer leaves a vehicle (`remove_driver`). The train it led is stopped and stays braked.
    pub fn remove_driver(&mut self, around: &mut Around<'_>, vehicle: VehicleId) {
        let Some(driver) = self.by_vehicle.remove(&vehicle) else {
            return;
        };
        if driver.person && driver.flags.primary {
            let Driver {
                service, assignment, ..
            } = &*driver;
            let body = around.vehicles.fleet().vehicle(vehicle);
            let duty = Duty {
                service: service.clone(),
                assignment: assignment.clone(),
                cab: body.map_or(0, |body| body.state.cab.active),
            };
            self.duties.insert(vehicle, duty);
        }
        let controlling = around.vehicles.find_powered(vehicle);
        let mut scene = Scene {
            around,
            others: &mut self.by_vehicle,
            told: &mut self.told,
        };
        if driver.flags.primary {
            secure(&mut scene, vehicle, controlling);
        } else {
            handover::release_controls(&mut scene, vehicle, controlling);
            scene.command(vehicle, C::SetCabOccupied { cab: 0 });
        }
        around.vehicles.set_crew(vehicle, None);
        around.vehicles.leave_train(vehicle);
    }

    /// What `whois` tells of the train of a driver.
    pub fn train_facts(&self, vehicle: VehicleId) -> Option<EventTrainFacts> {
        let driver = self.get(vehicle)?;
        let run = &driver.service.run;
        let after = run.ahead(1);
        let name = |stop: Option<&rsz_scenery::timetable::Stop>| {
            stop.map_or("none", |stop| &stop.station.ascii).into()
        };
        Some(EventTrainFacts {
            name: run.name().into(),
            stations_left: run.count() as i32 - run.index as i32,
            stops_next: run.is_stop(),
            next_station: name(run.current()),
            station_after_next: name(after),
            stops_after_next: after.is_some_and(|stop| stop.arrival.is_some()),
            brake_release: driver.train.brake_pressure,
            obstacle: driver.obstacle.distance,
        })
    }

    /// The seconds to the departure of the train of a driver, by the time of the day.
    pub fn seconds_until_departure(&self, vehicle: VehicleId, hour: i32, minute: f64) -> f64 {
        self.get(vehicle).map_or(0.0, |driver| {
            driver
                .service
                .run
                .seconds_until_departure(f64::from(hour), minute)
        })
    }
}

/// The state a train is left in as its driver goes (`secure`): what he held is let go, the power is off, the handle of the
/// train brake is in the emergency position, so that a train on the way stops and stays braked, and nobody is in the cab.
fn secure(scene: &mut Scene<'_, '_>, occupied: VehicleId, controlling: VehicleId) {
    handover::release_controls(scene, occupied, controlling);
    cut_power(scene, controlling);
    if occupied != controlling {
        cut_power(scene, occupied);
    }
    let Some(own) = scene.body(occupied) else { return };
    let brakes = &own.definition.fiz.brakes;
    let (system, local) = (brakes.system, brakes.local);
    let emergency = own.state.air.brakes.handle.position(HandlePosition::Emergency);
    scene.command(occupied, C::BrakeLevelSet { position: emergency });
    if system == BrakeSystem::Individual {
        // one without a train brake gets its own, in full
        scene.command(
            occupied,
            if local == LocalBrakeKind::Manual {
                C::IncManualBrakeLevel {
                    speed: HAND_BRAKE_NOTCHES,
                }
            } else {
                C::IncLocalBrakeLevel {
                    speed: INDEPENDENT_BRAKE_STEPS as f32,
                }
            },
        );
    }
    scene.command(occupied, C::CabDeactivisation { enforce: false });
    scene.command(occupied, C::SetCabOccupied { cab: 0 });
}

/// The controllers of a vehicle to where they give no power, and those of the vehicles it controls (`cut_power`).
fn cut_power(scene: &mut Scene<'_, '_>, vehicle: VehicleId) {
    let Some(body) = scene.body(vehicle) else { return };
    let position = positions::no_power(body.definition);
    let direction = f64::from(body.state.cab.active);
    scene.command(vehicle, C::SetMainCtrlPos { position });
    scene.command(vehicle, C::SetScndCtrlPos { position: 0 });
    let mut main = 0.0;
    if let Some(body) = scene.around.vehicles.fleet_mut().vehicle_mut(vehicle) {
        // what the lever and the speed control asked for last would stay in force until somebody drives
        let controllers = &mut body.state.controllers;
        controllers.integrated.demand = 0.0;
        controllers.integrated.effective = 0.0;
        controllers.speed_control.speed = 0.0;
        controllers.speed_control.active = false;
        main = f64::from(positions::for_coupled(body.definition(), &body.state));
    }
    let couplings = Couplings::CONTROL;
    for (command, value) in [
        (WireCommand::MainController, main),
        (WireCommand::SecondaryController, 0.0),
        (WireCommand::IntegratedController, 0.0),
    ] {
        scene.command(
            vehicle,
            C::SendCtrlToNext {
                command,
                value,
                direction,
                couplings,
            },
        );
    }
}
