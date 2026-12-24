// SPDX-License-Identifier: MPL-2.0
//! Reading the settings from TOML, keeping whatever makes sense.

use super::InputConfig;
use crate::action::{Action, Context};
use crate::axis::{AxisSettings, Curve, Param};
use crate::bindings::KeyMap;
use crate::command::Command;
use crate::desk::{DeskSettings, GaugeScale, MasterLever, PinBinding, Range};
use crate::gamepad::{
    AxisBinding, AxisLayer, ButtonBinding, PadAxis, PadButton, PadConfig, PadMap, works_as_key,
};
use crate::key::Chord;
use crate::warning::{Warning, Warnings, excerpt};
use std::borrow::Cow;
use std::ops::{Range as Span, RangeInclusive};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

type Key<'a> = Spanned<Cow<'a, str>>;
pub(super) type Value<'a> = Spanned<DeValue<'a>>;

/// The largest file read. Written files have a few KiB.
const LARGEST_FILE: usize = 1 << 20;
/// No file needs more devices or switches than this.
const MOST_ENTRIES: usize = 1024;

pub(super) fn read(text: &str) -> (InputConfig, Vec<Warning>) {
    let mut config = InputConfig::default();
    let mut reader = Reader {
        text,
        warnings: Warnings::default(),
    };
    if text.len() > LARGEST_FILE {
        reader
            .warnings
            .add(None, "the file is larger than 1 MiB and was left out");
        return (config, reader.warnings.finish());
    }
    let (table, faults) = DeTable::parse_recoverable(text);
    for fault in faults {
        let line = fault.span().map(|span| reader.line(&span));
        reader.warnings.add(line, fault.message());
    }
    let table = table.get_ref();
    if let Some((_, value)) = find(table, "layout") {
        reader.layout(value, &mut config);
    }
    // the keys of one context are put over those of both
    let mut explicit = [Vec::new(), Vec::new()];
    if let Some((_, common)) = find(table, "common") {
        reader.context(common, |reader, keys| {
            for (map, explicit) in [&mut config.driving, &mut config.walking]
                .into_iter()
                .zip(&mut explicit)
            {
                reader.keys(keys, map, explicit, false);
            }
            reader.useless_common_keys(keys);
        });
    }
    let [driving_keys, walking_keys] = &mut explicit;
    for (key, value) in table {
        match key.get_ref().as_ref() {
            "common" | "layout" => {}
            "driving" => reader.context(value, |reader, keys| {
                reader.keys(keys, &mut config.driving, driving_keys, true);
            }),
            "walking" => reader.context(value, |reader, keys| {
                reader.keys(keys, &mut config.walking, walking_keys, true);
            }),
            "mouse" => {
                let mouse = &mut config.mouse;
                reader.fields(value, |reader, key, value| match key {
                    "sensitivity" => reader.number(value, 0.01..=100.0, &mut mouse.sensitivity),
                    "invert_y" => reader.flag(value, &mut mouse.invert_y),
                    "wheel_on_controls" => reader.flag(value, &mut mouse.wheel_on_controls),
                    "repeat_interval" => reader.number(value, 0.01..=10.0, &mut mouse.repeat_interval),
                    _ => false,
                });
            }
            "cab_controls" => reader.cab_controls(value, &mut config),
            "pad" => {
                for entry in reader.list(value) {
                    let pad = reader.pad(entry);
                    config.pads.extend(pad);
                }
            }
            "desk" => reader.desk(value, &mut config.desk),
            "head_tracking" => reader.head(value, &mut config.head),
            "motion" => reader.motion(value, &mut config.motion),
            "card" => reader.card(value, &mut config.card),
            "keyboard" => reader.keyboard(value, &mut config.lock_lamps),
            "programs" => reader.programs(value, &mut config.programs),
            _ => reader.unknown(key),
        }
    }
    yield_defaults(&mut config.driving, driving_keys, &mut reader.warnings);
    yield_defaults(&mut config.walking, walking_keys, &mut reader.warnings);
    (config, reader.warnings.finish())
}

/// Takes the keys the player gave to an action away from the defaults which have them. Two actions the player gave the same
/// key keep it, so that the conflict can be shown.
fn yield_defaults(map: &mut KeyMap, explicit: &[Action], warnings: &mut Warnings) {
    for action in explicit {
        for chord in map.chords(*action).to_vec() {
            for holder in map.holders(chord) {
                if explicit.contains(&holder) {
                    continue;
                }
                map.remove(holder, chord);
                if map.chords(holder).is_empty() {
                    let (loser, winner) = (holder.name(), action.name());
                    warnings.add(
                        None,
                        format!("\"{loser}\" is left without a key, since \"{winner}\" has its default one"),
                    );
                }
            }
        }
    }
}

fn find<'t, 'a>(table: &'t DeTable<'a>, name: &str) -> Option<(&'t Key<'a>, &'t Value<'a>)> {
    table.iter().find(|(key, _)| key.get_ref() == name)
}

pub(super) fn as_number(value: &DeValue<'_>) -> Option<f64> {
    let number = match value {
        DeValue::Integer(i) => {
            let integer = i64::from_str_radix(i.as_str(), i.radix()).ok()?;
            // far beyond every range asked for, the digits lost don't matter
            integer as f64
        }
        DeValue::Float(f) => f.as_str().parse().ok()?,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

fn describe(value: &DeValue<'_>) -> String {
    match value {
        DeValue::String(text) => format!("\"{}\"", excerpt(text)),
        DeValue::Integer(i) => excerpt(i.as_str()),
        DeValue::Float(f) => excerpt(f.as_str()),
        DeValue::Boolean(b) => b.to_string(),
        other => other.type_str().to_owned(),
    }
}

/// What a binding of a gamepad says.
enum Bound {
    Action(Action),
    None,
}

pub(super) struct Reader<'t> {
    text: &'t str,
    warnings: Warnings,
}

impl Reader<'_> {
    fn line(&self, span: &Span<usize>) -> usize {
        let before = self
            .text
            .as_bytes()
            .get(..span.start)
            .unwrap_or(self.text.as_bytes());
        before.iter().filter(|b| **b == b'\n').count() + 1
    }

    pub(super) fn unexpected(&mut self, value: &Value<'_>, expected: &str) {
        let line = self.line(&value.span());
        let found = describe(value.get_ref());
        self.warnings
            .add(line, format!("expected {expected}, found {found}"));
    }

    fn unknown(&mut self, key: &Key<'_>) {
        let line = self.line(&key.span());
        self.warnings
            .add(line, format!("unknown entry \"{}\"", excerpt(key.get_ref())));
    }

    /// Goes through the entries of a table. `read` returns false for a name it doesn't know.
    pub(super) fn fields<'t, 'a>(
        &mut self,
        value: &'t Value<'a>,
        mut read: impl FnMut(&mut Self, &str, &'t Value<'a>) -> bool,
    ) {
        let Some(table) = value.get_ref().as_table() else {
            self.unexpected(value, "a table");
            return;
        };
        for (key, value) in table {
            if !read(self, key.get_ref(), value) {
                self.unknown(key);
            }
        }
    }

    fn list<'t, 'a>(&mut self, value: &'t Value<'a>) -> &'t [Value<'a>] {
        let Some(array) = value.get_ref().as_array() else {
            self.unexpected(value, "a list of tables");
            return &[];
        };
        if array.len() > MOST_ENTRIES {
            self.unexpected(value, "at most 1024 entries");
        }
        array.get(..array.len().min(MOST_ENTRIES)).unwrap_or_default()
    }

    // These return whether the name of the entry was known, which it was once they are called.

    pub(super) fn number(&mut self, value: &Value<'_>, range: RangeInclusive<f64>, to: &mut f64) -> bool {
        match as_number(value.get_ref()).filter(|n| range.contains(n)) {
            Some(number) => *to = number,
            None => self.unexpected(
                value,
                &format!("a number from {} to {}", range.start(), range.end()),
            ),
        }
        true
    }

    pub(super) fn flag(&mut self, value: &Value<'_>, to: &mut bool) -> bool {
        match value.get_ref().as_bool() {
            Some(flag) => *to = flag,
            None => self.unexpected(value, "true or false"),
        }
        true
    }

    pub(super) fn string(&mut self, value: &Value<'_>, to: &mut String) -> bool {
        match value.get_ref().as_str().filter(|s| s.len() <= 1024) {
            Some(text) => text.clone_into(to),
            None => self.unexpected(value, "a text"),
        }
        true
    }

    pub(super) fn numbers<const N: usize>(&mut self, value: &Value<'_>) -> Option<[f64; N]> {
        let array = value.get_ref().as_array();
        let numbers: Option<Vec<f64>> =
            array.and_then(|a| a.iter().map(|v| as_number(v.get_ref())).collect());
        let numbers = numbers.and_then(|n| <[f64; N]>::try_from(n).ok());
        if numbers.is_none() {
            self.unexpected(value, &format!("a list of {N} numbers"));
        }
        numbers
    }

    /// A command, or none for `"none"`. Nothing if it is neither.
    fn command(&mut self, value: &Value<'_>) -> Option<Option<Command>> {
        let name = value.get_ref().as_str();
        if name == Some("none") {
            return Some(None);
        }
        let command = name.and_then(Command::from_name);
        if command.is_none() {
            self.unexpected(value, "the name of a command");
        }
        command.map(Some)
    }

    fn context<'t, 'a>(&mut self, value: &'t Value<'a>, mut read: impl FnMut(&mut Self, &'t DeTable<'a>)) {
        self.fields(value, |reader, key, value| {
            if key != "keys" {
                return false;
            }
            match value.get_ref().as_table() {
                Some(keys) => read(reader, keys),
                None => reader.unexpected(value, "a table"),
            }
            true
        });
    }

    /// The keys of one context. Without `complain` nothing is said about faults, for a table read several times.
    fn keys(&mut self, table: &DeTable<'_>, map: &mut KeyMap, explicit: &mut Vec<Action>, complain: bool) {
        for (key, value) in table {
            let Some(action) = Action::from_name(key.get_ref()) else {
                if complain {
                    self.unknown_action(key);
                }
                continue;
            };
            if let Err(error) = map.check(action) {
                if complain {
                    let line = self.line(&key.span());
                    self.warnings.add(line, error.to_string());
                }
                continue;
            }
            if let Some(chords) = self.chords(value, complain) {
                // checked above
                let _set = map.set(action, &chords);
                if !explicit.contains(&action) {
                    explicit.push(action);
                }
            }
        }
    }

    fn unknown_action(&mut self, key: &Key<'_>) {
        let line = self.line(&key.span());
        self.warnings
            .add(line, format!("unknown action \"{}\"", excerpt(key.get_ref())));
    }

    /// Says what is wrong in the keys for both contexts, once.
    fn useless_common_keys(&mut self, table: &DeTable<'_>) {
        for (key, value) in table {
            match Action::from_name(key.get_ref()) {
                None => self.unknown_action(key),
                Some(action) if !action.takes_keys() => {
                    let line = self.line(&key.span());
                    self.warnings
                        .add(line, format!("\"{}\" can't be given by a key", action.name()));
                }
                Some(_) => {
                    self.chords(value, true);
                }
            }
        }
    }

    /// One combination of keys or a list of them.
    fn chords(&mut self, value: &Value<'_>, complain: bool) -> Option<Vec<Chord>> {
        let one = std::slice::from_ref(value);
        let values = match value.get_ref() {
            DeValue::Array(array) => array.iter().as_slice(),
            _ => one,
        };
        let mut chords = Vec::new();
        for value in values.iter().take(MOST_ENTRIES) {
            let chord = value
                .get_ref()
                .as_str()
                .and_then(|text| text.parse::<Chord>().ok());
            if chord.is_none() && complain {
                self.unexpected(value, "a key such as \"a\", \"num_+\" or \"ctrl+shift+f\"");
            }
            chords.extend(chord);
        }
        // only faults leave the default in place; an empty list is an answer
        (values.is_empty() || !chords.is_empty()).then_some(chords)
    }

    fn cab_controls(&mut self, value: &Value<'_>, config: &mut InputConfig) {
        self.fields(value, |reader, label, value| {
            let Some([left, right]) = value
                .get_ref()
                .as_array()
                .and_then(|a| a.iter().as_slice().first_chunk::<2>())
            else {
                reader.unexpected(value, "the commands for the left and the right button");
                return true;
            };
            if let (Some(left), Some(right)) = (reader.command(left), reader.command(right)) {
                let label = label.trim_end_matches(':').to_owned();
                config.cab_controls.insert(label, [left, right]);
            }
            true
        });
    }

    fn pad(&mut self, value: &Value<'_>) -> Option<PadConfig> {
        let table = value.get_ref().as_table()?;
        let mut keep_defaults = true;
        if let Some((_, value)) = find(table, "defaults") {
            self.flag(value, &mut keep_defaults);
        }
        let mut pad = PadConfig::default();
        if !keep_defaults {
            pad.axes.clear();
            pad.driving = PadMap::default();
            pad.walking = PadMap::default();
        }
        self.fields(value, |reader, key, value| {
            match key {
                "defaults" => {}
                "device" => {
                    let mut name = String::new();
                    reader.string(value, &mut name);
                    pad.device = (!name.is_empty()).then_some(name);
                }
                "axes" => reader.by_axis(value, |reader, axis, value| {
                    let mut settings = pad.axes.get(&axis).cloned().unwrap_or_default();
                    if reader.axis_settings(value, &mut settings) {
                        pad.axes.insert(axis, settings);
                    }
                }),
                "driving" => reader.pad_map(value, Context::Driving, &mut pad.driving),
                "walking" => reader.pad_map(value, Context::Walking, &mut pad.walking),
                _ => return false,
            }
            true
        });
        Some(pad)
    }

    fn by_axis<'t, 'a>(
        &mut self,
        value: &'t Value<'a>,
        mut read: impl FnMut(&mut Self, PadAxis, &'t Value<'a>),
    ) {
        self.fields(value, |reader, key, value| {
            let axis = PadAxis::from_name(key);
            if let Some(axis) = axis {
                read(reader, axis, value);
            }
            axis.is_some()
        });
    }

    /// Returns whether the settings can be used; otherwise they stay as they were.
    fn axis_settings(&mut self, value: &Value<'_>, settings: &mut AxisSettings) -> bool {
        const ANY: RangeInclusive<f64> = -1e9..=1e9;
        let mut new = settings.clone();
        self.fields(value, |reader, key, value| match key {
            "min" => reader.number(value, ANY, &mut new.calibration.min),
            "center" => reader.number(value, ANY, &mut new.calibration.center),
            "max" => reader.number(value, ANY, &mut new.calibration.max),
            "inverted" => reader.flag(value, &mut new.inverted),
            "dead_zone" => reader.number(value, 0.0..=0.9, &mut new.dead_zone),
            "saturation" => reader.number(value, 0.05..=1.0, &mut new.saturation),
            "power" | "points" | "polynomial" => {
                reader.curve(key, value, &mut new.curve);
                true
            }
            _ => false,
        });
        if !new.calibration.is_valid() {
            self.unexpected(value, "min, center and max in this order, not all the same");
            false
        } else if new.saturation <= new.dead_zone {
            self.unexpected(value, "a dead zone smaller than the saturation");
            false
        } else {
            *settings = new;
            true
        }
    }

    fn curve(&mut self, kind: &str, value: &Value<'_>, to: &mut Curve) {
        let curve = match kind {
            "power" => as_number(value.get_ref()).map(Curve::Power),
            "points" => value
                .get_ref()
                .as_array()
                .filter(|a| a.len() <= 64)
                .and_then(|a| {
                    let points: Option<Vec<_>> = a.iter().map(|point| self.numbers::<2>(point)).collect();
                    points.map(Curve::Points)
                }),
            _ => self.numbers::<6>(value).map(Curve::Polynomial),
        };
        let expected = match kind {
            "power" => "a power between 0.05 and 20",
            "points" => "2 to 64 points between 0 and 1, the first numbers rising",
            _ => "6 numbers",
        };
        match curve.filter(|c| c.fault().is_none()) {
            Some(curve) => *to = curve,
            None => self.unexpected(value, expected),
        }
    }

    fn pad_map(&mut self, value: &Value<'_>, context: Context, map: &mut PadMap) {
        self.fields(value, |reader, key, value| {
            match key {
                "buttons" => reader.fields(value, |reader, key, value| {
                    let Some(button) = PadButton::from_name(key) else {
                        return false;
                    };
                    if value.get_ref().as_str() == Some("mode") {
                        map.buttons.insert(button, ButtonBinding::Mode);
                    } else {
                        match reader.pad_action(value, context) {
                            Some(Bound::Action(action)) => {
                                map.buttons.insert(button, ButtonBinding::Action(action));
                            }
                            Some(Bound::None) => {
                                map.buttons.remove(&button);
                            }
                            None => {}
                        }
                    }
                    true
                }),
                "axes" => reader.pad_axes(value, context, None, map),
                "with" => reader.fields(value, |reader, key, value| {
                    let button = PadButton::from_name(key);
                    if button.is_some() {
                        reader.pad_axes(value, context, button, map);
                    }
                    button.is_some()
                }),
                _ => return false,
            }
            true
        });
    }

    fn pad_axes(&mut self, value: &Value<'_>, context: Context, layer: AxisLayer, map: &mut PadMap) {
        self.by_axis(value, |reader, axis, value| {
            if value.get_ref().as_str() == Some("none") {
                if let Some(layers) = map.axes.get_mut(&axis) {
                    layers.remove(&layer);
                    if layers.is_empty() {
                        map.axes.remove(&axis);
                    }
                }
            } else if let Some(binding) = reader.axis_binding(value, context) {
                map.axes.entry(axis).or_default().insert(layer, binding);
            }
        });
    }

    /// An action a button can give.
    fn pad_action(&mut self, value: &Value<'_>, context: Context) -> Option<Bound> {
        let name = value.get_ref().as_str();
        if name == Some("none") {
            return Some(Bound::None);
        }
        let action = name
            .and_then(Action::from_name)
            .filter(|a| works_as_key(*a, context));
        if action.is_none() {
            let expected = format!("an action for a button in the context \"{}\"", context.name());
            self.unexpected(value, &expected);
        }
        action.map(Bound::Action)
    }

    fn axis_binding(&mut self, value: &Value<'_>, context: Context) -> Option<AxisBinding> {
        let table = value.get_ref().as_table();
        if let Some((_, name)) = table.and_then(|t| find(t, "value")) {
            let action = name.get_ref().as_str().and_then(Action::from_name);
            let Some(action) = action.filter(|a| a.works_in(context) && a.takes_axes()) else {
                let expected = format!("an action for an axis in the context \"{}\"", context.name());
                self.unexpected(name, &expected);
                return None;
            };
            let mut number = 1.0;
            let mut inverted = false;
            let mut range = None;
            self.fields(value, |reader, key, value| match key {
                "value" => true,
                "param" => reader.number(value, 1.0..=2.0, &mut number),
                "inverted" => reader.flag(value, &mut inverted),
                "range" => {
                    range = reader.numbers(value);
                    true
                }
                _ => false,
            });
            return Some(AxisBinding::Value {
                action,
                param: if number < 2.0 { Param::First } else { Param::Second },
                inverted,
                range,
            });
        }
        if table.is_none_or(|t| find(t, "positive").is_none() && find(t, "negative").is_none()) {
            self.unexpected(
                value,
                "a table with \"value\", or with \"positive\" and \"negative\"",
            );
            return None;
        }
        let (mut positive, mut negative) = (None, None);
        self.fields(value, |reader, key, value| {
            let to = match key {
                "positive" => &mut positive,
                "negative" => &mut negative,
                _ => return false,
            };
            if let Some(Bound::Action(action)) = reader.pad_action(value, context) {
                *to = Some(action);
            }
            true
        });
        Some(AxisBinding::Pair { positive, negative })
    }

    fn desk(&mut self, value: &Value<'_>, desk: &mut DeskSettings) {
        self.fields(value, |reader, key, value| match key {
            "enabled" => reader.flag(value, &mut desk.enabled),
            "port" => reader.string(value, &mut desk.port),
            "baud" => {
                let mut baud = f64::from(desk.baud);
                reader.number(value, 50.0..=10_000_000.0, &mut baud);
                desk.baud = baud as u32;
                true
            }
            "interval" => reader.number(value, 0.0..=10.0, &mut desk.interval),
            "master" => {
                match value.get_ref().as_str() {
                    Some("off") => desk.master = MasterLever::Off,
                    Some("position") => desk.master = MasterLever::Position,
                    Some("percent") => desk.master = MasterLever::Percent,
                    _ => reader.unexpected(value, "\"off\", \"position\" or \"percent\""),
                }
                true
            }
            "second_controller" => reader.flag(value, &mut desk.second_controller),
            "train_brake" => reader.lever(value, DeskSettings::WORD, &mut desk.train_brake),
            "independent_brake" => reader.lever(value, DeskSettings::WORD, &mut desk.independent_brake),
            "dynamic_brake" => reader.lever(value, DeskSettings::BYTE, &mut desk.dynamic_brake),
            "radio_channel" => reader.flag(value, &mut desk.radio_channel),
            "radio_volume" => reader.flag(value, &mut desk.radio_volume),
            "speed_scale" => reader.number(value, 0.0..=1e6, &mut desk.speed_scale),
            "tank" => reader.gauge(value, &mut desk.tank),
            "brake_pipe" => reader.gauge(value, &mut desk.brake_pipe),
            "brake_cylinder" => reader.gauge(value, &mut desk.brake_cylinder),
            "pantograph" => reader.gauge(value, &mut desk.pantograph),
            "line_voltage" => reader.gauge(value, &mut desk.line_voltage),
            "current" => reader.gauge(value, &mut desk.current),
            "battery_voltage" => reader.gauge(value, &mut desk.battery_voltage),
            "switch" => {
                for entry in reader.list(value) {
                    let switch = reader.switch(entry);
                    desk.pins.extend(switch);
                }
                true
            }
            _ => false,
        });
    }

    /// A lever: true, false, or the numbers at its ends.
    fn lever(&mut self, value: &Value<'_>, usual: Range, to: &mut Option<Range>) -> bool {
        if let Some(present) = value.get_ref().as_bool() {
            *to = present.then_some(usual);
            return true;
        }
        let mut range = usual;
        self.fields(value, |reader, key, value| match key {
            "min" => reader.number(value, -1e6..=1e6, &mut range.min),
            "max" => reader.number(value, -1e6..=1e6, &mut range.max),
            _ => false,
        });
        if range.min == range.max {
            self.unexpected(value, "a lever with two different ends");
        } else {
            *to = Some(range);
        }
        true
    }

    fn gauge(&mut self, value: &Value<'_>, to: &mut GaugeScale) -> bool {
        self.fields(value, |reader, key, value| match key {
            "max" => reader.number(value, 1e-6..=1e9, &mut to.max),
            "output" => reader.number(value, 0.0..=65535.0, &mut to.output),
            _ => false,
        });
        true
    }

    fn switch(&mut self, value: &Value<'_>) -> Option<(u8, PinBinding)> {
        let mut pin = -1.0;
        let (mut on, mut off) = (None, None);
        let mut binding = None;
        self.fields(value, |reader, key, value| {
            match key {
                "pin" => {
                    reader.number(value, 0.0..=127.0, &mut pin);
                }
                "impulse" => binding = reader.command(value).flatten().map(PinBinding::Impulse),
                "change" => binding = reader.command(value).flatten().map(PinBinding::Change),
                "on" => on = reader.command(value).flatten(),
                "off" => off = reader.command(value).flatten(),
                _ => return false,
            }
            true
        });
        if on.is_some() || off.is_some() {
            binding = Some(PinBinding::Toggle { on, off });
        }
        let complete = binding.filter(|_| pin >= 0.0);
        if complete.is_none() {
            self.unexpected(
                value,
                "a \"pin\" with \"impulse\", \"change\", or \"on\" and \"off\"",
            );
        }
        complete.map(|b| (pin as u8, b))
    }
}
