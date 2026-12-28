// SPDX-License-Identifier: MPL-2.0
//! The line ahead of a train: where which speed is allowed, the signals with what they show, the stops, and the vehicle on the way.
//!
//! The driver of the simulation knows the line as far as he needs it to brake. What lies beyond is looked up here along the way the
//! switches are set, and nothing of it goes back into the simulation.

use rsz_ai::command::{Reading, SignKind};
use rsz_ai::scene::SignId;
use rsz_ai::table::{PointFlags as F, Source, SpeedPoint};
use rsz_ai::{Driver, Orders};
use rsz_core::VehicleId;
use rsz_events::{Passage, Substitutes};
use rsz_scenery::TrackKind;
use rsz_scenery::timetable::{same_station, station_caption, stop_point_station};
use rsz_sim::Simulation;

/// How far the line is shown, metres.
pub const REACH: f64 = 4000.0;
/// What is nearer than this is passed, metres: the picture goes on between two looks, and what it has left behind mustn't come back.
const PASSED: f64 = 0.5;
/// The most tracks of one look: a scenery may have them a millimetre long.
const MOST_TRACKS: usize = 600;
/// The most places told of. More than these nobody could read.
const MOST: usize = 64;

/// The upper and the lower lamp of a signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glass {
    /// Stop.
    Red,
    /// Go.
    Green,
    /// Mind the next one, or go slowly over the switches.
    Orange,
    /// For shunting, and past a signal at stop.
    White,
    /// No shunting.
    Blue,
}

/// What a signal shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lamps {
    /// The main lamp.
    pub upper: Glass,
    /// It blinks.
    pub blinks: bool,
    /// The one below it.
    pub lower: Option<Glass>,
}

impl Lamps {
    /// The substitute signal: past the signal at stop, slowly.
    pub const SUBSTITUTE: Self = Self {
        upper: Glass::White,
        blinks: true,
        lower: None,
    };

    /// By the text and the numbers of the memory cell of a signal: the speed past it, and the one past the next signal.
    pub fn of(text: &str, [first, second]: [f64; 2]) -> Option<Self> {
        let one = |upper| Self {
            upper,
            blinks: false,
            lower: None,
        };
        Some(match text {
            "SetVelocity" if first == 0.0 => one(Glass::Red),
            "SetVelocity" => {
                let is_limited = |speed: f64| (1.0..131.0).contains(&speed);
                let (upper, blinks) = match second {
                    0.0 => (Glass::Orange, false),
                    speed if is_limited(speed) && speed <= 60.0 => (Glass::Orange, true),
                    speed if is_limited(speed) => (Glass::Green, true),
                    _ => (Glass::Green, false),
                };
                Self {
                    upper,
                    blinks,
                    lower: is_limited(first).then_some(Glass::Orange),
                }
            }
            "ShuntVelocity" if first == 0.0 => one(Glass::Blue),
            "ShuntVelocity" => one(Glass::White),
            _ => return None,
        })
    }
}

/// From here on another speed is allowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// How far ahead, metres. The first one is at 0.
    pub at: f64,
    /// km/h. Nothing: no limit is known.
    pub speed: Option<f64>,
}

/// A signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    /// How far ahead, metres.
    pub at: f64,
    /// What it shows.
    pub lamps: Lamps,
}

/// A place to stop at a platform.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    /// How far ahead its W4 board is, metres.
    pub at: f64,
    /// Its name, as the player reads it.
    pub name: String,
    /// The train is to stop there.
    pub stops: bool,
}

/// The line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AheadFacts {
    /// The second of the world this was so. The train goes on until the next look.
    pub time: f64,
    /// How far the line is known, metres.
    pub reach: f64,
    /// The speeds allowed.
    pub limits: Vec<Step>,
    /// The signals, the nearest first.
    pub signals: Vec<Signal>,
    /// The stops, the nearest first.
    pub stations: Vec<Station>,
    /// The end of the vehicle on the way, metres.
    pub vehicle: Option<f64>,
}

/// A limit on a part of the line, from and to in metres ahead of the head of the train.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    from: f64,
    to: f64,
    speed: f64,
}

/// What of the driver counts beside the places of his table.
#[derive(Clone, Copy, Debug)]
struct Known {
    /// The orders he has.
    orders: Orders,
    /// The length of the train, metres: a limit is over when all of it is past it.
    length: f64,
    /// The speed nothing lets him go over, km/h.
    most: Option<f64>,
    /// Of the last signal passed, of the last board for a stretch, and of the line. Under 0: none.
    signal: f64,
    section: f64,
    road: f64,
}

/// The limits which hold on parts of the line, by the places in their order.
fn held(points: &[SpeedPoint], known: Known, reach: f64) -> Vec<Held> {
    let mut held = Vec::new();
    let ahead = |from: usize| points.iter().skip(from + 1);
    let is_signal = |point: &SpeedPoint| point.is_signal_for(known.orders);
    // the speed of a signal ends with its area, else past the switches behind it, and at the next signal at the latest
    let end_of_signal = |from: Option<usize>, start: f64| {
        let rest = || points.iter().skip(from.map_or(0, |from| from + 1));
        // the driver keeps the speed of the last one he took note of until he takes note of another
        let is_next = |point: &&SpeedPoint| match from {
            Some(_) => point.distance > start,
            None => !point.flags.any(F::ELAPSED),
        };
        let next = rest().find(|point| is_signal(point) && is_next(point));
        let next = next.map_or(reach, |point| point.distance);
        let area =
            rest().find(|point| point.flags.any(F::AREA_END) && point.distance >= start - known.length);
        if let Some(area) = area {
            return (area.distance + known.length).min(next);
        }
        let switches = rest().filter(|point| point.flags.any(F::SWITCH) && point.distance < next);
        let last = switches.map(|point| point.distance).reduce(f64::max);
        last.map_or(next, |last| (last + known.length).min(next))
    };
    for (speed, end) in [
        (known.signal, end_of_signal(None, 0.0)),
        (known.section, next_of(points, F::SECTION_SPEED, reach)),
        (known.road, next_of(points, F::ROAD_SPEED, reach)),
    ] {
        if speed >= 0.0 {
            held.push(Held {
                from: f64::MIN,
                to: end,
                speed,
            });
        }
    }
    for (place, point) in points.iter().enumerate() {
        if !point.flags.any(F::ENABLED) || point.velocity < 0.0 || point.flags.any(F::PASSENGER_STOP) {
            continue;
        }
        // a disc for shunting holds no train
        if point.flags.any(F::SIGNAL.with(F::SHUNT_SIGNAL)) && !is_signal(point) {
            continue;
        }
        let from = point.distance + point.beyond;
        let to = if point.velocity == 0.0 {
            // beyond a stop nothing counts yet
            f64::MAX
        } else if point.flags.any(F::TRACK) {
            let next = ahead(place).find(|next| next.flags.any(F::TRACK));
            next.map_or(reach, |next| next.distance) + known.length
        } else if from < 0.0 && point.flags.any(F::ELAPSED) {
            // what a sign passed says is among what the driver keeps, once he has looked round
            continue;
        } else if point.flags.any(F::POINT_SPEED) {
            from + known.length
        } else if point.flags.any(F::SECTION_SPEED) {
            next_from(ahead(place), F::SECTION_SPEED, reach)
        } else if point.flags.any(F::ROAD_SPEED) {
            next_from(ahead(place), F::ROAD_SPEED, reach)
        } else if is_signal(point) {
            end_of_signal(Some(place), from)
        } else {
            continue;
        };
        held.push(Held {
            from,
            to,
            speed: point.velocity,
        });
    }
    held
}

fn next_of(points: &[SpeedPoint], kind: F, reach: f64) -> f64 {
    next_from(
        points.iter().filter(|point| !point.flags.any(F::ELAPSED)),
        kind,
        reach,
    )
}

fn next_from<'p>(mut points: impl Iterator<Item = &'p SpeedPoint>, kind: F, reach: f64) -> f64 {
    points
        .find(|point| point.flags.any(kind))
        .map_or(reach, |point| point.distance)
}

/// The lowest of all limits at each place, as steps.
fn steps(held: &[Held], most: Option<f64>, reach: f64) -> Vec<Step> {
    let edges = held.iter().flat_map(|one| [one.from, one.to]);
    let mut edges: Vec<f64> = edges.filter(|edge| (PASSED..reach).contains(edge)).collect();
    edges.push(PASSED);
    edges.sort_by(f64::total_cmp);
    let mut steps: Vec<Step> = Vec::new();
    for at in edges {
        let holds = held.iter().filter(|one| one.from <= at && at < one.to);
        let speed = holds.map(|one| one.speed).chain(most).reduce(f64::min);
        if steps.last().is_none_or(|last| last.speed != speed) && steps.len() < MOST {
            steps.push(Step {
                at: if at <= PASSED { 0.0 } else { at },
                speed,
            });
        }
    }
    steps
}

/// Goes on along the way as the switches are set, from where the driver stopped looking.
fn look_on(simulation: &Simulation, points: &mut Vec<SpeedPoint>, known: Known) -> f64 {
    let network = simulation.network();
    let Some(last) = points.last().copied() else {
        return 0.0;
    };
    let (Some(Source::Track(mut id)), mut distance) = (last.source, last.distance) else {
        return last.distance.max(0.0);
    };
    points.pop();
    let mut forwards = !last.flags.any(F::REVERSE);
    let mut speed = None;
    for _ in 0..MOST_TRACKS {
        if distance >= REACH {
            return REACH;
        }
        let Some(track) = network.track(id) else {
            break;
        };
        let set = match track.kind {
            TrackKind::Switch => network.state(id).set & 1,
            // which way over a crossing of roads isn't known
            TrackKind::Cross => break,
            TrackKind::Plain | TrackKind::Table => 0,
        };
        let path = track.path(set);
        let length = path.length();
        if !length.is_finite() {
            break;
        }
        let program = simulation.events().program();
        let passage = if forwards {
            Passage::ByEnd
        } else {
            Passage::ByStart
        };
        for event in program.track_events(id, passage, true) {
            if !program.is_passive(*event)
                || points
                    .iter()
                    .any(|point| point.event() == Some(SignId::Event(*event)))
            {
                continue;
            }
            let Some(sign) = simulation.events().sign(*event) else {
                continue;
            };
            let along = path.nearest(sign.position);
            let along = if forwards { along } else { 1.0 - along };
            let (point, _) = SpeedPoint::of_event(
                SignId::Event(*event),
                &Reading::of(&sign),
                distance + along * length,
                known.length,
                known.orders,
                false,
            );
            points.push(point);
        }
        let own = network.velocity(id);
        if speed != Some(own) || track.kind == TrackKind::Switch {
            speed = Some(own);
            let flags = if forwards {
                F::ENABLED
            } else {
                F::ENABLED.with(F::REVERSE)
            };
            points.push(SpeedPoint::of_track(network, Some(id), distance, flags));
        }
        distance += length;
        let Some((link, turns)) = network.onward(id, set, u8::from(forwards)) else {
            // the end of the rails
            let mut end = SpeedPoint::of_track(network, Some(id), distance, F::ENABLED);
            end.velocity = 0.0;
            points.push(end);
            break;
        };
        id = link.track;
        forwards = forwards != turns;
    }
    distance.clamp(0.0, REACH)
}

/// Whether the train of a driver is to stop at a station of its timetable it hasn't been to.
fn is_to_stop(driver: &Driver, name: &str) -> bool {
    let run = &driver.service.run;
    let stops = &run.timetable.stops;
    stops
        .iter()
        .enumerate()
        .skip(run.index.saturating_sub(1))
        .any(|(place, stop)| {
            let halts = stop.arrival.is_some() || place + 1 == stops.len();
            halts && same_station(&stop.station.written, name)
        })
}

/// Whether a signal shows the substitute signal, by its lamps.
fn is_substitute(simulation: &Simulation, substitutes: &Substitutes, sign: &rsz_events::Sign<'_>) -> bool {
    let lamps = |model| Some(simulation.objects().get(model)?.lights);
    sign.cell.is_some_and(|cell| substitutes.is_shown(cell, lamps))
}

/// What lies ahead of a train. `substitutes` are those of the scenery.
pub fn ahead(simulation: &Simulation, vehicle: VehicleId, substitutes: &Substitutes) -> Option<AheadFacts> {
    let driver = simulation.driver(vehicle)?;
    let seen = simulation.view().vehicle(vehicle)?;
    if !seen.vehicle().is_rail() {
        return None;
    }
    let speeds = &driver.speeds;
    let orders = driver.assignment.list.current();
    let timetable = driver.service.run.max_speed;
    let limits = [
        Some(driver.train.max_speed),
        orders.any(Orders::OBEY_TRAIN).then_some(timetable),
        (!orders.any(Orders::OBEY_TRAIN.with(Orders::BANK))).then_some(driver.assignment.shunt_speed),
    ];
    let known = Known {
        orders,
        length: driver.train.length,
        most: limits
            .into_iter()
            .flatten()
            .filter(|speed| *speed > 0.0)
            .reduce(f64::min),
        signal: speeds.signal_last,
        section: speeds.limit_last,
        road: speeds.road,
    };
    let stands = seen.velocity().abs() < 0.01;
    // the driver looks round now and then, and the train has gone on since
    let since = driver.table.moved;
    // a train which stands has the same facts from look to look, and one which moves is followed to the centimetre
    let metres = |away: f64| {
        if stands {
            (away * 10.0).round() / 10.0
        } else {
            away
        }
    };
    let mut points = driver.table.points.clone();
    for point in &mut points {
        point.come_nearer(since);
    }
    let reach = look_on(simulation, &mut points, known);
    points.sort_by(|one, other| one.distance.total_cmp(&other.distance));
    let mut limits = steps(&held(&points, known, reach), known.most, reach);
    for step in &mut limits {
        step.at = metres(step.at);
    }
    let mut signals = Vec::new();
    let mut stations: Vec<Station> = Vec::new();
    for point in points
        .iter()
        .filter(|point| (PASSED..reach).contains(&point.distance))
    {
        let Some(SignId::Event(event)) = point.event() else {
            continue;
        };
        let Some(sign) = simulation.events().sign(event) else {
            continue;
        };
        let at = metres(point.distance);
        if Reading::of(&sign).kind == SignKind::PassengerStopPoint {
            let written = stop_point_station(sign.command);
            let name = station_caption(written);
            // a platform has a board for each length of a train
            if !name.is_empty() && !stations.iter().any(|known| known.name == name) && stations.len() < MOST {
                stations.push(Station {
                    at,
                    stops: is_to_stop(driver, written),
                    name,
                });
            }
        } else if point.is_signal_for(orders)
            && signals.len() < MOST
            && let Some(lamps) = Lamps::of(sign.command, sign.values)
        {
            let lamps = if lamps.upper != Glass::Red && is_substitute(simulation, substitutes, &sign) {
                Lamps::SUBSTITUTE
            } else {
                lamps
            };
            signals.push(Signal { at, lamps });
        }
    }
    let obstacle = Some(&driver.obstacle).filter(|obstacle| obstacle.vehicle.is_some());
    Some(AheadFacts {
        // a train which stands has the same facts from look to look
        time: if stands { 0.0 } else { simulation.time() },
        reach: reach.round(),
        limits,
        signals,
        stations,
        vehicle: obstacle
            .map(|obstacle| metres((obstacle.distance.abs() - since).max(0.0)))
            .filter(|away| *away < REACH),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::{EventId, TrackId};

    fn known() -> Known {
        Known {
            orders: Orders::OBEY_TRAIN,
            length: 200.0,
            most: Some(120.0),
            signal: -1.0,
            section: -1.0,
            road: -1.0,
        }
    }

    fn event(distance: f64, velocity: f64, flags: F) -> SpeedPoint {
        SpeedPoint {
            source: Some(Source::Event(SignId::Event(EventId(1)))),
            distance,
            velocity,
            flags: flags.with(F::ENABLED).with(F::EVENT),
            ..SpeedPoint::default()
        }
    }

    fn track(distance: f64, velocity: f64, flags: F) -> SpeedPoint {
        SpeedPoint {
            source: Some(Source::Track(TrackId(1))),
            distance,
            velocity,
            flags: flags.with(F::ENABLED).with(F::TRACK),
            ..SpeedPoint::default()
        }
    }

    fn line(points: &[SpeedPoint], known: Known) -> Vec<(f64, f64)> {
        let found = steps(&held(points, known, REACH), known.most, REACH);
        found
            .iter()
            .map(|step| (step.at, step.speed.unwrap_or(-1.0)))
            .collect()
    }

    #[test]
    fn a_slow_track_holds_until_all_of_the_train_is_past_it() {
        let points = [
            track(-50.0, 100.0, F::NONE),
            track(600.0, 40.0, F::NONE),
            track(900.0, 100.0, F::NONE),
        ];
        assert_eq!(
            line(&points, known()),
            [(0.0, 100.0), (600.0, 40.0), (1100.0, 100.0)]
        );
    }

    #[test]
    fn the_speed_of_a_signal_ends_behind_its_switches() {
        let points = [
            event(500.0, 60.0, F::SIGNAL),
            track(700.0, -1.0, F::SWITCH),
            track(730.0, -1.0, F::NONE),
            event(3000.0, 0.0, F::SIGNAL),
        ];
        let expected = [(0.0, 120.0), (500.0, 60.0), (900.0, 120.0), (3000.0, 0.0)];
        assert_eq!(line(&points, known()), expected);
        // where the end of its area is marked, it ends there
        let marked = [points[0], points[1], event(800.0, -1.0, F::AREA_END)];
        assert_eq!(line(&marked, known())[2], (1000.0, 120.0));
        // the one passed last still holds
        let passed = Known {
            signal: 40.0,
            ..known()
        };
        assert_eq!(line(&points[1..], passed)[..2], [(0.0, 40.0), (900.0, 120.0)]);
    }

    #[test]
    fn a_disc_for_shunting_holds_who_shunts_and_no_train() {
        let points = [event(400.0, 0.0, F::SHUNT_SIGNAL), event(900.0, 0.0, F::SIGNAL)];
        assert_eq!(line(&points, known()), [(0.0, 120.0), (900.0, 0.0)]);
        let shunts = Known {
            orders: Orders::SHUNT,
            ..known()
        };
        assert_eq!(line(&points, shunts), [(0.0, 120.0), (400.0, 0.0)]);
        // the same disc once shunting is allowed
        let open = [event(400.0, 40.0, F::SHUNT_SIGNAL), points[1]];
        assert_eq!(line(&open, shunts), [(0.0, 120.0), (400.0, 40.0), (900.0, 0.0)]);
    }

    #[test]
    fn a_signal_just_passed_holds_before_the_driver_has_taken_note() {
        let points = [event(-3.0, 60.0, F::SIGNAL), track(500.0, 100.0, F::SWITCH)];
        assert_eq!(line(&points, known())[0], (0.0, 60.0));
        // that of the one before it is over
        let slower = Known {
            signal: 40.0,
            ..known()
        };
        assert_eq!(line(&points, slower)[0], (0.0, 60.0));
        let noted = event(-3.0, 60.0, F::SIGNAL.with(F::ELAPSED));
        assert_eq!(line(&[noted, points[1]], known())[0], (0.0, 120.0));
    }

    #[test]
    fn what_is_as_good_as_passed_is_no_longer_ahead() {
        let points = [track(-50.0, 80.0, F::NONE), track(0.3, 40.0, F::NONE)];
        assert_eq!(line(&points, known()), [(0.0, 40.0)]);
    }

    #[test]
    fn boards_hold_until_the_next_one_and_a_stop_for_people_is_no_limit() {
        let points = [
            event(300.0, 70.0, F::SECTION_SPEED),
            event(800.0, 0.0, F::PASSENGER_STOP),
            event(1500.0, -1.0, F::SECTION_SPEED),
        ];
        assert_eq!(
            line(&points, known()),
            [(0.0, 120.0), (300.0, 70.0), (1500.0, 120.0)]
        );
        let nothing = Known {
            most: None,
            ..known()
        };
        assert_eq!(line(&[], nothing), [(0.0, -1.0)]);
    }

    #[test]
    fn lamps_are_those_of_the_polish_signals() {
        let lamps = |first, second| {
            let lamps = Lamps::of("SetVelocity", [first, second]).unwrap();
            (lamps.upper, lamps.blinks, lamps.lower)
        };
        assert_eq!(lamps(0.0, 0.0), (Glass::Red, false, None));
        assert_eq!(lamps(-1.0, -1.0), (Glass::Green, false, None));
        assert_eq!(lamps(-1.0, 100.0), (Glass::Green, true, None));
        assert_eq!(lamps(-1.0, 40.0), (Glass::Orange, true, None));
        assert_eq!(lamps(-1.0, 0.0), (Glass::Orange, false, None));
        assert_eq!(lamps(40.0, -1.0), (Glass::Green, false, Some(Glass::Orange)));
        assert_eq!(lamps(60.0, 0.0), (Glass::Orange, false, Some(Glass::Orange)));
        assert_eq!(
            Lamps::of("ShuntVelocity", [40.0, 0.0]).unwrap().upper,
            Glass::White
        );
        assert_eq!(Lamps::of("Emergency_brake", [0.0, 0.0]), None);
    }
}
