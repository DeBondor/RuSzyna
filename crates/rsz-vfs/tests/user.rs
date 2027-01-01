// SPDX-License-Identifier: MPL-2.0
//! The folder for writing, and the index kept in it.
mod common;

use std::fs;
use std::io::{Seek, SeekFrom, Write};

use common::{link, scratch, write};
use rsz_vfs::{CacheUse, Error, LayerSource, UserDir, UserLocations, open_cached};

fn names(dir: &UserDir, path: &str) -> Vec<String> {
    dir.list(path)
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect()
}

#[test]
fn it_can_not_overlap_the_installation() {
    let dir = scratch();
    let game = dir.path().join("Game");
    fs::create_dir_all(game.join("data")).unwrap();
    link(&dir.path().join("link"), &game);
    let open = |path: &str| UserDir::open(&dir.path().join(path), &[&game]);
    for path in ["Game", "Game/data", "Game/new/deeper", "", "link/user"] {
        assert!(matches!(open(path), Err(Error::Protected { .. })), "{path}");
    }
    // Linux and macOS don't say where the way up from a missing folder leads, which is refused as well
    assert!(open("x/../Game/new").is_err());
    if cfg!(windows) {
        assert!(matches!(open("x/../Game/new"), Err(Error::Protected { .. })));
        assert!(matches!(open("GAME/new"), Err(Error::Protected { .. })));
    }
    assert!(!game.join("new").exists() && !game.join("user").exists());
    // a name which only starts the same
    assert!(open("Game2/user").is_ok());
    // protected also before the game is there
    let later = dir.path().join("later");
    assert!(matches!(
        UserDir::open(&later.join("x"), &[&later]),
        Err(Error::Protected { .. })
    ));
    // an index of the game isn't written over the game either, whatever the folder was opened with
    let careless = UserDir::open(&game.join("cache"), &[]).unwrap();
    assert!(matches!(
        open_cached(LayerSource::installation(&game), &careless),
        Err(Error::Protected { .. })
    ));
}

#[test]
fn no_name_and_no_link_leads_a_write_out() {
    let dir = scratch();
    let game = dir.path().join("game");
    write(&game, "eu07.ini", "old");
    let user = UserDir::open(&dir.path().join("user"), &[&game]).unwrap();
    for path in ["../game/eu07.ini", "/x", "C:/x", "nul", "a/com1.txt", "a:b"] {
        assert!(matches!(user.write(path, b"new"), Err(Error::Path(_))), "{path}");
        assert!(matches!(user.append(path), Err(Error::Path(_))), "{path}");
    }
    link(&user.root().join("way"), &game);
    for path in ["way/eu07.ini", "way/new/x", "way"] {
        assert!(matches!(user.write(path, b"new"), Err(Error::Link(_))), "{path}");
        assert!(matches!(user.append(path), Err(Error::Link(_))), "{path}");
        assert!(matches!(user.create_folder(path), Err(Error::Link(_))), "{path}");
        assert!(matches!(user.remove_file(path), Err(Error::Link(_))), "{path}");
        assert!(matches!(user.remove_folder(path), Err(Error::Link(_))), "{path}");
    }
    assert!(user.write("", b"x").is_err() && user.remove_folder("").is_err());
    assert_eq!(fs::read_dir(&game).unwrap().count(), 1);
    assert_eq!(fs::read(game.join("eu07.ini")).unwrap(), b"old");
}

// the cases of tests/unit/test_write_file_whole.cpp
#[test]
fn a_file_is_replaced_whole_or_not_at_all() {
    let dir = scratch();
    let user = UserDir::open(dir.path(), &[]).unwrap();
    user.write("a/file.txt", b"old").unwrap();
    user.write("a/file.txt", b"new content").unwrap();
    assert_eq!(user.read("a/file.txt", 100).unwrap(), b"new content");
    assert!(matches!(user.read("a/file.txt", 10), Err(Error::TooLarge { .. })));

    // given up on the way
    let mut half = user.create("a/file.txt").unwrap();
    half.write_all(&[7; 100_000]).unwrap();
    assert_eq!(names(&user, "a").len(), 2);
    drop(half);
    assert_eq!(names(&user, "a"), ["file.txt"]);
    assert_eq!(user.read("a/file.txt", 100).unwrap(), b"new content");

    // a folder with something in it can't be replaced by a file
    user.write("taken/inside.txt", b"x").unwrap();
    assert!(user.write("taken", b"new").is_err());
    assert_eq!(names(&user, ""), ["a", "taken"]);
    assert_eq!(names(&user, "taken"), ["inside.txt"]);
}

#[test]
fn files_are_written_in_pieces_appended_listed_and_deleted() {
    let dir = scratch();
    let user = UserDir::open(&dir.path().join("new/user"), &[]).unwrap();
    // two at once, the later commit stays
    let (mut one, mut two) = (user.create("s/x").unwrap(), user.create("s/x").unwrap());
    one.write_all(b"head....tail").unwrap();
    one.seek(SeekFrom::Start(4)).unwrap();
    one.write_all(b"body").unwrap();
    two.write_all(b"two").unwrap();
    two.commit().unwrap();
    one.commit().unwrap();
    assert_eq!(user.read("s/x", 100).unwrap(), b"headbodytail");
    assert_eq!(user.open_file("S/X").unwrap().size(), 12);

    user.append("Logs/log.txt").unwrap().write_all(b"a").unwrap();
    user.append("logs/LOG.txt").unwrap().write_all(b"b").unwrap();
    assert_eq!(user.read("logs/log.txt", 9).unwrap(), b"ab");
    let logs = user.subfolder("logs").unwrap();
    let entry = &logs.list("").unwrap()[0];
    assert_eq!(
        (entry.name.as_str(), entry.is_folder, entry.size),
        ("log.txt", false, 2)
    );
    assert_eq!(names(&user, ""), ["Logs", "s"]);

    user.remove_file("s/x").unwrap();
    assert!(!user.exists("s/x") && user.exists("s"));
    assert!(user.read("s/x", 9).unwrap_err().is_missing());
    user.remove_folder("s").unwrap();
    assert!(!user.exists("s"));
}

#[test]
fn an_index_is_kept_and_a_broken_one_made_again() {
    let dir = scratch();
    let game = dir.path().join("game");
    write(&game, "a/one", "1");
    let cache = UserDir::open(&dir.path().join("cache"), &[&game]).unwrap();
    let open = || open_cached(LayerSource::installation(&game), &cache).unwrap();
    assert!(matches!(open().1, CacheUse::Rebuilt));
    // the clock of the file system is taken to be this coarse
    std::thread::sleep(std::time::Duration::from_millis(2100));
    open();
    let (layer, used) = open();
    assert!(matches!(used, CacheUse::Fresh), "{used:?}");
    assert_eq!((layer.file_count(), layer.folders_listed()), (1, 0));

    write(&game, "a/two", "2");
    let (layer, used) = open();
    assert!(matches!(used, CacheUse::Updated), "{used:?}");
    assert_eq!((layer.file_count(), layer.folders_listed()), (2, 1));

    let name = names(&cache, "").remove(0);
    cache.write(&name, b"RSZVFS\0\x01garbage").unwrap();
    assert!(matches!(open().1, CacheUse::Rebuilt));
    // a folder in the way of the file
    cache.remove_file(&name).unwrap();
    cache.write(&format!("{name}/x"), b"").unwrap();
    let (layer, used) = open();
    assert!(matches!(used, CacheUse::NotWritten(_)), "{used:?}");
    assert_eq!(layer.file_count(), 2);
}

#[test]
fn the_places_of_the_player_are_apart() {
    if let Some(places) = UserLocations::of_player() {
        assert!(places.data != places.cache && places.data != places.settings);
        assert!(places.data.is_absolute());
        assert!(places.data.to_string_lossy().to_lowercase().contains("ruszyna"));
    }
}
