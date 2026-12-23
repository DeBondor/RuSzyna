// SPDX-License-Identifier: MPL-2.0

use std::fs;

use rsz_addon::{InspectOptions, InstallOptions, inspect};
use rsz_vfs::UserDir;

use super::*;
use crate::classic::Consent;
use crate::run::{Phase, RunMark, SafeMode};
use crate::settings::Settings;
use crate::text::Language;

struct Setup {
    folder: tempfile::TempDir,
    folders: Folders,
    hardware: Hardware,
}

impl Setup {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("game");
        for name in [
            "scenery/a.scn",
            "dynamic/x/x.fiz",
            "models/a.t3d",
            "textures/a.dds",
            "sounds/a.ogg",
            "data/load_weights.txt",
        ] {
            let path = game.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
        let folders = Folders::at(&folder.path().join("home")).unwrap();
        Self {
            folder,
            folders,
            hardware: Hardware::default(),
        }
    }

    fn store(&self) -> Store {
        Store::open(self.folders.addons().unwrap()).unwrap()
    }

    fn look<T>(&self, store: Option<&Store>, then: impl FnOnce(&Subject<'_>, Diagnosis) -> T) -> T {
        let game = self.folder.path().join("game");
        let subject = Subject {
            folders: &self.folders,
            game: Some(&game),
            store,
            program: Some(&game),
            hardware: &self.hardware,
            today: Date::parse("2026-12-23").unwrap(),
        };
        let found = diagnose(&subject).unwrap();
        then(&subject, found)
    }
}

fn repair_of(diagnosis: &Diagnosis, key: &str) -> Option<Repair> {
    let finding = diagnosis
        .findings
        .iter()
        .find(|finding| finding.notice.message.key == key);
    finding
        .unwrap_or_else(|| panic!("no {key} in {diagnosis:?}"))
        .repair
        .as_ref()
        .map(|offer| offer.repair.clone())
}

fn has(diagnosis: &Diagnosis, key: &str) -> bool {
    diagnosis
        .findings
        .iter()
        .any(|finding| finding.notice.message.key == key)
}

#[test]
fn each_problem_has_its_repair() {
    let setup = Setup::new();
    let mut store = setup.store();
    let logs = setup.folders.logs().unwrap();

    // two starts which failed
    for _ in 0..2 {
        let mut mark = RunMark::begin(&logs, "1", "a.scn", SafeMode::Off).unwrap();
        mark.enter(&logs, Phase::Graphics).unwrap();
        // as if the process were gone
        mark.process = 0;
        crate::store::write_json(&logs, "run.json", &mark).unwrap();
        crate::run::review(&logs).unwrap();
    }
    // the driver died twice on the same thing
    logs.write("driver_crashes.txt", b"card 1\tshadows\n").unwrap();
    setup
        .folders
        .settings
        .write("settings.toml.damaged", b"?")
        .unwrap();

    // an add-on without the one it needs
    let archive = setup.folder.path().join("a.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    for (name, text) in [
        ("ruszyna-addon.toml", "id = \"a\"\ndependencies = [\"b\"]\n"),
        ("scenery/b.scn", ""),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let plan = inspect(&archive, &InspectOptions::default(), None, Some(&store), &mut ()).unwrap();
    store
        .install(&plan, &InstallOptions::default(), None, &mut ())
        .unwrap();

    // and it is in the folder of the original
    let game = setup.folder.path().join("game");
    let classic = Classic::new(&game, &setup.folders.classic().unwrap()).unwrap();
    classic
        .apply(&store, "", &Consent { write_to: game }, &mut |_, _, _| true)
        .unwrap();

    setup.look(Some(&store), |_, found| {
        assert_eq!(
            repair_of(&found, "diagnosis.failed_start"),
            Some(Repair::ForgetFailures)
        );
        assert_eq!(
            repair_of(&found, "diagnosis.driver_crashes"),
            Some(Repair::ForgetDriverCrashes)
        );
        assert_eq!(
            repair_of(&found, "diagnosis.damaged"),
            Some(Repair::RemoveDamaged)
        );
        assert_eq!(
            repair_of(&found, "addon.problem.missing"),
            Some(Repair::DisableAddon { id: "a".to_owned() })
        );
        assert_eq!(
            repair_of(&found, "diagnosis.classic_applied"),
            Some(Repair::UndoClassic)
        );
        assert!(
            found
                .findings
                .is_sorted_by_key(|finding| std::cmp::Reverse(finding.notice.level))
        );
    });
    for repair in [
        Repair::ForgetFailures,
        Repair::ForgetDriverCrashes,
        Repair::RemoveDamaged,
        Repair::ClearCache,
    ] {
        repair_files(&repair, &setup.folders).unwrap();
        assert_ne!(repair.message().pl, repair.message().en);
    }
    assert!(repair_files(&Repair::UndoClassic, &setup.folders).is_err());
    classic.undo().unwrap();
    store.set_enabled("a", false).unwrap();
    setup.look(Some(&store), |_, found| {
        for key in [
            "diagnosis.failed_start",
            "diagnosis.driver_crashes",
            "diagnosis.damaged",
            "diagnosis.classic_applied",
        ] {
            assert!(!has(&found, key), "{key} is still there");
        }
    });
    // another program has them open
    setup.look(None, |_, found| assert!(has(&found, "error.busy")));
}

#[test]
fn how_much_room_there_is() {
    assert_eq!(room(1 << 20, "x").map(|(level, _)| level), Some(Level::Fault));
    assert_eq!(room(2 << 30, "x").map(|(level, _)| level), Some(Level::Warning));
    assert_eq!(room(50 << 30, "x"), None);
}

#[test]
fn nothing_personal_is_in_a_report() {
    let mut setup = Setup::new();
    setup.hardware.processor = "A processor".to_owned();
    let logs = setup.folders.logs().unwrap();
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| "/home/me".to_owned());
    let log = format!(
        "ERROR no file {home}\\x\nMaszynista_7 joined from 192.0.2.7\njoin ruszyna://join/ABCD-EFGH-JKMN\n"
    );
    logs.write("game.log", log.as_bytes()).unwrap();
    crate::sessions::announce(
        &logs,
        &crate::sessions::Announcement {
            process: 1,
            code: Some("ZZZZ-ZZZZ".to_owned()),
            link: "x".to_owned(),
        },
    )
    .unwrap();
    let store = setup.store();
    let mut settings = Settings::default();
    settings.set("graphics.vsync", &serde_json::json!(false)).unwrap();
    let text = setup.look(Some(&store), |subject, found| {
        report(subject, &found, &settings, "Maszynista_7", Language::Polish).unwrap()
    });
    for there in ["A processor", "vsync = false", "ERROR no file", "sceneries: 1"] {
        assert!(text.contains(there), "{there} is not in\n{text}");
    }
    for gone in [home.as_str(), "Maszynista_7", "192.0.2.7", "ABCD-EFGH", "ZZZZ"] {
        assert!(!text.contains(gone), "{gone} is in\n{text}");
    }
}

#[test]
fn the_folder_of_the_game_is_no_place_for_files_of_the_player() {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("game/scenery")).unwrap();
    let folders = Folders::at(&folder.path().join("game/home")).unwrap();
    let game = folder.path().join("game");
    let subject = Subject {
        folders: &folders,
        game: Some(&game),
        store: None,
        program: None,
        hardware: &Hardware::default(),
        today: Date::parse("2026-12-23").unwrap(),
    };
    let found = diagnose(&subject).unwrap();
    assert!(has(&found, "diagnosis.folders_in_game") && has(&found, "play.no_program"));
    let _ = UserDir::open(folder.path(), &[]);
}
