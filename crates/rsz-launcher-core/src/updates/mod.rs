// SPDX-License-Identifier: MPL-2.0
//! Newer versions of RuSzyna from its releases on GitHub: whether there is one, and its package for this computer.
//!
//! GitHub is asked only when the player asks or has let the launcher look by itself. It is told no more than that RuSzyna asks. The package is
//! fetched beside the other files which can be made again, compared with the sum GitHub names for it, and put in by
//! [`crate::program`] like one the player has downloaded.
//!
//! Nobody signs packages yet: whoever could put a release on GitHub in our name could also name its sum.

#[cfg(test)]
pub(crate) mod tests;

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::program::{enough_room, look_into};
use crate::store::{claim, read_json, write_json};
use crate::system::drivers::compare_versions;
use crate::text::{Result, io_failure, say};

/// Where RuSzyna is published.
const PAGE: &str = "https://github.com/DeBondor/RuSzyna/releases";
const LIST: &str = "https://api.github.com/repos/DeBondor/RuSzyna/releases?per_page=30";
/// What was heard last.
const FILE: &str = "updates.json";
/// Held while a package is fetched, so that two windows don't fetch the same.
const LOCK: &str = "fetching.lock";
/// The largest list of releases which is read.
const MOST_LIST: u64 = 8 << 20;
/// The largest package which is fetched.
const MOST_BYTES: u64 = 1 << 30;
/// So many seconds an answer of GitHub is good for, unless the player asks anew: it answers only so often in an hour.
const FRESH: u64 = 3600;

/// Where releases are looked for. The usual is GitHub; tests and the invented game have their own. What doesn't begin with `http` is a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseSource {
    /// The list of the releases, as GitHub writes it.
    pub list: String,
    /// What stands before `/v0.2.0/ruszyna-0.2.0-windows-x86_64.zip`.
    pub files: String,
}

impl Default for ReleaseSource {
    fn default() -> Self {
        Self {
            list: LIST.to_owned(),
            files: format!("{PAGE}/download"),
        }
    }
}

/// How a newer version gets onto this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateWay {
    /// Not at all: this one was built from its sources.
    #[default]
    None,
    /// The launcher fetches it and puts it in.
    Here,
    /// The player takes it from the page of the release, as on macOS.
    Page,
}

/// A newer version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateOffer {
    /// Its number.
    pub version: String,
    /// The size of its package in bytes.
    pub bytes: u64,
    /// The page which tells what is new.
    pub page: String,
    /// Its package is on this computer and only has to be put in.
    pub ready: bool,
    /// The player went back from it, so it isn't put in by itself.
    pub declined: bool,
}

/// What is known of newer versions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatesView {
    /// The version which is here.
    pub version: String,
    /// How a newer one gets here.
    pub way: UpdateWay,
    /// When GitHub answered last, seconds since 1970.
    pub checked: Option<u64>,
    /// A newer one.
    pub offer: Option<UpdateOffer>,
    /// The version which was put in since this was asked the last time.
    pub installed: Option<String>,
}

/// A release with a package for this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Release {
    version: String,
    bytes: u64,
    sha256: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    checked: Option<u64>,
    release: Option<Release>,
    installed: Option<String>,
}

/// A release as GitHub writes it, with what matters here.
#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    #[serde(default)]
    size: u64,
    /// `sha256:` and its digits. GitHub counts it itself.
    #[serde(default)]
    digest: Option<String>,
}

/// The number of a version behind the `v` of its tag. Only plain numbers: the name of a file and an address are made of it.
fn number(tag: &str) -> Option<&str> {
    let number = tag.strip_prefix('v')?;
    let parts = number.split('.');
    let is_part =
        |part: &str| (1..=9).contains(&part.len()) && part.bytes().all(|letter| letter.is_ascii_digit());
    ((2..=4).contains(&parts.clone().count()) && parts.clone().all(is_part)).then_some(number)
}

/// What `cargo xtask dist` and the release call the package for this computer.
fn package_name(version: &str) -> String {
    let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
    let kind = if system == "macos" { "dmg" } else { "zip" };
    format!("ruszyna-{version}-{system}-{processor}.{kind}")
}

/// The newest release which has a package for this computer. Early ones count as well: so far there are no others.
fn newest(list: &[u8]) -> Result<Option<Release>, String> {
    let releases: Vec<Listed> = serde_json::from_slice(list).map_err(|error| error.to_string())?;
    let found = releases
        .iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            let version = number(&release.tag_name)?;
            let name = package_name(version);
            let asset = release.assets.iter().find(|asset| asset.name == name)?;
            let sha256 = asset.digest.as_deref()?.strip_prefix("sha256:")?;
            let is_sum = sha256.len() == 64 && sha256.bytes().all(|digit| digit.is_ascii_hexdigit());
            (is_sum && (1..=MOST_BYTES).contains(&asset.size)).then(|| Release {
                version: version.to_owned(),
                bytes: asset.size,
                sha256: sha256.to_lowercase(),
            })
        });
    Ok(found.max_by(|one, other| compare_versions(&one.version, &other.version)))
}

fn is_newer(version: &str, here: &str) -> bool {
    compare_versions(version, here).is_gt()
}

/// Opens an address, or a file of a folder which stands for one.
fn open(address: &str) -> Result<Box<dyn Read>, String> {
    if !address.starts_with("http") {
        let file = File::open(address).map_err(|error| error.to_string())?;
        return Ok(Box::new(file));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        // also where GitHub leads to
        .https_only(address.starts_with("https://"))
        .max_redirects(5)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        // a slow line may take its time, but one on which nothing comes any more is given up
        .timeout_per_read(Some(Duration::from_secs(30)))
        // no more is told than that it is this program
        .user_agent("RuSzyna")
        .build()
        .into();
    let answer = agent.get(address).call().map_err(|error| error.to_string())?;
    Ok(Box::new(answer.into_body().into_reader()))
}

/// Copies at most `most` bytes, and gives how many there were with their sum. Nothing when it was stopped.
fn copy(
    from: &mut dyn Read,
    to: &mut dyn Write,
    most: u64,
    go_on: &mut dyn FnMut(u64) -> bool,
) -> io::Result<Option<(u64, String)>> {
    let mut from = from.take(most.saturating_add(1));
    let (mut hash, mut done, mut buffer) = (Sha256::new(), 0, vec![0; 1 << 16]);
    loop {
        if !go_on(done) {
            return Ok(None);
        }
        let count = match from.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            count => count?,
        };
        let part = buffer.get(..count).unwrap_or_default();
        if part.is_empty() {
            let sum = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
            return Ok(Some((done, sum)));
        }
        hash.update(part);
        to.write_all(part)?;
        done += part.len() as u64;
    }
}

/// The releases, and what was fetched of them.
pub(crate) struct Updates {
    dir: UserDir,
    source: ReleaseSource,
}

impl Updates {
    /// Keeps what it hears and fetches in this folder.
    pub fn new(dir: UserDir, source: ReleaseSource) -> Self {
        Self { dir, source }
    }

    /// What was heard last. A damaged file is as good as none: GitHub can be asked again.
    fn known(&self) -> Known {
        read_json(&self.dir, FILE).ok().flatten().unwrap_or_default()
    }

    /// The package of a release, if it is here.
    fn fetched(&self, release: &Release) -> Option<PathBuf> {
        let path = self.dir.disk_path(&package_name(&release.version)).ok()?;
        let is_whole = path.metadata().is_ok_and(|data| data.len() == release.bytes);
        is_whole.then_some(path)
    }

    /// When GitHub answered last, and what is newer than the version `here`. Nobody is asked.
    pub fn offer(&self, here: &str) -> (Option<u64>, Option<UpdateOffer>) {
        let known = self.known();
        let newer = known.release.filter(|release| is_newer(&release.version, here));
        let offer = newer.map(|release| UpdateOffer {
            ready: self.fetched(&release).is_some(),
            page: format!("{PAGE}/tag/v{}", release.version),
            version: release.version,
            bytes: release.bytes,
            declined: false,
        });
        (known.checked, offer)
    }

    /// Asks for the newest release. An answer which isn't old is good enough, unless the player asks `again`.
    pub fn look(&self, again: bool, now: u64) -> Result<()> {
        let mut known = self.known();
        let is_fresh = |checked: u64| checked <= now && now - checked < FRESH;
        if !again && known.checked.is_some_and(is_fresh) {
            return Ok(());
        }
        let failed = |reason: String| say!("updates.no_answer", reason = reason);
        let mut list = Vec::new();
        open(&self.source.list)
            .map_err(failed)?
            .take(MOST_LIST)
            .read_to_end(&mut list)
            .map_err(|error| failed(error.to_string()))?;
        known.release = newest(&list).map_err(failed)?;
        known.checked = Some(now);
        write_json(&self.dir, FILE, &known)
    }

    /// Fetches the package of the release which was found, unless it is here. `go_on` is told how far it is and may stop it.
    pub fn fetch(&self, here: &str, go_on: &mut dyn FnMut(u64, u64, &str) -> bool) -> Result<()> {
        let newer = self
            .known()
            .release
            .filter(|release| is_newer(&release.version, here));
        let release = newer.ok_or_else(|| say!("updates.none"))?;
        let _alone = claim(&self.dir, LOCK)?.ok_or_else(|| say!("updates.busy"))?;
        if self.fetched(&release).is_some() {
            return Ok(());
        }
        // what an older release or a fetching which was cut short has left
        self.clear(None);
        enough_room(self.dir.root(), release.bytes)?;
        let (version, name) = (&release.version, package_name(&release.version));
        let address = format!("{}/v{version}/{name}", self.source.files);
        let failed = |reason: String| say!("updates.not_fetched", version = version, reason = reason);
        let mut from = open(&address).map_err(failed)?;
        let mut to = self.dir.create(&name)?;
        let copied = copy(&mut from, &mut to, release.bytes, &mut |done| {
            go_on(done, release.bytes, &name)
        });
        let Some((bytes, sum)) = copied.map_err(|error| failed(error.to_string()))? else {
            return Err(say!("error.cancelled").into());
        };
        if (bytes, &sum) != (release.bytes, &release.sha256) {
            return Err(say!("updates.damaged", version = version).into());
        }
        to.commit()?;
        // a package of another version would be offered again and again
        let path = self.dir.disk_path(&name)?;
        let inside = look_into(&path);
        if !inside
            .as_ref()
            .is_ok_and(|inside| compare_versions(inside, version).is_eq())
        {
            self.clear(None);
            inside?;
            return Err(say!("updates.damaged", version = version).into());
        }
        Ok(())
    }

    /// The fetched package of a version newer than the one `here`, once more compared with its sum.
    pub fn package(&self, here: &str) -> Result<PathBuf> {
        let newer = self
            .known()
            .release
            .filter(|release| is_newer(&release.version, here));
        let found = newer.and_then(|release| Some((self.fetched(&release)?, release)));
        let (path, release) = found.ok_or_else(|| say!("updates.none"))?;
        let mut file = File::open(&path).map_err(io_failure(&path))?;
        let counted = copy(&mut file, &mut io::sink(), release.bytes, &mut |_| true);
        let counted = counted.map_err(io_failure(&path))?;
        if counted != Some((release.bytes, release.sha256)) {
            drop(file);
            self.clear(None);
            return Err(say!("updates.damaged", version = &release.version).into());
        }
        Ok(path)
    }

    /// Remembers that a version was put in, for the launcher which is opened next.
    pub fn was_installed(&self, version: &str) -> Result<()> {
        let mut known = self.known();
        known.installed = Some(version.to_owned());
        write_json(&self.dir, FILE, &known)
    }

    /// The version which was put in, told once. What was fetched and isn't newer than the one `here` is deleted.
    pub fn take_installed(&self, here: &str) -> Option<String> {
        let mut known = self.known();
        let newer = (known.release.as_ref()).filter(|release| is_newer(&release.version, here));
        let keep = newer.map(|release| package_name(&release.version));
        // not what another window is fetching right now
        if let Ok(Some(_alone)) = claim(&self.dir, LOCK) {
            self.clear(keep.as_deref());
        }
        let installed = known.installed.take()?;
        write_json(&self.dir, FILE, &known).ok()?;
        (installed == here).then_some(installed)
    }

    /// Deletes all packages but this one. What can't be deleted now is tried again the next time.
    fn clear(&self, keep: Option<&str>) {
        for entry in self.dir.list("").unwrap_or_default() {
            let is_ours = [FILE, LOCK].contains(&entry.name.as_str());
            if !entry.is_folder && !is_ours && keep != Some(entry.name.as_str()) {
                let _ = self.dir.remove_file(&entry.name);
            }
        }
    }
}
