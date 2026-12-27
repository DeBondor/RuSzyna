// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/hardwareinfo.cpp, utilities/hardwareprobe.cpp
//! The computer: its processor, memory, graphics cards with their drivers, and the room on its disks.
//!
//! The names and figures come from the system, never from starting the graphics, so asking is quick and can't fail in a driver.

mod cards;
pub mod drivers;
mod gpu;

use std::path::Path;

use serde::{Deserialize, Serialize};
use sysinfo::{CpuRefreshKind, Disks, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub use gpu::CardKind;

use crate::date::Date;
use crate::text::{Level, Message, Notice, Value, say};

/// A driver older than this, in days, gets a warning.
const OLD_DRIVER: i64 = 3 * 365;
/// Below this much memory a large scenery goes to the disk.
const LITTLE_MEMORY: u64 = 7 << 30;
/// Below this much of its own memory a card can't hold the usual textures.
const SMALL_CARD: u64 = 1900 << 20;

/// A graphics card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// Its name, as the driver gives it.
    pub name: String,
    /// The number of its maker on the PCI bus, 0 if unknown.
    pub vendor: u32,
    /// Its own number there, 0 if unknown.
    pub device: u32,
    /// What it is.
    pub kind: CardKind,
    /// Its own memory in bytes, if known.
    pub memory: Option<u64>,
    /// The version of its driver.
    pub driver: Option<String>,
    /// When the driver was made.
    pub driver_date: Option<Date>,
}

/// What the computer is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hardware {
    /// The system and its version.
    pub system: String,
    /// The name of the processor.
    pub processor: String,
    /// Its cores, 0 if unknown.
    pub cores: usize,
    /// How many threads it runs at once.
    pub threads: usize,
    /// Whether it knows AVX2, which the original MaSzyna needs. RuSzyna doesn't.
    pub avx2: bool,
    /// The memory in bytes, 0 if unknown.
    pub memory: u64,
    /// The memory nobody uses now.
    pub free_memory: u64,
    /// The graphics cards.
    pub cards: Vec<Card>,
}

impl Hardware {
    /// Asks the system.
    pub fn of_this_computer() -> Self {
        let mut system = System::new();
        system.refresh_memory();
        // only the names: how busy it is takes a while to find out
        system.refresh_cpu_list(CpuRefreshKind::nothing());
        let processor = system
            .cpus()
            .first()
            .map(|cpu| tidy(cpu.brand()))
            .unwrap_or_default();
        Self {
            system: System::long_os_version().unwrap_or_else(|| std::env::consts::OS.to_owned()),
            processor,
            cores: System::physical_core_count().unwrap_or(0),
            threads: system.cpus().len(),
            avx2: crate::classic::has_avx2(),
            memory: system.total_memory(),
            free_memory: system.available_memory(),
            cards: cards::list(),
        }
    }

    /// Only the cards, which are known at once; the rest of the computer takes some tenths of a second.
    pub fn cards_of_this_computer() -> Vec<Card> {
        cards::list()
    }

    /// The card a game should run on: one with a memory of its own before the others.
    pub fn best_card(&self) -> Option<&Card> {
        self.cards.iter().max_by_key(|card| {
            let order = match card.kind {
                CardKind::Software => 0,
                CardKind::Integrated => 1,
                CardKind::Unknown => 2,
                CardKind::Discrete => 3,
            };
            (order, card.memory)
        })
    }

    /// For a log or a report, in English. Every line begins the same, so that all are found at once.
    pub fn lines(&self) -> Vec<String> {
        let avx2 = if self.avx2 { "yes" } else { "no" };
        let mut lines = vec![
            format!("hardware: system: {}", self.system),
            format!(
                "hardware: cpu: {}, {} cores, {} threads, avx2 {avx2}",
                if self.processor.is_empty() {
                    "unknown"
                } else {
                    &self.processor
                },
                self.cores,
                self.threads
            ),
            format!(
                "hardware: ram: {} total, {} available",
                size(self.memory).en,
                size(self.free_memory).en
            ),
        ];
        for (number, card) in self.cards.iter().enumerate() {
            let memory = card
                .memory
                .map_or_else(|| "unknown memory".to_owned(), |memory| size(memory).en);
            let driver = card.driver.as_deref().unwrap_or("unknown");
            let date = card
                .driver_date
                .map(|date| format!(" of {date}"))
                .unwrap_or_default();
            lines.push(format!(
                "hardware: gpu {number}: {} (vendor 0x{:04x}, device 0x{:04x}), {memory}, {:?}, driver {driver}{date}",
                card.name, card.vendor, card.device, card.kind
            ));
        }
        lines
    }

    /// A word on the card the game draws with, `renderer` being what the game calls it, when the computer has a better one: on a
    /// laptop the system often picks the weak one.
    pub fn drawn_by(&self, renderer: &str) -> Option<Notice> {
        let simple = |text: &str| -> String {
            let text = text.to_lowercase().replace("(r)", "").replace("(tm)", "");
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let drawn = simple(renderer);
        let cards = || self.cards.iter().filter(|card| !simple(&card.name).is_empty());
        // of two names of which one holds the other the longer one is meant
        let own = cards()
            .filter(|card| drawn.contains(&simple(&card.name)))
            .max_by_key(|card| card.name.len());
        let kind = own.map_or_else(|| gpu::classify(0, renderer), |card| card.kind);
        let weak = own.map_or(renderer, |card| &card.name);
        let strong = cards().find(|card| card.kind == CardKind::Discrete);
        match (kind, strong) {
            (CardKind::Software | CardKind::Integrated, Some(strong)) => Some(Notice {
                level: Level::Warning,
                message: say!("hardware.weak_in_use", strong = &strong.name, weak = weak),
            }),
            (CardKind::Software, None) => Some(Notice {
                level: Level::Fault,
                message: say!("hardware.no_driver"),
            }),
            _ => None,
        }
    }

    /// What of the computer may trouble the game, `today` being the day it is.
    pub fn notices(&self, today: Date) -> Vec<Notice> {
        let mut notices = Vec::new();
        let mut tell = |level, message| notices.push(Notice { level, message });
        if self.memory != 0 && self.memory < LITTLE_MEMORY {
            tell(
                Level::Warning,
                say!("hardware.little_memory", size = size(self.memory)),
            );
        }
        let real = || self.cards.iter().filter(|card| card.kind != CardKind::Software);
        if !self.cards.is_empty() && real().next().is_none() {
            tell(Level::Fault, say!("hardware.no_driver"));
        }
        for card in real() {
            let age = card.driver_date.map(|date| today.days() - date.days());
            if let (Some(date), Some(age)) = (card.driver_date, age)
                && age > OLD_DRIVER
            {
                let page = gpu::driver_page(card.vendor).unwrap_or("-");
                let years = Value::Decimal(age as f64 / 365.25, 0);
                tell(
                    Level::Warning,
                    say!(
                        "hardware.old_driver",
                        card = &card.name,
                        date = date.to_string(),
                        years = years,
                        page = page
                    ),
                );
            }
        }
        let own = real().find(|card| card.kind == CardKind::Discrete);
        let shared = real().find(|card| card.kind == CardKind::Integrated);
        match (own, shared) {
            (Some(own), Some(shared)) => {
                tell(
                    Level::Note,
                    say!("hardware.two_cards", strong = &own.name, weak = &shared.name),
                );
            }
            (None, Some(shared)) => tell(Level::Note, say!("hardware.weak_card", card = &shared.name)),
            (Some(own), None) => {
                if let Some(memory) = own.memory.filter(|memory| *memory < SMALL_CARD) {
                    tell(
                        Level::Note,
                        say!("hardware.small_card", card = &own.name, size = size(memory)),
                    );
                }
            }
            (None, None) => {}
        }
        notices
    }
}

/// The language of the system, as `pl_PL` or `en-US`, if it says.
pub fn language() -> Option<String> {
    #[cfg(windows)]
    {
        let place = windows_registry::CURRENT_USER
            .open(r"Control Panel\International")
            .ok()?;
        place.get_string("LocaleName").ok()
    }
    #[cfg(not(windows))]
    {
        let set = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        set("LC_ALL")
            .or_else(|| set("LC_MESSAGES"))
            .or_else(|| set("LANG"))
    }
}

/// A size for a person to read: `512 MiB`, `7.9 GiB`, and `7,9 GiB` in Polish.
pub fn size(bytes: u64) -> Message {
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    let en = if bytes < MIB {
        format!("{} KiB", bytes.div_ceil(1 << 10))
    } else if bytes < GIB {
        format!("{} MiB", (bytes + MIB / 2) / MIB)
    } else {
        format!("{:.1} GiB", bytes as f64 / GIB as f64)
    };
    Message {
        key: String::new(),
        pl: en.replace('.', ","),
        en,
    }
}

/// Without the padding which processors put into their names.
fn tidy(name: &str) -> String {
    let name = name.split('\0').next().unwrap_or_default();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How much room there is on the disk of a path, in bytes. `None` when the system doesn't say.
pub fn free_space(path: &Path) -> Option<u64> {
    let path = std::fs::canonicalize(path).ok()?;
    // Windows writes the canonical path of a disk as `\\?\D:\`
    let text = path.to_string_lossy();
    let path = Path::new(text.strip_prefix(r"\\?\").unwrap_or(&text)).to_owned();
    let disks = Disks::new_with_refreshed_list();
    let of_path = disks
        .list()
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()));
    of_path
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| disk.available_space())
}

/// Whether a process of this number runs, and began not later than `at`, seconds since 1970: numbers are given again.
pub(crate) fn is_running(pid: u32, at: u64) -> bool {
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    system
        .process(pid)
        .is_some_and(|process| process.start_time() <= at.saturating_add(5))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, vendor: u32) -> Card {
        Card {
            name: name.to_owned(),
            vendor,
            kind: gpu::classify(vendor, name),
            ..Card::default()
        }
    }

    fn keys(cards: Vec<Card>) -> Vec<String> {
        let hardware = Hardware {
            cards,
            memory: 16 << 30,
            ..Hardware::default()
        };
        let notices = hardware.notices(Date::parse("2026-12-22").unwrap());
        notices.into_iter().map(|notice| notice.message.key).collect()
    }

    /// tests/unit/test_hardware_info.cpp, by the cards there are and not by the one the game got
    #[test]
    fn what_may_trouble_the_game() {
        let intel = || card("Intel(R) UHD Graphics 630", 0x8086);
        let nvidia = || card("NVIDIA GeForce GTX 1650", 0x10de);
        assert_eq!(keys(vec![intel(), nvidia()]), ["hardware.two_cards"]);
        assert_eq!(keys(vec![intel()]), ["hardware.weak_card"]);
        assert!(keys(vec![nvidia()]).is_empty() && keys(vec![]).is_empty());
        assert_eq!(
            keys(vec![card("Microsoft Basic Render Driver", 0x1414)]),
            ["hardware.no_driver"]
        );
        assert_eq!(
            keys(vec![Card {
                memory: Some(1 << 30),
                ..nvidia()
            }]),
            ["hardware.small_card"]
        );
        let old = |date| Card {
            driver_date: Date::parse(date),
            ..nvidia()
        };
        assert_eq!(keys(vec![old("2021-02-03")]), ["hardware.old_driver"]);
        assert!(keys(vec![old("2025-02-03")]).is_empty());

        let hardware = Hardware {
            cards: vec![intel(), nvidia()],
            memory: 4 << 30,
            ..Hardware::default()
        };
        assert_eq!(hardware.best_card().unwrap().name, "NVIDIA GeForce GTX 1650");
        let notices = hardware.notices(Date::parse("2026-12-22").unwrap());
        assert_eq!(notices[0].message.key, "hardware.little_memory");
        assert!(hardware.lines().iter().all(|line| line.starts_with("hardware: ")));
    }

    /// tests/unit/test_hardware_info.cpp: the warnings of the graphics card in use
    #[test]
    fn the_card_which_draws() {
        let intel = card("Intel(R) UHD Graphics 630", 0x8086);
        let nvidia = card("NVIDIA GeForce GTX 1650", 0x10de);
        let key = |cards: &[&Card], renderer: &str| {
            let hardware = Hardware {
                cards: cards.iter().map(|card| (*card).clone()).collect(),
                ..Hardware::default()
            };
            hardware.drawn_by(renderer).map(|notice| notice.message.key)
        };
        let weak = Some("hardware.weak_in_use".to_owned());
        assert_eq!(
            key(&[&intel, &nvidia], "Intel(R)  UHD Graphics 630 (Vulkan)"),
            weak
        );
        assert_eq!(key(&[&intel, &nvidia], "NVIDIA GeForce GTX 1650, Dx12"), None);
        assert_eq!(key(&[&intel], "Intel UHD Graphics 630"), None);
        assert_eq!(key(&[&nvidia], "Microsoft Basic Render Driver"), weak);
        assert_eq!(
            key(&[], "llvmpipe (LLVM 15.0.7, 256 bits)").as_deref(),
            Some("hardware.no_driver")
        );
        assert_eq!(key(&[&nvidia], ""), None);
    }

    #[test]
    fn sizes_and_names() {
        let sizes = [0, 1500, 128 << 20, 1023 << 20, 1 << 30, 12 << 30, 17_058_000_000].map(size);
        assert_eq!(sizes[6].pl, "15,9 GiB");
        assert_eq!(
            sizes.map(|size| size.en),
            [
                "0 KiB", "2 KiB", "128 MiB", "1023 MiB", "1.0 GiB", "12.0 GiB", "15.9 GiB"
            ]
        );
        assert_eq!(
            tidy("       Intel(R) Core(TM) i5-4430 CPU @ 3.00GHz"),
            "Intel(R) Core(TM) i5-4430 CPU @ 3.00GHz"
        );
        assert_eq!(
            tidy("AMD Ryzen 5 5600X 6-Core Processor             \0x"),
            "AMD Ryzen 5 5600X 6-Core Processor"
        );
        assert_eq!(tidy(""), "");
    }

    #[test]
    fn this_computer_says_something() {
        let hardware = Hardware::of_this_computer();
        assert!(hardware.memory > 0 && hardware.threads > 0, "{hardware:?}");
        assert!(free_space(&std::env::temp_dir()).is_some_and(|space| space > 0));
        assert!(free_space(Path::new("no such folder")).is_none());
        let now = crate::date::now();
        assert!(is_running(std::process::id(), now));
        // somebody else has the number now
        assert!(!is_running(std::process::id(), 1000));
    }
}
