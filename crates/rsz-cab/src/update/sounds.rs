// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/sounds.cpp
//! The sounds which go on: the air of the valves, the brakes, riding, the clockwork of the speedometer, the buzzers.

use rsz_brakes::HandleKind;
use rsz_physics::body::braking::force_at_ratio;
use rsz_vehicle::world::network::VALVE_SOUNDS;
use rsz_vehicle_def::cab::CabSound;
use rsz_vehicle_def::sound::{Choice, Formula};

use super::Surroundings;
use crate::commands::is_radio_powered;
use crate::sound::{Loop, SoundCue, SoundSource, by};
use crate::work::Work;

/// The slip alarm sounds from this speed \[km/h\].
const MOVING: f64 = 1.0;
/// The air of the driver's valve which isn't let through any more dies away in this time, to a third or so \[s\].
const FADING: f64 = 0.1;
/// Quieter than this it has ended.
const SILENCE: f64 = 0.01;
/// Riding is heard from this speed \[km/h\].
const RIDING: f64 = 0.5;

fn lerp(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

/// The figures of a sound, without its files.
#[derive(Clone, Debug)]
struct Figures {
    amplitude: Formula,
    frequency: Formula,
    /// It is made of recordings for the values of a quantity, which the pitch gives instead.
    is_combined: bool,
    /// It has a recording of its own to end with.
    has_end: bool,
}

/// Whether a name drawn for a sound can be of the kind `begin|main|end` with something of its own for the end.
fn names_end(choice: &Choice) -> bool {
    match choice {
        Choice::One(name) => {
            let mut parts = name.split('|').filter(|part| !part.is_empty()).skip(1);
            matches!((parts.next(), parts.next()), (Some(main), Some(end)) if main != end)
        }
        Choice::Any(choices) => choices.iter().any(names_end),
    }
}

impl Figures {
    /// The volume and the pitch by the definition alone.
    fn plain(&self) -> Loop {
        Loop {
            gain: by(&self.amplitude, 1.0) as f32,
            pitch: by(&self.frequency, 1.0) as f32,
        }
    }
}

impl Work<'_> {
    pub(super) fn update_sounds(&mut self, around: &Surroundings, dt: f64) {
        self.hear_local_brake(dt);
        self.hear_brake_valve(around, dt);
        self.hear_blocks(around);
        self.hear_riding(around);
        self.hear_devices(around);
        self.hear_buzzers(around);
        self.hear_etcs(around);
    }

    fn definition_of(&self, sound: CabSound) -> Option<Figures> {
        self.cab.kit.sounds.get(&sound).map(|definition| Figures {
            amplitude: definition.amplitude.clone(),
            frequency: definition.frequency.clone(),
            is_combined: definition.main.is_none()
                && definition.set.is_none()
                && !definition.chunks.is_empty(),
            has_end: definition.end.is_some() && definition.end != definition.main
                || definition.set.as_ref().is_some_and(names_end),
        })
    }

    /// Keeps a sound going at a volume and with the pitch of its definition, or ends it.
    fn hold(&mut self, sound: CabSound, gain: Option<f64>) {
        let state = gain.map(|gain| Loop {
            gain: gain as f32,
            pitch: 1.0,
        });
        self.cab.noise.hold(sound, state);
    }

    /// Keeps the air of the driver's valve going while it is louder than a threshold. Then it fades out, or ends with its own recording.
    fn hold_above(&mut self, sound: CabSound, definition: &Figures, gain: f64, threshold: f64, dt: f64) {
        if gain > threshold {
            return self.hold(sound, Some(gain));
        }
        let before = self.cab.noise.looping(sound).filter(|_| !definition.has_end);
        let gain = before.map(|now| f64::from(now.gain) * rsz_core::math::exp(-dt.max(0.0) / FADING));
        self.hold(sound, gain.filter(|gain| *gain > SILENCE));
    }

    /// The independent brake lets its air out or in.
    fn hear_local_brake(&mut self, dt: f64) {
        let brakes = &self.occupied().air.brakes;
        let (pressure, cylinder) = (brakes.independent_cylinder_pressure, brakes.cylinder_pressure);
        if let Some(before) = self.cab.helpers.local_brake_pressure
            && dt > 0.0
        {
            let rate = 10.0 * (pressure - before) / dt;
            self.cab.helpers.local_brake_change = lerp(self.cab.helpers.local_brake_change, rate, 0.1);
        }
        self.cab.helpers.local_brake_pressure = Some(pressure);
        let change = self.cab.helpers.local_brake_change;
        let is_heard = change < -0.05 && pressure > cylinder - 0.05;
        self.hear_local_air(CabSound::LocalBrakeAir, is_heard, -change, dt);
        self.hear_local_air(CabSound::LocalBrakeFilling, change > 0.05, change, dt);
    }

    fn hear_local_air(&mut self, sound: CabSound, is_heard: bool, change: f64, dt: f64) {
        let Some(definition) = self.definition_of(sound) else {
            return;
        };
        if is_heard {
            let gain = by(&definition.amplitude, change * 0.05).clamp(0.0, 1.5);
            self.hold(sound, Some(gain));
        } else if let Some(now) = self.cab.noise.looping(sound) {
            // it doesn't end too abruptly
            let gain = (f64::from(now.gain) - 0.1 * dt).max(0.0);
            self.hold(sound, Some(gain).filter(|gain| *gain >= 0.05));
        }
    }

    /// The driver's valve. Two kinds tell their flows one by one.
    fn hear_brake_valve(&mut self, around: &Surroundings, dt: f64) {
        let kind = self.occupied_kind().brakes.handle;
        let flow = self.occupied().air.brakes.handle_flow;
        if matches!(kind, HandleKind::FV4a | HandleKind::FVel6) {
            let handle = &self.occupied().air.brakes.handle;
            let own = || VALVE_SOUNDS.map(|sound| handle.sound(sound));
            let flows = around.heard.map_or_else(own, |heard| heard.valve);
            let helpers = &mut self.cab.helpers;
            helpers.pipe_out = lerp(helpers.pipe_out, flows[0], 0.05);
            helpers.pipe_in = lerp(helpers.pipe_in, flows[1], 0.25);
            let (out, filling) = (helpers.pipe_out, helpers.pipe_in);
            for (sound, flow, is_flowing) in [
                (CabSound::BrakeValveAir, out * 0.25, out > 0.0),
                (CabSound::BrakeValveFilling, filling, filling > 0.0),
                (CabSound::BrakeValveEmergency, flows[2], true),
                (CabSound::BrakeValveControl, flows[3], true),
                (CabSound::BrakeValveTiming, flows[4], true),
            ] {
                let Some(definition) = self.definition_of(sound) else {
                    continue;
                };
                let gain = if is_flowing {
                    0.5 * by(&definition.amplitude, flow)
                } else {
                    0.0
                };
                self.hold_above(sound, &definition, gain, 0.05, dt);
            }
            return;
        }
        let helpers = &mut self.cab.helpers;
        helpers.pipe_out = (4.0 * helpers.pipe_out + flow.max(0.0)) / 5.0;
        helpers.pipe_in = (4.0 * helpers.pipe_in + flow.min(0.0)) / 5.0;
        let (out, filling) = (helpers.pipe_out, helpers.pipe_in);
        if let Some(definition) = self.definition_of(CabSound::BrakeValveAir) {
            let gain = if out > 0.0 {
                by(&definition.amplitude, 2.0 * out)
            } else {
                0.0
            };
            self.hold_above(CabSound::BrakeValveAir, &definition, gain, 0.05, dt);
        }
        if let Some(definition) = self.definition_of(CabSound::BrakeValveFilling) {
            let gain = if filling < 0.0 {
                by(&definition.amplitude, -filling)
            } else {
                0.0
            };
            self.hold_above(CabSound::BrakeValveFilling, &definition, gain, 0.01, dt);
        }
    }

    /// How hard the blocks press, of the most they can.
    fn block_ratio(&self) -> f64 {
        let (definition, state) = (self.occupied_kind(), self.occupied());
        let whole = force_at_ratio(definition, state, 1.0, state.body.speed);
        let blocks =
            f64::from(definition.fiz.wheels.axles) * f64::from(definition.fiz.brakes.blocks_per_axle.max(1));
        let most = (whole / blocks).max(1.0);
        let ratio = state.air.brakes.unit_force / most;
        if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn hear_blocks(&mut self, around: &Surroundings) {
        let Some(definition) = self.definition_of(CabSound::BrakeFriction) else {
            return;
        };
        let speed = self.occupied().body.speed;
        if self.occupied().air.brakes.unit_force <= 10.0 || speed <= 0.05 {
            self.cab.noise.hold(CabSound::BrakeFriction, None);
            return;
        }
        let share = speed / (1.0 + self.occupied_kind().fiz.body.max_speed);
        let loudness = (self.block_ratio() * lerp(0.4, 1.0, share)).max(0.0).sqrt();
        // from outside it is muted and not ended, or it would begin anew with its opening
        let gain = if around.is_listener_outside {
            0.0
        } else {
            by(&definition.amplitude, loudness)
        };
        let state = Loop {
            gain: gain as f32,
            pitch: by(&definition.frequency, speed) as f32,
        };
        self.cab.noise.hold(CabSound::BrakeFriction, Some(state));
    }

    /// The wind, the hum, the wheels and the swaying bogies, heard in a closed cab only.
    fn hear_riding(&mut self, around: &Surroundings) {
        let speed = self.occupied().body.speed;
        let highest = self.occupied_kind().fiz.body.max_speed;
        let is_heard = !around.is_listener_outside && !around.is_window_open && speed > RIDING;
        let turning = self.occupied().body.wheels.revolutions.abs() > 0.01;
        let braking = if turning {
            1.0 + 0.125 * self.block_ratio()
        } else {
            1.0
        };
        let track = lerp(0.8, 1.2, (f64::from(around.track_quality) / 20.0).clamp(0.0, 1.0));
        for sound in [
            CabSound::Wind,
            CabSound::ResonanceNoise,
            CabSound::RunningNoise,
            CabSound::HuntingNoise,
        ] {
            let Some(definition) = self.definition_of(sound) else {
                continue;
            };
            let is_of_wheels = matches!(sound, CabSound::RunningNoise | CabSound::HuntingNoise);
            let sways = sound != CabSound::HuntingNoise || around.hunting > 0.0;
            if !is_heard || !sways {
                self.cab.noise.hold(sound, None);
                continue;
            }
            let combined = definition.is_combined;
            // the pitch of a set of recordings is the value they are for
            let normalizer = if combined || !is_of_wheels {
                highest * 0.01
            } else {
                1.0
            };
            let pitch = by(&definition.frequency, speed * normalizer);
            // between a half and the whole of it
            let mut gain = by(&definition.amplitude, lerp(speed / (1.0 + highest), 1.0, 0.5));
            if is_of_wheels {
                gain *= braking * track;
                if !combined {
                    gain *= (speed / 25.0).clamp(0.0, 1.0);
                }
            }
            let is_loud = gain > 0.05;
            if sound == CabSound::HuntingNoise {
                gain *= around.hunting.clamp(0.0, 1.0);
            }
            let state = Loop {
                gain: gain as f32,
                pitch: pitch as f32,
            };
            self.cab.noise.hold(sound, is_loud.then_some(state));
        }
    }

    /// The rain, the slip alarm, the clockwork, and what is always there.
    fn hear_devices(&mut self, around: &Surroundings) {
        if self.definition_of(CabSound::Fade).is_some() {
            self.hold(CabSound::Fade, Some(1.0));
        }
        if self.definition_of(CabSound::SlipAlarm).is_some() {
            let slips = self.controlled().body.wheels.slipping && self.occupied().body.speed > MOVING;
            self.hold(CabSound::SlipAlarm, slips.then_some(1.0));
        }
        if let Some(definition) = self.definition_of(CabSound::Rain) {
            let is_heard = around.rain > 0.0 && !around.is_listener_outside && !around.is_window_open;
            let pitch = if definition.is_combined {
                around.overcast - 1.0
            } else {
                1.0
            };
            let state = Loop {
                gain: definition.plain().gain,
                pitch: pitch as f32,
            };
            self.cab.noise.hold(CabSound::Rain, is_heard.then_some(state));
        }
        if let Some(definition) = self.definition_of(CabSound::Tachometer) {
            let tachometer = self.cab.tachometer;
            if tachometer.winding >= super::FULLY_WOUND as f32 {
                let mut state = definition.plain();
                if definition.is_combined {
                    state.pitch = tachometer.speed * 0.01;
                }
                self.cab.noise.hold(CabSound::Tachometer, Some(state));
            } else if tachometer.winding < 1.0 {
                self.cab.noise.hold(CabSound::Tachometer, None);
            }
        }
        if self.definition_of(CabSound::RadioStop).is_some() {
            let calls = is_radio_powered(self)
                && around
                    .heard
                    .map_or_else(|| self.is_radio_stop_on(), |heard| heard.calls.radio_stop);
            self.hold(CabSound::RadioStop, calls.then_some(1.0));
        }
    }

    /// The radio-stop brakes the train.
    pub(super) fn is_radio_stop_on(&self) -> bool {
        self.occupied()
            .security
            .protection
            .radio_stop_state()
            .is_braking()
    }

    fn hear_buzzers(&mut self, around: &Surroundings) {
        let has_power = self.has_low_voltage();
        let security = &self.occupied().security.protection.security;
        let (vigilance, cab_signal) = around.heard.map_or_else(
            || (security.is_beeping(), security.is_cab_signal_beeping()),
            |heard| (heard.calls.vigilance, heard.calls.cab_signal),
        );
        for (sound, beeps) in [
            (CabSound::Buzzer, vigilance),
            (CabSound::CabSignalBuzzer, cab_signal),
        ] {
            let state = self.definition_of(sound).map(|definition| definition.plain());
            self.cab.noise.hold(sound, state.filter(|_| beeps && has_power));
        }
        // the train has gone its whole length since the button was pressed
        let has_passed = f64::from(self.cab.distance_counter) > self.cab.consist.length;
        if let Some(definition) = self
            .definition_of(CabSound::DistanceCounter)
            .filter(|_| has_passed && has_power)
        {
            self.cab.distance_counter = -1.0;
            self.cue(CabSound::DistanceCounter, &definition);
        }
    }

    fn cue(&mut self, sound: CabSound, definition: &Figures) {
        self.cab.noise.cue(SoundCue {
            source: SoundSource::Cab(sound),
            is_exclusive: true,
            gain: definition.plain().gain,
        });
    }

    fn hear_etcs(&mut self, around: &Surroundings) {
        let has_power = self.has_low_voltage();
        let events = match self.occupied().security.protection.atp.etcs() {
            Some(etcs) => {
                let mut sounds = self.cab.etcs_sounds;
                let events = match around.heard {
                    // it works on the machine which moves the vehicle
                    Some(heard) => sounds.follow(heard.etcs, has_power),
                    None => sounds.update(etcs, has_power),
                };
                self.cab.etcs_sounds = sounds;
                events
            }
            None => return,
        };
        for (sound, goes_off) in [
            (CabSound::EtcsInfo, events.information),
            (CabSound::EtcsOverspeed, events.overspeed),
        ] {
            if let Some(definition) = self.definition_of(sound).filter(|_| goes_off) {
                self.cue(sound, &definition);
            }
        }
        let warning = self
            .definition_of(CabSound::EtcsWarning)
            .map(|definition| definition.plain());
        self.cab
            .noise
            .hold(CabSound::EtcsWarning, warning.filter(|_| events.warning));
    }
}
