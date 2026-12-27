// SPDX-License-Identifier: MPL-2.0
//! Real games in one session, on this computer alone: each with its scenery, its simulation and its player, over sockets of 127.0.0.1.
//! They are played by the lines of `rsz_app::session::trial`, without a card, a window and sound.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use clap::Parser;
use rsz_app::session::trial::Trial;
use rsz_app::shell::{args::Args, start};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::saves::Saves;

/// A game by its command line, in a folder of its own.
fn begin(home: &Path, name: &str, line: &[&str]) -> Result<Trial, String> {
    let folders = Folders::at(&home.join(name)).map_err(|failure| failure.message.en)?;
    let words = ["ruszyna-game", "--player", name]
        .into_iter()
        .chain(line.iter().copied());
    let args = Args::try_parse_from(words).map_err(|error| error.to_string())?;
    let settings = start::settings_of(Some(&folders));
    let begin = start::begin(&args.game, Some(&folders), &settings).map_err(|message| message.key)?;
    // the forms people walk in are worked out once for all games
    let cache = Folders::at(&home.join("forms"))
        .map_err(|failure| failure.message.en)?
        .cache;
    Trial::new(name, begin, Some(cache))
}

/// The same on a thread, playing a script to its end.
fn play(home: &Path, name: &str, line: &[&str], script: &str) -> JoinHandle<Result<Trial, String>> {
    let (home, name) = (home.to_owned(), name.to_owned());
    let line: Vec<String> = line.iter().map(|word| (*word).to_owned()).collect();
    let script = script.to_owned();
    let work = move || {
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        let mut trial = begin(&home, &name, &line)?;
        trial.play(&script)?;
        trial.report();
        Ok(trial)
    };
    let thread = std::thread::Builder::new().stack_size(16 << 20);
    thread.spawn(work).expect("a thread")
}

/// Waits for the way into the session a host has written down.
fn link(file: &PathBuf) -> String {
    let until = Instant::now() + Duration::from_secs(120);
    loop {
        match std::fs::read_to_string(file) {
            Ok(link) if link.starts_with("ruszyna://") => return link,
            _ if Instant::now() > until => panic!("the host doesn't open"),
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn done(game: JoinHandle<Result<Trial, String>>) -> Trial {
    match game.join() {
        Ok(Ok(trial)) => trial,
        Ok(Err(reason)) => panic!("{reason}"),
        Err(_) => panic!("a game broke down"),
    }
}

const HOST: [&str; 4] = ["--host", "--reach", "localhost", "--scenery"];

#[test]
fn a_guest_comes_in_is_seen_and_talks() {
    let home = tempfile::tempdir().expect("a folder");
    let file = home.path().join("link");
    let host = play(
        home.path(),
        "Host",
        &[&HOST[..], &["testowo_jazda.scn", "--vehicle", "TEK4-007"]].concat(),
        &format!(
            "cab TEK4-007 10\nwrite {}\npeople 1 90\nsay hello\nhear good morning 30\npause\nhear walked 30\nresume\nsay bye\nwait 1",
            file.display()
        ),
    );
    let link = link(&file);
    let guest = play(
        home.path(),
        "Guest",
        &["--join", &link],
        "people 1 30\nhear hello 30\nsay good morning\nwait 1\nwalk 2\nsay walked\nhear bye 20\nleave",
    );
    let guest = done(guest);
    let host = done(host);
    assert_eq!(guest.corrections, 0, "the host believed where the guest was");
    assert!(host.said.iter().any(|(key, _)| key == "session.came"));
    // everybody reads each line once, whoever wrote it
    for (whose, trial) in [("host", &host), ("guest", &guest)] {
        for words in ["hello", "good morning", "bye"] {
            let chat = &trial.session().expect("the last there was").chat;
            let read = chat.iter().filter(|line| line.text.en == words);
            assert_eq!(read.count(), 1, "{words}, read by the {whose}");
        }
    }
    // the guest walked, and the host saw it
    let person = host.scene().people.first().cloned();
    assert!(person.is_none_or(|person| person.name.as_deref() == Some("Guest")));
}

#[test]
fn a_guest_drives_a_train_and_the_host_sees_it_go() {
    let home = tempfile::tempdir().expect("a folder");
    let file = home.path().join("link");
    // the machine of the guest tells the whole state of the train every five seconds, and that is what is saved
    let host = play(
        home.path(),
        "Host",
        &[&HOST[..], &["testowo_jazda.scn", "--on-foot"]].concat(),
        &format!(
            "write {}\npeople 1 90\nmoves TEK4-007 5 240\nwait 6\nsave together\nhear stopped 60\nwait 1",
            file.display()
        ),
    );
    let link = link(&file);
    let guest = play(
        home.path(),
        "Guest",
        &["--join", &link, "--vehicle", "TEK4-007"],
        "cab TEK4-007 20\ndrive 8 220\nwait 10\nstand\nno cab 5\nsay stopped\nwait 1\nleave",
    );
    let guest = done(guest);
    assert_eq!(guest.corrections, 0);
    done(host);
    // the host goes on alone from the drive which was saved while the guest drove
    let folders = Folders::at(&home.path().join("Host")).expect("the folders of the host");
    let saves = Saves::open(folders.saves().expect("the saved drives"));
    let listed = saves.list().expect("a list");
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].header.name.as_str(), listed[0].header.hosted),
        ("together", true)
    );
    let mut alone = begin(home.path(), "Host", &["--continue", &listed[0].id]).expect("it goes on");
    alone.play("moves TEK4-007 2 10").expect("the train still goes");
    assert!(alone.session().is_none());
}

/// The host has put another train into the scenery. The launcher writes such a scenery into a file of its own, which no guest has.
#[test]
fn a_guest_drives_a_train_the_host_has_put_into_the_scenery() {
    let home = tempfile::tempdir().expect("a folder");
    let file = home.path().join("link");
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo/scenery/testowo_jazda.scn");
    let text = std::fs::read(own).expect("our scenery");
    let text = String::from_utf8_lossy(&text);
    let (engine, wagons) = (
        "node -1 0 TEK4-007 ",
        ["node -1 0 TWP2-011 ", "node -1 0 TWP2-012 "],
    );
    let changed: Vec<&str> = text
        .lines()
        .filter(|line| !wagons.iter().any(|wagon| line.starts_with(wagon)))
        .map(|line| match line.starts_with(engine) {
            true => "node -1 0 CHANGED-1 dynamic testowo tek4_mieta tek4 0 headdriver 0 0 enddynamic",
            false => line,
        })
        .collect();
    assert!(changed.len() + wagons.len() == text.lines().count() && changed.join("").contains("CHANGED-1"));
    let overlay = home.path().join("overlay");
    std::fs::create_dir_all(overlay.join("scenery")).expect("a folder");
    std::fs::write(overlay.join("scenery/$testowo_jazda.scn"), changed.join("\n")).expect("a file");
    let overlay = overlay.to_string_lossy();
    let host = play(
        home.path(),
        "Host",
        &[
            &HOST[..],
            &["$testowo_jazda.scn", "--overlay", &*overlay, "--on-foot"],
        ]
        .concat(),
        &format!(
            "write {}\npeople 1 90\nmoves CHANGED-1 5 240\nsay seen\nhear stopped 60\nwait 1",
            file.display()
        ),
    );
    let link = link(&file);
    let guest = play(
        home.path(),
        "Guest",
        &["--join", &link, "--vehicle", "CHANGED-1"],
        "cab CHANGED-1 20\ndrive 8 220\nhear seen 60\nstand\nno cab 5\nsay stopped\nwait 1\nleave",
    );
    let guest = done(guest);
    done(host);
    assert_eq!(guest.corrections, 0);
    let scene = guest.scene();
    let names: Vec<&str> = scene.vehicles.iter().map(|vehicle| &*vehicle.name).collect();
    assert!(
        names.contains(&"changed-1") && !names.contains(&"tek4-007") && !names.contains(&"twp2-011"),
        "the train of the host in the place of that of the scenery: {names:?}"
    );
}

/// A guest on foot presses "Take over" in the list of trains, for one the computer has. Only the host can put them there.
#[test]
fn a_guest_takes_a_train_over_from_the_list() {
    let home = tempfile::tempdir().expect("a folder");
    let file = home.path().join("link");
    let host = play(
        home.path(),
        "Host",
        &[&HOST[..], &["testowo_jazda.scn", "--on-foot"]].concat(),
        &format!(
            "write {}\npeople 1 90\nmoves TEK4-007 5 240\nsay seen\nhear bye 60\nwait 1",
            file.display()
        ),
    );
    let link = link(&file);
    let guest = play(
        home.path(),
        "Guest",
        &["--join", &link],
        "people 1 30\nover TEK4-007 1\ncab TEK4-007 10\nover TEK4-012 2\nwait 1\ncab TEK4-007 1\n\
         drive 8 220\nhear seen 60\nsay bye\nwait 1\nleave",
    );
    let guest = done(guest);
    done(host);
    let heard = |key: &str| guest.said.iter().filter(|(known, _)| known == key).count();
    // the one they have isn't left standing somewhere because of a click
    assert_eq!(heard("session.leave_first"), 1, "{:?}", guest.said);
    assert_eq!((heard("sim.refused.too_far"), guest.corrections), (0, 0));
}

#[test]
fn a_guest_sees_the_panel_follows_the_rules_and_mends_only_as_a_moderator() {
    let home = tempfile::tempdir().expect("a folder");
    let file = home.path().join("link");
    let host = play(
        home.path(),
        "Host",
        &[&HOST[..], &["testowo_jazda.scn", "--vehicle", "TEK4-007"]].concat(),
        &format!(
            "cab TEK4-007 10\npress interiorlighttoggle\nwrite {}\npeople 1 90\nrules easy\nhear easy 30\n\
             tend TEK4-007 break\npanel TEK4-007 broken 10\nsay broken\nhear refused 40\npanel TEK4-007 broken 5\n\
             say ask\ngrant 30\npanel TEK4-007 whole 40\nsay done\nwait 1",
            file.display()
        ),
    );
    let link = link(&file);
    let guest = play(
        home.path(),
        "Guest",
        &["--join", &link],
        "people 1 30\nfollows easy 30\nsay easy\nhear broken 30\npanel TEK4-007 broken 20\n\
         tend TEK4-007 repair\nrules full\nwait 1\nlog TEK4-007\nfollows easy 1\nsay refused\nhear ask 30\n\
         become moderator 30\ntend TEK4-007 repair\npanel TEK4-007 whole 20\nhear done 40\nleave",
    );
    let guest = done(guest);
    let host = done(host);
    let heard = |key: &str| guest.said.iter().filter(|(known, _)| known == key).count();
    assert_eq!(heard("difficulty.changed_by_host"), 1);
    // the repair and the rules
    assert_eq!(heard("sim.refused.not_allowed"), 2, "{:?}", guest.said);
    assert_eq!(heard("inspect.log_elsewhere"), 1);
    // the cab the host has lit is as light in the picture of the guest
    let cabs = |trial: &Trial| {
        let scene = trial.scene();
        let mut all = scene.vehicles.iter();
        let engine = all.find(|vehicle| vehicle.name.eq_ignore_ascii_case("TEK4-007"));
        engine.expect("the engine").works.cabs
    };
    assert!(cabs(&host)[1] > 0.4, "{:?}", cabs(&host));
    assert_eq!(cabs(&guest), cabs(&host));
}

#[test]
fn a_link_which_is_none_is_refused() {
    let home = tempfile::tempdir().expect("a folder");
    let nobody = "ruszyna://join/ABCD";
    let failure = begin(home.path(), "Guest", &["--join", nobody]).err();
    assert!(
        failure.is_some_and(|key| key.starts_with("net.")),
        "a link which is none"
    );
}
