// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/doorwings.h
//! How the wings of the doors stand for the position the physics gives the door of their side.
//!
//! The motion of a folding door in time is in `rsz_physics::doors::fold`; here is only what is seen of it.

use rsz_core::glam::Vec3;
use rsz_physics::types::Side;
use rsz_vehicle_def::fiz::{DoorKind, Doors};
use rsz_vehicle_def::mmd::DoorWing;

/// The side a wing is on: the odd ones (`door1`, `door3`) on the left, the even ones on the right.
pub fn side_of(number: usize) -> Side {
    if number.is_multiple_of(2) {
        Side::Right
    } else {
        Side::Left
    }
}

/// A sliding door: shifted along the vehicle \[m\].
pub fn slide(position: f32) -> Vec3 {
    Vec3::new(0.0, 0.0, position)
}

/// A plug door: pushed out first, up to the range, then slid along the vehicle.
pub fn plug(position: f32, range_out: f32) -> Vec3 {
    Vec3::new(
        (position * 2.0).min(range_out),
        0.0,
        (position - range_out * 0.5).max(0.0),
    )
}

/// The angles of a folding door \[deg\]: of the smaller wing, of the larger one which hangs on it, and of the step which hangs on
/// that.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FoldAngles {
    /// The smaller wing.
    pub smaller: f32,
    /// The larger wing, against the smaller one.
    pub larger: f32,
    /// The step under it.
    pub step: f32,
}

/// The angles of a folding door open so many degrees.
pub fn fold(position: f32) -> FoldAngles {
    FoldAngles {
        smaller: position,
        larger: -position - position,
        step: position,
    }
}

/// How a wing is moved from its place in the closed door.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WingPose {
    /// Shifted in the frame of the submodel \[m\].
    Shifted(Vec3),
    /// Turned about the `x` axis of the submodel \[deg\].
    Turned(f32),
    /// Folded.
    Folded(FoldAngles),
}

/// How a wing moves: as the `.fiz` says of all doors, or in its own way (`animdoor:` of the `.mmd`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WingMotion {
    /// Its kind.
    pub kind: DoorKind,
    /// Its shift \[m\] or angle \[deg\] with the door fully open.
    pub range: f32,
    /// How far a plug wing goes out \[m\].
    pub range_out: f32,
    /// It has a range of its own, and is as far along it as the door of its side is along that of the `.fiz`.
    pub own: bool,
}

impl WingMotion {
    /// The motion of the wing of a number.
    pub fn of(number: usize, doors: &Doors, wings: &[DoorWing]) -> Self {
        let own = wings
            .iter()
            .rev()
            .find(|wing| usize::try_from(wing.number).is_ok_and(|given| given == number));
        match own {
            Some(wing) => Self {
                kind: wing.kind,
                range: wing.range,
                range_out: wing.range_out,
                own: true,
            },
            None => Self {
                kind: doors.kind,
                range: doors.range,
                range_out: doors.range_out,
                own: false,
            },
        }
    }

    /// Where the wing is with the door of its side at a position, `rock` being the rocking of a folding door which holds.
    pub fn pose(&self, position: f32, rock: f32, door_range: f32) -> WingPose {
        let along = |position: f32| {
            if self.own {
                wing_position(position, door_range, self.range)
            } else {
                position
            }
        };
        match self.kind {
            DoorKind::Shift => WingPose::Shifted(slide(along(position))),
            DoorKind::Rotate => WingPose::Turned(along(position)),
            DoorKind::Fold => WingPose::Folded(fold(along(position + rock))),
            DoorKind::Plug => WingPose::Shifted(plug(along(position), self.range_out)),
        }
    }
}

/// The shift or angle of a wing which opens over its own range, while the door of its side opens over that of the door.
pub fn wing_position(door_position: f32, door_range: f32, wing_range: f32) -> f32 {
    if door_range == 0.0 {
        0.0
    } else {
        door_position / door_range * wing_range
    }
}

/// How far open a door is, 0 to 1. A door without a range is open or closed.
pub fn openness(position: f32, range: f32, open: bool) -> f64 {
    if range == 0.0 {
        f64::from(u8::from(open))
    } else {
        f64::from((position / range).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doors() -> Doors {
        Doors {
            kind: DoorKind::Fold,
            range: 80.0,
            ..Doors::default()
        }
    }

    #[test]
    fn odd_wings_are_on_the_left_and_even_ones_on_the_right() {
        let sides: Vec<_> = (1..=4).map(side_of).collect();
        assert_eq!(sides, [Side::Left, Side::Right, Side::Left, Side::Right]);
    }

    #[test]
    fn a_sliding_wing_shifts_along_the_vehicle() {
        assert_eq!(slide(0.65), Vec3::new(0.0, 0.0, 0.65));
    }

    #[test]
    fn a_plug_wing_goes_out_first_and_then_slides() {
        assert_eq!(plug(0.0, 0.1), Vec3::ZERO);
        let out = plug(0.02, 0.1);
        assert!((out.x - 0.04).abs() < 1e-6 && out.z == 0.0);
        let open = plug(0.7, 0.1);
        assert!(open.x == 0.1 && open.y == 0.0 && (open.z - 0.65).abs() < 1e-6);
    }

    #[test]
    fn the_larger_wing_folds_twice_as_far_the_other_way() {
        let angles = fold(40.0);
        assert_eq!((angles.smaller, angles.larger, angles.step), (40.0, -80.0, 40.0));
        assert_eq!(fold(0.0), FoldAngles::default());
    }

    #[test]
    fn a_wing_with_its_own_range_is_as_far_along_it_as_the_door() {
        assert_eq!(wing_position(40.0, 80.0, 0.9), 0.45);
        assert_eq!(wing_position(40.0, 0.0, 0.9), 0.0);
        let wings = [
            DoorWing {
                number: 3,
                kind: DoorKind::Shift,
                range: 0.5,
                range_out: 0.0,
            },
            DoorWing {
                number: 3,
                kind: DoorKind::Plug,
                range: 0.9,
                range_out: 0.06,
            },
        ];
        // the latest entry counts, and only for its wing
        let third = WingMotion::of(3, &doors(), &wings).pose(80.0, 0.0, 80.0);
        let WingPose::Shifted(shift) = third else {
            panic!("{third:?}")
        };
        assert!((shift.x - 0.06).abs() < 1e-6 && (shift.z - 0.87).abs() < 1e-6);
        let first = WingMotion::of(1, &doors(), &wings).pose(80.0, -5.0, 80.0);
        assert_eq!(first, WingPose::Folded(fold(75.0)));
    }

    #[test]
    fn a_door_without_a_range_is_open_or_closed() {
        assert_eq!(openness(0.0, 0.0, true), 1.0);
        assert_eq!(openness(0.0, 0.0, false), 0.0);
        assert_eq!(openness(0.45, 0.9, false), 0.5);
        // a wing turned the other way has a negative range
        assert_eq!(openness(-45.0, -90.0, false), 0.5);
    }
}
