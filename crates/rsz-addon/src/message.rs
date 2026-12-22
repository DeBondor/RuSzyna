// SPDX-License-Identifier: MPL-2.0
//! The texts for the player, in Polish and English.

use std::fmt;

use serde::Serialize;

/// A language the texts are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// English.
    English,
    /// Polish.
    Polish,
}

/// A text for the player: the key of its translation and what is put into it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Message {
    /// The key of the text.
    pub key: &'static str,
    /// What takes the place of `{name}` in it.
    pub arguments: Vec<(&'static str, String)>,
    /// A message which takes the place of `{inner}`.
    pub inner: Option<Box<Message>>,
}

impl Message {
    pub(crate) fn new(key: &'static str) -> Self {
        Self {
            key,
            arguments: Vec::new(),
            inner: None,
        }
    }

    pub(crate) fn with(mut self, name: &'static str, value: impl fmt::Display) -> Self {
        self.arguments.push((name, value.to_string()));
        self
    }

    /// The text in this language.
    pub fn text(&self, language: Language) -> String {
        let Some(template) = template(self.key, language) else {
            return self.key.to_owned();
        };
        let mut text = String::with_capacity(template.len() + 32);
        let mut rest = template;
        // piece by piece, so that braces in an argument aren't taken for places of others
        while let Some((before, after)) = rest.split_once('{') {
            text.push_str(before);
            let Some((name, after)) = after.split_once('}') else {
                break;
            };
            if let Some((_, value)) = self.arguments.iter().find(|(known, _)| *known == name) {
                text.push_str(value);
            } else if let ("inner", Some(inner)) = (name, &self.inner) {
                text.push_str(&inner.text(language));
            }
            rest = after;
        }
        text.push_str(rest);
        text
    }
}

/// The text of a key, with places for arguments as `{path}`. `None` for a key which isn't of this crate.
pub fn template(key: &str, language: Language) -> Option<&'static str> {
    let (_, english, polish) = TEXTS.iter().find(|(known, _, _)| *known == key)?;
    Some(match language {
        Language::English => english,
        Language::Polish => polish,
    })
}

/// Every key of this crate, for checking other translations against.
pub fn keys() -> impl Iterator<Item = &'static str> {
    TEXTS.iter().map(|(key, _, _)| *key)
}

/// Key, English, Polish.
const TEXTS: &[(&str, &str, &str)] = &[
    ("addon.error.io", "{path}: {reason}", "{path}: {reason}"),
    (
        "addon.error.folder",
        "The add-ons folder can't be used: {reason}",
        "Nie można użyć folderu dodatków: {reason}",
    ),
    (
        "addon.error.not_an_archive",
        "This isn't a .zip or .7z archive.",
        "To nie jest archiwum .zip ani .7z.",
    ),
    (
        "addon.error.rar",
        "RAR archives can't be read. Unpack it and make a .zip or .7z of the folder.",
        "Archiwów RAR nie da się odczytać. Rozpakuj je i zrób z folderu plik .zip lub .7z.",
    ),
    (
        "addon.error.program",
        "This is a program, not an archive. Programs aren't run. If it unpacks an add-on, open it in 7-Zip and make a .zip of what it has.",
        "To program, a nie archiwum. Programy nie są uruchamiane. Jeśli rozpakowuje dodatek, otwórz go w 7-Zip i zrób z zawartości plik .zip.",
    ),
    (
        "addon.error.part",
        "This is one part of a split archive. Join the parts first.",
        "To jedna z części podzielonego archiwum. Najpierw połącz części.",
    ),
    (
        "addon.error.encrypted",
        "The archive is protected by a password.",
        "Archiwum jest chronione hasłem.",
    ),
    (
        "addon.error.damaged",
        "The archive is damaged or wasn't downloaded whole. Download it again. ({reason})",
        "Archiwum jest uszkodzone lub nie pobrało się w całości. Pobierz je ponownie. ({reason})",
    ),
    (
        "addon.error.unsupported",
        "The archive is packed in a way which isn't supported: {reason}",
        "Archiwum spakowano nieobsługiwaną metodą: {reason}",
    ),
    (
        "addon.error.memory",
        "Unpacking the archive would take too much memory.",
        "Rozpakowanie archiwum wymagałoby zbyt dużo pamięci.",
    ),
    (
        "addon.error.too_many_files",
        "The archive has more than {limit} files.",
        "Archiwum ma ponad {limit} plików.",
    ),
    (
        "addon.error.refused",
        "The add-on can't be installed. Faults: {count}. {inner}",
        "Nie można zainstalować dodatku. Liczba błędów: {count}. {inner}",
    ),
    (
        "addon.error.hidden_program",
        "\"{path}\" is a program under a false name. The add-on wasn't installed.",
        "„{path}” to program pod fałszywą nazwą. Dodatek nie został zainstalowany.",
    ),
    (
        "addon.error.scripts",
        "The add-on has scripts ({count}). They are programs somebody else wrote: look at them and decide whether to install them.",
        "Dodatek zawiera skrypty ({count}). To programy napisane przez kogoś innego: obejrzyj je i zdecyduj, czy je zainstalować.",
    ),
    (
        "addon.error.space",
        "Not enough space on the disk: {needed} MB needed, {free} MB free.",
        "Za mało miejsca na dysku: potrzeba {needed} MB, wolne jest {free} MB.",
    ),
    (
        "addon.error.archive_changed",
        "The archive has changed since it was looked at. Choose it again.",
        "Archiwum zmieniło się od czasu sprawdzenia. Wybierz je ponownie.",
    ),
    (
        "addon.error.nothing_new",
        "The game already has every file of this add-on.",
        "Gra ma już wszystkie pliki tego dodatku.",
    ),
    ("addon.error.cancelled", "Cancelled.", "Anulowano."),
    (
        "addon.error.busy",
        "Another window of the launcher is changing the add-ons.",
        "Inne okno launchera zmienia właśnie dodatki.",
    ),
    (
        "addon.error.newer_state",
        "The list of add-ons was written by a newer version of RuSzyna (format {version}). Update RuSzyna.",
        "Listę dodatków zapisała nowsza wersja RuSzyny (format {version}). Zaktualizuj RuSzynę.",
    ),
    (
        "addon.error.unknown_addon",
        "There's no add-on \"{id}\".",
        "Nie ma dodatku „{id}”.",
    ),
    (
        "addon.error.bad_id",
        "\"{id}\" can't be the id of an add-on. Use small letters, digits, - and _.",
        "„{id}” nie może być identyfikatorem dodatku. Użyj małych liter, cyfr, - i _.",
    ),
    (
        "addon.error.no_such_package",
        "\"{id}\" has no such version to go back to.",
        "„{id}” nie ma takiej wersji, do której można wrócić.",
    ),
    (
        "addon.error.bad_order",
        "The new order has to have every add-on once.",
        "Nowa kolejność musi zawierać każdy dodatek jeden raz.",
    ),
    (
        "addon.error.broken_package",
        "{path} is damaged: {reason}. Install the add-on again.",
        "Plik {path} jest uszkodzony: {reason}. Zainstaluj dodatek ponownie.",
    ),
    (
        "addon.fault.leads_out",
        "\"{path}\" leads out of the folder of the add-on.",
        "„{path}” wychodzi poza folder dodatku.",
    ),
    (
        "addon.fault.absolute",
        "\"{path}\" names a place on the disk instead of one in the add-on.",
        "„{path}” wskazuje miejsce na dysku zamiast w dodatku.",
    ),
    (
        "addon.fault.device",
        "\"{path}\" is the name of a device of Windows.",
        "„{path}” to nazwa urządzenia systemu Windows.",
    ),
    (
        "addon.fault.bad_character",
        "\"{path}\" has a character in its name which hides what it is.",
        "„{path}” ma w nazwie znak, który ukrywa, czym jest ten plik.",
    ),
    (
        "addon.fault.too_long",
        "The name \"{path}\" is too long.",
        "Nazwa „{path}” jest za długa.",
    ),
    (
        "addon.fault.link",
        "\"{path}\" is a link, which could lead anywhere.",
        "„{path}” to dowiązanie, które może prowadzić gdziekolwiek.",
    ),
    (
        "addon.fault.special",
        "\"{path}\" is neither a file nor a folder.",
        "„{path}” nie jest plikiem ani folderem.",
    ),
    (
        "addon.fault.encrypted",
        "\"{path}\" is protected by a password.",
        "„{path}” jest chroniony hasłem.",
    ),
    (
        "addon.fault.repeated",
        "\"{path}\" and \"{other}\" are the same name, but different files.",
        "„{path}” i „{other}” to ta sama nazwa, ale różne pliki.",
    ),
    (
        "addon.fault.repeated_names",
        "The archive has several files of the same name.",
        "Archiwum ma kilka plików o tej samej nazwie.",
    ),
    (
        "addon.fault.file_and_folder",
        "\"{path}\" is both a file and a folder.",
        "„{path}” jest jednocześnie plikiem i folderem.",
    ),
    (
        "addon.fault.bomb",
        "{packed} MB would unpack to {unpacked} MB. No real add-on does; this archive was made to fill the disk.",
        "{packed} MB rozpakowałoby się do {unpacked} MB. Prawdziwe dodatki tak nie mają; to archiwum ma zapełnić dysk.",
    ),
    (
        "addon.fault.overlapping",
        "The files of the archive overlap. It was made to do harm or is damaged.",
        "Pliki w archiwum nachodzą na siebie. Zrobiono je, by zaszkodzić, albo jest uszkodzone.",
    ),
    (
        "addon.fault.too_large",
        "The add-on has {size} MB, more than the limit of {limit} MB.",
        "Dodatek ma {size} MB, ponad limit {limit} MB.",
    ),
    (
        "addon.fault.large_file",
        "\"{path}\" has {size} MB, more than the limit of {limit} MB.",
        "„{path}” ma {size} MB, ponad limit {limit} MB.",
    ),
    (
        "addon.fault.variants",
        "The archive has several versions of the same files. Choose one: {roots}",
        "Archiwum ma kilka wersji tych samych plików. Wybierz jedną: {roots}",
    ),
    (
        "addon.fault.nothing_found",
        "There's nothing for the game in this archive.",
        "W tym archiwum nie ma nic do gry.",
    ),
    (
        "addon.fault.no_place",
        "The archive doesn't say where its files belong. Choose the folder of the game they are for.",
        "Archiwum nie mówi, gdzie mają trafić pliki. Wybierz folder gry, do którego należą.",
    ),
    (
        "addon.fault.program",
        "\"{path}\" is a program. It won't be installed.",
        "„{path}” to program. Nie zostanie zainstalowany.",
    ),
    (
        "addon.fault.nested_archive",
        "\"{path}\" is an archive inside the archive. It won't be opened or installed.",
        "„{path}” to archiwum w archiwum. Nie zostanie otwarte ani zainstalowane.",
    ),
    (
        "addon.fault.unusable_name",
        "No file can have the name \"{path}\". It will be left out.",
        "Żaden plik nie może mieć nazwy „{path}”. Zostanie pominięty.",
    ),
    (
        "addon.fault.not_placed",
        "It isn't known where \"{path}\" belongs. It will be left out.",
        "Nie wiadomo, gdzie ma trafić „{path}”. Plik zostanie pominięty.",
    ),
    (
        "addon.fault.not_content",
        "\"{folder}\" isn't a part of an add-on. Files left out: {files}.",
        "„{folder}” nie należy do dodatku. Pominięte pliki: {files}.",
    ),
    (
        "addon.fault.guessed",
        "The archive doesn't say where \"{from}\" belongs. It will go to \"{to}\".",
        "Archiwum nie mówi, gdzie ma trafić „{from}”. Trafi do „{to}”.",
    ),
    (
        "addon.fault.bad_manifest",
        "The description of the add-on is wrong: {reason}",
        "Opis dodatku jest błędny: {reason}",
    ),
    (
        "addon.fault.missing_dependency",
        "The add-on needs \"{id}\", which isn't installed.",
        "Dodatek wymaga „{id}”, którego nie zainstalowano.",
    ),
    (
        "addon.fault.missing_dependency_version",
        "The add-on needs \"{id}\" in version {version} or newer.",
        "Dodatek wymaga „{id}” w wersji {version} lub nowszej.",
    ),
    (
        "addon.problem.missing",
        "\"{addon}\" needs \"{id}\", which isn't installed.",
        "„{addon}” wymaga „{id}”, którego nie zainstalowano.",
    ),
    (
        "addon.problem.disabled",
        "\"{addon}\" needs \"{id}\", which is switched off.",
        "„{addon}” wymaga „{id}”, który jest wyłączony.",
    ),
    (
        "addon.problem.old",
        "\"{addon}\" needs \"{id}\" in version {version} or newer.",
        "„{addon}” wymaga „{id}” w wersji {version} lub nowszej.",
    ),
    (
        "addon.problem.folder_missing",
        "The files of \"{addon}\" are gone from the disk. Install it again.",
        "Pliki dodatku „{addon}” zniknęły z dysku. Zainstaluj go ponownie.",
    ),
    ("addon.kind.vehicles", "Vehicles", "Pojazdy"),
    ("addon.kind.liveries", "Liveries", "Malowania"),
    ("addon.kind.scenery", "Scenery", "Scenerie"),
    ("addon.kind.models", "Models", "Modele"),
    ("addon.kind.textures", "Textures", "Tekstury"),
    ("addon.kind.sounds", "Sounds", "Dźwięki"),
    ("addon.kind.scripts", "Scripts", "Skrypty"),
    ("addon.kind.other", "Other files", "Inne pliki"),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::error::Error;
    use crate::fault::Fault;

    fn places(template: &str) -> HashSet<&str> {
        let places = template.split('{').skip(1);
        places.filter_map(|rest| Some(rest.split_once('}')?.0)).collect()
    }

    #[test]
    fn both_languages_have_the_same_places() {
        let mut keys = HashSet::new();
        for (key, english, polish) in TEXTS {
            assert!(keys.insert(key), "{key} is there twice");
            assert!(!english.is_empty() && !polish.is_empty(), "{key}");
            assert_eq!(places(english), places(polish), "{key}");
        }
    }

    #[test]
    fn every_message_fills_every_place() {
        let path = || "p".to_owned();
        let faults = vec![
            Fault::LeadsOut { path: path() },
            Fault::Absolute { path: path() },
            Fault::Device { path: path() },
            Fault::BadCharacter { path: path() },
            Fault::TooLong { path: path() },
            Fault::Link { path: path() },
            Fault::Special { path: path() },
            Fault::Encrypted { path: path() },
            Fault::Repeated {
                path: path(),
                other: path(),
            },
            Fault::RepeatedNames,
            Fault::FileAndFolder { path: path() },
            Fault::Bomb {
                packed: 1,
                unpacked: 2,
            },
            Fault::Overlapping,
            Fault::TooLarge { size: 1, limit: 2 },
            Fault::LargeFile {
                path: path(),
                size: 1,
                limit: 2,
            },
            Fault::Variants { roots: vec![path()] },
            Fault::NothingFound,
            Fault::NoPlace,
            Fault::Program { path: path() },
            Fault::NestedArchive { path: path() },
            Fault::UnusableName { path: path() },
            Fault::NotPlaced { path: path() },
            Fault::NotContent {
                folder: path(),
                files: 1,
            },
            Fault::Guessed {
                from: path(),
                to: path(),
            },
            Fault::BadManifest { reason: path() },
            Fault::MissingDependency {
                id: path(),
                version: String::new(),
            },
            Fault::MissingDependency {
                id: path(),
                version: path(),
            },
        ];
        let io = || std::io::Error::other("x");
        let errors = vec![
            Error::Io {
                path: "p".into(),
                source: io(),
            },
            Error::Vfs(rsz_vfs::Error::NotFound("x".into())),
            Error::NotAnArchive,
            Error::Rar,
            Error::Program,
            Error::Part,
            Error::Encrypted,
            Error::Damaged(path()),
            Error::Unsupported(path()),
            Error::Memory,
            Error::TooManyFiles { limit: 1 },
            Error::Refused(faults.clone()),
            Error::HiddenProgram(path()),
            Error::Scripts { count: 1 },
            Error::Space { needed: 2, free: 1 },
            Error::ArchiveChanged,
            Error::NothingNew,
            Error::Cancelled,
            Error::Busy,
            Error::NewerState { version: 9 },
            Error::UnknownAddon(path()),
            Error::BadId(path()),
            Error::NoSuchPackage(path()),
            Error::BadOrder,
            Error::BrokenPackage {
                path: "p".into(),
                reason: path(),
            },
        ];
        let messages = faults.iter().map(Fault::message);
        for message in messages.chain(errors.iter().map(Error::message)) {
            let text = template(message.key, Language::English).unwrap_or_else(|| panic!("{}", message.key));
            let mut given: HashSet<&str> = message.arguments.iter().map(|(name, _)| *name).collect();
            if message.inner.is_some() {
                given.insert("inner");
            }
            assert_eq!(places(text), given, "{}", message.key);
        }
    }

    #[test]
    fn an_argument_with_braces_is_only_text() {
        let message = Message::new("addon.fault.repeated")
            .with("path", "{other}")
            .with("other", "b");
        assert_eq!(
            message.text(Language::English),
            "\"{other}\" and \"b\" are the same name, but different files."
        );
        assert!(message.text(Language::Polish).starts_with("„{other}” i „b”"));
    }
}
