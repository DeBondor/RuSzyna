// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (scenario_panel::render) in the hints
//! What to do now, with its key, for who drives for the first time: the advice of the assistant before the train moves, the steps of the
//! computer driver afterwards. One line at a time; why comes under it when nothing was done for a while. What is done gets its tick, and
//! the control which does the next one has a mark in the cab.

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::Message;

use crate::screens::aid::MARGIN;
use crate::text::say;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::{GLIDE, MOVE};
use crate::ui::{Id, Role, Ui, palette};
use crate::world::running::facts::steps::{Mark, StepFact};
use crate::world::scene::{AdviceScene, DrivingScene, LessonScene};

/// A step which is done stays, with its tick, seconds.
const TICKED: f64 = 0.9;
/// Slower than this the assistant speaks, km/h: he leads until the train moves.
const MOVES: f64 = 5.0;
/// Nothing was done for so long: the player may want to know more, seconds.
const ASKED: f64 = 12.0;
/// How far they go up when they leave, and come from below, pixels at a scale of 1.
const PATH: f32 = 8.0;

/// The steps of the last look, the one ticked off just now, and for how long the same waits.
#[derive(Clone, Debug, Default)]
pub struct State {
    last: Vec<Message>,
    done: Option<(Message, f64)>,
    waits: f64,
}

/// What is to be done now.
#[derive(Clone, Copy, Debug)]
pub enum Now<'s> {
    /// The lesson of the scenery does: nobody else says anything then.
    Lesson(&'s LessonScene),
    /// The assistant says so.
    Advice(&'s AdviceScene),
    /// These steps wait.
    Steps(&'s [StepFact]),
    /// The glass in front of the driver is wet, and nothing wipes it.
    Wipers,
    /// Nothing.
    Nothing,
}

/// Which of the two speaks. What can't wait, as the vigilance device, is always the assistant's. `wet` is the glass, with the wipers
/// off: that is worth a word when there is nothing else.
pub fn now<'s>(driving: &'s DrivingScene, steps: Option<&'s [StepFact]>, wet: bool) -> Now<'s> {
    match &driving.advice {
        Some(advice) if advice.command.is_some() || driving.speed < MOVES => Now::Advice(advice),
        _ => match steps {
            Some(steps) if !steps.is_empty() => Now::Steps(steps),
            _ if wet => Now::Wipers,
            _ => Now::Nothing,
        },
    }
}

impl Now<'_> {
    /// The control to be marked in the cab.
    pub fn mark(&self) -> Option<Mark> {
        match self {
            Now::Lesson(lesson) => lesson.mark,
            Now::Advice(advice) => advice.mark,
            Now::Steps(steps) => steps.iter().find_map(|step| step.mark),
            Now::Wipers | Now::Nothing => None,
        }
    }

    /// What is to be done with the marked control.
    pub fn marked(&self) -> Option<Message> {
        match self {
            Now::Lesson(lesson) => lesson.mark.map(|_| lesson.words.clone()),
            Now::Advice(advice) => Some(advice.name.clone()),
            Now::Steps(steps) => {
                let marked = steps.iter().find(|step| step.mark.is_some());
                marked.map(|step| step.name.clone())
            }
            Now::Wipers | Now::Nothing => None,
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
            Now::Wipers => vec![say("hint.wipers")],
            // it has ticks of its own
            Now::Lesson(_) | Now::Nothing => Vec::new(),
        }
    }
}

impl State {
    /// Follows what is to be done, so that what is gone from it is ticked off. `seconds` have passed.
    pub fn follow(&mut self, now: &Now<'_>, seconds: f64) {
        self.waits += seconds;
        if let Some((_, left)) = &mut self.done {
            *left -= seconds;
        }
        self.done.take_if(|done| done.1 <= 0.0);
        let names = now.names();
        if names != self.last {
            if let Some(gone) = self.last.iter().rfind(|last| !names.contains(last)) {
                self.done = Some((gone.clone(), TICKED));
            }
            // what comes back wasn't done after all
            self.done.take_if(|done| names.contains(&done.0));
            if names.first() != self.last.first() {
                self.waits = 0.0;
            }
            self.last = names;
        }
    }

    /// Something else stands where the step will: whoever hasn't seen it doesn't hesitate yet.
    pub fn hold(&mut self) {
        self.waits = 0.0;
    }

    /// Nobody drives any more.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// The one ticked off just now.
    pub fn done(&self) -> Option<&Message> {
        self.done.as_ref().map(|done| &done.0)
    }
}

/// What the panel says.
pub struct Shown<'s> {
    /// What is to be done.
    pub now: Now<'s>,
    /// The keys for it, in the order of the steps; the advice has only one.
    pub keys: Vec<Option<String>>,
    /// How to turn to the marked control of a lesson, as long as it isn't in the picture.
    pub turn: Option<&'static str>,
}

/// The words for one thing to do.
struct Words {
    /// What.
    name: Message,
    /// Why, or what comes after it.
    why: Option<String>,
    /// What stands in its way.
    obstacles: Vec<String>,
    /// The key for it.
    key: Option<String>,
    /// What is done with the key, where it isn't just pressed.
    how: Option<&'static str>,
    /// It has no key: the marked control is clicked.
    click: bool,
}

fn words(ui: &Ui, shown: &Shown<'_>) -> Option<Words> {
    let key = shown.keys.first().cloned().flatten();
    Some(match shown.now {
        Now::Nothing => return None,
        Now::Lesson(lesson) => {
            let [step, of] = lesson.step;
            let told = ui.say(&lesson.words);
            let (name, why) = if lesson.is_over() {
                (say("lesson.over"), (!told.is_empty()).then(|| told.to_owned()))
            } else {
                let name = Message::plain(format!("{}/{of}  {told}", step + 1));
                (name, shown.turn.map(|key| ui.tr(key)))
            };
            Words {
                name,
                why,
                obstacles: Vec::new(),
                key,
                how: None,
                click: false,
            }
        }
        Now::Wipers => Words {
            name: say("hint.wipers"),
            why: None,
            obstacles: Vec::new(),
            key,
            how: None,
            click: false,
        },
        Now::Advice(advice) => {
            let is_held = advice.command.is_some_and(|(_, held)| held);
            // the control has no key of its own: the ring around it shows where, and this says how to who hesitates
            let is_clicked = key.is_none() && advice.command.is_some();
            Words {
                name: advice.name.clone(),
                why: Some(ui.say(&advice.why).to_owned()),
                obstacles: advice
                    .obstacles
                    .iter()
                    .map(|one| ui.say(one).to_owned())
                    .collect(),
                how: is_held.then_some("drive.hold").filter(|_| key.is_some()),
                key: key.filter(|_| advice.command.is_some()),
                click: is_clicked,
            }
        }
        Now::Steps(steps) => {
            let first = steps.first()?;
            let then = steps
                .get(1)
                .map(|next| format!("{}: {}", ui.tr("task.then"), ui.say(&next.name)));
            Words {
                name: first.name.clone(),
                why: then,
                obstacles: Vec::new(),
                key,
                how: None,
                click: false,
            }
        }
    })
}

/// Draws it at the left under `top`, in a column so wide. Returns where it ends.
pub fn show(ui: &mut Ui, state: &State, shown: &Shown<'_>, top: f32, width: f32) -> f32 {
    let left = ui.px(MARGIN);
    let role = Role::CONTROL.strong();
    let line = ui.px(role.line);
    let lesson = match shown.now {
        Now::Lesson(lesson) => Some(lesson),
        _ => None,
    };
    let of_lesson = lesson.filter(|lesson| lesson.is_done);
    let ticked = of_lesson.map(|lesson| (&lesson.words, 1.0)).or_else(|| {
        let done = state.done.as_ref()?;
        Some((&done.0, (done.1 / f64::from(MOVE)).clamp(0.0, 1.0) as f32))
    });
    if let Some((name, part)) = ticked {
        let mut row = Rect::new(left, top, width, line);
        let sign = row.cut_left(ui.px(22.0));
        ui.tick(
            sign.min + Vec2::new(ui.px(7.0), line * 0.5),
            13.0,
            palette::CLEAR,
            part,
        );
        // it was read before it was done: its beginning tells which one it is
        let text = ui
            .canvas
            .fonts
            .fit(ui.say(name), ui.px(role.size), role.face, row.width());
        ui.write_in(row, role, colour(palette::INK, part), Align::Left, &text);
        return top + line;
    }
    let Some(words) = words(ui, shown) else {
        return top;
    };
    let name = ui.say(&words.name).to_owned();
    let part = ui.motion.appeared(Id::of(("step", &name)), GLIDE);
    let down = if ui.motion.is_still() {
        0.0
    } else {
        ui.px(PATH) * (1.0 - part)
    };
    let mut room = Rect::new(left, top + down, width, 1e5);
    let rows = ui.canvas.fonts.wrap(&name, ui.px(role.size), role.face, width);
    let last = rows.last().map_or(0.0, |row| ui.width(role, row));
    ui.words_in(&mut room, role, colour(palette::INK, part), &name);
    if words.key.is_some() {
        let how = words.how.map(|how| ui.tr(how));
        let gap = ui.px(8.0);
        let key = words.key.as_ref().map_or(0.0, |key| ui.key_width(key) + gap);
        let needs = key + how.as_ref().map_or(0.0, |how| ui.width(Role::CONTROL, how) + 1.0);
        let high = ui.px(24.0);
        // behind the words where there is room, else under them
        let is_beside = last + gap + needs <= width;
        let mut row = if is_beside {
            let mut row = Rect::new(left, room.min.y - (line + high) * 0.5, width, high);
            row.cut_left(last + gap);
            row
        } else {
            room.cut_top(ui.px(3.0));
            room.cut_top(high)
        };
        if let Some(key) = &words.key {
            ui.key_by(row.min, key, part);
            row.cut_left(ui.key_width(key) + gap);
        }
        if let Some(how) = how {
            ui.write_in(row, Role::CONTROL, colour(palette::INK, part), Align::Left, &how);
        }
    }
    // who doesn't get on with it wants to know why, or what is in the way
    if state.waits >= ASKED || lesson.is_some() {
        let part = ui.motion.appeared(Id::of(("why", &name)), GLIDE);
        let click = words.click.then(|| ui.tr("drive.click"));
        for (text, code) in click
            .iter()
            .chain(words.why.iter())
            .map(|why| (why, palette::INK))
            .chain(words.obstacles.iter().map(|one| (one, palette::CAUTION)))
        {
            room.cut_top(ui.px(3.0));
            ui.words_in(&mut room, Role::NOTE, colour(code, part), text);
        }
    }
    room.min.y - down
}

/// A ring around the control in the picture at `at`, pixels: it closes around it once and stays. `name` is what is to be done with it.
pub fn ring(ui: &mut Ui, at: Vec2, name: &Message) {
    let part = ui.motion.appeared(Id::of(("ring", &name.en)), GLIDE);
    let wide = if ui.motion.is_still() {
        0.0
    } else {
        22.0 * (1.0 - part)
    };
    let radius = ui.px(18.0 + wide);
    let around = |radius: f32| Rect {
        min: at - radius,
        max: at + radius,
    };
    // a dark rim on both sides: the control may be white
    let rim = ui.px(1.5);
    ui.canvas.outline(
        around(radius + rim),
        radius + rim,
        ui.px(5.5),
        Vec4::new(0.0, 0.0, 0.0, 0.5 * part),
    );
    ui.canvas
        .outline(around(radius), radius, ui.px(2.5), colour(palette::INK, part));
}

/// An arrow around the middle of the picture, the way to turn to see the control.
pub fn arrow(ui: &mut Ui, way: Vec2, name: &Message) {
    let whole = ui.canvas.whole();
    let part = ui.motion.appeared(Id::of(("arrow", &name.en)), GLIDE);
    let back = if ui.motion.is_still() {
        0.0
    } else {
        24.0 * (1.0 - part)
    };
    let at = whole.centre() + way * (whole.height() * 0.2 - ui.px(back));
    let across = Vec2::new(-way.y, way.x);
    let corners = |size: f32| {
        [
            at + way * size * 1.5,
            at - way * size * 0.9 + across * size * 0.62,
            at - way * size * 0.9 - across * size * 0.62,
        ]
    };
    ui.canvas
        .area(&corners(ui.px(16.5)), Vec4::new(0.0, 0.0, 0.0, 0.5 * part));
    ui.canvas.area(&corners(ui.px(13.0)), colour(palette::INK, part));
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
        let done = |state: &State| state.done().map(|name| name.en.clone());
        let steps = [
            step(Hint::BatteryOn, "battery"),
            step(Hint::WaitPressure, "air"),
            step(Hint::RadioOn, "radio"),
        ];
        state.follow(&Now::Steps(&steps), 0.1);
        state.follow(&Now::Steps(&steps[2..]), 0.1);
        assert_eq!(done(&state).as_deref(), Some("battery"));
        // it has to be done again
        state.follow(&Now::Steps(&steps), 0.1);
        assert_eq!(done(&state), None);
        state.follow(&Now::Nothing, 0.1);
        assert_eq!(done(&state).as_deref(), Some("radio"));
        state.follow(&Now::Nothing, TICKED);
        assert_eq!(done(&state), None);
    }

    #[test]
    fn the_assistant_leads_until_the_train_moves_and_when_something_cannot_wait() {
        let steps = [step(Hint::PowerMore, "more")];
        let mut driving = advice("drive", None);
        assert!(matches!(now(&driving, Some(&steps), true), Now::Advice(_)));
        driving.speed = 30.0;
        assert!(matches!(now(&driving, Some(&steps), true), Now::Steps(_)));
        assert!(matches!(now(&driving, Some(&[]), false), Now::Nothing));
        assert!(matches!(now(&driving, Some(&[]), true), Now::Wipers));
        let mut urgent = advice("answer", Some(Command::AlerterAcknowledge));
        urgent.speed = 30.0;
        assert!(matches!(now(&urgent, Some(&steps), true), Now::Advice(_)));
    }

    #[test]
    fn one_line_is_shown_and_the_reason_only_after_a_while() {
        let driving = advice("battery", Some(Command::AlerterAcknowledge));
        let steps = [step(Hint::RadioOn, "radio")];
        let mut state = State::default();
        let mut ui = Ui::default();
        ui.set_look(rsz_launcher_core::text::Language::English, 1.0, 0.65);
        let mut draw = |state: &State, now: Now<'_>| {
            ui.begin(Vec2::new(1280.0, 800.0), Default::default(), 0.02);
            let shown = Shown {
                now,
                keys: vec![Some("Shift + B".into())],
                turn: None,
            };
            let end = show(&mut ui, state, &shown, 28.0, 228.0);
            ui.end();
            assert!(ui.canvas.cut.is_empty(), "{:?}", ui.canvas.cut);
            end - 28.0
        };
        let now = now(&driving, None, false);
        state.follow(&now, 0.02);
        assert_eq!(draw(&state, now), Role::CONTROL.line);
        state.follow(&now, ASKED + 1.0);
        assert!(draw(&state, now) > Role::CONTROL.line, "nobody does it");
        state.hold();
        state.follow(&now, ASKED - 1.0);
        assert_eq!(
            draw(&state, now),
            Role::CONTROL.line,
            "it wasn't there to be seen before"
        );
        // the tick stands in the same line
        state.follow(&Now::Steps(&steps), 0.02);
        assert_eq!(draw(&state, Now::Steps(&steps)), Role::CONTROL.line);
        state.follow(&Now::Steps(&steps), TICKED);
        assert_eq!(draw(&state, Now::Steps(&steps)), Role::CONTROL.line);
        state.forget();
        assert_eq!(draw(&state, Now::Nothing), 0.0);
    }

    #[test]
    fn a_lesson_speaks_with_its_number_and_says_at_once_how_to_look_there() {
        let mut lesson = LessonScene {
            step: [1, 3],
            words: plain("Switch the battery on"),
            command: Some(Command::BatteryToggle),
            ..LessonScene::default()
        };
        // what does it is marked in the cab, with the words of the step
        let battery = Mark {
            vehicle: rsz_core::VehicleId(3),
            place: rsz_core::glam::Vec3::X,
        };
        lesson.mark = Some(battery);
        assert_eq!(Now::Lesson(&lesson).mark(), Some(battery));
        assert_eq!(Now::Lesson(&lesson).marked(), Some(lesson.words.clone()));
        let mut ui = Ui::default();
        ui.set_look(rsz_launcher_core::text::Language::English, 1.0, 0.65);
        let told = |ui: &Ui, lesson: &LessonScene, turn| {
            let shown = Shown {
                now: Now::Lesson(lesson),
                keys: vec![Some("B".into())],
                turn,
            };
            let words = words(ui, &shown).expect("words");
            (ui.say(&words.name).to_owned(), words.why, words.key)
        };
        let (name, why, key) = told(&ui, &lesson, Some("lesson.look"));
        assert_eq!(name, "2/3  Switch the battery on");
        assert_eq!(why.as_deref(), Some("Move the mouse to look around"));
        assert_eq!(key.as_deref(), Some("B"));
        assert_eq!(told(&ui, &lesson, None).1, None);
        (lesson.step, lesson.words) = ([3, 3], plain("Stop with B"));
        let (name, why, _) = told(&ui, &lesson, None);
        assert_eq!(
            (&*name, why.as_deref()),
            ("Lesson completed", Some("Stop with B"))
        );
    }
}
