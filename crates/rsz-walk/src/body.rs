// SPDX-License-Identifier: MPL-2.0
//! The body of a person against the surfaces around it: sliding along walls, finding the floor, the room over the head.
//!
//! The body is a capsule as people play it: round seen from above, narrower at the head, and open below the height of a step,
//! where the legs are. What is lower than a step can't stop it; the ball under it finds the floor and lifts it instead. Every
//! wall therefore pushes exactly sideways, so nothing can press a person through a floor.

use crate::geom::{Flat, ball_rest};
use crate::mesh::Surface;
use crate::near::{Owner, Surroundings};
use rsz_core::glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

/// The measures and abilities of a person. The defaults fit the doors and corridors of real coaches.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    /// Half the width of the trunk, m.
    pub radius: f64,
    /// Of somebody who turns sideways to get through where it is tight, as in the corridor of a locomotive.
    pub slim_radius: f64,
    /// Half the width of the head, m.
    pub head_radius: f64,
    /// Standing, from the feet to the top of the head, m.
    pub height: f64,
    /// With `crouch` held.
    pub crouch_height: f64,
    /// How low one ducks by oneself to get under something.
    pub duck_height: f64,
    /// The eyes below the top of the head. The C++ keeps them from 0.5 to 1.8 m above the floor of a cab.
    pub eye_below_top: f64,
    /// The highest step taken without climbing.
    pub step: f64,
    /// The ball which feels the floor; its size is how smoothly steps are taken.
    pub ball: f64,
    /// The highest edge climbed with the jump key.
    pub climb: f64,
    /// m/s
    pub walk_speed: f64,
    /// With the run key, m/s.
    pub run_speed: f64,
    /// Bent down, m/s.
    pub crouch_speed: f64,
    /// Up and down a ladder, m/s.
    pub ladder_speed: f64,
    /// Straight up, m/s. 2.6 is a hop of 0.34 m.
    pub jump_speed: f64,
    /// m/s^2
    pub acceleration: f64,
    /// How fast somebody faster than they can run slows down on their feet, m/s^2.
    pub skid: f64,
    /// Steering in the air, m/s^2.
    pub air_acceleration: f64,
    /// The sideways pull people stand up to without a step, m/s^2.
    pub steady: f64,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            radius: 0.22,
            slim_radius: 0.15,
            head_radius: 0.13,
            height: 1.75,
            crouch_height: 1.2,
            duck_height: 1.5,
            eye_below_top: 0.12,
            step: 0.37,
            ball: 0.2,
            climb: 1.15,
            walk_speed: 1.6,
            run_speed: 4.5,
            crouch_speed: 0.8,
            ladder_speed: 0.9,
            jump_speed: 2.6,
            acceleration: 14.0,
            skid: 6.0,
            air_acceleration: 2.0,
            steady: 1.2,
        }
    }
}

impl Body {
    /// The same person turned sideways.
    pub(crate) fn sideways(&self) -> Self {
        let radius = self.slim_radius.min(self.radius);
        Self {
            radius,
            head_radius: self.head_radius.min(radius),
            ..*self
        }
    }
}

/// Steeper than about 50 degrees is not a floor.
pub(crate) const FIRM: f64 = 0.64;
/// Steeper than about 75 degrees is a wall, which nobody even slides down on their feet.
const WALL: f64 = 0.26;
/// The surface of the frame a person is in is kept until another one is this much higher.
const LOYALTY: f64 = 0.03;
/// Being this deep in a wall is as good as touching it, m.
pub(crate) const TOUCH: f64 = 1e-3;

/// What stops a body with the feet at one height.
pub(crate) struct Obstacles {
    list: Vec<(Flat, f64)>,
}

/// Heights a body stands at: `low` is under what it steps over.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stand {
    pub low: f64,
    pub top: f64,
}

impl Obstacles {
    /// `at` and `reach` leave out what is too far to matter. Doors in `skip` are left out as well.
    pub fn new(near: &Surroundings, body: &Body, s: Stand, at: DVec2, reach: f64, skip: &[usize]) -> Self {
        let neck = (s.top - 0.22).max(s.low + 0.1);
        let mut list = Vec::with_capacity(16);
        let mut add = |f: Option<Flat>, radius: f64| {
            if let Some(f) = f
                && f.distance(at) <= radius + reach
            {
                list.push((f, radius));
            }
        };
        let far = body.radius.max(body.head_radius) + reach;
        for t in near.triangles.iter().filter(|t| t.may_reach(at, far)) {
            add(Flat::cut(&t.points, s.low, neck), body.radius);
            add(Flat::cut(&t.points, neck, s.top), body.head_radius);
        }
        for (i, d) in near.doors.iter().enumerate() {
            if !skip.contains(&i) && s.low < d.center.y + d.height + 0.3 && s.top > d.center.y {
                for (a, b) in d.leaves() {
                    add(Some(Flat::line(a, b)), body.radius);
                }
            }
        }
        Self { list }
    }

    /// How deep the body is in the deepest obstacle at a place.
    pub fn depth(&self, at: DVec2) -> f64 {
        self.list
            .iter()
            .fold(0.0, |d, (f, r)| f64::max(d, r - f.distance(at)))
    }

    /// Whether anything stands between two places.
    pub fn crosses(&self, from: DVec2, to: DVec2) -> bool {
        self.list.iter().any(|(f, _)| f.crossed(from, to))
    }

    /// Moves the body by `delta`, along the walls where they stand in the way. The way of the middle of the body never
    /// crosses anything, and a body which is within something is let out but never deeper in.
    pub fn slide(&self, from: DVec2, delta: DVec2, radius: f64) -> DVec2 {
        let steps = (delta.length() / (0.4 * radius)).ceil().max(1.0);
        let mut at = from;
        for _ in 0..steps as usize {
            let next = self.push_out(at, at + delta / steps);
            if next == at {
                break;
            }
            at = next;
        }
        at
    }

    fn push_out(&self, from: DVec2, to: DVec2) -> DVec2 {
        const ENOUGH: f64 = 1e-7;
        let mut at = to;
        for _ in 0..12 {
            let mut worst = (ENOUGH, DVec2::ZERO);
            for (f, r) in &self.list {
                let q = f.nearest(at);
                let mut away = at - q;
                let mut distance = away.length();
                if f.holds(at) || (distance < 0.5 * r && f.crossed(from, at)) {
                    // gone over the edge: back the way it came
                    distance = -distance;
                    away = -away;
                }
                let depth = r - distance;
                if depth > worst.0 {
                    let way = away.normalize_or_zero();
                    let way = if way == DVec2::ZERO {
                        (from - q).normalize_or_zero()
                    } else {
                        way
                    };
                    worst = (depth, way * depth);
                }
            }
            if worst.1 == DVec2::ZERO {
                break;
            }
            at += worst.1;
        }
        if at == from {
            return from;
        }
        let deep = self.depth(at);
        if (deep > TOUCH && deep > self.depth(from) + ENOUGH) || self.crosses(from, at) {
            from
        } else {
            at
        }
    }
}

/// What the ball under a person rests on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Support {
    pub height: f64,
    pub normal: DVec3,
    pub owner: Owner,
    /// Made for standing on; otherwise a slope too steep, or furniture.
    pub firm: bool,
}

/// The highest floor, and the highest other thing, between two heights. `own` tells what belongs to the frame of the person,
/// which is preferred so that nobody flickers between a train and a platform.
pub(crate) fn find_support(
    near: &Surroundings,
    body: &Body,
    at: DVec2,
    heights: (f64, f64),
    own: impl Fn(Owner) -> bool,
) -> (Option<Support>, Option<Support>) {
    // [firm][own]
    let mut best: [[Option<Support>; 2]; 2] = [[None; 2]; 2];
    for t in &near.triangles {
        if t.surface == Surface::Barrier || t.normal.y < WALL || !t.may_reach(at, body.ball) {
            continue;
        }
        let Some(height) = ball_rest(&t.points, t.normal, at, body.ball) else {
            continue;
        };
        if height < heights.0 || height > heights.1 {
            continue;
        }
        let firm = t.surface == Surface::Floor && t.normal.y >= FIRM;
        let slot = &mut best[usize::from(firm)][usize::from(own(t.owner))];
        if slot.is_none_or(|b| height > b.height) {
            *slot = Some(Support {
                height,
                normal: t.normal,
                owner: t.owner,
                firm,
            });
        }
    }
    let choose = |b: [Option<Support>; 2]| match b {
        [Some(other), Some(own)] if other.height > own.height + LOYALTY => Some(other),
        [_, Some(own)] => Some(own),
        [other, None] => other,
    };
    (choose(best[1]), choose(best[0]))
}

/// How high the top of the head can go from `top` before it meets something, `rise` at most, to a few millimetres.
pub(crate) fn room_above(near: &Surroundings, body: &Body, at: DVec2, top: f64, rise: f64) -> f64 {
    let free = |rise: f64| {
        let mut around = near
            .triangles
            .iter()
            .filter(|t| t.may_reach(at, body.head_radius));
        around.all(|t| {
            Flat::cut(&t.points, top, top + rise).is_none_or(|f| f.distance(at) >= body.head_radius * 0.9)
        })
    };
    if rise <= 0.0 || free(rise) {
        return rise.max(0.0);
    }
    let (mut low, mut high) = (0.0, rise);
    for _ in 0..8 {
        let middle = 0.5 * (low + high);
        if free(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surroundings(walls: &[[DVec2; 2]]) -> Surroundings {
        let mut s = Surroundings::empty(rsz_core::Frame::World);
        for [a, b] in walls {
            let p = |v: &DVec2, y: f64| DVec3::new(v.x, y, v.y);
            for points in [
                [p(a, 0.0), p(b, 0.0), p(b, 3.0)],
                [p(a, 0.0), p(b, 3.0), p(a, 3.0)],
            ] {
                s.push(points, Surface::Solid, Owner::Ground);
            }
        }
        s
    }

    fn slide(walls: &[[DVec2; 2]], from: DVec2, delta: DVec2) -> DVec2 {
        let (near, body) = (surroundings(walls), Body::default());
        let stand = Stand { low: 0.35, top: 1.75 };
        Obstacles::new(&near, &body, stand, from, delta.length() + 1.0, &[]).slide(from, delta, body.radius)
    }

    const WALL_X: [DVec2; 2] = [DVec2::new(1.0, -5.0), DVec2::new(1.0, 5.0)];

    #[test]
    fn slides_along_a_wall_and_stops_before_it() {
        let end = slide(&[WALL_X], DVec2::ZERO, DVec2::new(3.0, 1.0));
        assert!((end.x - 0.78).abs() < 1e-6, "{end}");
        assert!((end.y - 1.0).abs() < 1e-6, "{end}");
        // from the other side as well: walls have no back
        let end = slide(&[WALL_X], DVec2::new(2.0, 0.0), DVec2::new(-3.0, 1.0));
        assert!((end.x - 1.22).abs() < 1e-6, "{end}");
    }

    #[test]
    fn a_corner_and_a_narrow_gap_stop_it_and_let_it_go_again() {
        let sharp = [
            [DVec2::new(1.0, 0.0), DVec2::new(-1.0, 0.3)],
            [DVec2::new(1.0, 0.0), DVec2::new(-1.0, -0.3)],
        ];
        let from = DVec2::new(-3.0, 0.0);
        let end = slide(&sharp, from, DVec2::new(5.0, 0.0));
        assert!(end.x < -0.4, "{end}");
        let back = slide(&sharp, end, DVec2::new(-1.0, 0.0));
        assert!((back - end).length() > 0.9);
        // 0.4 m between two posts is less than the body
        let gap = [
            [DVec2::new(1.0, 0.2), DVec2::new(1.0, 5.0)],
            [DVec2::new(1.0, -0.2), DVec2::new(1.0, -5.0)],
        ];
        assert!(slide(&gap, DVec2::ZERO, DVec2::new(3.0, 0.03)).x < 1.0);
        let gap = [
            [DVec2::new(1.0, 0.25), DVec2::new(1.0, 5.0)],
            [DVec2::new(1.0, -0.25), DVec2::new(1.0, -5.0)],
        ];
        assert!((slide(&gap, DVec2::ZERO, DVec2::new(3.0, 0.0)).x - 3.0).abs() < 1e-6);
    }

    #[test]
    fn somebody_within_a_wall_is_let_out_on_their_own_side() {
        let end = slide(&[WALL_X], DVec2::new(0.9, 0.0), DVec2::ZERO);
        assert!((end.x - 0.78).abs() < 1e-6, "{end}");
        let end = slide(&[WALL_X], DVec2::new(1.1, 0.0), DVec2::new(-0.05, 0.0));
        assert!((end.x - 1.22).abs() < 1e-6, "{end}");
    }

    #[test]
    fn nothing_moves_somebody_who_stands_still() {
        let from = slide(&[WALL_X], DVec2::ZERO, DVec2::new(3.0, 1.0));
        let mut at = from;
        for _ in 0..1000 {
            at = slide(&[WALL_X], at, DVec2::ZERO);
        }
        assert!((at - from).length() < 1e-6);
        assert_eq!(slide(&[WALL_X], DVec2::ZERO, DVec2::ZERO), DVec2::ZERO);
    }

    #[test]
    fn the_own_floor_is_kept_until_the_other_is_higher() {
        let mut s = Surroundings::empty(rsz_core::Frame::World);
        let square = |x0: f64, y: f64| {
            [
                DVec3::new(x0, y, -9.0),
                DVec3::new(x0 + 9.0, y, -9.0),
                DVec3::new(x0, y, 9.0),
            ]
        };
        for (x, y, owner) in [
            (0.0, 1.0, Owner::Ground),
            (0.0, 1.02, Owner::Vehicle(rsz_core::VehicleId(1))),
        ] {
            let points = square(x, y);
            s.push(points, Surface::Floor, owner);
        }
        let body = Body::default();
        let on = |own: Owner| {
            find_support(&s, &body, DVec2::new(1.0, 0.0), (0.0, 2.0), |o| o == own)
                .0
                .unwrap()
                .owner
        };
        let train = Owner::Vehicle(rsz_core::VehicleId(1));
        assert_eq!(on(Owner::Ground), Owner::Ground);
        assert_eq!(on(train), train);
        s.triangles[1].points = square(0.0, 1.1);
        let (firm, _) = find_support(&s, &body, DVec2::new(1.0, 0.0), (0.0, 2.0), |o| {
            o == Owner::Ground
        });
        assert_eq!(firm.unwrap().owner, train);
    }
}
