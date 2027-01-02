// SPDX-License-Identifier: MPL-2.0
//! Automatic couplers which catch by themselves: the driver counts his train again, though no one told him.

use std::path::Path;
use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{FRAME, Rules, Simulation};
use rsz_vehicle_def::fiz::Couplings;
use rsz_vfs::{Layer, LayerSource, Vfs};

const LINE: &str = "node -1 0 line track normal 2000 1.435 0.25 25 20 0 flat unvis
  0 0 0 0  0 0 0  0 0 0  0 0 2000 0  0
endtrack
FirstInit
trainset none line 500 0
node -1 0 ENGINE dynamic made none engine 0 headdriver 0 0 enddynamic
endtrainset
trainset none line 480 0
node -1 0 WAGON dynamic made none wagon 0 nobody 0 20 coal enddynamic
endtrainset
";

/// An engine with its driver and a wagon some metres behind it, both with couplers of this kind.
fn line(name: &str, kind: &str) -> Arc<Content> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("couplers-{name}"));
    // of an earlier run
    let _ = std::fs::remove_dir_all(&root);
    let with = |text: &str| text.replace("CType=Screw", &format!("CType={kind}"));
    let engine = with(include_str!(
        "../../rsz-physics/src/diesel/fixtures/diesel_shunter.fiz"
    ));
    let wagon = with(include_str!("fixtures/script/wagon.fiz"));
    for (file, text) in [
        ("dynamic/made/engine.fiz", engine.as_str()),
        (
            "dynamic/made/engine.mmd",
            include_str!("fixtures/script/engine.mmd"),
        ),
        (
            "dynamic/made/engine.t3d",
            include_str!("fixtures/script/engine.t3d"),
        ),
        ("dynamic/made/wagon.fiz", wagon.as_str()),
        ("dynamic/made/wagon.mmd", "models: wagon.t3d\nendmodels\n"),
        ("scenery/line.scn", LINE),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder for tests");
        std::fs::write(path, text).expect("it can be written");
    }
    let layer = Layer::scan(LayerSource::installation(root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    let wish = Wish {
        scenery: "line.scn".into(),
        seed: 7,
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    };
    Content::load(files, &wish, &Watch::new()).expect("it can be read")
}

fn vehicle(simulation: &Simulation, name: &str) -> VehicleId {
    let vehicles = simulation.vehicles();
    let found = vehicles.find(&name.to_lowercase());
    found.or_else(|| vehicles.find(name)).expect("the scenery has it")
}

/// The wagon rolls up to the engine: whether the two hang together then, and how many vehicles the driver counts.
fn met(name: &str, kind: &str) -> (bool, u32) {
    let rules = Rules {
        threads: Some(1),
        ..Rules::default()
    };
    let mut simulation = Simulation::new(&line(name, kind), rules);
    let (engine, wagon) = (vehicle(&simulation, "ENGINE"), vehicle(&simulation, "WAGON"));
    let counted = |simulation: &Simulation| {
        simulation
            .drivers()
            .get(engine)
            .expect("he drives")
            .train
            .vehicles
    };
    simulation.step();
    assert_eq!(counted(&simulation), 1);
    for _ in 0..(20.0 / FRAME) as u32 {
        simulation.push_train(wagon, 0.8);
        simulation.step();
        if joined(&simulation, wagon) {
            break;
        }
    }
    // he hasn't been asked for anything since
    simulation.step();
    (joined(&simulation, wagon), counted(&simulation))
}

fn joined(simulation: &Simulation, id: VehicleId) -> bool {
    let body = simulation.vehicles().fleet().vehicle(id).expect("there");
    let mut couplers = body.state.couplers.0.iter();
    couplers.any(|coupler| coupler.couplings != Couplings::default())
}

#[test]
fn the_driver_counts_what_an_automatic_coupler_caught() {
    assert_eq!(met("automatic", "Automatic"), (true, 2));
    // others only touch
    assert_eq!(met("screw", "Screw"), (false, 1));
}
