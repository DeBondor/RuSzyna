// SPDX-License-Identifier: MPL-2.0
//! One step of one person.

use crate::body::{Body, FIRM, Obstacles, Stand, Support, TOUCH, find_support};
use crate::crowd::{Crowd, patience};
use crate::geom::{Aabb, direction, flat, lift};
use crate::near::{Owner, Surroundings};
use crate::person::{After, Mode, Shift, WalkAction, WalkEvent, WalkInput, Walker, wrap};
use crate::world::WalkWorld;
use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_core::{Frame, GRAVITY, WalkerId, math};

/// Longer steps are cut into pieces of this, s.
const PIECE: f64 = 0.021;
/// More time than this in one step is dropped, s.
const LONGEST: f64 = 0.25;
/// Somebody this long on something which is no floor may walk on it, so that nobody is ever stuck.
pub(crate) const UNSTEADY: f64 = 0.4;
/// The same on something so steep that it takes hands and feet.
const SCRAMBLING: f64 = 2.0 * UNSTEADY;
/// Somebody who gets nowhere for this long is wedged in, s.
const WEDGED: f64 = 1.5;
/// Somebody who gets nowhere for this long tries sideways, s.
const STUCK: f64 = 0.3;
/// How often somebody who gets nowhere looks for another way, s.
const LOOK: f64 = 0.1;
const ALL_FOURS: f64 = 0.7;
/// How far ahead somebody looks before they turn sideways, m.
const TIGHT: f64 = 0.35;
/// How fast a closing door pushes somebody out of the doorway, m/s.
const DOOR_PUSH: f64 = 1.2;

/// What came of a step.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// The person after the step.
    pub walker: Walker,
    /// What happened in it, in order.
    pub events: Vec<WalkEvent>,
}

/// Moves one person by `dt` seconds. The same arguments always give the same result.
///
/// The vehicles in `world` stand where they are at the end of the step, and `crowd` shows the others at its beginning.
pub fn step(
    walker: &Walker,
    input: &WalkInput,
    dt: f64,
    world: &WalkWorld,
    crowd: &Crowd,
    me: WalkerId,
    body: &Body,
) -> Step {
    let mut s = Stepper {
        w: *walker,
        input: tidy(input),
        world,
        crowd,
        me,
        body,
        thin: body.sideways(),
        events: Vec::new(),
    };
    if world.pose(walker.frame).is_none() || !walker.is_finite() {
        s.events.push(WalkEvent::Lost);
        return Step {
            walker: *walker,
            events: s.events,
        };
    }
    s.turn();
    match s.input.action {
        Some(WalkAction::Sit(seat)) => s.sit(seat),
        Some(WalkAction::Stand) => s.stand(),
        None => {}
    }
    let dt = if dt.is_finite() {
        dt.clamp(0.0, LONGEST)
    } else {
        0.0
    };
    let pieces = (dt / PIECE).ceil().max(1.0);
    for _ in 0..pieces as usize {
        s.piece(dt / pieces);
        s.w.jump_held = s.input.jump;
    }
    Step {
        walker: s.w,
        events: s.events,
    }
}

fn tidy(input: &WalkInput) -> WalkInput {
    let number = |v: f32, most: f32| if v.is_finite() { v.clamp(-most, most) } else { 0.0 };
    WalkInput {
        forward: number(input.forward, 1.0),
        right: number(input.right, 1.0),
        turn: number(input.turn, 7.0),
        raise: number(input.raise, 7.0),
        ..*input
    }
}

pub(crate) struct Stepper<'a> {
    pub w: Walker,
    pub input: WalkInput,
    pub world: &'a WalkWorld,
    pub crowd: &'a Crowd,
    pub me: WalkerId,
    pub body: &'a Body,
    /// The body of the person sideways.
    pub thin: Body,
    pub events: Vec<WalkEvent>,
}

/// Where a person is going in a piece of a step.
pub(crate) struct Going {
    pub from: DVec2,
    /// What the legs give, m/s.
    pub velocity: DVec2,
    /// The same with what doors and people add.
    pub all: DVec2,
    /// The doors which close on the person.
    pub skip: Vec<usize>,
    /// s
    pub h: f64,
}

/// Where a try to move ended.
#[derive(Clone, Copy)]
struct Place {
    at: DVec2,
    support: Option<Support>,
    /// In the middle of a long step over a gap.
    stride: bool,
}

impl Stepper<'_> {
    fn turn(&mut self) {
        self.w.yaw = wrap(self.w.yaw + f64::from(self.input.turn));
        self.w.pitch = (self.w.pitch + f64::from(self.input.raise)).clamp(-1.5, 1.5);
    }

    fn piece(&mut self, h: f64) {
        if h <= 0.0 {
            return;
        }
        match self.w.mode {
            Mode::Ground | Mode::Air => self.on_foot(h),
            Mode::Ladder(l) => self.on_ladder(l, h),
            Mode::Sitting(seat) => match self.world.seat(seat) {
                Some(s) => {
                    self.w.position = s.position;
                    self.w.velocity = DVec3::ZERO;
                }
                None => self.w.mode = Mode::Ground,
            },
            Mode::Shift(shift) => self.on_shift(shift, h),
        }
        self.ease(h);
    }

    /// The eyes follow the body.
    fn ease(&mut self, h: f64) {
        let target = match self.w.seat().and_then(|s| self.world.seat(s)) {
            Some(seat) => seat.eye,
            None => self.w.height - self.body.eye_below_top,
        };
        let w = &mut self.w;
        let off = (w.eye - target) / (1.0 + 10.0 * h);
        w.eye = if off.abs() < 1e-5 { target } else { target + off };
        w.sway /= 1.0 + 9.0 * h;
        if w.sway.length_squared() < 1e-10 {
            w.sway = DVec3::ZERO;
        }
        w.tilt = DQuat::IDENTITY.lerp(w.tilt, 1.0 / (1.0 + 6.0 * h)).normalize();
        if w.tilt.xyz().length_squared() < 1e-12 {
            w.tilt = DQuat::IDENTITY;
        }
    }

    /// Where the keys say to go, as a direction of length 1 at most.
    pub(crate) fn wish(&self) -> DVec2 {
        let ahead = self.w.facing();
        let right = DVec2::new(-ahead.y, ahead.x);
        (ahead * f64::from(self.input.forward) + right * f64::from(self.input.right)).clamp_length_max(1.0)
    }

    pub(crate) fn pressed_jump(&self) -> bool {
        self.input.jump && !self.w.jump_held
    }

    /// Whether a surface belongs to the frame the person is in.
    pub(crate) fn is_own(frame: Frame, near: &Surroundings, owner: Owner) -> bool {
        match (owner, frame) {
            (Owner::Ground, Frame::World) => true,
            (Owner::Vehicle(v), Frame::Vehicle(f)) => v == f,
            (Owner::Bridge(b), Frame::Vehicle(f)) => near
                .bridges
                .get(b)
                .is_some_and(|b| b.bridge.vehicles.contains(&f)),
            _ => false,
        }
    }

    /// The frame of somebody at a place of a bridge: that of the closer end, but the one they are in for a little longer.
    pub(crate) fn bridge_frame(frame: Frame, near: &Surroundings, bridge: usize, at: DVec3) -> Option<Frame> {
        let b = near.bridges.get(bridge)?.bridge;
        let along = b.along(at);
        let [first, second] = b.vehicles.map(Frame::Vehicle);
        let border = if frame == first {
            0.6
        } else if frame == second {
            0.4
        } else {
            0.5
        };
        Some(if along < border { first } else { second })
    }

    pub(crate) fn go_to(&mut self, frame: Frame) {
        let from = self.w.frame;
        if from != frame && self.w.change_frame(frame, self.world) {
            self.events.push(WalkEvent::Frame { from, to: frame });
        }
    }

    pub(crate) fn go_to_owner(&mut self, owner: Owner, near: &Surroundings) {
        let frame = match owner {
            Owner::Ground => Some(Frame::World),
            Owner::Vehicle(v) => Some(Frame::Vehicle(v)),
            Owner::Bridge(b) => Self::bridge_frame(self.w.frame, near, b, self.w.position),
        };
        if let Some(frame) = frame {
            self.go_to(frame);
        }
    }

    fn on_foot(&mut self, h: f64) {
        if self.w.frame == Frame::World && self.struck(h) {
            return;
        }
        let grounded = self.w.mode == Mode::Ground;
        if grounded && self.pressed_jump() {
            if self.climb_edge() {
                return;
            }
            self.w.mode = Mode::Air;
            self.w.falling = 0.0;
            self.w.velocity.y = self.body.jump_speed;
            self.events.push(WalkEvent::Jumped);
        }
        let grounded = self.w.mode == Mode::Ground;
        let wish = self.wish();
        if wish != DVec2::ZERO && self.take_ladder(wish, false) {
            return;
        }
        self.gain_speed(grounded, wish, h);

        let speed = self.w.flat_velocity().length();
        let down = if grounded {
            self.body.step
        } else {
            (GRAVITY * h - self.w.velocity.y).max(0.0) * h + 0.02
        };
        let up = self.w.height.max(self.body.height) + self.body.step + self.w.velocity.y.max(0.0) * h;
        // far enough for the next step of the feet, or for the body alone
        let side = if grounded && wish != DVec2::ZERO {
            0.65
        } else {
            0.32
        } + (speed + 2.0) * h;
        let feet = self.w.position;
        let region = Aabb::new(
            feet - DVec3::new(side, down + 0.1, side),
            feet + DVec3::new(side, up + 0.05, side),
        );
        let near = Surroundings::gather(self.world, self.w.frame, feet, &region);

        let steering = self
            .crowd
            .steer(self.me, &self.w, self.world, self.w.flat_velocity());
        self.w.squeeze = patience(self.w.squeeze, steering.held_up && wish != DVec2::ZERO, h);
        let (velocity, push, skip) = self.doors(&near, steering.velocity);
        let going = Going {
            from: flat(feet),
            velocity,
            all: velocity + push + steering.nudge,
            skip,
            h,
        };
        self.rise(&near, h);
        if grounded {
            self.move_on_ground(&near, &going, wish);
        } else {
            self.move_in_air(&near, &going);
        }
        self.leave_vehicle(&near);
        self.rescue();
    }

    /// Puts the person where the way ended. What a wall took from the way it takes from the speed as well.
    pub(crate) fn arrive(&mut self, near: &Surroundings, going: &Going, mut at: DVec2) {
        // a door which is closing on somebody is no wall for them, but they can't use that to get through it
        for d in going.skip.iter().filter_map(|i| near.doors.get(*i)) {
            let (was, is) = (d.local(going.from).x, d.local(at).x);
            let side = self.w.caught_side;
            if is * side < (was * side).min(0.0) - 1e-9 {
                at = going.from;
            }
        }
        self.w.position.x = at.x;
        self.w.position.z = at.y;
        let moved = (at - going.from) / going.h;
        let kept = if (moved - going.all).length() > 1e-6 {
            moved.clamp_length_max(going.velocity.length())
        } else {
            going.velocity
        };
        self.w.velocity = lift(kept, self.w.velocity.y);
    }

    /// The speed the legs, the train and the air give, before anything stands in the way.
    fn gain_speed(&mut self, grounded: bool, wish: DVec2, h: f64) {
        let body = self.body;
        let v = self.w.flat_velocity();
        let pull = self.world.pull(self.w.frame, self.w.position);
        let new = if grounded {
            let speed = if self.input.crouch || self.w.height < 0.5 * (body.crouch_height + body.duck_height)
            {
                body.crouch_speed
            } else if self.input.run {
                body.run_speed
            } else {
                body.walk_speed
            };
            let speed = if self.w.slim { 0.7 * speed } else { speed };
            let speed = match self.w.unsteady {
                u if u >= SCRAMBLING => 0.12 * speed,
                u if u > 0.0 => 0.5 * speed,
                _ => speed,
            };
            // hard braking makes people take a step, never more
            let stumble = (pull.length() - body.steady).max(0.0) * 0.25;
            let target = wish * speed + pull.normalize_or_zero() * stumble.min(0.5);
            let rate = if v.length() > speed + 0.5 {
                body.skid
            } else {
                body.acceleration
            };
            v + (target - v).clamp_length_max(rate * h)
        } else {
            let mut v = v + pull.clamp_length_max(1.5) * (0.5 * h);
            if wish != DVec2::ZERO {
                let more = wish * (body.air_acceleration * h);
                // steering never makes anybody faster than they walk
                if (v + more).length() <= v.length().max(body.walk_speed) {
                    v += more;
                }
            }
            v
        };
        self.w.velocity = lift(new, self.w.velocity.y);
    }

    /// Doors which close on the person: what they do to the speed, and which of them don't count as walls now.
    fn doors(&mut self, near: &Surroundings, mut v: DVec2) -> (DVec2, DVec2, Vec<usize>) {
        let radius = self.body.radius;
        let at = flat(self.w.position);
        let mut push = DVec2::ZERO;
        let mut skip = Vec::new();
        for (i, d) in near.doors.iter().enumerate() {
            let p = d.local(at);
            let free = d.gap.1 - d.gap.0;
            if free >= 2.0 * radius + 0.04
                || p.x.abs() >= radius - TOUCH
                || p.y.abs() >= d.half + 0.5 * radius
                || !d.at_height(self.w.position.y, self.w.height)
            {
                continue;
            }
            if self.w.caught_side == 0.0 {
                // whoever is right in the middle goes in: outside the train may be moving
                self.w.caught_side = if p.x > 0.02 { 1.0 } else { -1.0 };
            }
            let out = d.outward * self.w.caught_side;
            v -= out * v.dot(out).min(0.0);
            push += out * DOOR_PUSH;
            skip.push(i);
        }
        if skip.is_empty() {
            self.w.caught_side = 0.0;
        }
        (v, push, skip)
    }

    /// The body as it is held now.
    pub(crate) fn shape(&self, slim: bool) -> &Body {
        if slim { &self.thin } else { self.body }
    }

    /// Tries to go somewhere on the feet. `None` when there is no room, or nothing one would step on.
    fn try_ground(
        &self,
        near: &Surroundings,
        delta: DVec2,
        (height, slim): (f64, bool),
        skip: &[usize],
    ) -> Option<Place> {
        let (body, feet, from) = (self.shape(slim), self.w.position.y, flat(self.w.position));
        let stand = |feet: f64| Stand {
            low: feet + body.step,
            top: feet + height,
        };
        let reach = delta.length() + 0.3;
        let obstacles = Obstacles::new(near, body, stand(feet), from, reach, skip);
        let mut at = obstacles.slide(from, delta, body.radius);
        let frame = self.w.frame;
        let (firm, other) = find_support(near, body, at, (feet - body.step, feet + body.step), |o| {
            Self::is_own(frame, near, o)
        });
        let loose = self.w.unsteady >= UNSTEADY;
        let support = match (firm, other) {
            (Some(s), _) => s,
            (None, Some(s)) if loose => s,
            (None, Some(s)) if s.height > feet + 0.02 => return None,
            _ => {
                return Some(Place {
                    at,
                    support: None,
                    stride: false,
                });
            }
        };
        if (support.height - feet).abs() > 1e-9 {
            let there = Obstacles::new(near, body, stand(support.height), at, 0.3, skip);
            let let_out = there.slide(at, DVec2::ZERO, body.radius);
            if support.height > feet && there.depth(let_out) > obstacles.depth(at).max(TOUCH) {
                return None;
            }
            at = let_out;
        }
        Some(Place {
            at,
            support: Some(support),
            stride: false,
        })
    }

    /// Whoever walks on looks where the foot goes next: over a gap between a train and a platform, or past the well of the steps,
    /// one steps across and not into it. Standing still there they do go down.
    fn stride(&self, near: &Surroundings, delta: DVec2, place: Place) -> Place {
        let feet = self.w.position.y;
        let lower = place.support.map_or(f64::NEG_INFINITY, |s| s.height) + 0.12;
        let Some(ahead) = delta.try_normalize().filter(|_| feet > lower) else {
            return place;
        };
        let body = self.body;
        let over = [0.15, 0.3, 0.42].into_iter().any(|far| {
            let heights = (lower.max(feet - body.step), feet + body.step);
            find_support(near, body, place.at + ahead * far, heights, |_| true)
                .0
                .is_some()
        });
        let owner = match self.w.frame {
            Frame::World => Owner::Ground,
            Frame::Vehicle(v) => Owner::Vehicle(v),
        };
        if over {
            Place {
                support: Some(Support {
                    height: feet,
                    normal: DVec3::Y,
                    owner,
                    firm: true,
                }),
                stride: true,
                ..place
            }
        } else {
            place
        }
    }

    /// Whether somebody has tried to walk for long and couldn't get anywhere, whichever way.
    fn wedged(&self, near: &Surroundings, skip: &[usize]) -> bool {
        let from = flat(self.w.position);
        self.w.held > WEDGED
            && (0..8).all(|i| {
                let way = direction(f64::from(i) * std::f64::consts::FRAC_PI_4) * 0.25;
                self.try_ground(near, way, (self.w.height, self.w.slim), skip)
                    .is_none_or(|p| p.at.distance(from) < 0.12)
            })
    }

    fn move_on_ground(&mut self, near: &Surroundings, going: &Going, wish: DVec2) {
        let (from, delta, skip) = (going.from, going.all * going.h, &going.skip[..]);
        let length = delta.length();
        let progress =
            |p: &Option<Place>| p.map_or(-1.0, |p| (p.at - from).dot(delta) / (length * length).max(1e-18));
        let height = self.w.height;
        let mut best = self.try_ground(near, delta, (height, self.w.slim), skip);
        // how far somebody would get who went on for a while
        let far = delta * (TIGHT / length.max(1e-9));
        let gets = |w: &Self, height: f64, slim: bool| {
            w.try_ground(near, far, (height, slim), skip)
                .map_or(0.0, |p| (p.at - from).dot(delta) / length)
        };
        // whoever pushes against a wall looks for another way only so often: it is most of what a step costs
        let looks =
            self.w.held == 0.0 || (self.w.held / LOOK).floor() != ((self.w.held - going.h) / LOOK).floor();
        if looks && length > 1e-9 && progress(&best) < 0.5 {
            // a tight place is worth turning sideways only when it leads somewhere: a wall is no tight place. A gap exactly
            // as wide as a person looks open from a step away and still holds them, hence the second try after a while
            let leads = if self.w.held > STUCK {
                gets(self, height, true) > 0.4 * TIGHT
            } else {
                gets(self, height, false) < 0.8 * TIGHT && gets(self, height, true) > 0.8 * TIGHT
            };
            if !self.w.slim && leads {
                self.w.slim = true;
                best = self.try_ground(near, delta, (height, true), skip);
            }
        }
        if looks && length > 1e-9 && progress(&best) < 0.5 {
            // bending down helps under a low beam
            // whoever is wedged in for long gets out on all fours
            let heights = [self.body.duck_height, self.body.crouch_height, ALL_FOURS];
            let some = if self.wedged(near, skip) { 3 } else { 1 };
            // and a low place between two seats asks for both
            let sideways = !self.w.slim && self.w.held > STUCK;
            for lower in heights.into_iter().take(some).filter(|l| *l < height) {
                let sideways = sideways && gets(self, lower, true) > 0.4 * TIGHT;
                let tries = [self.w.slim, true].into_iter().take(1 + usize::from(sideways));
                let low = tries
                    .map(|slim| (slim, self.try_ground(near, delta, (lower, slim), skip)))
                    .find(|(_, p)| progress(p) > progress(&best).max(0.0) + 0.3);
                if let Some((slim, low)) = low {
                    best = low;
                    self.w.slim = slim;
                    self.w.height = lower;
                    break;
                }
            }
            if best.is_none() {
                best = [0.7, -0.7, 1.3, -1.3].into_iter().find_map(|a: f64| {
                    let turned = DVec2::new(math::cos(a), math::sin(a)).rotate(delta) * math::cos(a);
                    self.try_ground(near, turned, (self.w.height, self.w.slim), skip)
                        .filter(|p| progress(&Some(*p)) > 0.02)
                });
            }
        }
        if length > 1e-9 && progress(&best) < 0.3 && wish != DVec2::ZERO && self.take_ladder(wish, true) {
            return;
        }
        let best = best
            .or_else(|| self.try_ground(near, DVec2::ZERO, (self.w.height, self.w.slim), skip))
            .or_else(|| {
                self.w.slim = true;
                self.try_ground(near, DVec2::ZERO, (self.w.height, true), skip)
            })
            .or_else(|| self.try_ground(near, DVec2::ZERO, (self.body.crouch_height, true), skip));
        let Some(place) = best else {
            // no room even here: somebody is standing in a wall. They keep still until it lets them go
            self.arrive(near, going, from);
            return;
        };
        let place = if wish == DVec2::ZERO {
            place
        } else {
            self.stride(near, delta, place)
        };
        if place.support.is_none() && !self.input.run && self.go_down_ladder(wish) {
            return;
        }
        self.w.held = if wish != DVec2::ZERO && place.at.distance(from) < 0.1 * length {
            self.w.held + going.h
        } else {
            0.0
        };
        self.arrive(near, going, place.at);
        match place.support {
            Some(_) if place.stride => {}
            Some(s) => self.stand_on(near, s),
            None => {
                self.w.mode = Mode::Air;
                self.w.falling = 0.0;
                self.w.velocity.y = 0.0;
            }
        }
    }

    pub(crate) fn stand_on(&mut self, near: &Surroundings, s: Support) {
        self.w.mode = Mode::Ground;
        self.w.falling = 0.0;
        self.w.velocity.y = 0.0;
        if (s.height - self.w.position.y).abs() > 1e-9 {
            self.w.step_to(s.height);
        }
        self.w.unsteady = match s {
            s if s.firm => 0.0,
            s if s.normal.y >= FIRM => UNSTEADY,
            _ => SCRAMBLING,
        };
        self.go_to_owner(s.owner, near);
        if s.firm && self.w.caught_side == 0.0 {
            self.w.safe = self.w.position;
        }
    }

    /// Stands up as far as wanted and as there is room, and turns ahead again where it isn't tight any more.
    fn rise(&mut self, near: &Surroundings, h: f64) {
        let body = self.body;
        if self.w.slim && self.w.mode == Mode::Ground {
            let (at, feet) = (flat(self.w.position), self.w.position.y);
            let stand = Stand {
                low: feet + body.step,
                top: feet + self.w.height,
            };
            let around = Obstacles::new(near, body, stand, at, 0.2, &[]);
            let out = around.slide(at, DVec2::ZERO, body.radius);
            // and not back the way they came
            let forwards = (out - at).dot(self.wish()) > -1e-3;
            if around.depth(out) <= TOUCH && out.distance(at) < 0.1 && forwards {
                self.w.slim = false;
                self.w.position = lift(out, feet);
                self.w.sway = (self.w.sway + lift(at - out, 0.0)).clamp_length_max(0.8);
            }
        }
        let target = if self.input.crouch {
            body.crouch_height
        } else {
            body.height
        };
        if self.w.height > target {
            self.w.height = (self.w.height - 4.0 * h).max(target);
        } else if self.w.height < target {
            let new = (self.w.height + 2.5 * h).min(target);
            let (at, feet) = (flat(self.w.position), self.w.position.y);
            let depth = |height: f64| {
                let stand = Stand {
                    low: feet + body.step,
                    top: feet + height,
                };
                Obstacles::new(near, self.shape(self.w.slim), stand, at, 0.1, &[]).depth(at)
            };
            // looks a little higher than it goes, so as not to bob under an uneven ceiling
            if depth(target.min(new + 0.05)) <= depth(self.w.height).max(TOUCH) {
                self.w.height = new;
            }
        }
    }

    fn on_shift(&mut self, mut s: Shift, h: f64) {
        s.done = (s.done + h / s.duration.max(0.05)).min(1.0);
        let smooth = s.done * s.done * (3.0 - 2.0 * s.done);
        let (first, second) = ((smooth / 0.6).min(1.0), ((smooth - 0.4) / 0.6).max(0.0));
        // up before across, but across before down
        let (up, across) = if s.to.y >= s.from.y {
            (first, second)
        } else {
            (second, first)
        };
        let at = flat(s.from).lerp(flat(s.to), across);
        let before = self.w.position;
        self.w.position = lift(at, s.from.y + (s.to.y - s.from.y) * up);
        self.w.velocity = (self.w.position - before) / h;
        if s.done < 1.0 {
            self.w.mode = Mode::Shift(s);
            return;
        }
        self.w.position = s.to;
        self.w.velocity = DVec3::ZERO;
        self.w.unsteady = 0.0;
        self.w.mode = match s.then {
            After::Stand => Mode::Ground,
            After::Sit(seat) => {
                self.events.push(WalkEvent::Sat(seat));
                Mode::Sitting(seat)
            }
            After::Ladder(l) => Mode::Ladder(l),
        };
    }
}
