// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.cpp
//! Names of files, as the content of the game writes them.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The longest path taken, in bytes.
pub const MAX_PATH_BYTES: usize = 1024;
/// The most folders on the way to a file.
pub const MAX_DEPTH: usize = 64;

/// What is wrong with a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum PathFault {
    /// It starts with a slash.
    #[error("an absolute path, expected one relative to the game folder")]
    Absolute,
    /// It starts with the letter of a drive.
    #[error("names a drive, expected a path relative to the game folder")]
    Drive,
    /// It has a `..` where a plain path is expected.
    #[error("goes up with \"..\", which isn't allowed here")]
    Parent,
    /// Its `..` lead out of the game folder.
    #[error("leads out of the game folder")]
    Outside,
    /// A part is a name Windows keeps for a device, as `nul` or `com1.txt`.
    #[error("\"{0}\" is the name of a device of Windows")]
    Device(String),
    /// A character no file on Windows can have in its name.
    #[error("has the character {0:?}, which no file name can have")]
    Character(char),
    /// A part ends with a dot or a space, which Windows drops.
    #[error("\"{0}\" ends with a dot or a space")]
    Ending(String),
    /// Longer or deeper than [`MAX_PATH_BYTES`] and [`MAX_DEPTH`].
    #[error("too long")]
    TooLong,
}

/// A path which isn't taken, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("bad path \"{path}\": {fault}")]
pub struct PathError {
    /// The path, cut when it's very long.
    pub path: String,
    /// What is wrong with it.
    pub fault: PathFault,
}

impl PathError {
    fn new(path: &str, fault: PathFault) -> Self {
        let path = path.chars().take(200).collect();
        Self { path, fault }
    }
}

/// A path relative to the game folder, checked and with `/` between its parts. It keeps the case it was given in, but
/// two paths differing only in case are equal and hash the same. The empty path is the game folder itself.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VfsPath {
    text: String,
    /// `None` when `text` is in lowercase already.
    key: Option<Box<str>>,
}

impl VfsPath {
    /// Checks a path relative to the game folder. Refuses absolute paths, drives, `..` and names of devices.
    pub fn parse(path: &str) -> Result<Self, PathError> {
        if path.starts_with(['/', '\\']) {
            return Err(PathError::new(path, PathFault::Absolute));
        }
        build("", path, false).map_err(|fault| PathError::new(path, fault))
    }

    /// A name written in a file of the content, looked for in this folder. As in MaSzyna, slashes it starts with are
    /// dropped (`/low_poly_int/x`) and `..` works (`../dynamic/pkp/x` in `textures`), though not out of the game folder.
    pub fn resolve(&self, name: &str) -> Result<Self, PathError> {
        build(&self.text, name.trim_start_matches(['/', '\\']), true)
            .map_err(|fault| PathError::new(name, fault))
    }

    /// The path of `parts` known to be good.
    pub(crate) fn trusted(text: String) -> Self {
        let key = fold(&text);
        let key = (key != text).then(|| key.into_boxed_str());
        Self { text, key }
    }

    /// The path as it was given, with `/` between its parts.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The path in lowercase, the same for all the spellings of one path.
    pub fn key(&self) -> &str {
        self.key.as_deref().unwrap_or(&self.text)
    }

    /// The last part.
    pub fn file_name(&self) -> &str {
        split_name(&self.text).1
    }

    /// The folder it is in; the game folder is in itself.
    pub fn parent(&self) -> VfsPath {
        Self::trusted(split_name(&self.text).0.to_owned())
    }

    /// The extension in lowercase and without its dot, if there's one.
    pub fn extension(&self) -> Option<&str> {
        split_extension(self.key()).1
    }

    /// Whether it is this folder or lies in it.
    pub fn starts_with(&self, folder: &VfsPath) -> bool {
        match self.key().strip_prefix(folder.key()) {
            Some(rest) => folder.key().is_empty() || rest.is_empty() || rest.starts_with('/'),
            None => false,
        }
    }
}

fn build(base: &str, path: &str, parents: bool) -> Result<VfsPath, PathFault> {
    if path.len() > MAX_PATH_BYTES {
        return Err(PathFault::TooLong);
    }
    let bytes = path.as_bytes();
    if bytes.first().is_some_and(u8::is_ascii_alphabetic) && bytes.get(1) == Some(&b':') {
        return Err(PathFault::Drive);
    }
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." if !parents => return Err(PathFault::Parent),
            ".." => {
                parts.pop().ok_or(PathFault::Outside)?;
            }
            name => {
                check_name(name)?;
                parts.push(name);
            }
        }
    }
    let text = parts.join("/");
    if parts.len() > MAX_DEPTH || text.len() > MAX_PATH_BYTES {
        return Err(PathFault::TooLong);
    }
    Ok(VfsPath::trusted(text))
}

/// Whether one part of a path can be the name of a file everywhere.
pub(crate) fn check_name(name: &str) -> Result<(), PathFault> {
    let bad = |c: char| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    if let Some(c) = name.chars().find(|&c| bad(c)) {
        return Err(PathFault::Character(c));
    }
    if is_device(name) {
        return Err(PathFault::Device(name.to_owned()));
    }
    if name.is_empty() || name.ends_with(['.', ' ']) {
        return Err(PathFault::Ending(name.to_owned()));
    }
    Ok(())
}

/// Windows opens a device for these names in any folder and with any extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    if stem.len() > 7 {
        return false;
    }
    let stem = stem.to_ascii_lowercase();
    if matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$" | "clock$"
    ) {
        return true;
    }
    let number = stem.strip_prefix("com").or_else(|| stem.strip_prefix("lpt"));
    // the superscript digits count as digits there
    number.is_some_and(|n| {
        matches!(n, "\u{b9}" | "\u{b2}" | "\u{b3}") || (n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    })
}

/// Lowercase, letter by letter, the way names are compared.
pub(crate) fn fold(text: &str) -> String {
    if text.is_ascii() {
        text.to_ascii_lowercase()
    } else {
        text.chars().flat_map(char::to_lowercase).collect()
    }
}

/// The folder and the name of a path with `/` between its parts.
pub(crate) fn split_name(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Joins a folder, which may be the game folder (empty), and a name.
pub(crate) fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// Where a path is on the disk. Part by part, so that the slashes are those of the system.
pub(crate) fn on_disk(root: &Path, path: &str) -> PathBuf {
    let mut disk = root.to_owned();
    disk.extend(path.split('/').filter(|part| !part.is_empty()));
    disk
}

/// Splits the extension, without its dot, off a name. A dot in the name of a folder (`ep07.v2/skin`), at the start of the
/// name (`.hidden`) and the dots of `..` don't start one.
pub fn split_extension(name: &str) -> (&str, Option<&str>) {
    let Some(dot) = name.rfind('.') else {
        return (name, None);
    };
    let start = name.rfind(['/', '\\']).map_or(0, |slash| slash + 1);
    if dot <= start || name.rfind("..").is_some_and(|dots| dots + 1 == dot) {
        return (name, None);
    }
    (&name[..dot], Some(&name[dot + 1..]))
}

impl PartialEq for VfsPath {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for VfsPath {}

impl Hash for VfsPath {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl PartialOrd for VfsPath {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for VfsPath {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(other.key())
    }
}

impl Deref for VfsPath {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for VfsPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Debug for VfsPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.text)
    }
}

impl TryFrom<String> for VfsPath {
    type Error = PathError;
    fn try_from(path: String) -> Result<Self, PathError> {
        Self::parse(&path)
    }
}

impl From<VfsPath> for String {
    fn from(path: VfsPath) -> String {
        path.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn fault(path: &str) -> PathFault {
        VfsPath::parse(path).expect_err(path).fault
    }

    #[test]
    fn slashes_and_case_do_not_matter() {
        let path = VfsPath::parse("Dynamic\\PKP//.\\EP07_v1/Łoś.MAT").unwrap();
        assert_eq!(path.as_str(), "Dynamic/PKP/EP07_v1/Łoś.MAT");
        assert_eq!(path, VfsPath::parse("dynamic/pkp/ep07_v1/łoŚ.mat").unwrap());
        assert_eq!(path.key(), "dynamic/pkp/ep07_v1/łoś.mat");
        assert_eq!(path.file_name(), "Łoś.MAT");
        assert_eq!(path.extension(), Some("mat"));
        assert_eq!(path.parent().as_str(), "Dynamic/PKP/EP07_v1");
        assert_eq!(VfsPath::parse("").unwrap(), VfsPath::default());
    }

    #[test]
    fn paths_out_of_the_game_folder_are_refused() {
        for path in [
            "/etc/passwd",
            "\\windows",
            "\\\\server\\share",
            "\\\\?\\C:\\x",
            "//./com1",
        ] {
            assert_eq!(fault(path), PathFault::Absolute, "{path}");
        }
        for path in ["C:\\windows", "c:x", "D:"] {
            assert_eq!(fault(path), PathFault::Drive, "{path}");
        }
        for path in ["..", "../x", "textures/../x", "a\\..\\..\\b"] {
            assert_eq!(fault(path), PathFault::Parent, "{path}");
        }
        assert_eq!(fault("eu07.ini:stream"), PathFault::Character(':'));
        assert_eq!(fault("a\0b"), PathFault::Character('\0'));
        assert_eq!(fault("*.mat"), PathFault::Character('*'));
    }

    #[test]
    fn device_names_are_refused_in_any_folder_and_with_any_extension() {
        for path in [
            "nul",
            "CON",
            "a/Aux.txt",
            "prn.a.b",
            "com1",
            "LPT9.dds",
            "com0",
            "COM\u{b9}.x",
            "nul .txt",
            "conin$",
            "x/CONOUT$/y",
        ] {
            assert!(matches!(fault(path), PathFault::Device(_)), "{path}");
        }
        for path in [
            "console.txt",
            "com10",
            "com",
            "auxiliary/x",
            "null",
            "lpta",
            "x.con",
            "nul_v1/x",
        ] {
            assert!(VfsPath::parse(path).is_ok(), "{path}");
        }
    }

    #[test]
    fn names_windows_would_change_are_refused() {
        for path in ["file.", "folder /x", "a/.../b", "x. "] {
            assert!(matches!(fault(path), PathFault::Ending(_)), "{path}");
        }
    }

    #[test]
    fn long_and_deep_paths_are_refused() {
        assert_eq!(fault(&"x".repeat(MAX_PATH_BYTES + 1)), PathFault::TooLong);
        assert_eq!(fault(&"x/".repeat(MAX_DEPTH + 1)), PathFault::TooLong);
        assert!(VfsPath::parse(&"x/".repeat(MAX_DEPTH)).is_ok());
        let deep = VfsPath::parse(&"x/".repeat(MAX_DEPTH)).unwrap();
        assert_eq!(deep.resolve("y").unwrap_err().fault, PathFault::TooLong);
        assert_eq!(VfsPath::parse(&"/".repeat(5000)).unwrap_err().path.len(), 200);
    }

    #[test]
    fn names_of_the_content_are_resolved_in_their_folder() {
        let textures = VfsPath::parse("textures").unwrap();
        let resolved = |name| textures.resolve(name).map(String::from).map_err(|e| e.fault);
        assert_eq!(
            resolved("../dynamic/pkp/a_v1/b").as_deref(),
            Ok("dynamic/pkp/a_v1/b")
        );
        assert_eq!(resolved("../textures\\cars/c").as_deref(), Ok("textures/cars/c"));
        assert_eq!(
            resolved("/low_poly_int/d").as_deref(),
            Ok("textures/low_poly_int/d")
        );
        assert_eq!(resolved("..").as_deref(), Ok(""));
        assert_eq!(resolved("../../x"), Err(PathFault::Outside));
        assert_eq!(resolved("C:/x"), Err(PathFault::Drive));
        assert_eq!(resolved("/C:/x"), Err(PathFault::Drive));
        assert_eq!(resolved("a/../nul"), Err(PathFault::Device("nul".into())));
    }

    #[test]
    fn a_folder_contains_its_files_only() {
        let path = |p| VfsPath::parse(p).unwrap();
        assert!(path("Textures/a.dds").starts_with(&path("textures")));
        assert!(path("textures").starts_with(&path("textures")));
        assert!(path("textures").starts_with(&path("")));
        assert!(!path("textures2/a").starts_with(&path("textures")));
    }

    // the cases of tests/unit/test_utilities.cpp
    #[test]
    fn extensions() {
        for (name, stem, extension) in [
            ("file.mat", "file", Some("mat")),
            ("a.b.c", "a.b", Some("c")),
            ("file.", "file", Some("")),
            ("../file.mat", "../file", Some("mat")),
            ("dir.d/file.mat", "dir.d/file", Some("mat")),
            ("dir.d\\file.mat", "dir.d\\file", Some("mat")),
            ("noext", "noext", None),
            ("", "", None),
            ("../file", "../file", None),
            ("textures/../x", "textures/../x", None),
            (".hidden", ".hidden", None),
            ("dir.d/file", "dir.d/file", None),
            ("dynamic/pkp/ep07.v2/skin", "dynamic/pkp/ep07.v2/skin", None),
            ("dir.d\\file", "dir.d\\file", None),
            ("a/..", "a/..", None),
            ("textures/.hidden", "textures/.hidden", None),
        ] {
            assert_eq!(split_extension(name), (stem, extension), "{name}");
        }
    }

    proptest! {
        #[test]
        fn a_taken_path_stays_inside_and_parses_to_itself(
            path in prop_oneof![any::<String>(), "[a-cA-C./\\\\: nulNUL1]{0,24}"],
        ) {
            let folder = VfsPath::parse("a/b").unwrap();
            for taken in [VfsPath::parse(&path), folder.resolve(&path)].into_iter().flatten() {
                prop_assert!(taken.is_empty() || taken.split('/').all(|part| check_name(part).is_ok()));
                let again = VfsPath::parse(&taken).unwrap();
                prop_assert_eq!(again.as_str(), taken.as_str());
                let on_disk = std::path::Path::new(taken.as_str());
                prop_assert!(on_disk.components().all(|c| matches!(c, std::path::Component::Normal(_))));
            }
            split_extension(&path);
        }
    }
}
