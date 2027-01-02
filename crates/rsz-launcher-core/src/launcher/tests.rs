// SPDX-License-Identifier: MPL-2.0

use std::fs;
use std::io::Write;
use std::sync::Mutex;

use proptest::prelude::*;
use serde_json::{Value as Json, json};

use super::*;
use crate::addons::{Archive, ScriptChoice};
use crate::classic::Consent;
use crate::diagnosis::Repair;
use crate::play::Start;
use crate::profile::{Drive, Drives, ExportFormat};
use crate::sessions::Server;
use crate::text::Level;
use crate::train::{Car, NO_ROOM, TrainPlace};
use crate::updates::UpdateWay;

const SCENARIO: &str = "//$n The line\n//$d About it\n//$f pl docs/line.txt Read this\ntrainset none t1 0 0\n//$o Morning goods\n\
    node -1 0 loco dynamic made/fox f1 fox 0 headdriver 3 0 enddynamic\nnode -1 0 w dynamic made/box b1 box 0 nobody 0 10 coal enddynamic\n\
    endtrainset\nFirstInit\n";

struct Setup {
    folder: tempfile::TempDir,
    launcher: Launcher,
}

fn setup() -> Setup {
    let folder = tempfile::tempdir().unwrap();
    let game = folder.path().join("game");
    for (name, text) in [
        ("scenery/a.scn", SCENARIO),
        ("scenery/other.scn", ""),
        ("docs/line.txt", "za\u{17c}\u{f3}\u{142}\u{107}"),
        ("docs/bad.exe", "MZ"),
        (
            "dynamic/made/fox/fox.fiz",
            "Param. Category=train M=80000 Vmax=125\nLoad: MaxLoad=0\n",
        ),
        (
            "dynamic/made/fox/textures.txt",
            "!=e,fox\nf1=fox,F,fox\nf2=fox,F,fox\n",
        ),
        (
            "dynamic/made/box/box.fiz",
            "Param. Category=train M=20000 Vmax=100\nLoad: LoadAccepted=coal MaxLoad=60\n",
        ),
        ("models/a.t3d", "x"),
        ("textures/a.txt", "x"),
        ("sounds/a.ogg", "x"),
        ("data/load_weights.txt", "coal 1000\n"),
        ("fonts/a", "x"),
        ("eu07.ini", "sound.volume 0.5\n"),
    ] {
        let path = game.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let options = Options {
        home: Some(folder.path().join("home")),
        places: Some(Places::default()),
        system_language: Some("en_US".to_owned()),
        reach: Some(rsz_net::Reach::Localhost),
        // no test looks for controllers or ports
        devices: crate::devices::DeviceSource::Given {
            pads: vec![crate::devices::invented_pad(0, "Made Pad")],
            ports: vec!["COM3".to_owned()],
        },
        ..Options::default()
    };
    Setup {
        launcher: Launcher::open(options).unwrap(),
        folder,
    }
}

impl Setup {
    fn chosen() -> Self {
        let setup = setup();
        setup.ask(Request::ChooseGame {
            path: setup.folder.path().join("game/scenery"),
        });
        setup
    }

    fn try_ask(&self, request: Request) -> Result<Response> {
        self.launcher
            .handle(request, Asker::new(&Cancel::default(), &|_| {}))
    }

    #[track_caller]
    fn ask(&self, request: Request) -> Response {
        self.try_ask(request)
            .unwrap_or_else(|failure| panic!("{failure}"))
    }

    /// What a failure says.
    #[track_caller]
    fn refused(&self, request: Request) -> String {
        self.try_ask(request).expect_err("this has to fail").message.key
    }
}

/// The data of a response as JSON, which is what others see.
fn data(response: &Response) -> Json {
    serde_json::to_value(response).unwrap()["data"].take()
}

fn request(json: Json) -> Request {
    serde_json::from_value(json).unwrap()
}

#[test]
fn the_first_start() {
    let setup = setup();
    let state = data(&setup.ask(Request::State {}));
    assert_eq!(
        (&state["first_start"], &state["game"], &state["language"]),
        (&json!(true), &json!(null), &json!("en"))
    );
    assert_eq!(
        setup.refused(request(json!({"do": "sceneries"}))),
        "error.no_game"
    );
    assert_eq!(
        setup.refused(Request::ChooseGame {
            path: setup.folder.path().join("home")
        }),
        "find.not_a_game"
    );
    let state = data(&setup.ask(Request::ChooseGame {
        path: setup.folder.path().join("game"),
    }));
    assert_eq!(state["game"]["source"], "chosen");
    assert_eq!(state["game"]["check"]["sceneries"], 2);
    let state = data(&setup.ask(request(
        json!({"do": "begin", "language": "pl", "experience": "first_time"}),
    )));
    assert_eq!(
        (&state["first_start"], &state["language"]),
        (&json!(false), &json!("pl"))
    );
    let settings = data(&setup.ask(Request::Settings {}));
    assert_eq!(settings["realism"], "easy");
    // files of the player inside of the game are refused
    let inside = Options {
        home: Some(setup.folder.path().join("game/home")),
        places: Some(Places::default()),
        ..Options::default()
    };
    let launcher = Launcher::open(inside).unwrap();
    let path = setup.folder.path().join("game");
    let failure = launcher
        .handle(
            Request::ChooseGame { path },
            Asker::new(&Cancel::default(), &|_| {}),
        )
        .unwrap_err();
    assert_eq!(failure.message.key, "diagnosis.folders_in_game");
}

#[test]
fn sceneries_vehicles_and_documents() {
    let setup = Setup::chosen();
    let library = data(&setup.ask(Request::Library { reload: false }));
    assert_eq!(
        (&library["sceneries"], &library["drivable"], &library["skins"]),
        (&json!(2), &json!(1), &json!(2))
    );
    assert_eq!(library["kinds"][0]["name"]["pl"], "Lokomotywy elektryczne");
    let count = |json: Json| data(&setup.ask(request(json))).as_array().unwrap().len();
    assert_eq!(count(json!({"do": "sceneries"})), 2);
    assert_eq!(count(json!({"do": "sceneries", "drivable": true})), 1);
    assert_eq!(count(json!({"do": "sceneries", "search": "GÓODŚ fox"})), 1);
    assert_eq!(count(json!({"do": "sceneries", "search": "goods passenger"})), 0);

    let scenery = data(&setup.ask(Request::Scenery { file: "A".to_owned() }));
    let train = &scenery["trains"][0];
    assert_eq!(
        (&train["mass"], &train["load"], &train["unknown"]),
        (&json!(100_000.0), &json!(10_000.0), &json!(0))
    );
    let document = scenery["documents"][0]["path"].as_str().unwrap().to_owned();
    let read = data(&setup.ask(Request::Document {
        path: document,
        addon: None,
    }));
    assert_eq!(read["text"], "zażółć");
    let document = |path: &str| {
        setup.refused(Request::Document {
            path: path.to_owned(),
            addon: None,
        })
    };
    assert_eq!(document("docs/bad.exe"), "library.not_a_document");
    assert_eq!(document("../home/settings/launcher.json"), "library.no_document");

    let found = data(&setup.ask(request(json!({"do": "vehicles", "search": "f2"}))));
    assert_eq!(found["total"], 1);
    let id = found["hits"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        data(&setup.ask(Request::Vehicle { id }))["skins"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        setup.refused(Request::Vehicle { id: "x".to_owned() }),
        "library.no_vehicle"
    );
    assert_eq!(
        setup.refused(Request::Timetable {
            name: "none here".to_owned()
        }),
        "library.no_timetable"
    );
    assert_eq!(
        setup.refused(Request::Picture {
            path: "no".to_owned(),
            side: None
        }),
        "library.no_picture"
    );
}

#[test]
fn a_train_is_put_together_and_kept() {
    let setup = Setup::chosen();
    let mut train = data(&setup.ask(request(
        json!({"do": "add_car", "cars": [], "vehicle": "made/fox/fox", "skin": "f1"}),
    )));
    train = data(&setup.ask(request(
        json!({"do": "add_car", "cars": train["cars"], "vehicle": "made/fox/fox", "skin": "F1", "place": 0}),
    )));
    assert_eq!(
        (
            train["report"]["mass"].as_f64(),
            train["cars"][0]["name"].as_str()
        ),
        (Some(160_000.0), Some("f1_1"))
    );
    let cars = train["cars"].clone();
    train = data(&setup.ask(request(
        json!({"do": "turn_train", "cars": cars, "first": 0, "last": 1}),
    )));
    assert_eq!(train["cars"][0]["name"], "f1");
    let wrong = json!({"do": "turn_train", "cars": cars, "first": 1, "last": 2});
    assert_eq!(setup.refused(request(wrong)), "train.no_such_car");
    let saved = data(&setup.ask(request(
        json!({"do": "save_train", "name": "Two foxes", "cars": cars}),
    )));
    let id = saved[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(data(&setup.ask(Request::SavedTrains {})), saved);
    assert_eq!(data(&setup.ask(Request::RemoveTrain { id })), json!([]));
}

/// A siding of 45 m for a train of two wagons of 20 m, and what the player is told who puts longer ones there.
#[test]
fn a_train_too_long_for_its_siding_is_told_of_before_the_start() {
    let setup = setup();
    let game = setup.folder.path().join("game");
    let track = |name: &str, from: f64, to: f64| {
        format!(
            "node -1 0 {name} track normal 9 1.435 0.25 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1\n\
             0 0 {from} 0  0 0 0  0 0 0  0 0 {to} 0  0\nendtrack\n"
        )
    };
    let wagon =
        |name: &str| format!("node -1 0 {name} dynamic made/wagon none wagon 0 nobody 0 0 enddynamic\n");
    let scenery = format!(
        "{}{}trainset none front 30 0\n{}{}endtrainset\nFirstInit\n",
        track("end", 0.0, 15.0),
        track("front", 15.0, 215.0),
        wagon("one"),
        wagon("two")
    );
    for (name, text) in [
        ("scenery/siding.scn", scenery.as_str()),
        (
            "dynamic/made/wagon/wagon.fiz",
            "Param. Category=train M=20000 Vmax=100\nDimensions: L=20 H=4 W=3\nWheels: D=0.9 Ad=2 Bd=14\n",
        ),
        ("eu07.exe", ""),
    ] {
        let path = game.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    setup.ask(Request::ChooseGame { path: game });
    let place = TrainPlace {
        file: "siding.scn".to_owned(),
        lines: (7, 10),
    };
    let ask = |train: &TrainPlace| {
        let request = Request::TrainRoom {
            scenery: "siding.scn".to_owned(),
            train: train.clone(),
        };
        match setup.ask(request) {
            Response::TrainRoom(room) => room,
            other => panic!("{other:?}"),
        }
    };
    let room = ask(&place).expect("the rail ends behind it");
    assert!((room - 45.0).abs() < 0.2, "{room}");
    assert_eq!(
        ask(&TrainPlace {
            lines: (99, 100),
            ..place.clone()
        }),
        None
    );

    // the last wagon needs rails up to its last axle: 40 m less 3 for two of them, 60 less 3 for three
    let told = |count: usize| {
        let car = |number: usize| Car {
            name: format!("w{number}"),
            folder: "made/wagon".to_owned(),
            model: "wagon".to_owned(),
            ..Car::default()
        };
        let cars: Vec<Car> = (0..count).map(car).collect();
        let Response::Train(mut view) = setup.ask(Request::CheckTrain { cars: cars.clone() }) else {
            panic!("no train");
        };
        assert!((view.report.on_rails - (20.0 * count as f64 - 3.0)).abs() < 0.01);
        let start = Start {
            scenery: "siding.scn".to_owned(),
            train: Some(place.clone()),
            cars: Some(cars),
            ..Start::default()
        };
        let asked = setup.launcher.room_notice(&start).unwrap();
        // the editor says the same, and only once however often it is asked
        view.report.stand_on(Some(room));
        view.report.stand_on(Some(room));
        let said = view
            .report
            .notices
            .iter()
            .filter(|notice| notice.message.key == NO_ROOM);
        assert_eq!(said.count(), usize::from(asked.is_some()));
        view.report.stand_on(None);
        assert!(
            view.report
                .notices
                .iter()
                .all(|notice| notice.message.key != NO_ROOM)
        );
        asked
    };
    assert_eq!(told(2), None);
    let notice = told(3).expect("one wagon too many");
    assert_eq!(notice.level, Level::Fault);
    assert!(
        notice.message.pl.contains("60 m") && notice.message.pl.contains("45 m"),
        "{notice:?}"
    );

    // the trains of a scenery itself are as their author wants them, and with others there the host has put them down
    let of_scenery = Start {
        scenery: "siding.scn".to_owned(),
        train: Some(place),
        ..Start::default()
    };
    assert_eq!(setup.launcher.room_notice(&of_scenery).unwrap(), None);
}

/// Which trains of real sceneries need more rail than there is where they begin, as their authors have them. `RSZ_SCENERY` names some.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_trains_of_real_sceneries_have_room() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let options = Options {
        home: Some(folder.path().to_owned()),
        places: Some(Places::default()),
        ..Options::default()
    };
    let launcher = Launcher::open(options).unwrap();
    launcher
        .handle(
            Request::ChooseGame { path: root.into() },
            Asker::new(&Cancel::default(), &|_| {}),
        )
        .unwrap();
    let content = launcher.content(false).unwrap();
    let only = std::env::var("RSZ_SCENERY").unwrap_or_default();
    let only: Vec<&str> = only.split(',').filter(|name| !name.is_empty()).collect();
    let (mut trains, mut short, mut lost) = (0, 0, 0);
    for scenery in &content.library.sceneries {
        if !only.is_empty() && !only.contains(&scenery.file.trim_end_matches(".scn")) {
            continue;
        }
        let begin = Instant::now();
        let mut rooms = Vec::new();
        for train in &scenery.trains {
            let place = TrainPlace {
                file: train.file.clone(),
                lines: train.lines,
            };
            let report = crate::train::check(&train.cars, &content.library);
            rooms.push((train, report.on_rails, content.room(&scenery.file, &place)));
        }
        let took = begin.elapsed().as_secs_f64();
        trains += rooms.len();
        println!("{}: {} trains in {took:.1} s", scenery.file, rooms.len());
        for (train, needs, room) in rooms {
            // cars stand on roads, which have no end to derail at
            let by_rail = |car: &Car| {
                content
                    .library
                    .facts(&car.folder, &car.model)
                    .is_some_and(|facts| facts.rail)
            };
            if room.is_none() && train.cars.iter().any(by_rail) {
                lost += 1;
                println!("  {} at {}: nobody can tell", train.track, train.offset);
            }
            if let Some(room) = room.filter(|room| *room < needs) {
                short += 1;
                let name = train.cars.first().map_or("", |car| car.name.as_str());
                println!(
                    "  {name} on {} at {}: needs {needs:.1} m of {room:.1}",
                    train.track, train.offset
                );
            }
        }
        // a large network at a time is enough
        lock(&content.rooms).clear();
    }
    println!("{trains} trains, {short} without room, of {lost} on rails nothing is known");
}

/// What was put there on 27 December 2026: two units of an Impuls on the siding of one EN57. The game derailed the last vehicle as the drive began.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn two_units_on_the_siding_of_one_are_told_of() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let options = Options {
        home: Some(folder.path().to_owned()),
        places: Some(Places::default()),
        ..Options::default()
    };
    let launcher = Launcher::open(options).unwrap();
    let ask = |request| launcher.handle(request, Asker::new(&Cancel::default(), &|_| {}));
    ask(Request::ChooseGame { path: root.into() }).unwrap();
    let content = launcher.content(false).unwrap();
    let scenery = content.library.scenery("l053_poranek").unwrap();
    let train = scenery
        .trains
        .iter()
        .find(|train| train.track == "tor0063")
        .unwrap();
    let unit = ["36wea-a_ks", "36wea-b_pgz", "36wea-c_ks"];
    let told = |units: usize| {
        let cars = unit.iter().cycle().take(units * unit.len()).enumerate();
        let car = |(number, model): (usize, &&str)| Car {
            name: format!("w{number}"),
            folder: "pkp/impuls_v1".to_owned(),
            model: (*model).to_owned(),
            ..Car::default()
        };
        let start = Start {
            scenery: scenery.file.clone(),
            train: Some(TrainPlace {
                file: train.file.clone(),
                lines: train.lines,
            }),
            cars: Some(cars.map(car).collect()),
            ..Start::default()
        };
        let notice = launcher.room_notice(&start).unwrap();
        println!("{units}: {:?}", notice.as_ref().map(|notice| &notice.message.pl));
        notice.is_some()
    };
    assert!(!told(1) && told(2));
}

fn archive(setup: &Setup, name: &str, files: &[(&str, &str)]) -> Archive {
    let path = setup.folder.path().join(name);
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (file, content) in files {
        zip.start_file(*file, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    Archive {
        path,
        ..Archive::default()
    }
}

#[test]
fn an_addon_from_the_file_to_the_original_and_back() {
    let setup = Setup::chosen();
    let archive = archive(
        &setup,
        "more.zip",
        &[("scenery/more.scn", "//$n More\n"), ("readme.txt", "hello")],
    );
    let events = Mutex::new(Vec::new());
    let tell = |event: Event| events.lock().unwrap().push(event);
    let cancel = Cancel::default();
    let plan = setup
        .launcher
        .handle(Request::InspectAddon(archive.clone()), Asker::new(&cancel, &tell))
        .unwrap();
    let id = data(&plan)["id"].as_str().unwrap().to_owned();
    let install = Request::InstallAddon {
        archive,
        scripts: ScriptChoice::Ask,
    };
    let stopped = Cancel::default();
    stopped.cancel();
    assert!(
        setup
            .launcher
            .handle(install.clone(), Asker::new(&stopped, &tell))
            .is_err()
    );
    let addons = data(
        &setup
            .launcher
            .handle(install, Asker::new(&cancel, &tell))
            .unwrap(),
    );
    assert_eq!(addons["addons"][0]["documents"], json!(["readme.txt"]));
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, Event::Progress { .. }))
    );
    let document = Request::Document {
        path: "readme.txt".to_owned(),
        addon: Some(id.clone()),
    };
    assert_eq!(data(&setup.ask(document))["text"], "hello");
    let outside = Request::Document {
        path: "../files.txt".to_owned(),
        addon: Some(id.clone()),
    };
    assert_eq!(setup.refused(outside), "library.no_document");

    // it is in the list at once, and out of it when switched off
    let sceneries = || {
        data(&setup.ask(request(json!({"do": "sceneries"}))))
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(sceneries(), 3);
    assert_eq!(
        data(&setup.ask(Request::CheckAddon { id: Some(id.clone()) }))["file_count"],
        0
    );

    // into the folder of the original only with the consent for just this folder
    let game = setup.folder.path().join("game");
    let plan = data(&setup.ask(Request::ClassicPlan {}));
    assert_eq!((&plan["added"], &plan["up_to_date"]), (&json!(1), &json!(false)));
    let elsewhere = Consent {
        write_to: setup.folder.path().to_owned(),
    };
    assert_eq!(
        setup.refused(Request::ClassicApply { consent: elsewhere }),
        "classic.no_consent"
    );
    assert!(!game.join("scenery/more.scn").exists());
    let applied = data(&setup.ask(Request::ClassicApply {
        consent: Consent {
            write_to: game.clone(),
        },
    }));
    assert_eq!(applied["up_to_date"], true);
    assert!(game.join("scenery/more.scn").exists());
    assert_eq!(data(&setup.ask(Request::State {}))["game"]["applied"], 1);
    let found = data(&setup.ask(Request::Repair {
        repair: Repair::UndoClassic,
    }));
    assert!(found["findings"].is_array() && !game.join("scenery/more.scn").exists());

    setup.ask(Request::EnableAddon {
        id: id.clone(),
        enabled: false,
    });
    assert_eq!(sceneries(), 2);
    let gone = data(&setup.ask(Request::UninstallAddon { id: id.clone() }));
    assert_eq!(gone["addons"], json!([]));
    assert!(setup.try_ask(Request::EnableAddon { id, enabled: true }).is_err());
}

/// The whole folder of the game goes to another disk while add-ons are in it.
#[test]
fn a_moved_game_is_put_back_and_does_not_keep_the_program() {
    // the player says where it is now, or lets it be found, or removes RuSzyna without a word about it
    for (told, removes) in [(true, false), (false, false), (true, true), (false, true)] {
        let setup = Setup::chosen();
        let files = [("scenery/more.scn", "//$n More\n"), ("textures/new.txt", "new")];
        setup.ask(Request::InstallAddon {
            archive: archive(&setup, "more.zip", &files),
            scripts: ScriptChoice::Ask,
        });
        let (game, moved) = (
            setup.folder.path().join("game"),
            setup.folder.path().join("other/MaSzyna"),
        );
        let consent = Consent {
            write_to: game.clone(),
        };
        setup.ask(Request::ClassicApply { consent });
        fs::create_dir(moved.parent().unwrap()).unwrap();
        fs::rename(&game, &moved).unwrap();

        let package = crate::program::tests_package(setup.folder.path(), "3.0.0");
        let target = setup.folder.path().join("installed");
        let places = crate::program::Places::default();
        crate::program::Program::at(&package, places.clone())
            .install(None, Some(&target), false, &mut |_, _, _| true)
            .unwrap();
        let options = Options {
            home: Some(setup.folder.path().join("home")),
            places: Some(Places {
                folders: vec![moved.clone()],
                ..Places::default()
            }),
            program_folder: Some(target.clone()),
            program_places: Some(places),
            ..Options::default()
        };
        let launcher = Launcher::open(options).unwrap();
        let ask = |request| launcher.handle(request, Asker::new(&Cancel::default(), &|_| {}));
        if told {
            ask(Request::ChooseGame { path: moved.clone() }).unwrap();
        }
        if removes {
            ask(Request::RemoveProgram { player_files: false }).unwrap();
            assert!(!target.exists());
        } else {
            let undone = data(&ask(Request::ClassicUndo {}).unwrap());
            assert_eq!(undone["undone"]["removed"], 2, "{undone}");
        }
        for (file, _) in files {
            assert!(!moved.join(file).exists(), "{file}, told: {told}");
        }
        assert!(moved.join("scenery/a.scn").is_file() && !game.exists());
    }
}

#[test]
fn the_player_hears_of_all_that_is_left_of_the_program() {
    use crate::program::Removed;
    let aside = vec![std::path::PathBuf::from("D:/removed-1-0-ruszyna-launcher.exe")];
    for (left, aside, key) in [
        (0, Vec::new(), "program.removed"),
        (2, Vec::new(), "program.left"),
        (0, aside.clone(), "program.aside"),
        (2, aside, "program.left_and_aside"),
    ] {
        let removed = Removed { left, aside };
        let message = super::program::farewell("D:/RuSzyna".as_ref(), &removed);
        assert_eq!(message.key, key);
        for language in [Language::Polish, Language::English] {
            let text = message.text(language);
            assert_eq!(text.contains("removed-1-0"), !removed.aside.is_empty(), "{text}");
            assert!(!text.contains('{'), "{text}");
        }
    }
}

#[test]
fn settings_keys_and_what_the_original_had() {
    let setup = Setup::chosen();
    let change = |id: &str, value: Json| Request::ChangeSetting {
        id: id.to_owned(),
        value,
    };
    setup.ask(change("graphics.max_fps", json!(60)));
    assert_eq!(
        setup.refused(change("graphics.nothing", json!(1))),
        "settings.unknown"
    );
    let value = |response: Json, id: &str| {
        let sections = response["sections"].as_array().unwrap().clone();
        let mut all = sections
            .iter()
            .flat_map(|section| section["settings"].as_array().unwrap());
        all.find(|setting| setting["id"] == id).unwrap()["value"].clone()
    };
    assert_eq!(
        value(data(&setup.ask(Request::Settings {})), "graphics.max_fps"),
        60
    );
    setup.ask(Request::ResetSetting { id: None });
    assert_eq!(
        value(data(&setup.ask(Request::Settings {})), "graphics.max_fps"),
        0
    );
    let full = setup.ask(request(json!({"do": "set_realism", "realism": "full"})));
    assert_eq!(data(&full)["realism"], "full");
    let found = data(&setup.ask(Request::SearchSettings {
        text: "zryw".to_owned(),
    }));
    assert_eq!(found[0]["id"], "realism.couplers_break");
    assert!(matches!(
        setup.ask(Request::ImportSettings {}),
        Response::Imported(_)
    ));
    assert!(
        data(&setup.ask(request(json!({"do": "keys"}))))["rows"]
            .as_array()
            .unwrap()
            .len()
            > 50
    );
}

#[test]
fn the_player_and_the_servers() {
    let setup = Setup::chosen();
    let named = data(&setup.ask(Request::SetName {
        name: "Ann".to_owned(),
    }));
    assert_eq!(named["player"]["name"], "Ann");
    let log = Drives::open(setup.launcher.folders().profile().unwrap());
    log.add(&Drive {
        kilometres: Some(12.0),
        scenery: "a.scn".to_owned(),
        ..Drive::default()
    })
    .unwrap();
    let profile = data(&setup.ask(Request::Profile {}));
    assert_eq!(
        (
            &profile["drives"][0]["score"],
            &profile["statistics"]["kilometres"]
        ),
        (&json!(100.0), &json!(12.0))
    );

    let export = |to: PathBuf| Request::ExportDrives {
        to,
        format: ExportFormat::Csv,
        with_name: false,
    };
    let file = setup.folder.path().join("drives.csv");
    setup.ask(export(file.clone()));
    assert!(fs::read_to_string(&file).unwrap().contains("a.scn"));
    // nothing goes into the folder of the game, not even by a detour
    for inside in [
        "game/drives.csv",
        "game/scenery/../drives.csv",
        "home/../game/docs/a.csv",
    ] {
        assert_eq!(
            setup.refused(export(setup.folder.path().join(inside))),
            "error.in_game"
        );
    }

    let link = format!("ruszyna://join/{}?at=192.0.2.1:7000", "01".repeat(32));
    setup.ask(Request::AddServer(Server {
        name: "One".to_owned(),
        invitation: link.clone(),
    }));
    let list = setup.folder.path().join("servers.txt");
    setup.ask(Request::ExportServers { to: list.clone() });
    setup.ask(Request::RemoveServer { invitation: link });
    fs::OpenOptions::new()
        .append(true)
        .open(&list)
        .unwrap()
        .write_all(b"nonsense\n")
        .unwrap();
    let back = data(&setup.ask(Request::ImportServers {
        from: list.display().to_string(),
    }));
    assert_eq!(
        (&back["servers"][0]["name"], &back["notices"][0]["message"]["key"]),
        (&json!("One"), &json!("servers.wrong_lines"))
    );
}

impl Setup {
    #[track_caller]
    fn record(&self, request: Json) -> Json {
        self.try_record(request)
            .unwrap_or_else(|failure| panic!("{failure}"))
    }

    fn try_record(&self, request: Json) -> Result<Json> {
        let request = serde_json::from_value(request).unwrap();
        let done = (self.launcher).records(request, Asker::new(&Cancel::default(), &|_| {}))?;
        Ok(serde_json::to_value(done).unwrap()["data"].take())
    }
}

#[test]
fn recordings_and_reports_of_drives() {
    let setup = Setup::chosen();
    let folders = setup.launcher.folders();
    let dir = folders.recordings().unwrap();
    let name = crate::recordings::write_one(&dir, 60);
    let log = crate::recordings::read(&dir, &name).unwrap();
    let drives = Drives::open(folders.profile().unwrap());
    let drive = Drive {
        recording: Some(name.clone()),
        ..Drive::of_log(&log, 1_797_948_300, None)
    };
    let id = drives.add_watched(&drive, &log).unwrap();
    let only_recorded = drives.add(&drive).unwrap();
    let unknown = drives.add(&Drive::default()).unwrap();

    let listed = setup.record(json!({"do": "recordings"}));
    assert_eq!(listed["recordings"][0]["name"], json!(name));
    assert_eq!(
        (
            &listed["recordings"][0]["drive"],
            &listed["recordings"][0]["began"],
            &listed["most"]
        ),
        (&json!(id), &json!("2026-12-23 07:15"), &json!(50))
    );
    let shown = setup.record(json!({"do": "drive", "id": id}));
    assert_eq!(shown["row"]["id"], json!(id));
    assert_eq!(shown["details"]["log"]["scenery"], "td.scn");
    assert_eq!(shown["details"]["score"], shown["row"]["score"]);
    // the recording tells of a drive whose log wasn't kept, and of one nobody wrote down
    let points = |view: &Json| {
        view["details"]["log"]["trace"]["points"]
            .as_array()
            .unwrap()
            .len()
    };
    for request in [
        json!({"do": "drive", "id": only_recorded}),
        json!({"do": "recording", "name": name}),
    ] {
        let from_file = setup.record(request);
        assert_eq!(from_file["details"]["score"], shown["details"]["score"]);
        assert!(points(&from_file) > 100 && points(&from_file) == points(&shown));
    }
    let refused = |request: Json| setup.try_record(request).unwrap_err().message.key;
    assert_eq!(refused(json!({"do": "drive", "id": unknown})), "profile.no_log");
    assert_eq!(refused(json!({"do": "drive", "id": "x"})), "profile.no_drive");

    let to = setup.folder.path().join("drive.html");
    setup.record(json!({"do": "drive_report", "id": id, "to": to, "signature_lines": true}));
    // the day is that of the player's clock
    let page = fs::read_to_string(&to).unwrap();
    assert!(page.contains("2026-12-23") && page.contains("td.scn"), "{page}");
    let to = setup.folder.path().join("speed.csv");
    setup.record(json!({"do": "drive_report", "recording": name, "to": to, "form": "speed"}));
    assert!(fs::read_to_string(&to).unwrap().contains("72.0"));
    let inside = setup.folder.path().join("game/a.html");
    assert_eq!(
        refused(json!({"do": "drive_report", "id": id, "to": inside})),
        "error.in_game"
    );
    assert_eq!(
        refused(json!({"do": "drive_report", "to": to})),
        "error.bad_request"
    );
    assert_eq!(setup.record(json!({"do": "rules"})).as_array().unwrap().len(), 10);

    // only so many are kept as the settings say
    dir.write("td_2026-12-01_07-15-09.blackbox", b"old").unwrap();
    assert_eq!(
        setup.record(json!({"do": "recordings"}))["recordings"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    setup.ask(Request::ChangeSetting {
        id: "general.recordings_kept".to_owned(),
        value: json!(1),
    });
    let left = setup.record(json!({"do": "prune_recordings"}));
    assert_eq!(left["recordings"].as_array().unwrap().len(), 1);
    assert_eq!(left["recordings"][0]["name"], json!(name));
    setup.record(json!({"do": "remove_recording", "name": name}));
    // the log of the drive stays
    assert_eq!(setup.record(json!({"do": "drive", "id": id})), shown);
    assert_eq!(
        refused(json!({"do": "drive", "id": only_recorded})),
        "profile.no_log"
    );
}

/// A game which died while no launcher was there leaves only its mark, its log and its note.
#[test]
fn a_crash_becomes_a_report() {
    let setup = Setup::chosen();
    setup.ask(Request::SetName {
        name: "Maszynista_7".to_owned(),
    });
    let logs = setup.launcher.folders().logs().unwrap();
    let mut mark = crate::run::RunMark::begin(&logs, "0.1", "a.scn", crate::run::SafeMode::Off).unwrap();
    mark.enter(&logs, crate::run::Phase::Loading).unwrap();
    mark.process = 0;
    write_json(&logs, "run.json", &mark).unwrap();
    logs.write("game.log", b"INFO Maszynista_7 begins\nERROR no texture\n")
        .unwrap();
    let state = data(&setup.ask(Request::State {}));
    assert_eq!(state["safe_mode"], "low");
    let notices = state["notices"].as_array().unwrap();
    assert!(
        notices.iter().any(|one| one["message"]["key"] == "crash.kept"),
        "{notices:?}"
    );
    // it is told once
    assert_eq!(data(&setup.ask(Request::State {}))["notices"], json!([]));

    let crashes = setup.record(json!({"do": "crashes"}));
    let id = crashes[0]["id"].clone();
    assert_eq!(crashes.as_array().unwrap().len(), 1);
    let text = setup.record(json!({"do": "crash", "id": id}));
    let text = text.as_str().unwrap();
    for there in [
        "reached Loading",
        "scenery: a.scn",
        "ERROR no texture",
        "hardware: cpu",
    ] {
        assert!(text.contains(there), "{there} isn't in {text}");
    }
    assert!(!text.contains("Maszynista_7"), "{text}");
    let to = setup.folder.path().join("crash.txt");
    setup.record(json!({"do": "save_crash", "id": id, "to": to}));
    assert_eq!(fs::read_to_string(&to).unwrap(), text);
    let report = data(&setup.ask(Request::Report { to: None }));
    assert!(report.as_str().unwrap().contains(id.as_str().unwrap()));
    assert_eq!(setup.record(json!({"do": "remove_crash", "id": id})), json!([]));
}

/// Of a drive in the original only what the launcher itself knows gets into the log.
#[test]
fn a_drive_in_the_original_is_noted() {
    let setup = Setup::chosen();
    let start: crate::play::ClassicStart = serde_json::from_value(json!({
        "scenery": "a.scn", "train": {"file": "a.scn", "lines": [4, 8]}, "vehicle": "LOCO",
    }))
    .unwrap();
    let ended = |seconds| crate::play::Ended {
        began: 1_760_000_000,
        seconds,
        ..Default::default()
    };
    setup.launcher.note_classic_drive(&start, &ended(59)).unwrap();
    assert_eq!(data(&setup.ask(Request::Profile {}))["drives"], json!([]));
    setup.launcher.note_classic_drive(&start, &ended(1800)).unwrap();
    let profile = data(&setup.ask(Request::Profile {}));
    let drive = &profile["drives"][0];
    assert_eq!(
        (&drive["program"], &drive["kilometres"], &drive["score"]),
        (&json!("classic"), &json!(null), &json!(null))
    );
    assert_eq!(
        (&drive["vehicle"]["model"], &drive["seconds"]),
        (&json!("fox"), &json!(1800))
    );
}

/// How long the lists take which a window shows first, from the start of the program.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_window_on_the_real_one() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    for turn in ["first", "second"] {
        let options = Options {
            home: Some(folder.path().join("home")),
            game: Some(PathBuf::from(&root)),
            places: Some(Places::default()),
            ..Options::default()
        };
        let begun = Instant::now();
        let launcher = Launcher::open(options).unwrap();
        let ask = |request| {
            data(
                &launcher
                    .handle(request, Asker::new(&Cancel::default(), &|_| {}))
                    .unwrap(),
            )
        };
        let mut took = Vec::new();
        for (name, asked) in [
            ("state", json!({"do": "state"})),
            ("library", json!({"do": "library"})),
            ("sceneries", json!({"do": "sceneries"})),
            ("search", json!({"do": "sceneries", "search": "towarowy ep09"})),
            ("vehicles", json!({"do": "vehicles", "limit": 100})),
            ("scenery", json!({"do": "scenery", "file": "td.scn"})),
        ] {
            let start = Instant::now();
            ask(request(asked));
            took.push(format!("{name} {:.0} ms", start.elapsed().as_secs_f64() * 1000.0));
        }
        println!(
            "{turn}: {}; all {:.0} ms",
            took.join(", "),
            begun.elapsed().as_secs_f64() * 1000.0
        );
        assert!(turn == "first" || begun.elapsed() < Duration::from_secs(1));
    }
}

#[test]
fn diagnosis_and_report() {
    let setup = Setup::chosen();
    let found = data(&setup.ask(Request::Diagnose {}));
    assert!(
        found["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|one| one["notice"]["message"]["key"] == "play.no_program")
    );
    let to = setup.folder.path().join("report.txt");
    let report = data(&setup.ask(Request::Report { to: Some(to.clone()) }));
    assert_eq!(fs::read_to_string(to).unwrap(), report.as_str().unwrap());
    assert_eq!(data(&setup.ask(Request::LastLog { classic: false })), json!(null));
    assert!(matches!(setup.ask(Request::Hardware {}), Response::Hardware(_)));
    setup.ask(Request::Repair {
        repair: Repair::ClearCache,
    });
    // and all is there again
    assert_eq!(
        data(&setup.ask(Request::Library { reload: false }))["sceneries"],
        2
    );
}

#[test]
fn saved_drives_and_devices() {
    use crate::saves::{SaveHeader, SaveKind, Saves};
    let setup = Setup::chosen();
    assert_eq!(data(&setup.ask(Request::Saves {})), json!([]));
    let saves = Saves::open(setup.launcher.folders().saves().unwrap());
    let header = SaveHeader {
        kind: SaveKind::Automatic,
        scenery: "a.scn".to_owned(),
        ..SaveHeader::default()
    };
    let id = saves.write(header, b"state", None, None).unwrap();
    let named = setup.ask(request(json!({"do": "rename_save", "id": id, "name": "Mine"})));
    let named = data(&named);
    assert_eq!(
        (&named[0]["name"], &named[0]["kind"]),
        (&json!("Mine"), &json!("by_hand"))
    );
    let line = data(&setup.ask(request(json!({"do": "preview", "saved": id}))));
    let line: Vec<&str> = line.as_array().unwrap().iter().filter_map(Json::as_str).collect();
    assert!(line.contains(&&*format!("--continue={id}")), "{line:?}");
    assert_eq!(
        data(&setup.ask(request(json!({"do": "remove_save", "id": id})))),
        json!([])
    );
    assert_eq!(
        setup.refused(request(json!({"do": "remove_save", "id": ".."}))),
        "saves.none"
    );

    let change = json!({"do": "change_device", "change": {"change": "button", "device": "Made Pad",
        "button": "north", "action": "batterytoggle"}});
    setup.ask(request(change));
    // it is in the file, and the keys beside it are as they were
    let view = data(&setup.ask(request(json!({"do": "devices"}))));
    let north = view["pads"][0]["buttons"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["button"] == "north");
    assert_eq!(north.unwrap()["action"]["action"], "batterytoggle");
    assert_eq!(view["pads"][0]["own"], true);
    assert!(
        show(&setup.ask(request(json!({"do": "devices"}))), Language::Polish)
            .contains("Made Pad: podłączony")
    );
}

#[test]
fn the_program_itself() {
    use crate::program::Places as ProgramPlaces;
    use crate::program::tests_package;
    let folder = tempfile::tempdir().unwrap();
    let package = tests_package(folder.path(), "3.0.0");
    let target = folder.path().join("installed");
    let of = |program: &Path| {
        let options = Options {
            home: Some(folder.path().join("home")),
            places: Some(Places::default()),
            program_folder: Some(program.to_owned()),
            // nothing of the system is touched
            program_places: Some(ProgramPlaces {
                folder: Some(target.clone()),
                ..ProgramPlaces::default()
            }),
            ..Options::default()
        };
        Launcher::open(options).unwrap()
    };
    let ask = |launcher: &Launcher, json: Json| {
        launcher.handle(request(json), Asker::new(&Cancel::default(), &|_| {}))
    };
    let portable = of(&package);
    assert_eq!(
        data(&ask(&portable, json!({"do": "program"})).unwrap())["state"],
        "portable"
    );
    assert_eq!(
        data(&ask(&portable, json!({"do": "install_program"})).unwrap())["state"],
        "installed"
    );
    let installed = of(&target);
    let next = tests_package(folder.path(), "3.1.0");
    let look = ask(&installed, json!({"do": "inspect_update", "path": next})).unwrap();
    assert_eq!(
        (&data(&look)["version"], &data(&look)["relation"]),
        (&json!("3.1.0"), &json!("newer"))
    );
    // not while the game runs
    let logs = installed.folders().logs().unwrap();
    let mark = crate::run::RunMark::begin(&logs, "x", "td.scn", crate::run::SafeMode::Off).unwrap();
    let refused = ask(&installed, json!({"do": "update_program", "path": next}));
    assert_eq!(refused.unwrap_err().message.key, "program.playing");
    mark.end(&logs).unwrap();
    let updated = data(&ask(&installed, json!({"do": "update_program", "path": next})).unwrap());
    assert_eq!(
        (&updated["version"], &updated["previous"]),
        (&json!("3.1.0"), &json!("3.0.0"))
    );
    let back = data(&ask(&installed, json!({"do": "roll_back_program"})).unwrap());
    assert_eq!(back["version"], "3.0.0");
    fs::write(folder.path().join("home/mine.txt"), "mine").unwrap();
    let removed = data(&ask(&installed, json!({"do": "remove_program", "player_files": true})).unwrap());
    assert_eq!(removed["key"], "program.removed");
    assert!(!target.exists() && !folder.path().join("home/data").exists());
    // the folder the player named has something of theirs
    assert!(folder.path().join("home/mine.txt").is_file());
}

#[test]
fn it_updates_itself() {
    use crate::program::{Places as ProgramPlaces, tests_package, tests_zip};
    let folder = tempfile::tempdir().unwrap();
    let hub = crate::updates::tests::Hub::open();
    let program = tests_package(folder.path(), "3.0.0");
    let next = tempfile::tempdir().unwrap();
    hub.publish(&[("3.1.0", &tests_zip(next.path(), "3.1.0"))]);
    let of = |program: &Path| {
        let options = Options {
            home: Some(folder.path().join("home")),
            places: Some(Places::default()),
            program_folder: Some(program.to_owned()),
            program_places: Some(ProgramPlaces {
                folder: Some(folder.path().join("installed")),
                ..ProgramPlaces::default()
            }),
            releases: hub.source(),
            ..Options::default()
        };
        Launcher::open(options).unwrap()
    };
    let launcher = of(&program);
    let ask = |what: Json| launcher.handle(request(what), Asker::new(&Cancel::default(), &|_| {}));
    let updates = |what: Json| match ask(what).unwrap() {
        Response::Updates(view) => *view,
        other => panic!("{other:?}"),
    };
    let fault = |what: Json| ask(what).unwrap_err().message.key;
    let known = updates(json!({"do": "updates"}));
    assert_eq!(
        (known.version.as_str(), known.way, known.checked, known.offer),
        ("3.0.0", UpdateWay::Here, None, None)
    );
    assert_eq!(hub.asked(), 0, "nobody is asked before it is wanted");
    assert_eq!(fault(json!({"do": "install_update"})), "updates.none");

    let offer = updates(json!({"do": "look_for_update"})).offer.unwrap();
    assert_eq!(
        (offer.version.as_str(), offer.ready, offer.declined),
        ("3.1.0", false, false)
    );
    assert!(updates(json!({"do": "fetch_update"})).offer.unwrap().ready);
    // fetching changes nothing, and neither does anything while a game runs or another RuSzyna is at it
    let logs = launcher.folders().logs().unwrap();
    let mark = crate::run::RunMark::begin(&logs, "x", "td.scn", crate::run::SafeMode::Off).unwrap();
    assert_eq!(fault(json!({"do": "install_update"})), "program.playing");
    mark.end(&logs).unwrap();
    let other = crate::store::claim(&launcher.folders().cache, "program.lock");
    let other = other.unwrap().unwrap();
    assert_eq!(fault(json!({"do": "install_update"})), "program.busy");
    let seen = data(&ask(json!({"do": "program"})).unwrap());
    assert_eq!(
        (&seen["version"], &seen["state"]),
        (&json!("3.0.0"), &json!("portable"))
    );
    drop(other);

    let now = data(&ask(json!({"do": "install_update"})).unwrap());
    assert_eq!(
        (&now["version"], &now["previous"]),
        (&json!("3.1.0"), &json!("3.0.0"))
    );
    // the launcher which is opened then tells of it once
    let known = updates(json!({"do": "updates"}));
    assert_eq!((known.version.as_str(), known.offer), ("3.1.0", None));
    assert_eq!(known.installed.as_deref(), Some("3.1.0"));
    assert_eq!(updates(json!({"do": "updates"})).installed, None);

    // whoever goes back isn't brought forth again, until there is a newer one still
    ask(json!({"do": "roll_back_program"})).unwrap();
    assert!(updates(json!({"do": "updates"})).offer.unwrap().declined);
    hub.publish(&[("3.1.1", &tests_zip(next.path(), "3.1.1"))]);
    let offer = updates(json!({"do": "look_for_update", "again": true}))
        .offer
        .unwrap();
    assert_eq!((offer.version.as_str(), offer.declined), ("3.1.1", false));
    // and who wants it after all gets it
    updates(json!({"do": "fetch_update"}));
    ask(json!({"do": "install_update"})).unwrap();
    assert_eq!(updates(json!({"do": "updates"})).version, "3.1.1");

    // built from its sources it may look, but there is nothing it could put in
    let loose = of(&folder.path().join("home"));
    let asker = Cancel::default();
    let ask = |what: Json| loose.handle(request(what), Asker::new(&asker, &|_| {}));
    assert_eq!(data(&ask(json!({"do": "updates"})).unwrap())["way"], "none");
    assert_eq!(
        ask(json!({"do": "fetch_update"})).unwrap_err().message.key,
        "program.not_released"
    );
}

#[test]
fn a_look_before_the_start() {
    let setup = Setup::chosen();
    // the program of the game isn't there
    assert_eq!(
        setup.refused(request(json!({"do": "check_start", "scenery": "a.scn"}))),
        "play.no_program"
    );
    let program = setup.folder.path().join("game.exe");
    fs::write(&program, "").unwrap();
    let options = Options {
        home: Some(setup.folder.path().join("home")),
        program: Some(program),
        places: Some(Places::default()),
        ..Options::default()
    };
    let launcher = Launcher::open(options).unwrap();
    let ask = |json: Json| launcher.handle(request(json), Asker::new(&Cancel::default(), &|_| {}));
    let checked =
        ask(json!({"do": "check_start", "scenery": "a.scn", "session": {"mode": "host", "ask": false}}));
    let Response::Checked(notices) = checked.unwrap() else {
        panic!("another answer")
    };
    assert!(
        notices
            .iter()
            .any(|notice| notice.message.key == "play.open_session")
    );
    assert!(notices.windows(2).all(|two| two[0].level >= two[1].level));
    let gone = ask(json!({"do": "check_start", "scenery": "gone.scn"}));
    assert_eq!(gone.unwrap_err().message.key, "play.no_scenery");
}

#[test]
fn a_look_at_the_session_of_a_friend() {
    let setup = Setup::chosen();
    let content = setup.launcher.content(false).unwrap();
    let scenery = content.library.scenery("a").unwrap();
    let config = rsz_net::HostConfig {
        content: crate::sessions::offer(&content.vfs, scenery, &[], "", &[]).unwrap(),
        scenario: "a.scn".to_owned(),
        ..rsz_net::HostConfig::default()
    };
    let net = rsz_net::NetConfig {
        reach: rsz_net::Reach::Localhost,
        ..rsz_net::NetConfig::default()
    };
    let host = rsz_net::Host::open(config, net).unwrap();
    let look = Request::LookAtSession {
        invitation: host.invitation().link(),
        password: None,
    };
    let seen = data(&setup.ask(look.clone()));
    assert_eq!(
        (&seen["comparison"]["same"], &seen["message"]["key"]),
        (&json!(true), &json!("session.same"))
    );
    fs::write(setup.folder.path().join("game/dynamic/made/box/box.fiz"), "other").unwrap();
    let seen = data(&setup.ask(look));
    assert_eq!(
        (&seen["comparison"]["same"], &seen["comparison"]["count"]),
        (&json!(false), &json!(1))
    );
}

#[test]
fn another_program_talks_to_it_in_lines() {
    let setup = Setup::chosen();
    let input = concat!(
        "{\"id\": 1, \"request\": {\"do\": \"state\"}}\n\n",
        "{\"id\": 2, \"request\": {\"do\": \"fly\"}}\n",
        "not json\n",
        "{\"id\": 3, \"request\": {\"do\": \"scenery\", \"file\": \"none\"}}\n",
        "{\"id\": 1000, \"cancel\": true}\n",
        "{\"id\": 4, \"request\": {\"do\": \"library\"}}",
    );
    let mut output = Vec::new();
    serve(&setup.launcher, input.as_bytes(), &mut output).unwrap();
    let mut lines: Vec<FromLauncher> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    lines.sort_by_key(|line| line.id);
    let failures: Vec<_> = lines
        .iter()
        .filter_map(|line| match &line.what {
            Told::Failure(failure) => Some((line.id, failure.message.key.as_str())),
            _ => None,
        })
        .collect();
    // the last one may be stopped by the end of the input, but it isn't: reading the lists can't be
    assert_eq!(
        failures,
        [
            (0, "error.bad_request"),
            (2, "error.bad_request"),
            (3, "play.no_scenery")
        ]
    );
    let responses = lines
        .iter()
        .filter(|line| matches!(line.what, Told::Response(_)))
        .map(|line| line.id);
    assert_eq!(responses.collect::<Vec<_>>(), [1, 4]);
}

/// Every example of the readme is a message as it really is.
#[test]
fn the_examples_of_the_readme_are_true() {
    let readme = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    let blocks = readme
        .split("```json\n")
        .skip(1)
        .filter_map(|rest| rest.split("```").next());
    let mut count = 0;
    for line in blocks.flat_map(str::lines).filter(|line| !line.trim().is_empty()) {
        count += 1;
        let as_written: Json = serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line}"));
        // a `record` is asked with `do` and answered with `is`
        let asks = as_written.pointer("/record/do").is_some();
        if asks || as_written.get("request").is_some() || as_written.get("cancel").is_some() {
            serde_json::from_str::<ToLauncher>(line).unwrap_or_else(|error| panic!("{error}: {line}"));
        } else {
            let read: FromLauncher =
                serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line}"));
            assert_eq!(serde_json::to_value(&read).unwrap(), as_written, "{line}");
        }
    }
    assert!(count >= 20, "only {count} examples");
}

proptest! {
    #[test]
    fn any_line_is_taken(text in "\\PC{0,80}", bytes in proptest::collection::vec(any::<u8>(), 0..80)) {
        let _ = serde_json::from_str::<ToLauncher>(&text);
        let _ = serde_json::from_slice::<ToLauncher>(&bytes);
        let name = serde_json::to_string(&text).unwrap();
        for wrapped in [
            format!("{{\"id\":1,\"request\":{{\"do\":{name}}}}}"),
            format!("{{\"id\":1,\"request\":{{\"do\":\"scenery\",\"file\":{name}}}}}"),
        ] {
            if let Ok(asked) = serde_json::from_str::<ToLauncher>(&wrapped) {
                let again = serde_json::to_string(&asked).unwrap();
                prop_assert_eq!(serde_json::from_str::<ToLauncher>(&again).unwrap(), asked);
            }
        }
    }
}
