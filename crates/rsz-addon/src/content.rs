// SPDX-License-Identifier: MPL-2.0
//! What a file is, by its name and by its first bytes.

use rsz_vfs::VfsPath;
use serde::{Deserialize, Serialize};

use crate::message::Message;

/// What an add-on brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Vehicles with their definitions.
    Vehicles,
    /// Textures for vehicles the game or another add-on has.
    Liveries,
    /// Sceneries, or parts of them.
    Scenery,
    /// Models outside of vehicles.
    Models,
    /// Textures outside of vehicles.
    Textures,
    /// Sounds outside of vehicles.
    Sounds,
    /// Scripts, wherever they are.
    Scripts,
    /// Fonts, translations, tables of data, terrain.
    Other,
}

impl Kind {
    /// The name of the kind for the player.
    pub fn message(self) -> Message {
        Message::new(match self {
            Kind::Vehicles => "addon.kind.vehicles",
            Kind::Liveries => "addon.kind.liveries",
            Kind::Scenery => "addon.kind.scenery",
            Kind::Models => "addon.kind.models",
            Kind::Textures => "addon.kind.textures",
            Kind::Sounds => "addon.kind.sounds",
            Kind::Scripts => "addon.kind.scripts",
            Kind::Other => "addon.kind.other",
        })
    }
}

/// What a script is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptLanguage {
    /// Python: the screens of cabs. In MaSzyna it can do anything the player can.
    Python,
    /// Lua: screens and sceneries.
    Lua,
    /// WebAssembly: screens. Can't be read as text.
    Wasm,
}

/// What is done with a file because of its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// Runs on the computer when opened. Never installed.
    Program,
    Archive,
    Script(ScriptLanguage),
    /// What systems and programs leave behind. Left out without a word.
    Junk,
    Other,
}

const PROGRAMS: &[&str] = &[
    "exe",
    "dll",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "msi",
    "msp",
    "msix",
    "appx",
    "scr",
    "pif",
    "cpl",
    "sys",
    "drv",
    "ocx",
    "jar",
    "lnk",
    "url",
    "website",
    "reg",
    "inf",
    "scf",
    "chm",
    "hlp",
    "gadget",
    "application",
    "appref-ms",
    "sh",
    "bash",
    "command",
    "desktop",
    "so",
    "dylib",
    "appimage",
    "deb",
    "rpm",
    "apk",
    "app",
    "run",
    "pyd",
    "pyc",
    "pyo",
    "pyw",
    "pyz",
    "xll",
    "xlsm",
    "docm",
];

const ARCHIVES: &[&str] = &[
    "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz", "xz", "txz", "zst", "lz", "lzma", "cab", "iso",
    "img", "vhd", "vhdx", "arj", "lzh", "ace", "z",
];

const DOCUMENTS: &[&str] = &[
    "txt", "md", "nfo", "diz", "pdf", "html", "htm", "rtf", "odt", "doc", "docx", "jpg", "jpeg", "png",
    "gif", "bmp", "webp",
];

pub(crate) fn classify(path: &VfsPath) -> Class {
    let extension = path.extension().unwrap_or_default();
    let mut folders = path.key().split('/');
    let name = folders.next_back().unwrap_or_default();
    let compiled = extension == "pyc" && folders.clone().next_back() == Some("__pycache__");
    // first, so that a program isn't left unmentioned because of the folder it hides in
    if PROGRAMS.contains(&extension) && !compiled && !name.starts_with("._") {
        return Class::Program;
    }
    let junk_folder = folders.any(|folder| {
        matches!(
            folder,
            "__macosx" | "__pycache__" | ".git" | ".svn" | ".vs" | ".idea"
        )
    });
    if compiled
        || junk_folder
        || matches!(
            name,
            "thumbs.db" | "desktop.ini" | ".ds_store" | ".gitignore" | ".gitattributes"
        )
        || name.starts_with("._")
    {
        return Class::Junk;
    }
    match extension {
        "py" => Class::Script(ScriptLanguage::Python),
        "lua" => Class::Script(ScriptLanguage::Lua),
        "wasm" => Class::Script(ScriptLanguage::Wasm),
        _ if ARCHIVES.contains(&extension) => Class::Archive,
        _ => Class::Other,
    }
}

/// Kinds of files only the game does something with. An add-on has thousands of them.
const OF_GAME: &[&str] = &[
    "dds", "tga", "mat", "e3d", "t3d", "ng3d", "fiz", "mmd", "chk", "scn", "scm", "inc", "ctr", "eu07",
    "btf", "wav", "ogg", "flac",
];

/// Whether a file is of a kind nobody opens but the game. Any kind which isn't known may be one a program of the system opens.
pub(crate) fn is_of_game_alone(file: &std::path::Path) -> bool {
    file.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            OF_GAME
                .iter()
                .any(|of_game| extension.eq_ignore_ascii_case(of_game))
        })
}

/// Whether a file outside of the folders of the game is worth keeping for the player to read.
pub(crate) fn is_document(path: &VfsPath) -> bool {
    path.extension()
        .is_some_and(|extension| DOCUMENTS.contains(&extension))
}

/// Whether the name says that the file is for people, not for the game. The game has thousands of other `.txt` files.
pub(crate) fn is_readme(path: &VfsPath) -> bool {
    const WORDS: &[&str] = &[
        "readme",
        "read me",
        "czytaj",
        "instruk",
        "instal",
        "licenc",
        "licens",
        "autor",
        "author",
        "opis",
        "changelog",
        "zmiany",
        "historia",
        "uwagi",
    ];
    let name = VfsPath::parse(path.file_name()).unwrap_or_default();
    is_document(path) && WORDS.iter().any(|word| name.key().contains(word))
}

/// What a file of the game brings.
pub(crate) fn kind_of(target: &VfsPath) -> Kind {
    if matches!(classify(target), Class::Script(_)) {
        return Kind::Scripts;
    }
    match target.key().split('/').next().unwrap_or_default() {
        "dynamic" => match target.extension() {
            Some("fiz" | "mmd") => Kind::Vehicles,
            _ => Kind::Liveries,
        },
        "scenery" => Kind::Scenery,
        "models" => Kind::Models,
        "textures" => Kind::Textures,
        "sounds" => Kind::Sounds,
        "scripts" | "python" => Kind::Scripts,
        _ => Kind::Other,
    }
}

/// How many first bytes of a file [`is_program`] is given.
pub(crate) const HEAD: usize = 4096;

/// Whether these are the first bytes of a program for Windows, Linux or macOS, whatever the name says.
pub(crate) fn is_program(head: &[u8]) -> bool {
    if head.starts_with(b"\x7fELF")
        || [
            [0xfe, 0xed, 0xfa, 0xce],
            [0xfe, 0xed, 0xfa, 0xcf],
            [0xcf, 0xfa, 0xed, 0xfe],
            [0xce, 0xfa, 0xed, 0xfe],
        ]
        .iter()
        .any(|mark| head.starts_with(mark))
    {
        return true;
    }
    // a text may start with these two letters, so the second header is looked for too
    let Some(offset) = head.get(0x3c..0x40).filter(|_| head.starts_with(b"MZ")) else {
        return false;
    };
    let offset = offset
        .iter()
        .rev()
        .fold(0usize, |sum, &b| sum << 8 | usize::from(b));
    let marks: [&[u8]; 4] = [b"PE\0\0", b"NE", b"LE", b"LX"];
    match head.get(offset..) {
        Some(rest) if rest.len() >= 4 => marks.iter().any(|mark| rest.starts_with(mark)),
        // further than what was read: possible only in a binary file
        _ => head.len() >= HEAD && head.contains(&0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(path: &str) -> Class {
        classify(&VfsPath::parse(path).unwrap())
    }

    #[test]
    fn classes() {
        assert_eq!(class("a/Setup.EXE"), Class::Program);
        assert_eq!(class("dynamic/x.dds.dll"), Class::Program);
        assert_eq!(class("scripts/a.pyc"), Class::Program);
        assert_eq!(class("scripts/__pycache__/a.pyc"), Class::Junk);
        assert_eq!(class("__pycache__/a.exe"), Class::Program);
        assert_eq!(class("__MACOSX/dynamic/a.dll"), Class::Program);
        assert_eq!(class("__MACOSX/dynamic/._a.dll"), Class::Junk);
        assert_eq!(class("Thumbs.db"), Class::Junk);
        assert_eq!(class("__MACOSX/dynamic/x.dds"), Class::Junk);
        assert_eq!(class("x.7z"), Class::Archive);
        assert_eq!(class("scripts/ekran.PY"), Class::Script(ScriptLanguage::Python));
        assert_eq!(class("dynamic/a/b.fiz"), Class::Other);
        assert_eq!(class("bez_rozszerzenia"), Class::Other);
    }

    #[test]
    fn programs_by_their_bytes() {
        let mut program = vec![0u8; 256];
        program[..2].copy_from_slice(b"MZ");
        program[0x3c] = 0x80;
        assert!(!is_program(&program));
        program[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert!(is_program(&program));
        assert!(is_program(b"\x7fELF\x02"));
        assert!(!is_program(b"MZK 12 - Jelcz"));
        let text = "MZ linia autobusowa ".repeat(300);
        assert!(!is_program(&text.as_bytes()[..HEAD]));
        // the second header far away
        let mut program = vec![0u8; HEAD];
        program[..2].copy_from_slice(b"MZ");
        program[0x3d] = 0xff;
        assert!(is_program(&program));
        assert!(!is_program(b"") && !is_program(b"MZ"));
    }

    #[test]
    fn files_of_the_game_alone() {
        let alone = |path: &str| is_of_game_alone(path.as_ref());
        assert!(alone("textures/a.DDS") && alone("scenery/a.scn") && alone("sounds/a.ogg"));
        for opened in DOCUMENTS.iter().chain(&["py", "lua", "xlsx", "svg", "unknown"]) {
            assert!(!alone(&format!("docs/a.{opened}")), "{opened}");
        }
        assert!(!alone("README") && !alone("a.dds.doc"));
    }

    #[test]
    fn readmes() {
        let readme = |path: &str| is_readme(&VfsPath::parse(path).unwrap());
        assert!(readme("CZYTAJ TO.txt") && readme("a/ReadMe.html"));
        assert!(!readme("textures.txt") && !readme("czytaj/ep07.fiz") && !readme("opis.scn"));
    }
}
