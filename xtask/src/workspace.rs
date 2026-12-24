// SPDX-License-Identifier: MPL-2.0
//! What cargo knows about the workspace, and how the other programs are started.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

/// Errors are read by a person at a terminal and by nobody else, so they are sentences.
pub type Result<T> = std::result::Result<T, String>;

/// The folder of the workspace.
pub struct Workspace {
    pub root: PathBuf,
}

/// The part of `cargo metadata` that is used here.
#[derive(Debug, Deserialize)]
pub struct Metadata {
    pub packages: Vec<Package>,
    pub workspace_members: Vec<String>,
    pub target_directory: PathBuf,
    /// Absent when asked for without dependencies.
    pub resolve: Option<Resolve>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Package {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub license_file: Option<PathBuf>,
    pub repository: Option<String>,
    /// Where it was downloaded from. Nothing for a folder of ours.
    #[serde(default)]
    pub source: Option<String>,
    pub manifest_path: PathBuf,
    pub targets: Vec<Target>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Target {
    pub kind: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Resolve {
    pub nodes: Vec<Node>,
}

#[derive(Debug, Deserialize)]
pub struct Node {
    pub id: String,
    pub deps: Vec<Dep>,
}

#[derive(Debug, Deserialize)]
pub struct Dep {
    pub pkg: String,
    pub dep_kinds: Vec<DepKind>,
}

#[derive(Debug, Deserialize)]
pub struct DepKind {
    /// `None` for a normal dependency, else `dev` or `build`.
    pub kind: Option<String>,
}

impl Package {
    /// Whether it builds a program.
    pub fn has_program(&self) -> bool {
        self.targets.iter().any(|t| t.kind.iter().any(|k| k == "bin"))
    }
}

impl Metadata {
    /// The crates of this workspace, by name.
    pub fn members(&self) -> Vec<&Package> {
        let ids: HashSet<&String> = self.workspace_members.iter().collect();
        let mut members: Vec<_> = self.packages.iter().filter(|p| ids.contains(&p.id)).collect();
        members.sort_by(|a, b| a.name.cmp(&b.name));
        members
    }

    /// The crate somebody means by `text` or `rsz-text`.
    pub fn member(&self, name: &str) -> Result<&Package> {
        let members = self.members();
        let prefixed = format!("rsz-{name}");
        [name, &prefixed]
            .iter()
            .find_map(|n| members.iter().find(|p| p.name == *n))
            .copied()
            .ok_or_else(|| {
                let names: Vec<_> = members.iter().map(|p| p.name.as_str()).collect();
                format!("there is no crate {name:?}; there are: {}", names.join(", "))
            })
    }
}

impl Workspace {
    /// The given folder, or the one this program was built from.
    pub fn find(given: Option<&Path>) -> Result<Self> {
        let root = match given {
            Some(dir) => std::path::absolute(dir).map_err(|e| format!("{}: {e}", dir.display()))?,
            None => {
                // `cargo run` says where the sources are now, which is not where they were built if the folder was moved
                let xtask = std::env::var_os("CARGO_MANIFEST_DIR")
                    .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
                xtask
                    .parent()
                    .map(Path::to_path_buf)
                    .ok_or("xtask has no parent folder")?
            }
        };
        if root.join("Cargo.toml").is_file() {
            Ok(Self { root })
        } else {
            Err(format!("{} has no Cargo.toml", root.display()))
        }
    }

    /// The workspace of the launcher. Cargo has to run in its folder: its configuration there says where the shaders are.
    pub fn launcher(&self) -> Result<Self> {
        Self::find(Some(&self.root.join("launcher")))
    }

    /// Cargo, to be run in the folder of the workspace.
    pub fn cargo(&self) -> Command {
        // set by `cargo run`: the cargo of the right toolchain
        let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut command = Command::new(program);
        command.current_dir(&self.root);
        command
    }

    /// What cargo knows, with or without the crates this workspace depends on.
    pub fn metadata(&self, dependencies: bool) -> Result<Metadata> {
        let mut command = self.cargo();
        command.args(["metadata", "--format-version", "1"]);
        if dependencies {
            command.args(["--filter-platform", &host_triple(&self.root)?]);
        } else {
            command.arg("--no-deps");
        }
        command.stderr(Stdio::inherit());
        let output = command.output().map_err(|e| format!("cannot run cargo: {e}"))?;
        if !output.status.success() {
            return Err("cargo metadata failed, see above".into());
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("cannot read what cargo metadata printed: {e}"))
    }
}

/// The first of the outputs of a program, or why there is none. `Ok(None)` when there is no such program.
pub fn output_of(command: &mut Command) -> Result<Option<String>> {
    let name = command.get_program().to_string_lossy().into_owned();
    match command.stdin(Stdio::null()).output() {
        Ok(output) if output.status.success() => {
            Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()))
        }
        Ok(output) => {
            let text = String::from_utf8_lossy(&output.stderr);
            let line = text
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("it says nothing");
            Err(format!("{name} failed ({}): {}", output.status, line.trim()))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot run {name}: {e}")),
    }
}

/// `rustc -vV` in a folder, whose toolchain file it obeys.
pub fn rustc_version(dir: &Path) -> Result<String> {
    let program = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    output_of(Command::new(program).arg("-vV").current_dir(dir))?.ok_or_else(|| "there is no rustc".into())
}

/// A field of `rustc -vV`, such as `host` or `release`.
pub fn rustc_field<'a>(version: &'a str, field: &str) -> Option<&'a str> {
    version
        .lines()
        .find_map(|line| line.strip_prefix(field)?.strip_prefix(": "))
        .map(str::trim)
}

fn host_triple(dir: &Path) -> Result<String> {
    let version = rustc_version(dir)?;
    rustc_field(&version, "host")
        .map(str::to_owned)
        .ok_or_else(|| "rustc does not say its host".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata() -> Metadata {
        serde_json::from_str(
            r#"{"packages":[
                {"id":"b","name":"rsz-text","version":"0.1.0","license":"MPL-2.0","license_file":null,"repository":null,
                 "manifest_path":"/w/crates/rsz-text/Cargo.toml","targets":[{"kind":["lib"],"name":"rsz_text"}]},
                {"id":"a","name":"rsz-app","version":"0.1.0","license":"MPL-2.0","license_file":null,"repository":null,
                 "manifest_path":"/w/crates/rsz-app/Cargo.toml","targets":[{"kind":["lib"]},{"kind":["bin"]}]},
                {"id":"c","name":"text","version":"9.0.0","license":"MIT","license_file":null,"repository":null,
                 "manifest_path":"/r/text/Cargo.toml","targets":[{"kind":["lib"]}]}],
               "workspace_members":["b","a"],"target_directory":"/w/target","resolve":null,"version":1}"#,
        )
        .unwrap()
    }

    #[test]
    fn members_are_found_by_either_name() {
        let metadata = metadata();
        assert_eq!(metadata.member("text").unwrap().id, "b");
        assert_eq!(metadata.member("rsz-text").unwrap().id, "b");
        let error = metadata.member("tekst").unwrap_err();
        assert!(error.contains("rsz-app, rsz-text"), "{error}");
    }

    #[test]
    fn programs_are_told_from_libraries() {
        let metadata = metadata();
        assert!(metadata.member("app").unwrap().has_program());
        assert!(!metadata.member("text").unwrap().has_program());
    }

    #[test]
    fn fields_of_rustc() {
        let text = "rustc 1.100.0 (abc 2026-11-09)\nbinary: rustc\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\n";
        assert_eq!(rustc_field(text, "host"), Some("x86_64-unknown-linux-gnu"));
        assert_eq!(rustc_field(text, "release"), Some("1.100.0"));
        assert_eq!(rustc_field(text, "LLVM version"), None);
    }

    #[test]
    fn a_missing_program_is_not_an_error() {
        assert_eq!(output_of(&mut Command::new("ruszyna-no-such-program")), Ok(None));
    }

    #[test]
    fn a_folder_without_a_manifest_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Workspace::find(Some(dir.path())).is_err());
    }
}
