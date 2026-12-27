// SPDX-License-Identifier: MPL-2.0
//! Gamepads and joysticks, the desk on a serial port, head tracking and the motion platform. What is moved on a device is seen moving
//! here, and the button which was pressed comes into sight by itself.

mod live;
mod others;
mod pad;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Context, Div, Entity, Pixels, ScrollHandle, Subscription, Window, div, point, px};
use rsz_launcher_core::devices::{DeviceChange, DevicesView, MotionView, PadButtonRow};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::settings::keys::Place;
use rsz_launcher_core::text::{Language, Message};

use self::live::Live;
pub use self::live::PadsFrom;
use crate::answer;
use crate::ask::ask;
use crate::desk::{Desk, News, Screen};
use crate::load::Load;
use crate::text::{raw, tr};
use crate::theme::{look, u};
use crate::ui::input::{field_state, name, search_state};
use crate::ui::states::{failed, notices, waiting};
use crate::ui::{Kind, button, scroll};

/// Where the buttons were drawn the last time, by their names.
type Places = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

/// The devices.
pub struct Devices {
    desk: Entity<Desk>,
    place: Place,
    view: Load<Box<DevicesView>>,
    /// The pad which is shown, by its place in the view.
    pad: usize,
    /// The button which was pressed last.
    touched: Option<String>,
    /// The button whose list of actions is open.
    giving: Option<String>,
    live: Live,
    places: Places,
    search: Entity<InputState>,
    address: Entity<InputState>,
    port: Entity<InputState>,
    head_port: Entity<InputState>,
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
        let mut watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |devices, _, news, _| {
                if matches!(news, News::Went(screen) if *screen != Screen::Settings) {
                    devices.leave();
                }
            }),
            cx.subscribe(&search, |devices, _, event: &InputEvent, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => devices.give_first(cx),
                _ => {}
            }),
        ];
        for (state, of_head) in [(&head_port, true), (&address, false), (&port, false)] {
            watching.push(cx.subscribe(state, move |devices, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    devices.keep_typed(of_head, cx);
                }
            }));
        }
        let mut devices = Self {
            desk,
            place: Place::Driving,
            view: Load::Waiting,
            pad: 0,
            touched: None,
            giving: None,
            live: Live::default(),
            places: Places::default(),
            search,
            address,
            port,
            head_port,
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
        let request = Request::Devices { place: self.place };
        self.send(request, Some(window), cx);
    }

    /// Nobody looks at the devices any more.
    pub fn leave(&mut self) {
        self.live.stop();
        self.touched = None;
        self.giving = None;
    }

    /// Something was connected or taken away.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        let place = self.place;
        self.send(Request::Devices { place }, None, cx);
    }

    fn go_to_place(&mut self, place: Place, cx: &mut Context<Self>) {
        self.place = place;
        self.touched = None;
        self.look_again(cx);
    }

    fn send(&mut self, request: Request, window: Option<&mut Window>, cx: &mut Context<Self>) {
        // the fields get what the file has when the page is opened, and keep what is typed after that
        let fill = window.map(|window| window.window_handle());
        let shown = self.shown_device();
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
                        // the same device stays in sight, wherever it stands in the list now
                        let same =
                            shown.and_then(|shown| view.pads.iter().position(|pad| pad.device == shown));
                        devices.pad = same.unwrap_or(0);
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

    /// The device which is shown; the second nothing is that of the settings for all others.
    fn shown_device(&self) -> Option<Option<String>> {
        let pads = &self.view.ready()?.pads;
        pads.get(self.pad).map(|pad| pad.device.clone())
    }

    fn fill(
        &mut self,
        (motion, head): (MotionView, Option<u16>),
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

    /// Enter in the search over the actions: the button gets the first which fits.
    fn give_first(&mut self, cx: &mut Context<Self>) {
        let typed = self.search.read(cx).value();
        let (Some(button), Some(view)) = (self.giving.clone(), self.view.ready()) else {
            return;
        };
        if typed.trim().is_empty() {
            return;
        }
        let first = pad::fitting(&view.actions, &typed, look(cx).language);
        let first = first.first().map(|action| action.action.clone());
        let device = view.pads.get(self.pad).and_then(|pad| pad.device.clone());
        if first.is_some() {
            self.giving = None;
            let change = DeviceChange::Button {
                device,
                button,
                action: first,
                shift: false,
            };
            self.change(change, cx);
        }
    }

    /// A button was pressed on a device: it comes into sight. One without use isn't in the list, and gets its line now.
    fn pressed(&mut self, device: &str, button: &str, number: u32, cx: &mut Context<Self>) {
        // whoever chooses from the list holds the pad in the hand
        if self.giving.is_some() {
            return;
        }
        let Some(view) = self.view.ready_mut() else {
            return;
        };
        let of = |pad: &rsz_launcher_core::devices::PadView| pad.device.as_deref() == Some(device);
        let Some(at) = view.pads.iter().position(of) else {
            return;
        };
        self.pad = at;
        if let Some(pad) = view.pads.get_mut(at)
            && !pad.buttons.iter().any(|row| row.button == button)
        {
            let number = (number + 1).to_string();
            let name = |language| raw(language, "devices.button").replace("{number}", &number);
            pad.buttons.push(PadButtonRow {
                button: button.to_owned(),
                name: Message {
                    key: String::new(),
                    pl: name(Language::Polish),
                    en: name(Language::English),
                },
                action: None,
                shift: false,
                changed: false,
            });
        }
        self.touched = Some(button.to_owned());
        self.bring_into_sight(button);
        cx.notify();
    }

    /// Scrolls to a button, if it was drawn and isn't in sight.
    fn bring_into_sight(&self, button: &str) {
        let places = self.places.borrow();
        let Some(place) = places.get(button) else {
            return;
        };
        let sight = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        let room = px(48.0);
        if place.top() < sight.top() + room {
            offset.y += sight.top() + room - place.top();
        } else if place.bottom() > sight.bottom() - room {
            offset.y -= place.bottom() - sight.bottom() + room;
        } else {
            return;
        }
        self.scroll.set_offset(point(offset.x, offset.y.min(px(0.0))));
    }
}

impl Render for Devices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        self.go_live(cx);
        let frame = || div().flex().flex_col().flex_1().min_h_0().size_full();
        let view = match &self.view {
            Load::Waiting => return frame().child(waiting(tr(cx, "devices.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, None, tr(cx, "again"), cx)
                    .on_click(cx.listener(|devices, _, window, cx| devices.load(window, cx)));
                return frame().child(failed(message, Some(again), cx));
            }
            Load::Ready(view) => view.clone(),
        };
        self.places.borrow_mut().clear();
        let content: Div = div()
            .flex()
            .flex_col()
            .gap(u(28.0))
            .max_w(u(772.0))
            .pl(u(12.0))
            .pb(u(40.0))
            .children(notices("device-notices", &view.notices, cx))
            .child(self.pad_part(&view, window, cx))
            .children(self.others(&view, window, cx));
        frame().child(scroll("devices", &self.scroll.clone(), content))
    }
}
