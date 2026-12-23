// SPDX-License-Identifier: MPL-2.0
//! Where to look: the shops' own records, and the folders people unpack games to.

use std::path::{Path, PathBuf};

use super::{STEAM_APP, Source, Vdf};

/// The largest record of a shop read.
const RECORD_LIMIT: u64 = 16 << 20;

/// The places to look in. Tests make their own; [`Places::of_this_computer`] gives the real ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// Folders Steam itself is in.
    pub steam: Vec<PathBuf>,
    /// Folders with the `.item` files of the Epic launcher.
    pub epic: Vec<PathBuf>,
    /// Folders GOG has installed games called MaSzyna to.
    pub gog: Vec<PathBuf>,
    /// Folders the game itself may be in.
    pub folders: Vec<PathBuf>,
}

impl Places {
    /// The places of the system this runs on. Only looks things up, and asks nothing of the network.
    pub fn of_this_computer() -> Self {
        let mut places = Self::default();
        #[cfg(windows)]
        places.of_windows();
        #[cfg(not(windows))]
        places.of_unix();
        places
    }

    #[cfg(windows)]
    fn of_windows(&mut self) {
        use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

        let of = |root: &windows_registry::Key, key: &str, value: &str| {
            root.open(key).ok()?.get_string(value).ok().map(PathBuf::from)
        };
        self.steam
            .extend(of(CURRENT_USER, r"Software\Valve\Steam", "SteamPath"));
        self.steam.extend(of(
            LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ));
        self.steam
            .extend(of(LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"));
        let variable = |name: &str| std::env::var_os(name).map(PathBuf::from);
        self.steam
            .extend(variable("ProgramFiles(x86)").map(|folder| folder.join("Steam")));
        self.epic.extend(
            variable("ProgramData").map(|folder| folder.join(r"Epic\EpicGamesLauncher\Data\Manifests")),
        );
        if let Ok(games) = LOCAL_MACHINE.open(r"SOFTWARE\WOW6432Node\GOG.com\Games")
            && let Ok(numbers) = games.keys()
        {
            for number in numbers.take(10_000) {
                if let Ok(game) = games.open(&number)
                    && game.get_string("gameName").is_ok_and(|name| is_called_so(&name))
                {
                    self.gog.extend(game.get_string("path").ok().map(PathBuf::from));
                }
            }
        }
        for disk in disks() {
            for name in ["MaSzyna", "EU07", r"Games\MaSzyna", r"Gry\MaSzyna"] {
                self.folders.push(disk.join(name));
            }
            self.folders
                .push(disk.join(r"SteamLibrary\steamapps\common\MaSzyna"));
        }
        self.folders
            .extend(variable("ProgramFiles").map(|folder| folder.join("MaSzyna")));
        self.folders
            .extend(variable("ProgramFiles(x86)").map(|folder| folder.join("MaSzyna")));
        self.of_home(variable("USERPROFILE"));
    }

    #[cfg(not(windows))]
    fn of_unix(&mut self) {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if let Some(home) = &home {
            for folder in [
                ".steam/steam",
                ".steam/root",
                ".local/share/Steam",
                ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                "snap/steam/common/.local/share/Steam",
                "Library/Application Support/Steam",
            ] {
                self.steam.push(home.join(folder));
            }
        }
        self.folders.push("/opt/maszyna".into());
        self.of_home(home);
    }

    /// The folders of a person which have something called so in them.
    fn of_home(&mut self, home: Option<PathBuf>) {
        let Some(home) = home else {
            return;
        };
        for folder in [
            "",
            "Desktop",
            "Pulpit",
            "Documents",
            "Dokumenty",
            "Downloads",
            "Pobrane",
            "Games",
            "Gry",
        ] {
            let Ok(entries) = std::fs::read_dir(home.join(folder)) else {
                continue;
            };
            let named = entries
                .flatten()
                .take(5000)
                .filter(|entry| is_called_so(&entry.file_name().to_string_lossy()));
            self.folders.extend(named.map(|entry| entry.path()));
        }
    }

    /// The folders which may be installations, in the order of trust.
    pub(super) fn candidates(&self) -> Vec<(PathBuf, Source)> {
        let mut all = Vec::new();
        for library in self.steam_libraries() {
            let common = library.join("steamapps/common");
            let manifest = library.join(format!("steamapps/appmanifest_{STEAM_APP}.acf"));
            let folder = read(&manifest)
                .and_then(|text| Some(Vdf::parse(&text).get("AppState")?.text("installdir")?.to_owned()))
                // a name is expected, and not a way out of the library
                .filter(|name| !name.contains(['/', '\\', ':']) && name != "..");
            all.push((
                common.join(folder.unwrap_or_else(|| "MaSzyna".to_owned())),
                Source::Steam,
            ));
        }
        for folder in &self.epic {
            let Ok(entries) = std::fs::read_dir(folder) else {
                continue;
            };
            for entry in entries.flatten().take(10_000) {
                let path = entry.path();
                if path
                    .extension()
                    .is_none_or(|extension| !extension.eq_ignore_ascii_case("item"))
                {
                    continue;
                }
                let item = read(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
                if let Some(item) = item
                    && let (Some(name), Some(place)) =
                        (item["DisplayName"].as_str(), item["InstallLocation"].as_str())
                    && is_called_so(name)
                {
                    all.push((place.into(), Source::Epic));
                }
            }
        }
        all.extend(self.gog.iter().map(|folder| (folder.clone(), Source::Gog)));
        all.extend(self.folders.iter().map(|folder| (folder.clone(), Source::Folder)));
        all
    }

    /// Every folder Steam keeps games in.
    fn steam_libraries(&self) -> Vec<PathBuf> {
        let mut libraries: Vec<PathBuf> = Vec::new();
        for steam in &self.steam {
            libraries.push(steam.clone());
            for file in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
                let Some(text) = read(&steam.join(file)) else {
                    continue;
                };
                let file = Vdf::parse(&text);
                let folders = file.get("libraryfolders").map(Vdf::entries).unwrap_or_default();
                libraries.extend(folders.iter().filter_map(|(key, folder)| match folder {
                    // the first versions of the file had the path itself under a number
                    Vdf::Text(path) if key.parse::<u32>().is_ok() => Some(path.into()),
                    folder => folder.text("path").map(PathBuf::from),
                }));
            }
        }
        let mut seen = std::collections::HashSet::new();
        libraries.retain(|library| seen.insert(super::real(library)));
        libraries
    }
}

/// Whether something is called as the game is.
fn is_called_so(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("maszyna") || name.contains("eu07")
}

/// The disks which are there.
#[cfg(windows)]
fn disks() -> Vec<PathBuf> {
    let known = sysinfo::Disks::new_with_refreshed_list();
    // a disk of the network may take half a minute to say that it's away
    let mut disks: Vec<PathBuf> = known
        .list()
        .iter()
        .map(|disk| disk.mount_point().to_owned())
        .collect();
    disks.sort();
    disks.dedup();
    disks
}

/// A small text file, if it's there.
pub(super) fn read(path: &Path) -> Option<String> {
    use std::io::Read;

    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(RECORD_LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
