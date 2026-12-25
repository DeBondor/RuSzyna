// SPDX-License-Identifier: MPL-2.0
use proptest::prelude::*;
use rsz_core::glam::DVec3;
use rsz_scenery::{Buckle, Path, Sleepers, TrackLook, Traction};

use super::*;
use crate::tests::{Layout, at, line};

const FAR: DVec3 = DVec3::new(100_000.0, 50.0, -100_000.0);

fn look(texture: &str, side: &str) -> Option<TrackLook> {
    Some(TrackLook {
        texture: Some(texture.into()),
        texture_length: 4.0,
        side_texture: Some(side.into()),
        height: 0.5,
        width: 1.0,
        slope: 0.75,
    })
}

fn info(texture: &str) -> TextureInfo {
    TextureInfo {
        length: (texture == "ballast").then_some(5.0),
        ..TextureInfo::default()
    }
}

fn mesh(network: &Network, name: &str, origin: DVec3) -> Vec<Piece> {
    let track = network.find(name).unwrap();
    let pieces = Mesher::new(network, &info).track(track, &RailProfile::default(), origin);
    for piece in &pieces {
        let count = piece.vertices.len();
        assert!(
            piece.strip == 0 || count.is_multiple_of(piece.strip),
            "{:?}: {count}",
            piece.part
        );
        assert!(piece.triangles().iter().all(|index| (*index as usize) < count));
        for vertex in &piece.vertices {
            assert!(vertex.position.is_finite() && vertex.uv.is_finite());
            assert!((vertex.normal.length() - 1.0).abs() < 0.01, "{vertex:?}");
        }
    }
    pieces
}

fn of(pieces: &[Piece], part: Part) -> Vec<&Piece> {
    pieces.iter().filter(|piece| piece.part == part).collect()
}

/// The box around the vertices of pieces.
fn extent(pieces: &[&Piece]) -> (Vec3, Vec3) {
    let points = pieces
        .iter()
        .flat_map(|piece| &piece.vertices)
        .map(|vertex| vertex.position);
    points.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), point| {
        (low.min(point), high.max(point))
    })
}

#[test]
fn a_straight_track() {
    let mut layout = Layout::default();
    let track = layout.plain("a", FAR, FAR + at(0.0, 100.0));
    (track.width, track.look) = (1.435, look("rails", "ballast"));
    let network = layout.build();
    let pieces = mesh(&network, "a", FAR);
    let rails = of(&pieces, Part::Rail);
    assert_eq!(rails.len(), 2);
    // the right rail at -x, its head from the gauge outwards, its top as high as the axles are
    let (low, high) = extent(&rails[..1]);
    let top = (network.placement(network.find("a").unwrap(), 0, 50.0).position.y - FAR.y) as f32;
    assert!(
        (high.y - top).abs() < 1e-4 && (low.y - top + 0.18).abs() < 1e-4,
        "{low} {high}"
    );
    assert!((low.x + 0.7175 + 0.111).abs() < 1e-4 && (high.x + 0.7175 - 0.039).abs() < 1e-4);
    assert_eq!((low.z, high.z), (0.0, 100.0));
    assert!(extent(&rails[1..]).0.x > 0.6);
    // the ballast from foot to foot
    let bed = of(&pieces, Part::Ballast);
    let (low, high) = extent(&bed);
    let half = 0.7175 + 1.0 + 0.75;
    assert!((high.x - half).abs() < 1e-4 && (low.x + half).abs() < 1e-4);
    assert!((high.y - low.y - 0.51).abs() < 1e-4);
    // its texture covers 5 m
    let strip = &bed[0].vertices[..bed[0].strip];
    let along = strip[1].position.z - strip[0].position.z;
    assert!((strip[0].uv.y - strip[1].uv.y - along / 5.0).abs() < 1e-5);
    // looked at from above the triangles go round one way
    let area = |[a, b, c]: &[u32; 3]| {
        let [a, b, c] = [a, b, c].map(|index| bed[0].vertices[*index as usize].position);
        (b - a).cross(c - a).y
    };
    let triangles = bed[0].triangles();
    assert_eq!(triangles.len(), bed[0].vertices.len() / bed[0].strip * 8 * 3);
    let (triangles, _) = triangles.as_chunks::<3>();
    assert!(
        triangles
            .iter()
            .all(|three| area(three) * area(&triangles[0]) > 0.0)
    );
}

#[test]
fn a_track_on_a_cant_and_one_which_widens() {
    let mut layout = Layout::default();
    let track = layout.plain("a", at(0.0, 0.0), at(0.0, 60.0));
    (track.width, track.look) = (1.435, look("rails", "ballast"));
    track.paths[0].whole.roll = [0.0, 6.0];
    let track = layout.plain("b", at(0.0, 60.0), at(0.0, 120.0));
    (track.width, track.look) = (1.0, look("rails", "ballast"));
    track.paths[0].whole.roll = [6.0, 0.0];
    let network = layout.build();
    let pieces = mesh(&network, "a", DVec3::ZERO);
    let rails = of(&pieces, Part::Rail);
    // the profile of the end follows that of the start
    assert_eq!(rails[0].strip, 24);
    let tops = |z: f32| {
        [0, 1].map(|rail| {
            let there = rails[rail]
                .vertices
                .iter()
                .filter(|vertex| vertex.position.z == z);
            there.map(|vertex| vertex.position.y).fold(f32::MIN, f32::max)
        })
    };
    let (start, end) = (tops(0.0), tops(60.0));
    assert!(
        (start[0] - start[1]).abs() < 1e-5 && (end[1] - end[0]).abs() > 0.03,
        "{start:?} {end:?}"
    );
    // the gauge of the next track at its end
    let wide = |z: f32| {
        let all = rails
            .iter()
            .flat_map(|rail| &rail.vertices)
            .filter(|vertex| vertex.position.z == z);
        all.map(|vertex| vertex.position.x).fold(f32::MIN, f32::max)
    };
    assert!(
        wide(0.0) > 0.8 && wide(60.0) < 0.65,
        "{} {}",
        wide(0.0),
        wide(60.0)
    );
}

fn switch() -> Layout {
    let mut layout = Layout::default();
    let track = layout.plain("a", at(0.0, -50.0), at(0.0, 0.0));
    (track.width, track.look) = (1.435, look("rails", "ballast"));
    let track = layout.switch("s", at(0.0, 0.0));
    (track.width, track.look) = (1.435, look("rails", "branch"));
    layout
}

#[test]
fn a_switch() {
    let mut network = switch().build();
    let id = network.find("s").unwrap();
    let pieces = mesh(&network, "s", DVec3::ZERO);
    let (blades, rails) = (of(&pieces, Part::Blade), of(&pieces, Part::Rail));
    assert_eq!((blades.len(), rails.len()), (4, 4));
    assert_eq!(blades[2].texture.as_deref(), Some("branch"));
    // the ballast is that of the track before it
    let bed = of(&pieces, Part::Ballast);
    assert_eq!(bed[0].texture.as_deref(), Some("ballast"));
    assert!((extent(&bed).1.x - 3.0 - 2.4675).abs() < 0.05 && (extent(&bed).0.x + 2.4675).abs() < 0.05);
    // at the tips: the blade of the path it is set to lies at the rail, the other one is open by 10 cm and by the delay
    let nearest = |piece: &Piece| {
        let tip = piece.vertices.iter().step_by(2).take(12);
        tip.map(|vertex| vertex.position.x.abs()).fold(f32::MAX, f32::min)
    };
    let heads = |network: &Network| {
        let pieces = Mesher::new(network, &info).blades(id, &RailProfile::default(), DVec3::ZERO);
        [0, 2].map(|piece| nearest(&pieces[piece]))
    };
    let [main, branch] = heads(&network);
    assert!((main - branch - 0.15).abs() < 1e-4, "{main} {branch}");
    let mut effects = Vec::new();
    network.throw(id, 1, 0.1, 0.05, &mut effects);
    network.update(5.0, &mut effects);
    let thrown = heads(&network);
    assert!(
        (thrown[0] - branch).abs() < 1e-4 && (thrown[1] - main).abs() < 1e-4,
        "{thrown:?}"
    );
    // the blade meets the fixed rail behind it
    let end = blades[1].vertices.iter().skip(1).step_by(2).next_back().unwrap();
    let start = rails[0].vertices.iter().step_by(2).nth(11).unwrap();
    assert!(
        (end.position - start.position).length() < 1e-4,
        "{end:?} {start:?}"
    );
}

#[test]
fn a_buckled_track_is_drawn_so() {
    let mut layout = Layout::default();
    let track = layout.plain("a", at(0.0, 0.0), at(0.0, 200.0));
    (track.width, track.look) = (1.435, look("rails", "ballast"));
    let straight = extent(&of(&mesh(&layout.build(), "a", DVec3::ZERO), Part::Rail));
    let track = layout.plain("b", at(0.0, 200.0), at(0.0, 400.0));
    (track.width, track.look) = (1.435, look("rails", "ballast"));
    track.buckle = Some(Buckle {
        amplitude: 400.0,
        ..crate::buckle::natural(false)
    });
    let network = layout.build();
    let pieces = mesh(&network, "b", DVec3::ZERO);
    let (low, high) = extent(&of(&pieces, Part::Rail));
    assert!(high.x - low.x > straight.1.x - straight.0.x + 0.3, "{low} {high}");
    // the foot of the ballast stays
    let foot = |piece: &Piece| {
        piece
            .vertices
            .iter()
            .map(|vertex| vertex.position.x)
            .fold(f32::MIN, f32::max)
    };
    assert!((foot(of(&pieces, Part::Ballast)[0]) - 2.4675).abs() < 1e-3);
}

#[test]
fn a_road_and_a_river() {
    let mut layout = Layout::default();
    let road = layout.track("road", TrackKind::Plain, vec![line(at(0.0, 0.0), at(0.0, 100.0))]);
    (road.way, road.width, road.look) = (Way::Road, 6.0, look("asphalt", "grass"));
    let kerb = layout.track(
        "kerb",
        TrackKind::Plain,
        vec![line(at(50.0, 0.0), at(50.0, 100.0))],
    );
    (kerb.way, kerb.width, kerb.look) = (Way::Road, 6.0, look("asphalt", "paving"));
    if let Some(look) = &mut kerb.look {
        (look.height, look.width) = (-0.15, 0.0);
    }
    let river = layout.track(
        "river",
        TrackKind::Plain,
        vec![line(at(90.0, 0.0), at(90.0, 100.0))],
    );
    (river.way, river.width, river.look) = (Way::Water, 10.0, look("water", "bank"));
    let network = layout.build();
    let pieces = mesh(&network, "road", DVec3::ZERO);
    let (low, high) = extent(&of(&pieces, Part::Surface));
    assert_eq!(
        (low, high),
        (Vec3::new(-3.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 100.0))
    );
    let (low, high) = extent(&of(&pieces, Part::Side));
    assert_eq!((low.x, high.x, low.y), (-4.75, 4.75, -0.5));
    // a pavement on the right only, 15 cm over the road
    let pieces = mesh(&network, "kerb", at(50.0, 0.0));
    let sides = of(&pieces, Part::Side);
    assert_eq!(sides.len(), 1);
    let (low, high) = extent(&sides);
    assert!((low.x + 3.75).abs() < 1e-5 && (high - Vec3::new(-3.0, 0.15, 100.0)).length() < 1e-5);
    assert_eq!(of(&mesh(&network, "river", DVec3::ZERO), Part::Side).len(), 2);
    // nothing of what can't be seen
    layout.plain("hidden", at(0.0, 0.0), at(0.0, 10.0));
    assert!(mesh(&layout.build(), "hidden", DVec3::ZERO).is_empty());
}

#[test]
fn a_crossing() {
    let cross = |second: Path| {
        let mut layout = Layout::default();
        let first = line(at(0.0, -15.0), at(0.0, 15.0));
        let road = layout.track("cross", TrackKind::Cross, vec![first, second]);
        (road.way, road.width, road.look) = (Way::Road, 6.0, look("asphalt", "grass"));
        mesh(&layout.build(), "cross", DVec3::ZERO)
    };
    for (pieces, sides) in [
        (cross(line(at(-15.0, 0.0), at(15.0, 0.0))), 4),
        (cross(line(at(0.0, -15.0), at(15.0, 0.0))), 3),
    ] {
        assert_eq!(of(&pieces, Part::Side).len(), sides);
        let surface = of(&pieces, Part::Surface);
        let fan = &surface[0].vertices;
        assert_eq!((surface[0].strip, fan[0].uv), (0, Vec2::splat(0.5)));
        assert!(fan[0].position.length() < 1e-6);
        // round and closed
        assert_eq!(fan[1], fan[fan.len() - 1]);
        let (low, high) = extent(&surface);
        assert!(high.z - low.z >= 30.0 - 1e-3 && high.x >= 3.0, "{low} {high}");
    }
}

#[test]
fn the_ballast_of_a_neighbour() {
    // tracks round in a ring with a switch and no ballast anywhere
    let mut layout = switch();
    for track in &mut layout.entries {
        if let rsz_scenery::Item::Track(track) = &mut track.item
            && let Some(look) = &mut track.look
        {
            look.side_texture = None;
        }
    }
    layout.plain("round", at(0.0, 30.0), at(0.0, -50.0));
    let network = layout.build();
    let mesher = Mesher::new(&network, &info);
    assert!((0..3).all(|index| mesher.ballast(TrackId(index)).is_none()));
}

#[test]
fn sleepers_along_a_track() {
    let mut layout = Layout::default();
    let track = layout.plain("a", at(0.0, 0.0), at(6.0, 8.0));
    track.sleepers = Some(Sleepers {
        spacing: 0.6,
        model: "sleeper".into(),
        skin: None,
        offset: Vec3::new(0.0, 0.0, -0.2),
        trackbed_height: 0.0,
    });
    let network = layout.build();
    let mesher = Mesher::new(&network, &info);
    let places = mesher.sleepers(TrackId(0), DVec3::ZERO);
    assert_eq!(places.len(), 17);
    let first = places[0];
    assert!(
        first.w_axis.x > 0.17 && (first.w_axis.y + 0.2 - 0.18).abs() < 0.01,
        "{first}"
    );
    assert!((first.z_axis.truncate() - Vec3::new(0.6, 0.0, 0.8)).length() < 1e-5);
    assert!((first.determinant() - 1.0).abs() < 1e-4);
    assert!(mesher.sleepers(TrackId(9), DVec3::ZERO).is_empty());
}

#[test]
fn the_lines_of_a_wire() {
    let mut span = Traction {
        contact: [at(0.0, 0.0), at(0.0, 60.0)],
        messenger: [DVec3::new(0.0, 1.7, 0.0), DVec3::new(0.0, 1.7, 60.0)],
        sag: 1.0,
        sections: 6,
        wires: 1,
        wire_offset: 0.1,
        ..Traction::default()
    };
    let mut lines = |wires| {
        span.wires = wires;
        wire_lines(&span, DVec3::ZERO)
    };
    assert_eq!(lines(1).len(), 1);
    // the contact wire, six pieces of the messenger and five droppers
    let two = lines(2);
    assert_eq!(two.len(), 12);
    let lowest = two[1..7].iter().map(|line| line[1].y).fold(f32::MAX, f32::min);
    assert!((lowest - 0.7).abs() < 1e-6 && two[0][0] == Vec3::ZERO);
    let three = lines(3);
    assert_eq!((three.len(), three[0][0].x, three[7][0].x), (13, -0.1, 0.1));
    // four: two pieces less of the first messenger, six of the second one, and two short droppers
    assert_eq!(lines(4).len(), 1 + 4 + 1 + 6 + 5 + 2);
    span.contact = [DVec3::ZERO; 2];
    span.sections = 0;
    assert!(
        wire_lines(&span, DVec3::ZERO)
            .iter()
            .flatten()
            .all(|point| point.is_finite())
    );
}

#[test]
fn a_profile_from_a_file() {
    let text =
        "// a comment, 1 2 3\n{ {{ 0.1, -0.2f}, {1, 0}, {0.5}}, /* 7 8\n9 */ {{0.0,0.0},{0,1},{x}} }; 12";
    let profile = RailProfile::parse(text).unwrap();
    assert_eq!(profile.rail, [Vertex::new(0.1, -0.2, Vec3::X, 0.5)]);
    assert_eq!(profile.blade, [Vertex::new(0.0, 0.0, Vec3::Y, 0.0)]);
    assert_eq!(profile.height(), 0.2);
    assert_eq!(RailProfile::default().height(), 0.18);
    assert!(RailProfile::parse("1 2 3 4 5 6").is_none() && RailProfile::parse("/* 1 2 3").is_none());
}

proptest! {
    #[test]
    fn any_text_is_read(text in "[-0-9.,{}/* \n;a-f]{0,200}") {
        if let Some(profile) = RailProfile::parse(&text) {
            prop_assert_eq!(profile.rail.len(), profile.blade.len());
            prop_assert!(!profile.rail.is_empty());
        }
    }
}
