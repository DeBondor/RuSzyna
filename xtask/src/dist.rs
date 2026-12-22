// SPDX-License-Identifier: MPL-2.0
//! `dist`: what a player downloads.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;

use crate::notices;
use crate::workspace::{self, Package, Result, Workspace};

#[derive(clap::Args)]
pub struct Args {
    /// Only the programs of these crates instead of all.
    #[arg(short, long, value_name = "CRATE")]
    package: Vec<String>,
    /// Where to put the folder and the zip [default: dist].
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// Fail when Cargo.lock would have to change, as CI does.
    #[arg(long)]
    locked: bool,
}

/// A line of what cargo prints with `--message-format=json`.
#[derive(Deserialize)]
struct Message {
    executable: Option<PathBuf>,
}

/// The command.
pub fn run(workspace: &Workspace, args: &Args) -> Result<bool> {
    let metadata = workspace.metadata(true)?;
    let programs: Vec<&Package> = if args.package.is_empty() {
        metadata
            .members()
            .into_iter()
            .filter(|p| p.name != "xtask" && p.has_program())
            .collect()
    } else {
        args.package
            .iter()
            .map(|name| metadata.member(name))
            .collect::<Result<_>>()?
    };
    if let Some(package) = programs.iter().find(|p| !p.has_program()) {
        return Err(format!("{} has no program to build", package.name));
    }
    let version = &programs.first().ok_or("there are no programs to build")?.version;
    let rustc = workspace::rustc_version(&workspace.root)?;
    let host = workspace::rustc_field(&rustc, "host").ok_or("rustc does not say its host")?;

    let built = build(workspace, &programs, host, args.locked)?;
    let notices = notices::collect(&metadata, &programs)?;
    for name in &notices.without_text {
        println!("note: the sources of {name} hold no licence text, only its name goes into THIRD-PARTY.txt");
    }

    let name = format!(
        "ruszyna-{version}-{}-{}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let out = args.out.clone().unwrap_or_else(|| workspace.root.join("dist"));
    let mut files: Vec<Item> = Vec::new();
    for path in built {
        let name = path
            .file_name()
            .ok_or("a program without a name")?
            .to_string_lossy()
            .into_owned();
        files.push(Item {
            name,
            content: read(&path)?,
            program: true,
        });
    }
    for name in ["LICENSE", "README.md"] {
        files.push(Item {
            name: name.into(),
            content: read(&workspace.root.join(name))?,
            program: false,
        });
    }
    files.push(Item {
        name: "THIRD-PARTY.txt".into(),
        content: notices.text.into_bytes(),
        program: false,
    });
    let build = format!(
        "RuSzyna {version}\ncommit: {}\nhost: {host}\nrustc: {}\n",
        commit(workspace),
        workspace::rustc_field(&rustc, "release").unwrap_or("unknown")
    );
    files.push(Item {
        name: "BUILD.txt".into(),
        content: build.into_bytes(),
        program: false,
    });

    let packed = pack(&out, &name, &files)?;
    println!("\nfolder  {}", packed.folder.display());
    println!(
        "zip     {} ({:.1} MB)",
        packed.zip.display(),
        packed.size as f64 / 1e6
    );
    println!("sha256  {}", packed.sha256);
    println!(
        "{} programs, licences of {} libraries",
        programs.len(),
        notices.crates
    );
    Ok(true)
}

/// Builds the crates and says where the programs are, as cargo tells it: the folder depends on settings.
fn build(workspace: &Workspace, programs: &[&Package], host: &str, locked: bool) -> Result<Vec<PathBuf>> {
    let mut command = workspace.cargo();
    command.args([
        "build",
        "--release",
        "--bins",
        "--message-format=json-render-diagnostics",
    ]);
    let flags = rustflags(host, &workspace.root, cargo_home().as_deref());
    command
        .arg("--config")
        .arg(format!("target.{host}.rustflags={flags}"));
    // they would take the place of ours, and the package should not depend on who builds it
    command
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
    if locked {
        command.arg("--locked");
    }
    for package in programs {
        command.args(["-p", &package.name]);
    }
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    let mut built = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines() {
            let line = line.map_err(|e| format!("cannot read from cargo: {e}"))?;
            built.extend(program_of(&line));
        }
    }
    let status = child.wait().map_err(|e| format!("cargo: {e}"))?;
    if !status.success() {
        return Err("the build failed, see above".into());
    }
    built.sort();
    if built.is_empty() {
        Err("cargo built no programs".into())
    } else {
        Ok(built)
    }
}

/// Options for the compiler, as a list in TOML.
fn rustflags(host: &str, root: &Path, cargo_home: Option<&Path>) -> toml::Value {
    // messages of panics hold the paths of the sources, and those often hold the name of whoever builds
    let mut flags = vec![format!("--remap-path-prefix={}=ruszyna", root.display())];
    if let Some(home) = cargo_home {
        flags.push(format!("--remap-path-prefix={}=cargo", home.display()));
    }
    if host.ends_with("-msvc") {
        // else a player needs the Visual C++ runtime, which a fresh Windows does not have
        flags.push("-Ctarget-feature=+crt-static".into());
    }
    flags.into()
}

/// Where cargo keeps the sources of the libraries.
fn cargo_home() -> Option<PathBuf> {
    std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".cargo")))
}

/// The program a line of cargo is about, if it is about one.
fn program_of(line: &str) -> Option<PathBuf> {
    serde_json::from_str::<Message>(line).ok()?.executable
}

/// The commit the build is made from, for reports of faults. A build from a zip of the sources has none.
fn commit(workspace: &Workspace) -> String {
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        workspace::output_of(command.arg("-C").arg(&workspace.root).args(args))
            .ok()
            .flatten()
    };
    let Some(commit) = git(&["rev-parse", "HEAD"]) else {
        return "unknown".into();
    };
    // `--no-optional-locks`: only looking, somebody may be working with git right now
    let clean = git(&["--no-optional-locks", "status", "--porcelain"]).is_some_and(|s| s.trim().is_empty());
    format!("{}{}", commit.trim(), if clean { "" } else { ", with changes" })
}

/// A file of the package.
struct Item {
    name: String,
    content: Vec<u8>,
    program: bool,
}

struct Packed {
    folder: PathBuf,
    zip: PathBuf,
    sha256: String,
    size: u64,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes `<out>/<name>/`, `<out>/<name>.zip` and `<out>/<name>.zip.sha256`, in place of those of an earlier run.
fn pack(out: &Path, name: &str, files: &[Item]) -> Result<Packed> {
    let folder = out.join(name);
    let fault = |path: &Path| {
        let path = path.display().to_string();
        move |e: std::io::Error| format!("{path}: {e}")
    };
    if folder.exists() {
        fs::remove_dir_all(&folder).map_err(fault(&folder))?;
    }
    fs::create_dir_all(&folder).map_err(fault(&folder))?;
    for item in files {
        let path = folder.join(&item.name);
        fs::write(&path, &item.content).map_err(fault(&path))?;
        #[cfg(unix)]
        if item.program {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(fault(&path))?;
        }
    }

    let zip = out.join(format!("{name}.zip"));
    let file = fs::File::create(&zip).map_err(fault(&zip))?;
    let mut writer = zip::ZipWriter::new(file);
    let zip_fault = |e: zip::result::ZipError| format!("{}: {e}", zip.display());
    for item in files {
        // no times: the same files give the same zip
        let mode = if item.program { 0o755 } else { 0o644 };
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default())
            // on Windows the library would leave out which files are programs
            .system(zip::System::Unix)
            .unix_permissions(mode);
        writer
            .start_file(format!("{name}/{}", item.name), options)
            .map_err(zip_fault)?;
        writer.write_all(&item.content).map_err(fault(&zip))?;
    }
    writer.finish().map_err(zip_fault)?;

    let sha256 = sha256_of(&zip)?;
    // the form `sha256sum -c` reads
    let sum = out.join(format!("{name}.zip.sha256"));
    fs::write(&sum, format!("{sha256}  {name}.zip\n")).map_err(fault(&sum))?;
    let size = fs::metadata(&zip).map_err(fault(&zip))?.len();
    Ok(Packed {
        folder,
        zip,
        sha256,
        size,
    })
}

fn sha256_of(path: &Path) -> Result<String> {
    let fault = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = fs::File::open(path).map_err(fault)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let count = file.read(&mut buffer).map_err(fault)?;
        if count == 0 {
            return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect());
        }
        hash.update(&buffer[..count]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<Item> {
        vec![
            Item {
                name: "game.exe".into(),
                content: vec![7; 5000],
                program: true,
            },
            Item {
                name: "LICENSE".into(),
                content: b"words".to_vec(),
                program: false,
            },
        ]
    }

    #[test]
    fn sha256_of_a_known_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        fs::write(&path, "abc").unwrap();
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_of(&path).unwrap(), expected);
    }

    #[test]
    fn a_package_holds_the_files_and_its_sum() {
        let dir = tempfile::tempdir().unwrap();
        let packed = pack(dir.path(), "game-1", &items()).unwrap();
        assert_eq!(read(&packed.folder.join("LICENSE")).unwrap(), b"words");
        let sum = fs::read_to_string(dir.path().join("game-1.zip.sha256")).unwrap();
        assert_eq!(sum, format!("{}  game-1.zip\n", packed.sha256));

        let mut archive = zip::ZipArchive::new(fs::File::open(&packed.zip).unwrap()).unwrap();
        assert_eq!(archive.len(), 2);
        let mut game = archive.by_name("game-1/game.exe").unwrap();
        assert_eq!(game.unix_mode().map(|m| m & 0o777), Some(0o755));
        let mut content = Vec::new();
        game.read_to_end(&mut content).unwrap();
        assert_eq!(content, vec![7; 5000]);
    }

    #[test]
    fn a_second_run_gives_the_same_zip_and_leaves_no_old_files() {
        let dir = tempfile::tempdir().unwrap();
        let first = pack(dir.path(), "game-1", &items()).unwrap();
        fs::write(first.folder.join("old.dll"), "").unwrap();
        let second = pack(dir.path(), "game-1", &items()).unwrap();
        assert_eq!(first.sha256, second.sha256);
        assert!(!second.folder.join("old.dll").exists());
    }

    #[test]
    fn options_of_the_compiler() {
        let (root, home) = (Path::new("C:\\src"), Path::new("C:\\Users\\Jan Łoś\\.cargo"));
        let config = |host: &str| -> toml::Table {
            format!("f = {}", rustflags(host, root, Some(home)))
                .parse()
                .unwrap()
        };
        let gnu = config("x86_64-pc-windows-gnu");
        let gnu = gnu["f"].as_array().unwrap();
        assert_eq!(gnu.len(), 2);
        assert_eq!(
            gnu[1].as_str(),
            Some("--remap-path-prefix=C:\\Users\\Jan Łoś\\.cargo=cargo")
        );
        let msvc = config("x86_64-pc-windows-msvc");
        assert_eq!(msvc["f"][2].as_str(), Some("-Ctarget-feature=+crt-static"));
    }

    #[test]
    fn programs_in_the_messages_of_cargo() {
        let program = r#"{"reason":"compiler-artifact","executable":"/t/release/rsz-app","fresh":true}"#;
        assert_eq!(program_of(program), Some(PathBuf::from("/t/release/rsz-app")));
        let library = r#"{"reason":"compiler-artifact","executable":null}"#;
        for line in [
            library,
            r#"{"reason":"build-finished","success":true}"#,
            "warning: words",
            "",
        ] {
            assert_eq!(program_of(line), None, "{line}");
        }
    }
}
