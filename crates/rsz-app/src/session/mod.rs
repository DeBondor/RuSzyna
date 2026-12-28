// SPDX-License-Identifier: MPL-2.0
//! Playing together, and drives which are saved and gone on with.
//!
//! The simulation of a game has a [`Party`]: the player alone, a session this game leads, or one somebody else leads. The running world
//! asks it to go on by a frame and to do what the player wants, and needn't know which of them it is.
//!
//! ```text
//!  the game ── SessionAct ──►  Party ─ HostBridge ── rsz_net::Host
//!     ▲                          └──── ClientBridge ─ rsz_net::Client
//!     └── Scene::session (SessionScene) ◄┘
//! ```
//!
//! - [`lead`] opens a session, [`visit`] goes to one: it is asked at the door, the scenery is loaded by what the host says, and the state of
//!   the world comes.
//! - [`scene`] is what the windows show of it, [`screens`] are the windows, [`chat`] the one for writing.
//! - [`voice`] is the key to speak with the microphone behind it, and the voices of the others.
//! - [`saving`] writes the drive down and reads it again.
//! - [`trial`] plays without a window and without a card, by a script: several games of it on one computer try a session.

pub mod chat;
pub mod files;
pub mod lead;
pub mod party;
pub mod rules;
pub mod saving;
pub mod scene;
pub mod screens;
pub mod steps;
pub mod trial;
pub mod visit;
pub mod voice;

pub use party::Party;
pub use scene::{ChatLine, LineState, PlayerLine, SessionScene, TrainLine};

use std::sync::Arc;

use rsz_core::{PlayerId, VehicleId};
use rsz_launcher_core::saves::Saves;
use rsz_launcher_core::text::Message;
use rsz_net::message::ChatScope;
use rsz_net::packet::Voice;
use rsz_net::radio::RadioSet;
use rsz_net::roles::Role;

use crate::game::Begin;

/// What is begun in place of the game which is played.
#[derive(Clone, PartialEq, Eq)]
pub enum Again {
    /// This saved drive.
    GoOn(String),
    /// The same session once more, with another password if there is one.
    Join(Option<String>),
    /// The session this code or link leads to.
    Visit(String),
}

/// Begins a game anew.
pub type Beginner = Arc<dyn Fn(&Again) -> Result<Begin, Message> + Send + Sync>;

/// What a game needs beside its beginning to save drives and to find back into a session.
#[derive(Clone, Default)]
pub struct Ways {
    /// Begins another drive, or the same session again.
    pub again: Option<Beginner>,
    /// The saved drives.
    pub saves: Option<Saves>,
    /// It is the session of somebody else.
    pub visits: bool,
}

/// What a player does in a session beside playing.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionAct {
    /// Says something in writing.
    Say(ChatScope, String),
    /// Lets somebody in who asks, or doesn't.
    Answer {
        /// The number of the question.
        request: u32,
        /// They may come in.
        admit: bool,
    },
    /// Sends a player out, who may come back.
    Kick(PlayerId, String),
    /// Sends a player out for good.
    Ban(PlayerId, String),
    /// Lets somebody in again, by the key of their game.
    Unban([u8; 32]),
    /// Nobody hears or reads a player any more, or again.
    Mute(PlayerId, bool),
    /// Gives a player another role.
    Role(PlayerId, Role),
    /// Takes the train from a player.
    Unseat(PlayerId),
    /// Others may sit down beside the player in the cab, or not.
    OpenTrain(bool),
    /// A guest takes over a train which is near and which nobody of the players drives.
    TakeOver(VehicleId),
    /// Lets somebody take the train of the player, or nobody any more.
    OfferTrain(Option<PlayerId>),
    /// Takes the train somebody has offered.
    TakeOffered(VehicleId),
    /// Lets somebody couple on to the train of the player, or nobody any more.
    AllowCoupling(Option<PlayerId>),
    /// The host is asked from now on before somebody comes in, or not.
    AskFirst(bool),
    /// Who comes from now on has to know this.
    Password(Option<String>),
    /// The session can be found in the local network, or not.
    Findable(bool),
    /// The program drives on for a driver whose connection is lost, or their train is braked.
    LostToProgram(bool),
    /// Asks the host for another role.
    AskRole(Role),
    /// The time stands still for all, or goes on.
    Pause(bool),
    /// So fast the time goes for all.
    Speed(f64),
    /// Switches the radio of somebody who isn't in a cab.
    Radio(RadioSet),
    /// A frame of the voice of the player.
    Speak(Voice),
    /// The radio-stop for all trains of the scenery.
    StopAll,
    /// Leaves the session, or ends it.
    Leave,
}
