// SPDX-License-Identifier: MPL-2.0
//! The keys: those of the menus, those of the game itself, and the rest, which `rsz-input` knows.

use rsz_core::glam::Vec2;
use rsz_input::{DeskState, InputConfig, Key, KeyLayout, KeyMap, Modifiers, PadState, Phase, PlayerAction};
use rsz_launcher_core::text::Language;

use super::{Game, State};
use crate::camera::View;
use crate::devices::programs::WORD_FILE;
use crate::devices::{Devices, Ports};
use crate::screens::Menu;
use crate::text::{say, say_with};
use crate::ui::NavKey;
use crate::world::Act;
use crate::world::scene::CabScene;

/// A pointer moved by less than this is where it was, pixels.
const SAME_PLACE: f32 = 6.0;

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
        if pressed && key == Key::V && self.modifiers.ctrl && self.ui.is_writing() {
            if let Some(line) = self.clipboard.line() {
                self.pending.typed.push_str(&line);
            }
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
        if pressed && matches!(key, Key::MouseLeft | Key::MouseRight) {
            let at_hand = self.has_control_at_hand();
            self.input.set_at_hand(at_hand);
            if !at_hand
                && key == Key::MouseLeft
                && let State::Playing(play) = &mut self.state
                && play.touch_standing()
            {
                return;
            }
            if !at_hand
                && self.means_use(key)
                && let State::Playing(play) = &mut self.state
            {
                play.click();
                return;
            }
        }
        self.input.key(key, pressed);
    }

    /// Whether the player stands in the cab they drive from and looks at one of its controls.
    fn has_control_at_hand(&self) -> bool {
        matches!(&self.state, State::Playing(play) if play.has_control_at_hand())
    }

    /// Whether a key uses things now, and wasn't given something else by the player.
    fn means_use(&self, key: Key) -> bool {
        let keys = self.input.config().keys(self.input.context());
        keys.resolve(key, self.modifiers) == Some(PlayerAction::Use.into())
    }

    /// Opens the desks of the player and takes the lamps of the keyboard, through these ports. Without this nothing of it is touched.
    pub fn connect(&mut self, ports: Ports) {
        self.devices.connect(ports, &mut self.input);
    }

    /// Opens the door for other programs where nothing else of the player's settings is kept. The word is in `dir`.
    pub fn let_programs_in(&mut self, dir: rsz_vfs::UserDir) {
        self.devices = Devices::new(self.input.config(), Some(dir));
    }

    /// The devices, for measuring and for tests.
    pub fn devices(&self) -> &Devices {
        &self.devices
    }

    /// Asks which keys to begin with, once one can play.
    pub fn offer_layout(&mut self) {
        self.menus.push(Menu::Layout);
        self.input.set_suspended(true);
    }

    /// The wheel: for the control under the pointer or, without a cursor, in the middle of the picture, or else for what the keys
    /// give it.
    pub(super) fn scroll(&mut self, notches: f32) {
        let notches = f64::from(notches);
        let at_hand = self.has_control_at_hand();
        self.input.set_at_hand(at_hand);
        let pointer = if self.input.is_cursor_shown() {
            self.pointer
        } else {
            Some(Vec2::ZERO)
        };
        if let (State::Playing(play), Some(pointer)) = (&self.state, pointer) {
            let last = self.devices.wheel.take();
            let same = last.filter(|(at, _)| at.distance(pointer) < SAME_PLACE);
            let label = same.map(|(_, label)| label).or_else(|| play.control());
            let cab = play.scene().cab.clone().unwrap_or_default();
            if let Some(label) = label
                && self.input.scroll_on(notches, &label, &cab.controls)
            {
                self.devices.wheel = Some((pointer, label));
                return;
            }
        }
        self.input.scroll(notches);
    }

    /// The last menu was closed: the time goes on, also if another program had stopped it.
    pub(super) fn resume(&mut self) {
        self.input.set_suspended(false);
        self.halted = false;
    }

    pub(super) fn recenter_head(&mut self, phase: Phase) {
        if phase == Phase::Press && self.head.settings().enabled {
            self.head.recenter();
            self.toasts.say(say("say.head"));
        }
    }

    /// Everything the devices and the other programs want in a picture.
    pub(super) fn serve_devices(
        &mut self,
        cab: &CabScene,
        desk: Option<&DeskState>,
        seconds: f64,
        pads: &[PadState],
    ) {
        if !pads.iter().map(|pad| &pad.name).eq(&self.devices_state.pads) {
            self.devices_state.pads = pads.iter().map(|pad| pad.name.clone()).collect();
        }
        let State::Playing(play) = &mut self.state else {
            return;
        };
        if !play.scene().pace.paused {
            self.devices.shake(play.scene(), cab.motion.as_ref(), seconds);
        }
        if let Some(share) = self.devices.power(&self.input) {
            play.act(Act::Power(share));
        }
        self.devices.light(self.input.config(), desk, self.focused);
        for message in self.devices.take_messages(&mut self.input, self.head.fault()) {
            self.toasts.say(message);
        }
        if let Some(board) = self.devices.board() {
            board.note_pace(play.scene().pace);
            let wish = board.take_pace();
            if let Some(halted) = wish.paused {
                if halted != self.halted {
                    self.toasts.say(say(if halted {
                        "say.program_stops"
                    } else {
                        "say.program_goes_on"
                    }));
                }
                self.halted = halted;
            }
            self.speed = wish.speed.unwrap_or(self.speed);
        }
    }

    /// The page of the devices opens: what is there now?
    pub(super) fn look_for_ports(&mut self) {
        let pads = std::mem::take(&mut self.devices_state.pads);
        // only a game which may open devices asks the system for them
        let ports = if self.devices.is_connected() {
            rsz_input::SerialPorts::names()
                .inspect_err(|error| tracing::warn!("the serial ports can't be listed: {error}"))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.devices_state = crate::devices::screen::State {
            ports,
            pads,
            ..Default::default()
        };
    }

    /// Brings the page of the devices to what is so now.
    pub(super) fn note_devices(&mut self) {
        let state = &mut self.devices_state;
        state.desk = self.input.is_desk_connected();
        state.card = self.input.is_card_connected();
        state.head = self.head.is_tracking();
        let dir = self.setup.settings_dir.as_ref();
        let file = dir.filter(|_| self.devices.door().is_some());
        state.word_file = file.map(|dir| dir.root().join(WORD_FILE).display().to_string());
    }

    pub(super) fn set_device(&mut self, id: &str, value: &serde_json::Value) {
        let mut config = self.input.config().clone();
        if crate::devices::page::set(&mut config, id, value) {
            self.take_keys(config);
        } else {
            tracing::warn!("{id} takes no {value}");
        }
    }

    pub(super) fn take_layout(&mut self, layout: KeyLayout) {
        let mut config = self.input.config().clone();
        config.set_layout(layout);
        self.take_keys(config);
        self.menus.retain(|menu| *menu != Menu::Layout);
        if self.menus.is_empty() {
            self.resume();
        }
    }

    /// Other keys, other devices. They hold at once and are kept.
    pub(super) fn take_keys(&mut self, config: InputConfig) {
        if let Some(dir) = &self.setup.settings_dir
            && let Err(failure) = rsz_launcher_core::settings::keys::save(dir, &config)
        {
            tracing::warn!("the keys can't be saved: {failure}");
        }
        let before = self.input.config().clone();
        self.input.set_config(config);
        self.input.set_suspended(!self.menus.is_empty());
        self.head.set_settings(self.input.config().head.clone());
        self.devices.renew(&before, &mut self.input);
        if self.input.config().programs != before.programs
            && let State::Playing(play) = &mut self.state
        {
            play.let_in(self.devices.board());
        }
    }

    /// The keys which are the game's own wherever one is. True when it was one.
    fn own_key(&mut self, key: Key) -> bool {
        // what the player or the layout gave to something else isn't taken from it: the laptop layout moves the camera with the
        // brackets, and has the switches of a cab on Ctrl, Shift and a digit
        let keys = self.input.config().keys(self.input.context());
        if self.menus.is_empty() && is_given(keys, key, self.modifiers) {
            return false;
        }
        match key {
            Key::F11 => self.wants.toggle_full_screen = true,
            Key::F12 => self.picture = Some(!self.modifiers.shift),
            Key::F8 => self.show_numbers(!self.numbers),
            Key::F2 if self.modifiers.shift && self.session().is_some() => match self.menus.last() {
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
                    (Key::BracketLeft, _) => play.step_vehicle(-1),
                    (Key::BracketRight, _) => play.step_vehicle(1),
                    _ => return false,
                }
            }
        }
        true
    }
}

/// Whether the player or the layout has given a key something to do.
fn is_given(keys: &KeyMap, key: Key, modifiers: Modifiers) -> bool {
    keys.resolve(key, modifiers).is_some()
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

pub(super) fn nav_key(key: Key, shift: bool) -> Option<NavKey> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_input::Context;

    #[test]
    fn the_keys_of_the_game_leave_those_of_the_layouts_alone() {
        for layout in KeyLayout::ALL {
            for context in Context::ALL {
                let keys = layout.keys(context);
                for chord in keys.iter().flat_map(|(_, chords)| chords) {
                    assert!(is_given(&keys, chord.key, chord.modifiers), "{chord}");
                }
                // the usual ones of the game are free in both
                for key in [Key::F6, Key::F7, Key::F8, Key::F11, Key::F12] {
                    assert!(!is_given(&keys, key, Modifiers::NONE), "{key:?} of {layout:?}");
                }
            }
        }
        let laptop = KeyLayout::Laptop.keys(Context::Driving);
        let both = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };
        assert!(
            is_given(&laptop, Key::BracketLeft, Modifiers::NONE),
            "it moves the camera there"
        );
        assert!(is_given(&laptop, Key::Digit3, both), "it is a switch there");
        let ctrl = Modifiers { shift: false, ..both };
        assert!(
            !is_given(&laptop, Key::Digit3, ctrl),
            "it is a kept place of the camera"
        );
    }
}
