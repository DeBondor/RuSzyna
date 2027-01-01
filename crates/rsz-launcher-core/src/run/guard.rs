// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/drivercrashguard.cpp
//! Protection from crashes in the driver of the graphics card.
//!
//! Before the driver gets something to prepare, its name is on the disk; when the process dies there, the next one knows what
//! it was. After the second time in the same place it isn't prepared any more with this version of the driver, and the game
//! goes on without that effect. Once isn't enough: the player may have ended the program, or the power failed.

use std::collections::BTreeSet;

use rsz_vfs::UserDir;

use crate::store::read_text;
use crate::system::Hardware;
use crate::text::{Message, Result, say};

const CRASHED: &str = "driver_crashes.txt";
const SUSPECTS: &str = "driver_suspects.txt";
const ATTEMPT: &str = "driver_attempt.txt";
const LAST: &str = "driver_last.txt";

/// What became of something the driver was to prepare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome<T> {
    /// It is ready.
    Made(T),
    /// It wasn't even tried: the driver crashes on it.
    Skipped,
}

/// The guard, one for a graphics card with its driver.
#[derive(Debug)]
pub struct DriverGuard {
    dir: UserDir,
    driver: String,
    crashed: BTreeSet<String>,
    suspects: BTreeSet<String>,
}

/// As one field of a line.
fn field(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

type Records = Vec<(String, String)>;

fn read(dir: &UserDir, file: &str) -> Result<Records> {
    let text = read_text(dir, file)?.unwrap_or_default();
    let records = text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(_, key)| !key.is_empty());
    Ok(records
        .map(|(driver, key)| (driver.to_owned(), key.to_owned()))
        .collect())
}

fn write(dir: &UserDir, file: &str, records: &Records) -> Result<()> {
    let text: String = records
        .iter()
        .map(|(driver, key)| format!("{driver}\t{key}\n"))
        .collect();
    Ok(dir.write(file, text.as_bytes())?)
}

impl DriverGuard {
    /// Reads what is known of a driver. `driver` has its version in it, so that a new one is tried again.
    pub fn open(dir: UserDir, driver: &str) -> Result<Self> {
        let driver = field(driver);
        let of = |records: Records| -> BTreeSet<String> {
            records
                .into_iter()
                .filter(|(known, _)| *known == driver)
                .map(|(_, key)| key)
                .collect()
        };
        let mut guard = Self {
            crashed: of(read(&dir, CRASHED)?),
            suspects: of(read(&dir, SUSPECTS)?),
            driver,
            dir,
        };
        // what the run before was at when it ended; that of another driver doesn't matter any more
        for (driver, key) in read(&guard.dir, ATTEMPT)? {
            if driver != guard.driver || guard.crashed.contains(&key) {
                continue;
            }
            if guard.suspects.contains(&key) {
                guard.add(CRASHED, &key)?;
                guard.clear_suspect(&key)?;
                guard.crashed.insert(key);
            } else {
                guard.add(SUSPECTS, &key)?;
                guard.suspects.insert(key);
            }
        }
        guard.end_attempt()?;
        guard.dir.write(LAST, guard.driver.as_bytes())?;
        Ok(guard)
    }

    /// Whether the driver is already known to crash on `key`.
    pub fn is_crashed(&self, key: &str) -> bool {
        self.crashed.contains(&field(key))
    }

    /// Lets the driver prepare something, unless it is known to crash on it.
    pub fn run<T>(&mut self, key: &str, make: impl FnOnce() -> T) -> Result<Outcome<T>> {
        let key = field(key);
        if self.crashed.contains(&key) {
            return Ok(Outcome::Skipped);
        }
        write(&self.dir, ATTEMPT, &vec![(self.driver.clone(), key.clone())])?;
        let made = make();
        self.clear_suspect(&key)?;
        self.end_attempt()?;
        Ok(Outcome::Made(made))
    }

    /// What isn't prepared any more with this driver.
    pub fn crashed(&self) -> impl Iterator<Item = &str> {
        self.crashed.iter().map(String::as_str)
    }

    /// What any driver has crashed on, for a list of what is wrong.
    pub fn known(dir: &UserDir) -> Result<Vec<String>> {
        let names: BTreeSet<String> = read(dir, CRASHED)?.into_iter().map(|(_, key)| key).collect();
        Ok(names.into_iter().collect())
    }

    /// What the current driver and build have crashed on. Returns empty once either the graphics driver or the game version has
    /// changed since the last run, so updates clear old warnings by themselves.
    pub fn known_current(dir: &UserDir, hardware: &Hardware, build: &str) -> Result<Vec<String>> {
        let records = read(dir, CRASHED)?;
        if records.is_empty() {
            return Ok(Vec::new());
        }
        let last = read_text(dir, LAST)?
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        let Some(last) = last else {
            let names: BTreeSet<String> = records.into_iter().map(|(_, key)| key).collect();
            return Ok(names.into_iter().collect());
        };
        if let Some(recorded_build) = part_after(&last, "build ")
            && !build.is_empty()
            && recorded_build != build
        {
            return Ok(Vec::new());
        }
        if let Some(recorded_driver) = part_after(&last, "driver ") {
            let current_drivers: Vec<&str> = hardware
                .cards
                .iter()
                .filter_map(|card| card.driver.as_deref())
                .filter(|driver| !driver.is_empty())
                .collect();
            if !current_drivers.is_empty() && !current_drivers.contains(&recorded_driver) {
                return Ok(Vec::new());
            }
        }
        let names: BTreeSet<String> = records
            .into_iter()
            .filter(|(driver, _)| *driver == last)
            .map(|(_, key)| key)
            .collect();
        Ok(names.into_iter().collect())
    }

    /// Forgets everything known of all drivers, so that all is tried again.
    pub fn forget(dir: &UserDir) -> Result<()> {
        for file in [CRASHED, SUSPECTS, ATTEMPT, LAST] {
            if dir.exists(file) {
                dir.remove_file(file)?;
            }
        }
        Ok(())
    }

    fn add(&self, file: &str, key: &str) -> Result<()> {
        let mut records = read(&self.dir, file)?;
        records.push((self.driver.clone(), key.to_owned()));
        write(&self.dir, file, &records)
    }

    fn clear_suspect(&mut self, key: &str) -> Result<()> {
        if !self.suspects.remove(key) {
            return Ok(());
        }
        let mut records = read(&self.dir, SUSPECTS)?;
        records.retain(|(driver, known)| *driver != self.driver || known != key);
        write(&self.dir, SUSPECTS, &records)
    }

    fn end_attempt(&self) -> Result<()> {
        if self.dir.exists(ATTEMPT) {
            self.dir.remove_file(ATTEMPT)?;
        }
        Ok(())
    }
}

/// Finds a ` | <prefix><value>` segment inside a recorded driver string.
fn part_after<'a>(driver: &'a str, prefix: &str) -> Option<&'a str> {
    driver
        .split(" | ")
        .find_map(|part| part.strip_prefix(prefix))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Strips a trailing 16-hex-digit program hash from a guard key (`"sky volume 0123456789abcdef"` -> `"sky volume"`).
pub fn effect_name(key: &str) -> &str {
    let trimmed = key.trim();
    if let Some((head, tail)) = trimmed.rsplit_once(' ')
        && !head.is_empty()
        && tail.len() == 16
        && tail.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return head;
    }
    trimmed
}

/// A human-readable name of a guarded effect in Polish and English.
pub fn effect_label(key: &str) -> Message {
    match effect_name(key) {
        "picture" => say!("setting.graphics.picture"),
        "upscaling" => say!("setting.graphics.upscaling"),
        "sky volume" => say!("setting.graphics.air"),
        "particles" => say!("setting.graphics.particles"),
        "nature" => say!("setting.graphics.nature"),
        "ground" => say!("setting.graphics.snow_and_water"),
        "lamps" => say!("setting.graphics.lamp_light"),
        "windscreen" => say!("setting.graphics.windscreen"),
        "contact shadows" => say!("effect.contact_shadows"),
        "line dust" => say!("setting.graphics.line_dust"),
        "frame generation" => say!("setting.graphics.frame_generation"),
        "ray tracing" => say!("setting.graphics.ray_tracing"),
        "scene" => say!("effect.scene"),
        other => Message::plain(other),
    }
}

/// Joins the deduplicated names of left-out effects into a single bilingual message.
pub fn effects_message<S: AsRef<str>>(keys: &[S]) -> Message {
    let mut seen = BTreeSet::new();
    let mut en = Vec::new();
    let mut pl = Vec::new();
    for key in keys {
        let name = effect_name(key.as_ref());
        if !name.is_empty() && seen.insert(name.to_owned()) {
            let label = effect_label(name);
            en.push(label.en);
            pl.push(label.pl);
            if en.len() >= 8 {
                break;
            }
        }
    }
    Message {
        key: "plain".to_owned(),
        en: en.join(", "),
        pl: pl.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/unit/test_driver_crash_guard.cpp
    #[test]
    fn after_two_crashes_in_one_place_it_is_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let dir = UserDir::open(&folder.path().join("guard"), &[]).unwrap();
        let open = |driver: &str| DriverGuard::open(dir.clone(), driver).unwrap();
        // the process dies while the driver works
        let dies = |driver: &str, key: &str| {
            let guard = open(driver);
            write(&guard.dir, ATTEMPT, &vec![(guard.driver.clone(), field(key))]).unwrap();
        };
        let mut guard = open("card 1.0");
        assert_eq!(guard.run("fog", || 7).unwrap(), Outcome::Made(7));
        assert!(!dir.exists(ATTEMPT));

        dies("card 1.0", "fog\twith tabs");
        let mut guard = open("card 1.0");
        assert!(guard.suspects.contains("fog with tabs"));
        // it goes well this time, so it was something else
        assert_eq!(guard.run("fog\twith tabs", || 1).unwrap(), Outcome::Made(1));
        assert!(open("card 1.0").suspects.is_empty());

        dies("card 1.0", "fog");
        dies("card 1.0", "fog");
        let mut guard = open("card 1.0");
        assert_eq!(
            guard.run("fog", || panic!("not again")).unwrap(),
            Outcome::<()>::Skipped
        );
        assert_eq!(guard.crashed().collect::<Vec<_>>(), ["fog"]);
        assert_eq!(guard.run("rain", || 2).unwrap(), Outcome::Made(2));
        // another version of the driver may have it mended
        let mut newer = open("card 1.1");
        assert_eq!(newer.run("fog", || 3).unwrap(), Outcome::Made(3));
        // the attempt of another driver says nothing of this one
        dies("card 1.0", "snow");
        assert!(open("card 1.1").suspects.is_empty());
        assert!(!dir.exists(ATTEMPT));
        DriverGuard::forget(&dir).unwrap();
        assert_eq!(open("card 1.0").crashed().count(), 0);
    }

    #[test]
    fn broken_records_are_passed_over() {
        let folder = tempfile::tempdir().unwrap();
        let dir = UserDir::open(&folder.path().join("guard"), &[]).unwrap();
        dir.write(CRASHED, b"no tab\ncard\t\n\tkey\ncard\tok\r\n\xff\xfe\n")
            .unwrap();
        let guard = DriverGuard::open(dir, "card").unwrap();
        assert_eq!(guard.crashed().collect::<Vec<_>>(), ["ok"]);
        assert!(guard.is_crashed("ok"));
        assert!(!guard.is_crashed("other"));
    }

    #[test]
    fn effect_names_and_driver_updates_are_handled() {
        assert_eq!(effect_name("sky volume 0123456789abcdef"), "sky volume");
        assert_eq!(effect_name("windscreen fedcba9876543210"), "windscreen");
        assert_eq!(effect_name("shadows"), "shadows");
        let label = effect_label("windscreen 0123456789abcdef");
        assert_eq!(
            (label.en.as_str(), label.pl.as_str()),
            ("Windscreen", "Szyba kabiny")
        );
        let contact = effect_label("contact shadows 0123456789abcdef");
        assert_eq!(
            (contact.en.as_str(), contact.pl.as_str()),
            ("Contact shadows", "Cienie stykowe")
        );
        let list = effects_message(&[
            "windscreen 0123456789abcdef".to_owned(),
            "windscreen fedcba9876543210".to_owned(),
            "sky volume aaaaaaaaaaaaaaaa".to_owned(),
        ]);
        assert_eq!(list.en, "Windscreen, Clouds and fog in depth");
        assert_eq!(list.pl, "Szyba kabiny, Chmury i mgła z głębią");

        let folder = tempfile::tempdir().unwrap();
        let dir = UserDir::open(&folder.path().join("guard"), &[]).unwrap();
        let driver = "vulkan 1002:7550 Card | driver 32.0.31044.16 | build 0.1.0";
        dir.write(
            CRASHED,
            format!("{driver}\twindscreen 0123456789abcdef\n").as_bytes(),
        )
        .unwrap();
        let _ = DriverGuard::open(dir.clone(), driver).unwrap();
        let mut hardware = Hardware::default();
        hardware.cards.push(crate::system::Card {
            name: "Card".into(),
            driver: Some("32.0.31044.16".into()),
            ..crate::system::Card::default()
        });
        assert_eq!(
            DriverGuard::known_current(&dir, &hardware, "0.1.0").unwrap(),
            ["windscreen 0123456789abcdef"]
        );
        // game update clears the warning
        assert!(
            DriverGuard::known_current(&dir, &hardware, "0.2.0")
                .unwrap()
                .is_empty()
        );
        // driver update clears the warning
        hardware.cards[0].driver = Some("32.0.32000.0".into());
        assert!(
            DriverGuard::known_current(&dir, &hardware, "0.1.0")
                .unwrap()
                .is_empty()
        );
    }
}
