// SPDX-License-Identifier: MPL-2.0
//! What the game tells friends in Discord, and how one of them is followed into a session or let into this one.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rsz_core::{Frame, VehicleId};
use rsz_net::code::Invitation;
use rsz_scenery::timetable::{Clock, station_caption};

use super::{Game, State};
use crate::discord::{Company, Doing, Moment, News, Status, Stop, Train};
use crate::screens::{Menu, timetable};
use crate::session::{Again, SessionScene};
use crate::text::{say, say_with};
use crate::world::Scene;
use crate::world::running::facts::service::{AtStation, ServiceFacts};

/// So often is looked at what the player does, seconds.
const LOOK: f64 = 1.0;
/// The longest way into a session Discord passes on.
const LONGEST: usize = 128;
const DAY: f64 = 86_400.0;

/// What becomes of the game once the drive is saved.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum After {
    /// It goes on.
    #[default]
    GoesOn,
    /// It is over.
    Over,
    /// The player goes to this session.
    Visits(Chosen),
}

/// A session the player chose in Discord, by its code or its link. It can't be written down by `{:?}`, for it belongs in no log.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Chosen(pub String);

impl Game {
    /// Friends of the player see in Discord what is played, as far as the settings let them.
    pub fn set_status(&mut self, status: Option<Status>) {
        self.status = status;
        self.allow_friends();
    }

    pub(super) fn allow_friends(&mut self) {
        let general = &self.settings.general;
        if let Some(status) = &mut self.status {
            status.allow(general.discord, general.discord_joins);
        }
    }

    /// Tells friends what the player does, and does what comes from them.
    pub(super) fn follow_friends(&mut self, seconds: f64) {
        self.since_status += seconds;
        if self.since_status >= LOOK && self.status.as_ref().is_some_and(Status::is_on) {
            self.since_status = 0.0;
            let moment = self.moment();
            let clock = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            if let (Some(status), Some(moment)) = (&mut self.status, moment) {
                status.tell(moment, Instant::now(), clock);
            }
        }
        let news = self.status.as_mut().map(Status::follow).unwrap_or_default();
        for news in news {
            match news {
                News::Goes(way) => self.invite(way),
                News::Asks(name) => self.toasts.say(say_with("discord.asks", &[("name", &name)])),
            }
        }
        // the page of the session shows who asks, beside those who stand at its door
        let asking = self
            .status
            .iter()
            .flat_map(|status| &status.asking)
            .map(|user| (user.id.clone(), user.name.clone()));
        self.session_state.friends.clear();
        self.session_state.friends.extend(asking);
    }

    /// The player followed somebody in Discord. They are asked before their own drive ends.
    pub fn invite(&mut self, way: String) {
        if Invitation::parse(&way).is_err() {
            self.toasts.say(say("discord.wrong"));
            return;
        }
        if self.ways.again.is_none() || matches!(self.state, State::Over) {
            return;
        }
        let is_known = self.chosen.replace(Chosen(way)).is_some();
        if !matches!(self.state, State::Playing(_)) {
            // nothing is lost by it
            self.visit();
        } else if !is_known || !self.menus.contains(&Menu::Invited) {
            self.open(Menu::Invited);
        }
    }

    /// Goes to the session the player chose in Discord.
    pub(super) fn visit(&mut self) {
        if let Some(Chosen(way)) = self.chosen.take() {
            self.begin_again(&Again::Visit(way));
        }
    }

    /// What is told of the player now. Nothing when there is nothing to tell.
    fn moment(&self) -> Option<Moment> {
        let mut moment = Moment {
            language: self.language(),
            scenery: self.preview.title.clone(),
            ..Moment::default()
        };
        match &self.state {
            State::Loading(_) | State::Surroundings(..) => {}
            State::Playing(play) => {
                let scene = play.scene();
                moment.paused = scene.pace.paused;
                moment.doing = doing(scene);
                moment.company = scene.session.as_deref().map(company);
            }
            State::Failed(_) | State::Over => return None,
        }
        Some(moment)
    }
}

/// The session as friends see it.
fn company(session: &SessionScene) -> Company {
    let door = session.door.as_ref();
    let me = session.player(session.me);
    // a link with many addresses is longer than Discord passes on, a code never is
    let way_in = door.and_then(|door| {
        let code = door.code.clone();
        code.or_else(|| Some(door.link.clone()).filter(|link| !link.is_empty() && link.len() <= LONGEST))
    });
    Company {
        session: session.number,
        players: session.players.len(),
        most: door.map(|door| door.most),
        way_in,
        role: me.map(|me| me.role).unwrap_or_default(),
    }
}

fn doing(scene: &Scene) -> Doing {
    let service = scene.facts.service.as_deref();
    if scene.drives || scene.stands {
        let driving = scene.driving.as_deref();
        let vehicle = service.map(|service| service.vehicle).or_else(|| aboard(scene));
        let mut train = train(scene, vehicle, service);
        train.limit = driving.and_then(|driving| driving.limit);
        train.speed = driving.map_or(train.speed, |driving| driving.speed);
        Doing::Drives(train)
    } else if let Some(vehicle) = aboard(scene) {
        Doing::Rides(train(scene, Some(vehicle), service))
    } else {
        Doing::Walks
    }
}

/// The vehicle the player is in.
fn aboard(scene: &Scene) -> Option<VehicleId> {
    match scene.player?.frame {
        Frame::Vehicle(vehicle) => Some(vehicle),
        _ => None,
    }
}

fn train(scene: &Scene, vehicle: Option<VehicleId>, service: Option<&ServiceFacts>) -> Train {
    let seen = vehicle.and_then(|id| scene.vehicles.iter().find(|vehicle| vehicle.id == id));
    let mut train = Train {
        vehicle: seen
            .map(|seen| seen.name.to_string().to_uppercase())
            .unwrap_or_default(),
        speed: seen.map_or(0.0, |seen| seen.motion.velocity.length() * 3.6),
        ..Train::default()
    };
    let Some(service) = service else { return train };
    train.mass = service.mass;
    let stops = &service.timetable.stops;
    if stops.is_empty() {
        return train;
    }
    let [name, way] = timetable::heading(service);
    train.name = Some(name).filter(|name| !name.trim().is_empty());
    train.way = Some(way).filter(|way| !way.is_empty());
    train.stop = stops.get(service.next).map(|stop| {
        let is_there = service.at != AtStation::Coming && service.next == service.shown_from;
        let time = if is_there {
            stop.departure.or(stop.arrival)
        } else {
            stop.arrival.or(stop.departure)
        };
        Stop {
            name: station_caption(&stop.station.written),
            time: timetable::clock(time),
            is_there,
            late: service.late.map_or(0, |late| late.trunc() as i64),
        }
    });
    let ends = |time: Option<Clock>| time.map(|time| time.minutes() * 60.0);
    let first = stops
        .first()
        .and_then(|stop| ends(stop.departure.or(stop.arrival)));
    let last = stops
        .last()
        .and_then(|stop| ends(stop.arrival.or(stop.departure)));
    let speed = scene.pace.speed;
    if let (Some(first), Some(last)) = (first, last)
        && speed > 0.0
    {
        let late = service.late.unwrap_or(0.0) * 60.0;
        train.journey = Some(journey(scene.weather.seconds, first, last, late, speed));
    }
    train
}

/// When a journey began and when it ends, in seconds of real time from now. The times are seconds of the day, and midnight may lie
/// between them.
fn journey(now: f64, first: f64, last: f64, late: f64, speed: f64) -> (f64, f64) {
    let long = (last - first).rem_euclid(DAY);
    // the nearer one of today's and yesterday's departure
    let since = (now - first + DAY / 2.0).rem_euclid(DAY) - DAY / 2.0;
    let since = if since < 0.0 && since + DAY <= long {
        since + DAY
    } else {
        since
    };
    (-since / speed, (long + late - since) / speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journey_goes_over_midnight() {
        let hour = |hour: f64| hour * 3600.0;
        // 10:00 to 11:00, at 10:15
        assert_eq!(
            journey(hour(10.25), hour(10.0), hour(11.0), 0.0, 1.0),
            (-900.0, 2700.0)
        );
        // five minutes late, and the time goes twice as fast
        assert_eq!(
            journey(hour(10.25), hour(10.0), hour(11.0), 300.0, 2.0),
            (-450.0, 1500.0)
        );
        // 23:30 to 0:30, at 0:15
        assert_eq!(
            journey(hour(0.25), hour(23.5), hour(0.5), 0.0, 1.0),
            (-2700.0, 900.0)
        );
        // not before a quarter of an hour
        assert_eq!(
            journey(hour(9.75), hour(10.0), hour(11.0), 0.0, 1.0),
            (900.0, 4500.0)
        );
        // 6:00 to 22:00, at 21:00: longer ago than half a day
        assert_eq!(
            journey(hour(21.0), hour(6.0), hour(22.0), 0.0, 1.0),
            (-54_000.0, 3600.0)
        );
    }

    #[test]
    fn a_way_in_is_the_code_or_a_link_which_is_short_enough() {
        let mut session = SessionScene {
            leads: true,
            door: Some(crate::session::scene::Door {
                code: Some("ABCD-EFGH-JKMN".into()),
                link: "ruszyna://join/x".into(),
                most: 8,
                ..Default::default()
            }),
            ..SessionScene::default()
        };
        assert_eq!(company(&session).way_in.as_deref(), Some("ABCD-EFGH-JKMN"));
        assert_eq!(company(&session).most, Some(8));
        let door = session.door.as_mut().expect("one");
        door.code = None;
        assert_eq!(company(&session).way_in.as_deref(), Some("ruszyna://join/x"));
        session.door.as_mut().expect("one").link = "x".repeat(129);
        assert_eq!(company(&session).way_in, None);
        session.door = None;
        assert_eq!((company(&session).way_in, company(&session).most), (None, None));
    }
}
