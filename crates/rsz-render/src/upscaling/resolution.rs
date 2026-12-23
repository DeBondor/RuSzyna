// SPDX-License-Identifier: MPL-2.0
//! The size the scene is drawn at, following the time the card needs for a frame.
//!
//! Every change makes all pictures of the scene anew and is seen as a small jump of the sharpness, so there are few of them: the size
//! has steps, goes by the middle one of many times, waits after each change until its effect is measured, and grows only when the
//! next step would leave room. It shrinks quickly when frames come far too late.

use std::collections::VecDeque;

/// Sides of the scene differ by this share of the output from step to step.
const STEP: f32 = 0.05;
/// Times collected before a decision: a third of a second at 60 frames.
const FEW: usize = 20;
/// Times collected before the picture grows, which can wait.
const MANY: usize = 90;
/// So many are enough when they are all far too long.
const ALARM: usize = 6;
/// What is far too long, against the wanted time.
const FAR_TOO_LONG: f32 = 1.3;
/// The time of the frame which is aimed at: a little room for the frames which are harder than the others.
const AIM: f32 = 0.92;
/// A larger picture has to stay under this share of the wanted time by the forecast.
const ROOM: f32 = 0.85;

/// Finds the size of the scene for a wanted time.
#[derive(Debug, Default)]
pub(super) struct Resolution {
    /// The scale in use; `None` before the first frame.
    scale: Option<f32>,
    /// Frames drawn: they are counted like the times, from 1.
    frame: u64,
    /// Times of frames before this one belong to another scale.
    since: u64,
    /// The last frame whose time was taken.
    taken: u64,
    times: VecDeque<f32>,
}

fn middle(times: impl Iterator<Item = f32>) -> f32 {
    let mut sorted: Vec<f32> = times.collect();
    sorted.sort_by(f32::total_cmp);
    sorted.get(sorted.len() / 2).copied().unwrap_or(0.0)
}

impl Resolution {
    /// The scale for the next frame, between `least` and `most`. `wanted` are the milliseconds the card may work on a frame, `time` is
    /// the number of a frame some time ago and how long it took.
    pub fn next(&mut self, wanted: f32, (least, most): (f32, f32), time: Option<(u64, f32)>) -> f32 {
        self.frame += 1;
        let least = least.min(most);
        let now = self.scale.unwrap_or(most).clamp(least, most);
        if self.scale != Some(now) {
            self.turn_to(now);
        }
        if let Some((frame, took)) = time.filter(|&(frame, took)| frame > self.taken && took > 0.0) {
            self.taken = frame;
            if frame >= self.since {
                self.times.push_back(took);
                if self.times.len() > MANY {
                    self.times.pop_front();
                }
            }
        }
        let wanted = wanted.max(0.1);
        let alarm = self.times.len() >= ALARM
            && self
                .times
                .iter()
                .rev()
                .take(ALARM)
                .all(|&time| time > FAR_TOO_LONG * wanted);
        if alarm || self.times.len() >= FEW {
            let last = if alarm { ALARM } else { FEW };
            let took = middle(self.times.iter().rev().take(last).copied());
            if took > wanted {
                // as if all of the time went by the number of pixels. Some of it doesn't: then the next change goes on from there
                let side = now * (AIM * wanted / took).sqrt();
                let next = ((side / STEP).floor() * STEP).clamp(least, most);
                if next < now {
                    return self.turn_to(next);
                }
            }
        }
        if self.times.len() >= MANY && now < most {
            let next = ((now / STEP).round() * STEP + STEP).min(most);
            let forecast = |took: f32| took * (next / now).powi(2);
            // neither the middle one nor many of the longer ones may come near the wanted time
            let mut sorted: Vec<f32> = self.times.iter().copied().collect();
            sorted.sort_by(f32::total_cmp);
            let (usual, long) = (sorted[MANY / 2], sorted[MANY * 9 / 10]);
            if forecast(usual) < ROOM * wanted && forecast(long) < wanted {
                return self.turn_to(next);
            }
        }
        now
    }

    /// A frame while the size stands still: the next time it begins anew.
    pub fn pass(&mut self) {
        self.frame += 1;
        self.scale = None;
    }

    /// Takes a scale and forgets the times of the last one.
    fn turn_to(&mut self, scale: f32) -> f32 {
        self.scale = Some(scale);
        // the first frames of a new size make their pictures
        self.since = self.frame + 3;
        self.times.clear();
        scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card whose times come four frames late. Gives the scale of each frame.
    fn play(
        resolution: &mut Resolution,
        wanted: f32,
        frames: u64,
        card: impl Fn(u64, f32) -> f32,
    ) -> Vec<f32> {
        let mut scales = Vec::new();
        let mut on_the_way: VecDeque<(u64, f32)> = VecDeque::new();
        for index in 0..frames {
            let time = (on_the_way.len() > 3).then(|| on_the_way.pop_front()).flatten();
            let scale = resolution.next(wanted, (0.5, 1.0), time);
            on_the_way.push_back((resolution.frame, card(index, scale)));
            scales.push(scale);
        }
        scales
    }

    fn changes(scales: &[f32]) -> usize {
        scales.windows(2).filter(|pair| pair[0] != pair[1]).count()
    }

    /// Some of the time does not go by the size, and every frame differs a little from the others.
    fn card(fixed: f32, whole: f32) -> impl Fn(u64, f32) -> f32 {
        move |index, scale| {
            (fixed + whole * scale * scale) * (1.0 + 0.06 * ((index * 37 % 17) as f32 / 8.0 - 1.0))
        }
    }

    #[test]
    fn a_card_with_room_draws_the_full_size() {
        let scales = play(&mut Resolution::default(), 16.0, 600, card(3.0, 9.0));
        assert!(scales.iter().all(|&scale| scale == 1.0));
    }

    #[test]
    fn a_slow_card_finds_its_size_and_stays_there() {
        let mut resolution = Resolution::default();
        let work = card(3.0, 20.0);
        let scales = play(&mut resolution, 16.0, 1200, &work);
        let last = scales[1199];
        assert!(work(8, last) < 16.0, "{last} is small enough");
        assert!(
            work(8, last + 0.1) > 16.0 * ROOM,
            "{last} is as large as it can be"
        );
        assert!(
            changes(&scales[..240]) <= 5,
            "{} changes",
            changes(&scales[..240])
        );
        assert_eq!(changes(&scales[400..]), 0, "it does not go up and down");
    }

    #[test]
    fn it_shrinks_at_once_and_grows_back_slowly() {
        let mut resolution = Resolution::default();
        play(&mut resolution, 16.0, 300, card(2.0, 8.0));
        let hard = play(&mut resolution, 16.0, 300, card(2.0, 28.0));
        let first = hard.iter().position(|&scale| scale < 1.0).expect("it shrinks");
        assert!(first <= 12, "after {first} frames");
        assert!(hard[299] < 0.8);
        let easy = play(&mut resolution, 16.0, 1200, card(2.0, 8.0));
        assert!(easy[60] < 0.8, "not within a second");
        assert_eq!(easy[1199], 1.0);
        assert!(
            easy.windows(2).all(|pair| pair[1] - pair[0] < STEP + 1e-4),
            "step by step"
        );
    }

    #[test]
    fn it_stays_between_its_limits_whatever_the_card_says() {
        let mut resolution = Resolution::default();
        for took in [1000.0, 0.0, f32::NAN, f32::INFINITY, 0.001] {
            for scale in play(&mut resolution, 16.0, 200, |_, _| took) {
                assert!((0.5..=1.0).contains(&scale), "{scale} at {took}");
            }
        }
        // limits which contradict each other
        assert_eq!(resolution.next(16.0, (0.9, 0.7), None), 0.7);
        // without a clock nothing changes
        let mut blind = Resolution::default();
        assert!((0..500).all(|_| blind.next(16.0, (0.5, 0.8), None) == 0.8));
    }
}
