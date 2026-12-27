// SPDX-License-Identifier: MPL-2.0
//! The installed add-ons below each other, the one whose files win on top. A row is carried to another place with the pointer, and the
//! others make room for it.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, BoxShadow, ClickEvent, Context, DispatchPhase, Div, ElementId, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString, Stateful, Window, canvas, div, point,
    px,
};
use rsz_launcher_core::addons::AddonView;
use rsz_launcher_core::launcher::Request;
use rsz_launcher_core::text::Level;

use super::Addons;
use crate::assets::Icon;
use crate::logic::addons::order::{drift, from_the_bottom};
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::switch;
use crate::ui::letters::Letters as _;
use crate::ui::motion::{Spring, since};
use crate::ui::{any, faint, icon, ring, scroll, silent, tinted, tip_view};

/// The height of a row.
pub(super) const ROW: f32 = 52.0;

/// So much of a row at its right belongs to the switch.
const SWITCH: f32 = 60.0;

/// The ground of the chosen one on its way from the one before.
pub(super) struct Ground {
    of: String,
    /// How far it is from the row it belongs to.
    away: Spring,
}

/// An element which belongs to an add-on, wherever its row stands: the keyboard stays with it.
fn of_addon(what: &str, id: &str) -> ElementId {
    ElementId::Name(format!("{what}-{id}").into())
}

/// What a row says below the name.
pub(super) fn about(addon: &AddonView, cx: &Context<Addons>) -> String {
    let language = look(cx).language;
    let version = Some(addon.version.clone()).filter(|version| !version.is_empty());
    let kinds = addon.kinds.iter().map(|kind| kind.text(language).to_owned());
    version.into_iter().chain(kinds).collect::<Vec<_>>().join(" · ")
}

impl Addons {
    /// The order of what is there, from the top.
    pub(super) fn take_order(&mut self) {
        if let Some(view) = self.view.ready() {
            let ids = view.addons.iter().rev().map(|addon| addon.id.clone()).collect();
            self.order.take(ids);
        }
    }

    /// Has the shown order kept. `ids` from the top.
    fn keep_order(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let ids = from_the_bottom(ids);
        // shown at once, as the player may go on moving
        if let Some(view) = self.view.ready_mut() {
            view.addons
                .sort_by_key(|addon| ids.iter().position(|id| *id == addon.id));
        }
        self.send(Request::OrderAddons { ids }, true, cx);
        cx.notify();
    }

    /// Moves one by a place, and keeps it in sight.
    fn step(&mut self, id: &str, up: bool, cx: &mut Context<Self>) {
        let Some(ids) = self.order.step(id, up) else {
            return;
        };
        if let Some(place) = self.order.place(id) {
            let scale = look(cx).scale;
            let (top, high) = (place as f32 * ROW * scale, ROW * scale);
            let seen = f32::from(self.scroll.bounds().size.height) - 10.0 * scale;
            let mut offset = self.scroll.offset();
            let first = -f32::from(offset.y);
            offset.y = px(-first.min(top).max(top + high - seen).max(0.0));
            self.scroll.set_offset(offset);
        }
        self.keep_order(&ids, cx);
    }

    /// How far below the top of the list a place in the window is.
    fn in_list(&self, y: Pixels, cx: &Context<Self>) -> f32 {
        f32::from(y - self.rows.get().top()) / look(cx).scale
    }

    fn carry(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // the button came up where nobody told of it
            return self.put_down(cx);
        }
        if self.order.move_to(self.in_list(event.position.y, cx)) {
            cx.notify();
        }
    }

    fn put_down(&mut self, cx: &mut Context<Self>) {
        let (carried, ids) = self.order.drop();
        // the click which follows was meant for the carrying
        self.meant_otherwise = carried;
        if let Some(ids) = ids {
            self.keep_order(&ids, cx);
        }
        cx.notify();
    }

    /// Goes on with everything which moves in the list.
    fn go_on_moving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let step = since(&mut self.last, cx.background_executor().now());
        let mut moves = false;
        if self.order.carried().is_some() {
            let (seen, scale) = (self.scroll.bounds(), look(cx).scale);
            let pointer = window.mouse_position().y;
            let speed = drift(
                f32::from(pointer - seen.top()) / scale,
                f32::from(seen.size.height) / scale,
            );
            let mut offset = self.scroll.offset();
            let lowest = f32::from(self.scroll.max_offset().y);
            let to = (f32::from(offset.y) - speed * scale * step).clamp(-lowest, 0.0);
            let by = to - f32::from(offset.y);
            if speed != 0.0 && by != 0.0 {
                offset.y = px(to);
                self.scroll.set_offset(offset);
                let mut rows = self.rows.get();
                rows.origin.y += px(by);
                self.rows.set(rows);
                self.order.move_to(self.in_list(pointer, cx));
                moves = true;
            }
        }
        let still = cx.reduce_motion();
        moves |= self.order.go(step, still);
        if let Some(ground) = &mut self.ground {
            ground.away.go(0.0, 0.26, step);
            if still || ground.away.is_at(0.0, 0.2) {
                ground.away = Spring::default();
            } else {
                moves = true;
            }
        }
        if moves {
            window.request_animation_frame();
        }
    }

    /// The ground goes to another row from where it is.
    fn choose_ground(&mut self, chosen: Option<&String>) {
        let before = self.ground.take();
        self.ground = chosen.map(|chosen| {
            let away = match before {
                Some(before) if before.of == *chosen => before.away,
                Some(before) if self.order.place(&before.of).is_some() => {
                    Spring::resting(self.order.at(&before.of) + before.away.at - self.order.at(chosen))
                }
                _ => Spring::default(),
            };
            Ground {
                of: chosen.clone(),
                away,
            }
        });
    }

    fn row(&self, addon: &AddonView, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette(cx);
        let carried = self.order.carried() == Some(addon.id.as_str());
        let worst = addon.notices.iter().map(|notice| notice.level).max();
        let worst = worst.filter(|worst| *worst != Level::Note);
        let about = about(addon, cx);
        let label = if about.is_empty() {
            addon.name.clone()
        } else {
            format!("{}, {about}", addon.name)
        };
        let (id, pressed, of_keys, of_switch) = (
            addon.id.clone(),
            addon.id.clone(),
            addon.id.clone(),
            addon.id.clone(),
        );
        let this = cx.entity();
        let ground = ink(if carried {
            p.raised
        } else if on {
            p.chosen
        } else {
            p.ground
        });
        let words = tr(cx, "addons.carry");
        let grip = div()
            .id(of_addon("grip", &addon.id))
            .absolute()
            .left_0()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(u(28.0))
            .h_full()
            .text_color(ink(if carried { p.ink } else { p.quiet }))
            .child(tinted(Icon::Grip, 18.0))
            .when(!self.order.is_pressed(), |this| {
                this.tooltip(move |_, cx| tip_view(words.clone(), cx))
            });
        let body = Button::new(of_addon("addon", &addon.id))
            .accessibility_label(label)
            .selected(on)
            // the whole row, so that the frame of the keyboard is around all of it; the grip and the switch lie on it
            .absolute()
            .inset_0()
            .justify_start()
            .gap(u(8.0))
            .pl(u(28.0))
            .pr(u(SWITCH))
            .rounded(u(6.0))
            .cursor_pointer()
            .focus_visible(move |style| ring(style, ink(p.ink), ground))
            .on_click(cx.listener(move |addons, event: &ClickEvent, _, cx| {
                let elsewhere = std::mem::take(&mut addons.meant_otherwise);
                if !elsewhere || matches!(event, ClickEvent::Keyboard(_)) {
                    addons.choose(Some(id.clone()), cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .control()
                            .text_color(ink(if addon.enabled { p.ink } else { p.soft }))
                            .truncate()
                            .child(silent(addon.name.clone())),
                    )
                    .when(!about.is_empty(), |this| {
                        this.child(
                            div()
                                .note()
                                .text_color(ink(p.soft))
                                .truncate()
                                .child(silent(about)),
                        )
                    }),
            )
            .children(worst.map(|worst| {
                let (sign, colour, _) = crate::ui::states::level(worst, cx);
                icon(sign, 18.0).text_color(ink(colour))
            }));
        let name = trf(cx, "addons.enabled", &[("name", &addon.name)]);
        let lever = switch(
            of_addon("enabled", &addon.id),
            SharedString::default(),
            addon.enabled,
            move |enabled, _, cx| this.update(cx, |addons, cx| addons.enable(&of_switch, enabled, cx)),
            cx,
        );
        div()
            .id(of_addon("addon-row", &addon.id))
            .absolute()
            .top(u(self.order.at(&addon.id)))
            .left_0()
            .right_0()
            .h(u(ROW))
            .flex()
            .items_center()
            .justify_end()
            .pr(u(12.0))
            .rounded(u(6.0))
            .capture_any_mouse_down(cx.listener(move |addons, event: &MouseDownEvent, _, cx| {
                let free = addons.rows.get().right() - px(SWITCH * look(cx).scale);
                // the switch is for switching, and neither chooses nor carries
                addons.meant_otherwise = event.position.x >= free;
                if event.button == MouseButton::Left && !addons.meant_otherwise {
                    let at = addons.in_list(event.position.y, cx);
                    addons.order.press(&pressed, at);
                    cx.notify();
                }
            }))
            .when(!on && !self.order.is_pressed(), |this| {
                this.hover(move |style| style.bg(ink(p.hover)))
            })
            .when(carried, |this| {
                this.cursor_grabbing().bg(ink(p.raised)).shadow(vec![BoxShadow {
                    color: gpui_kit::black().opacity(if look(cx).dark { 0.55 } else { 0.22 }),
                    offset: point(px(0.0), px(8.0)),
                    blur_radius: px(24.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
            })
            .on_key_down(cx.listener(move |addons, event: &KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                if event.keystroke.modifiers.alt && matches!(key, "up" | "down") {
                    cx.stop_propagation();
                    addons.step(&of_keys, key == "up", cx);
                } else if key == "escape" && addons.order.carried().is_some() {
                    cx.stop_propagation();
                    addons.order.give_up();
                    addons.meant_otherwise = true;
                    cx.notify();
                }
            }))
            .child(body)
            .child(grip)
            .child(lever.accessibility_label(name))
    }

    /// The list. `chosen` is the one which is shown beside it.
    pub(super) fn list(
        &mut self,
        chosen: Option<&String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.choose_ground(chosen);
        self.go_on_moving(window, cx);
        let Some(view) = self.view.ready() else {
            return any(div());
        };
        let carried = self.order.carried().map(str::to_owned);
        let mut addons: Vec<AddonView> = Vec::new();
        for id in self.order.ids() {
            addons.extend(view.addons.iter().find(|addon| addon.id == *id).cloned());
        }
        // the carried one is over all others
        addons.sort_by_key(|addon| Some(&addon.id) == carried.as_ref());
        let rows: Vec<_> = addons
            .iter()
            .map(|addon| self.row(addon, chosen == Some(&addon.id), cx))
            .collect();
        let colour = ink(palette(cx).chosen);
        let ground = self
            .ground
            .as_ref()
            .filter(|ground| Some(&ground.of) != carried.as_ref())
            .map(|ground| {
                div()
                    .absolute()
                    .top(u(self.order.at(&ground.of) + ground.away.at))
                    .left_0()
                    .right_0()
                    .h(u(ROW))
                    .rounded(u(6.0))
                    .bg(colour)
            });
        let (place, pressed, this) = (self.rows.clone(), self.order.is_pressed(), cx.entity());
        let follow = canvas(
            move |bounds, _, _| place.set(bounds),
            move |_, (), window, _| {
                if !pressed {
                    return;
                }
                // wherever the pointer goes, also out of the list
                let of = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        of.update(cx, |addons, cx| addons.carry(event, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        this.update(cx, |addons, cx| addons.put_down(cx));
                    }
                });
            },
        );
        let several = rows.len() > 1;
        let content = div()
            .id("addon-rows")
            .role(gpui_kit::Role::List)
            .relative()
            .w_full()
            .h(u(ROW * rows.len() as f32))
            .child(follow.absolute().inset_0())
            .children(ground)
            .children(rows);
        let content = div().child(content).when(several, |this| {
            // under the names, where the rows end
            let words = faint(tr(cx, "addons.order"), cx);
            this.child(words.pl(u(28.0)).pt(u(12.0)).pb(u(24.0)))
        });
        any(scroll("addons", &self.scroll.clone(), content))
    }
}
