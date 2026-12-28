// SPDX-License-Identifier: MPL-2.0
//! What the corner of a driver says of the line ahead, picture by picture, while the computer drives.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_app::content::files::{mount, own_world};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::screens::line::{Shown, Thing, What, coming};
use rsz_app::world::runner::{Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::running::facts::Wanted;
use rsz_app::world::{Act, Start, WorldMaker};
use rsz_input::{Command, InputEvent, Phase};

/// Somebody on the seat of a driver who looks at the line, and the computer drives.
fn begin(
    game: &Path,
    overlay: Option<&Path>,
    scenery: &str,
    vehicle: &str,
    time: Option<(u8, u8)>,
) -> Runner {
    let files = mount(game, overlay, None, false).expect("its files");
    let wish = Wish {
        scenery: scenery.into(),
        seed: 1,
        time,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
    let maker = RunningMaker {
        vehicle: Some(vehicle.to_owned()),
        ..RunningMaker::default()
    };
    let made = Box::new(maker)
        .make(&content, &Watch::default())
        .expect("a world");
    let Start::Cab(id, _) = made.start else {
        panic!("nobody drives {vehicle}")
    };
    let mut runner = Runner::new(made.world, made.start);
    let kind = Arc::clone(&runner.scene().vehicle(id).expect("it").kind);
    let form = rsz_app::stage::trains::form(&content, &kind, None);
    runner.order(Order::Form(kind, Arc::new(form)));
    runner.order(Order::Act(Act::Watch(Wanted {
        ahead: true,
        ..Wanted::default()
    })));
    go(&mut runner, 1.0);
    assert!(runner.scene().drives);
    for phase in [Phase::Press, Phase::Release] {
        let event = InputEvent::new(Command::AiDriverEnable, phase);
        runner.order(Order::Act(Act::Input(event)));
    }
    runner
}

fn go(runner: &mut Runner, seconds: f64) {
    let mut scenes = Vec::new();
    for _ in 0..(seconds * 20.0).round() as u32 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
    }
}

/// What the corner says in this picture.
fn told(runner: &Runner) -> Vec<Thing> {
    let scene = runner.scene();
    let (Some(driving), Some(facts)) = (scene.driving.as_deref(), scene.facts.ahead.as_deref()) else {
        return Vec::new();
    };
    let shown = Shown {
        facts,
        moment: scene.moment,
        speed: driving.speed.abs(),
        vehicle: true,
    };
    coming(&shown, 3)
}

/// How often what is said goes back, in as many pictures as so many seconds have: something seems farther away than before, or what was
/// passed is ahead again. Also the fastest the train went, km/h.
fn trembling(runner: &mut Runner, seconds: f64) -> (Vec<String>, f64) {
    let (mut scenes, mut faults, mut fastest) = (Vec::new(), Vec::new(), 0.0_f64);
    let mut last = told(runner);
    let mut left: Option<(Vec<What>, f64)> = None;
    let words = |all: &[Thing]| all.iter().map(|one| one.what.clone()).collect::<Vec<_>>();
    for _ in 0..(seconds * 60.0) as u32 {
        runner.advance(1.0 / 60.0, &mut scenes);
        scenes.clear();
        let (now, moment) = (told(runner), runner.scene().moment);
        let speed = runner.scene().driving.as_ref().map_or(0.0, |own| own.speed);
        fastest = fastest.max(speed);
        if words(&now) == words(&last) {
            for (now, before) in now.iter().zip(&last) {
                // a train may roll back by a little as it sets off
                if now.at > before.at + 0.05 && speed > 1.0 {
                    let (from, to) = (before.at, now.at);
                    faults.push(format!(
                        "{moment:.1} s: {:?} from {from:.2} to {to:.2} m",
                        now.what
                    ));
                }
            }
        } else {
            if let Some((before, when)) = &left
                && *before == words(&now)
                && moment - when < 1.0
            {
                faults.push(format!(
                    "{moment:.1} s: {before:?} again after {:?}",
                    words(&last)
                ));
            }
            left = Some((words(&last), moment));
        }
        last = now;
    }
    (faults, fastest)
}

#[test]
fn distances_only_shrink_and_what_was_passed_does_not_come_back() {
    let world = own_world().expect("our own world");
    let mut runner = begin(&world, None, "testowo_jazda.scn", "TEK4-007", Some((10, 3)));
    let (faults, fastest) = trembling(&mut runner, 400.0);
    assert!(fastest > 30.0, "it went {fastest:.0} km/h at most");
    assert!(
        faults.is_empty(),
        "{} times: {:#?}",
        faults.len(),
        &faults[..faults.len().min(12)]
    );
}

/// A scenery as it is, with more at its end, in a folder over the world.
fn overlay(folder: &Path, game: &Path, scenery: &str, more: &str) {
    let mut text = std::fs::read(game.join("scenery").join(scenery)).expect("the scenery");
    text.push(b'\n');
    text.extend(more.as_bytes());
    std::fs::create_dir_all(folder.join("scenery")).expect("the folder");
    std::fs::write(folder.join("scenery/zmieniona.scn"), text).expect("the scenery");
}

/// The next signal once the event of a key was set off: what is said of it, and whether its lamp blinks.
fn after_key(runner: &mut Runner, key: u8) -> (What, bool) {
    runner.order(Order::Act(Act::SceneryEvent(key)));
    go(runner, 1.0);
    let signal = told(runner).into_iter().find(|one| one.lamp.is_some());
    let signal = signal.expect("the signal before the train");
    (signal.what, signal.lamp.is_some_and(|(_, blinks)| blinks))
}

/// The driver looks at the line once the engine is ready.
fn until_a_signal_is_seen(runner: &mut Runner) {
    let ready = (0..120).any(|_| {
        go(runner, 1.0);
        told(runner).iter().any(|one| one.lamp.is_some())
    });
    assert!(ready, "no signal is ahead");
}

#[test]
fn the_substitute_signal_is_told_from_the_one_with_the_same_speeds() {
    let (folder, world) = (
        tempfile::tempdir().expect("a folder"),
        own_world().expect("our own world"),
    );
    let more = "event te_a_c1_sz_l lights 0 te_a_c1 0 0 1 0 2 endevent
        event te_a_c1_sz_v updatevalues 0 te_a_c1_sem SetVelocity 40 0 endevent
        event te_a_c1_sz1 multiple 0 none te_a_c1_sz_l te_a_c1_sz_v endevent
        event keyctrl06 multiple 0 none te_a_c1_sz1 endevent
        event keyctrl07 multiple 0 none te_a_c1_s1 endevent
        event keyctrl08 multiple 0 none te_a_c1_s13 endevent";
    overlay(folder.path(), &world, "testowo_jazda.scn", more);
    let mut runner = begin(&world, Some(folder.path()), "zmieniona.scn", "TEK4-007", None);
    until_a_signal_is_seen(&mut runner);
    let word = |word, blinks| (What::Word(word), blinks);
    assert_eq!(after_key(&mut runner, 6), word("ahead.substitute", true));
    assert_eq!(after_key(&mut runner, 7), word("ahead.stop", false));
    // the same speeds in its cell, and the white light is out
    assert_eq!(after_key(&mut runner, 8), (What::Limit(40.0), false));
    assert_eq!(after_key(&mut runner, 6), word("ahead.substitute", true));
}

#[test]
fn a_disc_says_whether_shunting_is_allowed() {
    let (folder, world) = (
        tempfile::tempdir().expect("a folder"),
        own_world().expect("our own world"),
    );
    let more = "event keyctrl06 multiple 0 none te_b_manewry endevent
        event keyctrl07 multiple 0 none te_b_manewry_koniec2 endevent
        event te_b_manewry_koniec2 multiple 0 none te_b_tm2_ms1 te_b_tm3_ms1 endevent";
    overlay(folder.path(), &world, "testowo_jazda.scn", more);
    let mut runner = begin(&world, Some(folder.path()), "zmieniona.scn", "TEK4-012", None);
    until_a_signal_is_seen(&mut runner);
    let may_go = |runner: &Runner| {
        let limit = runner.scene().driving.as_ref().and_then(|own| own.limit);
        limit.is_some_and(|limit| limit >= 1.0)
    };
    let word = |word| (What::Word(word), false);
    assert_eq!(after_key(&mut runner, 7), word("ahead.no_shunting"));
    assert!(!may_go(&runner));
    assert_eq!(after_key(&mut runner, 6), word("ahead.shunting"));
    go(&mut runner, 1.0);
    assert!(
        may_go(&runner),
        "nor does the alarm say that there is no leave to go"
    );
    assert_eq!(after_key(&mut runner, 7), word("ahead.no_shunting"));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn nothing_trembles_on_the_line_of_an_installation() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let of = |name: &str, usual: &str| std::env::var(name).unwrap_or_else(|_| usual.to_owned());
    let scenery = of("RSZ_AHEAD_SCENERY", "wrzosy_mhe62170.scn");
    let vehicle = of("RSZ_AHEAD_VEHICLE", "EP09-046'22");
    let seconds = of("RSZ_AHEAD_SECONDS", "500").parse().expect("seconds");
    let mut runner = begin(&game, None, &scenery, &vehicle, None);
    let (faults, fastest) = trembling(&mut runner, seconds);
    println!("{scenery}: {fastest:.0} km/h at most");
    assert!(fastest > 30.0, "it went {fastest:.0} km/h at most");
    assert!(
        faults.is_empty(),
        "{} times: {:#?}",
        faults.len(),
        &faults[..faults.len().min(12)]
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_substitute_signal_of_an_installation_is_told() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let of = |name: &str, usual: &str| std::env::var(name).unwrap_or_else(|_| usual.to_owned());
    let (scenery, signal) = (
        of("RSZ_AHEAD_SCENERY", "wrzosy_mhe62170.scn"),
        of("RSZ_AHEAD_SIGNAL", "wolica_t4"),
    );
    let vehicle = of("RSZ_AHEAD_VEHICLE", "EP09-046'22");
    let folder = tempfile::tempdir().expect("a folder");
    let more = format!(
        "event keyctrl06 multiple 0 none {signal}_sz1 endevent
        event keyctrl07 multiple 0 none {signal}_s1 endevent"
    );
    overlay(folder.path(), &game, &scenery, &more);
    let mut runner = begin(&game, Some(folder.path()), "zmieniona.scn", &vehicle, None);
    until_a_signal_is_seen(&mut runner);
    assert_eq!(after_key(&mut runner, 7), (What::Word("ahead.stop"), false));
    assert_eq!(after_key(&mut runner, 6), (What::Word("ahead.substitute"), true));
}
