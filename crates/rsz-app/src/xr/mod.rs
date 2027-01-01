// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp, rendering/opengl46/opengl46renderer.cpp
//! The game with a headset for virtual reality: both eyes, the controllers, the interface in the room.
//!
//! [`start`] looks for a headset before the graphics card is opened, and [`Worn`] is one which the game has. While nobody wears it the game
//! is played in the window as ever, and when it is lost the game goes on there. None of this was ever tried with a device: the tests play
//! with [`MockHeadset`](rsz_xr::MockHeadset).

pub mod draw;
pub mod room;
pub mod start;

use rsz_core::glam::{DVec3, Vec2};
use rsz_input::xr::{ControllerRay, ControllerState, Hand, XrInput};
use rsz_input::{Action, InputEvent, Phase, PlayerAction};
use rsz_xr::{FrameInfo, Headset, XrError};

use crate::play::eyes::Met;
use draw::Pictures;
use room::{Glass, SIZE, Sheet};

/// Metres a second the seat goes up or down with the stick.
const RAISING: f64 = 0.25;
/// Notches of the wheel a second the stick gives on a page.
const SCROLLING: f32 = 12.0;
/// A stick which is moved less than this is at rest.
const REST: f32 = 0.3;

/// What the controllers mean at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aims {
    /// A page lies over the game: they work on it and on nothing else.
    Page,
    /// Windows stand beside the game: what they point at on them is theirs, and the rest is the cab's.
    Windows,
    /// The cab and the world.
    World,
}

/// What the player did with the headset and its controllers.
#[derive(Debug, Default)]
pub struct Did {
    /// For the world.
    pub events: Vec<InputEvent>,
    /// The button over the interface went down or up.
    pub press: Option<bool>,
    /// Back, or out of the page.
    pub back: bool,
    /// Notches of the wheel over the interface.
    pub wheel: f32,
    /// The head is in the middle from now on.
    pub recentres: bool,
    /// The button was pressed over nothing a cab has: on foot that is a click.
    pub clicks: bool,
    /// The seat has got another height, which is to be kept, metres.
    pub height: Option<f64>,
}

/// A headset, as the game has it.
pub struct Worn {
    headset: Box<dyn Headset>,
    input: XrInput,
    /// The frame which was begun and has to be ended.
    frame: Option<FrameInfo>,
    /// Somebody looks at the game through it.
    shows: bool,
    /// The middle of the view was set when it was put on first.
    is_centred: bool,
    hands: [ControllerState; 2],
    /// The hand whose button was pressed last.
    points: Hand,
    /// How far the sheet with the interface is turned to the left, radians.
    turned: f64,
    last: Aims,
    /// Where the controller points on the interface, pixels.
    at: Option<Vec2>,
    beam: Option<ControllerRay>,
    /// How far the beam goes until it meets the interface, when that is meant.
    to_sheet: Option<f64>,
    /// The button over the interface is held.
    presses: bool,
    raises: bool,
    pictures: Option<Pictures>,
    hidden: [Vec<[f32; 2]>; 2],
}

impl Worn {
    /// Takes a headset which is open.
    pub fn new(headset: Box<dyn Headset>) -> Self {
        Self {
            headset,
            input: XrInput::new(),
            frame: None,
            shows: false,
            is_centred: false,
            hands: [ControllerState::default(); 2],
            points: Hand::Right,
            turned: 0.0,
            last: Aims::World,
            at: None,
            beam: None,
            to_sheet: None,
            presses: false,
            raises: false,
            pictures: None,
            hidden: [Vec::new(), Vec::new()],
        }
    }

    /// The headset itself.
    pub fn headset(&mut self) -> &mut dyn Headset {
        &mut *self.headset
    }

    /// Whether somebody looks at the game through it now.
    pub fn shows(&self) -> bool {
        self.shows
    }

    /// Where a controller points on the interface, pixels of it.
    pub fn pointer(&self) -> Option<Vec2> {
        self.at
    }

    /// Waits for the time of the next frame and asks where the head and the hands will be then.
    pub fn begin(&mut self) -> Result<(), XrError> {
        // one which got no picture is ended first
        self.end()?;
        let frame = self.headset.begin_frame()?;
        self.frame = Some(frame);
        self.shows = frame.should_render;
        if self.shows && frame.pose_valid && !self.is_centred {
            self.is_centred = true;
            self.headset.recenter();
        }
        if frame.state.should_exit() {
            self.end()?;
            return Err(XrError::SessionLost("the runtime wants it closed".into()));
        }
        Ok(())
    }

    /// The frame is done. All which was drawn into it has to be with the card already.
    pub fn end(&mut self) -> Result<(), XrError> {
        match self.frame.take() {
            Some(_) => self.headset.end_frame(),
            None => Ok(()),
        }
    }

    /// Where the head is becomes the middle of the view.
    pub fn recentre(&mut self) {
        self.headset.recenter();
        self.turned = 0.0;
    }

    /// The sheet with the interface.
    pub fn sheet(&self) -> Sheet {
        Sheet::before(self.turned, self.headset.seat_height())
    }

    /// How the player looks at the interface and where they point, from the seat. `None` while nobody wears it.
    pub fn glass(&self) -> Option<Glass> {
        let frame = self.frame.as_ref().filter(|_| self.shows)?;
        let from = match &self.beam {
            Some(ray) => (ray.origin, ray.direction),
            None => (frame.head.position, frame.head.rotation * DVec3::NEG_Z),
        };
        let sheet = self.sheet();
        // whoever leans through the sheet sees it as from right before it
        sheet.seen_from(&frame.head, from).or_else(|| {
            let mut head = frame.head;
            head.position = sheet.centre + sheet.rotation * DVec3::Z;
            sheet.seen_from(&head, from)
        })
    }

    /// Lets go of all which is held.
    fn let_go(&mut self, did: &mut Did) {
        self.input.let_go();
        self.hands = [ControllerState::default(); 2];
        did.events.extend(self.input.update(0.0, self.hands));
        if std::mem::take(&mut self.presses) {
            did.press = Some(false);
        }
        (self.at, self.beam, self.to_sheet) = (None, None, None);
    }

    /// Nobody wears it any more, or it is gone: what was held is let go.
    pub fn take_off(&mut self) -> Did {
        let mut did = Did::default();
        self.let_go(&mut did);
        self.shows = false;
        did
    }

    /// Asks the controllers of the frame which was begun. `covers` tells whether a window is at a pixel of the interface, and `meets` what
    /// of the world a ray from the seat meets, touching it if it is a screen and the second word is true.
    pub fn follow(
        &mut self,
        seconds: f64,
        aims: Aims,
        covers: &dyn Fn(Vec2) -> bool,
        meets: &mut dyn FnMut(&ControllerRay, bool) -> Met,
    ) -> Did {
        let mut did = Did::default();
        let Some(frame) = self.frame.filter(|_| self.shows) else {
            self.let_go(&mut did);
            return did;
        };
        if aims == Aims::Page && self.last != Aims::Page {
            // a page is read where the head is turned to
            let ahead = frame.head.rotation * DVec3::NEG_Z;
            self.turned = (-ahead.x).atan2(-ahead.z);
        } else if aims == Aims::World {
            self.turned = 0.0;
        }
        self.last = aims;

        let before = std::mem::replace(&mut self.hands, frame.controllers);
        let now = self.hands;
        let pressed = |hand: Hand, of: fn(&ControllerState) -> bool| {
            let index = hand.index();
            now[index].connected && of(&now[index]) && !of(&before[index])
        };
        if !self.presses {
            for hand in Hand::BOTH {
                if pressed(hand, |hand| hand.primary) || pressed(hand, |hand| hand.secondary) {
                    self.points = hand;
                }
            }
        }
        let hand = if now[self.points.index()].connected {
            self.points
        } else {
            self.points.other()
        };
        self.beam = now[hand.index()].ray();
        let hit = self
            .beam
            .and_then(|ray| self.sheet().hit(ray.origin, ray.direction));
        self.at = hit.map(|(_, at)| at);
        let is_on = match aims {
            Aims::Page => true,
            Aims::Windows => self.presses || self.at.is_some_and(covers),
            Aims::World => false,
        };
        self.to_sheet = hit.filter(|_| is_on).map(|(away, _)| away);

        // the interface
        let holds = now[hand.index()].connected && now[hand.index()].primary;
        if is_on && !self.presses && pressed(hand, |hand| hand.primary) {
            self.presses = true;
            did.press = Some(true);
        } else if self.presses && !(holds && is_on) {
            self.presses = false;
            did.press = Some(false);
        }
        did.back = is_on && pressed(hand, |hand| hand.secondary);

        // the cab
        self.input.set_suspended(is_on);
        did.events = self.input.update(seconds, now);
        if let Some(request) = self.input.take_pick_request() {
            let touches = request.button == rsz_input::xr::XrButton::Primary;
            let met = now[request.hand.index()]
                .ray()
                .map_or(Met::Nothing, |ray| meets(&ray, touches));
            match met {
                Met::Screen => self.input.picked_screen(request),
                Met::Control(label) => self.input.picked(request, Some(&label)),
                Met::Nothing => {
                    self.input.picked(request, None);
                    did.clicks = touches;
                }
            }
            // what came of it isn't for the next picture
            did.events.extend(self.input.update(0.0, now));
        }
        let recentres = |event: &InputEvent| event.action == Action::Player(PlayerAction::RecenterHead);
        did.recentres = did
            .events
            .iter()
            .any(|event| recentres(event) && event.phase == Phase::Press)
            // also on a page, where nothing else gets through
            || is_on && Hand::BOTH.iter().any(|hand| pressed(*hand, |hand| hand.recenter));
        did.events.retain(|event| !recentres(event));
        for (hand, cue) in self.input.take_haptics() {
            // one which is lost is found by the next frame
            if let Err(error) = self.headset.vibrate(hand, cue.into()) {
                tracing::debug!("a controller doesn't shake: {error}");
            }
        }
        self.use_stick(seconds, is_on, &mut did);
        did
    }

    /// The stick moves the page, or the seat up and down.
    fn use_stick(&mut self, seconds: f64, is_on: bool, did: &mut Did) {
        let connected = self.hands.iter().filter(|hand| hand.connected);
        let stick = connected
            .map(|hand| hand.thumbstick[1])
            .filter(|stick| stick.is_finite() && stick.abs() > REST)
            .fold(
                0.0,
                |most: f32, stick| if stick.abs() > most.abs() { stick } else { most },
            );
        if is_on {
            did.wheel = stick * SCROLLING * seconds as f32;
        } else if stick != 0.0 {
            self.raises = true;
            self.headset
                .adjust_seat_height(f64::from(stick) * RAISING * seconds);
        }
        if stick == 0.0 && std::mem::take(&mut self.raises) {
            did.height = Some(self.headset.seat_height());
        }
    }
}

/// A place in a window as one on the interface in the room.
pub fn in_sheet(at: Vec2, window: (u32, u32)) -> Vec2 {
    let window = Vec2::new(window.0.max(1) as f32, window.1.max(1) as f32);
    at / window * Vec2::new(SIZE.0 as f32, SIZE.1 as f32)
}

#[cfg(test)]
mod tests;
