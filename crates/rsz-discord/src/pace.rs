// SPDX-License-Identifier: MPL-2.0
//! How often Discord may be told something: five times in twenty seconds. More would be left lying there and come late.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

const TIMES: usize = 5;
const WITHIN: Duration = Duration::from_secs(20);
/// The clocks of both needn't be the same.
const SPARE: Duration = Duration::from_millis(250);

/// When something was told.
#[derive(Debug, Default)]
pub struct Pace {
    told: VecDeque<Instant>,
}

impl Pace {
    /// Something is told now.
    pub fn told(&mut self, now: Instant) {
        self.told.push_back(now);
        while self.told.len() > TIMES {
            self.told.pop_front();
        }
    }

    /// When the next thing may be told. Now, if nothing speaks against it.
    pub fn next(&self, now: Instant) -> Instant {
        match self.told.front() {
            Some(first) if self.told.len() >= TIMES => (*first + WITHIN + SPARE).max(now),
            _ => now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_more_than_five_are_told_in_twenty_seconds() {
        let (mut pace, begin) = (Pace::default(), Instant::now());
        let mut now = begin;
        let mut told = Vec::new();
        for _ in 0..23 {
            now = pace.next(now);
            pace.told(now);
            told.push(now);
            now += Duration::from_millis(300);
        }
        for six in told.windows(TIMES + 1) {
            assert!(six[TIMES] - six[0] > WITHIN);
        }
        // the first ones needn't wait
        assert_eq!(told[4] - begin, Duration::from_millis(1200));
    }
}
