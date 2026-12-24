// SPDX-License-Identifier: MPL-2.0
//! What the system knows of an installed RuSzyna: `ruszyna://`, shortcuts, and the list of programs. Everything belongs to the player
//! alone, so no rights of an administrator are needed.

use std::fs;
use std::path::{Path, PathBuf};

use super::{LAUNCHER, Places, program};
use crate::text::{Result, io_failure};

/// What is known of the program at the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Known {
    pub link: bool,
    pub menu: bool,
    pub desktop: bool,
}

/// Writes a small file in one step, making its folder.
fn write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(io_failure(folder))?;
    }
    fs::write(path, content).map_err(io_failure(path))
}

#[cfg(windows)]
mod of_system {
    use windows_registry::CURRENT_USER;

    use super::super::lnk::{Shortcut, target_of};
    use super::*;
    use crate::text::{Failure, say};

    const LINK: &str = r"Classes\ruszyna";
    const PROGRAMS: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\RuSzyna";
    const SHORTCUT: &str = "RuSzyna.lnk";

    fn refused(error: impl std::fmt::Display) -> Failure {
        say!("program.registry", reason = error.to_string()).into()
    }

    fn command(folder: &Path) -> String {
        format!("\"{}\" \"%1\"", program(folder, LAUNCHER).display())
    }

    fn is_own(folder: &Path, shortcut: &Path) -> bool {
        let target = fs::read(shortcut).ok().and_then(|bytes| target_of(&bytes));
        target.is_some_and(|target| {
            target.eq_ignore_ascii_case(&program(folder, LAUNCHER).display().to_string())
        })
    }

    fn registered(root: &str) -> Option<String> {
        let key = CURRENT_USER
            .open(format!(r"{root}\{LINK}\shell\open\command"))
            .ok()?;
        key.get_string("").ok()
    }

    pub fn known(places: &Places, folder: &Path) -> Known {
        let own = |place: &Option<PathBuf>| {
            place
                .as_ref()
                .is_some_and(|at| is_own(folder, &at.join(SHORTCUT)))
        };
        let link = places.registry.as_deref().and_then(registered);
        Known {
            link: link.is_some_and(|link| link.eq_ignore_ascii_case(&command(folder))),
            menu: own(&places.menu),
            desktop: own(&places.desktop),
        }
    }

    pub fn register(places: &Places, folder: &Path, version: &str, bytes: u64, desktop: bool) -> Result<()> {
        let launcher = program(folder, LAUNCHER).display().to_string();
        let shortcut = Shortcut {
            target: &launcher,
            folder: &folder.display().to_string(),
            about: "RuSzyna",
        };
        let wanted = [places.menu.as_ref(), places.desktop.as_ref().filter(|_| desktop)];
        for place in wanted.into_iter().flatten() {
            write(&place.join(SHORTCUT), &shortcut.bytes())?;
        }
        let Some(root) = &places.registry else {
            return Ok(());
        };
        let folder_text = folder.display().to_string();
        let command = command(folder);
        let icon = format!("{launcher},0");
        let remove = format!("\"{launcher}\" --remove");
        let link = format!(r"{root}\{LINK}");
        let entry = format!(r"{root}\{PROGRAMS}");
        for (key, name, value) in [
            (link.clone(), "", "URL:RuSzyna"),
            (link.clone(), "URL Protocol", ""),
            (format!(r"{link}\DefaultIcon"), "", &icon),
            (format!(r"{link}\shell\open\command"), "", &command),
            (entry.clone(), "DisplayName", "RuSzyna"),
            (entry.clone(), "DisplayVersion", version),
            (entry.clone(), "Publisher", "RuSzyna"),
            (entry.clone(), "DisplayIcon", &launcher),
            (entry.clone(), "InstallLocation", &folder_text),
            (entry.clone(), "UninstallString", &remove),
        ] {
            let key = CURRENT_USER.create(key).map_err(refused)?;
            key.set_string(name, value).map_err(refused)?;
        }
        let entry = CURRENT_USER.create(entry).map_err(refused)?;
        let kilobytes = u32::try_from(bytes >> 10).unwrap_or(u32::MAX);
        for (name, value) in [("EstimatedSize", kilobytes), ("NoModify", 1), ("NoRepair", 1)] {
            entry.set_u32(name, value).map_err(refused)?;
        }
        Ok(())
    }

    pub fn forget(places: &Places, folder: &Path) -> Result<()> {
        for place in [&places.menu, &places.desktop].into_iter().flatten() {
            let shortcut = place.join(SHORTCUT);
            // one which leads elsewhere is somebody else's
            if is_own(folder, &shortcut) {
                fs::remove_file(&shortcut).map_err(io_failure(&shortcut))?;
            }
        }
        let Some(root) = &places.registry else {
            return Ok(());
        };
        if known(places, folder).link {
            CURRENT_USER
                .remove_tree(format!(r"{root}\{LINK}"))
                .map_err(refused)?;
        }
        let entry = format!(r"{root}\{PROGRAMS}");
        let at = CURRENT_USER
            .open(&entry)
            .and_then(|entry| entry.get_string("InstallLocation"));
        if at.is_ok_and(|at| at.eq_ignore_ascii_case(&folder.display().to_string())) {
            CURRENT_USER.remove_tree(&entry).map_err(refused)?;
        }
        Ok(())
    }

    pub fn places() -> Places {
        let shell = CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders");
        let of_shell = |name: &str| shell.as_ref().ok()?.get_string(name).ok().map(PathBuf::from);
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        Places {
            folder: local.map(|local| local.join("Programs").join("RuSzyna")),
            registry: Some("Software".to_owned()),
            menu: of_shell("Programs").filter(|menu| menu.is_dir()),
            desktop: of_shell("Desktop").filter(|desktop| desktop.is_dir()),
        }
    }
}

/// After the Desktop Entry Specification of freedesktop.org.
#[cfg(target_os = "linux")]
mod of_system {
    use super::*;

    const ENTRY: &str = "ruszyna.desktop";

    /// An argument of `Exec`: in quotes, with what is special in them behind a backslash, which is itself written twice in the file.
    fn quoted(path: &Path) -> String {
        let mut text = String::from("\"");
        for letter in path.display().to_string().chars() {
            match letter {
                '\\' => text.push_str(r"\\\\"),
                '"' | '`' | '$' => {
                    text.push_str(r"\\");
                    text.push(letter);
                }
                '%' => text.push_str("%%"),
                letter => text.push(letter),
            }
        }
        text + "\""
    }

    fn entry(folder: &Path) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=RuSzyna\nComment=Railway simulator\nComment[pl]=Symulator kolei\n\
             Exec={} %u\nIcon={}\nTerminal=false\nCategories=Game;Simulation;\nMimeType=x-scheme-handler/ruszyna;\n",
            quoted(&program(folder, LAUNCHER)),
            folder.join("ruszyna.svg").display()
        )
    }

    fn is_own(folder: &Path, place: &Path) -> bool {
        fs::read_to_string(place).is_ok_and(|text| text.contains(&quoted(&program(folder, LAUNCHER))))
    }

    pub fn known(places: &Places, folder: &Path) -> Known {
        let own = |place: &Option<PathBuf>| place.as_ref().is_some_and(|at| is_own(folder, &at.join(ENTRY)));
        Known {
            link: own(&places.menu),
            menu: own(&places.menu),
            desktop: own(&places.desktop),
        }
    }

    /// Lets the desktop know at once. Where the program for it is missing, it finds out by itself later.
    fn tell(menu: &Path) {
        let _ = std::process::Command::new("update-desktop-database")
            .arg(menu)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }

    pub fn register(places: &Places, folder: &Path, _: &str, _: u64, desktop: bool) -> Result<()> {
        let wanted = [places.menu.as_ref(), places.desktop.as_ref().filter(|_| desktop)];
        for place in wanted.into_iter().flatten() {
            write(&place.join(ENTRY), entry(folder).as_bytes())?;
        }
        places.menu.iter().for_each(|menu| tell(menu));
        Ok(())
    }

    pub fn forget(places: &Places, folder: &Path) -> Result<()> {
        for place in [&places.menu, &places.desktop].into_iter().flatten() {
            let file = place.join(ENTRY);
            if is_own(folder, &file) {
                fs::remove_file(&file).map_err(io_failure(&file))?;
            }
        }
        places.menu.iter().for_each(|menu| tell(menu));
        Ok(())
    }

    pub fn places() -> Places {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|data| data.is_absolute());
        let data = data.or_else(|| Some(home.as_ref()?.join(".local/share")));
        Places {
            folder: home.as_ref().map(|home| home.join(".local/opt/ruszyna")),
            registry: None,
            menu: data.map(|data| data.join("applications")),
            desktop: home
                .map(|home| home.join("Desktop"))
                .filter(|desktop| desktop.is_dir()),
        }
    }
}

/// Elsewhere, as on macOS, the program is a bundle which the player drags to where they want it, and the system reads the rest from it.
#[cfg(not(any(windows, target_os = "linux")))]
mod of_system {
    use super::*;

    pub fn known(_: &Places, _: &Path) -> Known {
        Known::default()
    }

    pub fn register(_: &Places, _: &Path, _: &str, _: u64, _: bool) -> Result<()> {
        Ok(())
    }

    pub fn forget(_: &Places, _: &Path) -> Result<()> {
        Ok(())
    }

    pub fn places() -> Places {
        Places::default()
    }
}

pub(super) use of_system::{forget, known, places, register};
