// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (scenario_panel, transcripts_panel) in what they tell
//! The task of a scenario, what the driver is to do now, and what was said and written last.

use std::collections::VecDeque;

use rsz_core::glam::Vec2;
use rsz_launcher_core::text::Message;

use crate::screens::timetable::order_lines;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{SMALL, Ui, palette};
use crate::world::running::facts::service::ServiceFacts;

/// So many words are kept,
const KEPT: usize = 200;
/// and so many are shown beside the picture,
const SHOWN: usize = 4;
/// for so many seconds.
const FRESH: f64 = 120.0;
/// The most rows of the task.
const TASK_ROWS: usize = 9;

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

    /// The last ones, as far as they are fresh.
    fn fresh(&self, now: f64) -> Vec<&Entry> {
        let age = |entry: &&Entry| (now - entry.at).rem_euclid(86_400.0) <= FRESH;
        let mut last: Vec<&Entry> = self.0.iter().rev().take(SHOWN).filter(age).collect();
        last.reverse();
        last
    }
}

/// `10:05` of a second of the day.
pub fn minute(second: f64) -> String {
    let minutes = (second.rem_euclid(86_400.0) / 60.0) as u32;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// Draws the panel in the left column under `top`, no lower than `foot`. Returns where it ends.
pub fn show(
    ui: &mut Ui,
    service: Option<&ServiceFacts>,
    journal: &Journal,
    now: f64,
    top: f32,
    foot: f32,
) -> f32 {
    let (margin, pad, small) = (ui.px(18.0), ui.px(14.0), ui.px(SMALL));
    let widest = ui.px(330.0);
    let line = small * 1.38;
    let mut rows: Vec<(String, Weight, u32)> = Vec::new();
    let write = |ui: &Ui, rows: &mut Vec<(String, Weight, u32)>, text: &str, weight, code, most: usize| {
        let mut parts = ui.canvas.fonts.wrap(text, small, weight, widest);
        parts.retain(|part| !part.is_empty());
        if parts.len() > most {
            parts.truncate(most);
            if let Some(last) = parts.last_mut() {
                last.push('…');
            }
        }
        rows.extend(parts.into_iter().map(|part| (part, weight, code)));
    };
    if let Some(service) = service {
        if let Some(task) = &service.task {
            let title = ui.tr("task.title");
            rows.push((title, Weight::Regular, palette::ACCENT));
            let text = ui.say(task).to_owned();
            write(ui, &mut rows, &text, Weight::Regular, palette::INK, TASK_ROWS);
        }
        if let Some((order, then)) = order_lines(service, ui.language()) {
            let text = format!("{}: {order}", ui.tr("task.now"));
            write(ui, &mut rows, &text, Weight::Bold, palette::INK, 2);
            if let Some(then) = then {
                let text = format!("{}: {then}", ui.tr("task.then"));
                write(ui, &mut rows, &text, Weight::Regular, palette::FAINT, 2);
            }
        }
    }
    let fresh = journal.fresh(now);
    if !fresh.is_empty() {
        let title = ui.tr("task.messages");
        rows.push((title, Weight::Regular, palette::ACCENT));
        for entry in fresh {
            let text = format!("{} {}", minute(entry.at), ui.say(&entry.text));
            let code = if entry.spoken {
                palette::INK
            } else {
                palette::FAINT
            };
            write(ui, &mut rows, &text, Weight::Regular, code, 3);
        }
    }
    let fits = ((foot - top - pad * 2.0) / line).floor().max(0.0) as usize;
    rows.truncate(fits);
    if rows.is_empty() {
        return top;
    }
    let height = line * rows.len() as f32 + pad * 2.0;
    ui.sheet(Rect::new(margin, top, widest + pad * 2.0, height));
    for (number, (text, weight, code)) in rows.iter().enumerate() {
        let at = Vec2::new(margin + pad, top + pad + line * (number as f32 + 0.76));
        ui.canvas
            .text(at, small, *weight, colour(*code, 1.0), Align::Left, text);
    }
    top + height + ui.px(10.0)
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
    fn old_words_leave_the_picture_and_stay_in_the_journal() {
        let mut journal = Journal::default();
        for number in 0..6 {
            journal.add(entry(100.0 * f64::from(number), &number.to_string()));
        }
        let fresh = |now: f64| {
            journal
                .fresh(now)
                .iter()
                .map(|entry| entry.at)
                .collect::<Vec<_>>()
        };
        assert_eq!(fresh(510.0), [400.0, 500.0]);
        assert!(fresh(1000.0).is_empty());
        assert_eq!(journal.entries().count(), 6);
        // told again and again, it is there once
        journal.add(entry(501.0, "5"));
        assert_eq!(journal.entries().count(), 6);
        assert_eq!(minute(86_399.0), "23:59");
    }

    #[test]
    fn the_panel_never_goes_below_its_foot() {
        let mut journal = Journal::default();
        journal.add(entry(10.0, &"Uwaga na odcinku między stacjami ".repeat(20)));
        let mut ui = Ui::default();
        ui.begin(Vec2::new(1280.0, 720.0), Default::default(), 0.0);
        let end = show(&mut ui, None, &journal, 20.0, 18.0, 90.0);
        assert!(end <= 100.0, "{end}");
        assert_eq!(show(&mut ui, None, &journal, 20.0, 18.0, 30.0), 18.0);
    }
}
