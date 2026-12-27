// SPDX-License-Identifier: MPL-2.0
//! The drive up to now, and at its end: the mark and where the points went, punctuality, comfort, energy, faults, the stops and what
//! happened. It is kept in the driving log when the player leaves, and can be saved as a report.

use rsz_core::glam::Vec2;
use rsz_launcher_core::profile::DriveDetails;
use rsz_launcher_core::text::Message;
use rsz_record::drive::{DriveLog, Outcome, Stop};

use crate::screens::Ask;
use crate::screens::aid::number;
use crate::screens::page::{group, page, scrolled, table_row, ways, ways_height, words_width};
use crate::screens::task::minute;
use crate::screens::timetable::lateness;
use crate::text::say;
use crate::ui::canvas::{Align, Rect};
use crate::ui::{Id, Role, Ui, palette};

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

/// The numbers of the drive, each with what it is.
fn numbers(ui: &Ui, log: &DriveLog) -> Vec<(String, String)> {
    let language = ui.language();
    let num = |value: f64, digits| number(language, value, digits);
    let mut all = Vec::new();
    let mut add = |key: &str, value: String| all.push((value, ui.tr(key)));
    add("log.way", format!("{} km", num(log.kilometres, 1)));
    add("log.time", span(log.moving_seconds));
    let top = num(f64::from(log.top_speed_kmh), 0);
    add("log.top_speed", format!("{top} km/h"));
    let (stops, on_time) = log.punctuality();
    if stops > 0 {
        add("log.on_time", format!("{on_time} / {stops}"));
    }
    if let Some(energy) = log.energy_kwh {
        add("log.energy", format!("{} kWh", num(energy, 0)));
    }
    if log.braking_kwh >= 0.5 {
        add("log.energy_back", format!("{} kWh", num(log.braking_kwh, 0)));
    }
    if log.computer_kilometres >= SHORTEST {
        let way = num(log.computer_kilometres, 1);
        add("log.computer_way", format!("{way} km"));
    }
    all
}

/// What went wrong, and how often. What didn't happen isn't told.
fn faults(ui: &Ui, log: &DriveLog) -> Vec<(String, String)> {
    let mut all = Vec::new();
    if log.derailed {
        all.push((ui.tr("log.derailed"), String::new()));
    }
    let counts = [
        ("log.signals_passed", log.signals_passed),
        ("log.emergency_brakings", log.emergency_brakings),
        ("log.protection_brakings", log.protection_brakings),
        ("log.jolts", log.jolts),
        ("log.hard_brakings", log.hard_brakings),
        ("log.hard_couplings", log.hard_couplings),
        ("log.horns_missed", log.horns_missed),
    ];
    for (key, count) in counts.into_iter().filter(|(_, count)| *count > 0) {
        all.push((ui.tr(key), count.to_string()));
    }
    if log.speeding_seconds >= 1.0 {
        let seconds = number(ui.language(), log.speeding_seconds, 0);
        all.push((ui.tr("log.speeding"), format!("{seconds} s")));
    }
    all
}

/// Everything the board is given.
pub struct Shown<'s> {
    /// The name of the duty.
    pub title: &'s str,
    /// The drive. Nothing where none is recorded.
    pub log: Option<&'s std::sync::Arc<DriveLog>>,
    /// The player is about to leave the game.
    pub leaving: bool,
    /// The drive can be saved before.
    pub saves: bool,
    /// Where a report was saved, or why it wasn't.
    pub saved: Option<&'s Message>,
}

/// The page.
pub fn show(ui: &mut Ui, state: &mut State, shown: &Shown<'_>) -> Option<Ask> {
    let title = ui.tr(if shown.leaving {
        "log.title_end"
    } else {
        "log.title"
    });
    const WIDTH: f32 = 420.0;
    let mut all: Vec<(&str, Ask)> = Vec::new();
    if shown.leaving {
        all.push(("quit.stay", Ask::Back));
        if shown.saves {
            all.push(("quit.save", Ask::SaveAndQuit));
        }
        all.push(("quit.leave", Ask::Quit));
    }
    if shown.log.is_some() {
        all.push(("log.save_report", Ask::Report));
    }
    let width = words_width(ui, WIDTH);
    let saved = shown.saved.map(|saved| {
        let text = ui.say(saved).to_owned();
        let high = ui.words_height(Role::NOTE, &text, width);
        (text, high)
    });
    let ways_high = ways_height(ui, all.len());
    let mut foot = ways_high + ui.px(14.0);
    if let Some((_, high)) = &saved {
        foot += high + ui.px(8.0);
    }
    let id = Id::of("log.events");
    let none = ui.tr("log.none");
    let own = if shown.log.is_some() {
        scrolled(ui, id)
    } else {
        ui.words_height(Role::TEXT, &none, width)
    };
    let (mut room, back) = page(ui, WIDTH, own + foot, &title);
    let mut asked = back.then_some(Ask::Back);
    if !all.is_empty() {
        let mut place = room.cut_bottom(ways_high);
        let names: Vec<String> = all.iter().map(|(key, _)| ui.tr(key)).collect();
        let rows: Vec<(Id, &str)> = all
            .iter()
            .zip(&names)
            .map(|((key, _), name)| (Id::of(key), name.as_str()))
            .collect();
        if let Some((_, ask)) = ways(ui, &mut place, &rows).and_then(|number| all.get(number)) {
            asked = Some(ask.clone());
        }
    }
    if let Some((text, high)) = &saved {
        room.cut_bottom(ui.px(8.0));
        let mut place = room.cut_bottom(*high);
        ui.words(&mut place, Role::NOTE, palette::SOFT, text);
    }
    room.cut_bottom(ui.px(14.0));
    let Some(log) = shown.log else {
        ui.words(&mut room, Role::TEXT, palette::SOFT, &none);
        return asked;
    };
    let key = std::sync::Arc::as_ptr(log) as usize;
    if state.kept.as_ref().is_none_or(|kept| kept.0 != key) {
        state.kept = Some((key, DriveDetails::new(DriveLog::clone(log))));
    }
    let Some((_, details)) = &state.kept else {
        return asked;
    };
    ui.scroll(id, room, |ui, room| {
        head(ui, room, shown.title, details);
        let all = numbers(ui, &details.log);
        crate::screens::page::numbers(ui, room, &all);
        what_happened(ui, room, details);
    });
    asked
}

fn what_happened(ui: &mut Ui, room: &mut Rect, details: &DriveDetails) {
    let faults = faults(ui, &details.log);
    if !details.lost.is_empty() {
        let text = ui.tr("log.lost");
        group(ui, room, &text);
        for lost in &details.lost {
            let points = format!("−{}", number(ui.language(), lost.points, 0));
            let name = ui.say(&lost.rule).to_owned();
            table_row(ui, room, &name, &points, None);
        }
    }
    if !faults.is_empty() {
        let text = ui.tr("log.faults");
        group(ui, room, &text);
        for (name, count) in &faults {
            table_row(ui, room, name, count, None);
        }
    }
    let stops = &details.log.stops;
    if !stops.is_empty() {
        let text = ui.tr("log.stops");
        group(ui, room, &text);
        for stop in stops {
            stop_row(ui, room, stop);
        }
    }
    if !details.events.is_empty() {
        let text = ui.tr("log.events");
        group(ui, room, &text);
        for event in &details.events {
            let mut line = *room;
            for (width, text) in [
                (54.0, minute(event.second_of_day)),
                (80.0, format!("{} km", number(ui.language(), event.km, 1))),
            ] {
                let mut place = line.cut_left(ui.px(width));
                ui.row(&mut place, Role::DATA, palette::SOFT, &text);
            }
            let text = ui.say(&event.text).to_owned();
            let high = ui.words(&mut line, Role::CONTROL, palette::INK, &text);
            room.cut_top(high + ui.px(6.0));
        }
    }
    if details.lost.is_empty() && faults.is_empty() && stops.is_empty() && details.events.is_empty() {
        room.cut_top(ui.px(18.0));
        let text = ui.tr("log.nothing");
        ui.words(room, Role::TEXT, palette::SOFT, &text);
    }
}

/// The mark in large letters, with the train and the scenery beside it.
fn head(ui: &mut Ui, room: &mut Rect, title: &str, details: &DriveDetails) {
    let log = &details.log;
    // where the log knows of several it doesn't say which was driven: they would be a list of the whole line
    let train = match &log.trains[..] {
        [one] => Some(one.to_uppercase()),
        _ => None,
    };
    let vehicle = Some(log.vehicle.to_uppercase()).filter(|name| !name.is_empty());
    let times = format!("{}–{}", minute(log.began), minute(log.began + log.duration));
    let parts: Vec<String> = [train, vehicle, Some(times)].into_iter().flatten().collect();
    let when = parts.join(" · ");
    let mut words = *room;
    let mut high = 0.0_f32;
    if let Some(score) = details.score {
        let mark = format!("{score:.0}");
        let role = Role::BOARD;
        let foot = Vec2::new(room.min.x, room.min.y + ui.px(role.line - 10.0));
        let wide = ui.write_at(foot, role, palette::INK, Align::Left, &mark);
        let after = foot + Vec2::new(wide + ui.px(8.0), 0.0);
        let unit = ui.write_at(after, Role::NOTE, palette::SOFT, Align::Left, "/ 100");
        let lamp = after + Vec2::new(ui.px(6.0), -ui.px(30.0));
        ui.lamp(lamp, ui.px(5.0), mark_colour(score), 1.0);
        words.cut_left(wide + unit + ui.px(40.0));
        high = ui.px(role.line);
    }
    let before = words.min.y;
    words.cut_top(ui.px(4.0));
    ui.words(&mut words, Role::HEADING, palette::INK, title);
    ui.words(&mut words, Role::NOTE, palette::SOFT, &when);
    if details.score.is_none() {
        let text = ui.tr("log.too_short");
        ui.words(&mut words, Role::NOTE, palette::SOFT, &text);
    }
    room.cut_top(high.max(words.min.y - before) + ui.px(18.0));
}

fn stop_row(ui: &mut Ui, room: &mut Rect, stop: &Stop) {
    let (text, code) = match (stop.outcome, stop.late()) {
        (Outcome::Missed, _) => (say("log.missed"), palette::STOP),
        (_, Some(late)) => lateness(late / 60.0),
        (_, None) => match stop.late_departure() {
            Some(late) => lateness(late / 60.0),
            None => (say("log.passed"), palette::SOFT),
        },
    };
    let text = ui.say(&text).to_owned();
    let name = rsz_scenery::timetable::station_caption(&stop.station);
    table_row(ui, room, &name, &text, Some(code));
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
        assert!(rows.iter().any(|(value, _)| value == "12 kWh"));
        let wrong: Vec<String> = faults(&ui, &log).into_iter().map(|(_, count)| count).collect();
        // the rails and the signal, and nothing of what didn't happen
        assert_eq!(wrong, ["", "1"]);
        let mut state = State::default();
        let shown = Shown {
            title: "Testowo – Próbowice",
            log: Some(&log),
            leaving: true,
            saves: true,
            saved: None,
        };
        assert_eq!(show(&mut ui, &mut state, &shown), None);
        ui.end();
        ui.focus(Id::of("quit.leave"));
        let input = crate::ui::UiInput {
            keys: vec![crate::ui::NavKey::Enter],
            ..Default::default()
        };
        ui.begin(Vec2::new(1920.0, 1080.0), input, 0.0);
        assert_eq!(show(&mut ui, &mut state, &shown), Some(Ask::Quit));
    }
}
