// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/gpupolicy.cpp, utilities/gpupolicy.h,
// utilities/crashdump_format.cpp
//! The list of graphics cards and drivers the game has trouble with.
//!
//! A list is a file of JSON, so that it can be changed without a new build. One is a part of the program (`drivers.json` beside
//! this file); a player may put another one, given to them by whoever helps, as `drivers.json` into their folder of settings. The one
//! with the higher version counts. A rule names cards and drivers and says what to expect of them:
//!
//! | Field | |
//! |---|---|
//! | `id` | what tells the rule from others, for the log |
//! | `match.vendor` | `nvidia`, `amd`, `intel`, `apple`, `qualcomm`, `microsoft`, `mesa` |
//! | `match.arch` | generations of NVIDIA: `kepler`, `maxwell`, `pascal`, `volta`, `turing`, `ampere`, `ada`, `blackwell` |
//! | `match.device_ids` | numbers on the PCI bus, `"0x1380"` or `"0x1380-0x13ff"` |
//! | `match.driver_below`, `match.driver_at_least` | versions as the maker numbers them, `"560.00"` |
//! | `match.interface` | `vulkan`, `dx12` or `metal`: only when the game draws by it |
//! | `match.os` | `windows`, `linux` or `macos` |
//! | `action` | `warn`; `unsupported`: may work, but nobody will repair it; `wont_start`: the game can't run there |
//! | `note` | why, in Polish and in English |
//! | `link` | where more is to be read |
//!
//! What a rule leaves out fits everything. A list with a word this version doesn't know is refused as a whole, so that it is never
//! half applied. Differences from the original: `use_opengl` is no action, as there is no second renderer to go to, and a note is in
//! both languages.

use std::cmp::Ordering;

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use super::{Card, Hardware};
use crate::store::read_text;
use crate::text::{Level, Message, Notice, say};

/// The format of the list.
const SCHEMA: &str = "ruszyna.drivers/1";
/// The list which comes with the program.
const OWN: &str = include_str!("drivers.json");
/// The list the player may put into the folder of settings.
const FILE: &str = "drivers.json";
const MOST_RULES: usize = 1000;

/// What is to be expected of a card or a driver, from the least to the worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Something may go wrong.
    Warn,
    /// It may work, but nobody looks after it any more.
    Unsupported,
    /// The game can't run on it.
    WontStart,
}

impl Action {
    /// Its word in the list.
    pub fn word(self) -> &'static str {
        match self {
            Self::Warn => "warn",
            Self::Unsupported => "unsupported",
            Self::WontStart => "wont_start",
        }
    }
}

/// Numbers of cards from the first to the last, as `0x1380-0x13ff`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
struct Devices(u32, u32);

impl TryFrom<String> for Devices {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let hex = |text: &str| {
            let digits = text
                .strip_prefix("0x")
                .or_else(|| text.strip_prefix("0X"))
                .unwrap_or(text);
            let plain = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
            plain.then(|| u32::from_str_radix(digits, 16).ok()).flatten()
        };
        let (first, last) = text.split_once('-').unwrap_or((&text, &text));
        match (hex(first), hex(last)) {
            (Some(first), Some(last)) if first <= last => Ok(Self(first, last)),
            _ => Err(format!(
                "device_ids are \"0x1380\" or \"0x1380-0x13ff\", not {text:?}"
            )),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Match {
    vendor: Option<String>,
    arch: Vec<String>,
    device_ids: Vec<Devices>,
    driver_below: Option<String>,
    driver_at_least: Option<String>,
    interface: Option<String>,
    os: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    pl: String,
    en: String,
}

/// What is known of some cards or drivers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// What tells it from others.
    pub id: String,
    #[serde(rename = "match")]
    fits: Match,
    /// What to expect.
    pub action: Action,
    #[serde(default)]
    note: Note,
    /// Where more is to be read.
    #[serde(default)]
    pub link: Option<String>,
}

/// A list of cards and drivers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriverList {
    schema: String,
    /// The higher one counts.
    pub version: u32,
    /// The day it was made, for whoever reads it.
    #[serde(default)]
    pub issued: String,
    /// What it says.
    pub rules: Vec<Rule>,
}

/// The card a list is asked about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked<'a> {
    /// The number of its maker on the PCI bus.
    pub vendor: u32,
    /// Its own number there.
    pub device: u32,
    /// The version of its driver as its maker numbers it, or as Windows does. Nothing if unknown.
    pub driver: Option<&'a str>,
    /// `vulkan`, `dx12` or `metal`, once the game draws. Before that a rule for one of them doesn't fit.
    pub interface: Option<&'a str>,
    /// `windows`, `linux` or `macos`.
    pub os: &'a str,
}

impl<'a> Asked<'a> {
    /// About a card of this computer.
    pub fn of(card: &'a Card) -> Self {
        Self {
            vendor: card.vendor,
            device: card.device,
            driver: card.driver.as_deref(),
            interface: None,
            os: std::env::consts::OS,
        }
    }
}

impl DriverList {
    /// Reads a list. One with anything this version doesn't know is refused.
    pub fn read(text: &str) -> Result<Self, String> {
        let list: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if list.schema != SCHEMA {
            return Err(format!("the schema is {:?}, and not {SCHEMA:?}", list.schema));
        }
        if list.version == 0 {
            return Err("a version is 1 or more".to_owned());
        }
        if list.rules.len() > MOST_RULES {
            return Err(format!("more than {MOST_RULES} rules"));
        }
        if list.rules.iter().any(|rule| rule.id.trim().is_empty()) {
            return Err("a rule without an id".to_owned());
        }
        Ok(list)
    }

    /// The list which comes with the program.
    pub fn own() -> Self {
        // a test reads it; were it spoilt all the same, no list is better than no game
        Self::read(OWN).unwrap_or(Self {
            schema: SCHEMA.to_owned(),
            version: 1,
            issued: String::new(),
            rules: Vec::new(),
        })
    }

    /// The newer of the own list and the one in the folder of settings, with a word on a file which can't be used.
    pub fn newest(settings: &UserDir) -> (Self, Option<Notice>) {
        let own = Self::own();
        let read = match read_text(settings, FILE) {
            Ok(None) => return (own, None),
            Ok(Some(text)) => Self::read(&text),
            Err(failure) => Err(failure.message.en),
        };
        match read {
            Ok(other) if other.version > own.version => (other, None),
            Ok(_) => (own, None),
            Err(reason) => {
                let message = say!("error.bad_file", file = FILE, reason = reason);
                let level = Level::Warning;
                (own, Some(Notice { level, message }))
            }
        }
    }

    /// The rules which fit a card, the worst first.
    pub fn about(&self, asked: Asked<'_>) -> Vec<&Rule> {
        let mut found: Vec<&Rule> = self.rules.iter().filter(|rule| rule.fits.fits(asked)).collect();
        found.sort_by_key(|rule| std::cmp::Reverse(rule.action));
        found
    }

    /// What the player should know of the cards of a computer. A fault only when no other card is there to draw.
    pub fn notices(&self, hardware: &Hardware) -> Vec<Notice> {
        let worst: Vec<(&Card, &Rule)> = (hardware.cards.iter())
            .filter_map(|card| Some((card, *self.about(Asked::of(card)).first()?)))
            .collect();
        let bad = worst
            .iter()
            .filter(|(_, rule)| rule.action == Action::WontStart)
            .count();
        let real = hardware
            .cards
            .iter()
            .filter(|card| card.kind != super::CardKind::Software);
        let hopeless = bad > 0 && bad == real.count();
        worst
            .into_iter()
            .map(|(card, rule)| rule.notice(&card.name, hopeless))
            .collect()
    }

    /// The same as lines for a log, in English, with every rule which fits.
    pub fn lines(&self, name: &str, asked: Asked<'_>) -> Vec<String> {
        let line = |rule: &Rule| {
            let driver = asked.driver.map(|driver| driver_version(asked.vendor, driver));
            let link = rule
                .link
                .as_deref()
                .map(|link| format!(" {link}"))
                .unwrap_or_default();
            format!(
                "hardware: driver list {}: {name}, driver {}: rule {} ({}): {}{link}",
                self.version,
                driver.as_deref().unwrap_or("unknown"),
                rule.id,
                rule.action.word(),
                rule.note.en
            )
        };
        self.about(asked).into_iter().map(line).collect()
    }
}

impl Rule {
    fn notice(&self, card: &str, hopeless: bool) -> Notice {
        let why = Message {
            key: format!("driver.{}", self.id),
            pl: self.note.pl.clone(),
            en: self.note.en.clone(),
        };
        match self.action {
            Action::WontStart if hopeless => Notice {
                level: Level::Fault,
                message: say!("driver.wont_start", card = card, why = why),
            },
            Action::WontStart => Notice {
                level: Level::Warning,
                message: say!("driver.other_card", card = card, why = why),
            },
            Action::Unsupported => Notice {
                level: Level::Warning,
                message: say!("driver.unsupported", card = card, why = why),
            },
            Action::Warn => Notice {
                level: Level::Warning,
                message: say!("driver.warn", card = card, why = why),
            },
        }
    }
}

impl Match {
    fn fits(&self, asked: Asked<'_>) -> bool {
        let same = |wanted: &Option<String>, is: Option<&str>| {
            (wanted.as_deref()).is_none_or(|wanted| is.is_some_and(|is| wanted.eq_ignore_ascii_case(is)))
        };
        let of_arch = |name: &String| name.eq_ignore_ascii_case(architecture(asked.vendor, asked.device));
        let of_devices = |devices: &Devices| (devices.0..=devices.1).contains(&asked.device);
        same(&self.vendor, Some(vendor_name(asked.vendor)))
            && (self.arch.is_empty() || self.arch.iter().any(of_arch))
            && (self.device_ids.is_empty() || self.device_ids.iter().any(of_devices))
            && same(&self.interface, asked.interface)
            && same(&self.os, Some(asked.os))
            && self.fits_driver(asked)
    }

    fn fits_driver(&self, asked: Asked<'_>) -> bool {
        if self.driver_below.is_none() && self.driver_at_least.is_none() {
            return true;
        }
        // a rule for some drivers says nothing of a driver nobody knows
        let Some(driver) = asked.driver.filter(|driver| !driver.is_empty()) else {
            return false;
        };
        let driver = driver_version(asked.vendor, driver);
        let below = |limit: &String| compare_versions(&driver, limit) == Ordering::Less;
        self.driver_below.as_ref().is_none_or(below) && !self.driver_at_least.as_ref().is_some_and(below)
    }
}

/// The name of a maker in the lists.
fn vendor_name(vendor: u32) -> &'static str {
    match vendor {
        0x10de => "nvidia",
        0x1002 | 0x1022 => "amd",
        0x8086 => "intel",
        0x106b => "apple",
        0x5143 => "qualcomm",
        0x1414 => "microsoft",
        0x10005 => "mesa",
        _ => "unknown",
    }
}

/// The numbers of NVIDIA's chips by generation, the narrow ranges before the wide ones they sit in.
const NVIDIA: [(u32, u32, &str); 14] = [
    (0x1d81, 0x1d81, "volta"),
    (0x1db0, 0x1dbf, "volta"),
    (0x1df0, 0x1df6, "volta"),
    (0x15f0, 0x15ff, "pascal"),
    (0x0f00, 0x12ff, "kepler"),
    (0x1300, 0x14ff, "maxwell"),
    (0x1600, 0x17ff, "maxwell"),
    (0x1b00, 0x1dff, "pascal"),
    (0x1e00, 0x1fff, "turing"),
    (0x2180, 0x21ff, "turing"),
    (0x2000, 0x20ff, "ampere"),
    (0x2200, 0x25ff, "ampere"),
    (0x2600, 0x28ff, "ada"),
    (0x2900, 0x2fff, "blackwell"),
];

/// The generation of a card, `unknown` for one which isn't of NVIDIA or not in the table.
fn architecture(vendor: u32, device: u32) -> &'static str {
    let own = |(first, last, _): &&(u32, u32, &str)| (*first..=*last).contains(&device);
    let found = NVIDIA.iter().find(own).filter(|_| vendor == 0x10de);
    found.map_or("unknown", |(_, _, name)| name)
}

/// The version as the maker numbers it: Windows shows 581.57 of NVIDIA as `32.0.15.8157`.
pub fn driver_version(vendor: u32, version: &str) -> String {
    let made = || {
        let parts: Vec<&str> = version.split('.').collect();
        let &[_, _, third, last] = parts.as_slice() else {
            return None;
        };
        let digits = |part: &&str| !part.is_empty() && part.bytes().all(|digit| digit.is_ascii_digit());
        if vendor != 0x10de || last.len() > 4 || !parts.iter().all(digits) {
            return None;
        }
        let digits = format!("{third}{last:0>4}");
        let digits = digits.get(digits.len().checked_sub(5)?..)?;
        let (major, minor) = digits.split_at_checked(3)?;
        Some(format!("{}.{minor}", major.parse::<u32>().ok()?))
    };
    made().unwrap_or_else(|| version.to_owned())
}

/// Compares versions part by part, as numbers where they are numbers. Missing parts are 0.
pub(crate) fn compare_versions(one: &str, other: &str) -> Ordering {
    let (mut one, mut other) = (one.split('.'), other.split('.'));
    loop {
        let (a, b) = match (one.next(), other.next()) {
            (None, None) => return Ordering::Equal,
            (a, b) => (a.unwrap_or_default(), b.unwrap_or_default()),
        };
        let number = |part: &str| {
            if part.is_empty() {
                Some(0)
            } else {
                part.parse::<u64>().ok()
            }
        };
        let order = match (number(a), number(b)) {
            (Some(a), Some(b)) => a.cmp(&b),
            _ => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::CardKind;

    /// The list of tests/unit/test_gpupolicy.cpp, in our format.
    const LIST: &str = r#"{
      "schema": "ruszyna.drivers/1", "version": 4, "issued": "2026-12-03",
      "rules": [
        {"id": "maxwell-vulkan-old-driver", "action": "wont_start",
         "match": {"vendor": "nvidia", "arch": ["maxwell"], "driver_below": "580.00", "interface": "vulkan"},
         "note": {"pl": "x", "en": "vulkan crashes in the driver before 580"}},
        {"id": "kepler", "match": {"vendor": "nvidia", "arch": ["kepler"]}, "action": "unsupported"},
        {"id": "one-card", "match": {"device_ids": ["0x1c82", "0x2200-0x22ff"], "os": "linux"}, "action": "warn"}
      ]}"#;
    const NV: u32 = 0x10de;

    fn asked<'a>(vendor: u32, device: u32, driver: &'a str, interface: &'a str, os: &'a str) -> Asked<'a> {
        Asked {
            vendor,
            device,
            driver: Some(driver).filter(|driver| !driver.is_empty()),
            interface: Some(interface),
            os,
        }
    }

    #[test]
    fn versions_compare_as_numbers() {
        for (one, other, order) in [
            ("581.57", "580.00", Ordering::Greater),
            ("579.9", "580", Ordering::Less),
            ("580", "580.00", Ordering::Equal),
            ("25.10.1", "25.9.2", Ordering::Greater),
            ("31.0.101.5590", "31.0.101.5590", Ordering::Equal),
            ("", "1", Ordering::Less),
            ("1.beta", "1.alpha", Ordering::Greater),
        ] {
            assert_eq!(compare_versions(one, other), order, "{one} {other}");
        }
    }

    /// tests/unit/test_crashdump_format.cpp
    #[test]
    fn versions_and_generations_as_the_makers_name_them() {
        for (vendor, windows, own) in [
            (NV, "32.0.15.8157", "581.57"),
            (NV, "31.0.15.3623", "536.23"),
            (NV, "30.0.14.9649", "496.49"),
            (NV, "32.0.15.0612", "506.12"),
            (0x1002, "31.0.24027.1012", "31.0.24027.1012"),
            (NV, "garbage", "garbage"),
            (NV, "1.2.3", "1.2.3"),
            (NV, "576.02", "576.02"),
        ] {
            assert_eq!(driver_version(vendor, windows), own, "{windows}");
        }
        for (vendor, device, name) in [
            (NV, 0x2c02, "blackwell"),
            (NV, 0x2684, "ada"),
            (NV, 0x2204, "ampere"),
            (NV, 0x2184, "turing"),
            (NV, 0x1e87, "turing"),
            (NV, 0x1b81, "pascal"),
            (NV, 0x1db6, "volta"),
            (NV, 0x13c2, "maxwell"),
            (NV, 0x0001, "unknown"),
            (0x1002, 0x744c, "unknown"),
        ] {
            assert_eq!(architecture(vendor, device), name, "{device:x}");
        }
    }

    #[test]
    fn the_rules_which_fit() {
        let list = DriverList::read(LIST).unwrap();
        assert_eq!((list.version, list.rules.len()), (4, 3));
        let ids = |asked| {
            list.about(asked)
                .iter()
                .map(|rule| rule.id.as_str())
                .collect::<Vec<_>>()
        };
        let none: [&str; 0] = [];
        assert_eq!(
            ids(asked(NV, 0x13c2, "576.02", "vulkan", "windows")),
            ["maxwell-vulkan-old-driver"]
        );
        // also as Windows numbers it
        assert_eq!(
            ids(asked(NV, 0x13c2, "32.0.15.7602", "vulkan", "windows")),
            ["maxwell-vulkan-old-driver"]
        );
        assert_eq!(ids(asked(NV, 0x13c2, "581.57", "vulkan", "windows")), none);
        assert_eq!(ids(asked(NV, 0x13c2, "576.02", "dx12", "windows")), none);
        // a driver nobody knows isn't taken for an old one
        assert_eq!(ids(asked(NV, 0x13c2, "", "vulkan", "windows")), none);
        assert_eq!(ids(asked(NV, 0x1004, "474.89", "dx12", "windows")), ["kepler"]);
        assert_eq!(ids(asked(NV, 0x1c82, "", "vulkan", "linux")), ["one-card"]);
        assert_eq!(ids(asked(0x1002, 0x2205, "", "vulkan", "linux")), ["one-card"]);
        assert_eq!(ids(asked(NV, 0x1c82, "", "vulkan", "windows")), none);
    }

    #[test]
    fn a_list_which_is_not_understood_is_refused_whole() {
        let with = |rule: &str| format!(r#"{{"schema":"ruszyna.drivers/1","version":1,"rules":[{rule}]}}"#);
        let mut wrong = vec![
            "not json".to_owned(),
            r#"{"schema":"ruszyna.drivers/2","version":1,"rules":[]}"#.to_owned(),
            r#"{"schema":5,"version":1,"rules":[]}"#.to_owned(),
            r#"{"schema":"ruszyna.drivers/1","rules":[]}"#.to_owned(),
            r#"{"schema":"ruszyna.drivers/1","version":0,"rules":[]}"#.to_owned(),
            r#"{"schema":"ruszyna.drivers/1","version":1,"issued":20261204,"rules":[]}"#.to_owned(),
        ];
        wrong.extend(
            [
                r#"{"id":"x","match":{},"action":"reboot"}"#,
                r#"{"id":"x","match":{"vram_below":1},"action":"warn"}"#,
                r#"{"id":"x","match":{"device_ids":["0x20-0x10"]},"action":"warn"}"#,
                r#"{"id":"x","match":{"device_ids":["0x+1"]},"action":"warn"}"#,
                r#"{"id":"x","match":{"device_ids":"0x1380"},"action":"warn"}"#,
                r#"{"id":"x","match":{"arch":"maxwell"},"action":"warn"}"#,
                r#"{"id":"x","match":{"vendor":4318},"action":"unsupported"}"#,
                r#"{"id":"x","match":{"driver_below":580},"action":"warn"}"#,
                r#"{"match":{},"action":"warn"}"#,
                r#"{"id":"","match":{},"action":"warn"}"#,
                r#"{"id":"x","action":"warn"}"#,
                r#"{"id":"x","match":{},"action":"warn","note":["no"]}"#,
            ]
            .map(with),
        );
        for text in wrong {
            assert!(DriverList::read(&text).is_err(), "{text}");
        }
        // an empty list is a list: there is nothing to say
        assert!(DriverList::read(&with("")).unwrap().rules.is_empty());
    }

    #[test]
    fn our_own_list() {
        let list = DriverList::read(OWN).unwrap();
        assert_eq!(list, DriverList::own());
        for rule in &list.rules {
            assert!(
                !rule.note.pl.is_empty() && !rule.note.en.is_empty(),
                "{}",
                rule.id
            );
            assert_ne!(rule.fits, Match::default(), "{} fits everything", rule.id);
        }
        let worst = |vendor, device, driver, os| {
            let found = list.about(asked(vendor, device, driver, "vulkan", os));
            found.first().map(|rule| rule.action)
        };
        const INTEL: u32 = 0x8086;
        // HD 3000, HD 4000, and HD 4600 with a driver from before and after DirectX 12 was switched off
        assert_eq!(
            worst(INTEL, 0x0116, "9.17.10.4459", "windows"),
            Some(Action::WontStart)
        );
        assert_eq!(
            worst(INTEL, 0x0162, "10.18.10.5161", "windows"),
            Some(Action::WontStart)
        );
        assert_eq!(
            worst(INTEL, 0x0412, "20.19.15.5171", "windows"),
            Some(Action::WontStart)
        );
        assert_eq!(worst(INTEL, 0x0412, "20.19.15.4835", "windows"), None);
        // Mesa has Vulkan for them
        assert_eq!(worst(INTEL, 0x0162, "", "linux"), None);
        assert_eq!(
            worst(0x1002, 0x68b8, "15.301.1901.0", "windows"),
            Some(Action::WontStart)
        );
        assert_eq!(worst(NV, 0x1004, "474.89", "windows"), Some(Action::Unsupported));
        // UHD 630, Radeon HD 7850 and RX 6600, GTX 970, RTX 3060
        for (vendor, device) in [
            (INTEL, 0x3e92),
            (0x1002, 0x6819),
            (0x1002, 0x73ff),
            (NV, 0x13c2),
            (NV, 0x2503),
        ] {
            assert_eq!(
                worst(vendor, device, "31.0.15.3623", "windows"),
                None,
                "{device:x}"
            );
        }
    }

    #[test]
    fn one_good_card_is_enough() {
        let list = DriverList::read(
            r#"{"schema":"ruszyna.drivers/1","version":1,"rules":[{"id":"x","match":{"device_ids":["0x1"]},"action":"wont_start"}]}"#,
        )
        .unwrap();
        let card = |device| Card {
            name: format!("Card {device}"),
            device,
            kind: CardKind::Discrete,
            ..Card::default()
        };
        let levels = |cards| {
            let hardware = Hardware {
                cards,
                ..Hardware::default()
            };
            let notices = list.notices(&hardware);
            notices.iter().map(|notice| notice.level).collect::<Vec<_>>()
        };
        assert_eq!(levels(vec![card(1)]), [Level::Fault]);
        assert_eq!(levels(vec![card(1), card(2)]), [Level::Warning]);
        assert!(levels(vec![card(2)]).is_empty() && levels(Vec::new()).is_empty());
    }

    #[test]
    fn the_newer_list_counts() {
        let folder = tempfile::tempdir().unwrap();
        let dir = UserDir::open(&folder.path().join("settings"), &[]).unwrap();
        assert_eq!(DriverList::newest(&dir), (DriverList::own(), None));
        dir.write(FILE, LIST.as_bytes()).unwrap();
        assert_eq!(DriverList::newest(&dir).0.version, 4);
        dir.write(FILE, br#"{"schema":"ruszyna.drivers/1","version":1,"rules":[]}"#)
            .unwrap();
        assert_eq!(DriverList::newest(&dir).0, DriverList::own());
        dir.write(FILE, b"{").unwrap();
        let (list, notice) = DriverList::newest(&dir);
        assert_eq!(
            (list, notice.unwrap().message.key.as_str()),
            (DriverList::own(), "error.bad_file")
        );
    }

    proptest::proptest! {
        #[test]
        fn garbage_does_no_harm(text in ".{0,200}", device in ".{0,20}", version in "[0-9.a-zł]{0,24}") {
            let _ = DriverList::read(&text);
            let _ = Devices::try_from(device);
            let _ = driver_version(NV, &version);
            proptest::prop_assert_eq!(compare_versions(&version, &version), Ordering::Equal);
        }
    }
}
