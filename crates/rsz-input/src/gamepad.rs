// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/gamepadinput.cpp
//! Gamepads and joysticks: buttons, sticks and levers to actions.

use crate::action::{Action, Context};
use crate::axis::{AxisSettings, Param, Scale};
use crate::cab::CabState;
use crate::event::{InputEvent, Phase, Repeater};
use crate::input::Tick;
use crate::keyboard::repeats;
use crate::movement::is_direction;
use std::collections::{BTreeMap, BTreeSet};

/// A button by number. A gamepad known by its layout has the numbers GLFW gives an Xbox pad, which the files of
/// MaSzyna use; any other device numbers its buttons as it likes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PadButton(pub u8);

/// An axis by number, the same way. On a known gamepad down and right are positive, and the triggers rest at -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PadAxis(pub u8);

/// The names of the buttons of a known gamepad, by number.
const BUTTON_NAMES: [&str; 15] = [
    "south",
    "east",
    "west",
    "north",
    "left_bumper",
    "right_bumper",
    "back",
    "start",
    "left_thumb",
    "right_thumb",
    "dpad_up",
    "dpad_right",
    "dpad_down",
    "dpad_left",
    "guide",
];

const AXIS_NAMES: [&str; 6] = [
    "left_x",
    "left_y",
    "right_x",
    "right_y",
    "left_trigger",
    "right_trigger",
];

impl PadButton {
    /// A on an Xbox pad.
    pub const SOUTH: Self = Self(0);
    /// B.
    pub const EAST: Self = Self(1);
    /// X.
    pub const WEST: Self = Self(2);
    /// Y.
    pub const NORTH: Self = Self(3);
    /// The upper left shoulder button.
    pub const LEFT_BUMPER: Self = Self(4);
    /// The upper right shoulder button.
    pub const RIGHT_BUMPER: Self = Self(5);
    /// The small button left of the middle.
    pub const BACK: Self = Self(6);
    /// The small button right of the middle.
    pub const START: Self = Self(7);
    /// Pressing the left stick.
    pub const LEFT_THUMB: Self = Self(8);
    /// Pressing the right stick.
    pub const RIGHT_THUMB: Self = Self(9);
    /// Up on the cross.
    pub const DPAD_UP: Self = Self(10);
    /// Right on the cross.
    pub const DPAD_RIGHT: Self = Self(11);
    /// Down on the cross.
    pub const DPAD_DOWN: Self = Self(12);
    /// Left on the cross.
    pub const DPAD_LEFT: Self = Self(13);
    /// The button with the sign of the maker. MaSzyna doesn't know it.
    pub const GUIDE: Self = Self(14);

    /// The name in binding files: the place on a known gamepad, otherwise `button17`.
    pub fn name(self) -> String {
        name(self.0, &BUTTON_NAMES, "button")
    }

    /// The button of a name; `button0` is another name of `south`.
    pub fn from_name(text: &str) -> Option<Self> {
        number(text, &BUTTON_NAMES, "button").map(Self)
    }
}

impl PadAxis {
    /// The left stick sideways.
    pub const LEFT_X: Self = Self(0);
    /// The left stick, down being positive.
    pub const LEFT_Y: Self = Self(1);
    /// The right stick sideways.
    pub const RIGHT_X: Self = Self(2);
    /// The right stick, down being positive.
    pub const RIGHT_Y: Self = Self(3);
    /// The left trigger.
    pub const LEFT_TRIGGER: Self = Self(4);
    /// The right trigger.
    pub const RIGHT_TRIGGER: Self = Self(5);

    /// The name in binding files: the place on a known gamepad, otherwise `axis17`.
    pub fn name(self) -> String {
        name(self.0, &AXIS_NAMES, "axis")
    }

    /// The axis of a name; `axis0` is another name of `left_x`.
    pub fn from_name(text: &str) -> Option<Self> {
        number(text, &AXIS_NAMES, "axis").map(Self)
    }
}

fn name(number: u8, names: &[&str], prefix: &str) -> String {
    let known = names.get(usize::from(number));
    known.map_or_else(|| format!("{prefix}{number}"), |name| (*name).to_owned())
}

fn number(text: &str, names: &[&str], prefix: &str) -> Option<u8> {
    if let Some(index) = names.iter().position(|name| *name == text) {
        return u8::try_from(index).ok();
    }
    let digits = text.strip_prefix(prefix)?;
    digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| digits.parse().ok())?
}

/// What a device reports at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadState {
    /// Stays the same while the device is connected.
    pub id: u32,
    /// As the device calls itself.
    pub name: String,
    /// The buttons held.
    pub buttons: BTreeSet<PadButton>,
    /// The readings of the axes.
    pub axes: BTreeMap<PadAxis, f64>,
}

/// Something that knows the gamepads connected, such as [`crate::GilrsPads`] or a test.
pub trait PadSource {
    /// The present state of every device connected.
    fn pads(&mut self) -> Vec<PadState>;
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonBinding {
    /// Gives an action.
    Action(Action),
    /// Gives the axes another meaning while it is held; see [`AxisLayer`].
    Mode,
}

/// The mode button which has to be held for a binding of an axis, or none for the meaning without any. While a mode button
/// is held, axes without a binding for it do nothing.
pub type AxisLayer = Option<PadButton>;

/// What an axis does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisBinding {
    /// Gives its position to an action.
    Value {
        /// The action which gets the position.
        action: Action,
        /// Which of its parameters.
        param: Param,
        /// Turns the position around for this action only.
        inverted: bool,
        /// The numbers sent at the lower and the upper end, instead of those the action usually takes.
        range: Option<[f64; 2]>,
    },
    /// Works like two keys: the farther from rest, the faster they repeat (`3state` in the C++).
    Pair {
        /// For right or down on a stick.
        positive: Option<Action>,
        /// For left or up on a stick.
        negative: Option<Action>,
    },
}

/// The meaning of the buttons and axes in one context.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadMap {
    /// What each button does.
    pub buttons: BTreeMap<PadButton, ButtonBinding>,
    /// What each axis does, by the mode button held.
    pub axes: BTreeMap<PadAxis, BTreeMap<AxisLayer, AxisBinding>>,
}

/// Whether a button, or a pair of directions of an axis, can give the action in the context.
pub(crate) fn works_as_key(action: Action, context: Context) -> bool {
    action.works_in(context) && action.takes_keys()
}

impl PadMap {
    /// The actions which can't work where they are bound.
    pub fn faults(&self, context: Context) -> Vec<Action> {
        let mut faults = Vec::new();
        for binding in self.buttons.values() {
            if let ButtonBinding::Action(action) = binding
                && !works_as_key(*action, context)
            {
                faults.push(*action);
            }
        }
        for binding in self.axes.values().flat_map(BTreeMap::values) {
            match binding {
                AxisBinding::Value { action, .. } => {
                    if !action.works_in(context) || !action.takes_axes() {
                        faults.push(*action);
                    }
                }
                AxisBinding::Pair { positive, negative } => {
                    let both = [*positive, *negative].into_iter().flatten();
                    faults.extend(both.filter(|a| !works_as_key(*a, context)));
                }
            }
        }
        faults
    }
}

/// The settings of a kind of device.
#[derive(Clone, Debug, PartialEq)]
pub struct PadConfig {
    /// A part of the name of the devices meant, in any case. Without it the settings are for all which have none of their own.
    pub device: Option<String>,
    /// How each axis is read. Those missing have [`AxisSettings::default`].
    pub axes: BTreeMap<PadAxis, AxisSettings>,
    /// At the controls.
    pub driving: PadMap,
    /// On foot.
    pub walking: PadMap,
}

impl Default for PadConfig {
    fn default() -> Self {
        let trigger = AxisSettings {
            calibration: crate::Calibration::TRIGGER,
            ..AxisSettings::default()
        };
        Self {
            device: None,
            axes: [
                (PadAxis::LEFT_TRIGGER, trigger.clone()),
                (PadAxis::RIGHT_TRIGGER, trigger),
            ]
            .into(),
            driving: crate::default_pad(Context::Driving),
            walking: crate::default_pad(Context::Walking),
        }
    }
}

impl PadConfig {
    /// The bindings of a context.
    pub fn map(&self, context: Context) -> &PadMap {
        match context {
            Context::Driving => &self.driving,
            Context::Walking => &self.walking,
        }
    }

    /// The settings for a device: the first which names it, otherwise the first which names none.
    pub fn for_device<'a>(configs: &'a [Self], name: &str) -> Option<&'a Self> {
        let name = name.to_lowercase();
        let named = |c: &&Self| {
            c.device
                .as_ref()
                .is_some_and(|d| name.contains(&d.to_lowercase()))
        };
        configs
            .iter()
            .find(named)
            .or_else(|| configs.iter().find(|c| c.device.is_none()))
    }
}

/// A pair of directions at work.
#[derive(Clone, Debug, Default)]
struct Pair {
    /// Fills up while the axis is away from rest, and gives a press each time it is full.
    charge: f64,
    active: Option<Action>,
}

/// The presses in a second an axis at its end gives.
const PAIR_RATE: f64 = 15.0;
/// Smaller changes of a lever are taken for noise.
const NOISE: f64 = 0.002;
/// The turn of the view in one sixtieth of a second with a stick at its end, in the units of the mouse.
const TURN_RATE: f64 = 10.0;

/// One device at work.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pad {
    /// The buttons held, with what each of them started.
    held: BTreeMap<PadButton, Option<Action>>,
    mode: AxisLayer,
    pairs: BTreeMap<PadAxis, Pair>,
    values: BTreeMap<Action, [f64; 2]>,
    repeater: Repeater,
}

impl Pad {
    /// The directions of movement held.
    pub(crate) fn directions(&self) -> impl Iterator<Item = Action> + '_ {
        let buttons = self.held.values().flatten();
        let axes = self.pairs.values().filter_map(|p| p.active.as_ref());
        buttons.chain(axes).copied().filter(|a| is_direction(*a))
    }

    pub(crate) fn poll(
        &mut self,
        state: &PadState,
        config: &PadConfig,
        map: &PadMap,
        cab: &CabState,
        tick: Tick,
        out: &mut Vec<InputEvent>,
    ) {
        self.poll_buttons(state, map, tick, out);
        self.poll_axes(state, config, map, cab, tick, out);
    }

    fn poll_buttons(&mut self, state: &PadState, map: &PadMap, tick: Tick, out: &mut Vec<InputEvent>) {
        let gone: Vec<_> = self
            .held
            .keys()
            .filter(|b| !state.buttons.contains(b))
            .copied()
            .collect();
        for button in gone {
            if let Some(action) = self.held.remove(&button).flatten() {
                push(action, Phase::Release, out);
            }
            if self.mode == Some(button) {
                self.set_mode(None, out);
            }
        }
        for button in &state.buttons {
            if self.held.contains_key(button) {
                continue;
            }
            let action = match map.buttons.get(button) {
                Some(ButtonBinding::Action(action)) => Some(*action),
                Some(ButtonBinding::Mode) => {
                    self.set_mode(Some(*button), out);
                    None
                }
                None => None,
            };
            if let Some(action) = action {
                push(action, Phase::Press, out);
                self.repeater.restart();
            }
            self.held.insert(*button, action);
        }
        // the C++ sends a repeat for every picture drawn, which makes the speed depend on the computer
        for _ in 0..self.repeater.advance(tick.real_dt, 1.0) {
            let repeated = self.held.values().flatten().filter(|a| repeats(**a));
            out.extend(repeated.map(|a| InputEvent::new(*a, Phase::Repeat)));
        }
    }

    /// Changes the mode, ending what the axes did in the old one. The C++ forgets to, and the brake goes on moving.
    fn set_mode(&mut self, mode: AxisLayer, out: &mut Vec<InputEvent>) {
        self.mode = mode;
        self.end_pairs(out);
        // a lever which means something else now acts when it is moved, not at once
        self.values.retain(|action, _| Scale::of(*action).is_centered());
    }

    fn end_pairs(&mut self, out: &mut Vec<InputEvent>) {
        for pair in std::mem::take(&mut self.pairs).into_values() {
            if let Some(action) = pair.active {
                push(action, Phase::Release, out);
            }
        }
    }

    fn poll_axes(
        &mut self,
        state: &PadState,
        config: &PadConfig,
        map: &PadMap,
        cab: &CabState,
        tick: Tick,
        out: &mut Vec<InputEvent>,
    ) {
        // two axes can give the two parameters of one action, so they are put together first
        let mut values: BTreeMap<Action, [f64; 2]> = BTreeMap::new();
        let default = AxisSettings::default();
        for (axis, raw) in &state.axes {
            let Some(binding) = map.axes.get(axis).and_then(|layers| layers.get(&self.mode)) else {
                continue;
            };
            let settings = config.axes.get(axis).unwrap_or(&default);
            let deflection = settings.apply(*raw);
            match binding {
                AxisBinding::Pair { positive, negative } => {
                    let action = if deflection > 0.0 {
                        *positive
                    } else if deflection < 0.0 {
                        *negative
                    } else {
                        None
                    };
                    self.pairs
                        .entry(*axis)
                        .or_default()
                        .poll(action, deflection.abs(), tick.dt, out);
                }
                AxisBinding::Value {
                    action,
                    param,
                    inverted,
                    range,
                } => {
                    let deflection = if *inverted { -deflection } else { deflection };
                    let scale = Scale::of(*action);
                    let side = Side::of(settings, *inverted);
                    let value = match range {
                        Some([low, high]) => low + (high - low) * side.fraction(deflection),
                        None => scaled(scale, deflection, side, cab, tick),
                    };
                    let params = values.entry(*action).or_default();
                    if let Some(slot) = params.get_mut(param.index()) {
                        *slot = value;
                    }
                }
            }
        }
        // a movement which has no axis any more, since the mode changed, ends
        for action in self.values.keys().filter(|a| Scale::of(**a).is_centered()) {
            values.entry(*action).or_default();
        }
        for (action, value) in &values {
            let last = self.values.get(action);
            let send = if Scale::of(*action).is_centered() {
                *value != [0.0; 2] || last.is_some_and(|l| *l != [0.0; 2])
            } else {
                // The first reading only tells where the lever is. The C++ sends it at every poll, so a connected pad holds
                // the brake where its stick rests.
                last.is_some_and(|l| l.iter().zip(value).any(|(a, b)| (a - b).abs() >= NOISE))
            };
            if send {
                out.push(InputEvent::value(*action, *value));
            }
            if send || last.is_none() {
                self.values.insert(*action, *value);
            }
        }
    }

    /// Ends everything the device started. What is still held means nothing until it is pressed anew.
    pub(crate) fn let_go(&mut self, out: &mut Vec<InputEvent>) {
        for action in self.held.values_mut().filter_map(Option::take) {
            push(action, Phase::Release, out);
        }
        self.end_pairs(out);
        for (action, value) in std::mem::take(&mut self.values) {
            if Scale::of(action).is_centered() && value != [0.0; 2] {
                out.push(InputEvent::value(action, [0.0; 2]));
            }
        }
        self.mode = None;
    }
}

impl Pair {
    fn poll(&mut self, action: Option<Action>, deflection: f64, dt: f64, out: &mut Vec<InputEvent>) {
        if self.active != action {
            if let Some(ended) = self.active.take() {
                push(ended, Phase::Release, out);
            }
            self.charge = 0.0;
        }
        let Some(action) = action else {
            return;
        };
        if self.active.is_none() {
            // The first step comes at once; the C++ waits for the charge, which feels slow near the rest.
            push(action, Phase::Press, out);
            self.active = Some(action);
            return;
        }
        if !repeats(action) {
            return;
        }
        self.charge += deflection * dt.clamp(0.0, 1.0) * PAIR_RATE;
        while self.charge > 1.0 {
            self.charge -= 1.0;
            out.push(InputEvent::new(action, Phase::Repeat));
        }
    }
}

fn push(action: Action, phase: Phase, out: &mut Vec<InputEvent>) {
    if !is_direction(action) {
        out.push(InputEvent::new(action, phase));
    }
}

/// Which way an axis goes from its rest.
#[derive(Clone, Copy, Debug)]
enum Side {
    Both,
    Up,
    Down,
}

impl Side {
    fn of(settings: &AxisSettings, inverted: bool) -> Self {
        let calibration = &settings.calibration;
        if !calibration.is_one_sided() {
            return Side::Both;
        }
        let rests_at_top = calibration.center == calibration.max;
        if rests_at_top != (settings.inverted != inverted) {
            Side::Down
        } else {
            Side::Up
        }
    }

    /// A deflection as a part of the whole travel, 0 to 1.
    fn fraction(self, deflection: f64) -> f64 {
        match self {
            Side::Both => deflection * 0.5 + 0.5,
            Side::Up => deflection,
            Side::Down => 1.0 + deflection,
        }
    }
}

fn scaled(scale: Scale, deflection: f64, side: Side, cab: &CabState, tick: Tick) -> f64 {
    let position = |last: f64| (side.fraction(deflection) * last).round();
    match scale {
        Scale::Movement => deflection,
        Scale::Turn => deflection * TURN_RATE * tick.real_dt * 60.0,
        Scale::Fraction => side.fraction(deflection),
        // the C++ gives them 0 to 1 as well, though they take the number of a position
        Scale::MasterPosition => position(cab.power().1),
        Scale::SecondPosition => position(f64::from(cab.second_positions)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::PlayerAction as P;
    use crate::command::Command as C;

    struct Fixture {
        pad: Pad,
        state: PadState,
        config: PadConfig,
        cab: CabState,
        context: Context,
    }

    impl Fixture {
        fn new(context: Context) -> Self {
            Self {
                pad: Pad::default(),
                state: PadState::default(),
                config: PadConfig::default(),
                cab: CabState {
                    master_positions: 8,
                    ..CabState::default()
                },
                context,
            }
        }

        fn bind(&mut self, axis: PadAxis, action: C) {
            let binding = AxisBinding::Value {
                action: action.into(),
                param: Param::First,
                inverted: false,
                range: None,
            };
            self.config.driving.axes.insert(axis, [(None, binding)].into());
        }

        fn poll(&mut self) -> Vec<InputEvent> {
            let mut out = Vec::new();
            let tick = Tick {
                dt: 0.02,
                real_dt: 0.02,
            };
            self.pad.poll(
                &self.state,
                &self.config,
                self.config.map(self.context),
                &self.cab,
                tick,
                &mut out,
            );
            out
        }

        fn polls(&mut self, count: usize) -> Vec<InputEvent> {
            (0..count).flat_map(|_| self.poll()).collect()
        }
    }

    use Phase::{Press, Release, Repeat};

    #[test]
    fn names_lead_back() {
        for number in 0..=255 {
            assert_eq!(
                PadButton::from_name(&PadButton(number).name()),
                Some(PadButton(number))
            );
            assert_eq!(PadAxis::from_name(&PadAxis(number).name()), Some(PadAxis(number)));
        }
        assert_eq!(PadButton::from_name("button9"), Some(PadButton::RIGHT_THUMB));
        for bad in ["button", "button256", "button+1", "axis1", ""] {
            assert_eq!(PadButton::from_name(bad), None);
        }
    }

    #[test]
    fn buttons_press_repeat_and_release() {
        let mut f = Fixture::new(Context::Driving);
        f.state.buttons = [PadButton::DPAD_UP, PadButton::SOUTH].into();
        let first = f.poll();
        assert_eq!(first[0], InputEvent::new(C::AlerterAcknowledge, Press));
        assert_eq!(first[1], InputEvent::new(C::MasterControllerIncrease, Press));
        let repeats = f.polls(50);
        let up = InputEvent::new(C::MasterControllerIncrease, Repeat);
        assert!((8..=10).contains(&repeats.iter().filter(|e| **e == up).count()));
        f.state.buttons.clear();
        let phases: Vec<_> = f.poll().iter().map(|e| e.phase).collect();
        assert_eq!(phases, [Release, Release]);
    }

    #[test]
    fn a_stick_moves_the_camera_and_stops_it() {
        let mut f = Fixture::new(Context::Driving);
        f.state.axes = [(PadAxis::LEFT_X, 1.0), (PadAxis::LEFT_Y, -0.575)].into();
        let [event] = f.poll()[..] else { panic!() };
        assert_eq!(event.action, C::MoveHorizontal.into());
        assert!(
            (event.value[0] - 1.0).abs() < 1e-9 && (event.value[1] - 0.5).abs() < 1e-9,
            "{event:?}"
        );
        f.state.axes = [(PadAxis::LEFT_X, 0.1), (PadAxis::LEFT_Y, 0.0)].into();
        let stop = InputEvent::value(C::MoveHorizontal, [0.0; 2]);
        assert_eq!(f.polls(3), [stop]);
    }

    #[test]
    fn the_view_turns_with_time_and_not_with_pictures() {
        let mut f = Fixture::new(Context::Walking);
        f.state.axes = [(PadAxis::RIGHT_X, 1.0)].into();
        let turned: f64 = f.polls(50).iter().map(|e| e.value[0]).sum();
        assert!((turned - 600.0).abs() < 1e-6, "{turned}");
    }

    #[test]
    fn a_mode_button_turns_the_stick_into_a_brake_handle() {
        let mut f = Fixture::new(Context::Driving);
        f.state.axes = [(PadAxis::LEFT_Y, 1.0)].into();
        f.poll();
        f.state.buttons.insert(PadButton::LEFT_BUMPER);
        let events = f.poll();
        // the camera stops and the brake goes on
        assert!(
            events.contains(&InputEvent::new(C::TrainBrakeIncrease, Press)),
            "{events:?}"
        );
        assert!(
            events.contains(&InputEvent::value(C::MoveHorizontal, [0.0; 2])),
            "{events:?}"
        );
        // the simulation repeats the brake by itself
        assert_eq!(f.polls(20), []);
        f.state.axes.insert(PadAxis::LEFT_Y, -1.0);
        let turned = [
            InputEvent::new(C::TrainBrakeIncrease, Release),
            InputEvent::new(C::TrainBrakeDecrease, Press),
        ];
        assert_eq!(f.poll(), turned);
        // letting go of the button first ends it as well
        f.state.buttons.clear();
        assert_eq!(f.poll()[0], InputEvent::new(C::TrainBrakeDecrease, Release));
    }

    #[test]
    fn a_pair_steps_faster_the_farther_it_is_pushed() {
        let mut f = Fixture::new(Context::Driving);
        let pair = AxisBinding::Pair {
            positive: None,
            negative: Some(C::MasterControllerIncrease.into()),
        };
        f.config
            .driving
            .axes
            .insert(PadAxis::LEFT_Y, [(None, pair)].into());
        f.state.axes = [(PadAxis::LEFT_Y, -1.0)].into();
        let full = f.polls(50).len();
        f.state.axes = [(PadAxis::LEFT_Y, -0.575)].into();
        let half = f.polls(50).len();
        assert!(
            (14..=16).contains(&full) && (6..=8).contains(&half),
            "{full} {half}"
        );
        f.state.axes = [(PadAxis::LEFT_Y, 1.0)].into();
        assert_eq!(f.poll(), [InputEvent::new(C::MasterControllerIncrease, Release)]);
    }

    #[test]
    fn a_lever_acts_when_it_moves() {
        let mut f = Fixture::new(Context::Driving);
        f.bind(PadAxis(7), C::TrainBrakeSet);
        f.config.axes.insert(
            PadAxis(7),
            AxisSettings {
                dead_zone: 0.0,
                ..AxisSettings::default()
            },
        );
        f.state.axes = [(PadAxis(7), -1.0)].into();
        assert_eq!(f.polls(2), []);
        f.state.axes = [(PadAxis(7), 0.5)].into();
        assert_eq!(f.polls(2), [InputEvent::value(C::TrainBrakeSet, [0.75, 0.0])]);
        f.state.axes = [(PadAxis(7), 0.5005)].into();
        assert_eq!(f.poll(), []);
    }

    #[test]
    fn a_pedal_uses_its_whole_travel() {
        let mut f = Fixture::new(Context::Driving);
        f.bind(PadAxis::RIGHT_TRIGGER, C::MasterControllerSet);
        f.state.axes = [(PadAxis::RIGHT_TRIGGER, -1.0)].into();
        f.poll();
        f.state.axes = [(PadAxis::RIGHT_TRIGGER, 1.0)].into();
        assert_eq!(f.poll(), [InputEvent::value(C::MasterControllerSet, [8.0, 0.0])]);
        // turned around, it starts at the top
        f.config.axes.get_mut(&PadAxis::RIGHT_TRIGGER).unwrap().inverted = true;
        assert_eq!(f.poll(), [InputEvent::value(C::MasterControllerSet, [0.0, 0.0])]);
        f.state.axes = [(PadAxis::RIGHT_TRIGGER, -1.0)].into();
        assert_eq!(f.poll(), [InputEvent::value(C::MasterControllerSet, [8.0, 0.0])]);
    }

    #[test]
    fn letting_go_ends_everything_once() {
        let mut f = Fixture::new(Context::Walking);
        f.state.buttons = [PadButton::LEFT_THUMB].into();
        f.state.axes = [(PadAxis::LEFT_X, 1.0)].into();
        f.poll();
        let mut out = Vec::new();
        f.pad.let_go(&mut out);
        assert_eq!(
            out,
            [
                InputEvent::new(P::Run, Release),
                InputEvent::value(P::Walk, [0.0; 2])
            ]
        );
        f.state.axes.clear();
        assert_eq!(f.poll(), []);
    }

    #[test]
    fn settings_are_found_by_the_name_of_the_device() {
        let named = PadConfig {
            device: Some("Xbox".into()),
            ..PadConfig::default()
        };
        let configs = [PadConfig::default(), named];
        let find = |name| PadConfig::for_device(&configs, name).and_then(|c| c.device.as_deref());
        assert_eq!(find("Controller (XBOX 360)"), Some("Xbox"));
        assert_eq!(find("Joystick"), None);
        assert!(PadConfig::for_device(&configs[1..], "Joystick").is_none());
    }
}
