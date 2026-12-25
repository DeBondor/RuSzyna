// SPDX-License-Identifier: MPL-2.0
//! Models which bend by bones in the running game: the crane of Testowo, set to work by its events, and a pantograph shown by a clip.

use std::path::Path;
use std::sync::Arc;

use rsz_app::content::files::{mount, own_world};
use rsz_app::content::models::{ModelInfo, Purpose, load};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::world::runner::{Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::{Scene, VehicleModel};
use rsz_app::world::{Act, Start, WorldMaker};
use rsz_core::InstanceId;
use rsz_core::glam::Vec3;
use rsz_model::rig::Pose;

const CRANE: &str = "models/testowo/zuraw";

fn runner(game: &Path, scenery: &str) -> (Arc<Content>, Runner) {
    let files = mount(game, None, None, false).expect("its files");
    let wish = Wish {
        scenery: scenery.into(),
        seed: 1,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
    let made = Box::new(RunningMaker::default())
        .make(&content, &Watch::default())
        .expect("a world");
    let start: Start = made.start;
    (content, Runner::new(made.world, start))
}

fn go(runner: &mut Runner, seconds: f64) {
    let mut scenes = Vec::new();
    for _ in 0..(seconds * 20.0).round() as u32 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
    }
}

/// What the game knows of the crane.
fn crane(content: &Content) -> (InstanceId, Arc<ModelInfo>) {
    let models = &content.places.models;
    let is_it = |name: &rsz_scenery::Name| name.eq_ignore_ascii_case("te_zuraw");
    let number = models
        .iter()
        .position(|model| model.name.as_ref().is_some_and(is_it));
    let number = number.expect("it stands beside the siding");
    let path = models[number].path.as_deref();
    assert_eq!(path, Some(CRANE));
    let materials = &content.materials;
    let read = load(
        &content.files,
        materials,
        CRANE,
        "textures/testowo/",
        Purpose::Scenery,
        &content.diagnostics,
    );
    (InstanceId::from(number), read.expect("a sound file").info)
}

/// Where the tip of the jib is, in the frame of the crane.
fn tip(scene: &Scene, id: InstanceId, info: &ModelInfo) -> Vec3 {
    let rig = info.rig.as_ref().expect("its clip and its channel");
    let movement = scene.models.get(&id).map(|change| change.movement.clone());
    let mut pose = Pose::new(&info.tree);
    movement
        .unwrap_or_default()
        .animator(rig)
        .apply(rig, scene.moment, &mut pose);
    let places = info.tree.pose(&Default::default(), |id| pose.motion(id));
    let jib = info.tree.find("wysiegnik").expect("the bone of the jib");
    places[jib.index()].transform_point3(Vec3::Z * 6.35)
}

#[test]
fn events_lift_and_turn_the_crane() {
    let (content, mut runner) = runner(&own_world().expect("our own world"), "testowo_spacer.scn");
    let (id, info) = crane(&content);
    assert!(!info.is_still() && info.moves_by_itself(), "it has a channel");
    go(&mut runner, 0.5);
    let rest = Vec3::new(0.0, 3.1, 6.7);
    let at = |runner: &Runner| tip(runner.scene(), id, &info);
    assert!(at(&runner).distance(rest) < 1e-3);
    runner.order(Order::Act(Act::SceneryEvent(6)));
    go(&mut runner, 2.0);
    let halfway = at(&runner);
    assert!(halfway.y > 5.0 && halfway.y < 7.0, "{halfway}");
    go(&mut runner, 4.0);
    let high = at(&runner);
    assert!(high.y > 7.8, "{high}");
    runner.order(Order::Act(Act::SceneryEvent(7)));
    go(&mut runner, 3.5);
    let aside = at(&runner);
    assert!(aside.x < -4.0 && aside.z.abs() < 0.1, "{aside}");
    go(&mut runner, 12.0);
    assert!(at(&runner).distance(rest) < 1e-2, "it is back: {}", at(&runner));
    // a click on it does the same as the action of the scenery
    let action = Box::new(rsz_sim::Action::Click {
        model: id,
        shift: false,
    });
    runner.order(Order::Act(Act::Do { action, afar: true }));
    go(&mut runner, 6.0);
    assert!(at(&runner).y > 7.8, "{}", at(&runner));
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("a folder").flatten() {
        let (path, to) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            copy(&path, &to);
        } else {
            std::fs::copy(&path, &to).expect("a copy");
        }
    }
}

/// Makes a world in which the locomotive has the model of the crane, whose clip shows its first pantograph; for the second one there is
/// none.
fn world_with_clips(home: &Path) {
    copy(&own_world().expect("our own world"), home);
    let mut model = std::fs::read(home.join(format!("{CRANE}.ng3d"))).expect("the crane");
    let clip = b"Podnoszenie";
    let place = model.windows(clip.len()).position(|bytes| bytes == clip);
    let place = place.expect("the name of its clip");
    model[place..place + clip.len()].copy_from_slice(b"pantograf_1");
    let folder = home.join("dynamic/testowo");
    std::fs::write(folder.join("tek4.ng3d"), model).expect("a model");
    let mmd = std::fs::read_to_string(folder.join("tek4.mmd")).expect("its .mmd");
    let mmd = mmd.replacen(
        "  animdoorprefix:",
        "  animpantclipprefix: pantograf_\n  animdoorprefix:",
        1,
    );
    assert!(mmd.contains("animpantclipprefix"));
    std::fs::write(folder.join("tek4.mmd"), mmd).expect("its .mmd");
}

#[test]
fn a_clip_shows_a_pantograph() {
    let home = tempfile::tempdir().expect("a folder");
    world_with_clips(home.path());
    let (_, mut runner) = runner(home.path(), "testowo_spacer.scn");
    let clips = |scene: &Scene| -> Vec<(String, f32)> {
        let engines = scene
            .vehicles
            .iter()
            .filter(|own| own.kind.type_name.eq_ignore_ascii_case("tek4"));
        let parts = engines.flat_map(|vehicle| vehicle.parts.iter());
        parts
            .filter_map(|part| {
                let share = part.clip?;
                assert_eq!(part.model, VehicleModel::Main);
                Some((part.submodel.to_string(), share))
            })
            .collect()
    };
    let first = clips(runner.scene());
    assert!(
        !first.is_empty() && first.iter().all(|(name, _)| name == "pantograf_1"),
        "{first:?}"
    );
    // the drivers of the program raise them
    let mut shares: Vec<f32> = Vec::new();
    for _ in 0..120 {
        go(&mut runner, 0.5);
        shares.extend(clips(runner.scene()).iter().map(|(_, share)| *share));
    }
    let highest = shares.iter().copied().fold(0.0, f32::max);
    assert!(highest > 0.3 && highest <= 1.0, "{highest}");
    assert!(
        shares.iter().any(|share| *share > 0.0 && *share < highest * 0.8),
        "it takes its time"
    );
}
