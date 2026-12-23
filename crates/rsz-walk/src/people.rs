// SPDX-License-Identifier: MPL-2.0
//! Everybody on foot in a session, for the host.

use crate::body::Body;
use crate::crowd::Crowd;
use crate::person::{Mode, WalkAction, WalkEvent, WalkInput, Walker};
use crate::state::WalkState;
use crate::step::step;
use crate::world::{SeatRef, WalkWorld};
use rsz_core::{Frame, VehicleId, WalkerId};
use std::collections::{BTreeMap, BTreeSet};

/// Everybody on foot, moved together.
#[derive(Clone, Debug, Default)]
pub struct People {
    walkers: BTreeMap<WalkerId, Walker>,
    /// Those somebody else moves.
    guests: BTreeSet<WalkerId>,
    /// The body everybody has.
    pub body: Body,
}

impl People {
    /// Nobody yet, who will all have this body.
    pub fn new(body: Body) -> Self {
        Self {
            walkers: BTreeMap::new(),
            guests: BTreeSet::new(),
            body,
        }
    }

    /// Adds somebody, or puts a new state in place of the old one.
    pub fn insert(&mut self, id: WalkerId, walker: Walker) {
        self.guests.remove(&id);
        self.walkers.insert(id, walker);
    }

    /// Adds or moves somebody whose own computer decides about them. [`Self::step`] leaves them where they are, but the others
    /// walk around them. Returns `false`, and changes nothing, when they claim a seat somebody else has.
    pub fn set_guest(&mut self, id: WalkerId, state: &WalkState) -> bool {
        let walker = Walker::from_state(state, &self.body);
        let taken = walker
            .seat()
            .is_some_and(|s| self.iter().any(|(who, w)| who != id && w.seat() == Some(s)));
        if !taken {
            self.walkers.insert(id, walker);
            self.guests.insert(id);
        }
        !taken
    }

    /// Takes somebody away.
    pub fn remove(&mut self, id: WalkerId) -> Option<Walker> {
        self.guests.remove(&id);
        self.walkers.remove(&id)
    }

    /// Somebody, or `None` when they aren't there.
    pub fn get(&self, id: WalkerId) -> Option<&Walker> {
        self.walkers.get(&id)
    }

    /// The same to change them, as when they are put elsewhere.
    pub fn get_mut(&mut self, id: WalkerId) -> Option<&mut Walker> {
        self.walkers.get_mut(&id)
    }

    /// Everybody, by their numbers.
    pub fn iter(&self) -> impl Iterator<Item = (WalkerId, &Walker)> {
        self.walkers.iter().map(|(id, w)| (*id, w))
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.walkers.len()
    }

    /// Whether there is nobody.
    pub fn is_empty(&self) -> bool {
        self.walkers.is_empty()
    }

    /// Where everybody is now.
    pub fn crowd(&self, world: &WalkWorld) -> Crowd {
        Crowd::new(world, self.iter())
    }

    /// Moves everybody by `dt` seconds. Whoever has no input stands still. The result doesn't depend on any order, except that
    /// of two people who take the same seat in the same step the one with the lower number gets it.
    pub fn step(
        &mut self,
        inputs: &BTreeMap<WalkerId, WalkInput>,
        dt: f64,
        world: &WalkWorld,
    ) -> Vec<(WalkerId, WalkEvent)> {
        let crowd = self.crowd(world);
        let mut taken: BTreeSet<SeatRef> = BTreeSet::new();
        let mut events = Vec::new();
        for (id, w) in &mut self.walkers {
            if self.guests.contains(id) {
                continue;
            }
            let mut input = inputs.get(id).copied().unwrap_or_default();
            if let Some(WalkAction::Sit(seat)) = input.action
                && taken.contains(&seat)
            {
                input.action = None;
            }
            let s = step(w, &input, dt, world, &crowd, *id, &self.body);
            if w.seat().is_none()
                && let Some(seat) = s.walker.seat()
            {
                taken.insert(seat);
            }
            *w = s.walker;
            events.extend(s.events.into_iter().map(|e| (*id, e)));
        }
        events
    }

    /// Puts the people of a vehicle into the world, where they are and as fast as they are. Call it before the vehicle is taken
    /// away; whoever sat or held on falls.
    pub fn leave_vehicle(&mut self, vehicle: VehicleId, world: &WalkWorld) {
        for w in self.walkers.values_mut() {
            if w.frame == Frame::Vehicle(vehicle) && w.change_frame(Frame::World, world) {
                w.mode = Mode::Air;
            }
        }
    }
}
