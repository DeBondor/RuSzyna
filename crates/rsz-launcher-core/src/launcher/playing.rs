// SPDX-License-Identifier: MPL-2.0
//! Requests which start a game.

use std::time::{Duration, Instant};

use super::{Asker, Event, Launcher, Request, Response, lock};
use crate::classic::Consent;
use crate::diagnosis::{Repair, Subject, diagnose, repair_files};
use crate::play::{
    Choice, ClassicStart, Ended, Password, Prepared, Session, Start, prepare, prepare_classic, start_classic,
    start_ruszyna,
};
use crate::profile::{Drive, Drives, Program, Vehicle};
use crate::sessions::{announcement, compare, peek, read_invitation, withdraw};
use crate::text::{Level, Notice, Result, say};
use crate::train::Car;

/// How often the game is asked for its invitation.
const LOOK: Duration = Duration::from_secs(1);
/// A shorter time in the original isn't a drive.
const SHORTEST_DRIVE: u64 = 60;

impl Launcher {
    fn prepared(&self, start: &Start) -> Result<Prepared> {
        let content = self.content(false)?;
        let choice = Choice {
            game: &content.of.0,
            vfs: &content.vfs,
            library: &content.library,
        };
        let (mut player, _) = crate::profile::load(&self.folders.profile()?)?;
        if player.name.is_empty() && !matches!(start.session, Session::Alone) {
            say!("profile.nameless")
                .text(self.language())
                .clone_into(&mut player.name);
        }
        let mut prepared = prepare(start, &choice, &self.folders, &player.name)?;
        if let Some(home) = &self.options.home {
            let mut arg = std::ffi::OsString::from("--home=");
            arg.push(std::path::absolute(home).unwrap_or_else(|_| home.clone()));
            prepared.args.push(arg);
        }
        Ok(prepared)
    }

    pub(super) fn preview(&self, start: &Start) -> Result<Response> {
        let prepared = self.prepared(start)?;
        let program = self.program().unwrap_or_else(|| super::PROGRAMS[0].into());
        let args = prepared.args.iter().map(|arg| arg.to_string_lossy().into_owned());
        Ok(Response::CommandLine(
            std::iter::once(program.display().to_string())
                .chain(args)
                .collect(),
        ))
    }

    /// What can be known before a start: whether there is anything to start, what the list of drivers says, the memory and the room on
    /// the disk. A wish which can't be fulfilled is a failure, as it would be of the start itself.
    pub(super) fn check_start(&self, start: &Start) -> Result<Response> {
        if self.program().is_none() {
            return Err(say!("play.no_program").into());
        }
        let mut notices = self.prepared(start)?.notices;
        notices.extend(self.driver_notices());
        notices.extend(self.room_notice(start)?);
        let today = crate::date::Date::of(crate::date::now());
        // of what is only good to know the page on the computer tells
        let of_computer = self.hardware().notices(today).into_iter();
        notices.extend(of_computer.filter(|notice| notice.level > Level::Note));
        notices.extend(crate::diagnosis::room_notice(&self.folders));
        let crashed = crate::run::DriverGuard::known_current(
            &self.folders.logs()?,
            self.hardware(),
            env!("CARGO_PKG_VERSION"),
        )?;
        if !crashed.is_empty() {
            notices.push(Notice {
                level: Level::Note,
                message: say!("play.left_out", names = crate::run::effects_message(&crashed)),
            });
        }
        notices.sort_by_key(|notice| std::cmp::Reverse(notice.level));
        Ok(Response::Checked(notices))
    }

    /// Whether a train the player has changed is too long for the place it begins at. Those of a scenery are as their author wants them.
    pub(super) fn room_notice(&self, start: &Start) -> Result<Option<Notice>> {
        let is_elsewhere = start.saved.is_some() || matches!(start.session, Session::Join(_));
        let (Some(cars), Some(place), false) = (&start.cars, &start.train, is_elsewhere) else {
            return Ok(None);
        };
        let content = self.content(false)?;
        let mut report = crate::train::check(cars, &content.library);
        report.stand_on(content.room_soon(&start.scenery, place));
        let mut notices = report.notices.into_iter();
        // the player is to be asked, and not only told
        Ok(notices
            .find(|notice| notice.message.key == crate::train::NO_ROOM)
            .map(|notice| Notice {
                level: Level::Fault,
                ..notice
            }))
    }

    pub(super) fn play(&self, start: &Start, asker: Asker<'_>) -> Result<Response> {
        let program = self.program().ok_or_else(|| say!("play.no_program"))?;
        let prepared = self.prepared(start)?;
        let logs = self.folders.logs()?;
        withdraw(&logs);
        // the card belongs to the game now
        let _hold = self.painter.hold();
        let running = start_ruszyna(&program, &prepared)?;
        let process = running.process();
        (asker.tell)(Event::Started {
            process,
            notices: prepared.notices,
        });
        let mut shown = None;
        let mut looked = Instant::now();
        let ended = running.wait(&self.folders, None, &mut || {
            if looked.elapsed() >= LOOK {
                looked = Instant::now();
                let now = announcement(&logs, process);
                if now.is_some() && now != shown {
                    shown.clone_from(&now);
                    now.into_iter()
                        .for_each(|now| (asker.tell)(Event::Invitation(now)));
                }
            }
            asker.go_on()
        })?;
        let Some(mut ended) = ended else {
            return Ok(Response::Ended(None));
        };
        withdraw(&logs);
        self.report_ended(Program::Ruszyna, &mut ended)?;
        self.tidy_recordings();
        Ok(Response::Ended(Some(Box::new(ended))))
    }

    pub(super) fn classic_play(&self, start: &ClassicStart, asker: Asker<'_>) -> Result<Response> {
        let content = self.content(false)?;
        let game = &content.of.0;
        let choice = Choice {
            game,
            vfs: &content.vfs,
            library: &content.library,
        };
        let classic = self.classic(game)?;
        // one the last game has left, if the launcher was closed before it
        classic.remove_scenario()?;
        let mut prepared = prepare_classic(start, &choice, &self.folders, &classic)?;
        // the original sees only the add-ons in its own folder
        let version = self.game()?.1.version.line().unwrap_or_default();
        let as_chosen = self.with_store(|store| {
            let wants_none = store.addons().iter().all(|addon| !addon.enabled);
            Ok((wants_none && classic.applied()?.is_none()) || classic.plan(store, &version)?.up_to_date)
        });
        if !as_chosen.unwrap_or(true) {
            prepared.notices.push(Notice {
                level: Level::Warning,
                message: say!("classic.not_up_to_date"),
            });
        }
        let _hold = self.painter.hold();
        let started = start_classic(game, &prepared);
        let running = match started {
            Ok(running) => running,
            Err(failure) => {
                classic.remove_scenario()?;
                return Err(failure);
            }
        };
        (asker.tell)(Event::Started {
            process: running.process(),
            notices: prepared.notices,
        });
        let ended = running.wait(&self.folders, Some(game), &mut || asker.go_on())?;
        let Some(mut ended) = ended else {
            // the scenario stays for the game, and is taken away before the next one
            return Ok(Response::Ended(None));
        };
        classic.remove_scenario()?;
        self.note_classic_drive(start, &ended)?;
        self.report_ended(Program::Classic, &mut ended)?;
        Ok(Response::Ended(Some(Box::new(ended))))
    }

    /// Of a drive in the original only the time is known.
    pub(super) fn note_classic_drive(&self, start: &ClassicStart, ended: &Ended) -> Result<()> {
        if ended.seconds < SHORTEST_DRIVE {
            return Ok(());
        }
        let content = self.content(false)?;
        let scenery = content.library.scenery(&start.scenery);
        let place = start.train.as_ref();
        let train = scenery
            .zip(place)
            .and_then(|(scenery, place)| scenery.train(&place.file, place.lines.0));
        let cars: &[Car] = start
            .cars
            .as_deref()
            .or(train.map(|train| train.cars.as_slice()))
            .unwrap_or_default();
        let driven = match &start.vehicle {
            Some(name) => cars.iter().find(|car| car.name.eq_ignore_ascii_case(name)),
            None => cars.iter().find(|car| car.crew.drives()).or(cars.first()),
        };
        let vehicle = driven.filter(|_| !start.on_foot).map(|car| Vehicle {
            folder: car.folder.clone(),
            model: car.model.clone(),
            skin: car.skin.clone(),
            series: content
                .library
                .series(&car.folder, &car.model, car.skin.as_deref()),
        });
        let drive = Drive {
            began: ended.began,
            seconds: ended.seconds,
            program: Program::Classic,
            scenery: scenery.map_or_else(|| start.scenery.clone(), |scenery| scenery.file.clone()),
            train: train
                .and_then(|train| train.timetable.clone())
                .unwrap_or_default(),
            vehicle,
            ..Drive::default()
        };
        Drives::open(self.folders.profile()?).add(&drive)?;
        Ok(())
    }

    pub(super) fn classic_plan(&self) -> Result<Response> {
        let root = self.usable_game()?;
        let version = self.game()?.1.version.line().unwrap_or_default();
        let classic = self.classic(&root)?;
        Ok(Response::ClassicPlan(Box::new(
            self.with_store(|store| classic.plan(store, &version))?,
        )))
    }

    pub(super) fn classic_apply(&self, consent: &Consent, asker: Asker<'_>) -> Result<Response> {
        let root = self.usable_game()?;
        let version = self.game()?.1.version.line().unwrap_or_default();
        let classic = self.classic(&root)?;
        let pace = asker.pace();
        let done = self.with_store(|store| {
            classic.apply(store, &version, consent, &mut |done, total, name| {
                pace.progress(say!("work.applying"), done as u64, total as u64, name);
                asker.go_on()
            })
        });
        // also after a failure: some files may have come and gone
        self.forget_content();
        done?;
        self.classic_plan()
    }

    pub(super) fn classic_undo(&self) -> Result<Response> {
        let (root, _) = self.game()?;
        let undone = self.put_back_classic(&root)?;
        self.forget_content();
        let message = if undone.left.is_empty() {
            say!(
                "classic.undone",
                removed = undone.removed,
                restored = undone.restored
            )
        } else {
            say!(
                "classic.undone_but",
                removed = undone.removed,
                restored = undone.restored,
                left = undone.left.len()
            )
        };
        Ok(Response::ClassicUndone { undone, message })
    }

    pub(super) fn look_at_session(
        &self,
        invitation: &str,
        password: Option<Password>,
        asker: Asker<'_>,
    ) -> Result<Response> {
        let invitation = read_invitation(invitation)?;
        let content = self.content(false)?;
        let version = self.game()?.1.version.line().unwrap_or_default();
        let (player, _) = crate::profile::load(&self.folders.profile()?)?;
        let nameless = say!("profile.nameless");
        let name = if player.name.is_empty() {
            nameless.text(self.language())
        } else {
            &player.name
        };
        let net = rsz_net::NetConfig {
            reach: self.options.reach.unwrap_or(rsz_net::Reach::Internet),
            ..rsz_net::NetConfig::default()
        };
        let mut asked = false;
        let seen = peek(
            invitation,
            name,
            password.map(|password| password.0),
            net,
            &mut |asking| {
                if asking && !asked {
                    asked = true;
                    (asker.tell)(Event::HostAsked {});
                }
                asker.go_on()
            },
        )?;
        let labels = self.with_store(|store| Ok(crate::addons::labels(store)))?;
        let comparison = compare(&seen, &content.vfs, &version, &labels);
        let message = comparison.message();
        Ok(Response::Session { comparison, message })
    }

    fn look<T>(&self, then: impl FnOnce(&Subject<'_>) -> Result<T>) -> Result<T> {
        let game = self.found()?.map(|found| found.root);
        let program = self.program();
        let mut then = Some(then);
        let mut with = |store: Option<&rsz_addon::Store>| {
            let subject = Subject {
                folders: &self.folders,
                game: game.as_deref(),
                store,
                program: program.as_deref(),
                hardware: self.hardware(),
                today: crate::date::Date::of(crate::date::now()),
            };
            match then.take() {
                Some(then) => then(&subject),
                None => Err(say!("error.busy").into()),
            }
        };
        match self.with_store(|store| Ok(with(Some(store)))) {
            Ok(done) => done,
            // the rest can still be looked at
            Err(failure) if failure.message.key == "error.busy" => with(None),
            Err(failure) => Err(failure),
        }
    }

    pub(super) fn diagnose(&self) -> Result<Response> {
        // a game which died without a launcher leaves a mark
        if let Some(died) = crate::run::review(&self.folders.logs()?)? {
            self.report_found(&died)?;
        }
        Ok(Response::Diagnosis(Box::new(self.look(diagnose)?)))
    }

    pub(super) fn repair(&self, repair: &Repair) -> Result<Response> {
        let of_addon = |request: Request| self.change_addons(&request);
        match repair {
            Repair::EnableAddon { id } => {
                of_addon(Request::EnableAddon {
                    id: id.clone(),
                    enabled: true,
                })?;
            }
            Repair::DisableAddon { id } => {
                of_addon(Request::EnableAddon {
                    id: id.clone(),
                    enabled: false,
                })?;
            }
            Repair::UninstallAddon { id } => {
                of_addon(Request::UninstallAddon { id: id.clone() })?;
            }
            Repair::UndoClassic => {
                self.classic_undo()?;
            }
            _ => {
                let _one_at_a_time = lock(&self.changing);
                repair_files(repair, &self.folders)?;
            }
        }
        if *repair == Repair::ClearCache {
            self.forget_content();
        }
        self.diagnose()
    }

    pub(super) fn report(&self, to: Option<&std::path::Path>) -> Result<Response> {
        let settings = self.settings()?;
        let (player, _) = crate::profile::load(&self.folders.profile()?)?;
        let language = self.language();
        let text = self.look(|subject| {
            crate::diagnosis::report(subject, &diagnose(subject)?, &settings, &player.name, language)
        })?;
        if let Some(to) = to {
            self.write_for_player(to, text.as_bytes())?;
        }
        Ok(Response::Report(text))
    }

    pub(super) fn last_log(&self, classic: bool) -> Result<Response> {
        Ok(Response::Log(if classic {
            crate::run::last_classic_log(&self.game()?.0)
        } else {
            crate::run::last_log(&self.folders.logs()?)
        }))
    }
}
