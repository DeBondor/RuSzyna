// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp
//! The search behind `dynobj_getnextisolated`, on any graph of tracks.

use std::collections::HashSet;
use std::hash::Hash;

/// How many tracks the search goes over at most: enough for a long single-track line, and it stops soon in a large station
/// without isolated circuits.
pub const MAX_TRACKS: usize = 1000;

/// The first circuit past the track `start`, going along it in `direction` (positive towards its second end), which
/// `start` itself isn't in. `None` at the end of the tracks, on a track passed already (a loop), or past [`MAX_TRACKS`].
///
/// `connected` gives the track past the end of a track, as the switches are set, and the direction of travel along it.
pub fn next_circuit<T, C>(
    start: T,
    direction: f64,
    mut connected: impl FnMut(T, f64) -> Option<(T, f64)>,
    mut circuits: impl FnMut(T) -> Vec<C>,
) -> Option<C>
where
    T: Copy + Eq + Hash,
    C: PartialEq,
{
    let own = circuits(start);
    let mut visited = HashSet::from([start]);
    let (mut track, mut direction) = (start, direction);
    for _ in 0..MAX_TRACKS {
        (track, direction) = connected(track, direction)?;
        if !visited.insert(track) {
            return None;
        }
        if let Some(found) = circuits(track).into_iter().find(|circuit| !own.contains(circuit)) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tracks 0..count in a row, each laid the same way.
    fn row(count: i32) -> impl FnMut(i32, f64) -> Option<(i32, f64)> {
        move |track, direction| {
            let next = if direction > 0.0 { track + 1 } else { track - 1 };
            (0..count).contains(&next).then_some((next, direction))
        }
    }

    #[test]
    fn the_first_circuit_the_start_is_not_in() {
        let circuits = |track: i32| match track {
            0 => vec!["west"],
            2 | 3 => vec!["here"],
            5 => vec!["here", "east"],
            6 => vec!["far"],
            _ => vec![],
        };
        assert_eq!(next_circuit(2, 1.0, row(10), circuits), Some("east"));
        assert_eq!(next_circuit(2, -1.0, row(10), circuits), Some("west"));
        assert_eq!(next_circuit(6, 1.0, row(10), circuits), None);
    }

    #[test]
    fn a_track_laid_the_other_way_turns_the_direction() {
        // from 0 onto 1, which is laid backwards: travelled towards its first end
        let connected = |track: i32, direction: f64| match (track, direction > 0.0) {
            (0, true) => Some((1, -1.0)),
            (1, false) => Some((2, 1.0)),
            _ => None,
        };
        let circuits = |track: i32| if track == 2 { vec!["c"] } else { vec![] };
        assert_eq!(next_circuit(0, 1.0, connected, circuits), Some("c"));
    }

    #[test]
    fn a_loop_and_a_long_line_end_the_search() {
        let mut steps = 0;
        let ring = |track: i32, direction: f64| {
            steps += 1;
            Some(((track + 1) % 5, direction))
        };
        assert_eq!(next_circuit(0, 1.0, ring, |_| Vec::<u8>::new()), None);
        assert_eq!(steps, 5);

        let at = |place: i32| move |track: i32| if track == place { vec![1] } else { vec![] };
        let far = MAX_TRACKS as i32;
        assert_eq!(next_circuit(0, 1.0, row(5000), at(far)), Some(1));
        assert_eq!(next_circuit(0, 1.0, row(5000), at(far + 1)), None);
    }
}
