// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/sounds.cpp (powertrain_sounds)
//! The engine and the motors: how loud they are and how high, rule by rule as in the original.

use rsz_audio::Audio;
use rsz_core::Rng;
use rsz_physics::event::VehicleSound;
use rsz_vehicle_def::fiz::{EngineKind, FizDef};
use rsz_vehicle_def::mmd::SoundSlot as S;

use super::body::side_of;
use super::{Rig, Tick, lerp, share_of};
use crate::world::running::noises::{Power, VehicleNoise};

/// Under this nobody hears an engine or a motor.
const HEARD: f64 = 0.05;
/// A combined sound of an engine is chosen by its revolutions a minute, and the mixer takes a hundredth of that.
const RPM: f64 = 60.0 * 0.01;

/// What the rules remember of a vehicle.
#[derive(Debug)]
pub(super) struct Memory {
    was_on: Option<bool>,
    engine_volume: f64,
    engine_rpm: Option<f64>,
    engine_rise: f64,
    turbo_pitch: f64,
    turbo_volume: f64,
    momentum: f64,
    motor_volume: f64,
    genset_cranks: bool,
    genset_is_on: bool,
    genset_volume: f64,
    genset_rpm: Option<f64>,
    genset_rise: f64,
    rng: Rng,
    pub(super) steam: super::steam::Memory,
}

impl Memory {
    pub fn new(name: &str) -> Self {
        Self {
            was_on: None,
            engine_volume: 0.0,
            engine_rpm: None,
            engine_rise: 0.0,
            turbo_pitch: 1.0,
            // the original begins with 1, and a turbo is heard dying away as the scenery begins
            turbo_volume: 0.0,
            momentum: 0.0,
            motor_volume: 0.0,
            genset_cranks: false,
            genset_is_on: false,
            genset_volume: 0.0,
            genset_rpm: None,
            genset_rise: 0.0,
            rng: Rng::named(0, name),
            steam: super::steam::Memory::default(),
        }
    }
}

fn is_diesel(kind: EngineKind) -> bool {
    matches!(kind, EngineKind::DieselEngine | EngineKind::DieselElectric)
}

/// How a diesel which gains revolutions is heard: it grows with each moment they rise, and dies away.
fn rise(before: f64, gains: bool, dt: f64) -> f64 {
    let after = (before - 2.5 * dt).max(0.0);
    if gains {
        (after + 5.0 * dt).clamp(0.0, 1.25)
    } else {
        after
    }
}

/// The volume of the engine.
pub(super) fn engine_quantity(fiz: &FizDef, power: &Power) -> Option<f64> {
    let revolutions = power.revolutions;
    match fiz.engine.kind {
        EngineKind::DieselElectric => Some(0.25 * (power.power / fiz.body.power) + 0.75 * power.share),
        EngineKind::DieselEngine if revolutions > 0.0 => Some(if power.power > 0.0 {
            power.fill
        } else {
            (revolutions / fiz.diesel.max_revolutions).abs()
        }),
        EngineKind::DieselEngine => None,
        _ => Some(power.power + revolutions.abs() * 60.0),
    }
}

impl Rig {
    pub(super) fn power(&mut self, audio: &mut Audio, now: &VehicleNoise, tick: &Tick) {
        let stock = std::sync::Arc::clone(&now.stock);
        let fiz = &stock.definition.fiz;
        if fiz.body.power == 0.0 {
            return;
        }
        self.pumps(audio, &now.power);
        self.ignition(audio, &now.power);
        self.engine(audio, fiz, &now.power, tick);
        self.turbo(audio, fiz, &now.power, tick);
        self.clutch(audio, fiz, &now.power);
        self.retarder(audio, fiz, &now.power);
        self.motors(audio, fiz, now, tick);
        self.blowers(audio, fiz, &now.power);
        self.fans(audio, fiz, &now.power);
        self.gears(audio, now.run.speed);
        if fiz.power.genset.is_some() {
            self.genset(audio, fiz, &now.power, tick);
        }
        if let Some(steam) = &now.power.steam {
            self.steam(audio, steam, tick);
        }
    }

    fn pumps(&mut self, audio: &mut Audio, power: &Power) {
        let slots = [S::OilPump, S::FuelPump, S::WaterPump, S::WaterHeater];
        for (slot, works) in slots.into_iter().zip(power.pumps) {
            for voice in self.of(slot) {
                if works {
                    voice.set(audio, voice.gain_at(1.0), voice.pitch_at(1.0));
                }
                voice.hold_if(audio, works);
            }
        }
    }

    /// The engine and the main circuit are switched on or off.
    fn ignition(&mut self, audio: &mut Audio, power: &Power) {
        let before = self.memory.power.was_on.replace(power.is_on);
        if before.is_none_or(|before| before == power.is_on) {
            return;
        }
        let (engine, other, breaker) = if power.is_on {
            (S::EngineIgnition, S::EngineShutdown, S::LineBreakerClose)
        } else {
            (S::EngineShutdown, S::EngineIgnition, S::LineBreakerOpen)
        };
        for voice in self.of(other) {
            voice.stop(audio);
        }
        for voice in self.of(engine) {
            voice.set(audio, voice.gain_at(1.0), voice.pitch_at(1.0));
            voice.exclusive(audio);
        }
        for voice in self.of(breaker) {
            voice.set(audio, voice.gain_at(1.0), voice.pitch_at(1.0));
            voice.once(audio);
        }
    }

    fn engine(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power, tick: &Tick) {
        let mut volume = 0.0;
        let kind = fiz.engine.kind;
        if power.is_on {
            if power.revolutions.abs() > 0.01 || kind == EngineKind::Dumb {
                volume = self.running_engine(audio, fiz, power, tick);
            } else {
                self.stop(audio, S::Engine);
            }
        }
        let force = power.induction.map_or(0.0, |motor| motor[0].clamp(0.0, 1.0));
        for voice in self.of(S::FakeEngine) {
            if power.is_on {
                voice.set(audio, voice.gain_at(force), voice.pitch_at(force));
            }
            voice.hold_if(audio, power.is_on);
        }
        let memory = &mut self.memory.power;
        memory.engine_volume = lerp(memory.engine_volume, volume, tick.share(0.25));
        if memory.engine_volume < HEARD {
            self.stop(audio, S::Engine);
        }
    }

    /// Plays the engine at the volume it has come to, and gives the one it goes to.
    fn running_engine(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power, tick: &Tick) -> f64 {
        let kind = fiz.engine.kind;
        let quantity = engine_quantity(fiz, power);
        let Some(engine) = self.first(S::Engine) else {
            return 0.0;
        };
        let normalizer = if engine.is_combined { RPM } else { 1.0 };
        let mut pitch = engine.pitch_at(power.revolutions.abs() * normalizer);
        if kind == EngineKind::Dumb {
            pitch -= 0.2 * power.power / (1.0 + fiz.body.power * 1000.0);
        }
        let volume = quantity.map_or(0.0, |quantity| engine.gain_at(quantity));
        if self.memory.power.engine_volume < HEARD {
            return volume;
        }
        let mut rising = 0.0;
        if is_diesel(kind) {
            let rpm = power.revolutions * 60.0;
            let memory = &mut self.memory.power;
            if let Some(before) = memory.engine_rpm {
                let gains = rpm > 1.01 * power.idle && rpm - before > tick.dt;
                memory.engine_rise = rise(memory.engine_rise, gains, tick.dt);
                rising = 0.8 * memory.engine_rise;
            }
            memory.engine_rpm = Some(rpm);
        }
        // recordings for the revolutions take the place of the engine, a single one is mixed with it
        let mut replaced = 0.0;
        for voice in self.of(S::EngineRevving) {
            if rising > 0.02 {
                let own = if voice.is_combined {
                    replaced = rising;
                    pitch
                } else {
                    voice.pitch_at(1.0)
                };
                voice.set(audio, rising, own);
                voice.exclusive(audio);
            } else {
                voice.stop(audio);
            }
        }
        let gain = (self.memory.power.engine_volume - replaced).max(0.0);
        for voice in self.of(S::Engine) {
            voice.set(audio, gain, pitch);
            voice.hold(audio);
        }
        volume
    }

    fn turbo(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power, tick: &Tick) {
        let position = fiz.control.turbo_position;
        if position <= 0 || self.first(S::Turbo).is_none() {
            return;
        }
        let load = if is_diesel(fiz.engine.kind) {
            power.revolutions / fiz.diesel.max_revolutions * power.fill
        } else {
            1.0
        };
        let load = if load.is_finite() { load } else { 0.0 };
        let mut memory = (self.memory.power.turbo_pitch, self.memory.power.turbo_volume);
        let change = 0.4 * tick.dt;
        for voice in self.of(S::Turbo) {
            let (pitch, volume) = (voice.frequency, voice.amplitude);
            let goal = ((load + f64::from(pitch.offset)) * f64::from(pitch.factor)).max(0.025);
            let loud = if power.positions[0] >= position && power.revolutions > 0.1 {
                ((memory.0 + f64::from(volume.offset)) * f64::from(volume.factor)).max(0.0)
            } else {
                0.0
            };
            memory.0 = towards(memory.0, goal, change, change * 0.5);
            memory.1 = towards(memory.1, loud, change, change).min(2.0);
            voice.set(audio, memory.1, 0.4 + memory.0 * 0.4);
            voice.hold_if(audio, memory.1 > HEARD);
        }
        (self.memory.power.turbo_pitch, self.memory.power.turbo_volume) = memory;
    }

    fn clutch(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power) {
        let [pressure, slip] = power.clutch;
        for voice in self.of(S::ClutchSlip) {
            if pressure > 0.1 {
                if slip.abs() > 0.2 {
                    voice.set(audio, voice.gain_at(pressure), voice.pitch_at(slip.abs()));
                } else {
                    let turns = share_of(power.revolutions, fiz.engine.max_revolutions);
                    let gain = if pressure > 0.2 {
                        voice.gain_at(0.2 * turns)
                    } else {
                        0.0
                    };
                    voice.set(audio, gain, 1.0);
                }
            }
            voice.hold_if(audio, pressure > 0.1);
        }
    }

    fn retarder(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power) {
        let converter = fiz.diesel.torque_converter.as_ref();
        if converter.is_none_or(|converter| converter.retarder.is_none()) {
            return;
        }
        let (fill, revolutions, clutch) = power.retarder;
        for voice in self.of(S::Retarder) {
            let speed = revolutions.abs();
            voice.set(audio, voice.gain_at(fill), voice.pitch_at(speed));
            let works = voice.gain() > 0.01 && speed > 1.0 && clutch;
            voice.hold_if(audio, works);
        }
    }

    fn motors(&mut self, audio: &mut Audio, fiz: &FizDef, now: &VehicleNoise, tick: &Tick) {
        let power = &now.power;
        let turns = now.run.wheels * fiz.engine.transmission.ratio;
        if now.run.wheels > 0.01 {
            if let Some((pitch, volume)) = self.motor_volume(fiz, power, turns) {
                let memory = &mut self.memory.power;
                memory.momentum =
                    (memory.momentum - tick.dt + power.moment.abs() / 60.0 * tick.dt).clamp(0.0, 1.25);
                let volume = volume * memory.momentum.max(0.25);
                memory.motor_volume = lerp(memory.motor_volume, volume, tick.share(0.25));
                let gain = memory.motor_volume;
                for voice in self.of(S::TractionMotor) {
                    if gain >= HEARD {
                        voice.set(audio, gain, pitch);
                    }
                    voice.hold_if(audio, gain >= HEARD);
                }
            }
        } else {
            self.memory.power.motor_volume = 0.0;
            self.stop(audio, S::TractionMotor);
        }
        let Some([force, frequency]) = power.induction else {
            return;
        };
        if fiz.engine.kind != EngineKind::ElectricInductionMotor {
            return;
        }
        for slot in [S::TractionAcMotor, S::Inverter] {
            for voice in self.of(slot) {
                if frequency > 0.001 {
                    let gain = voice.gain_at(force.abs().sqrt());
                    voice.set(audio, gain, voice.pitch_at(frequency));
                }
                voice.hold_if(audio, frequency > 0.001);
            }
        }
    }

    /// The pitch and the volume of the motors, before their work is counted in.
    fn motor_volume(&mut self, fiz: &FizDef, power: &Power, turns: f64) -> Option<(f64, f64)> {
        let motor = self.first(S::TractionMotor)?;
        let normalizer = if motor.is_combined { RPM } else { 1.0 };
        let pitch = motor.pitch_at(turns * normalizer);
        let mut volume = motor.gain_at(match fiz.engine.kind {
            EngineKind::ElectricInductionMotor => power.power + turns * 2.0,
            EngineKind::ElectricSeriesMotor => power.power + turns * 60.0,
            _ => turns * 60.0,
        });
        if fiz.engine.kind == EngineKind::ElectricSeriesMotor {
            if volume < 1.0 && power.power < 100.0 {
                let chance = self.memory.power.rng.range(0.0, 100.0);
                let variation = chance * power.revolutions / (1.0 + fiz.engine.max_revolutions);
                if variation < 2.0 {
                    volume += variation / 200.0;
                }
            }
            if power.brakes && power.power > 0.1 {
                // the motors which brake are heard as those which pull
                volume += 0.8;
            }
        }
        Some((pitch, volume))
    }

    fn blowers(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power) {
        for voice in self.of(S::MotorBlower) {
            let end = if voice.along > 0.0 {
                rsz_core::End::Front
            } else {
                rsz_core::End::Rear
            };
            let revolutions = power.blowers[end];
            // one with a recording of its stop is heard running down in that. A table of recordings follows the revolutions by itself
            let has_own_stop = voice.has_end && !voice.is_combined;
            let is_heard = revolutions > 1.0 && (power.blowers_on[end] || !has_own_stop);
            if is_heard {
                // one of a fixed speed whose sound has a beginning and an end needs no more of it
                let is_steady = fiz.engine.motor_blowers.speed < 0.0 && voice.has_bookends;
                let quantity = if is_steady { 1.0 } else { revolutions };
                let pitch = if voice.is_combined {
                    revolutions * 0.01
                } else {
                    voice.pitch_at(quantity)
                };
                voice.set(audio, voice.gain_at(quantity), pitch);
            }
            voice.hold_if(audio, is_heard);
        }
    }

    fn fans(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power) {
        let turns = power.resistor_fan;
        for voice in self.of(S::Ventilator) {
            if turns > 0.1 {
                voice.set(audio, voice.gain_at(turns), voice.pitch_at(turns));
            }
            voice.hold_if(audio, turns > 0.1);
        }
        if !is_diesel(fiz.engine.kind) {
            return;
        }
        let slots = [S::RadiatorFan, S::RadiatorFanAuxiliary];
        for (slot, turns) in slots.into_iter().zip(power.radiator_fans) {
            for voice in self.of(slot) {
                if turns > 0.1 {
                    // the fans go up to about 100: that is a half of the volume and a whole of the pitch
                    let gain = 0.5 + voice.gain_at(0.5 * turns * 0.01);
                    voice.set(audio, gain, 0.5 + voice.pitch_at(turns * 0.01));
                }
                voice.hold_if(audio, turns > 0.1);
            }
        }
    }

    fn gears(&mut self, audio: &mut Audio, speed: f64) {
        for voice in self.of(S::Transmission) {
            if speed > 0.1 {
                voice.set(audio, voice.gain_at(speed), voice.pitch_at(speed));
            }
            voice.hold_if(audio, speed > 0.1);
        }
    }

    fn genset(&mut self, audio: &mut Audio, fiz: &FizDef, power: &Power, tick: &Tick) {
        let genset = power.genset;
        let idle = fiz.power.genset.as_ref().map_or(0.0, |own| own.idle_revolutions);
        let memory = &mut self.memory.power;
        let cranks = !std::mem::replace(&mut memory.genset_cranks, genset.cranks) && genset.cranks;
        let stops = std::mem::replace(&mut memory.genset_is_on, genset.is_on) && !genset.is_on;
        for (happens, slot, other) in [
            (cranks, S::GensetIgnition, S::GensetShutdown),
            (stops, S::GensetShutdown, S::GensetIgnition),
        ] {
            if happens {
                self.stop(audio, other);
                for voice in self.of(slot) {
                    voice.set(audio, voice.gain_at(1.0), voice.pitch_at(1.0));
                    voice.exclusive(audio);
                }
            }
        }

        let own = self.first(S::Genset).map(|voice| {
            let normalizer = if voice.is_combined { RPM } else { 1.0 };
            let gain = if genset.is_on {
                voice.gain_at(genset.share)
            } else {
                0.0
            };
            (voice.pitch_at(genset.revolutions * normalizer), gain)
        });
        let (pitch, volume) = own.unwrap_or((1.0, 0.0));
        let memory = &mut self.memory.power;
        // by the time gone, and not by the picture
        let share = 1.0 - rsz_core::math::exp(-tick.dt / 0.058);
        memory.genset_volume = lerp(memory.genset_volume, volume, share);
        let mut rising = 0.0;
        if genset.is_on {
            let rpm = genset.revolutions * 60.0;
            if let Some(before) = memory.genset_rpm {
                let gains = rpm > 1.01 * idle * 60.0 && rpm - before > tick.dt;
                memory.genset_rise = rise(memory.genset_rise, gains, tick.dt);
                rising = 0.8 * memory.genset_rise;
            }
            memory.genset_rpm = Some(rpm);
        } else {
            (memory.genset_rpm, memory.genset_rise) = (None, 0.0);
        }
        let volume = memory.genset_volume;
        let mut replaced = 0.0;
        for voice in self.of(S::GensetRevving) {
            if rising > 0.02 {
                let own = if voice.is_combined {
                    replaced = rising;
                    pitch
                } else {
                    voice.pitch_at(1.0)
                };
                voice.set(audio, rising, own);
                voice.exclusive(audio);
            } else {
                voice.stop(audio);
            }
        }
        for voice in self.of(S::Genset) {
            if volume >= HEARD {
                voice.set(audio, (volume - replaced).max(0.0), pitch);
            }
            voice.hold_if(audio, volume >= HEARD);
        }
    }

    /// The relays of a frame.
    pub(super) fn relay(&mut self, audio: &mut Audio, now: &VehicleNoise, sound: VehicleSound, loud: bool) {
        let strength = if loud { 1.0 } else { 0.8 };
        let has_power = now.stock.definition.fiz.body.power != 0.0;
        let row = |position: i32| f64::from(position) * 0.01;
        let (slot, row) = match sound {
            VehicleSound::ShuntField if has_power => (S::MotorShuntField, row(now.power.positions[2])),
            VehicleSound::Relay if has_power => (S::MotorRelay, row(now.power.positions[1])),
            VehicleSound::Parallel if has_power => {
                let slot = if loud {
                    S::MotorWithoutResistors
                } else {
                    S::MotorParallel
                };
                for voice in self.of(slot) {
                    voice.once(audio);
                }
                return;
            }
            VehicleSound::Pneumatic => {
                for voice in self.of(S::PneumaticRelay) {
                    voice.set_gain(audio, strength);
                    voice.once(audio);
                }
                return;
            }
            VehicleSound::DoorPermit(side) => {
                // from the doors of the side it was given for
                let doors = &now.stock.mmd.locations.doors;
                for (at, voice) in self.of(S::DoorPermit).iter_mut().enumerate() {
                    if doors.get(at).is_some_and(|own| own.side == side_of(side)) {
                        voice.exclusive(audio);
                    }
                }
                return;
            }
            _ => return,
        };
        for voice in self.of(slot) {
            let pitch = if voice.is_combined {
                row
            } else {
                voice.pitch_at(1.0)
            };
            voice.set(audio, voice.gain_at(strength), pitch);
            voice.once(audio);
        }
    }
}

/// A value on its way to another one, up and down by at most so much.
fn towards(now: f64, goal: f64, up: f64, down: f64) -> f64 {
    if now > goal {
        (now - down).max(goal)
    } else {
        (now + up).min(goal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_audio::{AudioOptions, FolderFiles};
    use rsz_physics::types::Side as Doors;
    use rsz_vehicle::world::Stock;
    use rsz_vehicle_def::VehicleDef;
    use rsz_vehicle_def::mmd::{DeviceSound, DoorPlace, Mmd, Places, Side};
    use rsz_vehicle_def::sound::{Choice, SoundDef};

    #[test]
    fn a_rise_of_the_revolutions_comes_and_goes() {
        let mut heard = 0.0;
        for _ in 0..50 {
            heard = rise(heard, true, 0.02);
        }
        assert_eq!(heard, 1.25);
        for _ in 0..25 {
            heard = rise(heard, false, 0.02);
        }
        assert!(heard.abs() < 1e-9, "it is gone in half a second: {heard}");
        assert_eq!(towards(1.0, 0.0, 0.5, 0.25), 0.75);
        assert_eq!(towards(0.0, 0.3, 0.5, 0.25), 0.3);
    }

    #[test]
    fn engines_are_loud_by_their_kind() {
        let mut fiz = FizDef::default();
        let mut power = Power {
            revolutions: 10.0,
            power: 100.0,
            share: 0.5,
            fill: 0.7,
            ..Power::default()
        };
        fiz.body.power = 400.0;
        fiz.diesel.max_revolutions = 25.0;
        let mut of = |kind, power: &Power| {
            fiz.engine.kind = kind;
            engine_quantity(&fiz, power)
        };
        assert_eq!(of(EngineKind::ElectricSeriesMotor, &power), Some(700.0));
        assert_eq!(
            of(EngineKind::DieselElectric, &power),
            Some(0.25 * 0.25 + 0.75 * 0.5)
        );
        assert_eq!(of(EngineKind::DieselEngine, &power), Some(0.7));
        power.power = 0.0;
        assert_eq!(of(EngineKind::DieselEngine, &power), Some(0.4));
        power.revolutions = 0.0;
        assert_eq!(of(EngineKind::DieselEngine, &power), None);
    }

    /// A vehicle with a sound of a device at some places, all of its sources made, and its doors.
    fn rig(slot: S, sound: SoundDef, places: &[[f32; 3]]) -> (tempfile::TempDir, Audio, Rig, VehicleNoise) {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::create_dir(folder.path().join("sounds")).expect("a folder");
        for (name, level) in [("main", 3000), ("end", 2000)] {
            let file = rsz_audio::encode_wav(&[level; 2400], 1, 24_000);
            std::fs::write(folder.path().join(format!("sounds/{name}.wav")), file).expect("a file");
        }
        let mut mmd = Mmd::default();
        mmd.sounds.devices.insert(
            slot,
            DeviceSound {
                sound,
                places: Places::At(places.to_vec()),
            },
        );
        mmd.locations.doors = [(Side::Left, 1.5), (Side::Right, -1.5)]
            .map(|(side, across)| DoorPlace {
                side,
                place: [across, 2.0, 0.0],
            })
            .to_vec();
        let stock = Stock::new(
            VehicleDef {
                folder: String::new(),
                type_name: "made up".into(),
                fiz: rsz_physics::rig::wagon(),
                mmd,
            },
            None,
        )
        .expect("a vehicle");
        let mut audio = Audio::new(FolderFiles::new(folder.path()), AudioOptions::default());
        let mut rig = Rig::new(rsz_core::VehicleId(1), &stock);
        rig.grow(&mut audio, 0.0, usize::MAX);
        audio.bank().wait();
        let now = VehicleNoise {
            stock,
            own_train: false,
            run: Default::default(),
            power: Power::default(),
            devices: Default::default(),
            brakes: Default::default(),
            doors: Default::default(),
            locked: false,
            departure: false,
            horns: Default::default(),
            exchange: [false; 2],
        };
        (folder, audio, rig, now)
    }

    fn plays(rig: &mut Rig, slot: S) -> Vec<bool> {
        rig.of(slot).iter().map(|voice| voice.is_on).collect()
    }

    #[test]
    fn a_permit_is_heard_from_the_doors_of_its_side() {
        for (side, heard) in [(Doors::Left, [true, false]), (Doors::Right, [false, true])] {
            let places = [[1.5, 2.0, 0.0], [-1.5, 2.0, 0.0]];
            let (_folder, mut audio, mut rig, now) = rig(S::DoorPermit, SoundDef::single("main"), &places);
            rig.relay(&mut audio, &now, VehicleSound::DoorPermit(side), false);
            assert_eq!(plays(&mut rig, S::DoorPermit), heard, "{side:?}");
        }
    }

    #[test]
    fn a_blower_runs_down_in_its_own_recording_of_that_or_else_is_heard_till_it_stands() {
        let with_end = SoundDef {
            end: Some(Choice::One("end".into())),
            ..SoundDef::single("main")
        };
        for (sound, has_end) in [(SoundDef::single("main"), false), (with_end, true)] {
            let (_folder, mut audio, mut rig, now) = rig(S::MotorBlower, sound, &[[0.0, 1.0, 3.0]]);
            let fiz = now.stock.definition.fiz.clone();
            let mut hear = |revolutions, on| {
                let power = Power {
                    blowers: rsz_core::ByEnd::new(revolutions, 0.0),
                    blowers_on: rsz_core::ByEnd::new(on, false),
                    ..Power::default()
                };
                rig.blowers(&mut audio, &fiz, &power);
                plays(&mut rig, S::MotorBlower) == [true]
            };
            assert!(!hear(0.0, true), "about to turn");
            assert!(hear(1310.0, true));
            assert_eq!(hear(1310.0, false), !has_end, "it runs down");
            assert!(!hear(0.5, false));
        }
    }
}
