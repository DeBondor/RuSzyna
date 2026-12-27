// SPDX-License-Identifier: MPL-2.0
//! A timetable as a graph: time to the right, the stations below each other, as the people who plan trains draw it.

use rsz_scenery::timetable::{Clock, Timetable};

/// When a train is at a station, in minutes from midnight of the day it begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// When it comes.
    pub arrives: f32,
    /// When it goes.
    pub leaves: f32,
    /// It stops there for passengers or for its work.
    pub stops: bool,
}

fn minutes(clock: Clock) -> Option<f32> {
    let minutes = clock.hour as f32 * 60.0 + clock.minute;
    (minutes.is_finite() && (0.0..=48.0 * 60.0).contains(&minutes)).then_some(minutes)
}

/// The points of all stations. Where nothing is written the train is there between its neighbours; without any time there is no graph.
pub fn course(table: &Timetable) -> Option<Vec<Point>> {
    let count = table.stops.len();
    let mut last: Option<f32> = None;
    // a train which goes on after midnight doesn't come back in time
    let mut after = |time: Option<f32>| {
        let mut time = time?;
        while last.is_some_and(|last| time < last - 12.0 * 60.0) {
            time += 24.0 * 60.0;
        }
        time = last.map_or(time, |last| time.max(last));
        last = Some(time);
        Some(time)
    };
    let known: Vec<Option<(f32, f32)>> = table
        .stops
        .iter()
        .map(|stop| {
            let arrives = after(stop.arrival.and_then(minutes));
            let leaves = after(stop.departure.and_then(minutes));
            Some((arrives.or(leaves)?, leaves.or(arrives)?))
        })
        .collect();
    if count < 2 || known.iter().flatten().count() < 2 {
        return None;
    }
    let mut points = Vec::with_capacity(count);
    for (place, stop) in table.stops.iter().enumerate() {
        let here = known.get(place).copied().flatten().or_else(|| {
            let before = (0..place)
                .rev()
                .find_map(|at| known[at].map(|(_, leaves)| (at, leaves)));
            let next = (place + 1..count).find_map(|at| known[at].map(|(arrives, _)| (at, arrives)));
            let time = match (before, next) {
                (Some((from, start)), Some((to, end))) => {
                    start + (end - start) * (place - from) as f32 / (to - from) as f32
                }
                (Some((_, time)), None) | (None, Some((_, time))) => time,
                (None, None) => return None,
            };
            Some((time, time))
        })?;
        points.push(Point {
            arrives: here.0,
            leaves: here.1,
            stops: stop.arrival.is_some() || place == 0 || place + 1 == count,
        });
    }
    let whole = points.last()?.leaves - points.first()?.arrives;
    (whole > 0.0).then_some(points)
}

/// Round times for the lines across the graph, minutes from midnight: at most `most` of them.
pub fn grid(from: f32, to: f32, most: usize) -> Vec<f32> {
    let step = [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 240.0]
        .into_iter()
        .find(|step| ((to - from) / step) as usize <= most)
        .unwrap_or(480.0);
    let mut at = (from / step).ceil() * step;
    let mut lines = Vec::new();
    while at <= to && lines.len() < 100 {
        lines.push(at);
        at += step;
    }
    lines
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_scenery::timetable::Stop;

    use super::*;

    type Written = Option<(i32, f32)>;

    fn table(stops: &[(Written, Written)]) -> Timetable {
        let clock = |time: Written| time.map(|(hour, minute)| Clock { hour, minute });
        Timetable {
            stops: stops
                .iter()
                .map(|(arrival, departure)| Stop {
                    arrival: clock(*arrival),
                    departure: clock(*departure),
                    ..Stop::default()
                })
                .collect(),
            ..Timetable::default()
        }
    }

    #[test]
    fn a_train_goes_on_after_midnight() {
        let points = course(&table(&[
            (None, Some((23, 50.0))),
            (None, None),
            (Some((0, 10.0)), Some((0, 12.0))),
            (Some((0, 30.0)), Some((0, 30.0))),
        ]))
        .unwrap();
        let day = 24.0 * 60.0;
        let times: Vec<_> = points.iter().map(|point| (point.arrives, point.leaves)).collect();
        assert_eq!(
            times,
            [
                (day - 10.0, day - 10.0),
                (day, day),
                (day + 10.0, day + 12.0),
                (day + 30.0, day + 30.0)
            ]
        );
        assert_eq!(
            points.iter().map(|point| point.stops).collect::<Vec<_>>(),
            [true, false, true, true]
        );
    }

    #[test]
    fn without_times_there_is_no_graph() {
        assert_eq!(course(&Timetable::default()), None);
        assert_eq!(course(&table(&[(None, None), (None, None)])), None);
        assert_eq!(course(&table(&[(None, Some((5, 0.0))), (None, None)])), None);
        assert_eq!(
            course(&table(&[(None, Some((5, 0.0))), (Some((5, 0.0)), None)])),
            None
        );
    }

    #[test]
    fn round_times_lie_across_it() {
        assert_eq!(grid(302.0, 340.0, 6), [310.0, 320.0, 330.0, 340.0]);
        assert_eq!(grid(0.0, 600.0, 6), [0.0, 120.0, 240.0, 360.0, 480.0, 600.0]);
        assert!(grid(0.0, 1e9, 6).len() <= 100);
    }

    proptest! {
        #[test]
        fn time_never_goes_back(stops in proptest::collection::vec(
            (proptest::option::of((-5..60_i32, -9.0..99.0_f32)), proptest::option::of((-5..60_i32, -9.0..99.0_f32))), 0..12)
        ) {
            if let Some(points) = course(&table(&stops)) {
                prop_assert_eq!(points.len(), stops.len());
                for pair in points.windows(2) {
                    prop_assert!(pair[0].arrives <= pair[0].leaves && pair[0].leaves <= pair[1].arrives, "{:?}", points);
                }
            }
        }
    }
}
