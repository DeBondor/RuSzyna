// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp, widgets/map_objects.cpp, world/Track.cpp
//! The map: what of it never changes, and what is asked of the world each time it is drawn.

use std::collections::{HashMap, HashSet};

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{TrackId, VehicleId, WireId};
use rsz_events::Events;
use rsz_scenery::{Entry, TrackKind, Way};
use rsz_track::wayside::RoutePlace;
use rsz_track::{MapPath, Network, SourceId, Wires};

use crate::besides::{Beside, Besides, Place, What, reads};
use crate::index::Index;
use crate::lines::{Lines, Points};
use crate::moment::Moment;
use crate::plan::{Rect, plan};
use crate::platforms::{Platform, PlatformSurfaces, SizeOf, seen};
use crate::posts::{self, Post};
use crate::scan::Scan;
use crate::signals::{self, Signal};
use crate::stations::{self, Station, Stations, is_limit};
use crate::switches::{self, Control, CrossSwitch, Switch};

/// How far each way from a train the tracks are marked, metres: `map.highlightdistance` of the original.
pub const HIGHLIGHT_DISTANCE: f64 = 3000.0;
/// A post so near a track is of its line, metres.
const POST_NEAR: f64 = 12.0;

/// What of the scenery the map can't find in the entries.
#[derive(Default)]
pub struct Options<'a> {
    /// The sizes of models, for the platforms among them. Without it they are only known by the stop points.
    pub size_of: Option<&'a SizeOf<'a>>,
    /// The platforms made of triangles.
    pub surfaces: Option<&'a PlatformSurfaces>,
}

/// A vehicle as the map shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct VehicleMark {
    /// The vehicle.
    pub id: VehicleId,
    /// Its middle, in the world.
    pub position: DVec3,
    /// The unit vector to its front, in the world.
    pub front: DVec3,
    /// Metres.
    pub length: f64,
    /// Of the vehicle with the driver of a train: what to write beside it, see [`train_label`].
    pub label: Option<String>,
    /// Of the same one: which way the train goes, m/s, positive to its front.
    pub speed: f64,
}

/// What is written beside a train: its name, or that of the vehicle where the train has none.
pub fn train_label(train: &str, vehicle: &str) -> String {
    if train.is_empty() || train == "none" {
        vehicle.to_uppercase()
    } else {
        train.to_owned()
    }
}

/// The world as it is now.
#[derive(Clone, Copy)]
pub struct Live<'a> {
    /// The tracks: which are taken, how the switches are set.
    pub network: &'a Network,
    /// The overhead wire: where there is power.
    pub wires: &'a Wires,
    /// The memory cells, which say what the signals show.
    pub events: &'a Events,
    /// The vehicles.
    pub vehicles: &'a [VehicleMark],
    /// What has changed, where the world above is only as the scenery has it: see [`Live::at`].
    pub moment: Option<&'a Moment>,
}

/// The map of a scenery.
#[derive(Clone, Debug, Default)]
pub struct Map {
    pub(crate) rails: Lines,
    pub(crate) roads: Lines,
    pub(crate) waters: Lines,
    /// The overhead wire, by the source which feeds it.
    pub(crate) wires: Vec<(Option<SourceId>, Lines)>,
    /// The paths of the rails, one by one.
    paths: Vec<(MapPath, Points)>,
    path_places: HashMap<MapPath, u32>,
    path_index: Index,
    pub(crate) switches: Vec<Switch>,
    pub(crate) crosses: Vec<CrossSwitch>,
    pub(crate) controls: Vec<Control>,
    pub(crate) signals: Vec<Signal>,
    pub(crate) stations: Vec<Station>,
    pub(crate) platforms: Vec<Platform>,
    pub(crate) posts: Vec<(Post, Option<Place>)>,
    pub(crate) indices: Indices,
    pub(crate) besides: Besides,
    bounds: Rect,
}

/// The things of the map by their places.
#[derive(Clone, Debug, Default)]
pub(crate) struct Indices {
    pub switches: Index,
    pub crosses: Index,
    pub controls: Index,
    pub signals: Index,
    pub stations: Index,
    pub platforms: Index,
    pub posts: Index,
}

/// The things whose places are in an index.
pub(crate) fn picked<'m, T>(
    list: &'m [T],
    index: &Index,
    rect: &Rect,
) -> impl Iterator<Item = (usize, &'m T)> + use<'m, T> {
    let found = index.within(rect);
    found
        .into_iter()
        .filter_map(move |at| Some((at as usize, list.get(at as usize)?)))
}

fn points_index(points: impl Iterator<Item = DVec3>) -> Index {
    Index::new(points.map(|point| Rect::about(plan(point), 0.0)))
}

impl Map {
    /// Makes the map of a scenery. The tracks, the wires and the events have to be those of the same entries, before anything has
    /// moved.
    pub fn new(
        entries: &[Entry],
        network: &Network,
        wires: &Wires,
        events: &Events,
        options: &Options<'_>,
    ) -> Self {
        let scan = Scan::new(entries, events.program());
        let reads = reads(network, events);
        let read: HashSet<_> = reads.iter().filter_map(|read| read.cell).collect();
        let mut signals = signals::find(&scan, events.program(), |cell| read.contains(&cell));
        let mut stations = Stations::gather(&scan, network);
        stations.place(&reads);
        let mut platforms = seen(&scan, options.size_of, options.surfaces);
        stations.settle(network, &mut platforms);

        let by_cell: HashMap<_, _> = signals
            .iter()
            .zip(0..)
            .map(|(signal, at)| (signal.cell, at))
            .collect();
        let mut besides = Vec::new();
        for read in &reads {
            let signal = read.cell.and_then(|cell| by_cell.get(&cell)).copied();
            let what = if let Some(at) = signal {
                let places = &mut signals[at as usize].places;
                if !places
                    .iter()
                    .any(|known| (known.on(), known.forwards) == (read.place.on(), read.place.forwards))
                {
                    places.push(read.place);
                }
                What::Signal(at)
            } else if let Some((station, stop)) = stations.stop_of(read) {
                What::Stop(station, stop)
            } else if is_limit(read, events) {
                What::Limit(read.event)
            } else {
                continue;
            };
            besides.push(Beside {
                place: read.place,
                what,
            });
        }
        for signal in signals.iter_mut().filter(|signal| signal.places.is_empty()) {
            signal.stands = signal.facing.and_then(|facing| {
                let place = route_place(network, signal.position, facing, POST_NEAR)?;
                Some(Place {
                    track: place.track,
                    path: place.path?,
                    distance: place.distance,
                    forwards: place.forwards,
                })
            });
        }
        for (signal, at) in signals.iter().zip(0..) {
            besides.extend(signal.stands.map(|place| Beside {
                place,
                what: What::Signal(at),
            }));
        }
        let place = |post: Post| {
            let spot = network.nearest(post.position, POST_NEAR, |track| {
                track.way == Way::Rail && !track.made
            });
            let place = spot.map(|spot| Place {
                track: spot.track,
                path: spot.path,
                distance: spot.distance,
                forwards: true,
            });
            (post, place)
        };
        let posts: Vec<_> = posts::find(&scan).into_iter().map(place).collect();
        for ((_, place), at) in posts.iter().zip(0..) {
            besides.extend(place.map(|place| Beside {
                place,
                what: What::Post(at),
            }));
        }

        let paths: Vec<(MapPath, Points)> = (network.map_lines().into_iter())
            .map(|line| (line.of, line.points.into_iter().map(plan).collect()))
            .collect();
        let path_index = Index::new(
            paths
                .iter()
                .map(|(_, points)| Rect::around(points.iter().copied())),
        );
        let path_places: HashMap<_, _> = paths.iter().zip(0..).map(|((path, _), at)| (*path, at)).collect();
        let line_of = |path: MapPath| path_places.get(&path).map(|at: &u32| &*paths[*at as usize].1);
        let rails = Lines::new(chains(network, &paths, &line_of));
        let others = |way| Lines::new(other_ways(network, way));
        let switches = switches::switches(network, &scan);
        let crosses = switches::cross_switches(network, &scan);
        let controls = switches::controls(&scan);
        let indices = Indices {
            switches: points_index(switches.iter().map(|switch| switch.points)),
            crosses: points_index(crosses.iter().map(|cross| cross.position)),
            controls: points_index(controls.iter().map(|control| control.position)),
            signals: points_index(signals.iter().map(|signal| signal.position)),
            stations: Index::new(stations.list.iter().map(|station| station.extent)),
            platforms: Index::new(platforms.iter().map(|platform| platform.bounds)),
            posts: points_index(posts.iter().map(|(post, _)| post.position)),
        };
        Self {
            bounds: rails.bounds(),
            rails,
            roads: others(Way::Road),
            waters: others(Way::Water),
            wires: wire_lines(wires),
            paths,
            path_places,
            path_index,
            switches,
            crosses,
            controls,
            signals,
            stations: stations.list,
            platforms,
            posts,
            indices,
            besides: Besides::new(besides),
        }
    }

    /// The rectangle around the railway.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// The switches.
    pub fn switches(&self) -> &[Switch] {
        &self.switches
    }

    /// The slip switches.
    pub fn cross_switches(&self) -> &[CrossSwitch] {
        &self.crosses
    }

    /// The level crossings and whatever else can be worked.
    pub fn controls(&self) -> &[Control] {
        &self.controls
    }

    /// The signals.
    pub fn signals(&self) -> &[Signal] {
        &self.signals
    }

    /// The stations, in the order of their names.
    pub fn stations(&self) -> &[Station] {
        &self.stations
    }

    /// The platforms.
    pub fn platforms(&self) -> &[Platform] {
        &self.platforms
    }

    /// The sources of the overhead wire which feed what is drawn.
    pub fn sources(&self) -> impl Iterator<Item = SourceId> + '_ {
        self.wires.iter().filter_map(|(source, _)| *source)
    }

    /// The kilometre posts.
    pub fn posts(&self) -> impl ExactSizeIterator<Item = &Post> {
        self.posts.iter().map(|(post, _)| post)
    }

    /// The stations with a text in their names, in any spelling, the best ones first; all of them for an empty text.
    pub fn find_stations(&self, text: &str) -> impl Iterator<Item = &Station> {
        stations::search(&self.stations, text)
            .into_iter()
            .map(|at| &self.stations[at])
    }

    /// The line of a path of a rail track on the plan.
    pub fn line(&self, path: MapPath) -> Option<&[DVec2]> {
        let at = *self.path_places.get(&path)?;
        self.paths.get(at as usize).map(|(_, points)| &**points)
    }

    /// The rail tracks in a part of the plan, as lines exact enough for a scale in metres to a pixel.
    pub fn rail_lines(&self, rect: &Rect, scale: f64) -> impl Iterator<Item = &[DVec2]> {
        self.rails.within(rect, scale)
    }

    /// The paths of rails near a point of the plan with how far they are, the nearest first.
    pub fn paths_near(&self, point: DVec2, reach: f64) -> Vec<(MapPath, f64)> {
        let mut near = Vec::new();
        self.path_index.visit(&Rect::about(point, reach), |at| {
            let (path, points) = &self.paths[at as usize];
            let away = points
                .windows(2)
                .map(|pair| crate::lines::distance_to(pair[0], pair[1], point))
                .fold(f64::MAX, f64::min);
            if away <= reach {
                near.push((*path, away));
            }
        });
        near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        near
    }

    /// How many lines and points there are in each level of detail of the rails.
    pub fn detail(&self) -> Vec<(usize, usize)> {
        self.rails.counts()
    }

    /// About how much memory it takes, bytes.
    pub fn memory(&self) -> usize {
        let paths = self
            .paths
            .iter()
            .map(|(_, points)| size_of_val(&**points) + size_of::<(MapPath, Points)>() + 24);
        let lines = [&self.rails, &self.roads, &self.waters]
            .into_iter()
            .chain(self.wires.iter().map(|(_, lines)| lines));
        let signals = self.signals.iter().map(|signal| {
            size_of::<Signal>()
                + 40 * signal.places.len()
                + 4 * signal.models.len()
                + 80 * signal.events.len()
        });
        let platforms = self
            .platforms
            .iter()
            .map(|platform| size_of::<Platform>() + 48 * platform.triangles.len());
        let stations = self
            .stations
            .iter()
            .map(|station| size_of::<Station>() + size_of::<stations::Stop>() * station.stops.len());
        paths.sum::<usize>()
            + self.path_index.size()
            + lines.map(Lines::size).sum::<usize>()
            + signals.sum::<usize>()
            + platforms.sum::<usize>()
            + stations.sum::<usize>()
            + size_of_val(&*self.switches)
            + size_of_val(&*self.controls)
            + size_of_val(&*self.posts)
    }
}

/// The paths of the rails put together into long lines, from one branch to the next: a long line stays a line from afar.
fn chains<'p>(
    network: &Network,
    paths: &'p [(MapPath, Points)],
    line_of: &impl Fn(MapPath) -> Option<&'p [DVec2]>,
) -> Vec<Points> {
    let mut used: HashSet<MapPath> = HashSet::new();
    let mut found = Vec::new();
    // the next path and whether it is gone along from its start
    let onward = |(path, forwards): (MapPath, bool)| {
        let (link, _) = network.onward(path.track, path.path, u8::from(forwards))?;
        let next = network.track(link.track)?;
        let taken = match next.kind {
            TrackKind::Plain => 0,
            // from the points along the main path; from behind the branch a line of its own ends here
            TrackKind::Switch if link.end == 0 || link.path == 0 => 0,
            _ => return None,
        };
        Some((
            MapPath {
                track: link.track,
                path: taken,
            },
            link.end == 0,
        ))
    };
    for (path, _) in paths {
        if !used.insert(*path) {
            continue;
        }
        let mut chain = vec![(*path, true)];
        // the branch of a switch is short, and starts where the main path does
        if path.path == 0 {
            while let Some(next) = chain.last().and_then(|last| onward(*last))
                && line_of(next.0).is_some()
                && used.insert(next.0)
            {
                chain.push(next);
            }
            let mut before = Vec::new();
            let mut at = (*path, false);
            while let Some(next) = onward(at)
                && line_of(next.0).is_some()
                && used.insert(next.0)
            {
                before.push((next.0, !next.1));
                at = next;
            }
            before.reverse();
            before.append(&mut chain);
            chain = before;
        }
        let mut line: Vec<DVec2> = Vec::new();
        for (path, forwards) in chain {
            let points = line_of(path).unwrap_or_default().iter().copied();
            let skip = usize::from(!line.is_empty());
            if forwards {
                line.extend(points.skip(skip));
            } else {
                line.extend(points.rev().skip(skip));
            }
        }
        found.push(line.into());
    }
    found
}

/// The lines of the roads or of the waters.
fn other_ways(network: &Network, way: Way) -> Vec<Points> {
    let tracks = network
        .tracks()
        .iter()
        .filter(|track| track.way == way && !track.made);
    let line = |path: &rsz_track::Segment| {
        let steps = path.intervals().min(1000);
        (0..=steps)
            .map(|step| plan(path.point(step as f64 / steps as f64)))
            .collect()
    };
    // of a crossing only the two roads over it
    tracks
        .flat_map(|track| track.paths.iter().take(2).map(line))
        .collect()
}

/// The runs of the overhead wire, by their sources.
fn wire_lines(wires: &Wires) -> Vec<(Option<SourceId>, Lines)> {
    let list = wires.wires();
    let source = |at: usize| {
        let wire = &list[at];
        wire.fed_by.or(wire.section).or(wire.power[0]).or(wire.power[1])
    };
    let mut used = vec![false; list.len()];
    let mut by_source: std::collections::BTreeMap<Option<SourceId>, Vec<Points>> = Default::default();
    for first in 0..list.len() {
        if std::mem::replace(&mut used[first], true) {
            continue;
        }
        let own = source(first);
        let mut run = std::collections::VecDeque::from(list[first].ends.map(plan));
        for end in [1, 0] {
            let mut at = (first, end);
            while let Some((next, their)) = list[at.0].links[at.1]
                && let WireId(number) = next
                && let Some(wire) = list.get(number as usize)
                && !used[number as usize]
                && source(number as usize) == own
            {
                used[number as usize] = true;
                let far = usize::from(their & 1 == 0);
                let point = plan(wire.ends[far]);
                if end == 1 {
                    run.push_back(point)
                } else {
                    run.push_front(point)
                }
                at = (number as usize, far);
            }
        }
        by_source.entry(own).or_default().push(Vec::from(run).into());
    }
    by_source
        .into_iter()
        .map(|(source, lines)| (source, Lines::new(lines)))
        .collect()
}

/// Where something is on the tracks, `reach` metres from them at most, and which way it goes: for the route ahead of a vehicle.
pub fn route_place(network: &Network, position: DVec3, way: DVec3, reach: f64) -> Option<RoutePlace> {
    let spot = network.nearest(position, reach, |track| track.way == Way::Rail)?;
    let place = Place {
        track: spot.track,
        path: spot.path,
        distance: spot.distance,
        forwards: true,
    };
    let (_, along) = place.point(network)?;
    Some(RoutePlace {
        forwards: along.dot(way) >= 0.0,
        ..place.route()
    })
}

impl Live<'_> {
    /// Whether a source of the overhead wire gives power.
    pub fn has_power(&self, source: Option<SourceId>) -> bool {
        if let (Some(moment), Some(source)) = (self.moment, source) {
            return moment.has_power(source);
        }
        // a wire without a source has its own voltage, as the physics has it
        source
            .and_then(|source| self.wires.source_state(source))
            .is_none_or(|state| !state.is_open() && state.nominal_voltage > 0.0)
    }

    /// Whether a track is taken.
    pub fn is_occupied(&self, track: TrackId) -> bool {
        match self.moment {
            Some(moment) => moment.is_occupied(track),
            None => !self.network.is_empty(track),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{LINE, World, switch, track};

    #[test]
    fn a_line_goes_on_over_its_tracks_and_switches() {
        let text = track("a", [0.0, 0.0], [0.0, 100.0], "")
            + &switch("zw", 0.0, 100.0)
            + &track("b", [0.0, 230.0], [0.0, 130.0], "")
            + &track("side", [3.0, 130.0], [3.0, 230.0], "")
            + &track("road", [9.0, 0.0], [9.0, 100.0], "").replace("track normal", "track road");
        let map = World::read(&text).map();
        let mut lines: Vec<_> = map
            .rail_lines(&map.bounds(), 0.1)
            .map(|line| (line[0].y, line[line.len() - 1].y))
            .collect();
        lines.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(lines, [(0.0, 230.0), (100.0, 130.0), (130.0, 230.0)]);
        assert_eq!(map.roads.counts()[0].0, 1);
        assert_eq!(
            map.bounds(),
            Rect {
                min: DVec2::new(-3.0, 0.0),
                max: DVec2::new(0.0, 230.0)
            }
        );
        let near = map.paths_near(DVec2::new(-2.9, 180.0), 5.0);
        assert_eq!(
            near.iter().map(|(path, _)| path.track.0).collect::<Vec<_>>(),
            [3, 2]
        );
        assert!(map.line(near[0].0).unwrap().len() >= 2 && map.memory() > 0);
    }

    #[test]
    fn a_wire_is_one_run_by_its_source() {
        let span = |z: f64, supply: &str| {
            let next = z + 60.0;
            format!(
                "node -1 0 none traction {supply} 3000 1000 0.01 cu 0 0 0 5 {z} 0 5 {next} 0 6 {z} 0 6 {next} 0.8 10 1 0 vis endtraction "
            )
        };
        let text = "node -1 0 sub tractionpowersource 0 0 0 3000 0 0.2 1000 1 3 60 end ".to_owned()
            + &span(0.0, "sub")
            + &span(120.0, "sub")
            + &span(60.0, "sub")
            + &span(500.0, "none");
        let world = World::read(&text);
        let map = world.map();
        let lengths: Vec<_> = map
            .wires
            .iter()
            .map(|(source, lines)| (source.is_some(), lines.counts()[0]))
            .collect();
        assert_eq!(lengths, [(false, (1, 2)), (true, (1, 4))]);
        assert!(world.live(&[]).has_power(map.wires[1].0));
        let mut dead = world.wires.clone();
        dead.set_voltage(map.wires[1].0.unwrap(), 0.0);
        assert!(
            !Live {
                wires: &dead,
                ..world.live(&[])
            }
            .has_power(map.wires[1].0)
        );
    }

    #[test]
    fn a_place_for_the_route_goes_the_way_of_the_train() {
        let world = World::read(LINE);
        let at = |way| route_place(&world.network, DVec3::new(0.5, 0.0, 130.0), way, 5.0).unwrap();
        let ahead = at(DVec3::Z);
        assert!(world.name(ahead.track) == "t2" && ahead.forwards && (ahead.distance - 30.0).abs() < 0.1);
        assert!(!at(DVec3::NEG_Z).forwards);
        assert!(route_place(&world.network, DVec3::new(50.0, 0.0, 130.0), DVec3::Z, 5.0).is_none());
        assert_eq!(
            (train_label("none", "tek4-007"), train_label("os101", "x")),
            ("TEK4-007".into(), "os101".into())
        );
    }

    #[test]
    fn an_empty_scenery_has_an_empty_map() {
        let map = World::read("").map();
        assert!(
            map.bounds().is_empty() && map.stations().is_empty() && map.find_stations("a").next().is_none()
        );
        assert_eq!(
            map.posts().len() + map.signals().len() + map.switches().len() + map.platforms().len(),
            0
        );
    }

    #[test]
    fn a_signal_no_track_reads_stands_where_its_model_does() {
        let text = LINE.to_owned()
            + "group node -1 0 c model -3 0 250 180 semafor.t3d none endmodel
               node -1 0 c_sem_mem memcell -3 0 250 SetVelocity 0 0 none endmemcell endgroup";
        let world = World::read(&text);
        let map = world.map();
        let signal = map.signals().iter().find(|signal| &*signal.name == "c").unwrap();
        let place = signal.place().unwrap();
        assert!(signal.places.is_empty() && place.forwards && (place.distance - 50.0).abs() < 0.5);
        assert_eq!(world.name(place.track), "t3");
        assert!(map.signals()[0].stands.is_none() && map.signals()[0].place().is_some());
    }

    /// Coordinates as a broken file may have them.
    fn number() -> impl proptest::strategy::Strategy<Value = f64> {
        use proptest::prelude::*;
        prop_oneof![
            4 => (-300_i32..300).prop_map(f64::from),
            1 => prop_oneof![Just(0.0), Just(1e9), Just(-1e300), Just(1e-300), Just(4.0e7)],
        ]
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            failure_persistence: None,
            cases: 200,
            ..Default::default()
        })]
        #[test]
        fn a_hostile_scenery_does_no_harm(
            tracks in proptest::collection::vec((0..3_u8, [number(), number(), number(), number()]), 1..12),
            things in proptest::collection::vec((0..6_u8, [number(), number(), number()]), 0..12),
        ) {
            let mut text = String::new();
            for (at, (kind, [a, b, c, d])) in tracks.into_iter().enumerate() {
                let more = format!("event1 e{at} event2 e{} velocity {a}", at + 1);
                text += &match kind {
                    0 => switch(&format!("t{at}_{}", ["a", "b", "c", "d"][at % 4]), a, b),
                    _ => track(&format!("t{at}"), [a, b], [c, d], &more),
                };
            }
            for (at, (kind, [a, b, c])) in things.into_iter().enumerate() {
                text += &match kind {
                    0 => format!("event e{at} putvalues 0 none {a} {b} {c} PassengerStopPoint:S{} {b} {a} endevent ", at % 3),
                    1 => format!("event e{at} getvalues 0 s{at}_sem_mem endevent node -1 0 s{at}_sem_mem memcell {a} {b} {c} SetVelocity {a} {b} none endmemcell "),
                    2 => format!("node -1 0 none model {a} {b} {c} 0 km_{at}5.t3d none endmodel "),
                    3 => format!("node -1 0 none eventlauncher {a} {b} {c} 100 4 0 e1 e2 end "),
                    4 => format!("node -1 0 s{at} model {a} {b} {c} {a} peron.t3d none endmodel "),
                    _ => format!("event e{at} putvalues 0 none {a} {b} {c} RoadVelocity {a} {b} endevent "),
                };
            }
            let world = World::read(&text);
            let size = |_: &str| Some([rsz_core::glam::Vec3::ZERO, rsz_core::glam::Vec3::new(9.0, 1.0, 20.0)]);
            let map = Map::new(&world.entries, &world.network, &world.wires, &world.events, &Options { size_of: Some(&size), surfaces: None });
            let live = world.live(&[]);
            let marks = live.marks();
            for scale in [0.1, 10.0, 1e4] {
                let view = crate::View::new(DVec2::ZERO, scale, [300.0, 200.0]);
                map.draw(&view, &live, &marks, &Default::default());
            }
            map.under(DVec2::ZERO, 500.0, &live);
            for (at, station) in map.stations().iter().enumerate() {
                if let Some(schematic) = map.schematic(&world.network, at) {
                    schematic.draw(&map, &live, &marks, [300.0, 100.0]);
                }
                if let Some(place) = station.stops.iter().find_map(|stop| stop.place) {
                    map.strip(&live, place.route(), 1e9, &[]).draw(&map, [500.0, 120.0], crate::Language::Polish);
                    map.kilometre_at(&world.network, place.route());
                }
            }
        }
    }
}
