// SPDX-License-Identifier: MPL-2.0
//! What is said and asked at each stop of the first start.

use gpui_kit::Role;
use gpui_kit::base::Button;
use rsz_launcher_core::find::Source;
use rsz_launcher_core::settings::Quality;
use rsz_launcher_core::text::Level;

use super::*;
use crate::logic::first::{Health, health, opening};
use crate::logic::prose::paragraphs;
use crate::text::trn;
use crate::ui::choice::{answer, segments};
use crate::ui::states::{bar, notice, notices};
use crate::ui::{faint, text, wrap};
use crate::{format, ui};

/// The words are never wider than this.
const WIDEST: f32 = 640.0;

/// The key of where a game was found.
fn source_name(source: Source) -> &'static str {
    match source {
        Source::Steam => "source.steam",
        Source::Epic => "source.epic",
        Source::Gog => "source.gog",
        Source::Folder => "source.folder",
        Source::Chosen => "source.chosen",
    }
}

/// The short name of a quality, to choose it among the others.
fn quality_name(quality: Quality) -> &'static str {
    match quality {
        Quality::Low => "first.quality.low",
        Quality::Medium => "first.quality.medium",
        Quality::High => "first.quality.high",
        Quality::Ultra => "first.quality.ultra",
    }
}

/// An answer as large as a heading, with a sentence below it. One press says it and goes on.
fn large(
    id: (&'static str, usize),
    name: SharedString,
    about: Option<SharedString>,
    chosen: bool,
    cx: &Context<First>,
) -> Button {
    let p = palette(cx);
    let label = match &about {
        Some(about) => format!("{name}. {about}").into(),
        None => name.clone(),
    };
    Button::new(id)
        .role(Role::RadioButton)
        .accessibility_label(label)
        .aria_toggled(if chosen {
            gpui_kit::Toggled::True
        } else {
            gpui_kit::Toggled::False
        })
        .w_full()
        .justify_start()
        // the words stand under the title, the ground reaches a little further
        .ml(u(-16.0))
        .px(u(16.0))
        .py(u(10.0))
        .rounded(u(6.0))
        .cursor_pointer()
        .when(chosen, |this| this.bg(ink(p.chosen)))
        .when(!chosen, |this| this.hover(move |style| style.bg(ink(p.hover))))
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .child(div().heading().child(silent(name)))
                .children(about.map(|about| div().prose().text_color(ink(p.soft)).child(silent(about)))),
        )
}

fn column() -> Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(u(20.0))
        .pt(u(24.0))
        .pb(u(16.0))
}

impl First {
    pub(super) fn language(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        // each language is written in itself, so that it is found by whoever speaks it
        let languages = [(Language::Polish, "Polski"), (Language::English, "English")];
        let rows = languages
            .into_iter()
            .enumerate()
            .map(|(place, (language, name))| {
                let on = self.answers.language == choice(language);
                large(("language", place), name.into(), None, on, cx).on_click(cx.listener(
                    move |first, _, _, cx| {
                        first.speak(language, cx);
                        first.go(first.answers.next(), cx);
                    },
                ))
            });
        let rows: Vec<_> = rows.collect();
        column()
            .child(title(tr(cx, "first.language.title"), None, window, cx))
            .child(div().flex().flex_col().w(u(320.0)).children(rows))
    }

    /// The game the launcher has, then those which were found.
    fn all_games(&self, cx: &Context<Self>) -> Vec<Found> {
        let state = self.desk.read(cx).state.ready();
        let own = state
            .and_then(|state| state.game.as_ref())
            .map(|game| game.found.clone());
        let mut games = self.games.ready().cloned().unwrap_or_default();
        // one the player has pointed at isn't among those which were found
        if let Some(own) = own.filter(|own| games.iter().all(|game| game.root != own.root)) {
            games.insert(0, own);
        }
        games
    }

    pub(super) fn game(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let state = self.desk.read(cx).state.ready();
        let chosen = state
            .and_then(|state| state.game.as_ref())
            .map(|game| game.found.clone());
        let games = self.all_games(cx);
        let Some(chosen) = chosen else {
            if self.games.is_waiting() {
                let looks = div()
                    .w(u(320.0))
                    .child(bar(tr(cx, "first.game.looking"), None, cx));
                return column()
                    .child(title(tr(cx, "first.game.title"), None, window, cx))
                    .child(looks);
            }
            return self.without_game(&games, window, cx);
        };
        let count = trn(cx, "count.sceneries", chosen.check.sceneries);
        let about = format!("{} · {count}", tr(cx, source_name(chosen.source)));
        let found =
            notices("findings", &chosen.check.findings, cx).filter(|_| health(&chosen) != Health::Good);
        let which = if games.len() > 1 {
            self.which_game(&games, &chosen, cx)
        } else {
            let folder = div().data().text_color(ink(palette(cx).soft));
            folder.child(text(chosen.root.display().to_string()))
        };
        let other = button("point", Kind::Quiet, None, tr(cx, "first.game.point"), cx)
            .on_click(cx.listener(|first, _, _, cx| choose_game(&first.desk, cx)));
        // beside the folder it is about, or with its words under those of a list
        let which = if games.len() > 1 {
            div()
                .flex()
                .flex_col()
                .items_start()
                .w_full()
                .gap(u(4.0))
                .child(which)
                .child(other.ml(u(-10.0)))
        } else {
            wrap(8.0).child(which).child(other)
        };
        column()
            .child(title(tr(cx, "first.game.found"), Some(about.into()), window, cx))
            .children(found.map(|found| found.max_w(u(WIDEST))))
            .child(which.max_w(u(WIDEST)))
            .child(
                div()
                    .prose()
                    .max_w(u(WIDEST))
                    .child(text(tr(cx, "first.game.about"))),
            )
    }

    /// Several were found: which of them it is to be.
    fn which_game(&self, games: &[Found], chosen: &Found, cx: &mut Context<Self>) -> Div {
        let rows = games.iter().enumerate().map(|(place, game)| {
            let count = trn(cx, "count.sceneries", game.check.sceneries);
            let source = tr(cx, source_name(game.source));
            let about = match health(game) {
                Health::Good => format!("{source} · {count}"),
                Health::Lacking => format!("{source} · {count} · {}", tr(cx, "first.game.lacking")),
                Health::Broken => format!("{source} · {}", tr(cx, "first.game.broken")),
            };
            let (root, on) = (game.root.clone(), game.root == chosen.root);
            answer(
                ("game", place),
                root.display().to_string().into(),
                about.into(),
                on,
                cx,
            )
            .on_click(cx.listener(move |first, _, _, cx| {
                let root = root.clone();
                first.desk.update(cx, |desk, cx| take_game(desk, root, cx));
            }))
        });
        let rows: Vec<_> = rows.collect();
        div().flex().flex_col().w_full().ml(u(-12.0)).children(rows)
    }

    /// None was found, or none which can be used.
    fn without_game(&self, games: &[Found], window: &Window, cx: &mut Context<Self>) -> Div {
        let failure = match &self.games {
            Load::Failed(message) => Some(message.text(look(cx).language).to_owned()),
            _ => None,
        };
        let broken = games.iter().enumerate().map(|(place, game)| {
            let words = format!("{}: {}", game.root.display(), tr(cx, "first.game.broken"));
            div()
                .id(("broken", place))
                .child(notice(Level::Warning, words, cx))
        });
        let broken: Vec<_> = broken.collect();
        let again = button("find-again", Kind::Quiet, None, tr(cx, "first.game.again"), cx)
            .on_click(cx.listener(|first, _, _, cx| first.look_for_games(cx)));
        column()
            .child(title(
                tr(cx, "first.game.title"),
                Some(tr(cx, "first.game.none")),
                window,
                cx,
            ))
            .children(failure.map(|words| notice(Level::Fault, words, cx).max_w(u(WIDEST))))
            .children(broken)
            .child(again.ml(u(-10.0)))
    }

    pub(super) fn experience(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let all = [
            (Experience::FirstTime, "first.new", "first.new.about"),
            (Experience::PlayedALittle, "first.little", "first.little.about"),
            (Experience::KnowMyWay, "first.much", "first.much.about"),
        ];
        let rows = all
            .into_iter()
            .enumerate()
            .map(|(place, (experience, name, about))| {
                let on = self.answers.experience == Some(experience);
                let row = large(("experience", place), tr(cx, name), Some(tr(cx, about)), on, cx)
                    .when(place == 0 && self.answers.experience.is_none(), |this| {
                        this.track_focus(&self.likely)
                    });
                row.on_click(cx.listener(move |first, _, _, cx| {
                    first.answers.experience = Some(experience);
                    first.go(first.answers.next(), cx);
                }))
            });
        let rows: Vec<_> = rows.collect();
        column()
            .child(title(tr(cx, "first.experience.title"), None, window, cx))
            .child(
                div()
                    .id("experiences")
                    .role(Role::RadioGroup)
                    .aria_label(tr(cx, "first.experience.title"))
                    .flex()
                    .flex_col()
                    .w(u(520.0))
                    .max_w_full()
                    .children(rows),
            )
    }

    pub(super) fn graphics(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let page = |about: Option<SharedString>, cx: &Context<Self>| {
            column().child(title(tr(cx, "first.graphics.title"), about, window, cx))
        };
        let view = match &self.hardware {
            Load::Waiting => {
                let looks = bar(tr(cx, "first.graphics.looking"), None, cx);
                return page(None, cx).child(div().w(u(320.0)).child(looks));
            }
            Load::Failed(message) => {
                let words = message.text(language).to_owned();
                return page(None, cx).child(notice(Level::Warning, words, cx).max_w(u(WIDEST)));
            }
            Load::Ready(view) => view,
        };
        let quality = self.answers.quality.unwrap_or(view.suggested);
        let suggested = view.suggested;
        let of = cx.entity();
        let all = [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra];
        let choose = segments(
            "quality",
            tr(cx, "first.graphics.title"),
            all.map(|quality| (quality, tr(cx, quality_name(quality)))),
            Some(quality),
            move |quality, _, cx| {
                of.update(cx, |first, cx| {
                    first.answers.quality = (quality != suggested).then_some(quality);
                    cx.notify();
                });
            },
            cx,
        );
        let reason = view.reason.text(language).to_owned();
        // mostly the reason names the card itself
        let cards = view.hardware.cards.iter().map(|card| card.name.trim());
        let cards = cards.filter(|name| !name.is_empty() && !reason.contains(name));
        let cards = cards.collect::<Vec<_>>().join(", ");
        page(Some(reason.into()), cx)
            .child(choose)
            .when(!cards.is_empty(), |this| this.child(faint(cards, cx)))
            .children(notices("hardware-notices", &view.notices, cx).map(|notices| notices.max_w(u(WIDEST))))
    }

    pub(super) fn departure(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let desk = self.desk.read(cx);
        if !self.has_game(cx) {
            return column().child(title(
                tr(cx, "first.departure.without"),
                Some(tr(cx, "first.departure.nothing")),
                window,
                cx,
            ));
        }
        let board = desk.board.ready();
        let Some(entry) = self.duty.and_then(|place| board?.entries.get(place)) else {
            let told = match &desk.board {
                Load::Waiting => {
                    div()
                        .w(u(320.0))
                        .child(bar(tr(cx, "library.reading"), desk.reading.as_ref(), cx))
                }
                Load::Failed(message) => notice(Level::Fault, message.text(language).to_owned(), cx),
                Load::Ready(_) => notice(Level::Note, tr(cx, "first.departure.none"), cx),
            };
            return column()
                .child(title(tr(cx, "first.departure.reading"), None, window, cx))
                .child(told.max_w(u(WIDEST)));
        };
        let mut facts: Vec<String> = [Some(tr(cx, "first.departure.first").to_string()), entry.time()]
            .into_iter()
            .flatten()
            .collect();
        facts.push(ui::duty::vehicles(entry, cx));
        if let Some(distance) = entry.duty.distance.filter(|distance| *distance >= 1.0) {
            facts.push(format::kilometres(distance.into(), language));
        }
        // the beginning is enough here: all of it stands on the page for choosing
        let told = paragraphs(entry.duty.about.text(language), &entry.title);
        let told = told
            .first()
            .map(|words| opening(words, if height(window, cx) >= LOW { 300 } else { 110 }));
        let told = told.map(|words| div().prose().max_w(u(WIDEST)).child(text(words)));
        let can_play = desk.state.ready().is_some_and(|state| state.can_play);
        column()
            .gap(u(12.0))
            .child(title(
                entry.title.clone().into(),
                Some(facts.join(" · ").into()),
                window,
                cx,
            ))
            .children(told)
            .when(!can_play, |this| {
                this.child(notice(Level::Warning, tr(cx, "home.no_program"), cx).max_w(u(WIDEST)))
            })
    }
}
