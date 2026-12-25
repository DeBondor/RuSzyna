// SPDX-License-Identifier: MPL-2.0
//! The drive up to now, and at its end: the mark and where the points went, punctuality, comfort, energy, faults, the stops and what
//! happened. It is kept in the driving log when the player leaves, and can be saved as a report.

use rsz_core::glam::Vec2;
use rsz_launcher_core::profile::DriveDetails;
use rsz_launcher_core::text::Message;
use rsz_record::drive::{DriveLog, Outcome, Stop};

use crate::screens::Ask;
use crate::screens::aid::number;
use crate::screens::task::minute;
use crate::screens::timetable::lateness;
use crate::text::say;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};

/// Less than this isn't a drive one has to be told of, km.
const SHORTEST: f64 = 0.05;

/// The details of a log, worked out once for each.
#[derive(Default)]
pub struct State {
    kept: Option<(usize, DriveDetails)>,
}

/// Whether there is anything to tell of a drive.
pub fn is_worth_telling(log: &DriveLog) -> bool {
    log.kilometres + log.computer_kilometres >= SHORTEST || log.stops.iter().any(Stop::counts)
}

fn span(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// The colour of a mark.
fn mark_colour(score: f64) -> u32 {
    match score {
        80.0.. => palette::CLEAR,
        50.0.. => palette::CAUTION,
        _ => palette::STOP,
    }
}

/// The numbers of the drive, name and value.
fn numbers(ui: &Ui, log: &DriveLog) -> Vec<(Message, String, u32)> {
    let language = ui.language();
    let num = |value: f64, digits| number(language, value, digits);
    let mut rows = Vec::new();
    let mut add = |key: &str, value: String, code: u32| rows.push((say(key), value, code));
    add("log.way", format!("{} km", num(log.kilometres, 1)), palette::INK);
    if log.computer_kilometres >= SHORTEST {
        add(
            "log.computer_way",
            format!("{} km", num(log.computer_kilometres, 1)),
            palette::FAINT,
        );
    }
    add("log.time", span(log.moving_seconds), palette::INK);
    add(
        "log.top_speed",
        format!("{} km/h", num(f64::from(log.top_speed_kmh), 0)),
        palette::INK,
    );
    let (stops, on_time) = log.punctuality();
    if stops > 0 {
        let code = if on_time == stops {
            palette::CLEAR
        } else {
            palette::CAUTION
        };
        add("log.on_time", format!("{on_time} / {stops}"), code);
    }
    if let Some(energy) = log.energy_kwh {
        add("log.energy", format!("{} kWh", num(energy, 0)), palette::INK);
    }
    if log.braking_kwh >= 0.5 {
        add(
            "log.energy_back",
            format!("{} kWh", num(log.braking_kwh, 0)),
            palette::INK,
        );
    }
    let faults = [
        ("log.signals_passed", log.signals_passed),
        ("log.emergency_brakings", log.emergency_brakings),
        ("log.protection_brakings", log.protection_brakings),
        ("log.jolts", log.jolts),
        ("log.hard_brakings", log.hard_brakings),
        ("log.hard_couplings", log.hard_couplings),
        ("log.horns_missed", log.horns_missed),
    ];
    for (key, count) in faults {
        let code = if count == 0 { palette::CLEAR } else { palette::STOP };
        add(key, count.to_string(), code);
    }
    let code = if log.speeding_seconds < 1.0 {
        palette::CLEAR
    } else {
        palette::STOP
    };
    add(
        "log.speeding",
        format!("{} s", num(log.speeding_seconds, 0)),
        code,
    );
    if log.derailed {
        rows.push((say("log.derailed"), String::new(), palette::STOP));
    }
    rows
}

/// Everything the board is given.
pub struct Shown<'s> {
    /// The drive. Nothing where none is recorded.
    pub log: Option<&'s std::sync::Arc<DriveLog>>,
    /// The player is about to leave the game.
    pub leaving: bool,
    /// The drive can be saved before.
    pub saves: bool,
    /// Where a report was saved, or why it wasn't.
    pub saved: Option<&'s Message>,
}

/// The board.
pub fn show(ui: &mut Ui, state: &mut State, shown: &Shown<'_>) -> Option<Ask> {
    ui.dim(if shown.leaving { 0.55 } else { 0.35 });
    let whole = ui.canvas.whole();
    let margin = ui.px(24.0);
    let rect = whole.middle(
        ui.px(940.0).min(whole.width() - margin * 2.0),
        ui.px(690.0).min(whole.height() - margin * 2.0),
    );
    let mut room = ui.panel(rect);
    let title = ui.tr(if shown.leaving {
        "log.title_end"
    } else {
        "log.title"
    });
    ui.title(&mut room, &title);
    let mut foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(12.0));
    let mut asked = None;
    let gap = ui.px(12.0);
    let button = |ui: &mut Ui, foot: &mut Rect, key: &str, look, wide: f32| {
        let place = foot.cut_right(ui.px(wide));
        foot.cut_right(gap);
        let text = ui.tr(key);
        ui.button(Id::of(key), place, &text, look)
    };
    if shown.leaving {
        if button(ui, &mut foot, "quit.leave", Look::Main, 170.0) {
            asked = Some(Ask::Quit);
        }
        if shown.saves && button(ui, &mut foot, "quit.save", Look::Plain, 200.0) {
            asked = Some(Ask::SaveAndQuit);
        }
        if button(ui, &mut foot, "quit.stay", Look::Plain, 150.0) {
            asked = Some(Ask::Back);
        }
        if !ui.has_focus() {
            ui.focus(Id::of("quit.stay"));
        }
    } else if button(ui, &mut foot, "menu.back", Look::Plain, 170.0) {
        asked = Some(Ask::Back);
    }
    if shown.log.is_some() && button(ui, &mut foot, "log.save_report", Look::Plain, 210.0) {
        asked = Some(Ask::Report);
    }
    if ui.take_key(NavKey::Escape) {
        asked = Some(Ask::Back);
    }
    let small = ui.px(SMALL);
    if let Some(saved) = shown.saved {
        let text = ui.say(saved).to_owned();
        let faint = colour(palette::FAINT, 1.0);
        ui.canvas
            .text_in(foot, small, Weight::Regular, faint, Align::Left, &text);
    }
    let Some(log) = shown.log else {
        let text = ui.tr("log.none");
        ui.paragraph(&mut room, &text, TEXT, palette::FAINT);
        return asked;
    };
    let key = std::sync::Arc::as_ptr(log) as usize;
    if state.kept.as_ref().is_none_or(|kept| kept.0 != key) {
        state.kept = Some((key, DriveDetails::new(DriveLog::clone(log))));
    }
    let Some((_, details)) = &state.kept else {
        return asked;
    };
    head(ui, &mut room, details);
    let left = room.cut_left(room.width() * 0.44);
    room.cut_left(ui.px(26.0));
    let right = room;
    let rows = numbers(ui, &details.log);
    ui.scroll(Id::of("log numbers"), left, |ui, room| {
        for (name, value, code) in &rows {
            let name = ui.say(name).to_owned();
            value_row(ui, room, &name, value, *code);
        }
    });
    let events = Id::of("log.events");
    let stops: Vec<&Stop> = details.log.stops.iter().collect();
    ui.scroll(events, right, |ui, room| {
        if !details.lost.is_empty() {
            let text = ui.tr("log.lost");
            ui.label(room, &text, palette::ACCENT);
            for lost in &details.lost {
                let points = format!("−{}", number(ui.language(), lost.points, 0));
                let name = ui.say(&lost.rule).to_owned();
                value_row(ui, room, &name, &points, palette::STOP);
            }
            room.cut_top(ui.px(10.0));
        }
        if !stops.is_empty() {
            let text = ui.tr("log.stops");
            ui.label(room, &text, palette::ACCENT);
            for stop in &stops {
                stop_row(ui, room, stop);
            }
            room.cut_top(ui.px(10.0));
        }
        if !details.events.is_empty() {
            let text = ui.tr("log.events");
            ui.label(room, &text, palette::ACCENT);
            for event in &details.events {
                let text = format!(
                    "{}  {} km  {}",
                    minute(event.second_of_day),
                    number(ui.language(), event.km, 1),
                    ui.say(&event.text)
                );
                ui.paragraph(room, &text, SMALL, palette::INK);
            }
        }
        if details.lost.is_empty() && stops.is_empty() && details.events.is_empty() {
            let text = ui.tr("log.nothing");
            ui.paragraph(room, &text, TEXT, palette::FAINT);
        }
    });
    asked
}

/// The mark in large letters, with the train and the scenery beside it.
fn head(ui: &mut Ui, room: &mut Rect, details: &DriveDetails) {
    let log = &details.log;
    let mut row = room.cut_top(ui.px(72.0));
    room.cut_top(ui.px(12.0));
    let big = ui.px(52.0);
    let (mark, code) = match details.score {
        Some(score) => (format!("{score:.0}"), mark_colour(score)),
        None => ("–".to_owned(), palette::FAINT),
    };
    let foot = row.min.y + big * 0.86;
    let wide = ui.canvas.text(
        Vec2::new(row.min.x, foot),
        big,
        Weight::Bold,
        colour(code, 1.0),
        Align::Left,
        &mark,
    );
    let small = ui.px(SMALL);
    let unit = "/ 100";
    let faint = colour(palette::FAINT, 1.0);
    let at = Vec2::new(row.min.x + wide + ui.px(8.0), foot);
    let unit = ui
        .canvas
        .text(at, small, Weight::Regular, faint, Align::Left, unit);
    row.cut_left(wide + unit + ui.px(34.0));
    let trains = log.trains.join(", ");
    let name = if trains.is_empty() {
        log.vehicle.to_uppercase()
    } else {
        format!("{trains} · {}", log.vehicle.to_uppercase())
    };
    let size = ui.px(TEXT);
    let line = row.cut_top(size * 1.6);
    let ink = colour(palette::INK, 1.0);
    ui.canvas
        .text_in(line, size, Weight::Bold, ink, Align::Left, &name);
    let line = row.cut_top(small * 1.6);
    let when = format!(
        "{}, {}–{}",
        log.scenery,
        minute(log.began),
        minute(log.began + log.duration)
    );
    ui.canvas
        .text_in(line, small, Weight::Regular, faint, Align::Left, &when);
    if details.score.is_none() {
        let line = row.cut_top(small * 1.6);
        let text = ui.tr("log.too_short");
        ui.canvas
            .text_in(line, small, Weight::Regular, faint, Align::Left, &text);
    }
}

fn value_row(ui: &mut Ui, room: &mut Rect, name: &str, value: &str, code: u32) {
    let size = ui.px(SMALL * 1.07);
    let taken = ui.canvas.fonts.width(value, size, Weight::Bold) + ui.px(14.0);
    let rows = ui
        .canvas
        .fonts
        .wrap(name, size, Weight::Regular, room.width() - taken);
    for (number, text) in rows.iter().enumerate() {
        let row = room.cut_top(size * 1.5);
        let ink = colour(palette::INK, 0.9);
        ui.canvas
            .text_in(row, size, Weight::Regular, ink, Align::Left, text);
        if number == 0 {
            ui.canvas
                .text_in(row, size, Weight::Bold, colour(code, 1.0), Align::Right, value);
        }
    }
}

fn stop_row(ui: &mut Ui, room: &mut Rect, stop: &Stop) {
    let (text, code) = match (stop.outcome, stop.late()) {
        (Outcome::Missed, _) => (say("log.missed"), palette::STOP),
        (_, Some(late)) => lateness(late / 60.0),
        (_, None) => match stop.late_departure() {
            Some(late) => lateness(late / 60.0),
            None => (say("log.passed"), palette::FAINT),
        },
    };
    let text = ui.say(&text).to_owned();
    value_row(ui, room, &stop.station, &text, code);
}

/// Whether a word of the world is its answer to [`Ask::Report`].
pub fn is_of_report(message: &Message) -> bool {
    matches!(message.key.as_ref(), "say.report_written" | "say.report_failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_drive_too_short_to_tell_of() {
        let mut log = DriveLog::default();
        assert!(!is_worth_telling(&log));
        log.kilometres = 2.0;
        assert!(is_worth_telling(&log));
    }

    #[test]
    fn the_board_has_every_number_and_can_be_left() {
        let log = Arc::new(DriveLog {
            scenery: "testowo_jazda.scn".into(),
            trains: vec!["101".into()],
            vehicle: "TEK4-007".into(),
            kilometres: 3.0,
            moving_seconds: 240.0,
            signals_passed: 1,
            derailed: true,
            energy_kwh: Some(12.0),
            ..DriveLog::default()
        });
        let mut ui = Ui::default();
        ui.begin(Vec2::new(1920.0, 1080.0), Default::default(), 0.0);
        let rows = numbers(&ui, &log);
        assert!(rows.iter().any(|row| row.0.key == "log.derailed"));
        assert!(rows.iter().any(|row| row.1 == "12 kWh"));
        let mut state = State::default();
        let shown = Shown {
            log: Some(&log),
            leaving: true,
            saves: true,
            saved: None,
        };
        assert_eq!(show(&mut ui, &mut state, &shown), None);
        ui.end();
        ui.focus(Id::of("quit.leave"));
        let input = crate::ui::UiInput {
            keys: vec![NavKey::Enter],
            ..Default::default()
        };
        ui.begin(Vec2::new(1920.0, 1080.0), input, 0.0);
        assert_eq!(show(&mut ui, &mut state, &shown), Some(Ask::Quit));
    }
}
