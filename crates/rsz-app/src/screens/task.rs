// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (scenario_panel, transcripts_panel) in what they tell
//! The task of a scenario, what the driver is to do now, and what was said and written: a page of the pause.

use std::collections::VecDeque;

use rsz_launcher_core::text::Message;

use crate::screens::Ask;
use crate::screens::page as frame;
use crate::screens::timetable::order_lines;
use crate::ui::{Id, Role, Ui, palette};
use crate::world::running::facts::service::ServiceFacts;

/// So many words are kept.
const KEPT: usize = 200;

/// Something which was told.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The second of the day in the world.
    pub at: f64,
    /// What.
    pub text: Message,
    /// It was spoken: an announcement, the radio.
    pub spoken: bool,
}

/// What was said and written since the start of the drive.
#[derive(Clone, Debug, Default)]
pub struct Journal(VecDeque<Entry>);

impl Journal {
    /// Adds something.
    pub fn add(&mut self, entry: Entry) {
        if self.0.back().is_some_and(|last| last.text == entry.text) {
            return;
        }
        self.0.push_back(entry);
        while self.0.len() > KEPT {
            self.0.pop_front();
        }
    }

    /// All of it, the oldest first.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.0.iter()
    }
}

/// `10:05` of a second of the day.
pub fn minute(second: f64) -> String {
    let minutes = (second.rem_euclid(86_400.0) / 60.0) as u32;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// The page of the pause with all of it: what the author wrote, what is to be done now, and all that was said and written.
pub fn page(ui: &mut Ui, service: Option<&ServiceFacts>, journal: &Journal) -> Option<Ask> {
    let title = ui.tr("task.title");
    let id = Id::of("whole task");
    let high = frame::scrolled(ui, id);
    let (room, leaves) = frame::page(ui, 420.0, high, &title);
    ui.scroll(id, room, |ui, room| {
        room.cut_right(ui.px(12.0));
        if let Some(task) = service.and_then(|service| service.task.as_ref()) {
            let text = ui.say(task).to_owned();
            for paragraph in text.lines().filter(|line| !line.trim().is_empty()) {
                ui.words(room, Role::TEXT, palette::INK, paragraph);
                room.cut_top(ui.px(8.0));
            }
        }
        if let Some((order, then)) = service.and_then(|service| order_lines(service, ui.language())) {
            room.cut_top(ui.px(10.0));
            let text = format!("{}: {order}", ui.tr("task.now"));
            ui.words(room, Role::CONTROL.strong(), palette::INK, &text);
            if let Some(then) = then {
                let text = format!("{}: {then}", ui.tr("task.then"));
                ui.words(room, Role::CONTROL, palette::SOFT, &text);
            }
        }
        if journal.0.is_empty() {
            return;
        }
        let text = ui.tr("task.messages");
        room.cut_top(ui.px(8.0));
        frame::group(ui, room, &text);
        // the last one is the one looked for
        for entry in journal.entries().rev() {
            let mut row = *room;
            let mut time = row.cut_left(ui.px(56.0));
            ui.row(&mut time, Role::DATA, palette::SOFT, &minute(entry.at));
            let text = ui.say(&entry.text).to_owned();
            let high = ui.words(&mut row, Role::TEXT, palette::INK, &text);
            room.cut_top(high + ui.px(6.0));
        }
    });
    leaves.then_some(Ask::Back)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::plain;

    fn entry(at: f64, text: &str) -> Entry {
        Entry {
            at,
            text: plain(text),
            spoken: false,
        }
    }

    #[test]
    fn what_was_said_stays_in_the_journal() {
        let mut journal = Journal::default();
        for number in 0..6 {
            journal.add(entry(100.0 * f64::from(number), &number.to_string()));
        }
        assert_eq!(journal.entries().count(), 6);
        // told again and again, it is there once
        journal.add(entry(501.0, "5"));
        assert_eq!(journal.entries().count(), 6);
        assert_eq!(minute(86_399.0), "23:59");
    }
}
