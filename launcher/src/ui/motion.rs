// SPDX-License-Identifier: MPL-2.0
//! How things move: the times of `docs/DESIGN.md`, springs which go on from where they are, and the mark of what is chosen.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Canvas, ElementId, Hsla, Pixels, Window, canvas, fill, point, px, size};

/// A page, a popover, a mark.
pub const MOVE: Duration = Duration::from_millis(200);
/// The content of a page coming in.
pub const PAGE: Duration = Duration::from_millis(120);
/// The line of the train graph from the first station to the last.
pub const DRAW: Duration = Duration::from_millis(420);
/// A bulb until it burns, and until it is dark.
pub const LAMP: (Duration, Duration) = (Duration::from_millis(60), Duration::from_millis(140));

/// Something with a weight on its way to a place. It never swings past it, and a new goal takes it from where it is with the speed it has.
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

    /// Whether it is there, to the width of a hair.
    pub fn is_at(&self, goal: f32, hair: f32) -> bool {
        (self.at - goal).abs() < hair && self.speed.abs() < hair * 10.0
    }
}

/// How long since the last frame, without the jump after a rest.
pub fn since(last: &mut Option<Instant>, now: Instant) -> f32 {
    let step = last.map_or(0.0, |last| (now - last).as_secs_f32());
    *last = Some(now);
    // whoever comes back after a while goes on as if nothing had been
    if step > 0.1 { 1.0 / 60.0 } else { step }
}

/// A value on its way to a new one in [`MOVE`], or at once for whoever wants nothing to move.
pub fn moved(id: impl Into<ElementId>, value: f32, window: &mut Window, cx: &mut App) -> f32 {
    transition(id.into(), value, Transition::new(MOVE), window, cx)
}

/// How far something has come in which was not there before, 0 to 1, slowing down. It begins when it is drawn for the first time,
/// and is there at once for whoever wants nothing to move.
pub fn appeared(id: impl Into<ElementId>, time: Duration, window: &mut Window, cx: &mut App) -> f32 {
    if cx.reduce_motion() {
        return 1.0;
    }
    let now = cx.background_executor().now();
    let began = window.use_keyed_state(id.into(), cx, |_, _| now);
    let age = now.saturating_duration_since(*began.read(cx));
    let part = (age.as_secs_f32() / time.as_secs_f32().max(0.001)).min(1.0);
    if part < 1.0 {
        window.request_animation_frame();
    }
    1.0 - (1.0 - part).powi(3)
}

/// How bright a lamp is which is `lit` or not: a bulb needs a moment for both.
pub fn bulb(id: impl Into<ElementId>, lit: bool, window: &mut Window, cx: &mut App) -> f32 {
    let time = if lit { LAMP.0 } else { LAMP.1 };
    let goal = if lit { 1.0 } else { 0.0 };
    transition(id.into(), goal, Transition::new(time), window, cx)
}

/// The mark of the chosen one among several: a ground which goes from one to the other. The edge ahead is quicker than the one behind,
/// so that it is seen where it came from.
pub struct Mark<K> {
    inner: Rc<RefCell<Marked<K>>>,
}

impl<K> Clone for Mark<K> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

struct Marked<K> {
    places: HashMap<K, Bounds<Pixels>>,
    /// Left or top, and right or bottom.
    edges: Option<(Spring, Spring)>,
    last: Option<Instant>,
}

impl<K> Default for Mark<K> {
    fn default() -> Self {
        Self {
            inner: Rc::new(RefCell::new(Marked {
                places: HashMap::new(),
                edges: None,
                last: None,
            })),
        }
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

/// How a mark looks.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// Its colour.
    pub colour: Hsla,
    /// Its corners.
    pub round: Pixels,
    /// A line of this width at the end of the place in place of a whole ground.
    pub line: Option<Pixels>,
}

impl<K: Clone + Eq + Hash + 'static> Mark<K> {
    /// Put into each of them, over its whole size: remembers where it is.
    pub fn place(&self, key: K) -> Canvas<()> {
        let inner = self.inner.clone();
        canvas(
            move |bounds, _, _| {
                inner.borrow_mut().places.insert(key, bounds);
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// The mark itself, put before all of them into what holds them.
    pub fn show(&self, chosen: Option<K>, along: Along, shape: Shape) -> Canvas<()> {
        let inner = self.inner.clone();
        canvas(
            |_, _, _| (),
            move |_, (), window, cx| {
                let mut marked = inner.borrow_mut();
                let place = chosen.as_ref().and_then(|key| marked.places.get(key)).copied();
                let Some(place) = place else {
                    marked.edges = None;
                    return;
                };
                let (near, far) = match along {
                    Along::Row => (place.left(), place.right()),
                    Along::Column => (place.top(), place.bottom()),
                };
                let (near, far) = (f32::from(near), f32::from(far));
                let step = since(&mut marked.last, cx.background_executor().now());
                let still = (Spring::resting(near), Spring::resting(far));
                let (mut first, mut second) = marked.edges.unwrap_or(still);
                // another size of the window or a scrolled list is no movement of the mark
                let forward = near + far > first.at + second.at;
                let (quick, slow) = (0.17, 0.30);
                first.go(near, if forward { slow } else { quick }, step);
                second.go(far, if forward { quick } else { slow }, step);
                if cx.reduce_motion() || (first.is_at(near, 0.2) && second.is_at(far, 0.2)) {
                    (first, second) = still;
                } else {
                    window.request_animation_frame();
                }
                marked.edges = Some((first, second));
                let (from, to) = (px(first.at), px(second.at.max(first.at)));
                let bounds = match (along, shape.line) {
                    (Along::Row, None) => {
                        Bounds::new(point(from, place.top()), size(to - from, place.size.height))
                    }
                    (Along::Row, Some(line)) => {
                        Bounds::new(point(from, place.bottom() - line), size(to - from, line))
                    }
                    (Along::Column, None) => {
                        Bounds::new(point(place.left(), from), size(place.size.width, to - from))
                    }
                    (Along::Column, Some(line)) => {
                        Bounds::new(point(place.left(), from), size(line, to - from))
                    }
                };
                window.paint_quad(fill(bounds, shape.colour).corner_radii(shape.round));
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_arrives_in_time_and_never_swings_past() {
        let mut spring = Spring::resting(0.0);
        for _ in 0..60 {
            spring.go(100.0, 0.42, 0.42 / 60.0);
            assert!(spring.at <= 100.0);
        }
        assert!(spring.at > 98.0, "{spring:?}");
    }

    #[test]
    fn the_steps_of_the_frames_do_not_matter() {
        let (mut one, mut many) = (Spring::resting(0.0), Spring::resting(0.0));
        one.go(50.0, 0.9, 0.3);
        (0..30).for_each(|_| many.go(50.0, 0.9, 0.01));
        assert!((one.at - many.at).abs() < 0.01 && (one.speed - many.speed).abs() < 0.1);
    }

    #[test]
    fn a_new_goal_takes_it_from_where_it_is() {
        let mut spring = Spring::resting(0.0);
        spring.go(100.0, 0.4, 0.1);
        let before = spring;
        spring.go(-100.0, 0.4, 0.001);
        assert!(
            (spring.at - before.at).abs() < 1.0,
            "it jumped: {before:?} {spring:?}"
        );
        assert!(spring.speed > 0.0, "it turned at once");
    }

    #[test]
    fn a_rest_is_no_step() {
        let now = Instant::now();
        let mut last = None;
        assert_eq!(since(&mut last, now), 0.0);
        assert!((since(&mut last, now + Duration::from_millis(20)) - 0.02).abs() < 1e-6);
        assert!(since(&mut last, now + Duration::from_secs(9)) < 0.05);
    }
}
