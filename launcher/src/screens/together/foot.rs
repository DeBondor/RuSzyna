// SPDX-License-Identifier: MPL-2.0
//! The bar at the foot: who may come into one's own drive and how many, or as whom one goes into somebody else's, and the button with
//! which it begins.

use rsz_launcher_core::play::Reach;

use super::*;
use crate::logic::together::{PLAYERS, role_name};
use crate::ui::choice::{Upwards, dot, upwards};
use crate::ui::input::captioned;
use crate::ui::page::Shares;
use crate::ui::{main_button, ring, room};

/// The height of the bar.
pub const FOOT: f32 = 76.0;
/// With less room than this the name goes behind the button for more.
const ALL: f32 = 980.0;

/// The words take the room of a train which isn't there, as far as the picture goes.
pub(super) fn without_train(shares: Shares) -> Shares {
    Shares {
        words: shares.words + shares.train * 0.7,
        train: 0.0,
        ..shares
    }
}

impl Together {
    fn own_choices(&self, all: bool, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wide = |width: f32| div().flex_none().w(u(width));
        let (of_reach, of_players) = (cx.entity(), cx.entity());
        let reach = upwards(
            Upwards {
                id: "reach",
                label: tr(cx, "host.reach"),
                options: vec![
                    (Reach::Internet, tr(cx, "host.internet")),
                    (Reach::Local, tr(cx, "host.local")),
                    (Reach::Localhost, tr(cx, "host.localhost")),
                ],
                chosen: self.hosting.reach,
            },
            move |reach, _, cx| {
                of_reach.update(cx, |together, cx| {
                    together.hosting.reach = *reach;
                    cx.notify();
                });
            },
            cx,
        );
        let players = upwards(
            Upwards {
                id: "players",
                label: tr(cx, "host.players"),
                options: PLAYERS.map(|count| (count, count.to_string().into())).to_vec(),
                chosen: self.hosting.players,
            },
            move |players, _, cx| {
                of_players.update(cx, |together, cx| {
                    together.hosting.players = *players;
                    cx.notify();
                });
            },
            cx,
        );
        let mut shown = vec![any(wide(188.0).child(reach)), any(wide(148.0).child(players))];
        if all {
            shown.push(self.name_field(window, cx));
        }
        shown.push(self.more_button(all, cx));
        shown
    }

    /// How the others see the player.
    fn name_field(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let name = captioned("player", tr(cx, "together.name"), &self.fields.player, window, cx);
        any(div().flex_none().w(u(164.0)).child(name))
    }

    fn guest_choices(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wide = |width: f32| div().flex_none().w(u(width));
        let of = cx.entity();
        let role = upwards(
            Upwards {
                id: "join-role",
                label: tr(cx, "role.wish"),
                options: Role::ALL.map(|role| (role, tr(cx, role_name(role)))).to_vec(),
                chosen: self.role,
            },
            move |role, _, cx| {
                of.update(cx, |together, cx| {
                    together.role = *role;
                    cx.notify();
                });
            },
            cx,
        );
        let password = captioned(
            "password",
            tr(cx, "join.password"),
            &self.fields.password,
            window,
            cx,
        );
        vec![
            any(wide(172.0).child(role)),
            self.name_field(window, cx),
            any(wide(172.0).child(password)),
        ]
    }

    fn more_button(&self, all: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = palette(cx);
        let usual = Hosting::default();
        let marked = self.hosting.ask != usual.ask
            || self.hosting.role != usual.role
            || !self.fields.own_password.read(cx).value().is_empty();
        let words = tr(cx, "ticket.more");
        let trigger = gpui_kit::base::Button::new("more-choices")
            .accessibility_label(words.clone())
            .flex_none()
            .gap(u(8.0))
            .h(u(52.0))
            .px(u(12.0))
            .rounded(u(6.0))
            .control()
            .text_color(ink(p.soft))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)).text_color(ink(p.ink)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.raised)))
            .child(silent(words))
            // something in there isn't as usual
            .when(marked, |this| {
                this.child(dot(true, cx).size(u(8.0)).border_0().bg(ink(p.ink)))
            });
        let of = cx.entity();
        any(gpui_kit::base::Popover::new("more")
            .anchor(gpui_kit::Anchor::BottomLeft)
            .offset(gpui_kit::px(20.0))
            .trigger(trigger)
            .content(move |_, window, cx| {
                let content = of.update(cx, |together, cx| together.more(!all, window, cx));
                crate::ui::floating(cx).child(content)
            }))
    }

    /// The bar for the chosen one.
    pub(super) fn foot(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let all = room(window, cx) >= ALL;
        let clear = self.is_clear(cx);
        let (choices, go) = if self.chosen.is_some() {
            let go = main_button("join", tr(cx, "join.go"), clear, window, cx)
                .on_click(cx.listener(|together, _, _, cx| together.join(cx)));
            (self.guest_choices(window, cx), go)
        } else {
            let go = main_button("host", tr(cx, "host.go"), clear, window, cx)
                .on_click(cx.listener(|together, _, _, cx| together.host(cx)));
            (self.own_choices(all, window, cx), go)
        };
        let state = self.desk.read(cx).state.ready();
        let word = state.is_some_and(|state| !state.can_play).then(|| {
            // over the bar, where it hides nothing one needs just now
            div()
                .absolute()
                .bottom(u(FOOT))
                .right_0()
                .px(u(28.0))
                .py(u(10.0))
                .rounded_tl(u(10.0))
                .bg(ink(p.raised))
                .child(crate::ui::states::notice(
                    Level::Warning,
                    tr(cx, "home.no_program"),
                    cx,
                ))
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(u(FOOT))
            .px(u(16.0))
            .gap(u(4.0))
            .bg(ink(p.raised))
            .children(choices)
            .child(div().flex_1())
            .child(go)
            .children(word)
    }
}
