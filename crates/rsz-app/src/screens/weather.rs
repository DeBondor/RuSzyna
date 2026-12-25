// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/time.cpp, widgets/weatherpanel.cpp in what can be set
//! Time and weather during the game.

use rsz_weather::live::{CREDIT, Status};
use rsz_weather::{Command, Date, Kind};

use crate::screens::Ask;
use crate::text::say_with;
use crate::ui::canvas::Rect;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};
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
    report: String,
    /// The player wants the weather of now, and is asked whether the scenery's place may be told for it.
    pub asks_leave: bool,
    /// The player has agreed to it before.
    pub agreed: bool,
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

/// Two buttons beside a value.
fn stepper(ui: &mut Ui, id: &str, rect: Rect, text: &str, steps: [(&str, i32); 4]) -> i32 {
    let mut row = rect;
    let width = ui.px(54.0);
    let mut by = 0;
    let [far_back, back, on, far_on] = steps;
    for (sign, step) in [far_back, back] {
        let place = row.cut_left(width);
        row.cut_left(ui.px(6.0));
        if ui.button(Id::of((id, step)), place, sign, Look::Plain) {
            by = step;
        }
    }
    for (sign, step) in [far_on, on] {
        let place = row.cut_right(width);
        row.cut_right(ui.px(6.0));
        if ui.button(Id::of((id, step)), place, sign, Look::Plain) {
            by = step;
        }
    }
    let size = ui.px(TEXT * 1.15);
    let ink = crate::ui::canvas::colour(palette::INK, 1.0);
    ui.canvas.text_in(
        row,
        size,
        crate::ui::font::Weight::Bold,
        ink,
        crate::ui::canvas::Align::Centre,
        text,
    );
    by
}

/// The board. It stands at the side, so that one sees what comes of it.
pub fn show(
    ui: &mut Ui,
    state: &mut State,
    weather: &WeatherScene,
    speed: f64,
    live: &Status,
) -> Option<Ask> {
    let whole = ui.canvas.whole();
    let margin = ui.px(20.0);
    let width = ui.px(430.0).min(whole.width() - margin * 2.0);
    let height = ui.px(690.0).min(whole.height() - margin * 2.0);
    let rect = Rect::new(whole.max.x - margin - width, whole.min.y + margin, width, height);
    let mut room = ui.panel(rect);
    let title = ui.tr("weather.title");
    ui.title(&mut room, &title);
    let foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(10.0));
    let text = ui.tr("menu.back");
    let mut asked = (ui.button(Id::of("weather back"), foot, &text, Look::Plain)
        || ui.take_key(NavKey::Escape))
    .then_some(Ask::Back);

    ui.scroll(Id::of("weather"), room, |ui, room| {
        let gap = ui.px(8.0);
        // the time
        let row = room.cut_top(ui.px(ROW));
        let steps = [("−1 h", -60), ("−5", -5), ("+5", 5), ("+1 h", 60)];
        let by = stepper(ui, "time", row, &clock(weather.seconds), steps);
        room.cut_top(gap);
        let row = room.cut_top(ui.px(ROW));
        let date = weather.date;
        let day = format!("{}.{:02}.{}", date.day, date.month, date.year);
        let steps = [("−30", -30), ("−1", -1), ("+1", 1), ("+30", 30)];
        let days = stepper(ui, "date", row, &day, steps);
        room.cut_top(gap);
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
        room.cut_top(ui.px(14.0));

        // the kinds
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
        let seconds = CHANGES.get(state.change).map_or(0.0, |change| change.0);
        room.cut_top(gap);
        for kinds in Kind::ALL.chunks(2) {
            let mut row = room.cut_top(ui.px(ROW - 4.0));
            room.cut_top(gap * 0.75);
            let half = (row.width() - gap) * 0.5;
            for kind in kinds {
                let place = row.cut_left(half);
                row.cut_left(gap);
                let text = ui.tr(&format!("weather.preset.{}", kind.name()));
                if ui.button(Id::of(("weather", kind.name())), place, &text, Look::Plain) {
                    asked = Some(Ask::Weather(Command::Preset {
                        kind: Some(*kind),
                        seconds,
                    }));
                }
            }
        }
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
        room.cut_top(gap);

        // a report of an airport
        let mut row = room.cut_top(ui.px(ROW));
        let button = row.cut_right(ui.px(90.0));
        row.cut_right(gap);
        let hint = ui.tr("weather.report");
        ui.text_field(Id::of("weather.report"), row, &hint, &mut state.report, 200);
        let text = ui.tr("weather.set");
        let set = ui.button(Id::of("weather.set"), button, &text, Look::Plain);
        if set && !state.report.trim().is_empty() {
            asked = Some(Ask::Weather(Command::Text {
                text: state.report.trim().to_owned(),
                seconds,
            }));
        }
        room.cut_top(gap);
        if let Some(allowed) = of_now(ui, state, room, live) {
            asked = Some(Ask::Live(allowed));
        }
        room.cut_top(gap);
        let wind = weather.wind.length();
        let now = say_with(
            "weather.now",
            &[
                ("wind", &format!("{wind:.0}")),
                (
                    "clouds",
                    &format!("{:.0}", weather.overcast.clamp(0.0, 1.0) * 100.0),
                ),
                ("sight", &format!("{:.1}", weather.visibility / 1000.0)),
                ("snow", &format!("{:.0}", weather.snow_depth * 100.0)),
            ],
        );
        let now = ui.say(&now).to_owned();
        ui.paragraph(room, &now, SMALL, palette::FAINT);
    });
    asked
}

/// The weather there is now at the place of the scenery. Gives the answer of the player to whether it may be asked for.
fn of_now(ui: &mut Ui, state: &mut State, room: &mut Rect, live: &Status) -> Option<bool> {
    let gap = ui.px(8.0);
    if state.asks_leave {
        let text = ui.tr("weather.live.question");
        ui.paragraph(room, &text, SMALL, palette::INK);
        room.cut_top(gap);
        let mut row = room.cut_top(ui.px(ROW));
        let half = (row.width() - gap) * 0.5;
        let (yes, no) = (ui.tr("weather.live.allow"), ui.tr("weather.live.refuse"));
        let left = row.cut_left(half);
        row.cut_left(gap);
        let allowed = ui.button(Id::of("weather allow"), left, &yes, Look::Plain);
        let refused = ui.button(Id::of("weather refuse"), row, &no, Look::Plain);
        state.asks_leave = !(allowed || refused);
        return allowed.then_some(true);
    }
    let on = *live != Status::Off;
    let text = ui.tr(if on {
        "weather.live.stop"
    } else {
        "weather.live.now"
    });
    let row = room.cut_top(ui.px(ROW));
    let pressed = ui.button(Id::of("weather live"), row, &text, Look::Plain);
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
        ui.paragraph(room, &told, SMALL, palette::FAINT);
    }
    (pressed && on).then_some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::UiInput;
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
