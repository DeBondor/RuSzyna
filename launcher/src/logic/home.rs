// SPDX-License-Identifier: MPL-2.0
//! The first page: what the large button begins.

use rsz_launcher_core::saves::SavedDrive;

use crate::logic::board::{Board, Entry};
use crate::logic::saves;
use crate::memory::{LastDrive, Memory};

/// So many departures stand on the page.
pub const DEPARTURES: usize = 8;

/// What the player most likely came for.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// To go on with a drive which was saved.
    Saved(Box<SavedDrive>),
    /// To drive the last one again.
    Again(Box<LastDrive>),
    /// To take the next departure of the board: its place.
    Duty(usize),
}

/// What comes first: a saved drive, unless something else was begun after it; then the last drive; then the next departure.
pub fn next(all: &[SavedDrive], memory: &Memory, board: Option<&Board>, now: (u8, u8)) -> Option<Next> {
    let begun = memory.last.as_ref().map(|last| last.at);
    if let Some(save) = saves::newest(all, begun) {
        return Some(Next::Saved(Box::new(save.clone())));
    }
    if let Some(last) = &memory.last {
        return Some(Next::Again(Box::new(last.clone())));
    }
    board?.next(now, 1).first().copied().map(Next::Duty)
}

/// The duty of the board which belongs to it. Of a saved drive only the scenery and the name of its train are written.
pub fn entry_of<'b>(next: &Next, board: &'b Board, memory: &Memory) -> Option<&'b Entry> {
    match next {
        Next::Duty(place) => board.entries.get(*place),
        Next::Again(last) => {
            let place = last.start.train.as_ref().and_then(|train| board.find(train));
            place.and_then(|place| board.entries.get(place))
        }
        Next::Saved(save) => {
            let file = save.header.scenery.trim_start_matches('$');
            let is_there = |entry: &&Entry| entry.duty.scenery.eq_ignore_ascii_case(file);
            let train = save.header.train.trim();
            let named = |entry: &&Entry| {
                let timetable = entry.duty.timetable.as_deref().unwrap_or_default();
                let stem = timetable.rsplit(['/', '\\']).next().unwrap_or_default();
                !train.is_empty()
                    && (stem.eq_ignore_ascii_case(train) || entry.duty.number.as_deref() == Some(train))
            };
            // else the drive which was begun last, if it was the same one
            let last = memory.last.as_ref().and_then(|last| last.start.train.as_ref());
            let last = last.and_then(|train| board.entries.get(board.find(train)?));
            let mut there = board.entries.iter().filter(&is_there);
            there
                .clone()
                .find(named)
                .or_else(|| last.filter(|entry| is_there(entry)))
                .or_else(|| there.find(|entry| !entry.duty.automatic))
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::launcher::Duty;
    use rsz_launcher_core::play::Start;
    use rsz_launcher_core::text::Language;
    use rsz_launcher_core::train::TrainPlace;

    use super::*;

    fn duty(scenery: &str, line: u32, timetable: &str) -> Duty {
        Duty {
            scenery: scenery.to_owned(),
            timetable: Some(timetable.to_owned()),
            train: TrainPlace {
                file: scenery.to_owned(),
                lines: (line, line),
            },
            route: Some(("A".to_owned(), "B".to_owned())),
            departs: Some((line as u8, 0)),
            ..Duty::default()
        }
    }

    fn save(saved: u64, scenery: &str, train: &str) -> SavedDrive {
        let mut save = SavedDrive::default();
        save.header.saved = saved;
        save.header.scenery = scenery.to_owned();
        save.header.train = train.to_owned();
        save
    }

    #[test]
    fn what_one_came_for() {
        let duties = vec![duty("a.scn", 5, "one"), duty("a.scn", 9, "x\\two")];
        let board = Board::new(duties, Vec::new(), Language::Polish);
        let mut memory = Memory::default();
        assert_eq!(next(&[], &memory, None, (0, 0)), None);
        assert_eq!(next(&[], &memory, Some(&board), (6, 0)), Some(Next::Duty(1)));
        memory.last = Some(LastDrive {
            start: Start {
                train: Some(board.entries[1].duty.train.clone()),
                ..Start::default()
            },
            at: 100,
            ..LastDrive::default()
        });
        let again = next(&[save(50, "a.scn", "")], &memory, Some(&board), (6, 0)).unwrap();
        assert!(matches!(again, Next::Again(_)));
        assert_eq!(entry_of(&again, &board, &memory), Some(&board.entries[1]));
        let saved = |train: &str| next(&[save(200, "$A.scn", train)], &memory, None, (0, 0)).unwrap();
        assert!(matches!(saved(""), Next::Saved(_)));
        assert_eq!(entry_of(&saved("TWO"), &board, &memory), Some(&board.entries[1]));
        assert_eq!(entry_of(&saved("one"), &board, &memory), Some(&board.entries[0]));
        // nothing but the scenery is known: it was most likely the last one
        assert_eq!(entry_of(&saved("?"), &board, &memory), Some(&board.entries[1]));
        assert_eq!(
            entry_of(&saved("?"), &board, &Memory::default()),
            Some(&board.entries[0])
        );
    }
}
