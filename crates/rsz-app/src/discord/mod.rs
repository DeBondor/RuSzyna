// SPDX-License-Identifier: MPL-2.0
//! What friends of the player see in Discord while they play, and who comes from there.
//!
//! Once a second the game notes a [`Moment`], [`words`] make the lines and pictures of it, and [`Status`] gives them to the thread of
//! [`rsz_discord`]. The speed alone is told every few seconds; when the player arrives, gets up or pauses, friends see it at once.

pub mod words;

use std::time::{Duration, Instant};

use rsz_discord::{Activity, Event, Presence, User};
use rsz_launcher_core::text::Language;
use rsz_net::roles::Role;

/// What only the speed changed is told this far apart.
const CALM: Duration = Duration::from_secs(5);
/// An hour of arrival worked out anew counts only from so many seconds on, or the bar would tremble.
const STEADY: u64 = 20;
/// The most friends who wait for an answer.
const MOST: usize = 8;

/// A train as it is told of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Train {
    /// The vehicle: `EU07-1042`.
    pub vehicle: String,
    /// The train by its timetable: `Os 101 Halny`.
    pub name: Option<String>,
    /// Where it goes from and to: `Testowo – Próbowice`.
    pub way: Option<String>,
    /// Over the ground, km/h.
    pub speed: f64,
    /// The speed allowed, km/h.
    pub limit: Option<f64>,
    /// The next stop.
    pub stop: Option<Stop>,
    /// What the engine pulls, tonnes.
    pub mass: f64,
    /// The first departure and the last arrival, in seconds of real time from now.
    pub journey: Option<(f64, f64)>,
}

/// A stop ahead, or where the train stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stop {
    /// Its name.
    pub name: String,
    /// When the train arrives, or leaves if it stands there: `10:05`.
    pub time: String,
    /// The train stands there.
    pub is_there: bool,
    /// Whole minutes late, negative when early.
    pub late: i64,
}

/// What the player does.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Doing {
    /// The scenery is loaded.
    #[default]
    Loads,
    /// Drives.
    Drives(Train),
    /// Is in a train somebody else drives.
    Rides(Train),
    /// Is outside on foot.
    Walks,
}

/// Those who play together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Company {
    /// The number of the session, the same for everybody in it.
    pub session: u64,
    /// How many there are.
    pub players: usize,
    /// How many there may be, for who leads.
    pub most: Option<usize>,
    /// The way in, for who leads.
    pub way_in: Option<String>,
    /// What the player is in it.
    pub role: Role,
}

/// All that is told of a player at a moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    /// The language of the player.
    pub language: Language,
    /// The title of the scenery.
    pub scenery: String,
    /// What they do.
    pub doing: Doing,
    /// The time stands still.
    pub paused: bool,
    /// With whom.
    pub company: Option<Company>,
}

impl Moment {
    /// The same without what changes all the time.
    fn without_numbers(&self) -> Self {
        let mut moment = self.clone();
        if let Doing::Drives(train) | Doing::Rides(train) = &mut moment.doing {
            train.speed = if words::moves(train.speed) { 100.0 } else { 0.0 };
            (train.limit, train.journey) = (None, None);
        }
        moment
    }
}

/// The line to Discord, as the game has it.
pub struct Status {
    line: Presence,
    /// Since when this scenery is played, seconds since 1970.
    began: Option<u64>,
    told: Option<(Instant, Moment, Activity)>,
    /// Friends who ask to come and wait for an answer.
    pub asking: Vec<User>,
}

impl Status {
    /// Over this line.
    pub fn new(line: Presence) -> Self {
        Self {
            line,
            began: None,
            told: None,
            asking: Vec::new(),
        }
    }

    /// By the file beside the program.
    pub fn of_program() -> Option<Self> {
        Presence::of_program().map(Self::new)
    }

    /// The player wants friends to see what they do, and to come to them, or not.
    pub fn allow(&mut self, shows: bool, joins: bool) {
        if self.line.allow(shows, joins) {
            self.told = None;
            self.asking.clear();
        }
    }

    /// Whether anything is told at all.
    pub fn is_on(&self) -> bool {
        self.line.is_on()
    }

    /// Tells what the player does now, if it is time for it.
    pub fn tell(&mut self, mut moment: Moment, now: Instant, clock: u64) {
        if !self.line.is_on() {
            return;
        }
        if !self.line.joins()
            && let Some(company) = &mut moment.company
        {
            company.way_in = None;
        }
        if moment
            .company
            .as_ref()
            .is_none_or(|company| company.way_in.is_none())
        {
            // nobody can be let in any more
            self.asking.clear();
        }
        if moment.doing == Doing::Loads {
            self.began = None;
        } else {
            self.began.get_or_insert(clock);
        }
        let is_calm = self.told.as_ref().is_some_and(|(since, before, _)| {
            now.duration_since(*since) < CALM && before.without_numbers() == moment.without_numbers()
        });
        if is_calm {
            return;
        }
        let mut activity = words::activity(&moment, self.line.config(), self.began, clock);
        if let Some((_, _, before)) = &self.told {
            keep_steady(&mut activity, before);
            if activity == *before {
                return;
            }
        }
        self.line.show(activity.clone());
        self.told = Some((now, moment, activity));
    }

    /// Who comes, or wants to. The ways into sessions the player chose in Discord are returned.
    pub fn follow(&mut self) -> Vec<News> {
        let mut news = Vec::new();
        for event in self.line.events() {
            match event {
                Event::Join(way) => news.push(News::Goes(way)),
                Event::Asks(user) => {
                    let is_known = self.asking.iter().any(|known| known.id == user.id);
                    if !is_known && self.asking.len() < MOST {
                        news.push(News::Asks(user.name.clone()));
                        self.asking.push(user);
                    }
                }
                Event::Ready(_) => tracing::info!("friends in Discord see what is played"),
                Event::Lost | Event::Refused(_) => self.asking.clear(),
            }
        }
        news
    }

    /// The answer to a friend who asked.
    pub fn answer(&mut self, id: &str, admits: bool) {
        if let Some(place) = self.asking.iter().position(|user| user.id == id) {
            self.line.answer(&self.asking.remove(place), admits);
        }
    }
}

/// What the game has to do for Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// The player follows somebody into a session: the code or the link.
    Goes(String),
    /// This friend asks to come.
    Asks(String),
}

/// Times which differ only a little stay those which were told.
fn keep_steady(activity: &mut Activity, before: &Activity) {
    let of = |activity: &mut Activity, before: &Activity| {
        for (new, old) in [
            (&mut activity.began, before.began),
            (&mut activity.ends, before.ends),
        ] {
            if let (Some(time), Some(old)) = (*new, old)
                && time.abs_diff(old) < STEADY
            {
                *new = Some(old);
            }
        }
    };
    of(activity, before);
}

#[cfg(test)]
mod tests;
