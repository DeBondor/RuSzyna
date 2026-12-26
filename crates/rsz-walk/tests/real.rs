// SPDX-License-Identifier: MPL-2.0
//! Builds the vehicles of the installation in `RSZ_MASZYNA_DIR`, and sends somebody through each of them on foot.
//!
//! `cargo test --release -p rsz-walk --test real -- --ignored --nocapture`, with `RSZ_WALK_VEHICLE=pkp/11xa_v2/111a_tlk` for a
//! closer look at one.

use rayon::prelude::*;
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Frame, Pose, VehicleId, WalkerId};
use rsz_model::{LoadOptions, Model};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_walk::vehicle::{Access, OpeningKind, Side, VehicleWalk};
use rsz_walk::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// What this test needs of a `.mmd` and its `.fiz`. The real readers are in `rsz-vehicle-def`.
#[derive(Debug, Default)]
struct Definition {
    exterior: Option<String>,
    interior: Option<String>,
    cabs: Vec<(u8, String)>,
    hints: VehicleHints,
}

fn latin(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_default();
    let text: String = bytes.iter().map(|b| char::from(*b)).collect();
    text.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn define(root: &Path, mmd: &str) -> Definition {
    let folder = mmd.rsplit_once('/').map_or("", |f| f.0);
    let text = latin(&root.join(mmd));
    let words: Vec<&str> = text.split_whitespace().collect();
    let after = |key: &str| {
        words
            .iter()
            .position(|w| w.eq_ignore_ascii_case(key))
            .map(|i| &words[i + 1..])
    };
    let numbers = |key: &str, n: usize| -> Option<Vec<f64>> {
        after(key)?.get(..n)?.iter().map(|w| w.parse().ok()).collect()
    };
    let model = |key: &str| {
        let name = after(key)?
            .iter()
            .find(|w| **w != "{")?
            .trim_end_matches('#')
            .replace('\\', "/");
        let name = name.trim_start_matches('/');
        let name = name
            .strip_suffix(".t3d")
            .or_else(|| name.strip_suffix(".e3d"))
            .unwrap_or(name);
        (!name.eq_ignore_ascii_case("none")).then(|| format!("{folder}/{name}"))
    };
    let mut d = Definition {
        exterior: model("models:"),
        interior: model("lowpolyinterior:"),
        ..Definition::default()
    };
    let v = |n: &[f64]| DVec3::new(n[0], n[1], n[2]);
    for cab in [1, 2, 0] {
        if let Some(m) = model(&format!("cab{cab}model:")) {
            // some coaches name their interior as a cab as well
            if d.interior.as_ref() != Some(&m) && d.cabs.iter().all(|c| c.1 != m) {
                d.cabs.push((cab, m));
            }
        }
        if let Some(n) = numbers(&format!("cab{cab}definition:"), 6) {
            d.hints.cabs.push(CabHint {
                cab,
                min: v(&n),
                max: v(&n[3..]),
            });
        }
        if let Some(n) = numbers(&format!("driver{cab}sitpos:"), 3) {
            d.hints.drivers.push(DriverHint { cab, eyes: v(&n) });
        }
    }
    d.hints.door_prefix = after("animdoorprefix:")
        .and_then(|w| w.first())
        .map(|w| (*w).to_owned());
    let mut doors = after("locations:")
        .and_then(|w| Some(&w[w.iter().position(|w| w.eq_ignore_ascii_case("doors:"))? + 1..]))
        .unwrap_or(&[]);
    while let [z, side, rest @ ..] = doors
        && let Ok(z) = z.parse::<f64>()
    {
        if !side.eq_ignore_ascii_case("right") {
            d.hints.doors.push((z, Side::Left));
        }
        if !side.eq_ignore_ascii_case("left") {
            d.hints.doors.push((z, Side::Right));
        }
        doors = rest;
    }
    let fiz = latin(&root.join(mmd).with_extension("fiz"));
    let line = fiz
        .lines()
        .find(|l| l.trim_start().to_ascii_lowercase().starts_with("dimensions:"));
    let value = |key: &str| {
        line?
            .split_whitespace()
            .find_map(|w| w.strip_prefix(key)?.parse::<f64>().ok())
    };
    if let (Some(w), Some(h), Some(l)) = (value("W="), value("H="), value("L=")) {
        d.hints.size = Some(DVec3::new(w, h, l));
    }
    d
}

/// The submodels with a triangle in the box of `RSZ_WALK_BOX=x,y,z,x,y,z`, for finding out what is in the way.
fn in_box(parts: &[RawPart]) {
    let Ok(wanted) = std::env::var("RSZ_WALK_BOX") else {
        return;
    };
    let n: Vec<f64> = wanted.split(',').filter_map(|w| w.trim().parse().ok()).collect();
    let [a, b, c, d, e, f] = n[..] else { return };
    let region = rsz_walk::geom::Aabb::new(DVec3::new(a, b, c), DVec3::new(d, e, f));
    for p in parts {
        let corner = |i: &u32| {
            p.points
                .get(*i as usize)
                .map(|p| DVec3::new(p[0].into(), p[1].into(), p[2].into()))
        };
        let own: Vec<u32> = (0..p.points.len() as u32).collect();
        let indices = if p.indices.is_empty() { &own[..] } else { p.indices };
        let hits: Vec<rsz_walk::geom::Aabb> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|t| {
                let points: Vec<DVec3> = t.iter().filter_map(corner).collect();
                let points = <[DVec3; 3]>::try_from(points).ok()?;
                let flat = rsz_walk::geom::flat;
                let (low, high) = rsz_walk::geom::heights_over(&points, flat(region.min), flat(region.max))?;
                (low < region.max.y && high > region.min.y).then(|| rsz_walk::geom::Aabb::of(points))
            })
            .collect();
        if let Some(all) = hits.iter().copied().reduce(|a, b| a.union(b)) {
            println!(
                "{:?} {}: {} triangles, {:.2} to {:.2}",
                p.role,
                p.name,
                hits.len(),
                all.min,
                all.max
            );
        }
    }
}

struct Built {
    walk: VehicleWalk,
    report: BuildReport,
    load: Duration,
    build: Duration,
}

type Submodels = Vec<(String, PartRole, Vec<[f32; 3]>, Vec<u32>)>;

fn load(disk: &Disk, path: &str, role: PartRole, out: &mut Submodels) -> Result<(), String> {
    let moves = |name: &str| {
        let n = name.to_ascii_lowercase();
        n.starts_with("door") || n.starts_with("drzwi") || n.starts_with("wheel")
    };
    let log = Diagnostics::default();
    let model = Model::load(disk, path, &LoadOptions::vehicle(&moves), &log).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = Vec::new();
    for (_, s) in model.iter() {
        let own = s.name.to_ascii_lowercase();
        names.push(match s.parent() {
            Some(p) => format!("{}/{own}", names[p.index()]),
            None => own,
        });
    }
    for part in model.parts(|s| s.visible && s.drawn_at(0.0)) {
        out.push((
            names[part.id.index()].clone(),
            role,
            part.positions().iter().map(|p| p.to_array()).collect(),
            part.geometry.indices().to_vec(),
        ));
    }
    Ok(())
}

fn build(disk: &Disk, mmd: &str) -> Result<Built, String> {
    let d = define(&disk.0, mmd);
    let start = Instant::now();
    let mut submodels = Submodels::new();
    // locomotives with an own model for every livery name none here
    if let Some(e) = d.exterior.as_ref().filter(|e| !e.ends_with("/none")) {
        load(disk, e, PartRole::Exterior, &mut submodels)?;
    }
    if let Some(i) = &d.interior {
        load(disk, i, PartRole::Interior, &mut submodels)?;
    }
    for (cab, m) in &d.cabs {
        load(disk, m, PartRole::Cab(*cab), &mut submodels)?;
    }
    let load = start.elapsed();
    let parts: Vec<RawPart> = submodels
        .iter()
        .map(|(name, role, points, indices)| RawPart {
            name,
            role: *role,
            points,
            indices,
        })
        .collect();
    in_box(&parts);
    let start = Instant::now();
    let (walk, report) = build_vehicle(&parts, &d.hints, &WalkConfig::default());
    Ok(Built {
        walk,
        report,
        load,
        build: start.elapsed(),
    })
}

const STEP: f64 = 0.05;

/// The way over the grid from one place to another, a point every 25 cm, away from the walls where there is room.
fn route(places: &[DVec3], from: DVec3, to: DVec3) -> Option<Vec<DVec3>> {
    let o = *places.first()?;
    let key = |p: DVec3| {
        (
            ((p.x - o.x) / STEP).round() as i32,
            ((p.z - o.z) / STEP).round() as i32,
        )
    };
    let mut cells: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, p) in places.iter().enumerate() {
        cells.entry(key(*p)).or_default().push(i);
    }
    let closest =
        |p: DVec3| (0..places.len()).min_by(|a, b| places[*a].distance(p).total_cmp(&places[*b].distance(p)));
    let (start, goal) = (closest(from)?, closest(to)?);
    let beside: Vec<Vec<usize>> = places
        .iter()
        .map(|p| {
            let (x, z) = key(*p);
            [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .filter_map(|(dx, dz)| cells.get(&(x + dx, z + dz)))
                .flatten()
                .copied()
                .filter(|j| (places[*j].y - p.y).abs() < 0.37)
                .collect()
        })
        .collect();
    // how many cells away the next edge is
    let mut clear: Vec<u32> = beside.iter().map(|b| if b.len() < 4 { 0 } else { 9 }).collect();
    for round in 0..4 {
        for i in 0..places.len() {
            if clear[i] == 9 && beside[i].iter().any(|j| clear[*j] == round) {
                clear[i] = round + 1;
            }
        }
    }
    let mut before = vec![usize::MAX; places.len()];
    let mut cost = vec![u32::MAX; places.len()];
    cost[start] = 0;
    let mut open = BTreeSet::from([(0, start)]);
    while let Some((c, i)) = open.pop_first() {
        if i == goal {
            break;
        }
        for j in &beside[i] {
            let new = c + 1 + 2 * 4_u32.saturating_sub(clear[*j]);
            if new < cost[*j] {
                open.remove(&(cost[*j], *j));
                cost[*j] = new;
                before[*j] = i;
                open.insert((new, *j));
            }
        }
    }
    let mut way = vec![places[goal]];
    let mut at = goal;
    while at != start {
        at = *before.get(at)?;
        way.push(*places.get(at)?);
    }
    way.reverse();
    let last = way.len() - 1;
    Some(
        way.into_iter()
            .enumerate()
            .filter(|(i, _)| i % 5 == 0 || *i == last)
            .map(|w| w.1)
            .collect(),
    )
}

/// Walks from the rear of the vehicle to its front, at 160 km/h and leaning. Returns the length and the share which was done.
fn through(walk: &Arc<VehicleWalk>) -> Option<(f64, f64, Walker)> {
    let places: Vec<DVec3> = walk.grid.places(0).collect();
    let ends = |a: &&DVec3, b: &&DVec3| a.z.total_cmp(&b.z);
    let free = walk.places();
    let (from, to) = (*free.iter().min_by(ends)?, *free.iter().max_by(ends)?);
    let way = route(&places, from, to)?;
    let id = VehicleId(1);
    let mut world = WalkWorld::new();
    let pose = |t: f64| Pose {
        position: DVec3::new(80_000.0, 200.0, -60_000.0 + 44.4 * t),
        rotation: rsz_walk::geom::about(DVec3::Z, 0.08 * (0.3 * t).sin()),
    };
    world.add_vehicle(id, walk.clone(), VehicleMotion::at(pose(0.0)));
    let body = Body::default();
    let mut w = Walker::new(Frame::Vehicle(id), from, 0.0, &body);
    let crowd = Crowd::default();
    let input = WalkInput {
        forward: 1.0,
        ..WalkInput::default()
    };
    let (dt, mut t, mut goal, mut late) = (1.0 / 60.0, 0.0, 0, 0.0);
    while goal < way.len() && late < 4.0 {
        t += dt;
        late += dt;
        world.set_motion(
            id,
            VehicleMotion {
                velocity: DVec3::Z * 44.4,
                ..VehicleMotion::at(pose(t))
            },
        );
        let to = DVec2::new(way[goal].x - w.position.x, way[goal].z - w.position.z);
        if to.length() < 0.15 {
            goal += 1;
            late = 0.0;
            continue;
        }
        w.yaw = to.x.atan2(to.y);
        w = step(&w, &input, dt, &world, &crowd, WalkerId(1), &body).walker;
    }
    if goal < way.len() && std::env::var_os("RSZ_WALK_VEHICLE").is_some() {
        println!("{w:?}\non the way to {:.3}, and in the way:", way[goal]);
        let trunk = rsz_walk::geom::Aabb::new(
            w.position + DVec3::Y * body.step,
            w.position + DVec3::Y * w.height,
        );
        walk.mesh.near(&trunk.inflate(DVec3::new(0.3, 0.0, 0.3)), |t| {
            println!("{:?} {:.2?}", t.surface, t.corners());
        });
    }
    Some((to.z - from.z, goal as f64 / way.len() as f64, w))
}

fn root() -> Option<Disk> {
    let dir = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from);
    if dir.is_none() {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
    }
    dir.map(|d| Disk(d.join("dynamic")))
}

fn tell(name: &str, b: &Built) -> String {
    let w = &b.walk;
    let count = |k: fn(&OpeningKind) -> bool| w.openings.iter().filter(|o| k(&o.kind)).count();
    let r = &b.report;
    let trip = through(&Arc::new(w.clone()));
    let trip = trip.map_or("no way".into(), |(l, s, at)| {
        let end = if s < 1.0 {
            format!(" stuck at {:.2}", at.position)
        } else {
            String::new()
        };
        format!("walked {:.0}% of {l:.1} m{end}", s * 100.0)
    });
    format!(
        "{name}: {:?}, {} -> {} triangles, load {:.2} s, build {:.2} s, room {:.1} m2, together {:.0}%, doors {} + {} by hand + {} inside, \
         gangways {}, seats {} ({} drivers), ladders {}, filled {:.2} m2, barriers {:.0} m; {trip}",
        w.access,
        r.triangles_in,
        r.triangles_out,
        b.load.as_secs_f64(),
        b.build.as_secs_f64(),
        r.room_area,
        r.reachable * 100.0,
        count(|k| matches!(k, OpeningKind::Side(_))),
        count(|k| matches!(k, OpeningKind::Manual)),
        count(|k| matches!(k, OpeningKind::Interior)),
        count(|k| matches!(k, OpeningKind::Gangway(_))),
        w.seats.len(),
        w.seats.iter().filter(|s| s.driver.is_some()).count(),
        w.ladders.len(),
        r.filled,
        r.barriers,
    )
}

/// The first goal of the plan: a coach, an electric multiple unit and a locomotive.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_first_three_vehicles() {
    let Some(disk) = root() else { return };
    let named = std::env::var("RSZ_WALK_VEHICLE").ok();
    let list = match &named {
        Some(n) => n.split(',').collect(),
        None => vec![
            "pkp/11xa_v2/111a_tlk",
            "pkp/impuls_v1/31we-a_kmal",
            "pkp/303e_v1/303e-409",
        ],
    };
    for name in list {
        match build(&disk, &format!("{name}.mmd")) {
            Ok(b) => {
                println!("{}", tell(name, &b));
                if named.is_some() {
                    println!("{:#?}\n{}", b.report.notes, picture(&b.walk));
                    for o in &b.walk.openings {
                        println!(
                            "{} {:?} {:.2} {:.2} x {:.2}",
                            o.name, o.kind, o.center, o.width, o.height
                        );
                    }
                    for s in &b.walk.seats {
                        println!(
                            "{} {:.2} cushion {:.2} eye {:.2}",
                            s.name, s.position, s.cushion, s.eye
                        );
                    }
                }
            }
            Err(e) => println!("{name}: {e}"),
        }
    }
}

/// One vehicle of every folder which has an interior: nothing panics, and how many can be walked through.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_vehicle_of_every_folder() {
    let Some(disk) = root() else { return };
    let mut all: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    let mut files: Vec<_> = walkdir::WalkDir::new(&disk.0)
        .into_iter()
        .filter_map(Result::ok)
        .collect();
    files.sort_by(|a, b| a.path().cmp(b.path()));
    for f in files {
        let p = f.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mmd"))
            && latin(p).to_ascii_lowercase().contains("lowpolyinterior:")
            && let (Some(folder), Ok(name)) = (p.parent(), p.strip_prefix(&disk.0))
            && let Some(name) = name.to_str()
        {
            all.entry(folder.to_path_buf())
                .or_default()
                .push(name.replace('\\', "/"));
        }
    }
    // the first, and one from the middle, which is often another kind
    let chosen: BTreeSet<String> = all
        .values()
        .flat_map(|v| [v[0].clone(), v[v.len() / 2].clone()])
        .collect();
    let start = Instant::now();
    let results: Vec<(String, Result<Built, String>)> = chosen
        .par_iter()
        .map(|name| (name.clone(), build(&disk, name)))
        .collect();
    let (mut whole, mut most, mut failed) = (0, 0, 0);
    let mut slowest = Duration::ZERO;
    // cabs whose driver sits at a side, and those of them with a seat at the other
    let (mut at_a_side, mut beside) = (0, 0);
    for (name, b) in &results {
        match b {
            Ok(b) => {
                for driver in b
                    .walk
                    .seats
                    .iter()
                    .filter(|seat| seat.driver.is_some() && seat.position.x.abs() > 0.25)
                {
                    at_a_side += 1;
                    beside += usize::from(b.walk.seats.iter().any(|seat| {
                        seat.position.x * driver.position.x < 0.0
                            && (seat.position.z - driver.position.z).abs() < 1.2
                    }));
                }
                println!("{}", tell(name, b));
                slowest = slowest.max(b.build);
                if b.walk.access == Access::Interior {
                    let done = through(&Arc::new(b.walk.clone())).is_some_and(|t| t.1 >= 1.0);
                    whole += usize::from(done && b.report.reachable > 0.9);
                    most += usize::from(done);
                }
            }
            Err(e) => {
                failed += 1;
                println!("{name}: {e}");
            }
        }
    }
    println!(
        "{} vehicles in {:.1} s, the slowest build {:.2} s: the longest room of {most} was walked through, {whole} are one room \
         from end to end, {failed} didn't load",
        results.len(),
        start.elapsed().as_secs_f64(),
        slowest.as_secs_f64(),
    );
    println!("{at_a_side} cabs with the driver at a side, {beside} of them with another seat at the other");
}

/// The places to stand seen from above, 10 cm a letter, front at the bottom.
fn picture(w: &VehicleWalk) -> String {
    let mut out = String::new();
    let (from, to) = (w.hull.min - 0.3, w.hull.max + 0.3);
    let mut z = from.z;
    while z < to.z {
        out.push_str(&format!("{z:7.2} "));
        let mut x = from.x;
        while x < to.x {
            let node = (0..40).rev().find_map(|i| {
                let y = w.hull.min.y - 0.5 + f64::from(i) * 0.1;
                w.grid.node_near(DVec3::new(x, y, z), 0.05)
            });
            out.push(node.map_or(' ', |n| {
                let c = (b'A' + (n.area % 26) as u8) as char;
                if n.inside { c } else { c.to_ascii_lowercase() }
            }));
            x += 0.1;
        }
        out.push('\n');
        z += 0.2;
    }
    out
}
