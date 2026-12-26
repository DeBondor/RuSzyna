// SPDX-License-Identifier: MPL-2.0
//! The beat of a game in a session.

/// The frame to go to when `done` are done and `due` are due. The game has a beat of its own, a frame each time, and only when the clock
/// of the session runs away from it two come at once, or one is left out: otherwise a beat would now and then have two or none.
pub fn beat(done: u64, due: u64) -> u64 {
    match due.saturating_sub(done) {
        0 => done,
        1..=3 => done + 1,
        4..=12 => done + 2,
        _ => due,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beat_is_a_frame_unless_the_clock_is_far_from_it() {
        // the clock falls now before, now after the beat: still one frame each time
        let mut done = 100;
        let mut steps = Vec::new();
        for due in [101_u64, 103, 103, 105, 105, 107, 107] {
            let next = beat(done, due);
            steps.push(next - done);
            done = next;
        }
        assert_eq!(steps, [1; 7]);
        // it stands: nothing is done
        assert_eq!(beat(100, 100), 100);
        assert_eq!(beat(100, 90), 100);
        // a clock which is a little faster is followed bit by bit
        assert_eq!(beat(100, 105), 102);
        // after a hitch all of it is made up for
        assert_eq!(beat(100, 130), 130);
    }
}
