// SPDX-License-Identifier: MPL-2.0
//! The line as the game has it: switches which move in the running world, a scenery read from the cache, and all that the trial scenery
//! `content/proba` has and no installed one.

use std::path::Path;
use std::sync::Arc;

use rsz_app::content::files::{mount, own_world};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::stage::line::built;
use rsz_app::world::runner::{Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::{Act, WorldMaker};
use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_track::look::Level;
use rsz_vfs::UserDir;

fn load(scenery: &str, kept: Option<UserDir>) -> Arc<Content> {
    let world = own_world().expect("our own world");
    let trial = world.with_file_name("proba");
    let files = mount(&world, Some(&trial), None, false).expect("its files");
    let wish = Wish {
        scenery: scenery.into(),
        kept,
        simulated: true,
        seed: 1,
        ..Wish::default()
    };
    Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"))
}

fn run(content: &Arc<Content>) -> Runner {
    let made = Box::new(RunningMaker::default())
        .make(content, &Watch::default())
        .expect("a world");
    Runner::new(made.world, made.start)
}

fn track(content: &Content, name: &str) -> TrackId {
    content.network.find(name).expect("the track")
}

#[test]
fn the_blades_of_a_switch_go_over_step_by_step() {
    let content = load("proba_linia.scn", None);
    let mut runner = run(&content);
    let points = track(&content, "pr_zwr");
    let looks = |runner: &Runner| {
        let state = runner.scene().tracks.clone();
        state.and_then(|state| Some(state.tracks.get(&points)?.blades))
    };
    let before = looks(&runner).unwrap_or(content.network.blades(points));
    runner.order(Order::Act(Act::SceneryEvent(1)));
    let (mut scenes, mut seen) = (Vec::new(), vec![before.offset]);
    for _ in 0..600 {
        runner.advance(0.01, &mut scenes);
        if let Some(blades) = looks(&runner)
            && blades.offset != seen[seen.len() - 1]
        {
            seen.push(blades.offset);
        }
        scenes.clear();
    }
    // 20 cm at 10 cm/s in frames of 20 ms
    assert!(seen.len() > 50, "{} places on the way", seen.len());
    let up = seen[seen.len() - 1] > seen[0];
    assert!(seen.windows(2).all(|two| (two[1] > two[0]) == up), "{seen:?}");
    assert!(seen.windows(2).all(|two| (two[1] - two[0]).abs() < 0.005));
    let last = looks(&runner).expect("it was thrown");
    assert!(!last.moving() && last.offset != before.offset);
    // and nothing is told anew once it lies
    let still = runner.scene().tracks.clone().expect("the state");
    runner.advance(0.1, &mut scenes);
    let now = runner.scene().tracks.clone().expect("the state");
    assert!(Arc::ptr_eq(&still, &now));
    // the blades are drawn where they lie
    let middle = content.network.track(points).expect("it").middle;
    let drawn = |blades| content.look.moving(points, blades, Level::Near, middle).vertices;
    assert!(!drawn(&before).is_empty());
    assert_ne!(drawn(&before), drawn(&last));
}

#[test]
fn a_scenery_read_from_the_cache_is_the_same() {
    let folder = tempfile::tempdir().expect("a folder");
    let kept = || UserDir::open(folder.path(), &[]).ok();
    let texts = load("testowo_jazda.scn", None);
    let first = load("testowo_jazda.scn", kept());
    let files = |path: &Path| std::fs::read_dir(path).expect("the folder").count();
    assert_eq!(files(&folder.path().join("sceneries")), 1);
    let second = load("testowo_jazda.scn", kept());
    let place = DVec3::new(2.0, 5.0, -200.0);
    for other in [&first, &second] {
        assert_eq!(*other.entries, *texts.entries);
        assert_eq!(other.ground.triangles(), texts.ground.triangles());
        assert_eq!(other.network.tracks().len(), texts.network.tracks().len());
        assert_eq!(other.trains.len(), texts.trains.len());
        assert_eq!(other.ground.height(place, 50.0), texts.ground.height(place, 50.0));
        assert!(other.ground.height(place, 50.0).is_some());
        let squares = |content: &Content| content.ground.squares().collect::<Vec<_>>();
        assert_eq!(squares(other), squares(&texts));
        // the ground stays in the cache
        assert_eq!(other.ground.bytes().0, 0);
    }
    // the simulation is made of the same reading
    let simulated = second.take_simulated().expect("it was wished for");
    let simulated = simulated.thread.join().expect("the thread").expect("a scenery");
    assert_eq!(simulated.network.tracks().len(), texts.network.tracks().len());
    let mut heights = 0;
    let level = rsz_core::glam::DVec2::new(place.x, place.z);
    simulated.ground.near(level, level + 1.0, |_, _| heights += 1);
    assert!(heights > 0);
}

#[test]
fn everything_of_the_trial_line_is_there() {
    let content = load("proba_linia.scn", None);
    assert_eq!(content.report.faults.0, 0, "the trial scenery has no faults");
    let line = content.structures.line.as_ref().expect("a line by types");
    assert_eq!(line.catenary.suspensions.len(), 20);
    assert!(line.poles.instances.len() >= 20);
    assert_eq!(content.structures.power.poles.len(), 6);
    assert_eq!(content.structures.power_spans().count(), 5);
    assert_eq!(
        (content.roads.roads().len(), content.roads.junctions().len()),
        (4, 1)
    );

    let built = built::Built::new(&content);
    let mut triangles = Vec::new();
    for detail in rsz_track::catenary::Detail::ALL {
        let orders = (0..).map_while(|number| built.order(number));
        let count = |order: built::Order| built::make(&content, &order, detail).triangles();
        triangles.push(orders.map(count).sum::<usize>());
    }
    assert!(
        triangles[0] > triangles[1] && triangles[1] > triangles[2] && triangles[2] > 0,
        "{triangles:?}"
    );

    // the ballast of the second and the third track pass into each other
    let chunks = 0..content.look.chunks().len() as u32;
    let passing = chunks.flat_map(|chunk| {
        let made = content.look.build(rsz_track::look::ChunkId(chunk), Level::Near);
        made.ballast.into_iter().filter(|bed| !bed.passing.is_empty())
    });
    assert!(passing.count() >= 2);
}

#[test]
fn a_turntable_turns_and_a_track_buckles() {
    let content = load("proba_linia.scn", None);
    let mut runner = run(&content);
    let (table, straight) = (track(&content, "pr_obrotnica"), track(&content, "pr_t1"));
    runner.order(Order::Act(Act::SceneryEvent(3)));
    runner.order(Order::Act(Act::SceneryEvent(4)));
    let mut scenes = Vec::new();
    let mut angles = Vec::new();
    for _ in 0..400 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
        let state = runner.scene().tracks.clone();
        let turn = state.as_ref().and_then(|state| state.tracks.get(&table)?.turn);
        angles.extend(turn.map(|turn| turn.angle));
    }
    let last = *angles.last().expect("it turned");
    assert!((last - 90.0).abs() < 0.5, "{last}");
    assert!(angles.windows(2).any(|two| two[0] != two[1]), "not at once");
    let own = content.network.track(table).expect("it");
    let state = runner.scene().tracks.clone().expect("the state");
    let place = rsz_app::stage::land::turned(own, state.tracks[&table].turn);
    // what lay along z lies along x now, about the same middle
    let end = place.transform_vector3(DVec3::Z);
    assert!(end.x.abs() > 0.999, "{end}");
    assert!((place.w_axis.truncate() - own.middle).length() < 1e-6);
    assert!(state.tracks[&straight].buckle.is_some());
}
