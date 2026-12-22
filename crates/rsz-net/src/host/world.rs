// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0): network/host_session.cpp (changes, orders, commands)
//! What changes in the world, who may change it, and who works which control.

use super::*;

/// Controls somebody holds at the same time, at most: they have two hands and a few feet.
const MOST_HELD_CONTROLS: usize = 8;
/// Couplers of two trains are taken to touch if the trains are this much further apart than they are long, m.
const COUPLING_SPARE: f64 = 50.0;

impl HostSession {
    // --- from the game of the host -----------------------------------------------------------------------------------

    /// All the vehicles of the scenery. Once, before anybody comes in; later changes go with `publish()`.
    pub fn set_fleet(&mut self, vehicles: Vec<FleetVehicle>) {
        self.fleet.replace(vehicles);
        let known: Vec<FleetVehicle> = self.fleet.iter().cloned().collect();
        for message in super::joining::fleet_messages(&known) {
            self.broadcast(&message, None);
        }
        self.fleet_changed();
    }

    /// Something has changed in the world by the simulation of this machine: everybody is told. False if it can't be: a coupling
    /// which doesn't fit, or something of a vehicle which another machine simulates.
    pub fn publish(&mut self, change: WorldChange) -> bool {
        if let Err(error) = change.check() {
            tracing::error!(%error, "a change of the world isn't published");
            return false;
        }
        match &change {
            WorldChange::Vehicle { vehicle, .. } | WorldChange::OffTrack { vehicle, .. } => {
                if self.fleet.get(*vehicle).is_none() || self.simulator(*vehicle) != HOST {
                    return false;
                }
            }
            WorldChange::Coupling(coupling) => {
                let other = match coupling {
                    CouplingChange::Joined { with, .. } => self.simulator(with.other),
                    CouplingChange::Parted { .. } => HOST,
                };
                let own = self.simulator(coupling.vehicle()) == HOST || other == HOST;
                if !own || !self.fleet.couple(coupling) {
                    return false;
                }
            }
            WorldChange::Added { vehicle, .. } => self.fleet.extend([vehicle.clone()]),
            WorldChange::Removed { vehicle } => {
                if !self.fleet.remove(*vehicle) {
                    return false;
                }
            }
            WorldChange::Weather(weather) => {
                self.weather = *weather;
                self.publish_state();
                return true;
            }
            WorldChange::Clock(clock) => {
                self.set_clock(clock.speed, clock.paused, Some(clock.calendar_ms));
                return true;
            }
            _ => {}
        }
        let changes_trains = matches!(
            change,
            WorldChange::Coupling(_) | WorldChange::Added { .. } | WorldChange::Removed { .. }
        );
        self.broadcast(&HostMessage::Change { by: HOST, change }, None);
        if changes_trains {
            self.fleet_changed();
        }
        true
    }

    /// How fast the time goes from now on, and what the clock of the scenery shows if it's to be set.
    pub fn set_clock(&mut self, speed: f64, paused: bool, calendar_ms: Option<i64>) {
        let speed = if speed.is_finite() {
            speed.clamp(0.0, WorldClock::MAX_SPEED)
        } else {
            1.0
        };
        let mut clock = self.world.changed(self.clock.time(), speed, paused);
        clock.calendar_ms = calendar_ms.unwrap_or(clock.calendar_ms);
        if clock.is_sound() {
            self.world = clock;
        }
        self.publish_state();
    }

    /// After a change of the vehicles or of what is coupled to what.
    fn fleet_changed(&mut self) {
        for seat in self.crew.drop_homeless(&self.fleet) {
            self.release_controls(seat.player);
        }
        self.board.follow(&self.fleet);
        self.replicas.follow(&self.fleet, self.world_time());
        self.settle_simulators();
    }

    // --- from the players --------------------------------------------------------------------------------------------

    pub(super) fn on_change(&mut self, player: PlayerId, change: WorldChange) {
        match &change {
            WorldChange::Vehicle { vehicle, .. } | WorldChange::OffTrack { vehicle, .. } => {
                // right after the train has gone over to somebody else such a thing may still be on its way: no bad will
                if self.simulator(*vehicle) == player && self.within(player, |limits| &mut limits.changes) {
                    self.pass_on(player, change);
                }
            }
            WorldChange::Coupling(coupling) => {
                let coupling = *coupling;
                self.on_coupling(player, coupling);
            }
            _ => {
                if self.within(player, |limits| &mut limits.asked) && self.may_ask(player, &change) {
                    self.events.add(HostEvent::Asked { by: player, change });
                }
            }
        }
    }

    fn pass_on(&mut self, player: PlayerId, change: WorldChange) {
        // what is coupled to what has to be entered everywhere in the same order, so it goes to the one who told it too
        let except = if matches!(change, WorldChange::Coupling(_)) {
            None
        } else {
            Some(player)
        };
        self.broadcast(
            &HostMessage::Change {
                by: player,
                change: change.clone(),
            },
            except,
        );
        self.events.add(HostEvent::Changed { by: player, change });
    }

    fn may_ask(&self, player: PlayerId, change: &WorldChange) -> bool {
        let needs = match change {
            WorldChange::Switch { .. } => Permission::Switches,
            WorldChange::Signal { .. } => Permission::Signals,
            WorldChange::MemCell { .. } => Permission::Events,
            WorldChange::Event { activator, .. } => {
                // what the own train sets off as it goes: a train which has just turned up from nowhere sets off nothing
                if let Some(vehicle) = activator
                    && self.simulator(*vehicle) == player
                    && self
                        .member(player)
                        .is_some_and(|member| !member.train_guard.is_doubted(self.now))
                {
                    return true;
                }
                Permission::Events
            }
            WorldChange::Weather(_) => Permission::Weather,
            WorldChange::Clock(_) => Permission::Time,
            WorldChange::Added { .. } => Permission::Spawn,
            WorldChange::Removed { vehicle } => {
                let is_used = self
                    .crew
                    .driver(&self.fleet, *vehicle)
                    .is_some_and(|seat| seat.player != player);
                if is_used {
                    return false;
                }
                Permission::Spawn
            }
            // only the simulation of the host knows what it is
            WorldChange::Other { .. } => return false,
            WorldChange::Vehicle { .. } | WorldChange::OffTrack { .. } | WorldChange::Coupling(_) => {
                return false;
            }
        };
        self.may(player, needs)
    }

    fn on_coupling(&mut self, player: PlayerId, change: CouplingChange) {
        if !self.within(player, |limits| &mut limits.couplings) {
            return;
        }
        let change = match change {
            // told from the other vehicle it's the same
            CouplingChange::Joined { vehicle, end, with } if self.simulator(vehicle) != player => {
                CouplingChange::Joined {
                    vehicle: with.other,
                    end: with.other_end,
                    with: crate::fleet::Coupling {
                        other: vehicle,
                        other_end: end,
                        flags: with.flags,
                    },
                }
            }
            other => other,
        };
        let allowed = self.simulator(change.vehicle()) == player
            && match change {
                CouplingChange::Joined { vehicle, end, with } => {
                    let known = self.fleet.get(vehicle).and_then(|known| known.ends[end]);
                    // another hose on what is coupled already
                    known.is_some_and(|on| (on.other, on.other_end) == (with.other, with.other_end))
                        || self.may_couple(player, vehicle, with.other)
                }
                CouplingChange::Parted { .. } => true,
            };
        if allowed && self.fleet.couple(&change) {
            self.pass_on(player, WorldChange::Coupling(change));
            self.fleet_changed();
            return;
        }
        // their machine has done it already: it's told how it really is
        if let Some(vehicle) = self.fleet.get(change.vehicle()) {
            let (id, end) = match change {
                CouplingChange::Joined { vehicle, end, .. } | CouplingChange::Parted { vehicle, end, .. } => {
                    (vehicle, end)
                }
            };
            let truth = match vehicle.ends[end] {
                Some(with) => CouplingChange::Joined {
                    vehicle: id,
                    end,
                    with,
                },
                None => CouplingChange::Parted {
                    vehicle: id,
                    end,
                    broken: false,
                },
            };
            self.send_to(
                player,
                HostMessage::Change {
                    by: HOST,
                    change: WorldChange::Coupling(truth),
                },
            );
        }
    }

    fn may_couple(&self, player: PlayerId, vehicle: VehicleId, other: VehicleId) -> bool {
        let Some(member) = self.member(player) else {
            return false;
        };
        let places = (
            self.board.place_of_vehicle(&self.fleet, vehicle),
            self.board.place_of_vehicle(&self.fleet, other),
        );
        // the places are those of one vehicle in each train, which may be the furthest one
        let reach = self.fleet.length(vehicle) + self.fleet.length(other) + COUPLING_SPARE;
        let (Some(own), Some(there)) = places else {
            return false;
        };
        if own.distance(there) > reach || member.train_guard.is_doubted(self.now) {
            return false;
        }
        // the older seat would have both trains then: nobody loses or gets one against their will
        match self.crew.driver(&self.fleet, other) {
            Some(seat) if seat.player != player => {
                (seat.open && !seat.absent) || member.permissions.has(Permission::Couple)
            }
            _ => true,
        }
    }

    // --- controls ----------------------------------------------------------------------------------------------------

    pub(super) fn operate(&mut self, player: PlayerId, operation: Operation) {
        if self.within(player, |limits| &mut limits.operations) {
            self.work(player, operation);
        }
    }

    /// The host's own player works a control of a train which another machine simulates.
    pub fn operate_as_host(&mut self, operation: Operation) {
        self.work(HOST, operation);
    }

    fn work(&mut self, player: PlayerId, operation: Operation) {
        let vehicle = operation.vehicle;
        if self.fleet.get(vehicle).is_none() {
            return;
        }
        let known = |held: &Operation| {
            (held.vehicle, held.place, held.control) == (vehicle, operation.place, operation.control)
        };
        let Some(member) = self.member_mut(player) else {
            return;
        };
        let was_held = member.held.iter().any(known);
        member.held.retain(|held| !known(held));
        let held = member.held.len();
        // whoever has a control in their hand may let it go wherever they are by now
        if !(was_held && operation.hold == Hold::End) {
            if !self.may_work(player, &operation) {
                return;
            }
            if operation.hold == Hold::Begin {
                if held >= MOST_HELD_CONTROLS {
                    return;
                }
                if let Some(member) = self.member_mut(player) {
                    member.held.push(operation);
                }
            }
        }
        self.pass_operation(player, operation);
    }

    fn may_work(&self, player: PlayerId, operation: &Operation) -> bool {
        let vehicle = operation.vehicle;
        let is_crew = self.crew.is_aboard(&self.fleet, player, vehicle);
        match operation.place {
            ControlPlace::Cab => is_crew,
            ControlPlace::Door => {
                is_crew || (self.may(player, Permission::Doors) && self.is_at(player, vehicle))
            }
            ControlPlace::Coupler => {
                is_crew || (self.may(player, Permission::Couple) && self.is_at(player, vehicle))
            }
            ControlPlace::Saloon => self.is_at(player, vehicle),
        }
    }

    fn pass_operation(&mut self, player: PlayerId, operation: Operation) {
        let simulator = self.simulator(operation.vehicle);
        if simulator == HOST {
            self.events.add(HostEvent::Operate {
                by: player,
                operation,
            });
        } else if simulator != player {
            self.send_to(
                simulator,
                HostMessage::Operate {
                    by: player,
                    operation,
                },
            );
        }
    }

    /// Lets go of whatever a player holds: they are gone, or not in the train any more.
    pub(super) fn release_controls(&mut self, player: PlayerId) {
        let held = self
            .member_mut(player)
            .map(|member| std::mem::take(&mut member.held))
            .unwrap_or_default();
        for operation in held {
            self.pass_operation(
                player,
                Operation {
                    hold: Hold::End,
                    value: 0.0,
                    ..operation
                },
            );
        }
    }
}
