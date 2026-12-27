// SPDX-License-Identifier: MPL-2.0
//! What somebody on foot can do at the vehicle beside them: a list with a button for each thing, and why not where it can't be done.

use rsz_core::End;
use rsz_sim::Action;

use crate::screens::Ask;
use crate::screens::page::{Entry, WINDOW, window};
use crate::text::say_with;
use crate::ui::canvas::Rect;
use crate::ui::widgets::Look;
use crate::ui::{INSIDE, Id, Role, Ui, palette};
use crate::world::running::facts::hands::{HandFacts, HandThing};

/// The words of a thing: its name, how it is or why nothing can be done with it, and what can be done.
fn entry(ui: &Ui, thing: &HandThing) -> [String; 3] {
    let note = thing.refused.as_ref().unwrap_or(&thing.state);
    [&thing.name, note, &thing.does].map(|text| ui.say(text).to_owned())
}

/// The height of a list of things.
pub(super) fn height(ui: &Ui, things: &[HandThing], width: f32) -> f32 {
    things.iter().map(|thing| draw(ui, thing, width)).sum()
}

fn draw(ui: &Ui, thing: &HandThing, width: f32) -> f32 {
    let [name, note, does] = entry(ui, thing);
    let button = [(Id::of("measured"), does.as_str(), Look::Plain)];
    let is_refused = thing.refused.is_some();
    Entry {
        name: &name,
        note: &note,
        code: palette::SOFT,
        quiet: is_refused,
        shy: None,
        all: if is_refused { &[] } else { &button },
    }
    .height(ui, width)
}

/// Draws a list of things with a button for each. Gives what was pressed.
pub(super) fn list(ui: &mut Ui, room: Rect, things: &[HandThing], of: &'static str) -> Option<Action> {
    let mut pressed = None;
    ui.scroll(Id::of(of), room, |ui, room| {
        for (number, thing) in things.iter().enumerate() {
            let [name, note, does] = entry(ui, thing);
            let button = [(Id::of((of, number)), does.as_str(), Look::Plain)];
            let is_refused = thing.refused.is_some();
            let entry = Entry {
                name: &name,
                note: &note,
                code: palette::SOFT,
                quiet: is_refused,
                shy: None,
                all: if is_refused { &[] } else { &button },
            };
            if entry.show(ui, room).is_some() {
                pressed = Some(thing.action.clone());
            }
        }
    });
    pressed
}

/// The width of the words in a window of a drive.
pub(super) fn inner(ui: &Ui) -> f32 {
    let whole = ui.canvas.whole().width();
    ui.px(WINDOW).min(whole * 0.94) - ui.px(INSIDE) * 2.0
}

/// The window at the right side, so that what one works at stays in sight, over what begins at `foot`. `facts` are nothing once the
/// player walked away.
pub fn show(ui: &mut Ui, facts: Option<&HandFacts>, foot: f32) -> Option<Ask> {
    let title = ui.tr("hands.title");
    let width = inner(ui);
    let Some(facts) = facts else {
        let text = ui.tr("hands.nothing");
        let high = ui.words_height(Role::TEXT, &text, width) + ui.px(4.0);
        let (mut room, leaves) = window(ui, WINDOW, high, foot, &title);
        ui.words(&mut room, Role::TEXT, palette::SOFT, &text);
        return leaves.then_some(Ask::Back);
    };
    let end = ui.tr(match facts.end {
        End::Front => "hands.front",
        End::Rear => "hands.rear",
    });
    let next = match (&facts.neighbour, facts.gap) {
        (Some(neighbour), _) => say_with("hands.coupled_with", &[("name", neighbour)]),
        (None, Some(gap)) => {
            let metres = crate::screens::aid::number(ui.language(), gap.max(0.0), 1);
            say_with("hands.next_at", &[("distance", &metres)])
        }
        (None, None) => crate::text::say("hands.alone"),
    };
    let next = ui.say(&next).to_owned();
    let what = format!("{}, {end}", facts.name);
    let head =
        ui.words_height(Role::LEAD, &what, width) + ui.words_height(Role::NOTE, &next, width) + ui.px(10.0);
    let high = head + height(ui, &facts.things, width);
    let (mut room, leaves) = window(ui, WINDOW, high, foot, &title);
    ui.words(&mut room, Role::LEAD, palette::INK, &what);
    ui.words(&mut room, Role::NOTE, palette::SOFT, &next);
    room.cut_top(ui.px(10.0));
    let action = list(ui, room, &facts.things, "hands");
    let asked = action.map(|action| Ask::Do { action, afar: false });
    asked.or(leaves.then_some(Ask::Back))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::plain;
    use crate::ui::{NavKey, UiInput};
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
            show(&mut ui, Some(facts), 720.0);
            ui.end();
            ui.focus(Id::of(("hands", 0_usize)));
            let input = UiInput {
                keys: vec![NavKey::Enter],
                ..UiInput::default()
            };
            ui.begin(size, input, 0.0);
            show(&mut ui, Some(facts), 720.0)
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
