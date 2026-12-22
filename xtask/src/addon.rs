// SPDX-License-Identifier: MPL-2.0
//! `new-addon`: the folders and the description an author starts from.

use std::fs;
use std::path::{Path, PathBuf};

use crate::workspace::Result;

const MAX_NAME: usize = 64;
/// Names Windows keeps for devices, with any extension.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

#[derive(clap::Args)]
pub struct Args {
    /// The name, which is also that of the folder: letters without accents, digits, `-` and `_`.
    name: String,
    /// The folder to make it in.
    #[arg(long, value_name = "DIR", default_value = ".")]
    into: PathBuf,
    /// Who makes it.
    #[arg(long, default_value = "")]
    author: String,
    /// What will be in it [default: everything].
    #[arg(long, value_enum, value_delimiter = ',')]
    with: Vec<Part>,
}

/// A folder of a MaSzyna installation that an add-on can add to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Part {
    Dynamic,
    Scenery,
    Models,
    Textures,
    Sounds,
    Scripts,
}

impl Part {
    const ALL: [Part; 6] = [
        Part::Dynamic,
        Part::Scenery,
        Part::Models,
        Part::Textures,
        Part::Sounds,
        Part::Scripts,
    ];

    fn folder(self) -> &'static str {
        match self {
            Part::Dynamic => "dynamic",
            Part::Scenery => "scenery",
            Part::Models => "models",
            Part::Textures => "textures",
            Part::Sounds => "sounds",
            Part::Scripts => "scripts",
        }
    }

    /// What goes there, in Polish and in English.
    fn purpose(self) -> (&'static str, &'static str) {
        match self {
            Part::Dynamic => (
                "pojazdy: `.fiz`, `.mmd`, modele i tekstury",
                "vehicles: `.fiz`, `.mmd`, models, textures",
            ),
            Part::Scenery => (
                "scenerie: `.scn`, `.scm`, `.inc`",
                "sceneries: `.scn`, `.scm`, `.inc`",
            ),
            Part::Models => (
                "modele otoczenia: `.e3d`, `.t3d`",
                "models of the surroundings: `.e3d`, `.t3d`",
            ),
            Part::Textures => ("tekstury modeli otoczenia", "textures of the surroundings"),
            Part::Sounds => ("dźwięki", "sounds"),
            Part::Scripts => ("skrypty ekranów w kabinach", "scripts of the screens in cabs"),
        }
    }
}

/// The command.
pub fn run(args: &Args) -> Result<bool> {
    let parts = if args.with.is_empty() {
        &Part::ALL[..]
    } else {
        &args.with
    };
    let folder = create(&args.into, &args.name, &args.author, parts)?;
    println!("made {}", folder.display());
    println!(
        "next: fill in ruszyna.toml, put your files into the folders and pack the whole folder into a zip"
    );
    Ok(true)
}

fn check_name(name: &str) -> Result<()> {
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !plain || !name.starts_with(|c: char| c.is_ascii_alphanumeric()) || name.len() > MAX_NAME {
        return Err(format!(
            "{name:?} is not a name for a folder on every system: use up to {MAX_NAME} letters without accents, \
             digits, - and _, and start with a letter or a digit"
        ));
    }
    let lower = name.to_ascii_lowercase();
    let port = lower.strip_prefix("com").or(lower.strip_prefix("lpt"));
    let numbered = port.is_some_and(|n| n.len() == 1 && n != "0" && n.chars().all(|c| c.is_ascii_digit()));
    if DEVICES.contains(&lower.as_str()) || numbered {
        return Err(format!(
            "Windows keeps the name {name:?} for itself, choose another"
        ));
    }
    Ok(())
}

fn create(into: &Path, name: &str, author: &str, parts: &[Part]) -> Result<PathBuf> {
    check_name(name)?;
    let folder = into.join(name);
    let fault = |e: std::io::Error| format!("{}: {e}", folder.display());
    fs::create_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    // fails when it is there: somebody's work must not be overwritten
    fs::create_dir(&folder).map_err(fault)?;
    for part in parts {
        // vehicles are found by their folder, so each add-on has its own
        let own = if *part == Part::Dynamic {
            folder.join(part.folder()).join(name)
        } else {
            folder.join(part.folder())
        };
        fs::create_dir_all(own).map_err(fault)?;
    }
    fs::write(folder.join("ruszyna.toml"), manifest(name, author)).map_err(fault)?;
    fs::write(folder.join("README.md"), readme(name, parts)).map_err(fault)?;
    Ok(folder)
}

fn manifest(name: &str, author: &str) -> String {
    let quoted = |text: &str| toml::Value::String(text.to_owned()).to_string();
    format!(
        "# Opis dodatku dla RuSzyny / The description of the add-on for RuSzyna\n\
         name = {}\n\
         version = \"0.1.0\"\n\
         author = {}\n\
         # np. / e.g. \"CC-BY-SA-4.0\"\n\
         license = \"\"\n",
        quoted(name),
        quoted(author)
    )
}

fn readme(name: &str, parts: &[Part]) -> String {
    let list = |pick: fn((&'static str, &'static str)) -> &'static str| -> String {
        parts
            .iter()
            .map(|p| format!("- `{}/`: {}\n", p.folder(), pick(p.purpose())))
            .collect()
    };
    format!(
        "# {name}\n\n\
         Dodatek do symulatora. Pliki leżą w takich folderach, jak w instalacji MaSzyny:\n\n{}\n\
         Niepotrzebne foldery usuń. Używaj tylko plików, na które masz zgodę autora.\n\n\
         ## English\n\n\
         An add-on for the simulator. The folders are those of a MaSzyna installation:\n\n{}\n\
         Delete the folders you do not need. Use only files whose author allows it.\n",
        list(|p| p.0),
        list(|p| p.1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_work_everywhere() {
        for name in ["et22", "EU07-303", "my_addon", "3d", "console", "com10"] {
            assert_eq!(check_name(name), Ok(()), "{name}");
        }
        let long = "a".repeat(MAX_NAME + 1);
        for name in [
            "", ".", "..", "../x", "a/b", "a\\b", "c:x", "a b", "żuraw", "-x", "_x", "NUL", "com1", "Lpt9",
            &long,
        ] {
            assert!(check_name(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn a_skeleton_has_its_folders_and_a_valid_description() {
        let dir = tempfile::tempdir().unwrap();
        let author = "Jan \"Kolejarz\" \\ Łoś";
        let folder = create(&dir.path().join("new"), "et22", author, &Part::ALL).unwrap();
        for part in Part::ALL {
            assert!(folder.join(part.folder()).is_dir(), "{part:?}");
        }
        assert!(folder.join("dynamic/et22").is_dir());
        let text = fs::read_to_string(folder.join("ruszyna.toml")).unwrap();
        let description: toml::Table = text.parse().unwrap();
        assert_eq!(description["name"].as_str(), Some("et22"));
        assert_eq!(description["author"].as_str(), Some(author));
        assert_eq!(description["version"].as_str(), Some("0.1.0"));
    }

    #[test]
    fn only_the_wanted_folders_are_made() {
        let dir = tempfile::tempdir().unwrap();
        let folder = create(dir.path(), "station", "", &[Part::Scenery]).unwrap();
        assert!(folder.join("scenery").is_dir() && !folder.join("dynamic").exists());
        let readme = fs::read_to_string(folder.join("README.md")).unwrap();
        assert!(readme.contains("`scenery/`") && !readme.contains("`dynamic/`"));
    }

    #[test]
    fn an_existing_folder_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        create(dir.path(), "et22", "", &Part::ALL).unwrap();
        let file = dir.path().join("et22/ruszyna.toml");
        fs::write(&file, "mine").unwrap();
        assert!(create(dir.path(), "et22", "", &Part::ALL).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), "mine");
    }
}
