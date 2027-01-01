// SPDX-License-Identifier: MPL-2.0

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use rsz_vfs::{Layer, LayerSource, Vfs};

use super::*;
use crate::classic::{Classic, Consent};
use crate::date::Date;
use crate::folders::Folders;
use crate::library::Library;
use crate::run::SafeMode;
use crate::train::{Car, Crew, TrainPlace};

/// As the game reads it.
#[derive(Debug, Parser)]
struct App {
    #[command(flatten)]
    game: GameArgs,
}

fn read(args: &[OsString]) -> GameArgs {
    let all = [OsString::from("game")].into_iter().chain(args.iter().cloned());
    App::try_parse_from(all)
        .unwrap_or_else(|error| panic!("{error}"))
        .game
}

#[test]
fn the_command_line_is_read_as_it_was_written() {
    let args = GameArgs {
        game: Some("D:/games/MaSzyna".into()),
        scenery: Some("-odd name.scn".to_owned()),
        overlay: Some("x y".into()),
        vehicle: Some("ep07-424".to_owned()),
        player: Some("Żółw --host".to_owned()),
        time: Some(ClockTime { hour: 5, minute: 7 }),
        date: Date::parse("2026-12-22"),
        weather: Some(Weather::Blizzard),
        temperature: Some(-12.5),
        seed: Some(u64::MAX),
        host: true,
        players: Some(4),
        reach: Some(Reach::Local),
        port: Some(7000),
        ask: true,
        safe_mode: Some(SafeMode::WithoutAddons),
        role: Some(Role::Dispatcher),
        saved: Some("2026-12-24-20-15".to_owned()),
        home: Some("home".into()),
        ..GameArgs::default()
    };
    assert_eq!(read(&args.to_args()), args);
    let args = GameArgs {
        join: Some("ruszyna://x".to_owned()),
        on_foot: true,
        ..GameArgs::default()
    };
    assert_eq!(read(&args.to_args()), args);
    assert!(GameArgs::default().to_args().is_empty());
    for wrong in [
        ["--time=25:00", ""],
        ["--host", "--join=a"],
        ["--continue=1", "--join=a"],
        ["--role=king", ""],
        ["--players=3", ""],
        ["--weather=nice", ""],
    ] {
        let args = ["game"]
            .into_iter()
            .chain(wrong.into_iter().filter(|arg| !arg.is_empty()));
        assert!(App::try_parse_from(args).is_err(), "{wrong:?}");
    }
    assert_eq!(
        serde_json::to_string(&ClockTime { hour: 5, minute: 7 }).unwrap(),
        "\"05:07\""
    );
}

struct Setup {
    _folder: tempfile::TempDir,
    game: PathBuf,
    folders: Folders,
    vfs: Vfs,
    library: Library,
}

const SCENARIO: &str = "//$n A test\ntrainset none t1 0 0\n//$o First\nnode -1 0 loco dynamic made/fox f1 fox 0 headdriver 3 0 enddynamic\n\
    node -1 0 wagon dynamic made/fox f2 fox 0 nobody 0 0 enddynamic\nendtrainset\nFirstInit\n";

fn setup() -> Setup {
    let folder = tempfile::tempdir().unwrap();
    let game = folder.path().join("game");
    for (name, text) in [
        ("scenery/a.scn", SCENARIO),
        (
            "dynamic/made/fox/fox.fiz",
            "Param. Category=train M=80000 Vmax=125\n",
        ),
        ("eu07.exe", "not really"),
        ("eu07.ini", "gfxrenderer vulkan\n"),
    ] {
        let path = game.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    // a program for Linux has no ending
    fs::write(game.join("eu07"), "not really").unwrap();
    let folders = Folders::at(&folder.path().join("home")).unwrap();
    let vfs = Vfs::new(vec![Arc::new(
        Layer::scan(LayerSource::installation(&game)).unwrap(),
    )])
    .unwrap();
    let library = Library::load(&vfs, &folders.cache);
    Setup {
        _folder: folder,
        game,
        folders,
        vfs,
        library,
    }
}

impl Setup {
    fn choice(&self) -> Choice<'_> {
        Choice {
            game: &self.game,
            vfs: &self.vfs,
            library: &self.library,
        }
    }

    fn prepare(&self, start: &Start) -> crate::text::Result<GameArgs> {
        prepare(start, &self.choice(), &self.folders, "Ann\n").map(|prepared| read(&prepared.args))
    }
}

fn place() -> TrainPlace {
    TrainPlace {
        file: "a.scn".to_owned(),
        lines: (2, 6),
    }
}

fn my_car() -> Car {
    Car {
        name: "mine".to_owned(),
        folder: "made/fox".to_owned(),
        model: "fox".to_owned(),
        crew: Crew::Front,
        ..Car::default()
    }
}

#[test]
fn a_drive_alone() {
    let setup = setup();
    let start = Start {
        scenery: "A".to_owned(),
        train: Some(place()),
        ..Start::default()
    };
    let args = setup.prepare(&start).unwrap();
    assert_eq!(
        (args.scenery.as_deref(), args.vehicle.as_deref()),
        (Some("a.scn"), Some("loco"))
    );
    assert_eq!(
        (args.player.as_deref(), args.overlay, args.safe_mode),
        (Some("Ann"), None, None)
    );
    let second = setup
        .prepare(&Start {
            vehicle: Some("WAGON".to_owned()),
            ..start.clone()
        })
        .unwrap();
    assert_eq!(second.vehicle.as_deref(), Some("WAGON"));
    let on_foot = setup
        .prepare(&Start {
            on_foot: true,
            ..start.clone()
        })
        .unwrap();
    assert_eq!((on_foot.vehicle, on_foot.on_foot), (None, true));

    let key = |start: Start| setup.prepare(&start).unwrap_err().message.key;
    assert_eq!(
        key(Start {
            scenery: "b".to_owned(),
            ..start.clone()
        }),
        "play.no_scenery"
    );
    assert_eq!(
        key(Start {
            vehicle: Some("x".to_owned()),
            ..start.clone()
        }),
        "play.no_vehicle"
    );
    assert_eq!(
        key(Start {
            train: None,
            cars: Some(vec![my_car()]),
            ..start.clone()
        }),
        "play.no_place"
    );
    assert_eq!(
        key(Start {
            cars: Some(vec![]),
            ..start.clone()
        }),
        "train.empty"
    );
    let gone = TrainPlace {
        lines: (3, 6),
        ..place()
    };
    assert_eq!(
        key(Start {
            train: Some(gone),
            ..start
        }),
        "train.place_lost"
    );
}

#[test]
fn another_train_goes_over_the_game_and_not_into_it() {
    let setup = setup();
    let start = Start {
        scenery: "a.scn".to_owned(),
        train: Some(place()),
        cars: Some(vec![my_car()]),
        ..Start::default()
    };
    let args = setup.prepare(&start).unwrap();
    assert_eq!(
        (args.scenery.as_deref(), args.vehicle.as_deref()),
        (Some("$a.scn"), Some("mine"))
    );
    let overlay = args.overlay.unwrap();
    let text = fs::read_to_string(overlay.join("scenery/$a.scn")).unwrap();
    assert!(
        text.contains(" mine dynamic made/fox none fox 0 headdriver 0 0 enddynamic"),
        "{text}"
    );
    assert!(!text.contains("loco") && text.contains("//$o First") && text.contains("FirstInit"));
    assert!(!setup.game.join("scenery/$a.scn").exists());
    // the game reads the folder as one more layer
    assert!(Layer::scan(LayerSource::addon("overlay", overlay)).is_ok());
    for number in 0..20 {
        let car = Car {
            name: format!("n{number}"),
            ..my_car()
        };
        setup
            .prepare(&Start {
                cars: Some(vec![car]),
                ..start.clone()
            })
            .unwrap();
    }
    assert!(setup.folders.cache.list("overlay").unwrap().len() <= 9);
}

#[test]
fn a_drive_with_others() {
    let setup = setup();
    let host = Host {
        players: Some(1000),
        password: Some(Password("secret".to_owned())),
        ..Host::default()
    };
    let start = Start {
        scenery: "a".to_owned(),
        session: Session::Host(host),
        ..Start::default()
    };
    let prepared = prepare(&start, &setup.choice(), &setup.folders, "Ann").unwrap();
    let args = read(&prepared.args);
    assert_eq!(
        (args.host, args.players, args.reach),
        (true, Some(64), Some(Reach::Internet))
    );
    // others could read it from the command line
    assert!(
        prepared
            .args
            .iter()
            .all(|arg| !arg.to_string_lossy().contains("secret"))
    );
    assert_eq!(
        prepared.variables,
        [(PASSWORD_VARIABLE, OsString::from("secret"))]
    );
    assert!(!format!("{start:?}").contains("secret"));
    let open = Start {
        session: Session::Host(Host::default()),
        ..start
    };
    let notices = prepare(&open, &setup.choice(), &setup.folders, "Ann")
        .unwrap()
        .notices;
    assert_eq!(notices[0].message.key, "play.open_session");

    let join = |text: &str| {
        let join = Join {
            invitation: text.to_owned(),
            password: None,
            role: Some(Role::Shunter),
        };
        prepare(
            &Start {
                session: Session::Join(join),
                ..Start::default()
            },
            &setup.choice(),
            &setup.folders,
            "Ann",
        )
    };
    assert!(join("nonsense").is_err());
    let code = rsz_net::SessionCode::of_host(&[7; 32]).to_string();
    let args = read(&join(&code).unwrap().args);
    assert_eq!((args.join, args.scenery), (Some(code), None));
    assert_eq!(args.role, Some(Role::Shunter));
}

#[test]
fn a_saved_drive_goes_on() {
    use crate::saves::{SaveHeader, Saves};
    let setup = setup();
    let saves = Saves::open(setup.folders.saves().unwrap());
    let header = |scenery: &str| SaveHeader {
        scenery: scenery.to_owned(),
        ..SaveHeader::default()
    };
    let go_on = |id: &str| {
        let start = Start {
            saved: Some(id.to_owned()),
            session: Session::Host(Host::default()),
            // what belongs to a drive from its beginning is left out
            time: Some(ClockTime { hour: 1, minute: 2 }),
            ..Start::default()
        };
        prepare(&start, &setup.choice(), &setup.folders, "Ann")
    };
    let known = setup.library.sceneries[0].file.clone();
    let id = saves.write(header(&known), b"state", None, None).unwrap();
    let args = read(&go_on(&id).unwrap().args);
    assert_eq!(
        (args.saved.as_deref(), args.scenery, args.overlay),
        (Some(&*id), Some(known), None)
    );
    assert!(args.host && args.time.is_none());
    // a scenario the launcher had changed comes back with the drive
    let overlay = setup._folder.path().join("overlay");
    std::fs::create_dir_all(overlay.join("scenery")).unwrap();
    std::fs::write(overlay.join("scenery/$gone.scn"), "x").unwrap();
    let id = saves
        .write(header("$gone.scn"), b"state", None, Some(&overlay))
        .unwrap();
    let args = read(&go_on(&id).unwrap().args);
    assert!(args.overlay.unwrap().join("scenery/$gone.scn").is_file());
    let id = saves.write(header("gone.scn"), b"state", None, None).unwrap();
    assert_eq!(go_on(&id).unwrap_err().message.key, "play.no_scenery");
    assert_eq!(go_on("1-2").unwrap_err().message.key, "saves.none");
}

#[test]
fn the_original() {
    let setup = setup();
    let classic = Classic::new(&setup.game, &setup.folders.classic().unwrap()).unwrap();
    let prepare = |start: &ClassicStart| prepare_classic(start, &setup.choice(), &setup.folders, &classic);
    let start = ClassicStart {
        scenery: "a".to_owned(),
        train: Some(place()),
        seed: Some(7),
        ..ClassicStart::default()
    };
    let prepared = prepare(&start).unwrap();
    assert!(prepared.program.unwrap().starts_with(&setup.game));
    assert_eq!(
        prepared.args,
        ["-s", "a.scn", "-v", "loco", "-seed", "7"].map(OsString::from)
    );
    assert!(
        prepared
            .variables
            .iter()
            .any(|(name, _)| *name == "EU07_LAUNCHER")
    );

    let ghost = prepare(&ClassicStart {
        on_foot: true,
        safe_mode: SafeMode::Low,
        ..start.clone()
    })
    .unwrap();
    assert_eq!(ghost.args[3], "ghostview");
    let ini = ghost.args.last().unwrap();
    let text = fs::read_to_string(ini).unwrap();
    assert!(
        text.starts_with("gfxrenderer default\n") && !PathBuf::from(ini).starts_with(&setup.game),
        "{text}"
    );

    // a changed train has to be written into the folder of the game, so only with consent
    let changed = ClassicStart {
        cars: Some(vec![my_car()]),
        ..start.clone()
    };
    assert_eq!(prepare(&changed).unwrap_err().message.key, "classic.no_consent");
    let consent = Some(Consent {
        write_to: setup.game.clone(),
    });
    assert_eq!(
        prepare(&ClassicStart { consent, ..changed }).unwrap().args[1],
        "$a.scn"
    );
    assert!(setup.game.join("scenery/$a.scn").exists());
    classic.remove_scenario().unwrap();
    assert!(!setup.game.join("scenery/$a.scn").exists());

    let other = ClassicStart {
        program: Some("C:/evil/other.exe".into()),
        ..start
    };
    assert_eq!(prepare(&other).unwrap_err().message.key, "play.no_classic");
}

proptest::proptest! {
    #[test]
    fn any_text_goes_through_the_command_line(text in "[^\\x00]{0,30}", number in proptest::num::f64::NORMAL) {
        let args = GameArgs {
            scenery: Some(text.clone()),
            player: Some(text.clone()),
            vehicle: Some(text),
            temperature: Some(number),
            ..GameArgs::default()
        };
        proptest::prop_assert_eq!(read(&args.to_args()), args);
    }

    #[test]
    fn times(text in ".{0,8}") {
        if let Ok(time) = text.parse::<ClockTime>() {
            proptest::prop_assert_eq!(time.to_string().parse(), Ok(time));
        }
    }
}

/// Two with the same word drive through the same chances, whichever of the programs each has.
#[test]
fn a_word_is_a_seed_as_in_the_original() {
    assert_eq!((seed_of("42"), seed_of("")), (42, 0));
    assert_eq!(seed_of("abc"), 97 * 31 * 31 + 98 * 31 + 99);
    assert_eq!(seed_of("-1"), 45 * 31 + 49);
    assert!(seed_of("a word which is longer than four letters") <= u64::from(u32::MAX));
}
