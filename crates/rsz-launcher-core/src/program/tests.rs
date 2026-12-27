// SPDX-License-Identifier: MPL-2.0

use super::package::tests::{folder, zipped};
use super::*;

/// A key of the registry for one test, gone with it.
struct Key(String);

impl Key {
    fn new(name: &str) -> Self {
        Self(format!(r"Software\RuSzyna-test-{}-{name}", std::process::id()))
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        #[cfg(windows)]
        let _ = windows_registry::CURRENT_USER.remove_tree(&self.0);
    }
}

struct World {
    at: tempfile::TempDir,
    key: Key,
}

const LAUNCHER_FILE: &str = if cfg!(windows) {
    "ruszyna-launcher.exe"
} else {
    "ruszyna-launcher"
};

impl World {
    fn new(name: &str) -> Self {
        let at = tempfile::tempdir().unwrap();
        for folder in ["menu", "desktop"] {
            fs::create_dir(at.path().join(folder)).unwrap();
        }
        Self {
            at,
            key: Key::new(name),
        }
    }

    fn places(&self) -> Places {
        Places {
            folder: Some(self.at.path().join("Zażółć gęślą/RuSzyna")),
            registry: Some(self.key.0.clone()),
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
    let world = World::new("whole");
    let first = world.package("1.0.0", &[("content/a.txt", "a1"), ("only-old/b.txt", "b")]);
    let portable = Program::at(&first, world.places());
    let view = portable.view().unwrap();
    assert_eq!(
        (view.state, view.target),
        (ProgramState::Portable, world.places().folder)
    );
    assert_eq!(
        key(portable.update(&first, &mut |_, _, _| true)),
        "program.not_installed"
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

    assert_eq!(program.remove().unwrap(), 1);
    assert_eq!(all_files(&program.folder), ["content/mine.txt"]);
    assert_eq!(all_files(&world.at.path().join("menu")), [""; 0]);
    assert_eq!(all_files(&world.at.path().join("desktop")), [""; 0]);
    #[cfg(windows)]
    for left in [
        r"Classes\ruszyna",
        r"Microsoft\Windows\CurrentVersion\Uninstall\RuSzyna",
    ] {
        assert!(
            windows_registry::CURRENT_USER
                .open(format!(r"{}\{left}", world.key.0))
                .is_err()
        );
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn discord_opens_the_launcher_until_the_player_says_no() {
    const APPLICATION: &str = "123456789012345678";
    let world = World::new("discord");
    let answers = |folder: &Path| {
        let launcher = folder.join(LAUNCHER_FILE).display().to_string();
        #[cfg(windows)]
        let command = windows_registry::CURRENT_USER
            .open(format!(
                r"{}\Classes\discord-{APPLICATION}\shell\open\command",
                world.key.0
            ))
            .and_then(|key| key.get_string(""))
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
fn a_removed_program_leaves_no_folder() {
    let world = World::new("gone");
    let program = world.install(&world.package("1", &[("content/deep/a.txt", "a")]), false);
    assert!(!program.view().unwrap().desktop);
    assert_eq!(program.remove().unwrap(), 0);
    assert!(!program.folder.exists());
    assert_eq!(key(program.remove()), "program.not_installed");
}

#[test]
fn a_folder_with_something_in_it_is_left_alone() {
    let world = World::new("taken");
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
    let world = World::new("fails");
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
    let world = World::new("cut");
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
    };
    let (old, new) = (program.folder.join(OLD), program.folder.join(NEW));
    for steps in 0..=moving.out.len() + moving.into.len() {
        let mut source = package::Source::Folder(next.clone());
        clear(&new).unwrap();
        clear(&old).unwrap();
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
    let world = World::new("other");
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
    let world = World::new("runs");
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
    assert_eq!((removed.unwrap(), ran), (0, true));
    assert!(!program.folder.exists());
}
