// SPDX-License-Identifier: MPL-2.0
//! What somebody on foot can do at the vehicle beside them: a small list with a button for each thing, and why not where it can't be
//! done.

use rsz_core::End;
use rsz_sim::Action;

use crate::screens::Ask;
use crate::text::say_with;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};
use crate::world::running::facts::hands::{HandFacts, HandThing};

/// The width of the list at a scale of 1.
const WIDTH: f32 = 520.0;

/// A list of things with a button for each, worked out before it is drawn: why something can't be done may take more than one row.
pub(super) struct Rows<'t> {
    things: &'t [HandThing],
    notes: Vec<Vec<String>>,
}

/// The width of a button at a scale of 1, the height of a row and the room between two.
const BUTTON: f32 = 150.0;
const THING: f32 = 54.0;
const BETWEEN: f32 = 6.0;

impl<'t> Rows<'t> {
    /// For a list so wide.
    pub fn new(ui: &mut Ui, things: &'t [HandThing], width: f32) -> Self {
        let words = width - ui.px(12.0) * 2.0 - ui.px(BUTTON);
        let small = ui.px(SMALL);
        let note = |thing: &HandThing| {
            let text = ui.say(thing.refused.as_ref().unwrap_or(&thing.state)).to_owned();
            ui.canvas.fonts.wrap(&text, small, Weight::Regular, words)
        };
        Self {
            things,
            notes: things.iter().map(note).collect(),
        }
    }

    fn high(ui: &Ui, note: &[String]) -> f32 {
        ui.px(THING) + ui.px(SMALL) * 1.35 * note.len().saturating_sub(1) as f32
    }

    /// The height of all of it, of one row at least.
    pub fn height(&self, ui: &Ui) -> f32 {
        let all: f32 = self
            .notes
            .iter()
            .map(|note| Self::high(ui, note) + ui.px(BETWEEN))
            .sum();
        all.max(ui.px(THING))
    }

    /// Draws them. Gives what was pressed.
    pub fn show(&self, ui: &mut Ui, room: Rect, name: &'static str) -> Option<Action> {
        let (size, small) = (ui.px(TEXT), ui.px(SMALL));
        let step = small * 1.35;
        let mut pressed = None;
        ui.scroll(Id::of(name), room, |ui, room| {
            for (number, (thing, note)) in self.things.iter().zip(&self.notes).enumerate() {
                let mut own = room.cut_top(Self::high(ui, note));
                room.cut_top(ui.px(BETWEEN));
                let does = ui.say(&thing.does).to_owned();
                let button = own.cut_right(ui.px(BUTTON));
                let button = button.middle(button.width(), ui.px(ROW - 2.0));
                own.cut_right(ui.px(12.0));
                if thing.refused.is_none() {
                    if ui.button(Id::of((name, number)), button, &does, Look::Plain) {
                        pressed = Some(thing.action.clone());
                    }
                } else {
                    ui.canvas
                        .outline(button, ui.px(6.0), 1.0, colour(palette::RULE, 0.8));
                    let dim = colour(palette::FAINT, 0.55);
                    ui.canvas.text_in(
                        button.shrunk(ui.px(4.0)),
                        size,
                        Weight::Regular,
                        dim,
                        Align::Centre,
                        &does,
                    );
                }
                let mut upper = own;
                let mut lower = upper.cut_bottom(step * note.len() as f32 + ui.px(6.0));
                let name = ui.say(&thing.name).to_owned();
                let ink = colour(palette::INK, 1.0);
                ui.canvas
                    .text_in(upper, size, Weight::Regular, ink, Align::Left, &name);
                let code = if thing.refused.is_some() {
                    palette::CAUTION
                } else {
                    palette::FAINT
                };
                for text in note {
                    let place = lower.cut_top(step);
                    let ink = colour(code, 1.0);
                    ui.canvas
                        .text_in(place, small, Weight::Regular, ink, Align::Left, text);
                }
            }
        });
        pressed
    }
}

/// The window, at the right side, so that the coupler stays in sight. `facts` are nothing once the player walked away.
pub fn show(ui: &mut Ui, facts: Option<&HandFacts>) -> Option<Ask> {
    let whole = ui.canvas.whole();
    let margin = ui.px(18.0);
    let width = ui.px(WIDTH).min(whole.width() - margin * 2.0);
    let small = ui.px(SMALL);
    let things = facts.map_or(&[][..], |facts| &facts.things);
    let rows = Rows::new(ui, things, width - ui.px(20.0) * 2.0);
    let around = ui.px(20.0) * 2.0 + ui.px(104.0) + ui.px(ROW + 12.0);
    let height = (around + rows.height(ui)).min(whole.height() - margin * 2.0);
    let rect = Rect::new(
        whole.max.x - margin - width,
        whole.centre().y - height * 0.5,
        width,
        height,
    );
    let mut room = ui.panel(rect);
    let size = ui.px(TEXT);
    let ink = colour(palette::INK, 1.0);
    let faint = colour(palette::FAINT, 1.0);
    let title = ui.tr("hands.title");
    let line = room.cut_top(size * 1.9);
    ui.canvas
        .text_in(line, size * 1.3, Weight::Bold, ink, Align::Left, &title);
    if let Some(facts) = facts {
        let end = ui.tr(match facts.end {
            End::Front => "hands.front",
            End::Rear => "hands.rear",
        });
        let line = room.cut_top(size * 1.4);
        let text = format!("{} – {end}", facts.name);
        ui.canvas
            .text_in(line, size, Weight::Regular, ink, Align::Left, &text);
        let text = match (&facts.neighbour, facts.gap) {
            (Some(neighbour), _) => say_with("hands.coupled_with", &[("name", neighbour)]),
            (None, Some(gap)) => {
                let metres = crate::screens::aid::number(ui.language(), gap.max(0.0), 1);
                say_with("hands.next_at", &[("distance", &metres)])
            }
            (None, None) => crate::text::say("hands.alone"),
        };
        let line = room.cut_top(small * 1.6);
        let text = ui.say(&text).to_owned();
        ui.canvas
            .text_in(line, small, Weight::Regular, faint, Align::Left, &text);
    }
    room.cut_top(ui.px(10.0));
    let foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(10.0));
    let text = ui.tr("menu.close");
    let leaves = ui.button(Id::of("hands close"), foot, &text, Look::Plain) || ui.take_key(NavKey::Escape);
    let mut asked = leaves.then_some(Ask::Back);
    if facts.is_none() {
        let text = ui.tr("hands.nothing");
        ui.paragraph(&mut room, &text, TEXT, palette::FAINT);
        return asked;
    }
    if let Some(action) = rows.show(ui, room, "hands") {
        asked = Some(Ask::Do { action, afar: false });
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::plain;
    use crate::ui::UiInput;
    use rsz_core::VehicleId;
    use rsz_core::glam::Vec2;

    #[test]
    fn what_cannot_be_done_has_no_button() {
        let action = Action::Couple {
            vehicle: VehicleId(3),
            end: End::Front,
        };
        let thing = |refused| HandThing {
            name: plain("Sprzęg"),
            state: plain("rozłączony"),
            does: plain("Połącz"),
            action: action.clone(),
            refused,
        };
        let mut facts = HandFacts {
            vehicle: VehicleId(3),
            name: "TWE1-0231".into(),
            end: End::Front,
            neighbour: None,
            gap: Some(0.2),
            things: vec![thing(None)],
        };
        let press = |facts: &HandFacts| {
            let mut ui = Ui::default();
            let size = Vec2::new(1280.0, 720.0);
            ui.begin(size, UiInput::default(), 0.0);
            show(&mut ui, Some(facts));
            ui.end();
            ui.focus(Id::of(("hands", 0_usize)));
            let input = UiInput {
                keys: vec![NavKey::Enter],
                ..UiInput::default()
            };
            ui.begin(size, input, 0.0);
            show(&mut ui, Some(facts))
        };
        assert_eq!(
            press(&facts),
            Some(Ask::Do {
                action: action.clone(),
                afar: false
            })
        );
        facts.things = vec![thing(Some(plain("Pojazd musi najpierw stanąć.")))];
        assert_eq!(press(&facts), None);
    }
}
