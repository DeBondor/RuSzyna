// SPDX-License-Identifier: MPL-2.0
//! The pause, and the question before one leaves.

use rsz_launcher_core::run::effects_message;
use rsz_launcher_core::text::Message;

use crate::screens::page::{pause_panel, question, way, ways, ways_height, words_width};
use crate::screens::{Ask, Menu};
use crate::text::say_with_message;
use crate::ui::{Id, NavKey, Role, Ui, palette};

/// What the pause has more of, where there is a place to save drives, and in a session.
#[derive(Clone, Copy, Debug, Default)]
pub struct More<'a> {
    /// The saved drives.
    pub drives: bool,
    /// The session with others.
    pub session: bool,
    /// Effects left out after an earlier crash of the graphics driver.
    pub left_out: &'a [&'static str],
    /// The lesson of driving which runs.
    pub lesson: bool,
    /// What the author of the scenery wrote about the drive.
    pub task: Option<&'a Message>,
}

/// The width of the panel at a scale of 1, and the room between two groups of ways.
const WIDTH: f32 = 280.0;
const GAP: f32 = 8.0;

/// The pause: `name` is the duty, `parts` what there is to say of it, the most important first, and below are the ways to go.
pub fn show(ui: &mut Ui, name: &str, parts: &[String], more: More<'_>) -> Option<Ask> {
    let width = words_width(ui, WIDTH);
    let rows = name_rows(ui, name, width);
    // what doesn't fit any more is left out from the end
    let mut line = parts.join(" · ");
    for count in (1..parts.len()).rev() {
        if ui.width(Role::NOTE, &line) <= width {
            break;
        }
        line = parts[..count].join(" · ");
    }
    let groups: [Vec<(&str, Ask)>; 3] = [
        vec![("pause.resume", Ask::Resume)],
        [
            more.lesson.then_some(("lesson.stop", Ask::StopLesson)),
            more.task.map(|_| ("task.title", Ask::Open(Menu::Task))),
            Some(("pause.map", Ask::Open(Menu::Map))),
            Some(("pause.drive", Ask::Open(Menu::Drive))),
            Some(("pause.weather", Ask::Open(Menu::Weather))),
            Some(("pause.phone", Ask::Open(Menu::Phone))),
            more.drives.then_some(("pause.drives", Ask::Open(Menu::Drives))),
            more.session
                .then_some(("pause.session", Ask::Open(Menu::Session))),
            Some(("pause.settings", Ask::Open(Menu::Settings))),
        ]
        .into_iter()
        .flatten()
        .collect(),
        vec![("pause.quit", Ask::Open(Menu::Quit))],
    ];
    let note = (!more.left_out.is_empty()).then(|| {
        let note = say_with_message("guard.left_out", "names", &effects_message(more.left_out));
        ui.say(&note).to_owned()
    });
    let count = groups.iter().map(Vec::len).sum::<usize>();
    let gap = ui.px(GAP);
    let head = ui.px(Role::HEADING.line) * rows.len() as f32 + ui.px(Role::NOTE.line + 10.0);
    let mut high = head + ways_height(ui, count) + gap * (groups.len() - 1) as f32;
    if let Some(note) = &note {
        high += gap * 2.0 + ui.words_height(Role::NOTE, note, width) + ways_height(ui, 1);
    }
    let mut room = pause_panel(ui, WIDTH, high, "pause");
    for row in rows {
        ui.row(&mut room, Role::HEADING, palette::INK, &row);
    }
    ui.row(&mut room, Role::NOTE, palette::SOFT, &line);
    room.cut_top(ui.px(10.0));
    let (of, whole) = (Id::of("pause ways"), room);
    ui.mark(of, whole);
    let mut asked = None;
    for (number, group) in groups.into_iter().enumerate() {
        if number > 0 {
            room.cut_top(gap);
        }
        if number == 2
            && let Some(note) = &note
        {
            ui.words(&mut room, Role::NOTE, palette::CAUTION, note);
            let text = ui.tr("guard.retry");
            if way(ui, &mut room, of, whole, Id::of("guard.retry"), &text) {
                asked = Some(Ask::RetryEffects);
            }
            room.cut_top(gap);
        }
        for (key, ask) in group {
            let text = ui.tr(key);
            if way(ui, &mut room, of, whole, Id::of(key), &text) {
                asked = Some(ask);
            }
        }
    }
    if !ui.has_focus() {
        ui.focus(Id::of("pause.resume"));
    }
    if ui.take_key(NavKey::Escape) {
        asked = Some(Ask::Resume);
    }
    asked
}

/// The name of the duty over at most two rows: from here – to there has one for each where both don't fit in one.
fn name_rows(ui: &Ui, name: &str, width: f32) -> Vec<String> {
    let role = Role::HEADING;
    let size = ui.px(role.size);
    let mut rows = ui.canvas.fonts.wrap(name, size, role.face, width);
    if let Some((from, to)) = name.split_once(" – ").filter(|_| rows.len() > 1) {
        rows = vec![format!("{from} –"), to.to_owned()];
    }
    if rows.len() > 2 {
        rows.truncate(2);
        if let Some(last) = rows.last_mut() {
            last.push('…');
        }
    }
    rows.into_iter()
        .map(|row| ui.canvas.fonts.fit(&row, size, role.face, width))
        .collect()
}

/// Something went so wrong that there is nothing to play.
pub fn fault(ui: &mut Ui, reason: &str) -> Option<Ask> {
    let whole = ui.canvas.whole();
    ui.canvas
        .rect(whole, 0.0, crate::ui::canvas::colour(palette::GROUND, 1.0));
    let title = ui.tr("fault.title");
    let text = format!("{reason}\n{}", ui.tr("fault.help"));
    let below = ways_height(ui, 1);
    let mut room = question(ui, &title, &text, below);
    let close = ui.tr("fault.close");
    let leaves = ways(ui, &mut room, &[(Id::of("fault.close"), &close)]).is_some();
    (leaves || ui.take_key(NavKey::Escape)).then_some(Ask::Quit)
}
