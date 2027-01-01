// SPDX-License-Identifier: MPL-2.0
//! Where everything of a page of the debug window goes: its words broken into rows, the widths of its columns. A page has hundreds of rows
//! and comes ten times a second, so it is laid out over several pictures, for so long in each as [`Laying::go`] is allowed, and the one
//! before stays in sight until then.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_panels::{CommandItem, ControlKind, Page, PageKind, PanelCommand, State, translate};

use crate::ui::{PAD, ROW, Role, Ui, palette};
use crate::world::running::panels::language_of;

/// The room between two columns of a table, pixels at a scale of 1.
const GAP: f32 = 12.0;
/// The room for the sign of a state before a row of a table.
pub const SIGN: f32 = 16.0;
/// The height of a graph.
const GRAPH: f32 = 96.0;

/// Something between two heights of a page.
pub enum Piece {
    /// Words over some rows.
    Words(Vec<String>, Role, u32),
    /// A name and its value.
    Value {
        /// The rows of the name.
        name: Vec<String>,
        /// The rows of the value with its unit.
        value: Vec<String>,
        /// The value has rows of its own below the name.
        below: bool,
        /// How it is.
        state: State,
    },
    /// The names of the columns, or a row of a table: how far from the left each is, and its rows.
    Cells {
        /// The columns.
        cells: Vec<(f32, Vec<String>)>,
        /// How it is.
        state: State,
        /// It is the head of the table.
        head: bool,
        /// What choosing it does.
        command: Option<PanelCommand>,
    },
    /// A graph with what stands over it: its number among those of its section, and that of the section.
    Graph(usize, usize, String),
    /// Something to change, its name, and the names of what there is to choose from.
    Control(Box<CommandItem>, String, Vec<String>),
    /// Buttons: where each is from the left and the top, how wide, and its words.
    Buttons(Vec<([f32; 3], String, CommandItem)>),
}

/// A page laid out for a width.
pub struct Laid {
    /// The page.
    pub page: Arc<Page>,
    /// What it was laid out for.
    look: Look,
    /// The pieces: where each begins, how high it is.
    pub pieces: Vec<(f32, f32, Piece)>,
    /// Its height.
    pub high: f32,
}

/// What a layout depends on besides the page.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    width: f32,
    scale: f32,
    polish: bool,
}

impl Look {
    fn of(ui: &Ui, width: f32) -> Self {
        Self {
            width,
            scale: ui.scale(),
            polish: ui.language() == rsz_launcher_core::text::Language::Polish,
        }
    }
}

impl Laid {
    /// Whether it is this page as it would be laid out now.
    pub fn is_of(&self, ui: &Ui, page: &Arc<Page>, width: f32) -> bool {
        Arc::ptr_eq(&self.page, page) && self.fits(ui, width)
    }

    /// Whether it may stay in sight.
    pub fn fits(&self, ui: &Ui, width: f32) -> bool {
        self.look == Look::of(ui, width)
    }
}

/// A piece of work.
#[derive(Clone, Copy)]
enum Job {
    Title,
    Head(usize),
    Notice(usize),
    Row(usize, usize),
    Graph(usize, usize),
    Commands(usize, usize),
    /// The widths of a row of a table, whose number is one more: 0 is the head.
    Measure(usize, usize, usize),
    Columns,
    Cells(usize, usize, usize),
}

/// A page which is being laid out.
pub struct Laying {
    laid: Laid,
    jobs: VecDeque<Job>,
    widths: Vec<f32>,
}

/// The word of a key of `rsz-panels`, or the key where it is a name already.
pub fn word(ui: &Ui, key: &str) -> String {
    translate(key, language_of(ui.language()))
        .unwrap_or(key)
        .to_owned()
}

/// So much of each column that they all fit into the width: the wide ones give, and those which are narrower than these stay.
fn share(widths: &mut [f32], room: f32) {
    let sum: f32 = widths.iter().sum();
    if sum <= room {
        return;
    }
    let (mut left, mut count) = (room, widths.len());
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut most = room;
    for width in sorted {
        most = left / count as f32;
        if width > most {
            break;
        }
        left -= width;
        count -= 1;
    }
    for width in widths {
        *width = width.min(most);
    }
}

impl Laying {
    /// Begins with a page.
    pub fn new(ui: &Ui, page: &Arc<Page>, width: f32) -> Self {
        let mut jobs = VecDeque::from([Job::Title]);
        let mut order: Vec<usize> = (0..page.sections.len()).collect();
        if page.kind == PageKind::Cells {
            // what is changed stands over the long list it was chosen from
            order.reverse();
        }
        for at in order {
            let section = &page.sections[at];
            jobs.push_back(Job::Head(at));
            jobs.extend(section.notice.map(|_| Job::Notice(at)));
            jobs.extend((0..section.rows.len()).map(|row| Job::Row(at, row)));
            jobs.extend((0..section.graphs.len()).map(|graph| Job::Graph(at, graph)));
            let mut from = 0;
            for run in section
                .commands
                .chunk_by(|one, other| one.kind == ControlKind::Button && other.kind == ControlKind::Button)
            {
                jobs.push_back(Job::Commands(at, from));
                from += run.len();
            }
            for (number, table) in section.tables.iter().enumerate() {
                jobs.extend((0..=table.rows.len()).map(|row| Job::Measure(at, number, row)));
                jobs.push_back(Job::Columns);
                jobs.extend((0..=table.rows.len()).map(|row| Job::Cells(at, number, row)));
            }
        }
        Self {
            laid: Laid {
                page: Arc::clone(page),
                look: Look::of(ui, width),
                pieces: Vec::new(),
                high: 0.0,
            },
            jobs,
            widths: Vec::new(),
        }
    }

    /// Whether it is laid out for how the interface is now.
    pub fn fits(&self, ui: &Ui, width: f32) -> bool {
        self.laid.fits(ui, width)
    }

    /// Goes on for about so long. True when it is done.
    pub fn go(&mut self, ui: &Ui, longest: Duration) -> bool {
        let begun = Instant::now();
        while let Some(job) = self.jobs.pop_front() {
            self.work(ui, job);
            if begun.elapsed() >= longest {
                break;
            }
        }
        self.jobs.is_empty()
    }

    /// The page, once it is done.
    pub fn end(self) -> Laid {
        self.laid
    }

    fn put(&mut self, high: f32, piece: Piece) {
        self.laid.pieces.push((self.laid.high, high, piece));
        self.laid.high += high;
    }

    fn words(&mut self, ui: &Ui, text: &str, role: Role, code: u32) {
        let rows = wrap(ui, text, role, self.laid.look.width);
        let high = line(ui, role) * rows.len() as f32;
        self.put(high, Piece::Words(rows, role, code));
    }

    fn work(&mut self, ui: &Ui, job: Job) {
        let page = Arc::clone(&self.laid.page);
        let width = self.laid.look.width;
        match job {
            Job::Title => {
                let title = match &page.subtitle {
                    Some(subtitle) => format!("{} · {subtitle}", word(ui, page.title_key)),
                    None => word(ui, page.title_key),
                };
                self.words(ui, &title, Role::HEADING, palette::INK);
            }
            Job::Head(at) => {
                self.laid.high += ui.px(16.0);
                let words = word(ui, page.sections[at].key);
                self.words(ui, &words, Role::CONTROL.strong(), palette::INK);
                self.laid.high += ui.px(4.0);
            }
            Job::Notice(at) => {
                if let Some(notice) = page.sections[at].notice {
                    self.words(ui, &word(ui, notice), Role::TEXT, palette::SOFT);
                    self.laid.high += ui.px(4.0);
                }
            }
            Job::Row(at, row) => self.value(ui, &page.sections[at].rows[row]),
            Job::Graph(at, number) => {
                let graph = &page.sections[at].graphs[number];
                let name = match &graph.series_name {
                    Some(series) => format!("{} · {series}", word(ui, graph.key)),
                    None => word(ui, graph.key),
                };
                self.laid.high += ui.px(6.0);
                self.words(ui, &name, Role::NOTE, palette::SOFT);
                let last = |value: Option<f32>| {
                    value.map_or_else(String::new, |value| {
                        let value = rsz_panels::text::number(value.into(), 2, language_of(ui.language()));
                        format!("{value} {}", graph.unit)
                    })
                };
                self.put(ui.px(GRAPH), Piece::Graph(at, number, last(graph.last)));
                self.laid.high += ui.px(6.0);
            }
            Job::Commands(at, from) => self.commands(ui, &page.sections[at].commands[from..]),
            Job::Measure(at, number, row) => {
                let table = &page.sections[at].tables[number];
                if row == 0 {
                    self.widths = vec![0.0; table.columns.len()];
                }
                for (place, width) in self.widths.iter_mut().enumerate() {
                    let (text, role) = cell(ui, table, row, place);
                    *width = width.max(ui.width(role, &text).ceil() + 1.0);
                }
            }
            Job::Columns => {
                let gaps = ui.px(GAP) * self.widths.len().saturating_sub(1) as f32;
                share(&mut self.widths, width - ui.px(SIGN) - gaps);
            }
            Job::Cells(at, number, row) => {
                let table = &page.sections[at].tables[number];
                let (mut left, mut most) = (ui.px(SIGN), 1);
                let mut cells = Vec::with_capacity(self.widths.len());
                let role = if row == 0 { Role::NOTE } else { Role::DATA };
                for (place, width) in self.widths.iter().enumerate() {
                    let (text, role) = cell(ui, table, row, place);
                    let rows = wrap(ui, &text, role, *width);
                    most = most.max(rows.len());
                    cells.push((left, rows));
                    left += width + ui.px(GAP);
                }
                let own = row.checked_sub(1).and_then(|row| table.rows.get(row));
                let piece = Piece::Cells {
                    cells,
                    state: own.map_or(State::Fine, |row| row.state),
                    head: own.is_none(),
                    command: own.and_then(|row| page.row_command(row)),
                };
                self.put(line(ui, role) * most as f32 + ui.px(8.0), piece);
            }
        }
    }

    fn value(&mut self, ui: &Ui, row: &rsz_panels::Row) {
        let room = self.laid.look.width;
        let mut value = row.value.text(language_of(ui.language()));
        if !row.unit.is_empty() && row.value != rsz_panels::Value::None {
            value = format!("{value} {}", row.unit);
        }
        let name = match &row.label {
            Some(label) => format!("{} · {label}", word(ui, row.key)),
            None => word(ui, row.key),
        };
        let wide = ui.width(Role::DATA, &value).ceil() + 1.0;
        let below = wide > room * 0.6;
        let sign = if row.state == State::Fine {
            0.0
        } else {
            ui.px(SIGN)
        };
        let left = if below {
            room - sign
        } else {
            room - wide - sign - ui.px(12.0)
        };
        let name = wrap(ui, &name, Role::CONTROL, left);
        let value = wrap(ui, &value, Role::DATA, room);
        let rows = if below {
            name.len() + value.len()
        } else {
            name.len().max(1)
        };
        let piece = Piece::Value {
            name,
            value,
            below,
            state: row.state,
        };
        self.put(line(ui, Role::CONTROL) * rows as f32 + ui.px(8.0), piece);
    }

    fn commands(&mut self, ui: &Ui, from: &[CommandItem]) {
        let Some(first) = from.first() else { return };
        let (room, gap, row) = (self.laid.look.width, ui.px(8.0), ui.px(ROW));
        if first.kind != ControlKind::Button {
            let name = word(ui, first.key);
            let options = match &first.kind {
                ControlKind::Choice { options, .. } => options.iter().map(|one| word(ui, one)).collect(),
                _ => Vec::new(),
            };
            // beside what is changed there is room for two rows of its name
            let short = wrap(ui, &name, Role::CONTROL, name_width(ui, room)).len() <= 2;
            let name = if short {
                name
            } else {
                self.words(ui, &name, Role::CONTROL, palette::INK);
                String::new()
            };
            self.put(row, Piece::Control(Box::new(first.clone()), name, options));
            return;
        }
        let (mut left, mut top) = (0.0, gap);
        let mut buttons = Vec::new();
        for item in from.iter().take_while(|item| item.kind == ControlKind::Button) {
            let name = word(ui, item.key);
            let wide = (ui.width(Role::CONTROL.strong(), &name) + ui.px(PAD * 2.0))
                .ceil()
                .min(room);
            if left > 0.0 && left + wide > room {
                (left, top) = (0.0, top + row + gap);
            }
            buttons.push(([left, top, wide], name, item.clone()));
            left += wide + gap;
        }
        self.put(top + row + gap, Piece::Buttons(buttons));
    }
}

/// How much of a row there is for the name of what is changed in it.
pub fn name_width(ui: &Ui, room: f32) -> f32 {
    room * 0.48 - ui.px(36.0)
}

/// The height of a row of words.
pub fn line(ui: &Ui, role: Role) -> f32 {
    ui.px(role.line).round()
}

fn wrap(ui: &Ui, text: &str, role: Role, width: f32) -> Vec<String> {
    ui.canvas.fonts.wrap(text, ui.px(role.size), role.face, width)
}

/// The text in a column of a table; the row 0 is its head.
fn cell(ui: &Ui, table: &rsz_panels::Table, row: usize, column: usize) -> (String, Role) {
    match row.checked_sub(1) {
        None => (word(ui, table.columns[column]), Role::NOTE),
        Some(row) => {
            let cells = table.rows.get(row).map(|row| &row.cells);
            let text = cells.and_then(|cells| cells.get(column)).cloned();
            (text.unwrap_or_default(), Role::DATA)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_columns_give_what_the_narrow_ones_need() {
        let mut widths = [40.0, 300.0, 200.0];
        share(&mut widths, 340.0);
        assert_eq!(widths, [40.0, 150.0, 150.0]);
        let mut widths = [10.0, 20.0];
        share(&mut widths, 100.0);
        assert_eq!(widths, [10.0, 20.0]);
        share(&mut [], 10.0);
    }
}
