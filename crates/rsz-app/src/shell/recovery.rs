// SPDX-License-Identifier: MPL-2.0
//! When a graphics card which was lost is asked for again, and when the game gives it up. A driver which was just installed or has just
//! crashed takes some seconds to come back, so the pauses between the tries grow.

use std::time::{Duration, Instant};

/// How long is waited before each try. The first is made at once: mostly the card is there again.
const PAUSES: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
/// After so long with pictures all is well again, and a loss much later has all its tries.
const STEADY: Duration = Duration::from_secs(60);

/// What to do while there is no card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Nothing yet.
    Waits,
    /// Ask for the card.
    Tries,
    /// All tries have failed, or each card was lost again soon.
    GivesUp,
}

/// Counts the tries.
#[derive(Clone, Copy, Debug, Default)]
pub struct Recovery {
    tries: usize,
    /// When the next one may be made.
    next: Option<Instant>,
    /// Since when there are pictures.
    steady: Option<Instant>,
}

impl Recovery {
    /// There is no card at this moment.
    pub fn turn(&mut self, now: Instant) -> Turn {
        self.steady = None;
        let Some(pause) = PAUSES.get(self.tries) else {
            return Turn::GivesUp;
        };
        if now < *self.next.get_or_insert(now + *pause) {
            return Turn::Waits;
        }
        self.next = None;
        self.tries += 1;
        Turn::Tries
    }

    /// A picture was drawn.
    pub fn picture(&mut self, now: Instant) {
        self.next = None;
        let since = *self.steady.get_or_insert(now);
        if now.saturating_duration_since(since) >= STEADY {
            self.tries = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(100);

    /// Seconds after which the card was asked for, one frame after the other, until it is given up. `comes`: at which try it is back.
    fn tries(recovery: &mut Recovery, start: Instant, comes: Option<usize>) -> (Vec<f64>, bool) {
        let mut found = Vec::new();
        for frame in 0..1000 {
            let now = start + FRAME * frame;
            match recovery.turn(now) {
                Turn::Waits => {}
                Turn::Tries => {
                    found.push((now - start).as_secs_f64());
                    if comes == Some(found.len()) {
                        return (found, true);
                    }
                }
                Turn::GivesUp => return (found, false),
            }
        }
        panic!("it goes on for ever: {found:?}");
    }

    #[test]
    fn a_card_which_does_not_come_back_is_asked_for_five_times_with_growing_pauses() {
        let mut recovery = Recovery::default();
        let start = Instant::now();
        let (found, is_back) = tries(&mut recovery, start, None);
        assert!(!is_back && found.len() == 5, "{found:?}");
        // the wait begins with the frame after a try
        let pauses = found.windows(2).map(|two| two[1] - two[0]);
        for (pause, wanted) in pauses.zip([1.0, 2.0, 4.0, 8.0]) {
            assert!((wanted..wanted + 0.15).contains(&pause), "{found:?}");
        }
        // and it stays given up
        assert_eq!(recovery.turn(start + Duration::from_secs(900)), Turn::GivesUp);
    }

    #[test]
    fn a_card_which_comes_back_late_is_found() {
        let mut recovery = Recovery::default();
        let (found, is_back) = tries(&mut recovery, Instant::now(), Some(4));
        assert_eq!((found.len(), is_back), (4, true));
    }

    #[test]
    fn the_count_begins_anew_after_a_while_of_good_pictures() {
        let mut recovery = Recovery::default();
        let mut now = Instant::now();
        // a loss every two minutes never ends the game
        for _ in 0..20 {
            assert_eq!(recovery.turn(now), Turn::Tries);
            for _ in 0..1200 {
                now += FRAME;
                recovery.picture(now);
            }
        }
        // one a few seconds after each new card does
        let mut losses = 0;
        loop {
            match recovery.turn(now) {
                Turn::Waits => now += FRAME,
                Turn::Tries => {
                    losses += 1;
                    for _ in 0..50 {
                        now += FRAME;
                        recovery.picture(now);
                    }
                }
                Turn::GivesUp => break,
            }
            assert!(losses < 20, "again and again");
        }
        assert_eq!(losses, 5);
    }
}
