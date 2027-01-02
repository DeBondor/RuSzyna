// SPDX-License-Identifier: MPL-2.0

use super::fault::Faults;
use super::package::tests::{folder, zipped};
use super::*;

/// The registry of these tests is in memory, see `registry`.
const SOFTWARE: &str = "Software";

struct World {
    at: tempfile::TempDir,
}

const LAUNCHER_FILE: &str = if cfg!(windows) {
    "ruszyna-launcher.exe"
} else {
    "ruszyna-launcher"
};

impl World {
    fn new() -> Self {
        let at = tempfile::tempdir().unwrap();
        for folder in ["menu", "desktop"] {
            fs::create_dir(at.path().join(folder)).unwrap();
        }
        Self { at }
    }

    fn places(&self) -> Places {
        Places {
            folder: Some(self.at.path().join("Zażółć gęślą/RuSzyna")),
            registry: Some(SOFTWARE.to_owned()),
            menu: Some(self.at.path().join("menu")),
            desktop: Some(self.at.path().join("desktop")),
        }
    }

    fn package(&self, version: &str, files: &[(&str, &str)]) -> PathBuf {
        let launcher = format!("launcher {version}");
        let all: Vec<_> = [(LAUNCHER_FILE, launcher.as_str())]
            .into_iter()
            .chain(files.iter().copied())
            .collect();
        folder(self.at.path(), version, &all)
    }

    fn install(&self, package: &Path, desktop: bool) -> Program {
        let portable = Program::at(package, self.places());
        portable
            .install(None, None, desktop, &mut |_, _, _| true)
            .unwrap()
    }
}

fn read(program: &Program, name: &str) -> String {
    fs::read_to_string(program.folder.join(name)).unwrap_or_default()
}

fn key<T: std::fmt::Debug>(result: Result<T>) -> String {
    result.unwrap_err().message.key
}

/// Everything below a folder but the folders of our own, for comparisons.
fn all_files(folder: &Path) -> Vec<String> {
    let files = crate::store::files_below(folder).into_iter();
    files
        .filter(|file| !file.starts_with(".old") && !file.starts_with(".new"))
        .collect()
}

#[test]
fn installed_updated_taken_back_and_removed() {
    let world = World::new();
    let first = world.package("1.0.0", &[("content/a.txt", "a1"), ("only-old/b.txt", "b")]);
    let portable = Program::at(&first, world.places());
    let view = portable.view().unwrap();
    assert_eq!(
        (view.state, view.target),
        (ProgramState::Portable, world.places().folder)
    );

    let program = world.install(&first, true);
    let view = program.view().unwrap();
    assert_eq!(
        (view.state, view.version.as_str(), &view.previous),
        (ProgramState::Installed, "1.0.0", &None)
    );
    if cfg!(any(windows, target_os = "linux")) {
        assert!(view.link && view.menu && view.desktop, "{view:?}");
    }
    // something of the player's
    fs::write(program.folder.join("content/mine.txt"), "mine").unwrap();

    let second = zipped(&world.package("1.1.0", &[("content/a.txt", "a2"), ("content/new/c.txt", "c")]));
    assert_eq!(program.look_at(&second).unwrap().relation, UpdateRelation::Newer);
    program.update(&second, &mut |_, _, _| true).unwrap();
    let view = program.view().unwrap();
    assert_eq!(
        (view.version.as_str(), view.previous.as_deref()),
        ("1.1.0", Some("1.0.0"))
    );
    assert_eq!(
        (
            read(&program, "content/a.txt"),
            read(&program, "content/new/c.txt")
        ),
        ("a2".into(), "c".into())
    );
    assert!(!program.folder.join("only-old").exists() && !program.folder.join(NEW).exists());

    program.roll_back().unwrap();
    let view = program.view().unwrap();
    assert_eq!(
        (view.version.as_str(), view.previous.as_deref()),
        ("1.0.0", Some("1.1.0"))
    );
    assert_eq!(
        (read(&program, LAUNCHER_FILE), read(&program, "only-old/b.txt")),
        ("launcher 1.0.0".into(), "b".into())
    );
    assert!(!program.folder.join("content/new").exists());
    assert_eq!(program.look_at(&first).unwrap().relation, UpdateRelation::Same);

    assert_eq!(program.remove().unwrap().left, 1);
    assert_eq!(all_files(&program.folder), ["content/mine.txt"]);
    assert_eq!(all_files(&world.at.path().join("menu")), [""; 0]);
    assert_eq!(all_files(&world.at.path().join("desktop")), [""; 0]);
    #[cfg(windows)]
    for left in [
        r"Classes\ruszyna",
        r"Microsoft\Windows\CurrentVersion\Uninstall\RuSzyna",
    ] {
        assert_eq!(registry::text(&format!(r"{SOFTWARE}\{left}"), ""), None);
        assert_eq!(registry::below(&format!(r"{SOFTWARE}\{left}")), [""; 0]);
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn discord_opens_the_launcher_until_the_player_says_no() {
    const APPLICATION: &str = "123456789012345678";
    let world = World::new();
    let answers = |folder: &Path| {
        let launcher = folder.join(LAUNCHER_FILE).display().to_string();
        #[cfg(windows)]
        let command = registry::text(
            &format!(r"{SOFTWARE}\Classes\discord-{APPLICATION}\shell\open\command"),
            "",
        )
        .unwrap_or_default();
        #[cfg(not(windows))]
        let command =
            fs::read_to_string((world.at.path().join("menu")).join(format!("discord-{APPLICATION}.desktop")))
                .unwrap_or_default();
        command.contains(&launcher)
    };
    let package = world.package("1.0.0", &[]);
    let portable = Program::at(&package, world.places());
    portable.opens_from_discord(APPLICATION, true).unwrap();
    assert!(answers(&package));
    for wrong in ["", "x", r"1234567890123456\..", "12345678901234567890123"] {
        assert_eq!(
            key(portable.opens_from_discord(wrong, true)),
            "program.no_application",
            "{wrong}"
        );
    }

    // the one which was started last has it, and another one can't take it away
    let installed = world.install(&package, false);
    assert!(answers(&package));
    installed.opens_from_discord(APPLICATION, true).unwrap();
    assert!(answers(&installed.folder) && !answers(&package));
    portable.opens_from_discord(APPLICATION, false).unwrap();
    assert!(answers(&installed.folder));
    installed.opens_from_discord(APPLICATION, false).unwrap();
    assert!(!answers(&installed.folder));

    installed.opens_from_discord(APPLICATION, true).unwrap();
    installed.remove().unwrap();
    assert!(!answers(&installed.folder));
    // built from its sources it has no list of files, and nobody asks it
    let loose = tempfile::tempdir().unwrap();
    let loose = Program::at(loose.path(), world.places());
    loose.opens_from_discord(APPLICATION, true).unwrap();
    assert!(!answers(&loose.folder));
}

#[test]
fn an_unpacked_package_is_updated_where_it_lies() {
    let world = World::new();
    let files = [("content/a.txt", "a1"), ("only-old/b.txt", "b")];
    let program = Program::at(&world.package("1.0.0", &files), world.places());
    fs::write(program.folder.join("content/mine.txt"), "mine").unwrap();
    let next = zipped(&world.package("1.1.0", &[("content/a.txt", "a2")]));
    program.update(&next, &mut |_, _, _| true).unwrap();
    let view = program.view().unwrap();
    assert_eq!(
        (view.state, view.version.as_str(), view.previous.as_deref()),
        (ProgramState::Portable, "1.1.0", Some("1.0.0"))
    );
    assert_eq!(
        (read(&program, "content/a.txt"), read(&program, LAUNCHER_FILE)),
        ("a2".into(), "launcher 1.1.0".into())
    );
    assert_eq!(read(&program, "content/mine.txt"), "mine");
    assert!(!program.folder.join("only-old").exists());
    // nobody asked for an entry in the menu
    assert_eq!(all_files(&world.at.path().join("menu")), [""; 0]);
    assert_eq!(all_files(&world.at.path().join("desktop")), [""; 0]);

    program.roll_back().unwrap();
    let view = program.view().unwrap();
    assert_eq!(
        (view.state, view.version.as_str(), view.previous.as_deref()),
        (ProgramState::Portable, "1.0.0", Some("1.1.0"))
    );
    // it isn't installed, so it isn't removed from here either
    assert_eq!(key(program.remove()), "program.not_installed");

    // cut short in the middle, when its list is already away
    let moving = Moving {
        out: vec![package::MANIFEST.to_owned()],
        ..Moving::default()
    };
    write_json(&program.folder.join(MOVING), &moving).unwrap();
    clear(&program.folder.join(OLD), &[]).unwrap();
    let list = program.folder.join(package::MANIFEST);
    rename(&list, &program.folder.join(OLD).join(package::MANIFEST)).unwrap();
    assert_eq!(program.seen().unwrap().state, ProgramState::Loose);
    assert!(program.folder.join(MOVING).exists(), "looking changes nothing");
    let view = program.view().unwrap();
    assert_eq!(
        (view.state, view.version.as_str()),
        (ProgramState::Portable, "1.0.0")
    );
    assert_eq!(view.notices[0].message.key, "program.cut_short");

    // what was built from its sources has no list, and is left alone
    let loose = Program::at(&world.at.path().join("menu"), world.places());
    assert_eq!(
        key(loose.update(&next, &mut |_, _, _| true)),
        "program.not_released"
    );
    assert_eq!(key(loose.roll_back()), "program.not_released");
}

#[test]
fn a_removed_program_leaves_no_folder() {
    let world = World::new();
    let program = world.install(&world.package("1", &[("content/deep/a.txt", "a")]), false);
    assert!(!program.view().unwrap().desktop);
    assert_eq!(program.remove().unwrap(), Removed::default());
    assert!(!program.folder.exists());
    assert_eq!(key(program.remove()), "program.not_installed");
}

#[test]
fn a_folder_with_something_in_it_is_left_alone() {
    let world = World::new();
    let package = world.package("1", &[]);
    let taken = world.at.path().join("mine");
    fs::create_dir(&taken).unwrap();
    fs::write(taken.join("notes.txt"), "mine").unwrap();
    let portable = Program::at(&package, world.places());
    assert_eq!(
        key(portable.install(None, Some(&taken), false, &mut |_, _, _| true)),
        "program.folder_taken"
    );
    assert_eq!(all_files(&taken), ["notes.txt"]);
    // stopped by the player: nothing is left
    let stopped = portable.install(None, None, false, &mut |_, _, _| false);
    assert_eq!(key(stopped), "error.cancelled");
    assert!(!world.places().folder.unwrap().exists());
}

#[test]
fn an_update_which_fails_changes_nothing() {
    let world = World::new();
    let program = world.install(&world.package("1", &[("content/a.txt", "a1")]), false);
    let before = all_files(&program.folder);
    // a damaged file
    let damaged = world.package("2", &[("content/a.txt", "a2"), ("content/b.txt", "b")]);
    fs::write(damaged.join("content/b.txt"), "x").unwrap();
    assert_eq!(
        key(program.update(&damaged, &mut |_, _, _| true)),
        "program.damaged"
    );
    assert_eq!(
        (all_files(&program.folder), read(&program, "content/a.txt")),
        (before.clone(), "a1".into())
    );
    // a file of the player's where a new one has to go: found in the middle of the change
    let other = world.package("3", &[("content/a.txt", "a3"), ("content/mine.txt", "ours")]);
    fs::write(program.folder.join("content/mine.txt"), "mine").unwrap();
    assert_eq!(
        key(program.update(&other, &mut |_, _, _| true)),
        "program.in_the_way"
    );
    assert_eq!(
        (
            read(&program, "content/a.txt"),
            read(&program, "content/mine.txt")
        ),
        ("a1".into(), "mine".into())
    );
    assert_eq!(read(&program, LAUNCHER_FILE), "launcher 1");
    assert_eq!(program.view().unwrap().version, "1");
    assert!(!program.folder.join(MOVING).exists());
}

/// Cuts a change short after each of its steps, as a loss of power would, and looks whether the next start mends it.
#[test]
fn a_change_which_was_cut_short_is_undone() {
    let world = World::new();
    let program = world.install(
        &world.package("1", &[("content/a.txt", "a1"), ("old/b.txt", "b")]),
        false,
    );
    let next = world.package("2", &[("content/a.txt", "a2"), ("new/c.txt", "c")]);
    let before = all_files(&program.folder);
    let (package, _) = package::open(&next).unwrap();
    let names = |package: &Package| -> Vec<String> {
        package
            .files
            .iter()
            .map(|file| file.path.clone())
            .chain([package::MANIFEST.to_owned()])
            .collect()
    };
    let moving = Moving {
        out: names(&program.installed().unwrap()),
        into: names(&package),
        back: false,
    };
    let (old, new) = (program.folder.join(OLD), program.folder.join(NEW));
    for steps in 0..=moving.out.len() + moving.into.len() {
        let mut source = package::Source::Folder(next.clone());
        clear(&new, &[]).unwrap();
        clear(&old, &[]).unwrap();
        package::unpack(&package, &mut source, &new, &mut |_, _| true).unwrap();
        write_json(&program.folder.join(MOVING), &moving).unwrap();
        let out = moving
            .out
            .iter()
            .map(|name| (program.folder.join(name), old.join(name)));
        let into = moving
            .into
            .iter()
            .map(|name| (new.join(name), program.folder.join(name)));
        for (from, to) in out.chain(into).take(steps) {
            rename(&from, &to).unwrap();
        }
        let view = program.view().unwrap();
        assert_eq!(
            (view.version.as_str(), view.notices[0].message.key.as_str()),
            ("1", "program.cut_short")
        );
        assert_eq!(all_files(&program.folder), before, "after {steps} steps");
        assert_eq!(
            (read(&program, "content/a.txt"), read(&program, "old/b.txt")),
            ("a1".into(), "b".into())
        );
        assert!(program.view().unwrap().notices.is_empty());
    }
    // a note which is itself cut off
    fs::write(program.folder.join(MOVING), "{\"out\":[").unwrap();
    assert_eq!(program.view().unwrap().version, "1");
    assert_eq!(all_files(&program.folder), before);
}

#[test]
fn a_package_for_another_system_is_refused() {
    let world = World::new();
    let package = world.package("2", &[]);
    let list = package.join(package::MANIFEST);
    let text = fs::read_to_string(&list).unwrap();
    fs::write(&list, text.replace(std::env::consts::ARCH, "z80")).unwrap();
    let program = Program::at(&package, world.places());
    assert_eq!(key(program.look_at(&package)), "program.other_system");
    assert_eq!(
        key(program.install(None, None, false, &mut |_, _, _| true)),
        "program.other_system"
    );
}

/// A program which runs can be updated and removed.
#[test]
#[cfg(windows)]
fn a_running_program_is_no_obstacle() {
    let world = World::new();
    let package = world.package("1", &[("runs.exe", "x")]);
    let program = world.install(&package, false);
    // any small program of the system will do
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
    let runs = program.folder.join("runs.exe");
    fs::copy(system, &runs).unwrap();
    let mut child = std::process::Command::new(&runs)
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let updated = program.update(&world.package("2", &[("runs.exe", "y")]), &mut |_, _, _| true);
    let removed = program.remove();
    let ran = child.try_wait().unwrap().is_none();
    child.kill().unwrap();
    child.wait().unwrap();
    updated.unwrap();
    assert_eq!((removed.unwrap(), ran), (Removed::default(), true));
    assert!(!program.folder.exists());
}

/// The version, the one to go back to, and all files with what is in them.
type Stands = (String, Option<String>, Vec<(String, String)>);

/// How things are at the next start.
fn stands(program: &Program) -> Stands {
    let view = program.view().unwrap();
    let files = all_files(&program.folder).into_iter();
    let files = files.map(|name| (name.clone(), read(program, &name))).collect();
    (view.version, view.previous, files)
}

/// The first version, the second one over it, and a file of the player's.
fn updated(world: &World) -> Program {
    let first = world.package("1", &[("content/a.txt", "a1"), ("only-old/b.txt", "b")]);
    let program = world.install(&first, false);
    let second = world.package("2", &[("content/a.txt", "a2"), ("new/c.txt", "c")]);
    program.update(&second, &mut |_, _, _| true).unwrap();
    fs::write(program.folder.join("content/mine.txt"), "mine").unwrap();
    program
}

/// Goes back while these steps fail, looks what the next start finds, and gives the steps there were. Afterwards all is as it was.
fn go_back_with(program: &Program, faults: &Faults, second: &Stands, first: &Stands) -> Vec<&'static str> {
    let faulty = Program {
        faults: faults.clone(),
        ..program.clone()
    };
    let gone = faulty.roll_back();
    let found = stands(program);
    let steps = faults.done();
    if gone.is_ok() {
        assert_eq!(&found, first, "{steps:?}");
    }
    if &found != first {
        assert_eq!(&found, second, "{steps:?}");
        // nothing is lost: the older version can still be tried again
        program.roll_back().unwrap();
        assert_eq!(&stands(program), first, "{steps:?}");
    }
    program.roll_back().unwrap();
    assert_eq!(&stands(program), second, "{steps:?}");
    steps
}

#[test]
fn going_back_ends_well_whichever_step_fails() {
    let world = World::new();
    let program = updated(&world);
    let second = stands(&program);
    program.roll_back().unwrap();
    let first = stands(&program);
    program.roll_back().unwrap();
    assert_eq!(
        ((&*first.0, first.1.as_deref()), (&*second.0, second.1.as_deref())),
        (("1", Some("2")), ("2", Some("1")))
    );

    let whole = go_back_with(&program, &Faults::default(), &second, &first);
    assert!(whole.len() > 12, "{whole:?}");
    for step in 0..whole.len() {
        let steps = go_back_with(&program, &Faults::at(&[step]), &second, &first);
        go_back_with(&program, &Faults::power_off_at(step), &second, &first);
        // and something else fails while the first fault is made good
        for other in step + 1..steps.len() {
            go_back_with(&program, &Faults::at(&[step, other]), &second, &first);
        }
    }
}

#[test]
fn a_file_in_the_way_back_costs_no_version() {
    let world = World::new();
    let program = updated(&world);
    let mine = program.folder.join("only-old/b.txt");
    fs::create_dir(mine.parent().unwrap()).unwrap();
    fs::write(&mine, "mine").unwrap();
    let before = stands(&program);
    for _ in 0..2 {
        assert_eq!(key(program.roll_back()), "program.in_the_way");
        assert_eq!(stands(&program), before);
    }
    fs::remove_file(&mine).unwrap();
    program.roll_back().unwrap();
    assert_eq!(
        (program.view().unwrap().version, read(&program, "only-old/b.txt")),
        ("1".into(), "b".into())
    );
}

#[test]
fn a_file_the_player_deleted_is_not_missed_on_the_way_back() {
    let world = World::new();
    let program = world.install(
        &world.package("1", &[("content/a.txt", "a1"), ("content/readme.txt", "r")]),
        false,
    );
    fs::remove_file(program.folder.join("content/readme.txt")).unwrap();
    program
        .update(&world.package("2", &[("content/a.txt", "a2")]), &mut |_, _, _| {
            true
        })
        .unwrap();
    program.roll_back().unwrap();
    assert_eq!(
        (program.view().unwrap().version, read(&program, "content/a.txt")),
        ("1".into(), "a1".into())
    );
}

/// The note protects nothing if it is still on its way to the disk when the power goes.
#[test]
fn the_note_is_on_the_disk_before_a_file_moves() {
    let world = World::new();
    let watched = |program: &Program| Program {
        faults: Faults::default(),
        ..program.clone()
    };
    let program = updated(&world);
    let (back, forth) = (watched(&program), watched(&program));
    back.roll_back().unwrap();
    forth
        .update(&world.package("3", &[]), &mut |_, _, _| true)
        .unwrap();
    for steps in [back.faults.done(), forth.faults.done()] {
        let place = |what: &str| steps.iter().position(|step| *step == what);
        assert!(place("flush").unwrap() < place("move").unwrap(), "{steps:?}");
        for pair in steps.windows(2).filter(|pair| pair[0] == "note") {
            assert_eq!(pair[1], "flush", "{steps:?}");
        }
    }
}

/// As long as the launcher is there, the system knows how to remove it.
#[test]
fn removing_which_fails_can_be_done_again() {
    for step in 0.. {
        let world = World::new();
        let package = world.package(
            "1",
            &[("another.exe", "x"), ("content/a.txt", "a"), ("z.txt", "z")],
        );
        let program = world.install(&package, true);
        let faulty = Program {
            faults: Faults::at(&[step]),
            ..program.clone()
        };
        let removed = faulty.remove();
        if let Ok(removed) = removed {
            if step < faulty.faults.done().len() {
                // the last file of all: RuSzyna is gone, and the player hears that something is left
                assert_eq!(
                    (removed.left, all_files(&program.folder)),
                    (1, vec![INSTALLED.to_owned()])
                );
                continue;
            }
            assert_eq!(removed, Removed::default());
            assert!(step > 5 && !program.folder.exists());
            break;
        }
        let known = system::known(&program.places, &program.folder);
        // elsewhere the system isn't told of it, so there is nothing to keep
        let is_told = cfg!(any(windows, target_os = "linux"));
        let launcher = program.folder.join(LAUNCHER_FILE).exists();
        assert!(
            !launcher || !is_told || (known.menu && known.link && known.desktop),
            "step {step}"
        );
        assert_eq!(program.remove().unwrap(), Removed::default(), "step {step}");
        assert!(!program.folder.exists());
        assert_eq!(
            system::known(&program.places, &program.folder),
            system::Known::default()
        );
    }
}

#[cfg(windows)]
#[test]
fn a_registry_which_refuses_does_not_end_the_removal_half_way() {
    let world = World::new();
    let program = world.install(&world.package("1", &[]), false);
    registry::refuse(true);
    assert_eq!(key(program.remove()), "program.registry");
    registry::refuse(false);
    assert!(program.view().unwrap().link);
    program.remove().unwrap();
    assert!(!program.folder.exists());
    assert_eq!(registry::below(SOFTWARE), [""; 0]);
}

/// Windows moves a program which runs only within its disk. A folder which isn't there stands for one on another.
#[test]
#[cfg(windows)]
fn a_running_launcher_is_removed_from_another_disk_than_that_of_temporary_files() {
    let world = World::new();
    let installed = world.install(&world.package("1", &[("content/a.txt", "a")]), false);
    let program = Program {
        faults: Faults::with_temporary(world.at.path().join("another disk")),
        ..installed
    };
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
    let launcher = program.folder.join(LAUNCHER_FILE);
    fs::copy(system, &launcher).unwrap();
    let mut child = std::process::Command::new(&launcher)
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let removed = program.remove();
    let ran = child.try_wait().unwrap().is_none();
    child.kill().unwrap();
    child.wait().unwrap();
    let removed = removed.unwrap();
    assert!(ran && !program.folder.exists());
    // the player is told where it went
    assert_eq!((removed.left, removed.aside.len()), (0, 1));
    assert!(removed.aside[0].is_file());
    assert_eq!(removed.aside[0].parent(), program.folder.parent());
}

/// Windows puts a link into the command as it is, quotes included.
#[cfg(windows)]
#[test]
fn a_link_is_registered_so_that_it_brings_no_options_along() {
    const DISCORD: &str = "discord-123456789012345678";
    let command = |scheme: &str| format!(r"{SOFTWARE}\Classes\{scheme}\shell\open\command");
    let open = |folder: &Path| format!("\"{}\" \"%1\"", folder.join(LAUNCHER_FILE).display());
    let guarded = |folder: &Path| format!("\"{}\" -- \"%1\"", folder.join(LAUNCHER_FILE).display());
    let world = World::new();
    let program = world.install(&world.package("1", &[]), false);
    program.opens_from_discord(&DISCORD[8..], true).unwrap();
    let is = |scheme: &str| registry::text(&command(scheme), "").unwrap();
    assert_eq!(
        (is("ruszyna"), is(DISCORD)),
        (guarded(&program.folder), guarded(&program.folder))
    );

    // as an earlier version did it. Another program's and those of another folder aren't ours to change
    let elsewhere = world.at.path().join("elsewhere");
    let others = [
        ("discord-999999999999999", open(&elsewhere)),
        ("discord-888888888888888", "\"C:\\game.exe\" \"%1\"".to_owned()),
        ("steam", open(&program.folder)),
    ];
    for scheme in ["ruszyna", DISCORD] {
        registry::set_text(&command(scheme), "", &open(&program.folder)).unwrap();
    }
    for (scheme, text) in &others {
        registry::set_text(&command(scheme), "", text).unwrap();
    }
    assert!(program.view().unwrap().link, "an old one opens it, too");
    program.mend_links().unwrap();
    assert_eq!(
        (is("ruszyna"), is(DISCORD)),
        (guarded(&program.folder), guarded(&program.folder))
    );
    for (scheme, text) in &others {
        assert_eq!(&is(scheme), text);
    }

    // an old one is made anew when Discord is asked about again, and goes with the program
    registry::set_text(&command(DISCORD), "", &open(&program.folder)).unwrap();
    program.opens_from_discord(&DISCORD[8..], true).unwrap();
    assert_eq!(is(DISCORD), guarded(&program.folder));
    registry::set_text(&command(DISCORD), "", &open(&program.folder)).unwrap();
    program.remove().unwrap();
    assert_eq!(registry::text(&command(DISCORD), ""), None);
}

/// The same on Linux, whose entries are files, so that this can be tried everywhere.
#[test]
fn an_entry_of_linux_brings_no_options_along() {
    use super::system::of_linux;
    let world = World::new();
    let (places, folder) = (world.places(), world.at.path().join("program"));
    let entries = ["ruszyna.desktop", "discord-123456789012345678.desktop"]
        .map(|name| (places.menu.as_ref()).unwrap().join(name));
    of_linux::register(&places, &folder, "1", 0, false).unwrap();
    of_linux::answer(&places, &folder, "discord-123456789012345678", true).unwrap();
    let texts = || entries.each_ref().map(|entry| fs::read_to_string(entry).unwrap());
    let good = texts();
    assert!(good.iter().all(|text| text.contains("\" -- %u\n")), "{good:?}");

    for (entry, text) in entries.iter().zip(&good) {
        fs::write(entry, text.replace(" -- %u", " %u")).unwrap();
    }
    of_linux::mend(&places, &world.at.path().join("elsewhere")).unwrap();
    assert!(texts().iter().all(|text| text.contains("\" %u\n")));
    of_linux::mend(&places, &folder).unwrap();
    assert_eq!(texts(), good);
    assert!(of_linux::known(&places, &folder).link);
    of_linux::forget(&places, &folder).unwrap();
    assert!(!entries.iter().any(|entry| entry.exists()));
}
