// SPDX-License-Identifier: MPL-2.0
//! Commands which need more than one request: trains and drives.

use std::path::PathBuf;

use rsz_launcher_core::classic::Consent;
use rsz_launcher_core::launcher::{Request, Response, bad_request};
use rsz_launcher_core::play::{ClassicStart, Host, Join, PASSWORD_VARIABLE, Password, Role, Session, Start};
use rsz_launcher_core::text::{Result, plain};
use rsz_launcher_core::train::{Car, SavedTrain, TrainPlace};

use super::Program;
use super::args::{Drive, Play, TrainCommand};

/// In the environment and not on the command line, which every program can read.
fn password() -> Option<Password> {
    std::env::var(PASSWORD_VARIABLE)
        .ok()
        .filter(|password| !password.is_empty())
        .map(Password)
}

/// A place counted from 1, as a person counts, from 0.
fn from_one(place: usize) -> Result<usize> {
    place
        .checked_sub(1)
        .ok_or_else(|| bad_request("0, counted from 1"))
}

impl Program {
    fn saved(&self, id: &str) -> Result<SavedTrain> {
        let Response::SavedTrains(trains) = self.ask(Request::SavedTrains {})? else {
            return Err(bad_request(id));
        };
        let wanted = |train: &SavedTrain| train.id == id || plain(&train.name) == plain(id);
        trains
            .into_iter()
            .find(wanted)
            .ok_or_else(|| rsz_launcher_core::train::not_saved(id))
    }

    /// Does something with the vehicles, keeps the train under its name, and shows it.
    fn change(&self, name: &str, request: Request) -> Result<Response> {
        let shown = self.ask(request)?;
        if let Response::Train(train) = &shown {
            self.ask(Request::SaveTrain {
                name: name.to_owned(),
                cars: train.cars.clone(),
            })?;
        }
        Ok(shown)
    }

    pub fn train(&self, command: TrainCommand) -> Result<Response> {
        match command {
            TrainCommand::List => self.ask(Request::SavedTrains {}),
            TrainCommand::Remove { id } => self.ask(Request::RemoveTrain {
                id: self.saved(&id)?.id,
            }),
            TrainCommand::Show { id } => self.ask(Request::CheckTrain {
                cars: self.saved(&id)?.cars,
            }),
            TrainCommand::Copy {
                scenery,
                number,
                name,
            } => {
                let (_, cars) = self.place(&scenery, number)?;
                self.change(&name, Request::CheckTrain { cars })
            }
            TrainCommand::Add {
                train,
                vehicle,
                skin,
                place,
            } => {
                let known = self.saved(&train).ok();
                let name = known.as_ref().map_or(train, |known| known.name.clone());
                let cars = known.map(|known| known.cars).unwrap_or_default();
                let place = place.map(from_one).transpose()?;
                self.change(
                    &name,
                    Request::AddCar {
                        cars,
                        vehicle,
                        skin,
                        rest: Vec::new(),
                        place,
                    },
                )
            }
            TrainCommand::Drop { id, place } => {
                let mut train = self.saved(&id)?;
                let place = from_one(place)?;
                if place >= train.cars.len() {
                    return Err(bad_request(&format!("{} > {}", place + 1, train.cars.len())));
                }
                train.cars.remove(place);
                self.change(
                    &train.name,
                    Request::CoupleTrain {
                        cars: train.cars,
                        keep: true,
                    },
                )
            }
            TrainCommand::Turn { id, first, last } => {
                let train = self.saved(&id)?;
                let (first, last) = (from_one(first)?, from_one(last)?);
                self.change(
                    &train.name,
                    Request::TurnTrain {
                        cars: train.cars,
                        first,
                        last,
                    },
                )
            }
            TrainCommand::Couple { id } => {
                let train = self.saved(&id)?;
                self.change(
                    &train.name,
                    Request::CoupleTrain {
                        cars: train.cars,
                        keep: false,
                    },
                )
            }
        }
    }

    /// The train of a scenery by its number, as the scenery is shown.
    fn place(&self, scenery: &str, number: usize) -> Result<(TrainPlace, Vec<Car>)> {
        let Response::Scenery(view) = self.ask(Request::Scenery {
            file: scenery.to_owned(),
        })?
        else {
            return Err(bad_request(scenery));
        };
        let row = from_one(number).ok().and_then(|place| view.trains.get(place));
        let row = row.ok_or_else(|| bad_request(&format!("--train {number}, 1..{}", view.trains.len())))?;
        Ok((
            TrainPlace {
                file: row.train.file.clone(),
                lines: row.train.lines,
            },
            row.train.cars.clone(),
        ))
    }

    /// The train which was chosen and the vehicles which take its place.
    fn chosen(&self, drive: &Drive) -> Result<(Option<TrainPlace>, Option<Vec<Car>>)> {
        let place = drive
            .train
            .map(|number| self.place(&drive.scenery, number))
            .transpose()?;
        let cars = drive.with.as_deref().map(|id| self.saved(id)).transpose()?;
        Ok((place.map(|(place, _)| place), cars.map(|train| train.cars)))
    }

    pub fn play(&self, play: Play) -> Result<Response> {
        let (train, cars) = self.chosen(&play.drive)?;
        let session = if play.host {
            Session::Host(Host {
                players: play.players,
                reach: play.reach.unwrap_or_default(),
                port: play.port,
                ask: play.ask,
                password: password(),
                role: play.role,
            })
        } else {
            Session::Alone
        };
        let start = Box::new(Start {
            scenery: play.drive.scenery,
            saved: None,
            train,
            cars,
            vehicle: play.drive.vehicle,
            on_foot: play.drive.on_foot,
            time: play.time,
            date: play.date,
            weather: play.weather,
            temperature: play.temperature,
            seed: play.drive.seed,
            session,
            safe_mode: play.drive.safe_mode,
        });
        self.ask(if play.dry_run {
            Request::Preview(start)
        } else if play.check {
            Request::CheckStart(start)
        } else {
            Request::Play(start)
        })
    }

    pub fn go_on(&self, id: String, host: bool, dry_run: bool) -> Result<Response> {
        let start = Box::new(Start {
            saved: Some(id),
            session: match host {
                true => Session::Host(Host {
                    password: password(),
                    ..Host::default()
                }),
                false => Session::Alone,
            },
            ..Start::default()
        });
        self.ask(match dry_run {
            true => Request::Preview(start),
            false => Request::Play(start),
        })
    }

    pub fn join(&self, invitation: String, role: Option<Role>, look: bool) -> Result<Response> {
        if look {
            return self.ask(Request::LookAtSession {
                invitation,
                password: password(),
            });
        }
        let session = Session::Join(Join {
            invitation,
            password: password(),
            role,
        });
        self.ask(Request::Play(Box::new(Start {
            session,
            ..Start::default()
        })))
    }

    pub fn classic(
        &self,
        drive: Drive,
        program: Option<PathBuf>,
        write_to: Option<PathBuf>,
    ) -> Result<Response> {
        let (train, cars) = self.chosen(&drive)?;
        let start = ClassicStart {
            scenery: drive.scenery,
            train,
            cars,
            vehicle: drive.vehicle,
            on_foot: drive.on_foot,
            seed: drive.seed,
            safe_mode: drive.safe_mode,
            program,
            consent: write_to.map(|write_to| Consent { write_to }),
        };
        self.ask(Request::ClassicPlay(Box::new(start)))
    }
}
