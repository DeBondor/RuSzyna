// SPDX-License-Identifier: MPL-2.0
//! The command `ruszyna` and the starting of games, from the outside. This very program stands for the game when it is started
//! as one: with `--game=` for RuSzyna, and under the name `eu07` for the original.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use clap::Parser;
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::{GameArgs, PASSWORD_VARIABLE};
use rsz_launcher_core::profile::{Drive, Drives, Program};
use rsz_launcher_core::run::{LogFile, Phase, RunMark, install_crash_hook};
use rsz_launcher_core::sessions::{Announcement, announce};
use serde_json::{Value as Json, json};

const SCENARIO: &str = "//$n The line\n//$d About it\ntrainset none t1 0 0\n//$o Morning goods\n\
    node -1 0 loco dynamic made/fox f1 fox 0 headdriver 3 0 enddynamic\nnode -1 0 w dynamic made/box b1 box 0 nobody 0 10 coal enddynamic\n\
    endtrainset\nFirstInit\n";

#[derive(Parser)]
struct GameLine {
    #[command(flatten)]
    args: GameArgs,
}

/// What the game of RuSzyna does, as far as the launcher sees it. The seed says how it ends.
fn game() -> ExitCode {
    let args = GameLine::parse().args;
    let folders = Folders::at(args.home.as_deref().unwrap()).unwrap();
    let logs = folders.logs().unwrap();
    install_crash_hook(folders.logs().unwrap(), "test".to_owned());
    let scenery = args.scenery.clone().unwrap_or_default();
    let mut log = LogFile::begin(&logs).unwrap();
    writeln!(log, "INFO started with {}", serde_json::to_string(&args).unwrap()).unwrap();
    let mut mark = RunMark::begin(&logs, "test", &scenery, args.safe_mode.unwrap_or_default()).unwrap();
    mark.enter(&logs, Phase::Loading).unwrap();
    match args.seed {
        Some(1) => panic!("a wheel is missing"),
        // dies without a word, as with a bad driver
        Some(2) => std::process::exit(0),
        _ => {}
    }
    mark.enter(&logs, Phase::FirstFrame).unwrap();
    if args.host {
        let password = std::env::var(PASSWORD_VARIABLE).unwrap_or_default();
        let mut now = Announcement {
            process: std::process::id(),
            code: None,
            link: format!("ruszyna://{password}"),
        };
        announce(&logs, &now).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        now.code = Some("ABCD".to_owned());
        announce(&logs, &now).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    let drive = Drive {
        kilometres: Some(12.5),
        seconds: 900,
        scenery,
        program: Program::Ruszyna,
        ..Drive::default()
    };
    Drives::open(folders.profile().unwrap()).add(&drive).unwrap();
    mark.end(&logs).unwrap();
    ExitCode::SUCCESS
}

/// The original writes its log into the folder it is started in. With a seed of 3 it ends as with a missing library.
fn original() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
            .cloned()
    };
    let scenery = after("-s").unwrap();
    let text = fs::read_to_string(Path::new("scenery").join(&scenery)).unwrap();
    let safe = after("-ini")
        .map(|ini| fs::read_to_string(ini).unwrap())
        .unwrap_or_default();
    fs::write(
        "log.txt",
        format!(
            "{}\n{}\n{text}\n{safe}\n",
            scenery,
            after("-v").unwrap_or_default()
        ),
    )
    .unwrap();
    fs::write("errors.txt", "Bad file\n").unwrap();
    std::process::exit(if after("-seed").as_deref() == Some("3") {
        0xC000_0135_u32 as i32
    } else {
        0
    });
}

struct Setup {
    folder: tempfile::TempDir,
}

/// How a command ended.
struct Done {
    good: bool,
    out: String,
    err: String,
}

impl Done {
    /// The messages of `--json`: the events and what came of it.
    fn lines(&self) -> Vec<Json> {
        self.out
            .lines()
            .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("{line}")))
            .collect()
    }

    fn data(&self) -> Json {
        self.lines()
            .last_mut()
            .map(|last| last["response"]["data"].take())
            .unwrap_or_default()
    }

    /// The keys of the messages of the end of a game.
    fn keys(&self) -> Vec<String> {
        let ended = self.data();
        let notices = ended["notices"]
            .as_array()
            .unwrap_or_else(|| panic!("{} {}", self.out, self.err))
            .clone();
        notices
            .iter()
            .map(|notice| notice["message"]["key"].as_str().unwrap().to_owned())
            .collect()
    }
}

impl Setup {
    fn new() -> Self {
        let setup = Self {
            folder: tempfile::tempdir().unwrap(),
        };
        for (name, text) in [
            ("scenery/a.scn", SCENARIO),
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
            let path = setup.game().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        setup
    }

    fn game(&self) -> PathBuf {
        self.folder.path().join("game")
    }

    /// Puts this program into the folder of the game as the original. An `.exe` would be started with Wine where there is no Windows.
    fn with_original(self) -> Self {
        let name = if cfg!(windows) { "eu07.exe" } else { "eu07" };
        fs::copy(std::env::current_exe().unwrap(), self.game().join(name)).unwrap();
        self
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ruszyna"));
        command
            .arg("--home")
            .arg(self.folder.path().join("home"))
            .arg("--game")
            .arg(self.game());
        command
            .arg("--program")
            .arg(std::env::current_exe().unwrap())
            .args(["--lang", "en"]);
        command.env_remove(PASSWORD_VARIABLE).stdin(Stdio::null());
        command
    }

    fn done(mut command: Command) -> Done {
        let output = command.output().unwrap();
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        Done {
            good: output.status.success(),
            out: text(output.stdout),
            err: text(output.stderr),
        }
    }

    fn run<S: AsRef<OsStr>>(&self, args: impl IntoIterator<Item = S>) -> Done {
        let mut command = self.command();
        command.args(args);
        Self::done(command)
    }

    fn words(&self, line: &str) -> Done {
        self.run(line.split_whitespace())
    }

    #[track_caller]
    fn good(&self, line: &str) -> Done {
        let done = self.words(line);
        assert!(done.good, "{line}: {} {}", done.out, done.err);
        done
    }
}

fn a_drive_which_goes_well() {
    let setup = Setup::new();
    let done = setup.good("--json play a.scn --time 14:05 --weather storm --temperature -3.5");
    let lines = done.lines();
    assert!(
        lines.iter().any(|line| line["event"]["event"] == "started"),
        "{}",
        done.out
    );
    let ended = done.data();
    assert_eq!(
        (&ended["code"], &ended["failed"], &ended["notices"]),
        (&json!(0), &json!(false), &json!([]))
    );
    let log = setup.good("log").out;
    for part in [
        r#""scenery":"a.scn""#,
        r#""time":"14:05""#,
        r#""weather":"storm""#,
        r#""temperature":-3.5"#,
    ] {
        assert!(log.contains(part), "{part} {log}");
    }
    // the game has written its drive into the log of the player
    let profile = setup.good("--json profile").data();
    assert_eq!(profile["statistics"]["kilometres"], 12.5);
    let id = profile["drives"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        setup.good(&format!("--json profile forget {id}")).data()["drives"],
        json!([])
    );
}

fn a_session_is_told_to_the_player() {
    let setup = Setup::new();
    let mut command = setup.command();
    command
        .args([
            "--json",
            "play",
            "a.scn",
            "--host",
            "--reach",
            "localhost",
            "--ask",
        ])
        .env(PASSWORD_VARIABLE, "secret");
    let done = Setup::done(command);
    assert!(done.good, "{}", done.err);
    let lines = done.lines();
    let told: Vec<_> = lines
        .iter()
        .map(|line| &line["event"])
        .filter(|event| event["event"] == "invitation")
        .collect();
    assert_eq!(told.len(), 2, "{}", done.out);
    // the password came by the environment
    assert_eq!(
        (&told[0]["link"], &told[0]["code"]),
        (&json!("ruszyna://secret"), &json!(null))
    );
    assert_eq!(told[1]["code"], "ABCD");
    assert!(!setup.good("log").out.contains("secret"));
    assert!(!setup.folder.path().join("home/logs/session.json").exists());
}

fn games_which_fail_are_explained() {
    let setup = Setup::new();
    let done = setup.words("--json play a.scn --seed 1");
    assert!(!done.good);
    assert_eq!(done.keys().last().map(String::as_str), Some("play.try_safe_mode"));
    let ended = done.data();
    assert_eq!(
        (&ended["crash"]["message"], &ended["safe_mode"]),
        (&json!("a wheel is missing"), &json!("low"))
    );
    assert!(ended["crash"]["place"].as_str().unwrap().contains("playing.rs"));
    // the report has what the game wrote down, and can be given on
    let crashes = setup.good("--json crashes").lines().remove(0)["record"]["data"].take();
    assert_eq!(crashes[0]["note"]["message"], "a wheel is missing");
    let id = crashes[0]["id"].as_str().unwrap().to_owned();
    assert!(done.out.contains(&id), "{}", done.out);
    let text = setup.good(&format!("crashes show {id}")).out;
    assert!(
        text.contains(&id) && text.contains("a wheel is missing"),
        "{text}"
    );
    assert!(!setup.words("crashes show RSZ-00000-00000").good);
    // a report has the crash and nothing of the player
    setup.good("profile name Zenobiusz");
    let report = setup.good("report").out;
    assert!(
        report.contains("a wheel is missing") && !report.contains("Zenobiusz"),
        "{report}"
    );
    // without a word and with a good number: the mark tells
    let done = setup.words("--json play a.scn --seed 2 --safe-mode low");
    assert_eq!(done.keys(), ["play.died", "crash.kept", "play.try_safe_mode"]);
    assert_eq!(done.data()["safe_mode"], "lowest");
    let state = setup.good("--json status").data();
    assert_eq!(state["safe_mode"], "lowest");
    let text = setup.words("play a.scn --seed 2");
    assert!(
        !text.good && text.out.contains("--safe-mode without_addons"),
        "{} {}",
        text.out,
        text.err
    );
    assert!(setup.good("play a.scn").good);
    assert_eq!(setup.good("--json status").data()["safe_mode"], "off");
}

fn a_train_of_the_player_in_ruszyna() {
    let setup = Setup::new();
    setup.good("train copy a.scn 1 Mine");
    setup.good("train add mine made/fox/fox f2 --place 1");
    let shown = setup.good("--json train show mine").data();
    assert_eq!(shown["cars"].as_array().unwrap().len(), 3);
    assert!(!setup.words("train drop mine 0").good && !setup.words("train drop mine 4").good);
    setup.good("train drop mine 3");
    let line = setup
        .good("--json play a.scn --train 1 --with mine --dry-run")
        .data();
    let line: Vec<&str> = line.as_array().unwrap().iter().filter_map(Json::as_str).collect();
    assert!(line.contains(&"--scenery=$a.scn"), "{line:?}");
    let overlay = line
        .iter()
        .find_map(|arg| arg.strip_prefix("--overlay="))
        .unwrap();
    let changed = fs::read_to_string(Path::new(overlay).join("scenery/$a.scn")).unwrap();
    assert!(changed.contains("f2") && !changed.contains("coal"), "{changed}");
    assert!(!setup.words("play a.scn --train 2").good && !setup.words("play a.scn --with mine").good);
    setup.good("train remove mine");
    assert_eq!(setup.good("--json train list").data(), json!([]));
}

/// The names and contents of all files of a folder.
fn everything(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next).unwrap().flatten() {
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else if entry.path().file_stem() != Some(OsStr::new("eu07"))
                || entry.path().extension() == Some(OsStr::new("ini"))
            {
                all.push((entry.path(), fs::read(entry.path()).unwrap()));
            }
        }
    }
    all.sort();
    all
}

fn the_original_and_its_folder() {
    let setup = Setup::new().with_original();
    let before = everything(&setup.game());
    // this program ends at once, which a game doesn't
    let done = setup.words("--json classic play a.scn");
    assert_eq!(
        done.keys(),
        ["play.too_soon", "crash.kept", "play.try_safe_mode"],
        "{}",
        done.err
    );
    let log = fs::read_to_string(setup.game().join("log.txt")).unwrap();
    assert!(log.starts_with("a.scn\n\n"), "{log}");
    let log = setup.good("--json log --classic").data();
    assert_eq!(log["errors"], json!(["Bad file"]));
    #[cfg(windows)]
    {
        let done = setup.words("--json classic play a.scn --seed 3 --safe-mode lowest");
        assert_eq!(done.keys()[0], "exit.library_missing");
        assert!(
            fs::read_to_string(setup.game().join("log.txt"))
                .unwrap()
                .contains("maxtexturesize 512")
        );
    }
    // a changed train is a file in its folder, so it takes the consent, and the file goes when the game does
    setup.good("train copy a.scn 1 Mine");
    setup.good("train add Mine made/fox/fox f2");
    let refused = setup.words("--json classic play a.scn --train 1 --with mine");
    assert_eq!(
        refused.lines().last().unwrap()["failure"]["message"]["key"],
        "classic.no_consent"
    );
    let mut args: Vec<_> = "classic play a.scn --train 1 --with mine --write-to"
        .split(' ')
        .map(PathBuf::from)
        .collect();
    args.push(setup.game());
    setup.run(args);
    let log = fs::read_to_string(setup.game().join("log.txt")).unwrap();
    assert!(log.starts_with("$a.scn\n") && log.contains("f2"), "{log}");
    fs::remove_file(setup.game().join("log.txt")).unwrap();
    fs::remove_file(setup.game().join("errors.txt")).unwrap();
    assert!(everything(&setup.game()) == before);
}

fn addons_by_the_command_line() {
    let setup = Setup::new();
    let file = setup.folder.path().join("more.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&file).unwrap());
    for (name, text) in [
        ("scenery/more.scn", "//$n More\n"),
        ("dynamic/made/fox/textures.txt", "f3=fox,F,fox\n"),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let before = everything(&setup.game());
    let with_file = |line: &str| {
        let mut args: Vec<_> = line.split(' ').map(PathBuf::from).collect();
        args.push(file.clone());
        setup.run(args)
    };
    let plan = with_file("addon inspect");
    assert!(
        plan.good && plan.out.contains("scenery/more.scn"),
        "{} {}",
        plan.out,
        plan.err
    );
    let id = with_file("--json addon install").data()["addons"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        setup
            .good("--json sceneries more")
            .data()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // the list of skins of the add-on stands beside that of the game
    assert_eq!(
        setup.good("--json vehicle made/fox/fox").data()["skins"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // its skin has no texture, and the check says so
    let check = setup.words(&format!("addon check {id}"));
    assert!(!check.good && check.out.contains("f3"), "{}", check.out);

    let mut elsewhere = setup.command();
    elsewhere
        .args(["classic", "apply", "--write-to"])
        .arg(setup.folder.path());
    assert!(!Setup::done(elsewhere).good && everything(&setup.game()) == before);
    let mut apply = setup.command();
    apply.args(["classic", "apply", "--write-to"]).arg(setup.game());
    let applied = Setup::done(apply);
    assert!(applied.good, "{}", applied.err);
    let merged = fs::read_to_string(setup.game().join("dynamic/made/fox/textures.txt")).unwrap();
    assert!(merged.contains("f1=fox") && merged.contains("f3=fox"), "{merged}");
    setup.good("classic undo");
    assert!(everything(&setup.game()) == before);
    setup.good(&format!("addon uninstall {id}"));
    assert_eq!(setup.good("--json addon list").data()["addons"], json!([]));
}

fn other_programs_and_links() {
    let setup = Setup::new();
    let mut command = setup.command();
    let mut child = command
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"id\":7,\"request\":{\"do\":\"library\"}}\n")
        .unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    let last: Json = serde_json::from_str(out.lines().last().unwrap()).unwrap();
    assert_eq!(
        (&last["id"], &last["response"]["data"]["sceneries"]),
        (&json!(7), &json!(1))
    );
    let done = setup.run(["--json", "request", r#"{"do":"scenery","file":"a"}"#]);
    let asked = done.data();
    assert_eq!(
        asked["title"][""].as_str(),
        Some("The line"),
        "{}{}",
        done.out,
        done.err
    );

    // a link alone is looked at and never followed. This one is wrong, so nobody is asked either
    let mut link = Command::new(env!("CARGO_BIN_EXE_ruszyna"));
    link.arg("ruszyna://join/?")
        .arg("--home")
        .arg(setup.folder.path().join("home"))
        .arg("--game")
        .arg(setup.game());
    let done = Setup::done(link);
    assert!(!done.good && !done.err.is_empty() && !setup.folder.path().join("home/logs/game.log").exists());
    // both languages
    let mut polish = Command::new(env!("CARGO_BIN_EXE_ruszyna"));
    polish
        .args(["--lang", "pl", "scenery", "none", "--home"])
        .arg(setup.folder.path().join("home"));
    polish.arg("--game").arg(setup.game());
    assert_eq!(Setup::done(polish).err.trim(), "Nie ma scenerii none.");
    assert_eq!(
        setup.words("scenery none").err.trim(),
        "There is no scenery none."
    );
}

fn main() -> ExitCode {
    let own = std::env::current_exe().unwrap();
    if own.file_stem() == Some(OsStr::new("eu07")) {
        return original();
    }
    if std::env::args().any(|arg| arg.starts_with("--game=")) {
        return game();
    }
    let tests: [(&str, fn()); 7] = [
        ("a_drive_which_goes_well", a_drive_which_goes_well),
        ("a_session_is_told_to_the_player", a_session_is_told_to_the_player),
        ("games_which_fail_are_explained", games_which_fail_are_explained),
        (
            "a_train_of_the_player_in_ruszyna",
            a_train_of_the_player_in_ruszyna,
        ),
        ("the_original_and_its_folder", the_original_and_its_folder),
        ("addons_by_the_command_line", addons_by_the_command_line),
        ("other_programs_and_links", other_programs_and_links),
    ];
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--list") {
        tests.iter().for_each(|(name, _)| println!("{name}: test"));
        return ExitCode::SUCCESS;
    }
    // of `-- --ignored` there are none here
    let only_ignored = args.iter().any(|arg| arg == "--ignored");
    let wanted = args
        .iter()
        .find(|arg| !arg.starts_with('-'))
        .cloned()
        .unwrap_or_default();
    let chosen: Vec<_> = tests
        .into_iter()
        .filter(|(name, _)| !only_ignored && name.contains(&wanted))
        .collect();
    // side by side, as each waits for programs
    let running: Vec<_> = chosen
        .into_iter()
        .map(|(name, test)| (name, std::thread::spawn(test)))
        .collect();
    let mut good = true;
    for (name, test) in running {
        let ok = test.join().is_ok();
        println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
        good &= ok;
    }
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
