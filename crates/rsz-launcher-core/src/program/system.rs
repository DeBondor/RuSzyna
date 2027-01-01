// SPDX-License-Identifier: MPL-2.0
//! What the system knows of an installed RuSzyna: `ruszyna://`, shortcuts, and the list of programs. Everything belongs to the player
//! alone, so no rights of an administrator are needed.

use std::path::Path;
// a bundle of macOS writes nothing for itself; only the tests need these there
#[cfg(any(windows, target_os = "linux", test))]
use std::{fs, path::PathBuf};

use super::Places;
#[cfg(any(windows, target_os = "linux", test))]
use super::{DISCORD, LAUNCHER, program};
use crate::text::Result;
#[cfg(any(windows, target_os = "linux", test))]
use crate::text::io_failure;

/// What is known of the program at the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Known {
    pub link: bool,
    pub menu: bool,
    pub desktop: bool,
}

/// Writes a small file in one step, making its folder.
#[cfg(any(windows, target_os = "linux", test))]
fn write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(io_failure(folder))?;
    }
    fs::write(path, content).map_err(io_failure(path))
}

#[cfg(windows)]
mod of_system {
    use super::super::lnk::{Shortcut, target_of};
    use super::super::registry;
    use super::*;
    use crate::text::{Failure, say};

    /// Where the schemes of links are.
    const CLASSES: &str = "Classes";
    const LINK: &str = "ruszyna";
    const PROGRAMS: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\RuSzyna";
    const SHORTCUT: &str = "RuSzyna.lnk";

    fn refused(error: impl std::fmt::Display) -> Failure {
        say!("program.registry", reason = error.to_string()).into()
    }

    /// What is started for a link. The system puts the link in as it is, and a quote in it ends the argument, so that the rest of it
    /// could be options. Behind `--` nothing is one.
    fn command(folder: &Path) -> String {
        format!("\"{}\" -- \"%1\"", program(folder, LAUNCHER).display())
    }

    /// The same as it was registered at first, without the `--`.
    fn open_command(folder: &Path) -> String {
        format!("\"{}\" \"%1\"", program(folder, LAUNCHER).display())
    }

    fn is_own(folder: &Path, shortcut: &Path) -> bool {
        let target = fs::read(shortcut).ok().and_then(|bytes| target_of(&bytes));
        target.is_some_and(|target| {
            target.eq_ignore_ascii_case(&program(folder, LAUNCHER).display().to_string())
        })
    }

    /// What opens the links of a scheme.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Opens {
        /// Nothing, or another program.
        Other,
        /// The launcher in this folder, but a link can bring options along.
        Unguarded,
        /// The launcher in this folder.
        Own,
    }

    fn opens(root: &str, folder: &Path, scheme: &str) -> Opens {
        let key = format!(r"{root}\{CLASSES}\{scheme}\shell\open\command");
        match registry::text(&key, "") {
            Some(is) if is.eq_ignore_ascii_case(&command(folder)) => Opens::Own,
            Some(is) if is.eq_ignore_ascii_case(&open_command(folder)) => Opens::Unguarded,
            _ => Opens::Other,
        }
    }

    /// The schemes the launcher in this folder opens. The player may have had several numbers of Discord over the years.
    fn own_schemes(root: &str, folder: &Path) -> Vec<(String, Opens)> {
        let schemes = registry::below(&format!(r"{root}\{CLASSES}")).into_iter();
        let ours = schemes.filter(|scheme| scheme.eq_ignore_ascii_case(LINK) || scheme.starts_with(DISCORD));
        ours.map(|scheme| {
            let opens = opens(root, folder, &scheme);
            (scheme, opens)
        })
        .filter(|(_, opens)| *opens != Opens::Other)
        .collect()
    }

    fn set(entries: &[(String, &str, &str)]) -> Result<()> {
        for (key, name, value) in entries {
            registry::set_text(key, name, value).map_err(refused)?;
        }
        Ok(())
    }

    fn register_scheme(root: &str, folder: &Path, scheme: &str) -> Result<()> {
        let link = format!(r"{root}\{CLASSES}\{scheme}");
        let icon = format!("{},0", program(folder, LAUNCHER).display());
        set(&[
            (link.clone(), "", "URL:RuSzyna"),
            (link.clone(), "URL Protocol", ""),
            (format!(r"{link}\DefaultIcon"), "", &icon),
            (format!(r"{link}\shell\open\command"), "", &command(folder)),
        ])
    }

    fn forget_scheme(root: &str, scheme: &str) -> Result<()> {
        registry::remove(&format!(r"{root}\{CLASSES}\{scheme}")).map_err(refused)
    }

    pub fn answer(places: &Places, folder: &Path, scheme: &str, wanted: bool) -> Result<()> {
        let Some(root) = &places.registry else {
            return Ok(());
        };
        match (opens(root, folder, scheme), wanted) {
            (Opens::Other | Opens::Unguarded, true) => register_scheme(root, folder, scheme),
            (Opens::Own | Opens::Unguarded, false) => forget_scheme(root, scheme),
            _ => Ok(()),
        }
    }

    pub fn mend(places: &Places, folder: &Path) -> Result<()> {
        let Some(root) = &places.registry else {
            return Ok(());
        };
        for (scheme, opens) in own_schemes(root, folder) {
            if opens == Opens::Unguarded {
                register_scheme(root, folder, &scheme)?;
            }
        }
        Ok(())
    }

    pub fn known(places: &Places, folder: &Path) -> Known {
        let own = |place: &Option<PathBuf>| {
            place
                .as_ref()
                .is_some_and(|at| is_own(folder, &at.join(SHORTCUT)))
        };
        let root = places.registry.as_deref();
        Known {
            link: root.is_some_and(|root| opens(root, folder, LINK) != Opens::Other),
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
        let remove = format!("\"{launcher}\" --remove");
        register_scheme(root, folder, LINK)?;
        let entry = format!(r"{root}\{PROGRAMS}");
        set(&[
            (entry.clone(), "DisplayName", "RuSzyna"),
            (entry.clone(), "DisplayVersion", version),
            (entry.clone(), "Publisher", "RuSzyna"),
            (entry.clone(), "DisplayIcon", &launcher),
            (entry.clone(), "InstallLocation", &folder_text),
            (entry.clone(), "UninstallString", &remove),
        ])?;
        let kilobytes = u32::try_from(bytes >> 10).unwrap_or(u32::MAX);
        for (name, value) in [("EstimatedSize", kilobytes), ("NoModify", 1), ("NoRepair", 1)] {
            registry::set_number(&entry, name, value).map_err(refused)?;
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
        for (scheme, _) in own_schemes(root, folder) {
            forget_scheme(root, &scheme)?;
        }
        let entry = format!(r"{root}\{PROGRAMS}");
        let at = registry::text(&entry, "InstallLocation");
        if at.is_some_and(|at| at.eq_ignore_ascii_case(&folder.display().to_string())) {
            registry::remove(&entry).map_err(refused)?;
        }
        Ok(())
    }

    pub fn places() -> Places {
        use windows_registry::CURRENT_USER;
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

/// After the Desktop Entry Specification of freedesktop.org. The tests try it on every system.
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) mod of_linux {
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
             Exec={} -- %u\nIcon={}\nTerminal=false\nCategories=Game;Simulation;\nMimeType=x-scheme-handler/ruszyna;\n",
            quoted(&program(folder, LAUNCHER)),
            folder.join("ruszyna.svg").display()
        )
    }

    /// The entry by which Discord opens the launcher. It isn't shown in the menu, which has one already.
    fn entry_of_scheme(folder: &Path, scheme: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=RuSzyna\nExec={} -- %u\nTerminal=false\nNoDisplay=true\n\
             MimeType=x-scheme-handler/{scheme};\n",
            quoted(&program(folder, LAUNCHER))
        )
    }

    pub fn answer(places: &Places, folder: &Path, scheme: &str, opens: bool) -> Result<()> {
        let Some(menu) = &places.menu else {
            return Ok(());
        };
        let file = menu.join(format!("{scheme}.desktop"));
        match (is_own(folder, &file), opens) {
            (false, true) => write(&file, entry_of_scheme(folder, scheme).as_bytes())?,
            (true, false) => fs::remove_file(&file).map_err(io_failure(&file))?,
            _ => return Ok(()),
        }
        tell(menu);
        Ok(())
    }

    /// The entries of the launcher in this folder: ours in the menu and on the desktop, and those for Discord.
    fn own_entries(places: &Places, folder: &Path) -> Vec<PathBuf> {
        let own = [&places.menu, &places.desktop].into_iter().flatten();
        let own = own.map(|place| place.join(ENTRY));
        let menu = places.menu.iter().filter_map(|menu| fs::read_dir(menu).ok());
        let from_discord = menu.flatten().flatten().filter(|file| {
            let name = file.file_name();
            name.to_string_lossy().starts_with(DISCORD)
        });
        own.chain(from_discord.map(|file| file.path()))
            .filter(|file| is_own(folder, file))
            .collect()
    }

    pub fn mend(places: &Places, folder: &Path) -> Result<()> {
        let launcher = quoted(&program(folder, LAUNCHER));
        let (open, guarded) = (
            format!("Exec={launcher} %u\n"),
            format!("Exec={launcher} -- %u\n"),
        );
        for file in own_entries(places, folder) {
            let text = fs::read_to_string(&file).map_err(io_failure(&file))?;
            if text.contains(&open) {
                write(&file, text.replace(&open, &guarded).as_bytes())?;
            }
        }
        Ok(())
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
        for file in own_entries(places, folder) {
            fs::remove_file(&file).map_err(io_failure(&file))?;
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

    /// The bundle says itself which links it opens, and gets them otherwise than in its command line.
    pub fn mend(_: &Places, _: &Path) -> Result<()> {
        Ok(())
    }

    /// The bundle says itself which links it opens.
    pub fn answer(_: &Places, _: &Path, _: &str, _: bool) -> Result<()> {
        Ok(())
    }

    pub fn places() -> Places {
        Places::default()
    }
}

#[cfg(target_os = "linux")]
use of_linux as of_system;
pub(super) use of_system::{answer, forget, known, mend, places, register};
