// SPDX-License-Identifier: MPL-2.0
//! The game and the headset for virtual reality the player wears, if there is one ([`crate::xr`]).
//!
//! While it is worn both eyes are drawn in place of the picture of the window, which shows the left one. Else, and when it is lost in the
//! middle of a drive, the game goes on in the window.

use rsz_core::glam::Vec2;
use rsz_input::xr::ControllerRay;
use rsz_input::{Key, Phase};
use rsz_launcher_core::text::Message;
use rsz_render::capture::Offscreen;
use rsz_render::{Settings as Rendered, Target};
use rsz_xr::{Headset, XrError};

use super::{Event, Game, State};
use crate::play::eyes::Met;
use crate::text::{say, say_with};
use crate::xr::draw::{Brushes, View};
use crate::xr::room::SIZE;
use crate::xr::{Aims, Did, Worn, in_sheet};

/// What the game keeps of a headset. Without one it is empty.
#[derive(Default)]
pub(super) struct Headgear {
    worn: Option<Box<Worn>>,
    /// What the player is told of it once they play: while all is loaded there is no place for words.
    word: Option<Message>,
}

impl Game {
    /// The player has a headset, which is open. It is used from the next frame on.
    pub fn put_on(&mut self, headset: Box<dyn Headset>) {
        let name = headset.info().system_name.clone();
        self.headgear.word = Some(say_with("say.headset", &[("name", &name)]));
        self.headgear.worn = Some(Box::new(Worn::new(headset)));
        self.set_seat_height();
        self.renderer.set_settings(self.of_renderer());
    }

    /// Lets go of the headset, and goes on in the window.
    pub fn take_off(&mut self) {
        if let Some(mut worn) = self.headgear.worn.take() {
            // what was drawn for it is with the card before it goes
            self.renderer.settle();
            let did = worn.take_off();
            self.do_of_headset(did);
            drop(worn);
            self.look_flat();
            self.renderer.set_settings(self.of_renderer());
        }
    }

    /// There is a word on the headset for the player, as why there is none.
    pub fn tell_of_headset(&mut self, word: Message) {
        self.headgear.word = Some(word);
    }

    /// The headset, for whoever wants to know something of it.
    pub fn headset(&mut self) -> Option<&mut dyn Headset> {
        self.headgear.worn.as_mut().map(|worn| worn.headset())
    }

    /// Whether somebody looks at the game through a headset, which keeps the beat of the pictures then.
    pub fn is_worn(&self) -> bool {
        self.headgear.worn.as_ref().is_some_and(|worn| worn.shows())
    }

    /// The size of the interface, if it stands in the room of a headset, pixels.
    pub(super) fn room_size(&self) -> Option<Vec2> {
        self.is_worn().then(|| Vec2::new(SIZE.0 as f32, SIZE.1 as f32))
    }

    /// Where the player points on the interface: with the mouse, or with a controller, which goes first.
    pub(super) fn pointed(&self) -> Option<Vec2> {
        let Some(worn) = self.headgear.worn.as_ref().filter(|worn| worn.shows()) else {
            return self.pointer;
        };
        worn.pointer()
            .or_else(|| self.pointer.map(|at| in_sheet(at, self.size)))
    }

    /// An effect which is made for a screen makes one dizzy when it is right before the eyes.
    pub(super) fn for_eyes(&self, mut made: Rendered) -> Rendered {
        if self.headgear.worn.is_some() {
            (made.picture.motion_blur, made.picture.fringes) = (0.0, 0.0);
        }
        made
    }

    /// The height of the seat, as the player has chosen it.
    pub(super) fn set_seat_height(&mut self) {
        let height = self.settings.graphics.headset_height;
        if let Some(worn) = &mut self.headgear.worn {
            worn.headset().set_seat_height(height);
        }
    }

    /// The headset was switched on or off in the settings.
    pub(super) fn switch_headset(&mut self, on: bool) {
        if !on {
            self.take_off();
        } else if self.headgear.worn.is_none() {
            // the graphics card has to be opened as the headset wants it
            self.toasts.say(say("say.headset_next"));
        }
    }

    /// The middle of the view is where the head is. False if that isn't the business of a headset.
    pub(super) fn recentre_headset(&mut self, phase: Phase) -> bool {
        let Some(worn) = self.headgear.worn.as_mut().filter(|worn| worn.shows()) else {
            return false;
        };
        if phase == Phase::Press {
            worn.recentre();
            self.toasts.say(say("say.head"));
            if let State::Playing(play) = &mut self.state {
                play.cut();
            }
        }
        true
    }

    /// The first thing of a frame: waits for the headset and asks where the head is.
    pub(super) fn begin_headset(&mut self) {
        if matches!(self.state, State::Playing(_))
            && let Some(word) = self.headgear.word.take()
        {
            self.toasts.say(word);
        }
        let Some(worn) = self.headgear.worn.as_mut().filter(|_| !self.without_card) else {
            return;
        };
        let was = worn.shows();
        match worn.begin() {
            Ok(()) if worn.shows() == was => {}
            Ok(()) if was => {
                let did = worn.take_off();
                self.do_of_headset(did);
                self.look_flat();
            }
            Ok(()) => {
                if let State::Playing(play) = &mut self.state {
                    play.cut();
                }
            }
            Err(error) => self.lose_headset(&error),
        }
    }

    /// The controllers, and where the player looks.
    pub(super) fn follow_headset(&mut self, seconds: f64) {
        let Some(mut worn) = self.headgear.worn.take() else {
            return;
        };
        let plays = matches!(self.state, State::Playing(_));
        let aims = match self.menus.last() {
            Some(menu) if plays && menu.is_window() => Aims::Windows,
            None if plays => Aims::World,
            _ => Aims::Page,
        };
        let ui = &self.ui;
        let state = &mut self.state;
        let mut meets = |ray: &ControllerRay, touches: bool| match state {
            State::Playing(play) => play.meet(ray, touches),
            _ => Met::Nothing,
        };
        let did = worn.follow(seconds, aims, &|at| ui.is_covered(at), &mut meets);
        if let State::Playing(play) = &mut self.state {
            play.set_glass(worn.glass());
        }
        self.headgear.worn = Some(worn);
        self.do_of_headset(did);
    }

    fn do_of_headset(&mut self, did: Did) {
        if let State::Playing(play) = &mut self.state {
            for event in &did.events {
                play.input(event);
            }
            if did.clicks {
                play.click();
            }
        }
        if let Some(pressed) = did.press {
            self.key(Key::MouseLeft, pressed, true);
        }
        if did.back {
            // as with the key, which is let go at once
            self.event(Event::Key(Key::Escape, true));
            self.event(Event::Key(Key::Escape, false));
        }
        self.pending.wheel += did.wheel;
        if did.recentres {
            self.recentre_headset(Phase::Press);
        }
        if let Some(height) = did.height {
            self.set(|settings| {
                settings.graphics.headset_height = (height * 100.0).round() / 100.0;
                Ok(())
            });
        }
    }

    /// Draws for the headset, and the left eye into the window if there is one to draw into. False when it takes no picture, so that the
    /// window gets one of its own.
    pub(super) fn draw_headset(&mut self, window: Option<&Target<'_>>, seconds: f64) -> bool {
        let Some(mut worn) = self.headgear.worn.take() else {
            return false;
        };
        let covered = self.postcard.is_taken();
        let view = match &mut self.state {
            State::Playing(play) => View::World(play),
            State::Surroundings(_, play) if !covered => View::Behind(play),
            _ => View::Nothing,
        };
        let brushes = Brushes {
            renderer: &mut self.renderer,
            painter: &mut self.painter,
            canvas: &mut self.ui.canvas,
        };
        let drawn = worn.draw(brushes, view, window, seconds);
        self.headgear.worn = Some(worn);
        match drawn {
            Ok(Some(drawn)) => {
                if let Some(stats) = drawn.stats {
                    self.stats = stats;
                }
                if let Some(with_interface) = self.picture.take() {
                    self.photograph_eye(with_interface);
                }
                true
            }
            Ok(None) => false,
            Err(error) => {
                self.lose_headset(&error);
                false
            }
        }
    }

    /// A picture is what the left eye sees, or that of the window if the interface isn't to be on it.
    fn photograph_eye(&mut self, with_interface: bool) {
        let Some(worn) = &self.headgear.worn else { return };
        let Some((width, height)) = worn.eye_size() else {
            return;
        };
        let gpu = self.renderer.gpu.clone();
        let offscreen = Offscreen::new(&gpu, width, height);
        if with_interface {
            worn.show_last(&mut self.renderer, &offscreen.target());
        } else {
            self.picture_into(&offscreen, false);
            if let State::Playing(play) = &mut self.state {
                play.cut();
            }
        }
        self.save_picture(&offscreen);
    }

    /// The last thing of a frame, whether something was drawn or not: the headset waits for it.
    pub(super) fn end_headset(&mut self) {
        let Some(worn) = &mut self.headgear.worn else {
            return;
        };
        if let Err(error) = worn.end() {
            self.lose_headset(&error);
        }
    }

    /// The headset is gone. The game goes on without it.
    fn lose_headset(&mut self, error: &XrError) {
        tracing::warn!("the headset is lost: {error}");
        self.take_off();
        self.toasts.say(say("say.headset_lost"));
    }

    fn look_flat(&mut self) {
        if let State::Playing(play) = &mut self.state {
            play.set_glass(None);
            play.cut();
        }
    }
}
