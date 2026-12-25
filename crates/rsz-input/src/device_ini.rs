// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/drivermouseinput.cpp (recall_bindings), input/gamepadinput.cpp (recall_bindings), utilities/uart.cpp (recall_bindings), utilities/Globals.cpp (uart, headtrack, motiontelemetry)
//! The player's files for the mouse, the gamepad and the desk: `eu07_input-mouse.ini`, `eu07_input-gamepad.ini`,
//! `eu07_input-uart.ini` and the `uart…`, `headtrack` and `motiontelemetry` entries of `eu07.ini`.

use crate::action::{Action, Context};
use crate::axis::Param;
use crate::bindings::KeyMap;
use crate::command::Command;
use crate::desk::{DeskSettings, GaugeScale, MasterLever, PinBinding, Range};
use crate::gamepad::{AxisBinding, ButtonBinding, PadAxis, PadButton, PadMap, works_as_key};
use crate::head::{HeadAxes, HeadSettings, HeadSource};
use crate::key::{Chord, Key};
use crate::keyboard_ini::numbered_lines;
use crate::lock_lamps::LockLamps;
use crate::motion::{MotionProtocol, MotionSettings};
use crate::pokeys::{CARD_LEVERS, CARD_NEEDLES, CardSettings, Factors};
use crate::warning::{Warning, Warnings, decode, excerpt};
use std::str::FromStr;

/// The text without `//` and `/* */` comments, with all its line ends.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("//").into_iter().chain(rest.find("/*")).min() {
        let (before, comment) = rest.split_at(start);
        out.push_str(before);
        if comment.starts_with("//") {
            let end = comment.find(['\n', '\r']).unwrap_or(comment.len());
            rest = comment.split_at(end).1;
        } else {
            let end = comment.find("*/").map_or(comment.len(), |end| end + 2);
            let (skipped, after) = comment.split_at(end);
            out.push(' ');
            out.extend(skipped.chars().filter(|c| matches!(c, '\n' | '\r')));
            rest = after;
        }
    }
    out + rest
}

/// The words of a line, one after another.
struct Entry<'a> {
    line: usize,
    /// What the line is about, for messages.
    subject: String,
    words: std::str::SplitAsciiWhitespace<'a>,
}

impl Entry<'_> {
    fn word(&mut self) -> Option<String> {
        self.words.next().map(str::to_ascii_lowercase)
    }

    /// The next word as a command. A missing or an unknown one is reported; `none` isn't.
    fn command(&mut self, warnings: &mut Warnings) -> Option<Command> {
        let Some(name) = self.word() else {
            warnings.add(
                self.line,
                format!("{} didn't specify associated command(s)", self.subject),
            );
            return None;
        };
        let command = Command::from_name(&name);
        if command.is_none() && name != "none" {
            let name = excerpt(&name);
            warnings.add(
                self.line,
                format!("{} specified unknown command, \"{name}\"", self.subject),
            );
        }
        command
    }

    /// The same, for a command which a key or a button can give.
    fn key_command(&mut self, warnings: &mut Warnings) -> Option<Action> {
        let action = Action::from(self.command(warnings)?);
        let works = works_as_key(action, Context::Driving);
        if !works {
            warnings.add(
                self.line,
                format!(
                    "\"{}\" needs a value and can't be given by {}",
                    action.name(),
                    self.subject
                ),
            );
        }
        works.then_some(action)
    }
}

/// The lines which have a word, with the first word taken as the subject.
fn entries<'a>(text: &'a str, device: &'a str) -> impl Iterator<Item = (String, Entry<'a>)> {
    numbered_lines(text).filter_map(move |(line, content)| {
        let mut words = content.split_ascii_whitespace();
        let first = words.next()?.to_ascii_lowercase();
        let subject = format!("{device} binding for {}", excerpt(&first));
        Some((first, Entry { line, subject, words }))
    })
}

/// Reads `eu07_input-mouse.ini` into the keys of the seat: `wheel` with the commands for turning it up and down.
pub fn read_mouse_ini(bytes: &[u8], map: &mut KeyMap) -> Vec<Warning> {
    let mut warnings = Warnings::default();
    let text = without_comments(&decode(bytes, &mut warnings));
    for (point, mut entry) in entries(&text, "Mouse") {
        if point != "wheel" {
            continue;
        }
        for key in [Key::WheelUp, Key::WheelDown] {
            let Some(action) = entry.key_command(&mut warnings) else {
                continue;
            };
            let mut wheel = vec![(action, Chord::plain(key))];
            if let Action::Command(command) = action {
                // Shift turns the fast one, as it did for the default
                wheel.extend(command.fast().map(|fast| (fast.into(), Chord::shift(key))));
            }
            for holder in [Chord::plain(key), Chord::shift(key)].map(|chord| (map.holders(chord), chord)) {
                for action in holder.0 {
                    map.remove(action, holder.1);
                }
            }
            for (action, chord) in wheel {
                // checked by `key_command`, and nobody has the key any more
                let _added = map.add(action, chord, crate::OnConflict::Take);
            }
        }
    }
    warnings.finish()
}

/// Reads `eu07_input-gamepad.ini`, the bindings at the controls.
///
/// `axis2 value viewturn x mode1 3state trainbrakeincrease trainbrakedecrease` binds an axis, by itself and while the
/// button 1 is held; `button1 mode 1` makes a button such a one; `button8 impulse alerteracknowledge` binds a button.
pub fn read_gamepad_ini(bytes: &[u8]) -> (PadMap, Vec<Warning>) {
    let mut warnings = Warnings::default();
    let text = without_comments(&decode(bytes, &mut warnings));
    let mut map = PadMap::default();
    for (point, mut entry) in entries(&text, "Gamepad") {
        if let Some(axis) = PadAxis::from_name(&point) {
            read_axis(axis, &mut entry, &mut map, &mut warnings);
        } else if let Some(button) = PadButton::from_name(&point) {
            let Some(kind) = entry.word() else {
                warnings.add(entry.line, format!("{} is empty", entry.subject));
                continue;
            };
            // The word before the command may be anything, and the number after `mode` has no effect: the bindings of the
            // axes name the button.
            let binding = if kind == "mode" {
                Some(ButtonBinding::Mode)
            } else {
                entry.key_command(&mut warnings).map(ButtonBinding::Action)
            };
            if let Some(binding) = binding {
                map.buttons.insert(button, binding);
            }
        } else {
            let point = excerpt(&point);
            warnings.add(
                entry.line,
                format!("expected \"axis\" or \"button\" with a number, found \"{point}\""),
            );
        }
    }
    (map, warnings.finish())
}

fn read_axis(axis: PadAxis, entry: &mut Entry<'_>, map: &mut PadMap, warnings: &mut Warnings) {
    let mut layer = None;
    while let Some(word) = entry.word() {
        if let Some(mode) = word.strip_prefix("mode") {
            match mode.parse() {
                Ok(button) => layer = Some(PadButton(button)),
                Err(_) => warnings.add(
                    entry.line,
                    format!(
                        "expected \"mode\" with the number of a button, found \"{}\"",
                        excerpt(&word)
                    ),
                ),
            }
            continue;
        }
        let binding = match word.as_str() {
            "value" | "value_invert" => {
                let command = entry.command(warnings);
                let param = match entry.word().as_deref() {
                    Some("y" | "2") => Param::Second,
                    _ => Param::First,
                };
                let Some(action) = command.map(Action::from) else {
                    continue;
                };
                if !action.takes_axes() {
                    warnings.add(entry.line, format!("\"{}\" takes no value", action.name()));
                    continue;
                }
                AxisBinding::Value {
                    action,
                    param,
                    inverted: word == "value_invert",
                    range: None,
                }
            }
            "3state" => AxisBinding::Pair {
                positive: entry.key_command(warnings),
                negative: entry.key_command(warnings),
            },
            other => {
                let other = excerpt(other);
                warnings.add(
                    entry.line,
                    format!("{} specified unknown control type, \"{other}\"", entry.subject),
                );
                continue;
            }
        };
        map.axes.entry(axis).or_default().insert(layer, binding);
    }
}

/// Reads `eu07_input-uart.ini`, the switches of a desk: `7 impulse alerteracknowledge`, `9 toggle converterenable
/// converterdisable`. The settings of the connection are in `eu07.ini`; see [`read_desk_settings`].
pub fn read_uart_ini(bytes: &[u8]) -> (Vec<(u8, PinBinding)>, Vec<Warning>) {
    let mut warnings = Warnings::default();
    let text = without_comments(&decode(bytes, &mut warnings));
    let mut pins = Vec::new();
    for (pin, mut entry) in entries(&text, "Uart") {
        let Some(number) = pin.parse().ok().filter(|p| *p < DeskSettings::PINS) else {
            // the C++ reads beyond the end of the frame then
            warnings.add(
                entry.line,
                format!("expected a pin from 0 to 127, found \"{}\"", excerpt(&pin)),
            );
            continue;
        };
        let kind = entry.word().unwrap_or_default();
        let binding = match kind.as_str() {
            "toggle" => Some(PinBinding::Toggle {
                on: entry.command(&mut warnings),
                off: entry.command(&mut warnings),
            }),
            "impulse" => entry.command(&mut warnings).map(PinBinding::Impulse),
            "value" => entry.command(&mut warnings).map(PinBinding::Change),
            _ => {
                let kind = excerpt(&kind);
                warnings.add(
                    entry.line,
                    format!("{} specified unknown control type, \"{kind}\"", entry.subject),
                );
                None
            }
        };
        pins.extend(binding.map(|b| (number, b)));
    }
    (pins, warnings.finish())
}

/// The words of a line of `eu07.ini`. Between quotes a word may have anything in it.
fn quoted_words(line: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t', ';', ',']);
        if let Some(quoted) = rest.strip_prefix('"') {
            let (word, after) = quoted.split_once('"').unwrap_or((quoted, ""));
            words.push(word);
            rest = after;
        } else if rest.is_empty() {
            return words;
        } else {
            let end = rest.find([' ', '\t', ';', ',']).unwrap_or(rest.len());
            let (word, after) = rest.split_at(end);
            words.push(word);
            rest = after;
        }
    }
}

/// The words of `eu07.ini` with their lines.
struct Tokens<'a> {
    words: std::iter::Peekable<Box<dyn Iterator<Item = (usize, &'a str)> + 'a>>,
    line: usize,
    warnings: Warnings,
}

impl<'a> Tokens<'a> {
    fn new(text: &'a str, warnings: Warnings) -> Self {
        let words = numbered_lines(text)
            .flat_map(|(line, content)| quoted_words(content).into_iter().map(move |word| (line, word)));
        let words: Box<dyn Iterator<Item = (usize, &'a str)> + 'a> = Box::new(words);
        Self {
            words: words.peekable(),
            line: 1,
            warnings,
        }
    }

    fn next(&mut self) -> Option<&'a str> {
        let (line, word) = self.words.next()?;
        self.line = line;
        Some(word)
    }

    /// Reads a value into `to`, which stays as it was if there is none.
    fn read<T: FromStr>(&mut self, to: &mut T, expected: &str) {
        let word = self.next().unwrap_or_default();
        match word.parse() {
            Ok(value) => *to = value,
            Err(_) => self.warnings.add(
                self.line,
                format!("expected {expected}, found \"{}\"", excerpt(word)),
            ),
        }
    }

    fn number(&mut self, to: &mut f64) {
        let mut value = *to;
        self.read(&mut value, "a number");
        if value.is_finite() {
            *to = value;
        }
    }

    fn range(&mut self, to: &mut Range) {
        self.number(&mut to.min);
        self.number(&mut to.max);
    }

    fn scale(&mut self, to: &mut GaugeScale) {
        self.number(&mut to.max);
        self.number(&mut to.output);
    }

    /// Three axes. A negative number means none.
    fn axes(&mut self) -> [Option<PadAxis>; 3] {
        [(); 3].map(|()| {
            let mut number = -1;
            self.read::<i32>(&mut number, "the number of an axis");
            u8::try_from(number).ok().map(PadAxis)
        })
    }

    fn factors(&mut self, to: &mut [f64; 3]) {
        for factor in to {
            self.number(factor);
            *factor = factor.clamp(-1e3, 1e3);
        }
    }

    fn flag(&mut self) -> bool {
        self.next().is_some_and(is_yes)
    }
}

fn is_yes(word: &str) -> bool {
    ["yes", "true", "1"]
        .iter()
        .any(|yes| word.eq_ignore_ascii_case(yes))
}

/// Reads the settings of the desk from `eu07.ini`, passing over everything else in it. Without a `uart` entry the desk is
/// off. The switches are in a file of their own; see [`read_uart_ini`].
pub fn read_desk_settings(bytes: &[u8]) -> (DeskSettings, Vec<Warning>) {
    let mut settings = DeskSettings::default();
    let mut warnings = Warnings::default();
    let text = without_comments(&decode(bytes, &mut warnings));
    let mut tokens = Tokens::new(&text, warnings);
    let mut percent = false;
    let mut master = true;
    // the ranges are kept while a lever is switched off, since the entries come in any order
    let (mut train, mut independent) = (DeskSettings::WORD, DeskSettings::WORD);
    while let Some(word) = tokens.next() {
        match word.to_ascii_lowercase().as_str() {
            "uart" => {
                settings.enabled = true;
                settings.port = tokens.next().unwrap_or_default().to_owned();
                tokens.read(&mut settings.baud, "a baud rate");
                tokens.number(&mut settings.interval);
            }
            "uarttune" => {
                tokens.range(&mut train);
                tokens.range(&mut independent);
                for scale in [
                    &mut settings.tank,
                    &mut settings.brake_pipe,
                    &mut settings.brake_cylinder,
                    &mut settings.pantograph,
                    &mut settings.line_voltage,
                    &mut settings.current,
                    &mut settings.battery_voltage,
                ] {
                    tokens.scale(scale);
                }
            }
            "uarttachoscale" => tokens.number(&mut settings.speed_scale),
            "uartfeature" => master = read_features(&mut tokens, &mut settings),
            "uartmainpercentage" => percent = tokens.flag(),
            _ => {}
        }
    }
    settings.master = match (master, percent) {
        (false, _) => MasterLever::Off,
        (true, false) => MasterLever::Position,
        (true, true) => MasterLever::Percent,
    };
    settings.train_brake = settings.train_brake.map(|_| train);
    settings.independent_brake = settings.independent_brake.map(|_| independent);
    (settings, tokens.warnings.finish())
}

/// Reads the joystick for head tracking from `eu07.ini`: its name, whether the screen is a window, and an axis and a factor for
/// each movement and turn. Without a `headtrack` entry head tracking is off. What MaSzyna doesn't have, such as smoothing and
/// limits, stays as usual.
pub fn read_head_settings(bytes: &[u8]) -> (HeadSettings, Vec<Warning>) {
    let mut settings = HeadSettings::default();
    let mut warnings = Warnings::default();
    let text = without_comments(&decode(bytes, &mut warnings));
    let mut tokens = Tokens::new(&text, warnings);
    while let Some(word) = tokens.next() {
        if !word.eq_ignore_ascii_case("headtrack") {
            continue;
        }
        let mut axes = HeadAxes {
            device: tokens.next().unwrap_or_default().to_owned(),
            ..HeadAxes::default()
        };
        settings.window = tokens.flag();
        axes.movement = tokens.axes();
        tokens.factors(&mut settings.movement_scale);
        // there in the order of pitch, roll and yaw
        let [pitch, roll, yaw] = tokens.axes();
        axes.rotation = [yaw, pitch, roll];
        let mut factors = [1.0; 3];
        tokens.factors(&mut factors);
        let [pitch, roll, yaw] = factors;
        settings.rotation_scale = [yaw, pitch, roll];
        settings.enabled = !axes.device.is_empty();
        settings.source = HeadSource::Joystick(axes);
    }
    (settings, tokens.warnings.finish())
}

/// Reads the motion platform from `eu07.ini`. The settings stay switched off, whatever the file says: sending to an address
/// needs the word of the player, who sees it here for the first time.
pub fn read_motion_settings(bytes: &[u8]) -> (MotionSettings, Vec<Warning>) {
    let mut settings = MotionSettings::default();
    let mut warnings = Warnings::default();
    let text = without_comments(&decode(bytes, &mut warnings));
    let mut tokens = Tokens::new(&text, warnings);
    while let Some(word) = tokens.next() {
        if !word.eq_ignore_ascii_case("motiontelemetry") {
            continue;
        }
        // anything but "tcp" is UDP there
        settings.protocol = match tokens.next() {
            Some("tcp") => MotionProtocol::Tcp,
            _ => MotionProtocol::Udp,
        };
        tokens
            .next()
            .unwrap_or_default()
            .clone_into(&mut settings.address);
        tokens.read(&mut settings.port, "a port");
        tokens.number(&mut settings.interval);
        settings.interval = settings.interval.clamp(0.0, 10.0);
        settings.gravity = tokens.flag();
        settings.forward_from_position = tokens.flag();
        settings.sideways_from_position = tokens.flag();
        tokens.number(&mut settings.bump_scale);
        settings.bump_scale = settings.bump_scale.clamp(-1e3, 1e3);
    }
    (settings, tokens.warnings.finish())
}

/// Reads what a PoKeys55 card and the lamps of the keyboard do from `eu07.ini`: `feedbackmode`, `calibratein`, `calibrateout`,
/// `calibrateoutmaxvalues` and `pwm`. Without a `feedbackmode` the lamps of the keyboard are left alone, which the original doesn't do.
pub fn read_card_settings(bytes: &[u8]) -> (CardSettings, LockLamps, Vec<Warning>) {
    let mut card = CardSettings::default();
    let mut lamps = LockLamps::Off;
    let mut warnings = Warnings::default();
    let text = without_comments(&decode(bytes, &mut warnings));
    let mut tokens = Tokens::new(&text, warnings);
    // `calibrate5din` and `calibrate5dout` have all six factors, the others the first four
    let row = |tokens: &mut Tokens<'_>, count: usize| -> Factors {
        let mut factors = [0.0; 6];
        for factor in factors.iter_mut().take(count) {
            tokens.number(factor);
        }
        factors
    };
    while let Some(word) = tokens.next() {
        let word = word.to_ascii_lowercase();
        match word.as_str() {
            "feedbackmode" => {
                let mut mode = 0_i32;
                tokens.read(&mut mode, "the number of a mode");
                card.enabled = mode == 4;
                lamps = match mode {
                    1 => LockLamps::Resistors,
                    2 => LockLamps::Shp,
                    _ => LockLamps::Off,
                };
                if mode == 3 {
                    let line = tokens.line;
                    let text = "a desk on the printer port needs a driver of its own and isn't supported";
                    tokens.warnings.add(line, text);
                }
            }
            "calibratein" | "calibrate5din" => {
                // the inputs from the fourth on have no use in the original either
                let mut input = CARD_LEVERS;
                tokens.read(&mut input, "the number of an input");
                let factors = row(&mut tokens, if word == "calibratein" { 4 } else { 6 });
                if let Some(own) = card.levers.get_mut(input) {
                    *own = factors;
                }
            }
            "calibrateout" | "calibrate5dout" => {
                let mut output = CARD_NEEDLES;
                tokens.read(&mut output, "the number of an output");
                let factors = row(&mut tokens, if word == "calibrateout" { 4 } else { 6 });
                if let Some(own) = card.needles.get_mut(output) {
                    *own = factors;
                }
            }
            "calibrateoutmaxvalues" => {
                for end in &mut card.ends {
                    tokens.number(end);
                }
            }
            "pwm" => {
                let (mut needle, mut output) = (CARD_NEEDLES, CARD_NEEDLES);
                tokens.read(&mut needle, "the number of a needle");
                tokens.read(&mut output, "the number of an output");
                match (card.outputs.get_mut(needle), u8::try_from(output)) {
                    (Some(own), Ok(output)) if usize::from(output) < CARD_NEEDLES => *own = output,
                    // the C++ writes beyond the end of its table then
                    _ => tokens
                        .warnings
                        .add(tokens.line, "expected two numbers from 0 to 6"),
                }
            }
            _ => {}
        }
    }
    (card, lamps, tokens.warnings.finish())
}

/// Reads which levers a desk has: names joined by `|`, or in older files four times yes or no. Returns whether it has a
/// master controller.
fn read_features(tokens: &mut Tokens<'_>, settings: &mut DeskSettings) -> bool {
    const NAMES: [&str; 7] = [
        "main",
        "scnd",
        "train",
        "local",
        "radiovolume",
        "radiochannel",
        "dynamicbrake",
    ];
    let first = tokens.next().unwrap_or_default().to_ascii_lowercase();
    let by_name = first == "none" || first.contains('|') || NAMES.contains(&first.as_str());
    let has: [bool; 7] = if by_name {
        for name in first.split('|').filter(|n| *n != "none" && !NAMES.contains(n)) {
            tokens
                .warnings
                .add(tokens.line, format!("unknown lever \"{}\"", excerpt(name)));
        }
        NAMES.map(|name| first.split('|').any(|n| n == name))
    } else {
        let old = [is_yes(&first), tokens.flag(), tokens.flag(), tokens.flag()];
        let [main, second, train, local] = old;
        // the old form says nothing about the others, so they stay
        let others = [
            settings.radio_volume,
            settings.radio_channel,
            settings.dynamic_brake.is_some(),
        ];
        let [volume, channel, dynamic] = others;
        [main, second, train, local, volume, channel, dynamic]
    };
    let [main, second, train, local, volume, channel, dynamic] = has;
    settings.second_controller = second;
    settings.train_brake = train.then_some(DeskSettings::WORD);
    settings.independent_brake = local.then_some(DeskSettings::WORD);
    settings.dynamic_brake = dynamic.then_some(DeskSettings::BYTE);
    settings.radio_volume = volume;
    settings.radio_channel = channel;
    main
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::InputConfig;
    use crate::defaults::default_keys;
    use Command as C;
    use proptest::prelude::*;

    #[test]
    fn comments_go_and_lines_stay() {
        let text = "a // b\r\nc /* d\ne */ f\n/* open";
        assert_eq!(without_comments(text), "a \r\nc  \n f\n ");
    }

    #[test]
    fn the_wheel_gets_other_commands() {
        let mut map = default_keys(Context::Driving);
        let warnings = read_mouse_ini(
            b"wheel secondcontrollerincrease secondcontrollerdecrease",
            &mut map,
        );
        assert_eq!(warnings, []);
        let turned = |chord: Chord| map.resolve(chord.key, chord.modifiers);
        assert_eq!(
            turned(Chord::plain(Key::WheelUp)),
            Some(C::SecondControllerIncrease.into())
        );
        assert_eq!(
            turned(Chord::shift(Key::WheelDown)),
            Some(C::SecondControllerDecreaseFast.into())
        );
        assert_eq!(map.conflicts(), []);
        let warnings = read_mouse_ini(b"\nwheel nonsense", &mut map);
        assert_eq!(
            warnings.iter().map(|w| w.line).collect::<Vec<_>>(),
            [Some(2), Some(2)]
        );
    }

    #[test]
    fn a_gamepad_file_is_read() {
        let file =
            b"axis1 value_invert movehorizontal y mode0 3state hornlowactivate none mode2 value viewturn 1\n\
            button0 mode 0 // hold\n\
            button8 impulse alerteracknowledge\n\
            button9 impulse trainbrakeset\n\
            axis2 slide viewturn\n\
            lever1 value viewturn\n";
        let (map, warnings) = read_gamepad_ini(file);
        let value = |action: C, param, inverted| AxisBinding::Value {
            action: action.into(),
            param,
            inverted,
            range: None,
        };
        let expected = [
            (None, value(C::MoveHorizontal, Param::Second, true)),
            (
                Some(PadButton(0)),
                AxisBinding::Pair {
                    positive: Some(C::HornLowActivate.into()),
                    negative: None,
                },
            ),
            (Some(PadButton(2)), value(C::ViewTurn, Param::First, false)),
        ];
        assert_eq!(map.axes, [(PadAxis(1), expected.into())].into());
        let buttons = [
            (PadButton(0), ButtonBinding::Mode),
            (PadButton(8), ButtonBinding::Action(C::AlerterAcknowledge.into())),
        ];
        assert_eq!(map.buttons, buttons.into());
        let lines: Vec<_> = warnings.iter().filter_map(|w| w.line).collect();
        assert_eq!(lines, [4, 5, 5, 6]);
        assert_eq!(map.faults(Context::Driving), []);
    }

    #[test]
    fn the_switches_of_a_desk_are_read() {
        let file =
            b"1 impulse linebreakeropen\n9 toggle converterenable converterdisable\n5 value radiotoggle\n\
            128 impulse linebreakeropen\n3 lever linebreakeropen\n4 toggle batteryenable\n";
        let (pins, warnings) = read_uart_ini(file);
        let toggle = |on, off| PinBinding::Toggle { on: Some(on), off };
        let expected = [
            (1, PinBinding::Impulse(C::LineBreakerOpen)),
            (9, toggle(C::ConverterEnable, Some(C::ConverterDisable))),
            (5, PinBinding::Change(C::RadioToggle)),
            (4, toggle(C::BatteryEnable, None)),
        ];
        assert_eq!(pins, expected);
        assert_eq!(
            warnings.iter().filter_map(|w| w.line).collect::<Vec<_>>(),
            [4, 5, 6]
        );
    }

    #[test]
    fn the_connection_of_a_desk_is_read() {
        let file = b"width 1920 // uart COM9 1 1\nuart /dev/ttyUSB0 57600 0.05\n\
            uarttune 10 20 30 40 1 2 3 4 5 6 7 8 9 10 11 12 13 14\nuarttachoscale 2.5\n\
            uartfeature main|train|dynamicbrake|radiochannel\nuartmainpercentage yes\n";
        let (settings, warnings) = read_desk_settings(file);
        let scale = |max, output| GaugeScale { max, output };
        let expected = DeskSettings {
            enabled: true,
            port: "/dev/ttyUSB0".into(),
            baud: 57600,
            interval: 0.05,
            master: MasterLever::Percent,
            second_controller: false,
            train_brake: Some(Range { min: 10.0, max: 20.0 }),
            independent_brake: None,
            dynamic_brake: Some(DeskSettings::BYTE),
            radio_channel: true,
            radio_volume: false,
            speed_scale: 2.5,
            tank: scale(1.0, 2.0),
            brake_pipe: scale(3.0, 4.0),
            brake_cylinder: scale(5.0, 6.0),
            pantograph: scale(7.0, 8.0),
            line_voltage: scale(9.0, 10.0),
            current: scale(11.0, 12.0),
            battery_voltage: scale(13.0, 14.0),
            pins: vec![],
        };
        assert_eq!((settings, warnings), (expected, vec![]));
    }

    #[test]
    fn the_old_form_of_the_levers_is_read() {
        let (settings, _) = read_desk_settings(b"uartfeature yes no 1 0");
        assert_eq!(
            (settings.master, settings.second_controller),
            (MasterLever::Position, false)
        );
        assert!(settings.train_brake.is_some() && settings.independent_brake.is_none());
        let (settings, _) = read_desk_settings(b"uartfeature none");
        assert_eq!(settings.master, MasterLever::Off);
        assert!(!read_desk_settings(b"fullscreen yes").0.enabled);
    }

    #[test]
    fn head_tracking_of_maszyna_is_read() {
        let (settings, warnings) = read_head_settings(
            b"width 1\nheadtrack \"vJoy Device\" yes 0 1 -1 0.5 -0.25 1 4 5 3 1.5 1 2.5 // mine\nheight 2\n",
        );
        assert_eq!(warnings, []);
        assert!(settings.enabled && settings.window);
        let axis = |number| Some(PadAxis(number));
        let axes = HeadAxes {
            device: "vJoy Device".into(),
            movement: [axis(0), axis(1), None],
            rotation: [axis(3), axis(4), axis(5)],
        };
        assert_eq!(settings.source, HeadSource::Joystick(axes));
        assert_eq!(settings.movement_scale, [0.5, -0.25, 1.0]);
        assert_eq!(settings.rotation_scale, [2.5, 1.5, 1.0]);
        assert_eq!(read_head_settings(b"width 1"), (HeadSettings::default(), vec![]));
        let (_, warnings) = read_head_settings(b"\nheadtrack joy yes x");
        assert_eq!(warnings[0].line, Some(2));
    }

    #[test]
    fn a_motion_platform_of_maszyna_is_read_but_not_switched_on() {
        let (settings, warnings) =
            read_motion_settings(b"motiontelemetry tcp 127.0.0.1 4123 0.02 yes no yes 0.5\npause yes");
        assert_eq!(warnings, []);
        let expected = MotionSettings {
            enabled: false,
            protocol: MotionProtocol::Tcp,
            address: "127.0.0.1".into(),
            port: 4123,
            interval: 0.02,
            gravity: true,
            forward_from_position: false,
            sideways_from_position: true,
            bump_scale: 0.5,
        };
        assert_eq!(settings, expected);
        let (_, warnings) = read_motion_settings(b"motiontelemetry udp here 99999");
        assert!(warnings[0].text.contains("99999"), "{warnings:?}");
    }

    proptest! {
        #[test]
        fn any_words_are_taken(words in proptest::collection::vec(prop_oneof![
            Just("axis1"), Just("mode"), Just("mode3"), Just("3state"), Just("value"), Just("button4"), Just("\n"), Just("/*"),
            Just("//"), Just("*/"), Just("wheel"), Just("hornlowactivate"), Just("trainbrakeset"), Just("7"), Just("toggle"),
            Just("uart"), Just("uarttune"), Just("uartfeature"), Just("|"),
            Just("headtrack"), Just("motiontelemetry"), Just("\""), Just("1e300"), Just("-1"), Just("ż"), Just("nan"),
        ], 0..80)) {
            let bytes = words.join(" ").into_bytes();
            let mut map = default_keys(Context::Driving);
            read_mouse_ini(&bytes, &mut map);
            prop_assert_eq!(read_gamepad_ini(&bytes).0.faults(Context::Driving), vec![]);
            read_uart_ini(&bytes);
            read_desk_settings(&bytes);
            let mut config = InputConfig::default();
            config.head = read_head_settings(&bytes).0;
            config.motion = read_motion_settings(&bytes).0;
            prop_assert_eq!(InputConfig::from_toml(&config.to_toml()), (config, vec![]));
        }
    }

    #[test]
    fn a_card_is_read() {
        let text =
            b"feedbackmode 4\ncalibratein 0 -2 8 0 0\ncalibrate5din 2 0 1 0 0 0 0.5\ncalibratein 5 1 2 3 4\n\
            calibrateout 6 0.1 0.9 0 0\ncalibrateoutmaxvalues 10 10 10 5000 400 400 200\npwm 0 1\npwm 9 9";
        let (card, lamps, warnings) = read_card_settings(text);
        assert!(card.enabled);
        assert_eq!(lamps, LockLamps::Off);
        assert_eq!(card.levers[0], [-2.0, 8.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(card.levers[2], [0.0, 1.0, 0.0, 0.0, 0.0, 0.5]);
        assert_eq!(card.needles[6][..2], [0.1, 0.9]);
        assert_eq!((card.ends[3], card.outputs[0]), (5000.0, 1));
        assert_eq!(warnings.iter().map(|w| w.line).collect::<Vec<_>>(), [Some(8)]);
        let mode = |text: &[u8]| read_card_settings(text).1;
        assert_eq!(mode(b"feedbackmode 1"), LockLamps::Resistors);
        assert_eq!(mode(b"feedbackmode 2"), LockLamps::Shp);
        let (card, _, warnings) = read_card_settings(b"feedbackmode 3");
        assert!(!card.enabled && warnings.len() == 1);
        assert_eq!(read_card_settings(b"width 800").1, LockLamps::Off);
    }
}
