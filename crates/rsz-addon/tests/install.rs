// SPDX-License-Identifier: MPL-2.0
//! From an archive to files the game sees, and back.

mod common;

use std::fs;

use common::{GAME, World, seven, tree, zip};
use rsz_addon::{
    Cancel, Error, InspectOptions, InstallOptions, Owner, Plan, Problem, Progress, Relation, Reporter,
    Scripts, Stage, Store, inspect, mount, read_layers,
};
use rsz_vfs::VfsPath;

type Files<'a> = &'a [(&'a str, &'a [u8])];

/// A game, its add-ons, and the archives given to it.
struct Player {
    world: World,
    store: Store,
}

impl Player {
    fn new() -> Self {
        let world = World::new();
        let store = Store::open(world.addons()).unwrap();
        Self { world, store }
    }

    fn look(&self, name: &str, files: Files<'_>) -> Plan {
        let archive = if name.ends_with(".7z") {
            seven(files)
        } else {
            zip(files)
        };
        let path = self.world.write(&format!("downloads/{name}"), archive);
        let options = InspectOptions::default();
        inspect(
            &path,
            &options,
            Some(&self.world.game()),
            Some(&self.store),
            &mut (),
        )
        .unwrap()
    }

    fn put(&mut self, name: &str, files: Files<'_>) -> Result<String, Error> {
        let plan = self.look(name, files);
        let game = self.world.game();
        let options = InstallOptions::default();
        self.store
            .install(&plan, &options, Some(&game), &mut ())
            .map(|addon| addon.id.clone())
    }

    /// What the game sees in a file.
    fn sees(&self, path: &str) -> Option<String> {
        let vfs = mount(self.world.game_layer(), self.store.layers()).unwrap();
        vfs.find(path)
            .map(|file| String::from_utf8(file.read().unwrap()).unwrap())
    }

    fn order(&self) -> Vec<&str> {
        self.store
            .addons()
            .iter()
            .map(|addon| addon.id.as_str())
            .collect()
    }
}

const GRASS: &str = "textures/trawa.dds";

#[test]
fn the_game_sees_an_addon_until_it_is_switched_off_and_removed() {
    for name in ["trawa.zip", "trawa.7z"] {
        let mut player = Player::new();
        let files: Files<'_> = &[
            ("Trawa/textures/trawa.dds", b"green"),
            ("Trawa/textures/pusta.dds", b""),
            ("Trawa/czytaj.txt", b"hello"),
        ];
        let id = player.put(name, files).unwrap();
        assert_eq!(id, "trawa");
        assert_eq!(player.sees(GRASS).unwrap(), "green");
        assert_eq!(player.sees("textures/pusta.dds").unwrap(), "");
        assert_eq!(player.sees("Trawa/czytaj.txt"), None);
        assert_eq!(tree(&player.store.documents(&id).unwrap()), ["Trawa/czytaj.txt"]);
        // the game reads the same without locking anything
        assert_eq!(
            read_layers(&player.world.addons()).unwrap(),
            player.store.layers()
        );

        player.store.set_enabled(&id, false).unwrap();
        assert_eq!(player.sees(GRASS).unwrap(), "game grass");
        assert!(player.store.layers().is_empty());
        player.store.set_enabled(&id, true).unwrap();
        assert_eq!(player.sees(GRASS).unwrap(), "green");

        player.store.uninstall(&id).unwrap();
        assert_eq!(player.sees(GRASS).unwrap(), "game grass");
        assert_eq!(tree(&player.world.path("addons")), ["addons.lock", "addons.toml"]);
        assert!(!player.world.path("addons/trawa").exists());
        assert!(matches!(player.store.uninstall(&id), Err(Error::UnknownAddon(_))));
        // the game itself is as it was
        let mut names: Vec<_> = GAME.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        assert_eq!(tree(&player.world.path("game")), names);
        for (name, content) in GAME {
            assert_eq!(
                fs::read_to_string(player.world.path("game").join(name)).unwrap(),
                *content
            );
        }
    }
}

#[test]
fn the_state_is_there_after_closing() {
    let mut player = Player::new();
    player.put("a.zip", &[(GRASS, b"a")]).unwrap();
    player.put("b.zip", &[(GRASS, b"b")]).unwrap();
    player.store.set_enabled("a", false).unwrap();
    let addons = player.store.addons().to_vec();
    assert!(matches!(Store::open(player.world.addons()), Err(Error::Busy)));
    let Player { world, store } = player;
    drop(store);
    let store = Store::open(world.addons()).unwrap();
    assert_eq!(store.addons(), addons);
    assert_eq!(*store.recovery(), rsz_addon::Recovery::default());
}

#[test]
fn the_higher_addon_wins() {
    let mut player = Player::new();
    player
        .put("a.zip", &[(GRASS, b"a"), ("textures/x.dds", b"same")])
        .unwrap();
    player
        .put("b.zip", &[(GRASS, b"b"), ("textures/X.dds", b"same")])
        .unwrap();
    player.put("c.zip", &[(GRASS, b"c")]).unwrap();
    assert_eq!(player.sees(GRASS).unwrap(), "c");
    player.store.move_to("c", 0).unwrap();
    assert_eq!(player.order(), ["c", "a", "b"]);
    assert_eq!(player.sees(GRASS).unwrap(), "b");
    player.store.move_to("a", 99).unwrap();
    assert_eq!(player.order(), ["c", "b", "a"]);
    player.store.set_order(&["b", "a", "c"]).unwrap();
    assert_eq!(player.sees(GRASS).unwrap(), "c");
    for wrong in [
        &["a", "b"][..],
        &["a", "b", "b"],
        &["a", "b", "x"],
        &["a", "b", "c", "c"],
    ] {
        assert!(matches!(player.store.set_order(wrong), Err(Error::BadOrder)));
    }

    player.store.set_enabled("c", false).unwrap();
    let overlaps = player.store.overlaps().unwrap();
    let seen: Vec<_> = overlaps
        .iter()
        .map(|overlap| (overlap.path.as_str(), overlap.addons.len(), overlap.same))
        .collect();
    assert_eq!(seen, [(GRASS, 2, false), ("textures/X.dds", 2, true)]);
    assert_eq!(overlaps[0].addons, ["b", "a"]);
}

#[test]
fn conflicts_are_known_before_installing() {
    let mut player = Player::new();
    player
        .put("a.zip", &[(GRASS, b"a"), ("textures/x.dds", b"xx")])
        .unwrap();
    player.store.set_enabled("a", false).unwrap();
    let plan = player.look(
        "b.zip",
        &[
            (GRASS, b"b"),
            ("textures/x.dds", b"yyy"),
            ("textures/new.dds", b""),
        ],
    );
    let conflicts: Vec<_> = plan
        .conflicts
        .iter()
        .map(|conflict| (conflict.path.as_str(), conflict.owner.clone(), conflict.same_size))
        .collect();
    let a = Owner::Addon {
        id: "a".into(),
        enabled: false,
    };
    assert_eq!(
        conflicts,
        [
            (GRASS, Owner::Game, false),
            (GRASS, a.clone(), true),
            ("textures/x.dds", a, false)
        ]
    );
}

#[test]
fn a_newer_version_takes_the_place_of_the_old_one_and_back() {
    let mut player = Player::new();
    let version = |version: &str, grass: &str| -> Vec<(String, Vec<u8>)> {
        vec![
            (
                "ruszyna-addon.toml".into(),
                format!("id = \"trawa\"\nversion = \"{version}\"").into(),
            ),
            (GRASS.into(), grass.into()),
            (format!("textures/{version}.dds"), version.into()),
        ]
    };
    let put = |player: &mut Player, number: &str, grass: &str| {
        let files = version(number, grass);
        let files: Vec<_> = files
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect();
        let relation = player.look("x.zip", &files).relation;
        player.put(&format!("trawa {number}.zip"), &files).unwrap();
        relation
    };
    assert_eq!(put(&mut player, "1.9", "old"), Relation::New);
    player.put("inny.zip", &[("textures/y.dds", b"y")]).unwrap();
    player.store.set_enabled("trawa", false).unwrap();
    assert_eq!(
        put(&mut player, "1.10", "new"),
        Relation::Update { from: "1.9".into() }
    );
    // it stays off and in its place
    assert_eq!(player.order(), ["trawa", "inny"]);
    assert!(!player.store.get("trawa").unwrap().enabled);
    player.store.set_enabled("trawa", true).unwrap();
    assert_eq!(player.sees(GRASS).unwrap(), "new");
    assert_eq!(player.sees("textures/1.9.dds"), None);

    assert_eq!(player.store.roll_back("trawa").unwrap().version, "1.9");
    assert_eq!(player.sees(GRASS).unwrap(), "old");
    assert_eq!(player.sees("textures/1.10.dds"), None);
    assert!(matches!(
        player.store.roll_back("trawa"),
        Err(Error::NoSuchPackage(_))
    ));
    let newest = player.store.get("trawa").unwrap().packages.last().unwrap().number;
    player.store.use_package("trawa", newest).unwrap();
    assert_eq!(player.sees(GRASS).unwrap(), "new");
    assert!(matches!(
        player.store.use_package("trawa", 77),
        Err(Error::NoSuchPackage(_))
    ));

    // two are kept
    put(&mut player, "2", "newer");
    let versions = |player: &Player| -> Vec<String> {
        let addon = player.store.get("trawa").unwrap();
        addon
            .packages
            .iter()
            .map(|package| package.version.clone())
            .collect()
    };
    assert_eq!(versions(&player), ["1.10", "2"]);
    assert_eq!(
        fs::read_dir(player.world.path("addons/trawa")).unwrap().count(),
        2
    );
    // the same content again only replaces it
    assert_eq!(put(&mut player, "2", "newer"), Relation::Same);
    assert_eq!(versions(&player), ["1.10", "2"]);
    player.store.drop_others("trawa").unwrap();
    assert_eq!(versions(&player), ["2"]);
    assert_eq!(
        put(&mut player, "1.5", "older"),
        Relation::Downgrade { from: "2".into() }
    );
    assert_eq!(player.sees(GRASS).unwrap(), "older");
}

#[test]
fn another_archive_of_the_same_name_is_another_addon() {
    let mut player = Player::new();
    assert_eq!(
        player
            .put(
                "dodatek.zip",
                &[("textures/a.dds", b"1"), ("textures/b.dds", b"1")]
            )
            .unwrap(),
        "dodatek"
    );
    assert_eq!(
        player
            .put(
                "dodatek.zip",
                &[("textures/c.dds", b"1"), ("textures/d.dds", b"1")]
            )
            .unwrap(),
        "dodatek-2"
    );
    // most files in common: a new version
    assert_eq!(
        player
            .put(
                "dodatek (1).zip",
                &[
                    ("textures/c.dds", b"2"),
                    ("textures/d.dds", b"2"),
                    ("textures/e.dds", b"2")
                ]
            )
            .unwrap(),
        "dodatek-2"
    );
    // the player knows better
    let path = player.world.path("downloads/dodatek.zip");
    let with_id = |id: &str| {
        let options = InspectOptions {
            id: Some(id.into()),
            ..InspectOptions::default()
        };
        inspect(&path, &options, None, Some(&player.store), &mut ())
    };
    assert_eq!(
        with_id("dodatek").unwrap().relation,
        Relation::Update { from: String::new() }
    );
    assert_eq!(with_id("moj").unwrap().relation, Relation::New);
    for id in ["../x", "maszyna", "", "A b", "con"] {
        assert!(matches!(with_id(id), Err(Error::BadId(_))), "{id}");
    }
}

/// The mark of the internet of a file.
#[cfg(windows)]
fn mark(file: &std::path::Path) -> Option<String> {
    let mut stream = file.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    fs::read_to_string(stream).ok()
}

#[cfg(windows)]
#[test]
fn what_comes_from_the_internet_stays_marked() {
    let files: Files<'_> = &[
        ("addon/dynamic/pkp/ep99_v1/ep99.fiz", b"fiz"),
        ("addon/scenery/opis.html", b"<p>"),
        ("addon/textures/nowa.dds", b"new"),
        ("instrukcja.doc", b"how to"),
    ];
    let internet = "[ZoneTransfer]\r\nReferrerUrl=https://example.org/private\r\nZoneId=3\r\n";
    for (name, zone) in [
        ("marked.zip", Some(internet)),
        ("marked.7z", Some(internet)),
        ("own.zip", None),
    ] {
        let mut player = Player::new();
        let plan = player.look(name, files);
        if let Some(zone) = zone {
            let mut stream = plan.archive.clone().into_os_string();
            stream.push(":Zone.Identifier");
            if fs::write(&stream, zone).is_err() {
                // a file system without streams: the add-on has to be installed as ever
                assert!(
                    player
                        .store
                        .install(&plan, &InstallOptions::default(), None, &mut ())
                        .is_ok()
                );
                continue;
            }
        }
        let options = InstallOptions::default();
        let id = player
            .store
            .install(&plan, &options, None, &mut ())
            .unwrap()
            .id
            .clone();
        let documents = player.store.documents(&id).unwrap();
        let layer = documents.parent().unwrap().join("files");
        let expected = zone.map(|_| "[ZoneTransfer]\r\nZoneId=3\r\n".to_owned());
        assert_eq!(mark(&documents.join("instrukcja.doc")), expected, "{name}");
        assert_eq!(mark(&layer.join("scenery/opis.html")), expected, "{name}");
        assert_eq!(mark(&layer.join("textures/nowa.dds")), None, "{name}");
        // the content is what it was, for the game and for the check
        assert_eq!(player.sees("textures/nowa.dds").as_deref(), Some("new"));
        assert_eq!(player.sees("scenery/opis.html").as_deref(), Some("<p>"));
        assert!(
            player.store.verify(&id, None, &mut ()).unwrap().is_good(),
            "{name}"
        );
    }
}

#[test]
fn what_the_game_has_is_not_kept_twice() {
    let mut player = Player::new();
    let mut files: Vec<(&str, &[u8])> = GAME
        .iter()
        .map(|(name, content)| (*name, content.as_bytes()))
        .collect();
    assert!(matches!(player.put("gra.zip", &files), Err(Error::NothingNew)));
    files.retain(|(name, _)| *name != GRASS);
    files.push((GRASS, b"new grass!"));
    player.put("gra.zip", &files).unwrap();
    let package = player.store.get("gra").unwrap().package();
    assert_eq!((package.files, package.in_game, package.size), (8, 7, 10));
    assert_eq!(tree(&player.store.folder("gra").unwrap()), [GRASS]);
    let content = package.content.clone();

    let game = player.world.game();
    assert!(
        player
            .store
            .verify("gra", Some(&game), &mut ())
            .unwrap()
            .is_good()
    );
    // after an update of the game
    player.world.write("game/scenery/calkowo.scn", "GAME scenery");
    let found = player
        .store
        .verify("gra", Some(&player.world.game()), &mut ())
        .unwrap();
    assert_eq!(
        found.gone_from_game,
        [VfsPath::parse("scenery/calkowo.scn").unwrap()]
    );
    assert!(!found.is_good());

    // the same add-on for somebody without the game has the same mark
    let plan = player.look("gra.zip", &files);
    let options = InstallOptions {
        skip_same_as_game: false,
        scripts: Scripts::Install,
        ..InstallOptions::default()
    };
    let addon = player.store.install(&plan, &options, None, &mut ()).unwrap();
    assert_eq!(addon.package().content, content);
    assert_eq!(addon.package().in_game, 0);
}

#[test]
fn damage_is_found() {
    let mut player = Player::new();
    let files: Files<'_> = &[
        ("textures/a.dds", b"aaaa"),
        ("textures/b.dds", b"bbbb"),
        ("textures/c.dds", b"cccc"),
        ("textures/d.dds", b"d"),
    ];
    player.put("x.zip", files).unwrap();
    let good = player.store.verify("x", None, &mut ()).unwrap();
    assert!(good.is_good());
    assert_eq!(good.checked, 4);
    let folder = player.store.folder("x").unwrap();
    fs::write(folder.join("textures/a.dds"), "aaab").unwrap();
    fs::write(folder.join("textures/b.dds"), "longer").unwrap();
    fs::remove_file(folder.join("textures/c.dds")).unwrap();
    fs::write(folder.join("textures/e.exe"), "MZ").unwrap();
    let found = player.store.verify("x", None, &mut ()).unwrap();
    let path = |path| VfsPath::parse(path).unwrap();
    assert_eq!(found.changed, [path("textures/a.dds"), path("textures/b.dds")]);
    assert_eq!(found.missing, [path("textures/c.dds")]);
    assert_eq!(found.added, ["textures/e.exe"]);

    // installed again, it's whole
    player.put("x.zip", files).unwrap();
    assert!(player.store.verify("x", None, &mut ()).unwrap().is_good());
    assert_eq!(player.store.get("x").unwrap().packages.len(), 1);

    fs::remove_dir_all(player.store.folder("x").unwrap()).unwrap();
    assert_eq!(
        player.store.problems(),
        [Problem::FolderMissing { addon: "x".into() }]
    );
    assert!(player.store.layers().is_empty());
    assert_eq!(player.sees(GRASS).unwrap(), "game grass");
}

#[test]
fn scripts_need_a_decision() {
    let mut player = Player::new();
    let files: Files<'_> = &[
        ("scripts/ekran.py", b"print('game')"),
        ("scripts/zly.py", b"evil"),
        (GRASS, b"x"),
    ];
    assert!(matches!(
        player.put("s.zip", files),
        Err(Error::Scripts { count: 1 })
    ));
    assert!(player.store.addons().is_empty());

    let plan = player.look("s.zip", files);
    let game = player.world.game();
    let mut install = |scripts| {
        let options = InstallOptions {
            scripts,
            ..InstallOptions::default()
        };
        let installed = player.store.install(&plan, &options, Some(&game), &mut ());
        let package = installed.unwrap().package();
        (package.scripts, package.scripts_left_out)
    };
    // the one the game has is neither
    assert_eq!(install(Scripts::LeaveOut), (0, 1));
    assert_eq!(install(Scripts::Install), (1, 0));
    let folder = player.store.folder("s").unwrap();
    assert_eq!(tree(&folder), ["scripts/zly.py", GRASS]);
    player.store.roll_back("s").unwrap();
    assert_eq!(tree(&player.store.folder("s").unwrap()), [GRASS]);
}

#[test]
fn dependencies_of_installed_addons() {
    let mut player = Player::new();
    let needs: Files<'_> = &[
        ("ruszyna-addon.toml", b"id=\"a\"\ndependencies=[\"b >= 1.2\"]"),
        ("textures/a.dds", b"a"),
    ];
    player.put("a.zip", needs).unwrap();
    let (addon, id) = (|| "a".to_owned(), || "b".to_owned());
    assert_eq!(
        player.store.problems(),
        [Problem::Missing {
            addon: addon(),
            id: id()
        }]
    );
    player.put("b 1.1.zip", &[("textures/b.dds", b"b")]).unwrap();
    assert!(matches!(&player.store.problems()[..], [Problem::Old { version, .. }] if version == "1.2"));
    player.put("b 1.2.zip", &[("textures/b.dds", b"c")]).unwrap();
    assert_eq!(player.store.problems(), []);
    player.store.set_enabled("b", false).unwrap();
    let problems = player.store.problems();
    assert_eq!(
        problems,
        [Problem::Disabled {
            addon: addon(),
            id: id()
        }]
    );
    assert!(
        problems[0]
            .message()
            .text(rsz_addon::Language::Polish)
            .contains("wyłączony")
    );
}

#[test]
fn progress_and_stopping_at_any_moment() {
    let mut player = Player::new();
    let large: Vec<u8> = (0..300_000u32).flat_map(u32::to_le_bytes).collect();
    let files: Files<'_> = &[
        ("textures/a.dds", &large),
        ("textures/b.dds", b"b"),
        ("czytaj.txt", b"c"),
    ];
    for name in ["p.zip", "p.7z"] {
        let plan = player.look(name, files);
        let mut steps = Vec::new();
        let options = InstallOptions::default();
        let mut reporter = Reporter::new(Cancel::default(), |progress: &Progress<'_>| {
            steps.push((progress.stage, progress.done, progress.total));
        });
        player
            .store
            .install(&plan, &options, None, &mut reporter)
            .unwrap();
        player.store.uninstall("p").unwrap();
        for stage in [Stage::Unpacking, Stage::Finishing] {
            let done: Vec<_> = steps.iter().filter(|step| step.0 == stage).collect();
            assert!(done.is_sorted_by_key(|step| step.1));
            let last = done.last().unwrap();
            assert_eq!(last.1, last.2, "{stage:?}");
        }
        assert!(steps.len() > 6);

        let before = tree(&player.world.path("addons"));
        for stop in 0..steps.len() {
            let cancel = Cancel::default();
            let mut seen = 0;
            let mut reporter = Reporter::new(cancel.clone(), |_: &Progress<'_>| {
                if seen == stop {
                    cancel.cancel();
                }
                seen += 1;
            });
            let result = player.store.install(&plan, &options, None, &mut reporter);
            assert!(matches!(result, Err(Error::Cancelled)), "{stop}");
            assert_eq!(tree(&player.world.path("addons")), before);
            assert!(player.store.addons().is_empty());
        }
    }
}

#[test]
fn a_failed_update_leaves_the_old_version() {
    let mut player = Player::new();
    player.put("x.zip", &[(GRASS, b"good")]).unwrap();
    let addons = player.store.addons().to_vec();
    let plan = player.look("x.zip", &[(GRASS, b"evil")]);
    let archive = player.world.path("downloads/x.zip");
    let mut bytes = fs::read(&archive).unwrap();
    // the content of the only file, which starts after its header and its name
    let at = 30 + GRASS.len();
    bytes[at + 1] ^= 1;
    fs::write(&archive, bytes).unwrap();
    let result = player
        .store
        .install(&plan, &InstallOptions::default(), None, &mut ());
    assert!(matches!(result, Err(Error::Damaged(_))));
    assert_eq!(player.store.addons(), addons);
    assert_eq!(player.sees(GRASS).unwrap(), "good");
}

#[test]
fn not_enough_space() {
    let mut player = Player::new();
    // a zip which speaks of 4 GB in each of its files and has them nowhere; no disk of ours has 40 TB free
    let mut huge = Vec::new();
    for number in 0..10_000 {
        let mut entry = common::raw(format!("textures/{number}.dds"), "x");
        entry.size = u32::MAX - 1;
        huge.push(entry);
    }
    let path = player.world.write("downloads/huge.zip", common::raw_zip(&huge));
    let options = InspectOptions {
        limits: rsz_addon::Limits {
            ratio: u64::MAX,
            total_size: u64::MAX,
            ..Default::default()
        },
        ..Default::default()
    };
    let plan = inspect(&path, &options, None, None, &mut ()).unwrap();
    assert!(plan.is_installable(), "{:?}", &plan.faults[..1]);
    let error = player
        .store
        .install(&plan, &InstallOptions::default(), None, &mut ())
        .unwrap_err();
    assert!(
        matches!(error, Error::Space { needed, free } if needed > free),
        "{error}"
    );
}
