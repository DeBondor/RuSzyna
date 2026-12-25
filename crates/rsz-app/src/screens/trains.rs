// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/drivermode.cpp (the keys F5 and Shift with a digit) in what they do
//! The trains of the scenery, to look at them and to take one over, and the events its author put on keys.

use rsz_core::glam::DVec3;
use rsz_input::Command;

use crate::screens::Ask;
use crate::screens::aid::distance;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, SMALL, TEXT, Ui, palette};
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
}

fn driver_key(driver: DrivenBy) -> &'static str {
    match driver {
        DrivenBy::Nobody => "trains.nobody",
        DrivenBy::Computer => "trains.computer",
        DrivenBy::Person => "trains.person",
        DrivenBy::Me => "trains.me",
    }
}

fn text(ui: &mut Ui, room: Rect, size: f32, weight: Weight, code: u32, words: &str) {
    ui.canvas
        .text_in(room, size, weight, colour(code, 1.0), Align::Left, words);
}

/// A train with its buttons.
fn row(ui: &mut Ui, room: &mut Rect, train: &TrainFact, eyes: DVec3) -> Option<Ask> {
    let mut asked = None;
    let card = room.cut_top(ui.px(64.0));
    room.cut_top(ui.px(8.0));
    let own = train.driver == DrivenBy::Me;
    let ground = if own { palette::SIGN } else { palette::CARD };
    ui.canvas.rect(card, ui.px(6.0), colour(ground, 0.92));
    let mut inner = card.shrunk(ui.px(10.0));
    let button = |ui: &mut Ui, inner: &mut Rect, key: &str, look| {
        let words = ui.tr(key);
        let wide = ui.canvas.fonts.width(&words, ui.px(TEXT), Weight::Bold) + ui.px(26.0);
        let place = inner.cut_right(wide);
        inner.cut_right(ui.px(8.0));
        let place = place.middle(place.width(), ui.px(ROW - 4.0));
        ui.button(Id::of((key, train.vehicle)), place, &words, look)
    };
    let away = train.position.distance(eyes);
    if button(ui, &mut inner, "inspect.open", Look::Plain) {
        asked = Some(Ask::Inspect(train.vehicle));
    }
    match train.driver {
        DrivenBy::Me => {
            if button(ui, &mut inner, "trains.leave_to_computer", Look::Plain) {
                asked = Some(Ask::Command(Command::AiDriverEnable));
            }
        }
        DrivenBy::Person => {}
        DrivenBy::Nobody | DrivenBy::Computer => {
            if let Some(cab) = train.cab {
                if away <= NEAR {
                    if button(ui, &mut inner, "trains.take", Look::Main) {
                        asked = Some(Ask::Sit {
                            vehicle: train.vehicle,
                            cab,
                        });
                    }
                } else if button(ui, &mut inner, "trains.look", Look::Plain) {
                    asked = Some(Ask::LookAt(train.vehicle));
                }
            } else if button(ui, &mut inner, "trains.look", Look::Plain) {
                asked = Some(Ask::LookAt(train.vehicle));
            }
        }
    }
    let language = ui.language();
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let right = inner.cut_right(ui.px(130.0));
    let mut upper = inner;
    let lower = upper.cut_bottom(inner.height() * 0.46);
    let title = match (train.train.is_empty(), train.to.is_empty()) {
        (true, _) => train.name.clone(),
        (false, true) => format!("{} · {}", train.train, train.name),
        (false, false) => format!("{} → {}", train.train, train.to),
    };
    text(ui, upper, size, Weight::Bold, palette::INK, &title);
    let mut facts = vec![ui.tr(driver_key(train.driver))];
    if !train.train.is_empty() && !train.to.is_empty() {
        facts.push(train.name.clone());
    }
    if !train.next.is_empty() && train.next != train.to {
        facts.push(format!("{} {}", ui.tr("trains.next"), train.next));
    }
    facts.push(format!("{:.0} m", train.length));
    text(
        ui,
        lower,
        small,
        Weight::Regular,
        palette::FAINT,
        &facts.join(" · "),
    );
    let mut upper = right;
    let lower = upper.cut_bottom(right.height() * 0.46);
    let speed = format!("{:.0} km/h", train.speed);
    let ink = colour(palette::INK, 1.0);
    ui.canvas
        .text_in(upper, size, Weight::Regular, ink, Align::Right, &speed);
    if !own {
        let away = distance(language, away);
        let faint = colour(palette::FAINT, 1.0);
        ui.canvas
            .text_in(lower, small, Weight::Regular, faint, Align::Right, &away);
    }
    asked
}

/// The window.
pub fn show(ui: &mut Ui, shown: &Shown<'_>) -> Option<Ask> {
    let title = ui.tr("trains.title");
    let (room, leaves) = crate::screens::board(ui, 820.0, 640.0, &title);
    let mut asked = leaves.then_some(Ask::Back);
    let Some(facts) = shown.facts else {
        let size = ui.px(TEXT);
        let words = ui.tr("trains.none");
        text(ui, room, size, Weight::Regular, palette::FAINT, &words);
        return asked;
    };
    ui.scroll(Id::of("trains"), room, |ui, room| {
        if !facts.events.is_empty() {
            let words = ui.tr("trains.events");
            ui.label(room, &words, palette::ACCENT);
            for event in &facts.events {
                let mut row = room.cut_top(ui.px(ROW));
                room.cut_top(ui.px(4.0));
                let button = row.cut_right(ui.px(130.0));
                row.cut_right(ui.px(10.0));
                let words = ui.tr("trains.run");
                if ui.button(Id::of(("event", event.key)), button, &words, Look::Plain) {
                    asked = Some(Ask::SceneryEvent(event.key));
                }
                let key = shown.keys.get(usize::from(event.key)).cloned().flatten();
                let name = if event.does.is_empty() {
                    ui.tr("trains.event_unnamed")
                } else {
                    let more = if event.more { "…" } else { "" };
                    format!("{}{more}", event.does.join(", "))
                };
                let key = key.unwrap_or_else(|| event.key.to_string());
                let small = ui.px(SMALL);
                let wide = ui.canvas.fonts.width("Shift + 0", small, Weight::Bold) + ui.px(24.0);
                let place = row.cut_left(wide);
                text(ui, place, small, Weight::Bold, palette::ACCENT, &key);
                text(ui, row, small, Weight::Regular, palette::INK, &name);
            }
            room.cut_top(ui.px(12.0));
        }
        let words = ui.tr("trains.trains");
        ui.label(room, &words, palette::ACCENT);
        if facts.trains.is_empty() {
            let words = ui.tr("trains.no_trains");
            ui.paragraph(room, &words, TEXT, palette::FAINT);
        }
        for train in &facts.trains {
            if let Some(ask) = row(ui, room, train, shown.eyes) {
                asked = Some(ask);
            }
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
        };
        let mut ui = Ui::default();
        let size = Vec2::new(1280.0, 900.0);
        ui.begin(size, UiInput::default(), 0.0);
        show(&mut ui, &shown);
        ui.end();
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
