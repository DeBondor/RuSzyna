// SPDX-License-Identifier: MPL-2.0
//! The beat of a game in a session.

/// The frame to go to when `done` are done and `due` are due. The game has a beat of its own, a frame each time, and only when the clock
/// of the session runs away from it several come at once, or one is left out: otherwise a beat would now and then have two or none.
///
/// The clock is late for a beat or early by some milliseconds, and in the first seconds it wanders by some 20 ms more, until it is found out
/// well. So a game which was left behind comes to rest in the middle of what it is let off, with two frames of room on both sides: brought
/// up only as far as to be let off, it would stand at the edge, and the next beat which is a little late would have two frames again.
pub fn beat(done: u64, due: u64) -> u64 {
    match due.checked_sub(done) {
        // ahead already: the clock stands, or was put back
        None => done,
        Some(0..=4) => done + 1,
        // a guest goes six frames in one beat and no more: from here those would bring it to the edge
        Some(8..=10) => done + 3,
        Some(_) => due - 1,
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
        // it stands: at most one more is done
        assert_eq!(beat(100, 100), 101);
        assert_eq!(beat(101, 100), 101);
        assert_eq!(beat(100, 90), 100);
        // after a hitch all of it is made up for, and once and for all
        assert_eq!(beat(100, 105), 104);
        assert_eq!(beat(100, 130), 129);
    }

    /// The frames of each beat, `most` at the most, while the clock goes `rate` frames in one, is late for every third beat by a quarter of a
    /// frame, and is off by `off` frames at a beat.
    fn steps(mut done: u64, rate: u64, most: u64, off: impl Fn(u64) -> f64) -> Vec<u64> {
        let step = |at: u64| {
            let late = if at.is_multiple_of(3) { 0.24 } else { 0.0 };
            let due = ((at * rate) as f64 + off(at) + late) as u64;
            let next = beat(done, due).min(done + most);
            next - std::mem::replace(&mut done, next)
        };
        (100..600).map(step).collect()
    }

    #[test]
    fn a_game_which_has_caught_up_keeps_its_beat() {
        for share in 0..20 {
            // the clock of who has just joined is slow or fast by up to 1.5 frames, and that is put right bit by bit
            for wrong in [-1.5, -1.0, 0.0, 1.0, 1.5] {
                let off = |at: u64| f64::from(share) / 20.0 + wrong * (1.0 - (at - 100) as f64 / 500.0);
                // joining takes longer than four frames
                for behind in 10..45 {
                    let steps = steps(100 - behind, 1, 6, off);
                    let caught_up = steps.iter().position(|step| *step == 1).expect("it does");
                    assert!(
                        steps[caught_up..].iter().all(|step| *step == 1),
                        "{behind} behind, {share}, {wrong}: {steps:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_time_sped_up_goes_as_evenly() {
        // those the game has
        for rate in [5, 10, 20, 60] {
            let steps = steps(100 * rate, rate, 1000, |_| 0.5);
            assert!(
                steps.iter().skip(20).all(|step| *step == rate),
                "{rate}: {:?}",
                &steps[..40]
            );
        }
    }
}
