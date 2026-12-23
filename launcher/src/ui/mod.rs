// SPDX-License-Identifier: MPL-2.0
//! The pieces every screen is put together from, in the look of the launcher. What they do comes from `gpui-base`, which has no
//! look of its own.

pub mod choice;
pub mod input;
pub mod rows;
pub mod signal;
pub mod states;
pub mod vehicle;

use std::panic::Location;
use std::rc::Rc;

use gpui_kit::base::{Button, Scrollbar, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, Div, ElementId, Hsla, ScrollHandle, SharedString, Stateful, StyleRefinement,
    Svg, Text, Window, div, point, px, svg,
};

use crate::assets::Icon;
use crate::theme::{ink, palette, u};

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
    /// Something small, as an icon alone.
    Quiet,
    /// Something which takes away.
    Grave,
}

/// A button with a text, and with an icon before it.
pub fn button(
    id: impl Into<ElementId>,
    kind: Kind,
    sign: Option<Icon>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let p = palette(cx);
    let label = label.into();
    let (ground, over, line, words) = match kind {
        Kind::Go => (
            ink(p.accent),
            ink(p.accent_raised),
            ink(p.accent),
            ink(p.on_accent),
        ),
        Kind::Plain => (ink(p.card), ink(p.raised), ink(p.edge), ink(p.ink)),
        Kind::Quiet => (
            ink(p.card).opacity(0.0),
            ink(p.raised),
            ink(p.card).opacity(0.0),
            ink(p.ink),
        ),
        Kind::Grave => (ink(p.card), ink(p.raised), ink(p.stop), ink(p.stop)),
    };
    Button::new(id)
        .accessibility_label(label.clone())
        .flex_none()
        .gap(u(8.0))
        .min_h(u(36.0))
        .px(u(14.0))
        .py(u(6.0))
        .rounded(u(3.0))
        .border_1()
        .border_color(line)
        .bg(ground)
        .text_color(words)
        .text_size(u(15.0))
        .line_height(u(20.0))
        .when(kind == Kind::Go, |this| {
            this.font_weight(gpui_kit::FontWeight::BOLD)
        })
        .cursor_pointer()
        .hover(move |style| style.bg(over))
        .active(move |style| style.opacity(0.85))
        .styles(|styles| {
            styles.disabled(|style| {
                style
                    .bg(ink(p.raised))
                    .border_color(ink(p.rule))
                    .text_color(ink(p.faint))
                    .cursor_default()
            })
        })
        .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
        .children(sign.map(|sign| tinted(sign, 18.0)))
        .child(silent(label))
}

/// A button which is only an icon. Its name is read by screen readers and shown under the pointer.
pub fn icon_button(id: impl Into<ElementId>, sign: Icon, label: impl Into<SharedString>, cx: &App) -> Button {
    let p = palette(cx);
    let label = label.into();
    let tip = label.clone();
    Button::new(id)
        .accessibility_label(label)
        .flex_none()
        .size(u(34.0))
        .rounded(u(3.0))
        .text_color(ink(p.ink))
        .cursor_pointer()
        .hover(move |style| style.bg(ink(p.raised)))
        .active(move |style| style.opacity(0.7))
        .styles(|styles| styles.disabled(|style| style.opacity(0.35).cursor_default()))
        .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
        .tooltip(move |_, cx| tip_view(tip.clone(), cx))
        .child(icon(sign, 18.0).text_color(ink(p.ink)))
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .mt(u(18.0))
            .max_w(u(340.0))
            .px(u(10.0))
            .py(u(6.0))
            .rounded(u(3.0))
            .bg(ink(p.sign))
            .text_color(ink(p.on_sign))
            .text_size(u(14.0))
            .font_family(crate::assets::SANS)
            .child(silent(self.0.clone()))
    }
}

/// A small text beside the pointer.
pub fn tip_view(text: SharedString, cx: &mut App) -> gpui_kit::AnyView {
    cx.new(|_| Tip(text)).into()
}

/// A sheet on which something stands.
pub fn card(cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_col()
        .bg(ink(p.card))
        .border_1()
        .border_color(ink(p.rule))
        .rounded(u(3.0))
}

/// The title of a part of a screen, with a line under it as on a form.
#[track_caller]
pub fn title(words: impl Into<SharedString>, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .items_center()
        .gap(u(8.0))
        .pb(u(6.0))
        .border_b_1()
        .border_color(ink(p.rule))
        .text_size(u(16.0))
        .line_height(u(22.0))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .child(text(words))
}

/// The head of a screen: its name on enamel, as at the end of a platform, and a sentence beside it.
pub fn head(name: SharedString, about: SharedString, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(16.0))
        .child(
            div()
                .id("name-of-the-screen")
                .role(gpui_kit::Role::Heading)
                .aria_level(1)
                .aria_label(name.clone())
                .flex_none()
                .p(u(3.0))
                .rounded(u(5.0))
                .bg(ink(p.sign))
                .child(
                    div()
                        .px(u(16.0))
                        .py(u(3.0))
                        .rounded(u(3.0))
                        .border_1()
                        .border_color(ink(p.on_sign))
                        .text_color(ink(p.on_sign))
                        .text_size(u(23.0))
                        .line_height(u(30.0))
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .child(silent(name)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(u(15.0))
                .line_height(u(20.0))
                .text_color(ink(p.faint))
                .line_clamp(2)
                .child(text(about)),
        )
}

/// Less important words.
#[track_caller]
pub fn faint(words: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(u(14.0))
        .line_height(u(19.0))
        .text_color(ink(palette(cx).faint))
        .child(text(words))
}

/// A name and what it is worth, as on a form: `Mass  412 t`.
pub fn fact(name: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let p = palette(cx);
    let (name, value) = (name.into(), value.into());
    div()
        .id(name.clone())
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(u(13.0))
                .line_height(u(17.0))
                .text_color(ink(p.faint))
                .child(text(name)),
        )
        .child(
            div()
                .text_size(u(17.0))
                .line_height(u(23.0))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .child(text(value)),
        )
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

/// A small word in a frame, as `off` or `needs an update`.
pub fn badge(words: impl Into<SharedString>, colour: u32) -> Div {
    div()
        .flex_none()
        .px(u(6.0))
        .rounded(u(2.0))
        .border_1()
        .border_color(ink(colour))
        .text_color(ink(colour))
        .text_size(u(12.5))
        .line_height(u(17.0))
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

/// The edge on the left of a row which tells the chosen one apart without its colour. The row is `relative` and keeps room for it.
pub fn mark(on: bool, cx: &App) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(u(4.0))
        .when(on, |this| this.bg(ink(palette(cx).accent)))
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
