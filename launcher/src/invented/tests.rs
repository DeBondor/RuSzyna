// SPDX-License-Identifier: MPL-2.0

use rsz_launcher_core::addons::Archive;
use rsz_launcher_core::library::VehicleQuery;
use rsz_launcher_core::text::Level;

use super::*;
use crate::answer;

fn open(stand: Stand) -> Invented {
    Invented::open(Invention {
        home: PathBuf::new(),
        stand,
        size: Size::SMALL,
        language: Language::Polish,
        drive: Duration::ZERO,
    })
    .unwrap()
}

fn asked(world: &Invented, request: Request) -> Result<Response> {
    world.handle(request, &Cancel::default(), &|_| ())
}

#[track_caller]
fn ask(world: &Invented, request: Request) -> Response {
    world
        .handle(request, &Cancel::default(), &|_| ())
        .unwrap_or_else(|failure| panic!("{failure}"))
}

#[test]
fn the_game_is_whole_and_its_trains_can_be_driven() {
    let world = open(Stand::Ready);
    let state = answer!(asked(&world, Request::State {}), Response::State(state) => state).unwrap();
    let game = state.game.expect("the game is chosen");
    let worst = game.found.check.findings.iter().map(|notice| notice.level).max();
    assert!(
        worst.is_none_or(|level| level < Level::Warning),
        "{:?}",
        game.found.check.findings
    );
    assert!(!state.first_start && state.can_play && !state.player.name.is_empty());

    let library =
        answer!(asked(&world, Request::Library { reload: false }), Response::Library(library) => library);
    let library = library.unwrap();
    assert!(library.notices.is_empty(), "{:?}", library.notices);
    assert!(library.sceneries >= Size::SMALL.sceneries && library.drivable > 5 && library.vehicles == 28);

    let all = Request::Sceneries {
        search: String::new(),
        drivable: false,
    };
    let rows = answer!(asked(&world, all), Response::Sceneries(rows) => rows).unwrap();
    for row in &rows {
        let file = row.file.clone();
        let view =
            answer!(asked(&world, Request::Scenery { file }), Response::Scenery(view) => view).unwrap();
        assert!(!view.title.is_empty() && !view.trains.is_empty(), "{}", view.file);
        for train in &view.trains {
            assert_eq!(train.unknown, 0, "{}: {:?}", view.file, train.train.cars);
            assert!(train.mass > 30_000.0 && train.length > 9.0);
            assert!(!train.train.description.is_empty(), "{}", view.file);
            if let Some(name) = train
                .train
                .timetable
                .clone()
                .filter(|name| !name.to_lowercase().starts_with("lt"))
            {
                let table =
                    answer!(asked(&world, Request::Timetable { name }), Response::Timetable(table) => table);
                assert!(table.unwrap().stops.len() >= 4);
            }
        }
    }
    let page =
        answer!(asked(&world, Request::Vehicles(VehicleQuery::default())), Response::Vehicles(page) => page);
    let page = page.unwrap();
    assert!(page.total >= 28 * Size::SMALL.skins);
    let path = page
        .hits
        .iter()
        .find_map(|hit| hit.skin.picture.clone())
        .expect("there are pictures");
    let small =
        answer!(asked(&world, Request::Picture { path, side: Some(200) }), Response::File(file) => file);
    assert!(small.unwrap().is_file());
}

#[test]
fn an_archive_can_be_looked_into_and_installed() {
    let world = open(Stand::Ready);
    let addons = answer!(asked(&world, Request::Addons {}), Response::Addons(view) => view).unwrap();
    assert_eq!(addons.addons.len(), 3);
    let files = acts::archives(&world.of.home.join("archives")).unwrap();
    let plan = |number: usize| {
        let request = Request::InspectAddon(Archive {
            path: files[number].clone(),
            ..Archive::default()
        });
        answer!(asked(&world, request), Response::Plan(plan) => plan).unwrap()
    };
    assert_eq!(plan(3).installed.as_deref(), Some("1.2"));
    assert!(plan(3).installable && !plan(3).asks_for_scripts);
    assert!(plan(4).asks_for_scripts, "{:?}", plan(4));
    assert!(plan(4).conflict_count > 0);
}

#[test]
fn stands_differ() {
    let state =
        |world: &Invented| answer!(asked(world, Request::State {}), Response::State(state) => state).unwrap();
    assert!(state(&open(Stand::First)).first_start);
    let none = state(&open(Stand::NoGame));
    assert!(!none.first_start && none.game.is_none());
    let crash = open(Stand::Crash);
    assert!(state(&crash).crash.is_some());
    ask(
        &crash,
        Request::Repair {
            repair: Repair::ForgetFailures,
        },
    );
    assert!(state(&crash).crash.is_none());
    let error = open(Stand::Error);
    assert!(!state(&error).version.is_empty());
    assert!(
        error
            .handle(Request::Addons {}, &Cancel::default(), &|_| ())
            .is_err()
    );
    let broken = open(Stand::Broken);
    assert!(
        broken
            .handle(Request::State {}, &Cancel::default(), &|_| ())
            .is_err()
    );
    let folder = broken.of.home.clone();
    assert!(folder.is_dir());
    drop(broken);
    assert!(!folder.exists(), "a folder of its own goes with it");
}

#[test]
fn loading_waits_until_it_is_told_to_stop() {
    let world = open(Stand::Loading);
    let stopped = Cancel::default();
    stopped.cancel();
    assert!(world.handle(Request::Addons {}, &stopped, &|_| ()).is_err());
}

#[test]
fn the_black_box_has_something_to_tell() {
    let world = open(Stand::Ready);
    let records = |request| world.records(request, &Cancel::default(), &|_| ()).unwrap();
    let Response::Profile(profile) = ask(&world, Request::Profile {}) else {
        panic!("not a profile")
    };
    let mut watched = 0;
    for row in &profile.drives {
        let id = row.drive.id.clone();
        let Ok(answer) = world.records(RecordRequest::Drive { id }, &Cancel::default(), &|_| ()) else {
            continue;
        };
        let RecordResponse::Drive(view) = answer else {
            panic!("not a drive")
        };
        watched += 1;
        let log = &view.details.log;
        assert!(view.details.score.is_some() && !log.stops.is_empty() && !view.details.events.is_empty());
        assert!(crate::logic::log::chart(log.trace.points()).is_some_and(|chart| !chart.limits.is_empty()));
    }
    assert!((5..profile.drives.len()).contains(&watched), "{watched}");

    let RecordResponse::Recordings(view) = records(RecordRequest::Recordings {}) else {
        panic!("not recordings")
    };
    assert_eq!(view.recordings.len(), 4);
    let belong = view.recordings.iter().filter(|one| one.drive.is_some()).count();
    assert_eq!(belong, 3);
    let name = view.recordings[0].name.clone();
    let RecordResponse::Drive(view) = records(RecordRequest::Recording { name }) else {
        panic!("not a drive")
    };
    assert!(
        view.details.log.complete && view.details.log.kilometres > 1.0,
        "{view:?}"
    );
    assert!(crate::logic::log::chart(view.details.log.trace.points()).is_some());

    let RecordResponse::Crashes(crashes) = records(RecordRequest::Crashes {}) else {
        panic!("not crashes")
    };
    assert_eq!(crashes.len(), 2);
}
