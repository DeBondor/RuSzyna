// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/mtable.cpp, world/timetableflags.cpp (stop_flags_entry, run_flags_entry), vehicle/timetableservice.cpp
//! The timetable as a train goes along it: the station it makes for, how late it is, when it may leave, and how it is served
//! at its stops.

use rsz_core::{PlayerId, VehicleId};
use rsz_physics::VehicleDefinition;
use rsz_scenery::timetable::STOP_POINT;
use rsz_scenery::timetable::{
    ServiceFlags, StationName, Stop, Timetable, same_station, station_caption, stop_point_is_for,
};
use rsz_vehicle::destination::Announcement;
use rsz_vehicle::load::Platforms;
use rsz_vehicle_def::fiz::DoorControl;
use serde::{Deserialize, Serialize};

use crate::scene::Clock;
use crate::state::Assignment;

/// The name in place of a next station past the last one.
pub const END_OF_ROUTE: &str = "[End of route]";
/// The name of the station of a timetable nobody has given.
const NOWHERE: &str = "nowhere";

/// The minutes from one time of the day to another, the short way round midnight (`CompareTime`). None as the second: 0.
pub fn minutes_between(hour: f64, minute: f64, then: Option<rsz_scenery::timetable::Clock>) -> f64 {
    let Some(then) = then.filter(|then| then.hour >= 0) else {
        return 0.0;
    };
    let mut time = (f64::from(then.hour) - hour) * 60.0 + f64::from(then.minute) - minute;
    if time < -720.0 {
        time += 1440.0;
    }
    if time > 720.0 {
        time -= 1440.0;
    }
    time
}

/// A timetable, and how far the train is along it (`TTrainParameters`). The stations are counted from 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// The timetable. One without stops for a train which has none.
    pub timetable: Timetable,
    /// The station the train makes for or stands at, one more than there are at the end (`StationIndex`).
    pub index: usize,
    /// The first one still shown to the player (`StationStart`).
    pub shown_from: usize,
    /// The name of the next station (`NextStationName`).
    next_station: String,
    /// The highest speed on the way there \[km/h\], -1 not given (`TTVmax`).
    pub max_speed: f64,
    /// How early the train was at the last station \[min\], under 0 late (`LastStationLatency`).
    latency: f64,
}

impl Default for Run {
    fn default() -> Self {
        Self::none("none")
    }
}

impl Run {
    /// No timetable, only a name (`NewName`).
    pub fn none(name: &str) -> Self {
        Self::new(Timetable {
            train: name.to_owned(),
            ..Timetable::default()
        })
    }

    /// At the start of a timetable.
    pub fn new(timetable: Timetable) -> Self {
        Self {
            max_speed: timetable.speed_limit.unwrap_or(100.0),
            timetable,
            index: 0,
            shown_from: 0,
            next_station: NOWHERE.to_owned(),
            latency: 0.0,
        }
    }

    /// The name of the train.
    pub fn name(&self) -> &str {
        &self.timetable.train
    }

    /// How many stations there are (`StationCount`).
    pub fn count(&self) -> usize {
        self.timetable.stops.len()
    }

    /// A station, from 1 on.
    pub fn stop(&self, index: usize) -> Option<&Stop> {
        self.timetable.stops.get(index.checked_sub(1)?)
    }

    /// The station the train makes for or stands at.
    pub fn current(&self) -> Option<&Stop> {
        self.stop(self.index)
    }

    /// The station so many places after it.
    pub fn ahead(&self, places: usize) -> Option<&Stop> {
        self.stop(self.index.checked_add(places)?)
    }

    /// The name of the next station, without the marks of its letters (`NextStop`).
    pub fn next_stop(&self) -> &str {
        if self.index <= self.count() {
            &self.next_station
        } else {
            END_OF_ROUTE
        }
    }

    /// Whether the train stops at the station it makes for (`IsStop`). Past the last one it always does.
    pub fn is_stop(&self) -> bool {
        self.index > self.count() || self.current().is_some_and(|stop| stop.arrival.is_some())
    }

    /// The stop has nothing to do with passengers (`IsMaintenance`).
    pub fn is_technical(&self) -> bool {
        self.current().is_some_and(|stop| stop.technical)
    }

    /// The first and the last stop with passengers, from 1 on (`passengerStops`): the ends of the timetable, unless the train only
    /// makes a technical stop there. Then it is the nearest stop which isn't one, and not a point the train passes. REF took the
    /// ends whatever they were, so the passengers stayed on to the siding (pull request 1187).
    pub fn passenger_stops(&self) -> (Option<usize>, Option<usize>) {
        let count = self.count();
        let suitable = |index: &usize| {
            let is_end = *index == 1 || *index == count;
            self.stop(*index)
                .is_some_and(|stop| !stop.technical && (is_end || stop.arrival.is_some()))
        };
        let mut stops = (1..=count).filter(suitable);
        let first = stops.next();
        (first, stops.next_back().or(first))
    }

    /// The radio channel to change to at the station.
    pub fn radio_channel(&self) -> Option<i32> {
        self.current().and_then(|stop| stop.radio_channel).map(i32::from)
    }

    /// The train turns round at the station, and it isn't the last one (`DirectionChange`).
    pub fn turns_round(&self) -> bool {
        self.index < self.count() && self.current().is_some_and(Stop::turns_round)
    }

    /// The flags of the row of so many, those of the whole train of the row 0.
    fn flags_of(&self, row: usize) -> ServiceFlags {
        self.stop(row.min(self.count()))
            .map_or(self.timetable.flags, |stop| stop.flags)
    }

    /// How the train is served at the stop it makes for or stands at (`stop_flags`).
    pub fn stop_flags(&self) -> ServiceFlags {
        self.flags_of(self.index)
    }

    /// How it is served on the way, by the station it left last (`run_flags`).
    pub fn run_flags(&self) -> ServiceFlags {
        self.flags_of(self.index.saturating_sub(1))
    }

    /// How early the train was \[min\], under 0 late; up to a minute early is on time (`CheckTrainLatency`).
    pub fn latency(&self) -> f64 {
        if self.latency > 1.0 || self.latency < 0.0 {
            self.latency
        } else {
            0.0
        }
    }

    /// The train came to a station (`UpdateMTable`). Returns whether it is the one it makes for; then its delay is reckoned, and
    /// the next one is known. May be told again and again while it stands there: only the first time counts.
    pub fn arrive(&mut self, clock: Clock, station: &str) -> bool {
        if self.index > self.count() || station != self.next_station {
            return false;
        }
        let departure = self.current().and_then(|stop| stop.departure);
        self.latency = minutes_between(f64::from(clock.hour), clock.minutes(), departure);
        if self.index < self.count() {
            let next = self.stop(self.index + 1);
            let (name, speed) = next.map_or((String::new(), None), |stop| {
                (stop.station.ascii.clone(), stop.speed)
            });
            self.next_station = name;
            self.max_speed = speed.map_or(-1.0, f64::from);
        } else {
            // nothing follows the last one
            self.next_station.clear();
        }
        true
    }

    /// Goes on to the next station (`StationIndexInc`).
    pub fn advance(&mut self) {
        self.index = self.index.saturating_add(1);
    }

    /// Goes to the station of a stop point, or of a plain name, wherever it is in the timetable (`RewindTimeTable`).
    pub fn rewind(&mut self, text: &str) -> bool {
        let is_for = |name: &StationName| {
            if text.starts_with(STOP_POINT) {
                stop_point_is_for(text, &name.ascii)
            } else {
                same_station(text, &name.ascii)
            }
        };
        let Some(place) = self.timetable.stops.iter().position(|stop| is_for(&stop.station)) else {
            return false;
        };
        let stop = &self.timetable.stops[place];
        self.index = place + 1;
        self.next_station = stop.station.ascii.clone();
        self.max_speed = stop.speed.map_or(-1.0, f64::from);
        true
    }

    /// Whether the train may leave the station (`IsTimeToGo`). `minute` has a fraction.
    pub fn is_time_to_go(&self, hour: f64, minute: f64) -> bool {
        if self.index < 1 {
            return true;
        }
        let Some(stop) = self.current().filter(|_| self.index < self.count()) else {
            // the timetable is over: it stays
            return false;
        };
        stop.arrival.is_none() || minutes_between(hour, minute, stop.departure) <= 0.0
    }

    /// The seconds to the departure from the station shown first (`seconds_until_departure`), 0 where the train doesn't stop.
    pub fn seconds_until_departure(&self, hour: f64, minute: f64) -> f64 {
        match self.stop(self.shown_from) {
            Some(stop) if stop.arrival.is_some() => 60.0 * minutes_between(hour, minute, stop.departure),
            _ => 0.0,
        }
    }

    /// The name of a station for the player, with its letters.
    pub fn caption(&self, name: &str) -> String {
        let named = |stop: &&Stop| stop.station.ascii == name;
        let stop = self
            .current()
            .filter(named)
            .or_else(|| self.timetable.stops.iter().find(named));
        station_caption(stop.map_or(name, |stop| &stop.station.written))
    }

    /// The station whose name is said with an announcement: the next stop, this one, or the last one. None: nothing is said.
    pub fn station_said(&self, what: Announcement) -> Option<&str> {
        let count = self.count();
        let stop = match what {
            Announcement::Approaching | Announcement::Next => {
                (self.index..=count).find_map(|index| self.stop(index).filter(|stop| stop.arrival.is_some()))
            }
            Announcement::Current => self.current(),
            Announcement::Destination => self.stop(count),
        };
        // only the stops of the timetable have recordings
        let name = &stop.filter(|stop| stop.arrival.is_some())?.station.ascii;
        // a stop without a station building has the recording of its name
        Some(name.strip_suffix("_po").unwrap_or(name))
    }
}

/// Whether the driver opens the doors of the train from the cab: those of the conductor and the driver, and with the central
/// door opening of the timetable those of mixed control too, which are otherwise left to the passengers.
pub fn opens_doors(definition: &VehicleDefinition, flags: &ServiceFlags) -> bool {
    match definition.fiz.doors.open_control {
        DoorControl::Conductor | DoorControl::Driver => true,
        DoorControl::Mixed => flags.central_doors == Some(true),
        _ => false,
    }
}

/// Whether a conductor serves the train: gives the signal to go, and keeps the first door open for himself until then.
pub fn has_conductor(flags: &ServiceFlags) -> bool {
    flags.conductor != Some(false)
}

/// Whether the driver tries the brakes on the way.
pub fn makes_brake_test(flags: &ServiceFlags) -> bool {
    flags.brake_test != Some(false)
}

/// The conductor's recorded signal of departure (`tsGuardSignal`, `iGuardRadio`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guard {
    /// The timetable whose recording it is.
    pub timetable: String,
    /// The channel he calls on, none if he calls by himself.
    pub channel: Option<i32>,
}

/// A person who serves a train as its conductor: it leaves its stops on their word. Nobody of the original is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conductor {
    /// Who.
    pub player: PlayerId,
    /// The vehicle they were in when they took the train over.
    pub vehicle: VehicleId,
    /// The stop they gave the signal to go at last, by its row of the timetable.
    pub signal: Option<usize>,
}

/// What a driver does by his timetable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Service {
    /// The timetable. Every driver has one, if an empty one (`TrainParams`).
    pub run: Run,
    /// The name of the next station (`asNextStop`).
    pub next_stop: String,
    /// The stop the passengers were let out at last: they are once at a stop (`m_lastexchangestop`).
    pub exchanged_at: String,
    /// The sides of the platforms there, by the vehicle of the driver (`m_lastexchangeplatforms`).
    pub platforms: Platforms,
    /// How the driver's vehicle stood in the train then (`m_lastexchangedirection`).
    pub exchange_way: i8,
    /// How the train is served at the stop it is at, or left last (`m_stopflags`).
    pub flags: ServiceFlags,
    /// How long the exchange still takes \[s\] (`ExchangeTime`).
    pub exchange_time: f32,
    /// The distance on the counter from which the stop is behind \[km\] (`fLastStopExpDist`).
    pub stop_expires: Option<f64>,
    /// The radio channel (`iRadioChannel`).
    pub radio_channel: i32,
    /// The conductor, if he has a voice.
    pub guard: Option<Guard>,
    /// What was said to the passengers last (`m_lastannouncement`).
    pub announced: Option<Announcement>,
    /// The next stop is still to be said (`m_makenextstopannouncement`).
    pub announce_next: bool,
    /// The train is at its stop point (`IsAtPassengerStop`).
    pub at_stop: bool,
    /// The stop point of the next station is in sight (`IsScheduledPassengerStopVisible`).
    pub stop_in_sight: bool,
}

/// What somebody who gets up from the desk leaves to whoever sits down there next: the train still has its timetable and its orders.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Duty {
    /// The timetable, and how far the train is along it.
    pub service: Service,
    /// The orders.
    pub assignment: Assignment,
    /// The cab which was switched on, 1 the front one, -1 the rear one, 0 none. It is switched off while nobody is there.
    pub cab: i32,
}

impl Default for Service {
    fn default() -> Self {
        Self {
            run: Run::default(),
            next_stop: String::new(),
            exchanged_at: String::new(),
            platforms: Platforms::default(),
            exchange_way: 0,
            flags: ServiceFlags::default(),
            exchange_time: 0.0,
            stop_expires: None,
            radio_channel: 1,
            guard: None,
            announced: None,
            announce_next: false,
            at_stop: false,
            stop_in_sight: false,
        }
    }
}

impl Service {
    /// The next stop for the player, with its times (`NextStop`): its name, the arrival and the departure. None at the end.
    pub fn next_stop_caption(
        &self,
    ) -> Option<(
        String,
        Option<rsz_scenery::timetable::Clock>,
        Option<rsz_scenery::timetable::Clock>,
    )> {
        if self.next_stop == END_OF_ROUTE {
            return None;
        }
        let stop = self.run.current();
        Some((
            self.run.caption(&self.next_stop),
            stop.and_then(|stop| stop.arrival),
            stop.and_then(|stop| stop.departure),
        ))
    }
}

#[cfg(test)]
mod tests {
    use rsz_scenery::timetable::Clock as Time;
    use rsz_vehicle_def::fiz::FizDef;

    use super::*;

    fn at(hour: i32, minute: f32) -> Option<Time> {
        Some(Time { hour, minute })
    }

    fn clock(hour: i32, minute: i32) -> Clock {
        Clock {
            hour,
            minute,
            second: 0.0,
        }
    }

    pub(crate) fn stop(name: &str, arrival: Option<Time>, departure: Option<Time>, ware: &str) -> Stop {
        Stop {
            station: StationName {
                ascii: rsz_scenery::timetable::station_ascii(name),
                written: name.to_owned(),
            },
            arrival,
            departure,
            speed: Some(80.0),
            ware: ware.to_owned(),
            ..Stop::default()
        }
    }

    fn run() -> Run {
        Run::new(Timetable {
            train: "os_1".into(),
            stops: vec![
                stop("Dębowo", at(10, 0.0), at(10, 5.0), ""),
                stop("Lasek_po", None, at(10, 11.0), ""),
                stop("Górki Małe", at(10, 20.0), at(10, 21.0), "@"),
                stop("Zakole", at(10, 40.0), at(10, 40.0), "@"),
            ],
            ..Timetable::default()
        })
    }

    #[test]
    fn times_are_compared_the_short_way_round_midnight() {
        assert_eq!(minutes_between(10.0, 0.0, at(10, 30.0)), 30.0);
        assert_eq!(minutes_between(10.0, 30.0, at(10, 0.0)), -30.0);
        assert_eq!(minutes_between(23.0, 50.0, at(0, 5.0)), 15.0);
        assert_eq!(minutes_between(0.0, 5.0, at(23, 50.0)), -15.0);
        assert_eq!(minutes_between(0.0, 5.0, None), 0.0);
        assert_eq!(minutes_between(0.0, 5.0, at(-1, 0.0)), 0.0);
    }

    #[test]
    fn a_train_goes_along_its_timetable() {
        let mut run = run();
        // the start of a timetable, as the command which gives it does it
        assert!(run.arrive(clock(9, 50), "nowhere"));
        run.advance();
        assert_eq!((run.next_stop(), run.max_speed), ("Debowo", 80.0));
        assert!(run.is_stop());
        assert!(!run.arrive(clock(10, 0), "Lasek_po"));
        assert!(run.arrive(clock(10, 7), "Debowo"));
        assert_eq!(run.latency(), -2.0);
        // told again it isn't the next one any more
        assert!(!run.arrive(clock(10, 8), "Debowo"));
        assert!(!run.is_time_to_go(10.0, 4.9));
        assert!(run.is_time_to_go(10.0, 5.0));
        run.advance();
        assert_eq!(run.next_stop(), "Lasek_po");
        // no arrival: the train passes, and may go at any time
        assert!(!run.is_stop() && run.is_time_to_go(9.0, 0.0));
        assert_eq!(run.station_said(Announcement::Next), Some("Gorki Male"));
        assert!(run.arrive(clock(10, 10), "Lasek_po"));
        assert_eq!(run.latency(), 0.0);
        run.advance();
        assert!(run.turns_round() && run.arrive(clock(10, 20), "Gorki Male"));
        run.advance();
        // the last station: nobody turns round there, and it never leaves
        assert!(!run.turns_round() && !run.is_time_to_go(23.0, 0.0));
        assert!(run.arrive(clock(10, 40), "Zakole"));
        assert_eq!(run.next_stop(), "");
        run.advance();
        assert_eq!(run.next_stop(), END_OF_ROUTE);
        assert!(run.is_stop() && !run.is_technical() && !run.arrive(clock(10, 40), ""));
    }

    #[test]
    fn the_passengers_get_on_and_off_at_the_ends_which_are_not_technical() {
        // a technical stop, a point passed, a stop
        let ends = |kinds: &str| {
            let stops = kinds.chars().map(|kind| Stop {
                technical: kind == 't',
                ..stop("x", if kind == '-' { None } else { at(10, 0.0) }, at(10, 5.0), "")
            });
            Run::new(Timetable {
                stops: stops.collect(),
                ..Timetable::default()
            })
            .passenger_stops()
        };
        assert_eq!(ends("sss"), (Some(1), Some(3)));
        assert_eq!(ends("t-sst-t"), (Some(3), Some(4)));
        assert_eq!(
            ends("-s-"),
            (Some(1), Some(3)),
            "the ends have no time of arrival or need none"
        );
        assert_eq!(ends("stt"), (Some(1), Some(1)));
        assert_eq!(ends("tt"), (None, None));
        assert_eq!(ends(""), (None, None));
    }

    #[test]
    fn a_train_without_a_timetable_makes_for_the_end_at_once() {
        let mut run = Run::none("");
        assert_eq!(run.max_speed, 100.0);
        assert!(run.arrive(clock(9, 0), "nowhere"));
        run.advance();
        assert_eq!(run.next_stop(), END_OF_ROUTE);
        assert_eq!(run.stop_flags(), ServiceFlags::default());
        assert_eq!(
            Run::new(Timetable {
                speed_limit: Some(40.0),
                ..Timetable::default()
            })
            .max_speed,
            40.0
        );
    }

    #[test]
    fn a_stop_point_finds_its_station_whatever_the_spelling() {
        let mut run = run();
        assert!(!run.rewind("PassengerStopPoint:Nowhere"));
        assert_eq!(run.index, 0);
        assert!(run.rewind("PassengerStopPoint:górki_małe"));
        assert_eq!((run.index, run.next_stop()), (3, "Gorki Male"));
        assert!(run.rewind("lasek po"));
        assert_eq!(run.index, 2);
        assert_eq!(run.caption("Gorki Male"), "Górki Małe");
        assert_eq!(run.caption("Nieznana_stacja"), "Nieznana stacja");
        assert_eq!(run.station_said(Announcement::Destination), Some("Zakole"));
    }

    #[test]
    fn the_flags_at_the_stop_and_on_the_way() {
        // "timetable: the entry whose flags hold at the stop and on the way" of test_timetable.cpp
        let flags = |conductor| ServiceFlags {
            conductor,
            ..ServiceFlags::default()
        };
        let mut run = Run::none("");
        run.timetable.flags = flags(Some(true));
        assert_eq!(
            (run.stop_flags(), run.run_flags()),
            (flags(Some(true)), flags(Some(true)))
        );
        run.index = 1;
        assert_eq!(run.run_flags(), flags(Some(true)));
        run.timetable.stops = (0..3)
            .map(|row| Stop {
                flags: ServiceFlags {
                    brake_test: Some(row == 1),
                    doorstep: Some(row == 2),
                    ..ServiceFlags::default()
                },
                ..Stop::default()
            })
            .collect();
        let row = |run: &Run, flags: ServiceFlags| {
            run.timetable
                .stops
                .iter()
                .position(|stop| stop.flags == flags)
                .map(|at| at + 1)
        };
        for (index, at_stop, on_way) in [(1, 1, None), (3, 3, Some(2)), (4, 3, Some(3)), (5, 3, Some(3))] {
            run.index = index;
            // the first and the third row differ by the doorstep, the second by the brake test
            assert_eq!(row(&run, run.stop_flags()), Some(at_stop), "{index}");
            assert_eq!(row(&run, run.run_flags()), on_way, "{index}");
        }
    }

    #[test]
    fn the_doors_open_from_the_cab_as_the_vehicle_and_the_timetable_say() {
        // of test_timetable.cpp
        let central = |central_doors| ServiceFlags {
            central_doors,
            ..ServiceFlags::default()
        };
        let opens = |control, flags| {
            let mut fiz: FizDef = rsz_physics::rig::wagon();
            fiz.doors.open_control = control;
            opens_doors(
                &VehicleDefinition::new("unit", fiz).expect("it can be built"),
                &flags,
            )
        };
        use DoorControl::*;
        assert!(
            opens(Driver, central(None))
                && opens(Driver, central(Some(false)))
                && opens(Conductor, central(None))
        );
        assert!(
            !opens(Mixed, central(None))
                && !opens(Mixed, central(Some(false)))
                && opens(Mixed, central(Some(true)))
        );
        assert!(!opens(Passenger, central(Some(true))) && !opens(Automatic, central(Some(true))));
    }

    #[test]
    fn the_conductor_and_the_brake_test_as_the_timetable_says() {
        let none = ServiceFlags::default();
        assert!(has_conductor(&none) && makes_brake_test(&none));
        for value in [true, false] {
            let flags = ServiceFlags {
                conductor: Some(value),
                brake_test: Some(value),
                ..none
            };
            assert_eq!((has_conductor(&flags), makes_brake_test(&flags)), (value, value));
        }
    }
}
