// SPDX-License-Identifier: MPL-2.0
//! The steps of the game, each with a picture or without one.

use std::time::{Duration, Instant};

use rsz_core::glam::Vec2;
use rsz_input::PadState;
use rsz_render::Target;

use super::{Game, State};
use crate::apart::What;
use crate::screens::Ask;
use crate::text::say_with;

/// After so many seconds without a picture the next one is not blended with the last.
const LONG_AGO: f64 = 0.5;

/// What becomes of a step of the game.
#[derive(Clone, Copy, Debug)]
pub(super) enum Seen<'t> {
    /// A picture, and those of the windows beside it.
    In(&'t Target<'t>, &'t [(&'t What, Target<'t>)]),
    /// None, for nobody would see it.
    Nowhere,
    /// None, for there is no graphics card.
    WithoutCard,
}

/// A step of the game whose picture is still to be drawn.
#[must_use = "the step has to be ended"]
#[derive(Debug)]
pub struct Step {
    seconds: f64,
    asked: Option<Ask>,
    worked: Duration,
}

impl Game {
    /// Goes on by some seconds and draws into the target. `pads` are the gamepads connected.
    pub fn frame(&mut self, target: &Target<'_>, seconds: f64, pads: &[PadState]) {
        let step = self.begin(target.size, seconds, pads);
        self.end(step, Some(target));
    }

    /// The first half of [`Game::frame`], for whoever gets the target only when it is to be drawn into. It will be so large.
    pub fn begin(&mut self, size: (u32, u32), seconds: f64, pads: &[PadState]) -> Step {
        self.size = size;
        if self.unseen > LONG_AGO
            && let State::Playing(play) = &mut self.state
        {
            play.cut();
        }
        self.go(seconds, pads)
    }

    /// The other half: draws the picture. There is none if the target didn't come, but all else is done.
    pub fn end(&mut self, step: Step, target: Option<&Target<'_>>) {
        self.finish(step, target.map_or(Seen::Nowhere, |target| Seen::In(target, &[])));
    }

    /// The same with the windows beside it ([`Game::apart`]). One whose picture isn't ready to be drawn into is left out, and keeps its last.
    pub fn end_with(&mut self, step: Step, target: &Target<'_>, others: &[(&What, Target<'_>)]) {
        self.finish(step, Seen::In(target, others));
    }

    /// The same without a picture, for nobody would see it: the window is folded up, or covered. Nothing but the drawing is left out. What is
    /// held is let go as with every window which lost the keyboard, the sound and the pause are as the settings say, and a session goes on.
    pub fn frame_unseen(&mut self, seconds: f64, pads: &[PadState]) {
        let step = self.go(seconds, pads);
        self.finish(step, Seen::Nowhere);
    }

    /// The same while the graphics card is lost. Nobody drives a train blind: the time stands still until [`Game::rebuild`], but not that of
    /// a session, which belongs to the others as well.
    pub fn frame_without_card(&mut self, seconds: f64, pads: &[PadState]) {
        self.without_card = true;
        let step = self.go(seconds, pads);
        self.finish(step, Seen::WithoutCard);
    }

    /// The other half when the graphics card was lost before the picture was drawn.
    pub fn end_without_card(&mut self, step: Step) {
        self.without_card = true;
        self.finish(step, Seen::WithoutCard);
    }

    fn go(&mut self, seconds: f64, pads: &[PadState]) -> Step {
        let start = Instant::now();
        // after a halt of the whole computer the game goes on where it was
        let seconds = if seconds.is_finite() {
            seconds.clamp(0.0, 0.5)
        } else {
            0.0
        };
        self.toasts.pass(seconds);
        self.begin_headset();
        while let Ok(saved) = self.saved.1.try_recv() {
            self.toasts.say(match saved {
                Ok(path) => {
                    let name = path.file_name().unwrap_or(path.as_os_str());
                    say_with("say.picture", &[("file", &name.to_string_lossy())])
                }
                Err(reason) => say_with("say.no_picture", &[("reason", &reason)]),
            });
        }
        let size = (self.size.0.max(1), self.size.1.max(1));
        self.input.set_window_height(f64::from(size.1));
        let size = Vec2::new(size.0 as f32, size.1 as f32);
        let pointer = self
            .pointer
            .filter(|_| self.input.is_cursor_shown())
            .map(|pointer| (pointer / size * 2.0 - 1.0) * Vec2::new(1.0, -1.0));
        if let State::Playing(play) = &mut self.state {
            play.set_pointer(pointer, size.x / size.y);
        }
        self.poll(seconds, pads);
        self.go_on(seconds);
        self.follow_apart(seconds);
        let asked = if self.without_card {
            // what lies on the card is gone, the letters of the interface too
            None
        } else {
            self.interface(self.room_size().unwrap_or(size), seconds)
        };
        Step {
            seconds,
            asked,
            worked: start.elapsed(),
        }
    }

    fn finish(&mut self, step: Step, seen: Seen<'_>) {
        let start = Instant::now();
        let Step {
            seconds,
            asked,
            worked,
        } = step;
        match seen {
            Seen::In(target, others) => {
                self.unseen = 0.0;
                self.pictures += 1;
                if !self.draw_headset(Some(target), seconds) {
                    self.draw(target, seconds, others);
                }
            }
            // the window is folded up, and somebody looks on through a headset
            Seen::Nowhere if self.draw_headset(None, seconds) => {
                self.unseen = 0.0;
                self.pictures += 1;
            }
            Seen::Nowhere => {
                self.unseen += seconds;
                self.renderer.pass();
            }
            Seen::WithoutCard => self.unseen += seconds,
        }
        self.end_headset();
        if self.renderer.resources.take_full() {
            self.tell_full();
        }
        if let Some(ask) = asked {
            self.answer(ask);
        }
        self.heard(seconds);
        if !self.without_card {
            // whoever goes to another session needs a card for it
            self.follow_friends(seconds);
        }
        self.follow_hours();
        self.measure(seconds, (worked + start.elapsed()).as_secs_f64());
    }
}
