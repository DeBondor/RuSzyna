// SPDX-License-Identifier: MPL-2.0
//! Putting back a game whose whole folder was moved, and nothing else.

use std::collections::BTreeMap;

use super::tests::{Picture, Setup, consent, files, picture, setup};
use super::*;

/// Applies five files and moves the game, as a player does who wants it on another disk.
fn moved() -> (Setup, PathBuf, Picture) {
    let setup = setup();
    fs::create_dir(setup.game.join("dynamic")).unwrap();
    let before = picture(&setup.game);
    let set = files(&[
        ("scenery/td.scn", "new"),
        ("dynamic/x/a.fiz", "a"),
        ("dynamic/x/b.fiz", "b"),
        ("dynamic/x/c.fiz", "c"),
        ("textures/d.dds", "d"),
    ]);
    let consent = consent(&setup.game);
    setup
        .journal
        .apply(&setup.game, &consent, "", &set, &mut |_, _| true)
        .unwrap();
    let place = setup.folder.path().join("another disk/MaSzyna");
    fs::create_dir(place.parent().unwrap()).unwrap();
    fs::rename(&setup.game, &place).unwrap();
    (setup, place, before)
}

#[test]
fn put_back_where_the_game_was_moved_to() {
    let (setup, place, before) = moved();
    // without the new folder nothing can be done, and nothing is forgotten
    let gone = setup.journal.undo(&setup.game).unwrap_err();
    assert_eq!(gone.message.key, "classic.game_gone");
    // a file changed since is left there as ever, and an empty folder in the old place is no game
    fs::write(place.join("dynamic/x/b.fiz"), "mine").unwrap();
    fs::create_dir(&setup.game).unwrap();
    let undone = setup.journal.undo(&place).unwrap();
    assert_eq!((undone.removed, undone.restored), (3, 1));
    assert_eq!(undone.left, ["dynamic/x/b.fiz"]);
    fs::remove_dir_all(place.join("dynamic/x")).unwrap();
    assert_eq!(picture(&place), before);
    assert_eq!(picture(&setup.game), BTreeMap::new());
    assert_eq!(setup.journal.applied().unwrap(), None);
}

/// When most is put back already, the files no longer tell that this is the game. The journal does.
#[test]
fn putting_back_a_moved_game_goes_on_after_it_was_cut_short() {
    let (setup, place, before) = moved();
    // the copy of the file which is put back last can't be read this time
    let copy = setup.journal.dir.disk_path("saved/0").unwrap();
    let away = copy.with_extension("away");
    fs::rename(&copy, &away).unwrap();
    setup.journal.undo(&place).unwrap_err();
    assert!(!place.join("dynamic/x").join("a.fiz").exists());
    assert_eq!(fs::read(place.join("Scenery/td.scn")).unwrap(), b"new");
    fs::rename(&away, &copy).unwrap();
    fs::write(place.join("Scenery/td.scn"), "from an update").unwrap();
    let undone = setup.journal.undo(&place).unwrap();
    assert_eq!(undone.left, ["Scenery/td.scn"]);
    let now = picture(&place);
    assert_eq!(now.keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>());
}

#[test]
fn a_fresh_installation_is_not_taken_for_the_moved_one() {
    let (setup, place, _) = moved();
    fs::remove_dir_all(&place).unwrap();
    // one of the files came with it, and one which was replaced isn't there
    fs::create_dir_all(place.join("dynamic/x")).unwrap();
    fs::create_dir_all(place.join("scenery")).unwrap();
    fs::write(place.join("dynamic/x/a.fiz"), "a").unwrap();
    let fresh = picture(&place);
    let gone = setup.journal.undo(&place).unwrap_err();
    assert_eq!(gone.message.key, "classic.game_gone");
    assert_eq!(picture(&place), fresh);
    assert_eq!(setup.journal.applied().unwrap().unwrap().files, 5);
}

/// Whoever changes the journal must not make us write or delete anywhere else than in the game.
#[test]
fn a_changed_journal_leads_nowhere_else() {
    let (setup, place, before) = moved();
    let documents = setup.folder.path().join("documents");
    fs::create_dir_all(documents.join("textures")).unwrap();
    fs::write(documents.join("textures/d.dds"), "d").unwrap();
    fs::write(setup.folder.path().join("d.dds"), "d").unwrap();
    let outside = picture(&documents);
    let mut lines = setup.journal.read().unwrap();
    // each of them would be deleted if its name were believed
    let whole = documents.join("textures/d.dds").display().to_string();
    for path in ["../documents/textures/d.dds", "a/../../d.dds", &whole] {
        lines.push(Line::File {
            path: path.to_owned(),
            saved: None,
            before: None,
            after: blake3::hash(b"d").to_hex().to_string(),
            modified: None,
        });
    }
    setup
        .journal
        .note_moved(&mut lines, &fs::canonicalize(&documents).unwrap())
        .unwrap();
    setup.journal.undo(&place).unwrap();
    assert_eq!(picture(&documents), outside);
    assert!(setup.folder.path().join("d.dds").is_file());
    assert_eq!(picture(&place), before);
}

/// A player who has two games and chose the other one since.
#[test]
fn the_game_which_was_changed_is_put_back_though_another_is_chosen() {
    let (setup, place, before) = moved();
    fs::rename(&place, &setup.game).unwrap();
    fs::create_dir(&place).unwrap();
    setup.journal.undo(&place).unwrap();
    assert_eq!(picture(&setup.game), before);
    assert_eq!(picture(&place), BTreeMap::new());
}
