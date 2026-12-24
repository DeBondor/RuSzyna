// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/headtrack.cpp
//! Moving the view with the head: from OpenTrack, or from a joystick a tracking program pretends to be.

use crate::gamepad::{PadAxis, PadState};
use crate::opentrack::{OPENTRACK_PORT, OpenTrack};
use rsz_core::glam::{DMat3, DVec3};
use rsz_core::math::{cos, exp, sin};
use std::f64::consts::PI;

/// Where the head is and which way it is turned, against the middle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeadPose {
    /// To the right, up and back from the screen, in metres.
    pub offset: DVec3,
    /// To the left, in radians.
    pub yaw: f64,
    /// Up, in radians.
    pub pitch: f64,
    /// Leaning to the left, in radians.
    pub roll: f64,
}

impl HeadPose {
    /// The turn in the frame of a camera which looks along -z with y up: its inverse goes in front of the view matrix, and
    /// [`Self::offset`] is in the same frame.
    pub fn rotation(&self) -> DMat3 {
        let (sh, ch) = (sin(self.yaw), cos(self.yaw));
        let (sp, cp) = (sin(self.pitch), cos(self.pitch));
        let (sb, cb) = (sin(self.roll), cos(self.roll));
        DMat3::from_cols(
            DVec3::new(ch * cb + sh * sp * sb, sb * cp, -sh * cb + ch * sp * sb),
            DVec3::new(-ch * sb + sh * sp * cb, cb * cp, sb * sh + ch * sp * cb),
            DVec3::new(sh * cp, -sp, ch * cp),
        )
    }

    /// Whether these are numbers a head can have, give or take. Anything else is a fault of the sender.
    pub fn is_plausible(&self) -> bool {
        let moved = self.offset.to_array().iter().all(|v| v.abs() <= 100.0);
        // twice around, since some count on past a half turn
        moved
            && [self.yaw, self.pitch, self.roll]
                .iter()
                .all(|v| v.abs() <= 4.0 * PI)
    }

    fn to_array(self) -> [f64; 6] {
        let DVec3 { x, y, z } = self.offset;
        [x, y, z, self.yaw, self.pitch, self.roll]
    }

    fn from_array([x, y, z, yaw, pitch, roll]: [f64; 6]) -> Self {
        Self {
            offset: DVec3::new(x, y, z),
            yaw,
            pitch,
            roll,
        }
    }
}

/// The axes of a joystick as a head. An axis at its end is a metre or a radian, before [`HeadSettings::movement_scale`] and
/// [`HeadSettings::rotation_scale`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeadAxes {
    /// The whole name of the device.
    pub device: String,
    /// The axes for right, up and back.
    pub movement: [Option<PadAxis>; 3],
    /// The axes for yaw, pitch and roll.
    pub rotation: [Option<PadAxis>; 3],
}

impl HeadAxes {
    /// The head as the device has it now. Nothing without the device; an axis it doesn't have stays in the middle.
    pub fn read(&self, pads: &[PadState]) -> Option<HeadPose> {
        let pad = pads.iter().find(|pad| pad.name == self.device)?;
        let read = |axis: Option<PadAxis>| axis.and_then(|a| pad.axes.get(&a)).copied().unwrap_or(0.0);
        let [x, y, z] = self.movement.map(read);
        let [yaw, pitch, roll] = self.rotation.map(read);
        Some(HeadPose::from_array([x, y, z, yaw, pitch, roll]))
    }
}

/// Where the head comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadSource {
    /// "UDP over network" of OpenTrack, or anything else which sends the same.
    OpenTrack {
        /// The port to listen on.
        port: u16,
        /// Listens to other computers and phones too, not to this computer alone.
        from_network: bool,
    },
    /// A joystick, real or not.
    Joystick(HeadAxes),
}

impl Default for HeadSource {
    fn default() -> Self {
        Self::OpenTrack {
            port: OPENTRACK_PORT,
            from_network: false,
        }
    }
}

/// The settings of head tracking. Lists have right, up and back, or yaw, pitch and roll.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadSettings {
    /// Whether the head moves the view.
    pub enabled: bool,
    /// Where the head comes from.
    pub source: HeadSource,
    /// Shows the world as through a window: only the place of the head counts, and the picture is skewed to match it.
    pub window: bool,
    /// How far the eyes are from the screen when the head is in the middle, in metres. Only for the window.
    pub window_distance: f64,
    /// The time in which the view makes up for about two thirds of a movement, in seconds. 0 follows at once.
    pub smoothing: f64,
    /// Movements up to this do nothing, in metres.
    pub movement_dead_zone: f64,
    /// Turns up to this do nothing, in degrees.
    pub rotation_dead_zone: f64,
    /// Multiply the movements. A negative number turns one around.
    pub movement_scale: [f64; 3],
    /// Multiply the turns. A negative number turns one around.
    pub rotation_scale: [f64; 3],
    /// The furthest the view moves to either side, in metres.
    pub movement_limit: [f64; 3],
    /// The furthest the view turns to either side, in degrees.
    pub rotation_limit: [f64; 3],
    /// After this long without news the view goes back to the middle, in seconds.
    pub timeout: f64,
}

impl Default for HeadSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            source: HeadSource::default(),
            window: false,
            window_distance: 0.65,
            smoothing: 0.05,
            movement_dead_zone: 0.002,
            rotation_dead_zone: 0.5,
            movement_scale: [1.0; 3],
            rotation_scale: [1.0; 3],
            movement_limit: [0.5, 0.3, 0.5],
            rotation_limit: [170.0, 80.0, 45.0],
            timeout: 0.5,
        }
    }
}

/// How long the view takes to go back to the middle when the head is lost, and to come to it again, in seconds.
const RETURN: f64 = 0.6;

/// Turns what a tracker says into what the view does. The view never jumps, not even when the tracker is lost or found.
#[derive(Clone, Debug)]
pub struct HeadTracker {
    settings: HeadSettings,
    /// What the player calls the middle.
    middle: [f64; 6],
    last: Option<[f64; 6]>,
    /// The time since the last news.
    silence: f64,
    smoothed: [f64; 6],
    /// 0 while the tracker is lost, 1 while it is there, and in between on the way.
    presence: f64,
}

impl HeadTracker {
    /// Starts in the middle.
    pub fn new(settings: HeadSettings) -> Self {
        Self {
            settings,
            middle: [0.0; 6],
            last: None,
            silence: 0.0,
            smoothed: [0.0; 6],
            presence: 0.0,
        }
    }

    /// Takes the way the head is now for the middle.
    pub fn recenter(&mut self) {
        if let Some(last) = self.last {
            self.middle = last;
        }
    }

    /// Whether news of the head are coming.
    pub fn is_tracking(&self) -> bool {
        self.last.is_some() && self.silence <= self.settings.timeout
    }

    /// Call once for each picture with the newest pose, if there is a new one. Returns what the view does.
    pub fn update(&mut self, real_dt: f64, news: Option<HeadPose>) -> HeadPose {
        let dt = if real_dt.is_finite() {
            real_dt.max(0.0)
        } else {
            0.0
        };
        if let Some(pose) = news.filter(HeadPose::is_plausible) {
            self.last = Some(pose.to_array());
            self.silence = 0.0;
        } else {
            self.silence += dt;
        }
        if let Some(last) = self.last.filter(|_| self.is_tracking()) {
            let target = self.target(last);
            // Nothing of it shows at first, so it may jump then.
            let follow = if self.presence == 0.0 || self.settings.smoothing <= 0.0 {
                1.0
            } else {
                1.0 - exp(-dt / self.settings.smoothing)
            };
            for (smoothed, target) in self.smoothed.iter_mut().zip(target) {
                *smoothed += (target - *smoothed) * follow;
            }
            self.presence = (self.presence + dt / RETURN).min(1.0);
        } else {
            self.presence = (self.presence - dt / RETURN).max(0.0);
        }
        let weight = self.presence * self.presence * (3.0 - 2.0 * self.presence);
        HeadPose::from_array(self.smoothed.map(|v| v * weight))
    }

    fn target(&self, raw: [f64; 6]) -> [f64; 6] {
        let s = &self.settings;
        let mut out = [0.0; 6];
        let movement = s.movement_scale.iter().zip(&s.movement_limit);
        let rotation = s.rotation_scale.iter().zip(&s.rotation_limit);
        let numbers = raw.iter().zip(&self.middle);
        for (i, ((out, (raw, middle)), (scale, limit))) in out
            .iter_mut()
            .zip(numbers)
            .zip(movement.chain(rotation))
            .enumerate()
        {
            let (value, dead_zone, limit) = if i < 3 {
                (raw - middle, s.movement_dead_zone, *limit)
            } else {
                // the short way round
                let turned = (raw - middle + PI).rem_euclid(2.0 * PI) - PI;
                (turned, s.rotation_dead_zone.to_radians(), limit.to_radians())
            };
            // what is left of the dead zone is taken off, so that the view starts to move without a jerk
            let beyond = (value.abs() - dead_zone).max(0.0).copysign(value);
            let limit = limit.max(0.0);
            *out = (beyond * scale).clamp(-limit, limit);
        }
        out
    }
}

/// The time between two tries to get a port which was taken, in seconds.
const RETRY: f64 = 5.0;

/// Head tracking as a whole: the source and the tracker.
#[derive(Debug)]
pub struct HeadTracking {
    tracker: HeadTracker,
    receiver: Option<OpenTrack>,
    fault: Option<String>,
    until_retry: f64,
}

impl HeadTracking {
    /// Starts listening if the settings ask for it. A port which can't be had is tried again later; see [`Self::fault`].
    pub fn new(settings: HeadSettings) -> Self {
        let mut tracking = Self {
            tracker: HeadTracker::new(settings),
            receiver: None,
            fault: None,
            until_retry: 0.0,
        };
        tracking.listen();
        tracking
    }

    /// The settings in use.
    pub fn settings(&self) -> &HeadSettings {
        &self.tracker.settings
    }

    /// Changes the settings. The middle stays, unless the source is another one.
    pub fn set_settings(&mut self, settings: HeadSettings) {
        if settings.enabled
            && settings.enabled == self.settings().enabled
            && settings.source == self.settings().source
        {
            self.tracker.settings = settings;
        } else {
            // the port has to be free before it is taken again
            self.receiver = None;
            *self = Self::new(settings);
        }
    }

    fn listen(&mut self) {
        let HeadSource::OpenTrack { port, from_network } = self.tracker.settings.source else {
            return;
        };
        if !self.tracker.settings.enabled {
            return;
        }
        match OpenTrack::listen(port, from_network) {
            Ok(receiver) => {
                self.receiver = Some(receiver);
                self.fault = None;
            }
            Err(error) => {
                self.fault = Some(format!("can't listen on port {port}: {error}"));
                self.until_retry = RETRY;
            }
        }
    }

    /// Call once for each picture with the joysticks there are. Never waits. Returns what the view does: nothing at all while
    /// head tracking is off.
    pub fn poll(&mut self, real_dt: f64, pads: &[PadState]) -> HeadPose {
        if !self.tracker.settings.enabled {
            return HeadPose::default();
        }
        if self.fault.is_some() {
            self.until_retry -= real_dt;
            if self.until_retry <= 0.0 {
                self.listen();
            }
        }
        let news = match (&self.tracker.settings.source, &mut self.receiver) {
            (HeadSource::Joystick(axes), _) => axes.read(pads),
            (HeadSource::OpenTrack { .. }, Some(receiver)) => receiver.poll(),
            (HeadSource::OpenTrack { .. }, None) => None,
        };
        self.tracker.update(real_dt, news)
    }

    /// Takes the way the head is now for the middle.
    pub fn recenter(&mut self) {
        self.tracker.recenter();
    }

    /// Whether news of the head are coming.
    pub fn is_tracking(&self) -> bool {
        self.tracker.settings.enabled && self.tracker.is_tracking()
    }

    /// Why nothing can be heard, if that is so.
    pub fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }

    /// The port listened on.
    pub fn port(&self) -> Option<u16> {
        self.receiver.as_ref().map(OpenTrack::port)
    }
}

#[cfg(test)]
#[path = "head_tests.rs"]
mod tests;
