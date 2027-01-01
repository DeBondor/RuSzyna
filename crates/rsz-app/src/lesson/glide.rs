// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/drivinglesson.cpp (glide, view_angles), application/drivinglessonoverlay.cpp (update_view)
//! The head of the driver, which a lesson turns and moves to where a control is seen from, and back.

use rsz_core::glam::{DVec2, DVec3};

/// Seconds a way takes.
const DURATION: f64 = 1.2;
/// Who turned the head by more than this meanwhile keeps it, radians.
const TURNED: f64 = 0.15;

/// The head on its way: by how much in all. What the player does to the view meanwhile stays.
#[derive(Clone, Copy, Debug)]
struct Glide {
    way: DVec3,
    turn: DVec2,
    time: f64,
}

impl Glide {
    /// Goes on by `dt` seconds; returns by how much it moved and turned.
    fn update(&mut self, dt: f64) -> (DVec3, DVec2) {
        let share = |time: f64| {
            let part = (time / DURATION).clamp(0.0, 1.0);
            part * part * (3.0 - 2.0 * part)
        };
        let before = share(self.time);
        self.time = (self.time + dt.max(0.0)).min(DURATION);
        let part = share(self.time) - before;
        (self.way * part, self.turn * part)
    }
}

/// What a step wants to be seen, in the axes of the vehicle: `x` to its left, `z` to its front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    /// The number of the step.
    pub step: usize,
    /// The control and the way of the eye to where it is seen from. Nothing: the head goes back.
    pub view: Option<(DVec3, DVec3)>,
}

/// The angles of a way in the axes of the vehicle: to the left and up.
fn angles(way: DVec3) -> DVec2 {
    let length = way.length();
    if length <= 0.0 {
        return DVec2::ZERO;
    }
    DVec2::new(way.x.atan2(way.z), (way.y / length).clamp(-1.0, 1.0).asin())
}

/// The shorter way round.
fn wrapped(angle: f64) -> f64 {
    let whole = std::f64::consts::TAU;
    (angle + whole * 0.5).rem_euclid(whole) - whole * 0.5
}

/// Leads the head of the driver through a lesson.
#[derive(Clone, Debug, Default)]
pub struct Lead {
    /// Steps which were looked at: one which is done again doesn't turn the head anew.
    seen: usize,
    glide: Option<Glide>,
    /// Where the eye is from its seat.
    offset: DVec3,
    /// The way and the turn of the last step, and the angles it ended at.
    moved: Option<(DVec3, DVec2, DVec2)>,
}

impl Lead {
    /// Goes on by `dt` seconds of the clock on the wall. `eye` is where the eye is without this, `look` where it looks, both in the axes of
    /// the vehicle. Returns by how much the head turns now: to the left and up, radians. [`Lead::offset`] is how far the eye is from its
    /// place.
    pub fn follow(&mut self, aim: Aim, eye: DVec3, look: DVec3, dt: f64) -> DVec2 {
        if aim.step >= self.seen {
            self.seen = aim.step + 1;
            let now = angles(look);
            if let Some((way, turn, at)) = self.moved.take() {
                let aside = DVec2::new(wrapped(now.x - at.x), now.y - at.y);
                let turn = if aside.length() > TURNED {
                    DVec2::ZERO
                } else {
                    -turn
                };
                self.glide = Some(Glide {
                    way: -way,
                    turn,
                    time: 0.0,
                });
            }
            if let Some((control, way)) = aim.view {
                let at = angles(control - eye - way);
                let turn = DVec2::new(wrapped(at.x - now.x), at.y - now.y);
                // from where the head is now, wherever the last step left it
                let to = way - self.offset;
                self.glide = Some(Glide {
                    way: to,
                    turn,
                    time: 0.0,
                });
                self.moved = Some((way, turn, at));
            }
        }
        let Some(glide) = &mut self.glide else {
            return DVec2::ZERO;
        };
        let (way, turn) = glide.update(dt.min(0.05));
        self.offset += way;
        if glide.time >= DURATION {
            self.glide = None;
            if self.moved.is_none() {
                self.offset = DVec3::ZERO;
            }
        }
        turn
    }

    /// How far the eye is from its place, in the axes of the vehicle.
    pub fn offset(&self) -> DVec3 {
        self.offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_goes_to_the_control_once_and_back_with_the_next_step() {
        let mut lead = Lead::default();
        let (eye, control) = (DVec3::new(0.5, 2.5, 7.0), DVec3::new(1.5, 2.0, 7.4));
        let way = DVec3::new(0.0, 0.2, 0.4);
        let mut look = DVec2::ZERO;
        let run = |lead: &mut Lead, look: &mut DVec2, aim: Aim| {
            let mut largest: f64 = 0.0;
            for _ in 0..100 {
                let before = lead.offset();
                let ahead = DVec3::new(
                    look.x.sin() * look.y.cos(),
                    look.y.sin(),
                    look.x.cos() * look.y.cos(),
                );
                *look += lead.follow(aim, eye, ahead, 0.03);
                largest = largest.max((lead.offset() - before).z.abs());
            }
            assert!(largest < 0.4 * 0.05, "it doesn't jump: {largest}");
        };
        let first = Aim {
            step: 0,
            view: Some((control, way)),
        };
        run(&mut lead, &mut look, first);
        assert!(lead.offset().distance(way) < 1e-9);
        // a metre to the left at the same place along the vehicle, 70 cm below
        assert!((look - angles(control - eye - way)).length() < 1e-9 && look.x > 1.5 && look.y < 0.0);
        let second = Aim { step: 1, view: None };
        run(&mut lead, &mut look, second);
        assert!(lead.offset().length() < 1e-9 && look.length() < 1e-9, "{look}");
        // it came undone: the head stays where the player has it
        run(&mut lead, &mut look, first);
        assert_eq!(lead.offset(), DVec3::ZERO);
    }

    #[test]
    fn who_turned_the_head_keeps_it() {
        let mut lead = Lead::default();
        let aim = |step, view| Aim { step, view };
        let there = Some((DVec3::new(1.0, 0.0, 1.0), DVec3::ZERO));
        for _ in 0..50 {
            lead.follow(aim(0, there), DVec3::ZERO, DVec3::Z, 0.05);
        }
        // they look to the right now and not at the control
        let turned = lead.follow(aim(1, None), DVec3::ZERO, DVec3::NEG_X, 0.05);
        assert_eq!(turned, DVec2::ZERO);
    }
}
