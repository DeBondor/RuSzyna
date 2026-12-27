// SPDX-License-Identifier: MPL-2.0
//! The first start: a few stops on a rail, from the game which is here already to the first drive. The picture fills the window and
//! changes with the stop, the words lie on it at the left.

mod stops;

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, Entity, FocusHandle, ScrollHandle, SharedString, Subscription, Window, div, px,
};
use rsz_launcher_core::find::Found;
use rsz_launcher_core::launcher::{HardwareView, Request, Response};
use rsz_launcher_core::library::{Photo, Subject, photo_for};
use rsz_launcher_core::play::Session;
use rsz_launcher_core::settings::Experience;
use rsz_launcher_core::text::Language;

use crate::answer;
use crate::ask::ask;
use crate::desk::{Desk, News, Screen};
use crate::load::Load;
use crate::logic::first::{Answers, Stop, Way, choice, coming, first_duty, going, has_come};
use crate::screens::settings::{choose_game, take_game};
use crate::stage::photograph::Place;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{Along, Mark, Shape};
use crate::ui::over::shade;
use crate::ui::page::{RAIL, shares};
use crate::ui::{Kind, any, button, height, main_button, ring, room, scroll, silent};

/// The left edge of the words.
const EDGE: f32 = 56.0;
/// With less height than this the train has no room.
const LOW: f32 = 620.0;

/// Going from one stop to another: what is left behind goes, and the new one comes.
struct Going {
    from: Stop,
    forward: bool,
    /// Where the words of the old one were when it began.
    way: Way,
    began: Instant,
}

/// The first start.
pub struct First {
    desk: Entity<Desk>,
    answers: Answers,
    games: Load<Vec<Found>>,
    hardware: Load<Box<HardwareView>>,
    /// The duty of the board for the first drive.
    duty: Option<usize>,
    going: Option<Going>,
    /// Goes up with every stop, so that its words are new ones.
    turn: usize,
    /// The pictures which were shown, each for its stop.
    pictures: Vec<(Stop, Photo)>,
    /// The end was sent, and the window waits for the new state.
    leaving: bool,
    mark: Mark<Stop>,
    scroll: ScrollHandle,
    /// Where the keyboard goes at a new stop: to what is most likely done there.
    likely: FocusHandle,
    arrives: bool,
    _watching: Vec<Subscription>,
}

/// Where the picture is while the launcher is seen for the first time: the whole window has it.
pub fn picture((_, height): (f32, f32)) -> Place {
    Place {
        left: 0.0,
        foot: height,
    }
}

impl First {
    /// Begins with what takes a while.
    pub fn new(desk: Entity<Desk>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |first, _, news, cx| match news {
                News::BoardChanged => first.look_at_the_board(cx),
                // another game was shown: its pictures needn't wait until all of it is read
                News::ContentChanged => first.ask_photos(cx),
                _ => {}
            }),
        ];
        let system = rsz_launcher_core::system::language();
        let mut first = Self {
            answers: Answers::new(system.as_deref(), look(cx).language),
            desk,
            games: Load::Waiting,
            hardware: Load::Waiting,
            duty: None,
            going: None,
            turn: 0,
            pictures: Vec::new(),
            leaving: false,
            mark: Mark::default(),
            scroll: ScrollHandle::new(),
            likely: cx.focus_handle(),
            arrives: true,
            _watching: watching,
        };
        first.look_for_games(cx);
        first.ask_photos(cx);
        ask(
            &first.desk.read(cx).backend(),
            Request::Hardware {},
            cx,
            |first, result, cx| {
                first.hardware = answer!(result, Response::Hardware(hardware) => hardware).into();
                cx.notify();
            },
        );
        first.look_at_the_board(cx);
        first
    }

    fn has_game(&self, cx: &Context<Self>) -> bool {
        let state = self.desk.read(cx).state.ready();
        state.is_some_and(|state| state.game.is_some())
    }

    fn look_for_games(&mut self, cx: &mut Context<Self>) {
        self.games = Load::Waiting;
        ask(
            &self.desk.read(cx).backend(),
            Request::FindGames {},
            cx,
            |first, result, cx| {
                first.games = answer!(result, Response::Games(games) => games).into();
                // one which can be used is taken at once: there is nothing to choose
                let games = first.games.ready();
                let usable = games.and_then(|games| games.iter().find(|game| game.check.is_usable()));
                if let (false, Some(game)) = (first.has_game(cx), usable) {
                    let root = game.root.clone();
                    first.desk.update(cx, |desk, cx| take_game(desk, root, cx));
                }
                cx.notify();
            },
        );
    }

    /// Asks for the pictures as soon as there is a game, without waiting until its sceneries are read.
    fn ask_photos(&mut self, cx: &mut Context<Self>) {
        if !self.has_game(cx) {
            return;
        }
        ask(
            &self.desk.read(cx).backend(),
            Request::Photos {},
            cx,
            |first, result, cx| {
                if let Ok(photos) = answer!(result, Response::Photos(photos) => photos) {
                    first
                        .desk
                        .update(cx, |desk, _| desk.stage.photos = Arc::new(photos));
                    first.show_picture(cx);
                }
            },
        );
    }

    fn look_at_the_board(&mut self, cx: &mut Context<Self>) {
        let language = look(cx).language;
        let board = self.desk.read(cx).board.ready().cloned();
        self.duty = board.and_then(|board| first_duty(&board, language));
        if self.answers.stop == Stop::Departure {
            self.bring_the_train(cx);
        } else {
            // the first page may have been there for a moment, with a train of its own
            let convoy = self.desk.read(cx).stage.convoy.clone();
            convoy.update(cx, |convoy, cx| convoy.bring(Vec::new(), cx));
        }
        self.show_picture(cx);
        cx.notify();
    }

    /// The train of the first drive rolls in, and is chosen: the button begins this drive.
    fn bring_the_train(&mut self, cx: &mut Context<Self>) {
        if let Some(place) = self.duty {
            self.desk.update(cx, |desk, cx| {
                desk.take_duty(place, cx);
                desk.stage
                    .convoy
                    .clone()
                    .update(cx, |convoy, cx| convoy.come_back(cx));
            });
        }
    }

    /// Shows the picture of the stop. Each has its own, and keeps it when one comes back.
    fn show_picture(&mut self, cx: &mut Context<Self>) {
        let stop = self.answers.stop;
        let desk = self.desk.read(cx);
        let (stage, width) = (desk.stage.clone(), desk.width);
        if stop == Stop::Departure && self.duty.is_some() {
            // that of its train came with it
            return;
        }
        let known = self
            .pictures
            .iter()
            .find(|(of, _)| *of == stop)
            .map(|(_, photo)| photo.clone());
        let photo = known.or_else(|| {
            let used = |photo: &Photo| self.pictures.iter().any(|(_, other)| other.path == photo.path);
            // people on the first ones and goods on the others, under wires and without: all there is to drive
            let subject = |seed: u64| Subject {
                people: stop != Stop::Graphics,
                goods: stop == Stop::Graphics,
                wires: stop != Stop::Experience,
                seed: seed + stop as u64 * 7,
                ..Subject::default()
            };
            let any = (0..32).filter_map(|seed| photo_for(&stage.photos, subject(seed)));
            any.into_iter().find(|photo| !used(photo)).cloned()
        });
        if let Some(photo) = photo {
            stage
                .photograph
                .update(cx, |photograph, cx| photograph.show(&photo, width, cx));
            if !self.pictures.iter().any(|(of, _)| *of == stop) {
                self.pictures.push((stop, photo));
            }
        }
    }

    /// Speaks the other language at once; the settings hear of it at the end.
    fn speak(&mut self, language: Language, cx: &mut Context<Self>) {
        self.answers.language = choice(language);
        let request = Request::ChangeSetting {
            id: "general.language".to_owned(),
            value: if language == Language::Polish {
                "pl".into()
            } else {
                "en".into()
            },
        };
        ask(&self.desk.read(cx).backend(), request, cx, |first, result, cx| {
            first.desk.update(cx, |desk, cx| {
                if let Ok(Response::Settings(settings)) = result {
                    desk.take_settings(Load::Ready(settings), cx);
                }
                desk.ask_state(cx);
            });
        });
        cx.notify();
    }

    fn go(&mut self, stop: Option<Stop>, cx: &mut Context<Self>) {
        let Some(stop) = stop.filter(|stop| *stop != self.answers.stop && !self.leaving) else {
            return;
        };
        let now = cx.background_executor().now();
        let from = self.answers.stop;
        let way = self.way(now, cx);
        self.going = Some(Going {
            from,
            forward: stop > from,
            way,
            began: now,
        });
        self.turn += 1;
        self.arrives = true;
        self.answers.stop = stop;
        self.scroll.set_offset(gpui_kit::Point::default());
        if stop == Stop::Departure {
            self.bring_the_train(cx);
        } else if from == Stop::Departure {
            let convoy = self.desk.read(cx).stage.convoy.clone();
            convoy.update(cx, |convoy, cx| convoy.leave(cx));
        }
        self.show_picture(cx);
        cx.notify();
    }

    /// Where the words of the stop are now.
    fn way(&self, now: Instant, cx: &Context<Self>) -> Way {
        let there = Way {
            aside: 0.0,
            seen: 1.0,
        };
        let way = self.going.as_ref().map_or(there, |going| {
            coming(
                now.saturating_duration_since(going.began).as_secs_f32(),
                going.forward,
            )
        });
        if cx.reduce_motion() {
            Way { aside: 0.0, ..way }
        } else {
            way
        }
    }

    /// Ends the first start: with the first drive, or at a place of the launcher.
    fn leave(&mut self, to: Option<Screen>, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        let request = Request::Begin {
            language: self.answers.language,
            experience: self.answers.experience.unwrap_or(Experience::FirstTime),
        };
        let backend = self.desk.read(cx).backend();
        ask(&backend, request, cx, move |first, result, cx| {
            match answer!(result, Response::State(state) => *state) {
                Ok(state) => first.after_begin(state, to, cx),
                Err(message) => {
                    first.leaving = false;
                    first.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx));
                }
            }
            cx.notify();
        });
        cx.notify();
    }

    /// The answers are written. A quality of the player's own goes over the suggested one, and then it begins.
    fn after_begin(
        &mut self,
        state: rsz_launcher_core::launcher::State,
        to: Option<Screen>,
        cx: &mut Context<Self>,
    ) {
        // the desk does the rest, as this view goes away with the first start
        let quality = self
            .answers
            .quality
            .and_then(|quality| serde_json::to_value(quality).ok());
        self.desk.update(cx, |desk, cx| {
            let finish = move |desk: &mut Desk, cx: &mut Context<Desk>| {
                desk.go(to.unwrap_or(Screen::Home), cx);
                desk.take_state(Load::Ready(state), cx);
                desk.ask_settings(cx);
                if to.is_none() {
                    let titles = desk.choice.titles(look(cx).language);
                    if let Some(start) = desk.choice.start(Session::Alone) {
                        desk.play(start, titles.0, titles.1, cx);
                    }
                }
            };
            let Some(value) = quality else {
                finish(desk, cx);
                return;
            };
            let id = "graphics.quality".to_owned();
            let request = Request::ChangeSetting { id, value };
            ask(&desk.backend(), request, cx, move |desk, result, cx| {
                if let Err(message) = answer!(result, Response::Settings(settings) => settings) {
                    desk.tell_failure(&message, cx);
                }
                finish(desk, cx);
            });
        });
    }

    /// The names of the stops under the rail, with the mark which goes from one to the other, and the other language.
    fn line(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let shape = Shape {
            colour: ink(p.ink),
            round: px(1.5),
            line: None,
        };
        let stops = self.answers.way().iter().enumerate().map(|(place, stop)| {
            let (stop, on) = (*stop, *stop == self.answers.stop);
            let name = tr(cx, stop.name());
            let free = self.answers.can_go_to(stop) && !on;
            let label = if on {
                trf(cx, "first.here", &[("name", &name)])
            } else {
                name.clone()
            };
            gpui_kit::base::Button::new(("stop", place))
                .accessibility_label(label)
                .disabled(!free)
                .relative()
                .h(u(40.0))
                .rounded(u(6.0))
                .control()
                .text_color(ink(if on { p.ink } else { p.soft }))
                .when(on, |this| this.strong())
                .when(free, |this| {
                    this.cursor_pointer()
                        .hover(move |style| style.text_color(ink(p.ink)))
                })
                .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                .on_click(cx.listener(move |first, _, _, cx| first.go(Some(stop), cx)))
                // right under the rail
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(u(3.0))
                        .child(self.mark.place(stop)),
                )
                .child(silent(name))
        });
        let stops: Vec<_> = stops.collect();
        let (other, name) = match look(cx).language {
            Language::Polish => (Language::English, "English"),
            Language::English => (Language::Polish, "Polski"),
        };
        let speak = (!self.answers.asks_language).then(|| {
            button("other-language", Kind::Quiet, None, name, cx)
                .on_click(cx.listener(move |first, _, _, cx| first.speak(other, cx)))
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(u(48.0))
            .pl(u(EDGE))
            .pr(u(EDGE - 10.0))
            .child(
                div()
                    .relative()
                    .flex()
                    .gap(u(36.0))
                    .child(self.mark.show(Some(self.answers.stop), Along::Row, shape))
                    .children(stops),
            )
            .children(speak)
    }

    /// The main button, which stays where it is from stop to stop, and the quieter ways beside it.
    fn deeds(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let last = self.answers.stop == Stop::Departure;
        let has_game = self.has_game(cx);
        let desk = self.desk.read(cx);
        let can_play = desk.state.ready().is_some_and(|state| state.can_play);
        // without the game everything else can wait, and yet one may go on
        let without = self.answers.stop == Stop::Game && !has_game && !self.games.is_waiting();
        let main = if without {
            main_button("point", tr(cx, "nogame.find"), true, window, cx)
                .on_click(cx.listener(|first, _, _, cx| choose_game(&first.desk, cx)))
        } else if last && has_game {
            let ready = self.duty.is_some() && can_play && !self.leaving;
            main_button("set-off", tr(cx, "home.next.go"), ready, window, cx)
                .on_click(cx.listener(|first, _, _, cx| first.leave(None, cx)))
        } else if last {
            main_button(
                "look-round",
                tr(cx, "first.look_round"),
                !self.leaving,
                window,
                cx,
            )
            .on_click(cx.listener(|first, _, _, cx| first.leave(Some(Screen::Home), cx)))
        } else {
            let words = tr(cx, "first.next");
            // what is looked for in a moment is waited for
            let looks = self.answers.stop == Stop::Game && self.games.is_waiting() && !has_game;
            let clear = self.answers.can_go_on() && !looks;
            main_button("go-on", words, clear, window, cx)
                .on_click(cx.listener(|first, _, _, cx| first.go(first.answers.next(), cx)))
        };
        // an answer goes on by itself: until there is one, a button for it would only be in the way
        let answers = !self.answers.can_go_on();
        let main = (!answers).then(|| main.track_focus(&self.likely));
        let other = (last && has_game).then(|| {
            button("other-duty", Kind::Quiet, None, tr(cx, "first.other_duty"), cx)
                .disabled(self.leaving)
                .on_click(cx.listener(|first, _, _, cx| first.leave(Some(Screen::Drive), cx)))
        });
        let past = without.then(|| {
            button("go-on", Kind::Quiet, None, tr(cx, "first.game.without"), cx)
                .on_click(cx.listener(|first, _, _, cx| first.go(first.answers.next(), cx)))
        });
        let back = self.answers.back().map(|stop| {
            button("go-back", Kind::Quiet, None, tr(cx, "first.back"), cx)
                .disabled(self.leaving)
                .on_click(cx.listener(move |first, _, _, cx| first.go(Some(stop), cx)))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(12.0))
            .h(u(68.0))
            .px(u(if answers { EDGE - 10.0 } else { EDGE }))
            .children(main)
            .children(other)
            .children(past)
            .children(back)
    }

    fn words(&self, stop: Stop, window: &mut Window, cx: &mut Context<Self>) -> Div {
        match stop {
            Stop::Language => self.language(window, cx),
            Stop::Game => self.game(window, cx),
            Stop::Experience => self.experience(window, cx),
            Stop::Graphics => self.graphics(window, cx),
            Stop::Departure => self.departure(window, cx),
        }
    }
}

/// The name of a stop on its picture, as large as there is room for, and one sentence below it.
fn title(words: SharedString, about: Option<SharedString>, window: &Window, cx: &Context<First>) -> Div {
    crate::ui::page::name_on_picture(words, about, window, cx)
}

impl Render for First {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        if std::mem::take(&mut self.arrives) {
            self.likely.focus(window, cx);
        }
        let now = cx.background_executor().now();
        let size = (room(window, cx), height(window, cx));
        let way = self.way(now, cx);
        let mut old = None;
        if let Some(gone) = &self.going {
            let seconds = now.saturating_duration_since(gone.began).as_secs_f32();
            old = going(seconds, gone.forward, gone.way)
                .filter(|_| !cx.reduce_motion())
                .map(|way| (gone.from, way));
            if has_come(seconds) {
                self.going = None;
            } else {
                window.request_animation_frame();
            }
        }
        let block = |id: (&'static str, usize), way: Way, words: gpui_kit::AnyElement| {
            div()
                .id(id)
                .absolute()
                .inset_0()
                .left(u(way.aside))
                .opacity(way.seen)
                .flex()
                .flex_col()
                .justify_end()
                .child(words)
        };
        let old = old.map(|(stop, way)| {
            let words = self.words(stop, window, cx).px(u(EDGE));
            block(("gone", self.turn), way, words.into_any_element())
        });
        let words = self.words(self.answers.stop, window, cx);
        // a list which is longer than the window is scrolled; its rows and the ring of the keyboard reach out to the left
        let words = div().flex().max_h_full().pl(u(EDGE - 21.0)).child(scroll(
            "question",
            &self.scroll.clone(),
            words.pl(u(16.0)),
        ));
        let new = block(("stop-words", self.turn), way, words.into_any_element());
        let scale = look(cx).scale;
        let shares = shares(size, size.1 >= LOW, 0.0);
        let convoy = self.desk.read(cx).stage.convoy.clone();
        let inset = px(EDGE * scale);
        // a low window has no room for the train, only for the rail
        let rail = if shares.train > 0.0 {
            any(convoy
                .read(cx)
                .place(shares.metre * scale, inset, px(6.0 * scale)))
        } else {
            any(div().w_full().h(px(2.0)).mt(u(4.0)).bg(ink(p.quiet)))
        };
        div()
            .id("first")
            .relative()
            .size_full()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .top_0()
                    .w(gpui_kit::relative(if size.0 >= 1000.0 { 0.86 } else { 1.0 }))
                    // from the sky down it gets darker slowly, as an evening does
                    .child(shade(ink(p.ground), 0.94, px(size.1 * scale * 0.42))),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .children(old)
                            .child(new),
                    )
                    .child(self.deeds(window, cx))
                    .child(
                        div()
                            .flex_none()
                            .w_full()
                            .h(u((shares.train - RAIL).max(0.0) + 12.0))
                            .child(rail),
                    )
                    .child(self.line(cx)),
            )
    }
}
