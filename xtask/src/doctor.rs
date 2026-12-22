// SPDX-License-Identifier: MPL-2.0
//! `doctor`: is everything here to build, and how to install what is not.
//!
//! That this program runs already proves that Rust and a linker work, since it was built a moment ago.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::workspace::{self, Result, Workspace, output_of, rustc_field};

/// Below this a build is bound to stop in the middle.
const DISK_NEEDED: u64 = 5 << 30;
/// Enough for the debug and the release build of everything. An estimate, not a measurement.
const DISK_GOOD: u64 = 15 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Good,
    /// Not needed to build.
    Note,
    Missing,
}

/// One thing that was looked at.
#[derive(Debug)]
struct Finding {
    what: &'static str,
    state: State,
    detail: String,
    /// What to do, when it is not good.
    fix: String,
}

impl Finding {
    fn good(what: &'static str, detail: impl Into<String>) -> Self {
        Self {
            what,
            state: State::Good,
            detail: detail.into(),
            fix: String::new(),
        }
    }

    fn missing(what: &'static str, detail: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            what,
            state: State::Missing,
            detail: detail.into(),
            fix: fix.into(),
        }
    }

    fn note(what: &'static str, detail: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            what,
            state: State::Note,
            detail: detail.into(),
            fix: fix.into(),
        }
    }
}

/// The command.
pub fn run(workspace: &Workspace) -> Result<bool> {
    let metadata = workspace.metadata(false)?;
    let version = workspace::rustc_version(&workspace.root)?;
    let host = rustc_field(&version, "host").unwrap_or("unknown");
    println!("system: {host}\n");

    let mut findings = vec![toolchain(&workspace.root, &version)];
    findings.extend(components(workspace));
    findings.push(if host.ends_with("-msvc") {
        visual_studio()
    } else {
        c_compiler(&metadata.target_directory.join("xtask-doctor"))
    });
    if cfg!(target_os = "linux") {
        findings.extend(linux_libraries(
            &fs::read_to_string("/etc/os-release").unwrap_or_default(),
        ));
    }
    findings.push(disk(free_space(&metadata.target_directory)));
    findings.push(installation(
        std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from).as_deref(),
    ));

    print!("{}", report(&findings));
    Ok(findings.iter().all(|f| f.state != State::Missing))
}

fn report(findings: &[Finding]) -> String {
    let mut text = String::new();
    for f in findings {
        let state = match f.state {
            State::Good => "ok     ",
            State::Note => "note   ",
            State::Missing => "MISSING",
        };
        text.push_str(&format!("{state}  {:<14} {}\n", f.what, f.detail));
        for line in f.fix.lines() {
            text.push_str(&format!("{:26}{line}\n", ""));
        }
    }
    let missing = findings.iter().filter(|f| f.state == State::Missing).count();
    text.push_str(&match missing {
        0 => "\nEverything needed to build is here. Next: cargo run\n".to_owned(),
        n => format!(
            "\nMissing: {n}. Install it as said above, open a new terminal and run the doctor again.\n"
        ),
    });
    text
}

/// The version rust-toolchain.toml asks for.
fn wanted_channel(toolchain_file: &str) -> Option<String> {
    let file: toml::Table = toolchain_file.parse().ok()?;
    Some(file.get("toolchain")?.get("channel")?.as_str()?.to_owned())
}

fn toolchain(root: &Path, version: &str) -> Finding {
    const WHAT: &str = "Rust";
    let release = rustc_field(version, "release").unwrap_or("unknown");
    let file = fs::read_to_string(root.join("rust-toolchain.toml")).unwrap_or_default();
    match wanted_channel(&file) {
        Some(wanted) if wanted != release => Finding::missing(
            WHAT,
            format!("{release}, but the project is built with {wanted}"),
            format!(
                "rustup (https://rustup.rs) picks the version by itself; or: rustup toolchain install {wanted}"
            ),
        ),
        _ => Finding::good(WHAT, release),
    }
}

fn components(workspace: &Workspace) -> Vec<Finding> {
    [("clippy", "clippy"), ("rustfmt", "fmt")]
        .into_iter()
        .map(
            |(what, command)| match output_of(workspace.cargo().args([command, "--version"])) {
                Ok(Some(text)) => Finding::good(what, text.trim()),
                _ => Finding::missing(what, "not installed", format!("rustup component add {what}")),
            },
        )
        .collect()
}

/// Compiles two lines of C: a compiler that is there but does not work is a common fault.
fn c_compiler(scratch: &Path) -> Finding {
    const WHAT: &str = "C compiler";
    let fix = if cfg!(windows) {
        "winget install BrechtSanders.WinLibs.POSIX.UCRT".to_owned()
    } else if cfg!(target_os = "macos") {
        "xcode-select --install".to_owned()
    } else {
        let family = Family::of(&fs::read_to_string("/etc/os-release").unwrap_or_default());
        family.install(&[Need::Compiler])
    };
    // the choice of the crate `cc`, which builds the C parts of our dependencies
    let default = if cfg!(windows) { "gcc" } else { "cc" };
    let program = std::env::var("CC")
        .ok()
        .filter(|cc| !cc.trim().is_empty())
        .unwrap_or_else(|| default.into());
    // CC may hold a wrapper and options: "ccache gcc"
    let mut words = program.split_whitespace();
    let mut command = Command::new(words.next().unwrap_or(default));
    command.args(words);

    let source = scratch.join("probe.c");
    let written = fs::create_dir_all(scratch).and_then(|()| {
        fs::write(
            &source,
            "#include <stdlib.h>\nint probe(void) { return abs(-1); }\n",
        )
    });
    if let Err(e) = written {
        return Finding::missing(WHAT, format!("cannot be tried: {}: {e}", scratch.display()), "");
    }
    command
        .arg("-c")
        .arg(&source)
        .arg("-o")
        .arg(scratch.join("probe.o"));
    let result = output_of(&mut command);
    // two tiny files in the target folder: not worth a word if they stay
    let _ = fs::remove_dir_all(scratch);
    match result {
        Ok(Some(_)) => Finding::good(WHAT, format!("{program} works")),
        Ok(None) => Finding::missing(WHAT, format!("there is no {program}"), fix),
        Err(e) => Finding::missing(WHAT, e, fix),
    }
}

fn visual_studio() -> Finding {
    const WHAT: &str = "C compiler";
    let fix = "winget install Microsoft.VisualStudio.2022.BuildTools --override \"--wait --passive --add \
               Microsoft.VisualStudio.Workload.VCTools --includeRecommended\"";
    let folder = std::env::var_os("ProgramFiles(x86)").unwrap_or_else(|| "C:\\Program Files (x86)".into());
    // this place is fixed by Microsoft, whatever the version
    let vswhere = PathBuf::from(folder).join("Microsoft Visual Studio\\Installer\\vswhere.exe");
    let tools = if cfg!(target_arch = "aarch64") {
        "ARM64"
    } else {
        "x86.x64"
    };
    let component = format!("Microsoft.VisualStudio.Component.VC.Tools.{tools}");
    let mut command = Command::new(vswhere);
    command.args([
        "-latest",
        "-products",
        "*",
        "-requires",
        &component,
        "-property",
        "installationPath",
        "-utf8",
    ]);
    match output_of(&mut command) {
        Ok(Some(path)) if !path.trim().is_empty() => Finding::good(WHAT, path.trim()),
        _ => Finding::missing(WHAT, "no Visual Studio with the C++ tools", fix),
    }
}

/// A kind of Linux, by how things are installed on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Debian,
    Fedora,
    Arch,
    Suse,
    Unknown,
}

/// What a Linux may lack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Need {
    Compiler,
    PkgConfig,
    Alsa,
    Udev,
    Vulkan,
    Keyboard,
}

impl Family {
    /// From the text of /etc/os-release.
    fn of(os_release: &str) -> Self {
        let field = |name: &str| {
            let value = os_release
                .lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix('='));
            value
                .unwrap_or_default()
                .trim_matches(['"', '\''])
                .to_ascii_lowercase()
        };
        // the names of the relatives come after the own name, the nearest first
        let names = format!("{} {}", field("ID"), field("ID_LIKE"));
        names
            .split_whitespace()
            .find_map(|name| match name {
                "debian" | "ubuntu" => Some(Self::Debian),
                "fedora" | "rhel" | "centos" => Some(Self::Fedora),
                "arch" => Some(Self::Arch),
                name if name.contains("suse") => Some(Self::Suse),
                _ => None,
            })
            .unwrap_or(Self::Unknown)
    }

    fn package(self, need: Need) -> &'static str {
        // in the order of `Need`; an unknown system gets a description in place of a name
        let names = match self {
            Self::Debian => [
                "build-essential",
                "pkg-config",
                "libasound2-dev",
                "libudev-dev",
                "libvulkan1 mesa-vulkan-drivers",
                "libxkbcommon0 libxkbcommon-x11-0",
            ],
            Self::Fedora => [
                "gcc",
                "pkgconf-pkg-config",
                "alsa-lib-devel",
                "systemd-devel",
                "vulkan-loader mesa-vulkan-drivers",
                "libxkbcommon libxkbcommon-x11",
            ],
            Self::Arch => [
                "base-devel",
                "pkgconf",
                "alsa-lib",
                "systemd-libs",
                "vulkan-icd-loader",
                "libxkbcommon libxkbcommon-x11",
            ],
            Self::Suse => [
                "gcc",
                "pkgconf-pkg-config",
                "alsa-devel",
                "systemd-devel",
                "libvulkan1",
                "libxkbcommon0 libxkbcommon-x11-0",
            ],
            Self::Unknown => [
                "a C compiler",
                "pkg-config",
                "the ALSA headers",
                "the libudev headers",
                "the Vulkan loader and a driver",
                "libxkbcommon and libxkbcommon-x11",
            ],
        };
        names[need as usize]
    }

    /// One command for everything that is needed.
    fn install(self, needs: &[Need]) -> String {
        let packages: Vec<_> = needs.iter().map(|n| self.package(*n)).collect();
        match self {
            Self::Debian => format!("sudo apt install {}", packages.join(" ")),
            Self::Fedora => format!("sudo dnf install {}", packages.join(" ")),
            Self::Arch => format!("sudo pacman -S --needed {}", packages.join(" ")),
            Self::Suse => format!("sudo zypper install {}", packages.join(" ")),
            Self::Unknown => format!("install {}", packages.join(", ")),
        }
    }
}

fn linux_libraries(os_release: &str) -> Vec<Finding> {
    let family = Family::of(os_release);
    let library = |name: &str| output_of(Command::new("pkg-config").args(["--modversion", name]));
    let pkg_config = matches!(
        output_of(Command::new("pkg-config").arg("--version")),
        Ok(Some(_))
    );
    let mut findings = vec![if pkg_config {
        Finding::good("pkg-config", "works")
    } else {
        // the libraries cannot be looked for without it, so all of them are named at once
        let fix = family.install(&[Need::PkgConfig, Need::Alsa, Need::Udev]);
        Finding::missing("pkg-config", "needed to find ALSA and libudev", fix)
    }];
    if pkg_config {
        for (what, name, use_, need) in [
            ("ALSA", "alsa", "sound", Need::Alsa),
            ("libudev", "libudev", "game controllers", Need::Udev),
        ] {
            findings.push(match library(name) {
                Ok(Some(version)) => Finding::good(what, version.trim()),
                _ => Finding::missing(what, format!("needed for {use_}"), family.install(&[need])),
            });
        }
    }
    // loaded when the game starts, so a build goes well without them
    let loadable = ["ldconfig", "/sbin/ldconfig"]
        .iter()
        .find_map(|program| output_of(Command::new(program).arg("-p")).ok().flatten());
    if let Some(loadable) = loadable {
        for (what, file, need) in [
            ("Vulkan", "libvulkan.so.1", Need::Vulkan),
            ("xkbcommon", "libxkbcommon.so.0", Need::Keyboard),
        ] {
            findings.push(if loadable.contains(file) {
                Finding::good(what, file)
            } else {
                Finding::note(
                    what,
                    "not needed to build, but to open the window",
                    family.install(&[need]),
                )
            });
        }
    }
    findings
}

/// The free space where the build will be. The folder may not exist yet, its disk does.
fn free_space(target: &Path) -> Result<u64> {
    let existing = target.ancestors().find(|p| p.exists()).ok_or("no such disk")?;
    fs4::available_space(existing).map_err(|e| format!("{}: {e}", existing.display()))
}

fn disk(free: Result<u64>) -> Finding {
    const WHAT: &str = "disk space";
    let elsewhere = "make room, or build on another disk: set CARGO_TARGET_DIR to a folder there";
    match free {
        Ok(free) => {
            let detail = format!("{:.1} GB free", free as f64 / 1e9);
            if free < DISK_NEEDED {
                Finding::missing(WHAT, format!("{detail}, too little"), elsewhere)
            } else if free < DISK_GOOD {
                Finding::note(
                    WHAT,
                    format!("{detail}, may be too little for debug and release"),
                    elsewhere,
                )
            } else {
                Finding::good(WHAT, detail)
            }
        }
        Err(e) => Finding::note(WHAT, format!("unknown: {e}"), ""),
    }
}

/// The game to play on. Only looked at, and not needed to build.
fn installation(dir: Option<&Path>) -> Finding {
    const WHAT: &str = "MaSzyna";
    let fix = "needed to play and for the tests on real files; set RSZ_MASZYNA_DIR to its folder";
    match dir {
        None => Finding::note(WHAT, "RSZ_MASZYNA_DIR is not set", fix),
        Some(dir) if dir.join("dynamic").is_dir() && dir.join("scenery").is_dir() => {
            Finding::good(WHAT, dir.display().to_string())
        }
        Some(dir) => Finding::note(
            WHAT,
            format!("{} has no dynamic and scenery folders", dir.display()),
            fix,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_families() {
        let of = |text: &str| Family::of(text);
        assert_eq!(of("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n"), Family::Debian);
        assert_eq!(of("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"), Family::Debian);
        assert_eq!(
            of("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n"),
            Family::Fedora
        );
        assert_eq!(of("ID=manjaro\nID_LIKE=arch\n"), Family::Arch);
        assert_eq!(
            of("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"),
            Family::Suse
        );
        assert_eq!(of("VERSION_ID=ubuntu\nID=nixos\n"), Family::Unknown);
        assert_eq!(of(""), Family::Unknown);
    }

    #[test]
    fn one_command_installs_everything() {
        let needs = [Need::Compiler, Need::Alsa, Need::Udev];
        assert_eq!(
            Family::Debian.install(&needs),
            "sudo apt install build-essential libasound2-dev libudev-dev"
        );
        assert_eq!(
            Family::Arch.install(&needs),
            "sudo pacman -S --needed base-devel alsa-lib systemd-libs"
        );
        assert_eq!(
            Family::Unknown.install(&[Need::Vulkan, Need::Keyboard]),
            "install the Vulkan loader and a driver, libxkbcommon and libxkbcommon-x11"
        );
    }

    #[test]
    fn the_version_of_rust_is_compared() {
        let dir = tempfile::tempdir().unwrap();
        let file = "[toolchain]\nchannel = \"1.100.0\"\n";
        fs::write(dir.path().join("rust-toolchain.toml"), file).unwrap();
        assert_eq!(toolchain(dir.path(), "release: 1.100.0\n").state, State::Good);
        let old = toolchain(dir.path(), "release: 1.98.0\n");
        assert_eq!(old.state, State::Missing);
        assert!(old.fix.contains("1.100.0"));
        assert_eq!(wanted_channel("not toml ["), None);
    }

    #[test]
    fn disk_space_is_judged() {
        assert_eq!(disk(Ok(1 << 30)).state, State::Missing);
        assert_eq!(disk(Ok(10 << 30)).state, State::Note);
        assert_eq!(disk(Ok(100 << 30)).state, State::Good);
        assert_eq!(disk(Err("no".into())).state, State::Note);
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(&dir.path().join("not/yet/there")).unwrap() > 0);
    }

    #[test]
    fn an_installation_is_recognised() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(installation(Some(dir.path())).state, State::Note);
        fs::create_dir(dir.path().join("dynamic")).unwrap();
        fs::create_dir(dir.path().join("scenery")).unwrap();
        assert_eq!(installation(Some(dir.path())).state, State::Good);
        assert_eq!(installation(None).state, State::Note);
    }

    #[test]
    fn the_report_ends_with_what_to_do() {
        let good = Finding::good("Rust", "1.100.0");
        let bad = Finding::missing("ALSA", "needed for sound", "sudo apt install libasound2-dev");
        assert!(report(std::slice::from_ref(&good)).ends_with("cargo run\n"));
        let text = report(&[good, bad]);
        assert!(
            text.contains("MISSING  ALSA") && text.contains("Missing: 1."),
            "{text}"
        );
        assert!(text.contains("  sudo apt install libasound2-dev\n"), "{text}");
    }
}
