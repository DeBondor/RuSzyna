// SPDX-License-Identifier: MPL-2.0
//! The desk on a serial port, head tracking and the motion platform.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, SharedString, Window, div};
use rsz_launcher_core::devices::{DeviceChange, DevicesView};

use super::Devices;
use crate::text::{tr, trf, trn};
use crate::theme::u;
use crate::ui::choice::{select, switch};
use crate::ui::input::field;
use crate::ui::old::title;
use crate::ui::{any, faint, wrap};

impl Devices {
    /// The desk, the head and the platform.
    pub(super) fn others(&mut self, view: &DevicesView, window: &Window, cx: &mut Context<Self>) -> Div {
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
