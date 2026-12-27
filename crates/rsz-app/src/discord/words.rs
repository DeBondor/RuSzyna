// SPDX-License-Identifier: MPL-2.0
//! The lines and pictures friends see, made of a [`Moment`].
//!
//! | | who drives | who rides along | on foot |
//! | --- | --- | --- | --- |
//! | first line | the train and its way, or the vehicle | the same | the scenery |
//! | second line | the speed, the next stop, how late | the same | what the player is |
//! | large picture | the vehicle | the vehicle | our sign, the rail |
//! | small picture | the rail | the rail | what the player is |
//! | time | since when they play | a bar from the first station to the last | since when they play |
//!
//! The rail is always there: small beside a vehicle, and large in the place of one nobody took a picture of.

use rsz_discord::{Activity, Config, Kind, Line, Party, Picture, Shown};
use rsz_launcher_core::text::{Language, Message};
use rsz_net::roles::Role;

use super::{Company, Doing, Moment, Stop, Train};
use crate::text::{say, say_with};

/// Slower than this a train stands, km/h.
const STANDS: f64 = 1.0;
/// A journey longer than this, seconds, is a timetable which goes over midnight the wrong way round.
const LONGEST: f64 = 24.0 * 3600.0;

/// Whether a train with this speed is on its way, and doesn't only roll a little.
pub(super) fn moves(speed: f64) -> bool {
    speed.abs() >= STANDS
}

/// Several things in one line.
fn joined(parts: impl IntoIterator<Item = Option<String>>) -> String {
    let parts: Vec<String> = parts
        .into_iter()
        .flatten()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(" · ")
}

fn speed(train: &Train) -> String {
    format!("{:.0} km/h", train.speed.abs())
}

/// `Próbowice 10:10, +3 min`; where the train stands, `Próbowice, odjazd 10:12`.
fn stop(stop: &Stop, tell: &impl Fn(Message) -> String) -> String {
    let late = match stop.late {
        0 => String::new(),
        late => format!(", {late:+} min"),
    };
    let time = stop.time.trim();
    if time.is_empty() {
        format!("{}{late}", stop.name)
    } else if stop.is_there {
        let words = say_with("discord.leaves", &[("station", &stop.name), ("time", time)]);
        tell(words) + &late
    } else {
        format!("{} {time}{late}", stop.name)
    }
}

/// How the train goes, as the second line has it.
fn course(train: &Train, tell: &impl Fn(Message) -> String) -> String {
    let next = train.stop.as_ref().map(|next| stop(next, tell));
    let stands_there = train.stop.as_ref().is_some_and(|stop| stop.is_there);
    if moves(train.speed) {
        joined([Some(speed(train)), next])
    } else if stands_there {
        joined([next])
    } else {
        joined([Some(tell(say("discord.stands"))), next])
    }
}

/// The first line for a train, and whether the vehicle is named in it.
fn heading(train: &Train) -> (String, bool) {
    let line = [&train.name, &train.way];
    let line: Vec<&str> = line.into_iter().flatten().map(|part| part.trim()).collect();
    match line.join(" ") {
        line if line.trim().is_empty() => (train.vehicle.clone(), true),
        line => (line, false),
    }
}

/// The word for what somebody is in a session. A driver on foot is somebody on foot.
fn role(role: Role) -> Option<&'static str> {
    match role {
        Role::Shunter => Some("discord.shunter"),
        Role::Conductor => Some("discord.conductor"),
        Role::Dispatcher => Some("discord.dispatcher"),
        Role::Passenger | Role::Driver | Role::Moderator => None,
    }
}

/// What is shown at this moment. `began` is since when it is played, and `clock` now, both in seconds since 1970.
pub fn activity(moment: &Moment, config: &Config, began: Option<u64>, clock: u64) -> Activity {
    let tell = |message: Message| message.text(moment.language).to_owned();
    let company = moment.company.as_ref();
    let own_role = company.and_then(|company| role(company.role));
    let scenery = moment.scenery.trim().to_owned();
    let mut activity = Activity {
        began,
        cover: Some(config.cover.clone()),
        ..Activity::default()
    };
    // who leads has a number beside the line, of the others it is said
    let others = company
        .filter(|company| company.most.is_none() && company.players > 1)
        .map(|company| {
            let count = company.players.to_string();
            tell(say_with("discord.together", &[("count", &count)]))
        });
    let logo = |text: String| Picture {
        name: config.logo.clone(),
        text,
        link: None,
    };
    let small = |name: &str, text: String| Picture {
        name: name.to_owned(),
        text,
        link: None,
    };
    match &moment.doing {
        Doing::Loads => {
            let words = tell(say("discord.loads"));
            activity.details = Some(Line::plain(scenery));
            activity.state = Some(Line::plain(&words));
            activity.large = Some(logo("RuSzyna".to_owned()));
            activity.small = Some(small("load", words));
        }
        Doing::Walks => {
            let words = tell(say(own_role.unwrap_or("discord.walks")));
            activity.details = Some(Line::plain(scenery));
            activity.state = Some(Line::plain(joined([Some(words.clone()), others])));
            activity.large = Some(logo("RuSzyna".to_owned()));
            let name = own_role.map_or("walk", |key| key.trim_start_matches("discord."));
            activity.small = Some(small(name, words));
        }
        Doing::Drives(train) | Doing::Rides(train) => {
            let drives = matches!(moment.doing, Doing::Drives(_));
            let (line, names_vehicle) = heading(train);
            activity.details = Some(Line::plain(line));
            activity.shown = Shown::Details;
            activity.state = Some(Line::plain(course(train, &tell)));
            let mass = (train.mass >= 0.5).then(|| format!("{:.0} t", train.mass));
            let vehicle = (!names_vehicle).then(|| train.vehicle.clone());
            let words = joined([vehicle, mass, Some(scenery), others]);
            activity.large = Some(match config.art(&train.vehicle) {
                Some(art) => Picture {
                    name: art.picture.clone(),
                    text: words,
                    link: art.page.clone(),
                },
                None => logo(words),
            });
            activity.small = Some(if drives {
                let is_there = train.stop.as_ref().is_some_and(|stop| stop.is_there);
                match moves(train.speed) {
                    true => {
                        let limit = train.limit.map(|limit| {
                            let limit = format!("{limit:.0}");
                            tell(say_with("discord.limit", &[("speed", &limit)]))
                        });
                        small("drive", joined([Some(speed(train)), limit]))
                    }
                    false if is_there => small("station", tell(say("discord.at_station"))),
                    false => small("stop", tell(say("discord.stands"))),
                }
            } else {
                let key = own_role.unwrap_or("discord.rides");
                let name = own_role.map_or("ride", |key| key.trim_start_matches("discord."));
                small(name, tell(say(key)))
            });
            if !drives {
                ride(&mut activity, train, moment.paused, clock);
            }
        }
    }
    if moment.paused && moment.doing != Doing::Loads {
        let words = tell(say("discord.pause"));
        activity.state = Some(Line::plain(&words));
        activity.small = Some(small("pause", words));
    }
    let shows_rail = |picture: &Option<Picture>| picture.as_ref().is_some_and(|one| one.name == config.logo);
    if !shows_rail(&activity.large)
        && let Some(small) = &mut activity.small
    {
        small.name.clone_from(&config.logo);
    }
    if let Some(company) = company {
        activity.party = Some(party(company));
        activity.join.clone_from(&company.way_in);
    }
    activity.buttons = config.buttons(moment.language == Language::Polish);
    activity
}

/// Whoever rides along watches, and a bar shows how much of the way is behind them.
fn ride(activity: &mut Activity, train: &Train, paused: bool, clock: u64) {
    activity.kind = Kind::Watching;
    let journey = train.journey.filter(|(from, to)| {
        // it goes on now, and no longer than a day
        !paused && *from <= 0.0 && *to > 0.0 && to - from <= LONGEST
    });
    if let Some((from, to)) = journey {
        activity.began = clock.checked_sub((-from).round() as u64);
        activity.ends = Some(clock + to.round() as u64);
    }
}

fn party(company: &Company) -> Party {
    let number = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    Party {
        id: format!("ruszyna-{:016x}", company.session),
        // without how many there may be Discord has no use for how many there are
        size: company.most.map_or(0, |_| number(company.players.max(1))),
        most: company.most.map_or(0, number),
    }
}
