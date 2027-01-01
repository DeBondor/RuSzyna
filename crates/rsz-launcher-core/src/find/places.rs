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
            let applications = cfg!(target_os = "macos").then_some(Path::new("/Applications"));
            let bottles = std::env::var_os("CX_BOTTLE_PATH")
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty());
            self.add_unix_shops(home, applications, bottles.as_deref());
        }
        self.folders.push("/opt/maszyna".into());
        self.of_home(home);
    }

    /// Scans GOG, Heroic, CrossOver, Whisky and Wine locations under `home` (and optional `/Applications` and
    /// `CX_BOTTLE_PATH`). Exposed so tests on any OS can verify discovery against temporary directories.
    pub fn add_unix_shops(
        &mut self,
        home: &Path,
        applications: Option<&Path>,
        crossover_bottles: Option<&Path>,
    ) {
        // GOG Galaxy / GOG installer directories on macOS and Unix.
        let mut gog_roots = vec![home.join("GOG Games"), home.join("Applications/GOG Games")];
        if let Some(apps) = applications {
            gog_roots.push(apps.join("GOG Games"));
            self.add_named_children(apps, false);
        }
        self.add_named_children(&home.join("Applications"), false);
        for root in gog_roots {
            self.add_named_children(&root, true);
        }

        // Heroic Games Launcher (GOG store on macOS and Linux).
        for heroic in [
            home.join("Library/Application Support/heroic/gog_store/installed.json"),
            home.join(".config/heroic/gog_store/installed.json"),
        ] {
            self.add_heroic_gog(&heroic);
        }

        // CrossOver bottles (macOS default path and optional CX_BOTTLE_PATH override).
        let default_crossover = home.join("Library/Application Support/CrossOver/Bottles");
        for bottles_root in [Some(default_crossover.as_path()), crossover_bottles]
            .into_iter()
            .flatten()
        {
            self.add_bottle_container(bottles_root);
        }

        // Whisky bottles on macOS and default Wine prefix.
        self.add_bottle_container(&home.join("Library/Containers/com.isaacmarovitz.Whisky/Bottles"));
        self.add_wine_prefix(&home.join(".wine"));
    }

    /// Scans every CrossOver or Wine bottle inside a container folder.
    fn add_bottle_container(&mut self, bottles_root: &Path) {
        let Ok(entries) = std::fs::read_dir(bottles_root) else {
            return;
        };
        for entry in entries.flatten().take(200) {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                self.add_wine_prefix(&entry.path());
            }
        }
    }

    /// Looks inside a single CrossOver / Wine prefix (`<prefix>/drive_c` and `system.reg`) for Steam, GOG or manual MaSzyna installs.
    pub fn add_wine_prefix(&mut self, prefix: &Path) {
        let drive_c = prefix.join("drive_c");
        if !drive_c.is_dir() {
            return;
        }
        for steam in ["Program Files (x86)/Steam", "Program Files/Steam"] {
            let folder = drive_c.join(steam);
            if folder.is_dir() {
                self.steam.push(folder);
            }
        }
        for gog_dir in [
            "GOG Games",
            "Program Files (x86)/GOG Galaxy/Games",
            "Program Files/GOG Galaxy/Games",
        ] {
            self.add_named_children(&drive_c.join(gog_dir), true);
        }
        if let Some(reg) = read(&prefix.join("system.reg")) {
            for path in gog_paths_from_wine_reg(&reg, &drive_c) {
                self.gog.push(path);
            }
        }
        for folder in [
            "MaSzyna",
            "EU07",
            "Games/MaSzyna",
            "Gry/MaSzyna",
            "Program Files/MaSzyna",
            "Program Files (x86)/MaSzyna",
        ] {
            let path = drive_c.join(folder);
            if path.is_dir() {
                self.folders.push(path);
            }
        }
    }

    /// Adds direct subdirectories of `dir` whose name looks like MaSzyna, as GOG or plain folders.
    fn add_named_children(&mut self, dir: &Path, as_gog: bool) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let target = if as_gog { &mut self.gog } else { &mut self.folders };
        for entry in entries.flatten().take(500) {
            if entry.file_type().is_ok_and(|kind| kind.is_dir())
                && is_called_so(&entry.file_name().to_string_lossy())
            {
                target.push(entry.path());
            }
        }
    }

    /// Reads Heroic's `gog_store/installed.json` and records MaSzyna entries as GOG installations.
    fn add_heroic_gog(&mut self, installed_json: &Path) {
        let Some(text) = read(installed_json) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let Some(entries) = value.get("installed").and_then(|v| v.as_array()) else {
            return;
        };
        for entry in entries.iter().take(5_000) {
            let Some(path) = entry.get("install_path").and_then(|v| v.as_str()) else {
                continue;
            };
            let title = entry.get("title").and_then(|v| v.as_str()).unwrap_or_default();
            let folder_name = Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            if is_called_so(title) || is_called_so(&folder_name) {
                self.gog.push(PathBuf::from(path));
            }
        }
    }

    /// The folders of a person which have something called so in them.
    pub(super) fn of_home(&mut self, home: Option<PathBuf>) {
        let Some(home) = home else {
            return;
        };
        for folder in [
            "",
            "Games",
            "Gry",
            "Desktop",
            "Pulpit",
            "Documents",
            "Dokumenty",
            "Downloads",
            "Pobrane",
        ] {
            // macOS asks the player about each of these, and the program stands still until there is an answer
            let is_guarded =
                cfg!(target_os = "macos") && ["Desktop", "Documents", "Downloads"].contains(&folder);
            if is_guarded && super::find(self).iter().any(|found| found.check.is_usable()) {
                continue;
            }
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

/// Parses GOG game installation paths for MaSzyna from a Wine / CrossOver `system.reg` file, mapping `C:\...` into `drive_c`.
fn gog_paths_from_wine_reg(reg: &str, drive_c: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut in_gog_game = false;
    let mut game_name: Option<String> = None;
    let mut game_path: Option<String> = None;

    let flush = |name: &mut Option<String>, path: &mut Option<String>, out: &mut Vec<PathBuf>| {
        if let (Some(n), Some(p)) = (name.take(), path.take())
            && is_called_so(&n)
            && let Some(mapped) = map_wine_drive_c(&p, drive_c)
        {
            out.push(mapped);
        }
    };

    for raw in reg.lines().take(200_000) {
        let line = raw.trim();
        if line.starts_with('[') {
            flush(&mut game_name, &mut game_path, &mut found);
            let lower = line.to_ascii_lowercase();
            in_gog_game = lower.starts_with(r"[software\\wow6432node\\gog.com\\games\\")
                || lower.starts_with(r"[software\\gog.com\\games\\");
            continue;
        }
        if !in_gog_game {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = unquote_reg(key.trim()).to_ascii_lowercase();
        let val = unquote_reg(val.trim());
        match key.as_str() {
            "gamename" => game_name = Some(val),
            "path" => game_path = Some(val),
            _ => {}
        }
    }
    flush(&mut game_name, &mut game_path, &mut found);
    found
}

/// Unquotes a Wine registry string value, turning `\\` into `\`.
fn unquote_reg(text: &str) -> String {
    let inner = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text);
    inner.replace(r"\\", r"\")
}

/// Maps a Windows path on drive `C:` (such as `C:\GOG Games\MaSzyna`) into `drive_c`, rejecting `..` traversal.
fn map_wine_drive_c(windows_path: &str, drive_c: &Path) -> Option<PathBuf> {
    let rest = windows_path
        .strip_prefix("C:\\")
        .or_else(|| windows_path.strip_prefix("c:\\"))
        .or_else(|| windows_path.strip_prefix("C:/"))
        .or_else(|| windows_path.strip_prefix("c:/"))?;
    let mut mapped = drive_c.to_path_buf();
    for part in rest.split(['\\', '/']).filter(|part| !part.is_empty()) {
        if part == ".." || part == "." {
            return None;
        }
        mapped.push(part);
    }
    Some(mapped)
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
