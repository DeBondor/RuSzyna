// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/crossways.h
//! The ways over a crossroads of roads and the ends they join, by number: where a vehicle on one of them is for another one
//! which goes by another way (MaSzyna #1458).
//!
//! The ends are numbered 0 to 3: 0 and 1 the ends of the first path of the crossroads, 2 and 3 those of the second one. Of
//! three roads there are three ways.

use rsz_track::Over;

/// The start and the end of each way with four roads, and with three.
const FOUR: [[u8; 2]; 6] = [[0, 1], [2, 3], [1, 2], [2, 0], [0, 3], [3, 1]];
const THREE: [[u8; 2]; 3] = [[0, 1], [2, 0], [1, 2]];

/// The ends a way leads from and to, gone over as told.
fn ends(roads: usize, over: Over) -> Option<(u8, u8)> {
    let ways: &[[u8; 2]] = if roads == 4 { &FOUR } else { &THREE };
    let [start, end] = *ways.get(usize::from(over.path))?;
    Some(if over.forwards { (start, end) } else { (end, start) })
}

/// A vehicle on a crossroads as one going by a way of it sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    /// From where that way comes in \[m\].
    pub along: f64,
    /// Whether the path the vehicle is on runs along that way.
    pub along_path: bool,
}

/// The place on a way so long \[m\] of a vehicle at a distance along another path, which is so long \[m\]: the two part at one
/// end or meet at one. None where they only cross each other.
pub(super) fn seen_from(
    roads: usize,
    (way, length): (Over, f64),
    (path, position, path_length): (u8, f64, f64),
) -> Option<Seen> {
    let (from, to) = ends(roads, way)?;
    [true, false].into_iter().find_map(|along_path| {
        let other = Over {
            path,
            forwards: along_path,
        };
        let travelled = if along_path {
            position
        } else {
            path_length - position
        };
        let (other_from, other_to) = ends(roads, other)?;
        let along = if other == way || other_from == from {
            travelled
        } else if other_to == to {
            length - (path_length - travelled)
        } else {
            return None;
        };
        Some(Seen { along, along_path })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(
        roads: usize,
        way: i8,
        length: f64,
        other: u8,
        position: f64,
        other_length: f64,
    ) -> Option<(f64, bool)> {
        let way = Over::from_number(way).expect("a way");
        seen_from(roads, (way, length), (other - 1, position, other_length))
            .map(|seen| (seen.along, seen.along_path))
    }

    #[test]
    fn a_vehicle_on_another_way_is_placed_by_the_end_the_two_have_in_common() {
        // three roads: 1 leads from the end 0 to 1, 3 from 1 to 2, 2 from 2 to 0
        // the same way, the same way round and the other way round
        assert_eq!(seen(3, 1, 20.0, 1, 5.0, 20.0), Some((5.0, true)));
        assert_eq!(seen(3, -1, 20.0, 1, 5.0, 20.0), Some((15.0, false)));
        // both start at the end 1: from it by -1 to the end 0, the other one by 3 to the end 2, 4 m on
        assert_eq!(seen(3, -1, 20.0, 3, 4.0, 14.0), Some((4.0, true)));
        // both lead to the end 1: by 1 from the end 0, the other one by 3 the other way round, 4 m short of that end
        assert_eq!(seen(3, 1, 20.0, 3, 4.0, 14.0), Some((16.0, false)));
        // four roads: 1 and 2 only cross each other
        assert_eq!(seen(4, 1, 20.0, 2, 4.0, 20.0), None);
        assert_eq!(seen(4, 3, 20.0, 5, 4.0, 20.0), None);
    }

    #[test]
    fn every_end_is_reached_from_every_other_one_by_one_way() {
        for (roads, ways) in [(3, 3), (4, 6)] {
            for from in 0..roads {
                for to in 0..roads {
                    let count = (-ways..=ways)
                        .filter_map(Over::from_number)
                        .filter(|over| ends(roads, *over) == Some((from as u8, to as u8)))
                        .count();
                    assert_eq!(count, usize::from(from != to));
                }
            }
        }
        assert_eq!(
            ends(
                4,
                Over {
                    path: 6,
                    forwards: true
                }
            ),
            None
        );
    }
}
