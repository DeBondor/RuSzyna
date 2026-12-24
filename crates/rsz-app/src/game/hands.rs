// SPDX-License-Identifier: MPL-2.0
//! The keys: those of the menus, those of the game itself, and the rest, which `rsz-input` knows.

use rsz_input::Key;
use rsz_launcher_core::text::Language;

use super::{Game, State};
use crate::camera::View;
use crate::screens::Menu;
use crate::text::{say, say_with};
use crate::ui::NavKey;

impl Game {
    pub(super) fn key(&mut self, key: Key, pressed: bool, in_menu: bool) {
        let shift = matches!(key, Key::LeftShift | Key::RightShift);
        let ctrl = matches!(key, Key::LeftCtrl | Key::RightCtrl);
        if shift {
            self.modifiers.shift = pressed;
        }
        if ctrl {
            self.modifiers.ctrl = pressed;
        }
        if key == Key::MouseLeft {
            self.pending.held = pressed;
            self.pending.pressed |= pressed;
            self.pending.released |= !pressed;
        }
        let language = match self.language() {
            Language::Polish => rsz_input::Language::Polish,
            Language::English => rsz_input::Language::English,
        };
        if let Some(keys) = self.keys_state.as_mut().filter(|keys| keys.waits()) {
            keys.key(key, pressed, language);
            return;
        }
        if pressed && self.own_key(key) {
            return;
        }
        if in_menu {
            if pressed && let Some(nav) = nav_key(key, self.modifiers.shift) {
                self.pending.keys.push(nav);
            }
            // a key let go in a menu was perhaps pressed before it
            if !pressed {
                self.input.key(key, false);
            }
            return;
        }
        if key == Key::MouseMiddle
            && let State::Playing(play) = &mut self.state
        {
            play.set_zoomed(pressed);
        }
        self.input.key(key, pressed);
    }

    /// The keys which are the game's own wherever one is. True when it was one.
    fn own_key(&mut self, key: Key) -> bool {
        match key {
            Key::F11 => self.wants.toggle_full_screen = true,
            Key::F12 => self.picture = Some(!self.modifiers.shift),
            Key::F8 => self.show_numbers(!self.numbers),
            Key::F2 if self.session().is_some() => match self.menus.last() {
                Some(Menu::Session) => self.close_menu(),
                None => self.open(Menu::Session),
                _ => {}
            },
            Key::F7 => match self.menus.last() {
                Some(Menu::Weather) => self.close_menu(),
                None if matches!(self.state, State::Playing(_)) => self.open(Menu::Weather),
                _ => {}
            },
            _ => {
                let ctrl = self.modifiers.ctrl;
                let State::Playing(play) = &mut self.state else {
                    return false;
                };
                if !self.menus.is_empty() {
                    return false;
                }
                let number = DIGITS.iter().position(|digit| *digit == key).filter(|_| ctrl);
                match (key, number) {
                    (_, Some(number)) => {
                        let flew = play.camera.view() == View::Free;
                        play.bookmark(number);
                        if play.take_told().is_empty() && !flew {
                            let number = number.to_string();
                            self.toasts
                                .say(say_with("say.place_kept", &[("number", &number)]));
                        }
                    }
                    (Key::F6, _) => play.toggle_free_camera(),
                    (Key::F9, _) if self.head.settings().enabled && !ctrl => {
                        self.head.recenter();
                        self.toasts.say(say("say.head"));
                    }
                    (Key::BracketLeft, _) => play.step_vehicle(-1),
                    (Key::BracketRight, _) => play.step_vehicle(1),
                    _ => return false,
                }
            }
        }
        true
    }
}

const DIGITS: [Key; 10] = [
    Key::Digit0,
    Key::Digit1,
    Key::Digit2,
    Key::Digit3,
    Key::Digit4,
    Key::Digit5,
    Key::Digit6,
    Key::Digit7,
    Key::Digit8,
    Key::Digit9,
];

fn nav_key(key: Key, shift: bool) -> Option<NavKey> {
    Some(match key {
        Key::Tab if shift => NavKey::Before,
        Key::Tab => NavKey::Next,
        Key::Up => NavKey::Up,
        Key::Down => NavKey::Down,
        Key::Left => NavKey::Left,
        Key::Right => NavKey::Right,
        Key::Enter | Key::NumEnter => NavKey::Enter,
        Key::Escape => NavKey::Escape,
        Key::PageUp => NavKey::PageUp,
        Key::PageDown => NavKey::PageDown,
        Key::Home => NavKey::Home,
        Key::End => NavKey::End,
        Key::Backspace => NavKey::Backspace,
        Key::Delete => NavKey::Delete,
        _ => return None,
    })
}
