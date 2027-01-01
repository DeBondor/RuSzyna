// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/replica_motion.cpp, network/replica_motion.h
//! How a train and a person of another machine move here.
//!
//! What came is shown a moment in the past, between two reports, so that nothing has to be guessed; the moment is as short
//! as the line allows and follows it slowly. When the next report is late, the train goes on by its speed and acceleration
//! for three seconds, and then slows down to a stop. What turns out wrong is made up for bit by bit: neither the place nor
//! the speed ever jumps, and only a big error puts the train where it belongs at once.
//!
//! From the original are the going on without news (`carried_on`), the wearing off of errors (`ErrorWear`) and the train which has hit
//! something. Not from there: the view of the past between two reports, the delay by the line, the people on foot. Its
//! `machine_clock` isn't needed here: all machines share the time of the world ([`crate::clock`]).
//!
//! All the times of trains are those of the world (`WorldClock`): they stand in a pause and run faster with the time sped up.
//! Those of people are of the session.

use crate::packet::{TrainMotion, WalkerMotion};
use rsz_core::Frame;
use rsz_core::glam::DVec3;
use std::collections::VecDeque;

/// A train is taken to go on as it did for this long without news, s, and then slows down.
const MOST_AHEAD: f64 = 3.0;
/// What is known already is of a moment to come by this much at most, s.
const MOST_BACK: f64 = 2.0;
const MOST_ACCELERATION: f64 = 3.0;
/// Slower than this it stands, m/s.
const STANDING: f64 = 0.05;
/// News older by this than the latest one is of a machine which began to count anew, s.
const BEGAN_ANEW: f64 = 2.0;
/// Reports kept of a train.
const KEPT: usize = 24;

// An error goes to nothing in about a second: by so much of it in a second [1/s], reached in that time [s], and with no
// harder jolt than a train makes [m/s2]; but a speed it hasn't got any more is gone the sooner the bigger it is [1/m], and
// at once if it stands: it hit something.
const WEAR_RATE: f64 = 2.5;
const WEAR_DELAY: f64 = 0.1;
const WEAR_ACCELERATION: f64 = 3.0;
const WEAR_BRAKING: f64 = 0.5;
const WEAR_STEP: f64 = 0.02;
/// A train which stands stays where it is with an error of this size, m: it's known to within less, and trembles.
const WEAR_SLACK: f64 = 0.005;
const NOTHING: f64 = 0.0005;
/// No train brakes nor pulls like that between two reports: its speed is another one by this, m/s, and by this for every second between
/// them, m/s2. It hit something, or was hit. What was shown had gone on by as much as the news is old, and rebounds in about that time, s.
const STRUCK_SPEED: f64 = 1.5;
const STRUCK_ACCELERATION: f64 = 5.0;
const STRUCK_WEAR: f64 = 0.3;

/// How far in the past the others are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Playout {
    /// As far as the line needs, between these limits, s. Nothing is guessed as long as the news comes in time.
    Past { least: f64, most: f64 },
    /// Where they are now: the newest report carried on. Never late, but every change of the speed is seen a moment after it
    /// happened and made up for. For coupling to a train of another player, or going beside it.
    Present,
}

impl Default for Playout {
    fn default() -> Self {
        Playout::Past {
            least: 0.06,
            most: 0.5,
        }
    }
}

/// The delay which the line needs: a report has to be there before the one after it is reached.
#[derive(Clone, Debug)]
struct JitterDelay {
    playout: Playout,
    /// How old the newest report had become each time another one came, s.
    ages: VecDeque<f64>,
    delay: f64,
    /// By how much slower than the world the shown time goes.
    slower: f64,
}

impl JitterDelay {
    const COUNTED: usize = 40;
    /// Longer than this between two reports is a train which stood, s.
    const LONGEST: f64 = 1.5;
    /// The most by which the shown time goes slower or faster while the delay changes: of 100 km/h it's 3.
    const SLOWEST: f64 = 0.03;
    /// How fast that comes and goes, 1/s: the speed of what is shown changes with it, of 100 km/h by 1.4 m/s2.
    const SLOWING: f64 = 0.05;

    fn new(playout: Playout) -> Self {
        let delay = match playout {
            Playout::Past { least, .. } => least.max(0.1),
            Playout::Present => 0.0,
        };
        Self {
            playout,
            ages: VecDeque::new(),
            delay,
            slower: 0.0,
        }
    }

    fn came(&mut self, age: f64) {
        if (0.0..Self::LONGEST).contains(&age) {
            if self.ages.len() == Self::COUNTED {
                self.ages.pop_front();
            }
            self.ages.push_back(age);
        }
    }

    fn wanted(&self) -> f64 {
        match self.playout {
            Playout::Present => 0.0,
            Playout::Past { least, most } => {
                if self.ages.is_empty() {
                    return self.delay;
                }
                let mut sorted: Vec<f64> = self.ages.iter().copied().collect();
                sorted.sort_by(f64::total_cmp);
                let most_of_them = sorted[(sorted.len() * 19 / 20).min(sorted.len() - 1)];
                (most_of_them + 0.01).clamp(least, most.max(least))
            }
        }
    }

    /// Goes on by `step` seconds of the world: the delay changes so slowly that nobody sees it. Returns by how much slower
    /// than the world the shown time goes meanwhile.
    fn step(&mut self, step: f64) -> f64 {
        let step = step.max(0.0);
        let wanted = (0.5 * (self.wanted() - self.delay)).clamp(-Self::SLOWEST, Self::SLOWEST);
        let most = Self::SLOWING * step;
        self.slower += (wanted - self.slower).clamp(-most, most);
        self.delay += self.slower * step;
        self.slower
    }
}

/// An error which is worn off so that nobody sees it: what is shown goes on at the speed it had, and comes to where it
/// belongs from there. Also of use when a train changes hands: the difference between where it was shown and where the
/// simulation begins is added, and worn off over the next second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ErrorWear {
    error: f64,
    speed: f64,
    struck: bool,
}

impl ErrorWear {
    /// What is shown is that much further and faster than it should be, m and m/s.
    pub fn add(&mut self, error: f64, speed: f64) {
        self.error += error;
        self.speed += speed;
    }

    /// What is to be added to the right place, m.
    pub fn error(&self) -> f64 {
        self.error
    }

    /// How fast it changes, m/s.
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// It hit something: it stands or goes as it does now at once, and what it went too far it rebounds.
    pub fn strike(&mut self) {
        self.speed = 0.0;
        self.struck = true;
    }

    /// Forgets the error: from now on it's shown as it is.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Goes on by `dt` seconds. `speed`: of the train meanwhile, which is never turned back by the correction.
    pub fn step(&mut self, dt: f64, train_speed: f64) {
        if self.struck {
            if dt > 0.0 {
                let left = self.error * rsz_core::math::exp(-dt / STRUCK_WEAR);
                self.speed = (left - self.error) / dt;
                self.error = left;
                if left.abs() < WEAR_SLACK {
                    self.speed = 0.0;
                    self.struck = false;
                }
            }
            return;
        }
        let speed = train_speed.abs();
        let stands = speed <= STANDING;
        if self.speed == 0.0 && self.error.abs() <= if stands { WEAR_SLACK } else { 0.0 } {
            return;
        }
        // a frame which took longer than a second has nothing to show between
        let mut left = dt.min(1.0);
        while left > 0.0 {
            let passed = left.min(WEAR_STEP);
            left -= WEAR_STEP;
            let size = self.error.abs();
            // a train which stands is seen to be moved, one which goes only goes a little faster or slower
            let mut most = if stands {
                (1.5 * size).clamp(0.02, 2.0)
            } else {
                0.5 + 0.25 * speed + 0.2 * size
            };
            // against the way it goes: slower, not backwards
            if !stands && (self.error > 0.0) == (train_speed > 0.0) {
                most = most.min(0.8 * speed);
            }
            // slow enough to come to a stop where the error ends
            let wanted = -(WEAR_RATE * size)
                .min((1.4 * WEAR_ACCELERATION * size).sqrt())
                .min(most)
                .copysign(self.error);
            let change = (wanted - self.speed) * (passed / WEAR_DELAY).min(1.0);
            let mut jolt = WEAR_ACCELERATION * passed;
            if change * self.speed < 0.0 {
                jolt = if stands {
                    jolt.max(self.speed.abs())
                } else {
                    jolt + WEAR_BRAKING * self.speed * self.speed * passed
                };
            }
            self.speed += change.clamp(-jolt, jolt);
            if !stands {
                self.speed = if train_speed > 0.0 {
                    self.speed.max(-train_speed)
                } else {
                    self.speed.min(-train_speed)
                };
            }
            self.error += self.speed * passed;
        }
        if self.error.abs() < NOTHING && self.speed.abs() < 4.0 * NOTHING {
            self.clear();
        }
    }

    /// Too much to be worn off at this speed.
    pub fn is_hopeless(&self, speed: f64) -> bool {
        self.error.is_nan() || self.error.abs() > (1.5 * speed.abs()).max(10.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Along {
    place: f64,
    speed: f64,
    acceleration: f64,
}

/// A train of another machine, as it's to be shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownTrain {
    /// The distance it has gone, as in `TrainMotion::travelled`, m.
    pub travelled: f64,
    /// The speed it's seen to move at, whatever is worn off, m/s. Positive towards the front of the reference vehicle.
    pub speed: f64,
    pub acceleration: f64,
    /// The place in the world: along the straight line between two reports, so for a map or a distance and not for the wheels.
    pub position: DVec3,
    /// The report the place is counted from: the reference vehicle was at `anchor.along` of `anchor.track` ...
    pub anchor: TrainMotion,
    /// ... and has gone this much further since, m; negative for backwards.
    pub from_anchor: f64,
    /// Carried on without news, and for how long, s.
    pub guessed: f64,
    /// How far in the past it's shown, s.
    pub delay: f64,
}

/// The reports of one train, and how it's shown by them.
#[derive(Clone, Debug)]
pub struct TrainBuffer {
    reports: VecDeque<TrainMotion>,
    delay: JitterDelay,
    now: f64,
    time: f64,
    wear: ErrorWear,
    shown: Option<Along>,
    jumped: bool,
}

impl TrainBuffer {
    /// Nothing is known yet.
    pub fn new(playout: Playout) -> Self {
        Self {
            reports: VecDeque::new(),
            delay: JitterDelay::new(playout),
            now: 0.0,
            time: 0.0,
            wear: ErrorWear::default(),
            shown: None,
            jumped: false,
        }
    }

    /// Another way of showing it from now on; the change is not seen.
    pub fn set_playout(&mut self, playout: Playout) {
        self.delay.playout = playout;
    }

    /// The newest report.
    pub fn latest(&self) -> Option<&TrainMotion> {
        self.reports.back()
    }

    /// The next report, which has come when the world was at `now`. They may come in any order and more than once.
    /// Returns whether it's of any use.
    pub fn add(&mut self, report: TrainMotion, now: f64) -> bool {
        let anew = self
            .reports
            .back()
            .is_some_and(|last| last.run != report.run || report.time < last.time - BEGAN_ANEW);
        if anew {
            // a late one of the run before
            if self.reports.back().is_some_and(|last| {
                last.run != report.run && report.time <= last.time && report.time > last.time - BEGAN_ANEW
            }) {
                return false;
            }
            self.reports.clear();
            self.wear.clear();
            self.jumped = self.shown.is_some();
            self.shown = None;
        }
        let place = self.reports.partition_point(|known| known.time < report.time);
        if self
            .reports
            .get(place)
            .is_some_and(|known| known.time == report.time)
        {
            return false;
        }
        if place == self.reports.len() {
            if let Some(last) = self.reports.back().filter(|last| last.speed.abs() > STANDING) {
                self.delay.came(now - last.time);
            }
        } else if place == 0 && self.reports.len() == KEPT {
            return false;
        }
        let before = self.evaluate(self.time);
        // only where it has been guessed already: between two reports a hit is seen as it was
        let struck = self.reports.back().is_some_and(|last| {
            let passed = report.time - last.time;
            self.time > last.time
                && (0.0..=MOST_AHEAD).contains(&passed)
                && (report.speed - carried_on(last, report.time).speed).abs()
                    > STRUCK_SPEED + STRUCK_ACCELERATION * passed
        });
        self.reports.insert(place, report);
        if self.reports.len() > KEPT {
            self.reports.pop_front();
        }
        if self.shown.is_some() {
            self.follow(before);
            if struck {
                self.wear.strike();
            }
        }
        true
    }

    /// What is known of it has changed: it goes on as it was shown, and the difference is worn off.
    fn follow(&mut self, before: Along) {
        let now = self.evaluate(self.time);
        self.wear.add(before.place - now.place, before.speed - now.speed);
        if self.wear.is_hopeless(now.speed) {
            self.wear.clear();
            self.jumped = true;
        }
    }

    /// Goes on to the moment `now` of the world. To be called once a frame.
    pub fn advance(&mut self, now: f64) {
        let step = now - self.now;
        self.now = now;
        if self.reports.is_empty() {
            return;
        }
        let mut slower = 0.0;
        if self.shown.is_none() || !(0.0..=1.0).contains(&step) {
            // the first time, or the clock was set
            let before = self.evaluate(self.time);
            self.time = now - self.delay.delay;
            if self.shown.is_some() {
                self.follow(before);
            }
        } else {
            slower = self.delay.step(step);
            self.time = now - self.delay.delay;
        }
        let mut right = self.evaluate(self.time);
        right.speed *= 1.0 - slower;
        self.wear.step(step.max(0.0), right.speed);
        let mut speed = right.speed + self.wear.speed();
        if right.speed == 0.0 && speed.abs() < STANDING {
            speed = 0.0;
        }
        self.shown = Some(Along {
            place: right.place + self.wear.error(),
            speed,
            acceleration: right.acceleration,
        });
    }

    /// How it's to be shown as of the last `advance()`. None until there is anything to show.
    pub fn shown(&self) -> Option<ShownTrain> {
        let shown = self.shown?;
        let after = self.reports.partition_point(|known| known.time <= self.time);
        let anchor = *self.reports.get(after.saturating_sub(1))?;
        let latest = self.reports.back()?;
        Some(ShownTrain {
            travelled: shown.place,
            speed: shown.speed,
            acceleration: shown.acceleration,
            position: self.position(after, shown.place)?,
            anchor,
            from_anchor: shown.place - anchor.travelled,
            guessed: (self.time - latest.time).max(0.0),
            delay: self.now - self.time,
        })
    }

    /// Whether the train was put somewhere at once since the last call.
    pub fn take_jump(&mut self) -> bool {
        std::mem::take(&mut self.jumped)
    }

    fn position(&self, after: usize, place: f64) -> Option<DVec3> {
        // between two reports, or on from the last two
        let second = after.clamp(1, self.reports.len().max(2) - 1);
        let first = self.reports.get(second - 1)?;
        let Some(second) = self.reports.get(second) else {
            return Some(first.position);
        };
        let way = second.travelled - first.travelled;
        if way.abs() < 0.01 {
            return Some(second.position);
        }
        // the chord of a curve is as long as the way for as far as anybody cares
        Some(
            first
                .position
                .lerp(second.position, (place - first.travelled) / way),
        )
    }

    fn evaluate(&self, time: f64) -> Along {
        let after = self.reports.partition_point(|known| known.time <= time);
        match (
            after.checked_sub(1).and_then(|i| self.reports.get(i)),
            self.reports.get(after),
        ) {
            (Some(first), Some(second)) => between(first, second, time),
            (Some(last), None) => carried_on(last, time),
            (None, Some(first)) => carried_on(first, time),
            (None, None) => Along::default(),
        }
    }
}

/// From a report on by its speed and its acceleration, to a stop if it brakes: it never turns round by itself.
fn carried_on(report: &TrainMotion, time: f64) -> Along {
    let (place, speed) = (report.travelled, report.speed);
    if speed.abs() <= STANDING {
        return Along {
            place,
            ..Along::default()
        };
    }
    let acceleration = report.acceleration.clamp(-MOST_ACCELERATION, MOST_ACCELERATION);
    let late = time - report.time;
    let known = late.clamp(-MOST_BACK, MOST_AHEAD);
    if acceleration != 0.0 {
        // the moment it stands, or stood until
        let stands = -speed / acceleration;
        if stands * known > 0.0 && stands.abs() <= known.abs() {
            return Along {
                place: place + 0.5 * speed * stands,
                ..Along::default()
            };
        }
    }
    let mut result = Along {
        place: place + speed * known + 0.5 * acceleration * known * known,
        speed: speed + acceleration * known,
        acceleration,
    };
    let rest = late - known;
    if rest <= 0.0 {
        return result;
    }
    // the news has been gone for too long
    let slowing = (result.speed.abs() / 8.0).max(0.5);
    let until = rest.min(result.speed.abs() / slowing);
    let way = result.speed.signum();
    result.place += result.speed * until - way * 0.5 * slowing * until * until;
    let stopped = until < rest;
    result.speed = if stopped {
        0.0
    } else {
        result.speed - way * slowing * until
    };
    result.acceleration = if stopped { 0.0 } else { -way * slowing };
    result
}

/// Between two reports: a curve which has the right places and speeds at both, and goes neither beyond them nor back.
fn between(first: &TrainMotion, second: &TrainMotion, time: f64) -> Along {
    let way = second.travelled - first.travelled;
    let mut start = first.time;
    if first.speed.abs() <= STANDING && second.speed.abs() > STANDING {
        // a train which stands isn't told of: it has set off just before the second report, not long ago
        start = start.max(second.time - (2.0 * way.abs() / second.speed.abs()).max(0.02));
    }
    let mut end = second.time;
    if second.speed.abs() <= STANDING && first.speed.abs() > STANDING {
        // likewise it has stood for a while when the second report says so: it has braked as evenly as that way at that speed takes
        end = end.min(first.time + (2.0 * way.abs() / first.speed.abs()).max(0.02));
    }
    if time >= end {
        return Along {
            place: second.travelled,
            speed: second.speed,
            acceleration: second.acceleration,
        };
    }
    let length = end - start;
    // right at the first report it goes as that says: it doesn't stand
    if time < start || length <= 0.0 {
        return Along {
            place: first.travelled,
            speed: if time < start { 0.0 } else { second.speed },
            acceleration: 0.0,
        };
    }
    let slope = way / length;
    let limited = |speed: f64| {
        if speed * slope <= 0.0 {
            0.0
        } else {
            speed.abs().min(3.0 * slope.abs()).copysign(slope)
        }
    };
    let (from, to) = (limited(first.speed) * length, limited(second.speed) * length);
    let part = (time - start) / length;
    let (square, cube) = (part * part, part * part * part);
    let place = first.travelled
        + (cube - 2.0 * square + part) * from
        + (3.0 * square - 2.0 * cube) * way
        + (cube - square) * to;
    let speed = ((3.0 * square - 4.0 * part + 1.0) * from
        + 6.0 * (part - square) * way
        + (3.0 * square - 2.0 * part) * to)
        / length;
    Along {
        place,
        speed,
        acceleration: first.acceleration + (second.acceleration - first.acceleration) * part,
    }
}

/// A person of another machine, as they are to be shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownWalker {
    /// What the place is measured from.
    pub frame: Frame,
    pub position: DVec3,
    /// In that frame, m/s: for the steps.
    pub velocity: DVec3,
    /// Radians.
    pub yaw: f64,
    pub pitch: f64,
    /// As in `WalkerMotion`.
    pub posture: u8,
    pub action: u8,
}

/// The reports of one person on foot, and how they are shown by them.
#[derive(Clone, Debug)]
pub struct WalkerBuffer {
    reports: VecDeque<WalkerMotion>,
    delay: JitterDelay,
    now: f64,
    time: f64,
    /// What is worn off, and in which frame.
    error: (Frame, DVec3),
    running: bool,
}

impl WalkerBuffer {
    /// A person goes on without news for this long only, s: they turn as they like.
    const AHEAD: f64 = 0.25;
    /// Further than this they are put where they belong, m.
    const HOPELESS: f64 = 3.0;
    /// An error falls to a third in this time, s.
    const WEAR: f64 = 0.12;

    /// Nothing is known yet.
    pub fn new(playout: Playout) -> Self {
        Self {
            reports: VecDeque::new(),
            delay: JitterDelay::new(playout),
            now: 0.0,
            time: 0.0,
            error: (Frame::World, DVec3::ZERO),
            running: false,
        }
    }

    /// The newest report.
    pub fn latest(&self) -> Option<&WalkerMotion> {
        self.reports.back()
    }

    /// The next report, which has come when the world was at `now`. Returns whether it's of any use.
    pub fn add(&mut self, report: WalkerMotion, now: f64) -> bool {
        if self
            .reports
            .back()
            .is_some_and(|last| report.time < last.time - BEGAN_ANEW)
        {
            self.reports.clear();
            self.running = false;
        }
        let place = self.reports.partition_point(|known| known.time < report.time);
        if self
            .reports
            .get(place)
            .is_some_and(|known| known.time == report.time)
            || (place == 0 && self.reports.len() == KEPT)
        {
            return false;
        }
        if place == self.reports.len()
            && let Some(last) = self.reports.back()
        {
            self.delay.came(now - last.time);
        }
        let before = self.evaluate();
        self.reports.insert(place, report);
        if self.reports.len() > KEPT {
            self.reports.pop_front();
        }
        if self.running
            && let (Some(before), Some(after)) = (before, self.evaluate())
        {
            let worn = if self.error.0 == before.frame {
                self.error.1
            } else {
                DVec3::ZERO
            };
            let error = before.position + worn - after.position;
            let small = before.frame == after.frame && error.length() < Self::HOPELESS;
            self.error = (after.frame, if small { error } else { DVec3::ZERO });
        }
        true
    }

    /// Goes on to the moment `now` of the world. To be called once a frame.
    pub fn advance(&mut self, now: f64) {
        let step = (now - self.now).clamp(0.0, 1.0);
        self.now = now;
        self.delay.step(step);
        self.time = now - self.delay.delay;
        self.running = !self.reports.is_empty();
        self.error.1 *= (-step / Self::WEAR).exp();
    }

    /// How they are to be shown as of the last `advance()`.
    pub fn shown(&self) -> Option<ShownWalker> {
        if !self.running {
            return None;
        }
        let mut shown = self.evaluate()?;
        if shown.frame == self.error.0 {
            shown.position += self.error.1;
        }
        Some(shown)
    }

    fn velocity(first: &WalkerMotion, second: &WalkerMotion) -> DVec3 {
        let time = second.time - first.time;
        if first.frame != second.frame || !(0.001..1.0).contains(&time) {
            return DVec3::ZERO;
        }
        ((second.position - first.position) / time).clamp_length_max(12.0)
    }

    fn evaluate(&self) -> Option<ShownWalker> {
        let after = self.reports.partition_point(|known| known.time <= self.time);
        let from = self.reports.get(after.max(1) - 1)?;
        let still = ShownWalker {
            frame: from.frame,
            position: from.position,
            velocity: DVec3::ZERO,
            yaw: from.yaw,
            pitch: from.pitch,
            posture: from.posture,
            action: from.action,
        };
        if after == 0 {
            return Some(still);
        }
        if let Some(to) = self
            .reports
            .get(after)
            .filter(|to| to.frame == from.frame && to.time - from.time < 1.0)
        {
            let part = (self.time - from.time) / (to.time - from.time);
            let turn = (to.yaw - from.yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
            return Some(ShownWalker {
                position: from.position.lerp(to.position, part),
                velocity: Self::velocity(from, to),
                yaw: from.yaw + turn * part,
                pitch: from.pitch + (to.pitch - from.pitch) * part,
                ..still
            });
        }
        // on from the last one of this frame; the next frame begins with its first report
        let before = after.checked_sub(2).and_then(|i| self.reports.get(i));
        let velocity = before.map_or(DVec3::ZERO, |before| Self::velocity(before, from));
        let ahead = self.time - from.time;
        // who hasn't told of going on has stopped: back from where they were guessed to be
        let guessed = ahead.min(Self::AHEAD) - (0.5 * (ahead - Self::AHEAD)).clamp(0.0, Self::AHEAD);
        Some(ShownWalker {
            position: from.position + velocity * guessed,
            velocity: if ahead <= Self::AHEAD {
                velocity
            } else {
                DVec3::ZERO
            },
            ..still
        })
    }
}

#[cfg(test)]
#[path = "motion_tests.rs"]
mod tests;
