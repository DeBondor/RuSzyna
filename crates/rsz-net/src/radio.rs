// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): radiophone/airwaves.h (the multiplayer branch)
//! How well one radio hears another, and the order in a voice which came over the network. The sound itself is opaque here.

use crate::packet::Voice;
use rsz_core::PlayerId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// The channels of the sets of the railway at 150 MHz.
pub const CHANNELS: std::ops::RangeInclusive<u8> = 1..=10;
/// Of two who speak at once an FM set follows the nearer one alone if the other is this many times as far.
const CAPTURED: f64 = 1.5;
/// Nearer than this, m, they are all the same: both are far more than a set needs.
const CLOSEST: f64 = 100.0;

/// A radio set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioKind {
    /// In a cab: only for somebody who sits in one.
    #[default]
    Cab,
    /// Carried along.
    Handheld,
    /// At a station: needs `Permission::Station`.
    Station,
}

/// How far a set reaches, m.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reach {
    /// Clear up to here.
    pub clear: f64,
    /// Nothing beyond.
    pub lost: f64,
}

impl RadioKind {
    /// The numbers for two cabs are those of the C++. The others are assumed: a small aerial in the hand, a high mast.
    pub fn reach(self) -> Reach {
        match self {
            RadioKind::Cab => Reach {
                clear: 5_000.0,
                lost: 10_000.0,
            },
            RadioKind::Handheld => Reach {
                clear: 1_500.0,
                lost: 3_000.0,
            },
            RadioKind::Station => Reach {
                clear: 15_000.0,
                lost: 25_000.0,
            },
        }
    }

    /// Between two sets the better one decides for both ways: a mast hears as far as it's heard.
    pub fn reach_to(self, other: Self) -> Reach {
        let (own, others) = (self.reach(), other.reach());
        if own.lost >= others.lost { own } else { others }
    }
}

impl Reach {
    /// 1 for a clear voice, less with noise in it, 0 for nothing at all.
    pub fn signal_at(self, distance: f64) -> f32 {
        if distance <= self.clear {
            1.0
        } else if distance < self.lost {
            ((self.lost - distance) / (self.lost - self.clear)) as f32
        } else {
            0.0
        }
    }
}

/// Whether a voice from `distance` isn't heard behind another one from `nearest`, both in metres.
pub fn is_captured(distance: f64, nearest: f64) -> bool {
    distance.max(CLOSEST) >= CAPTURED * nearest.max(CLOSEST)
}

/// A radio set as its owner has it switched. Who hasn't told anything has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadioSet {
    pub on: bool,
    pub kind: RadioKind,
    pub channel: u8,
}

/// What to play next of a voice.
#[derive(Clone, Debug, PartialEq)]
pub enum Playback {
    /// Nothing is there, or it isn't time yet.
    Wait,
    Frame(Voice),
    /// A frame didn't come: the decoder has to fill the gap.
    Missing,
    /// The one who spoke has finished.
    End,
}

struct Talk {
    number: u16,
    next: u16,
    waiting: BTreeMap<u16, Voice>,
    /// The moment the frame `next` is due.
    due: f64,
    last_came: f64,
}

/// Puts the frames of the voices in order, waits a little for the ones which are late, and gives them at an even pace.
pub struct VoiceBuffer {
    talks: HashMap<PlayerId, Talk>,
    /// The last talk of each which is over, and since when: a late frame of it, or its end told once more, doesn't begin it again.
    over: HashMap<PlayerId, (u16, f64)>,
    frame: f64,
    delay: f64,
}

/// The most who speak at once, and the most frames which wait for one of them.
const MOST_TALKS: usize = 32;
const MOST_FRAMES: usize = 64;
/// After this long without a frame a talk is over though its end didn't come, s.
const TALK_LOST: f64 = 0.5;
/// So long after a talk its number may be used again, s.
const OVER_FOR: f64 = 2.0;

impl VoiceBuffer {
    /// `frame`: how long one frame sounds, s. `delay`: how long a talk waits before it begins, s; 0.08 on a good line.
    pub fn new(frame: f64, delay: f64) -> Self {
        Self {
            talks: HashMap::new(),
            over: HashMap::new(),
            frame: frame.max(0.001),
            delay,
        }
    }

    /// A frame has come. A frame of a new talk ends the one before.
    pub fn add(&mut self, voice: Voice, now: f64) {
        self.over.retain(|_, (_, since)| now - *since < OVER_FOR);
        if self
            .over
            .get(&voice.from)
            .is_some_and(|(talk, _)| *talk == voice.talk)
        {
            return;
        }
        let known = self.talks.get(&voice.from);
        // half of the numbers are after the one at hand, and half before
        let is_after = |a: u16, b: u16| a != b && a.wrapping_sub(b) < 0x8000;
        let new = match known {
            None => true,
            Some(talk) if talk.number == voice.talk => false,
            Some(talk) => {
                if !is_after(voice.talk, talk.number) && now - talk.last_came < 10.0 {
                    return;
                }
                true
            }
        };
        if new {
            if known.is_none() && self.talks.len() >= MOST_TALKS {
                return;
            }
            self.talks.insert(
                voice.from,
                Talk {
                    number: voice.talk,
                    next: voice.number,
                    waiting: BTreeMap::new(),
                    due: now + self.delay,
                    last_came: now,
                },
            );
        }
        let Some(talk) = self.talks.get_mut(&voice.from) else {
            return;
        };
        talk.last_came = now;
        // before anything was played, an earlier frame may still come in front
        if voice.number < talk.next && now < talk.due && talk.waiting.len() < MOST_FRAMES {
            talk.next = voice.number;
        }
        if voice.number >= talk.next && talk.waiting.len() < MOST_FRAMES {
            talk.waiting.insert(voice.number, voice);
        }
    }

    /// The next of what this player says. To be asked until it says `Wait`.
    pub fn next(&mut self, from: PlayerId, now: f64) -> Playback {
        let Some(talk) = self.talks.get_mut(&from) else {
            return Playback::Wait;
        };
        if now < talk.due {
            return Playback::Wait;
        }
        if talk.waiting.is_empty() {
            if now - talk.last_came > TALK_LOST {
                self.over.insert(from, (talk.number, now));
                self.talks.remove(&from);
                return Playback::End;
            }
            // it dried up: the frame which comes next is waited for a little again
            talk.due = now + self.frame;
            return Playback::Wait;
        }
        talk.due += self.frame;
        if now - talk.due > 1.0 {
            // nobody asked for a long time
            talk.due = now;
        }
        let number = talk.next;
        talk.next = talk.next.saturating_add(1);
        match talk.waiting.remove(&number) {
            Some(voice) => {
                if voice.last {
                    self.over.insert(from, (voice.talk, now));
                    self.talks.remove(&from);
                    if voice.data.is_empty() {
                        return Playback::End;
                    }
                }
                Playback::Frame(voice)
            }
            None => Playback::Missing,
        }
    }

    /// Who speaks at the moment.
    pub fn speakers(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.talks.keys().copied()
    }

    /// The player is gone, or isn't to be heard any more.
    pub fn forget(&mut self, player: PlayerId) {
        self.talks.remove(&player);
        self.over.remove(&player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounded::Bytes;
    use crate::packet::VoiceWay;

    fn frame(talk: u16, number: u16, last: bool) -> Voice {
        Voice {
            from: PlayerId(3),
            way: VoiceWay::Radio { channel: 4 },
            distance: 100,
            talk,
            number,
            last,
            data: Bytes::new(vec![number as u8; 4]).unwrap(),
        }
    }

    #[test]
    fn a_signal_fades_with_the_distance() {
        let reach = RadioKind::Cab.reach_to(RadioKind::Handheld);
        assert_eq!(reach.signal_at(4_999.0), 1.0);
        assert!((reach.signal_at(7_500.0) - 0.5).abs() < 1e-6);
        assert_eq!(reach.signal_at(10_000.0), 0.0);
        assert_eq!(reach.signal_at(f64::NAN), 0.0);
        assert!(is_captured(3_000.0, 2_000.0) && !is_captured(2_900.0, 2_000.0));
        assert!(!is_captured(140.0, 10.0));
    }

    #[test]
    fn frames_are_played_in_their_order_and_a_gap_is_told() {
        let mut buffer = VoiceBuffer::new(0.02, 0.08);
        for (number, at) in [(1, 0.0), (0, 0.01), (3, 0.03), (3, 0.03), (5, 0.05), (4, 0.06)] {
            buffer.add(frame(1, number, number == 5), at);
        }
        assert_eq!(buffer.next(PlayerId(3), 0.05), Playback::Wait);
        let mut heard = Vec::new();
        let mut now = 0.08;
        while buffer.speakers().count() > 0 {
            match buffer.next(PlayerId(3), now) {
                Playback::Frame(voice) => heard.push(Some(voice.number)),
                Playback::Missing => heard.push(None),
                Playback::Wait => now += 0.01,
                Playback::End => break,
            }
        }
        assert_eq!(heard, [Some(0), Some(1), None, Some(3), Some(4), Some(5)]);
        assert!((now - 0.18).abs() < 0.011, "{now}");
        // the end of it comes once more
        buffer.add(frame(1, 6, true), now);
        assert_eq!(buffer.speakers().count(), 0);
        // a talk without its end is over after a while
        buffer.add(frame(2, 0, false), 1.0);
        assert!(matches!(buffer.next(PlayerId(3), 1.1), Playback::Frame(_)));
        assert_eq!(buffer.next(PlayerId(3), 1.2), Playback::Wait);
        assert_eq!(buffer.next(PlayerId(3), 1.6), Playback::End);
    }

    #[test]
    fn a_flood_of_voices_is_bounded() {
        let mut buffer = VoiceBuffer::new(0.02, 0.08);
        for player in 0..1000 {
            for number in 0..200 {
                buffer.add(
                    Voice {
                        from: PlayerId(player),
                        ..frame(1, number, false)
                    },
                    0.0,
                );
            }
        }
        assert_eq!(buffer.talks.len(), MOST_TALKS);
        assert!(
            buffer
                .talks
                .values()
                .all(|talk| talk.waiting.len() <= MOST_FRAMES)
        );
    }
}
