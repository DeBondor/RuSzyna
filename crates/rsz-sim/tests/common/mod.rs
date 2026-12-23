// SPDX-License-Identifier: MPL-2.0
//! What the tests share: the scenarios of `content/testowo`, read once.
#![allow(dead_code)] // each test takes its part

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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

/// The scenario with a walk, with its goods train standing ready to go backwards.
///
/// The speed of a trainset says which way it goes, also with 0.1 for one which stands ready, whatever cab its driver sits in
/// (`DirectionInitial`). The scenario has a driver in the rear cab and a speed to the front, so he would look the wrong way for ever.
/// Once the scenario says `-0.1` by itself, nothing changes here.
fn mended_scenery(folder: &Path) -> PathBuf {
    let text = std::fs::read_to_string(folder.join("scenery").join(WALK)).expect("the scenario is there");
    let mended = text.replace("te602 te_b_t2_3350 110 0.1", "te602 te_b_t2_3350 110 -0.1");
    let own = concat!("mended-", env!("CARGO_CRATE_NAME"));
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(own);
    std::fs::create_dir_all(root.join("scenery")).expect("a folder for tests");
    std::fs::write(root.join("scenery").join(WALK), mended).expect("the folder can be written");
    root
}

/// The files of our own world.
pub fn files() -> Vfs {
    static FILES: OnceLock<Vfs> = OnceLock::new();
    let load = || {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
        let mended = mended_scenery(&folder);
        let layer = Layer::scan(LayerSource::installation(folder)).expect("the content is there");
        let above = Layer::scan(LayerSource::addon("mended", mended)).expect("it was just written");
        Vfs::new(vec![Arc::new(layer), Arc::new(above)]).expect("the layers have different names")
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
