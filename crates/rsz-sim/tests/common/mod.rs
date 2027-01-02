// SPDX-License-Identifier: MPL-2.0
//! What the tests share: the scenarios of `content/testowo`, read once.
#![allow(dead_code)] // each test takes its part

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use rsz_core::VehicleId;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{FRAME, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// The scenario with a drive.
pub const DRIVE: &str = "testowo_jazda.scn";
/// The scenario with a walk.
pub const WALK: &str = "testowo_spacer.scn";
/// The scenario with the ETCS.
pub const ETCS: &str = "testowo_etcs.scn";

/// The files of our own world, and a car for its roads.
pub fn files() -> Vfs {
    static FILES: OnceLock<Vfs> = OnceLock::new();
    let load = || {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
        let layer = Layer::scan(LayerSource::installation(folder)).expect("the content is there");
        let road = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/road");
        let road = Layer::scan(LayerSource::addon("road", road)).expect("it is there");
        Vfs::new(vec![Arc::new(layer), Arc::new(road)]).expect("they have no conflicts")
    };
    FILES.get_or_init(load).clone()
}

/// The wish for a scenario at its own time.
pub fn wish(scenery: &str) -> Wish {
    Wish {
        scenery: scenery.to_owned(),
        seed: 11,
        ground: GroundDetail::Walk,
        ..Wish::default()
    }
}

/// A scenario, read once for all tests of a program.
pub fn content(scenery: &str) -> Arc<Content> {
    static KNOWN: Mutex<BTreeMap<String, Arc<Content>>> = Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().expect("no test died while reading");
    let read = || Content::load(files(), &wish(scenery), &Watch::new()).expect("it can be read");
    Arc::clone(known.entry(scenery.to_owned()).or_insert_with(read))
}

/// A vehicle by its name.
pub fn vehicle(simulation: &Simulation, name: &str) -> VehicleId {
    let found = simulation.vehicles().find(&name.to_lowercase());
    found
        .or_else(|| simulation.vehicles().find(name))
        .unwrap_or_else(|| panic!("there is no vehicle {name}"))
}

/// Goes on for so long.
pub fn run(simulation: &mut Simulation, seconds: f64) {
    for _ in 0..(seconds / FRAME).round() as u64 {
        simulation.step();
    }
}

/// How fast a vehicle goes \[km/h\], towards its front.
pub fn speed(simulation: &Simulation, id: VehicleId) -> f64 {
    let body = simulation.vehicles().fleet().vehicle(id);
    body.map_or(0.0, |body| body.state.body.velocity * 3.6)
}
