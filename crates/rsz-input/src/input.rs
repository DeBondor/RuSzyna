// SPDX-License-Identifier: MPL-2.0
//! All devices together: what the application tells about them goes in, what the player wants comes out.

use crate::action::{Action, Context, PlayerAction};
use crate::cab::CabState;
use crate::card_link::CardDesk;
use crate::command::Command;
use crate::config::InputConfig;
use crate::desk::{Desk, DeskNotice, DeskPorts, DeskState};
use crate::event::{InputEvent, Phase};
use crate::gamepad::{Pad, PadConfig, PadMap, PadState};
use crate::key::{Key, Modifiers};
use crate::keyboard::Keyboard;
use crate::mouse::{CabMouse, MouseButton, PickRequest};
use crate::movement::Movement;
use crate::pokeys::CardPorts;
use crate::scroll::ScrollSteps;
use crate::wheel::{self, Notch};
use std::collections::BTreeMap;

/// The time passed since the last poll, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tick {
    /// In the simulation: 0 while it is paused.
    pub dt: f64,
    /// On the clock on the wall.
    pub real_dt: f64,
}

/// The devices of one player.
///
/// The application passes on what its window reports, calls [`Self::poll`] once for each picture, and gives the events to
/// whom they concern. When the context changes, when the player starts to write or when the window loses its focus, everything
/// held is let go, so nothing stays pressed.
#[derive(Debug)]
pub struct Input {
    config: InputConfig,
    context: Context,
    suspended: bool,
    /// Whether the cursor is shown, at the controls and on foot.
    cursor: [bool; 2],
    keyboard: Keyboard,
    mouse: CabMouse,
    /// The mouse buttons held over the cab, left and right.
    clicked: [bool; 2],
    /// The player walks and has a control of their cab at hand.
    at_hand: bool,
    scroll: ScrollSteps,
    movement: Movement,
    pads: BTreeMap<u32, Pad>,
    usual_pad: PadConfig,
    desk: Option<Desk>,
    card: Option<CardDesk>,
    notice: Option<DeskNotice>,
    events: Vec<InputEvent>,
}

impl Input {
    /// Starts at the controls with the cursor shown, as MaSzyna does.
    pub fn new(config: InputConfig) -> Self {
        let mut input = Self {
            config,
            context: Context::Driving,
            suspended: false,
            cursor: [true, false],
            keyboard: Keyboard::default(),
            mouse: CabMouse::default(),
            clicked: [false; 2],
            at_hand: false,
            scroll: ScrollSteps::default(),
            movement: Movement::default(),
            pads: BTreeMap::new(),
            usual_pad: PadConfig::default(),
            desk: None,
            card: None,
            notice: None,
            events: Vec::new(),
        };
        input.mouse.repeater.interval = input.config.mouse.repeat_interval;
        input
    }

    /// Connects the desk of the settings, if they have one, through these ports. Nothing is opened before the next poll.
    pub fn connect_desk(&mut self, ports: Box<dyn DeskPorts>) {
        self.desk = self
            .config
            .desk
            .enabled
            .then(|| Desk::new(self.config.desk.clone(), ports));
    }

    /// Connects the PoKeys55 card of the settings, if they have one. It is looked for on a thread of its own.
    pub fn connect_card(&mut self, ports: Box<dyn CardPorts>) {
        // the old one has to let go of the card first
        self.card = None;
        if self.config.card.enabled {
            self.card = CardDesk::start(self.config.card.clone(), ports)
                .inspect_err(|error| {
                    self.notice = Some(DeskNotice::Failed {
                        port: "PoKeys55".into(),
                        reason: error.to_string(),
                    });
                })
                .ok();
        }
    }

    /// The settings in use.
    pub fn config(&self) -> &InputConfig {
        &self.config
    }

    /// Changes the settings. A desk whose settings changed is closed; connect it anew.
    pub fn set_config(&mut self, config: InputConfig) {
        self.let_go();
        if config.desk != self.config.desk {
            self.desk = None;
        }
        if config.card != self.config.card {
            self.card = None;
        }
        self.mouse.repeater.interval = config.mouse.repeat_interval;
        self.config = config;
    }

    /// What the player is doing.
    pub fn context(&self) -> Context {
        self.context
    }

    /// The player sat down or stood up.
    pub fn set_context(&mut self, context: Context) {
        if context != self.context {
            self.let_go();
            self.context = context;
        }
    }

    /// While suspended the devices give nothing: a menu is open or the player writes in the chat.
    pub fn set_suspended(&mut self, suspended: bool) {
        if suspended && !self.suspended {
            self.let_go();
        }
        self.suspended = suspended;
    }

    /// The window lost the focus, so it won't hear of keys going up.
    pub fn focus_lost(&mut self) {
        self.let_go();
        self.keyboard.forget(&mut self.events);
    }

    /// Lets go of everything held on every device.
    fn let_go(&mut self) {
        let out = &mut self.events;
        self.keyboard.let_go(out);
        self.mouse.let_go(out);
        self.clicked = [false; 2];
        for pad in self.pads.values_mut() {
            pad.let_go(out);
        }
        if let Some(desk) = &mut self.desk {
            desk.let_go(out);
        }
        // a movement by keys ends too
        self.movement.poll(
            self.context,
            &std::collections::BTreeSet::new(),
            Modifiers::NONE,
            out,
        );
    }

    /// Whether the cursor is there to click with. Otherwise the mouse turns the view, and a click is for what is in the middle of the
    /// picture.
    pub fn is_cursor_shown(&self) -> bool {
        let [driving, walking] = self.cursor;
        match self.context {
            Context::Driving => driving,
            Context::Walking => walking,
        }
    }

    /// Shows or hides the cursor in the present context. The key for it does the same.
    pub fn show_cursor(&mut self, shown: bool) {
        if shown == self.is_cursor_shown() {
            return;
        }
        self.mouse.let_go(&mut self.events);
        self.clicked = [false; 2];
        let [driving, walking] = &mut self.cursor;
        match self.context {
            Context::Driving => *driving = shown,
            Context::Walking => *walking = shown,
        }
    }

    /// Whether the window has to hide the cursor and keep it in place now: it turns the view, or a control follows it.
    pub fn is_cursor_grabbed(&self) -> bool {
        !self.suspended && (!self.is_cursor_shown() || self.mouse.holds_cursor())
    }

    /// The height of the window in pixels, which the travel of dragged controls depends on.
    pub fn set_window_height(&mut self, pixels: f64) {
        self.mouse.window_height = if pixels.is_finite() { pixels.max(0.0) } else { 0.0 };
    }

    /// Whether a control of the cab is held by the mouse and follows it. The cursor is hidden meanwhile, and the view stands still.
    pub fn is_control_held(&self) -> bool {
        !self.suspended && self.mouse.holds_cursor() && (self.is_cursor_shown() || self.mouse.is_dragging())
    }

    /// Tells whether the next click or notch of the wheel of somebody on foot is for a control of the cab they stand in: they still drive
    /// and look at one.
    pub fn set_at_hand(&mut self, at_hand: bool) {
        self.at_hand = at_hand;
    }

    /// Whether a button of the mouse works the controls of a cab. Without the cursor it is for the control in the middle of the
    /// picture, unless the player gave it something else to do.
    fn is_clicking(&self, key: Key) -> bool {
        if self.context == Context::Walking {
            return self.at_hand;
        }
        self.context == Context::Driving
            && (self.is_cursor_shown()
                || self
                    .config
                    .keys(self.context)
                    .resolve(key, self.keyboard.modifiers())
                    .is_none())
    }

    /// A key or a mouse button went down or up. A key repeated by the system is one more press. Returns whether it means
    /// something, so that others need not look at it.
    pub fn key(&mut self, key: Key, pressed: bool) -> bool {
        let button = match key {
            Key::MouseLeft => Some((MouseButton::Left, 0)),
            Key::MouseRight => Some((MouseButton::Right, 1)),
            _ => None,
        };
        if let Some((button, index)) = button
            && let Some(clicked) = self.clicked.get_mut(index)
        {
            if !pressed && std::mem::take(clicked) {
                self.mouse.release(button, &mut self.events);
                return true;
            }
            if pressed && *clicked {
                return true;
            }
            if pressed && !self.suspended && self.is_clicking(key) {
                self.clicked[index] = true;
                self.mouse.press(button);
                return true;
            }
        }
        if !pressed {
            return self.keyboard.release(key, &mut self.events);
        }
        let map = (!self.suspended).then(|| self.config.keys(self.context));
        let before = self.events.len();
        let known = self.keyboard.press(map, key, &mut self.events);
        let toggle = InputEvent::new(PlayerAction::ToggleCursor, Phase::Press);
        if self.events.get(before..).is_some_and(|new| new.contains(&toggle)) {
            self.show_cursor(!self.is_cursor_shown());
        }
        known
    }

    /// The wheel turned by so many notches, away from the player being positive. A trackpad gives parts of notches.
    pub fn scroll(&mut self, notches: f64) {
        let key = match self.scroll.step(notches) {
            1 => Key::WheelUp,
            -1 => Key::WheelDown,
            _ => return,
        };
        self.key(key, true);
    }

    /// The wheel turned over a control of the cab, given by its label as for [`Self::picked`]. Returns whether it worked the control;
    /// if not, the notches are for [`Self::scroll`]. With Ctrl held the wheel isn't for the control.
    pub fn scroll_on(&mut self, notches: f64, label: &str, cab: &CabState) -> bool {
        let modifiers = self.keyboard.modifiers();
        let is_for_cab = self.context == Context::Driving || self.at_hand;
        let is_free = !self.suspended && is_for_cab && !self.mouse.holds_cursor();
        if !is_free || modifiers.ctrl || !self.config.mouse.wheel_on_controls {
            return false;
        }
        let Some(controls) = self.config.cab_control(label) else {
            return false;
        };
        let up = match self.scroll.step(notches) {
            1 => true,
            -1 => false,
            // a part of a notch
            _ => return true,
        };
        match wheel::notch(controls, up, cab) {
            Some(Notch::Set(command, value)) => {
                self.events.push(InputEvent::value(command, [value, 0.0]));
                self.events.push(InputEvent::new(command, Phase::Release));
            }
            Some(Notch::Press(command)) => {
                let command = command.fast().filter(|_| modifiers.shift).unwrap_or(command);
                self.events.push(InputEvent::new(command, Phase::Press));
                // the controllers of some vehicles spring back on a release, so they get none, as from the wheel in the original
                if wheel::steps_of(Command::MasterControllerSet).is_none_or(|steps| {
                    !steps.contains(&command) && !steps.iter().any(|step| step.fast() == Some(command))
                }) {
                    self.events.push(InputEvent::new(command, Phase::Release));
                }
            }
            None => {}
        }
        true
    }

    /// The mouse moved by so many pixels, right and down being positive.
    pub fn mouse_moved(&mut self, x: f64, y: f64) {
        if self.suspended || !x.is_finite() || !y.is_finite() {
            return;
        }
        let turns = if self.context == Context::Driving || self.clicked != [false; 2] {
            let is_dragged = self.mouse.is_dragging();
            self.mouse.motion(x, y, &mut self.events) || (!self.is_cursor_shown() && !is_dragged)
        } else {
            !self.is_cursor_shown()
        };
        if turns {
            let settings = &self.config.mouse;
            let y = if settings.invert_y { -y } else { y };
            let turn = [x * settings.sensitivity, y * settings.sensitivity];
            let action = match self.context {
                Context::Driving => Action::from(Command::ViewTurn),
                Context::Walking => PlayerAction::Look.into(),
            };
            self.events.push(InputEvent::value(action, turn));
        }
    }

    /// A click whose target the application has to find. Each is given once.
    pub fn take_pick_request(&mut self) -> Option<PickRequest> {
        self.mouse.take_question()
    }

    /// Answers a [`PickRequest`] with the label of the control under the cursor or, without one, in the middle of the picture, as the
    /// cab definition has it, or nothing.
    /// The answer may come some pictures later. A left click beside all controls comes out as [`PlayerAction::Use`], with a first value of
    /// 1 when Shift is held, and a second one of 1 to tell it from the key, which gets one up from the seat: with a camera outside of the cab it is for the things of the scenery.
    pub fn picked(&mut self, request: PickRequest, label: Option<&str>, cab: &CabState) {
        let controls = label.and_then(|label| self.config.cab_control(label));
        let [left, right] = self.clicked;
        let is_down = match request.button {
            MouseButton::Left => left,
            MouseButton::Right => right,
        };
        let shift = self.keyboard.modifiers().shift;
        let is_beside = label.is_none()
            && request.button == MouseButton::Left
            && self.context == Context::Driving
            && self.mouse.waits_for(request);
        self.mouse
            .picked(request, controls, is_down, shift, cab, &mut self.events);
        if is_beside {
            let click = InputEvent::value(PlayerAction::Use, [f64::from(u8::from(shift)), 1.0]);
            self.events.push(click);
            self.events
                .push(InputEvent::new(PlayerAction::Use, Phase::Release));
        }
    }

    /// What the player works with the mouse now, for a hint beside the cursor.
    pub fn active_control(&self) -> Option<Action> {
        self.mouse.active()
    }

    /// Time passed. `pads` are the devices connected now, from a [`crate::PadSource`]; `desk` is what a desk shows, nothing
    /// without a vehicle. Returns everything the player did since the last call, in order.
    pub fn poll(
        &mut self,
        tick: Tick,
        pads: &[PadState],
        cab: &CabState,
        desk: Option<&DeskState>,
    ) -> Vec<InputEvent> {
        self.poll_pads(tick, pads, cab);
        if !self.suspended {
            self.mouse.poll(tick.real_dt, &mut self.events);
            let mut directions = self.keyboard.directions();
            directions.extend(self.pads.values().flat_map(Pad::directions));
            self.movement.poll(
                self.context,
                &directions,
                self.keyboard.modifiers(),
                &mut self.events,
            );
        }
        if let Some(device) = &mut self.desk {
            let listening = !self.suspended && self.context == Context::Driving;
            let notice = device.poll(tick.real_dt, listening, desk, cab, &mut self.events);
            if notice.is_some() {
                self.notice = notice;
            }
        }
        if let Some(card) = &mut self.card {
            let listening = !self.suspended && self.context == Context::Driving;
            let notice = card.poll(listening, desk, cab, &mut self.events);
            if notice.is_some() {
                self.notice = notice;
            }
        }
        std::mem::take(&mut self.events)
    }

    fn poll_pads(&mut self, tick: Tick, states: &[PadState], cab: &CabState) {
        let nothing = PadMap::default();
        self.pads.retain(|id, pad| {
            let connected = states.iter().any(|state| state.id == *id);
            if !connected {
                pad.let_go(&mut self.events);
            }
            connected
        });
        for state in states {
            let config = PadConfig::for_device(&self.config.pads, &state.name).unwrap_or(&self.usual_pad);
            // read even while suspended, so that a button held all along isn't taken for a new press
            let map = if self.suspended {
                &nothing
            } else {
                config.map(self.context)
            };
            let pad = self.pads.entry(state.id).or_default();
            pad.poll(state, config, map, cab, tick, &mut self.events);
        }
    }

    /// Whether the desk answers.
    pub fn is_desk_connected(&self) -> bool {
        self.desk.as_ref().is_some_and(Desk::is_connected)
    }

    /// Whether the PoKeys55 card answers.
    pub fn is_card_connected(&self) -> bool {
        self.card.as_ref().is_some_and(CardDesk::is_connected)
    }

    /// What last happened to the connection to the desk, told once.
    pub fn take_desk_notice(&mut self) -> Option<DeskNotice> {
        self.notice.take()
    }

    /// The power a desk with a lever in percent asks for, 0 to 1 (`SetEimicAnalog` in the C++).
    pub fn desk_power(&self) -> Option<f64> {
        let serial = self.desk.as_ref().and_then(Desk::power);
        serial.or_else(|| self.card.as_ref().and_then(CardDesk::power))
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
