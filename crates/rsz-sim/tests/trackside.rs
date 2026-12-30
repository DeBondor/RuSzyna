// SPDX-License-Identifier: MPL-2.0
//! Track-side protection points (SHP magnets and ETCS balises): 3D model placement, memory-cell hiding, and real-scenery loading.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use rsz_core::PlayerId;
use rsz_core::glam::DVec3;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::trackside::point_models;
use rsz_sim::{Action, Rules, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

const TINY_T3D: &str = "\
submodel\n\
type: Mesh\n\
name: box\n\
parent: none\n\
diffuse: 200 200 200\n\
material: none\n\
numverts: 3\n\
0 0 0 0 1 0 0 0\n\
1 0 0 0 1 0 1 0\n\
0 0 1 0 1 0 0 1\n\
endsubmodel\n";

fn write_file(root: &std::path::Path, rel: &str, text: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, text).expect("write fixture");
}

#[test]
fn trackside_point_models_and_cell_hiding_work() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "models/etcs_balisa.t3d", TINY_T3D);
    write_file(dir.path(), "models/shp_magnes.t3d", TINY_T3D);
    let scn = "\
node -1 0 line1 track normal 500 1.435 0.25 25 20 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 500 0 0 0 0 endtrack
node -1 0 hide_cell memcell 0 0 0 show 0 0 none endmemcell
event hide_it updatevalues 0 hide_cell hide 0 0 endevent
event show_it updatevalues 0 hide_cell show 0 0 endevent
node -1 0 shp_1 trackpoint 0 0 50 track line1 facing along system shp model shp_magnes none offset 0 0 0 rotation 0 0 0 scale 1 1 1 endmodel endtrackpoint
node -1 0 bg_1 trackpoint 0 0 120 track line1 facing along system etcs kind signal signal sig_1 memcell hide_cell data release 20 data overlap 100 model etcs_balisa none offset 0 0 0 rotation 0 0 0 scale 1 1 1 endmodel endtrackpoint
";
    write_file(dir.path(), "scenery/etcs_test.scn", scn);

    let layer = Layer::scan(LayerSource::installation(dir.path())).expect("scan");
    let vfs = Vfs::new(vec![Arc::new(layer)]).expect("vfs");
    let wish = Wish {
        scenery: "etcs_test.scn".into(),
        ground: GroundDetail::None,
        ..Wish::default()
    };
    let content = Content::load(vfs, &wish, &Watch::new()).expect("load scenery");
    assert_eq!(content.points.points().len(), 2);

    let (models, missing) = point_models(&content);
    assert!(missing.is_empty(), "missing models: {missing:?}");
    let of = |name: &str| {
        let index = content
            .points
            .points()
            .iter()
            .position(|point| point.name == name)
            .expect("point exists");
        let places: Vec<_> = models
            .iter()
            .filter(|model| model.point == index)
            .map(|model| &model.place)
            .collect();
        (index, places)
    };

    let (shp_index, shp_models) = of("shp_1");
    assert_eq!(shp_models.len(), 1);
    let (bg_index, bg_models) = of("bg_1");
    // A signal encoder places a fixed balise and a switched balise 3 m apart
    assert_eq!(bg_models.len(), 2);
    let a = bg_models[0].transform.w_axis.truncate();
    let b = bg_models[1].transform.w_axis.truncate();
    assert!((a.distance(b) - 3.0).abs() < 1e-6);

    let mut simulation = Simulation::new(&content, Rules::default());
    let me = PlayerId(0);
    simulation.enter_alone("Tester", DVec3::new(0.0, 1.5, 0.0), 0.0);
    assert!(!simulation.is_point_hidden(shp_index));
    assert!(!simulation.is_point_hidden(bg_index));

    let hide = content.program.event("hide_it").expect("hide event");
    simulation.act(me, &Action::Event(hide)).expect("run hide");
    for _ in 0..5 {
        simulation.step();
    }
    assert!(simulation.is_point_hidden(bg_index));
    assert!(!simulation.is_point_hidden(shp_index));

    let show = content.program.event("show_it").expect("show event");
    simulation.act(me, &Action::Event(show)).expect("run show");
    for _ in 0..5 {
        simulation.step();
    }
    assert!(!simulation.is_point_hidden(bg_index));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn tomaszewo_etcs_trackpoints_load_with_models() {
    let Ok(folder) = std::env::var("RSZ_MASZYNA_DIR") else {
        return;
    };
    let folder = PathBuf::from(folder);
    if !folder.join("scenery/tomaszewo_eie1401.scn").exists() {
        return;
    }
    let layer = Layer::scan(LayerSource::installation(folder)).expect("scan MaSzyna");
    let vfs = Vfs::new(vec![Arc::new(layer)]).expect("vfs");
    let wish = Wish {
        scenery: "tomaszewo_eie1401.scn".into(),
        ground: GroundDetail::None,
        ..Wish::default()
    };
    let content = Content::load(vfs, &wish, &Watch::new()).expect("load Tomaszewo");
    assert!(
        content.points.points().len() >= 500,
        "expected Tomaszewo's 554 ETCS balise groups, got {}",
        content.points.points().len()
    );
    let (models, missing) = point_models(&content);
    assert!(
        models.len() >= content.points.points().len(),
        "expected at least one 3D balise model per ETCS point, got {}",
        models.len()
    );
    assert!(missing.is_empty(), "missing ETCS balise models: {missing:?}");
}
