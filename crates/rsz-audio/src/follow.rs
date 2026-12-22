// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/outputfollow.h
//! When the output device has to be opened again, so that the sound goes where the system sends it: headphones pulled
//! out or plugged in, another default output chosen, the device taken away and given back.

use std::time::Duration;

/// What the system reported since the last update, combined as bits.
pub(crate) mod event {
    /// Another output became the default one.
    pub const DEFAULT_CHANGED: u32 = 1;
    /// An output is gone, possibly the one in use.
    pub const DEVICE_REMOVED: u32 = 2;
    /// An output appeared, possibly the one the player chose.
    pub const DEVICE_ADDED: u32 = 4;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    None,
    /// Open the output anew: the chosen one if there is one and it works, the default one otherwise.
    Reopen,
    /// The default output plays in place of the chosen one: see whether that one is back.
    RestorePreferred,
}

/// How often a working device is asked whether it still is. The system doesn't report every loss of the output.
const CHECK_EVERY: Duration = Duration::from_millis(1000);
/// Delays between the attempts to open an output while none works; after the first minute they thin out.
const RETRY_MIN: Duration = Duration::from_millis(500);
const RETRY_MAX: Duration = Duration::from_millis(4000);
const RETRY_LATE_AFTER: Duration = Duration::from_millis(60_000);
const RETRY_LATE: Duration = Duration::from_millis(30_000);
/// While there is no output an event has the next attempt made at once, but not sooner than this after the last one: a
/// device coming reports a burst of events.
const EVENT_RETRY_MIN: Duration = Duration::from_millis(250);
/// The chosen device can be reported before it's ready to play. A move back to it which failed is tried again after 1,
/// 2 and 4 s; then its next arrival is waited for, so that a device which never works doesn't break the sound for ever.
const RESTORE_RETRY_MIN: Duration = Duration::from_millis(1000);
const RESTORE_RETRIES: u32 = 3;

/// Decides when the output is opened again. It knows no device: it's fed with the events and the state of the output,
/// and tells what to do. The times are counted from any one moment.
#[derive(Clone, Debug, Default)]
pub(crate) struct OutputFollower {
    /// The player chose a device.
    pinned: bool,
    /// It couldn't be opened, and the default one plays instead.
    fallback: bool,
    /// The output is gone, and none could be opened so far.
    lost: bool,
    retry_delay: Duration,
    /// Of the connection while the output works, of the next attempt to open one while it doesn't.
    next_check: Duration,
    lost_since: Duration,
    last_attempt: Duration,
    /// Failed moves back to the chosen device since it last appeared.
    restore_failures: u32,
    next_restore: Duration,
}

impl OutputFollower {
    pub fn start(&mut self, pinned: bool, fallback: bool, now: Duration) {
        self.pinned = pinned;
        self.fallback = pinned && fallback;
        self.lost = false;
        self.retry_delay = RETRY_MIN;
        self.next_check = now + CHECK_EVERY;
        self.restore_failures = 0;
    }

    /// `connected` tells whether the device still works; it's only asked when a check is due.
    pub fn update(&mut self, events: u32, now: Duration, connected: impl FnOnce() -> bool) -> Action {
        if self.lost {
            // whatever the system reports may be the output coming back
            if events != 0 {
                self.next_check = self.next_check.min(self.last_attempt + EVENT_RETRY_MIN);
            }
            return if now >= self.next_check {
                Action::Reopen
            } else {
                Action::None
            };
        }
        if now >= self.next_check || events & event::DEVICE_REMOVED != 0 {
            self.next_check = now + CHECK_EVERY;
            if !connected() {
                return Action::Reopen;
            }
        }
        if self.follows_default() && events & event::DEFAULT_CHANGED != 0 {
            return Action::Reopen;
        }
        if self.fallback {
            if events & event::DEVICE_ADDED != 0 {
                // it may be the one chosen: a fresh round of attempts
                self.restore_failures = 0;
                return Action::RestorePreferred;
            }
            let round = (1..=RESTORE_RETRIES).contains(&self.restore_failures);
            if round && now >= self.next_restore {
                return Action::RestorePreferred;
            }
        }
        Action::None
    }

    /// An output was opened and works; `fallback` for the default one in place of the one chosen.
    pub fn succeeded(&mut self, fallback: bool, now: Duration) {
        self.fallback = self.pinned && fallback;
        self.lost = false;
        self.retry_delay = RETRY_MIN;
        self.next_check = now + CHECK_EVERY;
        // the default output standing in again doesn't end the round of attempts to move back
        if !self.fallback {
            self.restore_failures = 0;
        }
    }

    /// No output could be opened. True for the first failure in a row, the one worth a line in the log.
    pub fn failed(&mut self, now: Duration) -> bool {
        let first = !self.lost;
        if first {
            self.lost_since = now;
            self.retry_delay = RETRY_MIN;
        } else if now.saturating_sub(self.lost_since) >= RETRY_LATE_AFTER {
            self.retry_delay = RETRY_LATE;
        } else {
            self.retry_delay = (self.retry_delay * 2).min(RETRY_MAX);
        }
        self.lost = true;
        self.last_attempt = now;
        self.next_check = now + self.retry_delay;
        first
    }

    /// The move back to the chosen device failed: it isn't there, or it didn't open.
    pub fn restore_failed(&mut self, now: Duration) {
        self.restore_failures += 1;
        if self.restore_failures <= RESTORE_RETRIES {
            self.next_restore = now + RESTORE_RETRY_MIN * (1 << (self.restore_failures - 1));
        }
    }

    #[cfg(test)]
    pub fn is_lost(&self) -> bool {
        self.lost
    }

    pub fn is_fallback(&self) -> bool {
        self.fallback
    }

    /// A chosen device is left alone for as long as it works; otherwise the sound goes where the system sends it.
    pub fn follows_default(&self) -> bool {
        !self.pinned || self.fallback
    }
}

#[cfg(test)]
mod tests {
    use super::event::*;
    use super::*;

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    struct Rig {
        follower: OutputFollower,
        now: Duration,
        connected: bool,
        checks: u32,
    }

    impl Rig {
        fn new(pinned: bool, fallback: bool) -> Self {
            let mut follower = OutputFollower::default();
            follower.start(pinned, fallback, Duration::ZERO);
            Self {
                follower,
                now: Duration::ZERO,
                connected: true,
                checks: 0,
            }
        }

        fn step(&mut self, elapsed: Duration, events: u32) -> Action {
            self.now += elapsed;
            let (checks, connected) = (&mut self.checks, self.connected);
            self.follower.update(events, self.now, || {
                *checks += 1;
                connected
            })
        }

        fn fail(&mut self) -> bool {
            self.follower.failed(self.now)
        }

        fn succeed(&mut self, fallback: bool) {
            self.follower.succeeded(fallback, self.now);
        }
    }

    #[test]
    fn a_working_device_is_left_alone_and_checked_every_second() {
        let mut rig = Rig::new(false, false);
        for _ in 0..300 {
            assert_eq!(rig.step(ms(10), 0), Action::None);
        }
        assert_eq!(rig.checks, 3);
    }

    #[test]
    fn a_loss_is_found_without_any_event() {
        let mut rig = Rig::new(false, false);
        rig.connected = false;
        assert_eq!(rig.step(ms(500), 0), Action::None);
        assert_eq!(rig.step(ms(500), 0), Action::Reopen);
        assert_eq!(rig.checks, 1);
    }

    #[test]
    fn a_removed_device_has_the_connection_checked_at_once() {
        let mut rig = Rig::new(false, false);
        assert_eq!(rig.step(ms(10), DEVICE_REMOVED), Action::None);
        assert_eq!(rig.checks, 1);
        rig.connected = false;
        assert_eq!(rig.step(ms(10), DEVICE_REMOVED), Action::Reopen);
    }

    #[test]
    fn a_change_of_the_default_is_followed_and_an_arrival_is_not() {
        let mut rig = Rig::new(false, false);
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::None);
        assert_eq!(rig.step(ms(10), DEFAULT_CHANGED), Action::Reopen);
        assert_eq!(rig.checks, 0);
    }

    #[test]
    fn failed_openings_are_tried_again_with_growing_delays() {
        let mut rig = Rig::new(false, false);
        rig.connected = false;
        assert_eq!(rig.step(CHECK_EVERY, 0), Action::Reopen);
        assert!(rig.fail());
        assert!(rig.follower.is_lost());
        for delay in [500, 1000, 2000, 4000, 4000] {
            assert_eq!(rig.step(ms(delay - 1), 0), Action::None);
            assert_eq!(rig.step(ms(1), 0), Action::Reopen);
            assert!(!rig.fail());
        }
        // an event brings the next attempt forward, but a burst of them doesn't make a burst of attempts
        assert_eq!(rig.step(ms(1), DEVICE_ADDED), Action::None);
        assert_eq!(rig.step(EVENT_RETRY_MIN - ms(2), 0), Action::None);
        assert_eq!(rig.step(ms(1), 0), Action::Reopen);
        assert!(!rig.fail());
        assert_eq!(rig.step(EVENT_RETRY_MIN, DEFAULT_CHANGED), Action::Reopen);
        assert_eq!(rig.checks, 1);

        rig.connected = true;
        rig.succeed(false);
        assert!(!rig.follower.is_lost());
        assert_eq!(rig.step(ms(10), 0), Action::None);
        rig.connected = false;
        assert_eq!(rig.step(CHECK_EVERY, 0), Action::Reopen);
        assert!(rig.fail());
        assert_eq!(rig.step(RETRY_MIN, 0), Action::Reopen);
    }

    #[test]
    fn a_chosen_device_doesnt_follow_the_default_while_it_works() {
        let mut rig = Rig::new(true, false);
        assert!(!rig.follower.follows_default());
        assert_eq!(rig.step(ms(10), DEFAULT_CHANGED), Action::None);
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::None);
        rig.connected = false;
        assert_eq!(rig.step(CHECK_EVERY, 0), Action::Reopen);
    }

    #[test]
    fn the_default_stands_in_for_the_chosen_one() {
        let mut rig = Rig::new(true, false);
        rig.connected = false;
        assert_eq!(rig.step(CHECK_EVERY, 0), Action::Reopen);
        rig.connected = true;
        rig.succeed(true);
        assert!(rig.follower.is_fallback() && rig.follower.follows_default());

        assert_eq!(rig.step(ms(10), DEFAULT_CHANGED), Action::Reopen);
        rig.succeed(true);
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::RestorePreferred);
        assert!(rig.follower.is_fallback());
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::RestorePreferred);
        rig.succeed(false);
        assert!(!rig.follower.is_fallback());
        assert_eq!(rig.step(ms(10), DEFAULT_CHANGED), Action::None);
    }

    #[test]
    fn started_on_the_default_with_the_chosen_one_absent() {
        let mut rig = Rig::new(true, true);
        assert!(rig.follower.is_fallback());
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::RestorePreferred);
    }

    #[test]
    fn without_a_chosen_device_there_is_nothing_to_fall_back_from() {
        let mut rig = Rig::new(false, true);
        assert!(!rig.follower.is_fallback());
        rig.succeed(true);
        assert!(!rig.follower.is_fallback());
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::None);
    }

    #[test]
    fn after_a_minute_the_attempts_thin_out() {
        let mut rig = Rig::new(false, false);
        rig.connected = false;
        assert_eq!(rig.step(CHECK_EVERY, 0), Action::Reopen);
        assert!(rig.fail());
        let lost = rig.now;
        while rig.now - lost < RETRY_LATE_AFTER {
            let before = rig.now;
            while rig.step(ms(50), 0) != Action::Reopen {}
            assert!(rig.now - before <= RETRY_MAX);
            rig.fail();
        }
        for _ in 0..2 {
            assert_eq!(rig.step(RETRY_LATE - ms(1), 0), Action::None);
            assert_eq!(rig.step(ms(1), 0), Action::Reopen);
            rig.fail();
        }
        assert_eq!(rig.step(EVENT_RETRY_MIN, DEVICE_ADDED), Action::Reopen);
        rig.fail();

        rig.succeed(false);
        assert_eq!(rig.step(CHECK_EVERY, 0), Action::Reopen);
        assert!(rig.fail());
        assert_eq!(rig.step(RETRY_MIN, 0), Action::Reopen);
    }

    #[test]
    fn a_failed_move_back_is_tried_three_times_more() {
        let mut rig = Rig::new(true, true);
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::RestorePreferred);
        rig.follower.restore_failed(rig.now);
        for delay in [1000, 2000, 4000] {
            assert_eq!(rig.step(ms(delay - 1), 0), Action::None);
            assert_eq!(rig.step(ms(1), 0), Action::RestorePreferred);
            rig.follower.restore_failed(rig.now);
        }
        for _ in 0..60 {
            assert_eq!(rig.step(ms(1000), 0), Action::None);
        }
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::RestorePreferred);
        rig.follower.restore_failed(rig.now);
        assert_eq!(rig.step(RESTORE_RETRY_MIN, 0), Action::RestorePreferred);
        rig.succeed(false);
        assert!(!rig.follower.is_fallback());
        for _ in 0..10 {
            assert_eq!(rig.step(ms(1000), 0), Action::None);
        }
    }

    #[test]
    fn the_default_opened_anew_keeps_the_round_of_attempts() {
        let mut rig = Rig::new(true, true);
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::RestorePreferred);
        for _ in 0..RESTORE_RETRIES {
            rig.succeed(true);
            rig.follower.restore_failed(rig.now);
            assert!(rig.follower.is_fallback());
            let next = (0..1000)
                .map(|_| rig.step(ms(10), 0))
                .find(|a| *a != Action::None);
            assert_eq!(next, Some(Action::RestorePreferred));
        }
        rig.succeed(true);
        rig.follower.restore_failed(rig.now);
        for _ in 0..60 {
            assert_eq!(rig.step(ms(1000), 0), Action::None);
        }
    }

    #[test]
    fn new_settings_drop_a_pending_move_back() {
        let mut rig = Rig::new(true, true);
        assert_eq!(rig.step(ms(10), DEVICE_ADDED), Action::RestorePreferred);
        rig.follower.restore_failed(rig.now);
        rig.follower.start(true, true, rig.now);
        for _ in 0..10 {
            assert_eq!(rig.step(ms(1000), 0), Action::None);
        }
    }
}
