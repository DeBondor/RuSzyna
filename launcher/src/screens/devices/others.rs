// SPDX-License-Identifier: MPL-2.0
//! The desk on a serial port, head tracking and the motion platform.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, SharedString, Window, div};
use rsz_launcher_core::devices::{DeskView, DeviceChange, DevicesView, HeadView, MotionView};

use super::Devices;
use crate::text::{tr, trf, trn};
use crate::theme::u;
use crate::ui::choice::{select, switch};
use crate::ui::input::field;
use crate::ui::page::row;
use crate::ui::{any, heading};

/// How wide a list or a field is.
const CONTROL: f32 = 264.0;

/// Rows below their heading.
fn group(name: SharedString, rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .child(heading(name).pb(u(4.0)))
        .children(rows)
}

impl Devices {
    /// The desk, the head and the platform.
    pub(super) fn others(&self, view: &DevicesView, window: &Window, cx: &mut Context<Self>) -> [Div; 3] {
        [
            self.desk_part(&view.desk, cx),
            self.head_part(&view.head, window, cx),
            self.motion_part(&view.motion, window, cx),
        ]
    }

    /// Yes or no in a row, which makes a change of the devices.
    fn yes_or_no(
        &self,
        id: &'static str,
        words: (&'static str, Option<&'static str>),
        on: bool,
        change: impl Fn(bool, &Self, &App) -> DeviceChange + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity();
        let name = tr(cx, words.0);
        let take = move |on, _: &mut Window, cx: &mut App| {
            this.update(cx, |devices, cx| {
                let change = change(on, devices, cx);
                devices.change(change, cx);
            });
        };
        let control = switch(id, "".into(), on, take, cx).accessibility_label(name.clone());
        any(row(
            (id, 1_usize),
            name,
            words.1.map(|key| tr(cx, key)),
            control,
            cx,
        ))
    }

    fn desk_part(&self, desk: &DeskView, cx: &mut Context<Self>) -> Div {
        let (of_port, of_baud) = (cx.entity(), cx.entity());
        let ports = desk.ports.iter();
        let mut ports: Vec<(String, SharedString)> =
            ports.map(|port| (port.clone(), port.clone().into())).collect();
        if !desk.ports.contains(&desk.port) {
            let shown = match desk.port.is_empty() {
                true => tr(cx, "desk.no_port"),
                false => trf(cx, "desk.port_away", &[("port", &desk.port)]),
            };
            ports.insert(0, (desk.port.clone(), shown));
        }
        let change = |enabled, port, baud| DeviceChange::Desk { enabled, port, baud };
        let port = select(
            "desk-port",
            tr(cx, "desk.port"),
            ports,
            &desk.port,
            move |port, _, cx| {
                let change = change(None, Some(port.clone()), None);
                of_port.update(cx, |devices, cx| devices.change(change, cx));
            },
            cx,
        );
        let bauds = desk.bauds.iter().map(|baud| (*baud, baud.to_string().into()));
        let baud = select(
            "desk-baud",
            tr(cx, "desk.baud"),
            bauds.collect(),
            &desk.baud,
            move |baud, _, cx| {
                let change = change(None, None, Some(*baud));
                of_baud.update(cx, |devices, cx| devices.change(change, cx));
            },
            cx,
        );
        let switches = trn(cx, "count.switches", desk.switches);
        let rows = vec![
            self.yes_or_no(
                "desk-on",
                ("desk.on", Some("desk.about")),
                desk.enabled,
                move |on, _, _| change(Some(on), None, None),
                cx,
            ),
            any(row(
                "row-port",
                tr(cx, "desk.port"),
                Some(switches),
                div().w(u(CONTROL)).child(port),
                cx,
            )),
            any(row(
                "row-baud",
                tr(cx, "desk.baud"),
                None,
                div().w(u(CONTROL)).child(baud),
                cx,
            )),
        ];
        group(tr(cx, "desk.title"), rows)
    }

    fn head_part(&self, head: &HeadView, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut rows = vec![
            self.yes_or_no(
                "head-on",
                ("head.on", Some("head.about")),
                head.enabled,
                |on, devices, cx| DeviceChange::Head {
                    enabled: Some(on),
                    port: devices.head_port.read(cx).value().trim().parse().ok(),
                    window: None,
                },
                cx,
            ),
            self.yes_or_no(
                "head-window",
                ("head.window", None),
                head.window,
                |on, _, _| DeviceChange::Head {
                    enabled: None,
                    port: None,
                    window: Some(on),
                },
                cx,
            ),
        ];
        // a joystick which stands for the head has none
        if head.port.is_some() {
            let port = field("head-port", None, &self.head_port, window, cx);
            let port = div().w(u(120.0)).child(port);
            rows.push(any(row("row-head-port", tr(cx, "head.port"), None, port, cx)));
        }
        group(tr(cx, "head.title"), rows)
    }

    fn motion_part(&self, motion: &MotionView, window: &Window, cx: &mut Context<Self>) -> Div {
        let address = field("motion-address", None, &self.address, window, cx);
        let port = field("motion-port", None, &self.port, window, cx);
        let rows = vec![
            self.yes_or_no(
                "motion-on",
                ("motion.on", Some("motion.about")),
                motion.enabled,
                |on, devices, cx| DeviceChange::Motion {
                    enabled: Some(on),
                    address: Some(devices.address.read(cx).value().trim().to_owned()),
                    port: devices.port.read(cx).value().trim().parse().ok(),
                },
                cx,
            ),
            any(row(
                "row-address",
                tr(cx, "motion.address"),
                None,
                div().w(u(CONTROL)).child(address),
                cx,
            )),
            any(row(
                "row-motion-port",
                tr(cx, "motion.port"),
                None,
                div().w(u(120.0)).child(port),
                cx,
            )),
        ];
        group(tr(cx, "motion.title"), rows)
    }
}
