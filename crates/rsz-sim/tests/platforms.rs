// SPDX-License-Identifier: MPL-2.0
//! A platform laid along a curve (`node … sweep … endsweep`) carries who stands on it, as the models do. All of it made up.

use std::path::Path;
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Rules, Simulation, walker_of};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// A block of 2.9 by 14 m, its top 1.6 m over its origin.
const SLAB: &str = include_str!("fixtures/script/engine.t3d");
const SCENERY: &str = "time 10:00 6:00 19:30 endtime
node -1 0 ground triangles grass
  -50 0 -50 0 1 0 0 0 end
  50 0 -50 0 1 0 0 0 end
  50 0 100 0 1 0 0 0
endtri
node -1 0 ground triangles grass
  -50 0 -50 0 1 0 0 0 end
  50 0 100 0 1 0 0 0 end
  -50 0 100 0 1 0 0 0
endtri
node -1 0 none sweep slab.t3d none offset -3 0 piece 0 0 0 0  0 0 0  0 0 0  0 0 42 0  0 endsweep
FirstInit
";

fn height_of_who_stands(at: DVec3, scenery: &str, name: &str) -> f64 {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("platforms-{name}"));
    // of an earlier run
    let _ = std::fs::remove_dir_all(&root);
    for (file, text) in [("models/slab.t3d", SLAB), ("scenery/halt.scn", scenery)] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder for tests");
        std::fs::write(path, text).expect("it can be written");
    }
    let layer = Layer::scan(LayerSource::installation(root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    let wish = Wish {
        scenery: "halt.scn".into(),
        seed: 7,
        ground: GroundDetail::Walk,
        ..Wish::default()
    };
    let content = Content::load(files, &wish, &Watch::new()).expect("it can be read");
    let mut simulation = Simulation::new(&content, Rules::default());
    let me = simulation.enter_alone("Somebody", at, 0.0);
    for _ in 0..300 {
        simulation.step();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    simulation.folk().feet(walker_of(me)).expect("they are there").y
}

#[test]
fn a_platform_laid_along_a_curve_carries_people() {
    let on = DVec3::new(3.0, 2.0, 20.0);
    let height = height_of_who_stands(on, SCENERY, "on");
    assert!((height - 1.6).abs() < 0.05, "{height}");
    let beside = height_of_who_stands(DVec3::new(-3.0, 0.5, 20.0), SCENERY, "beside");
    assert!(beside.abs() < 0.05, "{beside}");
}
