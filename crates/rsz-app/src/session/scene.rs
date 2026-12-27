// SPDX-License-Identifier: MPL-2.0
//! What a player sees of the session they play in.

use std::sync::Arc;

use rsz_core::{PlayerId, VehicleId};
use rsz_net::message::{ChatScope, Presence};
use rsz_net::packet::VoiceWay;
use rsz_net::radio::RadioSet;
use rsz_net::roles::{Permission, Permissions, Role};

/// The session, whole. Another `Arc` whenever something of it changed.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionScene {
    /// Its number, which everybody in it knows.
    pub number: u64,
    /// This game leads it.
    pub leads: bool,
    /// The player here.
    pub me: PlayerId,
    /// What they may do.
    pub permissions: Permissions,
    /// How the line to the host is.
    pub line: LineState,
    /// Bytes sent and received so far.
    pub traffic: (u64, u64),
    /// The ways in, for who leads.
    pub door: Option<Door>,
    /// Everybody.
    pub players: Vec<PlayerLine>,
    /// Those who ask to come in: the number of the question, and their name.
    pub requests: Vec<(u32, String)>,
    /// Who wants to be what, for who leads to give or not.
    pub role_wishes: Vec<(PlayerId, Role)>,
    /// The program drives on for a driver whose connection is lost.
    pub lost_to_program: bool,
    /// Who may not come in any more: the key of their game, and their name.
    pub bans: Vec<([u8; 32], String)>,
    /// The trains somebody drives.
    pub trains: Vec<TrainLine>,
    /// Somebody lets the player take this train: the vehicle, its name, and who.
    pub offered: Option<(VehicleId, String, PlayerId)>,
    /// Somebody wants to couple on to the train of the player.
    pub coupling_asked: Option<PlayerId>,
    /// What was said in writing, the oldest first.
    pub chat: Arc<Vec<ChatLine>>,
    /// The time stands still for all.
    pub paused: bool,
    /// How fast it goes.
    pub speed: f64,
    /// The radio of the player: that of the cab, or the one in their hand.
    pub radio: RadioSet,
    /// Which way a voice goes now. Nothing: nobody would hear it.
    pub voice_way: Option<VoiceWay>,
}

/// How the session can be entered.
#[derive(Clone, Default, PartialEq)]
pub struct Door {
    /// The code to read aloud, once others can find the session by it.
    pub code: Option<String>,
    /// The code is there, and the directory which keeps the codes can't be reached now.
    pub code_failed: bool,
    /// The link.
    pub link: String,
    /// The host is asked before somebody comes in.
    pub asks: bool,
    /// Who comes has to know a password.
    pub has_password: bool,
    /// It can be found in the local network.
    pub findable: bool,
    /// The most players.
    pub most: usize,
}

/// Neither codes nor addresses belong in a log.
impl std::fmt::Debug for Door {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Door")
            .field("asks", &self.asks)
            .finish_non_exhaustive()
    }
}

/// How the line to the host is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineState {
    /// Well.
    #[default]
    Good,
    /// Nothing has come for so many seconds.
    Silent(u32),
    /// It is broken and is being made again.
    Lost,
    /// It is there again, and the state of the world is on its way.
    Returning,
}

/// A player in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerLine {
    /// Their number.
    pub id: PlayerId,
    /// Their name.
    pub name: String,
    /// What they are.
    pub role: Role,
    /// Whether they are there.
    pub presence: Presence,
    /// Nobody hears them.
    pub muted: bool,
    /// There and back, milliseconds.
    pub ping: u16,
    /// They speak now.
    pub speaks: bool,
}

/// A train somebody drives.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainLine {
    /// The vehicle they sit in.
    pub vehicle: VehicleId,
    /// Its name.
    pub name: String,
    /// Who sits there, the driver first.
    pub crew: Vec<PlayerId>,
    /// Others may sit down beside them.
    pub open: bool,
}

/// Something said in writing.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLine {
    /// Grows with every line.
    pub number: u64,
    /// Who; nobody for a word of the session itself.
    pub from: Option<(PlayerId, String)>,
    /// To whom.
    pub scope: ChatScope,
    /// What, in English and Polish. What a player wrote is the same in both.
    pub text: rsz_launcher_core::text::Message,
}

impl Default for SessionScene {
    fn default() -> Self {
        Self {
            number: 0,
            leads: false,
            me: rsz_net::HOST,
            permissions: Permissions::NONE,
            line: LineState::Good,
            traffic: (0, 0),
            door: None,
            players: Vec::new(),
            requests: Vec::new(),
            role_wishes: Vec::new(),
            lost_to_program: false,
            bans: Vec::new(),
            trains: Vec::new(),
            offered: None,
            coupling_asked: None,
            chat: Arc::default(),
            paused: false,
            speed: 1.0,
            radio: RadioSet::default(),
            voice_way: None,
        }
    }
}

impl SessionScene {
    /// Whether the player here may do something.
    pub fn may(&self, what: Permission) -> bool {
        self.permissions.has(what)
    }

    /// A player by their number.
    pub fn player(&self, id: PlayerId) -> Option<&PlayerLine> {
        self.players.iter().find(|player| player.id == id)
    }

    /// The name of a player.
    pub fn name(&self, id: PlayerId) -> &str {
        self.player(id).map_or("?", |player| &player.name)
    }

    /// The train the player here is in charge of.
    pub fn own_train(&self) -> Option<&TrainLine> {
        self.trains
            .iter()
            .find(|train| train.crew.first() == Some(&self.me))
    }
}
