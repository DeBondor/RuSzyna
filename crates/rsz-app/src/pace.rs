// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/framepacer.h
//! The limit of frames: when the next picture may begin.
//!
//! The pictures are put on a steady beat instead of sleeping off what is left of each one, so a sleep which takes too long is
//! made up for by the next one, and the rate comes to the limit on average.

use std::time::{Duration, Instant};

/// Keeps the beat.
#[derive(Clone, Copy, Debug, Default)]
pub struct FramePacer {
    start: Option<Instant>,
}

impl FramePacer {
    /// To be called at the end of each picture. The moment the next one may begin at, or `None` when it may right away.
    pub fn next_frame(&mut self, now: Instant, frame: Duration) -> Option<Instant> {
        if frame.is_zero() {
            self.start = None;
            return None;
        }
        let Some(start) = self.start else {
            self.start = Some(now);
            return None;
        };
        let next = start + frame;
        if now >= next + frame {
            // a whole picture behind: a new beat, instead of pictures back to back to catch up
            self.start = Some(now);
            return None;
        }
        self.start = Some(next);
        (now < next).then_some(next)
    }
}

/// The time of a picture for so many a second; 0 is no limit.
pub fn frame_time(most_a_second: u32) -> Duration {
    if most_a_second == 0 {
        Duration::ZERO
    } else {
        Duration::from_secs(1) / most_a_second
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn frame() -> Duration {
        frame_time(30)
    }

    /// Runs frames of some work each, every wait taking too long by so much.
    fn run(
        pacer: &mut FramePacer,
        start: Instant,
        frames: u32,
        work: Duration,
        oversleep: Duration,
    ) -> Instant {
        let mut now = start;
        for _ in 0..frames {
            now += work;
            if let Some(next) = pacer.next_frame(now, frame()) {
                assert!(next > now);
                now = next + oversleep;
            }
        }
        now
    }

    #[test]
    fn without_a_limit_nothing_waits() {
        let (mut pacer, start) = (FramePacer::default(), Instant::now());
        assert_eq!(pacer.next_frame(start, Duration::ZERO), None);
        assert_eq!(pacer.next_frame(start + MS, Duration::ZERO), None);
        assert_eq!(frame_time(0), Duration::ZERO);
    }

    #[test]
    fn a_quick_frame_waits_for_the_rest_and_a_slow_one_does_not() {
        let (mut pacer, start) = (FramePacer::default(), Instant::now());
        assert_eq!(pacer.next_frame(start, frame()), None);
        assert_eq!(pacer.next_frame(start + 5 * MS, frame()), Some(start + frame()));
        let mut pacer = FramePacer::default();
        assert_eq!(pacer.next_frame(start, frame()), None);
        assert_eq!(pacer.next_frame(start + frame() + 5 * MS, frame()), None);
    }

    #[test]
    fn the_rate_holds_the_limit() {
        let start = Instant::now();
        let end = run(&mut FramePacer::default(), start, 301, 2 * MS, Duration::ZERO);
        assert_eq!(end, start + 2 * MS + 300 * frame());
        // the timer of the system wakes late
        let end = run(&mut FramePacer::default(), start, 301, 2 * MS, 12 * MS);
        let rate = 300.0 / (end - start).as_secs_f64();
        assert!((rate - 30.0).abs() < 0.3, "{rate}");
    }

    #[test]
    fn after_a_long_frame_the_beat_starts_anew() {
        let (mut pacer, start) = (FramePacer::default(), Instant::now());
        assert_eq!(pacer.next_frame(start, frame()), None);
        let late = start + 500 * MS;
        assert_eq!(pacer.next_frame(late, frame()), None);
        assert_eq!(pacer.next_frame(late + MS, frame()), Some(late + frame()));
    }

    #[test]
    fn a_limit_put_off_and_on_starts_a_new_beat() {
        let (mut pacer, start) = (FramePacer::default(), Instant::now());
        assert_eq!(pacer.next_frame(start, frame()), None);
        assert_eq!(pacer.next_frame(start + MS, Duration::ZERO), None);
        let later = start + 2000 * MS;
        assert_eq!(pacer.next_frame(later, frame()), None);
        assert_eq!(pacer.next_frame(later + MS, frame()), Some(later + frame()));
    }

    #[test]
    fn the_wait_is_exact_after_days() {
        let start = Instant::now() + Duration::from_secs(95 * 3600);
        let mut pacer = FramePacer::default();
        assert_eq!(pacer.next_frame(start, frame_time(60)), None);
        let next = pacer.next_frame(start + 2 * MS, frame_time(60)).expect("a wait");
        let wait = (next - (start + 2 * MS)).as_secs_f64() * 1000.0;
        assert!((wait - (1000.0 / 60.0 - 2.0)).abs() < 0.02, "{wait}");
    }
}
