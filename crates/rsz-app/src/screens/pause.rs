// SPDX-License-Identifier: MPL-2.0
//! The pause, and the question before one leaves.

use rsz_launcher_core::text::Message;

use crate::screens::{Ask, Menu};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};

/// The pause. `scenery` is the title of what is played, `report` what became of a report just asked for.
pub fn show(ui: &mut Ui, scenery: &str, report: Option<&Message>) -> Option<Ask> {
    ui.dim(0.45);
    let whole = ui.canvas.whole();
    let rect = whole.middle(ui.px(540.0), ui.px(470.0));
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
    let mut button = |ui: &mut Ui, place: Rect, key: &str, ask: Ask, look: Look| {
        let text = ui.tr(key);
        if ui.button(Id::of(key), place, &text, look) {
            asked = Some(ask);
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
            ("pause.credits", Ask::Open(Menu::Credits)),
        ],
    ];
    for [left, right] in pairs {
        room.cut_top(gap);
        let mut row = room.cut_top(ui.px(ROW));
        let half = (row.width() - gap) * 0.5;
        button(ui, row.cut_left(half), left.0, left.1, Look::Plain);
        button(ui, row.cut_right(half), right.0, right.1, Look::Plain);
    }
    room.cut_top(gap);
    let row = room.cut_top(ui.px(ROW));
    button(ui, row, "pause.quit", Ask::Open(Menu::Quit), Look::Plain);
    if let Some(report) = report {
        room.cut_top(gap);
        let text = ui.say(report).to_owned();
        let line = room.cut_top(ui.px(20.0));
        let small = ui.px(SMALL);
        ui.canvas
            .text_in(line, small, Weight::Regular, faint, Align::Left, &text);
    }
    if !ui.has_focus() {
        ui.focus(Id::of("pause.resume"));
    }
    if ui.take_key(NavKey::Escape) {
        asked = Some(Ask::Resume);
    }
    asked
}

/// Whether the player means it.
pub fn quit(ui: &mut Ui) -> Option<Ask> {
    ui.dim(0.55);
    let rect = ui.canvas.whole().middle(ui.px(460.0), ui.px(210.0));
    let mut room = ui.panel(rect);
    let title = ui.tr("quit.title");
    ui.title(&mut room, &title);
    let text = ui.tr("quit.text");
    ui.paragraph(&mut room, &text, TEXT, palette::FAINT);
    let mut foot = room.cut_bottom(ui.px(ROW));
    let half = (foot.width() - ui.px(12.0)) * 0.5;
    let stay = foot.cut_left(half);
    let leave = foot.cut_right(half);
    let (stay_text, leave_text) = (ui.tr("quit.stay"), ui.tr("quit.leave"));
    let stays = ui.button(Id::of("quit.stay"), stay, &stay_text, Look::Plain);
    let leaves = ui.button(Id::of("quit.leave"), leave, &leave_text, Look::Main);
    if !ui.has_focus() {
        ui.focus(Id::of("quit.stay"));
    }
    if leaves {
        Some(Ask::Quit)
    } else {
        (stays || ui.take_key(NavKey::Escape)).then_some(Ask::Back)
    }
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
