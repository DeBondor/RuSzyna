// SPDX-License-Identifier: MPL-2.0
//! What is in the hand: the vehicles themselves, held where they were taken. Near the rail they stand on it, and are as large as the
//! train is.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Context, Entity, Pixels, Point, Window, canvas, div};
use rsz_launcher_core::portraits::Wish;

use crate::stage::likeness::{Known, Likeness, Likenesses};
use crate::ui::motion::{Spring, since};

/// Seconds until it stands on the rail, or hangs in the hand again.
const SETTLE: f32 = 0.24;
/// The rail draws it from so many heights of the train below.
const REACH: f32 = 0.35;

/// The rail as it was drawn last.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Track {
    /// Where it is in the window.
    pub bounds: Bounds<Pixels>,
    /// From its top to the top of the rail, pixels.
    pub rail: f32,
    /// Pixels for a metre.
    pub metre: f32,
    /// The scale of the pictures of the train.
    pub scale: f32,
}

/// A vehicle in the hand.
#[derive(Clone)]
pub(super) struct Part {
    /// How it looked where it was taken.
    pub likeness: Likeness,
    /// The same, to be asked for in the scale of the train.
    pub wish: Wish,
    /// Its right end behind the left edge of the place it was taken from, in pixels.
    pub right: f32,
}

/// The view of what is in the hand.
pub(super) struct InHand {
    parts: Vec<Part>,
    likenesses: Entity<Likenesses>,
    /// The rail there, the metre, and the point which was taken.
    rail: f32,
    metre: f32,
    taken: Point<Pixels>,
    track: Rc<Cell<Track>>,
    /// 0 in the hand, 1 on the rail.
    pull: Spring,
    last: Option<Instant>,
}

impl InHand {
    pub(super) fn new(
        parts: Vec<Part>,
        likenesses: Entity<Likenesses>,
        (rail, metre): (f32, f32),
        taken: Point<Pixels>,
        track: Rc<Cell<Track>>,
    ) -> Self {
        // one of the train stands on the rail already
        let there = (metre - track.get().metre).abs() < 0.01;
        Self {
            parts,
            likenesses,
            rail,
            metre,
            taken,
            track,
            pull: Spring::resting(if there { 1.0 } else { 0.0 }),
            last: None,
        }
    }
}

impl Render for InHand {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (track, mouse) = (self.track.get(), window.mouse_position());
        let mut near = track.bounds;
        near.size.height += near.size.height * REACH;
        let goal = if near.contains(&mouse) { 1.0 } else { 0.0 };
        let step = since(&mut self.last, cx.background_executor().now());
        self.pull.go(goal, SETTLE, step);
        if cx.reduce_motion() || self.pull.is_at(goal, 0.002) {
            self.pull = Spring::resting(goal);
            self.last = None;
        } else {
            window.request_animation_frame();
        }
        let pull = self.pull.at;
        let metre = self.metre + (track.metre - self.metre) * pull;
        let grown = metre / self.metre.max(0.1);
        let taken = (f32::from(self.taken.x), f32::from(self.taken.y));
        let hanging = f32::from(mouse.y) + (self.rail - taken.1) * grown;
        let standing = f32::from(track.bounds.top()) + track.rail;
        let rail = hanging + (standing - hanging) * pull;
        let left = f32::from(mouse.x);
        // it is as sharp as the train as soon as it can be
        self.likenesses.update(cx, |likenesses, cx| {
            for part in &mut self.parts {
                part.wish.scale = track.scale;
                if let Known::There(likeness) = likenesses.get(&part.wish, cx) {
                    part.likeness = likeness;
                }
            }
        });
        let parts = self.parts.clone();
        div().child(
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    for part in &parts {
                        let right = left + (part.right - taken.0) * grown;
                        part.likeness.paint(right, rail, metre, window);
                    }
                },
            )
            .size_full(),
        )
    }
}
