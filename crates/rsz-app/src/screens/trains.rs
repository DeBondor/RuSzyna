// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/drivermode.cpp (the keys F5 and Shift with a digit) in what they do
//! The trains of the scenery, to look at them and to take one over, and the events its author put on keys.

use rsz_core::glam::DVec3;
use rsz_input::Command;

use crate::screens::Ask;
use crate::screens::aid::distance;
use crate::screens::page::{Entry, WINDOW, group, scrolled, window};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, Role, Ui, palette};
use crate::world::running::facts::trains::{DrivenBy, TrainFact, TrainFacts};

/// A train is taken over from this near, metres: from the camera, as in the original.
const NEAR: f64 = 50.0;

/// Everything the window is given.
pub struct Shown<'s> {
    /// The lists. Nothing where nobody has any.
    pub facts: Option<&'s TrainFacts>,
    /// Where the player looks from.
    pub eyes: DVec3,
    /// The keys of the events, by their digits.
    pub keys: [Option<String>; 10],
    /// Where what stands in the lower right corner begins.
    pub foot: f32,
}

/// Nearly all of them are driven by the computer: only what is otherwise is worth a word.
fn driver_key(driver: DrivenBy) -> Option<&'static str> {
    match driver {
        DrivenBy::Computer => None,
        DrivenBy::Nobody => Some("trains.nobody"),
        DrivenBy::Person => Some("trains.person"),
        DrivenBy::Me => Some("trains.me"),
    }
}

/// A train with what can be done with it. The one of the player stands on the ground of what is chosen.
fn row(ui: &mut Ui, room: &mut Rect, train: &TrainFact, eyes: DVec3) -> Option<Ask> {
    let away = train.position.distance(eyes);
    let own = train.driver == DrivenBy::Me;
    let look_at = ("trains.look", Look::Plain, Ask::LookAt(train.vehicle));
    let mut ways = Vec::new();
    match (train.driver, train.cab) {
        (DrivenBy::Me, _) => ways.push((
            "trains.leave_to_computer",
            Look::Plain,
            Ask::Command(Command::AiDriverEnable),
        )),
        (DrivenBy::Person, _) => {}
        (_, Some(cab)) if away <= NEAR => {
            let sit = Ask::Sit {
                vehicle: train.vehicle,
                cab,
            };
            ways.push(("trains.take", Look::Main, sit));
        }
        _ => ways.push(look_at),
    }
    ways.push(("inspect.open", Look::Quiet, Ask::Inspect(train.vehicle)));
    let names: Vec<String> = ways.iter().map(|(key, ..)| ui.tr(key)).collect();
    let buttons: Vec<(Id, &str, Look)> = ways
        .iter()
        .zip(&names)
        .map(|((key, look, _), name)| (Id::of((*key, train.vehicle)), name.as_str(), *look))
        .collect();
    let title = match (train.train.is_empty(), train.to.is_empty()) {
        (true, _) => train.name.clone(),
        (false, true) => format!("{} · {}", train.train, train.name),
        (false, false) => format!("{} – {}", train.train, train.to),
    };
    let mut facts = Vec::new();
    if !own {
        facts.push(distance(ui.language(), away));
    }
    facts.extend(driver_key(train.driver).map(|key| ui.tr(key)));
    if !train.train.is_empty() && !train.to.is_empty() {
        facts.push(train.name.clone());
    }
    facts.push(format!("{:.0} km/h", train.speed));
    if !train.next.is_empty() && train.next != train.to {
        facts.push(format!("{} {}", ui.tr("trains.next"), train.next));
    }
    // the keyboard comes to the row first, and to its buttons from there
    let is_at = ui.is_focused(Id::of(("trains.look", train.vehicle)))
        || buttons.iter().any(|(id, ..)| ui.is_focused(*id));
    let entry = Entry {
        name: &title,
        note: &facts.join(" · "),
        code: palette::SOFT,
        quiet: false,
        shy: (!own).then_some(is_at),
        all: &buttons,
    };
    let mut place = *room;
    place.min.x -= ui.px(12.0);
    place.max.y = place.min.y + entry.height(ui, room.width());
    let round = ui.px(6.0);
    let mut looked = false;
    if own {
        ui.canvas.rect(place, round, colour(palette::CHOSEN, 1.0));
    } else {
        // the row itself shows the train, beside its buttons
        let mut row = place;
        let taken: f32 = buttons
            .iter()
            .map(|(_, name, _)| ui.button_width(name) + ui.px(8.0))
            .sum();
        row.cut_right(taken + ui.px(8.0));
        let id = Id::of(("trains.look", train.vehicle));
        let touch = ui.touch(id, row, false);
        let is_near = ui.input.pointer.is_some_and(|pointer| place.contains(pointer));
        if is_near || touch.focused {
            ui.canvas.rect(place, round, colour(palette::HOVER, 1.0));
        }
        if touch.focused {
            ui.focus_ring(place.shrunk(ui.px(2.0)), round);
        }
        looked = touch.clicked;
    }
    if let Some(pressed) = entry.show(ui, room) {
        return ways.into_iter().nth(pressed).map(|(.., ask)| ask);
    }
    looked.then_some(Ask::LookAt(train.vehicle))
}

/// The window.
pub fn show(ui: &mut Ui, shown: &Shown<'_>) -> Option<Ask> {
    let title = ui.tr("trains.title");
    let id = Id::of("trains");
    let high = if shown.facts.is_some() {
        scrolled(ui, id)
    } else {
        ui.px(Role::TEXT.line * 2.0)
    };
    let (mut room, leaves) = window(ui, WINDOW, high, shown.foot, &title);
    let mut asked = leaves.then_some(Ask::Back);
    let Some(facts) = shown.facts else {
        let words = ui.tr("trains.none");
        ui.words(&mut room, Role::TEXT, palette::SOFT, &words);
        return asked;
    };
    // the ground of the own train reaches out to the left of its words
    room.min.x -= ui.px(12.0);
    ui.scroll(id, room, |ui, room| {
        room.cut_left(ui.px(12.0));
        if facts.trains.is_empty() {
            let words = ui.tr("trains.no_trains");
            ui.words(room, Role::TEXT, palette::SOFT, &words);
        }
        for train in &facts.trains {
            if let Some(ask) = row(ui, room, train, shown.eyes) {
                asked = Some(ask);
            }
        }
        if facts.events.is_empty() {
            return;
        }
        let words = ui.tr("trains.events");
        group(ui, room, &words);
        for event in &facts.events {
            let mut row = room.cut_top(ui.px(ROW + 4.0));
            let words = ui.tr("trains.run");
            let button = row.cut_right(ui.button_width(&words));
            let button = button.middle(button.width(), ui.px(ROW));
            if ui.button(Id::of(("event", event.key)), button, &words, Look::Plain) {
                asked = Some(Ask::SceneryEvent(event.key));
            }
            row.cut_right(ui.px(12.0));
            let key = shown.keys.get(usize::from(event.key)).cloned().flatten();
            let key = key.unwrap_or_else(|| event.key.to_string());
            let mut place = row.cut_left(ui.key_width("Shift + 0").max(ui.key_width(&key)));
            place.cut_top(ui.px(8.0));
            ui.key(place.min, &key);
            row.cut_left(ui.px(12.0));
            let name = if event.does.is_empty() {
                ui.tr("trains.event_unnamed")
            } else {
                let more = if event.more { "…" } else { "" };
                format!("{}{more}", event.does.join(", "))
            };
            let role = Role::CONTROL;
            let name = ui
                .canvas
                .fonts
                .fit(&name, ui.px(role.size), role.face, row.width());
            ui.write(row, role, palette::INK, Align::Left, &name);
        }
    });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{NavKey, UiInput};
    use rsz_core::VehicleId;
    use rsz_core::glam::Vec2;

    fn press(train: &TrainFact, key: &'static str) -> Option<Ask> {
        let facts = TrainFacts {
            trains: vec![train.clone()],
            events: Vec::new(),
        };
        let shown = Shown {
            facts: Some(&facts),
            eyes: DVec3::ZERO,
            keys: Default::default(),
            foot: 900.0,
        };
        let mut ui = Ui::default();
        let size = Vec2::new(1280.0, 900.0);
        for _ in 0..2 {
            ui.begin(size, UiInput::default(), 0.0);
            show(&mut ui, &shown);
            ui.end();
            ui.focus(Id::of(("trains.look", train.vehicle)));
        }
        ui.focus(Id::of((key, train.vehicle)));
        let input = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        ui.begin(size, input, 0.0);
        show(&mut ui, &shown)
    }

    #[test]
    fn a_train_is_taken_over_from_near_and_looked_at_from_afar() {
        let mut train = TrainFact {
            vehicle: VehicleId(4),
            cab: Some(2),
            train: "101".into(),
            name: "TEK4-007".into(),
            to: "Próbowice".into(),
            next: String::new(),
            driver: DrivenBy::Computer,
            speed: 40.0,
            vehicles: 3,
            length: 60.0,
            position: DVec3::new(30.0, 0.0, 0.0),
        };
        let sit = Some(Ask::Sit {
            vehicle: VehicleId(4),
            cab: 2,
        });
        assert_eq!(press(&train, "trains.take"), sit);
        train.position.x = 900.0;
        assert_eq!(press(&train, "trains.look"), Some(Ask::LookAt(VehicleId(4))));
        // nobody is thrown out of their seat
        train.driver = DrivenBy::Person;
        train.position.x = 0.0;
        assert_eq!(press(&train, "trains.take"), None);
        // but everybody may look
        assert_eq!(press(&train, "inspect.open"), Some(Ask::Inspect(VehicleId(4))));
    }
}
