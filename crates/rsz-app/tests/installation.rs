// SPDX-License-Identifier: MPL-2.0
//! Reads sceneries of the installation in `RSZ_MASZYNA_DIR`, with everything that stands in them:
//!
//! `cargo test --release -p rsz-app --test installation -- --ignored --nocapture`, with `RSZ_SCENERY=name.scn` for another one.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_app::content::files::mount;
use rsz_app::content::footing::{ModelGrid, build, cell_of};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::world::scene::Scene;
use rsz_app::world::still::StillWorld;
use rsz_app::world::{Start, World};

fn load(name: &str) -> Option<Arc<Content>> {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        eprintln!("RSZ_MASZYNA_DIR isn't set");
        return None;
    };
    let start = Instant::now();
    let files = mount(&game, None, None, false).expect("the installation");
    println!(
        "{name}: {} files in {:.2} s",
        files.file_count(),
        start.elapsed().as_secs_f64()
    );
    let start = Instant::now();
    let folder = std::env::var_os("RSZ_SCRATCH").map(PathBuf::from);
    let wish = Wish {
        scenery: name.into(),
        cache: folder,
        ..Wish::default()
    };
    let content = Content::load(files, &wish, &Watch::default()).expect("it can be read");
    println!(
        "  read in {:.2} s: {:.2?}",
        start.elapsed().as_secs_f64(),
        content.report.seconds
    );
    Some(Arc::new(content))
}

fn look(name: &str) {
    let Some(content) = load(name) else { return };
    let vehicles: usize = content.trains.iter().map(|train| train.vehicles.len()).sum();
    let unread = content
        .trains
        .iter()
        .flat_map(|train| &train.vehicles)
        .filter(|vehicle| vehicle.kind.is_none());
    println!(
        "  {} models ({} without a file), {} tracks, {} triangles, {} wires, {vehicles} vehicles ({} not read), {:?} faults, {} files missing",
        content.places.models.len(),
        content
            .places
            .models
            .iter()
            .filter(|model| model.path.is_none())
            .count(),
        content.network.tracks().len(),
        content.ground.triangles(),
        content.wires.len(),
        unread.count(),
        content.report.faults,
        content.report.missing.len(),
    );
    let start = Instant::now();
    let mut world = StillWorld::new(&content, &Watch::default());
    let mut scene = Scene::default();
    world.show(&mut scene);
    println!(
        "  the world in {:.2} s, {} vehicles stand",
        start.elapsed().as_secs_f64(),
        scene.vehicles.len()
    );
    for vehicle in &scene.vehicles {
        let place = vehicle.motion.pose.position;
        let spot = content.network.nearest(place, 6.0, |_| true);
        // between the bogies of a long vehicle a tight curve is a little beside its middle
        assert!(
            spot.is_some_and(|spot| spot.away < 1.5),
            "{} at {place}",
            vehicle.name
        );
    }
    if let Start::OnFoot { position, .. } = world.start(None, true) {
        let start = Instant::now();
        let piece = build(
            &content,
            &ModelGrid::new(&content.places.models),
            cell_of(position),
        );
        println!(
            "  the ground of {position:.1} in {:.0} ms: {} triangles, floor {:?} at {:?}",
            start.elapsed().as_secs_f64() * 1000.0,
            piece.chunk.mesh().triangles().len(),
            piece.footing.floor(position),
            piece.footing.height(position)
        );
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_sceneries() {
    for name in ["td.scn", "mini.scn", "zwierzyniec_sm42.scn"] {
        look(name);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation, and takes a minute"]
fn named() {
    look(&std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "Galicja_poludnie.scn".into()));
}
