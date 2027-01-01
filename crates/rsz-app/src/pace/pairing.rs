// SPDX-License-Identifier: MPL-2.0
//! Whether a picture is made between two drawn ones, and when the controls are read for the next frame.
//!
//! The screen keeps the beat: every picture waits for it in a queue, and `wgpu` has no other clock for them. Both pictures of a frame go into
//! the queue one after the other, the made one first. That is even by itself as long as a frame takes no more than two pictures of the screen.
//! Beyond that it is as uneven as a screen with a beat of its own always is, if the made one is shown twice where there is room for it: on a
//! quick screen it would be gone long before the drawn one comes. The window is asked for its pictures only after the frame was
//! given to the card, or the card would stand still while the game waits.

/// A frame which takes longer than this has nothing made before it: too much has changed since the last one. And the time it has to come
/// down to again, seconds.
const TOO_SLOW: (f64, f64) = (0.125, 0.1);
/// One which took longer was a stutter, and says nothing of the others.
const STUTTER: f64 = 0.25;
/// So much longer than a picture of the screen the frames have to take before anything is made.
const BEHIND: f64 = 1.1;
/// The share of a picture of the screen in which both the processor and the card have to be done with a frame before nothing is made any more.
const AHEAD: f64 = 0.8;
/// Pictures of the screen a frame takes from which on the made one is shown twice, and below which it isn't any more.
const TWICE: (f64, f64) = (3.5, 3.0);
/// So long that has to be so before something is made, and before nothing is, seconds.
const SURE: (f64, f64) = (0.5, 2.0);
/// The controls are read so much earlier than they would have to be, seconds: no frame takes exactly as long as the last ones.
const SPARE: f64 = 0.003;

/// What is known of the last frame, seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Took {
    /// From its beginning to that of the next one.
    pub whole: f64,
    /// Work of the processor, without waiting.
    pub processor: f64,
    /// Work of the card, if it tells.
    pub card: Option<f64>,
    /// The least a frame may take: the limit of the player.
    pub least: f64,
    /// For how long the last picture of the window was waited for.
    pub waited: f64,
    /// A picture of the screen.
    pub refresh: f64,
}

/// Follows a number which jumps about: quickly up and slowly down.
#[derive(Clone, Copy, Debug, Default)]
struct Most(f64);

impl Most {
    fn take(&mut self, value: f64) {
        self.0 += (value - self.0) * if value > self.0 { 0.5 } else { 0.02 };
    }
}

/// Decides it from frame to frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pairing {
    on: bool,
    /// The average length of the last frames.
    whole: f64,
    processor: Most,
    card: Most,
    /// For so long the other way has been the right one.
    sure: f64,
    twice: bool,
    /// The same for that.
    sure_of_twice: f64,
}

impl Pairing {
    /// Whether a picture is to be made before the next frame.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// How often the made picture is to be shown.
    pub fn times(&self) -> u32 {
        1 + u32::from(self.on && self.twice)
    }

    /// How many pictures may wait for the screen: both of a frame, each as often as it is shown. With fewer the game would wait for the
    /// screen with its work undone, with more each would be older than it has to be.
    pub fn waiting(&self) -> u32 {
        1 + self.times()
    }

    /// After each frame.
    pub fn follow(&mut self, took: &Took) {
        if !(took.whole > 0.0 && took.whole < STUTTER) {
            return;
        }
        self.whole = if self.whole == 0.0 {
            took.whole
        } else {
            self.whole + (took.whole - self.whole) * 0.1
        };
        self.processor.take(took.processor);
        self.card.take(took.card.unwrap_or(0.0));
        let other = if self.on {
            // where the card doesn't tell nobody knows whether it would keep up
            let work = self.processor.0.max(self.card.0);
            let keeps_up =
                took.card.is_some() && work < AHEAD * took.refresh && took.least < BEHIND * took.refresh;
            keeps_up || self.whole > TOO_SLOW.0
        } else {
            self.whole > BEHIND * took.refresh && self.whole < TOO_SLOW.1
        };
        self.sure = if other { self.sure + took.whole } else { 0.0 };
        if self.sure > if self.on { SURE.1 } else { SURE.0 } {
            self.on = !self.on;
            (self.sure, self.whole) = (0.0, 0.0);
            (self.twice, self.sure_of_twice) = (false, 0.0);
            return;
        }
        let long = self.whole > if self.twice { TWICE.1 } else { TWICE.0 } * took.refresh;
        self.sure_of_twice = if self.on && long != self.twice {
            self.sure_of_twice + took.whole
        } else {
            0.0
        };
        if self.sure_of_twice > SURE.1 {
            (self.twice, self.sure_of_twice) = (long, 0.0);
        }
    }

    /// How long to wait before the controls for the next frame are read, seconds, so that the frame gets to the screen just in time instead of
    /// standing in the queue. Only for a frame with a picture before it, and only if there was a wait for the screen: else the computer is
    /// what is late.
    pub fn hold(&self, took: &Took) -> f64 {
        if !self.on || self.twice || took.card.is_none() || took.waited < SPARE {
            return 0.0;
        }
        // The last picture was taken at a beat of the screen. Both pictures of the next frame are taken in the two beats after it, and the
        // card has to be done with them one beat later, when the first of them is shown.
        let (processor, card) = (self.processor.0, self.card.0);
        let for_the_window = 2.0 * took.refresh - processor;
        let for_the_screen = 3.0 * took.refresh - processor - card;
        (for_the_window.min(for_the_screen) - SPARE).clamp(0.0, 2.0 * took.refresh)
    }

    /// Frames of other kinds come in between: a menu, a loading.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests;
