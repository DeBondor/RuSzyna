// SPDX-License-Identifier: MPL-2.0
//! Joins the tracks and the wires of real sceneries and takes an axle over the longest route of each, there and back. Run with
//! `cargo test --release -p rsz-track --test installation -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names other sceneries for the test `named`, with commas between them.

use std::collections::{BinaryHeap, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId, VehicleId, WireId, math};
use rsz_scenery::{Entry, Item, Options, Scenery, TrackKind, Way};
use rsz_text::Diagnostics;
use rsz_track::mesh::{Mesher, RailProfile, TextureInfo};
use rsz_track::{
    Effect, Follower, Names, Network, Placement, Run, Settings, Slide, State, Train, Wires, still,
};
use rsz_vfs::{Layer, LayerSource, Vfs};

const CAR: VehicleId = VehicleId(1);
/// The length of a move, metres.
const STEP: f64 = 1.0;

fn files() -> Option<Vfs> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

/// The names in a scenery, numbered by their kind.
#[derive(Default)]
struct Known {
    events: HashMap<String, (u32, bool)>,
    cells: HashMap<String, u32>,
    models: HashMap<String, u32>,
}

impl Known {
    fn new(entries: &[Entry]) -> Self {
        let mut known = Self::default();
        for (index, entry) in (0_u32..).zip(entries) {
            match &entry.item {
                Item::Event(event) => {
                    known
                        .events
                        .insert(event.name.to_string(), (index, event.delay <= -1.0));
                }
                Item::MemoryCell(cell) => {
                    known
                        .cells
                        .extend(cell.node.name.as_ref().map(|name| (name.to_string(), index)));
                }
                Item::Model(model) => {
                    known
                        .models
                        .extend(model.node.name.as_ref().map(|name| (name.to_string(), index)));
                }
                _ => {}
            }
        }
        known
    }
}

impl Names for Known {
    fn event(&self, name: &str) -> Option<EventId> {
        self.events.get(name).map(|(id, _)| EventId(*id))
    }

    fn for_standing(&self, event: EventId) -> bool {
        self.events
            .values()
            .any(|(id, standing)| *id == event.0 && *standing)
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.cells.get(name).copied().map(MemCellId)
    }

    fn model(&self, name: &str) -> Option<InstanceId> {
        self.models.get(name).copied().map(InstanceId)
    }
}

/// A path of a track and which way it is gone along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Leg {
    track: TrackId,
    path: u8,
    forwards: bool,
}

/// Where one can go from the end of a leg. Not into portals, nor over crossings of roads.
fn onward(network: &Network, leg: Leg) -> Vec<Leg> {
    let Some((link, _)) = network.onward(leg.track, leg.path, u8::from(leg.forwards)) else {
        return Vec::new();
    };
    let track = &network.tracks()[link.track.index()];
    if track.kind == TrackKind::Cross || track.portal {
        return Vec::new();
    }
    let paths = match track.kind {
        TrackKind::Switch if link.end == 0 => vec![0, 1],
        TrackKind::Switch => vec![link.path],
        _ => vec![0],
    };
    let forwards = link.end == 0;
    paths
        .into_iter()
        .map(|path| Leg {
            track: link.track,
            path,
            forwards,
        })
        .collect()
}

fn length(network: &Network, leg: Leg) -> f64 {
    network.tracks()[leg.track.index()].path(leg.path).length()
}

/// The shortest way from a leg to the one farthest from it, and its length.
fn farthest(network: &Network, from: Leg) -> (Vec<Leg>, f64) {
    let millimetres = |leg| (length(network, leg) * 1000.0) as u64;
    let mut best: HashMap<Leg, (u64, Option<Leg>)> = HashMap::from([(from, (millimetres(from), None))]);
    let mut queue = BinaryHeap::from([(std::cmp::Reverse(millimetres(from)), from)]);
    while let Some((std::cmp::Reverse(way), leg)) = queue.pop() {
        if best[&leg].0 < way {
            continue;
        }
        for next in onward(network, leg) {
            let way = way + millimetres(next);
            if best.get(&next).is_none_or(|(known, _)| way < *known) {
                best.insert(next, (way, Some(leg)));
                queue.push((std::cmp::Reverse(way), next));
            }
        }
    }
    let (last, _) = best
        .iter()
        .max_by_key(|(leg, (way, _))| (*way, **leg))
        .expect("the first leg at least");
    let mut route = vec![*last];
    while let Some(leg) = best[&route[route.len() - 1]].1 {
        route.push(leg);
    }
    route.reverse();
    let whole = route.iter().map(|leg| length(network, *leg)).sum();
    (route, whole)
}

fn turned(route: &[Leg]) -> Vec<Leg> {
    let back = |leg: &Leg| Leg {
        forwards: !leg.forwards,
        ..*leg
    };
    route.iter().rev().map(back).collect()
}

/// The longest of the shortest ways between two places, as far as going there and back from many places finds it.
fn longest_route(network: &Network) -> (Vec<Leg>, f64) {
    let railway = network.tracks().iter().any(|track| track.way == Way::Rail);
    let way = if railway { Way::Rail } else { Way::Road };
    let ends = network.tracks().iter().enumerate().flat_map(|(index, track)| {
        let state = network.state(TrackId::from(index));
        let plain = track.way == way && track.kind == TrackKind::Plain && !track.portal;
        let open = move |end: usize| plain && state.links[0][end].is_none();
        [0, 1]
            .into_iter()
            .filter(move |end| open(*end))
            .map(move |end| Leg {
                track: TrackId::from(index),
                path: 0,
                forwards: end == 0,
            })
    });
    let mut ends: Vec<_> = ends.collect();
    if ends.is_empty() {
        // a scenery all of loops: from anywhere
        let plain = |(index, track): (usize, &rsz_track::Track)| {
            (track.way == way && track.kind == TrackKind::Plain && !track.portal).then(|| Leg {
                track: TrackId::from(index),
                path: 0,
                forwards: true,
            })
        };
        ends.extend(network.tracks().iter().enumerate().filter_map(plain));
    }
    let mut best = (Vec::new(), 0.0);
    for from in ends.iter().step_by((ends.len() / 40).max(1)) {
        let mut found = farthest(network, *from);
        for _ in 0..3 {
            if found.1 > best.1 {
                best.clone_from(&found);
            }
            let Some(back) = turned(&found.0).first().copied() else {
                break;
            };
            found = farthest(network, back);
        }
    }
    best
}

/// What was seen on the way.
#[derive(Debug, Default)]
struct Trip {
    moves: u64,
    events: u64,
    faults: u64,
    /// The widest gap between the ends of two tracks at a joint gone over, metres.
    gap: f64,
    /// The most the axle moved over what it was told to in one move, metres, and on how many tracks it was over 3 cm. The
    /// way along a short track with unusual control points is found from one interval or two, exactly as the original does,
    /// and is stretched in one place and shrunk in another.
    stretch: f64,
    stretched: usize,
    /// The greatest turn in one move, degrees.
    turn: f64,
    end: DVec3,
    /// The moves with a wire over the axle, and the lowest voltage there.
    wired: u64,
    voltage: Option<f64>,
}

fn slide(place: &Placement) -> Slide {
    let heading = f64::from(place.heading);
    let front = DVec3::new(-math::sin(heading), 0.0, math::cos(heading));
    let left = DVec3::Y.cross(front);
    Slide {
        base: place.position + DVec3::Y * 3.5,
        front,
        up: DVec3::Y,
        left,
        half_width: 0.635,
        horn: 0.3,
        height: 0.8,
    }
}

/// Goes along a route, with every switch set for it just in time.
fn drive(network: &mut Network, wires: &mut Wires, route: &[Leg], whole: f64) -> Trip {
    let mut trip = Trip::default();
    let mut axle = Follower::default();
    let mut effects = Vec::new();
    let train = Train {
        speed_kmh: 72.0,
        braking: false,
        pantographs: true,
    };
    let mut wish = |_: &Network, _| None;
    let mut run = Run {
        vehicle: CAR,
        train,
        primary: true,
        on_rails: network.tracks()[route[0].track.index()].way == Way::Rail,
        driver: true,
        cab_occupied: true,
        intended: None,
        others: &[],
        wish: &mut wish,
    };
    let set = |network: &mut Network, leg: Leg| {
        if network.tracks()[leg.track.index()].kind == TrackKind::Switch {
            network.throw(leg.track, i32::from(leg.path), 0.0, -1.0, &mut Vec::new());
        }
    };
    let first = route[0];
    set(network, first);
    // the axle comes onto a track at its start, whichever way it is turned
    assert!(axle.put(network, first.track, first.forwards, &mut run, &mut effects));
    network.add_vehicle(first.track, CAR, &train, &mut effects);
    if !first.forwards {
        axle.advance(network, 0.001 - length(network, first), &mut run, &mut effects);
    }
    let (mut at, mut left, mut held) = (0, whole - 0.01, None);
    let mut last = *axle.placement();
    let mut stretched = None;
    while left > 0.0 {
        // as far as the next track, so that the one after it can still be set
        let here = axle.length(network);
        let ahead = if axle.forwards() {
            here - axle.distance()
        } else {
            axle.distance()
        };
        if let Some(next) = route.get(at + 1) {
            set(network, *next);
        }
        let step = STEP.min(left).min(ahead + 0.002);
        assert!(
            axle.advance(network, step, &mut run, &mut effects),
            "a portal on the way"
        );
        left -= step;
        trip.moves += 1;
        let place = *axle.placement();
        let stretch = (place.position - last.position).length() - step;
        trip.stretch = trip.stretch.max(stretch);
        if stretch > 0.03 && stretched != Some(at) {
            stretched = Some(at);
            trip.stretched += 1;
        }
        let turn = f64::from(place.heading - last.heading);
        trip.turn = trip
            .turn
            .max(math::atan2(math::sin(turn), math::cos(turn)).abs().to_degrees());
        last = place;
        let leg = |axle: &Follower| (axle.track(), axle.path(), axle.forwards());
        if leg(&axle) != (Some(route[at].track), route[at].path, route[at].forwards) {
            let end = |leg: Leg, far: bool| {
                network.tracks()[leg.track.index()]
                    .path(leg.path)
                    .end(usize::from(leg.forwards == far))
            };
            if let Some(next) = route.get(at + 1) {
                trip.gap = trip.gap.max((end(*next, false) - end(route[at], true)).length());
            }
            at += 1;
            let expected = route.get(at).map(|leg| (Some(leg.track), leg.path, leg.forwards));
            assert_eq!(
                Some(leg(&axle)),
                expected,
                "off the route after {} m",
                whole - left
            );
        }
        let touch = wires.touch(&slide(&place), held, true, &still);
        held = touch.wire.map(|(wire, _)| wire);
        if let Some(wire) = held {
            trip.wired += 1;
            let voltage = wires.voltage(wire, 3000.0, 500.0);
            trip.voltage = Some(trip.voltage.map_or(voltage, |least| least.min(voltage)));
        }
        network.update(step / 20.0, &mut effects);
        wires.update(step / 20.0, &mut Vec::new());
        for effect in effects.drain(..) {
            match effect {
                Effect::Event { .. } => trip.events += 1,
                Effect::RunThrough { .. } | Effect::Derailed { .. } => trip.faults += 1,
                _ => {}
            }
        }
    }
    assert_eq!(at + 1, route.len(), "the end of the route");
    trip.end = last.position;
    axle.remove(network, CAR, &mut effects);
    network.remove_vehicle(route[at].track, CAR);
    trip
}

fn wires_told(wires: &Wires) {
    let all = wires.wires();
    let count = |what: &dyn Fn(&rsz_track::Wire) -> bool| all.iter().filter(|wire| what(wire)).count();
    println!(
        "  {} wires: {} with an end free, {} connected to one of {} sources ({} made up), {} fed, {} of a section without power",
        all.len(),
        count(&|wire| wire.links.iter().any(Option::is_none)),
        count(&|wire| wire.fed_by.is_some()),
        wires.sources().len(),
        wires.sources().iter().filter(|source| source.made_up).count(),
        count(&|wire| wire.power.iter().any(Option::is_some)),
        count(&|wire| wire.section.is_some() && wire.power == [None; 2]),
    );
}

fn draw(network: &Network, profile: &RailProfile) {
    let start = Instant::now();
    let mesher = Mesher::new(network, &|_| TextureInfo::default());
    let (mut pieces, mut vertices, mut triangles, mut sleepers, mut broken) = (0, 0, 0, 0, 0);
    for (index, track) in network.tracks().iter().enumerate() {
        for piece in mesher.track(TrackId::from(index), profile, track.middle) {
            pieces += 1;
            vertices += piece.vertices.len();
            triangles += piece.triangles().len() / 3;
            let bad = piece
                .vertices
                .iter()
                .any(|vertex| !vertex.position.is_finite() || !vertex.uv.is_finite());
            broken += u32::from(bad);
        }
        sleepers += mesher.sleepers(TrackId::from(index), track.middle).len();
    }
    println!(
        "  drawn in {:.2} s: {pieces} pieces, {vertices} vertices, {triangles} triangles, {sleepers} sleepers, {broken} pieces broken",
        start.elapsed().as_secs_f64()
    );
}

fn check(files: &Vfs, name: &str) {
    let start = Instant::now();
    let options = Options {
        geometry: false,
        ..Options::default()
    };
    let scenery =
        Scenery::read(files, name, &options, &Diagnostics::default()).expect("the scenery can be read");
    let known = Known::new(&scenery.entries);
    println!("{name}: read in {:.2} s", start.elapsed().as_secs_f64());

    let start = Instant::now();
    let told = Diagnostics::default();
    let mut network = Network::new(&scenery.entries, &known, Settings::default(), &told);
    let seconds = start.elapsed().as_secs_f64();
    let count = |kind: TrackKind| network.tracks().iter().filter(|track| track.kind == kind).count();
    let ends = (0..network.tracks().len()).map(|index| network.state(TrackId::from(index)).links[0]);
    println!(
        "  {} tracks joined in {seconds:.3} s: {} switches, {} crossings, {} turntables, {} sections, {} ends free",
        network.tracks().len(),
        count(TrackKind::Switch),
        count(TrackKind::Cross),
        count(TrackKind::Table),
        network.sections().len(),
        ends.flatten().filter(Option::is_none).count(),
    );
    println!("  {} faults of the tracks", told.list().len());
    for fault in told.list().iter().take(3) {
        println!("    {fault}");
    }

    let start = Instant::now();
    let told = Diagnostics::default();
    let mut wires = Wires::new(&scenery.entries, &told);
    println!(
        "  wires joined in {:.3} s, {} faults",
        start.elapsed().as_secs_f64(),
        told.list().len()
    );
    for fault in told.list().iter().take(3) {
        println!("    {fault}");
    }
    wires_told(&wires);

    let start = Instant::now();
    let (route, whole) = longest_route(&network);
    println!(
        "  the longest route found in {:.2} s: {:.1} km over {} tracks",
        start.elapsed().as_secs_f64(),
        whole / 1000.0,
        route.len()
    );
    assert!(whole > 50.0);
    let start = Instant::now();
    let there = drive(&mut network, &mut wires, &route, whole);
    let saved = network.save();
    let bytes = postcard::to_allocvec(&saved).expect("a state can be written");
    let back = drive(&mut network, &mut wires, &turned(&route), whole);
    let seconds = start.elapsed().as_secs_f64();
    println!("  there: {there:?}\n  back:  {back:?}");
    println!(
        "  {:.0} moves a second; {} tracks changed on the way, {} bytes",
        (there.moves + back.moves) as f64 / seconds,
        saved.tracks.len(),
        bytes.len()
    );
    for trip in [&there, &back] {
        assert_eq!(trip.faults, 0);
        // ends 2 cm apart along each axis are joined
        assert!(trip.gap < 0.04, "a gap of {} m", trip.gap);
        assert!(trip.stretch < 0.5, "a move longer by {} m", trip.stretch);
    }
    let first = &network.tracks()[route[0].track.index()];
    let begun = first.path(route[0].path).end(usize::from(!route[0].forwards));
    assert!((back.end - begun).length() < 0.05, "{} and {begun}", back.end);

    let read = postcard::from_bytes::<State>(&bytes).expect("a state can be read");
    network.restore(&read);
    assert_eq!(network.save(), saved);

    let mut text = String::new();
    let mut file = files
        .open("models/tory/railprofile_default.txt")
        .expect("the profile of the rails");
    file.read_to_string(&mut text).expect("the profile is text");
    let profile = RailProfile::parse(&text).expect("a profile");
    draw(&network, &profile);
}

fn check_all(names: &[&str]) {
    let Some(files) = files() else {
        println!("RSZ_MASZYNA_DIR is not set");
        return;
    };
    for name in names {
        check(&files, name);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_sceneries() {
    check_all(&["mini.scn", "mini_road.scn", "td.scn", "zwierzyniec_sm42.scn"]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_large_scenery() {
    check_all(&["Galicja_poludnie.scn"]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn named() {
    let names = std::env::var("RSZ_SCENERY").unwrap_or_default();
    check_all(
        &names
            .split(',')
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>(),
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn looking_for_a_wire_is_fast() {
    let Some(files) = files() else { return };
    let options = Options {
        geometry: false,
        ..Options::default()
    };
    let read = Scenery::read(&files, "td.scn", &options, &Diagnostics::default());
    let wires = Wires::new(
        &read.expect("the scenery can be read").entries,
        &Diagnostics::default(),
    );
    if wires.wires().is_empty() {
        return;
    }
    let start = Instant::now();
    let mut found = 0;
    for number in 0..100_000_u32 {
        let wire = &wires.wires()[WireId(number % wires.wires().len() as u32).index()];
        let place = Placement {
            position: wire.ends[0] + wire.along * 0.5 - DVec3::Y * 5.0,
            heading: -math::atan2(wire.along.x, wire.along.z) as f32,
            ..Placement::default()
        };
        found += u32::from(wires.touch(&slide(&place), None, false, &still).wire.is_some());
    }
    println!(
        "{found} of 100000 found, {:.2} us each",
        start.elapsed().as_secs_f64() * 10.0
    );
    assert!(found > 90_000);
}
