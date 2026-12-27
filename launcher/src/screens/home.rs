// SPDX-License-Identifier: MPL-2.0
//! The first page: the drive one most likely came for, with its picture and its train, and below it what leaves next and what was saved.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, ScrollHandle, SharedString, Subscription, Window, div, px};
use rsz_launcher_core::play::Session;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::text::Level;

use crate::desk::{Desk, News, Screen};
use crate::format;
use crate::load::Load;
use crate::logic::home::{DEPARTURES, Next, entry_of, next};
use crate::logic::saves;
use crate::screens::saves::Saves;
use crate::shell::BAR;
use crate::stage::likeness::HEIGHT;
use crate::stage::photograph::Place;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::duty::{departure, facts};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::states::{bar, failed, notice};
use crate::ui::{Kind, any, button, heading, main_button, ring, room, scroll, text};

/// The rail lies so high over the foot of its part.
const RAIL: f32 = 16.0;

/// The first page.
pub struct Home {
    desk: Entity<Desk>,
    saves: Entity<Saves>,
    scroll: ScrollHandle,
    /// What the stage shows.
    shown: Option<Next>,
    _watching: Vec<Subscription>,
}

/// How the height of the page is shared out, in lengths of [`u`].
struct Layout {
    /// The part with the picture and the words on it.
    picture: f32,
    /// The part with the train; nothing in a low window.
    train: f32,
    /// What is below.
    lists: f32,
}

/// How long a metre of the train is: in a large window the train is larger as well.
fn metre(width: f32) -> f32 {
    (width / 98.0).clamp(11.0, 21.0)
}

fn layout((width, height): (f32, f32)) -> Layout {
    let lists = (height * 0.36).clamp(150.0, 340.0);
    let train = if height >= 600.0 {
        metre(width) * HEIGHT + RAIL + 4.0
    } else {
        0.0
    };
    Layout {
        picture: (height - BAR - lists - train).max(150.0),
        train,
        lists,
    }
}

/// Where the picture of this page is, in a window of this size.
pub fn picture(size: (f32, f32)) -> Place {
    let layout = layout(size);
    Place {
        left: 0.0,
        foot: BAR + layout.picture + layout.train * 0.7,
    }
}

impl Home {
    /// Shows what is known, and the rest when it comes.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saves = cx.new(|cx| Saves::new(desk.clone(), window, cx));
        let watching = vec![
            cx.observe(&desk, |home, _, cx| {
                home.set_the_stage(false, cx);
                cx.notify();
            }),
            cx.subscribe(&desk, |home, _, news, cx| match news {
                News::BoardChanged | News::Went(Screen::Home) => home.set_the_stage(true, cx),
                _ => {}
            }),
        ];
        let mut home = Self {
            desk,
            saves,
            scroll: ScrollHandle::new(),
            shown: None,
            _watching: watching,
        };
        home.set_the_stage(true, cx);
        home
    }

    fn next(&self, cx: &Context<Self>) -> Option<Next> {
        let desk = self.desk.read(cx);
        next(
            &desk.saves,
            &desk.memory,
            desk.board.ready().map(|board| &**board),
            format::time_of_day(),
        )
    }

    /// Shows the train of the drive this page offers, if it is another one or if `anew`.
    fn set_the_stage(&mut self, anew: bool, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        if desk.screen != Screen::Home || desk.is_playing() {
            return;
        }
        let next = self.next(cx);
        if !anew && next == self.shown {
            return;
        }
        let desk = self.desk.read(cx);
        let (stage, width, board) = (desk.stage.clone(), desk.width, desk.board.ready().cloned());
        let entry = next
            .as_ref()
            .zip(board.as_ref())
            .and_then(|(next, board)| entry_of(next, board, &desk.memory))
            .cloned();
        self.shown = next;
        if let Some(entry) = entry {
            stage.show(entry.sight(), width, cx);
        }
    }

    fn go(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.next(cx) else {
            return;
        };
        self.desk.update(cx, |desk, cx| match next {
            Next::Saved(save) => desk.go_on(save.id, cx),
            Next::Again(last) => {
                let mut start = last.start;
                start.safe_mode = desk.choice.safe_mode;
                desk.play(start, last.scenery, last.train, cx);
            }
            Next::Duty(place) => {
                desk.take_duty(place, cx);
                let titles = desk.choice.titles(look(cx).language);
                if let Some(start) = desk.choice.start(Session::Alone) {
                    desk.play(start, titles.0, titles.1, cx);
                }
            }
        });
    }

    /// Takes a departure to the page where a drive is chosen.
    fn take(&mut self, place: usize, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            desk.take_duty(place, cx);
            desk.go(Screen::Drive, cx);
        });
    }

    /// The words on the picture: when, what, with what, and the button.
    fn words(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let language = look(cx).language;
        let p = palette(cx);
        let next = self.next(cx);
        let desk = self.desk.read(cx);
        let state = desk.state.ready();
        if state.is_some_and(|state| state.game.is_none()) {
            let choose = button("find-game", Kind::Go, None, tr(cx, "nogame.find"), cx).on_click(
                cx.listener(|home, _, _, cx| home.desk.update(cx, |desk, cx| desk.go(Screen::Settings, cx))),
            );
            return any(self
                .column(tr(cx, "nogame.title"), tr(cx, "nogame.about"), None, window, cx)
                .child(div().pt(u(18.0)).flex().child(choose)));
        }
        let Some(next) = next else {
            // the first moments of all: the library is being read, or there is nothing to drive
            return match (&desk.library, &desk.board) {
                (Load::Failed(message), _) | (_, Load::Failed(message)) => {
                    let again = button("again", Kind::Go, None, tr(cx, "again"), cx).on_click(cx.listener(
                        |home, _, _, cx| home.desk.update(cx, |desk, cx| desk.read_library(true, cx)),
                    ));
                    any(failed(message, Some(again), cx))
                }
                (Load::Waiting, _) | (_, Load::Waiting) => any(div().w(u(420.0)).max_w_full().child(bar(
                    tr(cx, "library.reading"),
                    desk.reading.as_ref(),
                    cx,
                ))),
                _ => any(self.column(tr(cx, "home.empty"), tr(cx, "home.empty.about"), None, window, cx)),
            };
        };
        let entry = desk
            .board
            .ready()
            .and_then(|board| entry_of(&next, board, &desk.memory));
        let (today, yesterday) = (tr(cx, "today"), tr(cx, "yesterday"));
        let day = |at: u64| format::day(at, format::now(), language, &today, &yesterday);
        let (over, title, about, go): (SharedString, String, String, _) = match &next {
            Next::Saved(save) => {
                let title = saves::name(save).or_else(|| entry.map(|entry| entry.title.clone()));
                let mut about: Vec<String> = Vec::new();
                about.extend(entry.map(|entry| facts(entry, cx)));
                about.extend(
                    save.header
                        .time
                        .map(|time| trf(cx, "home.saved.time", &[("time", &time.to_string())]).to_string()),
                );
                (
                    trf(cx, "home.saved", &[("day", &day(save.header.saved))]),
                    title.unwrap_or_else(|| saves::scenery(save)),
                    about.join(" · "),
                    tr(cx, "home.saved.go"),
                )
            }
            Next::Again(last) => (
                trf(cx, "home.last", &[("day", &day(last.at))]),
                entry.map_or_else(|| last.scenery.clone(), |entry| entry.title.clone()),
                entry.map_or_else(|| last.train.clone(), |entry| facts(entry, cx)),
                tr(cx, "home.last.go"),
            ),
            Next::Duty(_) => (
                entry.and_then(|entry| entry.time()).map_or_else(
                    || tr(cx, "home.next"),
                    |time| trf(cx, "home.next.at", &[("time", &time)]),
                ),
                entry.map(|entry| entry.title.clone()).unwrap_or_default(),
                entry.map(|entry| facts(entry, cx)).unwrap_or_default(),
                tr(cx, "home.next.go"),
            ),
        };
        let clear = state.is_some_and(|state| state.can_play) && !desk.is_playing();
        let go = main_button("go", go, clear, window, cx).on_click(cx.listener(|home, _, _, cx| home.go(cx)));
        let other = button("other-drive", Kind::Quiet, None, tr(cx, "home.other"), cx).on_click(
            cx.listener(|home, _, _, cx| home.desk.update(cx, |desk, cx| desk.go(Screen::Drive, cx))),
        );
        let warnings = self.warnings(cx);
        any(self
            .column(title.into(), about.into(), Some(over), window, cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(12.0))
                    .pt(u(20.0))
                    .child(go)
                    .child(other)
                    .children(warnings.map(|warning| warning.text_color(ink(p.ink)))),
            ))
    }

    /// The words of a duty below each other: when, the board, one sentence.
    fn column(
        &self,
        title: SharedString,
        about: SharedString,
        over: Option<SharedString>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette(cx);
        let small = room(window, cx) < 900.0 || crate::ui::height(window, cx) < 600.0;
        div()
            .flex()
            .flex_col()
            .max_w(u(940.0))
            .children(over.map(|over| div().lead().pb(u(6.0)).child(text(over))))
            .child(
                div()
                    .id("duty")
                    .role(gpui_kit::Role::Heading)
                    .aria_level(1)
                    .aria_label(title.clone())
                    .when(small, |this| this.title())
                    .when(!small, |this| this.board())
                    .line_clamp(2)
                    .child(crate::ui::silent(title)),
            )
            .when(!about.is_empty(), |this| {
                this.child(div().lead().pt(u(8.0)).text_color(ink(p.soft)).child(text(about)))
            })
    }

    /// What went wrong the last time or will keep the next drive from starting, in one line.
    fn warnings(&self, cx: &Context<Self>) -> Option<Div> {
        let desk = self.desk.read(cx);
        let state = desk.state.ready()?;
        let key = if !state.can_play {
            "home.no_program"
        } else if state.crash.is_some() {
            "home.crash"
        } else if desk.choice.safe_mode != SafeMode::Off {
            "home.safe"
        } else {
            return None;
        };
        let help = button("to-help", Kind::Quiet, None, tr(cx, "home.to_help"), cx).on_click(
            cx.listener(|home, _, _, cx| home.desk.update(cx, |desk, cx| desk.go(Screen::Help, cx))),
        );
        Some(
            div()
                .flex()
                .items_center()
                .gap(u(8.0))
                .max_w(u(560.0))
                .child(notice(Level::Warning, tr(cx, key), cx))
                .child(help),
        )
    }

    /// The next departures, in two columns where nothing stands beside them.
    fn departures(&self, alone: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let columns = if alone && room(window, cx) >= 900.0 { 2 } else { 1 };
        let p = palette(cx);
        let board = self.desk.read(cx).board.ready().cloned();
        let list = div().flex().flex_col().flex_1().min_w(u(320.0));
        let Some(board) = board.filter(|board| !board.entries.is_empty()) else {
            return list;
        };
        let here = appeared("departures", MOVE, window, cx);
        let rows = board
            .next(format::time_of_day(), DEPARTURES)
            .into_iter()
            .filter_map(|place| {
                let entry = board.entries.get(place)?;
                let said = format!(
                    "{}, {}, {}",
                    entry.time().unwrap_or_default(),
                    entry.title,
                    facts(entry, cx)
                );
                Some(
                    Button::new(("departure", place))
                        .accessibility_label(said)
                        .w_full()
                        .justify_start()
                        .rounded(u(6.0))
                        .cursor_pointer()
                        .hover(move |style| style.bg(ink(p.hover)))
                        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                        .on_click(cx.listener(move |home, _, _, cx| home.take(place, cx)))
                        .child(departure(entry, false, cx).flex_1().min_w_0()),
                )
            });
        let mut rows: Vec<_> = rows.collect();
        // down the first column and then down the second, as on every board
        let second = rows.split_off(rows.len().div_ceil(columns));
        let column = |rows: Vec<Button>| div().flex().flex_col().flex_1().min_w_0().children(rows);
        list.opacity(here)
            .child(heading(tr(cx, "home.board")).px(u(12.0)).pb(u(6.0)))
            .child(
                div()
                    .flex()
                    .gap(u(40.0))
                    .child(column(rows))
                    .when(columns > 1, |this| this.child(column(second))),
            )
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = crate::ui::height(window, cx);
        let width = room(window, cx);
        let layout = layout((width, height));
        let scale = look(cx).scale;
        let convoy = self.desk.read(cx).stage.convoy.clone();
        let stand = (layout.train > 0.0).then(|| {
            let metre = metre(width) * scale;
            convoy.read(cx).place(metre, px(64.0 * scale), px(RAIL * scale))
        });
        let has_saves = !self.desk.read(cx).saves.is_empty();
        let departures = self.departures(!has_saves, window, cx);
        let lists = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(u(40.0))
            .pt(u(14.0))
            .pb(u(20.0))
            .child(departures)
            .when(has_saves, |this| {
                this.child(div().flex_1().min_w(u(320.0)).child(self.saves.clone()))
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .flex_none()
                    .h(u(layout.picture))
                    .px(u(40.0))
                    .pb(u(10.0))
                    .child(self.words(window, cx)),
            )
            .children(stand.map(|stand| div().flex_none().h(u(layout.train)).w_full().child(stand)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(u(layout.lists.min(120.0)))
                    .px(u(23.0))
                    .child(scroll("home", &self.scroll.clone(), lists)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_fits_into_every_window() {
        for height in [460.0, 600.0, 800.0, 1080.0, 2160.0] {
            let layout = layout((1280.0, height));
            let all = BAR + layout.picture + layout.train + layout.lists;
            assert!((all - height).abs() < 40.0, "{height}: {all}");
            assert!(picture((1280.0, height)).foot < height - 100.0);
        }
    }
}
