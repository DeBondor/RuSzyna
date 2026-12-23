// SPDX-License-Identifier: MPL-2.0
//! Multiplayer: sessions over iroh (QUIC with hole punching), and everything which has to be agreed on between the machines.
//!
//! The machine of a driver simulates their own train. The host, or a server nobody plays at, simulates everything else, and
//! decides who may do what. All the others see a train a moment in the past, moved between two reports, so that it goes smoothly
//! over any line. This crate knows nothing of the simulation but the weather: a train is a number, a place and a speed here, its
//! state some bytes, and a switch, a signal or an event a number with values.
//!
//! The parts, from the outside to the inside:
//! - [`net`]: [`Host`] and [`Client`], the real thing with sockets and threads of its own;
//! - [`host`] and [`client`]: the sessions as machines of states, without sockets and clocks. The game talks to them, over the
//!   network as well as in a test with [`virtual_net`];
//! - [`message`], [`packet`] and [`wire`]: what goes over the line, in order or as datagrams, and its checks;
//! - [`fleet`] and [`crew`]: what is coupled to what, who sits where, and so whose a train is;
//! - [`weather`], [`channel`] and [`state`]: the weather of all, bytes of other crates, and everything at once for whoever joins;
//! - [`contact`]: trains of two machines which run into each other;
//! - [`motion`], [`stream`] and [`clock`]: how a train of another machine is shown, what is told how often, the common time;
//! - [`code`], [`content`], [`roles`], [`radio`], [`talk`], [`text`]: invitations, the comparison of the files, permissions, who hears
//!   whom, the key of a voice, and the sentences for the player.
//!
//! Whatever comes from the network is taken for hostile: sizes, counts and numbers are checked before anything is made of them, and each
//! message for whether its sender may send it at this moment.

pub mod blob;
pub mod bounded;
pub mod channel;
pub mod client;
pub mod clock;
pub mod code;
pub mod contact;
pub mod content;
pub mod crew;
pub mod fleet;
pub mod host;
pub mod message;
pub mod motion;
pub mod net;
pub mod packet;
pub mod radio;
pub mod rate;
pub mod roles;
pub mod session;
pub mod state;
pub mod stream;
pub mod talk;
pub mod text;
pub mod virtual_net;
pub mod weather;
pub mod wire;

pub use channel::{ChannelId, ChannelRule};
pub use client::{ClientConfig, ClientEvent, ClientSession, ClientStage, Ended};
pub use code::{Invitation, SessionCode};
pub use crew::HOST;
pub use host::{HostConfig, HostEvent, HostSession};
pub use net::{Client, Host, JoinConfig, NetConfig, Reach, Search};
pub use packet::{TrainMotion, WalkerMotion};
pub use state::WorldState;
pub use text::{Language, Sentence};
pub use weather::{WeatherKeeper, WeatherNews};

/// The example of the README has to compile.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
