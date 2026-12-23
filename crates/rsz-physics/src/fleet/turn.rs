// SPDX-License-Identifier: MPL-2.0
//! What a function of the step gets: its vehicle, and the ones it may look at and act on.

use std::cmp::Ordering;

use rsz_core::{End, VehicleId};

use crate::couplers::state::CouplerState;
use crate::definition::VehicleDefinition;
use crate::event::{Event, Message, MessageKind, VehicleSound};
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::vehicle::Vehicle;

/// The turn of one vehicle.
///
/// The original gives every function `this` with pointers to the neighbours. A turn has the vehicle by [`Turn::state_mut`]
/// and the others of its group, the vehicles it is coupled with or stands next to and theirs in turn, by their ids. The
/// functions of the step are called for one vehicle after another in the order of their ids, as the original goes through
/// its table: a vehicle sees those before it as this step left them, and those after it as the step before did. The numbers
/// of the original depend on that, so [`Turn::coupled`] shows the neighbour as it is right now and keeps no copy.
pub struct Turn<'t, 'v> {
    /// The group, by the order of the ids.
    vehicles: &'t mut [&'v mut Vehicle],
    /// Which of them has the turn.
    me: usize,
    settings: &'t Settings,
    /// How many vehicles the turn was passed on by, for the commands.
    depth: u32,
}

/// The own definition, state and the settings at once, for a function which only works on its own vehicle.
pub struct Own<'a> {
    /// The definition.
    pub definition: &'a VehicleDefinition,
    /// The state.
    pub state: &'a mut VehicleState,
    /// The settings.
    pub settings: &'a Settings,
}

/// Another vehicle as it is now, seen from the end which is joined with this one. What a neighbour is told is written by
/// [`Turn::on`], so that every write to another vehicle can be found by that name.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    /// Its definition.
    pub definition: &'a VehicleDefinition,
    /// Its state.
    pub state: &'a VehicleState,
    /// Who it is.
    pub id: VehicleId,
    /// The end of it which faces this vehicle.
    pub end: End,
}

impl<'a> Shown<'a> {
    /// The coupler which faces this vehicle.
    pub fn coupler(&self) -> &'a CouplerState {
        &self.state.couplers[self.end]
    }

    /// The coupler at its far end.
    pub fn far_coupler(&self) -> &'a CouplerState {
        &self.state.couplers[self.end.other()]
    }
}

/// Where the vehicle of an id is in a group sorted by them. A train put down in one go has its vehicles side by side there, so
/// it is looked for as far from the one at `near` as its id is, before the whole group is searched.
pub(crate) fn place_of(vehicles: &[&mut Vehicle], near: usize, id: VehicleId) -> Option<usize> {
    let here = vehicles.get(near)?.id().index();
    let place = (near + id.index()).wrapping_sub(here);
    if vehicles.get(place).is_some_and(|vehicle| vehicle.id() == id) {
        return Some(place);
    }
    vehicles.binary_search_by(|vehicle| vehicle.id().cmp(&id)).ok()
}

impl<'t, 'v> Turn<'t, 'v> {
    /// The turn of the vehicle at a place of its group.
    pub(crate) fn new(vehicles: &'t mut [&'v mut Vehicle], me: usize, settings: &'t Settings) -> Self {
        debug_assert!(me < vehicles.len());
        Self {
            vehicles,
            me,
            settings,
            depth: 0,
        }
    }

    /// The settings of the simulation.
    pub fn settings(&self) -> &'t Settings {
        self.settings
    }

    /// Whose turn it is.
    pub fn id(&self) -> VehicleId {
        self.vehicle().id()
    }

    /// The vehicle whose turn it is.
    pub fn vehicle(&self) -> &Vehicle {
        self.vehicles[self.me]
    }

    /// Its definition.
    pub fn definition(&self) -> &VehicleDefinition {
        self.vehicle().definition()
    }

    /// Its state.
    pub fn state(&self) -> &VehicleState {
        &self.vehicle().state
    }

    /// Its state, to change it.
    pub fn state_mut(&mut self) -> &mut VehicleState {
        &mut self.vehicles[self.me].state
    }

    /// Its definition and its state at once.
    pub fn own(&mut self) -> Own<'_> {
        let (definition, state) = self.vehicles[self.me].parts();
        Own {
            definition,
            state,
            settings: self.settings,
        }
    }

    /// How many vehicles this turn was passed on by.
    pub fn depth(&self) -> u32 {
        self.depth
    }

    /// The whole group in the order of the ids, this vehicle among them: for the hoses, which are reckoned for all at once.
    pub fn group_mut(&mut self) -> &mut [&'v mut Vehicle] {
        self.vehicles
    }

    /// Another vehicle of the group, or this one. None for one which isn't in it, such as a removed one.
    pub fn other(&self, id: VehicleId) -> Option<&Vehicle> {
        place_of(self.vehicles, self.me, id).map(|place| &*self.vehicles[place])
    }

    /// The vehicle joined with an end, as it is now (`Couplers[end].Connected`). Also one which only stands against it,
    /// with no coupling: see [`CouplerState::couplings`].
    pub fn coupled(&self, end: End) -> Option<Shown<'_>> {
        let coupled = self.state().couplers[end].coupled?;
        let other = self.other(coupled.vehicle)?;
        Some(Shown {
            definition: other.definition(),
            state: &other.state,
            id: other.id(),
            end: coupled.end,
        })
    }

    /// The vehicle nearest to an end, coupled or not, as it is now (`Neighbours[end].vehicle`).
    pub fn neighbour(&self, end: End) -> Option<Shown<'_>> {
        let neighbour = self.state().neighbours[end].as_ref()?;
        let other = self.other(neighbour.vehicle)?;
        Some(Shown {
            definition: other.definition(),
            state: &other.state,
            id: other.id(),
            end: neighbour.end,
        })
    }

    /// Gives the turn to another vehicle of the group for the time of a function: how the original calls a method of a
    /// neighbour. None, with the function not called, for a vehicle which isn't in the group.
    pub fn on<R>(&mut self, id: VehicleId, work: impl FnOnce(&mut Turn<'_, 'v>) -> R) -> Option<R> {
        let me = place_of(self.vehicles, self.me, id)?;
        let mut turn = Turn {
            vehicles: &mut *self.vehicles,
            me,
            settings: self.settings,
            depth: self.depth.saturating_add(1),
        };
        Some(work(&mut turn))
    }

    /// This vehicle and another one, both to be changed. None for a vehicle which isn't in the group, or this one itself.
    pub fn pair(&mut self, id: VehicleId) -> Option<(&mut Vehicle, &mut Vehicle)> {
        let place = place_of(self.vehicles, self.me, id)?;
        match place.cmp(&self.me) {
            Ordering::Equal => None,
            Ordering::Less => {
                let (low, high) = self.vehicles.split_at_mut(self.me);
                Some((&mut *high[0], &mut *low[place]))
            }
            Ordering::Greater => {
                let (low, high) = self.vehicles.split_at_mut(place);
                Some((&mut *low[self.me], &mut *high[0]))
            }
        }
    }

    /// Tells the rest of the program that something happened to this vehicle.
    pub fn emit(&mut self, event: Event) {
        self.state_mut().outbox.emit(event);
    }

    /// Asks for a sound of this vehicle.
    pub fn sound(&mut self, sound: VehicleSound) {
        self.emit(Event::Sound { sound, loud: false });
    }

    /// A text for the player or the log, by its key.
    pub fn message(
        &mut self,
        kind: MessageKind,
        key: &'static str,
        numbers: &[f64],
        other: Option<VehicleId>,
    ) {
        self.message_because(kind, key, numbers, other, "");
    }

    /// The same with the words of whoever caused it, of which 200 letters are kept: they may come over the network.
    pub fn message_because(
        &mut self,
        kind: MessageKind,
        key: &'static str,
        numbers: &[f64],
        other: Option<VehicleId>,
        why: &str,
    ) {
        self.emit(Event::Message(Message {
            kind,
            key: key.into(),
            numbers: numbers.to_vec(),
            other,
            why: why.chars().take(200).collect(),
        }));
    }

    /// Notes that a part of the original which isn't written yet was asked for, by its C++ file and function.
    pub fn unported(&mut self, part: &'static str) {
        self.state_mut().outbox.unported(part);
    }

    /// A number from 0 up to 1 (`Random()`).
    pub fn random(&mut self) -> f64 {
        self.state_mut().rng.unit()
    }

    /// A number between two (`Random(low, high)`).
    pub fn random_between(&mut self, low: f64, high: f64) -> f64 {
        self.state_mut().rng.range(low, high)
    }

    /// Whether something fails now: the more a value is above its threshold the likelier it is (`FuzzyLogic`). Never with
    /// [`Settings::debug`], and then no dice are thrown.
    pub fn chance(&mut self, value: f64, threshold: f64, probability: f64) -> bool {
        value > threshold && !self.settings.debug && self.random() < probability * threshold / value
    }

    /// [`Turn::chance`], which the debug mode doesn't switch off (`FuzzyLogicAI`).
    pub fn chance_always(&mut self, value: f64, threshold: f64, probability: f64) -> bool {
        value > threshold && self.random() < probability * threshold / value
    }
}
