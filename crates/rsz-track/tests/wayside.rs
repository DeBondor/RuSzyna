// SPDX-License-Identifier: MPL-2.0
//! Goes over the sceneries of an installation and counts what stands beside their lines: the points of the train protection, the roads of
//! the new kind, the signs a radio block centre reads, what the check of the tracks finds, the lines of the map. Run with
//! `cargo test --release -p rsz-track --test wayside -- --ignored --nocapture`. `RSZ_SCENERY` names other sceneries, with commas
//! between them; `RSZ_PART` (0 to 3) with `all` takes a quarter of all there are.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_events::{Events, Linker, Program};
use rsz_scenery::{Entry, Item, Options, TrackKind, Visitor, Way};
use rsz_text::Diagnostics;
use rsz_track::check::{Criteria, Finding};
use rsz_track::road::{RoadEffect, RoadPlan, Traffic};
use rsz_track::wayside::route::SIGNAL_SEARCH;
use rsz_track::wayside::{Ask, RoutePlace, Signs, Told, TrackPoints, Trackside, track_points};
use rsz_track::{Names, Network, Settings};
use rsz_vfs::{Layer, LayerSource, Vfs};

fn files() -> Option<(PathBuf, Vfs)> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some((
        folder,
        Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"),
    ))
}

/// The entries which matter here.
#[derive(Default)]
struct Collector(Vec<Entry>);

impl Visitor for Collector {
    fn entry(&mut self, entry: Entry) {
        if !matches!(entry.item, Item::Model(_) | Item::Traction(_) | Item::Sound(_)) {
            self.0.push(entry);
        }
    }

    fn triangles(&mut self, _: rsz_scenery::Triangles) {}

    fn lines(&mut self, _: rsz_scenery::Lines) {}
}

struct Linked<'a>(&'a Program);

impl Names for Linked<'_> {
    fn event(&self, name: &str) -> Option<EventId> {
        self.0.event(name)
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.0.cell(name)
    }

    fn model(&self, _: &str) -> Option<InstanceId> {
        None
    }
}

struct Board(Events);

impl Signs for Board {
    fn sign(&self, event: EventId) -> Option<Told<'_>> {
        let sign = self.0.sign(event)?;
        Some(Told {
            command: Cow::Borrowed(sign.command),
            values: sign.values,
            position: sign.position,
            from_cell: sign.cell.is_some(),
        })
    }
}

fn look_at(files: &Vfs, name: &str) -> Result<BTreeMap<&'static str, usize>, rsz_scenery::Error> {
    let mut entries = Collector::default();
    let options = Options {
        geometry: false,
        ..Options::default()
    };
    let quiet = Diagnostics::default();
    rsz_scenery::read(files, name, &options, &quiet, &mut entries)?;
    let entries = entries.0;
    let program = Arc::new(Linker::link(
        &entries,
        &rsz_events::Options::default(),
        &|_, _| true,
    ));
    let mut found = BTreeMap::new();

    let diagnostics = Diagnostics::default();
    let points = track_points(&entries, &diagnostics);
    let plan = RoadPlan::read(&entries, &diagnostics);
    let names = Linked(&program);
    let start = Instant::now();
    let (network, roads) = Network::with_roads(&entries, &plan, &names, Settings::default(), &quiet);
    found.insert("ms joining", start.elapsed().as_millis() as usize);
    let points = TrackPoints::new(&network, points, &names, &diagnostics);
    found.insert("track points", points.points().len());
    found.insert("new roads", roads.roads().len());
    found.insert("junctions", roads.junctions().len());
    found.insert("road points", roads.points().len());
    found.insert("their faults", diagnostics.len());
    let (mut traffic, vehicles) = Traffic::new(&roads, 1);
    assert!(vehicles.is_empty() || !roads.points().is_empty());
    let mut effects: Vec<RoadEffect> = Vec::new();
    struct Nobody;
    impl rsz_track::road::Vehicles for Nobody {
        fn vehicle(&self, _: rsz_core::VehicleId) -> Option<rsz_track::road::RoadVehicle> {
            None
        }
        fn way_over(&self, _: rsz_core::VehicleId, _: TrackId) -> Option<rsz_track::Over> {
            None
        }
    }
    roads.update(&mut traffic, &network, &Nobody, 0.01, &mut effects);

    let of = |way: Way| network.tracks().iter().filter(move |track| track.way == way);
    found.insert("tracks", of(Way::Rail).count());
    found.insert("old roads", of(Way::Road).count());
    found.insert(
        "old crossings",
        of(Way::Road)
            .filter(|track| track.kind == TrackKind::Cross)
            .count(),
    );

    let start = Instant::now();
    let rails = (0..network.tracks().len()).map(TrackId::from);
    let across = rails
        .filter(|track| !network.rails_across(*track).is_empty())
        .count();
    found.insert("tracks with others across", across);
    found.insert("ms across", start.elapsed().as_millis() as usize);

    let criteria = Criteria::default();
    let summary = network.check_tracks(&criteria, |_, _| ());
    found.insert("suspicious tracks", summary.suspicious);
    for kind in Finding::DEFECTS {
        found.insert(kind.name(), summary.count(kind));
    }
    found.insert(Finding::UnlimitedCurve.name(), summary.unlimited);
    found.insert("damaged tracks", summary.damage.values().sum());

    let start = Instant::now();
    let lines = network.map_lines();
    found.insert("map lines", lines.len());
    found.insert("map points", lines.iter().map(|line| line.points.len()).sum());
    found.insert("ms map", start.elapsed().as_millis() as usize);

    // what the centre would tell a train at each end of every tenth track
    let board = Board(Events::new(Arc::clone(&program), 1));
    let side = Trackside {
        network: &network,
        points: &points,
        signs: &board,
    };
    let start = Instant::now();
    let (mut asked, mut at_danger, mut signals) = (0, 0, 0);
    for index in (0..network.tracks().len()).step_by(10) {
        let track = &network.tracks()[index];
        if track.way != Way::Rail || track.kind != TrackKind::Plain {
            continue;
        }
        for forwards in [true, false] {
            let place = RoutePlace {
                track: TrackId::from(index),
                path: None,
                distance: 0.5 * track.path(0).length(),
                forwards,
            };
            let facts = side.facts(place, &Ask::default());
            let message = facts.message(&Ask::default());
            let authority = message.authority.expect("a route always has an end");
            // a signal stands where its memory cell does, which may be past the track of its event
            assert!(
                (0.0..=4000.1 + SIGNAL_SEARCH).contains(&authority.end_of_authority),
                "{authority:?}"
            );
            assert!(
                message
                    .speed_profile
                    .windows(2)
                    .all(|pair| pair[0].start <= pair[1].start)
            );
            asked += 1;
            at_danger += usize::from(authority.danger_point > 0.0);
            signals += facts.events.len();
        }
        if start.elapsed().as_secs() > 20 {
            break;
        }
    }
    found.insert("routes asked for", asked);
    found.insert("routes to a signal at stop", at_danger);
    found.insert("signs along them", signals);
    found.insert("ms routes", start.elapsed().as_millis() as usize);
    Ok(found)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn what_stands_beside_the_lines() {
    let Some((folder, files)) = files() else { return };
    let wanted = std::env::var("RSZ_SCENERY")
        .unwrap_or_else(|_| "td.scn,zwierzyniec_sm42.scn,l053_poranek.scn".into());
    let mut names: Vec<String> = wanted.split(',').map(str::to_owned).collect();
    if wanted == "all" {
        let part: usize = std::env::var("RSZ_PART")
            .ok()
            .and_then(|part| part.parse().ok())
            .unwrap_or(0);
        let list = std::fs::read_dir(folder.join("scenery")).expect("the folder of the sceneries");
        names = list
            .filter_map(|file| file.ok()?.file_name().into_string().ok())
            .filter(|name| name.to_ascii_lowercase().ends_with(".scn"))
            .collect();
        names.sort();
        names = names.into_iter().skip(part).step_by(4).collect();
    }
    let mut total: BTreeMap<&str, usize> = BTreeMap::new();
    let start = Instant::now();
    let mut read = 0;
    for name in &names {
        match look_at(&files, name) {
            Ok(found) => {
                read += 1;
                if wanted != "all" {
                    println!("{name}: {found:#?}");
                }
                for (what, count) in found {
                    *total.entry(what).or_default() += count;
                }
            }
            Err(error) => println!("{name}: {error}"),
        }
    }
    println!(
        "{read} of {} sceneries in {:.0?}: {total:#?}",
        names.len(),
        start.elapsed()
    );
    assert!(read > 0);
}
