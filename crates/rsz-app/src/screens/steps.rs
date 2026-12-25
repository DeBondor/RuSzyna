// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (scenario_panel::render) in the hints
//! What to do next, with its key: the advice of the assistant before the train moves, the steps of the computer driver afterwards.
//! What is done is ticked off, and the control which does the next step has a mark in the cab.

use rsz_core::glam::Vec2;
use rsz_launcher_core::text::Message;

use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{SMALL, TEXT, Ui, palette};
use crate::world::running::facts::steps::{Mark, StepFact};
use crate::world::scene::{AdviceScene, DrivingScene};

/// A step which is done stays, with its tick, seconds.
const TICKED: f64 = 2.5;
/// Slower than this the assistant speaks, km/h: he leads until the train moves.
const MOVES: f64 = 5.0;
/// So many steps are shown at a time.
const MOST: usize = 4;

/// The steps of the last look, and those ticked off since.
#[derive(Clone, Debug, Default)]
pub struct State {
    last: Vec<Message>,
    done: Vec<(Message, f64)>,
}

/// What is to be done now.
#[derive(Clone, Copy, Debug)]
pub enum Now<'s> {
    /// The assistant says so.
    Advice(&'s AdviceScene),
    /// These steps wait.
    Steps(&'s [StepFact]),
    /// Nothing.
    Nothing,
}

/// Which of the two speaks. What can't wait, as the vigilance device, is always the assistant's.
pub fn now<'s>(driving: &'s DrivingScene, steps: Option<&'s [StepFact]>) -> Now<'s> {
    match &driving.advice {
        Some(advice) if advice.command.is_some() || driving.speed < MOVES => Now::Advice(advice),
        _ => match steps {
            Some(steps) if !steps.is_empty() => Now::Steps(steps),
            _ => Now::Nothing,
        },
    }
}

impl Now<'_> {
    /// The control to be marked in the cab.
    pub fn mark(&self) -> Option<Mark> {
        match self {
            Now::Advice(advice) => advice.mark,
            Now::Steps(steps) => steps.iter().find_map(|step| step.mark),
            Now::Nothing => None,
        }
    }

    /// The names of what is to be done, without that which one only waits for: nobody does it, so nobody has it ticked off.
    fn names(&self) -> Vec<Message> {
        match self {
            Now::Advice(advice) => advice.command.map(|_| advice.name.clone()).into_iter().collect(),
            Now::Steps(steps) => {
                let done = steps.iter().filter(|step| !step.commands.is_empty());
                done.map(|step| step.name.clone()).collect()
            }
            Now::Nothing => Vec::new(),
        }
    }
}

impl State {
    /// Follows what is to be done, so that what is gone from it is ticked off. `seconds` have passed.
    pub fn follow(&mut self, now: &Now<'_>, seconds: f64) {
        for done in &mut self.done {
            done.1 -= seconds;
        }
        self.done.retain(|done| done.1 > 0.0);
        let names = now.names();
        if names != self.last {
            for gone in self.last.iter().filter(|last| !names.contains(last)) {
                self.done.push((gone.clone(), TICKED));
            }
            // what comes back wasn't done after all
            self.done.retain(|done| !names.contains(&done.0));
            let excess = self.done.len().saturating_sub(MOST);
            self.done.drain(..excess);
            self.last = names;
        }
    }

    /// Nobody drives any more.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Those ticked off just now.
    pub fn done(&self) -> impl Iterator<Item = &Message> {
        self.done.iter().map(|done| &done.0)
    }
}

/// A tick in a square.
fn tick(ui: &mut Ui, at: Vec2, size: f32, code: u32) {
    let point = |x: f32, y: f32| at + Vec2::new(x, y) * size;
    let ink = colour(code, 1.0);
    let width = size * 0.16;
    ui.canvas.line(point(0.12, 0.55), point(0.40, 0.82), width, ink);
    ui.canvas.line(point(0.40, 0.82), point(0.88, 0.22), width, ink);
}

/// What the panel says.
pub struct Shown<'s> {
    /// What is to be done.
    pub now: Now<'s>,
    /// The keys for it, in the order of the steps; the advice has only one.
    pub keys: Vec<Option<String>>,
}

/// Draws the panel in the upper left corner under `top`. Returns where it ends.
pub fn show(ui: &mut Ui, state: &State, shown: &Shown<'_>, top: f32) -> f32 {
    let done: Vec<String> = state.done().map(|name| ui.say(name).to_owned()).collect();
    if matches!(shown.now, Now::Nothing) && done.is_empty() {
        return top;
    }
    let (margin, pad) = (ui.px(18.0), ui.px(14.0));
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let widest = ui.px(330.0);
    let left = margin + pad;
    // measured first, drawn afterwards on the ground that fits
    enum Row {
        Text(String, f32, Weight, u32),
        Key(String, String),
        Tick(String),
        Room(f32),
    }
    let mut rows: Vec<Row> = Vec::new();
    let write = |ui: &Ui, rows: &mut Vec<Row>, text: &str, size: f32, weight, code| {
        for part in ui.canvas.fonts.wrap(text, size, weight, widest) {
            rows.push(Row::Text(part, size, weight, code));
        }
    };
    for name in &done {
        rows.push(Row::Tick(name.clone()));
    }
    if !done.is_empty() && !matches!(shown.now, Now::Nothing) {
        rows.push(Row::Room(small * 0.5));
    }
    let title = ui.tr("drive.next_step");
    match shown.now {
        Now::Nothing => {}
        Now::Advice(advice) => {
            rows.push(Row::Text(title, small, Weight::Regular, palette::ACCENT));
            let (name, why) = (ui.say(&advice.name).to_owned(), ui.say(&advice.why).to_owned());
            write(ui, &mut rows, &name, size, Weight::Bold, palette::INK);
            write(ui, &mut rows, &why, small, Weight::Regular, palette::INK);
            for obstacle in &advice.obstacles {
                let text = ui.say(obstacle).to_owned();
                write(ui, &mut rows, &text, small, Weight::Regular, palette::CAUTION);
            }
            rows.push(Row::Room(small * 0.4));
            let key = shown.keys.first().cloned().flatten();
            match (key, advice.command) {
                (Some(key), Some((_, held))) => {
                    let what = ui.tr(if held { "drive.hold" } else { "drive.press" });
                    rows.push(Row::Key(key, what));
                }
                (None, Some(_)) => {
                    // the control has no key of its own: it is worked by the mouse
                    let text = ui.tr("drive.click");
                    write(ui, &mut rows, &text, small, Weight::Regular, palette::FAINT);
                }
                _ => {
                    let text = ui.tr("drive.wait");
                    write(ui, &mut rows, &text, small, Weight::Regular, palette::FAINT);
                }
            }
        }
        Now::Steps(steps) => {
            rows.push(Row::Text(title, small, Weight::Regular, palette::ACCENT));
            for (place, step) in steps.iter().take(MOST).enumerate() {
                let name = ui.say(&step.name).to_owned();
                let (size, weight) = if place == 0 {
                    (size, Weight::Bold)
                } else {
                    (small, Weight::Regular)
                };
                write(ui, &mut rows, &name, size, weight, palette::INK);
                if let Some(Some(key)) = shown.keys.get(place)
                    && place == 0
                {
                    let what = ui.tr("drive.press");
                    rows.push(Row::Key(key.clone(), what));
                    rows.push(Row::Room(small * 0.4));
                }
            }
            if steps.len() > MOST {
                let more = format!("+{}", steps.len() - MOST);
                rows.push(Row::Text(more, small, Weight::Regular, palette::FAINT));
            }
        }
    }
    let key_row = ui.px(30.0);
    let height_of = |row: &Row| match row {
        Row::Text(_, size, ..) => size * 1.38,
        Row::Key(..) => key_row,
        Row::Tick(_) => small * 1.5,
        Row::Room(height) => *height,
    };
    let height = rows.iter().map(height_of).sum::<f32>() + pad * 2.0;
    let ground = Rect::new(margin, top, widest + pad * 2.0, height);
    ui.sheet(ground);
    let mark = Rect::new(margin, top + pad, ui.px(3.0), height - pad * 2.0);
    ui.canvas.rect(mark, ui.px(1.5), colour(palette::ACCENT, 1.0));
    let mut y = top + pad;
    for row in &rows {
        let room = Rect::new(left, y, widest, height_of(row));
        match row {
            Row::Text(text, size, weight, code) => {
                ui.canvas
                    .text_in(room, *size, *weight, colour(*code, 1.0), Align::Left, text);
            }
            Row::Key(key, what) => {
                ui.key_hint(Vec2::new(left, y + ui.px(2.0)), key, what);
            }
            Row::Tick(text) => {
                tick(ui, Vec2::new(left, y + small * 0.2), small, palette::CLEAR);
                let mut room = room;
                room.cut_left(small * 1.5);
                ui.canvas.text_in(
                    room,
                    small,
                    Weight::Regular,
                    colour(palette::CLEAR, 1.0),
                    Align::Left,
                    text,
                );
            }
            Row::Room(_) => {}
        }
        y += height_of(row);
    }
    top + height + ui.px(10.0)
}

/// Where the left column ends, pixels.
pub fn right_edge(ui: &Ui) -> f32 {
    ui.px(18.0 + 330.0 + 14.0 * 2.0)
}

/// A ring around the control in the picture at `at`, pixels.
pub fn ring(ui: &mut Ui, at: Vec2) {
    let beat = (ui.time() * std::f64::consts::TAU * 0.8).sin() as f32 * 0.5 + 0.5;
    let radius = ui.px(17.0 + 4.0 * beat);
    let around = |radius: f32| Rect {
        min: at - radius,
        max: at + radius,
    };
    let dark = around(radius + ui.px(1.5));
    ui.canvas.outline(
        dark,
        radius + ui.px(1.5),
        ui.px(6.0),
        rsz_core::glam::Vec4::new(0.0, 0.0, 0.0, 0.45),
    );
    ui.canvas.outline(
        around(radius),
        radius,
        ui.px(3.0),
        colour(palette::ACCENT, 0.75 + 0.25 * beat),
    );
}

/// An arrow around the middle of the picture, the way to turn to see the control.
pub fn arrow(ui: &mut Ui, way: Vec2) {
    let whole = ui.canvas.whole();
    let beat = (ui.time() * std::f64::consts::TAU * 0.8).sin() as f32 * 0.5 + 0.5;
    // clear of the columns at the sides
    let at = whole.centre() + way * (whole.height() * 0.2 + ui.px(5.0) * beat);
    let across = Vec2::new(-way.y, way.x);
    let corners = |size: f32| {
        [
            at + way * size * 1.5,
            at - way * size * 0.9 + across * size * 0.62,
            at - way * size * 0.9 - across * size * 0.62,
        ]
    };
    let rim = rsz_core::glam::Vec4::new(0.0, 0.0, 0.0, 0.5);
    ui.canvas.area(&corners(ui.px(19.0)), rim);
    ui.canvas
        .area(&corners(ui.px(14.0)), colour(palette::ACCENT, 0.75 + 0.25 * beat));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::plain;
    use rsz_ai::Hint;
    use rsz_input::Command;

    fn step(hint: Hint, name: &str) -> StepFact {
        StepFact {
            hint,
            name: plain(name),
            commands: crate::world::running::facts::steps::commands_of(hint),
            mark: None,
        }
    }

    fn advice(name: &str, command: Option<Command>) -> DrivingScene {
        DrivingScene {
            advice: Some(AdviceScene {
                name: plain(name),
                why: plain("so"),
                command: command.map(|command| (command, false)),
                obstacles: Vec::new(),
                mark: None,
            }),
            ..DrivingScene::default()
        }
    }

    #[test]
    fn what_is_done_is_ticked_off_and_what_is_waited_for_is_not() {
        let mut state = State::default();
        let done = |state: &State| state.done().map(|name| name.en.clone()).collect::<Vec<_>>();
        let steps = [
            step(Hint::BatteryOn, "battery"),
            step(Hint::WaitPressure, "air"),
            step(Hint::RadioOn, "radio"),
        ];
        state.follow(&Now::Steps(&steps), 0.1);
        state.follow(&Now::Steps(&steps[2..]), 0.1);
        assert_eq!(done(&state), ["battery"]);
        // it has to be done again
        state.follow(&Now::Steps(&steps), 0.1);
        assert!(done(&state).is_empty());
        state.follow(&Now::Nothing, 0.1);
        assert_eq!(done(&state), ["battery", "radio"]);
        state.follow(&Now::Nothing, TICKED);
        assert!(done(&state).is_empty());
    }

    #[test]
    fn the_assistant_leads_until_the_train_moves_and_when_something_cannot_wait() {
        let steps = [step(Hint::PowerMore, "more")];
        let mut driving = advice("drive", None);
        assert!(matches!(now(&driving, Some(&steps)), Now::Advice(_)));
        driving.speed = 30.0;
        assert!(matches!(now(&driving, Some(&steps)), Now::Steps(_)));
        assert!(matches!(now(&driving, Some(&[])), Now::Nothing));
        let mut urgent = advice("answer", Some(Command::AlerterAcknowledge));
        urgent.speed = 30.0;
        assert!(matches!(now(&urgent, Some(&steps)), Now::Advice(_)));
    }
}
