// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;

use rsz_addon::{InspectOptions, InstallOptions, Scripts, inspect};

use super::*;

/// Every file below a folder with its content.
fn content(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(folder: &Path, root: &Path, all: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                all.insert(format!("{name}/"), Vec::new());
                walk(&path, root, all);
            } else {
                all.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    let mut all = BTreeMap::new();
    walk(root, root, &mut all);
    all
}

struct Setup {
    folder: tempfile::TempDir,
    store: Store,
    classic: Classic,
}

impl Setup {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("game");
        for (name, text) in [
            ("scenery/a.scn", "a"),
            ("dynamic/made/fox/textures.txt", "!=e,a\nold.mat=fox,F,o\n"),
            ("dynamic/made/fox/fox.fiz", "first"),
            ("textures/grass.dds", "green"),
        ] {
            let path = game.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let open = |name: &str| UserDir::open(&folder.path().join(name), &[&game]).unwrap();
        let store = Store::open(open("addons")).unwrap();
        let classic = Classic::new(&game, &open("classic")).unwrap();
        Self {
            folder,
            store,
            classic,
        }
    }

    fn game(&self) -> PathBuf {
        self.folder.path().join("game")
    }

    fn consent(&self) -> Consent {
        Consent {
            write_to: self.game(),
        }
    }

    fn install(&mut self, name: &str, files: &[(&str, &str)]) -> String {
        let archive = self.folder.path().join(format!("{name}.zip"));
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for (file, text) in files {
            zip.start_file(*file, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let game = Arc::new(Layer::scan(LayerSource::installation(self.game())).unwrap());
        let vfs = Vfs::new(vec![game]).unwrap();
        let plan = inspect(
            &archive,
            &InspectOptions::default(),
            Some(&vfs),
            Some(&self.store),
            &mut (),
        )
        .unwrap();
        let options = InstallOptions {
            scripts: Scripts::Install,
            ..InstallOptions::default()
        };
        self.store
            .install(&plan, &options, Some(&vfs), &mut ())
            .unwrap()
            .id
            .clone()
    }

    fn apply(&self) -> Result<()> {
        self.classic
            .apply(&self.store, "1", &self.consent(), &mut |_, _, _| true)
    }
}

#[test]
fn addons_come_into_the_game_and_go_again() {
    let mut setup = Setup::new();
    let before = content(&setup.game());
    let one = setup.install(
        "one",
        &[
            ("dynamic/made/fox/textures.txt", "!=e,a\none.mat=fox,F,1\n"),
            ("dynamic/made/fox/fox.fiz", "second"),
            ("scripts/screen.py", "print(1)"),
        ],
    );
    setup.install(
        "two",
        &[
            ("dynamic/made/fox/textures.txt", "!=e,a\ntwo.mat=fox,F,2\n"),
            ("textures/new/x.dds", "x"),
        ],
    );

    let plan = setup.classic.plan(&setup.store, "1").unwrap();
    assert_eq!(
        (plan.added, plan.replaced, plan.up_to_date),
        (2, 2, false),
        "{plan:#?}"
    );
    assert_eq!(plan.merged, ["dynamic/made/fox/textures.txt"]);
    assert_eq!(plan.scripts, ["scripts/screen.py"]);
    assert_eq!(plan.notices[0].message.key, "classic.scripts");

    // without a consent for this very folder nothing happens
    for write_to in [PathBuf::new(), setup.folder.path().to_owned()] {
        let consent = Consent { write_to };
        assert!(
            setup
                .classic
                .apply(&setup.store, "1", &consent, &mut |_, _, _| true)
                .is_err()
        );
        assert!(setup.classic.write_scenario("a.scn", b"b", &consent).is_err());
    }
    assert_eq!(content(&setup.game()), before);

    setup.apply().unwrap();
    let after = content(&setup.game());
    assert_eq!(after["dynamic/made/fox/fox.fiz"], b"second");
    assert_eq!(after["textures/new/x.dds"], b"x");
    let skins = String::from_utf8(after["dynamic/made/fox/textures.txt"].clone()).unwrap();
    assert_eq!(
        skins,
        "!=e,a\r\nold.mat=fox,F,o\r\none.mat=fox,F,1\r\ntwo.mat=fox,F,2\r\n"
    );
    assert!(setup.classic.plan(&setup.store, "1").unwrap().up_to_date);
    assert!(!setup.classic.plan(&setup.store, "2").unwrap().up_to_date);
    assert!(setup.classic.is_changed());

    // another set: made of the game as it was, not of what lies there now
    setup.store.set_enabled(&one, false).unwrap();
    setup.apply().unwrap();
    let after = content(&setup.game());
    assert_eq!(after["dynamic/made/fox/fox.fiz"], b"first");
    assert!(!String::from_utf8_lossy(&after["dynamic/made/fox/textures.txt"]).contains("one.mat"));
    assert!(!after.contains_key("scripts/screen.py"));

    assert_eq!(
        setup
            .classic
            .write_scenario("a.scn", b"changed", &setup.consent())
            .unwrap(),
        "$a.scn"
    );
    assert_eq!(content(&setup.game())["scenery/$a.scn"], b"changed");
    let undone = setup.classic.undo().unwrap();
    assert!(undone.left.is_empty(), "{undone:?}");
    assert_eq!(content(&setup.game()), before);
    assert!(!setup.classic.is_changed());
}

#[test]
fn a_cancel_leaves_no_trace() {
    let mut setup = Setup::new();
    let before = content(&setup.game());
    setup.install(
        "one",
        &[
            ("dynamic/made/ox/ox.fiz", "ox"),
            ("textures/grass.dds", "blue"),
            ("textures/a/b/c.dds", "c"),
        ],
    );
    let mut seen = Vec::new();
    let failure = setup
        .classic
        .apply(&setup.store, "1", &setup.consent(), &mut |done, total, _| {
            seen.push((done, total));
            done < 2
        });
    assert_eq!(failure.unwrap_err().message.key, "error.cancelled");
    assert_eq!(seen, [(0, 3), (1, 3), (2, 3)]);
    assert_eq!(content(&setup.game()), before);
}

#[test]
fn a_scenario_never_leaves_its_folder() {
    let setup = Setup::new();
    for name in ["../a.scn", "x/../../a.scn", "a:b.scn", ""] {
        let written = setup.classic.write_scenario(name, b"b", &setup.consent());
        let outside = content(&setup.game())
            .into_keys()
            .any(|name| !name.starts_with("scenery") && name.contains('$'));
        assert!(!outside, "{name} {written:?}");
        setup.classic.remove_scenario().unwrap();
    }
}
