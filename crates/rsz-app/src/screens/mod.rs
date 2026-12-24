// SPDX-License-Identifier: MPL-2.0
//! The screens and the boards of the game. Each is a function which draws itself with the kit and says what the player asked for.

pub mod aid;
pub mod credits;
pub mod drive;
pub mod hands;
pub mod hud;
pub mod keys;
pub mod loading;
pub mod map;
pub mod pages;
pub mod panels;
pub mod pause;
pub mod realism;
pub mod settings;
pub mod steps;
pub mod task;
pub mod timetable;
pub mod trains;
pub mod weather;

use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_input::{Command, InputConfig};
use rsz_launcher_core::settings::Realism;
use rsz_sim::Action;
use serde_json::Value as Json;

use crate::ui::canvas::Rect;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, Ui};

/// A screen over the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// The pause.
    Pause,
    /// The settings.
    Settings,
    /// The keys.
    Keys,
    /// Who made it, and the notices.
    Credits,
    /// Time and weather.
    Weather,
    /// Whether the player means to leave.
    Quit,
    /// The map.
    Map,
    /// The trains, and the events on keys.
    Trains,
    /// What can be done at the vehicle beside the player.
    Hands,
    /// The difficulty.
    Realism,
    /// The drive up to now.
    Drive,
}

impl Menu {
    /// It is a window during the drive: the world goes on, and the keys of the vehicle work beside it.
    pub fn is_window(self) -> bool {
        matches!(self, Self::Map | Self::Trains | Self::Hands)
    }

    /// The time stands still while it is open.
    pub fn pauses(self) -> bool {
        !self.is_window() && self != Self::Weather
    }
}

/// What the player asked for on a screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Back to the game.
    Resume,
    /// Another screen on top.
    Open(Menu),
    /// This screen is done with.
    Back,
    /// Out of the program.
    Quit,
    /// Another value for a setting; null leaves it to the quality.
    Set(String, Json),
    /// All settings as they were at first.
    ResetSettings,
    /// Other keys.
    Keys(Box<InputConfig>),
    /// A change of the weather or the time.
    Weather(rsz_weather::Command),
    /// How fast the time goes.
    Speed(f64),
    /// The weather there is now may be asked for, or not any more.
    Live(bool),
    /// The loading is to stop.
    StopLoading,
    /// Something in the world is to be done.
    Do {
        /// What.
        action: Action,
        /// From a window, wherever the player is.
        afar: bool,
    },
    /// A command for the cab, as if its key were pressed and let go.
    Command(Command),
    /// The event of the scenery under a digit.
    SceneryEvent(u8),
    /// The player goes somewhere on foot at once.
    GoTo {
        /// Their feet.
        position: DVec3,
        /// Where they look, as in [`rsz_walk::Walker::yaw`].
        yaw: f64,
    },
    /// The player takes the seat in a cab at once.
    Sit {
        /// The vehicle.
        vehicle: VehicleId,
        /// The number of the cab.
        cab: u8,
    },
    /// The camera goes to a vehicle.
    LookAt(VehicleId),
    /// A named set of the rules of the drive.
    Realism(Realism),
    /// The report of the drive is to be saved.
    Report,
}

/// A board in the middle of the picture, with a title and a button to leave it by. Returns the room between them, and whether it is to
/// be left.
pub fn board(ui: &mut Ui, width: f32, height: f32, title: &str) -> (Rect, bool) {
    let whole = ui.canvas.whole();
    let margin = ui.px(24.0);
    let rect = whole.middle(
        ui.px(width).min(whole.width() - margin * 2.0),
        ui.px(height).min(whole.height() - margin * 2.0),
    );
    let mut room = ui.panel(rect);
    ui.title(&mut room, title);
    let mut foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(14.0));
    let button = foot.cut_right(ui.px(170.0));
    let text = ui.tr("menu.back");
    let left = ui.button(Id::of(("back", title)), button, &text, Look::Plain);
    (room, left || ui.take_key(NavKey::Escape))
}
