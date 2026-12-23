// SPDX-License-Identifier: MPL-2.0
//! The layout of the keys, head tracking and the motion platform in the settings file.

use super::InputConfig;
use super::read::{Reader, Value};
use super::write::{list, table};
use crate::gamepad::PadAxis;
use crate::head::{HeadAxes, HeadSettings, HeadSource};
use crate::layout::KeyLayout;
use crate::motion::{MotionProtocol, MotionSettings};
use crate::opentrack::OPENTRACK_PORT;

impl Reader<'_> {
    pub(super) fn layout(&mut self, value: &Value<'_>, config: &mut InputConfig) {
        match value.get_ref().as_str().and_then(KeyLayout::from_name) {
            Some(layout) => config.set_layout(layout),
            None => {
                let names = KeyLayout::ALL.map(|layout| format!("\"{}\"", layout.name()));
                self.unexpected(value, &names.join(" or "));
            }
        }
    }

    fn port(&mut self, value: &Value<'_>, to: &mut u16) -> bool {
        let mut port = f64::from(*to);
        self.number(value, 0.0..=65535.0, &mut port);
        *to = port as u16;
        true
    }

    /// Three numbers in a range.
    fn three(&mut self, value: &Value<'_>, low: f64, high: f64, to: &mut [f64; 3]) -> bool {
        if let Some(numbers) = self.numbers::<3>(value) {
            if numbers.iter().all(|n| (low..=high).contains(n)) {
                *to = numbers;
            } else {
                self.unexpected(value, &format!("numbers from {low} to {high}"));
            }
        }
        true
    }

    /// Three axes, `"none"` for one which isn't there.
    fn axes(&mut self, value: &Value<'_>, to: &mut [Option<PadAxis>; 3]) -> bool {
        let read = |value: &Value<'_>| match value.get_ref().as_str()? {
            "none" => Some(None),
            name => PadAxis::from_name(name).map(Some),
        };
        let array = value.get_ref().as_array();
        let axes: Option<Vec<_>> = array.and_then(|a| a.iter().map(read).collect());
        match axes.and_then(|axes| <[_; 3]>::try_from(axes).ok()) {
            Some(axes) => *to = axes,
            None => self.unexpected(value, "three axes such as \"axis2\", or \"none\""),
        }
        true
    }

    pub(super) fn head(&mut self, value: &Value<'_>, head: &mut HeadSettings) {
        let mut joystick = false;
        let mut axes = HeadAxes::default();
        let (mut port, mut from_network) = (OPENTRACK_PORT, false);
        self.fields(value, |reader, key, value| match key {
            "enabled" => reader.flag(value, &mut head.enabled),
            "source" => {
                match value.get_ref().as_str() {
                    Some("opentrack") => joystick = false,
                    Some("joystick") => joystick = true,
                    _ => reader.unexpected(value, "\"opentrack\" or \"joystick\""),
                }
                true
            }
            "port" => reader.port(value, &mut port),
            "from_network" => reader.flag(value, &mut from_network),
            "device" => reader.string(value, &mut axes.device),
            "movement_axes" => reader.axes(value, &mut axes.movement),
            "rotation_axes" => reader.axes(value, &mut axes.rotation),
            "window" => reader.flag(value, &mut head.window),
            "smoothing" => reader.number(value, 0.0..=5.0, &mut head.smoothing),
            "movement_dead_zone" => reader.number(value, 0.0..=1.0, &mut head.movement_dead_zone),
            "rotation_dead_zone" => reader.number(value, 0.0..=90.0, &mut head.rotation_dead_zone),
            "movement_scale" => reader.three(value, -1e3, 1e3, &mut head.movement_scale),
            "rotation_scale" => reader.three(value, -1e3, 1e3, &mut head.rotation_scale),
            "movement_limit" => reader.three(value, 0.0, 10.0, &mut head.movement_limit),
            "rotation_limit" => reader.three(value, 0.0, 180.0, &mut head.rotation_limit),
            "timeout" => reader.number(value, 0.05..=60.0, &mut head.timeout),
            _ => false,
        });
        head.source = if joystick {
            HeadSource::Joystick(axes)
        } else {
            HeadSource::OpenTrack { port, from_network }
        };
    }

    pub(super) fn motion(&mut self, value: &Value<'_>, motion: &mut MotionSettings) {
        self.fields(value, |reader, key, value| match key {
            "enabled" => reader.flag(value, &mut motion.enabled),
            "protocol" => {
                match value.get_ref().as_str() {
                    Some("udp") => motion.protocol = MotionProtocol::Udp,
                    Some("tcp") => motion.protocol = MotionProtocol::Tcp,
                    _ => reader.unexpected(value, "\"udp\" or \"tcp\""),
                }
                true
            }
            "address" => reader.string(value, &mut motion.address),
            "port" => reader.port(value, &mut motion.port),
            "interval" => reader.number(value, 0.0..=10.0, &mut motion.interval),
            "gravity" => reader.flag(value, &mut motion.gravity),
            "forward_from_position" => reader.flag(value, &mut motion.forward_from_position),
            "sideways_from_position" => reader.flag(value, &mut motion.sideways_from_position),
            "bump_scale" => reader.number(value, -1e3..=1e3, &mut motion.bump_scale),
            _ => false,
        });
    }
}

pub(super) fn write_head(head: &HeadSettings) -> toml::Value {
    let numbers = |numbers: [f64; 3]| list(numbers.map(Into::into));
    let axes = |axes: [Option<PadAxis>; 3]| {
        list(axes.map(|axis| axis.map_or("none".to_owned(), PadAxis::name).into()))
    };
    let mut entries = vec![("enabled", head.enabled.into())];
    match &head.source {
        HeadSource::OpenTrack { port, from_network } => entries.extend([
            ("source", "opentrack".into()),
            ("port", i64::from(*port).into()),
            ("from_network", (*from_network).into()),
        ]),
        HeadSource::Joystick(joystick) => entries.extend([
            ("source", "joystick".into()),
            ("device", joystick.device.clone().into()),
            ("movement_axes", axes(joystick.movement)),
            ("rotation_axes", axes(joystick.rotation)),
        ]),
    }
    entries.extend([
        ("window", head.window.into()),
        ("smoothing", head.smoothing.into()),
        ("movement_dead_zone", head.movement_dead_zone.into()),
        ("rotation_dead_zone", head.rotation_dead_zone.into()),
        ("movement_scale", numbers(head.movement_scale)),
        ("rotation_scale", numbers(head.rotation_scale)),
        ("movement_limit", numbers(head.movement_limit)),
        ("rotation_limit", numbers(head.rotation_limit)),
        ("timeout", head.timeout.into()),
    ]);
    table(entries)
}

pub(super) fn write_motion(motion: &MotionSettings) -> toml::Value {
    let protocol = match motion.protocol {
        MotionProtocol::Udp => "udp",
        MotionProtocol::Tcp => "tcp",
    };
    table([
        ("enabled", motion.enabled.into()),
        ("protocol", protocol.into()),
        ("address", motion.address.clone().into()),
        ("port", i64::from(motion.port).into()),
        ("interval", motion.interval.into()),
        ("gravity", motion.gravity.into()),
        ("forward_from_position", motion.forward_from_position.into()),
        ("sideways_from_position", motion.sideways_from_position.into()),
        ("bump_scale", motion.bump_scale.into()),
    ])
}
