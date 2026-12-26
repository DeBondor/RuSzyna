// SPDX-License-Identifier: MPL-2.0
//! Edges, ladders and seats: the ways a person goes other than on the feet.

use crate::body::{Obstacles, Stand, TOUCH, find_support};
use crate::geom::{Aabb, flat, inverse, lift};
use crate::near::Surroundings;
use crate::person::{After, Mode, Shift, WalkEvent, Walker};
use crate::step::Stepper;
use crate::vehicle::Ladder;
use crate::world::{LadderRef, SeatRef, WalkWorld};
use rsz_core::Frame;
use rsz_core::glam::{DVec2, DVec3};

/// How far one reaches for a ladder, m.
const REACH: f64 = 0.5;
/// How far a hand on a seat may be when sitting down, m.
const SEAT_REACH: f64 = 1.7;
/// A door less open than this lets nobody up or down its ladder.
const OPEN: f64 = 0.6;

/// Something near a person they could use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Usable {
    /// A seat which is within reach.
    Seat(SeatRef),
    /// A door opened by hand.
    Door {
        /// The vehicle the door is of.
        vehicle: rsz_core::VehicleId,
        /// The number of the door among the openings of the vehicle.
        opening: usize,
    },
}

/// The seat or door by hand a person looks at the most, for the prompt of the use key.
pub fn usable(walker: &Walker, world: &WalkWorld) -> Option<Usable> {
    let feet = walker.feet_in_world(world)?;
    let eyes = walker.eyes_in_world(world)?;
    let ahead = eyes.rotation * DVec3::Z;
    let region = Aabb::new(feet, feet).inflate(DVec3::splat(2.0));
    let mut best: Option<(f64, Usable)> = None;
    world.vehicles_near(&region, |id, v| {
        let pose = v.motion().pose;
        let local = pose.to_local(feet);
        let mut offer = |place: DVec3, far: f64, what: Usable| {
            let way = pose.to_parent(place) - eyes.position;
            let score = way.normalize_or_zero().dot(ahead);
            // a seat beside one is far below the eyes: turning to it is enough, nobody has to look down first
            let turned = flat(way).normalize_or_zero().dot(flat(ahead).normalize_or_zero());
            if far <= SEAT_REACH && (score > 0.5 || turned > 0.7) && best.is_none_or(|b| score > b.0) {
                best = Some((score, what));
            }
        };
        for (i, s) in v.walk().seats.iter().enumerate() {
            if let Ok(seat) = u16::try_from(i) {
                let what = Usable::Seat(SeatRef { vehicle: id, seat });
                offer(s.position + DVec3::Y * s.cushion, reach_of_seat(local, s), what);
            }
        }
        for (i, o) in v.walk().openings.iter().enumerate() {
            if o.kind == crate::vehicle::OpeningKind::Manual && (local.y - o.center.y).abs() < 1.6 {
                let what = Usable::Door {
                    vehicle: id,
                    opening: i,
                };
                offer(o.center + DVec3::Y, o.distance(local), what);
            }
        }
    });
    best.map(|b| b.1)
}

fn reach_of_seat(feet: DVec3, s: &crate::vehicle::Seat) -> f64 {
    if (feet.y - s.position.y).abs() > 0.8 {
        return f64::INFINITY;
    }
    flat(feet - s.position).length().min(flat(feet - s.exit).length())
}

impl Stepper<'_> {
    /// Sits down, when the seat is near and free.
    pub(crate) fn sit(&mut self, seat: SeatRef) {
        if !matches!(self.w.mode, Mode::Ground) || self.crowd.is_taken(seat, self.me) {
            return;
        }
        let there = Frame::Vehicle(seat.vehicle);
        let (Some(s), Some(relative)) = (self.world.seat(seat), self.world.relative(self.w.frame, there))
        else {
            return;
        };
        if reach_of_seat(relative.to_parent(self.w.position), s) > SEAT_REACH {
            return;
        }
        let (to, yaw) = (s.position, s.yaw);
        self.go_to(there);
        // turns round while sitting down; the eyes follow
        let eyes = self.w.eyes();
        self.w.yaw = yaw;
        self.w.pitch = 0.0;
        self.w.keep_eyes(&eyes);
        self.shift(to, 0.7, After::Sit(seat));
    }

    /// Stands up from a seat, to where there is room.
    pub(crate) fn stand(&mut self) {
        let Mode::Sitting(seat) = self.w.mode else {
            return;
        };
        let to = match (self.world.seat(seat), self.world.vehicle(seat.vehicle)) {
            (Some(s), Some(v)) => v
                .walk()
                .grid
                .nearest(s.exit, 0.15)
                .map_or(s.exit, |free| DVec3::new(s.exit.x, free.y, s.exit.z)),
            _ => self.w.position,
        };
        self.shift(to, 0.6, After::Stand);
        self.events.push(WalkEvent::Stood);
    }

    pub(crate) fn shift(&mut self, to: DVec3, duration: f64, then: After) {
        self.w.velocity = DVec3::ZERO;
        self.w.squeeze = 0.0;
        self.w.mode = Mode::Shift(Shift {
            from: self.w.position,
            to,
            done: 0.0,
            duration,
            then,
        });
    }

    /// Pulls the person up onto an edge in front of them, when there is one and room above it.
    pub(crate) fn climb_edge(&mut self) -> bool {
        let body = self.body;
        let feet = self.w.position;
        let wish = self.wish();
        let way = wish.try_normalize().unwrap_or(self.w.facing());
        let region = Aabb::new(
            feet - DVec3::new(1.1, 0.1, 1.1),
            feet + DVec3::new(1.1, body.climb + body.height + 0.1, 1.1),
        );
        let near = Surroundings::gather(self.world, self.w.frame, feet, &region);
        let from = flat(feet);
        // in a room nobody climbs from the furniture on to the luggage racks, and through a hole in the ceiling
        let highest = match self.w.frame {
            Frame::Vehicle(id) => self
                .world
                .vehicle(id)
                .and_then(|v| v.walk().grid.floor_below(feet, 0.8))
                .map_or(f64::INFINITY, |floor| floor + body.climb + 0.05),
            Frame::World => f64::INFINITY,
        };
        let stand = |y: f64, over: f64| Stand {
            low: y + over,
            top: y + body.crouch_height,
        };
        for far in [0.3, 0.4, 0.5, 0.6, 0.7] {
            let at = from + way * far;
            let (firm, other) = find_support(
                &near,
                body,
                at,
                (feet.y + 0.8 * body.step, feet.y + body.climb),
                |_| true,
            );
            let edge = [firm, other]
                .into_iter()
                .flatten()
                .filter(|s| s.normal.y >= crate::body::FIRM && s.height <= highest)
                .max_by(|a, b| a.height.total_cmp(&b.height));
            // the ball hangs lower beside an edge: only a place well on top of it counts
            let Some(edge) = edge.filter(|e| e.normal.y > 0.0) else {
                continue;
            };
            let y = edge.height;
            let there = Obstacles::new(&near, body, stand(y, body.step), at, 0.3, &[]);
            let here = Obstacles::new(&near, body, stand(y, 0.05), from, far + 0.3, &[]);
            let settled = there.slide(at, DVec2::ZERO, body.radius);
            if there.depth(settled) > TOUCH
                || settled.distance(at) > 0.15
                || here.depth(from) > body.radius - body.head_radius
                || here.crosses(from, settled)
            {
                continue;
            }
            self.go_to_owner(edge.owner, &near);
            let to = self
                .world
                .relative(near.frame, self.w.frame)
                .map_or(lift(settled, y), |r| r.to_parent(lift(settled, y)));
            let rise = y - feet.y;
            self.shift(to, 0.35 + 0.5 * rise, After::Stand);
            self.events.push(WalkEvent::Climbed);
            return true;
        }
        false
    }

    /// Takes hold of a ladder the person walks into. The steps of a door are climbed like one only by somebody who can't
    /// walk any further (`blocked`): from a platform there are better ways in.
    pub(crate) fn take_ladder(&mut self, wish: DVec2, blocked: bool) -> bool {
        let Some(feet) = self.w.feet_in_world(self.world) else {
            return false;
        };
        let mut found: Option<(LadderRef, f64)> = None;
        let mut look =
            |frame: Frame, ladders: &[Ladder], feet: DVec3, wish: DVec2, open: &dyn Fn(&Ladder) -> bool| {
                for (i, l) in ladders.iter().enumerate() {
                    let to = flat(l.bottom - feet);
                    if found.is_none()
                        && to.length() < REACH
                        && wish.dot(l.facing) > 0.6
                        && feet.y > l.bottom.y - 0.8
                        && feet.y < l.top.y - self.body.step
                        && (blocked || l.opening.is_none())
                        && open(l)
                        && let Ok(ladder) = u16::try_from(i)
                    {
                        found = Some((LadderRef { frame, ladder }, feet.y));
                    }
                }
            };
        let to_world = self.world.pose(self.w.frame).unwrap_or(rsz_core::Pose::IDENTITY);
        let wish = to_world.rotation * lift(wish, 0.0);
        look(
            Frame::World,
            self.world.scenery_ladders(),
            feet,
            flat(wish),
            &|_| true,
        );
        let region = Aabb::new(feet, feet).inflate(DVec3::ONE);
        self.world.vehicles_near(&region, |id, v| {
            if v.walk().ladders.is_empty() {
                return;
            }
            let back = inverse(&v.motion().pose);
            look(
                Frame::Vehicle(id),
                &v.walk().ladders,
                back.to_parent(feet),
                flat(back.rotation * wish),
                &|l| l.opening.is_none_or(|o| v.openness(usize::from(o)) >= OPEN),
            );
        });
        let Some((ladder, y)) = found else {
            return false;
        };
        self.hold(ladder, y);
        true
    }

    /// Goes from the feet onto a ladder, its rung at a height.
    fn hold(&mut self, ladder: LadderRef, y: f64) {
        let Some(l) = self.world.ladder(ladder) else {
            return;
        };
        let to = l.at(y.max(l.bottom.y));
        self.go_to(ladder.frame);
        self.shift(to, 0.35, After::Ladder(ladder));
        self.events.push(WalkEvent::LadderTaken(ladder));
    }

    /// Somebody who walks, not runs, over an edge with a ladder climbs down instead of falling.
    pub(crate) fn go_down_ladder(&mut self, wish: DVec2) -> bool {
        let Frame::Vehicle(id) = self.w.frame else {
            return false;
        };
        let Some(v) = self.world.vehicle(id) else {
            return false;
        };
        let feet = self.w.position;
        let ladder = v.walk().ladders.iter().position(|l| {
            wish.dot(l.facing) < -0.3
                && (feet.y - l.top.y).abs() < 0.3
                && flat(l.bottom - feet).length() < 0.9
                && l.opening.is_none_or(|o| v.openness(usize::from(o)) >= OPEN)
        });
        let Some(ladder) = ladder.and_then(|l| u16::try_from(l).ok()) else {
            return false;
        };
        let top = v.walk().ladders[usize::from(ladder)].top.y;
        self.hold(
            LadderRef {
                frame: self.w.frame,
                ladder,
            },
            top - 0.3,
        );
        true
    }

    pub(crate) fn on_ladder(&mut self, ladder: LadderRef, h: f64) {
        let Some(l) = self.world.ladder(ladder) else {
            self.w.mode = Mode::Air;
            return;
        };
        if self.pressed_jump() {
            self.w.mode = Mode::Air;
            self.w.falling = 0.0;
            self.w.velocity = lift(-l.facing * 1.2, 0.0);
            self.events.push(WalkEvent::LadderLeft);
            return;
        }
        // W is up while the ladder is in front, and down for somebody who turned round
        let ahead = if self.w.facing().dot(l.facing) >= -0.3 {
            1.0
        } else {
            -1.0
        };
        let up = f64::from(self.input.forward) * ahead * self.body.ladder_speed;
        let y = self.w.position.y + up * h;
        self.w.velocity = DVec3::Y * up;
        if up > 0.0 && y >= l.top.y {
            let open = l.opening.is_none_or(|o| match ladder.frame {
                Frame::Vehicle(id) => self
                    .world
                    .vehicle(id)
                    .is_some_and(|v| v.openness(usize::from(o)) >= OPEN),
                Frame::World => true,
            });
            if open {
                self.shift(l.top, 0.3 + 0.7 * l.top.distance(self.w.position), After::Stand);
                self.events.push(WalkEvent::LadderLeft);
            }
            return;
        }
        if up < 0.0 {
            let at = self.w.position;
            let region = Aabb::new(DVec3::new(at.x, y - 0.1, at.z), at).inflate(DVec3::new(0.4, 0.1, 0.4));
            let near = Surroundings::gather(self.world, self.w.frame, at, &region);
            let (floor, _) = find_support(&near, self.body, flat(at), (y - 0.02, at.y + 0.02), |_| true);
            if let Some(s) = floor {
                self.w.position.y = s.height;
                self.w.velocity = DVec3::ZERO;
                self.w.mode = Mode::Ground;
                self.events.push(WalkEvent::LadderLeft);
                self.go_to_owner(s.owner, &near);
                return;
            }
            if y < l.bottom.y - 1.2 {
                self.w.mode = Mode::Air;
                self.w.falling = 0.0;
                self.events.push(WalkEvent::LadderLeft);
                return;
            }
        }
        self.w.position = l.at(y);
    }
}
