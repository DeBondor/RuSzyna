// SPDX-License-Identifier: MPL-2.0

use std::fs;
use std::io::Write;
use std::sync::{Arc, Mutex};

use rsz_addon::Cancel;
use rsz_vfs::{Layer, LayerSource, UserDir};

use super::*;
use crate::text::Level;

struct Setup {
    folder: tempfile::TempDir,
    game: Vfs,
    store: Store,
}

impl Setup {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("game");
        for (file, content) in [
            ("dynamic/pkp/x_v1/textures.txt", "skin=skin,x,,\n"),
            ("dynamic/pkp/x_v1/x.fiz", "Param. M=1"),
            ("scenery/a.scn", ""),
            ("scripts/s.py", "old"),
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let game = Vfs::new(vec![Arc::new(
            Layer::scan(LayerSource::installation(&root)).unwrap(),
        )])
        .unwrap();
        let store = Store::open(UserDir::open(&folder.path().join("addons"), &[&root]).unwrap()).unwrap();
        Self { folder, game, store }
    }

    fn archive(&self, name: &str, files: &[(&str, &str)]) -> Archive {
        let path = self.folder.path().join(name);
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

    fn whole(&self) -> Vfs {
        rsz_addon::mount(self.game.layers()[0].clone(), self.store.layers()).unwrap()
    }
}

#[test]
fn from_a_dropped_file_to_its_removal() {
    let mut setup = Setup::new();
    let first = setup.archive(
        "Pack 1.0.zip",
        &[
            (
                "ruszyna-addon.toml",
                "id = \"pack\"\nname = \"The pack\"\nversion = \"1.0\"\n",
            ),
            ("scenery/b.scn", "//$n B\n"),
            ("scenery/a.scn", "//$n Other\n"),
            ("scripts/s.py", "print(1)"),
            ("readme.txt", "Read me"),
        ],
    );
    let seen = inspect(&first, &setup.game, &setup.store, &mut ()).unwrap();
    assert!(seen.installable && seen.asks_for_scripts, "{seen:?}");
    assert_eq!(
        (seen.id.as_str(), seen.version.as_str(), seen.relation),
        ("pack", "1.0", RelationKind::New)
    );
    assert_eq!((seen.sceneries.len(), seen.conflict_count), (2, 2));
    assert_eq!(seen.scripts[0].text.as_deref(), Some("print(1)"));
    assert_eq!(seen.readme.as_deref().map(str::trim), Some("Read me"));

    // nobody was asked for the scripts, and then the wrong ones were seen
    let install = |setup: &mut Setup, archive: &Archive, scripts: ScriptChoice| {
        super::install(archive, &scripts, &setup.game.clone(), &mut setup.store, &mut ())
    };
    assert!(install(&mut setup, &first, ScriptChoice::Ask).is_err());
    let wrong = install(&mut setup, &first, ScriptChoice::Install { seen: "x".to_owned() }).unwrap_err();
    assert_eq!(wrong.message.key, "addons.other_scripts");
    assert!(setup.store.addons().is_empty());
    // without them its screens stay dark, which is said as long as it is so
    install(&mut setup, &first, ScriptChoice::LeaveOut).unwrap();
    let told = |setup: &Setup| -> Vec<String> {
        let view = AddonsView::new(&setup.store).unwrap();
        let notices = view.addons[0].notices.iter();
        notices.map(|notice| notice.message.key.clone()).collect()
    };
    assert_eq!(told(&setup), ["addons.without_scripts"]);
    assert_eq!(
        install(
            &mut setup,
            &first,
            ScriptChoice::Install {
                seen: seen.scripts_seen
            }
        )
        .unwrap(),
        "pack"
    );
    assert!(told(&setup).is_empty());

    let view = AddonsView::new(&setup.store).unwrap();
    assert_eq!(
        (view.addons[0].name.as_str(), view.addons[0].documents.as_slice()),
        ("The pack", &["readme.txt".to_owned()][..])
    );
    assert_eq!(labels(&setup.store)[0].version, "1.0");

    let second = setup.archive(
        "Pack 2.0.zip",
        &[
            (
                "ruszyna-addon.toml",
                "id = \"pack\"\nname = \"The pack\"\nversion = \"2.0\"\ndependencies = [\"more\"]\n",
            ),
            ("scenery/b.scn", "//$n B2\n"),
        ],
    );
    let update = inspect(&second, &setup.game, &setup.store, &mut ()).unwrap();
    assert_eq!(
        (
            update.relation,
            update.installed.as_deref(),
            update.conflict_count
        ),
        (RelationKind::Update, Some("1.0"), 0)
    );
    install(&mut setup, &second, ScriptChoice::Ask).unwrap();
    let view = AddonsView::new(&setup.store).unwrap();
    assert_eq!(
        (
            view.addons[0].version.as_str(),
            view.addons[0].others[0].version.as_str()
        ),
        ("2.0", "1.0")
    );
    assert_eq!(view.addons[0].notices[0].level, Level::Warning);

    let third = setup.archive(
        "other.zip",
        &[
            ("scenery/b.scn", "x"),
            ("dynamic/pkp/x_v1/textures.txt", "k=k,x,,\n"),
        ],
    );
    let conflicts = inspect(&third, &setup.game, &setup.store, &mut ())
        .unwrap()
        .conflicts;
    let conflicts: Vec<_> = conflicts
        .iter()
        .map(|one| (one.path.as_str(), one.addon.as_deref(), one.merged))
        .collect();
    assert_eq!(
        conflicts,
        [
            ("scenery/b.scn", Some("The pack"), false),
            ("dynamic/pkp/x_v1/textures.txt", None, true)
        ]
    );
    install(&mut setup, &third, ScriptChoice::Ask).unwrap();
    let view = AddonsView::new(&setup.store).unwrap();
    assert_eq!(
        (view.hidden, view.harmless, view.overlaps[0].path.as_str()),
        (1, 0, "scenery/b.scn")
    );
}

#[test]
fn a_place_from_the_player() {
    let setup = Setup::new();
    let mut archive = setup.archive("things.zip", &[("odd/thing.dds", "x")]);
    archive.place = Some("../..".to_owned());
    let failure = inspect(&archive, &setup.game, &setup.store, &mut ()).unwrap_err();
    assert_eq!(failure.message.key, "addons.bad_place");
    archive.place = Some("textures".to_owned());
    assert!(
        inspect(&archive, &setup.game, &setup.store, &mut ())
            .unwrap()
            .installable
    );
    archive.path = setup.folder.path().join("nothing.zip");
    assert!(inspect(&archive, &setup.game, &setup.store, &mut ()).is_err());
}

#[test]
fn a_check_of_the_files_and_of_what_is_in_them() {
    let mut setup = Setup::new();
    let archive = setup.archive(
        "line.zip",
        &[(
            "scenery/b.scn",
            "node -1 0 m model 0 0 0 0 no.t3d none endmodel\n",
        )],
    );
    let game = setup.game.clone();
    let id = install(&archive, &ScriptChoice::Ask, &game, &mut setup.store, &mut ()).unwrap();
    let stages = Mutex::new(Vec::new());
    let tell = |stage: &str, _: u64, _: u64, _: &str| stages.lock().unwrap().push(stage.to_owned());
    let look = |setup: &Setup, id: Option<&str>, cancel: &Cancel| {
        check(id, &setup.whole(), &setup.game, &setup.store, cancel, &tell).unwrap()
    };
    let found = look(&setup, Some(&id), &Cancel::default());
    assert!(found.complete && found.file_count == 0, "{found:?}");
    assert_eq!(
        (found.summary.level, found.faults[0].kind.as_str()),
        (Level::Fault, "missing_model")
    );
    assert_eq!(
        (
            found.faults[0].places[0].file.as_str(),
            found.faults[0].places[0].line
        ),
        ("scenery/b.scn", 1)
    );
    assert!(found.faults[0].title.pl != found.faults[0].title.en && !found.faults[0].repair.pl.is_empty());
    assert!(stages.lock().unwrap().iter().any(|stage| stage == "verifying"));

    // the same when it is switched off, and with a file somebody has changed
    setup.store.set_enabled(&id, false).unwrap();
    fs::write(setup.store.folder(&id).unwrap().join("scenery/b.scn"), "").unwrap();
    let found = look(&setup, Some(&id), &Cancel::default());
    assert_eq!(
        (found.file_count, found.files[0].message.key.as_str()),
        (1, "addons.file_changed")
    );
    assert_eq!(found.summary.message.key, "addons.check_files");
    // the game itself
    assert!(look(&setup, None, &Cancel::default()).complete);
}
