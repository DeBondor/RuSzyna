// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/sounds.cpp (renderLoadExchangeSounds to renderDerailmentSounds, play_mirror_sounds), vehicle/dynamic/update.cpp (updateAxleClatter)
//! Wheels, curves, doors, horns, couplers.

use rsz_audio::Audio;
use rsz_core::End;
use rsz_physics::event::CouplerSound;
use rsz_physics::types::{Horns, Side};
use rsz_scenery::Surroundings;
use rsz_vehicle::animation::mirrors::MirrorMove;
use rsz_vehicle_def::fiz::Couplings;
use rsz_vehicle_def::mmd::{Side as Place, SoundSlot as S};

use super::{Rig, Tick, lerp};
use crate::world::running::noises::{Run, VehicleNoise};

/// What the rules remember of a vehicle.
#[derive(Debug, Default)]
pub(super) struct Memory {
    locked: Option<bool>,
    /// It hasn't moved since it stood.
    stands: bool,
    /// It scraped over the ground.
    scrapes: bool,
}

/// How much louder the wheels are for what is around the track.
fn echo(surroundings: Surroundings) -> f64 {
    match surroundings {
        Surroundings::Tunnel => 1.3,
        Surroundings::Bridge => 1.5,
        _ => 1.0,
    }
}

/// How loud the squeal of a curve is.
pub(super) fn curve(run: &Run) -> f64 {
    if run.speed <= 5.0 || run.radius * run.radius <= 1.0 || run.radius.abs() >= 15_000.0 {
        return 0.0;
    }
    let sharp = run.on_switch && run.radius.abs() < 1500.0;
    run.lateral.abs() * lerp(0.5, 1.0, (run.speed / 40.0).clamp(0.0, 1.0)) * if sharp { 100.0 } else { 1.0 }
}

pub(super) fn side_of(side: Side) -> Place {
    match side {
        Side::Left => Place::Left,
        Side::Right => Place::Right,
    }
}

impl Rig {
    pub(super) fn body(&mut self, audio: &mut Audio, now: &VehicleNoise, tick: &Tick) {
        for (slot, works) in [S::Unloading, S::Loading].into_iter().zip(now.exchange) {
            if works {
                self.exclusive(audio, slot);
            } else {
                self.stop(audio, slot);
            }
        }
        self.hold_if(audio, S::DepartureSignal, now.departure);
        self.doors(audio, now);
        for (slot, horn) in [
            (S::Horn1, Horns::LOW),
            (S::Horn2, Horns::HIGH),
            (S::Horn3, Horns::THIRD),
        ] {
            self.hold_if(audio, slot, now.horns.has(horn));
        }
        self.running(audio, now, tick);
        self.flats(audio, now);
        let squeal = curve(&now.run);
        for voice in self.of(S::Curve) {
            if squeal > 0.05 {
                let pitch = if voice.is_combined {
                    now.run.speed * 0.01
                } else {
                    voice.pitch_at(1.0)
                };
                voice.set(audio, 2.5 * squeal, pitch);
            }
            voice.hold_if(audio, squeal > 0.05);
        }
        self.start_jolt(audio, &now.run);
        if now.run.scrapes {
            self.memory.body.scrapes = true;
            self.hold_if(audio, S::Derailment, true);
        } else if std::mem::take(&mut self.memory.body.scrapes) {
            self.stop(audio, S::Derailment);
        }
    }

    fn doors(&mut self, audio: &mut Audio, now: &VehicleNoise) {
        let stock = std::sync::Arc::clone(&now.stock);
        let places = &stock.mmd.locations.doors;
        let turns = !stock.definition.fiz.doors.step_shifts;
        for side in Side::BOTH {
            let door = &now.doors[side];
            // it waits for its step, unless that one turns out of the way
            let opens = door.opening && (!door.unfolding || turns) && door.position < 0.5;
            let closes = door.closing && door.position > 0.0;
            let step_in = door.folding && door.step < 1.0;
            for (happens, slot, other) in [
                (opens, S::DoorOpen, S::DoorClose),
                (closes, S::DoorClose, S::DoorOpen),
                (door.unfolding, S::DoorStepOpen, S::DoorStepClose),
                (step_in, S::DoorStepClose, S::DoorStepOpen),
            ] {
                if !happens {
                    continue;
                }
                let is_there = |at: usize| places.get(at).is_some_and(|own| own.side == side_of(side));
                for (at, voice) in self.of(slot).iter_mut().enumerate() {
                    if is_there(at) {
                        voice.exclusive(audio);
                    }
                }
                for (at, voice) in self.of(other).iter_mut().enumerate() {
                    if is_there(at) {
                        voice.stop(audio);
                    }
                }
            }
            let has_own = !places.is_empty() && self.first(S::DoorOpen).is_some();
            if !has_own && (opens || closes) && self.door_moves != Some((side, opens)) {
                // a vehicle whose files have no sound for its doors
                self.door_moves = Some((side, opens));
                let across = match side {
                    Side::Left => 0.5,
                    Side::Right => -0.5,
                } * stock.definition.fiz.body.width;
                self.own_door(audio, rsz_core::glam::DVec3::new(across, 1.5, 0.0), opens);
            } else if !door.opening && !door.closing && self.door_moves.is_some_and(|own| own.0 == side) {
                self.door_moves = None;
            }
        }
        let before = self.memory.body.locked.replace(now.locked);
        if before.is_some_and(|before| before != now.locked) {
            let slot = if now.locked { S::DoorLock } else { S::DoorUnlock };
            self.exclusive(audio, slot);
        }
    }

    /// The noise of the wheels as it is heard outside. Who sits in the cab of the train hears what the cab has instead.
    fn running(&mut self, audio: &mut Audio, now: &VehicleNoise, tick: &Tick) {
        let highest = now.stock.definition.fiz.body.max_speed;
        let run = &now.run;
        let is_heard = run.speed > 0.5 && !(now.own_train && tick.cab_runs);
        let outside = tick.outside;
        let mut gain = 0.0;
        let mut pitch = 1.0;
        if let Some(first) = self.first(S::RunningNoise).filter(|_| is_heard) {
            let normalizer = if first.is_combined { highest * 0.01 } else { 1.0 };
            pitch = first.pitch_at(run.speed * normalizer);
            gain = first.gain_at(run.speed) * (1.0 + 0.125 * now.brakes.grinding);
            gain *= lerp(0.8, 1.2, (f64::from(run.quality) / 20.0).clamp(0.0, 1.0));
            if !first.is_combined {
                gain *= (run.speed / 40.0).clamp(0.0, 1.0);
            }
            gain *= echo(run.surroundings);
        }
        for voice in self.of(S::RunningNoise) {
            if gain > 0.05 {
                voice.set(audio, gain, pitch);
                voice.hold(audio);
            } else {
                // its last recording isn't played to who only looks from elsewhere now
                voice.end(audio, !is_heard && !outside);
            }
        }
    }

    fn flats(&mut self, audio: &mut Audio, now: &VehicleNoise) {
        let definition = &now.stock.definition;
        let run = &now.run;
        let is_heard = definition.category_flag() == 1 && run.speed > 1.0 && run.flat > 5.0;
        let share = run.speed / definition.fiz.body.max_speed;
        for voice in self.of(S::WheelFlat) {
            if is_heard && share.is_finite() {
                let strength = (1.0 + share + (run.flat / 60.0).clamp(0.0, 1.0)) / 3.0;
                voice.set(audio, voice.gain_at(strength), voice.pitch_at(run.wheels));
            }
            voice.hold_if(audio, is_heard);
        }
    }

    fn start_jolt(&mut self, audio: &mut Audio, run: &Run) {
        if run.acceleration.abs() < 0.01 || run.speed < 0.01 {
            self.memory.body.stands = true;
        }
        let pulls = if run.velocity > 0.0 {
            run.acceleration > 0.1
        } else {
            // as in the original, for one which goes backwards also slowing down
            run.acceleration < 0.1
        };
        if self.memory.body.stands && pulls && run.speed > 1.0 && run.speed < 15.0 {
            self.memory.body.stands = false;
            self.exclusive(audio, S::StartJolt);
        }
    }

    /// A wheelset passed a joint.
    pub(super) fn clatter(&mut self, audio: &mut Audio, now: &VehicleNoise, axle: usize, volume: f32) {
        if let Some(voice) = self.wheels.get_mut(axle).and_then(Option::as_mut) {
            let pitch = if voice.is_combined {
                now.run.speed * 0.01
            } else {
                1.0
            };
            voice.set(audio, f64::from(volume), pitch);
            voice.once(audio);
        }
    }

    /// Something happened at an end.
    pub(super) fn coupler(&mut self, audio: &mut Audio, end: End, sound: CouplerSound, loud: bool) {
        let at = usize::from(end == End::Rear);
        let (usual, louder) = match sound {
            CouplerSound::BufferClash => (S::BufferClash, S::BufferClashLoud),
            CouplerSound::Stretch => (S::CouplerStretch, S::CouplerStretchLoud),
            CouplerSound::AdapterAttached => return self.once_at(audio, S::CouplerAdapterAttach, at),
            CouplerSound::AdapterRemoved => return self.once_at(audio, S::CouplerAdapterDetach, at),
            CouplerSound::Attached(couplings) => {
                return self.couplings(audio, couplings, at, 0);
            }
            CouplerSound::Detached(couplings) => {
                return self.couplings(audio, couplings, at, 1);
            }
        };
        let slot = if loud && self.first(louder).is_some() {
            louder
        } else {
            usual
        };
        if let Some(voice) = self.of(slot).get_mut(at) {
            voice.set_gain(audio, 1.0);
            voice.exclusive(audio);
        }
    }

    fn couplings(&mut self, audio: &mut Audio, couplings: Couplings, at: usize, which: usize) {
        for (kind, slots) in [
            (Couplings::COUPLER, [S::CouplerAttach, S::CouplerDetach]),
            (Couplings::BRAKE_HOSE, [S::BrakeHoseAttach, S::BrakeHoseDetach]),
            (Couplings::MAIN_HOSE, [S::MainHoseAttach, S::MainHoseDetach]),
            (Couplings::CONTROL, [S::ControlAttach, S::ControlDetach]),
            (Couplings::GANGWAY, [S::GangwayAttach, S::GangwayDetach]),
            (Couplings::HEATING, [S::HeatingAttach, S::HeatingDetach]),
        ] {
            if couplings.has(kind) {
                self.once_at(audio, slots[which], at);
            }
        }
    }

    fn once_at(&mut self, audio: &mut Audio, slot: S, at: usize) {
        if let Some(voice) = self.of(slot).get_mut(at) {
            voice.once(audio);
        }
    }

    /// A mirror sets off.
    pub(super) fn mirror(
        &mut self,
        audio: &mut Audio,
        now: &VehicleNoise,
        (side, end): (Side, End),
        set_off: MirrorMove,
    ) {
        let (goes, ends) = match set_off {
            MirrorMove::Unfolding => (S::MirrorOpen, S::MirrorClose),
            MirrorMove::Folding => (S::MirrorClose, S::MirrorOpen),
        };
        let mirrors = &now.stock.mmd.locations.mirrors;
        for (at, mirror) in mirrors.iter().enumerate() {
            if mirror.side != side_of(side) || mirror.is_front != (end == End::Front) {
                continue;
            }
            if let Some(other) = self.of(ends).get_mut(at) {
                other.stop(audio);
            }
            if let Some(own) = self.of(goes).get_mut(at) {
                own.exclusive(audio);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_squeals_by_its_acceleration_and_a_switch_far_more() {
        let mut run = Run {
            speed: 40.0,
            radius: 300.0,
            lateral: 0.2,
            ..Run::default()
        };
        assert!((curve(&run) - 0.2).abs() < 1e-12);
        run.on_switch = true;
        assert!((curve(&run) - 20.0).abs() < 1e-9);
        run.radius = -2000.0;
        assert!((curve(&run) - 0.2).abs() < 1e-12, "a wide one is no sharp switch");
        run.speed = 10.0;
        assert!((curve(&run) - 0.2 * 0.625).abs() < 1e-12);
        for straight in [0.0, 0.5, 20_000.0] {
            run.radius = straight;
            assert_eq!(curve(&run), 0.0);
        }
    }
}
