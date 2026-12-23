// SPDX-License-Identifier: MPL-2.0
//! The first page: which drive to begin with, and what stands on the board of departures.

use rsz_launcher_core::launcher::{SceneryRow, SceneryView, TrainRow};
use rsz_launcher_core::library::LocalText;
use rsz_launcher_core::text::plain;

use crate::logic::drive::trains_to_drive;

/// So many rows has the board.
pub const ROWS: usize = 6;

/// Our own small scenery, which was made for the first drive.
const OWN: &str = "testowo_jazda.scn";
/// Words in the names of sceneries which teach.
const TEACHING: [&str; 7] = [
    "tutorial",
    "samouczek",
    "szkoleni",
    "szkolen",
    "nauka",
    "poczatkuj",
    "beginner",
];

/// The scenery for the first drive: our own, one which teaches, or one with a single train to take, which leaves nothing to
/// choose.
pub fn first_drive(rows: &[SceneryRow]) -> Option<&SceneryRow> {
    let drivable = || rows.iter().filter(|row| row.drivable > 0);
    let own = drivable().find(|row| row.file.eq_ignore_ascii_case(OWN));
    let teaches = |row: &&SceneryRow| {
        let mut words = plain(&row.file);
        for text in [&row.title, &row.category]
            .into_iter()
            .flat_map(|text: &LocalText| text.0.values())
        {
            words.push(' ');
            words.push_str(&plain(text));
        }
        TEACHING.iter().any(|word| words.contains(word))
    };
    own.or_else(|| drivable().filter(teaches).min_by_key(|row| row.old))
        .or_else(|| drivable().min_by_key(|row| (row.old, row.drivable != 1, row.trains)))
}

/// The sceneries for the board of a day: others each day, but the same all day long. Sceneries of the player's add-ons come
/// first, as those are what is new.
pub fn of_the_day(rows: &[SceneryRow], day: u64) -> Vec<&SceneryRow> {
    let mut fit: Vec<_> = rows.iter().filter(|row| row.drivable > 0 && !row.old).collect();
    if fit.is_empty() {
        fit = rows.iter().filter(|row| row.drivable > 0).collect();
    }
    // a hash of the file and the day puts them in an order nobody foresees
    let order = |row: &&SceneryRow| {
        let mut hash = day.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xcbf2_9ce4_8422_2325;
        for byte in row.file.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        (row.addon.is_none(), hash)
    };
    fit.sort_by_cached_key(order);
    fit.truncate(ROWS);
    fit
}

/// The train of a scenery for the board: the first which is described.
pub fn train_of(view: &SceneryView) -> Option<&TrainRow> {
    trains_to_drive(&view.trains).first().copied()
}

/// The time the player's drive begins, as `10:00`.
pub fn begins(view: &SceneryView) -> Option<String> {
    let (hour, minute) = view.begins?;
    Some(crate::format::clock(hour.into(), minute.into()))
}

/// Where a scenery stands on the board: by its time, and those without one at the end.
pub fn order(view: Option<&SceneryView>) -> (bool, (u8, u8)) {
    let begins = view.and_then(|view| view.begins);
    (begins.is_none(), begins.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(file: &str, drivable: usize) -> SceneryRow {
        SceneryRow {
            file: file.to_owned(),
            drivable,
            trains: 3,
            ..SceneryRow::default()
        }
    }

    #[test]
    fn the_first_drive_is_an_easy_one() {
        assert_eq!(first_drive(&[]), None);
        assert_eq!(first_drive(&[row("a", 0)]), None);
        let mut rows = vec![row("many", 9), row("one", 1), row("none", 0)];
        assert_eq!(first_drive(&rows).unwrap().file, "one");
        let mut lesson = row("x", 4);
        lesson.title = LocalText::plain("Szkolenie dla początkujących");
        rows.push(lesson);
        assert_eq!(first_drive(&rows).unwrap().file, "x");
        rows.push(row("Testowo_Jazda.scn", 1));
        assert_eq!(first_drive(&rows).unwrap().file, "Testowo_Jazda.scn");
    }

    #[test]
    fn the_board_goes_by_the_clock() {
        let at = |begins| SceneryView {
            begins,
            ..SceneryView::default()
        };
        let views = [at(None), at(Some((10, 0))), at(Some((9, 58)))];
        let mut places = [Some(&views[0]), None, Some(&views[1]), Some(&views[2])];
        places.sort_by_key(|view| order(*view));
        assert_eq!(places[0].unwrap().begins, Some((9, 58)));
        assert_eq!(places[1].unwrap().begins, Some((10, 0)));
    }

    #[test]
    fn the_board_changes_with_the_day() {
        let rows: Vec<_> = (0..30)
            .map(|number| row(&format!("s{number}"), number % 3))
            .collect();
        let files = |day| {
            of_the_day(&rows, day)
                .iter()
                .map(|row| row.file.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(files(1).len(), ROWS);
        assert_eq!(files(1), files(1));
        assert_ne!(files(1), files(2));
        assert!(of_the_day(&rows, 1).iter().all(|row| row.drivable > 0));

        let mut old = row("old", 1);
        old.old = true;
        assert_eq!(
            of_the_day(std::slice::from_ref(&old), 1).len(),
            1,
            "better an old one than none"
        );
        assert_eq!(of_the_day(&[old, row("new", 1)], 1)[0].file, "new");
    }
}
