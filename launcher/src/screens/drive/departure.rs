// SPDX-License-Identifier: MPL-2.0
//! The bar at the foot: when, in which weather and how strictly it is driven, and the button with which it begins. While the game gets
//! ready the bar tells how far it is.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, SharedString, Subscription, Window, div};
use rsz_launcher_core::classic::Consent;
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::play::{Session, Weather};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::Realism;
use rsz_launcher_core::text::{Language, Level};

use crate::answer;
use crate::ask::ask;
use crate::desk::{Desk, Dialog};
use crate::logic::drive::{WEATHERS, read_date, read_temperature, read_time};
use crate::shell::under_way::under_way;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{Upwards, dot, options, switch, upwards};
use crate::ui::input::{captioned, field, field_state, name};
use crate::ui::letters::Letters as _;
use crate::ui::states::notice;
use crate::ui::{Kind, button, faint, main_button, ring, room, silent};

/// The height of the bar.
pub const FOOT: f32 = 76.0;
/// With less room than this the rarer choices go behind the button for more.
const ALL: f32 = 1120.0;

/// The key of the name of a kind of weather.
fn weather_name(weather: Weather) -> &'static str {
    match weather {
        Weather::Climate => "weather.climate",
        Weather::Live => "weather.live",
        Weather::Random => "weather.random",
        Weather::Typical => "weather.typical",
        Weather::Fair => "weather.fair",
        Weather::Overcast => "weather.overcast",
        Weather::Precipitation => "weather.precipitation",
        Weather::Showers => "weather.showers",
        Weather::Storm => "weather.storm",
        Weather::Fog => "weather.fog",
        Weather::Frost => "weather.frost",
        Weather::Thaw => "weather.thaw",
        Weather::Blizzard => "weather.blizzard",
        Weather::Gale => "weather.gale",
        Weather::Heat => "weather.heat",
    }
}

/// The key of the name of a safe mode.
pub fn safe_mode_name(mode: SafeMode) -> &'static str {
    match mode {
        SafeMode::Off => "safe.off",
        SafeMode::Low => "safe.low",
        SafeMode::Lowest => "safe.lowest",
        SafeMode::WithoutAddons => "safe.without_addons",
    }
}

/// All safe modes, as they are offered.
pub const SAFE_MODES: [SafeMode; 4] = [
    SafeMode::Off,
    SafeMode::Low,
    SafeMode::Lowest,
    SafeMode::WithoutAddons,
];

/// The bar of the departure.
pub struct Departure {
    desk: Entity<Desk>,
    time: Entity<InputState>,
    date: Entity<InputState>,
    temperature: Entity<InputState>,
    /// What the empty fields say: the language they say it in, and the time of the duty.
    said: Option<(Language, Option<String>)>,
    _watching: Vec<Subscription>,
}

impl Departure {
    /// With nothing chosen by the player: all as the duty has it.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let choice = desk.read(cx).choice.clone();
        let written = (
            choice.time.map(|time| time.to_string()),
            choice.date.map(|date| date.to_string()),
            choice.temperature.map(|degrees| degrees.to_string()),
        );
        let time = field_state(tr(cx, "ticket.time"), &written.0.unwrap_or_default(), window, cx);
        let date = field_state(tr(cx, "ticket.date"), &written.1.unwrap_or_default(), window, cx);
        let degrees = written.2.unwrap_or_default();
        let temperature = field_state(tr(cx, "ticket.temperature"), &degrees, window, cx);
        let mut watching = vec![cx.observe(&desk, |_, _, cx| cx.notify())];
        for state in [&time, &date, &temperature] {
            watching.push(cx.subscribe(state, |bar, _, event: &InputEvent, cx| match event {
                InputEvent::Change => bar.take(cx),
                InputEvent::PressEnter { .. } => bar.go(cx),
                _ => {}
            }));
        }
        Self {
            desk,
            time,
            date,
            temperature,
            said: None,
            _watching: watching,
        }
    }

    /// Says in the empty fields what holds without a choice: the time the duty leaves at.
    fn say(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let time = self.desk.read(cx).duty().and_then(|entry| entry.time());
        let said = Some((look(cx).language, time.clone()));
        if self.said == said {
            return;
        }
        self.said = said;
        let as_set = tr(cx, "ticket.as_scenery");
        let time = time.map_or_else(|| as_set.clone(), SharedString::from);
        for (state, label, words) in [
            (&self.time, "ticket.time", time),
            (&self.date, "ticket.date", as_set),
            (
                &self.temperature,
                "ticket.temperature",
                tr(cx, "ticket.as_weather"),
            ),
        ] {
            let label = tr(cx, label);
            state.update(cx, |state, cx| {
                name(state, label);
                state.set_placeholder(words, window, cx);
            });
        }
    }

    fn typed(state: &Entity<InputState>, cx: &Context<Self>) -> String {
        state.read(cx).value().trim().to_owned()
    }

    /// Takes what was typed over into the choice.
    fn take(&mut self, cx: &mut Context<Self>) {
        let time = read_time(&Self::typed(&self.time, cx));
        let date = read_date(&Self::typed(&self.date, cx));
        let temperature = read_temperature(&Self::typed(&self.temperature, cx));
        self.desk.update(cx, |desk, cx| {
            desk.choice.time = time;
            desk.choice.date = date;
            desk.choice.temperature = temperature;
            cx.notify();
        });
    }

    /// What was typed and can't be understood.
    fn mistake(&self, cx: &Context<Self>) -> Option<&'static str> {
        let wrong = |state, read: fn(&str) -> bool| {
            let typed = Self::typed(state, cx);
            !typed.is_empty() && !read(&typed)
        };
        if wrong(&self.time, |text| read_time(text).is_some()) {
            Some("ticket.time.wrong")
        } else if wrong(&self.date, |text| read_date(text).is_some()) {
            Some("ticket.date.wrong")
        } else if wrong(&self.temperature, |text| read_temperature(text).is_some()) {
            Some("ticket.temperature.wrong")
        } else {
            None
        }
    }

    /// Whether it can begin.
    fn is_clear(&self, cx: &Context<Self>) -> bool {
        let desk = self.desk.read(cx);
        desk.choice.scenery.is_some()
            && desk.state.ready().is_some_and(|state| state.can_play)
            && !desk.is_playing()
            && self.mistake(cx).is_none()
    }

    /// Begins the drive.
    pub fn go(&mut self, cx: &mut Context<Self>) {
        if !self.is_clear(cx) {
            return;
        }
        self.desk.update(cx, |desk, cx| {
            let titles = desk.choice.titles(look(cx).language);
            if let Some(start) = desk.choice.start(Session::Alone) {
                desk.play(start, titles.0, titles.1, cx);
            }
        });
    }

    /// Drives the same in the original. A train of one's own needs a file in the folder of the game, and the player's yes.
    fn go_classic(&mut self, cx: &mut Context<Self>) {
        let of = self.desk.clone();
        self.desk.update(cx, |desk, cx| {
            let Some(mut start) = desk.choice.classic_start() else {
                return;
            };
            let game = desk
                .state
                .ready()
                .and_then(|state| state.game.as_ref())
                .map(|game| game.found.root.clone());
            let Some(game) = game.filter(|_| start.cars.is_some()) else {
                desk.play_classic(start, cx);
                return;
            };
            let words = (
                tr(cx, "classic.consent"),
                trf(
                    cx,
                    "classic.consent.train",
                    &[("folder", &game.display().to_string())],
                ),
                tr(cx, "classic.consent.yes"),
            );
            start.consent = Some(Consent { write_to: game });
            desk.question(
                words,
                false,
                move |_, cx| of.update(cx, |desk, cx| desk.play_classic(start.clone(), cx)),
                cx,
            );
        });
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        let Some(start) = desk.choice.start(Session::Alone) else {
            return;
        };
        let request = Request::Preview(Box::new(start));
        ask(&desk.backend(), request, cx, |bar, result, cx| {
            bar.desk.update(cx, |desk, cx| {
                match answer!(result, Response::CommandLine(line) => line) {
                    Ok(line) => desk.show(
                        Dialog::Read {
                            title: tr(cx, "ticket.preview"),
                            text: line.join("\n").into(),
                            file: None,
                        },
                        cx,
                    ),
                    Err(message) => desk.tell_failure(&message, cx),
                }
            });
        });
    }

    fn weathers(cx: &Context<Self>) -> Vec<(Option<Weather>, SharedString)> {
        let mut weathers = vec![(None, tr(cx, "weather.scenery"))];
        weathers.extend(
            WEATHERS
                .into_iter()
                .map(|weather| (Some(weather), tr(cx, weather_name(weather)))),
        );
        weathers
    }

    /// The sets of rules, and the one which is on. Without the settings there is nothing to choose from.
    fn realisms(&self, cx: &Context<Self>) -> Option<(Realism, Vec<(Realism, SharedString)>)> {
        let on = self.desk.read(cx).settings.ready()?.realism;
        let mut sets = vec![
            (Realism::Easy, tr(cx, "realism.easy")),
            (Realism::Usual, tr(cx, "realism.usual")),
            (Realism::Full, tr(cx, "realism.full")),
        ];
        if on == Realism::Own {
            sets.push((Realism::Own, tr(cx, "ticket.realism.own")));
        }
        Some((on, sets))
    }

    /// Everything which can be chosen beside each other, as far as there is room.
    fn choices(&self, all: bool, window: &Window, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let choice = self.desk.read(cx).choice.clone();
        let wide = |width: f32| div().flex_none().w(u(width));
        let mut shown = vec![crate::ui::any(wide(116.0).child(captioned(
            "time",
            tr(cx, "ticket.time"),
            &self.time,
            window,
            cx,
        )))];
        if all {
            shown.push(crate::ui::any(wide(124.0).child(captioned(
                "date",
                tr(cx, "ticket.date"),
                &self.date,
                window,
                cx,
            ))));
        }
        let of = self.desk.clone();
        shown.push(crate::ui::any(wide(164.0).child(upwards(
            Upwards {
                id: "weather",
                label: tr(cx, "ticket.weather"),
                options: Self::weathers(cx),
                chosen: choice.weather,
            },
            move |weather, _, cx| {
                of.update(cx, |desk, cx| {
                    desk.choice.weather = *weather;
                    cx.notify();
                });
            },
            cx,
        ))));
        if !all {
            return shown;
        }
        if let Some((on, sets)) = self.realisms(cx) {
            let of = self.desk.clone();
            shown.push(crate::ui::any(wide(172.0).child(upwards(
                Upwards {
                    id: "realism",
                    label: tr(cx, "ticket.realism"),
                    options: sets,
                    chosen: on,
                },
                move |realism, _, cx| of.update(cx, |desk, cx| desk.set_realism(*realism, cx)),
                cx,
            ))));
        }
        let of = self.desk.clone();
        shown.push(crate::ui::any(wide(132.0).child(upwards(
            Upwards {
                id: "begin",
                label: tr(cx, "ticket.begin"),
                options: vec![
                    (false, tr(cx, "ticket.begin.cab")),
                    (true, tr(cx, "ticket.begin.foot")),
                ],
                chosen: choice.on_foot,
            },
            move |on_foot, _, cx| {
                of.update(cx, |desk, cx| {
                    desk.choice.on_foot = *on_foot;
                    cx.notify();
                });
            },
            cx,
        ))));
        shown
    }

    /// The rarer choices, over the button for more.
    fn more(&mut self, all: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let desk = self.desk.read(cx);
        let choice = desk.choice.clone();
        let has = choice.scenery.is_some();
        let classic = desk
            .state
            .ready()
            .and_then(|state| state.game.as_ref())
            .is_some_and(|game| game.found.check.has_program);
        let part = |words: SharedString| div().flex().flex_col().gap(u(6.0)).child(faint(words, cx));
        let typed =
            |id: &'static str, state: &Entity<InputState>, label: &'static str| {
                div().id(id).flex_1().min_w_0().child(
                    part(tr(cx, label)).child(field((id, 1).0, None, state, window, cx).bg(ink(p.hover))),
                )
            };
        let fields = div()
            .flex()
            .gap(u(12.0))
            .when(!all, |this| {
                this.child(typed("day-of", &self.date, "ticket.date"))
            })
            .child(typed("degrees", &self.temperature, "ticket.temperature"));
        let realism = self.realisms(cx).filter(|_| !all).map(|(on, sets)| {
            let of = self.desk.clone();
            part(tr(cx, "ticket.realism")).child(options("rules", tr(cx, "ticket.realism"), sets, on, cx, {
                move |realism, _, cx| of.update(cx, |desk, cx| desk.set_realism(realism, cx))
            }))
        });
        let of_foot = self.desk.clone();
        let foot = (!all).then(|| {
            let words = tr(cx, "ticket.on_foot");
            let change = move |on, _: &mut Window, cx: &mut gpui_kit::App| {
                of_foot.update(cx, |desk, cx| {
                    desk.choice.on_foot = on;
                    cx.notify();
                });
            };
            switch("on-foot", words, choice.on_foot, change, cx)
        });
        let of_safe = self.desk.clone();
        let modes = SAFE_MODES.map(|mode| (mode, tr(cx, safe_mode_name(mode))));
        let safe = part(tr(cx, "ticket.safe")).child(options(
            "safe-mode",
            tr(cx, "ticket.safe"),
            modes,
            choice.safe_mode,
            cx,
            move |mode, _, cx| {
                of_safe.update(cx, |desk, cx| {
                    desk.choice.safe_mode = mode;
                    cx.notify();
                });
            },
        ));
        let playing = desk.is_playing();
        div()
            .flex()
            .flex_col()
            .w(u(340.0))
            .gap(u(16.0))
            .p(u(16.0))
            .child(fields)
            .children(realism)
            .children(foot)
            .child(safe)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    // the words of the buttons stand under those of the rest
                    .ml(u(-10.0))
                    .child(
                        button("preview", Kind::Quiet, None, tr(cx, "ticket.preview"), cx)
                            .disabled(!has)
                            .on_click(cx.listener(|bar, _, _, cx| bar.preview(cx))),
                    )
                    .when(classic, |this| {
                        this.child(
                            button("classic", Kind::Quiet, None, tr(cx, "ticket.classic"), cx)
                                .disabled(!has || playing)
                                .on_click(cx.listener(|bar, _, _, cx| bar.go_classic(cx))),
                        )
                    }),
            )
    }

    /// Why it can't begin, or what the player should know before it does.
    fn word(&self, cx: &Context<Self>) -> Option<(Level, SharedString)> {
        let desk = self.desk.read(cx);
        if let Some(mistake) = self.mistake(cx) {
            Some((Level::Warning, tr(cx, mistake)))
        } else if desk.state.ready().is_some_and(|state| !state.can_play) {
            Some((Level::Warning, tr(cx, "home.no_program")))
        } else if desk.choice.weather == Some(Weather::Live) {
            Some((Level::Note, tr(cx, "weather.live.about")))
        } else {
            None
        }
    }
}

impl Render for Departure {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.say(window, cx);
        let p = palette(cx);
        let bar = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(u(FOOT))
            .px(u(16.0))
            .gap(u(4.0))
            .bg(ink(p.raised));
        if self.desk.read(cx).is_playing() {
            return bar.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(u(12.0))
                    .child(under_way(&self.desk, cx)),
            );
        }
        let all = room(window, cx) >= ALL;
        let clear = self.is_clear(cx);
        let go = main_button("go", tr(cx, "ticket.go"), clear, window, cx)
            .on_click(cx.listener(|bar, _, _, cx| bar.go(cx)));
        let of = cx.entity();
        let marked = {
            let choice = &self.desk.read(cx).choice;
            choice.temperature.is_some()
                || choice.safe_mode != SafeMode::Off
                || (!all && (choice.on_foot || choice.date.is_some()))
        };
        let words = tr(cx, "ticket.more");
        let trigger = gpui_kit::base::Button::new("more-choices")
            .accessibility_label(words.clone())
            .flex_none()
            .gap(u(8.0))
            .h(u(52.0))
            .px(u(12.0))
            .rounded(u(6.0))
            .control()
            .text_color(ink(p.soft))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)).text_color(ink(p.ink)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.raised)))
            .child(silent(words))
            // something in there isn't as usual
            .when(marked, |this| {
                this.child(dot(true, cx).size(u(8.0)).border_0().bg(ink(p.ink)))
            });
        let more = gpui_kit::base::Popover::new("more")
            .anchor(gpui_kit::Anchor::BottomRight)
            .offset(gpui_kit::px(8.0))
            .trigger(trigger)
            .content(move |_, window, cx| {
                let content = of.update(cx, |bar, cx| bar.more(all, window, cx));
                crate::ui::floating(cx).child(content)
            });
        let word = self.word(cx).map(|(level, words)| {
            // over the bar, where it hides nothing one needs just now
            div()
                .absolute()
                .bottom(u(FOOT))
                .right_0()
                .px(u(28.0))
                .py(u(10.0))
                .rounded_tl(u(10.0))
                .bg(ink(p.raised))
                .child(notice(level, words, cx))
        });
        bar.children(self.choices(all, window, cx))
            .child(more)
            .child(div().flex_1())
            .child(go)
            .children(word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_weather_has_a_name_of_its_own() {
        let names: std::collections::BTreeSet<_> = WEATHERS.into_iter().map(weather_name).collect();
        assert_eq!(names.len(), WEATHERS.len());
        let modes: std::collections::BTreeSet<_> = SAFE_MODES.into_iter().map(safe_mode_name).collect();
        assert_eq!(modes.len(), SAFE_MODES.len());
    }
}
