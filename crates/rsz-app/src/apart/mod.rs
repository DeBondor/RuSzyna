// SPDX-License-Identifier: MPL-2.0
//! Windows beside that of the game: the world on other monitors, the screens of the cab, and panels. Here is what they are and where they
//! stand; the game says which there are ([`Game::apart`](crate::game::Game::apart)), and the shell opens them.

pub mod kept;
pub mod monitors;

use rsz_core::glam::Vec2;
use rsz_launcher_core::text::Message;

pub use crate::play::views::Area;

/// A panel which can stand in a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Panel {
    /// The map.
    Map,
    /// The timetable.
    Timetable,
    /// The trains, and the events on keys.
    Trains,
    /// A vehicle.
    Vehicle,
    /// The doors and the signal to go.
    Conductor,
    /// The task, and all that was said.
    Task,
}

impl Panel {
    /// All of them.
    pub const ALL: [Self; 6] = [
        Self::Map,
        Self::Timetable,
        Self::Trains,
        Self::Vehicle,
        Self::Conductor,
        Self::Task,
    ];

    /// Its name in the file of the windows and in the ids of their page.
    pub fn word(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::Timetable => "timetable",
            Self::Trains => "trains",
            Self::Vehicle => "vehicle",
            Self::Conductor => "conductor",
            Self::Task => "task",
        }
    }

    /// The key of what it is called.
    pub fn title(self) -> &'static str {
        match self {
            Self::Map => "apart.map",
            Self::Timetable => "apart.timetable",
            Self::Trains => "apart.trains",
            Self::Vehicle => "apart.vehicle",
            Self::Conductor => "apart.conductor",
            Self::Task => "apart.task",
        }
    }

    /// The size its window has at first, pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Map => (1100, 720),
            _ => (520, 680),
        }
    }
}

/// What a window shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum What {
    /// The world, by the number of the view.
    World(u8),
    /// A screen of the cab, by the name of its script.
    Screen(String),
    /// A panel.
    Panel(Panel),
}

/// Where a window stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// It fills the monitor which is there.
    Fills(Area),
    /// It can be moved. Without a position the system finds one.
    Free {
        /// The left upper corner.
        position: Option<(i32, i32)>,
        /// The width and the height.
        size: (u32, u32),
    },
}

/// A window the game wants.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    /// What it shows.
    pub what: What,
    /// What stands over it.
    pub title: String,
    /// Where it is to be opened. One which can be moved stays where the player puts it.
    pub place: Place,
    /// It stays before all others.
    pub on_top: bool,
}

/// What happened to a window.
#[derive(Clone, Debug, PartialEq)]
pub enum Happened {
    /// The player closed it.
    Closed,
    /// It couldn't be opened, or can't be drawn into any more, and why.
    Broken(Message),
    /// Its left upper corner is there now.
    Moved((i32, i32)),
    /// It is so large now.
    Resized((u32, u32)),
    /// The pointer is here, from the left upper corner, 0 to 1 each.
    Pointer(Vec2),
    /// The pointer left it.
    PointerGone,
    /// The left button went down or up.
    Button(bool),
    /// Notches of the wheel, away from the player being positive.
    Wheel(f32),
}
