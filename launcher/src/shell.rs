// SPDX-License-Identifier: MPL-2.0
//! The whole window: the line with the places on the left, the place one is at, what runs, and what lies over it.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, Entity, ExternalPaths, FocusHandle, FontWeight, KeyDownEvent, Role, ScrollHandle,
    Subscription, Window, div, img,
};
use rsz_launcher_core::text::Level;

use crate::assets::{Icon, LOGO, MONO, SANS};
use crate::desk::{Desk, Game, News, Screen};
use crate::load::Load;
use crate::screens::addons::Addons;
use crate::screens::drive::Drive;
use crate::screens::first::First;
use crate::screens::help::Help;
use crate::screens::home::Home;
use crate::screens::learn::Learn;
use crate::screens::log::Log;
use crate::screens::settings::SettingsScreen;
use crate::screens::together::Together;
use crate::screens::train::Train;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u, veil};
use crate::ui::states::{bar, failed, level};
use crate::ui::{Kind, NARROW, button, icon, icon_button, reveal, ring, room, silent, text, tip_view};

/// The icon and the key of the name of a place.
fn sign(screen: Screen) -> (Icon, &'static str) {
    match screen {
        Screen::Home => (Icon::Home, "nav.home"),
        Screen::Drive => (Icon::Drive, "nav.drive"),
        Screen::Together => (Icon::Together, "nav.together"),
        Screen::Train => (Icon::Train, "nav.train"),
        Screen::Addons => (Icon::Addons, "nav.addons"),
        Screen::Learn => (Icon::Learn, "nav.learn"),
        Screen::Log => (Icon::Log, "nav.log"),
        Screen::Settings => (Icon::Settings, "nav.settings"),
        Screen::Help => (Icon::Help, "nav.help"),
    }
}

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
    stops: ScrollHandle,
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
            stops: ScrollHandle::new(),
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
            News::ContentChanged | News::SettingsChanged | News::DriveEnded => {}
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
        if let Some(to) = to.filter(|_| !self.desk.read(cx).is_first_start()) {
            cx.stop_propagation();
            self.desk.update(cx, |desk, cx| desk.go(to, cx));
        }
    }

    fn stop(&self, screen: Screen, place: usize, wide: bool, cx: &App) -> Button {
        let p = palette(cx);
        let desk = self.desk.read(cx);
        let on = desk.screen == screen;
        let (picture, key) = sign(screen);
        let name = tr(cx, key);
        let last = place + 1 == Screen::ALL.len();
        let rail = || div().absolute().left(u(19.0)).w(u(3.0)).bg(ink(p.on_sign_faint));
        let disc = if on {
            div()
                .size(u(20.0))
                .left(u(10.5))
                .border_4()
                .border_color(ink(p.accent))
                .bg(ink(p.sign))
        } else {
            div().size(u(12.0)).left(u(14.5)).bg(ink(p.on_sign))
        };
        let height = 46.0;
        let tip = name.clone();
        let go = self.desk.clone();
        Button::new(("place", place))
            .accessibility_label(name.clone())
            .aria_selected(on)
            .aria_keyshortcuts(format!("Control+{}", place + 1))
            .relative()
            .w_full()
            .justify_start()
            .min_h(u(height))
            .pl(u(46.0))
            .pr(u(8.0))
            .gap(u(10.0))
            .rounded(u(3.0))
            .cursor_pointer()
            .text_size(u(17.0))
            .line_height(u(22.0))
            .text_color(ink(if on { p.on_sign } else { p.on_sign_faint }))
            .when(on, |this| {
                this.font_weight(FontWeight::BOLD).bg(ink(p.sign_raised))
            })
            .hover(move |style| style.bg(ink(p.sign_raised)).text_color(ink(p.on_sign)))
            .focus_visible(move |style| ring(style, ink(p.accent), ink(p.sign)))
            .on_click(move |_, _, cx| go.update(cx, |desk, cx| desk.go(screen, cx)))
            // the line goes from stop to stop, and ends at the last one
            .child(
                rail()
                    .top(u(if place == 0 { height / 2.0 } else { 0.0 }))
                    .h(u(if place == 0 || last { height / 2.0 } else { height })),
            )
            .child(disc.absolute().rounded_full().top(u(if on {
                (height - 20.0) / 2.0
            } else {
                (height - 12.0) / 2.0
            })))
            .when(wide, |this| this.child(silent(name)))
            .when(!wide, |this| {
                this.pl(u(44.0))
                    .pr(u(6.0))
                    .tooltip(move |_, cx| tip_view(tip.clone(), cx))
                    .child(icon(picture, 22.0).text_color(ink(if on { p.on_sign } else { p.on_sign_faint })))
            })
    }

    fn line(&self, wide: bool, cx: &App) -> impl IntoElement + use<> {
        let p = palette(cx);
        let stops: Vec<_> = Screen::ALL
            .into_iter()
            .enumerate()
            .map(|(place, screen)| self.stop(screen, place, wide, cx))
            .collect();
        let version = self
            .desk
            .read(cx)
            .state
            .ready()
            .map(|state| state.version.clone());
        div()
            .id("line")
            .role(Role::Navigation)
            .aria_label(tr(cx, "nav.label"))
            // a group comes after what stands in none: Tab begins with the place itself, and then comes to this line
            .tab_group()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(u(if wide { 206.0 } else { 106.0 }))
            .p(u(6.0))
            .child(
                // an enamel sign with a thin line inside its edge
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .rounded(u(8.0))
                    .bg(ink(p.sign))
                    .p(u(4.0))
                    .child(
                        reveal(div(), &self.stops)
                            .id("stops")
                            .overflow_y_scroll()
                            .track_scroll(&self.stops)
                            .flex()
                            .flex_col()
                            .size_full()
                            .rounded(u(5.0))
                            .border_1()
                            .border_color(veil(p.on_sign, 0.55))
                            .p(u(5.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(u(10.0))
                                    .px(u(3.0))
                                    .pt(u(5.0))
                                    .pb(u(12.0))
                                    .child(img(LOGO).size(u(36.0)).flex_none())
                                    .when(wide, |this| {
                                        this.child(
                                            div()
                                                .text_size(u(23.0))
                                                .line_height(u(28.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(ink(p.on_sign))
                                                .child(text(tr(cx, "app.name"))),
                                        )
                                    }),
                            )
                            .child(div().flex().flex_none().flex_col().children(stops))
                            .child(div().flex_1())
                            .when(wide, |this| {
                                this.children(version.map(|version| {
                                    div()
                                        .flex_none()
                                        .px(u(8.0))
                                        .pt(u(8.0))
                                        .text_size(u(12.5))
                                        .line_height(u(17.0))
                                        .text_color(ink(p.on_sign_faint))
                                        .child(text(trf(cx, "app.version", &[("version", &version)])))
                                }))
                            }),
                    ),
            )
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

    /// What is under way, below every place.
    fn under_way(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = palette(cx);
        let strip = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(16.0))
                .mx(u(18.0))
                .mb(u(12.0))
                .px(u(16.0))
                .py(u(10.0))
                .rounded(u(3.0))
                .border_1()
                .border_color(ink(p.edge))
                .bg(ink(p.card))
        };
        match &self.desk.read(cx).game {
            Game::None => None,
            Game::Starting(progress) => Some(strip().child(div().flex_1().child(bar(
                tr(cx, "game.starting"),
                progress.as_ref(),
                cx,
            )))),
            Game::Running { invitation, .. } => {
                let code = invitation
                    .as_ref()
                    .map(|found| found.code.clone().unwrap_or_else(|| found.link.clone()));
                let link = invitation.as_ref().map(|found| found.link.clone());
                let words = if code.is_some() {
                    "game.open"
                } else {
                    "game.running"
                };
                Some(
                    strip()
                        .child(div().flex_none().size(u(12.0)).rounded_full().bg(ink(p.clear)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_height(u(21.0))
                                .child(text(tr(cx, words))),
                        )
                        .children(code.map(|code| {
                            div()
                                .max_w(u(320.0))
                                .truncate()
                                .font_family(MONO)
                                .text_size(u(20.0))
                                .line_height(u(26.0))
                                .child(text(code))
                        }))
                        .children(link.map(|link| {
                            button(
                                "copy-link",
                                Kind::Plain,
                                Some(Icon::Copy),
                                tr(cx, "game.copy"),
                                cx,
                            )
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                shell.desk.update(cx, |desk, cx| desk.copy(&link, cx));
                            }))
                        })),
                )
            }
        }
    }

    fn toasts(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let toasts: Vec<_> = self.desk.read(cx).toasts.clone();
        div()
            .id("notes")
            .role(Role::Status)
            .absolute()
            .bottom(u(16.0))
            .right(u(18.0))
            .w(u(400.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .children(toasts.into_iter().map(|toast| {
                let (sign, colour, name) = level(toast.level, cx);
                let id = toast.id;
                div()
                    .id(("note", id))
                    .occlude()
                    .when(toast.level == Level::Fault, |this| this.role(Role::Alert))
                    .flex()
                    .items_start()
                    .gap(u(10.0))
                    .p(u(12.0))
                    .rounded(u(3.0))
                    .border_1()
                    .border_l_4()
                    .border_color(ink(colour))
                    .bg(ink(p.card))
                    .shadow_lg()
                    .child(
                        div()
                            .id("level")
                            .role(Role::Image)
                            .aria_label(name)
                            .flex_none()
                            .pt(u(2.0))
                            .child(icon(sign, 18.0).text_color(ink(colour))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(u(15.0))
                            .line_height(u(20.0))
                            .child(text(toast.text)),
                    )
                    .child(
                        icon_button("put-away", Icon::Close, tr(cx, "close"), cx)
                            .size(u(24.0))
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                shell.desk.update(cx, |desk, cx| desk.put_away(id, cx))
                            })),
                    )
            }))
    }

    /// What is seen while files are held over the window.
    fn landing(cx: &App) -> Div {
        let p = palette(cx);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .opacity(0.0)
            .group_drag_over::<ExternalPaths>("window", |style| style.opacity(1.0))
            .bg(veil(p.paper, 0.88))
            .child(
                div().p(u(5.0)).rounded(u(10.0)).bg(ink(p.sign)).child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(u(12.0))
                        .px(u(56.0))
                        .py(u(36.0))
                        .rounded(u(7.0))
                        .border_2()
                        .border_color(ink(p.accent))
                        .text_color(ink(p.on_sign))
                        .child(icon(Icon::Addons, 48.0).text_color(ink(p.accent)))
                        .child(
                            div()
                                .text_size(u(26.0))
                                .line_height(u(32.0))
                                .font_weight(FontWeight::BOLD)
                                .child(silent(tr(cx, "drop.here"))),
                        )
                        .child(
                            div()
                                .text_size(u(16.0))
                                .line_height(u(22.0))
                                .child(silent(tr(cx, "drop.about"))),
                        ),
                ),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(cx);
        let p = look.palette;
        window.set_rem_size(gpui_kit::px(16.0 * look.scale));
        let wide = room(window, cx) >= NARROW;
        let desk = self.desk.read(cx);
        let first = desk.is_first_start();
        let problem = match &desk.state {
            Load::Failed(message) => Some(message.clone()),
            _ => None,
        };
        let content = if let Some(message) = problem {
            let again = button("again", Kind::Go, Some(Icon::Reload), tr(cx, "again"), cx).on_click(
                cx.listener(|shell, _, _, cx| shell.desk.update(cx, |desk, cx| desk.ask_state(cx))),
            );
            div().flex().size_full().child(failed(&message, Some(again), cx))
        } else if first {
            div().size_full().child(place!(self, first, First, window, cx))
        } else {
            self.places.first = None;
            let place = self.place(window, cx);
            div().flex().size_full().child(self.line(wide, cx)).child(
                div()
                    .id("place")
                    .role(Role::Main)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(div().flex_1().min_h_0().child(place))
                    .children(self.under_way(cx)),
            )
        };
        div()
            .id("window")
            .group("window")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(ink(p.paper))
            .text_color(ink(p.ink))
            .font_family(SANS)
            .text_size(u(15.0))
            .line_height(u(21.0))
            .on_key_down(cx.listener(Self::keys))
            .on_drop(cx.listener(|shell, paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                shell.desk.update(cx, |_, cx| cx.emit(News::Dropped(paths)));
            }))
            .child(content)
            .child(Self::landing(cx))
            .child(self.toasts(cx))
            .children(crate::screens::dialog::dialog(&self.desk, window, cx))
    }
}
