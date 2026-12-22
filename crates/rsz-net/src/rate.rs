// SPDX-License-Identifier: MPL-2.0
//! How often somebody may do something.

/// So many at once, and so many in a second after that. Who sends more than a person can press is either broken or means
/// harm, and neither may keep the host busy.
#[derive(Clone, Debug)]
pub struct RateLimit {
    rate: f64,
    burst: f64,
    left: f64,
    last: f64,
}

impl RateLimit {
    /// `rate`: so many in a second; `burst`: so many at once.
    pub fn new(rate: f64, burst: f64) -> Self {
        Self {
            rate,
            burst,
            left: burst,
            last: f64::NEG_INFINITY,
        }
    }

    /// Takes `cost` of what is left at the moment `now` (seconds). False if it's too much now, then nothing is taken.
    pub fn take(&mut self, now: f64, cost: f64) -> bool {
        self.refill(now);
        if self.left < cost {
            return false;
        }
        self.left -= cost;
        true
    }

    /// What is left at the moment `now`.
    pub fn left(&mut self, now: f64) -> f64 {
        self.refill(now);
        self.left
    }

    /// Takes what is spent already, even if there is less: the next ones wait for it.
    pub fn spend(&mut self, cost: f64) {
        self.left -= cost;
    }

    /// Another rate and burst from now on.
    pub fn set(&mut self, rate: f64, burst: f64) {
        self.rate = rate;
        self.burst = burst;
        self.left = self.left.min(burst);
    }

    fn refill(&mut self, now: f64) {
        if self.last.is_finite() {
            self.left = self.burst.min(self.left + (now - self.last).max(0.0) * self.rate);
        }
        self.last = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_and_then_the_rate() {
        let mut limit = RateLimit::new(2.0, 5.0);
        assert_eq!((0..10).filter(|_| limit.take(100.0, 1.0)).count(), 5);
        assert!(!limit.take(100.4, 1.0));
        assert!(limit.take(100.5, 1.0));
        assert_eq!((0..100).filter(|_| limit.take(200.0, 1.0)).count(), 5);
        // a clock which goes back gives nothing
        assert!(!limit.take(150.0, 1.0));
    }
}
