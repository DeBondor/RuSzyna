// SPDX-License-Identifier: MPL-2.0
//! Saved drives: what stands in a line of the list, and which one the large button goes on with.

use rsz_launcher_core::saves::{SaveKind, SavedDrive};
use rsz_launcher_core::text::Language;

use crate::format;

/// The key of what a drive is called which has no name.
pub fn kind_name(save: &SavedDrive) -> &'static str {
    match save.header.kind {
        SaveKind::ByHand => "saves.by_hand",
        SaveKind::Automatic => "saves.automatic",
    }
}

/// The name the player gave.
pub fn name(save: &SavedDrive) -> Option<String> {
    Some(save.header.name.trim().to_owned()).filter(|name| !name.is_empty())
}

/// The file of the scenery without the mark of a changed one and without its ending.
pub fn scenery(save: &SavedDrive) -> String {
    let file = save.header.scenery.trim_start_matches('$');
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    stem.replace('_', " ")
}

/// The scenery, the train, the time in the drive, how far it got, and when it was saved.
pub fn about(save: &SavedDrive, now: u64, language: Language, today: &str, yesterday: &str) -> String {
    let header = &save.header;
    let mut parts = vec![scenery(save), header.train.trim().to_owned()];
    parts.extend(header.time.map(|time| time.to_string()));
    if header.kilometres > 0.0 {
        parts.push(format::kilometres(header.kilometres, language));
    }
    if header.saved > 0 {
        parts.push(format::day(header.saved, now, language, today, yesterday));
    }
    parts.retain(|part| !part.is_empty());
    parts.join(" · ")
}

/// The drive to go on with: the newest which can be, unless another drive was begun after it.
pub fn newest(saves: &[SavedDrive], last_begun: Option<u64>) -> Option<&SavedDrive> {
    let good = saves.iter().filter(|save| save.fault.is_none());
    good.max_by_key(|save| save.header.saved)
        .filter(|save| last_begun.is_none_or(|begun| save.header.saved >= begun))
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::play::ClockTime;
    use rsz_launcher_core::saves::SaveHeader;
    use rsz_launcher_core::text::Notice;

    use super::*;

    fn save(saved: u64) -> SavedDrive {
        SavedDrive {
            id: saved.to_string(),
            header: SaveHeader {
                saved,
                scenery: "$td_new.scn".to_owned(),
                train: "Os1101".to_owned(),
                time: Some(ClockTime { hour: 7, minute: 5 }),
                kilometres: 12.34,
                ..SaveHeader::default()
            },
            ..SavedDrive::default()
        }
    }

    #[test]
    fn a_line_says_what_is_known() {
        let line = about(&save(1000), 2000, Language::English, "today", "yesterday");
        // numbers don't part from their units at the end of a line
        let line = line.replace('\u{a0}', " ");
        assert!(line.starts_with("td new · Os1101 · 07:05 · 12.3 km · "), "{line}");
        assert!(!line.contains("·  ·"));
        let bare = SavedDrive::default();
        assert_eq!(about(&bare, 2000, Language::Polish, "", ""), "");
        assert_eq!((name(&bare), kind_name(&bare)), (None, "saves.by_hand"));
    }

    #[test]
    fn the_newest_which_can_be_gone_on_with() {
        let mut spoilt = save(300);
        spoilt.fault = Some(Notice::default());
        let all = [spoilt, save(200), save(100)];
        assert_eq!(newest(&all, None).unwrap().id, "200");
        assert_eq!(newest(&all, Some(150)).unwrap().id, "200");
        // something else was driven since
        assert_eq!(newest(&all, Some(250)), None);
        assert_eq!(newest(&[], None), None);
    }
}
