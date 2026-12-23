// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): radiophone/talk.h (the multiplayer branch)
//! The key of a voice: whether it goes out now and why not, and the numbers of its frames.
//!
//! Nothing here records or encodes: whoever has the microphone opens it while `wants_microphone()` says so, and gives each frame of
//! the encoder to `frame()`. So a voice can only go out while a key is held.

use crate::bounded::Bytes;
use crate::crew::HOST;
use crate::packet::{Voice, VoiceWay};
use std::collections::VecDeque;

/// The longest talk in one go, s: a key which got stuck doesn't take the channel for good.
pub const LONGEST_TALK: f64 = 60.0;
/// So long after a talk its end goes out once more, s: when the first one got lost, the others would take the channel for busy yet.
/// After the other time they have noticed by themselves.
const END_REPEATED: f64 = 0.1;
const END_OUTDATED: f64 = 0.5;

/// How the microphone is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MicrophoneState {
    #[default]
    Closed,
    Opening,
    Listening,
    Failed,
}

/// Whether a voice goes out, or what is in its way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TalkState {
    /// The key isn't held.
    #[default]
    Idle,
    Sending,
    OpeningMicrophone,
    /// Nobody would hear it: no session, a radio which is off, or no train to speak through.
    NoWay,
    /// The host has muted the player, or the role has no voice.
    NotAllowed,
    NoMicrophone,
    /// The key has to be let go of first.
    TooLong,
}

/// How things stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TalkConditions {
    /// The way of this key. None if there is none now.
    pub way: Option<VoiceWay>,
    pub allowed: bool,
    pub microphone: MicrophoneState,
}

/// One key: the radio, or the voice through the air. Two of them need numbers of talks of their own (`Talker::new`).
#[derive(Clone, Debug)]
pub struct Talker {
    held: bool,
    state: TalkState,
    wants_microphone: bool,
    since: f64,
    way: Option<VoiceWay>,
    talk: u16,
    number: u16,
    now: f64,
    out: VecDeque<Voice>,
    /// The end which goes out once more, and since when the talk is over.
    end: Option<(Voice, f64)>,
}

impl Talker {
    /// `talk`: the number before the one of the first talk. Better a random one: after a restart of the game the others still know
    /// the last ones.
    pub fn new(talk: u16) -> Self {
        Self {
            held: false,
            state: TalkState::Idle,
            wants_microphone: false,
            since: 0.0,
            way: None,
            talk,
            number: 0,
            now: 0.0,
            out: VecDeque::new(),
            end: None,
        }
    }

    /// The key is held. The repeats of a key do no harm.
    pub fn press(&mut self) {
        self.held = true;
    }

    /// The key is let go of. What the encoder still has is to be given with `frame()` before.
    pub fn release(&mut self) {
        self.held = false;
        self.wants_microphone = false;
        self.go_to(TalkState::Idle);
    }

    /// Why a voice goes out or not.
    pub fn state(&self) -> TalkState {
        self.state
    }

    /// Whether the microphone is to be open.
    pub fn wants_microphone(&self) -> bool {
        self.wants_microphone
    }

    /// How things stand in this frame. `now`: s, never going back.
    pub fn update(&mut self, conditions: TalkConditions, now: f64) {
        self.now = now;
        self.wants_microphone = self.held
            && self.state != TalkState::TooLong
            && conditions.allowed
            && conditions.way.is_some();
        let was_sending = self.state == TalkState::Sending;
        self.go_to(self.decide(conditions));
        if self.state != TalkState::Sending {
            self.repeat_end();
            return;
        }
        if !was_sending {
            self.since = now;
        }
        if now - self.since >= LONGEST_TALK {
            self.wants_microphone = false;
            self.go_to(TalkState::TooLong);
            return;
        }
        if was_sending && self.way == conditions.way {
            return;
        }
        // the minute goes on with another channel: that's no pause
        self.finish();
        self.way = conditions.way;
        self.talk = self.talk.wrapping_add(1);
        self.end = None;
    }

    fn decide(&self, conditions: TalkConditions) -> TalkState {
        if !self.held {
            TalkState::Idle
        } else if self.state == TalkState::TooLong {
            TalkState::TooLong
        } else if conditions.way.is_none() {
            TalkState::NoWay
        } else if !conditions.allowed {
            TalkState::NotAllowed
        } else {
            match conditions.microphone {
                MicrophoneState::Failed => TalkState::NoMicrophone,
                MicrophoneState::Listening => TalkState::Sending,
                MicrophoneState::Closed | MicrophoneState::Opening => TalkState::OpeningMicrophone,
            }
        }
    }

    fn go_to(&mut self, state: TalkState) {
        if self.state == TalkState::Sending && state != TalkState::Sending {
            self.finish();
        }
        self.state = state;
    }

    fn voice(&self, last: bool, data: Bytes<{ crate::packet::MAX_VOICE }>) -> Option<Voice> {
        Some(Voice {
            // the host fills in who and how far
            from: HOST,
            way: self.way?,
            distance: 0,
            talk: self.talk,
            number: self.number,
            last,
            data,
        })
    }

    /// The next frame of the encoder, 20 ms of the voice. False if it isn't sent: nothing goes out now, or it's too long.
    pub fn frame(&mut self, data: &[u8]) -> bool {
        if self.state != TalkState::Sending || data.is_empty() {
            return false;
        }
        let Some(voice) = Bytes::new(data.to_vec()).and_then(|data| self.voice(false, data)) else {
            return false;
        };
        self.out.push_back(voice);
        self.number = self.number.wrapping_add(1);
        true
    }

    fn finish(&mut self) {
        // a talk in which nothing was said needs no end: nobody has heard of it
        if self.number > 0
            && let Some(end) = self.voice(true, Bytes::default())
        {
            self.out.push_back(end.clone());
            self.end = Some((end, self.now));
        }
        self.number = 0;
    }

    /// Not together with the first one, or both would get lost at once.
    fn repeat_end(&mut self) {
        let Some((end, ended)) = &self.end else { return };
        let passed = self.now - ended;
        if passed < END_REPEATED {
            return;
        }
        if passed < END_OUTDATED {
            self.out.push_back(end.clone());
        }
        self.end = None;
    }

    /// The next frame to be sent: `ClientSession::speak()`, `HostSession::speak()`.
    pub fn next(&mut self) -> Option<Voice> {
        self.out.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIO: VoiceWay = VoiceWay::Radio { channel: 3 };

    fn ready(way: VoiceWay) -> TalkConditions {
        TalkConditions {
            way: Some(way),
            allowed: true,
            microphone: MicrophoneState::Listening,
        }
    }

    fn speaking() -> Talker {
        let mut talker = Talker::new(7);
        talker.press();
        talker.update(ready(RADIO), 0.0);
        assert_eq!(talker.state(), TalkState::Sending);
        talker
    }

    /// The talk, the number and whether it's the last one of all which goes out.
    fn out(talker: &mut Talker) -> Vec<(u16, u16, bool)> {
        std::iter::from_fn(|| talker.next())
            .map(|voice| {
                assert_eq!(voice.last, voice.data.is_empty());
                (voice.talk, voice.number, voice.last)
            })
            .collect()
    }

    #[test]
    fn a_talk_has_numbers_and_an_end_which_goes_out_twice() {
        let mut talker = speaking();
        assert!(talker.frame(&[1; 60]) && talker.frame(&[2; 60]));
        assert!(!talker.frame(&[0; 2000]) && !talker.frame(&[]));
        talker.release();
        assert_eq!(out(&mut talker), [(8, 0, false), (8, 1, false), (8, 2, true)]);
        // not together with the first; the set may be switched off by now
        talker.update(ready(RADIO), 0.05);
        assert_eq!(out(&mut talker), []);
        talker.update(TalkConditions::default(), 0.12);
        assert_eq!(out(&mut talker), [(8, 2, true)]);
        talker.update(ready(RADIO), 0.25);
        assert_eq!(out(&mut talker), []);
        // nothing goes out without the key
        assert!(!talker.frame(&[1; 60]));
        assert!(!talker.wants_microphone());
    }

    #[test]
    fn the_end_does_not_go_out_again_when_there_is_no_use_in_it() {
        // nothing was said
        let mut talker = speaking();
        talker.release();
        talker.update(ready(RADIO), 0.12);
        assert_eq!(out(&mut talker), []);
        // the next talk has begun
        let mut talker = speaking();
        talker.frame(&[1]);
        talker.release();
        out(&mut talker);
        talker.press();
        talker.update(ready(RADIO), 0.05);
        talker.update(ready(RADIO), 0.12);
        assert_eq!(out(&mut talker), []);
        // the others have noticed long ago
        let mut talker = speaking();
        talker.frame(&[1]);
        talker.release();
        out(&mut talker);
        talker.update(ready(RADIO), 20.0);
        assert_eq!(out(&mut talker), []);
    }

    #[test]
    fn the_state_says_what_is_in_the_way() {
        let mut talker = Talker::new(u16::MAX);
        let mut now = TalkConditions::default();
        talker.update(now, 0.0);
        assert_eq!(talker.state(), TalkState::Idle);
        talker.press();
        talker.update(now, 0.1);
        assert_eq!(talker.state(), TalkState::NoWay);
        assert!(!talker.wants_microphone() && !talker.frame(&[1]));
        now.way = Some(VoiceWay::Near);
        talker.update(now, 0.2);
        assert_eq!(talker.state(), TalkState::NotAllowed);
        now.allowed = true;
        talker.update(now, 0.3);
        assert_eq!(talker.state(), TalkState::OpeningMicrophone);
        assert!(talker.wants_microphone());
        now.microphone = MicrophoneState::Listening;
        talker.update(now, 0.4);
        assert!(talker.frame(&[1]));
        assert_eq!(out(&mut talker), [(0, 0, false)]);
        // a microphone which fails ends the talk, and isn't asked again until the key is
        now.microphone = MicrophoneState::Failed;
        talker.update(now, 0.5);
        assert_eq!(talker.state(), TalkState::NoMicrophone);
        assert_eq!(out(&mut talker), [(0, 1, true)]);
        // muted in the middle of a word
        let mut talker = speaking();
        talker.frame(&[1]);
        talker.update(
            TalkConditions {
                allowed: false,
                ..ready(RADIO)
            },
            1.0,
        );
        assert_eq!(out(&mut talker), [(8, 0, false), (8, 1, true)]);
    }

    #[test]
    fn another_channel_is_another_talk() {
        let mut talker = speaking();
        talker.frame(&[1]);
        talker.update(ready(VoiceWay::Radio { channel: 4 }), 1.0);
        talker.frame(&[1]);
        let voices: Vec<Voice> = std::iter::from_fn(|| talker.next()).collect();
        assert_eq!(voices.len(), 3);
        assert!(voices[1].last && voices[1].way == RADIO);
        assert_eq!(voices[2].way, VoiceWay::Radio { channel: 4 });
        assert_eq!((voices[2].talk, voices[2].number), (9, 0));
    }

    #[test]
    fn a_key_which_got_stuck_sends_for_a_minute() {
        let mut talker = speaking();
        talker.frame(&[1]);
        talker.update(ready(RADIO), LONGEST_TALK - 0.1);
        assert_eq!(talker.state(), TalkState::Sending);
        talker.update(ready(VoiceWay::Near), LONGEST_TALK - 0.05);
        talker.frame(&[1]);
        talker.update(ready(VoiceWay::Near), LONGEST_TALK);
        assert_eq!(talker.state(), TalkState::TooLong);
        assert!(!talker.wants_microphone() && !talker.frame(&[1]));
        out(&mut talker);
        talker.update(ready(RADIO), LONGEST_TALK + 5.0);
        assert_eq!((talker.state(), out(&mut talker)), (TalkState::TooLong, vec![]));
        talker.release();
        talker.press();
        talker.update(ready(RADIO), LONGEST_TALK + 6.0);
        assert_eq!(talker.state(), TalkState::Sending);
    }
}
