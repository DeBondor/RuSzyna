// SPDX-License-Identifier: MPL-2.0
//! Finding the installations of MaSzyna on this computer, and telling whether one is whole.

mod check;
mod places;
mod vdf;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub(crate) use check::looks_right;
pub use check::{Check, Version, check};
pub use places::Places;
pub use vdf::Vdf;

/// MaSzyna's number in Steam.
pub const STEAM_APP: u32 = 1_033_030;

/// Whether Steam installed the game in this folder.
pub fn is_of_steam(root: &Path) -> bool {
    check::manifest(root).is_some_and(|manifest| manifest.is_file())
}

/// How an installation came to be known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A library of Steam.
    Steam,
    /// The launcher of Epic Games.
    Epic,
    /// GOG Galaxy, or an installer of GOG.
    Gog,
    /// A folder people usually unpack it to.
    Folder,
    /// The player pointed at it.
    Chosen,
}

/// An installation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Found {
    /// Its folder, the one with `scenery` and `dynamic` in it.
    pub root: PathBuf,
    /// How it was found.
    pub source: Source,
    /// Whether it is whole, and which version it is.
    pub check: Check,
}

/// Looks for installations. The best comes first: whole ones before broken ones, and those of shops, which keep themselves up
/// to date, before folders.
pub fn find(places: &Places) -> Vec<Found> {
    let mut seen = HashSet::new();
    let mut found: Vec<Found> = Vec::new();
    for (folder, source) in places.candidates() {
        let Some(root) = root_near(&folder) else {
            continue;
        };
        if seen.insert(real(&root)) {
            let check = check(&root);
            found.push(Found { root, source, check });
        }
    }
    found.sort_by_key(|found| !found.check.is_usable());
    found
}

/// What the player pointed at, which may be the program itself or a folder in or above the installation.
pub fn chosen(path: &Path) -> Option<Found> {
    let mut near = path;
    for _ in 0..4 {
        if let Some(root) = root_near(near) {
            let check = check(&root);
            return Some(Found {
                root,
                source: Source::Chosen,
                check,
            });
        }
        near = near.parent()?;
    }
    None
}

/// The installation in this folder, or in the only folder in it: archives are often unpacked into a folder of their own.
fn root_near(folder: &Path) -> Option<PathBuf> {
    if check::looks_right(folder) {
        // Steam writes some of its paths with the other slash
        return Some(folder.components().collect());
    }
    let inside = std::fs::read_dir(folder).ok()?.flatten().take(200);
    inside
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .find(|path| {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            (name.contains("maszyna") || name.contains("eu07")) && check::looks_right(path)
        })
}

/// The folder as the system knows it, so that two ways to one place are one.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use super::*;

    /// A made up installation, with everything the check asks for.
    pub(crate) fn installation(root: &Path) {
        for (file, text) in [
            ("data/load_weights.txt", "{ coal: 1000 }"),
            ("dynamic/pkp/a/textures.txt", "a=a"),
            ("dynamic/pkp/a/a.fiz", ""),
            ("scenery/test.scn", "//$n Test"),
            ("textures/a.dds", ""),
            ("models/a.t3d", ""),
            ("sounds/a.wav", ""),
            ("shaders/a.vert", ""),
            ("fonts/a.txt", ""),
            ("eu07-x64_2026-12-20_d289d952a.exe", "MZ"),
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    #[test]
    fn steam_libraries_shops_and_folders() {
        let folder = tempfile::tempdir().unwrap();
        let at = |path: &str| folder.path().join(path);
        // a library on another disk
        fs::create_dir_all(at("steam/steamapps")).unwrap();
        let library = at("library").to_string_lossy().replace('\\', "\\\\");
        let text = format!("\"libraryfolders\" {{ \"1\" {{ \"path\" \"{library}\" }} }}");
        fs::write(at("steam/steamapps/libraryfolders.vdf"), text).unwrap();
        installation(&at("library/steamapps/common/MaSzyna"));
        let manifest =
            "\"AppState\" { \"appid\" \"1033030\" \"installdir\" \"MaSzyna\" \"buildid\" \"27562087\" }";
        fs::write(at("library/steamapps/appmanifest_1033030.acf"), manifest).unwrap();
        // one unpacked by hand, into a folder in a folder
        installation(&at("games/MaSzyna 26.12/maszyna"));
        // one a shop has written down, and which lacks its sounds
        installation(&at("epic/game"));
        fs::remove_dir_all(at("epic/game/sounds")).unwrap();
        fs::create_dir_all(at("manifests")).unwrap();
        let item = serde_json::json!({ "DisplayName": "MaSzyna", "InstallLocation": at("epic/game") });
        fs::write(at("manifests/1.item"), item.to_string()).unwrap();
        fs::write(at("manifests/2.item"), "{ broken").unwrap();

        let places = Places {
            steam: vec![at("steam"), at("nothing")],
            epic: vec![at("manifests")],
            gog: vec![],
            folders: vec![
                at("games/MaSzyna 26.12"),
                at("library/steamapps/common/MaSzyna"),
                at("steam"),
            ],
        };
        let found = find(&places);
        let summary: Vec<_> = found
            .iter()
            .map(|found| (found.source, found.check.is_usable()))
            .collect();
        assert_eq!(
            summary,
            [
                (Source::Steam, true),
                (Source::Folder, true),
                (Source::Epic, false)
            ],
            "{found:#?}"
        );
        assert_eq!(found[0].check.version.steam_build.as_deref(), Some("27562087"));
        // only one of them came from Steam
        assert!(is_of_steam(&found[0].root));
        assert!(!is_of_steam(&found[1].root) && !is_of_steam(&found[2].root));
        assert!(found[1].root.ends_with("maszyna"));
    }

    #[test]
    fn pointing_at_something_in_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("MaSzyna");
        installation(&root);
        for path in ["", "scenery/test.scn", "dynamic/pkp"] {
            let found = chosen(&root.join(path)).unwrap();
            assert_eq!(
                (found.root.as_path(), found.source),
                (root.as_path(), Source::Chosen)
            );
        }
        assert_eq!(chosen(folder.path()).unwrap().root, root);
        assert!(chosen(&std::env::temp_dir().join("no such folder at all")).is_none());
    }

    #[test]
    fn gog_heroic_and_crossover_bottles_are_found() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        let apps = folder.path().join("Applications");

        // 1. macOS GOG Games folder under /Applications
        let gog_app = apps.join("GOG Games/MaSzyna");
        installation(&gog_app);

        // 2. Heroic Games Launcher GOG entry
        let heroic_game = home.join("Games/Heroic/MaSzyna");
        installation(&heroic_game);
        let heroic_json = home.join("Library/Application Support/heroic/gog_store/installed.json");
        fs::create_dir_all(heroic_json.parent().unwrap()).unwrap();
        let installed = serde_json::json!({
            "installed": [
                { "appName": "1001", "title": "Other Game", "install_path": home.join("Games/Heroic/Other") },
                { "appName": "1002", "title": "MaSzyna", "install_path": heroic_game }
            ]
        });
        fs::write(&heroic_json, installed.to_string()).unwrap();

        // 3. CrossOver bottle with GOG installation recorded in system.reg (custom path)
        let bottle_gog = home.join("Library/Application Support/CrossOver/Bottles/Trains");
        let bottle_gog_game = bottle_gog.join("drive_c/CustomGog/Sim");
        installation(&bottle_gog_game);
        fs::write(
            bottle_gog.join("system.reg"),
            "[Software\\\\Wow6432Node\\\\GOG.com\\\\Games\\\\99999] 1700000000\n\
             \"gameName\"=\"MaSzyna\"\n\
             \"path\"=\"C:\\\\CustomGog\\\\Sim\"\n",
        )
        .unwrap();

        // 4. CrossOver bottle with Steam installation inside drive_c
        let bottle_steam = home.join("Library/Application Support/CrossOver/Bottles/SteamBottle");
        let steam_root = bottle_steam.join("drive_c/Program Files (x86)/Steam");
        let steam_game = steam_root.join("steamapps/common/MaSzyna");
        installation(&steam_game);
        fs::write(
            steam_root.join("steamapps/appmanifest_1033030.acf"),
            "\"AppState\" { \"appid\" \"1033030\" \"installdir\" \"MaSzyna\" \"buildid\" \"28000001\" }",
        )
        .unwrap();

        // 5. CrossOver bottle with manual installation under drive_c/MaSzyna
        let bottle_manual = folder.path().join("custom_bottles/Manual");
        let manual_game = bottle_manual.join("drive_c/MaSzyna");
        installation(&manual_game);

        let mut places = Places::default();
        places.add_unix_shops(&home, Some(&apps), Some(&folder.path().join("custom_bottles")));
        let found = find(&places);

        let has = |expected_root: &Path, expected_source: Source| {
            found.iter().any(|item| {
                real(&item.root) == real(expected_root)
                    && item.source == expected_source
                    && item.check.is_usable()
            })
        };
        assert!(
            has(&gog_app, Source::Gog),
            "missing /Applications GOG install in {found:#?}"
        );
        assert!(
            has(&heroic_game, Source::Gog),
            "missing Heroic GOG install in {found:#?}"
        );
        assert!(
            has(&bottle_gog_game, Source::Gog),
            "missing CrossOver system.reg GOG install in {found:#?}"
        );
        assert!(
            has(&steam_game, Source::Steam),
            "missing CrossOver Steam install in {found:#?}"
        );
        assert!(
            has(&manual_game, Source::Folder),
            "missing CrossOver manual install in {found:#?}"
        );
    }

    #[test]
    fn folders_the_player_is_asked_about_come_last() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().to_owned();
        let look = || {
            let mut places = Places::default();
            places.of_home(Some(home.clone()));
            places.folders
        };
        let asked = home.join("Downloads/MaSzyna");
        installation(&asked);
        assert_eq!(look(), std::slice::from_ref(&asked));
        let plain = home.join("Games/MaSzyna");
        installation(&plain);
        let all = if cfg!(target_os = "macos") {
            vec![plain]
        } else {
            vec![plain, asked]
        };
        assert_eq!(look(), all);
    }

    #[test]
    #[ignore = "needs a MaSzyna installation"]
    fn the_real_one() {
        let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
            return;
        };
        let start = std::time::Instant::now();
        let found = find(&Places::of_this_computer());
        println!(
            "looked everywhere in {:.0} ms",
            start.elapsed().as_secs_f64() * 1000.0
        );
        for one in &found {
            println!("{:?} {} {:?}", one.source, one.root.display(), one.check);
        }
        assert!(
            found
                .iter()
                .any(|found| real(&found.root) == real(Path::new(&root)))
        );
        assert!(found[0].check.is_usable());
    }
}
