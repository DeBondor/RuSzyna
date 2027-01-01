// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp
//! Virtual reality controllers: pointing rays, cab control button table, and haptics.
//!
//! Each hand holds a ray in local headset space (`-Z` forward, metres) and two action buttons
//! matching MaSzyna's `PrimaryAction` and `SecondaryAction` (`openvrconfig/openvr_actions.json`).
//! Pressing a button over a cab control triggers the matching command from [`xr_control`]; levers
//! that the mouse drags become increase/decrease pairs for the primary and secondary buttons, as
//! in `vr_openvr::m_buttonbindings`.

use crate::action::{Action, PlayerAction};
use crate::cab_controls::{cab_control, cab_control_names};
use crate::command::Command;
use crate::event::{InputEvent, Phase, Repeater};
use crate::keyboard::repeats;
use crate::wheel::steps_of;
use rsz_core::Pose;
use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

/// Length of the visible controller pointer ray, metres (`vr/openvr_imp.cpp`: `z = -2.0f`).
pub const POINTER_LENGTH: f64 = 2.0;

/// Left or right hand controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hand {
    /// Left hand (`/user/hand/left`).
    Left,
    /// Right hand (`/user/hand/right`).
    Right,
}

impl Hand {
    /// Both hands, left then right.
    pub const BOTH: [Hand; 2] = [Hand::Left, Hand::Right];

    /// Index into a two-hand array: 0 for left, 1 for right.
    pub fn index(self) -> usize {
        match self {
            Hand::Left => 0,
            Hand::Right => 1,
        }
    }

    /// The opposite hand.
    pub fn other(self) -> Hand {
        match self {
            Hand::Left => Hand::Right,
            Hand::Right => Hand::Left,
        }
    }

    /// OpenXR top-level user path for this hand.
    pub fn openxr_path(self) -> &'static str {
        match self {
            Hand::Left => "/user/hand/left",
            Hand::Right => "/user/hand/right",
        }
    }
}

/// Which controller action button was pressed on a cab control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XrButton {
    /// Primary action (trigger or A/X button): press, toggle, or increase a lever.
    Primary,
    /// Secondary action (grip or B/Y button): alternate action or decrease a lever.
    Secondary,
}

/// A pointing ray cast from a VR controller in headset-local or world space.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerRay {
    /// Ray origin in metres.
    pub origin: DVec3,
    /// Unit forward direction (along controller `-Z`).
    pub direction: DVec3,
    /// Maximum reach of the ray, metres.
    pub length: f64,
}

impl ControllerRay {
    /// Transforms this ray from headset-local space into world space using the player's seat pose.
    pub fn in_world(self, seat: &Pose) -> Self {
        let direction = (seat.rotation * self.direction).normalize_or(DVec3::NEG_Z);
        Self {
            origin: seat.to_parent(self.origin),
            direction,
            length: self.length,
        }
    }

    /// Point at `distance` metres along the ray.
    pub fn point_at(self, distance: f64) -> DVec3 {
        self.origin + self.direction * distance
    }
}

/// State of one VR hand controller for the current frame, in recentered headset-local space.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerState {
    /// Whether this controller is tracked and active.
    pub connected: bool,
    /// Aim pose in headset-local space (`+X` right, `+Y` up, `-Z` forward along the pointer).
    pub aim: Pose,
    /// Primary action button (trigger / A / X).
    pub primary: bool,
    /// Secondary action button (grip / B / Y).
    pub secondary: bool,
    /// Recenter / menu button.
    pub recenter: bool,
    /// Analogue squeeze / grip value in `[0.0, 1.0]`.
    pub squeeze: f32,
    /// Thumbstick axes `[x, y]` in `[-1.0, 1.0]`.
    pub thumbstick: [f32; 2],
}

impl Default for ControllerState {
    fn default() -> Self {
        Self {
            connected: false,
            aim: Pose::IDENTITY,
            primary: false,
            secondary: false,
            recenter: false,
            squeeze: 0.0,
            thumbstick: [0.0, 0.0],
        }
    }
}

impl ControllerState {
    /// The pointing ray of this controller in headset-local space, or `None` when disconnected.
    pub fn ray(&self) -> Option<ControllerRay> {
        if !self.connected {
            return None;
        }
        let rotation = if self.aim.rotation.is_finite() && self.aim.rotation.length_squared() > 1e-6 {
            self.aim.rotation.normalize()
        } else {
            rsz_core::glam::DQuat::IDENTITY
        };
        let origin = if self.aim.position.is_finite() {
            self.aim.position
        } else {
            DVec3::ZERO
        };
        Some(ControllerRay {
            origin,
            direction: (rotation * DVec3::NEG_Z).normalize_or(DVec3::NEG_Z),
            length: POINTER_LENGTH,
        })
    }

    fn button(&self, button: XrButton) -> bool {
        match button {
            XrButton::Primary => self.primary,
            XrButton::Secondary => self.secondary,
        }
    }
}

/// A question to the application: which cab control or screen does the controller ray hit?
/// Answer it with [`XrInput::picked`] or [`XrInput::picked_screen`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct XrPickRequest {
    /// The hand whose button was pressed.
    pub hand: Hand,
    /// The button that was pressed.
    pub button: XrButton,
    id: u32,
}

/// Short tactile feedback cue to play on a controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HapticCue {
    /// A cab button, switch, or lever was actuated.
    ControlPressed,
    /// A held cab control was released.
    ControlReleased,
    /// A cab touchscreen display was tapped.
    ScreenTouched,
}

impl HapticCue {
    /// Pulse duration in seconds.
    pub fn duration_seconds(self) -> f32 {
        match self {
            HapticCue::ControlPressed => 0.035,
            HapticCue::ControlReleased => 0.020,
            HapticCue::ScreenTouched => 0.025,
        }
    }

    /// Pulse strength in `[0.0, 1.0]`.
    pub fn amplitude(self) -> f32 {
        match self {
            HapticCue::ControlPressed => 0.45,
            HapticCue::ControlReleased => 0.20,
            HapticCue::ScreenTouched => 0.30,
        }
    }

    /// Vibration frequency in Hz (0.0 lets the OpenXR runtime choose its default resonant frequency).
    pub fn frequency_hz(self) -> f32 {
        0.0
    }
}

/// Primary and secondary commands a VR controller button gives on a cab control.
///
/// Matches `vr_openvr::m_buttonbindings` in `vr/openvr_imp.cpp`: handles that the mouse drags
/// (`mainctrl`, `scndctrl`, `brakectrl`, `localbrake`, `dynamicbrakectrl`, `jointctrl`,
/// `steamregulator`, `steamreverser`) become increase/decrease pairs, while switches and buttons
/// keep their primary/secondary actions (including the fixes of `cab_control` for `alarmchainoff`
/// and `converteroff_sw`, plus newer RuSzyna controls). `label` may include or omit its trailing
/// `:`.
pub fn xr_control(label: &str) -> Option<[Option<Command>; 2]> {
    let [left, right] = cab_control(label)?;
    if let Some(left_cmd) = left
        && let Some([more, less]) = steps_of(left_cmd)
    {
        return Some([Some(more), Some(less)]);
    }
    Some([left, right])
}

/// The names of all cab controls a VR controller can actuate.
pub fn xr_control_names() -> impl Iterator<Item = &'static str> {
    cab_control_names()
}

#[derive(Clone, Copy, Debug)]
struct ActiveCommand {
    hand: Hand,
    button: XrButton,
    action: Action,
}

/// Turns VR controller poses and button edges into simulator [`InputEvent`]s and haptic cues.
///
/// Mirrors `vr_openvr::begin_frame` in `vr/openvr_imp.cpp`: tracks the active pointing hand,
/// issues a [`XrPickRequest`] when primary or secondary goes down, emits `Press` / `Repeat` /
/// `Release` on the picked cab control, and releases cleanly on disconnect, suspension, or
/// session loss so no brake or horn stays stuck.
#[derive(Clone, Debug)]
pub struct XrInput {
    hands: [ControllerState; 2],
    active_hand: Hand,
    active: Option<ActiveCommand>,
    pending_pick: Option<XrPickRequest>,
    pick_taken: bool,
    next_id: u32,
    suspended: bool,
    repeater: Repeater,
    events: Vec<InputEvent>,
    haptics: Vec<(Hand, HapticCue)>,
}

impl Default for XrInput {
    fn default() -> Self {
        Self::new()
    }
}

impl XrInput {
    /// Starts with the right hand selected as default pointer, as in `bindings_knuckles.json`.
    pub fn new() -> Self {
        Self {
            hands: [ControllerState::default(); 2],
            active_hand: Hand::Right,
            active: None,
            pending_pick: None,
            pick_taken: false,
            next_id: 0,
            suspended: false,
            repeater: Repeater::default(),
            events: Vec::new(),
            haptics: Vec::new(),
        }
    }

    /// Sets the repeat interval for held step controls, in seconds.
    pub fn set_repeat_interval(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            self.repeater.interval = seconds;
        }
    }

    /// Suspends controller input (e.g. headset taken off, menu open, or session not focused),
    /// releasing any active command.
    pub fn set_suspended(&mut self, suspended: bool) {
        if suspended && !self.suspended {
            self.let_go();
        }
        self.suspended = suspended;
    }

    /// Whether controller input is currently suspended.
    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    /// Releases any held control and clears pending pick requests.
    pub fn let_go(&mut self) {
        if let Some(active) = self.active.take() {
            self.events.push(InputEvent::new(active.action, Phase::Release));
        }
        self.pending_pick = None;
        self.pick_taken = false;
    }

    /// The hand currently used for pointing and picking.
    pub fn active_hand(&self) -> Hand {
        self.active_hand
    }

    /// Current state of a hand.
    pub fn hand(&self, hand: Hand) -> ControllerState {
        self.hands[hand.index()]
    }

    /// Pointing ray of the active hand, falling back to the other connected hand if needed.
    pub fn active_ray(&self) -> Option<ControllerRay> {
        self.hands[self.active_hand.index()]
            .ray()
            .or_else(|| self.hands[self.active_hand.other().index()].ray())
    }

    /// Currently held cab command, if any.
    pub fn active_action(&self) -> Option<Action> {
        self.active.map(|active| active.action)
    }

    /// Advances controller state by `real_dt` seconds with fresh hand poses and buttons.
    /// Returns all events emitted since the last call (including any from [`Self::picked`]).
    pub fn update(&mut self, real_dt: f64, hands: [ControllerState; 2]) -> Vec<InputEvent> {
        let prev = self.hands;
        self.hands = hands;

        // Release if the active hand disconnected or released its button.
        if let Some(active) = self.active {
            let state = self.hands[active.hand.index()];
            if self.suspended || !state.connected || !state.button(active.button) {
                self.active = None;
                self.events.push(InputEvent::new(active.action, Phase::Release));
                if state.connected {
                    self.haptics.push((active.hand, HapticCue::ControlReleased));
                }
            }
        }

        if self.suspended {
            self.pending_pick = None;
            return std::mem::take(&mut self.events);
        }

        for hand in Hand::BOTH {
            let i = hand.index();
            let now = hands[i];
            let was = prev[i];
            if !now.connected {
                continue;
            }
            if now.recenter && !was.recenter {
                self.events
                    .push(InputEvent::new(PlayerAction::RecenterHead, Phase::Press));
                self.events
                    .push(InputEvent::new(PlayerAction::RecenterHead, Phase::Release));
            }
            let primary_pressed = now.primary && !was.primary;
            let secondary_pressed = now.secondary && !was.secondary;
            if self.active.is_none() && (primary_pressed || secondary_pressed) {
                let button = if primary_pressed {
                    XrButton::Primary
                } else {
                    XrButton::Secondary
                };
                self.active_hand = hand;
                self.next_id = self.next_id.wrapping_add(1);
                self.pending_pick = Some(XrPickRequest {
                    hand,
                    button,
                    id: self.next_id,
                });
                self.pick_taken = false;
            }
        }

        if let Some(active) = self.active
            && repeats(active.action)
        {
            for _ in 0..self.repeater.advance(real_dt, 1.0) {
                self.events.push(InputEvent::new(active.action, Phase::Repeat));
            }
        }

        std::mem::take(&mut self.events)
    }

    /// Pending pick request to resolve against the cab controls and screens. Given at most once.
    pub fn take_pick_request(&mut self) -> Option<XrPickRequest> {
        if std::mem::replace(&mut self.pick_taken, true) {
            return None;
        }
        self.pending_pick
    }

    /// Answers a [`XrPickRequest`] with the `.mmd` label of the cab control under the ray, or
    /// `None` if nothing was hit.
    pub fn picked(&mut self, request: XrPickRequest, label: Option<&str>) {
        if self.pending_pick != Some(request) || self.suspended {
            return;
        }
        self.pending_pick = None;
        if self.active.is_some() {
            return;
        }
        let Some([primary, secondary]) = label.and_then(xr_control) else {
            return;
        };
        let command = match request.button {
            XrButton::Primary => primary,
            XrButton::Secondary => secondary,
        };
        let Some(command) = command else {
            return;
        };
        let action = Action::from(command);
        let hand_state = self.hands[request.hand.index()];
        let still_down = hand_state.connected && hand_state.button(request.button);
        self.events.push(InputEvent::new(action, Phase::Press));
        self.haptics.push((request.hand, HapticCue::ControlPressed));
        if still_down {
            self.active = Some(ActiveCommand {
                hand: request.hand,
                button: request.button,
                action,
            });
            self.repeater.restart();
        } else {
            self.events.push(InputEvent::new(action, Phase::Release));
        }
    }

    /// Answers a [`XrPickRequest`] when the controller ray tapped a cab touchscreen display
    /// instead of a physical control (`screen_touch_list` in `vr/openvr_imp.cpp`).
    pub fn picked_screen(&mut self, request: XrPickRequest) {
        if self.pending_pick != Some(request) || self.suspended {
            return;
        }
        self.pending_pick = None;
        self.haptics.push((request.hand, HapticCue::ScreenTouched));
    }

    /// Drains haptic cues queued by controller interactions since the last call.
    pub fn take_haptics(&mut self) -> Vec<(Hand, HapticCue)> {
        std::mem::take(&mut self.haptics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command as C, Response};
    use rsz_core::glam::DQuat;

    fn hand(primary: bool, secondary: bool) -> ControllerState {
        ControllerState {
            connected: true,
            aim: Pose {
                position: DVec3::new(0.2, -0.3, -0.4),
                rotation: DQuat::IDENTITY,
            },
            primary,
            secondary,
            ..ControllerState::default()
        }
    }

    #[test]
    fn xr_control_table_matches_cpp_openvr_bindings() {
        // The four levers that mouse drags become increase/decrease pairs in VR, as in vr/openvr_imp.cpp.
        assert_eq!(
            xr_control("mainctrl:"),
            Some([
                Some(C::MasterControllerIncrease),
                Some(C::MasterControllerDecrease)
            ])
        );
        assert_eq!(
            xr_control("scndctrl:"),
            Some([
                Some(C::SecondControllerIncrease),
                Some(C::SecondControllerDecrease)
            ])
        );
        assert_eq!(
            xr_control("brakectrl:"),
            Some([Some(C::TrainBrakeIncrease), Some(C::TrainBrakeDecrease)])
        );
        assert_eq!(
            xr_control("localbrake:"),
            Some([
                Some(C::IndependentBrakeIncrease),
                Some(C::IndependentBrakeDecrease)
            ])
        );
        // Newer RuSzyna levers also turn into step pairs.
        assert_eq!(
            xr_control("dynamicbrakectrl:"),
            Some([
                Some(C::DynamicBrakeControllerIncrease),
                Some(C::DynamicBrakeControllerDecrease)
            ])
        );
        // Two-way switches and buttons match C++.
        assert_eq!(
            xr_control("dirkey:"),
            Some([Some(C::ReverserIncrease), Some(C::ReverserDecrease)])
        );
        assert_eq!(
            xr_control("horn_bt:"),
            Some([Some(C::HornHighActivate), Some(C::HornLowActivate)])
        );
        assert_eq!(
            xr_control("brakeprofileg_sw:"),
            Some([
                Some(C::BrakeActingSpeedSetCargo),
                Some(C::BrakeActingSpeedSetPassenger)
            ])
        );
        assert_eq!(
            xr_control("security_reset_bt:"),
            Some([Some(C::AlerterAcknowledge), None])
        );
        // Deliberate bug fixes kept from cab_controls.
        assert_eq!(
            xr_control("alarmchainoff:"),
            Some([Some(C::AlarmChainDisable), None])
        );
        assert_eq!(
            xr_control("converteroff_sw:"),
            Some([Some(C::ConverterDisable), None])
        );
        // Unknown label returns None.
        assert_eq!(xr_control("unknown_control:"), None);
    }

    #[test]
    fn every_xr_control_yields_button_commands() {
        let mut count = 0;
        for name in xr_control_names() {
            count += 1;
            let [primary, secondary] = xr_control(name).expect("named control must resolve");
            assert!(primary.is_some(), "{name} must have a primary command");
            for cmd in [primary, secondary].into_iter().flatten() {
                assert_ne!(cmd.info().response, Response::Value, "{name}: {cmd:?}");
                assert_ne!(cmd.info().response, Response::Order, "{name}: {cmd:?}");
            }
        }
        assert!(count >= 203);
    }

    #[test]
    fn primary_and_secondary_press_repeat_and_release_with_haptics() {
        let mut xr = XrInput::new();
        let idle = [ControllerState::default(), hand(false, false)];
        assert!(xr.update(0.016, idle).is_empty());

        // Press primary on right hand -> pick request issued.
        let pressed = [ControllerState::default(), hand(true, false)];
        assert!(xr.update(0.016, pressed).is_empty());
        let req = xr.take_pick_request().expect("pick request expected");
        assert_eq!(req.hand, Hand::Right);
        assert_eq!(req.button, XrButton::Primary);
        assert_eq!(xr.take_pick_request(), None);

        // Answer with master controller -> emits Press + haptic cue.
        xr.picked(req, Some("mainctrl:"));
        assert_eq!(xr.take_haptics(), [(Hand::Right, HapticCue::ControlPressed)]);
        let events = xr.update(0.016, pressed);
        assert_eq!(
            events,
            [InputEvent::new(C::MasterControllerIncrease, Phase::Press)]
        );

        // Hold past repeat delay (0.25s + interval) -> Repeat events fire.
        let mut repeats_seen = 0;
        for _ in 0..40 {
            for ev in xr.update(0.01, pressed) {
                assert_eq!(ev.action, Action::from(C::MasterControllerIncrease));
                if ev.phase == Phase::Repeat {
                    repeats_seen += 1;
                }
            }
        }
        assert!(repeats_seen >= 1, "expected repeat events while holding lever");

        // Release primary -> Release event + release haptic.
        let events = xr.update(0.016, idle);
        assert_eq!(
            events,
            [InputEvent::new(C::MasterControllerIncrease, Phase::Release)]
        );
        assert_eq!(xr.take_haptics(), [(Hand::Right, HapticCue::ControlReleased)]);
        assert_eq!(xr.active_action(), None);
    }

    #[test]
    fn quick_click_before_pick_answer_still_presses_and_releases() {
        let mut xr = XrInput::new();
        xr.update(0.016, [hand(true, false), ControllerState::default()]);
        let req = xr.take_pick_request().unwrap();
        assert_eq!(req.hand, Hand::Left);

        // Button released before pick answer arrives.
        xr.update(0.016, [hand(false, false), ControllerState::default()]);
        xr.picked(req, Some("shp_reset_bt:"));
        let events = xr.update(0.016, [hand(false, false), ControllerState::default()]);
        assert_eq!(
            events,
            [
                InputEvent::new(C::CabSignalAcknowledge, Phase::Press),
                InputEvent::new(C::CabSignalAcknowledge, Phase::Release),
            ]
        );
        assert_eq!(xr.active_action(), None);
    }

    #[test]
    fn disconnect_or_suspend_releases_held_brake() {
        let mut xr = XrInput::new();
        let down = [ControllerState::default(), hand(false, true)];
        xr.update(0.016, down);
        let req = xr.take_pick_request().unwrap();
        xr.picked(req, Some("brakectrl:"));
        let events = xr.update(0.016, down);
        assert_eq!(events, [InputEvent::new(C::TrainBrakeDecrease, Phase::Press)]);

        // Controller disconnects mid-hold -> brake must be released.
        let gone = [ControllerState::default(), ControllerState::default()];
        let events = xr.update(0.016, gone);
        assert_eq!(events, [InputEvent::new(C::TrainBrakeDecrease, Phase::Release)]);

        // Re-press and suspend (e.g. headset taken off) -> brake must be released.
        xr.update(0.016, down);
        let req = xr.take_pick_request().unwrap();
        xr.picked(req, Some("brakectrl:"));
        xr.update(0.016, down);
        xr.set_suspended(true);
        let events = xr.update(0.016, down);
        assert_eq!(events, [InputEvent::new(C::TrainBrakeDecrease, Phase::Release)]);
    }

    #[test]
    fn recenter_button_and_screen_touch_work() {
        let mut xr = XrInput::new();
        let mut right = hand(true, false);
        right.recenter = true;
        let events = xr.update(0.016, [ControllerState::default(), right]);
        assert_eq!(
            events,
            [
                InputEvent::new(PlayerAction::RecenterHead, Phase::Press),
                InputEvent::new(PlayerAction::RecenterHead, Phase::Release),
            ]
        );
        let req = xr.take_pick_request().unwrap();
        xr.picked_screen(req);
        assert_eq!(xr.take_haptics(), [(Hand::Right, HapticCue::ScreenTouched)]);
    }

    #[test]
    fn controller_ray_transforms_into_world_space() {
        let mut c = hand(false, false);
        c.aim = Pose {
            position: DVec3::new(0.0, 0.0, -0.5),
            rotation: DQuat::IDENTITY,
        };
        let local = c.ray().unwrap();
        assert_eq!(local.origin, DVec3::new(0.0, 0.0, -0.5));
        assert!((local.direction - DVec3::NEG_Z).length() < 1e-9);
        assert_eq!(local.length, POINTER_LENGTH);

        let seat = Pose {
            position: DVec3::new(100.0, 2.0, 50.0),
            rotation: DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2),
        };
        let world = local.in_world(&seat);
        assert!((world.origin - DVec3::new(99.5, 2.0, 50.0)).length() < 1e-9);
        assert!((world.direction - DVec3::NEG_X).length() < 1e-9);
    }
}
