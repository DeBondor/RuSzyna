// SPDX-License-Identifier: MPL-2.0
//! The screens and the boards of the game. Each is a function which draws itself with the kit and says what the player asked for.

pub mod aid;
pub mod conductor;
pub mod credits;
pub mod debug;
pub mod drive;
pub mod hands;
pub mod hud;
pub mod keys;
pub mod levers;
pub mod line;
pub mod loading;
pub mod map;
pub mod page;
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
use crate::world::running::panels::PanelAct;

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
    /// Whether the player means to go to the session they chose in Discord.
    Invited,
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
    /// The whole task, and all that was said.
    Task,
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
    /// The debug window.
    Debug,
    /// Timetable and cab screens on a phone or tablet in the local network.
    Phone,
}

impl Menu {
    /// It is a window during the drive: the world goes on, and the keys of the vehicle work beside it.
    pub fn is_window(self) -> bool {
        matches!(
            self,
            Self::Map | Self::Trains | Self::Vehicle | Self::Hands | Self::Conductor | Self::Debug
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
    /// No more of the lesson of driving.
    StopLesson,
    /// Back to the game.
    Resume,
    /// Another screen on top.
    Open(Menu),
    /// Another part of the settings in the place of this one.
    Turn(Menu),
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
    /// To the session which was chosen in Discord.
    Visit {
        /// This drive is to be saved before.
        saves: bool,
    },
    /// Not to the session which was chosen in Discord.
    Stay,
    /// The answer to a friend who asks in Discord to come.
    Friend {
        /// Their number there.
        id: String,
        /// They may come.
        admits: bool,
    },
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
    /// Something of the debug window.
    Panels(PanelAct),
    /// The drive which runs is to go by the rules in the settings.
    UseRules,
    /// A named set of the rules of the drive.
    Realism(Realism),
    /// The report of the drive is to be saved.
    Report,
    /// Forget recorded driver crashes and try left-out effects again.
    RetryEffects,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Ui;
    use std::sync::Arc;

    use crate::game::scale_for;
    use crate::screens::panels::{Amount, Panels};
    use crate::text::say;
    use crate::ui::UiInput;
    use crate::world::running::facts::Facts;
    use crate::world::running::facts::ahead::{AheadFacts, Lamps, Signal, Station, Step};
    use crate::world::running::facts::aid::AidFacts;
    use crate::world::running::facts::hands::{HandFacts, HandThing};
    use crate::world::running::facts::trains::{DrivenBy, KeyEvent, TrainFact, TrainFacts};
    use crate::world::scene::{DrivingScene, WeatherScene};
    use rsz_core::End;
    use rsz_core::glam::Vec2;
    use rsz_launcher_core::settings::Settings;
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

    fn driving() -> (DrivingScene, Facts) {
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
        let ahead = AheadFacts {
            reach: 4000.0,
            limits: vec![
                Step {
                    at: 0.0,
                    speed: Some(120.0),
                },
                Step {
                    at: 1480.0,
                    speed: Some(40.0),
                },
            ],
            signals: vec![Signal {
                at: 1480.0,
                lamps: Lamps::SUBSTITUTE,
            }],
            stations: vec![Station {
                at: 2900.0,
                name: "Strzemieszyce Wielkie Towarowe".into(),
                stops: true,
            }],
            vehicle: Some(88.8),
            ..AheadFacts::default()
        };
        let facts = Facts {
            aid: Some(Arc::new(aid)),
            ahead: Some(Arc::new(ahead)),
            ..Facts::default()
        };
        (driving, facts)
    }

    /// At every size of a screen, every scale and in both languages no word of ours is cut off, and every panel is in the picture.
    #[test]
    fn nothing_is_cut_off_at_any_size_scale_or_language() {
        let settings = Settings::default();
        let pages: Vec<Box<dyn pages::Page>> = vec![Box::new(Panels::default())];
        let sections = settings::all_sections(&settings, &pages);
        let count = sections.len();
        let part = |ui: &mut Ui, section, menu| {
            settings::frame(ui, &mut settings::State::at(section), &sections, menu)
        };
        let task = say("difficulty.full_help");
        let service = timetable::example();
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
            aid: Amount::Full,
            engine: true,
            ..Panels::default()
        };
        let mut faults = std::collections::BTreeMap::new();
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
                                    lesson: true,
                                    left_out: &[],
                                    task: Some(&task),
                                };
                                let parts = ["15:33", "TMS 552346", "ST43-R004", "118 t"];
                                let parts = parts.map(str::to_owned);
                                pause::show(ui, "Macierzewo – Janiszew Towarowy", &parts, more);
                            }),
                        ),
                        (
                            "pause with left_out".into(),
                            Box::new(|ui| {
                                let more = pause::More {
                                    left_out: &["sky volume", "windscreen"],
                                    ..pause::More::default()
                                };
                                pause::show(ui, "Testowo", &["15:33".into()], more);
                            }),
                        ),
                        (
                            "difficulty".into(),
                            Box::new(|ui| {
                                let (room, _) = part(ui, 0, Menu::Realism);
                                realism::show(ui, room, &settings, None);
                            }),
                        ),
                        (
                            "keys".into(),
                            Box::new(|ui| {
                                let (room, _) = part(ui, 0, Menu::Keys);
                                let mut state = keys::State::new(InputConfig::default());
                                keys::show(ui, room, &mut state, "");
                            }),
                        ),
                        (
                            "devices".into(),
                            Box::new(|ui| {
                                let (room, _) = part(ui, 0, Menu::Devices);
                                let mut state = crate::devices::screen::State::default();
                                crate::devices::screen::show(ui, room, &mut state, &InputConfig::default());
                            }),
                        ),
                        (
                            "task".into(),
                            Box::new(|ui| {
                                let mut journal = task::Journal::default();
                                journal.add(task::Entry {
                                    at: 0.0,
                                    text: say("say.effects_retried"),
                                    spoken: false,
                                });
                                task::page(ui, Some(&service), &journal);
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
                                let shown = aid::Shown {
                                    panels: &panels,
                                    driving: &driving,
                                    facts: &aid,
                                    moment: 0.0,
                                    moved: &levers::Moved::default(),
                                    right: size.x - 28.0,
                                };
                                aid::show(ui, &shown);
                            }),
                        ),
                        (
                            "hands".into(),
                            Box::new(|ui| {
                                hands::show(ui, Some(&hands), size.y);
                            }),
                        ),
                        (
                            "trains".into(),
                            Box::new(|ui| {
                                let shown = trains::Shown {
                                    facts: Some(&trains),
                                    eyes: DVec3::ZERO,
                                    keys: std::array::from_fn(|digit| Some(format!("Shift + {digit}"))),
                                    foot: size.y,
                                };
                                trains::show(ui, &shown);
                            }),
                        ),
                    ];
                    for half in 0..2 {
                        let panel = &panel;
                        all.push((
                            format!("vehicle {half}"),
                            Box::new(move |ui| {
                                vehicle::show(ui, Some(panel), &mut half.clone(), size.y);
                            }),
                        ));
                    }
                    for enabled in [true, false] {
                        all.push((
                            format!("debug {enabled}"),
                            Box::new(move |ui| {
                                let page = debug::tests::example(enabled);
                                let mut state = debug::tests::patient(page.kind);
                                debug::show(ui, &mut state, Some(&page), size.y);
                            }),
                        ));
                    }
                    for (name, draw) in crate::session::screens::examples() {
                        all.push((name.into(), draw));
                    }
                    for leaving in [false, true] {
                        let log = &log;
                        all.push((
                            format!("drive {leaving}"),
                            Box::new(move |ui| {
                                let shown = drive::Shown {
                                    title: "Macierzewo – Janiszew Towarowy",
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
                        let (settings, sections) = (&settings, &sections);
                        all.push((
                            format!("settings {section}"),
                            Box::new(move |ui| {
                                let mut state = settings::State::at(section);
                                let (room, _) = settings::frame(ui, &mut state, sections, Menu::Settings);
                                settings::show(ui, room, &mut state, settings, sections, &[]);
                            }),
                        ));
                    }
                    for (name, draw) in &mut all {
                        let mut ui = Ui::default();
                        ui.set_look(language, scale_for(size, scale), 0.65);
                        // everything is there at once
                        ui.begin(size, UiInput::default(), 0.0);
                        ui.motion.arrive();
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
