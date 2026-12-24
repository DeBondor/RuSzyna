// SPDX-License-Identifier: MPL-2.0
//! Gamepads, desks, head tracking and motion platforms: what is connected, what it does, and how to change it.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, Entity, FocusHandle, FontWeight, Role, ScrollHandle, SharedString,
    Subscription, UniformListScrollHandle, Window, div,
};
use rsz_launcher_core::devices::{DeviceChange, DevicesView, PadAxisRow, PadButtonRow, PadPress, PadView};
use rsz_launcher_core::launcher::{Cancel, Request, Response};
use rsz_launcher_core::settings::keys::Place;
use rsz_launcher_core::text::{Language, Level, plain};

use crate::answer;
use crate::ask::{ask, job};
use crate::assets::Icon;
use crate::desk::Desk;
use crate::load::Load;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{segments, select, switch};
use crate::ui::input::{field, field_state, name, search_state};
use crate::ui::rows::Rows;
use crate::ui::states::{failed, notices, waiting};
use crate::ui::{Kind, any, badge, button, faint, room, scroll, text, title, wrap};

/// From this width on the list and a button of it stand side by side.
const WIDE: f32 = 1200.0;

/// A page of the devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Pads,
    Others,
}

/// A line of the list: a button or an axis of the pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Button(usize),
    Axis(usize),
}

/// The control at a place of the list, the buttons before the axes.
fn control(pad: &PadView, place: usize) -> Control {
    match place.checked_sub(pad.buttons.len()) {
        None => Control::Button(place),
        Some(axis) => Control::Axis(axis),
    }
}

/// Where the pressed control stands: the pad and the place in its list.
fn pressed_at(pads: &[PadView], press: &PadPress) -> Option<(usize, usize)> {
    let same = |pad: &PadView| pad.device.as_deref() == Some(&*press.device);
    let at = pads.iter().position(same)?;
    let pad = &pads[at];
    let place = match (&press.button, &press.axis) {
        (Some(button), _) => pad.buttons.iter().position(|row| row.button == *button)?,
        (None, Some(axis)) => pad.buttons.len() + pad.axes.iter().position(|row| row.axis == *axis)?,
        (None, None) => return None,
    };
    Some((at, place))
}

/// The devices.
pub struct Devices {
    desk: Entity<Desk>,
    part: Part,
    place: Place,
    view: Load<Box<DevicesView>>,
    /// The pad which is shown, by its place in the view.
    pad: usize,
    chosen: Option<usize>,
    /// A button is waited for.
    listening: Option<Cancel>,
    search: Entity<InputState>,
    address: Entity<InputState>,
    port: Entity<InputState>,
    head_port: Entity<InputState>,
    list: (FocusHandle, UniformListScrollHandle),
    actions: (FocusHandle, UniformListScrollHandle),
    scroll: ScrollHandle,
    language: Language,
    _watching: Vec<Subscription>,
}

impl Devices {
    /// Asks for nothing before it is looked at: the system is only asked for controllers when the player wants to see them.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = search_state(tr(cx, "devices.search"), window, cx);
        let address = field_state(tr(cx, "motion.address"), "", window, cx);
        let port = field_state(tr(cx, "motion.port"), "", window, cx);
        let head_port = field_state(tr(cx, "head.port"), "", window, cx);
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let mut watching = watching;
        for (state, of_head) in [(&head_port, true), (&address, false), (&port, false)] {
            watching.push(cx.subscribe(state, move |devices, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    devices.keep_typed(of_head, cx);
                }
            }));
        }
        let mut devices = Self {
            desk,
            part: Part::Pads,
            place: Place::Driving,
            view: Load::Waiting,
            pad: 0,
            chosen: None,
            listening: None,
            search,
            address,
            port,
            head_port,
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            actions: (cx.focus_handle(), UniformListScrollHandle::new()),
            scroll: ScrollHandle::new(),
            language: look(cx).language,
            _watching: watching,
        };
        devices.name_fields(window, cx);
        devices
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        for (state, label, words) in [
            (&self.search, "devices.search", "devices.search.words"),
            (&self.address, "motion.address", "motion.address.words"),
            (&self.port, "motion.port", "motion.port"),
            (&self.head_port, "head.port", "head.port"),
        ] {
            let (label, words) = (tr(cx, label), tr(cx, words));
            state.update(cx, |state, cx| {
                name(state, label);
                state.set_placeholder(words, window, cx);
            });
        }
    }

    /// Looks at what is connected.
    pub fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop();
        let request = Request::Devices { place: self.place };
        self.send(request, Some(window), cx);
    }

    fn send(&mut self, request: Request, window: Option<&mut Window>, cx: &mut Context<Self>) {
        // the fields get what the file has when the page is opened, and keep what is typed after that
        let fill = window.map(|window| window.window_handle());
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |devices, result, cx| {
                match answer!(result, Response::Devices(view) => view) {
                    Ok(view) => {
                        if let Some(window) = fill {
                            let of = (view.motion.clone(), view.head.port);
                            let this = cx.entity();
                            cx.defer(move |cx| {
                                let _gone = window.update(cx, |_, window, cx| {
                                    this.update(cx, |devices, cx| devices.fill(of, window, cx));
                                });
                            });
                        }
                        devices.pad = devices.pad.min(view.pads.len().saturating_sub(1));
                        devices.view = Load::Ready(view);
                    }
                    Err(message) if devices.view.ready().is_some() => {
                        devices
                            .desk
                            .update(cx, |desk, cx| desk.tell_failure(&message, cx));
                    }
                    Err(message) => devices.view = Load::Failed(message),
                }
                cx.notify();
            },
        );
    }

    fn fill(
        &mut self,
        (motion, head): (rsz_launcher_core::devices::MotionView, Option<u16>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let head = head.map(|port| port.to_string()).unwrap_or_default();
        for (state, value) in [
            (&self.address, motion.address),
            (&self.port, motion.port.to_string()),
            (&self.head_port, head),
        ] {
            state.update(cx, |state, cx| state.set_value(value, window, cx));
        }
    }

    fn change(&mut self, change: DeviceChange, cx: &mut Context<Self>) {
        let place = self.place;
        self.send(Request::ChangeDevice { place, change }, None, cx);
    }

    /// Keeps an address or a port which was typed, if it is another one.
    fn keep_typed(&mut self, of_head: bool, cx: &mut Context<Self>) {
        let Some(view) = self.view.ready() else {
            return;
        };
        let number = |state: &Entity<InputState>| state.read(cx).value().trim().parse::<u16>().ok();
        let change = if of_head {
            let port = number(&self.head_port).filter(|port| view.head.port != Some(*port));
            port.map(|port| DeviceChange::Head {
                enabled: None,
                port: Some(port),
                window: None,
            })
        } else {
            let address = self.address.read(cx).value().trim().to_owned();
            let port = number(&self.port).unwrap_or(view.motion.port);
            let other = address != view.motion.address || port != view.motion.port;
            other.then_some(DeviceChange::Motion {
                enabled: None,
                address: Some(address),
                port: Some(port),
            })
        };
        if let Some(change) = change {
            self.change(change, cx);
        }
    }

    fn stop(&mut self) {
        if let Some(listening) = self.listening.take() {
            listening.cancel();
        }
    }

    /// Waits for a button and goes to it.
    fn listen(&mut self, cx: &mut Context<Self>) {
        self.stop();
        let backend = self.desk.read(cx).backend();
        let cancel = job(
            &backend,
            Request::WaitForPad {},
            cx,
            |_, _, _| (),
            |devices, result, cx| {
                if devices.listening.take().is_none() {
                    return;
                }
                match answer!(result, Response::Pressed(press) => press) {
                    Ok(Some(press)) => devices.go_to(&press, cx),
                    Ok(None) => {
                        let words = tr(cx, "devices.press.none");
                        devices
                            .desk
                            .update(cx, |desk, cx| desk.tell(Level::Note, words, cx));
                    }
                    Err(message) => devices
                        .desk
                        .update(cx, |desk, cx| desk.tell_failure(&message, cx)),
                }
                cx.notify();
            },
        );
        self.listening = Some(cancel);
        cx.notify();
    }

    fn go_to(&mut self, press: &PadPress, cx: &mut Context<Self>) {
        let found = self.view.ready().and_then(|view| pressed_at(&view.pads, press));
        if let Some((pad, place)) = found {
            self.pad = pad;
            self.chosen = Some(place);
            self.list
                .1
                .scroll_to_item(place, gpui_kit::ScrollStrategy::Center);
            return;
        }
        // a button without use isn't in the list of a device which is at rest: it gets a line, and nothing to do yet
        let of = match &mut self.view {
            Load::Ready(view) => (view.pads.iter_mut().enumerate())
                .find(|(_, pad)| pad.device.as_deref() == Some(&*press.device)),
            _ => None,
        };
        if let (Some((at, pad)), Some(button)) = (of, &press.button) {
            pad.buttons.push(PadButtonRow {
                button: button.clone(),
                name: press.name.clone(),
                action: None,
                shift: false,
                changed: false,
            });
            self.chosen = Some(pad.buttons.len() - 1);
            self.pad = at;
        } else {
            // it was connected after the list was made
            let place = self.place;
            self.send(Request::Devices { place }, None, cx);
        }
    }

    fn pad(&self) -> Option<&PadView> {
        self.view.ready()?.pads.get(self.pad)
    }

    fn pad_name(pad: &PadView, cx: &Context<Self>) -> SharedString {
        match &pad.device {
            Some(name) => name.clone().into(),
            None => tr(cx, "devices.others"),
        }
    }

    fn line(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = look(cx).language;
        let p = palette(cx);
        let Some(pad) = self.pad() else {
            return any(div());
        };
        let (name, does, changed) = match control(pad, place) {
            Control::Button(at) => match pad.buttons.get(at) {
                Some(row) => (
                    row.name.text(language).to_owned(),
                    button_does(row, cx),
                    row.changed,
                ),
                None => return any(div()),
            },
            Control::Axis(at) => match pad.axes.get(at) {
                Some(row) => (
                    axis_title(row, language),
                    row.does.text(language).to_owned().into(),
                    false,
                ),
                None => return any(div()),
            },
        };
        any(div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .h(u(48.0))
            .px(u(10.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(15.0))
                            .line_height(u(20.0))
                            .truncate()
                            .child(text(name)),
                    )
                    .child(faint(does, cx).truncate()),
            )
            .when(changed, |this| this.child(badge(tr(cx, "keys.changed"), p.note))))
    }

    /// What the chosen button is to do.
    fn of_button(
        &self,
        pad: &PadView,
        row: &PadButtonRow,
        view: &DevicesView,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let language = look(cx).language;
        let wanted = plain(&self.search.read(cx).value());
        let fits = |name: &str| wanted.split_whitespace().all(|word| plain(name).contains(word));
        let actions: Vec<_> = (view.actions.iter())
            .filter(|action| fits(action.name.text(language)))
            .cloned()
            .collect();
        let now = row.action.as_ref();
        let chosen = now.and_then(|now| actions.iter().position(|action| action.action == now.action));
        let (device, button_id) = (pad.device.clone(), row.button.clone());
        let give = move |action: Option<String>, shift: bool| DeviceChange::Button {
            device: device.clone(),
            button: button_id.clone(),
            action,
            shift,
        };
        let (none, shift) = (give(None, false), give(None, true));
        let (of_row, of_pick) = (actions.clone(), actions.clone());
        let this = cx.entity();
        let count = actions.len();
        let rows = Rows {
            id: "pad-actions",
            label: tr(cx, "devices.actions"),
            count,
            chosen,
        };
        let give_picked = give.clone();
        let rows = rows.show(
            &self.actions.0,
            &self.actions.1,
            move |place, _, cx| {
                let name = of_row
                    .get(place)
                    .map(|action| action.name.text(look(cx).language).to_owned());
                any(div()
                    .flex()
                    .items_center()
                    .h(u(34.0))
                    .px(u(10.0))
                    .text_size(u(14.5))
                    .child(div().truncate().child(text(name.unwrap_or_default()))))
            },
            move |place, _, cx| {
                if let Some(action) = of_pick.get(place) {
                    let change = give_picked(Some(action.action.clone()), false);
                    this.update(cx, |devices, cx| devices.change(change, cx));
                }
            },
            |_, _, _| (),
            cx,
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .gap(u(8.0))
            .p(u(12.0))
            .child(title(row.name.text(language).to_owned(), cx))
            .child(faint(button_does(row, cx), cx))
            .child(
                wrap(8.0)
                    .child(
                        button(
                            "no-use",
                            Kind::Plain,
                            Some(Icon::Close),
                            tr(cx, "devices.no_use"),
                            cx,
                        )
                        .disabled(row.action.is_none() && !row.shift)
                        .on_click(cx.listener(move |devices, _, _, cx| devices.change(none.clone(), cx))),
                    )
                    .child(
                        button("shift", Kind::Plain, Some(Icon::Up), tr(cx, "devices.shift"), cx)
                            .disabled(row.shift)
                            .on_click(
                                cx.listener(move |devices, _, _, cx| devices.change(shift.clone(), cx)),
                            ),
                    ),
            )
            .child(field(
                "search-pad-actions",
                Some(Icon::Search),
                &self.search,
                window,
                cx,
            ))
            .child(div().flex().flex_col().flex_1().min_h_0().child(rows))
    }

    fn of_axis(&self, pad: &PadView, row: &PadAxisRow, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let this = cx.entity();
        let (device, axis) = (pad.device.clone(), row.axis.clone());
        let change = move |inverted, dead_zone| DeviceChange::Axis {
            device: device.clone(),
            axis: axis.clone(),
            inverted,
            dead_zone,
        };
        let zones = [0.0, 0.05, 0.1, 0.15, 0.2, 0.3];
        let near = |zone: &f64| (zone - row.dead_zone).abs();
        let zone = zones
            .into_iter()
            .min_by(|one, other| near(one).total_cmp(&near(other)));
        let (of_side, of_zone) = (this.clone(), this);
        let (turn, quiet) = (change.clone(), change);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(10.0))
            .p(u(12.0))
            .child(title(axis_title(row, language), cx))
            .child(faint(row.does.text(language).to_owned(), cx))
            .child(switch(
                "inverted",
                tr(cx, "devices.inverted"),
                row.inverted,
                move |on, _, cx| {
                    of_side.update(cx, |devices, cx| devices.change(turn(Some(on), None), cx));
                },
                cx,
            ))
            .child(faint(tr(cx, "devices.dead_zone"), cx))
            .child(segments(
                "dead-zone",
                tr(cx, "devices.dead_zone"),
                zones.map(|zone| (zone, format!("{:.0} %", zone * 100.0).into())),
                zone,
                move |zone, _, cx| {
                    of_zone.update(cx, |devices, cx| devices.change(quiet(None, Some(zone)), cx));
                },
                cx,
            ))
            .child(faint(tr(cx, "devices.dead_zone.about"), cx))
    }

    fn pads(&mut self, view: &DevicesView, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let wide = room(window, cx) >= WIDE;
        let frame = div().flex().flex_col().flex_1().min_h_0();
        let Some(pad) = view.pads.get(self.pad) else {
            return frame;
        };
        let connected = view.pads.iter().filter(|pad| pad.connected).count();
        let (of_pad, of_place, device) = (cx.entity(), cx.entity(), pad.device.clone());
        let names = view.pads.iter().enumerate();
        let names: Vec<(usize, SharedString)> =
            names.map(|(at, pad)| (at, Self::pad_name(pad, cx))).collect();
        let listening = self.listening.is_some();
        let head = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(u(10.0))
            .p(u(10.0))
            .border_b_1()
            .border_color(ink(p.rule))
            .child(div().w(u(250.0)).child(select(
                "pad",
                tr(cx, "devices.pad"),
                names,
                &self.pad,
                move |pad, _, cx| {
                    of_pad.update(cx, |devices, cx| {
                        devices.pad = *pad;
                        devices.chosen = None;
                        cx.notify();
                    });
                },
                cx,
            )))
            .child(segments(
                "pad-place",
                tr(cx, "keys.place"),
                [
                    (Place::Driving, tr(cx, "keys.driving")),
                    (Place::Walking, tr(cx, "keys.walking")),
                ],
                Some(self.place),
                move |place, _, cx| {
                    of_place.update(cx, |devices, cx| {
                        devices.place = place;
                        devices.chosen = None;
                        devices.send(Request::Devices { place }, None, cx);
                    });
                },
                cx,
            ))
            .child(if listening {
                button(
                    "stop-listening",
                    Kind::Plain,
                    Some(Icon::Close),
                    tr(cx, "devices.press.stop"),
                    cx,
                )
                .on_click(cx.listener(|devices, _, _, cx| {
                    devices.stop();
                    cx.notify();
                }))
            } else {
                button(
                    "listen",
                    Kind::Plain,
                    Some(Icon::Key),
                    tr(cx, "devices.press"),
                    cx,
                )
                .disabled(connected == 0)
                .on_click(cx.listener(|devices, _, _, cx| devices.listen(cx)))
            })
            .child(
                button(
                    "look-again",
                    Kind::Plain,
                    Some(Icon::Reload),
                    tr(cx, "devices.again"),
                    cx,
                )
                .on_click(cx.listener(|devices, _, window, cx| devices.load(window, cx))),
            )
            .when(pad.own, |this| {
                this.child(
                    button(
                        "reset-pad",
                        Kind::Plain,
                        Some(Icon::Undo),
                        tr(cx, "keys.reset"),
                        cx,
                    )
                    .on_click(cx.listener(move |devices, _, _, cx| {
                        let device = device.clone();
                        devices.change(DeviceChange::ResetPad { device }, cx);
                    })),
                )
            });
        let state = if listening {
            div()
                .id("listening")
                .role(Role::Status)
                .font_weight(FontWeight::BOLD)
                .child(text(tr(cx, "devices.press.now")))
        } else if connected == 0 {
            div().id("no-pad").child(faint(tr(cx, "devices.none"), cx))
        } else {
            let words = if pad.connected {
                "devices.connected"
            } else if pad.device.is_some() {
                "devices.away"
            } else {
                "devices.others.about"
            };
            div().id("pad-state").child(faint(tr(cx, words), cx))
        };
        let count = pad.buttons.len() + pad.axes.len();
        let (of_row, of_pick) = (cx.entity(), cx.entity());
        let rows = Rows {
            id: "controls",
            label: Self::pad_name(pad, cx),
            count,
            chosen: self.chosen,
        };
        let rows = rows.show(
            &self.list.0,
            &self.list.1,
            move |place, _, cx| of_row.update(cx, |devices, cx| devices.line(place, cx)),
            move |place, _, cx| {
                of_pick.update(cx, |devices, cx| {
                    devices.chosen = Some(place);
                    cx.notify();
                });
            },
            |_, _, _| (),
            cx,
        );
        let side = self.chosen.map(|place| match control(pad, place) {
            Control::Button(at) => match pad.buttons.get(at) {
                Some(row) => any(self.of_button(pad, row, view, window, cx)),
                None => any(div()),
            },
            Control::Axis(at) => match pad.axes.get(at) {
                Some(row) => any(self.of_axis(pad, row, cx)),
                None => any(div()),
            },
        });
        let whole = !wide && side.is_some();
        let back = button(
            "pad-back",
            Kind::Quiet,
            Some(Icon::Left),
            tr(cx, "devices.back"),
            cx,
        )
        .on_click(cx.listener(|devices, _, _, cx| {
            devices.chosen = None;
            cx.notify();
        }));
        let list = div().flex().flex_col().flex_1().min_w_0().h_full().child(rows);
        let nothing = wide.then(|| any(div().p(u(12.0)).child(faint(tr(cx, "devices.choose"), cx))));
        let side = side.or(nothing).map(|side| {
            let column = div()
                .flex()
                .flex_col()
                .h_full()
                .min_h_0()
                .when(whole, |this| {
                    this.child(div().flex().flex_none().p(u(8.0)).child(back))
                })
                .child(div().flex().flex_col().flex_1().min_h_0().child(side));
            match whole {
                true => column.flex_1().min_w_0(),
                false => column
                    .flex_none()
                    .w(u(370.0))
                    .border_l_1()
                    .border_color(ink(p.rule)),
            }
        });
        frame
            .when(!whole, |this| {
                this.child(head)
                    .child(div().flex_none().px(u(12.0)).py(u(8.0)).child(state))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!whole, |this| this.child(list))
                    .children(side),
            )
    }

    /// The desk, the head and the platform.
    fn others(&mut self, view: &DevicesView, window: &Window, cx: &mut Context<Self>) -> Div {
        let (desk, head, motion) = (&view.desk, &view.head, &view.motion);
        let (of_port, of_baud, of_desk) = (cx.entity(), cx.entity(), cx.entity());
        let (of_head, of_window, of_motion) = (cx.entity(), cx.entity(), cx.entity());
        let mut ports: Vec<(String, SharedString)> = desk
            .ports
            .iter()
            .map(|port| (port.clone(), port.clone().into()))
            .collect();
        if !desk.ports.contains(&desk.port) {
            let shown = match desk.port.is_empty() {
                true => tr(cx, "desk.no_port"),
                false => trf(cx, "desk.port_away", &[("port", &desk.port)]),
            };
            ports.insert(0, (desk.port.clone(), shown));
        }
        let labelled = |key: &'static str, width: f32, inner: AnyElement, cx: &Context<Self>| {
            div()
                .flex()
                .flex_col()
                .w(u(width))
                .gap(u(4.0))
                .child(faint(tr(cx, key), cx))
                .child(inner)
        };
        let port_field = any(select(
            "desk-port",
            tr(cx, "desk.port"),
            ports,
            &desk.port,
            move |port, _, cx| {
                let change = DeviceChange::Desk {
                    enabled: None,
                    port: Some(port.clone()),
                    baud: None,
                };
                of_port.update(cx, |devices, cx| devices.change(change, cx));
            },
            cx,
        ));
        let baud_field = any(select(
            "desk-baud",
            tr(cx, "desk.baud"),
            desk.bauds
                .iter()
                .map(|baud| (*baud, baud.to_string().into()))
                .collect(),
            &desk.baud,
            move |baud, _, cx| {
                let change = DeviceChange::Desk {
                    enabled: None,
                    port: None,
                    baud: Some(*baud),
                };
                of_baud.update(cx, |devices, cx| devices.change(change, cx));
            },
            cx,
        ));
        let desk_part = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(8.0))
            .child(title(tr(cx, "desk.title"), cx))
            .child(faint(tr(cx, "desk.about"), cx))
            .child(
                wrap(14.0)
                    .child(labelled("desk.port", 220.0, port_field, cx))
                    .child(labelled("desk.baud", 150.0, baud_field, cx)),
            )
            .child(switch(
                "desk-on",
                tr(cx, "desk.on"),
                desk.enabled,
                move |on, _, cx| {
                    let change = DeviceChange::Desk {
                        enabled: Some(on),
                        port: None,
                        baud: None,
                    };
                    of_desk.update(cx, |devices, cx| devices.change(change, cx));
                },
                cx,
            ))
            .child(faint(trn(cx, "count.switches", desk.switches), cx));
        let head_part = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(8.0))
            .child(title(tr(cx, "head.title"), cx))
            .child(faint(tr(cx, "head.about"), cx))
            .child(switch(
                "head-on",
                tr(cx, "head.on"),
                head.enabled,
                move |on, _, cx| {
                    of_head.update(cx, |devices, cx| {
                        let port = devices.head_port.read(cx).value().trim().parse().ok();
                        let change = DeviceChange::Head {
                            enabled: Some(on),
                            port,
                            window: None,
                        };
                        devices.change(change, cx);
                    });
                },
                cx,
            ))
            .child(switch(
                "head-window",
                tr(cx, "head.window"),
                head.window,
                move |on, _, cx| {
                    let change = DeviceChange::Head {
                        enabled: None,
                        port: None,
                        window: Some(on),
                    };
                    of_window.update(cx, |devices, cx| devices.change(change, cx));
                },
                cx,
            ))
            .when(head.port.is_some(), |this| {
                let inner = any(field("head-port", None, &self.head_port, window, cx));
                this.child(labelled("head.port", 150.0, inner, cx))
            });
        let address = any(field("motion-address", None, &self.address, window, cx));
        let port = any(field("motion-port", None, &self.port, window, cx));
        let motion_part = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(8.0))
            .child(title(tr(cx, "motion.title"), cx))
            .child(faint(tr(cx, "motion.about"), cx))
            .child(
                wrap(14.0)
                    .child(labelled("motion.address", 220.0, address, cx))
                    .child(labelled("motion.port", 110.0, port, cx)),
            )
            .child(switch(
                "motion-on",
                tr(cx, "motion.on"),
                motion.enabled,
                move |on, _, cx| {
                    of_motion.update(cx, |devices, cx| {
                        let change = DeviceChange::Motion {
                            enabled: Some(on),
                            address: Some(devices.address.read(cx).value().trim().to_owned()),
                            port: devices.port.read(cx).value().trim().parse().ok(),
                        };
                        devices.change(change, cx);
                    });
                },
                cx,
            ));
        div()
            .flex()
            .flex_col()
            .gap(u(24.0))
            .max_w(u(760.0))
            .p(u(14.0))
            .child(desk_part)
            .child(head_part)
            .child(motion_part)
    }
}

fn button_does(row: &PadButtonRow, cx: &gpui_kit::App) -> SharedString {
    match &row.action {
        _ if row.shift => tr(cx, "devices.shift.about"),
        Some(action) => action.name.text(look(cx).language).to_owned().into(),
        None => tr(cx, "devices.nothing"),
    }
}

/// The name of an axis, with the button which has to be held for it.
fn axis_title(row: &PadAxisRow, language: Language) -> String {
    let name = row.name.text(language);
    match &row.with {
        Some(with) => format!("{name} + {}", with.text(language)),
        None => name.to_owned(),
    }
}

impl Render for Devices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let p = palette(cx);
        let frame = div().flex().flex_col().flex_1().min_h_0().size_full();
        let view = match &self.view {
            Load::Waiting => return frame.child(waiting(tr(cx, "devices.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                    .on_click(cx.listener(|devices, _, window, cx| devices.load(window, cx)));
                return frame.child(failed(message, Some(again), cx));
            }
            Load::Ready(view) => view.clone(),
        };
        let this = cx.entity();
        let parts = segments(
            "device-part",
            tr(cx, "settings.devices"),
            [
                (Part::Pads, tr(cx, "devices.pads")),
                (Part::Others, tr(cx, "devices.rest")),
            ],
            Some(self.part),
            move |part, _, cx| {
                this.update(cx, |devices, cx| {
                    devices.part = part;
                    cx.notify();
                });
            },
            cx,
        );
        let body = match self.part {
            Part::Pads => any(self.pads(&view, window, cx)),
            Part::Others => {
                let content = self.others(&view, window, cx);
                any(scroll("devices", &self.scroll.clone(), content))
            }
        };
        // with little room the page of a button needs all of it
        let whole = self.part == Part::Pads && self.chosen.is_some() && room(window, cx) < WIDE;
        frame
            .when(!whole, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_none()
                        .p(u(10.0))
                        .border_b_1()
                        .border_color(ink(p.rule))
                        .child(parts),
                )
            })
            .children(
                notices("device-notices", &view.notices, cx)
                    .map(|all| div().flex_none().p(u(10.0)).child(all)),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::devices::{DeviceSource, devices, invented_pad};
    use rsz_launcher_core::text::Message;

    use super::*;

    #[test]
    fn the_pressed_button_is_found() {
        let source = DeviceSource::Given {
            pads: vec![invented_pad(0, "One"), invented_pad(1, "Two")],
            ports: Vec::new(),
        };
        let pads = devices(&rsz_input::InputConfig::default(), &source, Place::Driving).pads;
        let press = |device: &str, button: Option<&str>, axis: Option<&str>| PadPress {
            device: device.to_owned(),
            button: button.map(str::to_owned),
            axis: axis.map(str::to_owned),
            name: Message::plain("x"),
        };
        let (at, place) = pressed_at(&pads, &press("Two", Some("east"), None)).unwrap();
        assert_eq!(at, 1);
        assert!(
            matches!(control(&pads[1], place), Control::Button(row) if pads[1].buttons[row].button == "east")
        );
        let (_, place) = pressed_at(&pads, &press("One", None, Some("left_y"))).unwrap();
        assert!(matches!(control(&pads[0], place), Control::Axis(row) if pads[0].axes[row].axis == "left_y"));
        assert_eq!(pressed_at(&pads, &press("One", Some("button40"), None)), None);
        assert_eq!(pressed_at(&pads, &press("Three", Some("east"), None)), None);
    }
}
