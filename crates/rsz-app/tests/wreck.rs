// SPDX-License-Identifier: MPL-2.0
//! A car hit by a train at the level crossing of Testowo, in the world of the game.

use std::path::Path;
use std::sync::Arc;

use rsz_app::content::files::{mount, own_world};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::world::WorldMaker;
use rsz_app::world::runner::Runner;
use rsz_app::world::running::RunningMaker;
use rsz_core::Pose;
use rsz_core::glam::DVec3;

/// Where the road goes over the rails.
const CROSSING: DVec3 = DVec3::new(-242.1, 4.52, 1100.8);

/// Two wagons which roll to the crossing by themselves.
const TRAIN: &str = "
trainset none te_t1_1420 75 60
node -1 0 train1 dynamic testowo twk1_oliwka twk1 0 nobody 3 0 enddynamic
node -1 0 train2 dynamic testowo twk1_oliwka twk1 0 nobody 0 0 enddynamic
endtrainset
";
/// A car which stands on the rails.
const CAR: &str = "
trainset none te_droga_przejazd_09 3.1 0
node -1 0 car dynamic testowo none auto 0 headdriver 0 0 enddynamic
endtrainset
";
/// Testowo with these vehicles in place of its own, and with a car, which it has not.
fn write_overlay(folder: &Path, vehicles: &str) {
    let own = own_world().expect("our own world");
    let text = std::fs::read_to_string(own.join("scenery/testowo_jazda.scn")).expect("the scenario");
    let start = text.find("trainset ").expect("its trains");
    let scenery = folder.join("scenery");
    std::fs::create_dir_all(&scenery).expect("a folder");
    let text = format!("{}{vehicles}", &text[..start]);
    std::fs::write(scenery.join("rsz_wreck.scn"), text).expect("it can be written");
    let cars = folder.join("dynamic/testowo");
    std::fs::create_dir_all(&cars).expect("a folder");
    let made = "Param. Category=road M=1100 Vmax=150 PWR=70\n\
        Dimensions: L=4.2 H=1.5 W=1.75 Cx=0.35\n\
        Wheels: D=0.62 AIM=180 Tw=1.7 Axle=A'1 Bd=2.6 Rmin=5\n\
        Brake: BrakeType=Hydraulic NBpA=2 MBF=1.4 MaxBP=0.5 BCN=4 BCR=0.2 BCD=0.2 BCM=2.0\n\
        BuffCoupl. CType=Bare\n\
        Cntrl. BrakeSystem=Individual BCPN=10 LocalBrake=HydraulicBrake MCPN=10 SCPN=4 IniCDelay=1.0 SCDelay=0.2\n\
        Light: Light=Accu LMaxVoltage=12 LCap=300 LRS=Generator LMaxCurrent=10\n\
        Power: EnginePower=Internal\n\
        Engine: EngineType=Dumb Ftmax=6000\n";
    std::fs::write(cars.join("auto.fiz"), made).expect("it can be written");
    std::fs::write(cars.join("auto.mmd"), "models: twk1.t3d\nendmodels\n").expect("it can be written");
}

fn runner(folder: &Path, vehicles: &str) -> Runner {
    write_overlay(folder, vehicles);
    let own = own_world().expect("our own world");
    let files = mount(&own, Some(folder), None, false).expect("its files");
    let wish = Wish {
        scenery: "rsz_wreck.scn".into(),
        seed: 1,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
    let made = Box::new(RunningMaker::default())
        .make(&content, &Watch::default())
        .expect("a world");
    Runner::new(made.world, made.start)
}

fn go(runner: &mut Runner, seconds: f64) {
    let mut scenes = Vec::new();
    for _ in 0..(seconds * 20.0).round() as u32 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
    }
}

/// Where a vehicle is drawn, and how fast it goes.
fn seen(runner: &Runner, name: &str) -> (Pose, f64) {
    let scene = runner.scene();
    let vehicle = scene.vehicles.iter().find(|vehicle| &*vehicle.name == name);
    let motion = &vehicle.expect("it is seen").motion;
    (motion.pose, motion.velocity.length())
}

fn up(pose: &Pose) -> DVec3 {
    pose.rotation * DVec3::Y
}

#[test]
fn a_car_is_thrown_off_the_crossing_and_lies_on_its_side() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut runner = runner(folder.path(), &format!("{TRAIN}{CAR}"));
    go(&mut runner, 0.5);
    let (before, _) = seen(&runner, "car");
    assert!(before.position.distance(CROSSING) < 5.0, "{before:?}");
    assert!(up(&before).y > 0.99);

    // some of the way over it is seen as well, not only the end
    let mut leaning = 0;
    for _ in 0..1200 {
        go(&mut runner, 0.05);
        let lean = up(&seen(&runner, "car").0).y;
        leaning += u32::from((0.2..0.9).contains(&lean));
    }
    let (after, speed) = seen(&runner, "car");
    assert!(leaning >= 2, "{leaning}");
    assert!(up(&after).y.abs() < 0.35, "on its side: {after:?}");
    assert!(speed < 0.01, "{speed}");
    let thrown = after.position - before.position;
    assert!(thrown.length() > 4.0, "{thrown}");
    // on the ground there, not under it nor over it
    assert!(thrown.y.abs() < 2.5, "{thrown}");
    // and the train went on along its rails
    let (train, _) = seen(&runner, "train1");
    assert!(
        up(&train).y > 0.99 && train.position.distance(CROSSING) > 20.0,
        "{train:?}"
    );
}
