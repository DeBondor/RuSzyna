// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (process_commands), vehicle/cab/couplingcommands.cpp
//! Carrying out what players do, after a check of what each may do and can reach.

use rsz_cab::CabInput;
use rsz_core::glam::DVec3;
use rsz_core::{End, InstanceId, PlayerId, VehicleId, WalkerId};
use rsz_events::{Contents, World as _};
use rsz_input::{Command, Phase};
use rsz_physics::VehicleCommand;
use rsz_physics::types::Scope;
use rsz_vehicle::world::CouplingError;
use rsz_vehicle::world::network::check_command;
use rsz_vehicle_def::fiz::Couplings;
use rsz_walk::vehicle::OpeningKind;

use super::{Simulation, desks, placing};
use crate::action::{Action, Conducting, Refusal, Right};
use crate::happening::Happening;
use crate::people::doors::physical;
use crate::people::reach::Reach;
use crate::people::walker_of;

/// The text of an order for a driver is at most so long.
pub const MOST_ORDER_TEXT: usize = 256;
/// Faster than this a vehicle counts as moving for somebody who works at it \[m/s\].
const STANDING: f64 = 0.1;
/// The most keys held for the launchers.
const MOST_KEYS: usize = 16;
/// More notches of a hand brake at once than anybody turns.
const MOST_NOTCHES: i8 = 20;

/// A camera outside clicks as far as this \[m\]: half of `BaseDrawRange`.
const CLICK_FROM_AFAR: f64 = 1250.0;

/// The clock is moved on by so much at once at the most \[s\]: a week.
const LONGEST_JUMP: f64 = 7.0 * 86_400.0;

/// By how many seconds a command moves the clock on; none for any other command.
fn time_jump(command: Command, given: f64) -> Option<f64> {
    match command {
        Command::TimeJump => Some(given),
        Command::TimeJumpLarge => Some(20.0 * 60.0),
        Command::TimeJumpSmall => Some(5.0 * 60.0),
        _ => None,
    }
}

/// Whether a command moves the clock on. It does so wherever the player is, and not only at a desk.
#[cfg(feature = "net")]
pub(crate) fn moves_the_clock(command: Command) -> bool {
    time_jump(command, 0.0).is_some()
}

impl From<CouplingError> for Refusal {
    fn from(error: CouplingError) -> Self {
        match error {
            CouplingError::NoVehicle => Self::NoSuchThing,
            CouplingError::NobodyThere => Self::NobodyThere,
            CouplingError::NothingToJoin | CouplingError::NoRoom => Self::NothingToJoin,
            CouplingError::Stretched => Self::Stretched,
            CouplingError::Permanent => Self::Permanent,
            CouplingError::NoAdapterNeeded | CouplingError::NoAdapter => Self::NothingToDo,
        }
    }
}

impl Simulation {
    /// Does what a player asks for, if they may and can. An error says why not, and nothing changed then.
    pub fn act(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        self.may(player, action)?;
        self.can_reach(player, action)?;
        self.carry_out(player, action)
    }

    /// The same without asking what is within reach: for the keys which spare who plays alone the way there, and for a machine whose
    /// player was checked by another one.
    pub fn act_from_afar(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        self.may(player, action)?;
        self.carry_out(player, action)
    }

    /// Whether a player has the right for something.
    pub fn may(&self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        let known = self.folk.player(player).ok_or(Refusal::NoPlayer)?;
        // whoever drives a train may work at its vehicles
        let own = self.desks.of_player(player);
        let is_crew = |vehicle: VehicleId| own.is_some_and(|own| self.rail.vehicles.same_train(own, vehicle));
        let at = match action {
            Action::Couple { vehicle, .. }
            | Action::Uncouple { vehicle, .. }
            | Action::Disconnect { vehicle, .. }
            | Action::Adapter { vehicle, .. }
            | Action::HandBrake { vehicle, .. }
            | Action::Releaser { vehicle, .. }
            | Action::CutOutBrake { vehicle, .. }
            | Action::BrakeSetting { vehicle, .. }
            | Action::Lamps { vehicle, .. } => Some(*vehicle),
            _ => None,
        };
        match action.right() {
            Some(right) if !known.rights.has(right) && !at.is_some_and(is_crew) => Err(Refusal::NotAllowed),
            _ => Ok(()),
        }
    }

    /// Whether a player's person can reach what they want to touch.
    pub fn can_reach(&self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        let reach = Reach {
            folk: &self.folk,
            vehicles: &self.rail.vehicles,
            who: walker_of(player),
        };
        match action {
            Action::TakeCab { vehicle, cab } => reach.desk(*vehicle, *cab),
            Action::Door { vehicle, opening, .. } => reach.door(*vehicle, *opening),
            Action::Couple { vehicle, end }
            | Action::Uncouple { vehicle, end }
            | Action::Disconnect { vehicle, end, .. }
            | Action::Adapter { vehicle, end, .. }
            | Action::Lamps { vehicle, end, .. } => reach.coupler(*vehicle, *end),
            Action::HandBrake { vehicle, .. }
            | Action::Releaser { vehicle, .. }
            | Action::CutOutBrake { vehicle, .. }
            | Action::BrakeSetting { vehicle, .. } => reach.side(*vehicle),
            Action::AlarmChain { vehicle, .. } if !reach.is_aboard(*vehicle) => Err(Refusal::TooFar),
            Action::Conduct { vehicle, what } => {
                // whoever was left behind may still give it up
                if *what == Conducting::Serve(true) && self.drives_train(player, *vehicle) {
                    return Err(Refusal::DrivesIt);
                }
                let is_there = *what == Conducting::Serve(false) || self.is_with_train(player, *vehicle);
                if is_there { Ok(()) } else { Err(Refusal::TooFar) }
            }
            Action::Switch { track, .. } | Action::MendSwitch(track) => {
                reach.switch(&self.rail.network, *track)
            }
            Action::Click { model, .. } => {
                let place = self.content.model(*model).ok_or(Refusal::NoSuchThing)?;
                reach.thing(place.position())
            }
            // the seat is asked about when it is taken, and orders go by the right alone; a disconnector is clicked from any view outside
            _ => Ok(()),
        }
    }

    /// Whether a camera outside which looks at a vehicle or a person could click a model: whether any of them is as near as such a click goes.
    /// For the clicks of guests, whose cameras only their own machines know.
    pub fn is_near_anybody(&self, model: InstanceId) -> Result<(), Refusal> {
        let place = self.content.model(model).ok_or(Refusal::NoSuchThing)?.position();
        let near = |other: DVec3| other.distance(place) <= CLICK_FROM_AFAR;
        let people = self.folk.players().map(|player| walker_of(player.id));
        let vehicles = self.rail.vehicles.vehicles();
        let is_near = people.filter_map(|who| self.folk.feet(who)).any(near)
            || vehicles.map(|vehicle| vehicle.state.frame.position).any(near);
        if is_near { Ok(()) } else { Err(Refusal::TooFar) }
    }

    /// Whether a player who has a desk is still in its cab, on the seat or standing.
    pub fn is_at_controls(&self, player: PlayerId) -> bool {
        let reach = Reach {
            folk: &self.folk,
            vehicles: &self.rail.vehicles,
            who: walker_of(player),
        };
        let desk = self.desks.of_player(player);
        let desk = desk.and_then(|id| Some((id, self.desks.get(id)?.place)));
        desk.is_some_and(|(vehicle, cab)| reach.is_in_cab(vehicle, cab))
    }

    /// The vehicle, if it is here and moved by this machine.
    pub(super) fn own(&self, vehicle: VehicleId) -> Result<VehicleId, Refusal> {
        let known = self.rail.vehicles.vehicle(vehicle).ok_or(Refusal::NoSuchThing)?;
        if known.is_replica() {
            Err(Refusal::Elsewhere)
        } else {
            Ok(vehicle)
        }
    }

    fn standing(&self, vehicle: VehicleId) -> Result<VehicleId, Refusal> {
        let vehicle = self.own(vehicle)?;
        let body = self.rail.vehicles.fleet().vehicle(vehicle);
        if body.is_some_and(|body| body.state.body.velocity.abs() > STANDING) {
            Err(Refusal::Moving)
        } else {
            Ok(vehicle)
        }
    }

    pub(super) fn command(&mut self, vehicle: VehicleId, command: VehicleCommand) -> Result<(), Refusal> {
        check_command(&command).map_err(|_| Refusal::Impossible)?;
        match self.rail.vehicles.command(vehicle, command) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Refusal::NothingToDo),
            Err(_) => Err(Refusal::Impossible),
        }
    }

    pub(super) fn carry_out(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        match action {
            Action::TakeCab { vehicle, cab } => self.take_cab(player, *vehicle, *cab),
            Action::LeaveCab(leaving) => {
                let vehicle = self.desks.of_player(player).ok_or(Refusal::NoCab)?;
                self.desks
                    .leave(player, vehicle, *leaving, &mut self.rail, &mut self.events);
                Ok(())
            }
            Action::Cab {
                command,
                phase,
                value,
            } => self.work_cab(player, *command, *phase, *value),
            Action::Door {
                vehicle,
                opening,
                open,
            } => self.use_door(*vehicle, *opening, *open),
            Action::Couple { vehicle, end } => {
                let vehicle = self.standing(*vehicle)?;
                self.neighbour_is_own(vehicle, *end)?;
                self.rail.vehicles.couple(vehicle, *end)?;
                self.look_over(vehicle, rsz_ai::Orders::CONNECT);
                Ok(())
            }
            Action::Uncouple { vehicle, end } => {
                let vehicle = self.standing(*vehicle)?;
                let other = self.rail.vehicles.joined(vehicle, *end, Couplings::COUPLER);
                self.rail.vehicles.uncouple(vehicle, *end)?;
                self.look_over(vehicle, rsz_ai::Orders::DISCONNECT);
                if let Some(other) = other {
                    self.look_over(other.vehicle, rsz_ai::Orders::DISCONNECT);
                }
                Ok(())
            }
            Action::Disconnect { vehicle, end, what } => self.disconnect(*vehicle, *end, *what),
            Action::Adapter { vehicle, end, attach } => {
                let vehicle = self.standing(*vehicle)?;
                if *attach {
                    self.rail.vehicles.attach_adapter(vehicle, *end, false)?;
                } else {
                    self.rail.vehicles.remove_adapter(vehicle, *end)?;
                }
                Ok(())
            }
            Action::HandBrake { vehicle, notches } => {
                let vehicle = self.own(*vehicle)?;
                let speed = i32::from((*notches).clamp(-MOST_NOTCHES, MOST_NOTCHES)).abs();
                self.command(
                    vehicle,
                    if *notches > 0 {
                        VehicleCommand::IncManualBrakeLevel { speed }
                    } else {
                        VehicleCommand::DecManualBrakeLevel { speed }
                    },
                )
            }
            Action::Releaser { vehicle, pull } => {
                let vehicle = self.own(*vehicle)?;
                self.command(vehicle, VehicleCommand::BrakeReleaser { on: *pull })
            }
            Action::CutOutBrake { vehicle, out } => {
                let vehicle = self.own(*vehicle)?;
                let order = VehicleCommand::CutOutBrake {
                    on: *out,
                    by_inspector: false,
                };
                self.command(vehicle, order)
            }
            Action::BrakeSetting { vehicle, setting } => {
                let vehicle = self.standing(*vehicle)?;
                self.command(vehicle, VehicleCommand::BrakeDelaySwitch { setting: *setting })
            }
            Action::Lamps { vehicle, end, lamps } => {
                let vehicle = self.own(*vehicle)?;
                self.command(
                    vehicle,
                    VehicleCommand::SetLitLights {
                        end: *end,
                        lamps: *lamps,
                    },
                )
            }
            Action::AlarmChain { vehicle, pull } => {
                let vehicle = self.own(*vehicle)?;
                self.command(vehicle, VehicleCommand::AlarmChainSwitch { on: *pull })
            }
            Action::Switch { track, path } => self.throw_switch(*track, *path),
            Action::MendSwitch(track) => {
                if !self.rail.network.state(*track).run_through {
                    return Err(Refusal::NothingToDo);
                }
                self.rail.network.mend(*track);
                Ok(())
            }
            Action::Click { model, shift } => {
                self.events.click(&mut self.rail, *model, *shift);
                self.settle_events();
                Ok(())
            }
            Action::Disconnector { index } => {
                let lever = self.disconnector(*index as usize).ok_or(Refusal::NoSuchThing)?;
                let (name, before, effect) = (lever.name.to_owned(), lever.state, lever.effect());
                self.rail.objects.worked(&name, before);
                self.rail.apply(effect);
                Ok(())
            }
            Action::Keys { keys, shift } => {
                let known = self.folk.player_mut(player).ok_or(Refusal::NoPlayer)?;
                known.keys = (keys.iter().copied().take(MOST_KEYS).collect(), *shift);
                Ok(())
            }
            Action::Event(event) => {
                if self.content.program.event_name(*event).is_none() {
                    return Err(Refusal::NoSuchThing);
                }
                if self.is_against_routes(*event) {
                    return Err(Refusal::Locked);
                }
                self.events.launch(&mut self.rail, *event, None);
                self.settle_events();
                Ok(())
            }
            Action::Order {
                vehicle,
                text,
                values,
            } => self.order_driver(*vehicle, text, *values),
            Action::Weather(command) => {
                if self.locks(command) {
                    return Err(Refusal::Locked);
                }
                if self.sky.is_of_session() {
                    self.rail.out.push(Happening::WeatherAsked((**command).clone()));
                    return Ok(());
                }
                self.sky.apply(command).map_err(|_| Refusal::Impossible)?;
                let environment = self.sky.environment();
                self.events.write_environment(&environment);
                Ok(())
            }
            Action::Spawn(text) => {
                let content = std::sync::Arc::clone(&self.content);
                let placed = placing::put_text(&content, &mut self.rail, &mut self.events, text)?;
                super::ladders::put(&mut self.ladders, &self.rail.vehicles, &content.files, placed);
                Ok(())
            }
            Action::Remove(vehicle) => {
                let vehicle = self.own(*vehicle)?;
                if self.has_people_at_desks(vehicle) {
                    return Err(Refusal::Taken);
                }
                placing::remove_train(&mut self.rail, vehicle)
            }
            Action::Move {
                vehicle,
                track,
                offset,
            } => {
                let vehicle = self.own(*vehicle)?;
                placing::move_train(&mut self.rail, vehicle, *track, *offset)
            }
            Action::Repair(vehicle) => {
                let vehicle = self.own(*vehicle)?;
                if self.rail.vehicles.repair_train(vehicle) {
                    Ok(())
                } else {
                    Err(Refusal::NothingToDo)
                }
            }
            Action::RadioStop(position) => {
                if !position.is_finite() {
                    return Err(Refusal::Impossible);
                }
                self.rail.radio_stop(&mut self.events, *position);
                Ok(())
            }
            Action::Power(share) => {
                let vehicle = self.desks.of_player(player).ok_or(Refusal::NoCab)?;
                let vehicle = self.own(vehicle)?;
                let position = share.clamp(0.0, 1.0);
                self.command(vehicle, VehicleCommand::SetEimicAnalog { position })
            }
            Action::Tend { vehicle, what } => self.tend(*vehicle, *what),
            Action::Route(order) => self.route(order),
            Action::Instruct(what) => self.instruct(what),
            Action::RepairCoupler { vehicle, end } => {
                let vehicle = self.own(*vehicle)?;
                self.command(vehicle, VehicleCommand::RepairCoupler { end: *end })
            }
            Action::Conduct { vehicle, what } => self.conduct(player, *vehicle, *what),
            Action::Faults { vehicle, faults } => {
                let vehicle = self.own(*vehicle)?;
                for (id, _) in placing::train_of(&self.rail, vehicle) {
                    match self.command(id, VehicleCommand::SetEquipmentFaults { faults: *faults }) {
                        // some of them may be so already
                        Ok(()) | Err(Refusal::NothingToDo) => {}
                        Err(why) => return Err(why),
                    }
                }
                Ok(())
            }
        }
    }

    /// The trains of a joint which was made or parted are looked over by their drivers, who bring the reversers and the lights of the
    /// vehicles in line after that work (`CheckVehicles` with `connect` or `disconnect`, as `couplingcommands.cpp` has it).
    fn look_over(&mut self, vehicle: VehicleId, work: rsz_ai::Orders) {
        for (id, _) in placing::train_of(&self.rail, vehicle) {
            if self
                .rail
                .drivers
                .get(id)
                .is_some_and(|driver| driver.flags.primary)
            {
                self.rail.with_drivers(&mut self.events, |drivers, around| {
                    drivers.look_over(around, id, work);
                });
            }
        }
    }

    fn has_people_at_desks(&self, vehicle: VehicleId) -> bool {
        self.desks
            .iter()
            .any(|(id, _)| self.rail.vehicles.same_train(id, vehicle))
    }

    /// A train another machine moves can't be coupled on to here.
    fn neighbour_is_own(&self, vehicle: VehicleId, end: End) -> Result<(), Refusal> {
        let body = self.rail.vehicles.fleet().vehicle(vehicle);
        let neighbour = body.and_then(|body| body.state.neighbours[end]);
        match neighbour {
            Some(neighbour) => self.own(neighbour.vehicle).map(drop),
            None => Err(Refusal::NobodyThere),
        }
    }

    fn take_cab(&mut self, player: PlayerId, vehicle: VehicleId, cab: u8) -> Result<(), Refusal> {
        let own = self.rail.vehicles.vehicle(vehicle).ok_or(Refusal::NoSuchThing)?;
        let kind = self
            .content
            .depot
            .of_stock(&own.stock)
            .ok_or(Refusal::NoSuchThing)?;
        if !desks::has_cab(&kind, cab) {
            return Err(Refusal::NoSuchThing);
        }
        self.desks
            .take(player, vehicle, cab, &kind, &mut self.rail, &mut self.events)
    }

    fn work_cab(
        &mut self,
        player: PlayerId,
        command: Command,
        phase: Phase,
        value: [f64; 2],
    ) -> Result<(), Refusal> {
        if let Some(seconds) = time_jump(command, value[0]) {
            return match phase {
                Phase::Release => Ok(()),
                Phase::Press | Phase::Repeat => self.jump_in_time(player, seconds),
            };
        }
        let input = CabInput {
            value,
            ..CabInput::new(command, phase)
        };
        let vehicle = self.desks.of_player(player);
        if phase != Phase::Repeat {
            self.records
                .command(player, vehicle, command.name(), phase == Phase::Press, value);
        }
        if let Some(vehicle) = vehicle {
            return self.desks.receive(player, vehicle, &input, &mut self.rail);
        }
        // on foot the keys for the couplers and the brakes work at the vehicle one stands beside
        let who = walker_of(player);
        let beside = match command {
            // eu07/maszyna GE#585; the reference turns that of whichever is nearest
            Command::ManualBrakeIncrease | Command::ManualBrakeDecrease => {
                self.nearest_to(who, |vehicle| self.is_of_others(player, vehicle))
            }
            _ => self.beside(who),
        };
        let action = beside.and_then(|(vehicle, end)| on_foot(command, vehicle, end));
        match action.filter(|_| phase == Phase::Press) {
            Some(action) => {
                self.may(player, &action)?;
                self.can_reach(player, &action)?;
                self.carry_out(player, &action)
            }
            None if phase == Phase::Press => Err(Refusal::NoCab),
            None => Ok(()),
        }
    }

    /// Moves the clock on, in the debug mode only. In a session the host does it for all.
    fn jump_in_time(&mut self, player: PlayerId, seconds: f64) -> Result<(), Refusal> {
        if !(self.rules.physics.debug || self.desks.settings.debug) {
            return Err(Refusal::NothingToDo);
        }
        if !(0.0..=LONGEST_JUMP).contains(&seconds) {
            return Err(Refusal::Impossible);
        }
        let (date, seconds) = self.sky.world().clock().later(seconds);
        let change = Action::Weather(Box::new(rsz_weather::Command::Clock { date, seconds }));
        self.may(player, &change)?;
        self.carry_out(player, &change)
    }

    /// The vehicle somebody on the ground stands nearest to, and its end nearer to them.
    pub fn beside(&self, who: WalkerId) -> Option<(VehicleId, End)> {
        self.nearest_to(who, |_| false)
    }

    /// Whether somebody else leads the train a vehicle is in. Whoever serves it as its conductor may work at it all the same.
    fn is_of_others(&self, player: PlayerId, vehicle: VehicleId) -> bool {
        let vehicles = &self.rail.vehicles;
        let leader = |id: VehicleId| {
            let own = vehicles.has_driver(id).then_some(id);
            vehicles.driver_in_charge(id).or(own)
        };
        let ours = self.desks.of_player(player).and_then(leader);
        let serves = self.conductor_of(vehicle).is_some_and(|own| own.player == player);
        !serves && is_other_train(leader(vehicle), ours)
    }

    /// The same without those which are passed over.
    fn nearest_to(&self, who: WalkerId, is_passed: impl Fn(VehicleId) -> bool) -> Option<(VehicleId, End)> {
        let feet = self.folk.feet(who)?;
        let near = self.folk.world().vehicles().filter_map(|(id, vehicle)| {
            if is_passed(id) {
                return None;
            }
            let local = vehicle.motion().pose.to_local(feet);
            let half = 0.5 * self.rail.vehicles.vehicle(id)?.stock.definition.length();
            let along = (local.z.abs() - half).max(0.0);
            let away = local.x.hypot(along);
            let end = if local.z >= 0.0 { End::Front } else { End::Rear };
            Some((away, id, end))
        });
        let nearest = near.min_by(|one, other| one.0.total_cmp(&other.0))?;
        (nearest.0 < 5.0).then_some((nearest.1, nearest.2))
    }

    fn use_door(&mut self, vehicle: VehicleId, opening: u16, open: bool) -> Result<(), Refusal> {
        let known = self.folk.world().vehicle(vehicle).ok_or(Refusal::NoSuchThing)?;
        let door = known
            .walk()
            .openings
            .get(usize::from(opening))
            .ok_or(Refusal::NoSuchThing)?;
        match door.kind {
            OpeningKind::Manual => {
                self.folk.doors.set(vehicle, opening, open);
                Ok(())
            }
            OpeningKind::Side(side) => {
                let vehicle = self.own(vehicle)?;
                let side = physical(side);
                let doors = self.rail.vehicles.doors(vehicle, side);
                if (doors.openness > 0.5) == open {
                    return Err(Refusal::NothingToDo);
                }
                if open && !doors.permitted {
                    return Err(Refusal::Locked);
                }
                let order = VehicleCommand::OperateDoors {
                    side,
                    open,
                    scope: Scope::Local,
                };
                self.command(vehicle, order).map_err(|_| Refusal::Locked)
            }
            OpeningKind::Interior | OpeningKind::Gangway(_) => Err(Refusal::NothingToDo),
        }
    }

    fn disconnect(&mut self, vehicle: VehicleId, end: End, what: Couplings) -> Result<(), Refusal> {
        let vehicle = self.standing(vehicle)?;
        let body = self
            .rail
            .vehicles
            .fleet()
            .vehicle(vehicle)
            .ok_or(Refusal::NoSuchThing)?;
        let coupler = &body.state.couplers[end];
        let other = coupler
            .coupled
            .filter(|_| coupler.couplings.0 != 0)
            .ok_or(Refusal::NobodyThere)?;
        let single = [
            Couplings::BRAKE_HOSE,
            Couplings::MAIN_HOSE,
            Couplings::CONTROL,
            Couplings::GANGWAY,
            Couplings::HEATING,
            Couplings::HIGH_VOLTAGE,
        ];
        if !single.contains(&what) || !coupler.couplings.has(what) {
            return Err(Refusal::NothingToDo);
        }
        if coupler.couplings.has(Couplings::PERMANENT) {
            return Err(Refusal::Permanent);
        }
        self.own(other.vehicle)?;
        let left = Couplings(coupler.couplings.0 & !what.0);
        let order = VehicleCommand::Attach {
            end,
            other: other.vehicle,
            other_end: other.end,
            couplings: left,
            enforce: true,
            audible: true,
        };
        // the two are joined anew by what is left; the coupler itself holds meanwhile
        self.command(vehicle, order)
    }

    fn throw_switch(&mut self, track: rsz_core::TrackId, path: u8) -> Result<(), Refusal> {
        let known = self.rail.network.track(track).ok_or(Refusal::NoSuchThing)?;
        if known.kind != rsz_scenery::TrackKind::Switch || path > 1 {
            return Err(Refusal::NothingToDo);
        }
        let state = self.rail.network.state(track);
        if !state.vehicles.is_empty() {
            return Err(Refusal::Occupied);
        }
        if state.set == path {
            return Err(Refusal::NothingToDo);
        }
        if self.dispatch.holds(track).is_some() {
            return Err(Refusal::Locked);
        }
        self.rail.throw(track, path.into(), None, None);
        self.settle_events();
        if self.rail.network.state(track).set == path {
            Ok(())
        } else {
            Err(Refusal::Damaged)
        }
    }

    fn order_driver(&mut self, vehicle: VehicleId, text: &str, values: [f64; 2]) -> Result<(), Refusal> {
        if text.len() > MOST_ORDER_TEXT || values.iter().any(|value| !value.is_finite()) {
            return Err(Refusal::Impossible);
        }
        let vehicle = self.own(vehicle)?;
        let position = self
            .rail
            .vehicles
            .vehicle(vehicle)
            .map(|vehicle| vehicle.state.frame.position)
            .unwrap_or_default();
        let command = Contents::new(text, values);
        self.rail
            .command_driver(&mut self.events, vehicle, &command, position);
        self.settle_events();
        Ok(())
    }

    /// Whether a player has a right.
    pub fn has_right(&self, player: PlayerId, right: Right) -> bool {
        self.folk
            .player(player)
            .is_some_and(|player| player.rights.has(right))
    }
}

/// Whether a vehicle is of a train another driver leads (`vehicle_owner::IsOtherTrain`). One nobody leads is of nobody's.
fn is_other_train(theirs: Option<VehicleId>, ours: Option<VehicleId>) -> bool {
    theirs.is_some() && theirs != ours
}

/// What a key for a cab does for somebody who stands beside a vehicle.
pub(super) fn on_foot(command: Command, vehicle: VehicleId, end: End) -> Option<Action> {
    Some(match command {
        Command::NearestCarCouplingIncrease => Action::Couple { vehicle, end },
        Command::NearestCarCouplingDisconnect => Action::Uncouple { vehicle, end },
        Command::NearestCarCouplerAdapterAttach => Action::Adapter {
            vehicle,
            end,
            attach: true,
        },
        Command::NearestCarCouplerAdapterRemove => Action::Adapter {
            vehicle,
            end,
            attach: false,
        },
        Command::ManualBrakeIncrease => Action::HandBrake { vehicle, notches: 1 },
        Command::ManualBrakeDecrease => Action::HandBrake { vehicle, notches: -1 },
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
