// SPDX-License-Identifier: MPL-2.0
//! A package of RuSzyna: the folder or the zip `cargo xtask dist` makes, with a list of its files.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::text::{Result, io_failure, say};

/// The list of the files of a package, in its own folder.
pub(super) const MANIFEST: &str = "package.json";
/// The format of the list.
const SCHEMA: &str = "ruszyna.package/1";
const MOST_FILES: usize = 20_000;
/// More than any package of ours could have: a zip which wants more is no package.
const MOST_BYTES: u64 = 4 << 30;
const MOST_MANIFEST: u64 = 16 << 20;

/// A file of a package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFile {
    /// Where it is in the package, with `/`.
    pub path: String,
    /// Its size.
    pub bytes: u64,
    /// Its SHA-256, in hexadecimal digits.
    pub sha256: String,
    /// It is a program.
    #[serde(default)]
    pub program: bool,
}

/// The list of a package.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    /// The format: `ruszyna.package/1`.
    pub schema: String,
    /// The version of RuSzyna.
    pub version: String,
    /// The system, as Rust calls it: `windows`, `linux`, `macos`.
    pub os: String,
    /// The processor, as Rust calls it: `x86_64`, `aarch64`.
    pub arch: String,
    /// The commit it was made from.
    #[serde(default)]
    pub commit: String,
    /// All files but this list.
    pub files: Vec<PackageFile>,
}

/// Whether a path of a package stays in its folder and is a name on every system.
pub(super) fn is_plain(path: &str) -> bool {
    let part = |part: &str| {
        let stem = part.split('.').next().unwrap_or_default().to_ascii_uppercase();
        let device = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.ends_with(|digit: char| digit.is_ascii_digit()));
        !part.is_empty()
            && !device
            && !part.ends_with(['.', ' '])
            && !part
                .chars()
                .any(|letter| letter.is_control() || r#"\:*?"<>|"#.contains(letter))
    };
    path.len() < 400 && path.split('/').all(part)
}

impl Package {
    /// Reads a list, and refuses one whose files could lie anywhere else than in the folder of the program.
    pub fn read(text: &str) -> Result<Self> {
        let broken = |reason: String| say!("program.bad_package", reason = reason);
        let package: Self = serde_json::from_str(text).map_err(|error| broken(error.to_string()))?;
        if package.schema != SCHEMA {
            return Err(broken(format!("{} ≠ {SCHEMA}", package.schema)).into());
        }
        let bytes = package
            .files
            .iter()
            .try_fold(0_u64, |sum, file| sum.checked_add(file.bytes));
        if package.files.len() > MOST_FILES || bytes.is_none_or(|bytes| bytes > MOST_BYTES) {
            return Err(broken("too large".to_owned()).into());
        }
        let mut seen = BTreeSet::new();
        for file in &package.files {
            let own = file.path.starts_with('.') || file.path.eq_ignore_ascii_case(MANIFEST);
            if own || !is_plain(&file.path) || !seen.insert(file.path.to_lowercase()) {
                return Err(broken(file.path.clone()).into());
            }
        }
        Ok(package)
    }

    /// All bytes of its files.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    /// The list of a folder, if it is that of a package.
    pub(super) fn of_folder(folder: &Path) -> Result<Option<Self>> {
        let path = folder.join(MANIFEST);
        if !path.is_file() {
            return Ok(None);
        }
        let mut text = String::new();
        let file = File::open(&path).map_err(io_failure(&path))?;
        file.take(MOST_MANIFEST)
            .read_to_string(&mut text)
            .map_err(io_failure(&path))?;
        Self::read(&text).map(Some)
    }

    pub(super) fn fits_this_computer(&self) -> Result<()> {
        if self.os == std::env::consts::OS && self.arch == std::env::consts::ARCH {
            return Ok(());
        }
        Err(say!("program.other_system", os = &self.os, arch = &self.arch).into())
    }
}

/// Where the files of a package come from.
pub(super) enum Source {
    Folder(PathBuf),
    Zip {
        archive: Box<zip::ZipArchive<File>>,
        /// The folder in the archive everything is in, with its `/`.
        top: String,
    },
}

/// Opens a package: a folder, a file in it, or a zip.
pub(super) fn open(path: &Path) -> Result<(Package, Source)> {
    let not_one = || say!("program.not_a_package", path = path.display());
    let folder = match path.file_name() {
        Some(name) if name == MANIFEST => path.parent().unwrap_or(path),
        _ => path,
    };
    if folder.is_dir() {
        let package = Package::of_folder(folder)?.ok_or_else(not_one)?;
        return Ok((package, Source::Folder(folder.to_owned())));
    }
    let file = File::open(path).map_err(io_failure(path))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| not_one())?;
    let of_list =
        |name: &str| name == MANIFEST || (name.ends_with("/package.json") && name.matches('/').count() == 1);
    let names = archive
        .file_names()
        .filter_map(|name| name.ok().map(|name| name.into_owned()));
    let list = names.into_iter().find(|name| of_list(name));
    let list = list.ok_or_else(not_one)?;
    let mut text = String::new();
    let entry = archive.by_name(&list).map_err(|_| not_one())?;
    entry
        .take(MOST_MANIFEST)
        .read_to_string(&mut text)
        .map_err(io_failure(path))?;
    let top = list.strip_suffix(MANIFEST).unwrap_or_default().to_owned();
    let package = Package::read(&text)?;
    Ok((
        package,
        Source::Zip {
            archive: Box::new(archive),
            top,
        },
    ))
}

/// Copies and counts, and gives the sum of what went through.
fn copy(from: &mut dyn Read, to: &mut dyn Write, most: u64) -> io::Result<(u64, String)> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    let mut from = from.take(most.saturating_add(1));
    let mut bytes = 0;
    loop {
        let count = from.read(&mut buffer)?;
        let part = buffer.get(..count).unwrap_or_default();
        if part.is_empty() {
            break;
        }
        hash.update(part);
        to.write_all(part)?;
        bytes += count as u64;
    }
    let sum = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok((bytes, sum))
}

/// Copies the files of a package into a folder, and its list last. Each file has to be what the list says. `go_on` is told how far it
/// is and may stop it.
pub(super) fn unpack(
    package: &Package,
    source: &mut Source,
    to: &Path,
    go_on: &mut dyn FnMut(u64, &str) -> bool,
) -> Result<()> {
    let mut done = 0;
    for file in &package.files {
        if !go_on(done, &file.path) {
            return Err(say!("error.cancelled").into());
        }
        let target = to.join(&file.path);
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder).map_err(io_failure(folder))?;
        }
        let mut out = File::create_new(&target).map_err(io_failure(&target))?;
        let copied = match source {
            Source::Folder(folder) => {
                let from = folder.join(&file.path);
                let mut from = File::open(&from).map_err(io_failure(&from))?;
                copy(&mut from, &mut out, file.bytes)
            }
            Source::Zip { archive, top } => {
                let missing = |_| say!("program.damaged", file = &file.path);
                let mut from = archive.by_name(&format!("{top}{}", file.path)).map_err(missing)?;
                copy(&mut from, &mut out, file.bytes)
            }
        };
        let (bytes, sum) = copied.map_err(io_failure(&target))?;
        if bytes != file.bytes || !sum.eq_ignore_ascii_case(&file.sha256) {
            return Err(say!("program.damaged", file = &file.path).into());
        }
        out.sync_all().map_err(io_failure(&target))?;
        #[cfg(unix)]
        if file.program {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).map_err(io_failure(&target))?;
        }
        done += bytes;
    }
    let list = to.join(MANIFEST);
    let text = serde_json::to_string_pretty(package).unwrap_or_default();
    write_through(&list, text.as_bytes(), &mut || Ok(()))
}

/// Writes a small file and waits until it is on the disk itself. `flushing` is called right before that, for the tests.
pub(super) fn write_through(
    path: &Path,
    content: &[u8],
    flushing: &mut dyn FnMut() -> Result<()>,
) -> Result<()> {
    let mut file = File::create(path).map_err(io_failure(path))?;
    file.write_all(content).map_err(io_failure(path))?;
    flushing()?;
    file.sync_all().map_err(io_failure(path))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A package with these files, as a folder.
    pub fn folder(at: &Path, version: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder = at.join(format!("ruszyna-{version}"));
        let mut package = Package {
            schema: SCHEMA.to_owned(),
            version: version.to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            ..Package::default()
        };
        for (path, text) in files {
            let target = folder.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(&target, text).unwrap();
            let (bytes, sha256) = copy(&mut text.as_bytes(), &mut io::sink(), 1 << 20).unwrap();
            package.files.push(PackageFile {
                path: (*path).to_owned(),
                bytes,
                sha256,
                program: !path.contains('/'),
            });
        }
        fs::write(folder.join(MANIFEST), serde_json::to_string(&package).unwrap()).unwrap();
        folder
    }

    /// The same as a zip, with everything in one folder.
    pub fn zipped(folder: &Path) -> PathBuf {
        let path = folder.with_extension("zip");
        let top = folder.file_name().unwrap().to_string_lossy().into_owned();
        let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
        for file in crate::store::files_below(folder) {
            writer
                .start_file(format!("{top}/{file}"), zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&fs::read(folder.join(&file)).unwrap()).unwrap();
        }
        writer.finish().unwrap();
        path
    }

    #[test]
    fn a_zip_and_its_folder_are_the_same_package() {
        let at = tempfile::tempdir().unwrap();
        let made = folder(
            at.path(),
            "1.2.0",
            &[("a.exe", "program"), ("content/b.txt", "text")],
        );
        for (place, path) in [zipped(&made), made.clone(), made.join(MANIFEST)]
            .into_iter()
            .enumerate()
        {
            let (package, mut source) = open(&path).unwrap();
            assert_eq!((package.version.as_str(), package.bytes()), ("1.2.0", 11));
            let to = at.path().join(format!("out{place}"));
            unpack(&package, &mut source, &to, &mut |_, _| true).unwrap();
            assert_eq!(fs::read_to_string(to.join("content/b.txt")).unwrap(), "text");
            assert_eq!(Package::of_folder(&to).unwrap(), Some(package));
        }
    }

    #[test]
    fn a_file_which_is_not_the_one_of_the_list_is_refused() {
        let at = tempfile::tempdir().unwrap();
        let made = folder(at.path(), "1", &[("a.exe", "program")]);
        for wrong in ["progrAm", "programs", "prog"] {
            fs::write(made.join("a.exe"), wrong).unwrap();
            let (package, mut source) = open(&zipped(&made)).unwrap();
            let to = at.path().join(wrong);
            let failure = unpack(&package, &mut source, &to, &mut |_, _| true).unwrap_err();
            assert_eq!(failure.message.key, "program.damaged");
            assert!(!to.join(MANIFEST).exists());
        }
        let (package, mut source) = open(&made).unwrap();
        let stopped = unpack(&package, &mut source, &at.path().join("s"), &mut |_, _| false);
        assert_eq!(stopped.unwrap_err().message.key, "error.cancelled");
        assert_eq!(
            open(at.path()).err().unwrap().message.key,
            "program.not_a_package"
        );
        fs::write(at.path().join("x.zip"), "no zip").unwrap();
        assert_eq!(
            open(&at.path().join("x.zip")).err().unwrap().message.key,
            "program.not_a_package"
        );
    }

    #[test]
    fn no_path_leads_out() {
        let with = |path: &str| {
            let file = serde_json::json!({"path": path, "bytes": 1, "sha256": "", "program": false});
            let list = serde_json::json!({"schema": SCHEMA, "version": "1", "os": "x", "arch": "y", "files": [file]});
            Package::read(&list.to_string())
        };
        assert!(with("content/testowo/scenery/a b.scn").is_ok());
        for wrong in [
            "../a",
            "a/../../b",
            "/a",
            "C:/a",
            "a\\b",
            "a//b",
            "",
            "a/",
            ".new/a",
            "package.json",
            "Package.JSON",
            "con",
            "a/nul.txt",
            "COM1.exe",
            "a.",
            "a /b",
            "a\nb",
        ] {
            assert!(with(wrong).is_err(), "{wrong:?}");
        }
    }

    proptest::proptest! {
        #[test]
        fn garbage_does_no_harm(text in ".{0,200}", path in ".{0,60}") {
            let _ = Package::read(&text);
            if is_plain(&path) {
                let base = Path::new("base");
                proptest::prop_assert!(base.join(&path).starts_with(base));
                proptest::prop_assert!(!path.split('/').any(|part| part == ".."));
            }
        }
    }
}
