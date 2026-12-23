// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_switch_joints.cpp, tests/unit/test_track_moves_ahead.cpp, tests/unit/test_isolated_events.cpp, tests/unit/test_node_ends.cpp
//! Small layouts, joined and gone along.

use std::collections::HashMap;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId, VehicleId};
use rsz_scenery::{Buckle, Entry, Item, Name, Node, Path, Section, Stretch, TrackKind, Uneven, Way};
use rsz_text::{Diagnostics, Location};

use crate::fork::RunThroughModel;
use crate::*;

/// A scenery being written.
#[derive(Default)]
pub(crate) struct Layout {
    pub entries: Vec<Entry>,
    /// The events, the cells and the models there are, by their places here.
    pub known: Vec<&'static str>,
    pub standing: Vec<&'static str>,
}

struct Known(HashMap<&'static str, u32>, Vec<u32>);

impl Names for Known {
    fn event(&self, name: &str) -> Option<EventId> {
        self.0.get(name).copied().map(EventId)
    }

    fn for_standing(&self, event: EventId) -> bool {
        self.1.contains(&event.0)
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.0.get(name).copied().map(MemCellId)
    }

    fn model(&self, name: &str) -> Option<InstanceId> {
        self.0.get(name).copied().map(InstanceId)
    }
}

pub(crate) fn at(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, 0.0, z)
}

pub(crate) fn line(start: DVec3, end: DVec3) -> Path {
    Path {
        whole: Stretch {
            start,
            end,
            ..Stretch::default()
        },
        pieces: Vec::new(),
    }
}

fn curve(start: DVec3, control1: DVec3, control2: DVec3, end: DVec3) -> Path {
    let mut path = line(start, end);
    path.whole.control1 = control1 - start;
    path.whole.control2 = control2 - end;
    path
}

impl Layout {
    pub fn item(&mut self, item: Item) {
        self.entries.push(Entry {
            at: Location::new("layout.scm", self.entries.len() as u32 + 1),
            template: None,
            group: None,
            item,
        });
    }

    pub fn track(&mut self, name: &str, kind: TrackKind, paths: Vec<Path>) -> &mut rsz_scenery::Track {
        self.item(Item::Track(Box::new(rsz_scenery::Track {
            node: Node {
                name: Some(name.into()),
                ..Node::default()
            },
            kind,
            paths,
            friction: 0.15,
            ..rsz_scenery::Track::default()
        })));
        match self.entries.last_mut().map(|entry| &mut entry.item) {
            Some(Item::Track(track)) => track,
            _ => unreachable!(),
        }
    }

    pub fn plain(&mut self, name: &str, start: DVec3, end: DVec3) -> &mut rsz_scenery::Track {
        self.track(name, TrackKind::Plain, vec![line(start, end)])
    }

    /// A switch from a point along +z, 30 m, its branch 3 m to the left (+x).
    pub fn switch(&mut self, name: &str, start: DVec3) -> &mut rsz_scenery::Track {
        let ahead = at(0.0, 10.0);
        let branch = start + at(3.0, 30.0);
        let paths = vec![
            line(start, start + at(0.0, 30.0)),
            curve(start, start + ahead, branch - at(1.0, 10.0), branch),
        ];
        self.track(name, TrackKind::Switch, paths)
    }

    pub fn build_with(&self, settings: Settings) -> (Network, Vec<String>) {
        let ids: HashMap<_, _> = self.known.iter().copied().zip(0..).collect();
        let standing = self.standing.iter().filter_map(|name| ids.get(name).copied()).collect();
        let diagnostics = Diagnostics::default();
        let network = Network::new(&self.entries, &Known(ids, standing), settings, &diagnostics);
        let told = diagnostics.list().iter().map(|told| told.message.clone()).collect();
        (network, told)
    }

    pub fn build(&self) -> Network {
        let (network, told) = self.build_with(Settings::default());
        assert!(told.is_empty(), "{told:?}");
        network
    }
}

/// A vehicle with one axle.
struct Car {
    axle: Follower,
    effects: Vec<Effect>,
    speed: f64,
    driver: bool,
    intended: Option<f64>,
    primary: bool,
    wish: Option<Over>,
}

const CAR: VehicleId = VehicleId(7);

impl Car {
    fn new() -> Self {
        Self {
            axle: Follower::default(),
            effects: Vec::new(),
            speed: 36.0,
            driver: true,
            intended: None,
            primary: true,
            wish: None,
        }
    }

    fn with<R>(&mut self, act: impl FnOnce(&mut Follower, &mut Run<'_>, &mut Vec<Effect>) -> R) -> R {
        let wish = self.wish;
        let mut run = Run {
            vehicle: CAR,
            train: Train {
                speed_kmh: self.speed,
                braking: false,
                pantographs: false,
            },
            primary: self.primary,
            on_rails: true,
            driver: self.driver,
            cab_occupied: self.driver,
            intended: self.intended,
            others: &[],
            wish: &mut |_, _| wish,
        };
        act(&mut self.axle, &mut run, &mut self.effects)
    }

    fn put(&mut self, network: &mut Network, track: &str, forwards: bool, distance: f64) {
        let track = network.find(track).unwrap();
        self.with(|axle, run, effects| {
            assert!(axle.put(network, track, forwards, run, effects));
            assert!(network.add_vehicle(track, run.vehicle, &run.train, effects));
            axle.advance(network, distance, run, effects)
        });
        self.effects.clear();
    }

    fn go(&mut self, network: &mut Network, distance: f64) -> bool {
        self.effects.clear();
        self.with(|axle, run, effects| axle.advance(network, distance, run, effects))
    }

    fn on(&self, network: &Network) -> String {
        let track = network.track(self.axle.track().unwrap()).unwrap();
        track.name.as_deref().unwrap_or("none").to_owned()
    }

    fn events(&self) -> Vec<u32> {
        let event = |effect: &Effect| match effect {
            Effect::Event { event, .. } => Some(event.0),
            _ => None,
        };
        self.effects.iter().filter_map(event).collect()
    }
}

fn link(network: &Network, track: &str, path: usize, end: usize) -> Option<(String, u8, u8)> {
    let link = network.state(network.find(track).unwrap()).links[path][end]?;
    let name = network.track(link.track).unwrap().name.as_deref().unwrap().to_owned();
    Some((name, link.path, link.end))
}

fn to(name: &str, path: u8, end: u8) -> Option<(String, u8, u8)> {
    Some((name.to_owned(), path, end))
}

#[test]
fn plain_tracks_are_joined_whichever_way_they_are_laid() {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
    layout.plain("b", at(0.0, 200.0), at(0.0, 100.01));
    layout.plain("c", at(0.0, 200.0), at(0.0, 300.0));
    layout.plain("d", at(0.0, 300.03), at(0.0, 400.0));
    let mut network = layout.build();
    assert_eq!(link(&network, "a", 0, 1), to("b", 0, 1));
    assert_eq!(link(&network, "b", 0, 1), to("a", 0, 1));
    assert_eq!(link(&network, "b", 0, 0), to("c", 0, 0));
    assert_eq!(link(&network, "c", 0, 0), to("b", 0, 0));
    // 3 cm apart
    assert_eq!(link(&network, "c", 0, 1), None);
    let mut car = Car::new();
    car.put(&mut network, "a", true, 90.0);
    for (distance, track, forwards, z) in [
        (20.0, "b", false, 110.0),
        (100.0, "c", true, 210.0),
        (-150.0, "a", true, 60.0),
        (139.0, "b", false, 199.0),
        (1.5, "c", true, 200.5),
    ] {
        assert!(car.go(&mut network, distance));
        assert_eq!((car.on(&network).as_str(), car.axle.forwards()), (track, forwards));
        let place = car.axle.placement();
        assert!((place.position.z - z).abs() < 0.02, "{} {z}", place.position);
        assert!(crate::num::sin32(place.heading).abs() < 1e-3 && crate::num::cos32(place.heading) > 0.99);
    }
    assert_eq!(network.state(network.find("c").unwrap()).vehicles, [CAR]);
    assert!(network.is_empty(network.find("a").unwrap()));
}

/// Of two candidates the one put into the cell first is taken, and the tracks are gone through from the last one.
#[test]
fn which_of_two_is_joined_depends_on_the_order() {
    let mut layout = Layout::default();
    for name in ["a", "b", "c"] {
        layout.plain(name, at(0.0, 0.0), at(if name == "a" { 9.0 } else { -9.0 }, 90.0));
    }
    let network = layout.build();
    assert_eq!(link(&network, "c", 0, 0), to("a", 0, 0));
    assert_eq!(link(&network, "b", 0, 0), None);
}

fn junction() -> Layout {
    let mut layout = Layout::default();
    layout.plain("before", at(0.0, -100.0), at(0.0, 0.0));
    layout.switch("points", at(0.0, 0.0));
    layout.plain("ahead", at(0.0, 30.0), at(0.0, 130.0));
    layout.plain("aside", at(13.0, 130.0), at(3.0, 30.0));
    layout
}

#[test]
fn a_switch_and_its_neighbours() {
    let network = junction().build();
    // the start goes to both paths, and a vehicle going on onto it keeps to the way it is set
    for path in 0..2 {
        assert_eq!(link(&network, "points", path, 0), to("before", 0, 1));
    }
    assert_eq!(link(&network, "before", 0, 1), to("points", 0, 0));
    assert_eq!(link(&network, "points", 0, 1), to("ahead", 0, 0));
    assert_eq!(link(&network, "points", 1, 1), to("aside", 0, 1));
    assert_eq!(link(&network, "ahead", 0, 0), to("points", 0, 1));
    assert_eq!(link(&network, "aside", 0, 1), to("points", 1, 1));
    assert!(!network.track(network.find("points").unwrap()).unwrap().turns_right);
}

#[test]
fn switches_right_after_one_another() {
    let mut layout = junction();
    // facing the start of the first one is one whose branch ends there
    layout.entries.remove(0);
    let mut paths = vec![line(at(0.0, -30.0), at(0.0, 0.0)), line(at(2.0, -30.0), at(0.0, 0.0))];
    paths[1].whole.start = at(0.0, -30.0);
    layout.track("facing", TrackKind::Switch, paths);
    let network = layout.build();
    assert_eq!(link(&network, "points", 0, 0), to("facing", 0, 1));
    assert_eq!(link(&network, "points", 1, 0), to("facing", 0, 1));
    assert_eq!(link(&network, "facing", 0, 1), to("points", 0, 0));
}

#[test]
fn an_axle_goes_the_way_the_switch_is_set() {
    let mut network = junction().build();
    let points = network.find("points").unwrap();
    let mut car = Car::new();
    car.put(&mut network, "before", true, 95.0);
    assert!(car.go(&mut network, 10.0));
    assert_eq!((car.axle.path(), car.axle.take_facing(), car.axle.take_facing()), (0, Some(points), None));
    // thrown under it, it goes on along its own path, and back again
    assert_eq!(network.throw(points, 1, -1.0, -1.0, &mut Vec::new()), Thrown::Done);
    assert!(car.go(&mut network, 30.0));
    assert_eq!(car.on(&network), "ahead");
    car.go(&mut network, -30.0);
    assert_eq!((car.axle.path(), network.state(points).set), (0, 0), "it is run through on the way back");
    network.throw(points, 1, -1.0, -1.0, &mut Vec::new());
    car.go(&mut network, -10.0);
    assert_eq!(car.on(&network), "before");
    car.go(&mut network, 40.0);
    assert_eq!((car.on(&network).as_str(), car.axle.forwards()), ("aside", false));
    assert_eq!(car.axle.memory().path_of(points), Some(1));
}

#[test]
fn running_through_a_switch() {
    let mut layout = junction();
    layout.known = vec!["points:forced+", "points:forced-"];
    let mut network = layout.build();
    let points = network.find("points").unwrap();
    let mut car = Car::new();
    car.put(&mut network, "aside", true, 95.0);
    assert!(car.go(&mut network, 20.0));
    assert_eq!((car.on(&network).as_str(), car.axle.path()), ("points", 1));
    assert_eq!(car.events(), [1]);
    assert!(car.effects.contains(&Effect::RunThrough {
        track: points,
        vehicle: CAR
    }));
    assert!(network.state(points).run_through);
    assert_eq!(network.state(points).set, 1);
    // out of use until it is mended, if the rules say so
    let rules = RunThroughModel::Physical.rules(true);
    let throw = |network: &mut Network, state| network.throw_by(points, state, -1.0, -1.0, &rules, &mut vec![]);
    assert_eq!(throw(&mut network, 0), Thrown::Refused);
    assert_eq!(throw(&mut network, 1), Thrown::Done);
    network.mend(points);
    assert_eq!(throw(&mut network, 0), Thrown::Done);
    // a vehicle standing still, as it is laid onto the track, damages nothing
    car.put(&mut network, "aside", true, 95.0);
    car.speed = 0.0;
    car.go(&mut network, 20.0);
    assert_eq!((car.events(), network.state(points).run_through), (vec![1], false));
}

#[test]
fn a_movable_nose_derails_who_runs_through() {
    let mut layout = junction();
    let Item::Track(track) = &mut layout.entries[1].item else {
        unreachable!()
    };
    track.switch.movable_nose = true;
    let mut network = layout.build();
    let mut car = Car::new();
    car.put(&mut network, "aside", true, 95.0);
    car.go(&mut network, 20.0);
    assert!(matches!(car.effects[0], Effect::Derailed { vehicle: CAR, .. }), "{:?}", car.effects);
}

#[test]
fn the_blades_move_at_their_speed() {
    let mut network = junction().build();
    let points = network.find("points").unwrap();
    assert_eq!(network.blades(points).offsets(), [-0.05, 0.0]);
    network.throw(points, 1, 0.2, 0.1, &mut Vec::new());
    assert!((network.blades(points).desired - 0.2).abs() < 1e-7);
    let mut steps = 0;
    while network.blades(points).moving() {
        network.update(0.01, &mut Vec::new());
        steps += 1;
    }
    // 25 cm at 20 cm/s
    assert!((125..=126).contains(&steps), "{steps}");
    assert_eq!(network.blades(points).offsets(), [0.1, 0.2]);
    assert_eq!((network.blades(points).nose(), network.blades(points).nose_throw()), (1, 1.0));
    network.throw(points, 0, -1.0, -1.0, &mut Vec::new());
    assert!((network.blades(points).desired + 0.1).abs() < 1e-7);
}

#[test]
fn the_speed_limits_of_a_switch() {
    let mut layout = junction();
    let Item::Track(track) = &mut layout.entries[1].item else {
        unreachable!()
    };
    track.velocity = Some(-40.0);
    let mut network = layout.build();
    let points = network.find("points").unwrap();
    assert_eq!(network.velocity(points), -1.0);
    network.throw(points, 1, -1.0, -1.0, &mut Vec::new());
    assert_eq!(network.velocity(points), 40.0);
    for (set, get) in [(100.0, 40.0), (20.0, 20.0), (-1.0, 40.0)] {
        network.set_velocity(points, set);
        assert_eq!(network.velocity(points), get);
    }
    network.set_damage(points, 128 + 3);
    assert_eq!(network.velocity(points), 0.0);
}

#[test]
fn a_section_counts_its_axles() {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
    layout.plain("b", at(0.0, 100.0), at(0.0, 200.0)).sections = vec!["it".into()];
    layout.plain("c", at(0.0, 200.0), at(0.0, 300.0));
    layout.plain("d", at(0.0, 300.0), at(0.0, 400.0));
    let section = |name: &str, members: &[&str]| Section {
        name: name.into(),
        members: members.iter().map(|name| Name::from(*name)).collect(),
    };
    layout.item(Item::Isolated(section("it", &["c", "nowhere"])));
    layout.item(Item::Area(section("all", &["it", "all"])));
    layout.known = vec!["it", "it:busy", "it:free", "it:inc", "it:dec", "all:busy", "all:free"];
    let (mut network, told) = layout.build_with(Settings::default());
    assert_eq!(told.len(), 2, "{told:?}");
    let it = network.find_section("it").unwrap();
    let all = network.find_section("all").unwrap();
    assert_eq!(network.sections()[it.index()].cell, Some(MemCellId(0)));
    assert_eq!(network.sections()[it.index()].parent, Some(all));
    let mut car = Car::new();
    car.put(&mut network, "a", true, 50.0);
    car.go(&mut network, 60.0);
    // busy, then in, and then the area
    assert_eq!(car.events(), [1, 3, 5]);
    assert!(network.is_busy(it) && network.is_busy(all));
    // from one track of a section to the other it isn't free for a moment
    car.go(&mut network, 100.0);
    assert_eq!((car.events(), network.axles(it)), (vec![3, 4], 1));
    car.go(&mut network, 100.0);
    assert_eq!(car.events(), [2, 4, 6]);
    // the free event goes behind the busy one, which may still wait
    let behind = car.effects.iter().find_map(|effect| match effect {
        Effect::Event { event, behind, .. } if event.0 == 2 => *behind,
        _ => None,
    });
    assert_eq!(behind, Some(EventId(1)));
    assert!(car.effects.contains(&Effect::Section { section: it, busy: false }));
    assert!(!network.is_busy(it) && !network.is_busy(all));
}

#[test]
fn the_events_of_a_track() {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
    let track = layout.plain("b", at(0.0, 100.0), at(0.0, 200.0));
    track.events.driven[2] = vec!["own".into()];
    layout.plain("c", at(0.0, 200.0), at(0.0, 300.0));
    layout.known = vec!["b:event0", "b:event1", "own", "b:event2", "b:eventall0", "b:eventall1", "b:eventall2"];
    layout.standing = vec!["b:eventall1", "b:event1"];
    let mut network = layout.build();
    let arrived = |network: &mut Network| {
        let mut car = Car::new();
        car.put(network, "a", true, 90.0);
        car
    };
    // coming onto it: those of the end, and those for a standing vehicle
    let mut car = arrived(&mut network);
    car.go(&mut network, 20.0);
    assert_eq!(car.events(), [2, 3, 6, 1, 5]);
    // only once, until it comes onto the track again
    car.go(&mut network, 1.0);
    assert_eq!(car.events(), [1, 5]);
    car.go(&mut network, -1.0);
    assert_eq!(car.events(), [1, 5, 1, 5]);
    // no driver, no axle that counts, and standing
    let mut car = arrived(&mut network);
    car.driver = false;
    car.go(&mut network, 20.0);
    assert_eq!(car.events(), [6, 5]);
    car.speed = 0.0;
    car.go(&mut network, 0.0);
    assert_eq!(car.events(), [4, 5]);
    car.primary = false;
    car.speed = 9.0;
    car.go(&mut network, 1.0);
    assert!(car.events().is_empty());
    // a train which means to go back the other way
    let mut car = arrived(&mut network);
    car.intended = Some(-1.0);
    car.go(&mut network, 20.0);
    assert_eq!(car.events(), [1, 5]);
}

#[test]
fn a_portal_takes_the_vehicle() {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
    layout.plain("*out", at(0.0, 200.0), at(0.0, 100.0));
    let mut network = layout.build();
    let mut car = Car::new();
    car.put(&mut network, "a", true, 90.0);
    assert!(car.go(&mut network, 5.0));
    assert!(!car.go(&mut network, 10.0));
}

#[test]
fn past_the_end_of_the_rails_it_derails() {
    let mut layout = Layout::default();
    let track = layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
    track.paths[0].whole.roll = [2.0, 3.0];
    let mut network = layout.build();
    let a = network.find("a").unwrap();
    let mut car = Car::new();
    car.put(&mut network, "a", true, 90.0);
    let before = network.save();
    assert!(car.go(&mut network, 20.0));
    let track = network.track(car.axle.track().unwrap()).unwrap();
    assert!(track.made && network.velocity(car.axle.track().unwrap()) == 0.0);
    assert_eq!(network.state(car.axle.track().unwrap()).damage, 128);
    assert!((track.path(0).length() - 450.0).abs() < 1e-3);
    assert!((car.axle.placement().position.z - 110.0).abs() < 1e-2);
    // the next axle finds the same track, and both can come back
    let after = network.tracks().len();
    let mut other = Car::new();
    other.put(&mut network, "a", false, -90.0);
    other.go(&mut network, -30.0);
    assert_eq!((network.tracks().len(), other.axle.track()), (after, car.axle.track()));
    car.go(&mut network, -20.0);
    assert_eq!((car.on(&network).as_str(), car.axle.forwards()), ("a", true));
    // at the start it goes the other way
    car.go(&mut network, -100.0);
    assert!((car.axle.placement().position.z + 10.0).abs() < 1e-2 && !car.axle.forwards());

    // saved, sent and put back
    let saved = network.save();
    assert_eq!(saved.added.len(), 2);
    let sent = postcard::to_stdvec(&saved).unwrap();
    let changes = saved.since(&before);
    let mut there = before.clone();
    there.apply(&postcard::from_bytes(&postcard::to_stdvec(&changes).unwrap()).unwrap());
    assert_eq!(there, saved);
    let mut copy = layout.build();
    copy.restore(&postcard::from_bytes(&sent).unwrap());
    assert_eq!(copy.save(), saved);
    assert_eq!(copy.track(car.axle.track().unwrap()).unwrap().paths, network.track(car.axle.track().unwrap()).unwrap().paths);
    // and back to where nothing had happened
    copy.restore(&State::default());
    assert_eq!(copy.save(), State::default());
    assert_eq!((copy.tracks().len(), copy.state(a).links), (1, [[None; 2]; 2]));
}

#[test]
fn cars_turn_round_where_the_road_ends() {
    let mut layout = Layout::default();
    layout.plain("road", at(0.0, 0.0), at(0.0, 100.0)).way = Way::Road;
    let mut network = layout.build();
    let mut car = Car::new();
    car.put(&mut network, "road", true, 90.0);
    let mut last = car.axle.placement().position;
    let mut seen = vec![car.on(&network)];
    for _ in 0..400 {
        assert!(car.go(&mut network, 0.5));
        let place = car.axle.placement();
        assert!((place.position - last).length() < 0.51, "{last} {}", place.position);
        last = place.position;
        if seen.last() != Some(&car.on(&network)) {
            seen.push(car.on(&network));
        }
    }
    assert_eq!(seen, ["road", "road:loopstart", "road:loopfinish", "road", "road:loopstart"][..seen.len()]);
    assert!(seen.len() >= 4, "{seen:?}");
}

fn crossroads(third: DVec3) -> Layout {
    let mut layout = Layout::default();
    let points = [at(0.0, -10.0), at(0.0, 10.0), third, at(-10.0, 0.0)];
    let road = |start: DVec3, end: DVec3| curve(start, start * 0.4, end * 0.4, end);
    layout
        .track(
            "cross",
            TrackKind::Cross,
            vec![road(points[0], points[1]), road(points[2], points[3])],
        )
        .way = Way::Road;
    for (name, point) in [("south", points[0]), ("north", points[1]), ("west", points[2]), ("east", points[3])] {
        if name != "west" || third != points[0] {
            layout.plain(name, point * 10.0, point).way = Way::Road;
        }
    }
    layout
}

#[test]
fn over_a_crossing_and_back() {
    let mut network = crossroads(at(10.0, 0.0)).build();
    let mut car = Car::new();
    // seen from the south, x goes to the left
    for (from, turn, onto) in [
        ("south", Turning::Straight, "north"),
        ("north", Turning::Straight, "south"),
        ("west", Turning::Straight, "east"),
        ("east", Turning::Straight, "west"),
        ("south", Turning::Left, "west"),
        ("south", Turning::Right, "east"),
        ("north", Turning::Left, "east"),
        ("north", Turning::Right, "west"),
        ("west", Turning::Left, "north"),
        ("west", Turning::Right, "south"),
        ("east", Turning::Left, "south"),
        ("east", Turning::Right, "north"),
    ] {
        let own = network.find(from).unwrap();
        let crossing = network.find("cross").unwrap();
        let link = network.state(own).links[0][1].unwrap();
        car.wish = network.way_over(crossing, link, turn);
        assert_eq!(Over::from_number(car.wish.unwrap().number()), car.wish);
        car.put(&mut network, from, true, 85.0);
        let mut last = car.axle.placement().position;
        for step in 0..80 {
            assert!(car.go(&mut network, 0.5));
            let position = car.axle.placement().position;
            assert!((position - last).length() < 0.52, "{from} {turn:?} step {step}: {last} {position}");
            last = position;
        }
        assert_eq!(car.on(&network), onto, "{from} {turn:?}");
        // turning round on the crossing it goes back where it came from
        car.with(|axle, run, effects| axle.remove(&mut network, run.vehicle, effects));
        car.put(&mut network, from, true, 85.0);
        for (distance, track) in [(20.0, "cross"), (-3.0, "cross"), (2.0, "cross"), (-25.0, from)] {
            car.go(&mut network, distance);
            assert_eq!(car.on(&network), track, "{from} {turn:?} {distance}");
        }
        car.with(|axle, run, effects| axle.remove(&mut network, run.vehicle, effects));
    }
    // a wish which doesn't start where the car comes from: the straightest way
    car.wish = Some(Over { path: 1, forwards: true });
    car.put(&mut network, "south", true, 85.0);
    car.go(&mut network, 45.0);
    assert_eq!(car.on(&network), "north");
}

#[test]
fn three_roads_meet() {
    let mut network = crossroads(at(0.0, -10.0)).build();
    for (from, turn, onto) in [
        ("south", Turning::Straight, "north"),
        ("south", Turning::Right, "east"),
        ("north", Turning::Left, "east"),
        ("east", Turning::Left, "south"),
        ("east", Turning::Right, "north"),
    ] {
        let own = network.find(from).unwrap();
        let mut car = Car::new();
        let link = network.state(own).links[0][1].unwrap();
        car.wish = network.way_over(network.find("cross").unwrap(), link, turn);
        car.put(&mut network, from, true, 85.0);
        car.go(&mut network, 50.0);
        assert_eq!(car.on(&network), onto, "{from}");
    }
}

fn roundhouse() -> Layout {
    let mut layout = Layout::default();
    layout.plain("west", at(150.0, 100.0), at(233.0, 100.0));
    layout.plain("east", at(257.0, 100.0), at(350.0, 100.0));
    layout.plain("north", at(245.0, 112.0), at(245.0, 200.0)).velocity = Some(0.0);
    // across the edge of two cells
    layout.track("table", TrackKind::Table, vec![line(at(233.0, 100.0), at(257.0, 100.0))]);
    layout.known = vec!["table", "table:joined", "table:done"];
    layout
}

#[test]
fn a_turntable_turns() {
    let mut network = roundhouse().build();
    let table = network.find("table").unwrap();
    let north = network.find("north").unwrap();
    assert_eq!(link(&network, "table", 0, 0), to("west", 0, 1));
    assert_eq!(link(&network, "table", 0, 1), to("east", 0, 0));
    let mut car = Car::new();
    car.put(&mut network, "west", true, 95.0);
    assert_eq!(car.on(&network), "table");
    let mut effects = Vec::new();
    // locked, it doesn't follow its model
    let turned = Turn {
        angle: 0.0,
        shift: DVec3::ZERO,
    };
    network.turn(table, turned, &mut effects);
    assert!(effects.is_empty());
    network.throw(table, 1, -1.0, -1.0, &mut effects);
    assert_eq!((link(&network, "west", 0, 1), link(&network, "table", 0, 0)), (None, None));
    assert_eq!(network.velocity(table), 0.0);
    network.turn(table, turned, &mut effects);
    assert_eq!(effects, [Effect::Moved { track: table }]);
    car.axle.settle(&network);
    assert!((car.axle.placement().position.x - 245.0).abs() < 1e-3);
    effects.clear();
    network.throw(table, 0, -1.0, -1.0, &mut effects);
    // the start of the table is at -z now
    assert_eq!(link(&network, "table", 0, 1), to("north", 0, 0));
    assert_eq!(link(&network, "table", 0, 0), None);
    assert_eq!((network.velocity(table), network.velocity(north)), (6.0, 6.0));
    assert!(matches!(effects[..], [Effect::Event { event: EventId(1), .. }]));
    car.go(&mut network, 20.0);
    assert_eq!(car.on(&network), "north");
    // found where it stands, and nowhere else
    let found = |network: &Network, point| network.nearest(point, 2.0, |track| track.kind == TrackKind::Table);
    assert!(found(&network, at(245.0, 90.0)).is_some());
    assert!(found(&network, at(255.0, 100.0)).is_none());
    // the same after it is saved and put back
    let saved = network.save();
    let mut copy = roundhouse().build();
    copy.restore(&saved);
    assert_eq!(copy.save(), saved);
    assert_eq!(copy.track(table).unwrap().paths, network.track(table).unwrap().paths);
    copy.restore(&State::default());
    assert!(found(&copy, at(255.0, 100.0)).is_some() && found(&copy, at(245.0, 90.0)).is_none());
}

#[test]
fn moves_which_stay_on_the_path() {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
    layout.plain("b", at(0.0, 100.0), at(0.0, 200.0));
    layout.known = vec!["b:event2"];
    let mut network = layout.build();
    let mut car = Car::new();
    assert!(!car.axle.stays_on_path(&network, 1.0) && !car.axle.leaves_path(&network, 1.0));
    car.put(&mut network, "a", true, 40.0);
    for (distance, stays) in [(10.0, true), (-40.0, true), (60.0, true), (0.0, true), (60.5, false), (-40.5, false)] {
        assert_eq!(car.axle.stays_on_path(&network, distance), stays, "{distance}");
        assert_eq!(car.axle.leaves_path(&network, distance), !stays, "{distance}");
    }
    let mut same = car.axle.clone();
    same.move_on_path(&network, 12.345_678_901_234);
    car.go(&mut network, 12.345_678_901_234);
    assert_eq!(same.placement(), car.axle.placement());
    assert_eq!(same.distance(), 40.0 + 12.345_678_901_234);
    // against the path, towards its start
    car.put(&mut network, "a", false, -40.0);
    for (distance, stays) in [(40.0, true), (40.5, false), (-60.0, true), (-60.5, false)] {
        assert_eq!(car.axle.stays_on_path(&network, distance), stays, "{distance}");
    }
    // a track with events is left to the ordinary move
    car.put(&mut network, "b", true, 0.0);
    assert!(!car.axle.stays_on_path(&network, 1.0) && !car.axle.leaves_path(&network, 1.0));
    assert!(car.axle.leaves_path(&network, 170.0));
    let mut network = junction().build();
    let mut car = Car::new();
    car.put(&mut network, "before", true, 101.0);
    assert!(!car.axle.stays_on_path(&network, 1.0) && car.axle.leaves_path(&network, 0.0));
}

#[test]
fn looking_ahead_changes_nothing() {
    let mut network = junction().build();
    let points = network.find("points").unwrap();
    let mut car = Car::new();
    car.put(&mut network, "aside", true, 50.0);
    let before = network.save();
    let mut passages = Vec::new();
    let mut probe = car.axle.clone();
    let left = car.with(|_, run, _| probe.probe(&network, 300.0, run, &mut passages));
    // over the switch set the other way, by the branch, to the end of the tracks
    assert_eq!((probe.path(), probe.distance()), (0, 0.0));
    let paths: Vec<_> = passages.iter().map(|passage| (passage.track.0, passage.path)).collect();
    assert_eq!(paths, [(3, 0), (1, 1), (0, 0)]);
    let gone: f64 = passages.iter().map(|passage| (passage.to - passage.from).abs()).sum();
    assert!((gone + left - 300.0).abs() < 1e-9, "{gone} {left}");
    assert_eq!((network.save(), network.state(points).set), (before, 0));
}

#[test]
fn the_nearest_track() {
    let network = junction().build();
    let spot = network.nearest(DVec3::new(0.5, 0.18, 60.0), 5.0, |_| true).unwrap();
    assert_eq!(Some(spot.track), network.find("ahead"));
    assert!((spot.distance - 30.0).abs() < 1e-2 && (spot.away - 0.5).abs() < 1e-6, "{spot:?}");
    let branch = network.track(network.find("points").unwrap()).unwrap().path(1).point_at(29.0);
    let spot = network.nearest(branch, 1.0, |_| true).unwrap();
    assert_eq!((Some(spot.track), spot.path), (network.find("points"), 1));
    assert!(network.nearest(at(50.0, 60.0), 5.0, |_| true).is_none());
    assert!(network.nearest(DVec3::NAN, 5.0, |_| true).is_none());
}

/// A line of uneven tracks with a switch in it, laid both ways.
fn uneven_line(value: &str) -> Layout {
    let mut layout = junction();
    for entry in &mut layout.entries {
        if let Item::Track(track) = &mut entry.item {
            track.joint_distance = 25.0;
            track.uneven = Some(Uneven::from_attribute(value, track.kind == TrackKind::Switch));
        }
    }
    layout
}

#[test]
fn an_uneven_line_is_gone_along_smoothly() {
    let mut network = uneven_line("12").build();
    let even = junction().build();
    let mut car = Car::new();
    car.put(&mut network, "before", true, 1.0);
    let (mut last, mut most) = (*car.axle.placement(), 0.0_f64);
    for step in 0..4400 {
        car.go(&mut network, 0.05);
        let place = *car.axle.placement();
        assert!((place.position.y - last.position.y).abs() < 1e-3, "step {step}");
        assert!((place.position.x - last.position.x).abs() < 1e-3, "step {step}");
        assert!((place.roll - last.roll).abs() < 1e-3, "step {step}");
        let design = even.placement(car.axle.track().unwrap(), car.axle.path(), car.axle.distance());
        assert_eq!((place.slope, place.heading), (design.slope, design.heading));
        most = most.max((place.position - design.position).length());
        last = place;
    }
    assert!(most > 0.002 && most < 0.1, "{most}");
    // the joints of the rails run on from track to track, whichever way they are laid
    let ahead = network.find("ahead").unwrap();
    let phase = |distance| network.rail_phase(ahead, distance).unwrap();
    assert!(((phase(10.0) - phase(4.0)).rem_euclid(25.0) - 6.0).abs() < 1e-9);
    assert_eq!(even.rail_phase(ahead, 10.0), None);
    assert!(network.uneven_bend(ahead, 0, 30.0).length() > 0.0);
    assert_eq!(even.uneven_bend(ahead, 0, 30.0), DVec3::ZERO);
}

#[test]
fn the_joints_run_on_over_tracks_laid_both_ways() {
    let mut layout = Layout::default();
    for (name, from, to) in [("a", 0.0, 40.0), ("b", 90.0, 40.0), ("c", 90.0, 170.0)] {
        let track = layout.plain(name, at(0.0, from), at(0.0, to));
        track.joint_distance = 25.0;
        track.uneven = Some(Uneven::from_attribute("10", false));
    }
    let network = layout.build();
    let phase = |name: &str, distance| network.rail_phase(network.find(name).unwrap(), distance).unwrap();
    for (name, distance, z) in [("a", 30.0, 30.0), ("b", 0.0, 90.0), ("b", 45.0, 45.0), ("c", 20.0, 110.0)] {
        let expected = z % 25.0;
        assert!((phase(name, distance) - expected).abs() < 0.01, "{name} {distance}");
    }
}

#[test]
fn a_switch_takes_the_unevenness_of_what_is_joined_to_it() {
    let mut layout = uneven_line("12");
    // the switch is even: nothing in it, and a plain track comes to that
    let Item::Track(track) = &mut layout.entries[1].item else {
        unreachable!()
    };
    track.uneven = None;
    let network = layout.build();
    let points = network.find("points").unwrap();
    let ahead = network.find("ahead").unwrap();
    assert!(!network.uneven_at(points, 0, 15.0).any());
    assert_eq!(network.uneven_at(ahead, 0, 0.0).up, 0.0);
    assert!(network.uneven_at(ahead, 0, 50.0).up > 0.0);
}

#[test]
fn the_cant_is_shared_where_tracks_meet() {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0)).paths[0].whole.roll = [0.0, 2.0];
    // laid the other way: its cant leans to the other side
    layout.plain("b", at(0.0, 200.0), at(0.0, 100.0)).paths[0].whole.roll = [0.0, -4.0];
    let mut network = layout.build();
    let rolls = |network: &Network, name: &str| {
        network.track(network.find(name).unwrap()).unwrap().path(0).rolls()[1].to_degrees()
    };
    // the ends are raised by their own cant, 2.6 cm apart: they aren't joined
    assert_eq!(link(&network, "a", 0, 1), None);
    layout.entries.clear();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0)).paths[0].whole.roll = [0.0, 2.0];
    layout.plain("b", at(0.0, 200.0), at(0.0, 100.0)).paths[0].whole.roll = [0.0, -3.0];
    network = layout.build();
    assert!((rolls(&network, "a") - 2.5).abs() < 1e-4 && (rolls(&network, "b") + 2.5).abs() < 1e-4);
}

fn hot(buckling: Buckling, worked: bool) -> Network {
    let mut layout = Layout::default();
    for index in 0..3 {
        let from = f64::from(index) * 150.0;
        let track = layout.plain(["a", "b", "c"][index as usize], at(0.0, from), at(0.0, from + 150.0));
        track.welded = Some(rsz_scenery::WeldedRail {
            worked: worked && index == 1,
            ..rsz_scenery::WeldedRail::default()
        });
    }
    let settings = Settings {
        buckling,
        seed: 3,
        ..Settings::default()
    };
    layout.build_with(settings).0
}

#[test]
fn the_heat_buckles_a_track() {
    let mut network = hot(Buckling::Automatic, true);
    let b = network.find("b").unwrap();
    let mut effects = Vec::new();
    network.set_rail_temperature(20.0);
    network.update(0.01, &mut effects);
    assert!(network.weak_spots().contains(&b) && effects.is_empty());
    network.set_rail_temperature(80.0);
    network.update(1.0, &mut effects);
    assert!(effects.is_empty(), "the temperature is looked at once a minute");
    network.update(60.0, &mut effects);
    assert_eq!(effects, [Effect::Moved { track: b }]);
    let buckle = network.state(b).buckle.unwrap();
    assert!((buckle.amplitude.abs() - 0.4).abs() < 1e-6);
    let place = network.placement(b, 0, buckle.centre);
    let design = hot(Buckling::Off, true).placement(b, 0, buckle.centre);
    assert!(((place.position - design.position).length() - 0.4).abs() < 1e-3);
    assert!(network.buckle_curvature(b, buckle.centre, 2.5).abs() > 0.01);
    // straightened by an event
    let straight = Buckle {
        amplitude: 0.0,
        ..buckle::natural(false)
    };
    assert!(network.buckle(b, &straight, &mut effects));
    assert_eq!(network.placement(b, 0, 20.0).position.x, 0.0);
    // without the weak spots by lot
    let mut cold = hot(Buckling::Scenery, true);
    cold.set_rail_temperature(90.0);
    cold.update(120.0, &mut effects);
    assert!(cold.weak_spots().is_empty());
    assert!(!hot(Buckling::Off, true).buckle(b, &buckle::natural(false), &mut effects));
}

#[test]
fn a_track_buckles_under_a_train() {
    let mut network = hot(Buckling::Automatic, true);
    let b = network.find("b").unwrap();
    let mut effects = Vec::new();
    // between the limits of a weak bed: 22 K and 32 K over the neutral temperature
    network.set_rail_temperature(f64::from(network.track(b).unwrap().welded.neutral) + 31.0);
    network.update(0.01, &mut effects);
    assert!(effects.is_empty());
    for pass in 0..40 {
        let mut car = Car::new();
        car.speed = 100.0;
        car.put(&mut network, "a", true, 140.0);
        car.go(&mut network, 100.0);
        car.go(&mut network, 100.0);
        car.with(|axle, run, effects| {
            network.remove_vehicle(axle.track().unwrap(), run.vehicle);
            axle.remove(&mut network, run.vehicle, effects);
        });
        network.update(0.01, &mut effects);
        if network.state(b).buckle.is_some() {
            assert_eq!(effects, [Effect::Moved { track: b }]);
            assert!(pass < 20);
            return;
        }
    }
    panic!("no pass buckled it");
}

#[test]
fn snow_and_wheels_on_a_track() {
    let mut network = junction().build();
    let ahead = network.find("ahead").unwrap();
    let fallen = |brought| Snowfall {
        brought,
        depth: brought,
        drift: 0.0,
    };
    let depth = |network: &Network, distance, brought| network.snow_at(ahead, distance, 1.0, &fallen(brought));
    assert_eq!(depth(&network, 10.0, 0.2), 0.2);
    network.clear_snow(ahead, 0, 10.0, &fallen(0.2));
    network.clear_snow(ahead, 0, 30.0, &fallen(0.2));
    assert_eq!((depth(&network, 20.0, 0.25), depth(&network, 50.0, 0.25)), (0.25 - 0.2, 0.25));
    // the snow takes back what a passage didn't go all along
    network.update(100.0, &mut Vec::new());
    for distance in [100.0, 60.0, 0.5] {
        network.clear_snow(ahead, 0, distance, &fallen(0.25));
    }
    assert_eq!(depth(&network, 20.0, 0.25), 0.0);
    // sunk in the snow around, it gets more of it
    let drifting = Snowfall {
        brought: 1.0,
        depth: 0.1,
        drift: 1.0,
    };
    assert!((network.snow_at(ahead, 20.0, 1.0, &drifting) - 0.25).abs() < 1e-12);
    assert_eq!(network.since_wheels(ahead, 20.0), None);
    network.wheels_over(ahead, 0, 20.0);
    network.update(5.0, &mut Vec::new());
    assert_eq!((network.since_wheels(ahead, 20.5), network.since_wheels(ahead, 40.0)), (Some(5.0), None));
}

#[test]
fn a_derailer_and_a_road() {
    let mut layout = Layout::default();
    layout.plain("derailer", at(0.0, 0.0), at(0.0, 10.0)).damage = 5;
    layout.plain("road", at(9.0, 0.0), at(9.0, 10.0)).way = Way::Road;
    let mut network = layout.build();
    let throw = |network: &mut Network, name: &str, state| {
        let track = network.find(name).unwrap();
        let thrown = network.throw(track, state, -1.0, -1.0, &mut Vec::new());
        (thrown, network.state(track).damage)
    };
    assert_eq!(throw(&mut network, "derailer", 1), (Thrown::Done, 133));
    assert_eq!(throw(&mut network, "derailer", 0), (Thrown::Done, 5));
    assert_eq!(throw(&mut network, "road", 1), (Thrown::NotASwitch, 0));
    assert_eq!(network.throw(TrackId(99), 1, 0.0, 0.0, &mut Vec::new()), Thrown::NotASwitch);
}

#[test]
fn what_a_track_refers_to_and_there_is_not() {
    let mut layout = Layout::default();
    let track = layout.plain("a", at(0.0, 0.0), at(0.0, 10.0));
    track.events.any[0] = vec!["ghost".into()];
    track.friction_cell = Some("cell".into());
    layout.plain("b", at(5.0, 0.0), at(5.0, 0.0));
    layout.plain("c", at(5.0, f64::NAN), at(5.0, 0.0));
    let (network, told) = layout.build_with(Settings::default());
    assert_eq!(told.len(), 4, "{told:?}");
    assert_eq!(network.friction(TrackId(0), |_| Some([2.0, 0.0])), 0.15);
    layout.known = vec!["ghost", "cell"];
    let network = layout.build_with(Settings::default()).0;
    assert_eq!(network.friction(TrackId(0), |_| Some([2.0, 0.01])), 0.31);
    assert_eq!(network.friction(TrackId(0), |_| None), 0.15);
}
