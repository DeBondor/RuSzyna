// SPDX-License-Identifier: MPL-2.0
//! The largest station of a scenery of an installation: what it takes, whether wheels get through, and whether beams carry the rails.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Scenery, TrackKind};
use rsz_text::Diagnostics;
use rsz_track::look::{ChunkId, Level, Look, Mesh, Options, Ranges, Sleepers, Stream};
use rsz_track::{Network, NoNames, Settings};
use rsz_vfs::{Layer, LayerSource, Vfs};

use crate::{flange_meets, info};

pub(crate) fn files() -> Option<Vfs> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

fn megabytes(bytes: usize) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// Builds chunks on some threads, and gives what they come to: triangles and bytes, the longest one, and the time.
pub(crate) fn build_all(
    look: &Look,
    chunks: &[ChunkId],
    level: Level,
    threads: usize,
) -> (usize, usize, f64, f64) {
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
pub(crate) fn station(network: &Network) -> Option<DVec3> {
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
    let mut open = HashSet::new();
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
    let read = Scenery::read(
        &files,
        &name,
        &rsz_scenery::Options::default(),
        &Diagnostics::default(),
    );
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
            beams
                .entry(cell(middle))
                .or_default()
                .push((middle, at.x_axis.truncate().as_dvec3()));
            count += 1;
        }
    }
    let textures = rsz_track::mesh::Mesher::new(&network, &info);
    let (mut length, mut told) = (0.0, Vec::new());
    for (index, track) in network.tracks().iter().enumerate() {
        let shown = track.look.as_ref().is_some_and(|look| look.texture.is_some());
        let bedded = textures.ballast(TrackId::from(index)).is_some();
        if !shown || !bedded || track.way != rsz_scenery::Way::Rail || track.middle.distance(station) > 600.0
        {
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
                    let on = (x - 1..=x + 1)
                        .flat_map(|x| (z - 1..=z + 1).map(move |z| (x, z)))
                        .any(|key| {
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
    println!(
        "{name}: {count} beams, {} rails with more than 1 m without one, {:.1} km",
        told.len(),
        length / 1000.0
    );
    told.iter().take(40).for_each(|line| println!("{line}"));
}
