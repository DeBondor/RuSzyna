// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/mirrors.h, vehicle/dynamic/update.cpp (updateMirrors), vehicle/dynamic/animations.cpp (UpdateMirror)
//! The mirrors of the cabs: unfolded on the side of the open doors, folded at speed.

use rsz_core::End;
use rsz_physics::types::{BySide, Side};
use serde::{Deserialize, Serialize};

/// What a mirror begins to do; it has a sound for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MirrorMove {
    /// It unfolds.
    Unfolding,
    /// It folds.
    Folding,
}

/// The mirrors of a side: those of the cab the crew is in move, the others stay folded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mirror {
    /// 0 folded, 1 unfolded.
    pub position: f64,
    /// Which way it moved in the last update: 1 unfolding, -1 folding.
    direction: i8,
}

impl Mirror {
    /// Moves it for so many seconds, a second from one end to the other. Tells when it sets off, or turns back.
    pub fn step(&mut self, folds: bool, door_permitted: bool, dt: f64) -> Option<MirrorMove> {
        let before = self.position;
        if folds {
            self.position = (self.position - dt).max(0.0);
        } else if door_permitted {
            self.position = (self.position + dt).min(1.0);
        }
        self.follow(self.position - before)
    }

    fn follow(&mut self, change: f64) -> Option<MirrorMove> {
        let direction = i8::from(change > 0.0) - i8::from(change < 0.0);
        let sets_off = direction != 0 && direction != self.direction;
        self.direction = direction;
        sets_off.then_some(if direction > 0 {
            MirrorMove::Unfolding
        } else {
            MirrorMove::Folding
        })
    }
}

/// The side of the mirror of a number, from 1: the odd ones on the left, as the doors.
pub fn side_of(number: usize) -> Side {
    super::doors::side_of(number)
}

/// The angle of a mirror \[deg\]. Only those at the end with the cab the crew is in (1 the front one, -1 the rear one) unfold.
pub fn angle(mirrors: &BySide<Mirror>, side: Side, end: End, occupied_cab: i32, max_angle: f64) -> f32 {
    let its_cab = match end {
        End::Front => occupied_cab > 0,
        End::Rear => occupied_cab < 0,
    };
    if its_cab {
        (max_angle * mirrors[side].position) as f32
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mirror_sounds_as_it_sets_off_and_not_while_it_moves() {
        // tests/unit/test_mirrors.cpp
        use MirrorMove::{Folding, Unfolding};
        let mut mirror = Mirror::default();
        let mut follow = |change| mirror.follow(change);
        assert_eq!(
            [0.0, 0.01, 0.01, 0.0].map(&mut follow),
            [None, Some(Unfolding), None, None]
        );
        assert_eq!([-0.01, -0.01].map(&mut follow), [Some(Folding), None]);
        // turned back on its way, and set off again the same way after a stop
        assert_eq!(
            [0.01, -0.01, 0.0, -0.01].map(&mut follow),
            [Some(Unfolding), Some(Folding), None, Some(Folding)]
        );
    }

    #[test]
    fn it_takes_a_second_and_needs_the_permit_of_its_door() {
        let mut mirror = Mirror::default();
        assert_eq!(mirror.step(false, false, 0.5), None);
        assert_eq!(mirror.position, 0.0);
        mirror.step(false, true, 0.75);
        mirror.step(false, true, 0.75);
        assert_eq!(mirror.position, 1.0);
        // with the permit gone it stays out until it folds
        mirror.step(false, false, 1.0);
        assert_eq!(mirror.position, 1.0);
        assert_eq!(mirror.step(true, true, 0.25), Some(MirrorMove::Folding));
        assert_eq!(mirror.position, 0.75);
        mirror.step(true, true, 5.0);
        assert_eq!(mirror.position, 0.0);
    }

    #[test]
    fn only_the_mirrors_of_the_cab_with_the_crew_unfold() {
        let mut mirrors = BySide::<Mirror>::default();
        mirrors[Side::Left].position = 0.5;
        assert_eq!(angle(&mirrors, Side::Left, End::Front, 1, 90.0), 45.0);
        assert_eq!(angle(&mirrors, Side::Left, End::Rear, 1, 90.0), 0.0);
        assert_eq!(angle(&mirrors, Side::Left, End::Rear, -1, 90.0), 45.0);
        assert_eq!(angle(&mirrors, Side::Right, End::Front, 1, 90.0), 0.0);
        assert_eq!(angle(&mirrors, Side::Left, End::Front, 0, 90.0), 0.0);
        assert_eq!((side_of(1), side_of(2)), (Side::Left, Side::Right));
    }
}
