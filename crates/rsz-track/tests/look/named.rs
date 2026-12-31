// SPDX-License-Identifier: MPL-2.0
//! What a scenery of an installation names files for: profiles of rails, models of sleepers and timbers, models laid along curves. Counts
//! what it comes to with them and without. `RSZ_SCENERY` names another scenery.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use rsz_model::{LoadOptions, Model};
use rsz_scenery::{Item, Scenery};
use rsz_text::{Diagnostics, Files};
use rsz_track::look::{ChunkId, Level, Look, Options, Sources};
use rsz_track::mesh::RailProfile;
use rsz_track::sweep::Sweeps;
use rsz_track::{Network, NoNames, Settings};
use rsz_vfs::Vfs;

use crate::info;
use crate::installation::{build_all, files, station};

fn model(files: &Vfs, name: &str) -> Option<Model> {
    let name = name.replace('\\', "/").to_lowercase();
    let stem = name
        .strip_suffix(".t3d")
        .or(name.strip_suffix(".e3d"))
        .unwrap_or(&name);
    let source: &dyn Files = files;
    [stem.to_owned(), format!("models/{stem}")]
        .iter()
        .find_map(|path| Model::load(source, path, &LoadOptions::scenery(), &Diagnostics::default()).ok())
}

fn profile(files: &Vfs, name: &str) -> Option<RailProfile> {
    let file = files.find(&format!("models/tory/railprofile_{name}.txt"))?;
    RailProfile::parse(&rsz_text::decode(&file.read_limited(1 << 20).ok()?))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn what_a_scenery_names_files_for() {
    let Some(files) = files() else { return };
    let name = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "tomaszewo_eie1401.scn".to_owned());
    let quiet = Diagnostics::default();
    let options = rsz_scenery::Options::default();
    let read = Scenery::read(&files, &name, &options, &quiet);
    let entries = read.expect("the scenery can be read").entries;
    let known: RefCell<HashMap<String, Option<Arc<Model>>>> = RefCell::default();
    let find = |name: &str| {
        if let Some(found) = known.borrow().get(name) {
            return found.clone();
        }
        let found = model(&files, name).map(Arc::new);
        known.borrow_mut().insert(name.to_owned(), found.clone());
        found
    };

    let start = Instant::now();
    let sweeps = Sweeps::read(&entries, Settings::default().raise_cant, &quiet);
    println!(
        "{name}: {} sweeps read in {:.1} ms",
        sweeps.all.len(),
        start.elapsed().as_secs_f64() * 1e3
    );
    let start = Instant::now();
    let (mut corners, mut triangles, mut pieces, mut empty) = (0, 0, 0, 0);
    for sweep in &sweeps.all {
        let shapes = sweep.shapes(&find, &files, &quiet);
        empty += usize::from(shapes.is_empty());
        for chunk in shapes.iter().flat_map(|shape| shape.chunks(400.0)) {
            assert!(chunk.vertices.iter().all(|vertex| vertex.position.is_finite()));
            (corners, triangles, pieces) = (
                corners + chunk.vertices.len(),
                triangles + chunk.indices.len() / 3,
                pieces + 1,
            );
        }
    }
    println!(
        "  {corners} vertices, {triangles} triangles in {pieces} pieces, {empty} without any, in {:.0} ms with the models",
        start.elapsed().as_secs_f64() * 1e3
    );

    let mut named: HashMap<&'static str, (usize, HashMap<String, usize>)> = HashMap::new();
    for entry in &entries {
        let Item::Track(track) = &entry.item else { continue };
        let own = [
            ("sleepers", track.sleepers.as_ref().map(|own| &own.model)),
            ("timbers", track.timbers.as_ref().map(|own| &own.0)),
            ("profiles", track.rail_profile.as_ref()),
        ];
        for (what, own) in own.into_iter().filter_map(|(what, own)| Some((what, own?))) {
            let (count, names) = named.entry(what).or_default();
            *count += 1;
            *names.entry(own.to_string()).or_default() += 1;
        }
    }
    for (what, (count, names)) in &named {
        let there = |name: &&String| {
            if *what == "profiles" {
                profile(&files, name).is_some()
            } else {
                find(name).is_some()
            }
        };
        println!(
            "  {count} tracks name {} {what}, {} of them there",
            names.len(),
            names.keys().filter(there).count()
        );
    }

    let network = Network::new(&entries, &NoNames, Settings::default(), &quiet);
    let Some(station) = station(&network) else { return };
    let profiles = |name: &str| profile(&files, name);
    let all = Sources {
        models: &find,
        profiles: &profiles,
    };
    for (what, sources) in [("without the files", Sources::default()), ("with them", all)] {
        let start = Instant::now();
        let look = Look::with_sources(&network, &entries, &info, sources, Options::default());
        println!("  {what}: ready in {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
        let near: Vec<ChunkId> = (look.chunks().iter().enumerate())
            .filter(|(_, chunk)| chunk.centre.distance(station) < 600.0)
            .map(|(index, _)| ChunkId(index as u32))
            .collect();
        for level in Level::ALL {
            let vertices: usize = (near.iter().map(|id| look.build(*id, level)))
                .flat_map(|built| built.batches)
                .map(|(_, mesh)| mesh.vertices.len())
                .sum();
            let (triangles, bytes, _, time) = build_all(&look, &near, level, 4);
            println!(
                "    {level:?}: {triangles} triangles with {vertices} vertices of steel, {:.1} MB, {time:.2} s",
                bytes as f64 / f64::from(1 << 20)
            );
        }
    }
}
