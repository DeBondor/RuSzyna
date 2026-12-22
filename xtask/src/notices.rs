// SPDX-License-Identifier: MPL-2.0
//! The licences of the crates that end up in our programs. Most of them ask for their text to go with a copy.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use crate::workspace::{Metadata, Package, Result};

/// The text of the file, and the crates whose sources hold no licence text.
pub struct Notices {
    pub text: String,
    pub crates: usize,
    pub without_text: Vec<String>,
}

/// Collects the licences of everything the given crates depend on, from the sources cargo has downloaded.
pub fn collect(metadata: &Metadata, programs: &[&Package]) -> Result<Notices> {
    let members: HashSet<&str> = metadata.workspace_members.iter().map(String::as_str).collect();
    let used = used_by(metadata, programs)?;
    let mut others: Vec<_> = metadata
        .packages
        .iter()
        .filter(|p| used.contains(p.id.as_str()) && !members.contains(p.id.as_str()))
        .collect();
    others.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));

    let mut text =
        String::from("RuSzyna contains the following libraries, each under the licence named with it.\n");
    let mut without_text = Vec::new();
    for package in &others {
        let licence = package.license.as_deref().unwrap_or("see the text below");
        let _ = write!(
            text,
            "\n{}\n{} {}\nLicence: {licence}\n",
            "=".repeat(80),
            package.name,
            package.version
        );
        if let Some(repository) = &package.repository {
            let _ = writeln!(text, "Source: {repository}");
        }
        let files = licence_files(package)?;
        if files.is_empty() {
            without_text.push(format!("{} {} ({licence})", package.name, package.version));
        }
        for file in files {
            let content = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let content = String::from_utf8_lossy(&content).replace("\r\n", "\n");
            let _ = write!(text, "\n--- {name}\n{}\n", content.trim_end());
        }
    }
    Ok(Notices {
        text,
        crates: others.len(),
        without_text,
    })
}

/// The ids of the given crates and of all they need. Crates needed only to build count too: some of them carry C
/// sources that are linked in (Lua), and one licence too many does no harm.
fn used_by<'a>(metadata: &'a Metadata, programs: &[&'a Package]) -> Result<HashSet<&'a str>> {
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or("cargo metadata does not say what depends on what")?;
    let nodes: HashMap<&str, _> = resolve.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut used = HashSet::new();
    let mut waiting: Vec<&str> = programs.iter().map(|p| p.id.as_str()).collect();
    while let Some(id) = waiting.pop() {
        if !used.insert(id) {
            continue;
        }
        let node = nodes
            .get(id)
            .ok_or_else(|| format!("cargo metadata does not know {id}"))?;
        let needed = node
            .deps
            .iter()
            .filter(|d| d.dep_kinds.iter().any(|k| k.kind.as_deref() != Some("dev")));
        waiting.extend(needed.map(|d| d.pkg.as_str()));
    }
    Ok(used)
}

/// The files with licences next to the manifest of a crate, and the one the manifest names.
fn licence_files(package: &Package) -> Result<Vec<PathBuf>> {
    let dir = package.manifest_path.parent().unwrap_or(Path::new("."));
    let fault = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(fault)? {
        let entry = entry.map_err(fault)?;
        if is_licence(&entry.file_name().to_string_lossy()) && entry.path().is_file() {
            files.push(entry.path());
        }
    }
    if let Some(named) = package
        .license_file
        .as_ref()
        .map(|f| dir.join(f))
        .filter(|f| f.is_file())
    {
        files.push(named);
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn is_licence(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let code = [".rs", ".toml", ".json", ".py"].iter().any(|e| name.ends_with(e));
    !code
        && ["licen", "copying", "copyright", "notice", "unlicense"]
            .iter()
            .any(|start| name.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_licence_files() {
        for name in [
            "LICENSE",
            "LICENSE-MIT",
            "Licence.txt",
            "COPYING",
            "NOTICE.md",
            "UNLICENSE",
            "license-apache",
        ] {
            assert!(is_licence(name), "{name}");
        }
        for name in ["README.md", "license.rs", "Cargo.toml", "src"] {
            assert!(!is_licence(name), "{name}");
        }
    }

    #[test]
    fn what_is_linked_is_listed_and_what_only_tests_use_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut packages = Vec::new();
        for name in ["app", "linked", "deep", "built", "tested"] {
            let own = dir.path().join(name);
            fs::create_dir(&own).unwrap();
            if name != "deep" {
                fs::write(own.join("LICENSE"), format!("text of {name}\r\n")).unwrap();
            }
            packages.push(serde_json::json!({"id": name, "name": name, "version": "1.0.0", "license": "MIT",
                "license_file": null, "repository": null, "manifest_path": own.join("Cargo.toml"), "targets": []}));
        }
        let dep =
            |pkg: &str, kind: Option<&str>| serde_json::json!({"pkg": pkg, "dep_kinds": [{"kind": kind}]});
        let node = |id: &str, deps: Vec<serde_json::Value>| serde_json::json!({"id": id, "deps": deps});
        let metadata: Metadata = serde_json::from_value(serde_json::json!({
            "packages": packages, "workspace_members": ["app"], "target_directory": "t",
            "resolve": {"nodes": [
                node("app", vec![dep("linked", None), dep("built", Some("build")), dep("tested", Some("dev"))]),
                // a circle must not hang it
                node("linked", vec![dep("deep", None)]), node("deep", vec![dep("linked", None)]),
                node("built", vec![]), node("tested", vec![])]}
        }))
        .unwrap();
        let notices = collect(&metadata, &metadata.members()).unwrap();
        assert_eq!(notices.crates, 3);
        assert_eq!(notices.without_text, ["deep 1.0.0 (MIT)"]);
        assert!(
            notices.text.contains("--- LICENSE\ntext of linked\n"),
            "{}",
            notices.text
        );
        assert!(notices.text.contains("text of built"));
        assert!(!notices.text.contains("tested") && !notices.text.contains("text of app"));
    }
}
