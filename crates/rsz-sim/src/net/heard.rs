// SPDX-License-Identifier: MPL-2.0
//! What is heard of a train beside the values of its vehicles, told to those who are near it: the desk of whoever drives it, and what is
//! said at its doors. Both are few words, each of which counts, so they go the ordered way; the relays, of which there may be many and
//! none is missed, go with the values (`rsz_vehicle::world::network::Heard`).

use std::collections::{BTreeMap, BTreeSet};

use rsz_ai::{Telling, Told};
use rsz_cab::{Lighting, SoundCue};
use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_net::HOST;
use rsz_net::bounded::List;
use rsz_net::channel::ChannelId;
use rsz_net::host::HostSession;
use serde::{Deserialize, Serialize};

use super::parcel::{ASKING, OfVehicles, ToPlayer, write};
use crate::happening::Happening;
use crate::people::walker_of;
use crate::sim::Simulation;
use crate::sim::cabs_heard::{DeskSound, is_told};

/// The desks are looked at once in so many frames: ten times a second.
const DESKS_EVERY: u64 = 5;
/// Those who are near are told anew how a desk is set once in so many frames.
const ANEW_EVERY: u64 = 500;
/// Everybody is told anew of the lights which are on once in so many frames: every two seconds.
const LIGHTS_ANEW_EVERY: u64 = 100;
/// The most sounds of a desk in a message.
const MOST_CUES: usize = 32;
/// Nobody hears a cab from farther than this \[m\], and hears of it a little before they do.
const CAB_REACH: f64 = 80.0;
/// What is said at the doors of a train, from its driver: a long train, and the conductor beside its end.
const VOICE_REACH: f64 = 600.0;
/// The radio of a conductor.
const RADIO_REACH: f64 = 3500.0;

/// What is heard at the desk of a person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DeskNews {
    /// They work there.
    Works {
        /// How the radio and the receiver are set now. None: as they were.
        sound: Option<DeskSound>,
        /// What was switched since.
        cues: List<SoundCue, MOST_CUES>,
    },
    /// Nobody is there any more.
    Left,
    /// They switched a light. After the others, so that a game of before only fails to understand this one.
    Lights(Lighting),
}

/// What a machine told of the desks of its people.
#[derive(Debug, Default)]
pub(super) struct Desks {
    known: BTreeMap<VehicleId, (DeskSound, u64, Lighting)>,
}

impl Desks {
    /// What there is to tell of the desks here after a frame.
    pub fn news(
        &mut self,
        simulation: &Simulation,
        is_own: impl Fn(VehicleId) -> bool,
    ) -> Vec<(VehicleId, DeskNews)> {
        let mut news = Vec::new();
        if !simulation.frames().is_multiple_of(DESKS_EVERY) {
            return news;
        }
        let desks = simulation.desks();
        let is_there = |id: VehicleId| desks.get(id).is_some() && is_own(id);
        self.known.retain(|id, _| {
            let stays = is_there(*id);
            if !stays {
                news.push((*id, DeskNews::Left));
            }
            stays
        });
        for (id, desk) in desks.iter().filter(|(id, _)| is_there(*id)) {
            let sound = DeskSound::of(&desk.cab);
            let cues = desk.cab.noise().cues();
            let lighting = desk.cab.lighting();
            let before = self.known.insert(id, (sound, cues.count(), lighting));
            let since = before.map_or(cues.count(), |(_, count, _)| count);
            let new = cues.since(since).filter(|cue| is_told(cue)).copied();
            let new: Vec<SoundCue> = new.collect();
            let sound = Some(sound).filter(|sound| before.is_none_or(|(known, ..)| known != *sound));
            if sound.is_some() || !new.is_empty() {
                let cues = List::first(new);
                news.push((id, DeskNews::Works { sound, cues }));
            }
            if lighting != before.map_or_else(Lighting::default, |(.., lighting)| lighting) {
                news.push((id, DeskNews::Lights(lighting)));
            }
        }
        news
    }
}

/// Another machine told of a desk of its own.
pub(super) fn take(simulation: &mut Simulation, vehicle: VehicleId, news: &DeskNews) {
    match news {
        DeskNews::Works { sound, cues } => simulation.cabs_heard.take_news(vehicle, *sound, cues),
        DeskNews::Left => simulation.cabs_heard.forget(vehicle),
        DeskNews::Lights(lighting) => simulation.cabs_heard.light(vehicle, *lighting),
    }
}

/// Whether others hear what a driver told.
fn is_heard(what: &Told) -> bool {
    matches!(what, Told::Announcement { .. } | Told::DepartureCall { .. })
}

/// The signal to go of a person.
fn is_by_person(what: &Told) -> bool {
    matches!(what, Told::DepartureCall { person: Some(_), .. })
}

/// What was said of trains which move here, of what happened in a frame.
pub(super) fn said<'a>(
    simulation: &'a Simulation,
    happenings: &'a [Happening],
) -> impl Iterator<Item = &'a Telling> {
    let is_own = |id: VehicleId| {
        let known = simulation.vehicles().vehicle(id);
        known.is_some_and(|vehicle| !vehicle.is_replica())
    };
    happenings.iter().filter_map(move |happening| match happening {
        // the signal of a person comes from the machine which leads, wherever the train moves
        Happening::Driver(telling)
            if is_heard(&telling.what) && (is_own(telling.by) || is_by_person(&telling.what)) =>
        {
            Some(telling)
        }
        _ => None,
    })
}

/// Of the machine which leads: it passes on what it hears of the others.
#[derive(Debug, Default)]
pub(super) struct Passing {
    own: Desks,
    /// Whose machine told of a desk, and how it is set.
    desks: BTreeMap<VehicleId, (PlayerId, DeskSound)>,
    /// Whose machine told of the lights of a desk, and how they are switched. Everybody is told, for they are seen from afar.
    lights: BTreeMap<VehicleId, (PlayerId, Lighting)>,
    /// Who was told of which desk.
    told: BTreeSet<(PlayerId, VehicleId)>,
    /// What came from the others since the last frame.
    news: Vec<(PlayerId, VehicleId, DeskNews)>,
    /// What was said by drivers of the others, each with whose machine told of it.
    said: Vec<(PlayerId, Telling)>,
}

fn place_of(simulation: &Simulation, vehicle: VehicleId) -> Option<DVec3> {
    let vehicle = simulation.vehicles().vehicle(vehicle)?;
    Some(vehicle.state.frame.position)
}

impl Passing {
    /// Somebody tells of a desk of the train their machine moves.
    pub fn hear(&mut self, simulation: &mut Simulation, from: PlayerId, vehicle: VehicleId, news: DeskNews) {
        take(simulation, vehicle, &news);
        self.news.push((from, vehicle, news));
    }

    /// Somebody tells what the driver of the train their machine moves says. Gives what is heard of it here.
    pub fn hear_driver(&mut self, from: PlayerId, telling: Telling) -> Option<Happening> {
        if !is_heard(&telling.what) {
            return None;
        }
        self.said.push((from, telling.clone()));
        Some(Happening::Driver(telling))
    }

    /// Tells everybody of the lights which were switched, now and then of all for who came since, and puts those out nobody sits at.
    fn tell_lights(
        &mut self,
        simulation: &Simulation,
        session: &mut HostSession,
        news: &[(PlayerId, VehicleId, DeskNews)],
    ) {
        let mut told: BTreeMap<VehicleId, Lighting> = BTreeMap::new();
        if simulation.frames().is_multiple_of(LIGHTS_ANEW_EVERY) {
            told.extend(self.lights.iter().map(|(id, (_, lighting))| (*id, *lighting)));
        }
        self.lights.retain(|id, (from, _)| {
            let stays = session.simulator(*id) == *from;
            if !stays {
                told.insert(*id, Lighting::default());
            }
            stays
        });
        for (from, id, own) in news {
            let lighting = match own {
                DeskNews::Lights(lighting) => *lighting,
                DeskNews::Left if self.lights.contains_key(id) => Lighting::default(),
                _ => continue,
            };
            told.insert(*id, lighting);
            if lighting == Lighting::default() {
                self.lights.remove(id);
            } else {
                self.lights.insert(*id, (*from, lighting));
            }
        }
        for (id, lighting) in told {
            session.tell(ChannelId::VEHICLES, write(&OfVehicles::Lights(id, lighting)));
        }
    }

    /// Tells the players who are near after a frame.
    pub fn tell(&mut self, simulation: &mut Simulation, session: &mut HostSession, happenings: &[Happening]) {
        let mut news = std::mem::take(&mut self.news);
        let own = self.own.news(simulation, |id| session.simulator(id) == HOST);
        news.extend(own.into_iter().map(|(id, news)| (HOST, id, news)));
        let mut said = std::mem::take(&mut self.said);
        said.extend(self::said(simulation, happenings).map(|telling| (HOST, telling.clone())));

        // the train went to another machine
        let gone: Vec<VehicleId> = self
            .desks
            .iter()
            .filter(|(id, (from, _))| session.simulator(**id) != *from)
            .map(|(id, _)| *id)
            .collect();
        news.retain(|(from, id, _)| session.simulator(*id) == *from);
        for (from, id, own) in &news {
            if let DeskNews::Works {
                sound: Some(sound), ..
            } = own
                && sound.is_sound()
            {
                self.desks.insert(*id, (*from, *sound));
            }
        }
        self.tell_lights(simulation, session, &news);
        let left = news.iter().filter(|(_, _, own)| *own == DeskNews::Left);
        let left: Vec<VehicleId> = left.map(|(_, id, _)| *id).chain(gone).collect();
        for id in left {
            self.desks.remove(&id);
            simulation.cabs_heard.forget(id);
            let knew: Vec<_> = self.told.extract_if(.., |(_, known)| *known == id).collect();
            for (player, _) in knew {
                session.tell_player(player, ASKING, write(&ToPlayer::Desk(id, DeskNews::Left)));
            }
        }
        self.told.retain(|(_, id)| self.desks.contains_key(id));
        if simulation.frames().is_multiple_of(ANEW_EVERY) {
            // whoever lost their connection meanwhile has a world without the desks
            self.told.clear();
        }

        if self.desks.is_empty() && said.is_empty() {
            return;
        }
        let guests: Vec<(PlayerId, DVec3)> = simulation
            .folk()
            .players()
            .filter(|player| player.remote)
            .filter_map(|player| Some((player.id, simulation.folk().feet(walker_of(player.id))?)))
            .collect();
        for (player, feet) in guests {
            for (id, (from, sound)) in &self.desks {
                let near = place_of(simulation, *id).is_some_and(|place| place.distance(feet) < CAB_REACH);
                if !near || *from == player {
                    self.told.remove(&(player, *id));
                    continue;
                }
                let is_new = self.told.insert((player, *id));
                let mut cues = Vec::new();
                let mut changed = is_new;
                for (_, _, own) in news.iter().filter(|(_, known, _)| known == id) {
                    if let DeskNews::Works { sound, cues: new } = own {
                        changed |= sound.is_some();
                        cues.extend(new.iter().copied());
                    }
                }
                if changed || !cues.is_empty() {
                    let news = DeskNews::Works {
                        sound: changed.then_some(*sound),
                        cues: List::first(cues),
                    };
                    session.tell_player(player, ASKING, write(&ToPlayer::Desk(*id, news)));
                }
            }
            for (_, telling) in said.iter().filter(|(from, _)| *from != player) {
                let reach = match &telling.what {
                    Told::DepartureCall { channel: Some(_), .. } => RADIO_REACH,
                    _ => VOICE_REACH,
                };
                if place_of(simulation, telling.by).is_some_and(|place| place.distance(feet) < reach) {
                    session.tell_player(player, ASKING, write(&ToPlayer::Said(Box::new(telling.clone()))));
                }
            }
        }
    }
}

/// What another machine says of a driver, as it is heard here.
pub(super) fn heard_of(simulation: &Simulation, telling: Telling) -> Option<Happening> {
    let known = simulation.vehicles().vehicle(telling.by)?;
    let is_new = known.is_replica() || is_by_person(&telling.what);
    (is_new && is_heard(&telling.what)).then_some(Happening::Driver(telling))
}
