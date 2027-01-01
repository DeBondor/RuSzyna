// SPDX-License-Identifier: MPL-2.0
//! The running scenery as it is heard: its vehicles, the cabs near the player, what stands beside the line, the rails. The world says in
//! [`NoiseScene`] what there is to hear, and is told where one listens from.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use rsz_audio::rail_singing::{RailPoint, RailSinging, Tuning};
use rsz_audio::{Audio, ListenerPlace, Space, Station};
use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};
use rsz_render::particles::Struck;
use rsz_vehicle_def::cab::CabSound;

use super::cab::CabSounds;
use super::scenery::ScenerySounds;
use super::trains::{self, ArcStruck, Tick, Trains};
use crate::content::Content;
use crate::world::running::noises::{CabNoise, Ear, Ears, Noise, NoiseScene, nearest_on};
use crate::world::scene::Scene;
use crate::world::{Heard, WorldSound};

/// The most bytes of the list of the stations of the broadcast receiver.
const LONGEST_LIST: u64 = 1 << 20;
/// The most seconds the rules go on by at a time.
const LONGEST: f64 = 0.5;

/// The sounds of a [`RunningWorld`](crate::world::running::RunningWorld).
pub struct RunningSound {
    content: Arc<Content>,
    ears: Arc<Ears>,
    trains: Trains,
    cab: CabSounds,
    scenery: ScenerySounds,
    singing: Option<RailSinging>,
    /// The last look at the rails.
    rails: u64,
    /// The last thing which was played.
    last: Option<u64>,
    time: f64,
    in_tunnel: bool,
    /// The file with the stations as it was read.
    list: Option<Arc<str>>,
}

/// The stations of the broadcast receiver, from the list the player writes into the folder of the game, into an add-on, or anywhere
/// else by its whole path. Without it the receiver only hisses, and the network is never asked for anything.
fn stations(content: &Content, path: &str) -> Vec<Station> {
    let bytes = match content.files.find(path) {
        Some(file) => file.read_limited(LONGEST_LIST).ok(),
        None if Path::new(path).is_absolute() => read_own(Path::new(path)),
        None => None,
    };
    let Some(bytes) = bytes else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    let list = Station::read_list(&rsz_text::decode(&bytes), &mut warnings);
    for warning in warnings {
        tracing::warn!("{path}: {warning}");
    }
    list
}

fn read_own(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(LONGEST_LIST).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

impl RunningSound {
    /// For a scenery. The ears are those the world asks.
    pub fn new(content: &Arc<Content>, ears: Arc<Ears>) -> Self {
        Self {
            trains: Trains::default(),
            cab: CabSounds::default(),
            scenery: ScenerySounds::new(content),
            content: Arc::clone(content),
            ears,
            singing: None,
            rails: 0,
            last: None,
            time: 0.0,
            in_tunnel: false,
            list: None,
        }
    }

    /// Takes over what the player chose, and tells the world what was said by the devices.
    fn follow(&mut self, audio: &mut Audio) {
        let language = audio.bank().language();
        if self.ears.language().is_none_or(|before| *before != *language) {
            self.ears.set_language(language);
        }
        for caption in audio.take_captions() {
            // the world tells by itself what is said in the scenery, at the doors and by radio
            if self.trains.owns(caption.source) || self.cab.owns(caption.source) {
                self.ears.say(caption.text);
            }
        }
        let list = &audio.receiver().stations;
        if self.list.as_ref() != Some(list) {
            let list = Arc::clone(list);
            let stations = stations(&self.content, &list);
            self.cab.set_stations(audio, stations);
            self.list = Some(list);
        }
    }

    fn step(&mut self, audio: &mut Audio, scene: &Scene, noises: &NoiseScene) {
        let listener = *audio.listener();
        let dt = (noises.time - self.time).clamp(0.0, LONGEST);
        self.time = noises.time;
        // whoever only rides in the vehicle hears the wheels, and not what the cab has instead of them
        let is_in = |cab: &CabNoise| match (cab.own, cab.place) {
            (true, _) => listener.place.enclosed(),
            (_, 1) => listener.place == ListenerPlace::FrontCab,
            (_, 2) => listener.place == ListenerPlace::RearCab,
            _ => false,
        };
        let shut = |cab: &CabNoise| listener.vehicle == Some(cab.vehicle) && is_in(cab) && !noises.open;
        let outside = !listener.place.enclosed() && !noises.open;
        let runs = |cab: &CabNoise, sound: CabSound| {
            let source = rsz_cab::SoundSource::Cab(sound);
            cab.book.sounds.contains_key(&source)
        };
        let tick = Tick {
            dt,
            ear: listener.position,
            outside,
            cab_runs: (noises.cabs.iter()).any(|cab| shut(cab) && runs(cab, CabSound::RunningNoise)),
        };
        self.trains.step(audio, scene, noises, &tick);
        let cabs = noises.cabs.iter().filter_map(|cab| {
            let at = noises
                .vehicles
                .binary_search_by_key(&cab.vehicle, |(id, _)| *id)
                .ok()?;
            let folder = noises.vehicles[at].1.stock.folder.as_str();
            Some((cab, folder, shut(cab)))
        });
        self.cab.step(audio, &cabs.collect::<Vec<_>>(), outside);
        self.happen(audio, noises);
        self.scenery.step(audio, &noises.loops, listener.position);
        if noises.rails.in_tunnel != self.in_tunnel {
            self.in_tunnel = noises.rails.in_tunnel;
            let space = if self.in_tunnel {
                Space::Tunnel
            } else {
                Space::Open
            };
            audio.set_echo(space.echo());
        }
    }

    /// Plays what happened since the last look, each once.
    fn happen(&mut self, audio: &mut Audio, noises: &NoiseScene) {
        let last = self.last.unwrap_or(0);
        for own in noises.happened.iter().filter(|own| own.number > last) {
            match &own.noise {
                Noise::Cab(vehicle, cue) => self.cab.cue(audio, *vehicle, cue),
                Noise::Scenery(sound, order) => {
                    self.scenery.play(audio, &mut self.cab, *sound, *order);
                }
                Noise::Conductor(vehicle, place, file) => {
                    self.scenery.conductor(audio, *vehicle, *place, file);
                }
                Noise::Whistle(vehicle, place) => self.scenery.whistle(audio, *vehicle, *place),
                Noise::ConductorByRadio(vehicle, channel, file) => {
                    if let Some(place) = audio.carrier_position(*vehicle) {
                        let cab = &mut self.cab;
                        ScenerySounds::conductor_by_radio(audio, cab, place, *channel, file);
                    }
                }
                noise => self.trains.hear(audio, noises, noise),
            }
        }
        self.last = noises.happened.last().map_or(self.last, |own| Some(own.number));
    }

    fn sing(&mut self, audio: &mut Audio, noises: &NoiseScene, dt: f64) {
        let singing = self
            .singing
            .get_or_insert_with(|| RailSinging::new(Tuning::default()));
        let rails = &noises.rails;
        let is_new = std::mem::replace(&mut self.rails, rails.number) != rails.number;
        let network = &self.content.network;
        let nearest = |id: TrackId, place: DVec3| -> Option<RailPoint> {
            let path = rails.paths.iter().find(|(own, _)| *own == id);
            Some(nearest_on(
                network.track(id)?,
                id,
                path.map_or(0, |(_, path)| *path),
                place,
            ))
        };
        let lines = is_new.then(|| rails.lines.clone());
        singing.follow(audio, lines, &nearest, dt);
    }
}

#[cfg(test)]
impl RunningSound {
    /// The energy of each sound of the vehicles and of the cabs which reached the listener since this was asked last.
    pub(crate) fn take_energies(&self, audio: &Audio) -> Vec<(rsz_core::VehicleId, String, f64)> {
        let trains = self.trains.sources(audio).into_iter();
        let trains = trains.map(|(vehicle, name, source, _)| (vehicle, name.to_owned(), source));
        let cabs = self.cab.sources(audio).into_iter();
        let cabs = cabs.map(|(vehicle, name, source, _)| (vehicle, format!("cab {name}"), source));
        trains
            .chain(cabs)
            .map(|(vehicle, name, source)| (vehicle, name, audio.take_energy(source)))
            .collect()
    }
}

impl WorldSound for RunningSound {
    // from the first call on the arcs of the simulation, which are among them, aren't played by themselves
    fn arcs(&mut self, audio: &mut Audio, struck: &[Struck]) {
        self.trains.arcs(
            audio,
            struck.iter().map(|arc| ArcStruck {
                vehicle: VehicleId((arc.id >> 4) as u32),
                pantograph: (arc.id & 15) as usize,
                strength: arc.strength,
            }),
        );
    }

    fn update(&mut self, audio: &mut Audio, scene: &Scene, dt: f64) {
        self.follow(audio);
        if !audio.is_enabled() {
            self.ears.set(None);
            return;
        }
        self.ears.set(Some(Ear {
            place: audio.listener().position,
            first_station: self.cab.first_station().filter(|_| audio.receiver().enabled),
            // a message of the scenery, or another player who speaks into the radio
            radio_speaks: self.cab.speaks() || audio.is_radio_spoken(),
        }));
        let Some(noises) = &scene.noises else { return };
        self.trains.place(audio, scene, noises);
        // one listens in a vehicle which may have no sounds of its own
        if let Some(vehicle) = audio.listener().vehicle
            && let Some(own) = scene.vehicle(vehicle)
        {
            let of = noises.vehicles.binary_search_by_key(&vehicle, |(id, _)| *id);
            let table = of.map_or_else(
                |_| Default::default(),
                |at| trains::proofing(&noises.vehicles[at].1.stock),
            );
            audio.set_carrier(vehicle, own.motion.pose, table);
        }
        if noises.time != self.time || self.last.is_none() {
            self.last.get_or_insert(0);
            self.step(audio, scene, noises);
        }
        self.cab.play(audio, &noises.cabs, dt);
        self.sing(audio, noises, dt);
    }

    fn heard(&self, audio: &Audio) -> Vec<Heard> {
        let mut all = self.trains.playing(audio);
        let cab = self.cab.playing(audio).into_iter();
        all.extend(cab.map(|(name, level)| Heard {
            source: format!("cab {name}"),
            level,
        }));
        all.extend(self.scenery.playing(audio).into_iter().map(|source| Heard {
            source,
            level: [1.0; 2],
        }));
        let rails = self.singing.as_ref().map_or(0.0, RailSinging::loudness);
        if rails > 0.0 {
            all.push(Heard {
                source: "rails".to_owned(),
                level: [rails as f32, 1.0],
            });
        }
        all
    }
}
