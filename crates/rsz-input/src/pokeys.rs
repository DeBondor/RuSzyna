// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): Console/PoKeys55.cpp, Console/Console.cpp, vehicle/cab/update.cpp (updateFeedbackGauges, brakeHandleFromConsole)
//! Desks with a PoKeys55 card: lamps and needles out, the levers of the controller and of two brakes in.
//!
//! The card is a USB device which takes and gives packets of 64 bytes. What is said to it is here; how the bytes get there is a
//! [`CardPort`]: a [`crate::UsbCards`] for a real one, or a stand-in. The switches of such a desk don't come this way: the card is a
//! keyboard for them, as in the original.

use crate::desk::DeskState;
use std::io;

/// A packet with the number of its report before it, which is always 0 and doesn't go over the wire.
pub type CardPacket = [u8; 65];

/// An open card. Nothing here waits long.
pub trait CardPort {
    /// Sends a packet.
    fn write(&mut self, packet: &CardPacket) -> io::Result<()>;
    /// The next packet the card sent, nothing if none came yet.
    fn read(&mut self) -> io::Result<Option<CardPacket>>;
}

/// Something that opens cards.
pub trait CardPorts: Send {
    /// Opens the first card there is.
    fn open(&mut self) -> io::Result<Box<dyn CardPort>>;
}

/// The factors of a polynomial, from that of the constant on.
pub type Factors = [f64; 6];

/// The number of levers a card can have in the simulator: train brake, independent brake, controller.
pub const CARD_LEVERS: usize = 3;
/// The number of needles: main reservoir, brake pipe, brake cylinder, high voltage, two ammeters, speed.
pub const CARD_NEEDLES: usize = 7;

/// The settings of a desk with a card: `calibratein`, `calibrateout`, `calibrateoutmaxvalues` and `pwm` in `eu07.ini`.
#[derive(Clone, Debug, PartialEq)]
pub struct CardSettings {
    /// Whether the card is to be used (`feedbackmode 4`).
    pub enabled: bool,
    /// How what is measured at a lever becomes its position. A lever whose second factor is 0 isn't there.
    pub levers: [Factors; CARD_LEVERS],
    /// How the share of a needle becomes the strength of its output, by the number of the output.
    pub needles: [Factors; CARD_NEEDLES],
    /// The values at the ends of the needles, by the number of the output. With 0 the value itself is the share.
    pub ends: [f64; CARD_NEEDLES],
    /// The output of each needle, from 0: pins 22 to 17, and 6 for the analogue one at pin 43.
    pub outputs: [u8; CARD_NEEDLES],
}

impl Default for CardSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            levers: [[0.0; 6]; CARD_LEVERS],
            needles: [[0.0, 1.0, 0.0, 0.0, 0.0, 0.0]; CARD_NEEDLES],
            ends: [0.0; CARD_NEEDLES],
            outputs: [0, 1, 2, 3, 4, 5, 6],
        }
    }
}

fn polynomial(factors: &Factors, value: f64) -> f64 {
    factors.iter().rev().fold(0.0, |sum, factor| sum * value + factor)
}

impl CardSettings {
    /// The position of a lever, 0 to 1, for what its input measures, 0 to 1. Nothing for one which isn't there.
    pub fn lever(&self, lever: usize, measured: f64) -> Option<f64> {
        let factors = self.levers.get(lever).filter(|factors| factors[1] != 0.0)?;
        let value = polynomial(factors, measured);
        // the calibration gives the handle of the train brake from -2 to 6 and that of the independent one from 0 to 10
        let position = match lever {
            0 => (value + 2.0) / 8.0,
            1 => value / 10.0,
            _ => value,
        };
        position.is_finite().then(|| position.clamp(0.0, 1.0))
    }

    /// The output of a needle and its strength, 0 to 4095, for a value.
    fn needle(&self, needle: usize, value: f64) -> Option<(usize, u16)> {
        let output = usize::from(*self.outputs.get(needle)?);
        let (factors, end) = (self.needles.get(output)?, *self.ends.get(output)?);
        let share = if end > 0.0 {
            value.clamp(0.0, end) / end
        } else {
            value
        };
        // The C++ cuts the lowest bits out of whatever comes, so that a needle beyond its end starts anew; here it stays at the end.
        let strength = (0.5 + 4095.0 * polynomial(factors, share)).clamp(0.0, 4095.0);
        Some((output, strength as u16))
    }
}

/// The pin of each lamp of the card, by the bit it has in the C++.
const LAMP_PINS: [u8; 15] = [23, 24, 32, 25, 27, 29, 30, 28, 33, 26, 31, 34, 52, 53, 16];

/// The lamps of a state by their bits.
pub(crate) fn lamp_bits(state: &DeskState) -> u16 {
    let lamps = &state.lamps;
    let converter = if state.is_multiple_unit {
        state.converter_off
    } else {
        lamps.converter_overload
    };
    let all = [
        lamps.shp,
        lamps.alerter,
        lamps.motor_resistors,
        lamps.line_breaker,
        lamps.motor_overload,
        lamps.motor_connectors,
        lamps.wheelslip,
        converter,
        lamps.compressor_overload,
        lamps.ventilator_overload,
        lamps.motor_overload_threshold,
        lamps.train_heating,
        lamps.recorder_braking,
        lamps.recorder_power,
        lamps.alerter_sound,
    ];
    all.iter()
        .enumerate()
        .fold(0, |bits, (bit, lit)| bits | u16::from(*lit) << bit)
}

/// What a card is to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CardOutput {
    lamps: u16,
    /// The strengths of the outputs, 0 to 4095.
    outputs: [u16; CARD_NEEDLES],
}

impl CardOutput {
    /// For a state of the cab.
    pub fn of(state: &DeskState, settings: &CardSettings) -> Self {
        let [first, second, _] = state.hv_current;
        let speed = if state.paused { 0.0 } else { state.velocity };
        let values = [
            state.reservoir_pressure,
            state.pipe_pressure,
            state.brake_pressure,
            state.hv_voltage,
            second,
            first,
            speed,
        ];
        let mut outputs = [0; CARD_NEEDLES];
        for (needle, value) in values.into_iter().enumerate() {
            if let Some((output, strength)) = settings.needle(needle, value)
                && let Some(own) = outputs.get_mut(output)
            {
                *own = strength;
            }
        }
        Self {
            lamps: lamp_bits(state),
            outputs,
        }
    }
}

const SET_PIN: u8 = 0x40;
const SET_ANALOG: u8 = 0x41;
const READ_PINS: u8 = 0x31;
const READ_ANALOG: u8 = 0x3A;
const SET_PULSES: u8 = 0xCB;
/// The length of the pulses of the needles, in steps of 1/12 of a microsecond.
const PERIOD: u32 = 4096;
/// The analogue output, counted from 0.
const ANALOG_PIN: u8 = 43 - 1;
/// So many times in a row nothing may come before the card counts as lost.
const MOST_TRIES: u32 = 10;
/// Older answers thrown away in one go.
const MOST_OLD: usize = 64;

/// What is done next, one after another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Turn {
    #[default]
    Pulses,
    Analog,
    Pins,
    Speed,
}

/// The talk with a card.
#[derive(Debug, Default)]
pub struct Card {
    request: u8,
    last_command: u8,
    turn: Turn,
    tries: u32,
    lamps: Option<u16>,
    levers: Option<[f32; CARD_NEEDLES]>,
    pins: u32,
}

impl Card {
    fn send(&mut self, port: &mut dyn CardPort, command: u8, parts: [u8; 3], rest: &[u8]) -> io::Result<()> {
        self.request = self.request.wrapping_add(1);
        self.last_command = command;
        let [first, second, third] = parts;
        let mut packet = [0; 65];
        let head = [0, 0xBB, command, first, second, third, 0, self.request];
        let sum = head.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
        let bytes = head.into_iter().chain([sum]).chain(rest.iter().copied());
        for (to, from) in packet.iter_mut().zip(bytes) {
            *to = from;
        }
        port.write(&packet)
    }

    /// The answer to the last request, if it is there.
    fn answer(&self, port: &mut dyn CardPort) -> io::Result<Option<CardPacket>> {
        for _ in 0..MOST_OLD {
            match port.read()? {
                // the card confirms the lamps too, and nobody waits for that
                Some(packet) if packet[7] != self.request || packet[2] != self.last_command => {}
                found => return Ok(found),
            }
        }
        Ok(None)
    }

    /// One turn: the lamps which changed, then the next of the needles, the levers, the pins and the speedometer. An error means that
    /// the card has to be opened anew.
    pub fn update(&mut self, port: &mut dyn CardPort, output: &CardOutput) -> io::Result<()> {
        let changed = self.lamps.map_or(u16::MAX, |lamps| lamps ^ output.lamps);
        for (bit, pin) in LAMP_PINS.into_iter().enumerate() {
            if changed >> bit & 1 != 0 {
                let lit = (output.lamps >> bit & 1) as u8;
                self.send(port, SET_PIN, [pin - 1, lit, 0], &[])?;
            }
        }
        self.lamps = Some(output.lamps);
        let [.., analog] = output.outputs;
        match self.turn {
            Turn::Pulses => {
                // which of the outputs are used, their strengths, and the length of a pulse
                let mut rest = vec![0x3F];
                let strengths = output.outputs.iter().take(CARD_NEEDLES - 1);
                rest.extend(strengths.flat_map(|strength| u32::from(*strength).to_le_bytes()));
                rest.extend(PERIOD.to_le_bytes());
                self.send(port, SET_PULSES, [1, 0, 0], &rest)?;
                self.go_to(Turn::Analog);
            }
            Turn::Analog => {
                if let Some(answer) = self.ask(port, READ_ANALOG)? {
                    let input = |at: usize| {
                        let bytes = [21 - 2 * at, 22 - 2 * at].map(|place| answer[place]);
                        f32::from(u16::from_be_bytes(bytes)) / 4095.0
                    };
                    self.levers = Some(std::array::from_fn(input));
                    self.go_to(Turn::Pins);
                }
            }
            Turn::Pins => {
                if let Some(answer) = self.ask(port, READ_PINS)? {
                    self.pins = u32::from_le_bytes([answer[3], answer[4], answer[5], answer[6]]);
                    self.go_to(Turn::Speed);
                }
            }
            Turn::Speed => {
                let bytes = [(analog >> 4) as u8, (analog << 4) as u8];
                self.send(port, SET_ANALOG, [ANALOG_PIN, bytes[0], bytes[1]], &[])?;
                self.go_to(Turn::Pulses);
            }
        }
        if self.tries >= MOST_TRIES {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the card doesn't answer"));
        }
        Ok(())
    }

    fn go_to(&mut self, turn: Turn) {
        self.turn = turn;
        self.tries = 0;
    }

    /// Asks, or takes the answer if it was asked already.
    fn ask(&mut self, port: &mut dyn CardPort, command: u8) -> io::Result<Option<CardPacket>> {
        if self.last_command != command {
            // a lamp switched in between has a number of its own, so the question comes again
            self.send(port, command, [0; 3], &[])?;
            return Ok(None);
        }
        let answer = self.answer(port)?;
        if answer.is_none() {
            self.tries += 1;
        }
        Ok(answer)
    }

    /// What the seven inputs measured last, 0 to 1, from pin 47 down to pin 41. Nothing before the first answer.
    pub fn measured(&self) -> Option<[f32; CARD_NEEDLES]> {
        self.levers
    }

    /// The states of the first 32 pins. The simulator has no use for them, as in the original.
    pub fn pins(&self) -> u32 {
        self.pins
    }
}

#[cfg(test)]
#[path = "pokeys_tests.rs"]
mod tests;
