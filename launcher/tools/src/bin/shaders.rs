// SPDX-License-Identifier: MPL-2.0
//! Compiles the shaders of the GPUI version in `Cargo.lock` into `shaders/`, with the `d3dcompiler_47.dll` which every
//! Windows has. With `--check` it only says whether they are still the right ones.

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(windows)]
    return compile::run();
    #[cfg(not(windows))]
    Err("The shaders are compiled by a part of Windows, so this program only runs there.".into())
}

#[cfg(windows)]
mod compile {
    use std::collections::BTreeMap;
    use std::error::Error;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use clap::Parser;
    use serde::Serialize;
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    use windows::core::PCSTR;

    /// The crate the shaders are of.
    const CRATE: &str = "gpui_renderer_d3d11";
    /// The shaders its build script asks for, as `<name>_vs.cso` and `<name>_ps.cso`.
    const MODULES: [&str; 8] = [
        "quad",
        "opaque_quad",
        "shadow",
        "path_tile",
        "underline",
        "monochrome_sprite",
        "subpixel_sprite",
        "polychrome_sprite",
    ];

    /// Compiles the shaders of GPUI for the launcher.
    #[derive(Parser)]
    struct Cli {
        /// Change nothing, and fail when something would change.
        #[arg(long)]
        check: bool,
    }

    /// What `shaders/shaders.toml` says; the tests of the launcher compare it with `Cargo.lock`.
    #[derive(Serialize)]
    struct Manifest {
        #[serde(rename = "crate")]
        of: String,
        version: String,
        checksum: String,
        licence: String,
        source: String,
        files: BTreeMap<String, String>,
    }

    pub fn run() -> Result<(), Box<dyn Error>> {
        let cli = Cli::parse();
        let launcher = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or("no folder of the launcher")?;
        let (version, checksum) = locked(launcher)?;
        let crate_folder = source_folder(launcher)?;
        let build = std::fs::read_to_string(crate_folder.join("build.rs"))?;
        if let Some(gone) = MODULES
            .iter()
            .find(|name| !build.contains(&format!("\"{name}\"")))
        {
            return Err(format!(
                "{CRATE} {version} has no shader {gone} any more: compare its build.rs with this"
            )
            .into());
        }
        let named = build
            .split("SHADER_MODULES")
            .nth(1)
            .and_then(|rest| rest.split("];").next())
            .unwrap_or_default();
        if named.matches('"').count() / 2 != MODULES.len() {
            return Err(
                format!("{CRATE} {version} has other shaders: compare its build.rs with this").into(),
            );
        }
        let source = std::fs::read(crate_folder.join("src/shaders.hlsl"))?;
        let mut compiled = BTreeMap::new();
        for module in MODULES {
            for (entry, short) in [("vertex", "vs"), ("fragment", "ps")] {
                let code = compile(&source, &format!("{module}_{entry}"), &format!("{short}_4_1"))?;
                compiled.insert(format!("{module}_{short}.cso"), code);
            }
        }
        let manifest = Manifest {
            of: CRATE.to_owned(),
            version,
            checksum,
            licence: "Apache-2.0, see LICENSE-APACHE".to_owned(),
            source: blake3::hash(&source).to_string(),
            files: compiled
                .iter()
                .map(|(name, code)| (name.clone(), blake3::hash(code).to_string()))
                .collect(),
        };
        let mut files = compiled;
        let words =
            "# Written by `cargo run -p rsz-launcher-tools --bin shaders`. Don't change it by hand.\n";
        files.insert(
            "shaders.toml".to_owned(),
            format!("{words}{}", toml::to_string_pretty(&manifest)?).into_bytes(),
        );
        files.insert(
            "LICENSE-APACHE".to_owned(),
            std::fs::read(crate_folder.join("LICENSE-APACHE"))?,
        );
        let folder = launcher.join("shaders");
        let mut others = 0;
        for (name, content) in &files {
            let path = folder.join(name);
            if std::fs::read(&path).is_ok_and(|known| known == *content) {
                continue;
            }
            others += 1;
            println!("{} {name}", if cli.check { "differs:" } else { "written:" });
            if !cli.check {
                std::fs::create_dir_all(&folder)?;
                std::fs::write(&path, content)?;
            }
        }
        println!(
            "{CRATE} {}: {} files, {others} of them were others",
            manifest.version,
            files.len()
        );
        if cli.check && others > 0 {
            return Err("the shaders have to be made again, without --check".into());
        }
        Ok(())
    }

    /// The version and the checksum in `Cargo.lock`.
    fn locked(launcher: &Path) -> Result<(String, String), Box<dyn Error>> {
        let lock: toml::Table = std::fs::read_to_string(launcher.join("Cargo.lock"))?.parse()?;
        let packages = lock
            .get("package")
            .and_then(toml::Value::as_array)
            .ok_or("no packages in Cargo.lock")?;
        let text = |package: &toml::Value, key: &str| {
            package.get(key).and_then(toml::Value::as_str).map(str::to_owned)
        };
        let found = packages
            .iter()
            .find(|package| text(package, "name").as_deref() == Some(CRATE));
        let found = found.ok_or("the crate isn't in Cargo.lock")?;
        Ok((
            text(found, "version").ok_or("no version")?,
            text(found, "checksum").ok_or("no checksum")?,
        ))
    }

    /// Where Cargo has put the sources of the crate.
    fn source_folder(launcher: &Path) -> Result<PathBuf, Box<dyn Error>> {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let output = Command::new(cargo)
            .args([
                "metadata",
                "--format-version",
                "1",
                "--locked",
                "--filter-platform",
                "x86_64-pc-windows-gnu",
            ])
            .current_dir(launcher)
            .output()?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
        }
        let data: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let packages = data["packages"]
            .as_array()
            .ok_or("cargo metadata names no packages")?;
        let found = packages.iter().find(|package| package["name"] == CRATE);
        let manifest = found.and_then(|package| package["manifest_path"].as_str());
        let folder = manifest.map(Path::new).and_then(Path::parent);
        Ok(folder
            .ok_or("cargo metadata doesn't name the crate")?
            .to_path_buf())
    }

    fn compile(source: &[u8], entry: &str, profile: &str) -> Result<Vec<u8>, Box<dyn Error>> {
        let (entry_z, profile_z) = (format!("{entry}\0"), format!("{profile}\0"));
        let (mut code, mut errors): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
        // SAFETY: the source is given with its length, both names end with a zero and outlive the call, and the two places
        // for the answers are ours.
        let result = unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                PCSTR::null(),
                None,
                None,
                PCSTR(entry_z.as_ptr()),
                PCSTR(profile_z.as_ptr()),
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut code,
                Some(&mut errors),
            )
        };
        if let Err(error) = result {
            let words = errors.map(|errors| String::from_utf8_lossy(&bytes(&errors)).into_owned());
            return Err(format!("{entry}: {}", words.unwrap_or_else(|| error.to_string())).into());
        }
        Ok(bytes(&code.ok_or("the compiler gave nothing")?))
    }

    fn bytes(blob: &ID3DBlob) -> Vec<u8> {
        // SAFETY: a blob holds as many bytes as it says, and they stay while it does; they are copied here.
        unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) }
            .to_vec()
    }
}
