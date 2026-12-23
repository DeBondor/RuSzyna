// SPDX-License-Identifier: MPL-2.0
//! The route ahead of a train as a strip: what comes, and how far it is. The original only shows it on its map, by the colour of
//! the tracks.

use std::collections::HashSet;

use rsz_core::VehicleId;
use rsz_core::glam::DVec2;
use rsz_scenery::TrackKind;
use rsz_track::wayside::{RoutePlace, RouteStretch, route_length};
use rsz_track::{MapPath, Network};

use crate::besides::What;
use crate::lines::simplified;
use crate::map::{Live, Map};
use crate::posts::Kilometre;
use crate::signals::{Aspect, limit};

mod draw;

/// The farthest a strip goes, metres.
const FARTHEST: f64 = 100_000.0;
/// The height of the track is taken every so many metres.
const HEIGHT_STEP: f64 = 25.0;
/// How far the height may be off for the gradients, metres.
const HEIGHT_OFF: f64 = 0.25;
/// Gradients nearer to each other than that are one, per mille.
const SAME_GRADIENT: f64 = 0.4;
/// How far posts are looked for, metres.
const POST_SEARCH: f64 = 3000.0;

/// Something along the route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StripThing {
    /// A signal for this way, by its place in the list of the map.
    Signal {
        /// Which one.
        signal: usize,
        /// What it shows now.
        aspect: Aspect,
    },
    /// A stop point for this way: the station and the stop, by their places in the lists.
    Stop {
        /// The station.
        station: usize,
        /// Of its stops.
        stop: usize,
    },
    /// A board with a speed limit, km/h. None: the limit ends.
    Limit(Option<f64>),
    /// The points of a switch, or its end from behind.
    Switch {
        /// The route goes to its branch, or comes from it.
        diverging: bool,
        /// The route comes from behind.
        trailing: bool,
    },
    /// A kilometre post.
    Post(Kilometre),
    /// A track with vehicles on it begins.
    Occupied,
}

/// Something along the route and its distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripItem {
    /// From the head of the train, metres.
    pub at: f64,
    /// What it is.
    pub thing: StripThing,
}

/// A value which holds for a stretch of the route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span<T> {
    /// Where it begins, metres.
    pub from: f64,
    /// Where it ends, metres.
    pub to: f64,
    /// The value.
    pub value: T,
}

/// Why the strip ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripEnd {
    /// It goes on, only nobody asked for more.
    Asked,
    /// The tracks end there.
    Track,
}

/// The route ahead of a train, with the switches as they are set.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// How far it goes, metres.
    pub length: f64,
    /// Why it ends.
    pub end: StripEnd,
    /// What comes, by the distance.
    pub items: Vec<StripItem>,
    /// The limits of the tracks, km/h. None: the track has none. 0: it is shut.
    pub limits: Vec<Span<Option<f64>>>,
    /// The gradients, per mille, climbing above 0.
    pub gradients: Vec<Span<f64>>,
    /// The height of the track over that at the start, by the distance, metres.
    pub heights: Vec<[f64; 2]>,
}

impl Map {
    /// The route ahead of a place, `reach` metres at most. `own` are the vehicles of the train, which don't stand in its own way.
    pub fn strip(&self, live: &Live<'_>, place: RoutePlace, reach: f64, own: &[VehicleId]) -> Strip {
        let reach = if reach.is_finite() {
            reach.clamp(0.0, FARTHEST)
        } else {
            FARTHEST
        };
        let network = live.network;
        let route = network.route_ahead(place, reach);
        let length = route_length(&route);
        let mut strip = Strip {
            length,
            end: if length < reach - 0.01 {
                StripEnd::Track
            } else {
                StripEnd::Asked
            },
            items: Vec::new(),
            limits: Vec::new(),
            gradients: Vec::new(),
            heights: heights(network, &route, length),
        };
        strip.gradients = gradients(&strip.heights);
        let mut seen = HashSet::new();
        let mut was_occupied = false;
        for stretch in &route {
            let forwards = goes_forwards(stretch, place);
            let path = path_of(network, stretch);
            let mut add = |at: f64, thing| strip.items.push(StripItem { at, thing });
            for beside in self.besides.on(stretch.track) {
                let own_way = beside.place.path == path.path;
                let is_post = matches!(beside.what, What::Post(_));
                if !own_way || (beside.place.forwards != forwards && !is_post) {
                    continue;
                }
                let along = (beside.place.distance - stretch.from) * if forwards { 1.0 } else { -1.0 };
                if along < 0.0 || along > stretch.length() || !seen.insert(beside.what) {
                    continue;
                }
                let thing = match beside.what {
                    What::Signal(at) => {
                        let Some(signal) = self.signals.get(at as usize) else {
                            continue;
                        };
                        StripThing::Signal {
                            signal: at as usize,
                            aspect: live.aspect(signal),
                        }
                    }
                    What::Stop(station, stop) => StripThing::Stop {
                        station: station as usize,
                        stop: stop as usize,
                    },
                    What::Limit(event) => {
                        let Some(sign) = live.events.sign(event) else {
                            continue;
                        };
                        StripThing::Limit(limit(sign.values[0]).filter(|speed| *speed > 0.0))
                    }
                    What::Post(at) => {
                        let Some((post, _)) = self.posts.get(at as usize) else {
                            continue;
                        };
                        StripThing::Post(post.kilometre)
                    }
                };
                add(stretch.start + along, thing);
            }
            if network
                .track(stretch.track)
                .is_some_and(|track| track.kind == TrackKind::Switch)
                && stretch.start > 0.0
            {
                let thing = StripThing::Switch {
                    diverging: path.path == 1,
                    trailing: !forwards,
                };
                add(stretch.start, thing);
            }
            let vehicles = &network.state(stretch.track).vehicles;
            let occupied = vehicles.iter().any(|vehicle| !own.contains(vehicle));
            if occupied && !was_occupied {
                add(stretch.start, StripThing::Occupied);
            }
            was_occupied = occupied;
            let shut = network.state(stretch.track).damage & 128 != 0;
            let value = if shut {
                Some(0.0)
            } else {
                limit(network.velocity(stretch.track)).filter(|speed| *speed > 0.0)
            };
            let to = stretch.start + stretch.length();
            match strip.limits.last_mut() {
                Some(last) if last.value == value => last.to = to,
                _ => strip.limits.push(Span {
                    from: stretch.start,
                    to,
                    value,
                }),
            }
        }
        strip.items.sort_by(|a, b| a.at.total_cmp(&b.at));
        strip
    }

    /// Where along its line a place is, metres, by the kilometre posts around it. None where there are fewer than two of them.
    pub fn kilometre_at(&self, network: &Network, place: RoutePlace) -> Option<f64> {
        let mut posts: Vec<(f64, f64)> = Vec::new();
        for (forwards, sign) in [(place.forwards, 1.0), (!place.forwards, -1.0)] {
            let from = RoutePlace { forwards, ..place };
            for stretch in network.route_ahead(from, POST_SEARCH) {
                let path = path_of(network, &stretch).path;
                for beside in self.besides.on(stretch.track) {
                    let What::Post(at) = beside.what else { continue };
                    let along = (beside.place.distance - stretch.from).abs();
                    let (low, high) = (stretch.from.min(stretch.to), stretch.from.max(stretch.to));
                    if beside.place.path == path && (low..=high).contains(&beside.place.distance) {
                        let post = self.posts.get(at as usize)?;
                        posts.push((
                            sign * (stretch.start + along),
                            f64::from(post.0.kilometre.0) * 100.0,
                        ));
                    }
                }
            }
        }
        posts.sort_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
        let (at, first) = *posts.first()?;
        // the nearest post with another number tells which way they count; a broken pair of them tells nothing
        let (_, way) = posts.iter().find_map(|(other_at, other)| {
            let slope = (other - first) / (other_at - at);
            (0.5..2.0)
                .contains(&slope.abs())
                .then_some((other_at, slope.signum()))
        })?;
        Some(first - at * way)
    }
}

/// Which way a stretch is gone along. One of no length goes on as the place it came from.
fn goes_forwards(stretch: &RouteStretch, place: RoutePlace) -> bool {
    if stretch.to == stretch.from {
        place.forwards
    } else {
        stretch.to > stretch.from
    }
}

fn path_of(network: &Network, stretch: &RouteStretch) -> MapPath {
    let is_switch = network
        .track(stretch.track)
        .is_some_and(|track| track.kind == TrackKind::Switch);
    let path = if is_switch {
        stretch.path.unwrap_or(network.state(stretch.track).set) & 1
    } else {
        0
    };
    MapPath {
        track: stretch.track,
        path,
    }
}

fn heights(network: &Network, route: &[RouteStretch], length: f64) -> Vec<[f64; 2]> {
    let steps = (length / HEIGHT_STEP).ceil().max(1.0) as usize;
    let mut found = Vec::with_capacity(steps + 1);
    let mut base = None;
    // the stretches are gone through once: looking each point up from the start would take the square of it
    let mut stretch = 0;
    for step in 0..=steps {
        let at = length * step as f64 / steps as f64;
        while route
            .get(stretch)
            .is_some_and(|now| now.start + now.length() < at - 1e-6)
            && stretch + 1 < route.len()
        {
            stretch += 1;
        }
        let Some(point) = route
            .get(stretch)
            .and_then(|now| network.route_point(std::slice::from_ref(now), at))
        else {
            continue;
        };
        let base = *base.get_or_insert(point.y);
        found.push([at, point.y - base]);
    }
    found
}

fn gradients(heights: &[[f64; 2]]) -> Vec<Span<f64>> {
    let line: Vec<DVec2> = heights.iter().copied().map(DVec2::from).collect();
    let mut spans: Vec<Span<f64>> = Vec::new();
    for pair in simplified(&line, HEIGHT_OFF).windows(2) {
        let (from, to) = (pair[0].x, pair[1].x);
        if to - from < 1e-6 {
            continue;
        }
        let value = (pair[1].y - pair[0].y) / (to - from) * 1000.0;
        match spans.last_mut() {
            Some(last) if (last.value - value).abs() < SAME_GRADIENT => {
                let whole = to - last.from;
                last.value = (last.value * (last.to - last.from) + value * (to - from)) / whole;
                last.to = to;
            }
            _ => spans.push(Span { from, to, value }),
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use rsz_track::Train;

    use super::*;
    use crate::testing::{LINE, World, switch, track};

    fn start(world: &World, name: &str, distance: f64, forwards: bool) -> RoutePlace {
        RoutePlace {
            track: world.track(name),
            path: None,
            distance,
            forwards,
        }
    }

    #[test]
    fn a_strip_has_what_comes_by_its_distance() {
        let text = LINE.to_owned()
            + &switch("zw", 0.0, 300.0)
            + "node -1 0 none model -3 0 210 0 testowo/km_05.t3d none endmodel";
        // the climb of the line ends at 2 m
        let text = text
            .replace("0 0 300 0 0 0 0 0 0 0 0 0 330", "0 2 300 0 0 0 0 0 0 0 0 2 330")
            .replace(
                "0 0 300 0 0 0 10 -1 0 -10 3 0 330",
                "0 2 300 0 0 0 10 -1 0 -10 3 2 330",
            );
        let mut world = World::read(&text);
        let map = world.map();
        let zw = world.track("zw");
        world
            .network
            .add_vehicle(zw, VehicleId(7), &Train::default(), &mut Vec::new());
        world.network.add_vehicle(
            world.track("t1"),
            VehicleId(1),
            &Train::default(),
            &mut Vec::new(),
        );
        world.network.throw(zw, 1, 0.0, -1.0, &mut Vec::new());
        let live = world.live(&[]);
        let strip = map.strip(&live, start(&world, "t1", 50.0, true), 5000.0, &[VehicleId(1)]);
        assert!(
            (strip.length - 280.0).abs() < 0.5 && strip.end == StripEnd::Track,
            "{}",
            strip.length
        );
        let items: Vec<_> = strip
            .items
            .iter()
            .map(|item| (item.at.round(), item.thing))
            .collect();
        assert_eq!(
            items,
            [
                (
                    70.0,
                    StripThing::Signal {
                        signal: 0,
                        aspect: Aspect::Stop
                    }
                ),
                (130.0, StripThing::Stop { station: 0, stop: 0 }),
                (160.0, StripThing::Post(Kilometre(5))),
                (
                    250.0,
                    StripThing::Switch {
                        diverging: true,
                        trailing: false
                    }
                ),
                (250.0, StripThing::Occupied),
            ]
        );
        let limits: Vec<_> = strip
            .limits
            .iter()
            .map(|span| (span.from, span.to.round(), span.value))
            .collect();
        assert_eq!(
            limits,
            [
                (0.0, 50.0, Some(60.0)),
                (50.0, 150.0, Some(100.0)),
                (150.0, 280.0, None)
            ]
        );
        // flat, then 2 m in 100, then flat
        assert_eq!(strip.gradients.len(), 3);
        assert!(
            (strip.gradients[1].value - 20.0).abs() < 1.5 && strip.gradients[2].value.abs() < 0.5,
            "{:?}",
            strip.gradients
        );
    }

    #[test]
    fn the_other_way_has_the_signs_of_that_way() {
        let world = World::read(LINE);
        let map = world.map();
        let strip = map.strip(&world.live(&[]), start(&world, "t3", 50.0, false), 150.0, &[]);
        assert_eq!((strip.length, strip.end), (150.0, StripEnd::Asked));
        let items: Vec<_> = strip
            .items
            .iter()
            .map(|item| (item.at.round(), item.thing))
            .collect();
        assert_eq!(items, [(100.0, StripThing::Limit(Some(40.0)))]);
        assert!(strip.gradients[0].value < -15.0);
    }

    #[test]
    fn a_ring_ends_and_a_broken_reach_does_no_harm() {
        let text = track("a", [0.0, 0.0], [0.0, 100.0], "") + &track("b", [0.0, 100.0], [0.0, 0.0], "");
        let world = World::read(&text);
        let map = world.map();
        for reach in [f64::NAN, f64::INFINITY, -5.0, 1e300] {
            let strip = map.strip(&world.live(&[]), start(&world, "a", 10.0, true), reach, &[]);
            assert!(strip.length <= FARTHEST);
        }
    }

    #[test]
    fn a_place_has_a_kilometre_between_two_posts() {
        let post = |km: u32, z: f64| format!("node -1 0 none model 3 0 {z} 0 x/km_{km}.t3d none endmodel ");
        let world =
            World::read(&(LINE.to_owned() + &post(125, 20.0) + &post(124, 120.0) + &post(990, 250.0)));
        let map = world.map();
        let at = |name, distance, forwards| {
            map.kilometre_at(&world.network, start(&world, name, distance, forwards))
        };
        assert!((at("t1", 70.0, true).unwrap() - 12_450.0).abs() < 1.0);
        assert!((at("t1", 70.0, false).unwrap() - 12_450.0).abs() < 1.0);
        assert!((at("t2", 30.0, true).unwrap() - 12_390.0).abs() < 1.0);
        assert!(
            World::read(LINE)
                .map()
                .kilometre_at(&world.network, start(&world, "t1", 0.0, true))
                .is_none()
        );
    }
}
