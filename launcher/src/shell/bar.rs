// SPDX-License-Identifier: MPL-2.0
//! The bar at the top: the places, and what every window has. It lies over the picture and has no ground of its own.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Role, Window, WindowControlArea, div, px, svg};

use crate::assets::{Icon, MARK};
use crate::desk::{Desk, Screen};
use crate::format::percent;
use crate::text::{tr, trf};
use crate::theme::{CLOSES, ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{Along, Mark, Shape};
use crate::ui::{Kind, button, icon_button, ring, room, silent, tinted, tip_view};
use crate::updates::Work;

/// How high the bar is.
pub const BAR: f32 = 48.0;
/// With less room the places on the right are icons.
const RIGHT_AS_ICONS: f32 = 1060.0;
/// With less room all of them are.
const ALL_AS_ICONS: f32 = 860.0;

/// The places which stand on the right, beside the controls of the window.
const RIGHT: [Screen; 3] = [Screen::Addons, Screen::Settings, Screen::Help];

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

fn tab(
    desk: &Entity<Desk>,
    screen: Screen,
    place: usize,
    as_icon: bool,
    mark: &Mark<Screen>,
    cx: &App,
) -> Button {
    let p = palette(cx);
    let on = desk.read(cx).screen == screen;
    let (picture, key) = sign(screen);
    let name = tr(cx, key);
    let (tip, go) = (name.clone(), desk.clone());
    Button::new(("place", place))
        .accessibility_label(name.clone())
        .aria_selected(on)
        .aria_keyshortcuts(format!("Control+{}", place + 1))
        // the bar behind it moves the window
        .occlude()
        .relative()
        .flex_none()
        .h(u(BAR))
        .px(u(if as_icon { 11.0 } else { 12.0 }))
        .rounded(u(6.0))
        .cursor_pointer()
        .control()
        .text_color(ink(if on { p.ink } else { p.soft }))
        .when(on, |this| this.strong())
        .hover(move |style| style.text_color(ink(p.ink)))
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .on_click(move |_, _, cx| go.update(cx, |desk, cx| desk.go(screen, cx)))
        .child(mark.place(screen))
        .when(!as_icon, |this| this.child(silent(name)))
        .when(as_icon, |this| {
            this.tooltip(move |_, cx| tip_view(tip.clone(), cx))
                .child(tinted(picture, 19.0))
        })
}

/// The newer version there is, and how far it is on its way.
fn newer(desk: &Entity<Desk>, as_icon: bool, cx: &App) -> Option<Button> {
    let of = desk.read(cx);
    let version = of.told_update()?.version.clone();
    let (words, busy) = match &of.updates.work {
        Work::Fetching(progress) => {
            let part = progress.as_ref().and_then(|progress| progress.part());
            let part = percent(part.unwrap_or_default().into(), look(cx).language);
            (
                trf(cx, "updates.fetching", &[("version", &version), ("part", &part)]),
                true,
            )
        }
        _ => (trf(cx, "updates.there", &[("version", &version)]), false),
    };
    let go = desk.clone();
    let made = if as_icon {
        icon_button("newer", Icon::Fetch, words, cx)
    } else {
        button("newer", Kind::Plain, Some(Icon::Fetch), words, cx)
    };
    // the bar behind it moves the window
    Some(
        made.occlude()
            .mx(u(8.0))
            .disabled(busy)
            .on_click(move |_, _, cx| go.update(cx, |desk, cx| desk.ask_for_update(cx))),
    )
}

/// A button which the system itself presses: it knows where the window can be laid beside others.
fn control(id: &'static str, sign: Icon, area: WindowControlArea, cx: &App) -> impl IntoElement + use<> {
    let p = palette(cx);
    let closes = area == WindowControlArea::Close;
    div()
        .id(id)
        .window_control_area(area)
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.0))
        .h(u(BAR))
        .text_color(ink(p.ink))
        .hover(move |style| {
            if closes {
                style.bg(ink(CLOSES)).text_color(gpui_kit::white())
            } else {
                style.bg(ink(p.hover))
            }
        })
        .child(tinted(sign, 16.0))
}

/// The whole bar. Before the first start is over it has no places.
pub fn bar(
    desk: &Entity<Desk>,
    with_places: bool,
    mark: &Mark<Screen>,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let p = palette(cx);
    let wide = room(window, cx);
    let own_controls = cfg!(target_os = "windows");
    let make = |screen: Screen, as_icon: bool| {
        let place = Screen::ALL
            .iter()
            .position(|other| *other == screen)
            .unwrap_or_default();
        tab(desk, screen, place, as_icon, mark, cx)
    };
    let left: Vec<_> = Screen::ALL
        .into_iter()
        .filter(|screen| with_places && !RIGHT.contains(screen))
        .map(|screen| make(screen, wide < ALL_AS_ICONS))
        .collect();
    let right: Vec<_> = RIGHT
        .into_iter()
        .filter(|_| with_places)
        .map(|screen| make(screen, wide < RIGHT_AS_ICONS))
        .collect();
    let shape = Shape {
        colour: ink(p.ink),
        round: px(0.0),
        line: Some(px(2.0)),
    };
    let chosen = with_places.then(|| desk.read(cx).screen);
    div()
        .id("bar")
        .role(Role::Navigation)
        .aria_label(tr(cx, "nav.label"))
        // a group comes after what stands in none: Tab begins with the place itself, and then comes to the bar
        .tab_group()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(u(BAR))
        .child(
            div()
                .absolute()
                .inset_0()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(mark.show(chosen, Along::Row, shape))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(9.0))
                // the lights of a Mac stand there
                .pl(u(if cfg!(target_os = "macos") { 84.0 } else { 16.0 }))
                .pr(u(20.0))
                .child(svg().path(MARK).size(u(22.0)).flex_none().text_color(ink(p.ink)))
                .when(wide >= ALL_AS_ICONS, |this| {
                    this.child(div().wordmark().child(silent(tr(cx, "app.name"))))
                }),
        )
        .children(left)
        .child(div().flex_1())
        .children(
            with_places
                .then(|| newer(desk, wide < RIGHT_AS_ICONS, cx))
                .flatten(),
        )
        .children(right)
        .when(own_controls, |this| {
            let whole = if window.is_maximized() {
                Icon::Restore
            } else {
                Icon::Maximise
            };
            this.child(div().w(u(8.0)))
                .child(control("minimise", Icon::Minimise, WindowControlArea::Min, cx))
                .child(control("maximise", whole, WindowControlArea::Max, cx))
                .child(control("close", Icon::Close, WindowControlArea::Close, cx))
        })
}
