// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp, scene/nodeends.h
//! Throwing switches, turning turntables, and the vehicles on the tracks.

use rsz_core::{TrackId, VehicleId};
use rsz_scenery::{TrackKind, Way};

use crate::effect::Effect;
use crate::fork::{RunThroughRules, runs_through};
use crate::network::Network;
use crate::state::Turn;

/// What came of an event which throws a track over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thrown {
    /// It is done, or under way.
    Done,
    /// The track can't be thrown over: it is a road, or there is no such track.
    NotASwitch,
    /// The switch was run through, and stays as it is until it is mended.
    Refused,
}

impl Network {
    /// Throws a track over, as the event `switch` does. A switch goes to the path `state` (0 or 1), its blades at `speed` m/s
    /// (kept if not above 0) with the second one going on for `delay` metres (kept if below 0). A turntable is locked with 0,
    /// which joins it to the tracks it stands at, and released with 1. A plain track of a railway is a derailer: 1 derails.
    pub fn throw(
        &mut self,
        track: TrackId,
        state: i32,
        speed: f32,
        delay: f32,
        effects: &mut Vec<Effect>,
    ) -> Thrown {
        let index = track.index();
        let Some(owner) = self.tracks.get(index) else {
            return Thrown::NotASwitch;
        };
        let one = state & 1;
        match owner.kind {
            TrackKind::Switch => {
                let blades = &mut self.live[index].blades;
                if speed > 0.0 {
                    blades.speed = speed;
                }
                if delay >= 0.0 {
                    blades.delay = delay;
                }
                self.set_path(index, one as u8);
            }
            TrackKind::Table if state != 0 => self.release(index),
            TrackKind::Table => self.lock(index, effects),
            // the roads over a crossing are always there, all of them
            TrackKind::Cross => {}
            TrackKind::Plain if owner.way == Way::Rail && !owner.portal && !owner.made => {
                let damage = &mut self.live[index].damage;
                *damage = (*damage & 127) + 128 * one;
            }
            TrackKind::Plain => return Thrown::NotASwitch,
        }
        Thrown::Done
    }

    /// The same, unless the switch was run through and the rules keep it out of use until it is mended.
    pub fn throw_by(
        &mut self,
        track: TrackId,
        state: i32,
        speed: f32,
        delay: f32,
        rules: &RunThroughRules,
        effects: &mut Vec<Effect>,
    ) -> Thrown {
        let known = self.state(track);
        if known.run_through && (state & 1) as u8 != known.set && rules.refuses_throws {
            return Thrown::Refused;
        }
        self.throw(track, state, speed, delay, effects)
    }

    /// Mends a switch which was run through.
    pub fn mend(&mut self, track: TrackId) {
        if let Some(state) = self.live.get_mut(track.index()) {
            state.run_through = false;
        }
    }

    fn set_path(&mut self, index: usize, path: u8) {
        let state = &mut self.live[index];
        state.set = path;
        state.blades.throw(path);
        state.velocity = f64::from(self.tracks[index].speeds.path_limit(path));
        self.moving.insert(index as u32);
        self.alter(index);
    }

    /// A vehicle came onto a switch from behind, along a path: the switch is thrown over if it was set to the other one.
    pub(crate) fn trail(
        &mut self,
        index: usize,
        path: u8,
        vehicle: VehicleId,
        rail_speed: Option<f64>,
        effects: &mut Vec<Effect>,
    ) {
        let set = self.live[index].set;
        if path == set {
            return;
        }
        let track = TrackId::from(index);
        let owner = &self.tracks[index];
        let damaged =
            owner.way == Way::Rail && rail_speed.is_some_and(|speed| speed > 0.01) && runs_through(path, set);
        effects.extend(owner.forced[usize::from(path & 1)].map(|event| Effect::Event {
            event,
            vehicle: Some(vehicle),
            behind: None,
        }));
        // if it isn't thrown over here, every vehicle sets the event off again
        let movable_nose = owner.switch.movable_nose;
        self.set_path(index, path & 1);
        if movable_nose {
            // the wheels can't push the nose of the frog over
            effects.push(Effect::Derailed { track, vehicle });
        }
        if damaged {
            self.live[index].run_through = true;
            effects.push(Effect::RunThrough { track, vehicle });
        }
    }

    /// Unlocks a turntable: it is joined to nothing until it is locked again.
    fn release(&mut self, index: usize) {
        let own = TrackId::from(index);
        for end in 0..2 {
            let Some(link) = self.live[index].links[0][end].take() else {
                continue;
            };
            let Some(theirs) = self.live.get_mut(link.track.index()) else {
                continue;
            };
            // the original leaves the link in place at a switch, whose paths have links of their own
            for path in &mut theirs.links {
                let slot = &mut path[usize::from(link.end & 1)];
                if slot.is_some_and(|slot| slot.track == own) {
                    *slot = None;
                }
            }
        }
        let state = &mut self.live[index];
        state.velocity = 0.0;
        state.set = 1;
        self.relink_uneven();
    }

    /// Locks it, and joins it to the tracks it stands at.
    fn lock(&mut self, index: usize, effects: &mut Vec<Effect>) {
        // the original joins it only to plain tracks here, and leaves a switch it was joined to at the start out
        self.join_ends(index);
        let links = self.live[index].links[0];
        if links.iter().any(Option::is_some) {
            self.live[index].velocity = 6.0;
            for link in links.into_iter().flatten() {
                // a 0 lets a driver stop on the turntable; now the way is free
                if self.state(link.track).velocity == 0.0 {
                    self.set_velocity(link.track, 6.0);
                }
            }
            let joined = self.tracks[index].table.and_then(|table| table.joined);
            effects.extend(joined.map(|event| Effect::Event {
                event,
                vehicle: None,
                behind: None,
            }));
        }
        self.live[index].set = 0;
        self.share_joints(index);
        for link in links.into_iter().flatten() {
            self.share_joints(link.track.index());
        }
        self.relink_uneven();
    }

    /// Turns a released turntable with its model: `angle` is that of the model with that of its moving part, degrees, and
    /// `shift` how far the moving part has moved. What stands on it has to be placed again, see [`Effect::Moved`].
    pub fn turn(&mut self, track: TrackId, turn: Turn, effects: &mut Vec<Effect>) {
        let index = track.index();
        let turns = (self.tracks.get(index))
            .and_then(|track| track.table)
            .is_some_and(|table| table.model.is_some());
        if turns && self.live[index].set != 0 && self.live[index].turn != Some(turn) {
            self.live[index].turn = Some(turn);
            self.relay(index);
            effects.push(Effect::Moved { track });
        }
    }

    /// A vehicle comes onto a track. False: the track is a portal, and the vehicle leaves the simulation.
    pub(crate) fn arrive(
        &mut self,
        index: usize,
        vehicle: VehicleId,
        train: &Train,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let owner = &self.tracks[index];
        if owner.portal {
            return false;
        }
        if self.live[index].vehicles.is_empty() {
            self.heat_enters(index, train);
        }
        self.live[index].vehicles.push(vehicle);
        if train.pantographs {
            effects.push(Effect::Overhead {
                vehicle,
                value: self.tracks[index].overhead,
            });
        }
        true
    }

    /// A vehicle leaves a track. False: it wasn't there.
    pub(crate) fn depart(&mut self, index: usize, vehicle: VehicleId) -> bool {
        let vehicles = &mut self.live[index].vehicles;
        let Some(place) = vehicles.iter().position(|other| *other == vehicle) else {
            return false;
        };
        vehicles.remove(place);
        self.heat_leaves(index);
        true
    }

    /// Puts a vehicle which is placed on a track among those standing there. False: the track is a portal.
    pub fn add_vehicle(
        &mut self,
        track: TrackId,
        vehicle: VehicleId,
        train: &Train,
        effects: &mut Vec<Effect>,
    ) -> bool {
        track.index() < self.tracks.len() && self.arrive(track.index(), vehicle, train, effects)
    }

    /// Takes a vehicle off a track, as it is taken out of the simulation. False: it wasn't there.
    pub fn remove_vehicle(&mut self, track: TrackId, vehicle: VehicleId) -> bool {
        track.index() < self.tracks.len() && self.depart(track.index(), vehicle)
    }
}

/// What a track wants to know of a vehicle which comes onto it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Train {
    /// Its speed, km/h, without a sign.
    pub speed_kmh: f64,
    /// Its brakes are on: more than 0.5 bar in a cylinder.
    pub braking: bool,
    /// It has pantographs.
    pub pantographs: bool,
}
