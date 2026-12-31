// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (semaphore_window, obstacle_insert_window, obstacle_remove_window, vehicle_click_window)
//! The tools of an instructor on the card of the map: lamps one by one, obstacles, the signal of a train, commands to its driver. Nobody
//! else sees them.

use rsz_core::End;
use rsz_map::{Found, Thing};
use rsz_sim::Action;
use rsz_sim::signals::{COMMANDS, Instruction, TrainSignal};

use super::card::{Button, Card, Press, Row, action_of};
use crate::screens::aid::label;
use crate::text::say_with;
use crate::ui::canvas::Rect;
use crate::ui::widgets::Look;
use crate::ui::{Id, Ui, palette};
use crate::world::running::facts::map::MapFacts;
use crate::world::running::facts::map::dispatch::ToolFacts;

/// A number of a command has at most so many letters.
const LONGEST: usize = 12;

/// What was chosen last, for the next time.
#[derive(Clone, Debug, Default)]
pub(super) struct State {
    /// Which obstacle.
    obstacle: usize,
    /// Which command.
    command: usize,
    /// The numbers to send with it, as they were written.
    numbers: [String; 2],
}

/// A number somebody wrote. Nothing written is 0, as in the original.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return Some(0.0);
    }
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

fn does(text: String, what: Instruction) -> Button {
    Button {
        text,
        look: Look::Plain,
        press: Some(Press::Do(Action::Instruct(what))),
    }
}

/// Adds what an instructor can do with what was picked.
pub(super) fn add(ui: &Ui, card: &mut Card, state: &State, found: &Found, facts: &MapFacts, inner: f32) {
    let tools = &facts.tools;
    let instructs = tools.instructs;
    match found.thing {
        Thing::Signal(_) if !tools.lamps.is_empty() => {
            card.words(ui.tr("map.lamps"), palette::INK);
            card.words(ui.tr("map.lamps_note"), palette::SOFT);
            for (model, lamps) in &tools.lamps {
                let orders = facts.book.map.lamp_orders(*model, lamps);
                let button = |order: &rsz_map::Order| Button {
                    text: ui.say(&label(&order.label)).to_owned(),
                    look: Look::Plain,
                    press: action_of(order).map(Press::Do),
                };
                card.buttons(ui, inner, orders.iter().map(button).collect());
            }
        }
        Thing::Vehicle(vehicle) => {
            if let Some((_, now)) = tools.train.filter(|train| train.0 == vehicle) {
                card.words(ui.tr("map.train_signal"), palette::INK);
                let signals = [
                    ("map.signal_usual", TrainSignal::Usual),
                    ("map.signal_pc6", TrainSignal::Pc6),
                    ("map.signal_a1", TrainSignal::A1),
                ];
                let button = |(key, signal): (&str, TrainSignal)| {
                    let button = does(ui.tr(key), Instruction::TrainSignal { vehicle, signal });
                    if signal == now {
                        return Button {
                            look: Look::Chosen,
                            press: None,
                            ..button
                        };
                    }
                    button
                };
                card.rows.push(Row::Buttons(signals.map(button).into()));
                card.rows.extend([Row::Commands, Row::Numbers]);
                let text = COMMANDS.get(state.command).copied().unwrap_or(COMMANDS[0]);
                match [&state.numbers[0], &state.numbers[1]].map(|text| number(text)) {
                    [Some(first), Some(second)] => {
                        let what = Instruction::Command {
                            vehicle,
                            text: text.to_owned(),
                            values: [first, second],
                        };
                        card.buttons(ui, inner, vec![does(ui.tr("map.command_send"), what)]);
                    }
                    _ => card.words(ui.tr("map.command_numbers"), palette::CAUTION),
                }
            }
            let mend = |(vehicle, end, name): &(rsz_core::VehicleId, End, String)| {
                let key = match end {
                    End::Front => "map.mend_front",
                    End::Rear => "map.mend_rear",
                };
                let action = Action::RepairCoupler {
                    vehicle: *vehicle,
                    end: *end,
                };
                Button {
                    text: ui.say(&say_with(key, &[("name", name)])).to_owned(),
                    look: Look::Plain,
                    press: Some(Press::Do(action)),
                }
            };
            card.buttons(ui, inner, tools.broken.iter().map(mend).collect());
        }
        Thing::Track(path) if instructs => {
            if tools.obstacles.is_empty() {
                card.words(ui.tr("map.obstacle_none"), palette::QUIET);
                return;
            }
            let network = &facts.book.scenery.network;
            let kind = tools.obstacles.get(state.obstacle).or(tools.obstacles.first());
            let place = facts.book.map.on_rail(network, path, found.at);
            if let (Some((name, model)), Some(position)) = (kind, place) {
                card.rows.push(Row::Obstacles);
                let what = Instruction::Obstacle {
                    name: name.clone(),
                    model: model.clone(),
                    position,
                };
                card.buttons(ui, inner, vec![does(ui.tr("map.obstacle_put"), what)]);
            }
        }
        Thing::Obstacle(number) if instructs => {
            let clear = does(ui.tr("map.obstacle_clear"), Instruction::Clear(number));
            card.buttons(ui, inner, vec![clear]);
        }
        _ => {}
    }
}

/// Draws a row in which something is chosen or written.
pub(super) fn fill(ui: &mut Ui, place: Rect, row: &Row, state: &mut State, tools: &ToolFacts) {
    match row {
        Row::Obstacles => {
            let names: Vec<&str> = tools.obstacles.iter().map(|kind| &*kind.0).collect();
            state.obstacle = state.obstacle.min(names.len().saturating_sub(1));
            let name = ui.tr("map.obstacle_kind");
            ui.choice(Id::of("map obstacle"), place, &name, &mut state.obstacle, &names);
        }
        Row::Commands => {
            let name = ui.tr("map.command");
            ui.choice(Id::of("map command"), place, &name, &mut state.command, &COMMANDS);
        }
        Row::Numbers => {
            let mut place = place;
            let gap = ui.px(6.0);
            let wide = (place.width() - gap) * 0.5;
            let hints = ["map.command_first", "map.command_second"];
            for (at, (text, hint)) in state.numbers.iter_mut().zip(hints).enumerate() {
                let own = place.cut_left(wide);
                place.cut_left(gap);
                let hint = ui.tr(hint);
                ui.text_field(Id::of(("map number", at)), own, &hint, text, LONGEST);
            }
        }
        Row::Words(..) | Row::Buttons(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_as_people_write_it() {
        assert_eq!(number(""), Some(0.0));
        assert_eq!(number(" 12,5 "), Some(12.5));
        assert_eq!(number("-1"), Some(-1.0));
        for wrong in ["a", "1e999", "nan", "1 2"] {
            assert_eq!(number(wrong), None, "{wrong}");
        }
    }
}
