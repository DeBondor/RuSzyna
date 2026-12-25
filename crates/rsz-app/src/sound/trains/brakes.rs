// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/sounds.cpp (renderAuxiliarySounds to renderSpringBrakeSounds)
//! The converter, the compressors and the like, and the brakes.

use rsz_audio::Audio;
use rsz_vehicle_def::fiz::{CompressorSupply, EngineKind, FizDef};
use rsz_vehicle_def::mmd::SoundSlot as S;

use super::{Rig, Tick, lerp};
use crate::world::running::noises::{Brakes, VehicleNoise};

/// The converter goes so far below and above its usual pitch.
const CONVERTER: (f64, f64) = (0.75, 1.25);
/// The steps the pressure of the cylinders is heard in, and those of the electropneumatic brake.
const STEPS: [f64; 2] = [15.0, 50.0];

/// What the rules remember of a vehicle.
#[derive(Debug, Default)]
pub(super) struct Memory {
    cylinder: Option<f64>,
    release: f64,
    electric: Option<f64>,
    electric_timers: [f64; 2],
    emergency: f64,
    spring: Option<bool>,
}

/// The step of a pressure ratio.
fn step(count: f64, ratio: f64) -> i32 {
    (count * ratio) as i32
}

impl Rig {
    pub(super) fn devices(&mut self, audio: &mut Audio, now: &VehicleNoise) {
        let stock = std::sync::Arc::clone(&now.stock);
        let fiz = &stock.definition.fiz;
        let devices = &now.devices;
        for voice in self.of(S::Converter) {
            if let Some(voltage) = devices.converter {
                let pitch = if fiz.engine.kind == EngineKind::ElectricSeriesMotor {
                    let share = voltage / line_voltage(fiz);
                    // it keeps its pitch as the voltage goes, or it would jump
                    (voltage > 0.0 && share.is_finite()).then(|| share * voice.pitch_at(1.0))
                } else {
                    Some(voice.pitch_at(1.0))
                };
                if let Some(pitch) = pitch {
                    voice.set_pitch(audio, pitch.clamp(CONVERTER.0, CONVERTER.1));
                }
            }
            voice.hold_if(audio, devices.converter.is_some());
        }
        self.hold_if(audio, S::BrakingResistorFan, devices.braking_fans);
        self.compressor(audio, now, fiz);
        self.hold_if(audio, S::SmallCompressor, devices.small_compressor);
        let turns = now.power.revolutions.abs();
        let is_diesel = matches!(
            fiz.engine.kind,
            EngineKind::DieselEngine | EngineKind::DieselElectric
        );
        let heats = devices.heating && (!is_diesel || turns > 0.01);
        for voice in self.of(S::Heater) {
            if heats {
                let pitch = if voice.is_combined {
                    turns * 60.0 * 0.01
                } else {
                    1.0
                };
                voice.set_pitch(audio, pitch);
            }
            voice.hold_if(audio, heats);
        }
        self.hold_if(audio, S::Battery, devices.battery);
        self.hold_if(audio, S::Sand, devices.sand);
    }

    fn compressor(&mut self, audio: &mut Audio, now: &VehicleNoise, fiz: &FizDef) {
        let works = now.devices.compressor;
        let has_idle = self.first(S::CompressorIdle).is_some();
        let pitch = (fiz.air.compressor.supply == CompressorSupply::Engine).then(|| {
            // recorded with the engine running idle
            let factor = now.power.highest / now.power.idle * now.power.share;
            if factor.is_finite() {
                factor.clamp(0.5, 2.5)
            } else {
                1.0
            }
        });
        for (slot, presses) in [(S::Compressor, true), (S::CompressorIdle, false)] {
            for voice in self.of(slot) {
                if works.is_some()
                    && let Some(pitch) = pitch
                {
                    voice.set_pitch(audio, pitch);
                }
                let own = works.is_some_and(|working| !has_idle || working == presses);
                voice.hold_if(audio, own);
            }
        }
    }

    pub(super) fn brakes(&mut self, audio: &mut Audio, now: &VehicleNoise, tick: &Tick) {
        let stock = std::sync::Arc::clone(&now.stock);
        let fiz = &stock.definition.fiz;
        let brakes = &now.brakes;
        let highest = fiz.brakes.max_cylinder_pressure.loaded.max(1.0);
        let ratio = brakes.cylinder.max(0.0) / highest;
        self.cylinder(audio, ratio, highest);
        self.electropneumatic(audio, fiz, brakes, tick);
        self.emergency(audio, brakes, tick);
        self.release(audio, brakes, ratio, tick);
        self.slip(audio, fiz, now);
        self.friction(audio, fiz, now, tick);
        let before = self.memory.brakes.spring.replace(brakes.spring);
        if before.is_some_and(|before| before != brakes.spring) {
            let (goes, ends) = if brakes.spring {
                (S::SpringBrakeOn, S::SpringBrakeOff)
            } else {
                (S::SpringBrakeOff, S::SpringBrakeOn)
            };
            self.stop(audio, ends);
            self.exclusive(audio, goes);
        }
    }

    /// The pistons of the cylinders move.
    fn cylinder(&mut self, audio: &mut Audio, ratio: f64, highest: f64) {
        let Some(before) = self.memory.brakes.cylinder else {
            return;
        };
        for slot in [S::BrakeCylinderRise, S::BrakeCylinderFall] {
            self.rewind(audio, slot);
        }
        let now = step(STEPS[0], ratio);
        let change = now - step(STEPS[0], before.max(0.0) / highest);
        let slot = match change {
            0 => return,
            1.. => S::BrakeCylinderRise,
            _ => S::BrakeCylinderFall,
        };
        for voice in self.of(slot) {
            let pitch = if voice.is_combined {
                f64::from(now) * 0.01
            } else {
                voice.pitch_at(1.0)
            };
            voice.set_pitch(audio, pitch);
            voice.once(audio);
        }
    }

    fn electropneumatic(&mut self, audio: &mut Audio, fiz: &FizDef, brakes: &Brakes, tick: &Tick) {
        let Some([pressure, asked, dynamic]) = brakes.electric else {
            return;
        };
        let most = &fiz.brakes.max_cylinder_pressure;
        let highest = most.local.max(1.0);
        if let Some(before) = self.memory.brakes.electric {
            let wanted = asked.max(dynamic / most.loaded);
            let ratio = (pressure.max(0.0) / highest).min(if wanted.is_nan() { asked } else { wanted });
            for slot in [S::EpBrakeRise, S::EpBrakeFall] {
                self.rewind(audio, slot);
            }
            for timer in &mut self.memory.brakes.electric_timers {
                *timer += tick.dt;
            }
            let [rises, falls] = self.memory.brakes.electric_timers;
            let now = step(STEPS[1], ratio);
            let change = now - step(STEPS[1], before.max(0.0) / highest);
            let row = f64::from(if change > 0 { now } else { -change }) * 0.01;
            let slot = if change > 0 && rises > 0.05 {
                self.memory.brakes.electric_timers[0] = 0.0;
                Some(S::EpBrakeRise)
            } else if change < 0 && falls > 0.3 {
                self.memory.brakes.electric_timers[1] = 0.0;
                Some(S::EpBrakeFall)
            } else {
                None
            };
            for voice in slot.map(|slot| self.of(slot)).into_iter().flatten() {
                let pitch = if voice.is_combined {
                    row
                } else {
                    voice.pitch_at(1.0)
                };
                voice.set_pitch(audio, pitch);
                voice.once(audio);
            }
        }
        if self.memory.brakes.electric_timers.contains(&0.0) {
            self.memory.brakes.electric = Some(pressure.min(asked * highest));
        }
    }

    /// The air leaves by the emergency valve.
    fn emergency(&mut self, audio: &mut Audio, brakes: &Brakes, tick: &Tick) {
        let flow = brakes.emergency_flow;
        let memory = &mut self.memory.brakes;
        if flow > 0.025 {
            memory.emergency = if memory.emergency == 0.0 {
                flow
            } else {
                lerp(memory.emergency, flow, tick.share(0.1))
            };
            let strength = memory.emergency.clamp(0.0, 1.0) + (0.1 * brakes.pipe).clamp(0.0, 0.5);
            for voice in self.of(S::EmergencyBrake) {
                let gain = voice.gain_at(strength.clamp(0.0, 1.0));
                voice.set(audio, gain, voice.pitch_at(1.0));
                voice.hold(audio);
            }
        } else if flow < 0.015 {
            memory.emergency = 0.0;
            self.stop(audio, S::EmergencyBrake);
        }
    }

    /// The air leaves the cylinders, by the valve or by the releaser.
    fn release(&mut self, audio: &mut Audio, brakes: &Brakes, ratio: f64, tick: &Tick) {
        let memory = &mut self.memory.brakes;
        if let Some(before) = memory.cylinder
            && tick.dt > 0.0
        {
            let rate = (before - brakes.cylinder) / tick.dt;
            memory.release = lerp(memory.release, rate, tick.share(0.05));
        }
        memory.cylinder = Some(brakes.cylinder);
        let change = memory.release;
        for voice in self.of(S::BrakeRelease) {
            if change > 0.05 && ratio > 0.05 {
                let factor = f64::from(voice.amplitude.factor);
                voice.set_gain(audio, factor * change * (0.25 + 0.75 * ratio));
                voice.hold(audio);
            } else if voice.is_on {
                // it doesn't end too abruptly
                let gain = (voice.gain() - 0.5 * tick.dt).max(0.0);
                voice.set_gain(audio, gain);
                if gain < 0.05 {
                    voice.stop(audio);
                }
            }
        }
        for voice in self.of(S::Releaser) {
            if brakes.releaser {
                voice.set_gain(audio, (brakes.cylinder * 1.25).clamp(0.0, 1.0));
            }
            voice.hold_if(audio, brakes.releaser);
        }
    }

    /// The wheels slide.
    fn slip(&mut self, audio: &mut Audio, fiz: &FizDef, now: &VehicleNoise) {
        let share = now.run.speed / fiz.body.max_speed;
        for voice in self.of(S::WheelSlip) {
            if !now.run.slipping {
                voice.stop(audio);
            } else if now.brakes.force > 100.0 && now.run.speed > 1.0 && share.is_finite() {
                voice.set_gain(audio, voice.gain_at(share));
                voice.hold(audio);
            }
        }
    }

    /// The blocks grind, and squeal.
    fn friction(&mut self, audio: &mut Audio, fiz: &FizDef, now: &VehicleNoise, tick: &Tick) {
        let (speed, ratio) = (now.run.speed, now.brakes.grinding);
        let grinds = now.brakes.force > 10.0 && speed > 0.05;
        for voice in self.of(S::BrakeFriction) {
            if grinds {
                let share = lerp(0.4, 1.0, speed / (1.0 + fiz.body.max_speed));
                let gain = voice.gain_at((ratio * share).max(0.0).sqrt());
                voice.set(audio, gain, voice.pitch_at(speed));
            }
            voice.hold_if(audio, grinds);
        }
        for voice in self.of(S::BrakeSqueal) {
            let mut volume;
            if speed > 2.5 {
                volume = voice.gain_at(lerp(-1.0, 1.0, ratio));
                if volume > 0.075 {
                    let pitch = if voice.is_combined {
                        speed * 0.01
                    } else {
                        voice.pitch_at(1.0)
                    };
                    voice.set(audio, volume, pitch);
                    voice.hold(audio);
                }
            } else {
                volume = (voice.gain() - voice.gain() * 2.5 * tick.dt).max(0.0);
                if voice.is_on {
                    voice.set_gain(audio, volume);
                } else {
                    volume = 0.0;
                }
            }
            if volume < 0.05 {
                voice.stop(audio);
            }
        }
    }
}

/// The voltage the converter has its usual pitch at: that of all the motors in a row \[V\].
fn line_voltage(fiz: &FizDef) -> f64 {
    let last = usize::try_from(fiz.series.resistor_positions).ok();
    let row = last.and_then(|last| fiz.series.resistors.get(last));
    fiz.power.nominal_voltage * f64::from(row.map_or(0, |row| row.motors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressures_go_by_steps() {
        assert_eq!(step(STEPS[0], 0.99), 14);
        assert_eq!(step(STEPS[0], 1.0), 15);
        assert_eq!(step(STEPS[1], 0.5), 25);
        assert_eq!(step(STEPS[1], f64::NAN), 0);
    }
}
