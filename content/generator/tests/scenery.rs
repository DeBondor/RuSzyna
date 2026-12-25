// SPDX-License-Identifier: MPL-2.0
//! Both scenarios are read back, and everything they name has to be there.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use common::{FILES, WORLD, count, named, silent, submodels, text, textures};
use rsz_core::glam::DVec3;
use rsz_scenery::timetable::{Timetable, stop_point_is_for};
use rsz_scenery::{
    Action, Animation, Command, Event, Item, Launcher, MemoryCell, Options, Scenery, Track, TrackKind,
    Traction, Trainset, Way, read_header,
};
use rsz_text::Diagnostics;

const SCENARIOS: [&str; 2] = ["testowo_jazda", "testowo_spacer"];

static SCENERIES: LazyLock<[Scenery; 2]> = LazyLock::new(|| {
    SCENARIOS.map(|name| {
        let log = Diagnostics::default();
        let scenery = Scenery::read(&*WORLD, &format!("{name}.scn"), &Options::default(), &log)
            .expect("it can be read");
        silent(name, &log);
        scenery
    })
});

fn both() -> impl Iterator<Item = (&'static str, &'static Scenery)> {
    SCENARIOS.into_iter().zip(SCENERIES.iter())
}

fn tracks(s: &Scenery) -> impl Iterator<Item = &Track> {
    s.items(|i| if let Item::Track(t) = i { Some(&**t) } else { None })
}

fn events(s: &Scenery) -> impl Iterator<Item = &Event> {
    s.items(|i| if let Item::Event(e) = i { Some(&**e) } else { None })
}

fn cells(s: &Scenery) -> impl Iterator<Item = &MemoryCell> {
    s.items(|i| {
        if let Item::MemoryCell(c) = i {
            Some(c)
        } else {
            None
        }
    })
}

fn launchers(s: &Scenery) -> impl Iterator<Item = &Launcher> {
    s.items(|i| {
        if let Item::Launcher(l) = i {
            Some(&**l)
        } else {
            None
        }
    })
}

fn wires(s: &Scenery) -> impl Iterator<Item = &Traction> {
    s.items(|i| {
        if let Item::Traction(t) = i {
            Some(&**t)
        } else {
            None
        }
    })
}

fn trainsets(s: &Scenery) -> impl Iterator<Item = &Trainset> {
    s.items(|i| {
        if let Item::Trainset(t) = i {
            Some(&**t)
        } else {
            None
        }
    })
}

/// The path of a model from the root of the game, without the extension.
fn model_path(name: &str) -> String {
    let name = name.to_lowercase().replace('\\', "/");
    let name = name.strip_suffix(".t3d").unwrap_or(&name);
    format!("models/{name}")
}

/// The names of the nodes of each kind, once each.
fn names<'a>(what: &str, all: impl Iterator<Item = Option<&'a str>>) -> BTreeSet<&'a str> {
    let count = count(all.flatten());
    for (name, n) in &count {
        assert_eq!(*n, 1, "{n} {what} are called {name}");
    }
    count.into_keys().collect()
}

#[test]
fn every_file_of_the_line_is_included() {
    for name in SCENARIOS {
        let mut wanted: BTreeSet<&str> = named("scenery/testowo/", ".inc").collect();
        let mut open = vec![format!("scenery/{name}.scn")];
        while let Some(path) = open.pop() {
            let mut words = text(&path)
                .lines()
                .flat_map(|l| l.split("//").next().unwrap_or("").split_whitespace());
            while let Some(word) = words.next() {
                if word == "include" {
                    let file = format!("scenery/{}", words.next().unwrap());
                    if wanted.remove(file.as_str()) {
                        open.push(file);
                    }
                }
            }
        }
        assert!(wanted.is_empty(), "{name} leaves out {wanted:?}");
    }
}

/// A place in thousandths of a metre... twenty of them, so that rounding does no harm.
fn near(a: DVec3, b: DVec3) -> bool {
    a.distance(b) < 0.02
}

#[test]
fn the_rails_are_connected_end_to_end() {
    let (_, s) = both().next().unwrap();
    // each end with the direction out of its track, the roll there and the name
    let mut ends: Vec<(DVec3, DVec3, f32, String, usize)> = Vec::new();
    for t in tracks(s).filter(|t| t.way == Way::Rail) {
        let name = t.node.name.as_deref().unwrap_or_default().to_owned();
        assert_eq!(
            t.paths.len(),
            if t.kind == TrackKind::Switch { 2 } else { 1 },
            "{name}"
        );
        assert!((t.width - 1.435).abs() < 1e-6, "{name}");
        for (i, p) in t.paths.iter().enumerate() {
            let w = p.whole;
            // control points are relative to their ends, and 0 in a straight track
            let out = |own: DVec3, control: DVec3, other: DVec3| {
                let along = if control.length() > 0.0 {
                    control
                } else {
                    other - own
                };
                -along.normalize()
            };
            ends.push((
                w.start,
                out(w.start, w.control1, w.end),
                w.roll[0],
                name.clone(),
                i,
            ));
            ends.push((
                w.end,
                out(w.end, w.control2, w.start),
                -w.roll[1],
                name.clone(),
                i,
            ));
        }
    }
    let mut open = Vec::new();
    for (at, out, roll, name, path) in &ends {
        let others: Vec<_> = ends
            .iter()
            .filter(|e| e.3 != *name && near(e.0, *at))
            // both paths of a switch begin at the same place
            .collect();
        if others.is_empty() {
            open.push((name.clone(), *path, *at));
            continue;
        }
        assert!(others.len() <= 2, "{name}: too many tracks meet at {at}");
        for (_, o, r, other, _) in others {
            assert!(
                out.dot(*o) < -0.9999,
                "a kink between {name} and {other}: {out} {o}"
            );
            assert!(
                (roll.abs() - r.abs()).abs() < 0.02,
                "the cant jumps between {name} and {other}"
            );
        }
    }
    // the line ends at both stations, and each has a siding with a buffer stop
    assert_eq!(open.len(), 4, "loose ends: {open:#?}");
}

#[test]
fn every_track_can_be_reached_from_every_other() {
    let (_, s) = both().next().unwrap();
    let all: Vec<&Track> = tracks(s).filter(|t| t.way == Way::Rail).collect();
    let ends = |t: &Track| {
        t.paths
            .iter()
            .flat_map(|p| [p.whole.start, p.whole.end])
            .collect::<Vec<_>>()
    };
    let mut left: Vec<usize> = (1..all.len()).collect();
    let mut open = vec![0];
    while let Some(i) = open.pop() {
        let own = ends(all[i]);
        let (joined, rest) = left
            .into_iter()
            .partition(|j| ends(all[*j]).iter().any(|a| own.iter().any(|b| near(*a, *b))));
        open.extend::<Vec<usize>>(joined);
        left = rest;
    }
    let left: Vec<_> = left.iter().map(|i| all[*i].node.name.as_deref()).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn it_has_everything_the_plan_asks_for() {
    let (_, s) = both().next().unwrap();
    let rails: Vec<&Track> = tracks(s).filter(|t| t.way == Way::Rail).collect();
    assert!(rails.iter().filter(|t| t.kind == TrackKind::Switch).count() >= 6);
    let whole = |t: &Track| t.paths[0].whole;
    let slope = |t: &Track| (whole(t).end.y - whole(t).start.y) / whole(t).end.distance(whole(t).start);
    assert!(rails.iter().any(|t| slope(t).abs() > 0.004), "there is no slope");
    assert!(
        rails.iter().any(|t| whole(t).roll[0].abs() > 1.0),
        "there is no cant"
    );
    assert!(
        rails
            .iter()
            .any(|t| t.surroundings == rsz_scenery::Surroundings::Tunnel)
    );
    assert!(tracks(s).any(|t| t.way == Way::Road));
    let speeds: BTreeSet<i64> = rails
        .iter()
        .filter_map(|t| t.velocity)
        .map(|v| v as i64)
        .collect();
    assert!(speeds.len() >= 3, "{speeds:?}");
}

/// What a scenery can name, by kind.
struct Known<'a> {
    events: BTreeSet<&'a str>,
    cells: BTreeSet<&'a str>,
    tracks: BTreeMap<&'a str, &'a Track>,
    models: BTreeMap<&'a str, String>,
    sounds: BTreeSet<&'a str>,
    supplies: BTreeSet<&'a str>,
}

fn known(s: &Scenery) -> Known<'_> {
    let models = s.items(|i| if let Item::Model(m) = i { Some(&**m) } else { None });
    let mut known = Known {
        events: names("events", events(s).map(|e| Some(&*e.name))),
        cells: names("memory cells", cells(s).map(|c| c.node.name.as_deref())),
        tracks: tracks(s)
            .filter_map(|t| Some((t.node.name.as_deref()?, t)))
            .collect(),
        models: models
            .filter_map(|m| Some((m.node.name.as_deref()?, model_path(&m.model))))
            .collect(),
        sounds: names(
            "sounds",
            s.items(|i| {
                if let Item::Sound(m) = i {
                    Some(m.node.name.as_deref())
                } else {
                    None
                }
            }),
        ),
        supplies: names(
            "power sources",
            s.items(|i| {
                if let Item::PowerSource(p) = i {
                    Some(p.node.name.as_deref())
                } else {
                    None
                }
            }),
        ),
    };
    names("tracks", tracks(s).map(|t| t.node.name.as_deref()));
    // a section of tracks has a memory cell of its name
    known
        .cells
        .extend(tracks(s).flat_map(|t| t.sections.iter().map(|n| &**n)));
    known.cells.extend(s.items(|i| {
        if let Item::Area(a) | Item::Isolated(a) = i {
            Some(&*a.name)
        } else {
            None
        }
    }));
    known
}

#[test]
fn everything_events_act_on_is_there() {
    for (scenario, s) in both() {
        let known = known(s);
        assert!(known.events.len() > 60, "{} events", known.events.len());
        for e in events(s) {
            let name = &e.name;
            let has = |set: &BTreeSet<&str>, what: &str, wanted: &str| {
                assert!(
                    set.contains(wanted),
                    "{scenario}: {name}: there is no {what} {wanted}"
                );
            };
            let all_cells = || e.targets.iter().for_each(|t| has(&known.cells, "memory cell", t));
            // an event for models gets at submodels which are there
            let models = |wanted: &dyn Fn(&BTreeSet<String>) -> Result<(), String>| {
                assert!(!e.targets.is_empty(), "{name} acts on nothing");
                for t in &e.targets {
                    let path = known
                        .models
                        .get(&**t)
                        .unwrap_or_else(|| panic!("{name}: there is no model {t}"));
                    if let Err(missing) = wanted(&submodels(path)) {
                        panic!("{name}: {path} has no {missing}");
                    }
                }
            };
            assert!(!e.ignored, "{name}");
            match &e.action {
                Action::UpdateValues { .. } | Action::AddValues { .. } | Action::GetValues => {
                    assert!(!e.targets.is_empty(), "{name} acts on nothing");
                    all_cells();
                }
                Action::Multiple {
                    children, condition, ..
                } => {
                    assert!(!children.is_empty(), "{name} sets nothing off");
                    children
                        .iter()
                        .for_each(|c| has(&known.events, "event", &c.event));
                    assert!(
                        condition.is_empty() || !e.targets.is_empty(),
                        "{name} tests nothing"
                    );
                    all_cells();
                }
                Action::Switch { state, .. } => {
                    assert!((0..2).contains(state), "{name}");
                    for t in &e.targets {
                        let track = known.tracks.get(&**t);
                        assert!(
                            track.is_some_and(|t| t.kind == TrackKind::Switch),
                            "{name}: {t} is no switch"
                        );
                    }
                }
                Action::TrackVelocity(_) => {
                    for t in &e.targets {
                        assert!(known.tracks.contains_key(&**t), "{name}: there is no track {t}");
                    }
                }
                Action::Sound { .. } => e.targets.iter().for_each(|t| has(&known.sounds, "sound", t)),
                Action::Lights(lamps) => {
                    let wanted = lamps.iter().enumerate().filter(|(_, l)| l.is_some());
                    let wanted: Vec<String> = wanted.map(|(i, _)| format!("light_on{i:02}")).collect();
                    models(&|there| {
                        wanted
                            .iter()
                            .find(|w| !there.contains(*w))
                            .map_or(Ok(()), |w| Err(w.clone()))
                    });
                }
                Action::Animation(
                    Animation::Rotate { submodel, .. } | Animation::Translate { submodel, .. },
                ) => {
                    models(&|there| {
                        there
                            .contains(&**submodel)
                            .then_some(())
                            .ok_or_else(|| submodel.to_string())
                    });
                }
                Action::Animation(
                    Animation::Clip { name: moved, .. } | Animation::Channel { name: moved, .. },
                ) => {
                    let crane = [content_generator::crane::CLIP, content_generator::crane::CHANNEL];
                    assert_eq!(
                        e.targets.iter().map(|t| &**t).collect::<Vec<_>>(),
                        ["te_zuraw"],
                        "{name}"
                    );
                    assert!(crane.contains(&&**moved), "{name}: the crane has no {moved}");
                }
                Action::PutValues { command, text, .. } => {
                    assert_ne!(
                        *command,
                        Command::Other,
                        "{name}: the game doesn't know the command {text}"
                    );
                }
                other => panic!("{name}: the tests don't know what to look for in {other:?}"),
            }
        }
        for l in launchers(s) {
            let name = l.node.name.as_deref().unwrap_or("a launcher");
            assert!(l.event.is_some(), "{name} does nothing");
            for e in l.event.iter().chain(&l.shift_event) {
                assert!(known.events.contains(&**e), "{name}: there is no event {e}");
            }
            if let Some(c) = &l.condition {
                assert!(
                    known.cells.contains(&*c.cell),
                    "{name}: there is no memory cell {}",
                    c.cell
                );
            }
        }
        for t in tracks(s) {
            for e in t.events.driven.iter().chain(&t.events.any).flatten() {
                assert!(
                    known.events.contains(&**e),
                    "{:?}: there is no event {e}",
                    t.node.name
                );
            }
        }
    }
}

#[test]
fn every_event_can_be_set_off() {
    let (_, s) = both().next().unwrap();
    let mut wanted: BTreeSet<&str> = known(s).events;
    // from outside: by tracks, launchers and sections, and at the start
    let mut open: Vec<&str> = Vec::new();
    for t in tracks(s) {
        open.extend(
            t.events
                .driven
                .iter()
                .chain(&t.events.any)
                .flatten()
                .map(|e| &**e),
        );
    }
    for l in both().flat_map(|(_, s)| launchers(s)) {
        open.extend(l.event.iter().chain(&l.shift_event).map(|e| &**e));
    }
    open.extend(wanted.iter().filter(|e| e.contains("onstart")));
    // the actions of the scenery, which the player has keys for
    open.extend(wanted.iter().filter(|e| e.starts_with("keyctrl")));
    // a section of tracks sets off the events of its name when it gets busy or free
    let sections: BTreeSet<&str> = tracks(s).flat_map(|t| t.sections.iter().map(|n| &**n)).collect();
    let by_section = |e: &&&str| {
        e.rsplit_once(':')
            .is_some_and(|(name, _)| sections.contains(name))
    };
    open.extend(wanted.iter().filter(by_section));
    while let Some(name) = open.pop() {
        if !wanted.remove(name) {
            continue;
        }
        for e in events(s).filter(|e| *e.name == *name) {
            if let Action::Multiple { children, .. } = &e.action {
                open.extend(children.iter().map(|c| &*c.event));
            }
        }
    }
    println!("nothing sets off {wanted:?}");
    // a signal is a template: not every one of them shows everything it could
    let left: Vec<_> = wanted
        .iter()
        .filter(|e| !e.starts_with("te_a_") && !e.starts_with("te_b_"))
        .collect();
    assert!(left.is_empty(), "nothing sets off {left:?}");
}

#[test]
fn every_sound_of_the_surroundings_starts_with_the_scenery() {
    for (name, s) in both() {
        let started: BTreeSet<&str> = events(s)
            .filter(|e| e.name.contains("onstart"))
            .filter_map(|e| match &e.action {
                Action::Sound { mode: -1, .. } => Some(&e.targets),
                _ => None,
            })
            .flatten()
            .map(|n| &**n)
            .collect();
        let there: BTreeSet<&str> = s
            .items(|i| {
                if let Item::Sound(sound) = i {
                    sound.node.name.as_deref()
                } else {
                    None
                }
            })
            .filter(|n| n.starts_with("te_dzwiek_"))
            .collect();
        assert_eq!(there.len(), 9, "{name}");
        assert_eq!(started, there, "{name}");
    }
}

#[test]
fn models_and_materials_are_there() {
    let mut paths = BTreeSet::new();
    let mut materials = BTreeSet::new();
    for (_, s) in both() {
        for m in s.items(|i| if let Item::Model(m) = i { Some(&**m) } else { None }) {
            paths.insert(model_path(&m.model));
            assert_eq!(m.skin, None, "{} has no skin to replace", m.model);
        }
        materials.extend(
            s.triangles
                .iter()
                .map(|t| t.surface.material.as_ref().expect("a material").to_string()),
        );
        for look in tracks(s).filter_map(|t| t.look.as_ref()) {
            materials.extend(
                look.texture
                    .iter()
                    .chain(&look.side_texture)
                    .map(ToString::to_string),
            );
        }
        materials.extend(
            tracks(s)
                .filter_map(|t| t.switch.trackbed.as_ref())
                .map(ToString::to_string),
        );
    }
    for path in &paths {
        assert!(
            FILES.contains_key(&format!("{path}.t3d")) || FILES.contains_key(&format!("{path}.ng3d")),
            "there is no {path}.t3d and no .ng3d"
        );
    }
    let unused: Vec<_> = named("models/", ".t3d")
        .filter(|p| !paths.contains(p.trim_end_matches(".t3d")))
        .collect();
    assert!(unused.is_empty(), "nothing uses {unused:?}");
    assert!(materials.len() > 5, "{materials:?}");
    for m in &materials {
        textures("", m);
    }
}

#[test]
fn the_wire_hangs_over_the_track_and_has_power() {
    let (_, s) = both().next().unwrap();
    let known = known(s);
    let all: Vec<&Traction> = wires(s).collect();
    assert!(all.len() > 40, "{} spans", all.len());
    let rails: Vec<(DVec3, DVec3)> = tracks(s)
        .filter(|t| t.way == Way::Rail)
        .flat_map(|t| &t.paths)
        .flat_map(|p| {
            // the curve in short pieces
            let w = p.whole;
            let (c1, c2) = if w.control1.length() > 0.0 || w.control2.length() > 0.0 {
                (w.start + w.control1, w.end + w.control2)
            } else {
                (w.start.lerp(w.end, 1.0 / 3.0), w.start.lerp(w.end, 2.0 / 3.0))
            };
            let at = move |i: i32| {
                let t = f64::from(i) / 16.0;
                let (a, b, c) = (w.start.lerp(c1, t), c1.lerp(c2, t), c2.lerp(w.end, t));
                a.lerp(b, t).lerp(b.lerp(c, t), t)
            };
            (0..16).map(move |i| (at(i), at(i + 1)))
        })
        .collect();
    for w in &all {
        let name = w.node.name.as_deref().unwrap_or("a wire");
        assert!(
            known.supplies.contains(&*w.supply),
            "{name}: there is no power source {}",
            w.supply
        );
        for p in w.contact {
            // over the closest track: how high, and how far aside
            let over = rails.iter().map(|(a, b)| {
                let (flat, d) = (DVec3::new(1.0, 0.0, 1.0), *b - *a);
                let t = ((p - *a) * flat).dot(d * flat) / (d * flat).length_squared();
                let q = *a + d * t.clamp(0.0, 1.0);
                (((p - q) * flat).length(), p.y - q.y)
            });
            let (aside, up) = over.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            // the ends of a wire lead away to the last mast
            assert!(
                aside < 0.75 || up > 5.6,
                "{name} is {aside:.2} m beside the track at {p}"
            );
            assert!(
                (4.9..7.0).contains(&up),
                "{name} hangs {up:.2} m over the track at {p}"
            );
        }
    }
    let ends: Vec<DVec3> = all.iter().flat_map(|w| w.contact).collect();
    let loose = ends
        .iter()
        .enumerate()
        .filter(|(i, p)| !ends.iter().enumerate().any(|(j, q)| j != *i && near(**p, *q)));
    let loose: Vec<_> = loose.map(|(_, p)| *p).collect();
    assert!(loose.len() <= 12, "{} loose ends: {loose:.1?}", loose.len());
}

#[test]
fn trainsets_stand_on_tracks_and_have_definitions() {
    for (scenario, s) in both() {
        let known = known(s);
        names(
            "vehicles",
            trainsets(s)
                .flat_map(|t| &t.vehicles)
                .map(|v| v.node.name.as_deref()),
        );
        let mut drivers = 0;
        for t in trainsets(s) {
            let track = known
                .tracks
                .get(&*t.track)
                .unwrap_or_else(|| panic!("{scenario}: there is no track {}", t.track));
            let long = track.paths[0].whole.start.distance(track.paths[0].whole.end);
            assert!(
                f64::from(t.offset) < long,
                "{scenario}: {} is only {long} m long",
                t.track
            );
            for v in &t.vehicles {
                let folder = format!("dynamic/{}/", v.folder);
                for end in ["fiz", "mmd"] {
                    let path = format!("{folder}{}.{end}", v.definition);
                    assert!(FILES.contains_key(&path), "{scenario}: there is no {path}");
                }
                textures(&folder, v.skin.as_deref().expect("a skin"));
                drivers += usize::from(v.driver.ends_with("driver"));
            }
            if &*t.name != "none" {
                let log = Diagnostics::default();
                let table = Timetable::load(&*WORLD, &t.name, &log)
                    .unwrap_or_else(|e| panic!("{}: {:?}", t.name, e.fault));
                silent(&t.name, &log);
                assert_eq!(table.stops.len(), 2);
                assert!(table.stops[0].departure.is_some() && table.stops[1].arrival.is_some());
                assert!((table.stops[0].km - table.stops[1].km).abs() > 2.5);
                // the names of the stops are those at the places to stop
                for stop in &table.stops {
                    let there = events(s).any(|e| matches!(&e.action, Action::PutValues { text, .. } if stop_point_is_for(text, &stop.station.written)));
                    assert!(there, "{}: nobody stops at {}", t.name, stop.station.written);
                }
            }
        }
        assert!(drivers > 0, "{scenario}: nobody drives");
    }
}

#[test]
fn launchers_can_show_the_scenarios() {
    for name in SCENARIOS {
        let log = Diagnostics::default();
        let bytes = &FILES[&format!("scenery/{name}.scn")];
        let header = read_header(bytes, name, &log);
        silent(name, &log);
        assert!(
            header.title.as_deref().is_some_and(|t| t.contains('/')),
            "both languages are in the title"
        );
        let about = header.description.join(" ");
        assert!(
            about.contains("pociąg") && about.contains("train"),
            "both languages are in the description"
        );
        let picture = header.image.expect("a picture");
        assert!(
            FILES.contains_key(&format!("scenery/images/{picture}")),
            "there is no {picture}"
        );
        assert_eq!(header.trainsets.len(), 3);
        for t in header.trainsets {
            assert!(t.description.is_some(), "{name}: {} has no description", t.name);
        }
    }
}
