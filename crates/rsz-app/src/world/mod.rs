// SPDX-License-Identifier: MPL-2.0
//! The line between the game and what runs behind it.
//!
//! The game draws a [`Scene`], hears it, lets the player walk in it, and passes on what the player does as an [`Act`]. Behind the
//! line there is a [`World`]: a simulation ([`running::RunningWorld`]), or a scenery at rest ([`still::StillWorld`]). Nothing else of
//! it is known here, and it knows nothing of windows, keys or graphics.
//!
//! A [`runner::Runner`] steps the world by [`PHYSICS_DT`](rsz_core::PHYSICS_DT) and moves the player on foot after each step, as the player's own
//! computer decides about their person. [`thread::WorldThread`] does that on a thread of its own and keeps the last scenes, so
//! that a picture is drawn between two of them.
//!
//! To put another world here: implement [`World`] and [`WorldMaker`], and give the maker to the game as
//! [`Begin::maker`](crate::game::Begin::maker), which [`shell::start::begin`](crate::shell::start::begin) fills in. The maker runs on
//! the thread of the loading and gets all that was read.

pub mod blend;
pub mod looks;
pub mod runner;
pub mod running;
pub mod scene;
pub mod standing;
pub mod still;
pub mod thread;
pub mod walking;
pub mod weather;
pub mod works;

use std::sync::Arc;

use rsz_audio::Audio;
use rsz_core::glam::DVec3;
use rsz_core::{Frame, InstanceId, TrackId, VehicleId, WalkerId};
use rsz_input::InputEvent;
use rsz_launcher_core::text::Message;
use rsz_render::particles::Struck;
use rsz_scenery::Name;
use rsz_walk::{VehicleWalk, WalkState};

use crate::content::vehicle::VehicleKind;
use crate::content::{Content, LoadFailure, Watch, Wish};
pub use scene::*;

/// How fast the time goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// Nothing moves, not even the player.
    pub paused: bool,
    /// How many seconds of the world go by in a second, 1 to [`Pace::FASTEST`].
    pub speed: f64,
}

impl Pace {
    /// The fastest there is, as in the original.
    pub const FASTEST: f64 = 60.0;
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            paused: false,
            speed: 1.0,
        }
    }
}

/// What the player's own person does, for a world which tells others of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Me {
    /// Where they are, and how they stand.
    pub state: WalkState,
    /// The seat of a driver they sit on, as the vehicle and the number of the cab.
    pub driving: Option<(VehicleId, u8)>,
    /// They aren't where they are to begin yet, for the vehicle can't be walked in so far.
    pub waits: bool,
    /// Their torch is lit.
    pub torch: bool,
}

/// Something the player looks at or points at.
#[derive(Clone, Debug, PartialEq)]
pub enum Thing {
    /// A vehicle.
    Vehicle(VehicleId),
    /// A door of a vehicle, by its number among the openings of its [`VehicleWalk`](rsz_walk::VehicleWalk).
    Door(VehicleId, usize),
    /// A submodel of a cab, by its name: a lever, a button.
    Control(VehicleId, Name),
    /// A model of the scenery: a signal, a barrier, a house.
    Model(InstanceId),
    /// A track.
    Track(TrackId),
    /// A disconnector of the overhead line, by its place among those of the catenary.
    Disconnector(usize),
    /// Somebody else.
    Person(WalkerId),
}

/// What the player chose for themselves in a running world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    /// How many times in a second a held key moves a brake lever over its whole way, and how far that of a valve with notches.
    pub brake_keys: [f64; 2],
    /// Whose physics is written down.
    pub physics_log: rsz_launcher_core::settings::PhysicsLog,
    /// The odometers of vehicles which weren't driven for so many days are forgotten.
    pub odometer_days: i32,
    /// With the weather of now the clock is that of now, and can't be set.
    pub clock_of_now: bool,
}

/// What the player does to the world. Whether anything comes of it is for the world to say.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// The use key on something.
    Use(Thing),
    /// A key, a button or an axis with a command for the vehicle or an action which isn't the game's own.
    Input(InputEvent),
    /// The event of the scenery under a number, 0 to 9.
    SceneryEvent(u8),
    /// The lever of a desk of the player which gives the power as a share, 0 to 1.
    Power(f64),
    /// The panel of the weather.
    Weather(rsz_weather::Command),
    /// The player looks at something and wants to know its name and state: [`Scene::looked`] answers.
    Look(Option<Thing>),
    /// The report of the drive up to now is written into the player's folder, in this language.
    Report(rsz_launcher_core::text::Language),
    /// The drive is to be saved. [`News::Say`] tells what came of it.
    Save(crate::session::saving::SaveWish),
    /// Something of the session with others.
    Session(crate::session::SessionAct),
    /// The windows of the player show these facts from now on: [`Scene::facts`] has them.
    Watch(running::facts::Wanted),
    /// Something done from a window. With `afar` nobody has to be there: the map works switches from anywhere, as far as the player may.
    Do {
        /// What.
        action: Box<rsz_sim::Action>,
        /// The player's person needn't be there.
        afar: bool,
    },
    /// The debug window did something, or tells what it needs of the picture.
    Panels(running::panels::PanelAct),
    /// The physics of a vehicle is written down from now on, or not any more. [`News::Say`] tells where.
    LogPhysics {
        /// The vehicle.
        vehicle: VehicleId,
        /// To begin.
        on: bool,
    },
    /// What the player chose for themselves, whoever the rules are of.
    Own(Own),
    /// The player chose other rules for the drive which runs. In a session only the host can.
    Rules(Box<rsz_launcher_core::settings::Rules>),
    /// The player wants no more of the lesson of driving.
    StopLesson,
    /// The drive is over: the recording ends, and [`News::Ended`] has the driving log.
    EndDrive,
}

/// What happened, told once.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// A word to the player.
    Say(Message),
    /// Something spoken: an announcement, the radio.
    Caption(String),
    /// The player sits at the desk of a cab from now on: a guest who takes a train over is put there by the host.
    Sit(VehicleId, u8),
    /// The player is put somewhere else at once: after an accident, into a vehicle.
    Place {
        /// The frame of the place.
        frame: Frame,
        /// The feet.
        position: DVec3,
        /// Where they look, as in [`rsz_walk::Walker::yaw`].
        yaw: f64,
    },
    /// The session is over, and why.
    Over(Message),
    /// The drive the player asked to be ended by [`Act::EndDrive`]. Nothing when none was recorded.
    Ended(Option<running::facts::EndedDrive>),
}

/// What runs behind the game. It lives on the thread of the simulation.
pub trait World: Send {
    /// Goes on by one step of `dt` seconds.
    fn step(&mut self, dt: f64, me: &Me);

    /// The player does something. It may come while the time stands still.
    fn act(&mut self, act: Act);

    /// How one walks in a kind of vehicles is known now: where its doors are, and by which numbers [`Act::Use`] calls them. It comes
    /// some time after the start, and again for every kind which comes later.
    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<VehicleWalk>) {
        let _ = (kind, form);
    }

    /// The player's person had an accident, or fell out of the world. It is put back to where it was before, unless the world says
    /// [`News::Place`].
    fn hurt(&mut self) {}

    /// Others are in this world, too: it goes on while the time stands still, and people walk by the clock on the wall.
    fn is_shared(&self) -> bool {
        false
    }

    /// The door for other programs was opened, or shut: from now on the world answers what they ask.
    fn let_in(&mut self, programs: Option<Arc<crate::devices::programs::Board>>) {
        let _ = programs;
    }

    /// Fills in all that is seen of the world but the player's own person. `scene` is empty.
    fn show(&mut self, scene: &mut Scene);

    /// What happened since this was asked last.
    fn take_news(&mut self) -> Vec<News> {
        Vec::new()
    }

    /// The pace there is when the player wants this one: in a session the host decides.
    fn pace(&self, wanted: Pace) -> Pace {
        wanted
    }
}

/// The sounds of a world, played by the game. It lives on the thread of the game, where the [`Audio`] is.
pub trait WorldSound: Send {
    /// Called for every picture with the scene which is drawn. `dt` is the time of the world which has passed.
    fn update(&mut self, audio: &mut Audio, scene: &Scene, dt: f64);

    /// The arcs at the pantographs which struck in the picture, by the number of the vehicle times 16 and that of the pantograph. Called for
    /// every picture, also when there were none, before [`WorldSound::update`].
    fn arcs(&mut self, audio: &mut Audio, struck: &[Struck]) {
        let _ = (audio, struck);
    }

    /// What of it plays now, for whoever looks for a fault.
    fn heard(&self, audio: &Audio) -> Vec<Heard> {
        let _ = audio;
        Vec::new()
    }
}

/// A sound of a world which plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// What makes it: the number of a vehicle and the key of the sound in its files, or what else there is.
    pub source: String,
    /// Its volume and its pitch by the rules, before the walls and the distance.
    pub level: [f32; 2],
}

/// A world just made.
pub struct Made {
    /// The world.
    pub world: Box<dyn World>,
    /// Its sounds, if it has any but those the game makes itself.
    pub sound: Option<Box<dyn WorldSound>>,
    /// Where the player begins.
    pub start: Start,
}

/// Where the player begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// On foot. The feet look for the ground under the place.
    OnFoot {
        /// In the world, at the height of the eyes or above it.
        position: DVec3,
        /// As in [`rsz_walk::Walker::yaw`].
        yaw: f64,
    },
    /// On the seat of the driver of a cab.
    Cab(VehicleId, u8),
    /// As they were before: on a seat, in a vehicle, on the ground.
    As(WalkState),
}

/// Makes a world of what was read, on the thread of the loading.
pub trait WorldMaker: Send {
    /// Asked before anything is read: what to load. A maker which goes to the session of somebody else, or on with a saved drive, knows
    /// better than the command line.
    fn prepare(&mut self, wish: Wish, watch: &Watch) -> Result<Wish, LoadFailure> {
        let _ = watch;
        Ok(wish)
    }

    /// Makes it. An error is told to the player.
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message>;
}
