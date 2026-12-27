// SPDX-License-Identifier: MPL-2.0
//! The window of a conductor: the duty, the doors of the whole train, the signal to go, and the next stops of the timetable.

use rsz_core::glam::Vec2;
use rsz_scenery::timetable::station_caption;

use crate::screens::Ask;
use crate::screens::hands::{height, inner, list};
use crate::screens::page::{GROUP, WINDOW, group, window};
use crate::screens::timetable::{clock, lateness};
use crate::ui::canvas::{Align, Rect};
use crate::ui::{Role, Ui, palette};
use crate::world::running::facts::conductor::ConductorFacts;
use crate::world::running::facts::service::ServiceFacts;

/// So many stops are shown, in rows so high.
const STOPS: usize = 6;
const STOP: f32 = 28.0;
/// The window, at the right side, so that the platform stays in sight. `facts` are nothing once the player walked away from the train.
pub fn show(
    ui: &mut Ui,
    facts: Option<&ConductorFacts>,
    service: Option<&ServiceFacts>,
    foot: f32,
) -> Option<Ask> {
    let title = ui.tr("conductor.title");
    let width = inner(ui);
    let Some(facts) = facts else {
        let text = ui.tr("conductor.nothing");
        let high = ui.words_height(Role::TEXT, &text, width) + ui.px(4.0);
        let (mut room, leaves) = window(ui, WINDOW, high, foot, &title);
        ui.words(&mut room, Role::TEXT, palette::SOFT, &text);
        return leaves.then_some(Ask::Back);
    };
    let service = service.filter(|service| !service.timetable.stops.is_empty());
    let shown = service.map_or(0, |service| {
        let left = service.timetable.stops.len().saturating_sub(service.shown_from);
        left.min(STOPS)
    });
    let table = if shown > 0 {
        ui.px(GROUP + STOP * shown as f32)
    } else {
        0.0
    };
    let name = ui.px(Role::LEAD.line + 10.0);
    let high = name + height(ui, &facts.things, width) + table;
    let (mut room, leaves) = window(ui, WINDOW, high, foot, &title);

    let mut line = room.cut_top(ui.px(Role::LEAD.line));
    if let Some(late) = service.and_then(|service| service.late) {
        let (words, code) = lateness(late);
        let words = ui.say(&words).to_owned();
        let place = line.cut_right(ui.width(Role::CONTROL, &words) + 1.0);
        ui.write(place, Role::CONTROL, palette::SOFT, Align::Right, &words);
        let lamp = Vec2::new(place.min.x - ui.px(12.0), place.centre().y);
        ui.lamp(lamp, ui.px(4.5), code, 1.0);
        line.cut_right(ui.px(28.0));
    }
    ui.write(line, Role::LEAD, palette::INK, Align::Left, &facts.name);
    room.cut_top(ui.px(10.0));

    // on a low picture the doors matter more than the stops
    let least = ui.px(150.0).min(room.height());
    let mut stops = if room.height() - table >= least {
        room.cut_bottom(table)
    } else {
        Rect::new(room.min.x, room.max.y, room.width(), 0.0)
    };
    if let Some(service) = service.filter(|_| shown > 0 && stops.height() > 0.0) {
        let heading = ui.tr("conductor.stops");
        group(ui, &mut stops, &heading);
        let list = service.timetable.stops.iter().enumerate();
        for (number, stop) in list.skip(service.shown_from).take(shown) {
            let mut line = stops.cut_top(ui.px(STOP));
            let role = if number == service.next {
                Role::DATA.strong()
            } else {
                Role::DATA
            };
            // what the train only passes stands back
            let code = if stop.arrival.is_some() || number == 0 {
                palette::INK
            } else {
                palette::SOFT
            };
            for time in [stop.departure, stop.arrival] {
                let own = line.cut_right(ui.px(58.0));
                ui.write(own, role, code, Align::Right, &clock(time));
            }
            let name = station_caption(&stop.station.written);
            ui.write(line, role, code, Align::Left, &name);
        }
    }
    let action = list(ui, room, &facts.things, "conductor");
    let asked = action.map(|action| Ask::Do { action, afar: false });
    asked.or(leaves.then_some(Ask::Back))
}
