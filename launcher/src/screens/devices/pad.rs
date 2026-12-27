// SPDX-License-Identifier: MPL-2.0
//! A gamepad or a joystick: its axes as lines on which they are seen moving, and its buttons as lamps, each with what it does beside it.

use gpui_kit::base::{Button, Popover};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Focusable as _, Role, ScrollHandle, SharedString, Window, canvas, div, px,
    relative,
};
use rsz_input::{PadAxis, PadButton};
use rsz_launcher_core::devices::{DeviceChange, DevicesView, PadAction, PadAxisRow, PadButtonRow, PadView};
use rsz_launcher_core::settings::keys::Place;
use rsz_launcher_core::text::{Language, plain};

use super::Devices;
use crate::assets::Icon;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{segments, select};
use crate::ui::input::field;
use crate::ui::letters::Letters as _;
use crate::ui::motion::bulb;
use crate::ui::{
    Kind, any, button, floating, heading, icon, icon_button, lamp, reveal, ring, silent, text, wrap,
};

/// The dead zones which are offered.
const ZONES: [f64; 6] = [0.0, 0.05, 0.1, 0.15, 0.2, 0.3];

/// What a button does, in words.
fn button_does(row: &PadButtonRow, cx: &App) -> SharedString {
    match &row.action {
        _ if row.shift => tr(cx, "devices.shift"),
        Some(action) => action.name.text(look(cx).language).to_owned().into(),
        None => tr(cx, "devices.no_use"),
    }
}

/// What an axis does: by itself, and while a button is held which gives it another meaning.
fn axis_does(rows: &[&PadAxisRow], cx: &App) -> Vec<SharedString> {
    let language = look(cx).language;
    let does = rows.iter().map(|row| {
        let does = both_ways(row.does.text(language));
        match &row.with {
            Some(with) => trf(
                cx,
                "devices.with",
                &[("button", with.text(language)), ("does", does)],
            ),
            None => does.to_owned().into(),
        }
    });
    does.collect()
}

/// What an axis does towards both of its ends is told as "Brake: less / Brake: more". The line beside it shows the two ways, so that the
/// name alone is enough.
fn both_ways(does: &str) -> &str {
    let Some((one, other)) = does.split_once(" / ") else {
        return does;
    };
    match (one.split_once(": "), other.split_once(": ")) {
        (Some((one, _)), Some((other, _))) if one == other => one,
        _ => does,
    }
}

/// The rows of each axis together: one axis may have several meanings, and is read in one way for all of them.
fn by_axis(rows: &[PadAxisRow]) -> Vec<Vec<&PadAxisRow>> {
    let mut axes: Vec<Vec<&PadAxisRow>> = Vec::new();
    for row in rows {
        let same = |axis: &&mut Vec<&PadAxisRow>| axis.first().is_some_and(|first| first.axis == row.axis);
        match axes.iter_mut().find(same) {
            Some(axis) => axis.push(row),
            None => axes.push(vec![row]),
        }
    }
    axes
}

/// The actions whose names have all words of a search.
pub(super) fn fitting<'a>(actions: &'a [PadAction], typed: &str, language: Language) -> Vec<&'a PadAction> {
    let typed = plain(typed);
    let fits = |action: &&PadAction| {
        let name = plain(action.name.text(language));
        typed.split_whitespace().all(|word| name.contains(word))
    };
    actions.iter().filter(fits).collect()
}

impl Devices {
    /// Whether a button is held just now.
    fn is_held(&self, pad: &PadView, name: &str) -> bool {
        let is_it = |held: &PadButton| *held.name() == *name;
        let device = pad.device.as_deref().unwrap_or_default();
        self.live.of(device).any(|state| state.buttons.iter().any(is_it))
    }

    /// Where an axis is just now, -1 to 1.
    fn reading(&self, pad: &PadView, name: &str) -> Option<f64> {
        let is_it = |axis: &PadAxis| *axis.name() == *name;
        self.live.of(pad.device.as_deref()?).find_map(|state| {
            let reading = state.axes.iter().find(|(axis, _)| is_it(axis));
            reading.map(|(_, reading)| reading.clamp(-1.0, 1.0))
        })
    }

    /// The chosen device with all it has.
    pub(super) fn pad_part(&self, view: &DevicesView, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(pad) = view.pads.get(self.pad) else {
            return div();
        };
        let axes = by_axis(&pad.axes).into_iter().enumerate();
        let axes: Vec<_> = axes.map(|(at, rows)| self.axis(at, pad, &rows, cx)).collect();
        let buttons: Vec<_> = pad
            .buttons
            .iter()
            .enumerate()
            .map(|(at, row)| self.button_row(at, pad, row, view, window, cx))
            .collect();
        let group = |name: &'static str, rows: Vec<AnyElement>, cx: &App| {
            (!rows.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .child(heading(tr(cx, name)).pb(u(4.0)))
                    .children(rows)
            })
        };
        div()
            .flex()
            .flex_col()
            .gap(u(24.0))
            .child(self.pad_head(view, pad, cx))
            .children(group("devices.axes", axes, cx))
            .children(group("devices.buttons", buttons, cx))
    }

    /// Which device it is, whether it is there, and where its meanings hold.
    fn pad_head(&self, view: &DevicesView, pad: &PadView, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let name = |pad: &PadView, cx: &App| match &pad.device {
            Some(name) => name.clone().into(),
            None => tr(cx, "devices.others"),
        };
        let (of_pad, of_place, device) = (cx.entity(), cx.entity(), pad.device.clone());
        let names = view.pads.iter().enumerate();
        let names: Vec<(usize, SharedString)> = names.map(|(at, pad)| (at, name(pad, cx))).collect();
        let pads = select(
            "pad",
            tr(cx, "devices.pad"),
            names,
            &self.pad,
            move |pad, _, cx| {
                of_pad.update(cx, |devices, cx| {
                    devices.pad = *pad;
                    devices.touched = None;
                    cx.notify();
                });
            },
            cx,
        );
        let nobody = !view.pads.iter().any(|pad| pad.connected);
        let state = if nobody {
            "devices.none"
        } else if pad.connected {
            "devices.connected"
        } else if pad.device.is_some() {
            "devices.away"
        } else {
            "devices.others.about"
        };
        let places = segments(
            "pad-place",
            tr(cx, "keys.place"),
            [
                (Place::Driving, tr(cx, "keys.driving")),
                (Place::Walking, tr(cx, "keys.walking")),
            ],
            Some(self.place),
            move |place, _, cx| of_place.update(cx, |devices, cx| devices.go_to_place(place, cx)),
            cx,
        );
        let reset = pad.own.then(|| {
            icon_button("reset-pad", Icon::Undo, tr(cx, "devices.reset"), cx).on_click(cx.listener(
                move |devices, _, _, cx| {
                    let device = device.clone();
                    devices.change(DeviceChange::ResetPad { device }, cx);
                },
            ))
        });
        let state = div()
            .id("pad-state")
            .role(Role::Status)
            .flex()
            .items_center()
            .gap(u(10.0))
            .when(pad.connected, |this| this.child(lamp(p.clear, 1.0)))
            .child(div().prose().text_color(ink(p.soft)).child(text(tr(cx, state))));
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(
                wrap(12.0)
                    .child(div().w(u(320.0)).child(pads))
                    .child(div().flex_1())
                    .children(reset)
                    .child(places),
            )
            .child(state)
    }

    /// An axis: what it does, where it is just now, and how it is read.
    fn axis(&self, at: usize, pad: &PadView, rows: &[&PadAxisRow], cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = rows.first() else {
            return any(div());
        };
        let p = palette(cx);
        let language = look(cx).language;
        let reading = self.reading(pad, &row.axis);
        let shown = match reading {
            Some(reading) => crate::format::percent(reading, language),
            None => String::new(),
        };
        let name = row.name.text(language).to_owned();
        let does = axis_does(rows, cx).into_iter().enumerate();
        let colour = ink(p.soft);
        let does = does.map(move |(at, does)| {
            div()
                .id(("meaning", at))
                .note()
                .text_color(colour)
                .child(text(does))
        });
        let does: Vec<_> = does.collect();
        let (device, axis) = (pad.device.clone(), row.axis.clone());
        let change = move |inverted, dead_zone| DeviceChange::Axis {
            device: device.clone(),
            axis: axis.clone(),
            inverted,
            dead_zone,
        };
        let turn = change(Some(!row.inverted), None);
        let mut zones = ZONES.to_vec();
        let near = |zone: &f64| (zone - row.dead_zone).abs() < 0.004;
        if !zones.iter().any(near) {
            zones.push(row.dead_zone);
            zones.sort_by(f64::total_cmp);
        }
        let chosen = zones.iter().position(near).unwrap_or_default();
        let names = zones.iter().map(|zone| {
            let zone = crate::format::percent(*zone, language);
            trf(cx, "devices.dead_zone.is", &[("zone", &zone)])
        });
        let names = names.enumerate().collect();
        let of_zone = cx.entity();
        let zone = select(
            "dead-zone",
            tr(cx, "devices.dead_zone"),
            names,
            &chosen,
            move |at, _, cx| {
                let change = change(None, zones.get(*at).copied());
                of_zone.update(cx, |devices, cx| devices.change(change, cx));
            },
            cx,
        );
        let kind = if row.inverted { Kind::Plain } else { Kind::Quiet };
        let turn = button("inverted", kind, None, tr(cx, "devices.inverted"), cx)
            .aria_toggled(if row.inverted {
                gpui_kit::Toggled::True
            } else {
                gpui_kit::Toggled::False
            })
            .on_click(cx.listener(move |devices, _, _, cx| devices.change(turn.clone(), cx)));
        any(div()
            .id(("axis", at))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(u(16.0))
            .min_h(u(52.0))
            .py(u(6.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(u(170.0))
                    .child(div().control().child(text(name)))
                    .children(does),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(8.0))
                    .child(line(reading, row.dead_zone, cx))
                    .child(div().w(u(52.0)).text_right().data().child(silent(shown))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(8.0))
                    .child(turn)
                    .child(div().w(u(140.0)).child(zone)),
            ))
    }

    /// A button: a lamp which burns while it is held, its name, and what it does.
    fn button_row(
        &self,
        at: usize,
        pad: &PadView,
        row: &PadButtonRow,
        view: &DevicesView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = palette(cx);
        let language = look(cx).language;
        let held = self.is_held(pad, &row.button);
        let light = bulb(("pad-lamp", at), held, window, cx);
        let touched = self.touched.as_deref() == Some(&row.button);
        let name = row.name.text(language).to_owned();
        let places = self.places.clone();
        let of = row.button.clone();
        any(div()
            .id(("pad-button", at))
            .relative()
            .flex()
            .items_center()
            .gap(u(12.0))
            .h(u(44.0))
            // the ground of the touched one begins left of the words, and they stay where the others have theirs
            .mx(u(-12.0))
            .px(u(12.0))
            .rounded(u(6.0))
            .when(touched, |this| this.bg(ink(p.chosen)))
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(of, bounds);
                    },
                    |_, (), _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .child(lamp(if held { p.clear } else { p.quiet }, light))
            .child(div().flex_1().min_w_0().control().truncate().child(text(name)))
            .child(
                div()
                    .flex_none()
                    .w(u(320.0))
                    .child(self.giving(at, pad, row, view, cx)),
            ))
    }

    /// What a button does, and the list of all it could do instead.
    fn giving(
        &self,
        at: usize,
        pad: &PadView,
        row: &PadButtonRow,
        view: &DevicesView,
        cx: &mut Context<Self>,
    ) -> Popover {
        let p = palette(cx);
        let does = button_does(row, cx);
        let idle = row.action.is_none() && !row.shift;
        let trigger = Button::new(("does", at))
            .role(Role::ComboBox)
            .accessibility_label(row.name.text(look(cx).language).to_owned())
            .aria_value(does.clone())
            .w_full()
            .justify_between()
            .gap(u(8.0))
            .h(u(36.0))
            .pl(u(12.0))
            .pr(u(10.0))
            .rounded(u(6.0))
            .control()
            .when(!idle, |this| this.bg(ink(p.raised)))
            .when(idle, |this| this.text_color(ink(p.quiet)))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(idle, |this| this.text_right())
                    .child(silent(does)),
            )
            .child(icon(Icon::Down, 14.0).text_color(ink(p.quiet)));
        let is_open = self.giving.as_deref() == Some(&row.button);
        let (this, of_open) = (cx.entity(), cx.entity());
        let id = row.button.clone();
        let popover = Popover::new(("giving", at))
            .w_full()
            .offset(px(4.0))
            .anchor(gpui_kit::Anchor::TopRight)
            .open(is_open)
            .on_open_change(move |open, window, cx| {
                let open = *open;
                of_open.update(cx, |devices, cx| {
                    let other = open.then(|| id.clone());
                    if devices.giving != other {
                        devices.giving = other;
                        devices
                            .search
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        cx.notify();
                    }
                });
            })
            .trigger(trigger);
        if !is_open {
            return popover.content(|_, _, _| div());
        }
        let typed = self.search.read(cx).value();
        let actions: Vec<PadAction> = fitting(&view.actions, &typed, look(cx).language)
            .into_iter()
            .cloned()
            .collect();
        let give = {
            let (device, button) = (pad.device.clone(), row.button.clone());
            move |action: Option<String>, shift: bool| DeviceChange::Button {
                device: device.clone(),
                button: button.clone(),
                action,
                shift,
            }
        };
        let now = row.action.as_ref().map(|action| action.action.clone());
        let (search, shift) = (self.search.clone(), row.shift);
        let whole = typed.trim().is_empty();
        let nothing = actions.is_empty();
        popover
            .track_focus(&self.search.focus_handle(cx))
            .content(move |_, window, cx| {
                let language = look(cx).language;
                let one = |id: gpui_kit::ElementId,
                           name: SharedString,
                           on: bool,
                           change: DeviceChange,
                           cx: &App| {
                    let p = palette(cx);
                    let this = this.clone();
                    Button::new(id)
                        .role(Role::ListBoxOption)
                        .selected(on)
                        .aria_selected(on)
                        .accessibility_label(name.clone())
                        .w_full()
                        .flex_none()
                        .justify_between()
                        .gap(u(12.0))
                        .min_h(u(36.0))
                        .px(u(12.0))
                        .rounded(u(6.0))
                        .control()
                        .when(on, |this| this.strong())
                        .cursor_pointer()
                        .hover(move |style| style.bg(ink(p.hover)))
                        .focus_visible(move |style| style.bg(ink(p.chosen)))
                        .on_click(move |_, _, cx| {
                            this.update(cx, |devices, cx| {
                                devices.giving = None;
                                devices.change(change.clone(), cx);
                            });
                        })
                        .child(div().min_w_0().truncate().child(silent(name)))
                        .when(on, |this| {
                            this.child(icon(Icon::Check, 16.0).text_color(ink(p.ink)))
                        })
                };
                let handle = window.use_keyed_state("giving-list", cx, |_, _| ScrollHandle::new());
                let handle = handle.read(cx).clone();
                let mut rows = Vec::new();
                if whole {
                    let none = (tr(cx, "devices.no_use"), now.is_none() && !shift);
                    rows.push(one("no-use".into(), none.0, none.1, give(None, false), cx));
                    let words = tr(cx, "devices.shift");
                    rows.push(one("shift".into(), words, shift, give(None, true), cx));
                }
                rows.extend(actions.iter().enumerate().map(|(at, action)| {
                    let name = action.name.text(language).to_owned();
                    let on = now.as_ref() == Some(&action.action);
                    let change = give(Some(action.action.clone()), false);
                    one(("action", at).into(), name.into(), on, change, cx)
                }));
                let most = window.viewport_size().height * 0.45;
                floating(cx)
                    .w(u(360.0))
                    .p(u(8.0))
                    .gap(u(8.0))
                    .child(
                        field("search-pad-actions", Some(Icon::Search), &search, window, cx)
                            .bg(ink(palette(cx).hover)),
                    )
                    .when(nothing, |this| {
                        let words = div().prose().px(u(12.0)).py(u(8.0));
                        this.child(words.child(text(tr(cx, "devices.no_action"))))
                    })
                    .child(
                        reveal(div(), &handle)
                            .id("giving-options")
                            .role(Role::ListBox)
                            .aria_label(tr(cx, "devices.actions"))
                            .flex()
                            .flex_col()
                            .max_h(most)
                            .overflow_y_scroll()
                            .track_scroll(&handle)
                            .children(rows),
                    )
            })
    }
}

/// An axis as a thin line: its middle, the part around it which doesn't count, and where it is.
fn line(reading: Option<f64>, dead_zone: f64, cx: &App) -> Div {
    let p = palette(cx);
    const LONG: f32 = 176.0;
    let quiet = |from: f32, wide: f32| {
        div()
            .absolute()
            .top(u(11.0))
            .left(relative(from))
            .w(relative(wide))
            .h(u(2.0))
            .bg(ink(p.quiet))
            .opacity(0.6)
    };
    // what doesn't count is left out of the line
    let half = (dead_zone as f32 / 2.0).clamp(0.0, 0.45);
    div()
        .relative()
        .flex_none()
        .w(u(LONG))
        .h(u(24.0))
        .child(quiet(0.0, 0.5 - half))
        .child(quiet(0.5 + half, 0.5 - half))
        .child(
            div()
                .absolute()
                .top(u(8.0))
                .left(relative(0.5))
                .ml(px(-0.5))
                .w(px(1.0))
                .h(u(8.0))
                .bg(ink(p.quiet)),
        )
        .children(reading.map(|reading| {
            let at = (reading as f32 + 1.0) / 2.0;
            let counts = reading.abs() > dead_zone;
            let (from, to) = if at < 0.5 { (at, 0.5) } else { (0.5, at) };
            div()
                .absolute()
                .inset_0()
                .when(counts, |this| {
                    this.child(
                        div()
                            .absolute()
                            .top(u(11.0))
                            .left(relative(from))
                            .w(relative(to - from))
                            .h(u(2.0))
                            .bg(ink(p.ink)),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .top(u(6.0))
                        .left(relative(at))
                        .ml(u(-6.0))
                        .size(u(12.0))
                        .rounded_full()
                        .bg(ink(if counts { p.ink } else { p.quiet })),
                )
        }))
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::devices::{DeviceSource, devices, invented_pad};
    use rsz_launcher_core::text::Message;

    use super::*;

    #[test]
    fn an_axis_stands_once_with_all_its_meanings() {
        let source = DeviceSource::Given {
            pads: vec![invented_pad(0, "One")],
            ports: Vec::new(),
        };
        let view = devices(&rsz_input::InputConfig::default(), &source, Place::Driving);
        let rows = &view.pads[0].axes;
        let axes = by_axis(rows);
        assert!(axes.len() < rows.len(), "some have another meaning with a button");
        assert_eq!(axes.iter().map(Vec::len).sum::<usize>(), rows.len());
        for axis in &axes {
            // they are changed together, so they have to be the same
            assert!(
                axis.iter()
                    .all(|row| (row.inverted, row.dead_zone) == (axis[0].inverted, axis[0].dead_zone))
            );
        }
        let mut names: Vec<_> = axes.iter().map(|axis| axis[0].axis.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), axes.len());
    }

    #[test]
    fn a_name_isnt_told_twice() {
        assert_eq!(both_ways("Train brake: less / Train brake: more"), "Train brake");
        for whole in [
            "Horn: low / Bell: on",
            "Turn the view (sideways)",
            "Lower / Higher",
        ] {
            assert_eq!(both_ways(whole), whole);
        }
    }

    #[test]
    fn actions_are_found_by_all_words() {
        let of = |pl: &str| PadAction {
            action: pl.to_owned(),
            name: Message {
                pl: pl.to_owned(),
                ..Message::plain("")
            },
        };
        let all = [of("Syrena niska"), of("Syrena wysoka"), of("Piasecznica")];
        let found = |typed| fitting(&all, typed, Language::Polish).len();
        assert_eq!(
            (found("syrena"), found("WYSOKA syr"), found(""), found("hamulec")),
            (2, 1, 3, 0)
        );
    }
}
