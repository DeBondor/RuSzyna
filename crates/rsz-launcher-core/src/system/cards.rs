// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/hardwareprobe.cpp
//! The graphics cards the system knows of.
//!
//! The original asks DXGI, which needs `unsafe`; the registry has the same names and the driver besides.

use super::Card;
#[cfg(not(windows))]
use super::gpu::classify;

/// The most cards looked at.
const MOST: usize = 16;

#[cfg(windows)]
pub(super) fn list() -> Vec<Card> {
    use windows_registry::LOCAL_MACHINE;

    use super::{gpu::classify, tidy};
    // the cards in use now; the list of all drivers has also those which were taken out years ago
    let Ok(map) = LOCAL_MACHINE.open(r"HARDWARE\DEVICEMAP\VIDEO") else {
        return Vec::new();
    };
    let mut cards: Vec<Card> = Vec::new();
    let mut seen = Vec::new();
    for (name, _) in map.values().into_iter().flatten().take(200) {
        let Some(place) = map
            .get_string(&name)
            .ok()
            .filter(|_| name.starts_with(r"\Device\Video"))
        else {
            continue;
        };
        const ROOT: &str = r"\Registry\Machine\";
        let Some(place) = place
            .get(ROOT.len()..)
            .filter(|_| place.is_char_boundary(ROOT.len()))
        else {
            continue;
        };
        let Ok(key) = LOCAL_MACHINE.open(place) else {
            continue;
        };
        let text = |name: &str| {
            key.get_string(name)
                .ok()
                .map(|text| tidy(&text))
                .filter(|text| !text.is_empty())
        };
        let Some(name) = text("DriverDesc") else {
            continue;
        };
        // `pci\ven_10de&dev_1f82&subsys_...`. What isn't on the bus is a remote desktop or a virtual screen
        let id = text("MatchingDeviceId").unwrap_or_default().to_lowercase();
        let number = |mark: &str| {
            let at = id.find(mark)? + mark.len();
            u32::from_str_radix(id.get(at..at + 4)?, 16).ok()
        };
        let Some(vendor) = number("ven_") else {
            continue;
        };
        let device = number("dev_").unwrap_or(0);
        // each output of a card has an entry
        if seen.contains(&(name.clone(), device)) || cards.len() >= MOST {
            continue;
        }
        seen.push((name.clone(), device));
        let memory = key.get_u64("HardwareInformation.qwMemorySize").ok().or_else(|| {
            let value = key.get_value("HardwareInformation.MemorySize").ok()?;
            Some(u64::from(u32::from_le_bytes(value.get(..4)?.try_into().ok()?)))
        });
        cards.push(Card {
            kind: classify(vendor, &name),
            name,
            vendor,
            device,
            memory: memory.filter(|memory| *memory > 0),
            driver: text("DriverVersion"),
            driver_date: text("DriverDate").as_deref().and_then(american_date),
        });
    }
    cards
}

/// `12-3-2025`: the month first.
#[cfg(windows)]
fn american_date(text: &str) -> Option<crate::date::Date> {
    let mut parts = text.split(['-', '/']).map(|part| part.trim().parse::<u32>().ok());
    let (month, day, year) = (parts.next()??, parts.next()??, parts.next()??);
    crate::date::Date::new(
        i32::try_from(year).ok()?,
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
    )
}

#[cfg(not(windows))]
pub(super) fn list() -> Vec<Card> {
    use std::fs;

    let read = |path: std::path::PathBuf| fs::read_to_string(path).ok();
    let hex = |text: String| u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok();
    let names = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"]
        .iter()
        .find_map(|path| Some(String::from_utf8_lossy(&fs::read(path).ok()?).into_owned()))
        .unwrap_or_default();
    let mut folders: Vec<_> = fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        // `card0`; `card0-DP-1` is an output of it
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card")
                .is_some_and(|rest| rest.bytes().all(|digit| digit.is_ascii_digit()))
        })
        .map(|entry| entry.path().join("device"))
        .collect();
    folders.sort();
    let card = |folder: &std::path::PathBuf| {
        let vendor = hex(read(folder.join("vendor"))?)?;
        let device = hex(read(folder.join("device"))?)?;
        let name = pci_name(&names, vendor, device).unwrap_or_else(|| format!("{vendor:04x}:{device:04x}"));
        let memory = read(folder.join("mem_info_vram_total")).and_then(|text| text.trim().parse().ok());
        let driver = fs::read_link(folder.join("driver")).ok();
        Some(Card {
            kind: classify(vendor, marketing_name(&name)),
            name,
            vendor,
            device,
            memory,
            driver: driver.and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned())),
            driver_date: None,
        })
    };
    folders.iter().take(MOST).filter_map(card).collect()
}

/// The part in the brackets of `Navi 23 [Radeon RX 6600]`.
#[cfg(any(test, not(windows)))]
fn marketing_name(name: &str) -> &str {
    name.split_once('[')
        .and_then(|(_, rest)| rest.split(']').next())
        .unwrap_or(name)
}

/// The name of a device in the list `pci.ids`, which every Linux has.
#[cfg(any(test, not(windows)))]
fn pci_name(list: &str, vendor: u32, device: u32) -> Option<String> {
    let mut lines = list.lines();
    let maker = format!("{vendor:04x}  ");
    lines.find(|line| line.starts_with(&maker))?;
    let wanted = format!("\t{device:04x}  ");
    lines
        .take_while(|line| line.is_empty() || line.starts_with(['\t', '#']))
        .find_map(|line| line.strip_prefix(&wanted))
        .map(|name| name.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_the_list_of_devices() {
        let list = "# a comment\n1002  AMD\n\t73ff  Navi 23 [Radeon RX 6600]\n\t\t1002 1234  A board\n10de  NVIDIA\n\t1f82  TU117\n";
        let name = pci_name(list, 0x1002, 0x73ff).unwrap();
        assert_eq!(
            (name.as_str(), marketing_name(&name)),
            ("Navi 23 [Radeon RX 6600]", "Radeon RX 6600")
        );
        assert_eq!(pci_name(list, 0x1002, 0x1f82), None);
        assert_eq!(marketing_name("TU117"), "TU117");
        assert!(list_is_short());
    }

    fn list_is_short() -> bool {
        super::list().len() <= MOST
    }
}
