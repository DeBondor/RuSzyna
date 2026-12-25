// SPDX-License-Identifier: MPL-2.0
//! A vehicle whose `.mmd` names a ladder program: it runs from the start, it is saved in the middle, and it goes on from there.

use std::path::Path;
use std::sync::Arc;

use rsz_core::{PlayerId, VehicleId};
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Action, FRAME, Rules, Saved, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// The steps of the doors, let out from the start, are shut off after five seconds: three and two of two timers.
const PROGRAM: &str = "\
ldi never\nout t1 k3000\nld t1\nout t2 k2000\nld t1\nani t2\nout out.doorstep.local\n";
const ENGINE: &str = "TEK4-007";

/// Our own world, whose locomotives have a program.
fn content() -> Arc<Content> {
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
    let above = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ladders");
    let folder = above.join("dynamic/testowo");
    std::fs::create_dir_all(&folder).expect("a folder for tests");
    let mmd = std::fs::read_to_string(own.join("dynamic/testowo/tek4.mmd")).expect("our locomotive");
    let mmd = mmd.replace("internaldata:", "internaldata:\nladderprogram: tek4.lad");
    std::fs::write(folder.join("tek4.mmd"), mmd).expect("it can be written");
    std::fs::write(folder.join("tek4.lad"), PROGRAM).expect("it can be written");
    let layers = [
        LayerSource::installation(own),
        LayerSource::addon("ladders", above),
    ];
    let layers = layers.map(|source| Arc::new(Layer::scan(source).expect("it is there")));
    let files = Vfs::new(layers.to_vec()).expect("a view");
    let wish = Wish {
        scenery: "testowo_jazda.scn".into(),
        seed: 11,
        ground: GroundDetail::Walk,
        ..Wish::default()
    };
    Content::load(files, &wish, &Watch::new()).expect("it can be read")
}

fn engine(simulation: &Simulation) -> VehicleId {
    let vehicles = simulation.vehicles();
    let found = vehicles
        .find(&ENGINE.to_lowercase())
        .or_else(|| vehicles.find(ENGINE));
    found.expect("the locomotive")
}

/// Whether the steps are let out, frame by frame.
fn steps(simulation: &mut Simulation, seconds: f64) -> Vec<bool> {
    let id = engine(simulation);
    let frames = (seconds / FRAME).round() as usize;
    let mut told = Vec::with_capacity(frames);
    for _ in 0..frames {
        simulation.step();
        let body = simulation.vehicles().fleet().vehicle(id).expect("it stays");
        told.push(body.state.doors.step_enabled);
    }
    told
}

#[test]
fn a_program_works_in_its_vehicle_and_goes_on_after_a_save() {
    let content = content();
    let mut simulation = Simulation::new(&content, Rules::default());
    let id = engine(&simulation);
    assert!(simulation.ladders_mut().get(id).is_some());
    let first = steps(&mut simulation, 2.0);
    assert!(first.iter().all(|on| *on), "too early");
    let bytes = simulation.save().expect("saved").to_bytes().expect("written");
    let rest = steps(&mut simulation, 5.0);
    let lit = rest.iter().filter(|on| **on).count() as f64 * FRAME;
    assert!((2.8..3.4).contains(&lit), "{lit} s with the steps");

    let saved = Saved::from_bytes(&bytes).expect("read");
    let mut other = Simulation::restore(&content, &saved).expect("it goes on");
    assert_eq!(steps(&mut other, 5.0), rest, "the timer goes on where it was");
}

#[test]
fn a_train_put_down_later_has_its_program_too() {
    let content = content();
    let mut simulation = Simulation::new(&content, Rules::default());
    let _ = simulation.enter_alone("somebody", rsz_core::glam::DVec3::ZERO, 0.0);
    let before = simulation.vehicles().ids();
    let track = "te_a_t3_0290";
    let text = format!(
        "trainset none {track} 150 0\nnode -1 0 TEK4-099 dynamic testowo none tek4 0 nobody 0 0 enddynamic\nendtrainset"
    );
    simulation
        .act(PlayerId(0), &Action::Spawn(text))
        .expect("there is room for it");
    let new = simulation
        .vehicles()
        .ids()
        .into_iter()
        .find(|id| !before.contains(id));
    let new = new.expect("it is there");
    assert!(simulation.ladders_mut().get(new).is_some());
}
