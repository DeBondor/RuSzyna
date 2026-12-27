// SPDX-License-Identifier: MPL-2.0
//! What goes wrong most, and what helps. Whatever can be done about it is done here, and only the rest leads to another page.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, SharedString, Window, div};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::Quality;
use rsz_launcher_core::text::Level;
use serde_json::Value as Json;

use super::Help;
use super::rows::{Line, Which};
use crate::answer;
use crate::ask::ask;
use crate::desk::{News, Screen};
use crate::load::Load;
use crate::screens::drive::{SAFE_MODES, safe_mode_name};
use crate::screens::settings::quality_name;
use crate::text::{tr, trf};
use crate::theme::{look, u};
use crate::ui::choice::select;
use crate::ui::letters::Letters as _;
use crate::ui::{Kind, any, button, heading, text, wrap};

/// Something which goes wrong often.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Trouble {
    /// The game doesn't get to its first picture.
    Start,
    /// It ends by itself.
    Ends,
    /// The picture stutters.
    Slow,
    /// Nothing is heard.
    Silent,
    /// Keys, a pad or a desk do nothing.
    Keys,
    /// Vehicles or pictures are missing.
    Missing,
    /// The way into the drive of somebody else is shut.
    Join,
}

/// All of them, the most frequent first.
const ALL: [Trouble; 7] = [
    Trouble::Start,
    Trouble::Slow,
    Trouble::Ends,
    Trouble::Silent,
    Trouble::Missing,
    Trouble::Keys,
    Trouble::Join,
];

impl Trouble {
    fn name(self) -> &'static str {
        match self {
            Self::Start => "help.start",
            Self::Ends => "help.ends",
            Self::Slow => "help.slow",
            Self::Silent => "help.silent",
            Self::Keys => "help.keys",
            Self::Missing => "help.missing",
            Self::Join => "help.join",
        }
    }
}

/// Text to read inside of a row.
pub(super) fn prose(words: impl Into<SharedString>) -> Div {
    div().prose().max_w(u(600.0)).child(text(words))
}

/// Why nothing is heard, if the settings tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Silence {
    /// The sound is switched off.
    Off,
    /// The volume of everything is at nothing.
    Down,
    /// It isn't the settings.
    Elsewhere,
}

fn silence(enabled: Option<&Json>, volume: Option<&Json>) -> Silence {
    if enabled.and_then(Json::as_bool) == Some(false) {
        Silence::Off
    } else if volume.and_then(Json::as_f64).is_some_and(|volume| volume <= 0.0) {
        Silence::Down
    } else {
        Silence::Elsewhere
    }
}

impl Help {
    /// What goes wrong most, each a row which opens.
    pub(super) fn troubles(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // whoever has chosen a safe start sees that it is on
        let safe = self.desk.read(cx).choice.safe_mode != SafeMode::Off;
        let rows: Vec<_> = ALL
            .into_iter()
            .map(|trouble| {
                let line = Line {
                    which: Which::Trouble(trouble),
                    id: ("trouble", trouble as usize).into(),
                    sign: None,
                    name: tr(cx, trouble.name()),
                    about: None,
                };
                let more = self.advice(trouble, cx);
                self.opening(line, safe && trouble == Trouble::Start, Some(more), window, cx)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .child(heading(tr(cx, "help.troubles")).pb(u(8.0)))
            .children(rows)
    }

    fn advice(&self, trouble: Trouble, cx: &mut Context<Self>) -> AnyElement {
        let part = div().flex().flex_col().items_start().gap(u(12.0));
        any(match trouble {
            Trouble::Start => part
                .child(prose(tr(cx, "help.start.do")))
                .child(self.safe_start(cx)),
            Trouble::Ends => part.child(prose(tr(cx, "help.ends.do"))).child(self.logs(cx)),
            Trouble::Slow => self.slow(part, cx),
            Trouble::Silent => self.silent(part, cx),
            Trouble::Keys => part.child(prose(tr(cx, "help.keys.do"))).child(Self::way(
                "to-keys",
                Screen::Settings,
                "help.to_settings",
                cx,
            )),
            Trouble::Missing => part.child(prose(tr(cx, "help.missing.do"))).child(Self::way(
                "to-addons",
                Screen::Addons,
                "help.to_addons",
                cx,
            )),
            Trouble::Join => part.child(prose(tr(cx, "help.join.do"))).child(Self::way(
                "to-together",
                Screen::Together,
                "help.to_together",
                cx,
            )),
        })
    }

    fn way(
        id: &'static str,
        to: Screen,
        name: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::base::Button {
        button(id, Kind::Plain, None, tr(cx, name), cx)
            .on_click(cx.listener(move |help, _, _, cx| help.desk.update(cx, |desk, cx| desk.go(to, cx))))
    }

    fn safe_start(&self, cx: &mut Context<Self>) -> Div {
        let of = self.desk.clone();
        let mode = self.desk.read(cx).choice.safe_mode;
        let about = match mode {
            SafeMode::Off => "safe.off.about",
            SafeMode::Low => "safe.low.about",
            SafeMode::Lowest => "safe.lowest.about",
            SafeMode::WithoutAddons => "safe.without_addons.about",
        };
        let modes = SAFE_MODES.into_iter();
        let modes = modes.map(|mode| (mode, tr(cx, safe_mode_name(mode)))).collect();
        let pick = move |mode: &SafeMode, _: &mut Window, cx: &mut gpui_kit::App| {
            of.update(cx, |desk, cx| {
                desk.choice.safe_mode = *mode;
                cx.notify();
            });
        };
        wrap(16.0)
            .child(
                div()
                    .w(u(232.0))
                    .child(select("safe-mode", tr(cx, "help.safe"), modes, &mode, pick, cx)),
            )
            .child(prose(tr(cx, about)).max_w(u(340.0)))
    }

    fn logs(&self, cx: &mut Context<Self>) -> Div {
        let state = self.desk.read(cx).state.ready();
        let classic = state
            .and_then(|state| state.game.as_ref())
            .is_some_and(|game| game.found.check.has_program);
        wrap(8.0)
            .child(
                button("log", Kind::Plain, None, tr(cx, "help.log"), cx)
                    .on_click(cx.listener(|help, _, _, cx| help.last_log(false, cx))),
            )
            .when(classic, |this| {
                this.child(
                    button("classic-log", Kind::Quiet, None, tr(cx, "help.log.classic"), cx)
                        .on_click(cx.listener(|help, _, _, cx| help.last_log(true, cx))),
                )
            })
    }

    /// The quality which suits this computer, taken here and now unless it is already chosen.
    fn slow(&self, part: Div, cx: &mut Context<Self>) -> Div {
        let settings = Self::way("to-picture", Screen::Settings, "help.to_settings", cx);
        let Load::Ready(view) = &self.hardware else {
            return part.child(prose(tr(cx, "help.slow.do"))).child(settings);
        };
        let suggested = view.suggested;
        let now = self.desk.read(cx).setting("graphics.quality").cloned();
        // a better picture than now is no help against stuttering
        if !is_too_much(now.as_ref(), suggested) {
            return part.child(prose(tr(cx, "help.slow.fits"))).child(settings);
        }
        let name = tr(cx, quality_name(suggested));
        let reason = view.reason.text(look(cx).language).to_owned();
        let words = trf(
            cx,
            "settings.suggested",
            &[("quality", &name), ("reason", &reason)],
        );
        let take = button(
            "take-quality",
            Kind::Plain,
            None,
            tr(cx, "settings.take_suggested"),
            cx,
        )
        .on_click(cx.listener(|help, _, _, cx| help.change(Request::SuggestSettings {}, cx)));
        part.child(prose(words)).child(take)
    }

    fn silent(&self, part: Div, cx: &mut Context<Self>) -> Div {
        let desk = self.desk.read(cx);
        let why = silence(desk.setting("sound.enabled"), desk.setting("sound.master"));
        let (words, deed) = match why {
            Silence::Off => ("help.silent.off", Some(("help.silent.on", "sound.enabled"))),
            Silence::Down => ("help.silent.down", Some(("help.silent.up", "sound.master"))),
            Silence::Elsewhere => ("help.silent.do", None),
        };
        let part = part.child(prose(tr(cx, words)));
        match deed {
            Some((name, id)) => part.child(
                button("make-heard", Kind::Plain, None, tr(cx, name), cx).on_click(cx.listener(
                    move |help, _, _, cx| {
                        // what is usual can be heard
                        let request = Request::ResetSetting {
                            id: Some(id.to_owned()),
                        };
                        help.change(request, cx);
                    },
                )),
            ),
            None => part.child(Self::way("to-sound", Screen::Settings, "help.to_settings", cx)),
        }
    }

    /// Changes a setting from here.
    fn change(&mut self, request: Request, cx: &mut Context<Self>) {
        let backend = self.desk.read(cx).backend();
        ask(&backend, request, cx, |help, result, cx| {
            help.desk.update(
                cx,
                |desk, cx| match answer!(result, Response::Settings(view) => view) {
                    Ok(view) => {
                        desk.take_settings(Load::Ready(view), cx);
                        cx.emit(News::SettingsChanged);
                        desk.tell(Level::Note, tr(cx, "help.changed"), cx);
                    }
                    Err(message) => desk.tell_failure(&message, cx),
                },
            );
        });
    }
}

/// Whether the chosen quality asks more of the computer than what suits it.
fn is_too_much(now: Option<&Json>, suggested: Quality) -> bool {
    let now = now.and_then(|now| serde_json::from_value::<Quality>(now.clone()).ok());
    now.is_some_and(|now| now > suggested)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_tell_why_nothing_is_heard() {
        let (on, off) = (Json::from(true), Json::from(false));
        let (full, none) = (Json::from(1.0), Json::from(0.0));
        assert_eq!(silence(Some(&off), Some(&full)), Silence::Off);
        assert_eq!(silence(Some(&off), Some(&none)), Silence::Off);
        assert_eq!(silence(Some(&on), Some(&none)), Silence::Down);
        assert_eq!(silence(Some(&on), Some(&full)), Silence::Elsewhere);
        assert_eq!(silence(None, None), Silence::Elsewhere);
    }

    #[test]
    fn only_a_lower_quality_is_offered_against_stuttering() {
        let high = Json::from("high");
        assert!(is_too_much(Some(&high), Quality::Medium));
        assert!(!is_too_much(Some(&high), Quality::High));
        assert!(!is_too_much(Some(&high), Quality::Ultra));
        assert!(!is_too_much(Some(&Json::from("none of them")), Quality::Low));
        assert!(!is_too_much(None, Quality::Low));
    }

    #[test]
    fn every_trouble_is_in_the_list_once() {
        for trouble in ALL {
            assert_eq!(ALL.iter().filter(|other| **other == trouble).count(), 1);
        }
    }
}
