// SPDX-License-Identifier: MPL-2.0
//! The whole window: the picture, the bar with the places, the place one is at, the train on its rail, and what lies over all of it.

mod bar;
mod notes;
pub mod under_way;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, ExternalPaths, FocusHandle, KeyDownEvent, Role, Subscription, Window, div};

use crate::desk::{Desk, Game, News, Screen};
use crate::load::Load;
use crate::screens::addons::Addons;
use crate::screens::drive::{self, Drive};
use crate::screens::first::{self, First};
use crate::screens::help::Help;
use crate::screens::home::{self, Home};
use crate::screens::learn::{self, Learn};
use crate::screens::log::{self, Log};
use crate::screens::settings::SettingsScreen;
use crate::screens::together::{self, Together};
use crate::screens::train::Train;
use crate::stage::photograph::Place;
use crate::text::tr;
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{Mark, PAGE, appeared};
use crate::ui::states::{failed, waiting};
use crate::ui::{Kind, button, height, room};
use crate::updates::Work;

pub use bar::BAR;

/// The places which were visited. Each is made when it is gone to for the first time, and keeps what was done there.
#[derive(Default)]
struct Places {
    home: Option<Entity<Home>>,
    drive: Option<Entity<Drive>>,
    together: Option<Entity<Together>>,
    train: Option<Entity<Train>>,
    addons: Option<Entity<Addons>>,
    learn: Option<Entity<Learn>>,
    log: Option<Entity<Log>>,
    settings: Option<Entity<SettingsScreen>>,
    help: Option<Entity<Help>>,
    first: Option<Entity<First>>,
}

/// The whole window.
pub struct Shell {
    desk: Entity<Desk>,
    places: Places,
    focus: FocusHandle,
    /// The mark under the name of the place.
    mark: Mark<Screen>,
    /// The place before this one, and this one.
    shown: (Screen, Screen),
    /// Whether the game loads, runs or neither, as the train on the rail was told.
    doing: Option<std::mem::Discriminant<Game>>,
    _watching: Vec<Subscription>,
}

macro_rules! place {
    ($shell:ident, $field:ident, $of:ty, $window:ident, $cx:ident) => {{
        let desk = $shell.desk.clone();
        $shell
            .places
            .$field
            .get_or_insert_with(|| $cx.new(|cx| <$of>::new(desk, $window, cx)))
            .clone()
    }};
}

impl Shell {
    /// The window over a desk.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe_in(&desk, window, Self::hear),
            cx.observe_window_appearance(window, |shell, window, cx| {
                let system = window.appearance();
                shell
                    .desk
                    .update(cx, |desk, cx| desk.system_appearance(system, cx));
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            desk,
            places: Places::default(),
            focus,
            mark: Mark::default(),
            shown: (Screen::Home, Screen::Home),
            doing: None,
            _watching: watching,
        }
    }

    fn hear(&mut self, _: &Entity<Desk>, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            // the questions of the first start come first; the file can be dropped again
            News::Dropped(_) if self.desk.read(cx).is_first_start() => {}
            News::Dropped(paths) => {
                let addons = place!(self, addons, Addons, window, cx);
                addons.update(cx, |addons, cx| addons.take(paths, cx));
                self.desk.update(cx, |desk, cx| desk.go(Screen::Addons, cx));
            }
            News::Invited(invitation) => {
                let together = place!(self, together, Together, window, cx);
                together.update(cx, |together, cx| together.invited(invitation, window, cx));
            }
            // whoever goes somewhere begins at its top with the keyboard
            News::Went(_) => self.focus.focus(window, cx),
            News::Remove => {
                let settings = place!(self, settings, SettingsScreen, window, cx);
                self.desk.update(cx, |desk, cx| desk.go(Screen::Settings, cx));
                settings.update(cx, |settings, cx| settings.remove(window, cx));
            }
            News::ContentChanged | News::BoardChanged | News::SettingsChanged | News::DriveEnded => {}
        }
    }

    fn keys(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let to = if stroke.key == "f1" {
            Some(Screen::Help)
        } else if stroke.modifiers.control && !stroke.modifiers.alt && !stroke.modifiers.shift {
            let place = stroke
                .key
                .parse::<usize>()
                .ok()
                .and_then(|number| number.checked_sub(1));
            place.and_then(|place| Screen::ALL.get(place)).copied()
        } else {
            None
        };
        let may_go = |desk: &Desk| !desk.is_first_start() && !desk.updates.is_installing();
        if let Some(to) = to.filter(|_| may_go(self.desk.read(cx))) {
            cx.stop_propagation();
            self.desk.update(cx, |desk, cx| desk.go(to, cx));
        }
    }

    fn place(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        match self.desk.read(cx).screen {
            Screen::Home => place!(self, home, Home, window, cx).into_any_element(),
            Screen::Drive => place!(self, drive, Drive, window, cx).into_any_element(),
            Screen::Together => place!(self, together, Together, window, cx).into_any_element(),
            Screen::Train => place!(self, train, Train, window, cx).into_any_element(),
            Screen::Addons => place!(self, addons, Addons, window, cx).into_any_element(),
            Screen::Learn => place!(self, learn, Learn, window, cx).into_any_element(),
            Screen::Log => place!(self, log, Log, window, cx).into_any_element(),
            Screen::Settings => place!(self, settings, SettingsScreen, window, cx).into_any_element(),
            Screen::Help => place!(self, help, Help, window, cx).into_any_element(),
        }
    }

    /// The picture goes where the page has room for it, and the train goes with the game.
    fn set_the_stage(&mut self, window: &Window, cx: &mut Context<Self>) {
        let look = look(cx);
        let size = (room(window, cx), height(window, cx));
        let (screen, first, stage, doing) = {
            let desk = self.desk.read(cx);
            let doing = std::mem::discriminant(&desk.game);
            (desk.screen, desk.is_first_start(), desk.stage.clone(), doing)
        };
        let place = match screen {
            _ if first => first::picture(size),
            Screen::Home => home::picture(size),
            Screen::Drive => drive::picture(size),
            Screen::Together => together::picture(size),
            Screen::Learn => learn::picture(size),
            Screen::Log => log::picture(size),
            // the other pages have the plain ground: the picture is drawn up out of the window
            _ => Place::default(),
        };
        stage.photograph.update(cx, |photograph, _| photograph.put(place));
        let air = stage.photograph.read(cx).air();
        let width = f32::from(window.viewport_size().width) * window.scale_factor();
        self.desk.update(cx, |desk, cx| {
            desk.width = width;
            if desk.stage.photograph.read(cx).air() != look.air {
                desk.breathe(air, cx);
            }
        });
        if self.doing != Some(doing) {
            let before = self.doing.replace(doing);
            let convoy = stage.convoy;
            match &self.desk.read(cx).game {
                Game::Starting(_) => convoy.update(cx, |convoy, cx| convoy.travel(true, cx)),
                Game::Running { .. } => convoy.update(cx, |convoy, cx| convoy.leave(cx)),
                Game::None if before.is_some() => convoy.update(cx, |convoy, cx| convoy.come_back(cx)),
                Game::None => {}
            }
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(gpui_kit::px(16.0 * look(cx).scale));
        self.set_the_stage(window, cx);
        let p = palette(cx);
        let desk = self.desk.read(cx);
        let (first, screen, stage) = (desk.is_first_start(), desk.screen, desk.stage.clone());
        let problem = match &desk.state {
            Load::Failed(message) => Some(message.clone()),
            _ => None,
        };
        // Together tells of the open drive itself
        let told = screen == Screen::Together
            && matches!(
                &desk.game,
                Game::Running {
                    invitation: Some(_),
                    ..
                }
            );
        let under_way = desk.is_playing() && screen != Screen::Drive && !told;
        let installing = match &desk.updates.work {
            Work::Installing(progress) => Some(progress.clone()),
            _ => None,
        };
        let is_free = installing.is_none();
        let content = if let Some(progress) = installing {
            // the files of the program change places: nothing can be begun meanwhile
            let words = tr(cx, "updates.installing");
            let page = div().flex().size_full().items_center().justify_center();
            page.child(waiting(words, progress.as_ref(), cx).flex_none().w(u(468.0)))
                .into_any_element()
        } else if let Some(message) = &problem {
            let again = button("again", Kind::Go, None, tr(cx, "again"), cx).on_click(
                cx.listener(|shell, _, _, cx| shell.desk.update(cx, |desk, cx| desk.ask_state(cx))),
            );
            div()
                .flex()
                .size_full()
                .child(failed(message, Some(again), cx))
                .into_any_element()
        } else if first {
            place!(self, first, First, window, cx).into_any_element()
        } else {
            self.places.first = None;
            self.place(window, cx)
        };
        // a page comes from the side of its name in the bar
        let number = |of: Screen| {
            Screen::ALL
                .iter()
                .position(|other| *other == of)
                .unwrap_or_default()
        };
        if self.shown.1 != screen {
            self.shown = (self.shown.1, screen);
        }
        let from = if number(self.shown.1) >= number(self.shown.0) {
            8.0
        } else {
            -8.0
        };
        let here = appeared(("page", number(screen)), PAGE, window, cx);
        let away = if cx.reduce_motion() {
            0.0
        } else {
            from * (1.0 - here)
        };
        div()
            .id("window")
            .group("window")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(ink(p.ground))
            .text_color(ink(p.ink))
            .prose()
            .on_key_down(cx.listener(Self::keys))
            .on_drop(cx.listener(|shell, paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                shell.desk.update(cx, |_, cx| cx.emit(News::Dropped(paths)));
            }))
            .child(stage.photograph)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(bar::bar(
                        &self.desk,
                        !first && is_free && problem.is_none(),
                        &self.mark,
                        window,
                        cx,
                    ))
                    .child(
                        div()
                            .id("place")
                            .role(Role::Main)
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .left(u(away))
                            .opacity(here)
                            .child(content),
                    )
                    .when(under_way, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .px(u(24.0))
                                .py(u(10.0))
                                .bg(ink(p.raised))
                                .child(under_way::under_way(&self.desk, cx)),
                        )
                    }),
            )
            .child(stage.convoy)
            .child(notes::landing(cx))
            .child(notes::notes(&self.desk, window, cx))
            .children(crate::screens::dialog::dialog(&self.desk, window, cx))
    }
}
