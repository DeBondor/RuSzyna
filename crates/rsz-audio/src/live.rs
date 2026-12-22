// SPDX-License-Identifier: MPL-2.0
//! Sound which comes while it plays, such as the voices of the other players.

use std::sync::Arc;

use crate::ring::Ring;
use crate::voice::StreamInput;

/// How a live sound is taken in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveSetup {
    /// The sampling rate of what is pushed, Hz.
    pub rate: u32,
    /// Seconds gathered before it starts to play, and again after it ran out: what the unevenness of the network asks for.
    pub reserve: f32,
    /// The longest delay, seconds: with more than that waiting it's cut down to the reserve.
    pub longest_delay: f32,
}

impl Default for LiveSetup {
    fn default() -> Self {
        Self {
            rate: 48_000,
            reserve: 0.06,
            longest_delay: 0.4,
        }
    }
}

/// Where the samples of a live sound are put, from any one thread. The sound ends when it is dropped.
#[derive(Debug)]
pub struct LiveFeed {
    ring: Arc<Ring>,
}

impl LiveFeed {
    /// Adds mono samples; returns how many there was room for. The rest is lost: the mixer has stopped taking them.
    pub fn push(&mut self, samples: &[f32]) -> usize {
        self.ring.push(samples)
    }

    /// Samples waiting to be played.
    pub fn waiting(&self) -> usize {
        self.ring.len()
    }

    /// Whether nobody listens any more: the source was removed.
    pub fn is_closed(&self) -> bool {
        self.ring.is_closed()
    }
}

impl Drop for LiveFeed {
    fn drop(&mut self) {
        self.ring.finish();
    }
}

pub(crate) fn live_input(setup: LiveSetup) -> (StreamInput, LiveFeed) {
    let rate = setup.rate.clamp(4000, 384_000);
    let samples = |seconds: f32, least: f32| {
        let seconds = if seconds.is_finite() { seconds } else { 0.0 };
        (seconds.clamp(least, 5.0) * rate as f32) as usize
    };
    let reserve = samples(setup.reserve, 0.001);
    // a whole piece of the network has to fit over the reserve
    let most = samples(setup.longest_delay, 0.02).max(reserve + rate as usize / 25);
    let ring = Arc::new(Ring::new(most * 2));
    let input = StreamInput {
        ring: ring.clone(),
        rate,
        reserve,
        most,
    };
    (input, LiveFeed { ring })
}
