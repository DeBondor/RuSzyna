// SPDX-License-Identifier: MPL-2.0
//! The player's own person: moves at once, and takes over what the host says without a jerk.

use crate::body::Body;
use crate::crowd::Crowd;
use crate::person::{WalkEvent, WalkInput, Walker};
use crate::step::step;
use crate::world::WalkWorld;
use rsz_core::WalkerId;
use std::collections::VecDeque;

/// Steps remembered until the host has answered them: four seconds at 60 a second.
const MOST: usize = 256;
/// Closer than this to what the host says is close enough, m.
const CLOSE: f64 = 0.02;

#[derive(Clone, Copy, Debug)]
struct Done {
    number: u32,
    input: WalkInput,
    dt: f64,
    after: Walker,
}

/// Moves the player's person on their own computer, ahead of the host.
///
/// Every step has a number. With RuSzyna's rule that a player decides about their own person, the host checks what it is told
/// ([`crate::check::Checker`]) and answers only when it refuses; where the host decides, it answers every step.
#[derive(Clone, Debug)]
pub struct Predictor {
    walker: Walker,
    done: VecDeque<Done>,
    next: u32,
}

impl Predictor {
    /// A player's own person, from a state of the host.
    pub fn new(walker: Walker) -> Self {
        Self {
            walker,
            done: VecDeque::new(),
            next: 0,
        }
    }

    /// The person as they are to be shown now.
    pub fn walker(&self) -> &Walker {
        &self.walker
    }

    /// The person is somewhere else at once, for joining, or for coming back after an accident. What was done before is
    /// forgotten, and answers to it are of no interest any more.
    pub fn put(&mut self, walker: Walker) {
        self.walker = walker;
        self.done.clear();
    }

    /// Makes a step, and tells its number and what happened in it.
    pub fn step(
        &mut self,
        input: &WalkInput,
        dt: f64,
        world: &WalkWorld,
        crowd: &Crowd,
        me: WalkerId,
        body: &Body,
    ) -> (u32, Vec<WalkEvent>) {
        let s = step(&self.walker, input, dt, world, crowd, me, body);
        self.walker = s.walker;
        let number = self.next;
        self.next = self.next.wrapping_add(1);
        if self.done.len() == MOST {
            self.done.pop_front();
        }
        self.done.push_back(Done {
            number,
            input: *input,
            dt,
            after: s.walker,
        });
        (number, s.events)
    }

    /// Takes over how the person was after a step, according to the host, and does the steps since then again. The view
    /// goes over to it smoothly. Returns whether anything had to change.
    ///
    /// The steps are done again in the world as it is now. That makes no difference inside a vehicle, since they are
    /// measured from it.
    pub fn correct(
        &mut self,
        number: u32,
        truth: &Walker,
        world: &WalkWorld,
        crowd: &Crowd,
        me: WalkerId,
        body: &Body,
    ) -> bool {
        // an old answer, or one to a step which was never made
        let Some(at) = self.done.iter().position(|d| d.number == number) else {
            return false;
        };
        let predicted = self.done[at].after;
        self.done.drain(..=at);
        let same = predicted.frame == truth.frame
            && predicted.position.distance(truth.position) < CLOSE
            && predicted.velocity.distance(truth.velocity) < 0.3
            && std::mem::discriminant(&predicted.mode) == std::mem::discriminant(&truth.mode);
        if same || !truth.is_finite() || world.pose(truth.frame).is_none() {
            return false;
        }
        let mut now = *truth;
        // where the player looks is their own business, and the turns since are in the steps
        let turned = predicted.frame == truth.frame;
        if turned {
            (now.yaw, now.pitch) = (predicted.yaw, predicted.pitch);
        }
        for d in &mut self.done {
            now = step(&now, &d.input, d.dt, world, crowd, me, body).walker;
            d.after = now;
        }
        if let Some(relative) = world.relative(self.walker.frame, now.frame) {
            now.keep_view_of(&self.walker, &relative);
        }
        self.walker = now;
        true
    }

    /// How many steps the host hasn't answered yet.
    pub fn waiting(&self) -> usize {
        self.done.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::lift;
    use crate::ground::GroundChunk;
    use crate::mesh::{Surface, Triangle};
    use rsz_core::Frame;
    use rsz_core::glam::{DVec2, DVec3};
    use std::sync::Arc;

    const ME: WalkerId = WalkerId(1);
    const DT: f64 = 1.0 / 60.0;
    const W: WalkInput = WalkInput {
        forward: 1.0,
        right: 0.0,
        turn: 0.0,
        raise: 0.0,
        run: false,
        jump: false,
        crouch: false,
        action: None,
    };

    fn field() -> WalkWorld {
        let at = |x: f64, z: f64| lift(DVec2::new(x, z), 0.0);
        let floor = [
            Triangle::new(
                [at(-50.0, -50.0), at(50.0, -50.0), at(50.0, 50.0)],
                Surface::Floor,
            ),
            Triangle::new(
                [at(-50.0, -50.0), at(50.0, 50.0), at(-50.0, 50.0)],
                Surface::Floor,
            ),
        ];
        let mut w = WalkWorld::new();
        w.add_chunk(1, Arc::new(GroundChunk::new(DVec3::ZERO, floor.to_vec())));
        w
    }

    #[test]
    fn agreeing_changes_nothing() {
        let (world, body, crowd) = (field(), Body::default(), Crowd::default());
        let start = Walker::new(Frame::World, DVec3::ZERO, 0.3, &body);
        let mut p = Predictor::new(start);
        let mut host = start;
        let mut answers = Vec::new();
        for _ in 0..60 {
            let (number, _) = p.step(&W, DT, &world, &crowd, ME, &body);
            host = step(&host, &W, DT, &world, &crowd, ME, &body).walker;
            answers.push((number, host));
        }
        let before = *p.walker();
        for (number, truth) in &answers[..40] {
            assert!(!p.correct(*number, truth, &world, &crowd, ME, &body));
        }
        assert_eq!(p.waiting(), 20);
        assert_eq!(*p.walker(), before);
        // twice the same answer, and one from the future
        assert!(!p.correct(3, &answers[3].1, &world, &crowd, ME, &body));
        assert!(!p.correct(900, &answers[3].1, &world, &crowd, ME, &body));
        assert_eq!(p.waiting(), 20);
    }

    #[test]
    fn a_correction_is_taken_over_without_a_jerk() {
        let (world, body, crowd) = (field(), Body::default(), Crowd::default());
        let mut p = Predictor::new(Walker::new(Frame::World, DVec3::ZERO, 0.0, &body));
        let mut middle = *p.walker();
        for i in 0..60 {
            let (number, _) = p.step(&W, DT, &world, &crowd, ME, &body);
            if number == 29 {
                middle = *p.walker();
            }
            assert_eq!(number, i);
        }
        // the host says there was a wall half a metre to the side
        let mut truth = middle;
        truth.position.x += 0.5;
        let (feet, eyes) = (p.walker().position, p.walker().eyes().position);
        assert!(p.correct(29, &truth, &world, &crowd, ME, &body));
        let now = *p.walker();
        assert!((now.position - feet - DVec3::X * 0.5).length() < 1e-6, "{now:?}");
        assert!(
            (now.eyes().position - eyes).length() < 1e-9,
            "the eyes don't jump"
        );
        let mut last = now.eyes().position;
        for _ in 0..60 {
            p.step(&WalkInput::default(), DT, &world, &crowd, ME, &body);
            let e = p.walker().eyes().position;
            assert!((e - last).length() < 0.12, "{}", (e - last).length());
            last = e;
        }
        assert!((p.walker().sway).length() < 1e-3);
        // nonsense isn't taken over
        let (number, _) = p.step(&W, DT, &world, &crowd, ME, &body);
        truth.position.y = f64::NAN;
        assert!(!p.correct(number, &truth, &world, &crowd, ME, &body));
        assert!(p.walker().is_finite());
    }

    #[test]
    fn forgets_what_is_never_answered() {
        let (world, body, crowd) = (field(), Body::default(), Crowd::default());
        let mut p = Predictor::new(Walker::new(Frame::World, DVec3::ZERO, 0.0, &body));
        for _ in 0..1000 {
            p.step(&WalkInput::default(), DT, &world, &crowd, ME, &body);
        }
        assert_eq!(p.waiting(), MOST);
        let new = Walker::new(Frame::World, DVec3::new(5.0, 0.0, 5.0), 0.0, &body);
        p.put(new);
        assert_eq!((p.waiting(), *p.walker()), (0, new));
    }
}
