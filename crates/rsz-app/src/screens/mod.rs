// SPDX-License-Identifier: MPL-2.0
//! The screens and the boards of the game. Each is a function which draws itself with the kit and says what the player asked for.

pub mod credits;
pub mod hud;
pub mod keys;
pub mod loading;
pub mod pause;
pub mod settings;
pub mod weather;

use rsz_input::InputConfig;
use rsz_net::message::ChatScope;
use serde_json::Value as Json;

use crate::session::SessionAct;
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
    /// The session with others.
    Session,
    /// A line to write to them.
    Chat,
    /// The session is over.
    Over,
    /// Whether the microphone may be heard.
    Microphone,
    /// The saved drives.
    Drives,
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
    /// Something of the session.
    Session(SessionAct),
    /// Something to say to others in writing.
    Say(ChatScope, String),
    /// Once more to the session, with this password if there is one.
    JoinAgain(Option<String>),
    /// The microphone may be heard while its key is held.
    Microphone,
    /// This drive is to be saved under this name.
    Save(String),
    /// The same, and then out of the program.
    SaveAndQuit,
    /// On with a saved drive.
    GoOn(String),
    /// Away with a saved drive.
    DeleteDrive(String),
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
