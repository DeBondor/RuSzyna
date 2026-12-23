// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreenrules.cpp
//! When a screen gets a new picture, counted in frames.

/// The frames a screen is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameSchedule {
    interval: u64,
    next: u64,
}

impl FrameSchedule {
    /// The first picture comes `phase` frames after `start`, and then one every `interval` frames.
    pub fn new(start: u64, interval: u32, phase: u32) -> Self {
        Self {
            interval: u64::from(interval.max(1)),
            next: start.saturating_add(u64::from(phase)),
        }
    }

    /// The interval of a screen: that of the settings, or its own when that is longer. At least 1.
    pub fn effective_interval(usual: i32, wanted: i32) -> u32 {
        usual.max(wanted).max(1).unsigned_abs()
    }

    /// The offset of a screen in the interval, by its name, so that those with the same interval aren't all drawn in the same
    /// frame.
    pub fn phase(key: &str, interval: u32) -> u32 {
        if interval <= 1 {
            return 0;
        }
        // FNV-1a
        let hash = key.bytes().fold(2_166_136_261_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
        });
        hash % interval
    }

    /// Whether the screen is due in the frame; then it isn't again for the interval. One which wasn't asked for a while, as a
    /// vehicle out of sight, is due as soon as it is.
    pub fn poll(&mut self, frame: u64) -> bool {
        if frame < self.next {
            return false;
        }
        self.next = frame + self.interval;
        true
    }

    /// Frames between two pictures.
    pub fn interval(&self) -> u64 {
        self.interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longer_interval_counts() {
        for (usual, wanted, expected) in [(4, 0, 4), (4, 10, 10), (4, 2, 4), (0, 0, 1), (-3, -1, 1)] {
            assert_eq!(FrameSchedule::effective_interval(usual, wanted), expected);
        }
    }

    #[test]
    fn a_screen_is_due_once_in_its_interval() {
        let mut schedule = FrameSchedule::new(100, 3, 0);
        let due: Vec<u64> = [100, 100, 101, 102, 103, 105, 106]
            .into_iter()
            .filter(|frame| schedule.poll(*frame))
            .collect();
        assert_eq!(due, [100, 103, 106]);
        let mut unseen = FrameSchedule::new(0, 5, 0);
        assert!(unseen.poll(0) && unseen.poll(42) && !unseen.poll(46) && unseen.poll(47));
    }

    #[test]
    fn the_phase_spreads_the_screens() {
        let name = "make:dynamic/pkp/ed72/tablica.wasm?$timetable=ed72-001";
        let phase = FrameSchedule::phase(name, 30);
        assert!(phase < 30);
        assert_eq!(phase, FrameSchedule::phase(name, 30));
        assert_eq!(FrameSchedule::phase(name, 1), 0);
        let phases: std::collections::HashSet<_> = (0..100)
            .map(|n| FrameSchedule::phase(&format!("screen{n}"), 30))
            .collect();
        assert!(phases.len() > 15);
        let mut schedule = FrameSchedule::new(1000, 30, phase);
        assert_eq!(
            (1000..1030).find(|frame| schedule.poll(*frame)),
            Some(1000 + u64::from(phase))
        );
    }
}
