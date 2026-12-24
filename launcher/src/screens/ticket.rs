// SPDX-License-Identifier: MPL-2.0
//! The ticket: what is to be driven, when and in which weather, and the button with which it begins.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, FontWeight, ScrollHandle, SharedString, Subscription, Window, div};
use rsz_launcher_core::classic::Consent;
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::play::{Session, Weather};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::Realism;
use rsz_launcher_core::text::{Language, Level};

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, Dialog};
use crate::logic::drive::{WEATHERS, read_date, read_temperature, read_time};
use crate::screens::home::large;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{select, switch};
use crate::ui::input::{field, field_state, name};
use crate::ui::states::notice;
use crate::ui::{Kind, WIDE, button, card, faint, icon, icon_button, room, scroll, text};

/// The key of the name of a kind of weather.
pub fn weather_name(weather: Weather) -> &'static str {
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

/// The sign of a kind of weather.
fn weather_sign(weather: Option<Weather>) -> Icon {
    match weather {
        None | Some(Weather::Climate | Weather::Overcast | Weather::Typical) => Icon::Cloud,
        Some(Weather::Live) => Icon::Globe,
        Some(Weather::Random) => Icon::Dice,
        Some(Weather::Fair | Weather::Heat) => Icon::Sun,
        Some(Weather::Precipitation | Weather::Showers) => Icon::Rain,
        Some(Weather::Storm) => Icon::Storm,
        Some(Weather::Fog) => Icon::Fog,
        Some(Weather::Frost | Weather::Thaw | Weather::Blizzard) => Icon::Snow,
        Some(Weather::Gale) => Icon::Wind,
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

/// The ticket.
pub struct Ticket {
    desk: Entity<Desk>,
    time: Entity<InputState>,
    date: Entity<InputState>,
    temperature: Entity<InputState>,
    /// The rarer choices are shown.
    more: bool,
    /// With little room all choices are behind a button.
    open: bool,
    language: Language,
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Ticket {
    /// An empty one.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let time = field_state(tr(cx, "ticket.time"), "", window, cx);
        let date = field_state(tr(cx, "ticket.date"), "", window, cx);
        let temperature = field_state(tr(cx, "ticket.temperature"), "", window, cx);
        let mut watching = vec![cx.observe(&desk, |_, _, cx| cx.notify())];
        for state in [&time, &date, &temperature] {
            watching.push(cx.subscribe(state, |ticket, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    ticket.take(cx);
                }
            }));
        }
        let mut ticket = Self {
            desk,
            time,
            date,
            temperature,
            more: false,
            open: false,
            language: look(cx).language,
            scroll: ScrollHandle::new(),
            _watching: watching,
        };
        ticket.name_fields(window, cx);
        ticket
    }

    /// Gives the fields their names in the language of the window.
    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        for (state, label, words) in [
            (&self.time, "ticket.time", "ticket.as_scenery"),
            (&self.date, "ticket.date", "ticket.as_scenery"),
            (&self.temperature, "ticket.temperature", "ticket.as_weather"),
        ] {
            let (label, words) = (tr(cx, label), tr(cx, words));
            state.update(cx, |state, cx| {
                name(state, label);
                state.set_placeholder(words, window, cx);
            });
        }
    }

    fn typed(&self, state: &Entity<InputState>, cx: &Context<Self>) -> String {
        state.read(cx).value().trim().to_owned()
    }

    /// Takes what was typed over into the choice.
    fn take(&mut self, cx: &mut Context<Self>) {
        let time = read_time(&self.typed(&self.time, cx));
        let date = read_date(&self.typed(&self.date, cx));
        let temperature = read_temperature(&self.typed(&self.temperature, cx));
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
            let typed = self.typed(state, cx);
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

    fn go(&mut self, cx: &mut Context<Self>) {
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
        ask(
            &desk.backend(),
            Request::Preview(Box::new(start)),
            cx,
            |ticket, result, cx| {
                ticket.desk.update(cx, |desk, cx| {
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
            },
        );
    }

    /// What was chosen: where and with what.
    fn head(&self, lines: usize, cx: &mut Context<Self>) -> Div {
        let look = look(cx);
        let p = look.palette;
        let choice = &self.desk.read(cx).choice;
        let own = choice
            .cars
            .as_ref()
            .map(|(_, cars)| trn(cx, "count.cars", cars.len()));
        let (scenery, train) = choice.titles(look.language);
        let lost = choice.cars.is_some() && !choice.has_train_place();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(u(3.0))
            .child(
                div()
                    .text_size(u(17.0))
                    .line_height(u(22.0))
                    .font_weight(FontWeight::BOLD)
                    .line_clamp(lines)
                    .child(text(if scenery.is_empty() {
                        tr(cx, "ticket.empty")
                    } else {
                        scenery.into()
                    })),
            )
            .when(!train.is_empty(), |this| {
                this.child(
                    div()
                        .text_size(u(14.5))
                        .line_height(u(20.0))
                        .line_clamp(lines)
                        .child(text(train)),
                )
            })
            .when_some(own, |this, own| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(6.0))
                        .child(icon(Icon::Train, 16.0).text_color(ink(p.faint)))
                        .child(
                            faint(trf(cx, "ticket.own", &[("cars", &own)]), cx)
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(
                            icon_button("own-away", Icon::Close, tr(cx, "ticket.own.away"), cx).on_click(
                                cx.listener(|ticket, _, _, cx| {
                                    ticket.desk.update(cx, |desk, cx| {
                                        desk.choice.cars = None;
                                        cx.notify();
                                    });
                                }),
                            ),
                        ),
                )
            })
            .when(lost, |this| {
                this.child(notice(Level::Warning, tr(cx, "ticket.own.no_place"), cx))
            })
    }

    /// The choices.
    fn form(&self, wide: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let desk = self.desk.read(cx);
        let choice = desk.choice.clone();
        let classic = desk
            .state
            .ready()
            .and_then(|state| state.game.as_ref())
            .is_some_and(|game| game.found.check.has_program);
        let begins = |state: &Entity<InputState>, id: &'static str, sign, label: SharedString| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(u(112.0))
                .gap(u(4.0))
                .child(faint(label, cx))
                .child(field(id, Some(sign), state, window, cx))
        };
        let mut weathers = vec![(None, tr(cx, "weather.scenery"))];
        weathers.extend(
            WEATHERS
                .into_iter()
                .map(|weather| (Some(weather), tr(cx, weather_name(weather)))),
        );
        let (of_weather, of_foot, of_safe) = (self.desk.clone(), self.desk.clone(), self.desk.clone());
        let weather = div()
            .flex()
            .flex_col()
            .gap(u(4.0))
            .when(!wide, |this| this.flex_1().min_w(u(190.0)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(6.0))
                    .child(icon(weather_sign(choice.weather), 16.0).text_color(ink(p.faint)))
                    .child(faint(tr(cx, "ticket.weather"), cx)),
            )
            .child(select(
                "weather",
                tr(cx, "ticket.weather"),
                weathers,
                &choice.weather,
                move |weather, _, cx| {
                    of_weather.update(cx, |desk, cx| {
                        desk.choice.weather = *weather;
                        cx.notify();
                    });
                },
                cx,
            ));
        let realism = desk.settings.ready().map(|settings| settings.realism);
        let of_realism = self.desk.clone();
        let realism = realism.map(|realism| {
            let mut sets = vec![
                (Realism::Easy, tr(cx, "realism.easy")),
                (Realism::Usual, tr(cx, "realism.usual")),
                (Realism::Full, tr(cx, "realism.full")),
            ];
            if realism == Realism::Own {
                sets.push((Realism::Own, tr(cx, "ticket.realism.own")));
            }
            div()
                .flex()
                .flex_col()
                .gap(u(4.0))
                .child(faint(tr(cx, "ticket.realism"), cx))
                .child(select(
                    "realism",
                    tr(cx, "ticket.realism"),
                    sets,
                    &realism,
                    move |realism, _, cx| {
                        of_realism.update(cx, |desk, cx| desk.set_realism(*realism, cx));
                    },
                    cx,
                ))
        });
        let safe = (self.more || choice.safe_mode != SafeMode::Off).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(u(4.0))
                .child(faint(tr(cx, "ticket.safe"), cx))
                .child(select(
                    "safe-mode",
                    tr(cx, "ticket.safe"),
                    SAFE_MODES
                        .into_iter()
                        .map(|mode| (mode, tr(cx, safe_mode_name(mode))))
                        .collect(),
                    &choice.safe_mode,
                    move |mode, _, cx| {
                        of_safe.update(cx, |desk, cx| {
                            desk.choice.safe_mode = *mode;
                            cx.notify();
                        });
                    },
                    cx,
                ))
        });
        let more = tr(cx, if self.more { "ticket.less" } else { "ticket.more" });
        let has = choice.scenery.is_some();
        let (beside, below) = if wide {
            (None, Some(weather))
        } else {
            (Some(weather), None)
        };
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(u(10.0))
                    .child(begins(&self.time, "time", Icon::Clock, tr(cx, "ticket.time")))
                    .child(begins(&self.date, "date", Icon::Log, tr(cx, "ticket.date")))
                    .children(beside),
            )
            .children(below)
            .children(
                self.mistake(cx)
                    .map(|key| notice(Level::Warning, tr(cx, key), cx)),
            )
            .when(choice.weather == Some(Weather::Live), |this| {
                this.child(faint(tr(cx, "weather.live.about"), cx))
            })
            .child(begins(
                &self.temperature,
                "temperature",
                Icon::Sun,
                tr(cx, "ticket.temperature"),
            ))
            .children(realism)
            .child(switch(
                "on-foot",
                tr(cx, "ticket.on_foot"),
                choice.on_foot,
                move |on, _, cx| {
                    of_foot.update(cx, |desk, cx| {
                        desk.choice.on_foot = on;
                        cx.notify();
                    });
                },
                cx,
            ))
            .children(safe)
            .child(
                div().flex().child(
                    button(
                        "more",
                        Kind::Quiet,
                        Some(if self.more { Icon::Up } else { Icon::Down }),
                        more,
                        cx,
                    )
                    // its icon stands under the edge of the fields
                    .px(u(6.0))
                    .ml(u(-6.0))
                    .on_click(cx.listener(|ticket, _, _, cx| {
                        ticket.more = !ticket.more;
                        cx.notify();
                    })),
                ),
            )
            .when(self.more, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(u(8.0))
                        .child(
                            button(
                                "preview",
                                Kind::Plain,
                                Some(Icon::Document),
                                tr(cx, "ticket.preview"),
                                cx,
                            )
                            .disabled(!has)
                            .on_click(cx.listener(|ticket, _, _, cx| ticket.preview(cx))),
                        )
                        .when(classic, |this| {
                            this.child(
                                button(
                                    "classic",
                                    Kind::Plain,
                                    Some(Icon::Outside),
                                    tr(cx, "ticket.classic"),
                                    cx,
                                )
                                .disabled(!has || self.desk.read(cx).is_playing())
                                .on_click(cx.listener(|ticket, _, _, cx| ticket.go_classic(cx))),
                            )
                            .child(faint(tr(cx, "ticket.classic.about"), cx))
                        }),
                )
            })
    }
}

impl Render for Ticket {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let p = palette(cx);
        let wide = room(window, cx) >= WIDE;
        let desk = self.desk.read(cx);
        let can_play = desk.state.ready().is_none_or(|state| state.can_play);
        let ready =
            desk.choice.scenery.is_some() && can_play && !desk.is_playing() && self.mistake(cx).is_none();
        let go = large("go", tr(cx, "ticket.go"), cx)
            .disabled(!ready)
            .on_click(cx.listener(|ticket, _, _, cx| ticket.go(cx)));
        let missing = (!can_play).then(|| notice(Level::Warning, tr(cx, "home.no_program"), cx));
        // a ticket is torn off along a dashed line
        let tear = || {
            div()
                .flex_none()
                .h(u(1.0))
                .border_t_1()
                .border_dashed()
                .border_color(ink(p.edge))
        };
        if wide {
            let form = self.form(true, window, cx);
            return card(cx)
                .size_full()
                .child(div().flex().flex_none().p(u(14.0)).child(self.head(2, cx)))
                .child(tear())
                .child(scroll("ticket", &self.scroll.clone(), form.py(u(6.0)).pl(u(9.0))))
                .child(tear())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(u(10.0))
                        .p(u(14.0))
                        .children(missing)
                        .child(go.w_full()),
                );
        }
        let words = tr(
            cx,
            if self.open {
                "ticket.fewer"
            } else {
                "ticket.options"
            },
        );
        let options = button(
            "options",
            Kind::Plain,
            Some(if self.open { Icon::Down } else { Icon::Up }),
            words,
            cx,
        )
        .on_click(cx.listener(|ticket, _, _, cx| {
            ticket.open = !ticket.open;
            cx.notify();
        }));
        let form = self.open.then(|| self.form(false, window, cx));
        card(cx)
            .max_h_full()
            .when_some(form, |this, form| {
                this.child(scroll("ticket", &self.scroll.clone(), form.py(u(6.0)).pl(u(9.0))).h(u(230.0)))
                    .child(tear())
            })
            .children(missing.map(|missing| missing.px(u(14.0)).pt(u(8.0))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(u(8.0))
                    .p(u(12.0))
                    .child(self.head(1, cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(u(10.0))
                            .child(options)
                            .child(go),
                    ),
            )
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
