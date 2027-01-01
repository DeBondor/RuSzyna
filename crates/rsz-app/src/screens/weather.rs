// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/time.cpp, widgets/weatherpanel.cpp in what can be set
//! Time and weather during the game.

use rsz_launcher_core::text::Language;
use rsz_weather::live::{CREDIT, Status};
use rsz_weather::{Command, Date, Kind};

use crate::screens::Ask;
use crate::screens::page::{group, page, scrolled};
use crate::text::say_with;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, Role, Ui, palette};
use crate::world::scene::WeatherScene;

/// The changes come within so many seconds of the world.
const CHANGES: [(f32, &str); 4] = [
    (0.0, "weather.at_once"),
    (60.0, "weather.minute"),
    (600.0, "weather.ten_minutes"),
    (3600.0, "weather.hour"),
];
/// The speeds of the time.
const SPEEDS: [f64; 5] = [1.0, 5.0, 10.0, 20.0, 60.0];

/// What the board remembers.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// Which of [`CHANGES`].
    change: usize,
    /// The weather which was asked for last.
    kind: Option<Kind>,
    report: String,
    /// The player wants the weather of now, and is asked whether the scenery's place may be told for it.
    pub asks_leave: bool,
    /// The player has agreed to it before.
    pub agreed: bool,
    /// The clock is that of the player's computer, as the weather is that of now: it can't be set.
    pub locked: bool,
}

impl State {
    /// `asks_leave` begins with the question for the weather of now.
    pub fn new(asks_leave: bool) -> Self {
        Self {
            asks_leave,
            ..Self::default()
        }
    }
}

fn clock(seconds: f64) -> String {
    let minutes = (seconds / 60.0) as u32;
    format!("{}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// The day so many days later.
fn days_later(date: Date, days: i32) -> Date {
    let (mut year, mut day) = (date.year, i32::from(date.year_day()) + days);
    let length = |year: i32| {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        if leap { 366 } else { 365 }
    };
    while day < 1 {
        year -= 1;
        day += length(year);
    }
    while day > length(year) {
        day -= length(year);
        year += 1;
    }
    Date::of_year_day(year, day as u16)
}

/// A value with steps back and on around it.
fn stepper(ui: &mut Ui, id: &str, room: &mut Rect, name: &str, text: &str, steps: [(&str, i32); 4]) -> i32 {
    let mut row = room.cut_top(ui.px(ROW));
    room.cut_top(ui.px(2.0));
    row.cut_left(ui.px(12.0));
    let (width, middle) = (ui.px(35.0), ui.px(82.0));
    let mut by = 0;
    let mut place = row.cut_right(width * 4.0 + middle);
    ui.write(row, Role::CONTROL, palette::INK, Align::Left, name);
    for (number, (sign, step)) in steps.into_iter().enumerate() {
        if number == 2 {
            let value = place.cut_left(middle);
            ui.write(value, Role::DATA.strong(), palette::INK, Align::Centre, text);
        }
        let own = place.cut_left(width);
        if ui.button(Id::of((id, step)), own, sign, Look::Quiet) {
            by = step;
        }
    }
    by
}

/// The kinds of weather in two columns, with the one asked for last on its ground. Returns the one just pressed.
fn kinds(ui: &mut Ui, room: &mut Rect, chosen: Option<Kind>) -> Option<Kind> {
    let mut pressed = None;
    for two in Kind::ALL.chunks(2) {
        let mut row = room.cut_top(ui.px(32.0));
        let half = row.width() * 0.5;
        for kind in two {
            let place = row.cut_left(half);
            let touch = ui.touch(Id::of(("weather", kind.name())), place, false);
            let round = ui.px(6.0);
            let is_chosen = chosen == Some(*kind);
            if is_chosen {
                ui.canvas.rect(place, round, colour(palette::CHOSEN, 1.0));
            } else if touch.hot {
                ui.canvas.rect(place, round, colour(palette::HOVER, 1.0));
            }
            if touch.focused {
                ui.focus_ring(place.shrunk(ui.px(2.0)), round);
            }
            if touch.clicked {
                pressed = Some(*kind);
            }
            let text = ui.tr(&format!("weather.preset.{}", kind.name()));
            let role = if is_chosen {
                Role::CONTROL.strong()
            } else {
                Role::CONTROL
            };
            let mut words = place;
            words.cut_left(ui.px(12.0));
            words.cut_right(ui.px(4.0));
            ui.write(words, role, palette::INK, Align::Left, &text);
        }
    }
    pressed
}

/// The page. The game goes on beside it, so that one sees what comes of it.
pub fn show(
    ui: &mut Ui,
    state: &mut State,
    weather: &WeatherScene,
    speed: f64,
    live: &Status,
) -> Option<Ask> {
    let title = ui.tr("weather.title");
    let id = Id::of("weather");
    let high = scrolled(ui, id);
    let (mut room, leaves) = page(ui, 340.0, high, &title);
    let mut asked = leaves.then_some(Ask::Back);
    // the rows are wider than their words, which begin where those over them do
    room.min.x -= ui.px(12.0);
    ui.scroll(id, room, |ui, room| {
        let gap = ui.px(2.0);
        if state.locked {
            room.cut_left(ui.px(12.0));
            let date = weather.date;
            let now = format!(
                "{}   {}.{:02}.{}",
                clock(weather.seconds),
                date.day,
                date.month,
                date.year
            );
            ui.words(room, Role::TEXT, palette::INK, &now);
            let why = ui.tr("weather.clock_locked");
            ui.words(room, Role::NOTE, palette::SOFT, &why);
            room.min.x -= ui.px(12.0);
            room.cut_top(ui.px(10.0));
        } else if let Some(other) = of_clock(ui, weather, speed, room) {
            asked = Some(other);
        }

        let mut head = *room;
        head.cut_left(ui.px(12.0));
        let name = ui.tr("weather.kind");
        group(ui, &mut head, &name);
        room.cut_top(head.min.y - room.min.y);
        let seconds = CHANGES.get(state.change).map_or(0.0, |change| change.0);
        if let Some(kind) = kinds(ui, room, state.kind) {
            state.kind = Some(kind);
            asked = Some(Ask::Weather(Command::Preset {
                kind: Some(kind),
                seconds,
            }));
        }
        room.cut_top(ui.px(10.0));
        let row = room.cut_top(ui.px(ROW));
        let name = ui.tr("weather.change");
        let names = CHANGES.map(|(_, key)| ui.tr(key));
        ui.choice(
            Id::of("weather.change"),
            row,
            &name,
            &mut state.change,
            &names.each_ref().map(String::as_str),
        );
        room.cut_top(gap);

        // the temperature
        let row = room.cut_top(ui.px(ROW));
        let name = ui.tr("weather.temperature");
        let mut degrees = f64::from(weather.temperature).round();
        let shown = format!("{degrees:.0} °C");
        if ui.slider(
            Id::of("weather.temperature"),
            row,
            &name,
            &mut degrees,
            (-30.0, 40.0, 1.0),
            &shown,
        ) {
            asked = Some(Ask::Weather(Command::Temperature(degrees as f32)));
        }
        room.cut_top(ui.px(18.0));
        room.cut_left(ui.px(12.0));
        room.cut_right(ui.px(12.0));

        // a report of an airport
        let mut row = room.cut_top(ui.px(ROW));
        let text = ui.tr("weather.set");
        let button = row.cut_right(ui.button_width(&text));
        row.cut_right(ui.px(8.0));
        let hint = ui.tr("weather.report");
        ui.text_field(Id::of("weather.report"), row, &hint, &mut state.report, 200);
        let set = ui.button(Id::of("weather.set"), button, &text, Look::Plain);
        if set && !state.report.trim().is_empty() {
            asked = Some(Ask::Weather(Command::Text {
                text: state.report.trim().to_owned(),
                seconds,
            }));
        }
        room.cut_top(ui.px(10.0));
        if let Some(allowed) = of_now(ui, state, room, live) {
            asked = Some(Ask::Live(allowed));
        }
        room.cut_top(ui.px(14.0));
        let wind = weather.wind.length();
        let mut sight = format!("{:.1}", weather.visibility / 1000.0);
        if ui.language() == Language::Polish {
            sight = sight.replace('.', ",");
        }
        let now = say_with(
            "weather.now",
            &[
                ("wind", &format!("{wind:.0}")),
                (
                    "clouds",
                    &format!("{:.0}", weather.overcast.clamp(0.0, 1.0) * 100.0),
                ),
                ("sight", &sight),
                ("snow", &format!("{:.0}", weather.snow_depth * 100.0)),
            ],
        );
        let now = ui.say(&now).to_owned();
        ui.words(room, Role::NOTE, palette::SOFT, &now);
    });
    asked
}

/// The clock, the day and the speed of the time.
fn of_clock(ui: &mut Ui, weather: &WeatherScene, speed: f64, room: &mut Rect) -> Option<Ask> {
    let mut asked = None;
    let name = ui.tr("weather.clock");
    let steps = [("−1 h", -60), ("−5", -5), ("+5", 5), ("+1 h", 60)];
    let by = stepper(ui, "time", room, &name, &clock(weather.seconds), steps);
    let date = weather.date;
    let day = format!("{}.{:02}.{}", date.day, date.month, date.year);
    let name = ui.tr("weather.day");
    let steps = [("−30", -30), ("−1", -1), ("+1", 1), ("+30", 30)];
    let days = stepper(ui, "date", room, &name, &day, steps);
    if by != 0 || days != 0 {
        let seconds = weather.seconds + f64::from(by) * 60.0;
        let over = seconds.div_euclid(86_400.0) as i32;
        asked = Some(Ask::Weather(Command::Clock {
            date: days_later(date, days + over),
            seconds: seconds.rem_euclid(86_400.0),
        }));
    }
    let row = room.cut_top(ui.px(ROW));
    let name = ui.tr("weather.speed");
    let mut chosen = SPEEDS.iter().position(|own| *own == speed).unwrap_or(0);
    let names = SPEEDS.map(|speed| format!("{speed:.0} ×"));
    if ui.choice(
        Id::of("weather.speed"),
        row,
        &name,
        &mut chosen,
        &names.each_ref().map(String::as_str),
    ) {
        asked = Some(Ask::Speed(SPEEDS[chosen]));
    }
    asked
}

/// The weather there is now at the place of the scenery. Gives the answer of the player to whether it may be asked for.
fn of_now(ui: &mut Ui, state: &mut State, room: &mut Rect, live: &Status) -> Option<bool> {
    let gap = ui.px(8.0);
    if state.asks_leave {
        let text = ui.tr("weather.live.question");
        ui.words(room, Role::TEXT, palette::INK, &text);
        room.cut_top(gap);
        let (yes, no) = (ui.tr("weather.live.allow"), ui.tr("weather.live.refuse"));
        let all = [
            (Id::of("weather allow"), yes.as_str(), Look::Main),
            (Id::of("weather refuse"), no.as_str(), Look::Quiet),
        ];
        let pressed = ui.buttons(room, &all);
        let (allowed, refused) = (pressed == Some(0), pressed == Some(1));
        state.asks_leave = !(allowed || refused);
        return allowed.then_some(true);
    }
    let on = *live != Status::Off;
    let text = ui.tr(if on {
        "weather.live.stop"
    } else {
        "weather.live.now"
    });
    let pressed = ui
        .buttons(room, &[(Id::of("weather live"), &text, Look::Plain)])
        .is_some();
    if pressed && !on && state.agreed {
        return Some(true);
    }
    state.asks_leave = pressed && !on;
    let told = match live {
        Status::Off => None,
        Status::NoPlace => Some(ui.tr("weather.live.no_place")),
        Status::Waiting => Some(ui.tr("weather.live.waiting")),
        Status::Report(report) => Some(format!("{report}\n{CREDIT}")),
        Status::Failed(reason) => {
            let text = say_with("weather.live.failed", &[("reason", reason)]);
            Some(ui.say(&text).to_owned())
        }
    };
    if let Some(told) = told {
        room.cut_top(gap);
        ui.words(room, Role::NOTE, palette::SOFT, &told);
    }
    (pressed && on).then_some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{NavKey, UiInput};
    use rsz_core::glam::Vec2;

    fn press(id: Id, weather: &WeatherScene) -> Option<Ask> {
        let (mut ui, mut state) = (Ui::default(), State::default());
        let size = Vec2::new(1280.0, 900.0);
        ui.begin(size, UiInput::default(), 0.0);
        show(&mut ui, &mut state, weather, 1.0, &Status::Off);
        ui.end();
        ui.focus(id);
        let enter = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        ui.begin(size, enter, 0.0);
        show(&mut ui, &mut state, weather, 1.0, &Status::Off)
    }

    #[test]
    fn the_weather_of_now_needs_leave() {
        let (mut ui, mut state) = (Ui::default(), State::default());
        let scene = WeatherScene::default();
        let mut press = |id: &str| {
            let size = Vec2::new(1280.0, 1000.0);
            ui.begin(size, UiInput::default(), 0.0);
            show(&mut ui, &mut state, &scene, 1.0, &Status::Off);
            ui.end();
            ui.focus(Id::of(id));
            let enter = UiInput {
                keys: vec![NavKey::Enter],
                ..UiInput::default()
            };
            ui.begin(size, enter, 0.0);
            let asked = show(&mut ui, &mut state, &scene, 1.0, &Status::Off);
            ui.end();
            asked
        };
        assert_eq!(press("weather live"), None);
        assert_eq!(press("weather refuse"), None);
        assert_eq!(press("weather live"), None);
        assert_eq!(press("weather allow"), Some(Ask::Live(true)));
    }

    #[test]
    fn who_agreed_before_is_not_asked_again() {
        let (mut ui, mut state) = (Ui::default(), State::default());
        state.agreed = true;
        let size = Vec2::new(1280.0, 900.0);
        ui.begin(size, UiInput::default(), 0.0);
        show(&mut ui, &mut state, &WeatherScene::default(), 1.0, &Status::Off);
        ui.end();
        ui.focus(Id::of("weather live"));
        let enter = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        ui.begin(size, enter, 0.0);
        let asked = show(&mut ui, &mut state, &WeatherScene::default(), 1.0, &Status::Off);
        ui.end();
        assert_eq!((asked, state.asks_leave), (Some(Ask::Live(true)), false));
    }

    #[test]
    fn an_hour_later_may_be_another_day() {
        let weather = WeatherScene {
            date: Date {
                year: 2023,
                month: 12,
                day: 31,
            },
            seconds: 23.5 * 3600.0,
            ..WeatherScene::default()
        };
        let Some(Ask::Weather(Command::Clock { date, seconds })) = press(Id::of(("time", 60)), &weather)
        else {
            panic!("the clock goes on")
        };
        assert_eq!((date.year, date.month, date.day), (2024, 1, 1));
        assert!((seconds - 1800.0).abs() < 1e-6);
    }

    #[test]
    fn a_kind_of_weather_is_asked_for() {
        let asked = press(Id::of(("weather", "blizzard")), &WeatherScene::default());
        assert_eq!(
            asked,
            Some(Ask::Weather(Command::Preset {
                kind: Some(Kind::Blizzard),
                seconds: 0.0
            }))
        );
    }

    #[test]
    fn days_go_over_the_ends_of_years() {
        let date = |year, month, day| Date { year, month, day };
        assert_eq!(days_later(date(2024, 1, 1), -1), date(2023, 12, 31));
        assert_eq!(days_later(date(2024, 12, 31), 1), date(2025, 1, 1));
        assert_eq!(days_later(date(2024, 2, 28), 1), date(2024, 2, 29));
        assert_eq!(clock(3661.0), "1:01");
    }
}
