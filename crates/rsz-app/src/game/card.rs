// SPDX-License-Identifier: MPL-2.0
//! The game while nobody sees it, and while its graphics card is gone, or full.

use std::time::Duration;

use rsz_input::PadState;
use rsz_launcher_core::saves::SaveKind;
use rsz_launcher_core::settings::Settings;
use rsz_render::{Gpu, Renderer};

use super::{Game, Seen, State};
use crate::play::Told;
use crate::screens::Menu;
use crate::session::saving::SaveWish;
use crate::settings::wishes::Wishes;
use crate::text::say;
use crate::ui::paint::Painter;
use crate::world::{Act, News};

/// A game which ends with a fault waits so long for the drive to be written.
const RESCUED: Duration = Duration::from_secs(10);

/// The settings of the renderer for a card, by all the player chose.
pub(super) fn made_for(gpu: &Gpu, settings: &Settings, wishes: &Wishes) -> rsz_render::Settings {
    let made = wishes.over(settings, crate::settings::of_renderer(settings));
    crate::settings::within_card(made, settings, gpu.memory())
}

impl Game {
    /// The same without a picture, for nobody would see it: the window is folded up, or covered. Nothing but the drawing is left out. What is
    /// held is let go as with every window which lost the keyboard, the sound and the pause are as the settings say, and a session goes on.
    pub fn frame_unseen(&mut self, seconds: f64, pads: &[PadState]) {
        self.step(Seen::Nowhere, seconds, pads);
    }

    /// The same while the graphics card is lost. Nobody drives a train blind: the time stands still until [`Game::rebuild`], but not that of
    /// a session, which belongs to the others as well.
    pub fn frame_without_card(&mut self, seconds: f64, pads: &[PadState]) {
        self.without_card = true;
        self.step(Seen::WithoutCard, seconds, pads);
    }

    /// Another graphics card took the place of one which was lost.
    pub fn rebuild(&mut self, gpu: &Gpu) {
        self.renew_renderer(gpu);
        self.painter = Painter::new(gpu);
        self.show_preview();
        let reach = crate::settings::reach(&self.settings);
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state {
            play.restage(&mut self.renderer, reach, self.setup.cache.clone());
        }
        self.without_card = false;
        if !std::mem::take(&mut self.makes_room) {
            self.toasts.say(say("say.card_lost"));
        }
        self.left_out_told.clear();
        self.tell_left_out();
    }

    /// Another renderer with nothing in it. What was learned of the memory of the card still holds.
    pub(super) fn renew_renderer(&mut self, gpu: &Gpu) {
        let limit = self.renderer.resources.limit();
        self.renderer = Renderer::new(gpu, made_for(gpu, &self.settings, &self.wishes));
        if let Some(limit) = limit {
            self.renderer.resources.keep_within(limit);
        }
        self.renderer.measure(self.numbers);
    }

    /// Something the picture can't do without found no room on the graphics card. All of it has to be made anew ([`Game::rebuild`]), and from
    /// now on fewer textures and models are kept.
    pub fn card_is_full(&mut self) {
        let holdings = self.renderer.resources.holdings();
        let held = holdings.texture_bytes + holdings.model_bytes;
        self.renderer.resources.keep_within(held / 2);
        self.makes_room = true;
        self.tell_full();
    }

    /// The player learns once why some of the textures are blurred.
    pub(super) fn tell_full(&mut self) {
        if !std::mem::replace(&mut self.full_told, true) {
            self.toasts.say(say("say.card_full"));
        }
    }

    /// Another program is in front, and the player wants the time to stand still then. In a session it belongs to all who are in it.
    pub(super) fn pause_in_background(&mut self) {
        let wants = self.settings.interface.pause_in_background && !self.focused;
        let stands = self.menus.iter().any(|menu| menu.pauses());
        if wants && !stands && self.play().is_some() && self.session().is_none() {
            self.open(Menu::Pause);
        }
    }

    /// Saves what can be saved before the game ends with a fault: the drive, as it is saved by itself from time to time, and its log. It waits
    /// for them, but not for ever.
    pub fn rescue(&mut self) {
        let State::Playing(play) = &mut self.state else {
            return;
        };
        play.act(Act::Save(SaveWish {
            name: String::new(),
            kind: SaveKind::Automatic,
            picture: None,
            keep: (self.settings.general.autosaves_kept as usize).max(1),
        }));
        let word = play.wait_for(RESCUED, |told| match told {
            Told::News(News::Say(message)) if message.key.starts_with("save.") => Some(message.key.clone()),
            _ => None,
        });
        tracing::info!(
            "the last save of the drive: {}",
            word.as_deref().unwrap_or("no answer")
        );
        self.end_drive();
    }
}
