// SPDX-License-Identifier: MPL-2.0
//! The look of the track, on layouts by the measures of real ones and on the sceneries of an installation:
//! `cargo test --release -p rsz-track --test look -- --ignored --nocapture --test-threads 1`. `RSZ_SCENERY` names another scenery.

#[path = "../examples/track-look/src/scenes.rs"]
mod scenes;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rsz_core::TrackId;
use rsz_core::glam::{DVec2, DVec3};
use rsz_scenery::{Scenery, TrackKind};
use rsz_text::Diagnostics;
use rsz_track::look::{
    Chunk, ChunkId, Crossings, Level, Look, Mesh, Options, Ranges, Shape, SleeperKind, Sleepers, Stream,
    Surface, Wear,
};
use rsz_track::mesh::TextureInfo;
use rsz_track::{Network, NoNames, Settings};
use rsz_vfs::{Layer, LayerSource, Vfs};
use scenes::Scene;

fn info(_: &str) -> TextureInfo {
    TextureInfo::default()
}

fn look(scene: &Scene, options: Options) -> (Network, Look) {
    let network = scene.network();
    let look = Look::new(&network, &scene.entries, &info, options);
    (network, look)
}

fn all(look: &Look, level: Level) -> Vec<Chunk> {
    (0..look.chunks().len())
        .map(|i| look.build(ChunkId(i as u32), level))
        .collect()
}

fn every_scene() -> Vec<(&'static str, Scene)> {
    vec![
        ("straight", scenes::straight()),
        ("curve", scenes::curve()),
        ("switch", scenes::switch()),
        ("movable", scenes::movable()),
        ("crossover", scenes::crossover()),
        ("slip", scenes::double_slip()),
        ("diamond", scenes::crossing(6.34)),
        ("ninth", scenes::crossing(9.0)),
        ("middle", scenes::crossing(35.0)),
        ("wide", scenes::crossing(75.0)),
        ("square", scenes::crossing(90.0)),
    ]
}

/// Whether the corners are sound and the faces look the way their light says.
fn check_mesh(mesh: &Mesh, what: &str) {
    assert!(mesh.indices.len().is_multiple_of(3));
    let mut wrong = 0;
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|i| mesh.vertices[i as usize]);
        for corner in [a, b, c] {
            assert!(
                corner.position.is_finite() && corner.uv.is_finite(),
                "{what}: {corner:?}"
            );
            assert!((corner.normal.length() - 1.0).abs() < 0.01, "{what}: {corner:?}");
        }
        let face = (b.position - a.position).cross(c.position - a.position);
        // slivers of planed heads may look anywhere
        if face.length() > 2e-5
            && face
                .normalize()
                .dot((a.normal + b.normal + c.normal).normalize_or_zero())
                < -0.3
        {
            wrong += 1;
        }
    }
    let count = mesh.triangles();
    assert!(
        wrong * 100 <= count,
        "{what}: {wrong} of {count} triangles look the wrong way"
    );
}

#[test]
fn everything_is_sound_at_every_level() {
    for (name, scene) in every_scene() {
        let (network, look) = look(&scene, Options::default());
        let mut last = usize::MAX;
        for level in Level::ALL {
            let chunks = all(&look, level);
            let mut triangles = 0;
            for chunk in &chunks {
                for (surface, mesh) in &chunk.batches {
                    check_mesh(mesh, &format!("{name} {surface:?} {level:?}"));
                }
                for bed in &chunk.ballast {
                    check_mesh(&bed.mesh, &format!("{name} ballast {level:?}"));
                }
                for at in chunk.places.iter().flat_map(|places| &places.at) {
                    assert!(at.is_finite() && at.determinant() > 0.0, "{name}: {at}");
                }
                for switch in &chunk.switches {
                    let mesh = look.moving(*switch, &network.blades(*switch), level, chunk.origin);
                    assert!(mesh.triangles() > 20);
                    check_mesh(&mesh, &format!("{name} blades {level:?}"));
                }
                triangles += chunk.triangles(level);
            }
            assert!(
                triangles > 100 && triangles < last,
                "{name} {level:?}: {triangles} after {last}"
            );
            last = triangles;
        }
    }
}

/// The triangles of steel in the world, without fastenings.
fn steel(look: &Look, network: &Network, moving: bool) -> Vec<[DVec3; 3]> {
    let mut result = Vec::new();
    let mut add = |mesh: &Mesh, origin: DVec3| {
        for triangle in mesh.indices.as_chunks::<3>().0 {
            result.push(triangle.map(|i| origin + mesh.vertices[i as usize].position.as_dvec3()));
        }
    };
    for chunk in all(look, Level::Near) {
        for (surface, mesh) in &chunk.batches {
            if *surface == Surface::Steel {
                add(mesh, chunk.origin);
            }
        }
        for switch in chunk.switches.iter().filter(|_| moving) {
            add(
                &look.moving(*switch, &network.blades(*switch), Level::Near, chunk.origin),
                chunk.origin,
            );
        }
    }
    result
}

/// Whether a flange 26 mm thick, whose tread is at the top of the rail, meets steel as it goes along a path. It runs `play` in from the
/// gauge face, 5 to 25 mm deep. Returns where along the path it does.
fn flange_meets(
    network: &Network,
    triangles: &[[DVec3; 3]],
    track: TrackId,
    path: u8,
    side: f64,
) -> Vec<f64> {
    let owner = &network.tracks()[track.index()];
    let segment = owner.path(path);
    let half = 0.5 * f64::from(owner.width);
    let mut found = Vec::new();
    let steps = (segment.length() / 0.05) as usize;
    let near: Vec<&[DVec3; 3]> = {
        let (low, high) = segment.bounds();
        let within =
            |p: &DVec3| p.x > low.x - 2.0 && p.x < high.x + 2.0 && p.z > low.z - 2.0 && p.z < high.z + 2.0;
        triangles
            .iter()
            .filter(|triangle| triangle.iter().any(within))
            .collect()
    };
    for step in 1..steps {
        let distance = segment.length() * step as f64 / steps as f64;
        let (point, across) = segment.plan_frame(distance);
        let out = DVec2::new(across.x, across.z) * side;
        // the rails lie on the cant
        let point = point - DVec3::Y * (side * half * f64::from(segment.roll_at(distance)).sin());
        // the middle of the flange: the wheels stand in the middle of the gauge, with a play of 5 mm on each side
        let middle = DVec2::new(point.x, point.z)
            + out * (half - 0.005 - 0.013) * f64::from(segment.roll_at(distance)).cos();
        let hit = near.iter().any(|triangle| {
            let [a, b, c] = triangle.map(|p| DVec2::new(p.x - middle.x, p.z - middle.y));
            // some of it as low as the flange goes, seen from above, and within the thickness of it
            let low = triangle
                .iter()
                .map(|p| p.y - point.y)
                .fold(f64::INFINITY, f64::min);
            let high = triangle
                .iter()
                .map(|p| p.y - point.y)
                .fold(f64::NEG_INFINITY, f64::max);
            high > -0.024 && low < -0.006 && crosses(a, b, c, triangle.map(|p| p.y - point.y), out)
        });
        if hit {
            found.push(distance);
        }
    }
    found
}

/// Whether the line across, 24 mm long about the origin, 6 to 24 mm under the top, passes through a triangle.
fn crosses(a: DVec2, b: DVec2, c: DVec2, heights: [f64; 3], out: DVec2) -> bool {
    let along = out.perp();
    let points = [a, b, c].map(|p| DVec2::new(p.dot(out), p.dot(along)));
    // where the edges cross the line: how far out and how high
    let mut meets = Vec::new();
    for (i, j) in [(0, 1), (1, 2), (2, 0)] {
        let (p, q) = (points[i], points[j]);
        if (p.y < 0.0) != (q.y < 0.0) {
            let t = p.y / (p.y - q.y);
            meets.push((p.x + (q.x - p.x) * t, heights[i] + (heights[j] - heights[i]) * t));
        }
    }
    let [(x0, y0), (x1, y1)] = meets[..] else {
        return false;
    };
    // the part of the cut within the flange
    let mut range = (0.0_f64, 1.0_f64);
    for (from, to, low, high) in [(x0, x1, -0.012, 0.012), (y0, y1, -0.024, -0.006)] {
        if (to - from).abs() < 1e-9 {
            if from < low || from > high {
                return false;
            }
            continue;
        }
        let (s, t) = ((low - from) / (to - from), (high - from) / (to - from));
        range = (range.0.max(s.min(t)), range.1.min(s.max(t)));
    }
    range.0 < range.1
}

#[test]
fn wheels_pass_over_every_crossing() {
    for (name, scene) in every_scene() {
        let (mut network, look) = look(&scene, Options::default());
        let switches: Vec<TrackId> = (0..network.tracks().len())
            .map(TrackId::from)
            .filter(|id| network.tracks()[id.index()].kind == TrackKind::Switch)
            .collect();
        for set in 0..if switches.is_empty() { 1 } else { 2 } {
            for switch in &switches {
                network.throw(*switch, set, 0.0, -1.0, &mut Vec::new());
            }
            for _ in 0..1000 {
                network.update(0.01, &mut Vec::new());
            }
            let triangles = steel(&look, &network, true);
            for (index, track) in network.tracks().iter().enumerate() {
                let path = if track.kind == TrackKind::Switch {
                    set as u8
                } else {
                    0
                };
                for side in [-1.0, 1.0] {
                    let met = flange_meets(&network, &triangles, TrackId::from(index), path, side);
                    let name = format!(
                        "{name}, {} set to {set}, side {side}",
                        track.name.as_deref().unwrap_or("")
                    );
                    assert!(met.is_empty(), "{name}: the flange meets steel at {met:?}");
                }
            }
        }
    }
}

#[test]
fn without_cuts_the_flanges_would_meet_the_rails() {
    // so that the test above is known to find something
    let whole = Options {
        crossings: Crossings::Whole,
        ..Options::default()
    };
    let scene = scenes::crossing(9.0);
    let (network, look) = look(&scene, whole);
    let triangles = steel(&look, &network, true);
    assert!(!flange_meets(&network, &triangles, TrackId(0), 0, 1.0).is_empty());
}

#[test]
fn a_rail_lies_under_the_wheels() {
    // the tread of a wheel, 70 mm out from the gauge face at most, finds a rail nearly everywhere: only the throats of the frogs gape
    for (name, scene) in every_scene() {
        let (network, look) = look(&scene, Options::default());
        let triangles = steel(&look, &network, true);
        for track in network.tracks() {
            let segment = track.path(0);
            let steps = (segment.length() / 0.05) as usize;
            for side in [-1.0, 1.0] {
                let mut bare = 0.0_f64;
                let mut longest = 0.0_f64;
                for step in 1..steps {
                    let distance = segment.length() * step as f64 / steps as f64;
                    let (point, across) = segment.plan_frame(distance);
                    let (sin, cos) = f64::from(segment.roll_at(distance)).sin_cos();
                    let across = across * cos - DVec3::Y * sin;
                    let carried = (0..10).any(|i| {
                        let out = 0.5 * f64::from(track.width) + 0.004 + 0.0095 * f64::from(i);
                        let at = point + across * (side * out);
                        triangles.iter().any(|triangle| holds(triangle, at, 0.004))
                    });
                    bare = if carried { 0.0 } else { bare + 0.05 };
                    longest = longest.max(bare);
                }
                let name = format!("{name}, {}, side {side}", track.name.as_deref().unwrap_or(""));
                assert!(longest < 0.25, "{name}: {longest} m without a rail");
            }
        }
    }
}

/// Whether a triangle covers a point seen from above, at its height.
fn holds(triangle: &[DVec3; 3], at: DVec3, within: f64) -> bool {
    let [a, b, c] = triangle.map(|p| DVec2::new(p.x - at.x, p.z - at.z));
    if a.min(b).min(c).cmpgt(DVec2::ZERO).any() || a.max(b).max(c).cmplt(DVec2::ZERO).any() {
        return false;
    }
    let (ab, bc, ca) = (a.perp_dot(b), b.perp_dot(c), c.perp_dot(a));
    let area = ab + bc + ca;
    let inside = (ab >= 0.0 && bc >= 0.0 && ca >= 0.0) || (ab <= 0.0 && bc <= 0.0 && ca <= 0.0);
    inside
        && area.abs() > 1e-12
        && ((bc * triangle[0].y + ca * triangle[1].y + ab * triangle[2].y) / area - at.y).abs() < within
}

fn places(chunks: &[Chunk], shape: impl Fn(Shape) -> bool) -> Vec<(DVec3, f64)> {
    let mut found = Vec::new();
    for chunk in chunks {
        for places in chunk.places.iter().filter(|places| shape(places.shape)) {
            for at in &places.at {
                found.push((
                    chunk.origin + at.w_axis.truncate().as_dvec3(),
                    f64::from(at.x_axis.truncate().length()),
                ));
            }
        }
    }
    found
}

#[test]
fn sleepers_go_by_the_ballast_and_keep_their_pitch() {
    let scene = scenes::straight();
    let (_, look) = look(&scene, Options::default());
    let chunks = all(&look, Level::Near);
    for (kind, from, to) in [
        (SleeperKind::Concrete, 0.0, 60.0),
        (SleeperKind::Timber, 60.0, 120.0),
    ] {
        let mut at: Vec<f64> = places(&chunks, |shape| shape == Shape::Sleeper(kind))
            .into_iter()
            .filter(|(at, length)| {
                assert!((length - 2.6).abs() < 0.02, "{length}");
                at.x.abs() < 0.1
            })
            .map(|(at, _)| at.z)
            .collect();
        at.sort_by(f64::total_cmp);
        assert_eq!(at.len(), 100, "{kind:?}");
        assert!(at.iter().all(|z| *z > from && *z < to));
        assert!(at.windows(2).all(|pair| (pair[1] - pair[0] - 0.6).abs() < 1e-3));
    }
    // two rails with two clips each on every one
    let clips = places(&chunks, |shape| shape == Shape::ElasticClip).len();
    let concrete = places(&chunks, |shape| shape == Shape::Sleeper(SleeperKind::Concrete)).len();
    assert!(clips == 4 * concrete && concrete >= 100);
    // the joints of rails of 25 m: at 25 and 50, both rails, on three tracks of 60, 60 and 120 m
    assert_eq!(
        places(&chunks, |shape| shape == Shape::Fishplates).len(),
        2 * (2 + 2 + 4)
    );
    // nothing of it far away
    assert!(all(&look, Level::Far).iter().all(|chunk| chunk.places.is_empty()));
}

#[test]
fn timbers_carry_all_the_rails_of_a_switch() {
    for (scene_name, scene) in every_scene() {
        let (network, look) = look(&scene, Options::default());
        let chunks = all(&look, Level::Middle);
        let mut beams = Vec::new();
        for chunk in &chunks {
            for places in &chunk.places {
                for at in &places.at {
                    let axis = at.x_axis.truncate().as_dvec3();
                    beams.push((chunk.origin + at.w_axis.truncate().as_dvec3(), axis));
                }
            }
        }
        assert!(beams.iter().all(|(_, axis)| axis.length() < 8.6), "{scene_name}");
        // where two tracks lie square to each other, each on its own beams, some are left out where they would meet
        let most = if ["wide", "square"].contains(&scene_name) {
            1.4
        } else {
            0.66
        };
        for track in network.tracks() {
            for path in &track.paths {
                for side in [-0.5, 0.5] {
                    let steps = (path.length() / 0.05) as usize;
                    let mut last = 0.0;
                    for step in 0..=steps {
                        let distance = path.length() * step as f64 / steps as f64;
                        let (point, across) = path.plan_frame(distance);
                        let rail = point + across * (side * f64::from(track.width));
                        let on = beams.iter().any(|(middle, axis)| {
                            let (offset, half) = (rail - middle, 0.5 * axis.length());
                            let along = axis.normalize();
                            let out = offset - along * offset.dot(along);
                            offset.dot(along).abs() <= half && out.x.hypot(out.z) <= 0.13
                        });
                        if on {
                            last = distance;
                        }
                        let name = track.name.as_deref().unwrap_or("");
                        assert!(
                            distance - last < most,
                            "{scene_name}: {name} without a beam at {distance:.2} m"
                        );
                    }
                }
            }
        }
        // and none over another
        for (i, (middle, axis)) in beams.iter().enumerate() {
            for (other, their_axis) in &beams[i + 1..] {
                if middle.distance(*other) < 0.2 {
                    panic!("{scene_name}: two beams at {middle} and {other}, {axis} and {their_axis}");
                }
            }
        }
    }
}

#[test]
fn blades_close_on_their_stock_rails() {
    let scene = scenes::switch();
    let (mut network, look) = look(&scene, Options::default());
    let points = network.find("points").unwrap();
    // how near steel comes to the inside of the gauge face of a rail of the main path half a metre behind the tips
    let gap = |network: &Network, side: f64| {
        let mesh = look.moving(points, &network.blades(points), Level::Near, DVec3::ZERO);
        let segment = network.tracks()[points.index()].path(0);
        let (point, across) = segment.plan_frame(1.5);
        let mut nearest = f64::INFINITY;
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|i| mesh.vertices[i as usize].position.as_dvec3());
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if (p.z < point.z) != (q.z < point.z) {
                    let at = p.lerp(q, (point.z - p.z) / (q.z - p.z));
                    let inward = 0.7175 - (at - point).dot(across) * side;
                    if inward > -0.02 && inward < 0.4 {
                        nearest = nearest.min(inward);
                    }
                }
            }
        }
        nearest
    };

    let main = [gap(&network, -1.0), gap(&network, 1.0)];
    network.throw(points, 1, 0.0, -1.0, &mut Vec::new());
    for _ in 0..1000 {
        network.update(0.01, &mut Vec::new());
    }
    let branch = [gap(&network, -1.0), gap(&network, 1.0)];
    // one lies at its rail and the other is open by more than 10 cm, and they change places
    for (closed, open) in [
        (main[0].min(main[1]), main[0].max(main[1])),
        (branch[0].min(branch[1]), branch[0].max(branch[1])),
    ] {
        assert!(closed < 0.012 && open > 0.1 && open < 0.18, "{main:?} {branch:?}");
    }
    assert!(
        (main[0] < main[1]) != (branch[0] < branch[1]),
        "{main:?} {branch:?}"
    );
}

#[test]
fn chunks_are_the_same_whoever_builds_them() {
    let scene = scenes::double_slip();
    let (_, one) = look(&scene, Options::default());
    let (_, other) = look(&scene, Options::default());
    let count = one.chunks().len();
    let next = AtomicUsize::new(0);
    let built: Vec<(usize, Chunk)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= count {
                            return mine;
                        }
                        mine.push((i, one.build(ChunkId(i as u32), Level::Near)));
                    }
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    for (i, chunk) in built {
        assert!(chunk == other.build(ChunkId(i as u32), Level::Near), "chunk {i}");
    }
    assert_eq!(one.build(ChunkId(u32::MAX), Level::Near), Chunk::default());
}

#[test]
fn the_budget_is_kept_and_the_nearest_come_first() {
    let mut scene = Scene::new("tpb-stone");
    let mut pen = scenes::Pen::new(0.0, 0.0, 0.0);
    for i in 0..30 {
        scene.plain(&format!("t{i}"), pen.straight(100.0));
    }
    let (_, look) = look(&scene, Options::default());
    let run = |budget: usize| {
        let mut stream = Stream::new(Ranges::default(), budget);
        // a few rounds, until the sizes are known
        for _ in 0..6 {
            let plan = stream.plan(&look, DVec3::new(2.0, 2.0, 1000.0));
            for (chunk, level) in plan.build {
                stream.built(chunk, level, look.build(chunk, level).bytes());
            }
            plan.drop.into_iter().for_each(|chunk| stream.dropped(chunk));
        }
        assert!(stream.bytes() <= budget, "{} of {budget}", stream.bytes());
        stream
    };
    let wide = run(1 << 30);
    let at = |z: f64| {
        let far = |id: &usize| look.chunks()[*id].centre.distance(DVec3::new(0.0, 0.0, z));
        let nearest = (0..look.chunks().len())
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .unwrap();
        ChunkId(nearest as u32)
    };
    assert_eq!(wide.level(at(1000.0)), Some(Level::Near));
    assert_eq!(wide.level(at(1250.0)), Some(Level::Middle));
    assert_eq!(wide.level(at(2000.0)), Some(Level::Far));
    assert_eq!(wide.level(at(2990.0)), None);
    let narrow = run(wide.bytes() / 3);
    assert!(narrow.level(at(1000.0)).is_some() && narrow.bytes() < wide.bytes());
    // the camera goes away: what was there is dropped
    let plan = narrow.plan(&look, DVec3::new(0.0, 0.0, 1e5));
    assert!(plan.build.is_empty() && !plan.drop.is_empty());
}

#[test]
fn wear_shows_on_the_head_and_options_are_followed() {
    let scene = scenes::curve();
    let brightest = |wear: Wear| {
        let options = Options {
            wear: Some(wear),
            sleepers: Sleepers::None,
            ballast: false,
            ..Options::default()
        };
        let (_, look) = look(&scene, options);
        let chunks = all(&look, Level::Near);
        assert!(chunks.iter().all(|chunk| chunk.ballast.is_empty()
            && places(std::slice::from_ref(chunk), |s| s != Shape::Fishplates).is_empty()));
        let tops = chunks
            .iter()
            .flat_map(|chunk| &chunk.batches)
            .flat_map(|(_, mesh)| &mesh.vertices);
        tops.map(|vertex| vertex.uv.x).fold(0.0, f32::max)
    };
    assert!(brightest(Wear::default()) > 0.8);
    assert!(brightest(Wear::FORGOTTEN) < 0.6);
}

// what follows runs on an installation

fn files() -> Option<Vfs> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

fn megabytes(bytes: usize) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// Builds chunks on some threads, and gives what they come to: triangles and bytes, the longest one, and the time.
fn build_all(look: &Look, chunks: &[ChunkId], level: Level, threads: usize) -> (usize, usize, f64, f64) {
    let next = AtomicUsize::new(0);
    let start = Instant::now();
    let parts: Vec<(usize, usize, f64)> = std::thread::scope(|scope| {
        let work = || {
            let mut sum = (0, 0, 0.0_f64);
            while let Some(chunk) = chunks.get(next.fetch_add(1, Ordering::Relaxed)) {
                let start = Instant::now();
                let built = look.build(*chunk, level);
                sum.0 += built.triangles(level);
                sum.1 += built.bytes();
                sum.2 = sum.2.max(start.elapsed().as_secs_f64());
            }
            sum
        };
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        threads
            .into_iter()
            .map(|thread| thread.join().expect("a thread which builds"))
            .collect()
    });
    let time = start.elapsed().as_secs_f64();
    let sum = parts
        .iter()
        .fold((0, 0, 0.0_f64), |a, b| (a.0 + b.0, a.1 + b.1, a.2.max(b.2)));
    (sum.0, sum.1, sum.2, time)
}

fn switches_about(network: &Network, place: DVec3) -> usize {
    (network.tracks().iter())
        .filter(|track| track.kind == TrackKind::Switch && track.look.is_some())
        .filter(|track| track.middle.distance(place) < 600.0)
        .count()
}

/// The switch with the most others within 600 m.
fn station(network: &Network) -> Option<DVec3> {
    (network.tracks().iter())
        .filter(|track| track.kind == TrackKind::Switch && track.look.is_some())
        .map(|track| track.middle)
        .max_by_key(|place| switches_about(network, *place))
}

fn measure(files: &Vfs, name: &str) {
    let read = Scenery::read(
        files,
        name,
        &rsz_scenery::Options::default(),
        &Diagnostics::default(),
    );
    let entries = read.expect("the scenery can be read").entries;
    let network = Network::new(&entries, &NoNames, Settings::default(), &Diagnostics::default());
    let start = Instant::now();
    let look = Look::new(&network, &entries, &info, Options::default());
    println!("{name}: ready in {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    drop(entries);
    // the station: the place with the most switches within 600 m
    let switches: Vec<DVec3> = (network.tracks().iter())
        .filter(|track| track.kind == TrackKind::Switch && track.look.is_some())
        .map(|track| track.middle)
        .collect();
    let around = |place: &DVec3| {
        switches
            .iter()
            .filter(|other| other.distance(*place) < 600.0)
            .count()
    };
    let Some(station) = switches.iter().max_by_key(|place| around(place)).copied() else {
        println!("no switches");
        return;
    };
    let near: Vec<ChunkId> = (look.chunks().iter().enumerate())
        .filter(|(_, chunk)| chunk.centre.distance(station) < 600.0)
        .map(|(index, _)| ChunkId(index as u32))
        .collect();
    let length: f64 = near.iter().map(|id| look.chunks()[id.0 as usize].length).sum();
    println!(
        "station at {station:.0}: {} switches, {:.1} km of track, {} chunks",
        switches_about(&network, station),
        length / 1000.0,
        near.len()
    );
    // the first time everything is worked out, the second time only the meshes are made
    for (level, threads) in [
        (Level::Near, 4),
        (Level::Near, 4),
        (Level::Near, 1),
        (Level::Middle, 4),
        (Level::Far, 4),
    ] {
        let (triangles, bytes, longest, time) = build_all(&look, &near, level, threads);
        println!(
            "  {level:?} on {threads} threads: {:.2} M triangles, {:.1} MB, {:.2} s, the longest chunk {:.0} ms",
            triangles as f64 / 1e6,
            megabytes(bytes),
            time,
            longest * 1e3
        );
    }
    // as a player standing there has it
    let mut stream = Stream::new(Ranges::default(), 512 << 20);
    let plan = stream.plan(&look, station);
    let mut triangles = 0;
    let mut levels: HashMap<Level, usize> = HashMap::new();
    let start = Instant::now();
    for (chunk, level) in &plan.build {
        let built = look.build(*chunk, *level);
        triangles += built.triangles(*level);
        *levels.entry(*level).or_default() += 1;
        stream.built(*chunk, *level, built.bytes());
    }
    println!(
        "  by the ranges: {levels:?}, {:.2} M triangles, {:.1} MB, {:.2} s on one thread",
        triangles as f64 / 1e6,
        megabytes(stream.bytes()),
        start.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_large_station() {
    let Some(files) = files() else { return };
    let name = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "zwierzyniec_sm42.scn".to_owned());
    measure(&files, &name);
}

/// Goes over the rails of the largest station with a flange, each switch set both ways, and tells where it meets steel.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn wheels_in_a_large_station() {
    let Some(files) = files() else { return };
    let name = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "zwierzyniec_sm42.scn".to_owned());
    let read = Scenery::read(
        &files,
        &name,
        &rsz_scenery::Options::default(),
        &Diagnostics::default(),
    );
    let entries = read.expect("the scenery can be read").entries;
    let mut network = Network::new(&entries, &NoNames, Settings::default(), &Diagnostics::default());
    let options = Options {
        sleepers: Sleepers::None,
        ballast: false,
        ..Options::default()
    };
    let look = Look::new(&network, &entries, &info, options);
    let Some(station) = station(&network) else { return };
    let reach = 400.0;
    let near: Vec<ChunkId> = (look.chunks().iter().enumerate())
        .filter(|(_, chunk)| chunk.centre.distance(station) < reach + 200.0)
        .map(|(index, _)| ChunkId(index as u32))
        .collect();
    let (mut paths, mut length, mut told) = (0, 0.0, Vec::new());
    let mut open = std::collections::HashSet::new();
    for set in 0..2 {
        let switches: Vec<TrackId> = (0..network.tracks().len())
            .map(TrackId::from)
            .filter(|id| network.tracks()[id.index()].kind == TrackKind::Switch)
            .collect();
        for switch in switches {
            network.throw(switch, set, 0.0, -1.0, &mut Vec::new());
        }
        for _ in 0..1000 {
            network.update(0.01, &mut Vec::new());
        }
        let mut triangles = Vec::new();
        for id in &near {
            let chunk = look.build(*id, Level::Near);
            let mut add = |mesh: &Mesh| {
                for triangle in mesh.indices.as_chunks::<3>().0 {
                    triangles
                        .push(triangle.map(|i| chunk.origin + mesh.vertices[i as usize].position.as_dvec3()));
                }
            };
            chunk.batches.iter().for_each(|(_, mesh)| add(mesh));
            for switch in &chunk.switches {
                add(&look.moving(*switch, &network.blades(*switch), Level::Near, chunk.origin));
            }
        }
        let wanted: Vec<usize> = (0..network.tracks().len())
            .filter(|index| {
                let track = &network.tracks()[*index];
                track.middle.distance(station) < reach
                    && track.look.as_ref().is_some_and(|look| look.texture.is_some())
                    && track.way == rsz_scenery::Way::Rail
                    && matches!(track.kind, TrackKind::Switch | TrackKind::Plain)
            })
            .collect();
        let next = AtomicUsize::new(0);
        let found: Vec<(usize, f64, Vec<f64>)> = std::thread::scope(|scope| {
            let work = || {
                let mut mine = Vec::new();
                while let Some(index) = wanted.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let track = &network.tracks()[*index];
                    let path = if track.kind == TrackKind::Switch {
                        set as u8
                    } else {
                        0
                    };
                    for side in [-1.0, 1.0] {
                        mine.push((
                            *index,
                            side,
                            flange_meets(&network, &triangles, TrackId::from(*index), path, side),
                        ));
                    }
                }
                mine
            };
            let threads: Vec<_> = (0..6).map(|_| scope.spawn(work)).collect();
            threads
                .into_iter()
                .flat_map(|thread| thread.join().expect("a thread"))
                .collect()
        });
        for (index, side, met) in found {
            let track = &network.tracks()[index];
            paths += 1;
            length += track.path(set as u8).length();
            // the open blade of a double switch may lie in a plain track, which nobody comes to then: it counts if both blades do
            if track.kind == TrackKind::Plain
                && !met.is_empty()
                && (set == 0 || !open.contains(&(index, side > 0.0)))
            {
                open.insert((index, side > 0.0));
                continue;
            }
            if let (Some(first), Some(last)) = (met.first(), met.last()) {
                let at = track
                    .path(if track.kind == TrackKind::Switch {
                        set as u8
                    } else {
                        0
                    })
                    .point_at(*first);
                told.push(format!(
                    "  {} {:?} set to {set}, side {side}: {} places from {first:.2} to {last:.2} m of {:.1}, at {at:.1}",
                    track.name.as_deref().unwrap_or("none"),
                    track.kind,
                    met.len(),
                    track.length,
                ));
            }
        }
    }
    println!(
        "{name}: {} of {paths} rails with something in the way of a flange, {:.1} km",
        told.len(),
        length / 1000.0
    );
    told.sort();
    told.iter().take(60).for_each(|line| println!("{line}"));
}

/// Goes along the rails of the largest station and tells where they have ballast but no beam under them for too long.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn beams_in_a_large_station() {
    let Some(files) = files() else { return };
    let name = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "zwierzyniec_sm42.scn".to_owned());
    let read = Scenery::read(&files, &name, &rsz_scenery::Options::default(), &Diagnostics::default());
    let entries = read.expect("the scenery can be read").entries;
    let network = Network::new(&entries, &NoNames, Settings::default(), &Diagnostics::default());
    let look = Look::new(&network, &entries, &info, Options::default());
    let Some(station) = station(&network) else { return };
    // by cells of 5 m
    let mut beams: HashMap<(i64, i64), Vec<(DVec3, DVec3)>> = HashMap::new();
    let cell = |at: DVec3| ((at.x / 5.0).floor() as i64, (at.z / 5.0).floor() as i64);
    let mut count = 0;
    for (index, chunk) in look.chunks().iter().enumerate() {
        if chunk.centre.distance(station) > 900.0 {
            continue;
        }
        let built = look.build(ChunkId(index as u32), Level::Middle);
        for at in built.places.iter().flat_map(|places| &places.at) {
            let middle = built.origin + at.w_axis.truncate().as_dvec3();
            beams.entry(cell(middle)).or_default().push((middle, at.x_axis.truncate().as_dvec3()));
            count += 1;
        }
    }
    let textures = rsz_track::mesh::Mesher::new(&network, &info);
    let (mut length, mut told) = (0.0, Vec::new());
    for (index, track) in network.tracks().iter().enumerate() {
        let shown = track.look.as_ref().is_some_and(|look| look.texture.is_some());
        let bedded = textures.ballast(TrackId::from(index)).is_some();
        if !shown || !bedded || track.way != rsz_scenery::Way::Rail || track.middle.distance(station) > 600.0 {
            continue;
        }
        for (path, segment) in track.paths.iter().enumerate() {
            for side in [-0.5, 0.5] {
                let steps = (segment.length() / 0.05) as usize;
                let (mut last, mut worst) = (0.0, (0.0, 0.0));
                for step in 0..=steps {
                    let distance = segment.length() * step as f64 / steps.max(1) as f64;
                    let (point, across) = segment.plan_frame(distance);
                    let rail = point + across * (side * f64::from(track.width));
                    let (x, z) = cell(rail);
                    let on = (x - 1..=x + 1).flat_map(|x| (z - 1..=z + 1).map(move |z| (x, z))).any(|key| {
                        beams.get(&key).into_iter().flatten().any(|(middle, axis)| {
                            let (offset, half) = (rail - middle, 0.5 * axis.length());
                            let along = axis.normalize();
                            let out = offset - along * offset.dot(along);
                            offset.dot(along).abs() <= half && out.x.hypot(out.z) <= 0.13
                        })
                    });
                    if on {
                        last = distance;
                    } else if distance - last > worst.0 {
                        worst = (distance - last, distance);
                    }
                }
                length += segment.length();
                if worst.0 > 1.0 {
                    told.push(format!(
                        "  {} {:?} path {path} side {side}: {:.2} m up to {:.2} of {:.1}, at {:.1}",
                        track.name.as_deref().unwrap_or("none"),
                        track.kind,
                        worst.0,
                        worst.1,
                        segment.length(),
                        segment.point_at(worst.1)
                    ));
                }
            }
        }
    }
    println!("{name}: {count} beams, {} rails with more than 1 m without one, {:.1} km", told.len(), length / 1000.0);
    told.iter().take(40).for_each(|line| println!("{line}"));
}
