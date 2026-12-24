// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14renderer.cpp (Update, `targetfps`)
//! How far things are drawn, following the time a frame takes: less when it takes longer than the player wants, more again when there is
//! room.
//!
//! Like the original it takes one small step a second. It goes together with the size of the picture
//! ([`UpscalingSettings::frame_time`](crate::upscaling::UpscalingSettings::frame_time)): a slow card first draws a smaller picture, which
//! is seen less than things which are missing, and only at the smallest one fewer things; a slow processor is helped by fewer things alone.

/// A step a second.
const STEP: f32 = 0.05;
const PAUSE: f32 = 1.0;
/// It grows only when the frame takes less than this share of the time, so that it doesn't go to and fro.
const ROOM: f32 = 0.8;

/// The range of drawing.
#[derive(Debug)]
pub(super) struct Range {
    factor: f32,
    waited: f32,
    /// Of the seconds since the last step: how long the processor worked in all frames, and how many there were.
    work: f32,
    frames: u32,
}

impl Default for Range {
    fn default() -> Self {
        Self {
            factor: 1.0,
            waited: 0.0,
            work: 0.0,
            frames: 0,
        }
    }
}

/// What a frame took.
#[derive(Clone, Copy, Debug)]
pub(super) struct Took {
    /// Seconds from one frame to the next.
    pub elapsed: f32,
    /// Milliseconds the processor worked on the last one, without waiting for anything.
    pub processor: f32,
    /// Milliseconds the card worked on one some frames ago, if that is known.
    pub card: Option<f32>,
    /// The picture is as small as it may get.
    pub smallest: bool,
}

impl Range {
    /// The share of the range for the next frame. `wanted` are milliseconds.
    pub fn next(&mut self, wanted: Option<f32>, least: f32, took: Took) -> f32 {
        let Some(wanted) = wanted.filter(|_| least < 1.0) else {
            *self = Self::default();
            return 1.0;
        };
        self.waited += took.elapsed;
        self.work += took.processor.max(0.0);
        self.frames += 1;
        if self.waited >= PAUSE {
            let work = self.work / self.frames as f32;
            let card = took.card.unwrap_or(0.0);
            if work > wanted || (card > wanted && took.smallest) {
                self.factor -= STEP;
            } else if work < wanted * ROOM && card < wanted * ROOM {
                self.factor += STEP;
            }
            (self.waited, self.work, self.frames) = (0.0, 0.0, 0);
        }
        self.factor = self.factor.clamp(least.min(1.0), 1.0);
        self.factor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So many seconds of 50 frames each.
    fn play(range: &mut Range, seconds: u32, took: impl Fn(f32) -> Took) -> f32 {
        let mut factor = 1.0;
        for _ in 0..seconds * 50 {
            factor = range.next(Some(16.0), 0.5, took(factor));
        }
        factor
    }

    fn work(processor: f32, card: f32, smallest: bool) -> Took {
        Took {
            elapsed: 0.02,
            processor,
            card: Some(card),
            smallest,
        }
    }

    #[test]
    fn it_shrinks_for_a_slow_processor_and_grows_back() {
        let mut range = Range::default();
        let after = play(&mut range, 4, |_| work(20.0, 5.0, false));
        assert!((0.79..0.86).contains(&after), "a step a second: {after}");
        assert_eq!(
            play(&mut range, 60, |_| work(20.0, 5.0, false)),
            0.5,
            "not below the least"
        );
        assert_eq!(play(&mut range, 60, |_| work(6.0, 5.0, false)), 1.0);
    }

    #[test]
    fn the_picture_gets_smaller_before_things_go_missing() {
        let mut range = Range::default();
        assert_eq!(play(&mut range, 10, |_| work(5.0, 25.0, false)), 1.0);
        assert!(play(&mut range, 10, |_| work(5.0, 25.0, true)) < 0.6);
    }

    #[test]
    fn it_finds_its_place_and_stays_there() {
        // half of the work goes by the range
        let mut range = Range::default();
        let took = |factor: f32| work(9.0 + 9.0 * factor, 4.0, false);
        let first = play(&mut range, 30, took);
        assert!(first < 1.0);
        for _ in 0..20 {
            assert!((play(&mut range, 1, took) - first).abs() < 0.01);
        }
    }

    #[test]
    fn without_a_wish_it_is_whole() {
        let mut range = Range::default();
        play(&mut range, 5, |_| work(30.0, 5.0, false));
        assert_eq!(range.next(None, 0.5, work(30.0, 30.0, true)), 1.0);
        assert_eq!(range.next(Some(16.0), 1.0, work(30.0, 30.0, true)), 1.0);
    }
}
