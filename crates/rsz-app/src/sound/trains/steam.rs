// SPDX-License-Identifier: MPL-2.0
//! What is heard of a steam locomotive: the beats of its exhaust and the steam which comes out of it. The original has no such sounds;
//! the keys are ours, and a vehicle whose `.mmd` names none of them is as silent as before.

use rsz_audio::Audio;
use rsz_vehicle_def::mmd::SoundSlot as S;

use super::{Rig, Tick, lerp};
use crate::world::running::noises::Steam;

/// Less steam than this isn't heard. It is the step the numbers are told to other machines in.
const LEAST: f64 = 0.02;
/// The shares a steady noise comes up and dies away by with each picture. It comes at once and lasts from one beat to the next one.
const COMES: f64 = 0.25;
const GOES: f64 = 0.03;
/// More beats than this between two looks aren't heard one by one: the locomotive was put there, or a drive was gone on from.
const MOST_BEATS: u32 = 8;

/// The steady noises, in the order of [`quantities`].
const STEADY: [S; 5] = [
    S::SteamBlast,
    S::SteamSafetyValves,
    S::SteamBlower,
    S::SteamCocks,
    S::SteamInjectors,
];

fn quantities(steam: &Steam) -> [f64; 5] {
    [
        steam.blast,
        steam.safety_valves,
        steam.blower,
        steam.cocks,
        steam.injectors,
    ]
}

/// What the rules remember of it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Memory {
    beats: Option<u32>,
    steady: [f64; 5],
}

impl Memory {
    /// Whether the exhaust beat since the last look.
    fn beats(&mut self, beats: u32) -> bool {
        let before = self.beats.replace(beats);
        before.is_some_and(|before| (1..=MOST_BEATS).contains(&beats.wrapping_sub(before)))
    }
}

/// A steady noise on its way to what it is now.
fn eased(before: f64, now: f64, tick: &Tick) -> f64 {
    lerp(before, now, tick.share(if now > before { COMES } else { GOES }))
}

impl Rig {
    pub(super) fn steam(&mut self, audio: &mut Audio, steam: &Steam, tick: &Tick) {
        if self.memory.power.steam.beats(steam.beats) {
            for voice in self.of(S::SteamBeat) {
                voice.set(audio, voice.gain_at(steam.beat), voice.pitch_at(1.0));
                voice.once(audio);
            }
        }
        for (number, (slot, now)) in STEADY.into_iter().zip(quantities(steam)).enumerate() {
            let level = &mut self.memory.power.steam.steady[number];
            *level = eased(*level, now, tick);
            let level = *level;
            for voice in self.of(slot) {
                if level > LEAST {
                    voice.set(audio, voice.gain_at(level), voice.pitch_at(1.0));
                }
                voice.hold_if(audio, level > LEAST);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beat_is_heard_when_their_number_grows() {
        let mut memory = Memory::default();
        // not those before one came near, nor those of a drive gone on from
        let heard = [40, 40, 41, 43, 43, 20, 21, 400, 401].map(|beats| memory.beats(beats));
        assert_eq!(heard, [false, false, true, true, false, false, true, false, true]);
        memory.beats = Some(u32::MAX);
        assert!(memory.beats(0), "their number goes round");
    }

    #[test]
    fn the_blast_lasts_from_beat_to_beat() {
        let tick = Tick {
            dt: 0.02,
            ear: rsz_core::glam::DVec3::ZERO,
            outside: true,
            cab_runs: false,
        };
        let mut level = 0.0;
        for _ in 0..10 {
            level = eased(level, 1.0, &tick);
        }
        assert!(level > 0.95, "{level}");
        for _ in 0..10 {
            level = eased(level, 0.0, &tick);
        }
        assert!(level > 0.5, "a fifth of a second later: {level}");
        for _ in 0..150 {
            level = eased(level, 0.0, &tick);
        }
        assert!(level < LEAST, "and then it is gone: {level}");
    }
}
