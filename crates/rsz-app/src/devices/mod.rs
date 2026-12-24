// SPDX-License-Identifier: MPL-2.0
//! What the player drives with beside the keyboard and the mouse, and what else on their computer has to do with the game: desks, a seat
//! which moves, head tracking, the lamps of the keyboard, other programs. What the devices say is the business of `rsz-input`.
//!
//! All of it is off until the player switches it on, in `keys.toml` or on the page of the devices. Nothing here is ever read from a
//! scenery: the settings come from [`InputConfig`] alone, which is made of the player's own file (`utilities/inionlysettings.cpp`).

pub mod lamps;
pub mod language;
pub mod page;
pub mod programs;
pub mod screen;
pub mod tooltip;
pub mod window_view;

use std::sync::Arc;

use rsz_core::Frame;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::{
    CardPorts, DeskNotice, DeskPorts, DeskState, Input, InputConfig, MotionPlatform, MotionState,
    MotionStatus, Tick,
};
use rsz_launcher_core::text::Message;
use rsz_vfs::UserDir;

use crate::text::{say, say_with};
use crate::world::Scene;
use lamps::{KeyLamps, LockKeys};
use programs::{Board, Door, DoorNews};

/// A vehicle which goes farther than this between two scenes was put elsewhere, metres.
const JUMP: f64 = 50.0;

/// How the devices of this computer are reached. Stand-ins do for tests.
pub struct Ports {
    /// The serial ports.
    pub desk: Box<dyn Fn() -> Box<dyn DeskPorts>>,
    /// The PoKeys55 cards.
    pub card: Box<dyn Fn() -> Box<dyn CardPorts>>,
    /// The lock keys of the keyboard, where they can be used.
    pub keys: Option<Box<dyn LockKeys>>,
}

impl Ports {
    /// The real ones.
    pub fn of_this_computer() -> Self {
        #[cfg(windows)]
        let keys: Option<Box<dyn LockKeys>> = Some(Box::new(lamps::SystemKeys));
        #[cfg(not(windows))]
        let keys = None;
        Self {
            desk: Box::new(|| Box::new(rsz_input::SerialPorts)),
            card: Box::new(|| Box::new(rsz_input::UsbCards)),
            keys,
        }
    }
}

/// The devices at work.
pub struct Devices {
    ports: Option<Ports>,
    lamps: KeyLamps,
    platform: Option<MotionPlatform>,
    /// The frame the player was in when the seat was moved last, the state then, and the time on the wall since.
    shaken: (Option<Frame>, Option<MotionState>, f64),
    door: Option<Door>,
    dir: Option<UserDir>,
    /// The control the wheel turned last, and where the pointer was: a handle moves away from under it, and the next notch is for the
    /// same one.
    pub(crate) wheel: Option<(Vec2, String)>,
    /// The share of the power a lever gave last.
    power: Option<f64>,
    /// What went wrong and was told, so that it isn't told again and again.
    told: Vec<String>,
    messages: Vec<Message>,
}

impl Devices {
    /// Starts what needs no ports. `dir` is where the word for other programs is kept; without it they stay outside.
    pub fn new(config: &InputConfig, dir: Option<UserDir>) -> Self {
        let mut devices = Self {
            ports: None,
            lamps: KeyLamps::default(),
            platform: None,
            shaken: (None, None, 0.0),
            door: None,
            dir,
            wheel: None,
            power: None,
            told: Vec::new(),
            messages: Vec::new(),
        };
        devices.start_platform(config);
        devices.open_door(config);
        devices
    }

    /// Opens the desks of the settings from now on.
    pub fn connect(&mut self, mut ports: Ports, input: &mut Input) {
        self.lamps = ports.keys.take().map(KeyLamps::new).unwrap_or_default();
        input.connect_desk((ports.desk)());
        input.connect_card((ports.card)());
        self.ports = Some(ports);
    }

    /// Whether the devices of the computer may be opened.
    pub fn is_connected(&self) -> bool {
        self.ports.is_some()
    }

    /// The player changed the settings. `input` has the new ones already, and closed the desks which are set up otherwise now.
    pub fn renew(&mut self, before: &InputConfig, input: &mut Input) {
        let config = input.config().clone();
        self.told.clear();
        if let Some(ports) = &self.ports {
            if config.desk != before.desk {
                input.connect_desk((ports.desk)());
            }
            if config.card != before.card {
                input.connect_card((ports.card)());
            }
        }
        if config.motion != before.motion {
            self.start_platform(&config);
        }
        if config.programs != before.programs {
            // the port has to be free before it is taken again
            self.door = None;
            self.open_door(&config);
        }
    }

    fn start_platform(&mut self, config: &InputConfig) {
        self.platform = None;
        if config.motion.enabled {
            match MotionPlatform::start(config.motion.clone()) {
                Ok(platform) => self.platform = Some(platform),
                Err(error) => self.complain("say.motion_failed", &error.to_string()),
            }
        }
    }

    fn open_door(&mut self, config: &InputConfig) {
        if !config.programs.enabled {
            return;
        }
        let Some(dir) = &self.dir else { return };
        let opened = programs::word_of(dir).and_then(|word| Door::open(config.programs.port, word));
        match opened {
            Ok(door) => {
                tracing::info!("other programs may come in on port {}", door.port());
                self.door = Some(door);
            }
            Err(error) => self.complain("say.door_failed", &error.to_string()),
        }
    }

    /// Tells of a fault once.
    fn complain(&mut self, key: &str, reason: &str) {
        let what = format!("{key} {reason}");
        if !self.told.contains(&what) {
            tracing::warn!("{what}");
            self.told.push(what);
            self.messages.push(say_with(key, &[("reason", reason)]));
        }
    }

    /// The board of the open door, for the world.
    pub fn board(&self) -> Option<Arc<Board>> {
        self.door.as_ref().map(|door| Arc::clone(door.board()))
    }

    /// The door for other programs, if it is open.
    pub fn door(&self) -> Option<&Door> {
        self.door.as_ref()
    }

    /// How many packets the seat got.
    pub fn packets(&self) -> u64 {
        self.platform.as_ref().map_or(0, MotionPlatform::sent)
    }

    /// Moves the seat of the player, if they have one which moves. The states come with the steps of the simulation, so a packet goes
    /// out for each, with the time between them, however often a picture is drawn.
    pub fn shake(&mut self, scene: &Scene, motion: Option<&MotionState>, seconds: f64) {
        let Some(platform) = &mut self.platform else {
            return;
        };
        let (frame, last, since) = &mut self.shaken;
        *since += seconds;
        let now = scene.player.map(|player| player.frame);
        let jumped = last.zip(motion).is_some_and(|(last, now)| {
            let back = now.time < last.time;
            back || DVec3::distance(last.position, now.position) > JUMP
        });
        if now != *frame || motion.is_none() || jumped {
            *frame = now;
            *last = None;
            platform.reset();
        }
        let Some(motion) = motion else { return };
        let dt = last.map_or(rsz_sim::FRAME, |last| motion.time - last.time);
        if dt > 0.0 {
            let tick = Tick { dt, real_dt: *since };
            platform.update(tick, Some(motion));
            (*last, *since) = (Some(*motion), 0.0);
        }
    }

    /// The share of the power to be given to the vehicle, from a desk whose lever has it in percent. One which is gone gives 0 once,
    /// so that the controller itself counts again.
    pub fn power(&mut self, input: &Input) -> Option<f64> {
        let before = std::mem::replace(&mut self.power, input.desk_power());
        self.power.or(before.map(|_| 0.0))
    }

    /// Lights the lamps of the keyboard, while the window has it.
    pub fn light(&mut self, config: &InputConfig, state: Option<&DeskState>, focused: bool) {
        let wanted = state
            .filter(|_| focused)
            .and_then(|state| config.lock_lamps.wanted(state));
        self.lamps.show(wanted);
    }

    /// What the player should know of the devices since this was asked last.
    pub fn take_messages(&mut self, input: &mut Input, head_fault: Option<&str>) -> Vec<Message> {
        if let Some(notice) = input.take_desk_notice() {
            self.messages.push(match notice {
                DeskNotice::Connected { port } => say_with("say.desk_there", &[("port", &port)]),
                DeskNotice::Failed { port, reason } => {
                    say_with("say.desk_failed", &[("port", &port), ("reason", &reason)])
                }
            });
        }
        if let Some(fault) = head_fault {
            self.complain("say.head_failed", fault);
        }
        if let Some(MotionStatus::Failed(reason)) = self.platform.as_ref().map(MotionPlatform::status) {
            self.complain("say.motion_failed", &reason);
        }
        let news = self.door.as_ref().map(|door| door.board().take_news());
        for news in news.unwrap_or_default() {
            self.messages.push(match news {
                DoorNews::Came(name) if name.is_empty() => say("say.program_came"),
                DoorNews::Came(name) => say_with("say.program_named_came", &[("name", &name)]),
                DoorNews::Refused => say("say.program_refused"),
            });
        }
        std::mem::take(&mut self.messages)
    }
}
