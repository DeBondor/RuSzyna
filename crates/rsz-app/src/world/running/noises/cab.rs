// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/sounds.cpp (rsHuntingNoise, update_sounds_radio), vehicle/cab/setup.cpp in where the sounds of a cab are
//! What is heard of the cabs with somebody at their desk near the listener, that of the player before all: [`rsz_cab`] says what plays,
//! here is where from and with which files.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_cab::{Cab, Loop, SoundSource};
use rsz_core::VehicleId;
use rsz_core::glam::Vec3;
use rsz_physics::body::braking::force_at_ratio;
use rsz_sim::Simulation;
use rsz_vehicle_def::cab::{CabSound, FmRadio, Lamp, Shows};
use rsz_vehicle_def::mmd::HuntingShaking;
use rsz_vehicle_def::sound::{Formula, SoundDef};

use rsz_cab::gauge::GaugeSound;

/// A bogie sways audibly from this part of its full swaying (`IsHunting`).
const SWAYING: f64 = 0.025;

/// A sound of a cab.
#[derive(Clone, Debug)]
pub struct BookedSound {
    /// Its files and formulas.
    pub definition: SoundDef,
    /// Where it is heard, in the frame of the vehicle.
    pub place: Vec3,
}

/// All sounds a cab can make. Made once, as somebody takes it.
#[derive(Debug, Default)]
pub struct CabBook {
    /// By what plays them.
    pub sounds: HashMap<SoundSource, BookedSound>,
    /// Where the loudspeaker of the radio is.
    pub radio: Vec3,
    /// The middle of the cab, where the broadcast receiver plays.
    pub middle: Vec3,
}

/// The broadcast receiver of a cab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReceiverNoise {
    /// How it sounds.
    pub kind: FmRadio,
    /// It is switched on. It runs on batteries of its own.
    pub is_on: bool,
    /// 0 to 1.
    pub volume: f32,
    /// \[MHz\]
    pub frequency: f32,
}

/// What is heard in a cab with somebody at its desk.
#[derive(Clone, Debug)]
pub struct CabNoise {
    /// The player works there.
    pub own: bool,
    /// The vehicle.
    pub vehicle: VehicleId,
    /// The number of the cab: 1 the front one, 2 the rear one, 0 the one between them.
    pub place: u8,
    /// Its sounds.
    pub book: Arc<CabBook>,
    /// Those which go on now.
    pub loops: Vec<(CabSound, Loop)>,
    /// The channel the radio listens on; none without its power.
    pub channel: Option<i32>,
    /// The volume of the radio, 0 to 1.
    pub volume: f32,
    /// The broadcast receiver, if there is one.
    pub receiver: Option<ReceiverNoise>,
}

/// The cabs which were looked at last.
#[derive(Default)]
pub(super) struct Bench {
    known: Vec<(VehicleId, u8, Arc<CabBook>)>,
}

fn write_book(cab: &Cab) -> CabBook {
    let mut book = CabBook {
        middle: cab.middle(),
        ..CabBook::default()
    };
    let mut add = |source: SoundSource| {
        if let Some(sound) = cab.sound(source) {
            let own = BookedSound {
                definition: sound.definition.clone(),
                place: sound.place,
            };
            book.sounds.insert(source, own);
        }
    };
    for sound in cab.kit().sounds.keys() {
        add(SoundSource::Cab(*sound));
    }
    let definition = cab.definition();
    for at in 0..cab.panel().gauges().len() {
        for sound in [
            GaugeSound::Increase,
            GaugeSound::Decrease,
            GaugeSound::On,
            GaugeSound::Off,
        ] {
            add(SoundSource::Gauge(at, sound));
        }
        let own = cab
            .panel()
            .definition_of(at)
            .and_then(|own| definition?.controls.get(own));
        for value in own.iter().flat_map(|own| own.gauge.sound_values.keys()) {
            add(SoundSource::Gauge(at, GaugeSound::Value(*value)));
        }
    }
    for at in 0..cab.panel().lamps().len() {
        add(SoundSource::Lamp(at, true));
        add(SoundSource::Lamp(at, false));
    }
    // the loudspeaker is beside the lamp of the radio
    let parts = cab.kit().parts(cab.place());
    let lamp = definition.and_then(|cab| {
        let lamps = cab.lamps.iter().filter(|lamp| lamp.lamp == Lamp::Radio);
        lamps
            .flat_map(|lamp| ["_on", "_off"].map(|state| format!("{}{state}", lamp.button.submodel)))
            .find_map(|name| parts.place_of_lamp(&name))
    });
    book.radio = lamp.unwrap_or(book.middle);
    book
}

/// How much the bogies sway, 0 to 1 (`HuntingShake`).
fn swaying(config: &HuntingShaking, speed: f64) -> f64 {
    let (begin, end) = (f64::from(config.begin), f64::from(config.end));
    if begin <= 0.0 {
        return 0.0;
    }
    let amount = (speed - begin) / (end - begin);
    if amount.is_nan() {
        0.0
    } else {
        amount.clamp(0.0, 1.0)
    }
}

fn by(formula: &Formula, quantity: f64) -> f64 {
    f64::from(formula.offset) + f64::from(formula.factor) * quantity
}

/// The noise of the swaying bogies, which the cab leaves to whoever knows how much they sway.
fn hunting(simulation: &Simulation, cab: &Cab) -> Option<Loop> {
    let sound = cab.kit().sounds.get(&CabSound::HuntingNoise)?;
    let id = cab.vehicle();
    let vehicle = simulation.vehicles().vehicle(id)?;
    let body = simulation.vehicles().fleet().vehicle(id)?;
    let (definition, state) = (&**body.definition(), &body.state);
    let speed = state.body.speed;
    let amount = swaying(&vehicle.stock.mmd.internal.shaking.hunting, speed);
    if speed <= 0.5 || !state.body.wheels.hunting || amount <= SWAYING {
        return None;
    }
    let highest = definition.fiz.body.max_speed;
    let is_combined = sound.main.is_none() && sound.set.is_none() && !sound.chunks.is_empty();
    let normalizer = if is_combined { highest * 0.01 } else { 1.0 };
    // between a half and the whole of the volume
    let share = speed / (1.0 + highest);
    let mut gain = by(&sound.amplitude, share + (1.0 - share) * 0.5);
    if state.body.wheels.revolutions.abs() > 0.01 {
        let blocks =
            f64::from(definition.fiz.wheels.axles) * f64::from(definition.fiz.brakes.blocks_per_axle.max(1));
        let most = (force_at_ratio(definition, state, 1.0, speed) / blocks).max(1.0);
        let ratio = state.air.brakes.unit_force / most;
        gain *= 1.0
            + 0.125
                * if ratio.is_nan() {
                    0.0
                } else {
                    ratio.clamp(0.0, 1.0)
                };
    }
    let track = vehicle
        .track()
        .and_then(|track| simulation.network().track(track));
    let quality = track.map_or(20, |track| track.quality);
    gain *= 0.8 + 0.4 * (f64::from(quality) / 20.0).clamp(0.0, 1.0);
    if !is_combined {
        gain *= (speed / 25.0).clamp(0.0, 1.0);
    }
    (gain > 0.05).then_some(Loop {
        gain: (gain * amount) as f32,
        pitch: by(&sound.frequency, speed * normalizer) as f32,
    })
}

impl Bench {
    /// What is heard at the desk of a vehicle.
    pub fn look(&mut self, simulation: &Simulation, vehicle: VehicleId, own: bool) -> Option<CabNoise> {
        let heard = simulation.cab_heard(vehicle)?;
        let (cab, place, sound) = (heard.cab, heard.place, &heard.sound);
        let known = self.known.iter().find(|(id, ..)| *id == vehicle);
        let book = match known.filter(|(_, at, _)| *at == place) {
            Some((.., book)) => Arc::clone(book),
            None => {
                let book = Arc::new(write_book(cab));
                self.known.retain(|(id, ..)| *id != vehicle);
                self.known.push((vehicle, place, Arc::clone(&book)));
                book
            }
        };
        let mut loops = cab.noise().loops().clone();
        if !loops.contains_key(&CabSound::HuntingNoise)
            && let Some(sways) = hunting(simulation, cab)
        {
            loops.insert(CabSound::HuntingNoise, sways);
        }
        if let Some(warning) = sound.etcs_warning {
            loops.insert(CabSound::EtcsWarning, warning);
        }
        Some(CabNoise {
            own,
            vehicle,
            place,
            book,
            loops: loops.into_iter().collect(),
            channel: is_radio_on(simulation, vehicle).then_some(sound.channel),
            volume: sound.volume,
            receiver: sound.receiver.map(|receiver| ReceiverNoise {
                kind: receiver.kind(),
                is_on: receiver.is_on,
                volume: receiver.volume,
                frequency: receiver.frequency,
            }),
        })
    }

    /// Only these are listened to now.
    pub fn keep(&mut self, vehicles: &[VehicleId]) {
        self.known.retain(|(id, ..)| vehicles.contains(id));
    }
}

/// The radio of a vehicle is on, its fuse is in, and it has its voltage (`RadioPowered`).
pub(super) fn is_radio_on(simulation: &Simulation, vehicle: VehicleId) -> bool {
    let body = simulation.vehicles().fleet().vehicle(vehicle);
    body.is_some_and(|body| {
        let voltage = &body.state.electrics.low_voltage;
        body.state.cab.radio && body.state.cab.radio_fuse && (voltage.power_24v || voltage.power_110v)
    })
}

/// A window of the cab is open: one of its movable parts which is called so is out of its frame.
pub(super) fn has_open_window(cab: &Cab) -> bool {
    let is_window = |name: &str| {
        let name = name.to_lowercase();
        name.contains("okno") || name.contains("window")
    };
    let own = cab.definition().into_iter().flat_map(|cab| &cab.controls);
    own.filter(|own| is_window(&own.gauge.submodel))
        .any(|own| match own.shows {
            Shows::Control(control @ rsz_vehicle_def::cab::Control::Universal(_)) => cab
                .panel()
                .gauge(control)
                .is_some_and(|gauge| gauge.value().abs() > 0.3),
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bogies_sway_between_two_speeds() {
        let mut config = HuntingShaking::default();
        assert_eq!(swaying(&config, 200.0), 0.0);
        (config.begin, config.end) = (60.0, 100.0);
        assert_eq!(
            [50.0, 80.0, 120.0].map(|speed| swaying(&config, speed)),
            [0.0, 0.5, 1.0]
        );
        config.end = 60.0;
        assert_eq!(swaying(&config, 60.0), 0.0, "no division by nothing");
    }
}
