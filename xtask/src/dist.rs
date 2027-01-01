// SPDX-License-Identifier: MPL-2.0
//! `dist`: what a player downloads.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::macos::{self, NotarizeAuth, SignOptions};
use crate::notices;
use crate::package::{self, About, Item, read};
use crate::workspace::{self, Metadata, Package, Result, Workspace};

#[derive(clap::Args)]
pub struct Args {
    /// Where to put the folder and the zip [default: dist].
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// Where cargo builds, in place of `target` and `launcher/target`. The two get folders of their own in it.
    #[arg(long, value_name = "DIR")]
    target_dir: Option<PathBuf>,
    /// Leave the launcher out, which takes longest to build. For a server.
    #[arg(long)]
    without_launcher: bool,
    /// Fail when a Cargo.lock would have to change, as CI does.
    #[arg(long)]
    locked: bool,
    /// On macOS, sign `RuSzyna.app` (and `.dmg` with `--dmg`): `-` for ad-hoc, or a Developer ID Application identity.
    #[arg(long, value_name = "IDENTITY")]
    sign: Option<String>,
    /// On macOS, entitlements plist for hardened runtime signing [default: tools/package/macos/entitlements.plist].
    #[arg(long, value_name = "FILE")]
    entitlements: Option<PathBuf>,
    /// On macOS, create `<out>/<name>.dmg` and its `.sha256` from the bundle.
    #[arg(long)]
    dmg: bool,
    /// On macOS, submit to `xcrun notarytool` with this keychain profile and staple the ticket.
    #[arg(long, value_name = "PROFILE", conflicts_with = "notarize_env")]
    notarize_profile: Option<String>,
    /// On macOS, submit to `xcrun notarytool` with APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD from the environment.
    #[arg(long, conflicts_with = "notarize_profile")]
    notarize_env: bool,
    /// On Windows, the OpenXR loader of Khronos, which goes beside the game for players with a headset. Nothing is downloaded.
    #[arg(long, value_name = "openxr_loader.dll")]
    openxr_loader: Option<PathBuf>,
}

/// The programs of a package: the key in the readme for players, the crate, the program. The first is of the workspace of the launcher.
const PROGRAMS: [(&str, &str, &str); 6] = [
    ("launcher", "rsz-launcher", "ruszyna-launcher"),
    ("game", "rsz-app", "ruszyna-game"),
    ("cli", "rsz-launcher-core", "ruszyna"),
    ("server", "rsz-server", "rsz-server"),
    ("pyhost", "rsz-pyhost", "rsz-pyhost"),
    ("check", "rsz-check", "rsz-check"),
];

/// Those which are no matter for a terminal. Windows would open an empty one beside each, and whoever closes it ends the program.
const WINDOWED: [&str; 3] = ["ruszyna-launcher", "ruszyna-game", "rsz-pyhost"];

/// The list of the recordings the game carries.
const SOUNDS: &str = "crates/rsz-app/assets/sounds/SOURCES.md";
/// Texts which belong to files that go into the programs or beside them, by the name they get and where they are.
const LICENCES: [(&str, &str); 6] = [
    (
        "Instrument Sans, the letters of the game and the launcher",
        "launcher/assets/fonts/InstrumentSans-LICENSE.txt",
    ),
    (
        "Sofia Sans, the letters of the game for other alphabets",
        "crates/rsz-app/assets/fonts/SofiaSans-LICENSE.txt",
    ),
    (
        "The recordings of steps, cloth and other small sounds in the game: whose they are",
        SOUNDS,
    ),
    (
        "The licence of these recordings, CC0 1.0",
        "crates/rsz-app/assets/sounds/LICENSE",
    ),
    (
        "The shaders of GPUI, in the launcher for Windows",
        "launcher/shaders/LICENSE-APACHE",
    ),
    (
        "TweetNaCl.js, in the page the game gives to a phone",
        "crates/rsz-app/src/phone/nacl-LICENSE.txt",
    ),
];

/// The loader of OpenXR, by the name the game looks for it beside itself on Windows.
const OPENXR: &str = "openxr_loader.dll";
/// Its licence, which goes with it alone.
const OPENXR_LICENCE: (&str, &str) = (
    "The OpenXR loader of Khronos, beside the game for Windows",
    "tools/package/windows/openxr_loader-LICENSE.txt",
);

/// What the game and the launcher tell Discord with: they look for it beside them.
const DISCORD: &str = "content/discord.toml";

/// A line of what cargo prints with `--message-format=json`.
#[derive(Deserialize)]
struct Message {
    executable: Option<PathBuf>,
}

/// The command.
pub fn run(workspace: &Workspace, args: &Args) -> Result<bool> {
    let macos_post = macos_post_options(workspace, args)?;
    // looked at before anything is built, which takes long
    let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
    let openxr = openxr_loader(args.openxr_loader.as_deref(), system, processor)?;
    let engine = workspace.metadata(true)?;
    let window = if args.without_launcher {
        None
    } else {
        let window = workspace.launcher()?;
        let metadata = window.metadata(true)?;
        Some((window, metadata))
    };
    let rustc = workspace::rustc_version(&workspace.root)?;
    let host = workspace::rustc_field(&rustc, "host").ok_or("rustc does not say its host")?;
    let version = &engine.member("rsz-app")?.version;
    let commit = commit(workspace);

    let ours = PROGRAMS[1..].iter().map(|(_, name, _)| engine.member(name));
    let ours = ours.collect::<Result<Vec<_>>>()?;
    let mut built = build(workspace, &ours, host, args, "engine")?;
    let mut sources: Vec<(&Metadata, Vec<&Package>)> = vec![(&engine, ours)];
    if let Some((window, metadata)) = &window {
        let launcher = vec![metadata.member(PROGRAMS[0].1)?];
        built.extend(build(window, &launcher, host, args, "launcher")?);
        sources.push((metadata, launcher));
    }

    let mut files = Vec::new();
    for (_, _, name) in &PROGRAMS[usize::from(args.without_launcher)..] {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let of_name = |path: &&PathBuf| path.file_name().is_some_and(|own| *own == *name);
        let path = built
            .iter()
            .find(of_name)
            .ok_or_else(|| format!("cargo built no {name}"))?;
        let content = read(path)?;
        let is_windowed = WINDOWED.contains(&name.trim_end_matches(std::env::consts::EXE_SUFFIX));
        if is_windowed && opens_terminal(&content) == Some(true) {
            return Err(format!("{name} opens a terminal: it is no program for windows"));
        }
        files.push(Item {
            content,
            name,
            program: true,
        });
    }
    let programs: Vec<(String, usize)> = files
        .iter()
        .map(|item| (item.name.clone(), item.content.len()))
        .collect();
    files.push(Item::file(DISCORD, &workspace.root.join(DISCORD))?);

    let mut notices = notices::collect(&sources)?;
    for name in &notices.without_text {
        println!("note: the sources of {name} hold no licence text, only its name goes into THIRD-PARTY.txt");
    }
    notices.add_files(&workspace.root, &LICENCES)?;
    if let Some(loader) = openxr {
        notices.add_files(&workspace.root, &[OPENXR_LICENCE])?;
        files.push(loader);
    } else if cfg!(windows) {
        println!(
            "note: this release has no {OPENXR}: a headset works only where a runtime installed it (--openxr-loader)"
        );
    }
    let taken_over = notices.add_taken_over(&workspace.root.join("crates"))?;
    files.push(Item::file("LICENSE", &workspace.root.join("LICENSE"))?);
    files.push(Item::text("THIRD-PARTY.txt", notices.text));
    let release = workspace::rustc_field(&rustc, "release").unwrap_or("unknown");
    let build = format!("RuSzyna {version}\ncommit: {commit}\nhost: {host}\nrustc: {release}\n");
    files.push(Item::text("BUILD.txt", build));
    let players = workspace.root.join("tools/package/players");
    for name in ["CZYTAJ.txt", "README.txt"] {
        let text = String::from_utf8_lossy(&read(&players.join(name))?).into_owned();
        files.push(Item::text(name, for_players(&text, version)));
    }
    if cfg!(target_os = "linux") {
        let linux = workspace.root.join("tools/package/linux");
        let mut script = Item::file("install.sh", &linux.join("install.sh"))?;
        script.program = true;
        files.push(script);
        files.push(Item::file(
            "ruszyna.svg",
            &workspace.root.join("launcher/assets/pictures/logo.svg"),
        )?);
    }
    if cfg!(target_os = "macos") && !args.without_launcher {
        let plist = read(&workspace.root.join("tools/package/macos/Info.plist"))?;
        let plist = macos::render_plist(&String::from_utf8_lossy(&plist), version)?;
        let icon = read(&workspace.root.join("launcher/assets/icon.icns"))?;
        macos::validate_icns(&icon)?;
        files = macos::bundle(files, plist, icon);
    }

    let kind = if args.without_launcher {
        "ruszyna-server"
    } else {
        "ruszyna"
    };
    let name = format!("{kind}-{version}-{system}-{processor}");
    let out = args.out.clone().unwrap_or_else(|| workspace.root.join("dist"));
    let count = files.len();
    let about = About {
        version,
        commit: &commit,
    };
    let packed = package::pack(&out, &name, files, &about)?;
    let dmg = if let Some(post) = &macos_post {
        macos::finish_macos(
            &packed.folder,
            &packed.zip,
            post.sign.as_ref(),
            post.dmg,
            post.notarize.as_ref(),
        )?
    } else {
        None
    };
    let mega = |bytes: u64| bytes as f64 / 1e6;
    println!(
        "\nfolder  {} ({:.1} MB, {count} files)",
        packed.folder.display(),
        mega(packed.unpacked)
    );
    println!("zip     {} ({:.1} MB)", packed.zip.display(), mega(packed.size));
    println!("sha256  {}", packed.sha256);
    if let Some((dmg_path, dmg_sha256)) = dmg {
        let dmg_size = std::fs::metadata(&dmg_path).map(|m| m.len()).unwrap_or(0);
        println!("dmg     {} ({:.1} MB)", dmg_path.display(), mega(dmg_size));
        println!("sha256  {dmg_sha256}");
    }
    for (name, bytes) in &programs {
        println!("        {name:<22} {:>7.1} MB", mega(*bytes as u64));
    }
    println!(
        "{} programs, licences of {} libraries and of {taken_over} files with code of others",
        programs.len(),
        notices.crates
    );
    Ok(true)
}

/// The OpenXR loader as a file of the package, if one was given. What a headset needs is a library for the programs of the package: with any
/// other file the game would only say that there is no OpenXR.
fn openxr_loader(path: Option<&Path>, system: &str, processor: &str) -> Result<Option<Item>> {
    let Some(path) = path else { return Ok(None) };
    if system != "windows" {
        return Err(format!(
            "--openxr-loader is for a package for Windows: on {system} the package of the system brings the loader"
        ));
    }
    let item = Item::file(OPENXR, path)?;
    let wrong = |what: &str| Err(format!("{}: {what}", path.display()));
    if !is_library(&item.content, processor) {
        return wrong(&format!(
            "this is no 64-bit DLL for {processor}, so it can't be the OpenXR loader"
        ));
    }
    // the one function each loader has to give
    let entry = b"xrGetInstanceProcAddr";
    if !item.content.windows(entry.len()).any(|part| part == entry) {
        return wrong("this DLL has no xrGetInstanceProcAddr, so it isn't the OpenXR loader");
    }
    Ok(Some(item))
}

/// Whether these are the bytes of a 64-bit library of Windows for this processor.
fn is_library(file: &[u8], processor: &str) -> bool {
    let machine = match processor {
        "x86_64" => 0x8664,
        "aarch64" => 0xaa64,
        _ => return false,
    };
    let place = file
        .get(0x3c..)
        .and_then(|rest| rest.first_chunk())
        .map(|bytes| u32::from_le_bytes(*bytes) as usize);
    let Some(head) = place.and_then(|place| file.get(place..)) else {
        return false;
    };
    let number = |at: usize| Some(u16::from_le_bytes(*head.get(at..)?.first_chunk()?));
    let is_dll = number(4 + 18).is_some_and(|flags| flags & 0x2000 != 0);
    // the optional header of a 64-bit file begins with 0x20b
    file.starts_with(b"MZ")
        && head.starts_with(b"PE\0\0")
        && number(4) == Some(machine)
        && is_dll
        && number(24) == Some(0x20b)
}

/// Fills the names of the programs and the version into the readme for players. Notepad has read plain line ends only since 2018, so
/// Windows gets its own, and a mark that the text is UTF-8.
fn for_players(text: &str, version: &str) -> String {
    let mut text = text.replace("{version}", version);
    for (key, _, program) in PROGRAMS {
        text = text.replace(
            &format!("{{{key}}}"),
            &format!("{program}{}", std::env::consts::EXE_SUFFIX),
        );
    }
    if cfg!(windows) {
        format!("\u{feff}{}", text.replace("\r\n", "\n").replace('\n', "\r\n"))
    } else {
        text
    }
}

struct MacosPostOptions {
    sign: Option<SignOptions>,
    dmg: bool,
    notarize: Option<NotarizeAuth>,
}

/// Validates macOS signing, DMG and notarisation options before starting a release build.
fn macos_post_options(workspace: &Workspace, args: &Args) -> Result<Option<MacosPostOptions>> {
    let notarize = if let Some(profile) = &args.notarize_profile {
        Some(NotarizeAuth::KeychainProfile(profile.clone()))
    } else if args.notarize_env {
        Some(NotarizeAuth::EnvCredentials)
    } else {
        None
    };
    let wants_post = args.sign.is_some() || args.entitlements.is_some() || args.dmg || notarize.is_some();
    if !wants_post {
        return Ok(None);
    }
    if !cfg!(target_os = "macos") {
        return Err("macOS options (--sign, --entitlements, --dmg, --notarize-*) only work on macOS".into());
    }
    if args.without_launcher {
        return Err("macOS bundle signing and DMG packaging cannot be used with --without-launcher".into());
    }
    let entitlements = args
        .entitlements
        .clone()
        .unwrap_or_else(|| workspace.root.join("tools/package/macos/entitlements.plist"));
    let sign = match (&args.sign, args.dmg, &notarize) {
        (Some(identity), _, _) => Some(SignOptions {
            identity: identity.clone(),
            entitlements,
        }),
        (None, true, None) => Some(SignOptions {
            identity: "-".to_owned(),
            entitlements,
        }),
        (None, _, Some(_)) => {
            return Err("notarisation requires --sign <Developer ID Application identity>".into());
        }
        (None, false, None) => None,
    };
    if let (Some(sign), Some(_)) = (&sign, &notarize)
        && sign.is_ad_hoc()
    {
        return Err("notarisation requires a Developer ID signing identity, not ad-hoc '-'".into());
    }
    Ok(Some(MacosPostOptions {
        sign,
        dmg: args.dmg,
        notarize,
    }))
}

/// Builds the crates and says where the programs are, as cargo tells it: the folder depends on settings.
fn build(
    workspace: &Workspace,
    programs: &[&Package],
    host: &str,
    args: &Args,
    kind: &str,
) -> Result<Vec<PathBuf>> {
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
    if kind == "engine" {
        // the lines of the sources are for developers, and take more room than the programs. The names of functions stay, for reports.
        // The launcher has a profile of its own which leaves both out
        command.args(["--config", "profile.release.strip=\"debuginfo\""]);
        command.args(["--config", "profile.release.debug=false"]);
    }
    // they would take the place of ours, and the package should not depend on who builds it
    command
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
    if args.locked {
        command.arg("--locked");
    }
    if let Some(target) = &args.target_dir {
        let target = std::path::absolute(target).map_err(|e| format!("{}: {e}", target.display()))?;
        command.arg("--target-dir").arg(target.join(kind));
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
    if host.contains("-windows-") {
        // else a player needs the Visual C++ runtime or the libraries of GCC, which a fresh Windows does not have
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
/// Whether Windows opens a terminal for this program. Nothing for programs of other systems.
fn opens_terminal(program: &[u8]) -> Option<bool> {
    let number = |at: usize| Some(u16::from_le_bytes(*program.get(at..)?.first_chunk()?));
    let head = usize::from(number(0x3c)?);
    if !program.starts_with(b"MZ") || program.get(head..)?.first_chunk() != Some(b"PE\0\0") {
        return None;
    }
    // the subsystem: 2 is a program with windows, 3 one for the terminal
    Some(number(head + 24 + 68)? == 3)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn options_of_the_compiler() {
        let (root, home) = (Path::new("C:\\src"), Path::new("C:\\Users\\Jan Łoś\\.cargo"));
        let config = |host: &str| -> toml::Table {
            format!("f = {}", rustflags(host, root, Some(home)))
                .parse()
                .unwrap()
        };
        let linux = config("x86_64-unknown-linux-gnu");
        let linux = linux["f"].as_array().unwrap();
        assert_eq!(linux.len(), 2);
        assert_eq!(
            linux[1].as_str(),
            Some("--remap-path-prefix=C:\\Users\\Jan Łoś\\.cargo=cargo")
        );
        for host in ["x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"] {
            assert_eq!(
                config(host)["f"][2].as_str(),
                Some("-Ctarget-feature=+crt-static")
            );
        }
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

    #[test]
    fn the_readme_for_players_is_filled_in() {
        for name in ["CZYTAJ.txt", "README.txt"] {
            let text = std::fs::read_to_string(root().join("tools/package/players").join(name)).unwrap();
            for (key, ..) in PROGRAMS {
                assert!(
                    text.contains(&format!("{{{key}}}")),
                    "{name} doesn't tell of {key}"
                );
            }
            let text = for_players(&text, "9.8.7");
            assert!(
                text.contains("RuSzyna 9.8.7") && !text.contains(['{', '}']),
                "{name}"
            );
        }
    }

    #[test]
    fn who_opens_a_terminal_is_known() {
        let program = |subsystem: u8| {
            let mut bytes = vec![0; 0x80 + 24 + 70];
            bytes[..2].copy_from_slice(b"MZ");
            bytes[0x3c] = 0x80;
            bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
            bytes[0x80 + 24 + 68] = subsystem;
            bytes
        };
        assert_eq!(opens_terminal(&program(3)), Some(true));
        assert_eq!(opens_terminal(&program(2)), Some(false));
        assert_eq!(opens_terminal(&program(2)[..0x90]), None);
        assert_eq!(opens_terminal(b"\x7fELF"), None);
        // this very test is one for the terminal
        #[cfg(windows)]
        assert_eq!(
            opens_terminal(&std::fs::read(std::env::current_exe().unwrap()).unwrap()),
            Some(true)
        );
        for name in WINDOWED {
            assert!(PROGRAMS.iter().any(|(_, _, program)| *program == name), "{name}");
        }
    }

    /// The bytes of a library, with this for the processor, the flags and the kind of its optional header.
    fn library(machine: u16, flags: u16, kind: u16) -> Vec<u8> {
        let mut bytes = vec![0; 0x80 + 24 + 70];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c] = 0x80;
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        for (at, number) in [(4, machine), (22, flags), (24, kind)] {
            bytes[0x80 + at..][..2].copy_from_slice(&number.to_le_bytes());
        }
        bytes.extend_from_slice(b"\0xrGetInstanceProcAddr\0");
        bytes
    }

    #[test]
    fn the_openxr_loader_lies_beside_the_game_with_its_licence() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("downloaded.dll");
        std::fs::write(&path, library(0x8664, 0x2022, 0x20b)).unwrap();
        let item = openxr_loader(Some(&path), "windows", "x86_64").unwrap().unwrap();
        assert_eq!(item.name, "openxr_loader.dll");
        assert_eq!(item.content, std::fs::read(&path).unwrap());
        // the game looks for it by this name
        let backend = root().join("crates/rsz-xr/src/openxr_backend.rs");
        let backend = std::fs::read_to_string(backend).unwrap();
        assert!(backend.contains(&format!("\"{}\"", item.name)));
        let text = std::fs::read_to_string(root().join(OPENXR_LICENCE.1)).unwrap();
        for words in ["Khronos Group", "Apache License", "END OF TERMS", "JsonCpp"] {
            assert!(text.contains(words), "{words}");
        }
        // a release without it is one as well
        assert!(openxr_loader(None, "windows", "x86_64").unwrap().is_none());
    }

    #[test]
    fn what_is_no_openxr_loader_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("openxr_loader.dll");
        let mut other = library(0x8664, 0x2022, 0x20b);
        other.truncate(0x80 + 24 + 70);
        let mut far = library(0x8664, 0x2022, 0x20b);
        far[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        for (name, bytes, word) in [
            ("32 bits", library(0x014c, 0x2102, 0x10b), "64-bit"),
            ("another processor", library(0xaa64, 0x2022, 0x20b), "64-bit"),
            ("a program", library(0x8664, 0x0022, 0x20b), "64-bit"),
            ("another library", other, "xrGetInstanceProcAddr"),
            ("a head which isn't there", far, "64-bit"),
            ("a page of an error", b"<html>404</html>".to_vec(), "64-bit"),
            ("nothing", Vec::new(), "64-bit"),
        ] {
            std::fs::write(&path, bytes).unwrap();
            let why = openxr_loader(Some(&path), "windows", "x86_64").err();
            let why = why.unwrap_or_else(|| panic!("{name} is taken"));
            assert!(
                why.contains(word) && why.contains("openxr_loader.dll"),
                "{name}: {why}"
            );
        }
        std::fs::write(&path, library(0x8664, 0x2022, 0x20b)).unwrap();
        for system in ["linux", "macos"] {
            assert!(openxr_loader(Some(&path), system, "x86_64").is_err(), "{system}");
        }
        assert!(openxr_loader(Some(&folder.path().join("none.dll")), "windows", "x86_64").is_err());
    }

    #[test]
    fn the_programs_and_the_licences_are_where_they_are_looked_for() {
        for (name, path) in LICENCES.into_iter().chain([OPENXR_LICENCE]) {
            assert!(root().join(path).is_file(), "{name}: {path}");
        }
        for (_, name, program) in PROGRAMS {
            let folder = match name {
                "rsz-launcher" => root().join("launcher"),
                _ => root().join("crates").join(name),
            };
            let manifest = std::fs::read_to_string(folder.join("Cargo.toml")).unwrap();
            assert!(
                manifest.contains(&format!("name = \"{program}\"")),
                "{name} builds no {program}"
            );
        }
        // and so may recordings: each belongs to a set the list tells of, with its address and its licence
        let sounds = std::fs::read_to_string(root().join(SOUNDS)).unwrap();
        let mut count = 0;
        for entry in std::fs::read_dir(root().join(SOUNDS).parent().unwrap()).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if let Some((set, _)) = name.strip_suffix(".opus").and_then(|own| own.rsplit_once('_')) {
                let row = sounds.lines().find(|line| line.contains(&format!("| `{set}`")));
                let row = row.unwrap_or_else(|| panic!("{name} has no licence"));
                assert!(row.contains("https://") && row.contains("CC0 1.0"), "{row}");
                count += 1;
            }
        }
        assert!(count > 100, "{count}");
        // letters may only be given on with their licence
        for fonts in ["launcher/assets/fonts", "crates/rsz-app/assets/fonts"] {
            for entry in std::fs::read_dir(root().join(fonts)).unwrap() {
                let name = entry.unwrap().file_name().into_string().unwrap();
                // InstrumentSansDisplay is a cut of InstrumentSans and under its licence
                let known = |(_, path): &(&str, &str)| {
                    let family = path
                        .rsplit('/')
                        .next()
                        .and_then(|file| file.strip_suffix("-LICENSE.txt"));
                    family.is_some_and(|family| name.starts_with(family))
                };
                assert!(LICENCES.iter().any(known), "{fonts}/{name} has no licence");
            }
        }
    }

    /// The game looks for it in its own folder. Without it the screens of cabs which are drawn by Python stay dark.
    #[test]
    fn the_host_of_python_lies_beside_the_game() {
        let programs = ["ruszyna-game", "rsz-pyhost"].map(|program| {
            assert!(
                PROGRAMS.iter().any(|(.., name)| *name == program),
                "{program} isn't packed"
            );
            let mut item = Item::text(program, "x");
            item.program = true;
            item
        });
        let folder = |item: &Item| Path::new(&item.name).parent().unwrap().to_path_buf();
        assert_eq!(folder(&programs[0]), folder(&programs[1]));
        // on macOS as well, where the programs move into the bundle
        let bundled = macos::bundle(programs.into(), String::new(), Vec::new());
        assert!(bundled[0].name.ends_with("/ruszyna-game") && bundled[1].name.ends_with("/rsz-pyhost"));
        assert_eq!(folder(&bundled[0]), folder(&bundled[1]));
    }

    /// Discord opens a game by a scheme with the number of its application, which macOS reads from the bundle.
    #[test]
    fn the_bundle_opens_for_our_application_at_discord() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
        let text = read(DISCORD);
        let number = text
            .lines()
            .find_map(|line| line.strip_prefix("application = \""))
            .and_then(|rest| rest.split('"').next())
            .unwrap();
        assert!(
            read("tools/package/macos/Info.plist").contains(&format!("<string>discord-{number}</string>"))
        );
    }

    #[test]
    fn a_bundle_for_macos() {
        let mut game = Item::text("ruszyna-game", "x");
        game.program = true;
        let files = vec![
            game,
            Item::text("content/a.toml", "a"),
            Item::text("LICENSE", "l"),
        ];
        let names: Vec<_> = macos::bundle(files, "plist".into(), vec![1])
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(
            names,
            [
                "RuSzyna.app/Contents/MacOS/ruszyna-game",
                "RuSzyna.app/Contents/content/a.toml",
                "LICENSE",
                "RuSzyna.app/Contents/Info.plist",
                "RuSzyna.app/Contents/PkgInfo",
                "RuSzyna.app/Contents/Resources/RuSzyna.icns",
            ]
        );
    }
}
