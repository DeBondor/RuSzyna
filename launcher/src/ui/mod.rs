// SPDX-License-Identifier: MPL-2.0
//! The pieces every screen is put together from, in the look of the launcher. What they do comes from `gpui-base`, which has no
//! look of its own.

pub mod choice;
pub mod duty;
pub mod input;
pub mod key;
pub mod letters;
pub mod motion;
pub mod old;
pub mod over;
pub mod page;
pub mod rows;
pub mod signal;
pub mod states;
pub mod yard;

use std::panic::Location;
use std::rc::Rc;

use gpui_kit::base::{Button, Scrollbar, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, Div, ElementId, Hsla, ScrollHandle, SharedString, Stateful, StyleRefinement,
    Svg, Text, Window, div, point, px, svg,
};

use crate::assets::Icon;
use crate::theme::{Palette, ink, look, palette, u, veil};
use crate::ui::letters::Letters as _;

/// A text which screen readers find. Each place in the code makes a text of its own; where one place makes several, their
/// parents have ids.
#[track_caller]
pub fn text(text: impl Into<SharedString>) -> Text {
    let place = Location::caller();
    // the place in the code stays the same from picture to picture, so that a reader hears only what changed
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut take = |byte: u8| hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    place.file().bytes().for_each(&mut take);
    place.line().to_le_bytes().into_iter().for_each(&mut take);
    place.column().to_le_bytes().into_iter().for_each(&mut take);
    Text::new(ElementId::Integer(hash), text.into())
}

/// A text inside a control whose name says the same: read once is enough.
pub fn silent(text: impl Into<SharedString>) -> Text {
    Text::new_inaccessible(text.into())
}

/// An icon, which needs a colour of its own. One which has that of the words beside it is [`tinted`].
pub fn icon(icon: Icon, size: f32) -> Svg {
    svg().path(icon.path()).size(u(size)).flex_none()
}

/// An icon in the colour of the words around it, whatever that is just now: a button which can't be pressed is fainter.
pub fn tinted(icon: Icon, size: f32) -> Tinted {
    Tinted(icon, size)
}

/// What [`tinted`] makes.
#[derive(IntoElement)]
pub struct Tinted(Icon, f32);

impl RenderOnce for Tinted {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        icon(self.0, self.1).text_color(window.text_style().color)
    }
}

/// The frame around what has the keyboard: a gap, and then the colour, so that it shows on every ground.
pub fn ring(style: StyleRefinement, colour: Hsla, ground: Hsla) -> StyleRefinement {
    let line = |colour, spread: f32| BoxShadow {
        color: colour,
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(spread),
        inset: false,
    };
    // the first is painted first
    style.shadow(vec![line(colour, 4.0), line(ground, 2.0)])
}

/// What a button is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The one thing to do here. There is at most one on a screen.
    Go,
    /// One of several things to do.
    Plain,
    /// Something which matters less: words without a ground.
    Quiet,
    /// Something which takes away.
    Grave,
}

/// A button with a text. An icon stands before it only where it says something the word doesn't.
pub fn button(
    id: impl Into<ElementId>,
    kind: Kind,
    sign: Option<Icon>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let p = palette(cx);
    let label = label.into();
    let (ground, over, words) = match kind {
        Kind::Go => (ink(p.ink), ink(p.soft), ink(p.ground)),
        Kind::Plain => (ink(p.chosen), ink(p.line), ink(p.ink)),
        Kind::Quiet => (veil(p.hover, 0.0), ink(p.hover), ink(p.ink)),
        Kind::Grave => (ink(p.chosen), ink(p.line), ink(p.stop)),
    };
    let (off, off_words) = (ink(p.hover), ink(p.quiet));
    Button::new(id)
        .accessibility_label(label.clone())
        .flex_none()
        .gap(u(8.0))
        .min_h(u(36.0))
        .px(u(if kind == Kind::Quiet { 10.0 } else { 16.0 }))
        .py(u(6.0))
        .rounded(u(6.0))
        .bg(ground)
        .text_color(words)
        .control()
        .when(kind == Kind::Go, |this| this.strong())
        .cursor_pointer()
        .hover(move |style| style.bg(over))
        .active(move |style| style.opacity(0.8))
        .styles(|styles| styles.disabled(move |style| style.bg(off).text_color(off_words).cursor_default()))
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .children(sign.map(|sign| tinted(sign, 18.0)))
        .child(silent(label))
}

/// The one thing this place is about: round, and as large as nothing else, with the lamp of a signal in it. The lamp is clear when it can
/// be pressed.
pub fn main_button(
    id: &'static str,
    label: impl Into<SharedString>,
    clear: bool,
    window: &mut Window,
    cx: &mut App,
) -> Button {
    let p = palette(cx);
    let label = label.into();
    let light = motion::bulb((id, 1_usize), clear, window, cx);
    // the glass is dark on the bright button in the dark theme, and the other way round
    let glass = Palette::new(!look(cx).dark, look(cx).air);
    let over = ink(p.soft);
    Button::new(id)
        .accessibility_label(label.clone())
        .disabled(!clear)
        .flex_none()
        .gap(u(12.0))
        .h(u(52.0))
        .pl(u(20.0))
        .pr(u(28.0))
        .rounded_full()
        .bg(ink(p.ink))
        .text_color(ink(p.ground))
        .lead()
        .strong()
        .cursor_pointer()
        .hover(move |style| style.bg(over))
        .active(move |style| style.opacity(0.85))
        .styles(|styles| {
            styles.disabled(move |style| style.bg(ink(p.chosen)).text_color(ink(p.soft)).cursor_default())
        })
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .child(lamp(if clear { glass.clear } else { p.quiet }, light))
        .child(silent(label))
}

/// The lamp of a signal, `light` 0 to 1. It has a glow only while it burns.
pub fn lamp(colour: u32, light: f32) -> Div {
    div()
        .flex_none()
        .size(u(12.0))
        .rounded_full()
        .bg(ink(colour).opacity(0.35 + 0.65 * light))
        .shadow(vec![BoxShadow {
            color: ink(colour).opacity(0.7 * light),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(8.0),
            spread_radius: px(0.0),
            inset: false,
        }])
}

/// A button which is only an icon. Its name is read by screen readers and shown under the pointer.
pub fn icon_button(id: impl Into<ElementId>, sign: Icon, label: impl Into<SharedString>, cx: &App) -> Button {
    let p = palette(cx);
    let label = label.into();
    let tip = label.clone();
    Button::new(id)
        .accessibility_label(label)
        .flex_none()
        .size(u(36.0))
        .rounded(u(6.0))
        .text_color(ink(p.soft))
        .cursor_pointer()
        .hover(move |style| style.bg(ink(p.hover)).text_color(ink(p.ink)))
        .active(move |style| style.opacity(0.7))
        .styles(|styles| styles.disabled(|style| style.opacity(0.35).cursor_default()))
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .tooltip(move |_, cx| tip_view(tip.clone(), cx))
        .child(tinted(sign, 18.0))
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .mt(u(18.0))
            .max_w(u(320.0))
            .px(u(10.0))
            .py(u(6.0))
            .rounded(u(6.0))
            .bg(ink(p.chosen))
            .text_color(ink(p.ink))
            .shadow_md()
            .note()
            .child(silent(self.0.clone()))
    }
}

/// A small text beside the pointer.
pub fn tip_view(text: SharedString, cx: &mut App) -> gpui_kit::AnyView {
    cx.new(|_| Tip(text)).into()
}

/// What floats over the rest: a list which opened, a dialog, a word from the launcher.
pub fn floating(cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_col()
        .rounded(u(10.0))
        .bg(ink(p.raised))
        .text_color(ink(p.ink))
        .shadow(vec![BoxShadow {
            color: gpui_kit::black().opacity(if look(cx).dark { 0.55 } else { 0.22 }),
            offset: point(px(0.0), px(12.0)),
            blur_radius: px(32.0),
            spread_radius: px(0.0),
            inset: false,
        }])
}

/// The heading of a group. Nothing else sets it apart: no line and no box.
#[track_caller]
pub fn heading(words: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(u(12.0))
        .heading()
        .child(text(words))
}

/// The title of a place, for the reader and the eye.
pub fn title(words: SharedString) -> Stateful<Div> {
    div()
        .id("name-of-the-screen")
        .role(gpui_kit::Role::Heading)
        .aria_level(1)
        .aria_label(words.clone())
        .flex_none()
        .title()
        .child(silent(words))
}

/// Less important words.
#[track_caller]
pub fn faint(words: impl Into<SharedString>, cx: &App) -> Div {
    div().note().text_color(ink(palette(cx).soft)).child(text(words))
}

/// A name and what it is worth: the caption is small and above, the value as large as the words around.
pub fn fact(name: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let p = palette(cx);
    let (name, value) = (name.into(), value.into());
    div()
        .id(name.clone())
        .flex()
        .flex_col()
        .child(div().note().text_color(ink(p.quiet)).child(text(name)))
        .child(div().data().strong().child(text(value)))
}

/// Lets what gets the keyboard come into sight, where `place` holds a part which is scrolled with `handle`.
pub fn reveal<E: InteractiveElement>(place: E, handle: &ScrollHandle) -> E {
    Scrollbar::bind_scroll_parent(place, Rc::new(handle.clone()), ScrollbarAxis::Vertical)
}

/// A place whose content may be higher than it is, with a bar beside it.
pub fn scroll(id: &'static str, handle: &ScrollHandle, content: impl IntoElement) -> Div {
    reveal(div(), handle)
        .relative()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .child(
            div()
                .id(id)
                .size_full()
                .overflow_y_scroll()
                .track_scroll(handle)
                // room for the bar, and for the frame of what has the keyboard
                .child(div().p(u(5.0)).pr(u(14.0)).child(content)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .child(Scrollbar::vertical(handle).id((id, 1_usize))),
        )
}

/// A small word about a state, as `off` or `needs an update`. Its colour is that of a lamp, or none.
pub fn badge(words: impl Into<SharedString>, colour: u32) -> Div {
    div()
        .flex_none()
        .note()
        .text_color(ink(colour))
        .child(text(words))
}

/// Several elements in a row which goes on in the next line when it is full.
pub fn wrap(gap: f32) -> Div {
    div().flex().flex_wrap().items_center().gap(u(gap))
}

/// Elements of different kinds for one place.
pub fn any(element: impl IntoElement) -> AnyElement {
    element.into_any_element()
}

/// How wide the window is in lengths of [`u`], which is less when the interface is larger.
pub fn room(window: &Window, cx: &App) -> f32 {
    f32::from(window.viewport_size().width) / crate::theme::look(cx).scale
}

/// How high the window is in lengths of [`u`]: little with a large interface in a small window.
pub fn height(window: &Window, cx: &App) -> f32 {
    f32::from(window.viewport_size().height) / crate::theme::look(cx).scale
}

/// So much room is needed for three columns beside each other.
pub const WIDE: f32 = 1160.0;
/// With less room than this the names of the places give way to their icons.
pub const NARROW: f32 = 940.0;
