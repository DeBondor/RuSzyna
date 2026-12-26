// SPDX-License-Identifier: MPL-2.0
//! The window of a conductor: the duty, the doors of the whole train, the signal to go, and the next stops of the timetable.

use rsz_scenery::timetable::station_caption;

use crate::screens::Ask;
use crate::screens::hands::Rows;
use crate::screens::timetable::{clock, lateness};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};
use crate::world::running::facts::conductor::ConductorFacts;
use crate::world::running::facts::service::ServiceFacts;

/// The width of the window at a scale of 1.
const WIDTH: f32 = 540.0;
/// So many stops are shown.
const STOPS: usize = 6;

/// The window, at the right side, so that the platform stays in sight. `facts` are nothing once the player walked away from the train.
pub fn show(ui: &mut Ui, facts: Option<&ConductorFacts>, service: Option<&ServiceFacts>) -> Option<Ask> {
    let whole = ui.canvas.whole();
    let margin = ui.px(18.0);
    let width = ui.px(WIDTH).min(whole.width() - margin * 2.0);
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let inner = width - ui.px(20.0) * 2.0;
    let things = facts.map_or(&[][..], |facts| &facts.things);
    let rows = Rows::new(ui, things, inner);
    let stops = facts
        .and(service)
        .filter(|service| !service.timetable.stops.is_empty());
    let shown = stops.map_or(0, |service| {
        let left = service.timetable.stops.len().saturating_sub(service.shown_from);
        left.min(STOPS)
    });
    let step = small * 1.55;
    let table = if shown > 0 {
        size * 1.8 + step * shown as f32 + ui.px(10.0)
    } else {
        0.0
    };
    let around = ui.px(20.0) * 2.0 + size * 1.9 + size * 1.5 + ui.px(20.0) + ui.px(ROW);
    let height = (around + rows.height(ui) + table).min(whole.height() - margin * 2.0);
    let rect = Rect::new(
        whole.max.x - margin - width,
        whole.centre().y - height * 0.5,
        width,
        height,
    );
    let mut room = ui.panel(rect);
    let ink = colour(palette::INK, 1.0);
    let faint = colour(palette::FAINT, 1.0);
    let title = ui.tr("conductor.title");
    let line = room.cut_top(size * 1.9);
    ui.canvas
        .text_in(line, size * 1.3, Weight::Bold, ink, Align::Left, &title);
    let line = room.cut_top(size * 1.5);
    if let Some(facts) = facts {
        ui.canvas
            .text_in(line, size, Weight::Regular, ink, Align::Left, &facts.name);
        if let Some(late) = stops.and_then(|service| service.late) {
            let (words, code) = lateness(late);
            let words = ui.say(&words).to_owned();
            ui.canvas
                .text_in(line, size, Weight::Bold, colour(code, 1.0), Align::Right, &words);
        }
    }
    room.cut_top(ui.px(10.0));
    let foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(10.0));
    let text = ui.tr("menu.close");
    let leaves =
        ui.button(Id::of("conductor close"), foot, &text, Look::Plain) || ui.take_key(NavKey::Escape);
    let mut asked = leaves.then_some(Ask::Back);
    if facts.is_none() {
        let text = ui.tr("conductor.nothing");
        ui.paragraph(&mut room, &text, TEXT, palette::FAINT);
        return asked;
    }
    if let Some(service) = stops.filter(|_| shown > 0) {
        let mut table = room.cut_bottom(table);
        table.cut_top(ui.px(10.0));
        let line = table.cut_top(size * 1.6);
        let title = ui.tr("conductor.stops");
        ui.canvas.text_in(
            line,
            size,
            Weight::Bold,
            colour(palette::ACCENT, 1.0),
            Align::Left,
            &title,
        );
        let list = service.timetable.stops.iter().enumerate();
        for (number, stop) in list.skip(service.shown_from).take(shown) {
            let mut line = table.cut_top(step);
            let is_next = number == service.next;
            let weight = if is_next { Weight::Bold } else { Weight::Regular };
            let code = if stop.arrival.is_some() || number == 0 {
                ink
            } else {
                faint
            };
            for time in [stop.departure, stop.arrival] {
                let own = line.cut_right(ui.px(66.0));
                let text = clock(time);
                ui.canvas.text_in(own, small, weight, code, Align::Right, &text);
            }
            let name = station_caption(&stop.station.written);
            ui.canvas.text_in(line, small, weight, code, Align::Left, &name);
        }
    }
    if let Some(action) = rows.show(ui, room, "conductor") {
        asked = Some(Ask::Do { action, afar: false });
    }
    asked
}
