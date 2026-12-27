// SPDX-License-Identifier: MPL-2.0
//! Side views of vehicles as a window asks for them. This very program stands for the one which draws when it is started with
//! `--portraits`: the name of the vehicle says what it does.

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::launcher::{Asker, Cancel, Launcher, Options, Request, Response};
use rsz_launcher_core::portraits::{
    FromPainter, Painted, Painter, Portrait, Program, ToPainter, Wish, postcards,
};
use rsz_launcher_core::run::RunMark;
use rsz_launcher_core::text::{Message, Result};

/// How long the vehicle `slow` takes.
const SLOW: Duration = Duration::from_millis(600);
/// Nothing here takes longer, even on a computer with much to do.
const PATIENCE: Duration = Duration::from_secs(20);

/// Draws nothing, but writes down what it was asked for.
fn paint() -> ExitCode {
    let home = std::env::args()
        .find_map(|arg| arg.strip_prefix("--home=").map(PathBuf::from))
        .unwrap();
    let note = |word: &str| {
        let mut notes = fs::File::options()
            .append(true)
            .create(true)
            .open(home.join("notes.txt"))
            .unwrap();
        writeln!(notes, "{word}").unwrap();
    };
    note("start");
    // a driver may say something there too
    println!("hello from the driver");
    for line in std::io::stdin().lock().lines() {
        let asked: ToPainter = serde_json::from_str(&line.unwrap()).unwrap();
        note(&asked.wish.model);
        let what = match asked.wish.model.as_str() {
            "deadly" => std::process::exit(3),
            "unknown" => Painted::Fault(Message {
                key: "portrait.no_vehicle".into(),
                ..Message::default()
            }),
            model => {
                if model.starts_with("slow") {
                    std::thread::sleep(SLOW);
                }
                let file = home.join(format!("{model}.png"));
                fs::write(&file, model).unwrap();
                Painted::Portrait(Portrait {
                    file,
                    ..Portrait::default()
                })
            }
        };
        let answer = FromPainter { id: asked.id, what };
        println!("{}", serde_json::to_string(&answer).unwrap());
    }
    note("end");
    ExitCode::SUCCESS
}

struct Setup {
    folder: tempfile::TempDir,
    painter: Painter,
}

fn wish(model: &str) -> Wish {
    Wish {
        folder: "made".into(),
        model: model.into(),
        ..Wish::default()
    }
}

/// The model a picture is of, or the key of the failure.
fn told(done: Result<Portrait>) -> String {
    match done {
        Ok(portrait) => fs::read_to_string(portrait.file).unwrap(),
        Err(failure) => failure.message.key,
    }
}

#[track_caller]
fn wait_until(what: impl Fn() -> bool) {
    let begun = Instant::now();
    while !what() {
        assert!(begun.elapsed() < PATIENCE, "it doesn't come");
        std::thread::sleep(Duration::from_millis(10));
    }
}

impl Setup {
    fn new() -> Self {
        Self::with(Painter::default())
    }

    fn with(painter: Painter) -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            painter,
        }
    }

    fn program(&self) -> Program {
        Program {
            program: std::env::current_exe().unwrap(),
            game: self.folder.path().join("game"),
            home: Some(self.folder.path().to_owned()),
            content: String::new(),
        }
    }

    fn ask(&self, model: &str) -> String {
        told(self.painter.paint(self.program(), wish(model), &|| true))
    }

    /// What the program has done.
    fn notes(&self) -> Vec<String> {
        let text = fs::read_to_string(self.folder.path().join("notes.txt")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    fn has_noted(&self, word: &str) -> bool {
        self.notes().iter().any(|note| note == word)
    }
}

fn one_program_draws_all() {
    let setup = Setup::new();
    assert_eq!(setup.ask("one"), "one");
    assert_eq!(setup.ask("unknown"), "portrait.no_vehicle");
    std::thread::scope(|scope| {
        let twice = [(); 2].map(|()| scope.spawn(|| setup.ask("slow")));
        for one in twice {
            assert_eq!(one.join().unwrap(), "slow");
        }
    });
    // the same wish of two was drawn once
    assert_eq!(setup.notes(), ["start", "one", "unknown", "slow"]);
    assert_eq!(setup.painter.runs(), (true, 1));
    // with other add-ons it has to look at the files anew
    let other = Program {
        content: "more".into(),
        ..setup.program()
    };
    assert_eq!(told(setup.painter.paint(other, wish("two"), &|| true)), "two");
    assert_eq!(setup.painter.runs(), (true, 2));
    // a window which is closed doesn't wait for a picture nobody will see
    let Setup { folder, painter } = setup;
    let begun = Instant::now();
    drop(painter);
    assert!(begun.elapsed() < SLOW * 2);
    drop(folder);
}

fn the_newest_wish_is_first() {
    let setup = Setup::new();
    let wanted = AtomicBool::new(true);
    std::thread::scope(|scope| {
        scope.spawn(|| setup.ask("slow"));
        wait_until(|| setup.has_noted("slow"));
        let left = scope.spawn(|| {
            let go_on = || wanted.load(Ordering::Relaxed);
            told(setup.painter.paint(setup.program(), wish("left"), &go_on))
        });
        // so far apart that their order is sure, and all while the slow one is drawn
        std::thread::sleep(SLOW / 6);
        scope.spawn(|| setup.ask("older"));
        std::thread::sleep(SLOW / 6);
        scope.spawn(|| setup.ask("newer"));
        wanted.store(false, Ordering::Relaxed);
        assert_eq!(left.join().unwrap(), "error.cancelled");
    });
    assert_eq!(setup.notes(), ["start", "slow", "newer", "older"]);
}

fn it_ends_when_nobody_wishes() {
    let setup = Setup::with(Painter::with_idle(Duration::from_millis(200)));
    assert_eq!(setup.ask("one"), "one");
    wait_until(|| !setup.painter.runs().0);
    assert_eq!(setup.notes(), ["start", "one", "end"]);
    assert_eq!(setup.ask("two"), "two");
    assert_eq!(setup.painter.runs().1, 2);
}

fn a_game_has_the_card_alone() {
    let setup = Setup::new();
    std::thread::scope(|scope| {
        let first = scope.spawn(|| setup.ask("slow"));
        wait_until(|| setup.has_noted("slow"));
        let hold = setup.painter.hold();
        assert!(!setup.painter.runs().0, "it still runs");
        assert_eq!(first.join().unwrap(), "portrait.playing");
        assert_eq!(setup.ask("one"), "portrait.playing");
        drop(hold);
    });
    assert_eq!(setup.ask("one"), "one");
    assert_eq!(setup.painter.runs(), (true, 2));
}

fn crashes_are_not_endless() {
    let setup = Setup::new();
    let deadly = |turned, scale| {
        let wish = Wish {
            turned,
            scale,
            ..wish("deadly")
        };
        told(setup.painter.paint(setup.program(), wish, &|| true))
    };
    assert_eq!(deadly(false, 40.0), "portrait.crashed");
    assert_eq!(setup.painter.runs(), (false, 2));
    // nobody tries that one again
    assert_eq!(deadly(false, 40.0), "portrait.crashed");
    assert_eq!(setup.painter.runs().1, 2);
    // others are drawn all the same, and then all is well again
    assert_eq!(setup.ask("one"), "one");
    assert_eq!(deadly(true, 40.0), "portrait.crashed");
    assert_eq!(deadly(true, 41.0), "portrait.crashed");
    assert_eq!(deadly(true, 42.0), "portrait.given_up");
    let (_, started) = setup.painter.runs();
    assert_eq!(setup.ask("two"), "portrait.given_up");
    assert_eq!(setup.painter.runs(), (false, started));

    let setup = Setup::new();
    let none = Program {
        program: setup.folder.path().join("none"),
        ..setup.program()
    };
    let failure = setup.painter.paint(none, wish("one"), &|| true);
    assert_eq!(told(failure), "portrait.not_started");
}

fn launcher(home: &Path, program: PathBuf) -> Launcher {
    let game = home.join("game");
    for (name, text) in [
        ("scenery/a.scn", "//$n The line\nFirstInit\n"),
        ("dynamic/made/fox.fiz", "Param. Category=train M=80000 Vmax=125\n"),
        ("dynamic/made/textures.txt", "!=e,fox\nf1=fox,F,fox\n"),
        ("models/a.t3d", "x"),
        ("textures/a.txt", "x"),
        ("sounds/a.ogg", "x"),
        ("data/load_weights.txt", "coal 1000\n"),
        ("fonts/a", "x"),
    ] {
        let path = game.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let options = Options {
        home: Some(home.to_owned()),
        game: Some(game),
        program: Some(program),
        ..Options::default()
    };
    Launcher::open(options).unwrap()
}

fn a_window_asks_the_launcher() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let own = launcher(home, std::env::current_exe().unwrap());
    let cancel = Cancel::default();
    let tell = |_| {};
    let asker = Asker::new(&cancel, &tell);
    let ask = |launcher: &Launcher, wish: Wish| match launcher.handle(Request::Portrait(wish), asker) {
        Ok(Response::Portrait(portrait)) => told(Ok(portrait)),
        Ok(other) => panic!("{other:?}"),
        Err(failure) => failure.message.key,
    };
    assert_eq!(ask(&own, wish("Fox")), "fox");
    assert_eq!(ask(&own, wish("../fox")), "portrait.bad_wish");
    // a game somebody else started
    let folders = Folders::at(home).unwrap();
    let logs = folders.logs().unwrap();
    let mark = RunMark::begin(&logs, "test", "a.scn", Default::default()).unwrap();
    assert_eq!(ask(&own, wish("box")), "portrait.playing");
    mark.end(&logs).unwrap();
    assert_eq!(ask(&own, wish("box")), "box");
    let without = launcher(home, home.join("none.exe"));
    assert_eq!(ask(&without, wish("fox")), "play.no_program");

    let postcards_of = || {
        let list = Request::Sceneries {
            search: String::new(),
            drivable: false,
        };
        let Ok(Response::Sceneries(rows)) = own.handle(list, asker) else {
            panic!("no list");
        };
        let one = Request::Scenery { file: "a.scn".into() };
        let Ok(Response::Scenery(view)) = own.handle(one, asker) else {
            panic!("no scenery");
        };
        (rows[0].postcard.clone(), view.postcard)
    };
    assert_eq!(postcards_of(), (None, None));
    let place = postcards::keep(&folders.cache, "a.scn", b"png").unwrap();
    assert_eq!(postcards_of(), (Some(place.clone()), Some(place)));
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--portraits") {
        return paint();
    }
    let tests: [(&str, fn()); 6] = [
        ("one_program_draws_all", one_program_draws_all),
        ("the_newest_wish_is_first", the_newest_wish_is_first),
        ("it_ends_when_nobody_wishes", it_ends_when_nobody_wishes),
        ("a_game_has_the_card_alone", a_game_has_the_card_alone),
        ("crashes_are_not_endless", crashes_are_not_endless),
        ("a_window_asks_the_launcher", a_window_asks_the_launcher),
    ];
    if args.iter().any(|arg| arg == "--list") {
        tests.iter().for_each(|(name, _)| println!("{name}: test"));
        return ExitCode::SUCCESS;
    }
    // of `-- --ignored` there are none here
    if args.iter().any(|arg| arg == "--ignored") {
        return ExitCode::SUCCESS;
    }
    let filter = args.iter().find(|arg| !arg.starts_with('-'));
    let wanted = tests
        .iter()
        .filter(|(name, _)| filter.is_none_or(|part| name.contains(part.as_str())));
    // each has a program of its own, so they don't wait for each other
    std::thread::scope(|scope| {
        for (name, test) in wanted {
            scope.spawn(move || {
                test();
                println!("test {name} ... ok");
            });
        }
    });
    ExitCode::SUCCESS
}
