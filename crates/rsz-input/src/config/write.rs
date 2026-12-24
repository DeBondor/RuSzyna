// SPDX-License-Identifier: MPL-2.0
//! Writing what differs from the defaults as TOML.

use super::{InputConfig, MouseSettings, extra};
use crate::action::{Action, Context};
use crate::axis::{AxisSettings, Curve, Param};
use crate::bindings::KeyMap;
use crate::command::Command;
use crate::desk::{DeskSettings, GaugeScale, MasterLever, PinBinding, Range};
use crate::gamepad::{AxisBinding, ButtonBinding, PadConfig, PadMap};
use crate::head::HeadSettings;
use crate::key::Chord;
use crate::layout::KeyLayout;
use crate::lock_lamps::LockLamps;
use crate::motion::MotionSettings;
use crate::pokeys::CardSettings;
use crate::programs::ProgramSettings;
use toml::{Table, Value};

pub(super) fn write(config: &InputConfig) -> String {
    sections(config, false).to_string()
}

/// The whole file. With `whole` the settings are there which have their usual values as well, apart from keys and pads.
pub(super) fn sections(config: &InputConfig, whole: bool) -> Table {
    let mut file = Table::new();
    if config.layout != KeyLayout::default() || whole {
        file.insert("layout".into(), config.layout.name().into());
    }
    for context in Context::ALL {
        let keys = keys(config.keys(context), config.layout);
        if !keys.is_empty() {
            file.insert(context.name().into(), table([("keys", keys.into())]));
        }
    }
    let mouse = mouse(&config.mouse, whole);
    if !mouse.is_empty() {
        file.insert("mouse".into(), mouse.into());
    }
    if !config.cab_controls.is_empty() {
        let controls = config
            .cab_controls
            .iter()
            .map(|(label, commands)| (label.clone(), list(commands.map(command))));
        file.insert("cab_controls".into(), Table::from_iter(controls).into());
    }
    if !config.pads.is_empty() {
        file.insert("pad".into(), list(config.pads.iter().map(pad)));
    }
    let desk = desk(&config.desk, whole);
    if !desk.is_empty() {
        file.insert("desk".into(), desk.into());
    }
    if config.head != HeadSettings::default() || whole {
        file.insert("head_tracking".into(), extra::write_head(&config.head));
    }
    if config.motion != MotionSettings::default() || whole {
        file.insert("motion".into(), extra::write_motion(&config.motion));
    }
    if config.card != CardSettings::default() || whole {
        file.insert("card".into(), extra::write_card(&config.card));
    }
    if config.lock_lamps != LockLamps::default() || whole {
        file.insert(
            "keyboard".into(),
            table([("lock_lamps", config.lock_lamps.name().into())]),
        );
    }
    if config.programs != ProgramSettings::default() || whole {
        file.insert("programs".into(), extra::write_programs(&config.programs));
    }
    file
}

pub(super) fn table<'a>(entries: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    Table::from_iter(entries.into_iter().map(|(key, value)| (key.to_owned(), value))).into()
}

pub(super) fn list(values: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(values.into_iter().collect())
}

fn command(command: Option<Command>) -> Value {
    command.map_or("none", Command::name).into()
}

fn action(action: Option<Action>) -> Value {
    action.map_or("none", Action::name).into()
}

/// The value for the keys of an action.
pub(super) fn chords(chords: &[Chord]) -> Value {
    match chords {
        [one] => one.to_string().into(),
        several => list(several.iter().map(|c| c.to_string().into())),
    }
}

fn keys(map: &KeyMap, layout: KeyLayout) -> Table {
    let default = layout.keys(map.context());
    let mut table = Table::new();
    for action in Action::all() {
        let own = map.chords(action);
        // A key two actions share would be taken from the one not in the file when it is read.
        let is_shared = own.iter().any(|chord| map.holders(*chord).len() > 1);
        if own == default.chords(action) && !is_shared {
            continue;
        }
        table.insert(action.name().into(), chords(own));
    }
    table
}

fn mouse(settings: &MouseSettings, whole: bool) -> Table {
    let default = MouseSettings::default();
    let mut table = Table::new();
    if whole || settings.sensitivity != default.sensitivity {
        table.insert("sensitivity".into(), settings.sensitivity.into());
    }
    if whole || settings.invert_y != default.invert_y {
        table.insert("invert_y".into(), settings.invert_y.into());
    }
    if whole || settings.repeat_interval != default.repeat_interval {
        table.insert("repeat_interval".into(), settings.repeat_interval.into());
    }
    if whole || settings.wheel_on_controls != default.wheel_on_controls {
        table.insert("wheel_on_controls".into(), settings.wheel_on_controls.into());
    }
    table
}

/// A device is written whole, without reference to the defaults, so that it stays the same when those change.
fn pad(config: &PadConfig) -> Value {
    let mut table = Table::new();
    table.insert("defaults".into(), false.into());
    if let Some(device) = &config.device {
        table.insert("device".into(), device.clone().into());
    }
    let axes = config
        .axes
        .iter()
        .map(|(axis, settings)| (axis.name(), axis_settings(settings)));
    table.insert("axes".into(), Table::from_iter(axes).into());
    for context in Context::ALL {
        table.insert(context.name().into(), pad_map(config.map(context)));
    }
    table.into()
}

fn axis_settings(settings: &AxisSettings) -> Value {
    let calibration = settings.calibration;
    let mut entries = vec![
        ("min", calibration.min.into()),
        ("center", calibration.center.into()),
        ("max", calibration.max.into()),
        ("inverted", settings.inverted.into()),
        ("dead_zone", settings.dead_zone.into()),
        ("saturation", settings.saturation.into()),
    ];
    match &settings.curve {
        Curve::Linear => {}
        Curve::Power(power) => entries.push(("power", (*power).into())),
        Curve::Points(points) => {
            let points = points.iter().map(|point| list(point.map(Value::from)));
            entries.push(("points", list(points)));
        }
        Curve::Polynomial(factors) => entries.push(("polynomial", list(factors.map(Value::from)))),
    }
    table(entries)
}

fn pad_map(map: &PadMap) -> Value {
    let buttons = map.buttons.iter().map(|(button, binding)| {
        let value = match binding {
            ButtonBinding::Mode => "mode".into(),
            ButtonBinding::Action(bound) => action(Some(*bound)),
        };
        (button.name(), value)
    });
    let mut axes = Table::new();
    let mut with = Table::new();
    for (axis, layers) in &map.axes {
        for (layer, binding) in layers {
            let to = match layer {
                None => Some(&mut axes),
                Some(button) => {
                    let layer = with.entry(button.name()).or_insert_with(|| Table::new().into());
                    layer.as_table_mut()
                }
            };
            if let Some(to) = to {
                to.insert(axis.name(), axis_binding(binding));
            }
        }
    }
    table([
        ("buttons", Table::from_iter(buttons).into()),
        ("axes", axes.into()),
        ("with", with.into()),
    ])
}

fn axis_binding(binding: &AxisBinding) -> Value {
    match binding {
        AxisBinding::Value {
            action: bound,
            param,
            inverted,
            range,
        } => {
            let param = if *param == Param::Second { 2 } else { 1 };
            let mut entries = vec![
                ("value", action(Some(*bound))),
                ("param", param.into()),
                ("inverted", (*inverted).into()),
            ];
            entries.extend(range.map(|range| ("range", list(range.map(Value::from)))));
            table(entries)
        }
        AxisBinding::Pair { positive, negative } => {
            table([("positive", action(*positive)), ("negative", action(*negative))])
        }
    }
}

fn desk(settings: &DeskSettings, whole: bool) -> Table {
    if !whole && *settings == DeskSettings::default() {
        return Table::new();
    }
    let s = settings;
    let lever = |range: Option<Range>| {
        range.map_or(false.into(), |r| {
            table([("min", r.min.into()), ("max", r.max.into())])
        })
    };
    let gauge = |scale: GaugeScale| table([("max", scale.max.into()), ("output", scale.output.into())]);
    let master = match s.master {
        MasterLever::Off => "off",
        MasterLever::Position => "position",
        MasterLever::Percent => "percent",
    };
    let switches = s.pins.iter().map(|(pin, binding)| {
        let mut entries = vec![("pin", i64::from(*pin).into())];
        match *binding {
            PinBinding::Impulse(bound) => entries.push(("impulse", command(Some(bound)))),
            PinBinding::Change(bound) => entries.push(("change", command(Some(bound)))),
            PinBinding::Toggle { on, off } => entries.extend([("on", command(on)), ("off", command(off))]),
        }
        table(entries)
    });
    let mut desk = Table::new();
    for (name, value) in [
        ("enabled", s.enabled.into()),
        ("port", s.port.clone().into()),
        ("baud", i64::from(s.baud).into()),
        ("interval", s.interval.into()),
        ("master", master.into()),
        ("second_controller", s.second_controller.into()),
        ("train_brake", lever(s.train_brake)),
        ("independent_brake", lever(s.independent_brake)),
        ("dynamic_brake", lever(s.dynamic_brake)),
        ("radio_channel", s.radio_channel.into()),
        ("radio_volume", s.radio_volume.into()),
        ("speed_scale", s.speed_scale.into()),
        ("tank", gauge(s.tank)),
        ("brake_pipe", gauge(s.brake_pipe)),
        ("brake_cylinder", gauge(s.brake_cylinder)),
        ("pantograph", gauge(s.pantograph)),
        ("line_voltage", gauge(s.line_voltage)),
        ("current", gauge(s.current)),
        ("battery_voltage", gauge(s.battery_voltage)),
    ] {
        desk.insert(name.into(), value);
    }
    if !s.pins.is_empty() {
        desk.insert("switch".into(), list(switches));
    }
    desk
}
