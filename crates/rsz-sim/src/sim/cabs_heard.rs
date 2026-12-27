// SPDX-License-Identifier: MPL-2.0
//! The cabs which are only heard here: somebody works there, a person at another machine or the program, and whoever is near hears it
//! as whoever drives does. What follows from the state of the vehicle is worked out by a cab which goes along with it and changes
//! nothing; what only the desk of a person knows, the switches they turn and how their radio is set, their machine tells.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rsz_cab::{Cab, Crew, Cues, Lighting, Loop, SoundCue, SoundSource, Surroundings};
use rsz_core::VehicleId;
use rsz_vehicle_def::cab::{CabSound, FmRadio};
use serde::{Deserialize, Serialize};

use super::desks::{Desk, Desks, surroundings};
use super::railway::Railway;
use super::sky::Sky;
use crate::load::Content;

/// The most cabs which are listened to at a time: one is there where one is, and two trains may stand beside it.
pub const MOST_HEARD: usize = 3;
/// Desks are told of at once by no more machines than a session has.
#[cfg(feature = "net")]
const MOST_TOLD: usize = 64;

/// The broadcast receiver of a cab, as it is heard.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReceiverSet {
    /// How it sounds.
    pub is_wooden: bool,
    /// It is switched on.
    pub is_on: bool,
    /// 0 to 1.
    pub volume: f32,
    /// \[MHz\]
    pub frequency: f32,
}

impl ReceiverSet {
    /// What it sounds like.
    pub fn kind(&self) -> FmRadio {
        if self.is_wooden {
            FmRadio::Wooden
        } else {
            FmRadio::Cheap
        }
    }
}

/// What is heard at the desk of a person and doesn't follow from the state of the vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeskSound {
    /// The channel of the radio.
    pub channel: i32,
    /// Its volume, 0 to 1.
    pub volume: f32,
    /// The broadcast receiver, if there is one.
    pub receiver: Option<ReceiverSet>,
    /// The warning of the ETCS.
    pub etcs_warning: Option<Loop>,
}

impl DeskSound {
    /// At this desk.
    pub fn of(cab: &Cab) -> Self {
        let receiver = cab.receiver();
        Self {
            channel: cab.radio_channel(),
            volume: cab.radio_volume(),
            receiver: receiver.is_present.then(|| ReceiverSet {
                is_wooden: receiver.kind == FmRadio::Wooden,
                is_on: receiver.is_on,
                volume: receiver.volume,
                frequency: receiver.frequency(),
            }),
            etcs_warning: cab.noise().loops().get(&CabSound::EtcsWarning).copied(),
        }
    }

    /// Whether its numbers make sense.
    pub fn is_sound(&self) -> bool {
        let share = |value: f32| (0.0..=1.0).contains(&value);
        let receiver = self.receiver.is_none_or(|own| {
            share(own.volume)
                && (rsz_cab::Receiver::BAND_START..=rsz_cab::Receiver::BAND_END).contains(&own.frequency)
        });
        let warning = self
            .etcs_warning
            .is_none_or(|own| (0.0..=2.0).contains(&own.gain) && (0.0..=10.0).contains(&own.pitch));
        share(self.volume) && receiver && warning
    }
}

/// Whether a sound of a desk is told to the other machines: those of lamps and relays follow from the state of the vehicle.
pub fn is_told(cue: &SoundCue) -> bool {
    matches!(cue.source, SoundSource::Gauge(..) | SoundSource::Cab(_))
}

/// What a machine told of a desk.
#[derive(Clone, Debug)]
struct Told {
    sound: DeskSound,
    cues: Cues,
}

/// A cab which goes along to be heard.
struct Listened {
    cab: Cab,
    place: u8,
    /// How far the vehicle had gone \[m\].
    travelled: f64,
}

/// A cab with somebody at its desk, as it is heard here.
pub struct CabHeard<'a> {
    /// Its sounds which follow from the vehicle, and all their definitions.
    pub cab: &'a Cab,
    /// Its number: 1 the front one, 2 the rear one, 0 the one between them.
    pub place: u8,
    /// How its radio and its receiver are set.
    pub sound: DeskSound,
    told: Option<&'a Cues>,
}

impl CabHeard<'_> {
    /// How many sounds were started here and told of, for [`CabHeard::cues_since`].
    pub fn cues(&self) -> [u64; 2] {
        [
            self.cab.noise().cues().count(),
            self.told.map_or(0, |cues| cues.count()),
        ]
    }

    /// The sounds started since there were so many. The controls of a desk another machine has are heard as that one tells: here they
    /// only follow the vehicle.
    pub fn cues_since(&self, before: [u64; 2]) -> impl Iterator<Item = &SoundCue> {
        let is_told_of = self.told.is_some();
        let own = self.cab.noise().cues().since(before[0]);
        let told = self.told.into_iter().flat_map(move |cues| cues.since(before[1]));
        own.filter(move |cue| !is_told_of || !is_told(cue)).chain(told)
    }
}

/// All of them.
#[derive(Default)]
pub struct CabsHeard {
    wanted: BTreeSet<VehicleId>,
    listened: BTreeMap<VehicleId, Listened>,
    told: BTreeMap<VehicleId, Told>,
    /// The lights of desks of other machines. They are seen from farther away than a cab is heard.
    lit: BTreeMap<VehicleId, Lighting>,
}

fn travelled(rail: &Railway, id: VehicleId) -> f64 {
    let vehicle = rail.vehicles.vehicle(id);
    vehicle.map_or(0.0, |vehicle| vehicle.state.travelled)
}

/// The number of the cab somebody drives a vehicle from, as far as it is known here. None: nobody is in one.
fn manned_cab(rail: &Railway, id: VehicleId) -> Option<u8> {
    let vehicle = rail.vehicles.vehicle(id)?;
    let occupied = rail.vehicles.fleet().vehicle(id)?.state.cab.occupied;
    let is_manned = if vehicle.is_replica() {
        vehicle.state.is_driven()
    } else {
        vehicle.state.crew.is_some()
    };
    match occupied {
        _ if !is_manned => None,
        0 => None,
        1.. => Some(1),
        _ => Some(2),
    }
}

impl CabsHeard {
    /// Listens to the cabs of these vehicles from the next frame on, and to no others.
    pub(crate) fn listen_to(&mut self, vehicles: &[VehicleId]) {
        self.wanted = vehicles.iter().copied().take(MOST_HEARD).collect();
        self.listened.retain(|id, _| self.wanted.contains(id));
    }

    /// Another machine tells of a desk of its own.
    #[cfg(feature = "net")]
    pub(crate) fn take_news(&mut self, id: VehicleId, sound: Option<DeskSound>, cues: &[SoundCue]) {
        let sound = sound.filter(DeskSound::is_sound);
        if !self.told.contains_key(&id)
            && self.told.len() < MOST_TOLD
            && let Some(sound) = sound
        {
            let cues = Cues::default();
            self.told.insert(id, Told { sound, cues });
        }
        let Some(told) = self.told.get_mut(&id) else {
            return;
        };
        if let Some(sound) = sound {
            told.sound = sound;
        }
        let is_sound = |cue: &&SoundCue| is_told(cue) && (0.0..=2.0).contains(&cue.gain);
        cues.iter().filter(is_sound).for_each(|cue| told.cues.add(*cue));
    }

    /// Nobody tells of a desk any more.
    #[cfg(feature = "net")]
    pub(crate) fn forget(&mut self, id: VehicleId) {
        self.told.remove(&id);
        self.lit.remove(&id);
    }

    /// Another machine tells how the lights of a desk of its own are switched.
    #[cfg(feature = "net")]
    pub(crate) fn light(&mut self, id: VehicleId, lighting: Lighting) {
        if lighting == Lighting::default() {
            self.lit.remove(&id);
        } else if self.lit.contains_key(&id) || self.lit.len() < MOST_TOLD {
            self.lit.insert(id, lighting);
        }
    }

    /// The lights of a desk of another machine. All are out where nobody told of any.
    pub(crate) fn lighting(&self, id: VehicleId) -> Lighting {
        self.lit.get(&id).copied().unwrap_or_default()
    }

    /// The cabs go on by a frame, after the vehicles.
    pub(crate) fn step(&mut self, content: &Content, rail: &mut Railway, desks: &Desks, sky: &Sky, dt: f64) {
        // what moves here is told of by nobody else
        let is_elsewhere = |id: &VehicleId| {
            let vehicle = rail.vehicles.vehicle(*id);
            vehicle.is_some_and(|vehicle| vehicle.is_replica())
        };
        self.told.retain(|id, _| is_elsewhere(id));
        self.lit.retain(|id, _| is_elsewhere(id));
        for id in &self.wanted {
            let place = manned_cab(rail, *id).filter(|_| desks.get(*id).is_none());
            let Some(place) = place else {
                self.listened.remove(id);
                continue;
            };
            if self.listened.get(id).is_none_or(|known| known.place != place) {
                let entered = enter(content, rail, *id, place, desks);
                self.listened.remove(id);
                let Some(cab) = entered else { continue };
                let travelled = travelled(rail, *id);
                self.listened.insert(
                    *id,
                    Listened {
                        cab,
                        place,
                        travelled,
                    },
                );
            }
            let Some(known) = self.listened.get_mut(id) else {
                continue;
            };
            let now = travelled(rail, *id);
            known
                .cab
                .add_distance(now - known.travelled, rail.vehicles.fleet());
            known.travelled = now;
            if self.told.contains_key(id) {
                known
                    .cab
                    .set_lighting(self.lit.get(id).copied().unwrap_or_default());
            }
            let around: Surroundings = surroundings(rail, sky, *id);
            known.cab.update(rail.vehicles.fleet_mut(), &around, dt);
        }
    }

    /// A cab with somebody at its desk, if it is heard here: one a person of this machine works in, or one which is listened to.
    pub(crate) fn get<'a>(&'a self, desks: &'a Desks, id: VehicleId) -> Option<CabHeard<'a>> {
        let (cab, place) = match desks.get(id) {
            Some(Desk { cab, place, .. }) => (cab, *place),
            None => {
                let known = self.listened.get(&id)?;
                (&known.cab, known.place)
            }
        };
        let told = self.told.get(&id);
        Some(CabHeard {
            cab,
            place,
            sound: told.map_or_else(|| DeskSound::of(cab), |told| told.sound),
            told: told.map(|told| &told.cues),
        })
    }
}

fn enter(content: &Content, rail: &mut Railway, id: VehicleId, place: u8, desks: &Desks) -> Option<Cab> {
    let kind = content.depot.of_stock(&rail.vehicles.vehicle(id)?.stock)?;
    if !super::desks::has_cab(&kind, place) {
        return None;
    }
    let kit = Arc::clone(kind.cabs());
    Cab::enter(rail.vehicles.fleet_mut(), id, kit, Crew::Listener, desks.settings)
}

impl super::Simulation {
    /// Whether somebody is at the desk of a vehicle, here or at another machine, a person or the program.
    pub fn is_cab_manned(&self, vehicle: VehicleId) -> bool {
        self.desks.get(vehicle).is_some() || manned_cab(&self.rail, vehicle).is_some()
    }

    /// Listens to the cabs of these vehicles from the next frame on, the nearest first, and to no others. Nothing in the simulation goes
    /// by it.
    pub fn listen_to_cabs(&mut self, vehicles: &[VehicleId]) {
        self.cabs_heard.listen_to(vehicles);
    }

    /// What is heard of the cab of a vehicle: one a person of this machine works in, or one which is listened to.
    pub fn cab_heard(&self, vehicle: VehicleId) -> Option<CabHeard<'_>> {
        self.cabs_heard.get(&self.desks, vehicle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_no_sense_are_refused() {
        let mut heard = CabsHeard::default();
        let id = VehicleId(3);
        let good = DeskSound {
            channel: 3,
            volume: 0.5,
            receiver: None,
            etcs_warning: None,
        };
        let cue = |gain| SoundCue {
            source: SoundSource::Cab(CabSound::Switch),
            is_exclusive: false,
            gain,
        };
        heard.take_news(id, None, &[cue(1.0)]);
        assert!(heard.told.is_empty(), "nothing is known of the desk");
        for volume in [f32::NAN, 7.0, -1.0] {
            heard.take_news(id, Some(DeskSound { volume, ..good }), &[]);
        }
        assert!(heard.told.is_empty());
        let lamp = SoundCue {
            source: SoundSource::Lamp(1, true),
            ..cue(1.0)
        };
        heard.take_news(id, Some(good), &[cue(1.0), cue(f32::INFINITY), lamp]);
        assert_eq!(heard.told[&id].cues.count(), 1);
        heard.forget(id);
        assert!(heard.told.is_empty());
    }
}
