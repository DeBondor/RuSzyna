// SPDX-License-Identifier: MPL-2.0
//! The screens and the boards of the game. Each is a function which draws itself with the kit and says what the player asked for.

pub mod aid;
pub mod conductor;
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
pub mod vehicle;
pub mod weather;

use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_input::{Command, InputConfig};
use rsz_launcher_core::settings::Realism;
use rsz_net::message::ChatScope;
use rsz_sim::Action;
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
    /// Desks, head tracking, other programs.
    Devices,
    /// Which keys to begin with, asked at the first start.
    Layout,
    /// The map.
    Map,
    /// The trains, and the events on keys.
    Trains,
    /// The panel of a vehicle.
    Vehicle,
    /// What can be done at the vehicle beside the player.
    Hands,
    /// The doors and the signal to go of the train the player is in.
    Conductor,
    /// The difficulty.
    Realism,
    /// The drive up to now.
    Drive,
}

impl Menu {
    /// It is a window during the drive: the world goes on, and the keys of the vehicle work beside it.
    pub fn is_window(self) -> bool {
        matches!(
            self,
            Self::Map | Self::Trains | Self::Vehicle | Self::Hands | Self::Conductor
        )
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
    /// The keys to begin with.
    Layout(rsz_input::KeyLayout),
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
    /// The panel of a vehicle is to be opened.
    Inspect(VehicleId),
    /// The physics of a vehicle is to be written down, or not any more.
    LogPhysics {
        /// The vehicle.
        vehicle: VehicleId,
        /// To begin.
        on: bool,
    },
    /// The drive which runs is to go by the rules in the settings.
    UseRules,
    /// A named set of the rules of the drive.
    Realism(Realism),
    /// The report of the drive is to be saved.
    Report,
    /// Forget recorded driver crashes and try left-out effects again.
    RetryEffects,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::game::scale_for;
    use crate::screens::panels::{Amount, Panels};
    use crate::text::{say, say_with};
    use crate::ui::UiInput;
    use crate::world::running::facts::aid::{AidFacts, SignalAhead};
    use crate::world::running::facts::hands::{HandFacts, HandThing};
    use crate::world::running::facts::trains::{DrivenBy, KeyEvent, TrainFact, TrainFacts};
    use crate::world::scene::{DrivingScene, WeatherScene};
    use rsz_core::End;
    use rsz_core::glam::Vec2;
    use rsz_launcher_core::settings::{Settings, sections};
    use rsz_launcher_core::text::Language;

    /// What a screen is drawn by.
    type Draw<'d> = Box<dyn FnMut(&mut Ui) + 'd>;

    fn hands_facts() -> HandFacts {
        let thing = |name, state, does, refused| HandThing {
            name: say(name),
            state: say(state),
            does: say(does),
            action: Action::LeaveCab(rsz_sim::Leaving::Braked),
            refused,
        };
        HandFacts {
            vehicle: VehicleId(1),
            name: "EN57AL-1230RA".into(),
            end: End::Rear,
            neighbour: Some("EN57AL-1230RB".into()),
            gap: None,
            things: vec![
                thing("hands.coupler", "hands.broken", "hands.uncouple", None),
                thing(
                    "hands.high_voltage",
                    "hands.joined",
                    "hands.part",
                    Some(crate::world::running::facts::hands::refusal(
                        rsz_sim::Refusal::Stretched,
                    )),
                ),
                thing(
                    "hands.setting",
                    "hands.setting_rapid_magnetic",
                    "hands.change",
                    None,
                ),
            ],
        }
    }

    fn trains_facts() -> TrainFacts {
        TrainFacts {
            trains: vec![TrainFact {
                vehicle: VehicleId(7),
                cab: Some(1),
                train: "ROJ33147".into(),
                name: "EN76-001A".into(),
                to: "Kociary Południe".into(),
                next: "Dębica Towarowa".into(),
                driver: DrivenBy::Me,
                speed: 120.0,
                vehicles: 4,
                length: 75.0,
                position: DVec3::ZERO,
            }],
            events: vec![KeyEvent {
                key: 1,
                does: vec!["uruchom test radiotelefonu".into()],
                more: true,
            }],
        }
    }

    fn driving() -> (DrivingScene, AidFacts) {
        let driving = DrivingScene {
            speed: 118.0,
            limit: Some(120.0),
            next: Some((40.0, 2900.0)),
            independent_brake: Some(10.0),
            direction: 0,
            ..DrivingScene::default()
        };
        let aid = AidFacts {
            grade: Some(-12.5),
            signal: Some(SignalAhead {
                distance: 1480.0,
                aspect: rsz_map::Aspect::Crossing { speed: Some(20.0) },
            }),
            obstacle: Some(88.8),
            exchange: Some(120.0),
            voltage: Some(3312.0),
            current: Some(-1234.0),
            force: Some(-240.0),
            dynamic_brake: Some(100),
            vigilance: true,
            cab_signal: true,
            braked: true,
            slips: true,
            ..AidFacts::default()
        };
        (driving, aid)
    }

    /// At every size of a screen, every scale and in both languages no word of ours is cut off, and every panel is in the picture.
    #[test]
    fn nothing_is_cut_off_at_any_size_scale_or_language() {
        let settings = Settings::default();
        let pages: Vec<Box<dyn pages::Page>> = vec![Box::new(Panels::default())];
        let count = sections(&settings).len() + pages.len();
        let (driving, aid) = driving();
        let (hands, trains) = (hands_facts(), trains_facts());
        let panel = vehicle::example();
        let weather = WeatherScene::default();
        let log = Arc::new(rsz_record::drive::DriveLog {
            kilometres: 12.0,
            computer_kilometres: 3.0,
            energy_kwh: Some(1200.0),
            braking_kwh: 100.0,
            derailed: true,
            scenery: "l053_poranek.scn".into(),
            vehicle: "ep07-424".into(),
            ..Default::default()
        });
        let panels = Panels {
            timetable: Amount::Full,
            ..Panels::default()
        };
        let mut faults = std::collections::BTreeMap::new();
        let file = "testowo_jazda_2026-12-24_22-59-59.html";
        let written = say_with("say.report_written", &[("file", file)]);
        for size in [[1280.0, 720.0], [1920.0, 1080.0], [2560.0, 1440.0]].map(Vec2::from) {
            for scale in [0.75, 1.0, 1.25, 1.5, 1.75, 2.0] {
                for language in [Language::Polish, Language::English] {
                    let mut all: Vec<(String, Draw<'_>)> = vec![
                        (
                            "pause".into(),
                            Box::new(|ui| {
                                let more = pause::More {
                                    drives: true,
                                    session: true,
                                    left_out: &[],
                                };
                                drop(pause::show(ui, "Testowo", Some(&written), more));
                            }),
                        ),
                        (
                            "pause with left_out".into(),
                            Box::new(|ui| {
                                let more = pause::More {
                                    drives: false,
                                    session: false,
                                    left_out: &["sky volume", "windscreen"],
                                };
                                drop(pause::show(ui, "Testowo", None, more));
                            }),
                        ),
                        (
                            "difficulty".into(),
                            Box::new(|ui| {
                                realism::show(ui, &settings, None);
                            }),
                        ),
                        (
                            "weather".into(),
                            Box::new(|ui| {
                                let live = rsz_weather::live::Status::Off;
                                weather::show(ui, &mut weather::State::default(), &weather, 1.0, &live);
                            }),
                        ),
                        (
                            "aid".into(),
                            Box::new(|ui| {
                                aid::show(ui, &panels, &driving, Some(&aid));
                            }),
                        ),
                        (
                            "hands".into(),
                            Box::new(|ui| {
                                hands::show(ui, Some(&hands));
                            }),
                        ),
                        (
                            "trains".into(),
                            Box::new(|ui| {
                                let shown = trains::Shown {
                                    facts: Some(&trains),
                                    eyes: DVec3::ZERO,
                                    keys: std::array::from_fn(|digit| Some(format!("Shift + {digit}"))),
                                };
                                trains::show(ui, &shown);
                            }),
                        ),
                    ];
                    all.push((
                        "vehicle".into(),
                        Box::new(|ui| {
                            vehicle::show(ui, Some(&panel));
                        }),
                    ));
                    for (name, draw) in crate::session::screens::examples() {
                        all.push((name.into(), draw));
                    }
                    for leaving in [false, true] {
                        let log = &log;
                        all.push((
                            format!("drive {leaving}"),
                            Box::new(move |ui| {
                                let shown = drive::Shown {
                                    log: Some(log),
                                    leaving,
                                    saves: true,
                                    saved: None,
                                };
                                drive::show(ui, &mut drive::State::default(), &shown);
                            }),
                        ));
                    }
                    for section in 0..count {
                        let (settings, pages) = (&settings, &pages);
                        all.push((
                            format!("settings {section}"),
                            Box::new(move |ui| {
                                let mut state = settings::State::at(section);
                                settings::show(ui, &mut state, settings, pages, &[]);
                            }),
                        ));
                    }
                    for (name, draw) in &mut all {
                        let mut ui = Ui::default();
                        ui.set_look(language, scale_for(size, scale), 0.65);
                        ui.begin(size, UiInput::default(), 0.0);
                        draw(&mut ui);
                        let at = format!("{name} at {size} with {scale} in {language:?}");
                        if !ui.canvas.cut.is_empty() {
                            faults.insert(ui.canvas.cut.clone(), at.clone());
                        }
                        assert!(ui.canvas.quads.len() > 10, "{at}");
                        for panel in ui.panels_drawn() {
                            assert!(
                                panel.min.cmpge(Vec2::ZERO).all() && panel.max.cmple(size).all(),
                                "{at}: {panel:?}"
                            );
                        }
                    }
                }
            }
        }
        assert!(faults.is_empty(), "{faults:#?}");
    }
}
