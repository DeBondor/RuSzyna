// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/drivermouseinput.cpp
//! The mouse on the controls of a cab: clicking, holding and dragging them.

use crate::action::Action;
use crate::cab::CabState;
use crate::command::{Command, Response};
use crate::detent::MouseDetent;
use crate::drag::Drag;
use crate::event::{InputEvent, Phase, Repeater};
use crate::keyboard::repeats;

/// The buttons which work the controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Presses, holds and drags controls.
    Left,
    /// Turns some controls back, and turns the view beside them.
    Right,
}

/// A question to the application: which control is under the cursor? Answer it with [`crate::Input::picked`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickRequest {
    /// The button which went down.
    pub button: MouseButton,
    id: u32,
}

/// The travel of a slider as a fraction of the height of the window.
const SLIDER_SIZE: f64 = 0.6;

#[derive(Clone, Copy, Debug)]
enum Handle {
    /// Any position from 0 to 1.
    Smooth {
        inverted: bool,
        detent: Option<MouseDetent>,
    },
    /// Whole positions from 0 to the number given.
    Notched { last: f64, inverted: bool },
    /// A universal control and its number.
    Universal { index: u8, drag: Drag },
    /// The handle or the knob of a wiper.
    Wiper(Drag),
}

/// A control following the moves of the hidden cursor.
#[derive(Clone, Copy, Debug)]
struct Slider {
    command: Command,
    handle: Handle,
    /// How far the cursor is from the lower end of the travel, as a fraction of the travel.
    cursor: f64,
    value: f64,
}

impl Slider {
    /// The slider of a command, at the position the control is in. Nothing for commands without one.
    fn new(command: Command, cab: &CabState) -> Option<Self> {
        let (value, handle) = match command {
            // the upper half of the travel is power, the lower one is braking
            Command::JointControllerSet => {
                let (position, last) = cab.power();
                let power = if last > 0.0 { position / last } else { 0.0 };
                (0.5 + 0.5 * power - 0.5 * cab.independent_brake, smooth(false))
            }
            Command::MasterControllerSet => {
                let (position, last) = cab.power();
                (
                    position,
                    Handle::Notched {
                        last,
                        inverted: false,
                    },
                )
            }
            Command::SecondControllerSet => {
                let last = f64::from(cab.second_positions);
                (
                    f64::from(cab.second_position),
                    Handle::Notched { last, inverted: true },
                )
            }
            Command::TrainBrakeSet => (cab.train_brake, smooth(true)),
            Command::IndependentBrakeSet => {
                let position = cab.independent_brake;
                let detent = cab.independent_brake_is_knorr.then(|| MouseDetent::new(position));
                (
                    position,
                    Handle::Smooth {
                        inverted: true,
                        detent,
                    },
                )
            }
            // The C++ has no slider for it, and a click there sets the brake to 0.
            Command::DynamicBrakeControllerSet => (cab.dynamic_brake, smooth(false)),
            _ => return None,
        };
        let cursor = match handle {
            Handle::Smooth { inverted: true, .. } => 1.0 - value,
            Handle::Notched { last, .. } if last <= 0.0 => 0.0,
            Handle::Notched { last, inverted } => {
                ((if inverted { last - value } else { value }) + 0.5) / last
            }
            _ => value,
        };
        Some(Self {
            command,
            handle,
            cursor,
            value,
        })
    }

    fn universal(index: u8, command: Command, drag: Drag) -> Self {
        Self {
            command,
            handle: Handle::Universal { index, drag },
            cursor: 0.0,
            value: drag.position,
        }
    }

    fn of_wiper(command: Command, drag: Drag) -> Self {
        Self {
            command,
            handle: Handle::Wiper(drag),
            cursor: 0.0,
            value: drag.position,
        }
    }

    /// Follows a move of the cursor. Returns whether the value changed.
    fn move_by(&mut self, x: f64, y: f64, size: f64) -> bool {
        // The C++ lets the hidden cursor run far beyond the end of the travel, from where it first has to come back.
        let step = if size > 0.0 { -y / size } else { 0.0 };
        let value = match &mut self.handle {
            Handle::Universal { drag, .. } | Handle::Wiper(drag) => {
                drag.move_by(x, y, size);
                drag.position
            }
            Handle::Smooth { inverted, detent } => {
                self.cursor = (self.cursor + step).clamp(0.0, 1.0);
                let value = if *inverted { 1.0 - self.cursor } else { self.cursor };
                detent.as_mut().map_or(value, |d| d.move_to(value))
            }
            Handle::Notched { last, .. } if *last <= 0.0 => 0.0,
            Handle::Notched { last, inverted } => {
                self.cursor = (self.cursor + step).clamp(0.0, 1.0 + 0.5 / *last);
                let value = (self.cursor * *last).floor().min(*last);
                if *inverted { *last - value } else { value }
            }
        };
        let changed = value != self.value;
        self.value = value;
        changed
    }
}

fn smooth(inverted: bool) -> Handle {
    Handle::Smooth {
        inverted,
        detent: None,
    }
}

/// The state of the mouse while it shows a cursor over the cab.
#[derive(Clone, Debug, Default)]
pub(crate) struct CabMouse {
    /// The height of the window, which the travel of the sliders depends on.
    pub(crate) window_height: f64,
    /// Moves of the cursor since the start, only good for differences.
    cursor: [f64; 2],
    left: Option<Action>,
    right: Option<Action>,
    slider: Option<Slider>,
    panning: bool,
    /// Where the cursor was when a control was pressed whose repeats come the faster the farther it moves.
    origin: Option<[f64; 2]>,
    question: Option<PickRequest>,
    asked: bool,
    next_id: u32,
    pub(crate) repeater: Repeater,
}

impl CabMouse {
    fn slot(&mut self, button: MouseButton) -> &mut Option<Action> {
        match button {
            MouseButton::Left => &mut self.left,
            MouseButton::Right => &mut self.right,
        }
    }

    /// Whether the cursor has to be hidden and held, because a control or the view follows it.
    pub(crate) fn holds_cursor(&self) -> bool {
        self.slider.is_some() || self.panning
    }

    /// Whether a control follows the mouse.
    pub(crate) fn is_dragging(&self) -> bool {
        self.slider.is_some()
    }

    /// The control the player works with the mouse now, for showing a hint.
    pub(crate) fn active(&self) -> Option<Action> {
        self.slider.map(|s| s.command.into()).or(self.left).or(self.right)
    }

    /// The question not yet handed to the application.
    pub(crate) fn take_question(&mut self) -> Option<PickRequest> {
        if std::mem::replace(&mut self.asked, true) {
            return None;
        }
        self.question
    }

    /// The mouse moved by so many pixels, `y` downwards. Returns whether the view has to turn by them.
    pub(crate) fn motion(&mut self, x: f64, y: f64, out: &mut Vec<InputEvent>) -> bool {
        let size = self.window_height * SLIDER_SIZE;
        if let Some(slider) = &mut self.slider
            && slider.move_by(x, y, size)
        {
            out.push(InputEvent::value(slider.command, [slider.value, 0.0]));
        }
        if !self.panning {
            self.cursor = [self.cursor[0] + x, self.cursor[1] + y];
        }
        self.panning
    }

    /// A button went down: what it does depends on what is under the cursor.
    pub(crate) fn press(&mut self, button: MouseButton) {
        self.next_id = self.next_id.wrapping_add(1);
        self.question = Some(PickRequest {
            button,
            id: self.next_id,
        });
        self.asked = false;
    }

    /// A button went up.
    pub(crate) fn release(&mut self, button: MouseButton, out: &mut Vec<InputEvent>) {
        self.origin = None;
        if let Some(action) = self.slot(button).take() {
            out.push(InputEvent::new(action, Phase::Release));
            return;
        }
        if button == MouseButton::Right {
            self.panning = false;
        }
        if button == MouseButton::Left
            && let Some(slider) = self.slider.take()
        {
            match slider.handle {
                Handle::Universal { index, drag } if drag.is_click() => toggle(index, out),
                _ => out.push(InputEvent::new(slider.command, Phase::Release)),
            }
        }
    }

    /// Whether the answer to this question is still waited for.
    pub(crate) fn waits_for(&self, request: PickRequest) -> bool {
        self.question == Some(request)
    }

    /// The application found out what is under the cursor. `controls` are the commands of the control for the left and the
    /// right button. `is_down` tells whether the button is still held.
    pub(crate) fn picked(
        &mut self,
        request: PickRequest,
        controls: Option<[Option<Command>; 2]>,
        is_down: bool,
        shift: bool,
        cab: &CabState,
        out: &mut Vec<InputEvent>,
    ) {
        if self.question != Some(request) {
            // an answer to a click long gone
            return;
        }
        self.question = None;
        let [left, right] = controls.unwrap_or_default();
        let command = match request.button {
            MouseButton::Left => left,
            MouseButton::Right => right,
        };
        let Some(command) = command else {
            // the right button beside the controls turns the view
            self.panning |= is_down && request.button == MouseButton::Right;
            return;
        };
        let command = if shift {
            command.fast().unwrap_or(command)
        } else {
            command
        };

        if request.button == MouseButton::Left
            && let Some(index) = command.universal_index()
            && let Some(universal) = cab.universals.get(usize::from(index))
            && universal.drag != crate::drag::DragDirection::None
            && let Some((_, set)) = Command::universal(index)
        {
            if is_down {
                let drag = Drag::new(universal.drag, universal.position);
                self.slider = Some(Slider::universal(index, set, drag));
            } else {
                toggle(index, out);
            }
            return;
        }
        if request.button == MouseButton::Left
            && let Some((control, set)) = cab.of_wiper(command)
            && control.drag != crate::drag::DragDirection::None
        {
            // a click alone does nothing: there is nothing to toggle
            self.slider = is_down.then(|| Slider::of_wiper(set, Drag::new(control.drag, control.position)));
            return;
        }
        if command.info().response == Response::Value {
            // a handle does nothing until it is moved
            self.slider = if is_down { Slider::new(command, cab) } else { None };
            return;
        }
        if has_varying_rate(command) {
            self.origin = Some(self.cursor);
        }
        let action = Action::from(command);
        out.push(InputEvent::new(action, Phase::Press));
        if is_down {
            *self.slot(request.button) = Some(action);
        } else {
            out.push(InputEvent::new(action, Phase::Release));
        }
        self.repeater.restart();
    }

    /// Time passed: repeats the controls held.
    pub(crate) fn poll(&mut self, real_dt: f64, out: &mut Vec<InputEvent>) {
        let rate = self.origin.map_or(1.0, |[x, y]| {
            let distance = (self.cursor[0] - x).hypot(self.cursor[1] - y);
            (2.0 * distance / self.window_height.max(1.0)).max(0.15)
        });
        let held = [self.left, self.right]
            .into_iter()
            .flatten()
            .filter(|a| repeats(*a));
        let held: Vec<Action> = held.collect();
        for _ in 0..self.repeater.advance(real_dt, rate) {
            out.extend(held.iter().map(|a| InputEvent::new(*a, Phase::Repeat)));
        }
    }

    /// Ends everything, without clicking what was being dragged.
    pub(crate) fn let_go(&mut self, out: &mut Vec<InputEvent>) {
        let held = [
            self.left.take(),
            self.right.take(),
            self.slider.take().map(|s| s.command.into()),
        ];
        out.extend(
            held.into_iter()
                .flatten()
                .map(|a| InputEvent::new(a, Phase::Release)),
        );
        self.panning = false;
        self.origin = None;
        self.question = None;
    }
}

fn toggle(index: u8, out: &mut Vec<InputEvent>) {
    if let Some((toggle, _)) = Command::universal(index) {
        out.push(InputEvent::new(toggle, Phase::Press));
        out.push(InputEvent::new(toggle, Phase::Release));
    }
}

/// The controls which move the faster the farther the cursor is from where it was when they were pressed.
fn has_varying_rate(command: Command) -> bool {
    use Command as C;
    matches!(
        command,
        C::MasterControllerIncrease
            | C::MasterControllerDecrease
            | C::SecondControllerIncrease
            | C::SecondControllerDecrease
            | C::TrainBrakeIncrease
            | C::TrainBrakeDecrease
            | C::IndependentBrakeIncrease
            | C::IndependentBrakeDecrease
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cab::UniversalControl;
    use crate::cab_controls::cab_control;
    use crate::drag::DragDirection;

    struct Fixture {
        mouse: CabMouse,
        cab: CabState,
        out: Vec<InputEvent>,
    }

    impl Fixture {
        /// A window 1000 pixels high, so sliders travel 600.
        fn new() -> Self {
            Self {
                mouse: CabMouse {
                    window_height: 1000.0,
                    ..CabMouse::default()
                },
                cab: CabState {
                    master_position: 3,
                    master_positions: 6,
                    second_position: 1,
                    second_positions: 4,
                    train_brake: 0.25,
                    universals: vec![UniversalControl::default(); 30],
                    ..CabState::default()
                },
                out: Vec::new(),
            }
        }

        fn click(&mut self, label: &str, button: MouseButton, shift: bool, is_down: bool) {
            self.mouse.press(button);
            let request = self.mouse.take_question().unwrap();
            assert_eq!(self.mouse.take_question(), None);
            let controls = cab_control(label);
            self.mouse
                .picked(request, controls, is_down, shift, &self.cab, &mut self.out);
        }

        fn events(&mut self) -> Vec<(Command, Phase, f64)> {
            let events = std::mem::take(&mut self.out);
            events
                .iter()
                .map(|e| (e.command().unwrap(), e.phase, e.value[0]))
                .collect()
        }
    }

    use Command as C;
    use MouseButton::{Left, Right};
    use Phase::{Press, Release, Repeat};

    #[test]
    fn a_button_is_pressed_and_released() {
        let mut f = Fixture::new();
        f.click("security_reset_bt:", Left, false, true);
        assert_eq!(f.events(), [(C::AlerterAcknowledge, Press, 0.0)]);
        assert_eq!(f.mouse.active(), Some(C::AlerterAcknowledge.into()));
        f.mouse.release(Left, &mut f.out);
        assert_eq!(f.events(), [(C::AlerterAcknowledge, Release, 0.0)]);
    }

    #[test]
    fn a_click_shorter_than_the_search_for_the_control_still_counts() {
        let mut f = Fixture::new();
        f.click("horn_bt:", Right, false, false);
        assert_eq!(
            f.events(),
            [
                (C::HornLowActivate, Press, 0.0),
                (C::HornLowActivate, Release, 0.0)
            ]
        );
        assert_eq!(f.mouse.active(), None);
    }

    #[test]
    fn a_late_answer_is_ignored() {
        let mut f = Fixture::new();
        f.mouse.press(Left);
        let old = f.mouse.take_question().unwrap();
        f.mouse.press(Left);
        f.mouse
            .picked(old, cab_control("battery_sw:"), true, false, &f.cab, &mut f.out);
        assert_eq!(f.events(), []);
    }

    #[test]
    fn the_right_button_beside_the_controls_turns_the_view() {
        let mut f = Fixture::new();
        assert!(!f.mouse.motion(5.0, 5.0, &mut f.out));
        f.click("", Right, false, true);
        assert!(f.mouse.holds_cursor() && f.mouse.motion(5.0, 5.0, &mut f.out));
        f.mouse.release(Right, &mut f.out);
        assert!(!f.mouse.motion(5.0, 5.0, &mut f.out));
        assert_eq!(f.events(), []);
    }

    #[test]
    fn the_master_controller_moves_by_notches() {
        let mut f = Fixture::new();
        f.click("mainctrl:", Left, false, true);
        // 100 pixels a notch, and the cursor starts in the middle of one
        for y in [-49.0, -2.0, -100.0, -1000.0, 40.0, 20.0] {
            f.mouse.motion(0.0, y, &mut f.out);
        }
        let positions: Vec<_> = f.events().iter().map(|e| e.2).collect();
        assert_eq!(positions, [4.0, 5.0, 6.0, 5.0]);
        f.mouse.release(Left, &mut f.out);
        assert_eq!(f.events(), [(C::MasterControllerSet, Release, 0.0)]);
    }

    #[test]
    fn coupled_controllers_are_one_slider() {
        let mut f = Fixture::new();
        f.cab.coupled_controllers = true;
        f.click("mainctrl:", Left, false, true);
        f.mouse.motion(0.0, -60.0, &mut f.out);
        assert_eq!(f.events(), [(C::MasterControllerSet, Press, 5.0)]);
    }

    #[test]
    fn the_second_controller_and_the_brakes_work_upside_down() {
        let mut f = Fixture::new();
        f.click("scndctrl:", Left, false, true);
        f.mouse.motion(0.0, 150.0, &mut f.out);
        assert_eq!(f.events(), [(C::SecondControllerSet, Press, 2.0)]);
        f.mouse.release(Left, &mut f.out);
        f.events();
        f.click("brakectrl:", Left, false, true);
        f.mouse.motion(0.0, 150.0, &mut f.out);
        assert_eq!(f.events(), [(C::TrainBrakeSet, Press, 0.5)]);
    }

    #[test]
    fn the_joint_controller_joins_power_and_brake() {
        let mut f = Fixture::new();
        f.click("jointctrl:", Left, false, true);
        f.mouse.motion(0.0, 150.0, &mut f.out);
        assert_eq!(f.events(), [(C::JointControllerSet, Press, 0.5)]);
    }

    #[test]
    fn a_knorr_handle_stops_at_lap() {
        let mut f = Fixture::new();
        f.cab.independent_brake_is_knorr = true;
        f.click("localbrake:", Left, false, true);
        f.mouse.motion(0.0, 500.0, &mut f.out);
        assert_eq!(f.events(), [(C::IndependentBrakeSet, Press, crate::LAP_POSITION)]);
    }

    #[test]
    fn a_vehicle_without_a_controller_has_nothing_to_drag() {
        let mut f = Fixture::new();
        f.cab = CabState::default();
        for label in ["mainctrl:", "scndctrl:", "jointctrl:"] {
            f.click(label, Left, false, true);
            f.mouse.motion(0.0, 10.0, &mut f.out);
            f.mouse.release(Left, &mut f.out);
        }
        assert!(f.events().iter().all(|e| e.2.is_finite()));
    }

    #[test]
    fn repeats_come_faster_the_farther_the_cursor() {
        let mut f = Fixture::new();
        f.click("shuntmodepower:", Left, false, true);
        let count = |f: &mut Fixture| {
            f.events();
            for _ in 0..300 {
                f.mouse.poll(0.01, &mut f.out);
            }
            f.events().iter().filter(|e| e.1 == Repeat).count()
        };
        let near = count(&mut f);
        f.mouse.motion(300.0, 400.0, &mut f.out);
        let far = count(&mut f);
        assert!((4..=6).contains(&near), "{near}");
        assert!((38..=46).contains(&far), "{far}");
    }

    #[test]
    fn shift_picks_the_fast_command() {
        let mut f = Fixture::new();
        f.click("shuntmodepower:", Right, true, false);
        assert_eq!(f.events()[0], (C::SecondControllerDecreaseFast, Press, 0.0));
    }

    #[test]
    fn a_universal_is_dragged_or_clicked() {
        let mut f = Fixture::new();
        let label = "universal3:";
        f.click(label, Left, false, false);
        assert_eq!(
            f.events(),
            [(C::GenericToggle3, Press, 0.0), (C::GenericToggle3, Release, 0.0)]
        );
        f.cab.universals[3] = UniversalControl {
            drag: DragDirection::Down,
            position: 0.25,
        };
        f.click(label, Left, false, true);
        f.mouse.motion(100.0, 150.0, &mut f.out);
        f.mouse.release(Left, &mut f.out);
        assert_eq!(
            f.events(),
            [(C::GenericSet3, Press, 0.5), (C::GenericSet3, Release, 0.0)]
        );
        f.click(label, Left, false, true);
        f.mouse.release(Left, &mut f.out);
        assert_eq!(
            f.events(),
            [(C::GenericToggle3, Press, 0.0), (C::GenericToggle3, Release, 0.0)]
        );
    }

    #[test]
    fn the_handle_and_the_knob_of_a_wiper_are_dragged_where_the_cab_says_so() {
        let mut f = Fixture::new();
        for (label, held, set) in [
            ("wiper2drive:", C::Wiper2Handle, C::Wiper2HandleSet),
            ("wiper2reducer:", C::Wiper2ReducerIncrease, C::Wiper2ReducerSet),
        ] {
            let dragged = UniversalControl {
                drag: DragDirection::Up,
                position: 0.25,
            };
            (f.cab.wiper_handles[1], f.cab.wiper_reducers[1]) = Default::default();
            f.click(label, Left, false, true);
            f.mouse.motion(0.0, -150.0, &mut f.out);
            f.mouse.release(Left, &mut f.out);
            assert_eq!(f.events(), [(held, Press, 0.0), (held, Release, 0.0)], "{label}");
            (f.cab.wiper_handles[1], f.cab.wiper_reducers[1]) = (dragged, dragged);
            f.click(label, Left, false, true);
            assert_eq!(f.events(), [], "the press alone does nothing");
            assert!(f.mouse.holds_cursor());
            f.mouse.motion(0.0, -150.0, &mut f.out);
            f.mouse.release(Left, &mut f.out);
            assert_eq!(f.events(), [(set, Press, 0.5), (set, Release, 0.0)], "{label}");
            // let go before the control was found under the cursor
            f.click(label, Left, false, false);
            assert!(!f.mouse.holds_cursor());
            assert_eq!(f.events(), []);
        }
        // the other button still turns the knob back while held
        f.click("wiper2reducer:", Right, false, true);
        assert_eq!(f.events(), [(C::Wiper2ReducerDecrease, Press, 0.0)]);
    }
}
