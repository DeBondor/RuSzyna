// SPDX-License-Identifier: MPL-2.0
//! The add-ons after a crash.

use std::fs;

use crate::crash::Crash;
use crate::state::STATE;
use crate::store::UNPACKING;
use crate::testing::{World, tree, zip};
use crate::{Error, InspectOptions, InstallOptions, Store, inspect};

const GRASS: &str = "textures/trawa.dds";

fn put(world: &World, store: &mut Store, content: &str) -> crate::Result<()> {
    let archive = world.write(
        "downloads/x.zip",
        zip(&[(GRASS, content.as_bytes()), ("czytaj.txt", b"x")]),
    );
    let plan = inspect(&archive, &InspectOptions::default(), None, Some(store), &mut ())?;
    store
        .install(&plan, &InstallOptions::default(), None, &mut ())
        .map(drop)
}

/// What the only add-on has, if there's one, after a look at everything around it.
fn content(world: &World, store: &Store) -> Option<String> {
    let mut expected = 2;
    for addon in store.addons() {
        assert!(store.verify(&addon.id, None, &mut ()).unwrap().is_good());
        // three files describe each package, and there's one readme
        expected += addon.packages.len() * 4;
    }
    let files = tree(&world.path("addons"));
    assert_eq!(files.len(), expected, "{files:?}");
    assert!(store.state.discard.is_empty() && !world.path("addons").join(UNPACKING).exists());
    let folder = store.folder("x").ok()?;
    Some(fs::read_to_string(folder.join(GRASS)).unwrap())
}

#[test]
fn a_crash_at_any_step_leaves_the_old_or_the_new() {
    // which of the two it is after a crash at each step: the change is done once the state says so
    for (first, action) in [
        (None, "install"),
        (Some("old"), "install"),
        (Some("old"), "uninstall"),
    ] {
        let mut outcomes = Vec::new();
        for step in 0.. {
            let world = World::new();
            let mut store = Store::open(world.addons()).unwrap();
            if let Some(first) = first {
                put(&world, &mut store, first).unwrap();
                put(&world, &mut store, "older").unwrap();
                store.roll_back("x").unwrap();
                assert_eq!(content(&world, &store).as_deref(), Some("old"));
            }
            store.crash = Crash::after(step);
            let result = match action {
                "install" => put(&world, &mut store, "new"),
                _ => store.uninstall("x"),
            };
            let crashed = store.crash.has_come() && result.is_err();
            drop(store);
            let store = Store::open(world.addons()).unwrap();
            assert_eq!(store.recovery().rebuilt, None);
            outcomes.push(content(&world, &store));
            if !crashed {
                break;
            }
        }
        let new = match action {
            "install" => Some("new".to_owned()),
            _ => None,
        };
        let changed = outcomes.iter().position(|outcome| *outcome == new).unwrap();
        let old = first.map(str::to_owned);
        assert!(
            outcomes[..changed].iter().all(|outcome| *outcome == old),
            "{outcomes:?}"
        );
        assert!(
            outcomes[changed..].iter().all(|outcome| *outcome == new),
            "{outcomes:?}"
        );
        assert!(
            outcomes.len() >= if action == "install" { 6 } else { 2 },
            "{outcomes:?}"
        );
    }
}

#[test]
fn a_broken_state_is_made_again_of_the_folders() {
    for broken in [Some("version = 1\nnext = "), Some(""), None] {
        let world = World::new();
        let mut store = Store::open(world.addons()).unwrap();
        put(&world, &mut store, "one").unwrap();
        put(&world, &mut store, "two").unwrap();
        let mut addons = store.addons().to_vec();
        let next = store.state.next;
        drop(store);
        let state = world.path("addons").join(STATE);
        match broken {
            Some(text) => fs::write(&state, text).unwrap(),
            None => fs::remove_file(&state).unwrap(),
        }
        // what isn't a package stays where it is
        world.write("addons/x/99/notes.txt", "mine");
        world.write("addons/Moje pliki/notes.txt", "mine");

        let store = Store::open(world.addons()).unwrap();
        let name = broken.map_or(String::new(), |_| "addons.broken-1.toml".to_owned());
        assert_eq!(store.recovery().rebuilt.as_ref(), Some(&name));
        assert_eq!(
            world.path("addons").join("addons.broken-1.toml").exists(),
            broken.is_some()
        );
        // nobody knows whether it was on
        addons[0].enabled = false;
        assert_eq!(store.addons(), addons);
        assert_eq!((next, store.state.next), (3, 100));
        assert!(
            world.path("addons/x/99/notes.txt").exists()
                && world.path("addons/Moje pliki/notes.txt").exists()
        );
        drop(store);
        assert_eq!(Store::open(world.addons()).unwrap().recovery().rebuilt, None);
    }
}

#[test]
fn an_edited_state_deletes_nothing_it_should_not() {
    let world = World::new();
    let mut store = Store::open(world.addons()).unwrap();
    put(&world, &mut store, "one").unwrap();
    let mut state = store.state.clone();
    world.write("addons/moje/notes.txt", "mine");
    state.discard = ["x/1", "moje", "../game", "x", "", "x/1/files", "C:/x"]
        .map(String::from)
        .to_vec();
    store.commit(state).unwrap();
    drop(store);
    let store = Store::open(world.addons()).unwrap();
    assert!(store.state.discard.is_empty());
    assert_eq!(store.recovery().discarded, 0);
    assert!(store.verify("x", None, &mut ()).unwrap().is_good());
    assert!(world.path("addons/moje/notes.txt").exists() && world.path("game/eu07.exe").exists());
}

#[test]
fn a_newer_state_stays_as_it_is() {
    let world = World::new();
    let text = "version = 7\nmore = true\n";
    let path = world.write("addons/addons.toml", text);
    assert!(matches!(
        Store::open(world.addons()),
        Err(Error::NewerState { version: 7 })
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), text);
}

#[test]
fn half_written_states_are_cleared() {
    let world = World::new();
    let mut store = Store::open(world.addons()).unwrap();
    put(&world, &mut store, "one").unwrap();
    drop(store);
    world.write("addons/addons.toml.0.tmp", "version = 1\nne");
    world.write("addons/.unpacking/files/textures/half.dds", "ha");
    let store = Store::open(world.addons()).unwrap();
    assert_eq!(content(&world, &store).as_deref(), Some("one"));
    assert_eq!(store.recovery().discarded, 1);
}

#[test]
fn a_folder_in_use_is_deleted_later() {
    let world = World::new();
    let mut store = Store::open(world.addons()).unwrap();
    put(&world, &mut store, "one").unwrap();
    // as a game which is running holds it, and Windows then doesn't let it be deleted
    let path = store.folder("x").unwrap().join(GRASS);
    let mut open = fs::File::options();
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut open, 1);
    let file = open.read(true).open(&path).unwrap();
    store.uninstall("x").unwrap();
    assert!(store.addons().is_empty());
    assert_eq!(path.exists(), cfg!(windows));
    drop((file, store));
    let store = Store::open(world.addons()).unwrap();
    assert_eq!(content(&world, &store), None);
    assert!(!world.path("addons/x").exists());
}
