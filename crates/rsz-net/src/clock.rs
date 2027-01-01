// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/session_clock.cpp, network/session_clock.h
//! The time of the session, the same on all machines to within some milliseconds, and the time of the world by it.
//!
//! `SessionClock` is the original's. `WorldClock` isn't: there each machine tells how its own simulation goes.
//!
//! `now` is everywhere the steady clock of this machine in seconds, from whatever moment it counts.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// An answer counts for this long, s: the clocks of two machines drift apart by less than a millisecond in it.
const ANSWER_KEPT: f64 = 20.0;
const MOST_ANSWERS: usize = 64;
/// Answers which contradict one another by more than this are from before and after the clock of the host was set, s.
const ANSWER_SLACK: f64 = 0.002;
/// How much faster or slower the clock may go while it makes up for an error, and how long that takes, s.
const SLEW_RATE: f64 = 0.05;
const SLEW_TIME: f64 = 2.0;
/// An error made up for at once, s: the slewing would take too long.
const JUMP: f64 = 0.5;
/// ... and one which is no more than a guess put right, before the first good answer, s.
const JUMP_OF_GUESS: f64 = 0.03;
/// An answer is a good one when it leaves no more than this open, s.
const GOOD_ANSWER: f64 = 0.15;
/// After so many answers it's no guess any more either: a slow line has no good ones, and the clock would leap for as long as one plays.
const ENOUGH_ANSWERS: usize = 8;
/// A welcome isn't on its way for longer than this, or the clock of the host isn't the one it was before the connection was lost, s.
const LONGEST_WELCOME: f64 = 15.0;

#[derive(Clone, Copy, Debug)]
struct Answer {
    /// The session time less the time of this machine is between these two: the answer was given after it was asked for,
    /// and before it came.
    least: f64,
    most: f64,
    came: f64,
}

/// Seconds since the host opened the session. The host's follows its own clock; a client works out from the answers to its
/// pings how far the host's is from its own. It never goes back, and a small error is made up for by going slightly
/// faster or slower: 10 ms are 0.3 m at 100 km/h.
#[derive(Clone, Debug, Default)]
pub struct SessionClock {
    answers: VecDeque<Answer>,
    offset: f64,
    target: f64,
    time: f64,
    last: f64,
    running: bool,
    /// No good answer has come so far.
    guess: bool,
}

impl SessionClock {
    /// The host, and a client with the time from the welcome: the session time is `session` at the moment `now`, or a little more. What
    /// is known already is kept if it goes with that.
    pub fn start(&mut self, session: f64, now: f64) {
        self.last = now;
        // started again after a lost connection: the welcome was on its way for a while, so it knows less than what was found out before.
        // Both clocks have gone on since
        let behind = self.offset - (session - now);
        if !self.answers.is_empty() && behind > -ANSWER_SLACK && behind < LONGEST_WELCOME {
            return;
        }
        self.guess = true;
        self.answers.clear();
        self.offset = session - now;
        self.target = self.offset;
        // a clock started again after a lost connection doesn't go back either
        self.time = if self.running {
            self.time.max(session)
        } else {
            session
        };
        self.running = true;
    }

    /// A client: the clock of the host said `session` at some moment between `sent` and `now`.
    pub fn sample(&mut self, sent: f64, session: f64, now: f64) {
        if now < sent {
            return;
        }
        self.answers.retain(|known| known.came >= now - ANSWER_KEPT);
        if self.answers.len() >= MOST_ANSWERS {
            self.answers.pop_front();
        }
        self.answers.push_back(Answer {
            least: session - now,
            most: session - sent,
            came: now,
        });
        while self.answers.len() > 1 && self.least() > self.most() + ANSWER_SLACK {
            self.answers.pop_front();
        }
        // the quickest way there and the quickest way back needn't be of the same ping
        self.target = 0.5 * (self.least() + self.most());
    }

    fn least(&self) -> f64 {
        self.answers
            .iter()
            .fold(f64::NEG_INFINITY, |found, one| found.max(one.least))
    }

    fn most(&self) -> f64 {
        self.answers
            .iter()
            .fold(f64::INFINITY, |found, one| found.min(one.most))
    }

    /// Goes on to the moment `now`.
    pub fn advance(&mut self, now: f64) {
        if !self.running {
            return;
        }
        let elapsed = (now - self.last).max(0.0);
        self.last = now;
        let error = self.target - self.offset;
        if error.abs() > if self.guess { JUMP_OF_GUESS } else { JUMP } {
            self.offset = self.target;
        } else {
            let most = SLEW_RATE * elapsed;
            self.offset += (error * (elapsed / SLEW_TIME).min(1.0)).clamp(-most, most);
        }
        self.time = self.time.max(now + self.offset);
        if self.guess && !self.answers.is_empty() {
            self.guess = self.answers.len() < ENOUGH_ANSWERS && self.most() - self.least() > GOOD_ANSWER;
        }
    }

    /// The session time as of the last `advance()`.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Seconds there and back, the best of the last answers. None while there is no answer.
    pub fn round_trip(&self) -> Option<f64> {
        self.answers
            .iter()
            .map(|one| one.most - one.least)
            .min_by(f64::total_cmp)
    }
}

/// How the time of the world goes by the time of the session. The world stands in a pause and runs faster with the time
/// sped up, and everything which moves is stamped with its time. The host tells it as a state and not as a switch, so
/// that nobody can get stuck in a pause.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldClock {
    /// The world was at `world` when the session was at `session`, s.
    pub session: f64,
    pub world: f64,
    /// Seconds of the world in a second, when it isn't paused.
    pub speed: f64,
    pub paused: bool,
    /// The clock of the scenery at the same moment: milliseconds since the beginning of 1970, in the time of the place.
    pub calendar_ms: i64,
}

impl Default for WorldClock {
    fn default() -> Self {
        Self {
            session: 0.0,
            world: 0.0,
            speed: 1.0,
            paused: false,
            calendar_ms: 0,
        }
    }
}

impl WorldClock {
    /// The fastest the time may be made to go.
    pub const MAX_SPEED: f64 = 100.0;

    /// Seconds of the world in a second of the session.
    pub fn rate(&self) -> f64 {
        if self.paused { 0.0 } else { self.speed }
    }

    /// The time of the world when the session is at `session`.
    pub fn world_at(&self, session: f64) -> f64 {
        self.world + (session - self.session) * self.rate()
    }

    /// The clock of the scenery when the session is at `session`, in milliseconds since the beginning of 1970.
    pub fn calendar_at(&self, session: f64) -> i64 {
        let passed = (session - self.session) * self.rate() * 1000.0;
        self.calendar_ms.saturating_add(passed as i64)
    }

    /// The same clock going on from the moment `session`, with another speed or pause.
    pub fn changed(&self, session: f64, speed: f64, paused: bool) -> Self {
        Self {
            session,
            world: self.world_at(session),
            speed,
            paused,
            calendar_ms: self.calendar_at(session),
        }
    }

    /// Whether the numbers can be those of a clock.
    pub fn is_sound(&self) -> bool {
        let fits = |value: f64| (0.0..=1e8).contains(&value);
        fits(self.session)
            && fits(self.world)
            && (0.0..=Self::MAX_SPEED).contains(&self.speed)
            // the years 1600 to 2500 or so
            && self.calendar_ms.unsigned_abs() < 17_000_000_000_000
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::Rng;

    /// Runs a client's clock against the host's for two minutes and gives the median and the worst error after 10 s, s.
    fn errors(there: (f64, f64), back: (f64, f64)) -> (f64, f64) {
        let mut line = Rng::named(5, "line");
        let mut clock = SessionClock::default();
        // the clock of this machine is 1000 s behind and runs 20 ppm fast
        let own = |t: f64| t * 1.000_02 - 1000.0;
        clock.start(0.05, own(0.1));
        let mut answers: Vec<(f64, f64, f64)> = Vec::new();
        let (mut next, mut errors) = (0.1, Vec::new());
        let mut t = 0.1;
        while t < 120.0 {
            t += 0.016;
            if t >= next {
                next += 0.5;
                let asked = t + line.range(there.0, there.1);
                answers.push((asked + line.range(back.0, back.1), own(t), asked));
            }
            answers.retain(|(comes, sent, session)| {
                if *comes <= t {
                    clock.sample(*sent, *session, own(t));
                }
                *comes > t
            });
            let before = clock.time();
            clock.advance(own(t));
            assert!(clock.time() >= before, "it went back");
            if t > 10.0 {
                errors.push((clock.time() - t).abs());
            }
        }
        errors.sort_by(f64::total_cmp);
        (errors[errors.len() / 2], *errors.last().unwrap())
    }

    #[test]
    fn the_clocks_agree_within_milliseconds() {
        let (median, worst) = errors((0.01, 0.04), (0.01, 0.04));
        assert!(median < 0.006 && worst < 0.015, "{median} {worst}");
        // half of the difference between the two ways can't be told by any clock of this kind
        let (median, worst) = errors((0.01, 0.02), (0.04, 0.07));
        assert!(median < 0.022 && worst < 0.03, "{median} {worst}");
    }

    #[test]
    fn a_big_error_is_made_up_for_at_once() {
        let mut clock = SessionClock::default();
        clock.start(5.0, 0.0);
        clock.sample(1.0, 100.0, 1.02);
        clock.advance(1.02);
        assert!((clock.time() - 100.01).abs() < 0.02);
        assert!((clock.round_trip().unwrap() - 0.02).abs() < 1e-9);
        // an answer from the future of this clock says nothing
        clock.sample(5.0, 0.0, 4.0);
        assert!((clock.round_trip().unwrap() - 0.02).abs() < 1e-9);
    }

    #[test]
    fn a_connection_made_again_keeps_what_is_known() {
        let mut clock = SessionClock::default();
        clock.start(0.0, 1000.0);
        for ping in 0..20 {
            let sent = 1001.0 + f64::from(ping);
            clock.sample(sent, sent - 1000.0 + 0.02, sent + 0.04);
            clock.advance(sent + 0.04);
        }
        assert!((clock.time() - 20.04).abs() < 0.003);
        // the welcome was on its way for two seconds
        clock.start(28.0, 1030.0);
        clock.advance(1030.0);
        assert!((clock.time() - 30.0).abs() < 0.003, "{}", clock.time());
        // the clock of another session is another one
        clock.start(500.0, 1031.0);
        clock.advance(1031.0);
        assert!((clock.time() - 500.0).abs() < 1e-9);
    }

    #[test]
    fn a_guess_is_put_right_at_once() {
        let mut clock = SessionClock::default();
        // the welcome took 0.2 s
        clock.start(5.0, 0.2);
        clock.advance(0.2);
        clock.sample(0.3, 5.32, 0.34);
        clock.advance(0.34);
        assert!((clock.time() - 5.34).abs() < 0.001, "{}", clock.time());
        // and from then on it only goes a little faster
        clock.sample(0.5, 5.62, 0.54);
        let before = clock.time();
        clock.advance(0.54);
        assert!(clock.time() - before < 0.2 * 1.06);
    }

    #[test]
    fn a_guess_ends_on_a_slow_line_too() {
        // there and back it takes 0.2 s at the best: no answer leaves less open than that. After a minute the way there gets shorter
        let mut line = Rng::named(7, "line");
        let mut clock = SessionClock::default();
        clock.start(0.0, 0.25);
        let (mut leaps, mut last) = (Vec::new(), None);
        let mut answers: Vec<(f64, f64, f64)> = Vec::new();
        let (mut next, mut pings) = (0.25, 0);
        for step in 13..6000 {
            let now = f64::from(step) * 0.02;
            if now >= next {
                pings += 1;
                next = now + if pings < 8 { 0.1 } else { 0.5 };
                let there = if now < 60.0 { 0.15 } else { 0.05 };
                let asked = now + there + line.range(0.0, 0.2);
                answers.push((asked + 0.15 + line.range(0.0, 0.2), now, asked));
            }
            answers.retain(|(comes, sent, session)| {
                if *comes <= now {
                    clock.sample(*sent, *session, now);
                }
                *comes > now
            });
            clock.advance(now);
            if let Some(last) = last.replace(clock.time()) {
                leaps.push((now, clock.time() - last - 0.02));
            }
        }
        // the first two seconds put it right; whoever plays by then sees no leap
        for (now, leap) in leaps {
            assert!(now < 2.5 || leap.abs() < 0.0011, "{leap} at {now}");
        }
        // half of the difference between the two ways can't be told
        assert!((clock.time() - 119.98).abs() < 0.08, "{}", clock.time());
    }

    #[test]
    fn the_world_stands_in_a_pause() {
        let clock = WorldClock::default();
        let paused = clock.changed(100.0, 1.0, true);
        assert_eq!(paused.world_at(500.0), 100.0);
        assert_eq!(paused.calendar_at(500.0), 100_000);
        let fast = paused.changed(500.0, 5.0, false);
        assert_eq!(fast.world_at(510.0), 150.0);
        assert!(fast.is_sound());
        assert!(
            !WorldClock {
                world: f64::NAN,
                ..clock
            }
            .is_sound()
        );
        assert!(!WorldClock { speed: -1.0, ..clock }.is_sound());
    }
}
