// SPDX-License-Identifier: MPL-2.0
//! How things move: the times of `docs/DESIGN.md`, springs which go on from where they are, and what comes in and leaves.
//!
//! Everything is known by its [`Id`]. What wasn't asked for in a picture is forgotten, so that it begins anew when it comes again.

use std::collections::HashMap;

use crate::ui::Id;
use crate::ui::canvas::Rect;

/// Seconds for a page, a popover, a lever.
pub const MOVE: f32 = 0.2;
/// For a page or a row to its place.
pub const GLIDE: f32 = 0.42;
/// For what is far, as the train on the loading screen.
pub const TRAVEL: f32 = 0.9;
/// For the content of a page to come in.
pub const PAGE: f32 = 0.12;
/// For a line which is drawn from its beginning to its end.
pub const DRAW: f32 = 0.42;
/// For a picture to come in.
pub const PICTURE: f32 = 0.36;
/// For a bulb until it burns, and until it is dark.
pub const LAMP: (f32, f32) = (0.06, 0.14);
/// A step longer than this is a rest and no movement.
const REST: f64 = 0.1;

/// Something with a weight on its way to a place. It never swings past it, and a new goal takes it from where it is with the speed it
/// has.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    /// Where it is.
    pub at: f32,
    /// How fast it goes, per second.
    pub speed: f32,
}

impl Spring {
    /// At rest at a place.
    pub fn resting(at: f32) -> Self {
        Self { at, speed: 0.0 }
    }

    /// Goes on for `seconds` towards `goal`, which it would reach within `settle` seconds from rest. Exact for any step.
    pub fn go(&mut self, goal: f32, settle: f32, seconds: f32) {
        // critically damped: 1 % is left after 6.6 / omega
        let omega = 6.6 / settle.max(0.001);
        let away = self.at - goal;
        let push = self.speed + omega * away;
        let fade = (-omega * seconds).exp();
        self.at = goal + (away + push * seconds) * fade;
        self.speed = (self.speed - omega * push * seconds) * fade;
    }
}

/// Something with when it was last asked for.
#[derive(Clone, Copy, Debug)]
struct Kept<T> {
    value: T,
    picture: u64,
}

/// The ends of a mark on their way, once it was seen, and the ground it lies on.
type Mark = (Option<[Spring; 2]>, Rect);

/// All that moves.
#[derive(Debug, Default)]
pub struct Motion {
    /// The player wants less of it: everything is at its place at once, and only fades stay.
    still: bool,
    /// Of this picture.
    step: f32,
    picture: u64,
    springs: HashMap<Id, Kept<Spring>>,
    /// Shares from 0 to 1 which go evenly.
    parts: HashMap<Id, Kept<f32>>,
    /// Numbers which don't tremble.
    numbers: HashMap<Id, Kept<f64>>,
    /// Where a mark stands against the room it is in: its two edges, and the place of what it marks.
    marks: HashMap<Id, Kept<Mark>>,
}

fn eased(part: f32) -> f32 {
    1.0 - (1.0 - part.clamp(0.0, 1.0)).powi(3)
}

impl Motion {
    /// Whether the player wants less movement.
    pub fn set_still(&mut self, still: bool) {
        self.still = still;
    }

    /// Whether nothing goes from place to place.
    pub fn is_still(&self) -> bool {
        self.still
    }

    /// Everything arrives in this picture, which has begun: for the tests of what a window shows.
    #[cfg(test)]
    pub fn arrive(&mut self) {
        self.still = true;
        self.step = 1e3;
    }

    /// The next picture, so many seconds after the last one.
    pub fn begin(&mut self, seconds: f64) {
        self.step = if seconds > REST || !seconds.is_finite() {
            1.0 / 60.0
        } else {
            seconds.max(0.0) as f32
        };
        let last = self.picture;
        self.springs.retain(|_, kept| kept.picture == last);
        self.parts.retain(|_, kept| kept.picture == last);
        self.numbers.retain(|_, kept| kept.picture == last);
        self.marks.retain(|_, kept| kept.picture == last);
        self.picture += 1;
    }

    /// A value on its way to `goal`, which it reaches within `settle` seconds. One which is new is there already.
    pub fn to(&mut self, id: Id, goal: f32, settle: f32) -> f32 {
        self.from(id, goal, goal, settle)
    }

    /// The same, but one which is new begins at `start`.
    pub fn from(&mut self, id: Id, start: f32, goal: f32, settle: f32) -> f32 {
        if !goal.is_finite() {
            // nobody knows yet where it goes: it waits where it is
            let picture = self.picture;
            return self.springs.get_mut(&id).map_or(start, |kept| {
                kept.picture = picture;
                kept.value.at
            });
        }
        let mut spring = self
            .springs
            .get(&id)
            .map_or(Spring::resting(start), |kept| kept.value);
        if self.still {
            spring = Spring::resting(goal);
        } else {
            spring.go(goal, settle, self.step);
            if (spring.at - goal).abs() < 0.01 && spring.speed.abs() < 0.1 && settle > 0.0 {
                spring = Spring::resting(goal);
            }
        }
        let picture = self.picture;
        self.springs.insert(
            id,
            Kept {
                value: spring,
                picture,
            },
        );
        spring.at
    }

    fn even(&mut self, id: Id, start: f32, goal: f32, (up, down): (f32, f32)) -> f32 {
        let now = self.parts.get(&id).map_or(start, |kept| kept.value);
        let value = if now < goal {
            (now + self.step / up.max(0.001)).min(goal)
        } else {
            (now - self.step / down.max(0.001)).max(goal)
        };
        let picture = self.picture;
        self.parts.insert(id, Kept { value, picture });
        value
    }

    /// How far something has come in which wasn't there before, 0 to 1, slowing down. It begins when it is first asked for.
    pub fn appeared(&mut self, id: Id, time: f32) -> f32 {
        eased(self.even(id, 0.0, 1.0, (time, time)))
    }

    /// How much something is there which comes and goes, 0 to 1. While it is over 0 it has to be drawn, also when it isn't `there`
    /// any more.
    pub fn there(&mut self, id: Id, there: bool, time: f32) -> f32 {
        let part = self.even(id, 0.0, f32::from(u8::from(there)), (time, time));
        eased(part)
    }

    /// A number to be read which goes with its value, but turns round only once that has gone back by more than twice `play`: else its last
    /// figure would go to and fro where the value trembles.
    pub fn steady(&mut self, id: Id, value: f64, play: f64) -> f64 {
        let picture = self.picture;
        let kept = self.numbers.entry(id).or_insert(Kept { value, picture });
        kept.picture = picture;
        kept.value = if value.is_finite() && play >= 0.0 {
            kept.value.max(value - play).min(value + play)
        } else {
            value
        };
        kept.value
    }

    /// How bright a lamp is which is `lit` or not: a bulb needs a moment for both.
    pub fn bulb(&mut self, id: Id, lit: bool) -> f32 {
        let goal = f32::from(u8::from(lit));
        self.even(id, goal, goal, LAMP)
    }

    /// Where the mark of the chosen one stands, for drawing it under the words: `room` is what it is in, which may have been scrolled.
    /// The edge ahead is quicker than the one behind, so that it is seen where it came from.
    pub fn mark(&mut self, id: Id, room: Rect, along: Along) -> Option<Rect> {
        let kept = self.marks.get_mut(&id)?;
        let (edges, place) = &mut kept.value;
        let goals = match along {
            Along::Row => [place.min.x, place.max.x],
            Along::Column => [place.min.y, place.max.y],
        };
        let mut now = edges.unwrap_or(goals.map(Spring::resting));
        let forward = goals[0] + goals[1] > now[0].at + now[1].at;
        let times = if forward { [0.30, 0.17] } else { [0.17, 0.30] };
        for ((edge, goal), time) in now.iter_mut().zip(goals).zip(times) {
            edge.go(goal, time, self.step);
            if self.still || (edge.at - goal).abs() < 0.05 {
                *edge = Spring::resting(goal);
            }
        }
        *edges = Some(now);
        let mut shown = *place;
        let [near, far] = [now[0].at, now[1].at.max(now[0].at)];
        match along {
            Along::Row => (shown.min.x, shown.max.x) = (near, far),
            Along::Column => (shown.min.y, shown.max.y) = (near, far),
        }
        Some(Rect {
            min: shown.min + room.min,
            max: shown.max + room.min,
        })
    }

    /// Says where what is marked is in this picture. The mark is under it from the next one on, for as long as this is said.
    pub fn set_mark(&mut self, id: Id, room: Rect, place: Rect) {
        let own = Rect {
            min: place.min - room.min,
            max: place.max - room.min,
        };
        let edges = self.marks.get(&id).and_then(|kept| kept.value.0);
        let picture = self.picture;
        self.marks.insert(
            id,
            Kept {
                value: (edges, own),
                picture,
            },
        );
    }
}

/// Which way the marked ones stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    /// Beside each other.
    Row,
    /// Below each other.
    Column,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_arrives_in_time_and_never_swings_past() {
        let mut spring = Spring::resting(0.0);
        for _ in 0..60 {
            spring.go(100.0, GLIDE, GLIDE / 60.0);
            assert!(spring.at <= 100.0);
        }
        assert!(spring.at > 98.0, "{spring:?}");
        let mut other = Spring::resting(0.0);
        other.go(100.0, GLIDE, GLIDE);
        assert!((other.at - spring.at).abs() < 0.01, "the steps don't matter");
    }

    #[test]
    fn a_new_value_is_there_and_a_changed_one_goes() {
        let mut motion = Motion::default();
        motion.begin(0.02);
        assert_eq!(motion.to(Id::of("a"), 5.0, GLIDE), 5.0);
        motion.begin(0.02);
        let after = motion.to(Id::of("a"), 9.0, GLIDE);
        assert!(after > 5.0 && after < 9.0, "{after}");
        for _ in 0..60 {
            motion.begin(0.02);
            motion.to(Id::of("a"), 9.0, GLIDE);
        }
        motion.begin(0.02);
        assert_eq!(motion.to(Id::of("a"), 9.0, GLIDE), 9.0);
        // what wasn't drawn for a picture begins anew
        motion.begin(0.02);
        motion.begin(0.02);
        assert_eq!(motion.to(Id::of("a"), 1.0, GLIDE), 1.0);
    }

    #[test]
    fn a_number_goes_with_its_value_and_does_not_tremble() {
        let mut motion = Motion::default();
        let mut told = |value: f64| {
            motion.begin(0.02);
            motion.steady(Id::of("a"), value, 0.3)
        };
        assert_eq!(told(200.0), 200.0);
        let mut last = 200.0;
        for step in 1..500 {
            let trembles = if step % 2 == 0 { 0.2 } else { -0.2 };
            let value = 200.0 - f64::from(step) * 0.05;
            let now = told(value + trembles);
            assert!(
                now <= last && (now - value).abs() <= 0.5 + 1e-9,
                "{last} and then {now}"
            );
            last = now;
        }
        // another place is another number
        assert!((told(900.0) - 900.0).abs() < 0.31);
    }

    #[test]
    fn what_leaves_is_still_drawn_on_its_way_out() {
        let mut motion = Motion::default();
        let mut go = |there: bool, count: usize| {
            (0..count).fold(0.0, |_, _| {
                motion.begin(0.02);
                motion.there(Id::of("a"), there, MOVE)
            })
        };
        let coming = go(true, 3);
        assert!(coming > 0.3 && coming < 1.0, "{coming}");
        assert_eq!(go(true, 10), 1.0);
        let leaving = go(false, 5);
        assert!(leaving > 0.0 && leaving < 1.0, "{leaving}");
        assert_eq!(go(false, 10), 0.0);
    }

    #[test]
    fn with_less_movement_all_is_at_its_place_and_only_fades_stay() {
        let mut motion = Motion::default();
        motion.set_still(true);
        motion.begin(0.02);
        assert_eq!(motion.from(Id::of("a"), 0.0, 5.0, TRAVEL), 5.0);
        assert!(motion.appeared(Id::of("b"), PAGE) < 1.0);
    }

    #[test]
    fn a_mark_goes_with_its_first_edge_ahead_and_keeps_to_a_scrolled_room() {
        let mut motion = Motion::default();
        let id = Id::of("mark");
        let row = |top: f32| Rect::new(10.0, top, 100.0, 20.0);
        let room = |top: f32| Rect::new(10.0, top, 100.0, 500.0);
        motion.begin(0.02);
        assert_eq!(motion.mark(id, room(0.0), Along::Column), None);
        motion.set_mark(id, room(0.0), row(0.0));
        motion.begin(0.02);
        assert_eq!(motion.mark(id, room(0.0), Along::Column), Some(row(0.0)));
        motion.set_mark(id, room(0.0), row(200.0));
        motion.begin(0.05);
        let shown = motion.mark(id, room(0.0), Along::Column).expect("it is there");
        assert!(shown.min.y > 0.0 && shown.height() > 40.0, "{shown:?}");
        // a room which was scrolled takes it along
        motion.set_mark(id, room(0.0), row(200.0));
        for _ in 0..60 {
            motion.begin(0.02);
            motion.mark(id, room(-50.0), Along::Column);
            motion.set_mark(id, room(-50.0), row(150.0));
        }
        motion.begin(0.02);
        assert_eq!(motion.mark(id, room(-50.0), Along::Column), Some(row(150.0)));
        // and one which marks nothing any more is gone
        motion.begin(0.02);
        motion.begin(0.02);
        assert_eq!(motion.mark(id, room(-50.0), Along::Column), None);
    }
}
