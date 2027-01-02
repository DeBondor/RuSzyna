// SPDX-License-Identifier: MPL-2.0
//! The speed of a drive along its way: the picture of it, where on it the stops and the mistakes are, and what it says at a place.

use rsz_record::drive::{DriveLog, Happening, Outcome, TracePoint, station_name};

/// Slower than this a train stands \[km/h\]: a trace has points only every few metres.
const STANDS: f32 = 3.0;
/// The most work to find the stops by their times. Beyond it a drive is no drive but a broken file.
const MOST_WORK: usize = 4_000_000;
/// The seconds of a day.
const DAY: f64 = 86_400.0;

/// The speed along the way as lines in a square of 1 by 1, whose origin is at the top on the left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    /// Where the way begins \[km\].
    pub from: f64,
    /// The way \[km\].
    pub way: f64,
    /// The highest speed of the picture \[km/h\], a multiple of `step`.
    pub top: f32,
    /// The speed from one line of the grid to the next \[km/h\].
    pub step: f32,
    /// The highest speed driven \[km/h\].
    pub fastest: f32,
    /// The speed.
    pub speed: Vec<(f32, f32)>,
    /// The limit, in pieces: it isn't known everywhere.
    pub limits: Vec<Vec<(f32, f32)>>,
    /// The pieces of the speed which are above the limit.
    pub over: Vec<Vec<(f32, f32)>>,
    /// What was measured, for a place under the pointer.
    points: Vec<TracePoint>,
}

/// What is known of a place of the way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// Where it is, 0 to 1.
    pub at: f32,
    /// How high the speed is in the picture, 0 at the top.
    pub height: f32,
    /// The way since the beginning \[km\].
    pub km: f64,
    /// The speed \[km/h\].
    pub speed: f32,
    /// The limit \[km/h\].
    pub limit: Option<f32>,
}

/// The lines of the grid for a speed: so many that one can read it, and so few that one sees the speed and not the grid.
fn grid(highest: f32) -> (f32, f32) {
    let step = [10.0, 20.0, 40.0, 50.0, 100.0_f32]
        .into_iter()
        .find(|step| highest / step <= 3.2)
        .unwrap_or(200.0);
    (step, (highest / step).ceil().max(1.0) * step)
}

/// No train gets there, km/h: a file with more is broken, and such numbers leave nothing of the picture.
const ABSURD: f32 = 1e6;

/// Makes the picture. Nothing when there is too little to see.
pub fn chart(points: &[TracePoint]) -> Option<Chart> {
    let points: Vec<TracePoint> = points
        .iter()
        .filter(|point| point.km.is_finite() && point.speed_kmh.abs() < ABSURD)
        .map(|point| TracePoint {
            limit_kmh: point.limit_kmh.filter(|limit| limit.abs() < ABSURD),
            ..*point
        })
        .collect();
    let (from, last) = (points.first()?.km, points.last()?.km);
    let way = last - from;
    if points.len() < 3 || !way.is_finite() || way <= 0.0 {
        return None;
    }
    let fastest = points.iter().map(|point| point.speed_kmh).fold(0.0, f32::max);
    let limits = points.iter().filter_map(|point| point.limit_kmh);
    // a limit far above the speed would press the picture down
    let highest = limits.fold(fastest, f32::max).min(fastest * 1.6).max(20.0);
    let (step, top) = grid(highest);
    let x = |km: f64| (((km - from) / way) as f32).clamp(0.0, 1.0);
    let y = |speed: f32| 1.0 - (speed / top).clamp(0.0, 1.0);
    let mut chart = Chart {
        from,
        way,
        top,
        step,
        fastest,
        speed: points
            .iter()
            .map(|point| (x(point.km), y(point.speed_kmh)))
            .collect(),
        ..Chart::default()
    };
    let mut open = false;
    for point in &points {
        let Some(limit) = point.limit_kmh else {
            open = false;
            continue;
        };
        let here = (x(point.km), y(limit));
        match chart.limits.last_mut().filter(|_| open) {
            Some(piece) => {
                // a limit changes at once
                if let Some((_, before)) = piece.last().copied().filter(|(_, before)| *before != here.1) {
                    piece.push((here.0, before));
                }
                piece.push(here);
            }
            None => chart.limits.push(vec![here]),
        }
        open = true;
    }
    chart.over = over(&points, x, y);
    chart.points = points;
    Some(chart)
}

/// The pieces of the speed above the limit. The limit of a point holds up to the next one.
fn over(points: &[TracePoint], x: impl Fn(f64) -> f32, y: impl Fn(f32) -> f32) -> Vec<Vec<(f32, f32)>> {
    let mut pieces: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut open = false;
    for pair in points.windows(2) {
        let [one, next] = pair else { continue };
        let Some(limit) = one.limit_kmh else {
            open = false;
            continue;
        };
        // up to a whole kilometre an hour nobody is too fast
        let limit = limit + 1.0;
        let (above, stays) = (one.speed_kmh > limit, next.speed_kmh > limit);
        if !above && !stays {
            open = false;
            continue;
        }
        // where the speed crosses the limit between the two
        let crossing = || {
            let part = (limit - one.speed_kmh) / (next.speed_kmh - one.speed_kmh);
            let part = if part.is_finite() {
                part.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (
                x(one.km + (next.km - one.km) * f64::from(part)),
                y(one.speed_kmh + (next.speed_kmh - one.speed_kmh) * part),
            )
        };
        if !open || !above {
            let first = if above {
                (x(one.km), y(one.speed_kmh))
            } else {
                crossing()
            };
            pieces.push(vec![first]);
        }
        if let Some(piece) = pieces.last_mut() {
            piece.push(if stays {
                (x(next.km), y(next.speed_kmh))
            } else {
                crossing()
            });
        }
        open = stays;
    }
    pieces
}

impl Chart {
    /// Where a place of the way is in the picture, 0 to 1.
    pub fn along(&self, km: f64) -> f32 {
        let at = ((km - self.from) / self.way) as f32;
        if at.is_finite() { at.clamp(0.0, 1.0) } else { 0.0 }
    }

    /// What was measured nearest to a place, 0 to 1.
    pub fn read(&self, at: f32) -> Option<Reading> {
        let away = |place: &(f32, f32)| (place.0 - at).abs();
        let (place, (at, height)) = self
            .speed
            .iter()
            .enumerate()
            .min_by(|(_, one), (_, other)| away(one).total_cmp(&away(other)))?;
        let point = self.points.get(place)?;
        Some(Reading {
            at: *at,
            height: *height,
            km: point.km - self.from,
            speed: point.speed_kmh,
            limit: point.limit_kmh,
        })
    }
}

/// Whether something which happened was a danger, and not only a rough hand.
pub fn is_grave(what: &Happening) -> bool {
    match what {
        Happening::SignalPassed { .. }
        | Happening::EmergencyBraking { .. }
        | Happening::Derailed { .. }
        | Happening::MissedStop { .. } => true,
        Happening::Speeding { .. }
        | Happening::ProtectionBraking
        | Happening::Jolt { .. }
        | Happening::HardBraking { .. }
        | Happening::HardCoupling { .. }
        | Happening::NoHorn
        | Happening::LeftEarly { .. } => false,
    }
}

/// How long the train needs from the beginning to each point when it goes as fast as it was measured \[s\].
fn moving(points: &[TracePoint]) -> Vec<f64> {
    let mut seconds = 0.0;
    let mut all = Vec::with_capacity(points.len());
    all.extend(points.first().map(|_| 0.0));
    for pair in points.windows(2) {
        if let [one, next] = pair {
            let speed = f64::from((one.speed_kmh + next.speed_kmh) / 2.0).max(f64::from(STANDS));
            seconds += (next.km - one.km).max(0.0) / speed * 3600.0;
        }
        all.push(seconds);
    }
    all
}

/// The points at which the train stood, one for each time it did, with both ends of the way.
fn stands(points: &[TracePoint]) -> Vec<usize> {
    let mut all = Vec::new();
    let mut slowest: Option<usize> = None;
    let speed = |place: usize| points.get(place).map_or(f32::MAX, |point| point.speed_kmh);
    for place in 0..points.len() {
        if speed(place) < STANDS {
            if slowest.is_none_or(|slowest| speed(place) < speed(slowest)) {
                slowest = Some(place);
            }
        } else {
            all.extend(slowest.take());
        }
    }
    all.extend(slowest);
    if all.first().is_none_or(|first| *first > 2) {
        all.insert(0, 0);
    }
    if let Some(last) = points.len().checked_sub(1)
        && all.last().is_some_and(|known| known + 2 < last)
    {
        all.push(last);
    }
    all
}

/// The time from one second of a day to another, also over midnight.
fn between(from: f64, to: f64) -> f64 {
    (to - from).rem_euclid(DAY)
}

/// Where on the way each stop is \[km\]. The log keeps only their times, so they are looked for among the places where the train stood:
/// those between which it needed as long as from stop to stop. A station it went past is where that was noted.
pub fn places(log: &DriveLog) -> Vec<Option<f64>> {
    let mut found = vec![None; log.stops.len()];
    let points: Vec<TracePoint> = log
        .trace
        .points()
        .iter()
        .filter(|point| point.km.is_finite() && point.speed_kmh.is_finite())
        .copied()
        .collect();
    let mut missed: Vec<(String, f64)> = log
        .events
        .iter()
        .filter_map(|event| match &event.what {
            Happening::MissedStop { station } => Some((station_name(station), event.km)),
            _ => None,
        })
        .collect();
    let mut made = Vec::new();
    for (place, (stop, found)) in log.stops.iter().zip(&mut found).enumerate() {
        if stop.outcome == Outcome::Missed {
            let name = station_name(&stop.station);
            if let Some(at) = missed.iter().position(|(station, _)| *station == name) {
                *found = Some(missed.remove(at).1);
            }
        } else {
            made.push(place);
        }
    }
    let (stands, times) = (stands(&points), moving(&points));
    let work = made
        .len()
        .saturating_mul(stands.len())
        .saturating_mul(stands.len());
    if made.is_empty() || made.len() > stands.len() || work > MOST_WORK {
        return found;
    }
    let time = |stand: usize| {
        let point = stands.get(stand).copied().unwrap_or_default();
        times.get(point).copied().unwrap_or_default()
    };
    // how badly the best way fits which ends with a stop at a stand, and where the stop before it was
    let mut table: Vec<Vec<(f64, usize)>> = Vec::with_capacity(made.len());
    let mut before = None;
    for place in &made {
        let Some(stop) = log.stops.get(*place) else {
            return found;
        };
        let came = stop.arrived.or(stop.departed).filter(|time| time.is_finite());
        let row = match (table.last(), before) {
            (Some(last), Some(left)) => {
                let needed = match (left, came) {
                    (Some(left), Some(came)) => Some(between(left, came)),
                    _ => None,
                };
                let best = |stand: usize| {
                    let fits = |(from, known): (usize, &(f64, usize))| {
                        let off = needed.map_or(0.0, |needed| (needed - (time(stand) - time(from))).abs());
                        (known.0 + off, from)
                    };
                    let ways = last.iter().enumerate().take(stand).map(fits);
                    ways.min_by(|one, other| one.0.total_cmp(&other.0))
                        .unwrap_or((f64::INFINITY, 0))
                };
                (0..stands.len()).map(best).collect()
            }
            _ => {
                // a train which begins at a station stands there already
                let needed = match (stop.planned_arrival, came) {
                    (Some(_), Some(came)) if log.began.is_finite() => between(log.began, came),
                    _ => 0.0,
                };
                let best = |stand: usize| ((needed - time(stand)).abs(), 0);
                (0..stands.len()).map(best).collect::<Vec<_>>()
            }
        };
        table.push(row);
        before = Some(stop.departed.or(stop.arrived).filter(|time| time.is_finite()));
    }
    let ends = table.last().into_iter().flatten().enumerate();
    let Some((mut stand, _)) = ends
        .filter(|(_, (cost, _))| cost.is_finite())
        .min_by(|(_, one), (_, other)| one.0.total_cmp(&other.0))
    else {
        return found;
    };
    for (place, row) in made.iter().zip(&table).rev() {
        let km = stands.get(stand).and_then(|point| points.get(*point));
        if let Some(found) = found.get_mut(*place) {
            *found = km.map(|point| point.km);
        }
        stand = row.get(stand).map_or(0, |known| known.1);
    }
    found
}

/// Where names go which belong under places of a line: each is its middle and its width. They stand in two rows and never over each
/// other; the first and the last go before the rest, and one for which there is no room is left out. Gives the left edge and the row.
pub fn labels(names: &[(f32, f32)], width: f32) -> Vec<Option<(f32, usize)>> {
    const APART: f32 = 12.0;
    let mut taken: [Vec<(f32, f32)>; 2] = [Vec::new(), Vec::new()];
    let mut all = vec![None; names.len()];
    let last = names.len().saturating_sub(1);
    let order = [0, last].into_iter().chain(1..last.max(1));
    for place in order {
        let (Some((middle, wide)), Some(None)) = (names.get(place), all.get(place)) else {
            continue;
        };
        let left = (middle - wide / 2.0).min(width - wide).max(0.0);
        let right = left + wide;
        let free = |row: &Vec<(f32, f32)>| {
            row.iter()
                .all(|(from, to)| right + APART <= *from || *to + APART <= left)
        };
        if let Some(row) = taken.iter().position(free) {
            taken[row].push((left, right));
            all[place] = Some((left, row));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_record::drive::{LoggedEvent, Stop};

    use super::*;

    fn point(km: f64, speed_kmh: f32, limit_kmh: Option<f32>) -> TracePoint {
        TracePoint {
            km,
            speed_kmh,
            limit_kmh,
        }
    }

    #[test]
    fn the_picture_of_the_speed() {
        assert_eq!(chart(&[]), None);
        assert_eq!(chart(&[point(0.0, 5.0, None); 9]), None, "it didn't move");
        let drawn = chart(&[
            point(2.0, 0.0, Some(40.0)),
            point(3.0, 50.0, Some(40.0)),
            point(4.0, 70.0, Some(80.0)),
            point(5.0, 30.0, None),
            point(6.0, 0.0, Some(80.0)),
        ])
        .unwrap();
        assert_eq!((drawn.way, drawn.top, drawn.fastest), (4.0, 80.0, 70.0));
        assert_eq!(drawn.step, 40.0);
        assert_eq!(drawn.speed.first(), Some(&(0.0, 1.0)));
        assert_eq!(drawn.speed.last(), Some(&(1.0, 1.0)));
        assert_eq!(
            drawn.limits,
            [
                vec![(0.0, 0.5), (0.25, 0.5), (0.5, 0.5), (0.5, 0.0)],
                vec![(1.0, 0.0)]
            ]
        );
        // too fast from 41 km/h on, up to where the limit rises
        assert_eq!(drawn.over.len(), 1);
        let first = drawn.over[0][0];
        assert!((first.0 - 0.205).abs() < 1e-4 && (first.1 - (1.0 - 41.0 / 80.0)).abs() < 1e-4);
        assert_eq!(drawn.over[0].last(), Some(&(0.5, 0.125)));
    }

    #[test]
    fn a_speed_no_train_has_is_left_out() {
        let usual = [
            point(2.0, 0.0, Some(40.0)),
            point(3.0, 50.0, None),
            point(4.0, 0.0, None),
        ];
        let mut broken = usual.to_vec();
        broken.insert(1, point(2.5, 3e38, None));
        broken[0].limit_kmh = Some(40.0);
        assert_eq!(chart(&broken), chart(&usual));
        broken[1] = point(2.5, f32::NAN, None);
        broken[2].limit_kmh = Some(-3e38);
        assert_eq!(chart(&broken), chart(&usual));
    }

    #[test]
    fn a_place_is_read() {
        let drawn = chart(&[
            point(2.0, 0.0, None),
            point(3.0, 50.0, Some(60.0)),
            point(4.0, 0.0, None),
        ])
        .unwrap();
        let read = drawn.read(0.6).unwrap();
        assert_eq!((read.km, read.speed, read.limit), (1.0, 50.0, Some(60.0)));
        assert_eq!(drawn.read(-5.0).unwrap().km, 0.0);
        assert_eq!(drawn.along(3.0), 0.5);
        assert_eq!(drawn.along(f64::NAN), 0.0);
    }

    #[test]
    fn the_grid_can_be_read() {
        assert_eq!(grid(20.0), (10.0, 20.0));
        assert_eq!(grid(100.0), (40.0, 120.0));
        assert_eq!(grid(120.0), (40.0, 120.0));
        assert_eq!(grid(160.0), (50.0, 200.0));
        assert!(grid(5000.0).1 >= 5000.0);
    }

    /// A drive at 60 km/h which stands at some kilometres.
    fn drive(stands: &[u32]) -> DriveLog {
        let points: Vec<_> = (0..=200)
            .map(|step| {
                let speed = if stands.contains(&(step / 10)) && step % 10 == 0 {
                    0.0
                } else {
                    60.0
                };
                serde_json::json!({ "km": f64::from(step) / 10.0, "speed_kmh": speed, "limit_kmh": null })
            })
            .collect();
        DriveLog {
            began: 1000.0,
            trace: serde_json::from_value(serde_json::json!({ "points": points, "step": 0.1 })).unwrap(),
            ..DriveLog::default()
        }
    }

    fn stop(station: &str, arrived: Option<f64>, departed: Option<f64>) -> Stop {
        Stop {
            train: String::new(),
            station: station.to_owned(),
            outcome: Outcome::Stopped,
            planned_arrival: arrived,
            planned_departure: departed,
            arrived,
            departed,
            short_of_stop: None,
        }
    }

    #[test]
    fn stops_are_found_where_the_train_stood() {
        // it stood at kilometre 5 too, before a signal, which is no stop; a kilometre takes a minute
        let mut log = drive(&[0, 5, 9, 20]);
        log.stops = vec![
            stop("A", None, Some(1100.0)),
            stop("B", Some(1100.0 + 9.0 * 60.0 + 40.0), Some(1800.0)),
            stop("C", Some(1800.0 + 11.0 * 60.0), None),
        ];
        assert_eq!(places(&log), [Some(0.0), Some(9.0), Some(20.0)]);
        log.stops[1] = Stop {
            outcome: Outcome::Missed,
            arrived: None,
            departed: None,
            ..log.stops[1].clone()
        };
        log.events = vec![LoggedEvent {
            time: 0.0,
            second_of_day: 0.0,
            km: 9.4,
            what: Happening::MissedStop {
                station: "B".to_owned(),
            },
        }];
        assert_eq!(places(&log)[1], Some(9.4));
        let mut none = drive(&[0]);
        none.stops = vec![stop("A", Some(1.0), None); 5];
        assert_eq!(places(&none), [None; 5], "it didn't stand so often");
    }

    #[test]
    fn stops_are_found_over_midnight() {
        let mut log = drive(&[0, 10, 20]);
        log.began = DAY - 100.0;
        log.stops = vec![
            stop("A", None, Some(DAY - 60.0)),
            stop("B", Some(540.0), Some(600.0)),
            stop("C", Some(1200.0), None),
        ];
        assert_eq!(places(&log), [Some(0.0), Some(10.0), Some(20.0)]);
    }

    #[test]
    fn names_dont_stand_over_each_other() {
        let names = [
            (0.0, 60.0),
            (20.0, 60.0),
            (30.0, 60.0),
            (200.0, 60.0),
            (390.0, 60.0),
        ];
        assert_eq!(
            labels(&names, 400.0),
            [
                Some((0.0, 0)),
                Some((0.0, 1)),
                None,
                Some((170.0, 0)),
                Some((340.0, 0))
            ]
        );
        assert!(labels(&[], 100.0).is_empty());
        assert_eq!(labels(&[(50.0, 20.0)], 100.0), [Some((40.0, 0))]);
    }

    #[test]
    fn a_danger_is_more_than_a_jolt() {
        assert!(is_grave(&Happening::Derailed { speed_kmh: 40.0 }));
        assert!(!is_grave(&Happening::Jolt { jerk: 1.0 }));
    }

    proptest! {
        #[test]
        fn the_picture_stays_in_its_frame(
            all in proptest::collection::vec((any::<f64>(), any::<f32>(), any::<Option<f32>>()), 0..40),
            at in any::<f32>()
        ) {
            let points: Vec<_> = all.into_iter().map(|(km, speed, limit)| point(km, speed, limit)).collect();
            if let Some(drawn) = chart(&points) {
                let lines = drawn.speed.iter().chain(drawn.limits.iter().flatten());
                for (x, y) in lines.chain(drawn.over.iter().flatten()) {
                    prop_assert!((0.0..=1.0).contains(x) && (0.0..=1.0).contains(y), "{x} {y}");
                }
                prop_assert!(drawn.read(at).is_some());
            }
        }

        #[test]
        fn any_times_give_as_many_places(
            times in proptest::collection::vec((any::<Option<f64>>(), any::<Option<f64>>()), 0..8)
        ) {
            let mut log = drive(&[0, 3, 7, 20]);
            log.stops = times.into_iter().map(|(arrived, departed)| stop("A", arrived, departed)).collect();
            prop_assert_eq!(places(&log).len(), log.stops.len());
        }

        #[test]
        fn names_stay_in_their_place(
            names in proptest::collection::vec((0.0_f32..500.0, 10.0_f32..120.0), 0..20)
        ) {
            for (label, (_, wide)) in labels(&names, 500.0).into_iter().zip(&names) {
                if let Some((left, row)) = label {
                    prop_assert!(left >= 0.0 && left + wide <= 500.01 && row < 2);
                }
            }
        }
    }
}
