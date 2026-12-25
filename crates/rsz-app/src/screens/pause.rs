// SPDX-License-Identifier: MPL-2.0
//! The pause, and the question before one leaves.

use rsz_launcher_core::run::effects_message;
use rsz_launcher_core::text::Message;

use crate::screens::{Ask, Menu};
use crate::text::say_with_message;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};

/// What the pause has more of, where there is a place to save drives, and in a session.
#[derive(Clone, Copy, Debug, Default)]
pub struct More<'a> {
    /// The saved drives.
    pub drives: bool,
    /// The session with others.
    pub session: bool,
    /// Effects left out after an earlier crash of the graphics driver.
    pub left_out: &'a [&'static str],
}

/// The pause. `scenery` is the title of what is played, `report` what became of a report just asked for.
pub fn show(ui: &mut Ui, scenery: &str, report: Option<&Message>, more: More<'_>) -> Option<Ask> {
    ui.dim(0.45);
    let whole = ui.canvas.whole();
    let left_out = more.left_out;
    let more = [
        more.drives.then_some(("pause.drives", Ask::Open(Menu::Drives))),
        more.session
            .then_some(("pause.session", Ask::Open(Menu::Session))),
    ];
    let more: Vec<_> = more.into_iter().flatten().collect();
    let extra_guard = if left_out.is_empty() { 0.0 } else { 112.0 };
    let height = 470.0 + if more.is_empty() { 0.0 } else { ROW + 8.0 } + extra_guard;
    let rect = whole.middle(ui.px(540.0), ui.px(height).min(whole.height() - ui.px(24.0)));
    let mut room = ui.panel(rect);
    let title = ui.tr("pause.title");
    ui.title(&mut room, &title);
    let name = room.cut_top(ui.px(22.0));
    let size = ui.px(TEXT);
    let faint = colour(palette::FAINT, 1.0);
    ui.canvas
        .text_in(name, size, Weight::Regular, faint, Align::Left, scenery);
    room.cut_top(ui.px(18.0));
    let mut asked = None;
    let gap = ui.px(8.0);
    let draw = |ui: &mut Ui, room: &mut Rect, asked: &mut Option<Ask>| {
        let mut button = |ui: &mut Ui, place: Rect, key: &str, ask: Ask, look: Look| {
            let text = ui.tr(key);
            if ui.button(Id::of(key), place, &text, look) {
                *asked = Some(ask);
            }
        };
        let row = room.cut_top(ui.px(ROW));
        button(ui, row, "pause.resume", Ask::Resume, Look::Main);
        let pairs = [
            [
                ("pause.map", Ask::Open(Menu::Map)),
                ("pause.weather", Ask::Open(Menu::Weather)),
            ],
            [
                ("pause.drive", Ask::Open(Menu::Drive)),
                ("pause.report", Ask::Report),
            ],
            [
                ("pause.realism", Ask::Open(Menu::Realism)),
                ("pause.settings", Ask::Open(Menu::Settings)),
            ],
            [
                ("pause.keys", Ask::Open(Menu::Keys)),
                ("pause.devices", Ask::Open(Menu::Devices)),
            ],
            [
                ("pause.credits", Ask::Open(Menu::Credits)),
                ("pause.quit", Ask::Open(Menu::Quit)),
            ],
        ];
        if !more.is_empty() {
            room.cut_top(gap);
            let mut row = room.cut_top(ui.px(ROW));
            let count = more.len() as f32;
            let wide = (row.width() - gap * (count - 1.0)) / count;
            for (key, ask) in &more {
                button(ui, row.cut_left(wide), key, ask.clone(), Look::Plain);
                row.cut_left(gap);
            }
        }
        for [left, right] in pairs {
            room.cut_top(gap);
            let mut row = room.cut_top(ui.px(ROW));
            let half = (row.width() - gap) * 0.5;
            button(ui, row.cut_left(half), left.0, left.1, Look::Plain);
            button(ui, row.cut_right(half), right.0, right.1, Look::Plain);
        }
        if !left_out.is_empty() {
            room.cut_top(gap);
            let names = effects_message(left_out);
            let note = say_with_message("guard.left_out", "names", &names);
            let text = ui.say(&note).to_owned();
            ui.paragraph(room, &text, SMALL, palette::CAUTION);
            room.cut_top(gap * 0.5);
            let row = room.cut_top(ui.px(ROW));
            button(ui, row, "guard.retry", Ask::RetryEffects, Look::Plain);
        }
        if let Some(report) = report {
            room.cut_top(gap);
            let text = ui.say(report).to_owned();
            let line = room.cut_top(ui.px(20.0));
            let small = ui.px(SMALL);
            ui.canvas
                .text_in(line, small, Weight::Regular, faint, Align::Left, &text);
        }
    };
    if left_out.is_empty() {
        draw(ui, &mut room, &mut asked);
    } else {
        ui.scroll(Id::of("pause"), room, |ui, room| draw(ui, room, &mut asked));
    }
    if !ui.has_focus() {
        ui.focus(Id::of("pause.resume"));
    }
    if ui.take_key(NavKey::Escape) {
        asked = Some(Ask::Resume);
    }
    asked
}

/// Something went so wrong that there is nothing to play.
pub fn fault(ui: &mut Ui, reason: &str) -> Option<Ask> {
    let whole = ui.canvas.whole();
    ui.canvas.rect(whole, 0.0, colour(palette::PAPER, 1.0));
    let rect = whole.middle(ui.px(620.0).min(whole.width() * 0.9), ui.px(300.0));
    let mut room = ui.panel(rect);
    let title = ui.tr("fault.title");
    ui.title(&mut room, &title);
    let mut foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(12.0));
    ui.paragraph(&mut room, reason, TEXT, palette::INK);
    room.cut_top(ui.px(10.0));
    let help = ui.tr("fault.help");
    ui.paragraph(&mut room, &help, TEXT, palette::FAINT);
    let button = foot.cut_right(ui.px(170.0));
    let text = ui.tr("fault.close");
    let leaves = ui.button(Id::of("fault.close"), button, &text, Look::Main);
    (leaves || ui.take_key(NavKey::Escape)).then_some(Ask::Quit)
}
