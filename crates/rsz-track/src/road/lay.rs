// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Road.cpp
//! The lanes of the roads and the ways through the junctions, laid as tracks of the network: invisible roads which are gone along one
//! way. The vehicles and their drivers deal with a road without knowing of it.

use std::collections::{BTreeMap, HashMap};

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Path, Stretch, Surroundings, TrackKind, Way};
use rsz_text::Diagnostics;

use super::axis::{Axis, bezier, plan};
use super::bay_lanes::bay_lane_paths;
use super::definition::{RoadDefinition, as_laid};
use super::junction::{JunctionDefinition, WayKind, flat, kinds_of, turn_angle};
use super::point::RoadPointDefinition;
use super::{Gate, GateWay, Junction, Lane, OrderId, Road, Roads};
use crate::connect::Over;
use crate::network::Network;
use crate::settings::{Names, Settings};
use crate::state::Link;
use crate::words::{Described, describe};

/// An end of a road this close to an arm of a junction is attached to it, metres.
pub(super) const ARM_REACH: f64 = 0.25;
/// A lane ends this close to where the junction expects it, metres.
const LANE_FIT: f64 = 0.05;
/// The speed limit of the paths which turn the vehicles back at a loose end, km/h, and their reach, metres.
const TURN: (f32, f64) = (10.0, 6.0);
/// How far the control points of a way through a junction are, for a metre between its ends.
const WAY_REACH: f64 = 0.39;
/// How far back along the lanes leading to a junction the vehicles are looked for, metres, and over how many tracks.
const APPROACH: (f64, usize) = (120.0, 16);
/// Ways through a junction which pass this close can't be taken at the same time, metres.
const WAY_CLEARANCE: f64 = 2.2;
/// The most lanes a lane leads to: the ways of a crossing.
const MOST_WAYS: usize = 3;

/// The roads of a scenery as it describes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoadPlan {
    /// The pieces of the roads.
    pub roads: Vec<Described<RoadDefinition>>,
    /// The junctions.
    pub junctions: Vec<Described<JunctionDefinition>>,
    /// The level crossings, the points vehicles appear and vanish at, the pedestrian crossings.
    pub points: Vec<Described<RoadPointDefinition>>,
}

impl RoadPlan {
    /// Reads them from the entries of a scenery. A junction of two roads becomes a piece of a road.
    pub fn read<'a>(entries: impl IntoIterator<Item = &'a Entry>, diagnostics: &Diagnostics) -> Self {
        enum Kind {
            Road(Box<RoadDefinition>),
            Junction(JunctionDefinition),
            Point(RoadPointDefinition),
        }
        let mut described = Self::default();
        for entry in entries {
            let Some(Described { name, at, what }) = describe(entry, diagnostics, |kind, words, offset| {
                Some(match kind {
                    "road" => Kind::Road(Box::new(RoadDefinition::read_words(words, offset))),
                    "junction" => {
                        let junction = JunctionDefinition::read_words(words, offset);
                        match junction.as_road() {
                            Some(road) => Kind::Road(Box::new(road)),
                            None => Kind::Junction(junction),
                        }
                    }
                    kind => Kind::Point(RoadPointDefinition::read_words(kind, words, offset)?),
                })
            }) else {
                continue;
            };
            match what {
                Kind::Road(road) => described.roads.push(Described {
                    name,
                    at,
                    what: *road,
                }),
                Kind::Junction(what) => described.junctions.push(Described { name, at, what }),
                Kind::Point(what) => described.points.push(Described { name, at, what }),
            }
        }
        described
    }

    /// Whether the scenery has none.
    pub fn is_empty(&self) -> bool {
        self.roads.is_empty() && self.junctions.is_empty() && self.points.is_empty()
    }
}

/// What all the paths of a road or a junction have.
pub(super) struct Surface {
    friction: f32,
    sound_distance: f32,
    quality: i32,
    surroundings: Surroundings,
}

impl Surface {
    pub(super) fn of_road(road: &RoadDefinition) -> Self {
        Self {
            friction: road.friction,
            sound_distance: road.sound_distance,
            quality: road.quality,
            surroundings: road.surroundings,
        }
    }

    /// An invisible road for the traffic of one lane: a plain one, or a crossing of two paths.
    pub(super) fn track(
        &self,
        name: String,
        paths: Vec<Stretch>,
        width: f32,
        velocity: f32,
    ) -> rsz_scenery::Track {
        let mut track = rsz_scenery::Track {
            way: Way::Road,
            kind: if paths.len() > 1 {
                TrackKind::Cross
            } else {
                TrackKind::Plain
            },
            width,
            friction: self.friction,
            joint_distance: self.sound_distance,
            quality: self.quality,
            surroundings: self.surroundings,
            velocity: (velocity > 0.0).then_some(f64::from(velocity)),
            paths: paths
                .into_iter()
                .map(|whole| Path {
                    whole,
                    pieces: Vec::new(),
                })
                .collect(),
            ..rsz_scenery::Track::default()
        };
        track.node.name = (!name.is_empty()).then(|| name.into());
        track
    }
}

/// The name of a path of something with a name; nothing without one.
pub(super) fn named(name: &str, part: &str) -> String {
    if name.is_empty() {
        String::new()
    } else {
        format!("{name}:{part}")
    }
}

/// A path of a lane, before it is in the network.
pub(super) struct LanePath {
    pub(super) road: usize,
    pub(super) lane: usize,
    /// The ends of the axis it is at: both for a lane which is there all along.
    pub(super) ends: [bool; 2],
    pub(super) track: rsz_scenery::Track,
}

/// The paths of the lanes of a piece of a road.
fn lane_paths(index: usize, name: &str, road: &RoadDefinition, raised: bool, paths: &mut Vec<LanePath>) {
    let surface = Surface::of_road(road);
    let range = road.change_range();
    for (lane, data) in road.lanes.iter().enumerate() {
        let along = road.is_along(lane);
        let own = named(name, &road.lane_name(lane));
        if bay_lane_paths((index, road, &surface), (lane, &own), raised, paths) {
            continue;
        }
        let direction = usize::from(!along);
        let mut add = |name: String, path: Stretch, ends: [bool; 2]| {
            paths.push(LanePath {
                road: index,
                lane,
                ends,
                track: surface.track(name, vec![path], data.width, data.velocity),
            });
        };
        if road.missing.iter().all(|end| end[direction] == 0) {
            add(own, road.lane_path(lane, raised), [true; 2]);
            continue;
        }
        // the direction gains or loses lanes on the way: a lane has a short path at each end it is there at, which the neighbours and
        // the junctions join
        for end in [0, 1].into_iter().filter(|end| road.has_lane(lane, *end)) {
            let part = if end == 0 {
                [0.0, range[0]]
            } else {
                [range[1], 1.0]
            };
            // the traffic along the axis comes onto the piece at its start
            let enters = (end == 0) == along;
            let name = if enters || own.is_empty() {
                own.clone()
            } else {
                format!("{own}:out")
            };
            add(
                name,
                road.way_path(lane, lane, part, raised),
                [end == 0, end == 1],
            );
        }
    }
}

impl Network {
    /// Joins the tracks of a scenery with its roads: the lanes are tracks after those of the entries, so the [`TrackId`]s of these
    /// stay what they are. See [`Network::new`].
    pub fn with_roads<'a>(
        entries: impl IntoIterator<Item = &'a Entry>,
        described: &RoadPlan,
        names: &dyn Names,
        settings: Settings,
        diagnostics: &Diagnostics,
    ) -> (Self, Roads) {
        let mut paths = Vec::new();
        for (index, road) in described.roads.iter().enumerate() {
            lane_paths(index, road.name(), &road.what, settings.raise_cant, &mut paths);
        }
        let mut network = Self::empty(settings);
        let extra: Vec<_> = paths
            .iter()
            .map(|path| (&path.track, described.roads[path.road].at.clone()))
            .collect();
        let first = network.build(entries, &extra, names, diagnostics);
        let mut roads: Vec<Road> = (described.roads.iter())
            .map(|road| Road {
                name: road.name().to_owned(),
                lanes: [(); 2].map(|()| vec![None; road.what.lanes.len()]),
                definition: road.what.clone(),
                tracks: Vec::new(),
                links: Vec::new(),
                turns: Vec::new(),
            })
            .collect();
        for (number, path) in paths.iter().enumerate() {
            let track = TrackId::from(first + number);
            let road = &mut roads[path.road];
            road.tracks.push(track);
            for (lanes, _) in road.lanes.iter_mut().zip(path.ends).filter(|(_, there)| *there) {
                lanes[path.lane] = Some(track);
            }
        }
        let mut layer = Layer {
            network: &mut network,
            diagnostics,
            owners: BTreeMap::new(),
        };
        let mut bus_stops = Vec::new();
        for (index, road) in roads.iter_mut().enumerate() {
            if !road.definition.busbays.is_empty() {
                let own = paths.iter().filter(|path| path.road == index);
                let lanes: Vec<_> = own
                    .map(|path| path.lane)
                    .zip(road.tracks.iter().copied())
                    .collect();
                bus_stops.extend(layer.lead_bays(index, road, &lanes));
            }
            layer.lead_lanes(road);
            for track in road.tracks.iter().chain(&road.links) {
                layer.owners.insert(*track, index);
            }
        }
        let junctions = (described.junctions.iter())
            .map(|junction| layer.join_arms(junction, &roads))
            .collect();
        for road in &mut roads {
            layer.close_ends(road);
        }
        let owners = layer.owners;
        let made = (first..network.tracks.len()).collect::<Vec<_>>();
        for index in made {
            network.tracks[index].lane = true;
        }
        network.relink();
        network.base = network.live.clone();
        let with_bays = (roads.iter().enumerate())
            .filter(|(_, road)| !road.definition.busbays.is_empty())
            .map(|(index, _)| index)
            .collect();
        let mut laid = Roads {
            roads,
            with_bays,
            junctions,
            owners,
            ..Roads::default()
        };
        for (bay, stop) in bus_stops.iter().enumerate() {
            laid.orders.insert(stop.stand, vec![OrderId::BusStand(bay)]);
            laid.orders.insert(stop.beside, vec![OrderId::BusLane(bay)]);
        }
        laid.bus_stops = bus_stops;
        laid.bind_points(&network, &described.points, names, diagnostics);
        (network, laid)
    }
}

/// Lays what leads from lane to lane, once the lanes themselves are joined by their ends.
pub(super) struct Layer<'a> {
    pub(super) network: &'a mut Network,
    diagnostics: &'a Diagnostics,
    /// The road of each path of a road, but for those which turn back.
    owners: BTreeMap<TrackId, usize>,
}

/// The start of a plain track.
pub(super) fn start_of(track: TrackId) -> Link {
    Link {
        track,
        path: 0,
        end: 0,
    }
}

impl Layer<'_> {
    pub(super) fn add(&mut self, track: &rsz_scenery::Track, at: Option<&rsz_text::Location>) -> TrackId {
        let at = at.cloned().unwrap_or_else(|| rsz_text::Location::new("", 0));
        self.network
            .add_track(track, at, &mut HashMap::new(), self.diagnostics);
        TrackId::from(self.network.tracks.len() - 1)
    }

    fn link(&self, track: TrackId, end: usize) -> Option<Link> {
        self.network.live[track.index()].links[0][end]
    }

    /// The first or the last point of a lane.
    fn point(&self, lane: TrackId, end: usize) -> DVec3 {
        self.network.tracks[lane.index()].path(0).end(end)
    }

    /// Ties a path to the lane it goes on from and to those it leads to, by hand: lanes which come together share the one they lead
    /// to, which is more than joining ends can express. A path with more ways is a crossing, whose points are numbered: the start, the
    /// end of the first way, then of three roads the end of the second one, and of four those of the third and the second one.
    pub(super) fn tie(&mut self, link: TrackId, from: TrackId, to: &[TrackId]) {
        const PLAIN: [(u8, u8); 1] = [(0, 1)];
        const THREE: [(u8, u8); 2] = [(0, 1), (1, 0)];
        const FOUR: [(u8, u8); 3] = [(0, 1), (1, 1), (1, 0)];
        let slots: &[(u8, u8)] = match to.len() {
            0 | 1 => &PLAIN,
            2 => &THREE,
            _ => &FOUR,
        };
        self.network.live[from.index()].links[0][1] = Some(start_of(link));
        let links = &mut self.network.live[link.index()].links;
        links[0][0] = Some(Link {
            track: from,
            path: 0,
            end: 1,
        });
        for ((path, end), lane) in slots.iter().zip(to) {
            links[usize::from(*path)][usize::from(*end)] = Some(start_of(*lane));
        }
        for ((path, end), lane) in slots.iter().zip(to) {
            // a lane knows one of the paths which lead to it, for whatever goes backwards and for those who look who is coming
            self.network.live[lane.index()].links[0][0].get_or_insert(Link {
                track: link,
                path: *path,
                end: *end,
            });
        }
    }

    /// The paths which lead the lanes a piece has at one end to those it has at the other, where these differ.
    fn lead_lanes(&mut self, road: &mut Road) {
        let definition = &road.definition;
        if !definition.is_changing() {
            return;
        }
        let raised = self.network.settings.raise_cant;
        let range = definition.change_range();
        let surface = Surface::of_road(definition);
        for along in [true, false] {
            let direction = usize::from(!along);
            if definition.missing.iter().all(|end| end[direction] == 0) {
                continue;
            }
            let (entry, exit) = if along { (0, 1) } else { (1, 0) };
            let arriving = definition.lanes_at(entry, along);
            let leaving = definition.lanes_at(exit, along);
            if leaving < 1 {
                continue;
            }
            for number in 1..=arriving {
                let Some(lane) = definition.lane_number(along, number) else {
                    continue;
                };
                let Some(head) = road.lanes[entry][lane] else {
                    continue;
                };
                // a lane leads to itself, one the road loses to the outermost lane left, and the outermost lane of a road which gains
                // lanes to these as well
                let mut numbers = vec![number.min(leaving)];
                if number == arriving {
                    numbers.extend((arriving + 1..=leaving).take(MOST_WAYS - 1));
                }
                let mut tails = Vec::new();
                let mut ways = Vec::new();
                for target in numbers
                    .into_iter()
                    .filter_map(|number| definition.lane_number(along, number))
                {
                    if let Some(tail) = road.lanes[exit][target] {
                        tails.push(tail);
                        ways.push(definition.way_path(lane, target, range, raised));
                    }
                }
                if ways.is_empty() {
                    continue;
                }
                let name = named(&road.name, &format!("{}:way", definition.lane_name(lane)));
                let data = definition.lanes[lane];
                let paths = if ways.len() == 1 {
                    ways.clone()
                } else {
                    crossing(&ways.iter().map(|path| levelled(path, raised)).collect::<Vec<_>>())
                };
                let link = self.add(&surface.track(name, paths, data.width, data.velocity), None);
                self.tie(link, head, &tails);
                if tails.len() > 1 {
                    // the drivers take each of the lanes as readily as any other
                    let last = if tails.len() == MOST_WAYS { 100.0 } else { 0.0 };
                    self.network.tracks[link.index()].route_weights = [100.0, 100.0, last];
                }
                road.links.push(link);
            }
        }
    }

    /// Ties lanes of opposite directions at an end of a road which leads nowhere, so that the vehicles turn back.
    fn close_ends(&mut self, road: &mut Road) {
        let definition = &road.definition;
        let axis = Axis::new(&definition.axis);
        for end in [0, 1] {
            // the lanes along the axis leave the road at its end, those against it at its start
            let outwards = if end == 1 {
                axis.frame(1.0).tangent
            } else {
                -axis.frame(0.0).tangent
            };
            let pairs = definition
                .lanes_at(end, true)
                .min(definition.lanes_at(end, false));
            for pair in 1..=pairs {
                let lanes = [true, false].map(|along| definition.lane_number(along, pair));
                let [Some(forward), Some(backward)] = lanes else {
                    continue;
                };
                let (leaves, enters) = if end == 1 {
                    (forward, backward)
                } else {
                    (backward, forward)
                };
                let [Some(exit), Some(entry)] = [leaves, enters].map(|lane| road.lanes[end][lane]) else {
                    continue;
                };
                if self.link(exit, 1).is_some() || self.link(entry, 0).is_some() {
                    continue;
                }
                let (start, finish) = (self.point(exit, 1), self.point(entry, 0));
                let span = start.distance(finish);
                let control = outwards * TURN.1.max(1.5 * span);
                let path = Stretch {
                    start,
                    control1: control,
                    control2: control,
                    end: finish,
                    radius: (0.5 * span).max(2.0) as f32,
                    ..Stretch::default()
                };
                let which = if end == 1 { "endturn" } else { "startturn" };
                let name = named(&road.name, &format!("{which}{pair}"));
                let width = definition.lanes[forward].width;
                let turn = self.add(
                    &Surface::of_road(definition).track(name, vec![path], width, TURN.0),
                    None,
                );
                self.tie(turn, exit, &[entry]);
                road.turns.push(turn);
            }
        }
    }

    /// The lanes of the road attached to an arm: those leading into the junction, those leading out of it, and how willingly the
    /// drivers leave by it.
    fn lanes_of_arm(&self, junction: &JunctionDefinition, arm: usize, roads: &[Road]) -> ArmLanes {
        let place = &junction.arms[arm];
        let mut lanes = ArmLanes {
            incoming: vec![None; place.incoming as usize],
            outgoing: vec![None; place.outgoing as usize],
            weight: 100.0,
        };
        for road in roads {
            let definition = &road.definition;
            for (end, point) in [definition.axis.start, definition.axis.end]
                .into_iter()
                .enumerate()
            {
                if point.distance(place.position) > ARM_REACH {
                    continue;
                }
                lanes.weight = definition.weight;
                for (incoming, found) in [(true, &mut lanes.incoming), (false, &mut lanes.outgoing)] {
                    for (number, found) in (1..).zip(found) {
                        // those heading for this end of the road lead into the junction
                        let track = (definition.lane_number((end == 1) == incoming, number))
                            .and_then(|lane| road.lanes[end][lane]);
                        let expected = junction.lane_point(arm, incoming, number);
                        let near = |track: &TrackId| {
                            self.point(*track, usize::from(incoming)).distance(expected) < LANE_FIT
                        };
                        if let Some(track) = track.filter(near) {
                            *found = Some(track);
                        }
                    }
                }
            }
        }
        lanes
    }

    /// The ways a lane leading into a junction can be left by: the exit and the lane it leads to. The first three are those of a
    /// crossing: straight ahead, to the left, to the right.
    fn ways_of_lane(
        &self,
        junction: &JunctionDefinition,
        (arm, lane): (usize, usize),
        lanes: &[ArmLanes],
        exits: &[(usize, WayKind)],
    ) -> Vec<(usize, WayKind, TrackId)> {
        let count = lanes[arm].incoming.len();
        let turns = junction.arms[arm].turns.get(lane).copied().unwrap_or_default();
        let allowed = |kind: WayKind| match kind {
            _ if turns.is_empty() && count == 1 => true,
            // the inner lane takes the left turns, the outer one the right turns, and all go straight
            WayKind::Left => turns.left || (turns.is_empty() && lane == 0),
            WayKind::Right => turns.right || (turns.is_empty() && lane + 1 == count),
            WayKind::Straight => turns.straight || turns.is_empty(),
        };
        let mut taken: Vec<_> = exits.iter().copied().filter(|(_, kind)| allowed(*kind)).collect();
        if taken.is_empty() {
            taken = exits.to_vec();
        }
        let mut ways: Vec<_> = (taken.into_iter())
            .filter_map(|(exit, kind)| {
                // the lane of the same number on the road to leave by, or the nearest one there is
                let there = &lanes[exit].outgoing;
                let nearest = (0..there.len())
                    .filter(|number| there[*number].is_some())
                    .min_by_key(|number| (number.abs_diff(lane), *number))?;
                Some((exit, kind, there[nearest]?))
            })
            .collect();
        if ways.len() == MOST_WAYS {
            // a crossing has the way straight ahead at its second point, the left one at the third and the right one at the fourth
            ways.swap(0, 1);
        }
        if let ([(exit, _)], Some(first), true) = (exits, ways.first().copied(), lane + 1 == count) {
            // where the only road to leave by has more lanes, those it gains are entered from the outermost lane
            for extra in lanes[*exit].outgoing.iter().skip(count).flatten() {
                if *extra != first.2 && ways.len() < MOST_WAYS {
                    ways.push((first.0, first.1, *extra));
                }
            }
        }
        ways
    }

    /// The slope of a lane at one of its ends, the way its traffic goes.
    fn grade(&self, lane: TrackId, end: usize) -> f64 {
        let Some(path) = self.network.tracks[lane.index()]
            .design
            .first()
            .map(|path| &path.whole)
        else {
            return 0.0;
        };
        let direction = match end {
            0 if path.control1 != DVec3::ZERO => path.control1,
            1 if path.control2 != DVec3::ZERO => -path.control2,
            _ => path.end - path.start,
        };
        let run = plan(direction).length();
        if run > 1e-6 { direction.y / run } else { 0.0 }
    }

    /// The paths through a junction, between the lanes of the roads attached to it.
    fn join_arms(&mut self, described: &Described<JunctionDefinition>, roads: &[Road]) -> Junction {
        let junction = &described.what;
        let arms = &junction.arms;
        let lanes: Vec<_> = (0..arms.len())
            .map(|arm| self.lanes_of_arm(junction, arm, roads))
            .collect();
        let surface = Surface {
            friction: junction.friction,
            sound_distance: junction.sound_distance,
            quality: junction.quality,
            surroundings: junction.surroundings,
        };
        let mut gates: Vec<Gate> = Vec::new();
        for arm in 0..arms.len() {
            let heading = -arms[arm].direction;
            let mut turns: Vec<(usize, f64)> = (0..arms.len())
                .filter(|other| *other != arm && lanes[*other].outgoing.iter().any(Option::is_some))
                .map(|other| (other, turn_angle(heading, arms[other].direction)))
                .collect();
            // from the leftmost to the rightmost
            turns.sort_by(|a, b| b.1.total_cmp(&a.1));
            let kinds = kinds_of(&turns.iter().map(|(_, turn)| *turn).collect::<Vec<_>>());
            let exits: Vec<_> = turns
                .iter()
                .zip(kinds)
                .map(|((exit, _), kind)| (*exit, kind))
                .collect();
            for lane in 0..lanes[arm].incoming.len() {
                let Some(entry) = lanes[arm].incoming[lane] else {
                    continue;
                };
                let ways = self.ways_of_lane(junction, (arm, lane), &lanes, &exits);
                if ways.is_empty() {
                    continue;
                }
                let start = self.point(entry, 1);
                let ends: Vec<_> = ways.iter().map(|(_, _, track)| self.point(*track, 0)).collect();
                let spans: Vec<_> = ends.iter().map(|end| start.distance(*end)).collect();
                let reach = WAY_REACH * spans.iter().sum::<f64>() / ways.len() as f64;
                // each way leaves the lane the way that one goes and joins the next one the way it goes, with their slopes, so that a
                // junction on a hill makes no step
                let control1 = (flat(heading) + DVec3::Y * self.grade(entry, 1)) * reach;
                let paths: Vec<Stretch> = (ways.iter().zip(&ends).zip(&spans))
                    .map(|(((exit, _, track), end), span)| Stretch {
                        start,
                        control1,
                        control2: -(flat(arms[*exit].direction) + DVec3::Y * self.grade(*track, 0))
                            * (WAY_REACH * span),
                        end: *end,
                        ..Stretch::default()
                    })
                    .collect();
                let name = named(described.name(), &format!("way{}", gates.len() + 1));
                let shape = if paths.len() == 1 {
                    paths.clone()
                } else {
                    crossing(&paths)
                };
                let track = surface.track(name, shape, arms[arm].width, junction.velocity);
                let link = self.add(&track, described.at.as_ref());
                let targets: Vec<_> = ways.iter().map(|(_, _, track)| *track).collect();
                self.tie(link, entry, &targets);
                let weight = |way: usize| lanes[ways[way].0].weight;
                // the odds of the ways to the left, to the right and straight on
                self.network.tracks[link.index()].route_weights = match ways.len() {
                    MOST_WAYS => [weight(1), weight(2), weight(0)],
                    2 => [weight(0), weight(1), 0.0],
                    _ => [0.0; 3],
                };
                // the numbers a driver has for the ways of a crossing
                let numbers: &[i8] = match ways.len() {
                    MOST_WAYS => &[1, 5, -4],
                    2 => &[1, -2],
                    _ => &[0],
                };
                gates.push(Gate {
                    arm,
                    lane: lane as i32 + 1,
                    entry,
                    link,
                    line: start,
                    ways: (ways.iter().zip(paths).zip(numbers))
                        .map(|(((exit, kind, track), path), number)| GateWay {
                            exit: *exit,
                            kind: *kind,
                            over: Over::from_number(*number),
                            track: *track,
                            path,
                            conflicts: Vec::new(),
                        })
                        .collect(),
                    approach: Vec::new(),
                });
            }
        }
        let links = gates.iter().map(|gate| gate.link).collect();
        if arms.len() < 3 {
            // where a road only changes its lanes nobody gets in the way of anybody
            gates.clear();
        }
        for index in 0..gates.len() {
            gates[index].approach = self.approach(gates[index].entry, roads);
            for way in 0..gates[index].ways.len() {
                gates[index].ways[way].conflicts = conflicts(&gates, index, way);
            }
        }
        Junction {
            name: described.name().to_owned(),
            definition: junction.clone(),
            links,
            gates,
        }
    }

    /// The lanes the vehicles heading for a junction are on, the nearest first: the one leading in, and the same lane of the pieces
    /// before it. With a path on which a road forks comes the way a vehicle has to have picked there.
    fn approach(&self, entry: TrackId, roads: &[Road]) -> Vec<Lane> {
        let chord = |lane: TrackId| self.point(lane, 0).distance(self.point(lane, 1));
        let plain = |track: TrackId| self.network.tracks[track.index()].kind == TrackKind::Plain;
        let mut approach = vec![Lane {
            track: entry,
            way: None,
        }];
        let mut reach = chord(entry);
        let mut lane = entry;
        while reach < APPROACH.0 && approach.len() < APPROACH.1 {
            let before = self.link(lane, 0);
            // lanes a road loses join the one which is left: the vehicles on the paths leading here come this way too
            if let Some(road) = self.owners.get(&lane) {
                for link in &roads[*road].links {
                    let leads = plain(*link) && self.link(*link, 1).map(|next| next.track) == Some(lane);
                    if leads && before.map(|before| before.track) != Some(*link) {
                        approach.push(Lane {
                            track: *link,
                            way: None,
                        });
                    }
                }
            }
            let Some(before) = before.filter(|before| self.owners.contains_key(&before.track)) else {
                break;
            };
            let way = if plain(before.track) {
                if self.link(before.track, 1).map(|next| next.track) != Some(lane) {
                    break;
                }
                None
            } else {
                let Some(way) = self.way_to(before.track, lane) else {
                    break;
                };
                Some(way)
            };
            approach.push(Lane {
                track: before.track,
                way,
            });
            reach += chord(before.track);
            lane = before.track;
        }
        approach
    }

    /// The way of a fork which leads to a lane.
    fn way_to(&self, fork: TrackId, lane: TrackId) -> Option<Over> {
        let links = &self.network.live[fork.index()].links;
        let leads = |path: usize, end: usize| links[path][end].map(|link| link.track) == Some(lane);
        let number = match (links[1][1].is_some(), leads(0, 1), leads(1, 1), leads(1, 0)) {
            (_, true, ..) => 1,
            (true, _, true, _) => 5,
            (true, _, _, true) => -4,
            (false, _, _, true) => -2,
            _ => return None,
        };
        Over::from_number(number)
    }
}

/// The lanes of a road attached to an arm of a junction, from the middle of the road.
struct ArmLanes {
    incoming: Vec<Option<TrackId>>,
    outgoing: Vec<Option<TrackId>>,
    weight: f32,
}

/// A path as one of a crossing, which is level across and isn't raised as a rolled path is.
pub(super) fn levelled(path: &Stretch, raised: bool) -> Stretch {
    let lift = |point, roll| if raised { as_laid(point, roll) } else { point };
    Stretch {
        start: lift(path.start, path.roll[0]),
        end: lift(path.end, path.roll[1]),
        roll: [0.0; 2],
        radius: 0.0,
        ..*path
    }
}

/// The two paths of a crossing which has these ways from one point: with two of them, the second path starts where the first one does;
/// with three, it goes between its third and its fourth point.
pub(super) fn crossing(ways: &[Stretch]) -> Vec<Stretch> {
    match ways {
        [first, second, third] => vec![
            *first,
            Stretch {
                start: second.end,
                control1: second.control2,
                control2: third.control2,
                end: third.end,
                ..Stretch::default()
            },
        ],
        _ => ways.to_vec(),
    }
}

/// The ways of the lanes of other roads which get in the way of one: they cross it, or lead to the same lane.
fn conflicts(gates: &[Gate], gate: usize, way: usize) -> Vec<(usize, usize)> {
    const SAMPLES: i32 = 10;
    let points = |path: &Stretch| {
        let p = [
            path.start,
            path.start + path.control1,
            path.end + path.control2,
            path.end,
        ];
        (0..=SAMPLES).map(move |sample| plan(bezier(&p, f64::from(sample) / f64::from(SAMPLES))))
    };
    let own: Vec<_> = points(&gates[gate].ways[way].path).collect();
    let mut found = Vec::new();
    for (other, rival) in gates
        .iter()
        .enumerate()
        .filter(|(_, rival)| rival.arm != gates[gate].arm)
    {
        for (rival_way, theirs) in rival.ways.iter().enumerate() {
            if points(&theirs.path).any(|point| own.iter().any(|own| own.distance(point) < WAY_CLEARANCE)) {
                found.push((other, rival_way));
            }
        }
    }
    found
}
