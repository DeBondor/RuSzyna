// SPDX-License-Identifier: MPL-2.0
//! macOS bundle layout, `Info.plist` and `.icns` checks, signing, `.dmg` packaging, and notarisation.
//!
//! The data checks and command builders run on every platform so they are covered by unit tests without an Apple machine.
//! Executing `codesign`, `hdiutil`, `xcrun notarytool` and `xcrun stapler` only works on macOS.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::package::{Item, sha256_of};
use crate::workspace::Result;

/// Signing parameters for `codesign`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignOptions {
    /// Signing identity (`"-"` for ad-hoc, or `"Developer ID Application: ..."`).
    pub identity: String,
    /// Path to `entitlements.plist` for hardened runtime signing.
    pub entitlements: PathBuf,
}

impl SignOptions {
    /// Whether this is ad-hoc signing (`"-"`), which needs no Apple Developer certificate.
    pub fn is_ad_hoc(&self) -> bool {
        self.identity == "-"
    }
}

/// How `xcrun notarytool` authenticates with Apple's notarisation service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotarizeAuth {
    /// A keychain profile created with `xcrun notarytool store-credentials`.
    KeychainProfile(String),
    /// Read `APPLE_ID`, `APPLE_TEAM_ID`, and `APPLE_APP_PASSWORD` from the environment.
    EnvCredentials,
}

/// A single external command invocation (program name + arguments).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepCommand {
    /// Executable name (for example `codesign`, `hdiutil`, `xcrun`).
    pub program: String,
    /// Arguments passed to the executable.
    pub args: Vec<String>,
}

impl StepCommand {
    fn new(program: impl Into<String>, args: impl IntoIterator<Item = String>) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().collect(),
        }
    }

    /// Runs the command and fails if it exits with a non-zero status.
    pub fn run(&self) -> Result<()> {
        let status = Command::new(&self.program)
            .args(&self.args)
            .status()
            .map_err(|e| format!("cannot run {}: {e}", self.program))?;
        if !status.success() {
            return Err(format!("{} failed with status {status}", self.program));
        }
        Ok(())
    }
}

/// Fills `{version}` into `Info.plist` and checks that the result is well-formed and complete.
pub fn render_plist(template: &str, version: &str) -> Result<String> {
    if version.is_empty() || version.contains(['<', '>', '&', '"']) {
        return Err(format!("invalid macOS bundle version: {version:?}"));
    }
    let rendered = template.replace("{version}", version);
    validate_plist(&rendered)?;
    Ok(rendered)
}

/// Checks `Info.plist` structure and required keys without requiring macOS `plutil`.
pub fn validate_plist(plist: &str) -> Result<()> {
    check_xml_plist(plist, "Info.plist")?;
    if plist.contains("{version}") {
        return Err("Info.plist still contains an unreplaced {version} placeholder".into());
    }
    let required_keys = [
        "CFBundleIdentifier",
        "CFBundleName",
        "CFBundleDisplayName",
        "CFBundleExecutable",
        "CFBundleIconFile",
        "CFBundlePackageType",
        "CFBundleShortVersionString",
        "CFBundleVersion",
        "LSMinimumSystemVersion",
        "NSHighResolutionCapable",
        "NSDesktopFolderUsageDescription",
        "NSDocumentsFolderUsageDescription",
        "NSDownloadsFolderUsageDescription",
        "NSMicrophoneUsageDescription",
        "CFBundleURLTypes",
        "CFBundleDocumentTypes",
        "UTImportedTypeDeclarations",
        "UTExportedTypeDeclarations",
    ];
    for key in required_keys {
        let needle = format!("<key>{key}</key>");
        if !plist.contains(&needle) {
            return Err(format!("Info.plist is missing {needle}"));
        }
    }
    let required_values = [
        "<string>ruszyna-launcher</string>",
        "<string>RuSzyna</string>",
        "<string>APPL</string>",
        "<string>ruszyna</string>",
        "<string>io.github.debondor.ruszyna.scenery</string>",
        "<string>io.github.debondor.ruszyna.blackbox</string>",
        "<string>scn</string>",
        "<string>blackbox</string>",
    ];
    for value in required_values {
        if !plist.contains(value) {
            return Err(format!("Info.plist is missing expected entry {value}"));
        }
    }
    Ok(())
}

/// Checks `entitlements.plist` structure and expected hardened runtime entitlements.
pub fn validate_entitlements(plist: &str) -> Result<()> {
    check_xml_plist(plist, "entitlements.plist")?;
    if !plist.contains("<key>com.apple.security.device.audio-input</key>") {
        return Err("entitlements.plist is missing com.apple.security.device.audio-input".into());
    }
    Ok(())
}

fn check_xml_plist(plist: &str, name: &str) -> Result<()> {
    let trimmed = plist.trim();
    if !trimmed.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>") {
        return Err(format!("{name} must begin with an UTF-8 XML declaration"));
    }
    if !trimmed.contains("<plist version=\"1.0\">") || !trimmed.ends_with("</plist>") {
        return Err(format!("{name} must wrap a <plist version=\"1.0\"> document"));
    }
    for (open, close) in [("<dict>", "</dict>"), ("<array>", "</array>")] {
        let opened = plist.matches(open).count();
        let closed = plist.matches(close).count();
        if opened != closed || (open == "<dict>" && opened == 0) {
            return Err(format!(
                "{name} has unbalanced {open}/{close} tags ({opened} vs {closed})"
            ));
        }
    }
    Ok(())
}

/// Validates an Apple `.icns` icon container and returns its chunk type codes.
pub fn validate_icns(bytes: &[u8]) -> Result<Vec<[u8; 4]>> {
    if bytes.len() < 8 || &bytes[..4] != b"icns" {
        return Err("icon.icns does not start with the 'icns' magic header".into());
    }
    let declared = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if declared != bytes.len() {
        return Err(format!(
            "icon.icns header length {declared} does not match file length {}",
            bytes.len()
        ));
    }
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    let mut chunks = Vec::new();
    let mut offset = 8;
    while offset < bytes.len() {
        if offset + 8 > bytes.len() {
            return Err(format!("icon.icns has a truncated chunk header at byte {offset}"));
        }
        let kind: [u8; 4] = [
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ];
        let len = u32::from_be_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        if len < 8 || offset + len > bytes.len() {
            return Err(format!(
                "icon.icns has an invalid chunk length {len} at byte {offset}"
            ));
        }
        let payload = &bytes[offset + 8..offset + len];
        // Modern macOS icon types hold PNG data.
        if matches!(
            &kind,
            b"ic07" | b"ic08" | b"ic09" | b"ic10" | b"ic11" | b"ic12" | b"ic13" | b"ic14"
        ) && !payload.starts_with(PNG_MAGIC)
        {
            return Err(format!(
                "icon.icns chunk {} does not hold PNG image data",
                String::from_utf8_lossy(&kind)
            ));
        }
        chunks.push(kind);
        offset += len;
    }
    if chunks.is_empty() {
        return Err("icon.icns contains no icon chunks".into());
    }
    Ok(chunks)
}

/// Puts the programs and the content into `RuSzyna.app`. What a person wants to read stays beside it.
pub fn bundle(files: Vec<Item>, plist: String, icon: Vec<u8>) -> Vec<Item> {
    const CONTENTS: &str = "RuSzyna.app/Contents";
    let into = |mut item: Item| {
        if item.program {
            item.name = format!("{CONTENTS}/MacOS/{}", item.name);
        } else if item.name.starts_with("content/") {
            // the game looks for it in the folders above its program
            item.name = format!("{CONTENTS}/{}", item.name);
        }
        item
    };
    let mut files: Vec<Item> = files.into_iter().map(into).collect();
    files.push(Item::text(format!("{CONTENTS}/Info.plist"), plist));
    files.push(Item::text(format!("{CONTENTS}/PkgInfo"), "APPL????"));
    files.push(Item::text(format!("{CONTENTS}/Resources/RuSzyna.icns"), icon));
    files
}

/// Builds the `codesign` invocations to sign every binary inside `RuSzyna.app`, the bundle itself, and verify the signature.
pub fn codesign_steps(app: &Path, programs: &[PathBuf], sign: &SignOptions) -> Vec<StepCommand> {
    let mut sorted = programs.to_vec();
    sorted.sort();
    let sign_one = |target: &Path| {
        let mut args = vec!["--force".to_owned()];
        if sign.is_ad_hoc() {
            args.push("--timestamp=none".to_owned());
        } else {
            args.extend([
                "--options".to_owned(),
                "runtime".to_owned(),
                "--timestamp".to_owned(),
                "--entitlements".to_owned(),
                sign.entitlements.display().to_string(),
            ]);
        }
        args.extend([
            "--sign".to_owned(),
            sign.identity.clone(),
            target.display().to_string(),
        ]);
        StepCommand::new("codesign", args)
    };
    let mut steps: Vec<StepCommand> = sorted.iter().map(|p| sign_one(p)).collect();
    steps.push(sign_one(app));
    steps.push(StepCommand::new(
        "codesign",
        [
            "--verify".to_owned(),
            "--deep".to_owned(),
            "--strict".to_owned(),
            app.display().to_string(),
        ],
    ));
    steps
}

/// Builds the `hdiutil` command that turns a staging directory into a compressed `.dmg`.
pub fn dmg_step(stage: &Path, dmg: &Path) -> StepCommand {
    StepCommand::new(
        "hdiutil",
        [
            "create".to_owned(),
            "-volname".to_owned(),
            "RuSzyna".to_owned(),
            "-srcfolder".to_owned(),
            stage.display().to_string(),
            "-ov".to_owned(),
            "-format".to_owned(),
            "UDZO".to_owned(),
            dmg.display().to_string(),
        ],
    )
}

/// Builds the `codesign` command for a `.dmg` when using a Developer ID certificate.
pub fn sign_dmg_step(dmg: &Path, sign: &SignOptions) -> Option<StepCommand> {
    if sign.is_ad_hoc() {
        return None;
    }
    Some(StepCommand::new(
        "codesign",
        [
            "--force".to_owned(),
            "--timestamp".to_owned(),
            "--sign".to_owned(),
            sign.identity.clone(),
            dmg.display().to_string(),
        ],
    ))
}

/// Builds the `xcrun notarytool` and `xcrun stapler` commands to notarise and staple an artifact.
pub fn notarize_steps(
    submit_artifact: &Path,
    staple_target: &Path,
    sign: &SignOptions,
    auth: &NotarizeAuth,
) -> Result<Vec<StepCommand>> {
    notarize_steps_with_env(submit_artifact, staple_target, sign, auth, |key| {
        std::env::var(key).ok()
    })
}

fn notarize_steps_with_env(
    submit_artifact: &Path,
    staple_target: &Path,
    sign: &SignOptions,
    auth: &NotarizeAuth,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Vec<StepCommand>> {
    if sign.is_ad_hoc() {
        return Err("notarisation requires a Developer ID signing identity, not ad-hoc '-'".into());
    }
    let mut submit = vec![
        "notarytool".to_owned(),
        "submit".to_owned(),
        submit_artifact.display().to_string(),
    ];
    match auth {
        NotarizeAuth::KeychainProfile(profile) => {
            if profile.trim().is_empty() {
                return Err("notarisation keychain profile name cannot be empty".into());
            }
            submit.extend(["--keychain-profile".to_owned(), profile.clone()]);
        }
        NotarizeAuth::EnvCredentials => {
            let need = |name: &str| {
                env(name)
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| format!("notarisation needs environment variable {name}"))
            };
            submit.extend([
                "--apple-id".to_owned(),
                need("APPLE_ID")?,
                "--team-id".to_owned(),
                need("APPLE_TEAM_ID")?,
                "--password".to_owned(),
                need("APPLE_APP_PASSWORD")?,
            ]);
        }
    }
    submit.push("--wait".to_owned());
    let staple = StepCommand::new(
        "xcrun",
        [
            "stapler".to_owned(),
            "staple".to_owned(),
            staple_target.display().to_string(),
        ],
    );
    Ok(vec![StepCommand::new("xcrun", submit), staple])
}

/// Runs signing, `.dmg` creation, and optional notarisation on macOS after `package::pack`.
pub fn finish_macos(
    folder: &Path,
    zip: &Path,
    sign: Option<&SignOptions>,
    make_dmg: bool,
    notarize: Option<&NotarizeAuth>,
) -> Result<Option<(PathBuf, String)>> {
    if !cfg!(target_os = "macos") {
        return Err("macOS signing, DMG creation, and notarisation can only run on macOS".into());
    }
    let app = folder.join("RuSzyna.app");
    if !app.is_dir() {
        return Err(format!(
            "{} is missing (cannot sign or package with --without-launcher)",
            app.display()
        ));
    }
    let macos_dir = app.join("Contents/MacOS");
    let mut programs = Vec::new();
    for entry in fs::read_dir(&macos_dir).map_err(|e| format!("{}: {e}", macos_dir.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", macos_dir.display()))?;
        if entry.path().is_file() {
            programs.push(entry.path());
        }
    }
    if let Some(sign) = sign {
        if !sign.is_ad_hoc() {
            let text = fs::read_to_string(&sign.entitlements)
                .map_err(|e| format!("{}: {e}", sign.entitlements.display()))?;
            validate_entitlements(&text)?;
        }
        for step in codesign_steps(&app, &programs, sign) {
            step.run()?;
        }
    }
    let dmg_out = if make_dmg {
        let dmg = folder.with_extension("dmg");
        let stage = folder.with_extension("dmg-stage");
        if stage.exists() {
            let _ = fs::remove_dir_all(&stage);
        }
        fs::create_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
        let copy = Command::new("cp")
            .args(["-R"])
            .arg(&app)
            .arg(&stage)
            .status()
            .map_err(|e| format!("cannot run cp: {e}"))?;
        if !copy.success() {
            let _ = fs::remove_dir_all(&stage);
            return Err("cp -R of RuSzyna.app into DMG stage failed".into());
        }
        for entry in fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
            let entry = entry.map_err(|e| format!("{}: {e}", folder.display()))?;
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if path.is_file() && (name_str == "LICENSE" || name_str.ends_with(".txt")) {
                fs::copy(&path, stage.join(&name)).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("/Applications", stage.join("Applications"))
            .map_err(|e| format!("symlink /Applications: {e}"))?;
        let created = dmg_step(&stage, &dmg).run();
        let _ = fs::remove_dir_all(&stage);
        created?;
        if let Some(sign) = sign
            && let Some(step) = sign_dmg_step(&dmg, sign)
        {
            step.run()?;
        }
        Some(dmg)
    } else {
        None
    };

    if let Some(auth) = notarize {
        let sign = sign.ok_or("notarisation requires --sign <Developer ID>")?;
        let (submit, staple) = match &dmg_out {
            Some(dmg) => (dmg.as_path(), dmg.as_path()),
            None => (zip, app.as_path()),
        };
        for step in notarize_steps(submit, staple, sign, auth)? {
            step.run()?;
        }
    }

    if let Some(dmg) = dmg_out {
        let sha256 = sha256_of(&dmg)?;
        let dmg_name = dmg
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let sum_path = PathBuf::from(format!("{}.sha256", dmg.display()));
        fs::write(&sum_path, format!("{sha256}  {dmg_name}\n"))
            .map_err(|e| format!("{}: {e}", sum_path.display()))?;
        Ok(Some((dmg, sha256)))
    } else {
        Ok(None)
    }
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
    fn info_plist_renders_and_validates() {
        let template = fs::read_to_string(root().join("tools/package/macos/Info.plist")).unwrap();
        let rendered = render_plist(&template, "0.1.0").unwrap();
        assert!(rendered.contains("<string>0.1.0</string>"));
        assert!(!rendered.contains("{version}"));
        assert!(rendered.contains("<string>ruszyna</string>"));
        assert!(rendered.contains("<string>scn</string>"));
        assert!(rendered.contains("<string>blackbox</string>"));
        assert!(render_plist(&template, "").is_err());
        assert!(render_plist(&template, "0.1<bad>").is_err());
        assert!(validate_plist(&template).is_err());
    }

    #[test]
    fn entitlements_plist_validates() {
        let text = fs::read_to_string(root().join("tools/package/macos/entitlements.plist")).unwrap();
        validate_entitlements(&text).unwrap();
        assert!(validate_entitlements("<plist></plist>").is_err());
    }

    #[test]
    fn icon_icns_from_own_sources_is_valid() {
        let bytes = fs::read(root().join("launcher/assets/icon.icns")).unwrap();
        let chunks = validate_icns(&bytes).unwrap();
        for expected in [
            b"ic07", b"ic08", b"ic09", b"ic10", b"ic11", b"ic12", b"ic13", b"ic14",
        ] {
            assert!(
                chunks.contains(expected),
                "missing icon chunk {}",
                String::from_utf8_lossy(expected)
            );
        }
        assert!(validate_icns(b"not icns").is_err());
        assert!(validate_icns(&bytes[..bytes.len() - 4]).is_err());
    }

    #[test]
    fn bundle_layout_places_all_programs_content_and_metadata() {
        let mut files: Vec<Item> = [
            "ruszyna-launcher",
            "ruszyna-game",
            "ruszyna",
            "rsz-server",
            "rsz-pyhost",
            "rsz-check",
        ]
        .into_iter()
        .map(|name| {
            let mut item = Item::text(name, "bin");
            item.program = true;
            item
        })
        .collect();
        files.push(Item::text("content/discord.toml", "application = \"1\""));
        files.push(Item::text("LICENSE", "mpl"));
        files.push(Item::text("README.txt", "readme"));
        files.push(Item::text("CZYTAJ.txt", "czytaj"));
        files.push(Item::text("THIRD-PARTY.txt", "tp"));
        files.push(Item::text("BUILD.txt", "build"));

        let bundled = bundle(files, "<plist/>".into(), b"icns".to_vec());
        let names: Vec<&str> = bundled.iter().map(|i| i.name.as_str()).collect();
        for bin in [
            "RuSzyna.app/Contents/MacOS/ruszyna-launcher",
            "RuSzyna.app/Contents/MacOS/ruszyna-game",
            "RuSzyna.app/Contents/MacOS/ruszyna",
            "RuSzyna.app/Contents/MacOS/rsz-server",
            "RuSzyna.app/Contents/MacOS/rsz-pyhost",
            "RuSzyna.app/Contents/MacOS/rsz-check",
        ] {
            assert!(names.contains(&bin), "missing {bin}");
            let item = bundled.iter().find(|i| i.name == bin).unwrap();
            assert!(item.program, "{bin} must keep executable flag");
        }
        assert!(names.contains(&"RuSzyna.app/Contents/content/discord.toml"));
        assert!(names.contains(&"RuSzyna.app/Contents/Info.plist"));
        assert!(names.contains(&"RuSzyna.app/Contents/PkgInfo"));
        assert!(names.contains(&"RuSzyna.app/Contents/Resources/RuSzyna.icns"));
        // Player-readable docs stay beside the .app bundle.
        for doc in [
            "LICENSE",
            "README.txt",
            "CZYTAJ.txt",
            "THIRD-PARTY.txt",
            "BUILD.txt",
        ] {
            assert!(names.contains(&doc), "missing {doc}");
        }
        let pkg_info = bundled
            .iter()
            .find(|i| i.name == "RuSzyna.app/Contents/PkgInfo")
            .unwrap();
        assert_eq!(pkg_info.content, b"APPL????");
    }

    #[test]
    fn codesign_plan_handles_ad_hoc_and_developer_id() {
        let app = Path::new("dist/RuSzyna.app");
        let bins = vec![
            app.join("Contents/MacOS/ruszyna-launcher"),
            app.join("Contents/MacOS/ruszyna-game"),
        ];
        let ad_hoc = SignOptions {
            identity: "-".into(),
            entitlements: PathBuf::from("tools/package/macos/entitlements.plist"),
        };
        let steps = codesign_steps(app, &bins, &ad_hoc);
        assert_eq!(steps.len(), 4);
        assert!(steps[0].args.contains(&"--timestamp=none".to_owned()));
        assert!(!steps[0].args.contains(&"--options".to_owned()));
        assert_eq!(steps[3].args[0], "--verify");
        assert!(sign_dmg_step(Path::new("dist/RuSzyna.dmg"), &ad_hoc).is_none());

        let dev_id = SignOptions {
            identity: "Developer ID Application: Example".into(),
            entitlements: PathBuf::from("tools/package/macos/entitlements.plist"),
        };
        let steps = codesign_steps(app, &bins, &dev_id);
        assert_eq!(steps.len(), 4);
        assert!(steps[0].args.contains(&"--options".to_owned()));
        assert!(steps[0].args.contains(&"runtime".to_owned()));
        assert!(steps[0].args.contains(&"--timestamp".to_owned()));
        assert!(steps[0].args.contains(&"--entitlements".to_owned()));
        assert!(sign_dmg_step(Path::new("dist/RuSzyna.dmg"), &dev_id).is_some());
    }

    #[test]
    fn notarize_plan_validates_signing_and_auth() {
        let dmg = Path::new("dist/RuSzyna.dmg");
        let ad_hoc = SignOptions {
            identity: "-".into(),
            entitlements: PathBuf::from("entitlements.plist"),
        };
        let dev_id = SignOptions {
            identity: "Developer ID Application: Example".into(),
            entitlements: PathBuf::from("entitlements.plist"),
        };
        assert!(notarize_steps(dmg, dmg, &ad_hoc, &NotarizeAuth::KeychainProfile("p".into())).is_err());
        let steps = notarize_steps(
            dmg,
            dmg,
            &dev_id,
            &NotarizeAuth::KeychainProfile("ruszyna-notary".into()),
        )
        .unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].program, "xcrun");
        assert!(steps[0].args.contains(&"--keychain-profile".to_owned()));
        assert!(steps[0].args.contains(&"ruszyna-notary".to_owned()));
        assert_eq!(steps[1].args, ["stapler", "staple", "dist/RuSzyna.dmg"]);

        let env_steps =
            notarize_steps_with_env(
                dmg,
                dmg,
                &dev_id,
                &NotarizeAuth::EnvCredentials,
                |key| match key {
                    "APPLE_ID" => Some("id@example.invalid".into()),
                    "APPLE_TEAM_ID" => Some("TEAM123456".into()),
                    "APPLE_APP_PASSWORD" => Some("app-pw".into()),
                    _ => None,
                },
            )
            .unwrap();
        assert!(env_steps[0].args.contains(&"--apple-id".to_owned()));
        assert!(env_steps[0].args.contains(&"--team-id".to_owned()));
        assert!(env_steps[0].args.contains(&"--password".to_owned()));

        assert!(notarize_steps_with_env(dmg, dmg, &dev_id, &NotarizeAuth::EnvCredentials, |_| None).is_err());
    }
}
