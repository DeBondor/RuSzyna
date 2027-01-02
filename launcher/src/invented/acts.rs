// SPDX-License-Identifier: MPL-2.0
//! What is made up: drives, sessions, the computer and its troubles.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rsz_launcher_core::addons::{Archive, ScriptChoice};
use rsz_launcher_core::devices::PadPress;
use rsz_launcher_core::diagnosis::{Diagnosis, Finding, Repair, RepairOffer};
use rsz_launcher_core::launcher::{
    Cancel, Event, HardwareView, Request, Response, SceneryRow, SceneryView, SettingsView,
};
use rsz_launcher_core::play::{ClockTime, Ended, Session, Start};
use rsz_launcher_core::profile::{Drive, Drives, Mistakes, Mode, Program, Stop, Vehicle};
use rsz_launcher_core::run::{CrashNote, LastLog, SafeMode};
use rsz_launcher_core::saves::{SaveHeader, SaveKind, Saves};
use rsz_launcher_core::sessions::{Announcement, Comparison, Server};
use rsz_launcher_core::system::{Card, CardKind, Hardware};
use rsz_launcher_core::text::{Language, Level, Message, Notice, Result};
use rsz_launcher_core::train::TrainPlace;

use super::game::STATIONS;
use super::{Invented, QUALITY, Stand, records, say, zip};
use crate::answer;
use crate::backend::Backend as _;
use crate::memory::LastDrive;

fn notice(level: Level, message: Message) -> Notice {
    Notice { level, message }
}

impl Invented {
    /// Does what is asked. Every request is named here, so that a new one can't be forgotten.
    pub(super) fn act(
        &self,
        request: Request,
        cancel: &Cancel,
        tell: &(dyn Fn(Event) + Sync),
    ) -> Result<Response> {
        use Request as R;
        match request {
            // the launcher itself does it, in the folder of the invented world
            R::Texts {}
            | R::Begin { .. }
            | R::ChooseGame { .. }
            | R::FindGames {}
            | R::Library { .. }
            | R::Duties {}
            | R::Photos {}
            | R::Portrait(_)
            | R::Sceneries { .. }
            | R::Scenery { .. }
            | R::Timetable { .. }
            | R::Document { .. }
            | R::Vehicles(_)
            | R::VehicleSeries(_)
            | R::Vehicle { .. }
            | R::Picture { .. }
            | R::AddCar { .. }
            | R::CoupleTrain { .. }
            | R::TurnTrain { .. }
            | R::CheckTrain { .. }
            | R::TrainRoom { .. }
            | R::SavedTrains {}
            | R::SaveTrain { .. }
            | R::RemoveTrain { .. }
            | R::Saves {}
            | R::RenameSave { .. }
            | R::RemoveSave { .. }
            | R::Devices { .. }
            | R::ChangeDevice { .. }
            | R::Program {}
            | R::InstallProgram { .. }
            | R::InspectUpdate { .. }
            | R::UpdateProgram { .. }
            | R::RollBackProgram {}
            | R::Updates {}
            | R::LookForUpdate { .. }
            | R::FetchUpdate {}
            | R::InstallUpdate {}
            | R::DiscordLink { .. }
            | R::RemoveProgram { .. }
            | R::Addons {}
            | R::InspectAddon(_)
            | R::InstallAddon { .. }
            | R::EnableAddon { .. }
            | R::OrderAddons { .. }
            | R::UninstallAddon { .. }
            | R::RollBackAddon { .. }
            | R::DropOldAddon { .. }
            | R::CheckAddon { .. }
            | R::Preview(_)
            | R::ClassicPlan {}
            | R::ClassicApply { .. }
            | R::ClassicUndo {}
            | R::SearchSettings { .. }
            | R::ImportSettings {}
            | R::Keys { .. }
            | R::ChangeKeys { .. }
            | R::Profile {}
            | R::SetName { .. }
            | R::SetAvatar { .. }
            | R::RemoveDrive { .. }
            | R::ExportDrives { .. }
            | R::Servers {}
            | R::AddServer(_)
            | R::RemoveServer { .. }
            | R::ExportServers { .. } => self.real.handle(request, cancel, tell),

            R::State {} => self.state(cancel, tell),
            // the quality is chosen for the invented computer, not for this one
            R::Settings {} | R::ChangeSetting { .. } | R::ResetSetting { .. } | R::SetRealism { .. } => {
                self.settings(request, cancel, tell)
            }
            R::SuggestSettings {} => {
                let id = "graphics.quality".to_owned();
                let value = serde_json::to_value(QUALITY).unwrap_or_default();
                self.settings(Request::ChangeSetting { id, value }, cancel, tell)
            }
            // a list from the net isn't fetched
            R::ImportServers { from } if from.contains("://") => Err(say(
                "W tym świecie nie ma internetu. Wczytaj listę z pliku.",
                "This world has no internet. Take the list from a file.",
            )
            .into()),
            R::ImportServers { .. } => self.real.handle(request, cancel, tell),
            // the invented computer has nothing against it, whatever this one has
            R::CheckStart(start) => {
                self.quietly(Request::Preview(start))?;
                Ok(Response::Checked(Vec::new()))
            }
            R::WaitForPad {} => {
                Self::wait(cancel, self.of.drive.min(Duration::from_millis(900)));
                Ok(Response::Pressed(Some(PadPress {
                    device: super::PAD.to_owned(),
                    button: Some("west".to_owned()),
                    axis: None,
                    name: say("Lewy przycisk", "Left button"),
                })))
            }
            R::Play(start) => {
                self.quietly(Request::Preview(start.clone()))?;
                let host = matches!(start.session, Session::Host(_));
                self.drive(&start, host, Program::Ruszyna, cancel, tell)
            }
            R::ClassicPlay(start) => {
                let start = Start {
                    scenery: start.scenery,
                    vehicle: start.vehicle,
                    ..Start::default()
                };
                self.drive(&start, false, Program::Classic, cancel, tell)
            }
            R::LookAtSession { invitation, password } => {
                tell(Event::HostAsked {});
                Self::wait(cancel, self.of.drive.min(Duration::from_millis(600)));
                session(&invitation, password.is_some())
            }
            R::Hardware {} => Ok(Response::Hardware(Box::new(hardware()))),
            R::Diagnose {} => Ok(Response::Diagnosis(Box::new(self.diagnosis()))),
            R::Repair { repair } => {
                Self::wait(cancel, self.of.drive.min(Duration::from_millis(400)));
                self.repaired
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(repair);
                Ok(Response::Diagnosis(Box::new(self.diagnosis())))
            }
            R::Report { to } => {
                let report = report();
                if let Some(to) = to {
                    std::fs::write(&to, &report)
                        .map_err(|error| say("Nie można zapisać raportu.", &error.to_string()))?;
                }
                Ok(Response::Report(report))
            }
            R::LastLog { classic } => Ok(Response::Log(match self.of.stand {
                Stand::Ready | Stand::Crash => Some(last_log(classic, self.of.stand == Stand::Crash)),
                _ => None,
            })),
        }
    }

    fn state(&self, cancel: &Cancel, tell: &(dyn Fn(Event) + Sync)) -> Result<Response> {
        let mut answer = self.real.handle(Request::State {}, cancel, tell)?;
        if let Response::State(state) = &mut answer
            && self.of.stand == Stand::Crash
            && !self.is_repaired(&Repair::ForgetFailures)
        {
            state.crash = Some(crash());
            state.safe_mode = SafeMode::Low;
        }
        Ok(answer)
    }

    fn settings(&self, request: Request, cancel: &Cancel, tell: &(dyn Fn(Event) + Sync)) -> Result<Response> {
        let mut answer = self.real.handle(request, cancel, tell)?;
        if let Response::Settings(settings) = &mut answer {
            let SettingsView {
                suggested, reason, ..
            } = settings.as_mut();
            *suggested = QUALITY;
            *reason = reason_of_quality();
        }
        Ok(answer)
    }

    fn is_repaired(&self, repair: &Repair) -> bool {
        self.repaired
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(repair)
    }

    fn diagnosis(&self) -> Diagnosis {
        let offer = |level, message, repair: Option<Repair>| Finding {
            notice: notice(level, message),
            repair: repair.map(|repair| RepairOffer {
                text: repair.message(),
                repair,
            }),
        };
        let troubled = matches!(self.of.stand, Stand::Ready | Stand::Crash);
        let crashed = self.of.stand == Stand::Crash;
        let mut findings = Vec::new();
        if crashed {
            findings.push(offer(
                Level::Fault,
                say(
                    "Gra dwa razy z rzędu nie uruchomiła się do końca. Launcher proponuje tryb bezpieczny.",
                    "The game didn't get to its first picture twice in a row. The launcher offers the safe mode.",
                ),
                Some(Repair::ForgetFailures),
            ));
        }
        if troubled {
            findings.push(offer(
                Level::Warning,
                say(
                    "W pamięci podręcznej są uszkodzone pliki po przerwanej aktualizacji.",
                    "The cache has damaged files after an update which was cut short.",
                ),
                Some(Repair::ClearCache),
            ));
            findings.push(offer(
                Level::Note,
                say(
                    "Na dysku z grą zostało 11 GB. Na mapy cieni i dodatki to jeszcze wystarczy.",
                    "The disk with the game has 11 GB left. That is still enough for shadow maps and add-ons.",
                ),
                None,
            ));
        }
        findings.retain(|finding| {
            finding
                .repair
                .as_ref()
                .is_none_or(|offer| !self.is_repaired(&offer.repair))
        });
        Diagnosis {
            findings,
            crash: (crashed && !self.is_repaired(&Repair::ForgetFailures)).then(crash),
        }
    }

    /// Pretends to drive.
    fn drive(
        &self,
        start: &Start,
        host: bool,
        program: Program,
        cancel: &Cancel,
        tell: &(dyn Fn(Event) + Sync),
    ) -> Result<Response> {
        let began = crate::format::now();
        let step = (self.of.drive / 20).min(Duration::from_millis(300));
        for done in 0..4 {
            tell(Event::Progress {
                text: say("Szykuję skład", "Making up the train"),
                done,
                total: 4,
                item: start.scenery.clone(),
            });
            Self::wait(cancel, step);
        }
        tell(Event::Started {
            process: 1,
            notices: Vec::new(),
        });
        if host {
            tell(Event::Invitation(Announcement {
                process: 1,
                code: Some("K7PX-29QW-MT4C".to_owned()),
                link: link(1),
            }));
        }
        if !Self::wait(cancel, self.of.drive) {
            return Ok(Response::Ended(None));
        }
        let failed = self.of.stand == Stand::Crash && !self.crashed.swap(true, Ordering::Relaxed);
        if !failed {
            let folders = self.real.launcher().folders();
            let drives = Drives::open(folders.profile()?);
            let drive = Drive {
                began,
                seconds: 40 * 60,
                program,
                mode: if host { Mode::Host } else { Mode::Alone },
                scenery: start.scenery.clone(),
                train: "Os1101".to_owned(),
                vehicle: Some(series("le12", "LE12")),
                kilometres: Some(31.4),
                ..Drive::default()
            };
            if program == Program::Ruszyna {
                let log = records::log(4, &start.scenery, "Os1101", "le12-001", 31.4);
                drives.add_watched(&records::watched(&log, drive), &log)?;
            } else {
                drives.add(&drive)?;
            }
        }
        Ok(Response::Ended(Some(Box::new(Ended {
            began,
            seconds: 187,
            code: Some(i32::from(failed)),
            failed,
            notices: if failed {
                vec![notice(
                    Level::Fault,
                    say(
                        "Gra zakończyła się błędem podczas wczytywania scenerii.",
                        "The game ended with a fault while it read the scenery.",
                    ),
                )]
            } else {
                Vec::new()
            },
            crash: failed.then(crash),
            safe_mode: if failed { SafeMode::Low } else { SafeMode::Off },
        }))))
    }

    /// Fills the invented life: drives, servers, a train, add-ons and the last drive.
    pub(super) fn settle(&self, game: &Path) -> Result<()> {
        self.quietly(Request::SetName {
            name: "Zwrotniczka".to_owned(),
        })?;
        let rows = answer!(self.quietly(Request::Sceneries { search: String::new(), drivable: true }),
            Response::Sceneries(rows) => rows)?;
        self.drives(&rows)?;
        let card = hardware().hardware.cards.first().map(|card| card.name.clone());
        self.crashes(&card.unwrap_or_default(), crash())?;
        for (number, name) in [
            "Wieczorne jazdy w piątki",
            "Manewry dla dwojga",
            "Szkoła dyżurnych",
        ]
        .into_iter()
        .enumerate()
        {
            self.quietly(Request::AddServer(Server {
                name: name.to_owned(),
                invitation: link(number as u8 + 2),
            }))?;
        }
        if let Some(row) = rows.get(3) {
            let view = answer!(self.quietly(Request::Scenery { file: row.file.clone() }),
                Response::Scenery(view) => *view)?;
            self.remember_last(&view);
            self.saved_drives(&view)?;
            for train in view.trains.iter().take(2) {
                self.quietly(Request::SaveTrain {
                    name: format!("{} {}", title(&view), train.train.cars.len()),
                    cars: train.train.cars.clone(),
                })?;
            }
        }
        self.addons(game)
    }

    /// One drive the game has saved, one by hand with a picture, and one of a version nobody has yet.
    fn saved_drives(&self, view: &SceneryView) -> Result<()> {
        let saves = Saves::open(self.real.launcher().folders().saves()?);
        let now = crate::format::now();
        let picture = super::pictures::landscape(3);
        for (hours, kind, name, minute, kilometres) in [
            (3, SaveKind::Automatic, "", 41, 17.3),
            (27, SaveKind::ByHand, "Przed stromym podjazdem", 12, 8.4),
            (75, SaveKind::ByHand, "Manewry", 55, 1.9),
            (170, SaveKind::ByHand, "", 20, 42.0),
        ] {
            let header = SaveHeader {
                kind,
                name: name.to_owned(),
                saved: now.saturating_sub(hours * 3600),
                version: "0.1.0".to_owned(),
                scenery: view.file.clone(),
                train: "Os1101".to_owned(),
                vehicle: Some(series("le12", "LE12")),
                time: Some(ClockTime { hour: 14, minute }),
                seconds: 1800,
                kilometres,
                ..SaveHeader::default()
            };
            saves.write(header, b"invented", Some(&picture), None)?;
        }
        Ok(())
    }

    fn remember_last(&self, view: &SceneryView) {
        let language = self.of.language;
        let Some(row) = view.trains.iter().find(|row| row.train.drivable) else {
            return;
        };
        let start = Start {
            scenery: view.file.clone(),
            train: Some(TrainPlace {
                file: row.train.file.clone(),
                lines: row.train.lines,
            }),
            ..Start::default()
        };
        let last = LastDrive::new(
            &start,
            view.title.text(language).to_owned(),
            row.train.description.text(language).to_owned(),
            crate::format::now().saturating_sub(20 * 3600),
        );
        let mut memory = self.real.memory();
        memory.last = Some(last);
        memory.lessons.insert("first".to_owned());
        self.real.remember(&memory);
    }

    fn drives(&self, rows: &[SceneryRow]) -> Result<()> {
        let log = Drives::open(self.real.launcher().folders().profile()?);
        let now = crate::format::now();
        let engines = [
            ("le12", "LE12", 9),
            ("ze3", "ZE3", 5),
            ("ls9", "LS9", 3),
            ("lm2", "LM2", 2),
        ];
        // the newest first, and one of which the log knows nothing
        let recordings: Vec<_> = (0..3)
            .map(|place| {
                let file = rows
                    .get(place * 7 + 7)
                    .map_or("wierzbowo.scn", |row| row.file.as_str());
                self.record(file, 21 - place as u8)
            })
            .collect::<Result<_>>()?;
        self.record("szumin_debowa_012.scn", 18)?;
        // the oldest first, as they are written one after the other
        let all: Vec<_> = engines
            .into_iter()
            .flat_map(|(model, name, times)| (0..times).map(move |time| (model, name, time)))
            .zip(1_u64..)
            .collect();
        for ((model, name, time), number) in all.into_iter().rev() {
            let Some(row) = rows.get(number as usize * 7 % rows.len().max(1)) else {
                continue;
            };
            let faults = number % 5;
            let kilometres = 18.0 + (number * 13 % 60) as f64;
            let drive = Drive {
                began: now.saturating_sub(number * 41 * 3600 + 5000),
                seconds: 1500 + number * 331 % 3600,
                program: if number % 7 == 6 {
                    Program::Classic
                } else {
                    Program::Ruszyna
                },
                mode: [Mode::Alone, Mode::Alone, Mode::Host, Mode::Guest][number as usize % 4],
                scenery: row.title.text(self.of.language).to_owned(),
                train: format!("Os{}{:02}", 20 + number, time * 2 + 1),
                vehicle: Some(series(model, name)),
                kilometres: Some(kilometres),
                stops: STATIONS
                    .iter()
                    .cycle()
                    .skip(number as usize)
                    .take(3 + number as usize % 5)
                    .enumerate()
                    .map(|(place, station)| Stop {
                        station: (*station).to_owned(),
                        late: match place as u64 == faults {
                            true if number % 3 == 0 => 420,
                            true => 210,
                            false => 20,
                        },
                    })
                    .collect(),
                mistakes: Mistakes {
                    signals_passed: u32::from(number == 6),
                    speeding: if faults == 3 { 42.0 } else { 0.0 },
                    emergency_brakings: u32::from(faults == 2),
                    hard_couplings: u32::from(model == "lm2"),
                    crashed: number == 13,
                },
                recording: recordings.get(number as usize - 1).cloned(),
                ..Drive::default()
            };
            // the oldest ones are from before the black box
            if drive.program == Program::Ruszyna && number < 13 {
                let skin = format!("{model}-001");
                let watched = records::log(number, &drive.scenery, &drive.train, &skin, kilometres);
                log.add_watched(&records::watched(&watched, drive), &watched)?;
            } else {
                log.add(&drive)?;
            }
        }
        Ok(())
    }

    /// Three add-ons, made as archives beside the game and installed the usual way.
    fn addons(&self, game: &Path) -> Result<()> {
        let place = game.with_file_name("archives");
        let files =
            archives(&place).map_err(|error| say("Nie można zapisać archiwów.", &error.to_string()))?;
        for (number, path) in files.into_iter().take(3).enumerate() {
            let archive = Archive {
                path,
                ..Archive::default()
            };
            let scripts = ScriptChoice::LeaveOut;
            let view = answer!(self.quietly(Request::InstallAddon { archive, scripts }),
                Response::Addons(view) => view)?;
            if number == 2
                && let Some(addon) = view.addons.first()
            {
                self.quietly(Request::EnableAddon {
                    id: addon.id.clone(),
                    enabled: false,
                })?;
            }
        }
        Ok(())
    }
}

/// The invented archives: three for those who have add-ons, and two more to drop into the window, the last with a script.
pub fn archives(place: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let about = |id: &str, name: &str, version: &str, author: &str, words: &str| {
        format!(
            "id = \"{id}\"\nname = \"{name}\"\nversion = \"{version}\"\nauthors = [\"{author}\"]\nlicence = \"CC BY 4.0\"\n\
             description = \"{words}\"\nhomepage = \"https://example.org/{id}\"\n"
        )
    };
    let scenery = "//$n Zimowy szlak\n//$d Ta sama linia pod śniegiem.\ntime 6:20 06:00 16:00 endtime\nFirstInit\n\
                   trainset none t 0 0\n//$o Osobowy o świcie\nnode -1 0 a dynamic made/ze3 ze3-001 ze3 0 headdriver 0 0 \
                   enddynamic\nendtrainset\n";
    let winter = about(
        "zimowy-szlak",
        "Zimowy szlak",
        "1.2",
        "Tarcza",
        "Sceneria pod śniegiem i trzy pociągi.",
    );
    let sounds = about(
        "dzwieki-peronow",
        "Dźwięki peronów",
        "2.0",
        "Buforek",
        "Zapowiedzi, gwizdki i kroki.",
    );
    let rust = about(
        "patyna",
        "Patyna",
        "0.9",
        "Podkład",
        "Rdza i kurz dla wagonów towarowych.",
    );
    let newer = about(
        "zimowy-szlak",
        "Zimowy szlak",
        "1.3",
        "Tarcza",
        "Dochodzi czwarty pociąg i zaspy.",
    );
    let scripted = about(
        "semafory-na-mgle",
        "Semafory we mgle",
        "1.0",
        "Semafor",
        "Mgła, która gęstnieje nad rzeką.",
    );
    let skins =
        "!=E,ge1\nge1-900.mat=ge1,GE1,ge1-0//v1,GE1-900,RSZ,Szumin,02.05.1995,Warsztat,Podkład,Podkład\n";
    let script = "-- mgła nad rzeką\nlocal function fog()\n    set_visibility(180)\nend\nevery(60, fog)\n";
    let readme = "Rozpakuj do folderu gry.\r\nMiłej jazdy!\r\n";
    type Files<'f> = Vec<(&'f str, &'f [u8])>;
    let all: [(&str, Files); 5] = [
        (
            "zimowy_szlak_1.2.zip",
            vec![
                ("ruszyna-addon.toml", winter.as_bytes()),
                ("scenery/zimowy_szlak.scn", scenery.as_bytes()),
                ("docs/zimowy_szlak.txt", readme.as_bytes()),
            ],
        ),
        (
            "dzwieki_peronow.zip",
            vec![
                ("ruszyna-addon.toml", sounds.as_bytes()),
                ("sounds/horn.ogg", b"another"),
                ("sounds/platform.ogg", b"steps"),
            ],
        ),
        (
            "patyna.zip",
            vec![
                ("ruszyna-addon.toml", rust.as_bytes()),
                ("dynamic/made/ge1/textures.txt", skins.as_bytes()),
                ("sounds/horn.ogg", b"rusty"),
            ],
        ),
        (
            "zimowy_szlak_1.3.zip",
            vec![
                ("ruszyna-addon.toml", newer.as_bytes()),
                ("scenery/zimowy_szlak.scn", scenery.as_bytes()),
                ("scenery/zaspy.scm", b"// drifts\n"),
                ("docs/zimowy_szlak.txt", readme.as_bytes()),
            ],
        ),
        (
            "semafory_we_mgle.zip",
            vec![
                ("ruszyna-addon.toml", scripted.as_bytes()),
                ("scenery/mgla.scm", b"// fog\n"),
                ("scripts/mgla.lua", script.as_bytes()),
                ("sounds/horn.ogg", b"foggy"),
                ("readme.txt", readme.as_bytes()),
            ],
        ),
    ];
    std::fs::create_dir_all(place)?;
    let mut paths = Vec::new();
    for (name, files) in all {
        let path = place.join(name);
        std::fs::write(&path, zip(&files))?;
        paths.push(path);
    }
    Ok(paths)
}

fn title(view: &SceneryView) -> &str {
    view.title.text(Language::Polish)
}

fn series(model: &str, name: &str) -> Vehicle {
    Vehicle {
        folder: format!("made/{model}"),
        model: model.to_owned(),
        skin: Some(format!("{model}-001")),
        series: name.to_owned(),
    }
}

/// A link to nowhere: the address is one of those which exist for examples.
pub(super) fn link(number: u8) -> String {
    format!(
        "ruszyna://join/{}?at=192.0.2.1:7000",
        format!("{number:02x}").repeat(32)
    )
}

fn session(invitation: &str, password: bool) -> Result<Response> {
    if password {
        return Err(say("Hasło jest niewłaściwe.", "The password is wrong.").into());
    }
    let same = invitation.contains(&"02".repeat(32));
    let differences = if same {
        Vec::new()
    } else {
        vec![
            say(
                "Gospodarz ma dodatek „Dźwięki peronów” w wersji 2.1, a Ty 2.0.",
                "The host has version 2.1 of the add-on „Dźwięki peronów”, you have 2.0.",
            ),
            say(
                "Gospodarz ma inną wersję pliku scenery/mijanka.scm.",
                "The host has another version of the file scenery/mijanka.scm.",
            ),
        ]
    };
    let comparison = Comparison {
        scenery: "Szumin – Dębowa Góra".to_owned(),
        build: "0.1.0".to_owned(),
        players: vec!["Ola".to_owned(), "Kuba".to_owned()],
        seconds: 78 * 60,
        same,
        count: differences.len() as u32,
        differences,
        missing: if same {
            Vec::new()
        } else {
            vec!["Nocne rozjazdy".to_owned()]
        },
    };
    Ok(Response::Session {
        message: comparison.message(),
        comparison,
    })
}

fn reason_of_quality() -> Message {
    say(
        "Karta ma 8 GB własnej pamięci. Wysoka jakość utrzyma na niej płynny obraz.",
        "The card has 8 GB of its own memory. High quality will stay smooth on it.",
    )
}

fn hardware() -> HardwareView {
    HardwareView {
        hardware: Hardware {
            system: "Windows 11 Home".to_owned(),
            processor: "Procesor Tarcza 5600".to_owned(),
            cores: 6,
            threads: 12,
            avx2: true,
            memory: 16 << 30,
            free_memory: 9 << 30,
            cards: vec![Card {
                name: "Karta Semafor 3060".to_owned(),
                kind: CardKind::Discrete,
                memory: Some(8 << 30),
                driver: Some("32.0.15".to_owned()),
                ..Card::default()
            }],
        },
        notices: vec![notice(
            Level::Note,
            say(
                "Sterownik karty ma ponad rok. Nowszy bywa szybszy.",
                "The driver of the card is more than a year old. A newer one may be faster.",
            ),
        )],
        suggested: QUALITY,
        reason: reason_of_quality(),
    }
}

fn crash() -> CrashNote {
    CrashNote {
        at: crate::format::now().saturating_sub(2 * 3600),
        build: "0.1.0".to_owned(),
        message: "a texture of the scenery has no picture in it".to_owned(),
        place: "crates/rsz-texture/src/lib.rs:120".to_owned(),
        trace: "0: rsz_texture::decode\n1: rsz_app::load\n2: main".to_owned(),
    }
}

fn last_log(classic: bool, crashed: bool) -> LastLog {
    let mut lines = vec![
        "00:00.000 RuSzyna 0.1.0".to_owned(),
        "00:00.112 the graphics card is ready".to_owned(),
        "00:01.870 reading the scenery szumin_debowa_012.scn".to_owned(),
        "00:04.305 412 vehicles, 1873 tracks, 96 signals".to_owned(),
    ];
    if classic {
        lines.insert(0, "Starting MaSzyna rail vehicle simulator".to_owned());
    }
    let errors = if crashed {
        vec!["00:04.411 a texture of the scenery has no picture in it".to_owned()]
    } else {
        Vec::new()
    };
    lines.extend(errors.clone());
    LastLog {
        at: crate::format::now().saturating_sub(2 * 3600),
        lines,
        errors,
    }
}

fn report() -> String {
    "RuSzyna 0.1.0\nWindows 11 Home, 16 GB\nKarta Semafor 3060, 8 GB, 32.0.15\n\nMaSzyna 2026-12-20\n\nAdd-ons\n  Zimowy szlak 1.2\n  \
     Dźwięki peronów 2.0\n\nLast run\n  187 s, no faults\n"
        .to_owned()
}
