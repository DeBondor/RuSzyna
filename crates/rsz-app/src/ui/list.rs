// SPDX-License-Identifier: MPL-2.0
//! The list which opens over everything where one of many is chosen. While it is open nothing else takes the pointer or the keys.

use rsz_core::glam::Vec2;

use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::MOVE;
use crate::ui::{Id, NavKey, ROW, Role, Ui, UiSound, palette};

/// The most rows seen at a time; the rest is scrolled to.
const MOST: usize = 9;

/// An open list.
#[derive(Debug)]
pub(super) struct List {
    of: Id,
    /// What it opens from.
    from: Rect,
    all: Vec<String>,
    chosen: usize,
    /// The row the pointer or the keys are at.
    at: usize,
    first: usize,
    /// What it belongs to was drawn in this picture.
    wanted: bool,
    /// One was picked, or the player went away without one.
    done: Option<Option<usize>>,
}

impl List {
    fn seen(&self) -> usize {
        self.all.len().min(MOST)
    }
}

impl Ui {
    /// Opens the list of all there is under a place.
    pub(super) fn open_list(&mut self, of: Id, from: Rect, all: &[&str], chosen: usize) {
        let seen = all.len().min(MOST);
        self.list = Some(List {
            of,
            from,
            all: all.iter().map(|&one| one.to_owned()).collect(),
            chosen,
            at: chosen,
            first: (chosen + 1).saturating_sub(seen),
            wanted: true,
            done: None,
        });
    }

    /// Whether a list is open.
    pub fn has_list(&self) -> bool {
        self.list.is_some()
    }

    /// To be asked by what a list was opened for, in every picture: what was picked.
    pub(super) fn picked(&mut self, of: Id, from: Rect) -> Option<usize> {
        let list = self.list.as_mut().filter(|list| list.of == of)?;
        list.wanted = true;
        list.from = from;
        let done = list.done?;
        self.list = None;
        done
    }

    fn list_place(&self, list: &List) -> Rect {
        let whole = self.canvas.whole();
        let (row, pad) = (self.px(ROW), self.px(6.0));
        let height = row * list.seen() as f32 + pad * 2.0;
        let widest = list.all.iter().map(|one| self.width(Role::CONTROL.strong(), one));
        let width = widest.fold(list.from.width(), |widest, own| widest.max(own + self.px(40.0)));
        let below = list.from.max.y + self.px(4.0);
        let over = list.from.min.y - self.px(4.0) - height;
        let top = if below + height <= whole.max.y || over < 0.0 {
            below.min(whole.max.y - height).max(0.0)
        } else {
            over
        };
        let left = (list.from.max.x - width).max(0.0);
        Rect::new(left, top, width.min(whole.width()), height)
    }

    /// The pointer and the keys are for the open list alone.
    pub(super) fn go_by_list(&mut self) {
        let Some(mut list) = self.list.take() else {
            return;
        };
        if !std::mem::take(&mut list.wanted) {
            return;
        }
        let place = self.list_place(&list);
        let (row, pad, count) = (self.px(ROW), self.px(6.0), list.all.len());
        let seen = list.seen();
        for key in std::mem::take(&mut self.input.keys) {
            match key {
                NavKey::Up | NavKey::Before => list.at = list.at.saturating_sub(1),
                NavKey::Down | NavKey::Next => list.at = (list.at + 1).min(count.saturating_sub(1)),
                NavKey::PageUp => list.at = list.at.saturating_sub(seen),
                NavKey::PageDown => list.at = (list.at + seen).min(count.saturating_sub(1)),
                NavKey::Home => list.at = 0,
                NavKey::End => list.at = count.saturating_sub(1),
                NavKey::Enter => list.done = Some(Some(list.at)),
                NavKey::Escape => list.done = Some(None),
                _ => {}
            }
            list.first = list.first.min(list.at).max((list.at + 1).saturating_sub(seen));
        }
        let wheel = std::mem::take(&mut self.input.wheel);
        if wheel != 0.0 {
            let most = count - seen;
            list.first = if wheel > 0.0 {
                list.first.saturating_sub(1)
            } else {
                (list.first + 1).min(most)
            };
        }
        let pointer = self.input.pointer.take();
        let over = pointer.filter(|pointer| place.contains(*pointer)).map(|pointer| {
            let number = ((pointer.y - place.min.y - pad) / row).floor().max(0.0) as usize;
            (list.first + number).min(count.saturating_sub(1))
        });
        if let Some(over) = over {
            list.at = over;
            if self.input.released {
                list.done = Some(Some(over));
            }
        } else if self.input.pressed {
            list.done = Some(None);
        }
        if matches!(list.done, Some(Some(_))) {
            self.sounds.push(UiSound::Press);
        }
        (self.input.pressed, self.input.released, self.input.held) = (false, false, false);
        self.held = None;
        self.list = Some(list);
    }

    /// Draws it over everything else.
    pub(super) fn draw_list(&mut self) {
        let Some(list) = self.list.take().filter(|list| list.wanted) else {
            return;
        };
        let place = self.list_place(&list);
        let part = self.motion.appeared(Id::of(("list", list.of)), MOVE * 0.6);
        let (row, pad, round) = (self.px(ROW), self.px(6.0), self.px(6.0));
        self.floating(place);
        let mut room = Rect {
            min: place.min + pad,
            max: place.max - pad,
        };
        for (number, name) in list.all.iter().enumerate().skip(list.first).take(list.seen()) {
            let own = room.cut_top(row);
            if number == list.at {
                self.canvas.rect(own, round, colour(palette::CHOSEN, part));
            }
            let mut words = own;
            words.cut_left(self.px(10.0));
            words.cut_right(self.px(10.0));
            let role = if number == list.chosen {
                Role::CONTROL.strong()
            } else {
                Role::CONTROL
            };
            self.write_in(words, role, colour(palette::INK, part), Align::Left, name);
        }
        if list.all.len() > list.seen() {
            let share = list.seen() as f32 / list.all.len() as f32;
            let track = place.height() - pad * 2.0;
            let top = place.min.y + pad + track * list.first as f32 / list.all.len() as f32;
            let width = self.px(3.0);
            let thumb = Rect {
                min: Vec2::new(place.max.x - pad, top),
                max: Vec2::new(place.max.x - pad + width, top + track * share),
            };
            self.canvas.rect(thumb, width, colour(palette::QUIET, 0.55));
        }
        self.list = Some(list);
    }
}
