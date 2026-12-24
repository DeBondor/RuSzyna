// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/uart.cpp
//! Home-built desks on a serial port: levers and switches in, gauges and lamps out.
//!
//! The desk sends frames of 20 bytes and gets frames of 52 bytes, both beginning with four bytes `EF`. The simulator sends one
//! frame when the connection starts, and then one after each it receives.

use crate::action::Action;
use crate::cab::CabState;
use crate::command::Command;
use crate::event::{InputEvent, Phase};
use std::io;

/// What a switch of a desk does. A pin is one bit of the frame: byte `pin / 8`, bit `pin % 8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinBinding {
    /// One command when the switch closes, another one when it opens.
    Toggle {
        /// When it closes.
        on: Option<Command>,
        /// When it opens.
        off: Option<Command>,
    },
    /// A push button: the command is pressed while it is held.
    Impulse(Command),
    /// The command is given at every change (`value` in the C++).
    Change(Command),
}

/// A range of numbers a desk uses for something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    /// The number at the lower end.
    pub min: f64,
    /// The number at the upper end, which may be the smaller one.
    pub max: f64,
}

impl Range {
    /// Where a number lies in the range, 0 to 1. The C++ lets numbers beyond the range through.
    fn fraction(self, value: f64) -> f64 {
        let fraction = (value - self.min) / (self.max - self.min);
        if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// How a measured value is turned into a number for a gauge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaugeScale {
    /// The measured value at the end of the scale.
    pub max: f64,
    /// The number sent for it, at most 65535.
    pub output: f64,
}

impl GaugeScale {
    const fn up_to(max: f64) -> Self {
        Self { max, output: 65535.0 }
    }

    fn output(self, value: f64) -> u16 {
        // rounding towards zero, as the C++; `as` keeps numbers out of range at the ends
        (value / self.max * self.output).min(self.output) as u16
    }
}

/// How the lever of the master controller is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MasterLever {
    #[default]
    /// The desk has none.
    Off,
    /// The byte is the number of the position.
    Position,
    /// The byte is the power wanted in percent, for vehicles without positions.
    Percent,
}

/// The settings of a desk, `uart…` in `eu07.ini`.
#[derive(Clone, Debug, PartialEq)]
pub struct DeskSettings {
    /// Whether the desk is to be used.
    pub enabled: bool,
    /// The serial port, such as `COM3` or `/dev/ttyUSB0`.
    pub port: String,
    /// The rate, one of [`crate::BAUD_RATES`] for most desks.
    pub baud: u32,
    /// The time between two looks at the port, in seconds.
    pub interval: f64,
    /// The master controller.
    pub master: MasterLever,
    /// Whether the desk has a second controller.
    pub second_controller: bool,
    /// The numbers the desk gives at the ends of the brake levers, if it has them.
    pub train_brake: Option<Range>,
    /// The same for the independent brake.
    pub independent_brake: Option<Range>,
    /// The same for the dynamic brake, which has one byte only.
    pub dynamic_brake: Option<Range>,
    /// Whether the desk has a switch for the radio channel.
    pub radio_channel: bool,
    /// Whether the desk has a knob for the volume of the radio.
    pub radio_volume: bool,
    /// The number sent for 1 km/h.
    pub speed_scale: f64,
    /// Pressures are in MPa here, as in `eu07.ini`; voltages in V and currents in A.
    pub tank: GaugeScale,
    /// The brake pipe.
    pub brake_pipe: GaugeScale,
    /// The brake cylinder.
    pub brake_cylinder: GaugeScale,
    /// The air of the pantographs.
    pub pantograph: GaugeScale,
    /// The voltage of the line.
    pub line_voltage: GaugeScale,
    /// The three ammeters.
    pub current: GaugeScale,
    /// The voltage of the battery.
    pub battery_voltage: GaugeScale,
    /// The switches, with the numbers of their pins.
    pub pins: Vec<(u8, PinBinding)>,
}

impl DeskSettings {
    /// The range of a lever read as two bytes.
    pub const WORD: Range = Range {
        min: 0.0,
        max: 65535.0,
    };
    /// The range of a lever read as one byte.
    pub const BYTE: Range = Range { min: 0.0, max: 255.0 };
    /// The number of pins a frame has room for.
    pub const PINS: u8 = 128;
}

impl Default for DeskSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: String::new(),
            baud: 115_200,
            interval: 0.0,
            master: MasterLever::Position,
            second_controller: true,
            train_brake: Some(Self::WORD),
            independent_brake: Some(Self::WORD),
            dynamic_brake: None,
            radio_channel: false,
            radio_volume: false,
            speed_scale: 1.0,
            tank: GaugeScale::up_to(10.0),
            brake_pipe: GaugeScale::up_to(10.0),
            brake_cylinder: GaugeScale::up_to(10.0),
            pantograph: GaugeScale::up_to(10.0),
            line_voltage: GaugeScale::up_to(100_000.0),
            current: GaugeScale::up_to(10_000.0),
            battery_voltage: GaugeScale::up_to(150.0),
            pins: Vec::new(),
        }
    }
}

/// What the gauges and lamps of a desk show (`TTrain::state_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeskState {
    /// While the game is paused the speedometer shows 0.
    pub paused: bool,
    /// In km/h.
    pub velocity: f64,
    /// Pressures in bar.
    pub reservoir_pressure: f64,
    /// The brake pipe.
    pub pipe_pressure: f64,
    /// The brake cylinder.
    pub brake_pressure: f64,
    /// The air of the pantographs.
    pub pantograph_pressure: f64,
    /// In V and A.
    pub hv_voltage: f64,
    /// The three ammeters.
    pub hv_current: [f64; 3],
    /// The battery, in V.
    pub lv_voltage: f64,
    /// The way travelled, in km.
    pub distance: f64,
    /// The cab the player is in: 1 the front one, 2 the rear one, 0 none, when the lamp keeps showing the last one.
    pub cab: u8,
    /// The channel of the radio.
    pub radio_channel: u8,
    /// The time and date in the simulator.
    pub time: DeskTime,
    /// The lamps lit.
    pub lamps: Lamps,
    /// The lamp which tells that the converter is off. The frames have no place for it.
    pub converter_off: bool,
    /// It is a multiple unit, whose desk has that lamp in place of the one of the overloaded converter.
    pub is_multiple_unit: bool,
}

/// A moment, as the desk gets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeskTime {
    /// The year.
    pub year: u16,
    /// 1 to 12.
    pub month: u16,
    /// 1 to 31.
    pub day: u16,
    /// 0 to 23.
    pub hour: u16,
    /// 0 to 59.
    pub minute: u16,
    /// 0 to 59.
    pub second: u16,
    /// 0 to 999.
    pub millisecond: u16,
}

macro_rules! lamps {
    ($($name:ident $byte:literal $bit:literal;)*) => {
        /// The lamps of a desk. Each has its bit in the frame.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct Lamps {
            $(#[doc = concat!("Byte ", $byte, ", bit ", $bit, ".")] pub $name: bool,)*
        }

        impl Lamps {
            /// The bytes 2 to 6 of the frame, counted without its beginning.
            fn bytes(&self) -> [u8; 5] {
                let mut bytes = [0; 5];
                $(bytes[$byte - 2] |= u8::from(self.$name) << $bit;)*
                bytes
            }
        }
    };
}

lamps! {
    epbrake_enabled 2 0;
    ventilator_overload 2 1;
    motor_overload_threshold 2 2;
    emergency_brake 2 3;
    lock_pipe 2 4;
    direction_forward 2 5;
    direction_backward 2 6;
    coupled_hv_voltage_relays 3 0;
    door_left_allowed 3 1;
    door_left_opened 3 2;
    door_right_allowed 3 3;
    door_right_opened 3 4;
    door_step_allowed 3 5;
    battery 3 6;
    radio_message 3 7;
    train_heating 4 0;
    motor_resistors 4 1;
    wheelslip 4 2;
    alerter 4 6;
    shp 4 7;
    motor_connectors 5 0;
    converter_overload 5 2;
    ground_relay 5 3;
    motor_overload 5 4;
    line_breaker 5 5;
    compressor_overload 5 6;
    recorder_braking 6 3;
    recorder_power 6 4;
    radio_stop 6 5;
    spring_brake_active 6 6;
    alerter_sound 6 7;
}

const PREAMBLE: [u8; 4] = [0xEF; 4];
/// The size of the frame to the desk.
pub const OUTPUT_FRAME: usize = 52;
/// What a frame from the desk holds after its beginning.
const PAYLOAD: usize = 16;
type Payload = [u8; PAYLOAD];

/// The frame which shows a state. `rear_cab` lights the lamp of the rear cab.
fn output_frame(state: &DeskState, rear_cab: bool, settings: &DeskSettings) -> [u8; OUTPUT_FRAME] {
    const MPA: f64 = 0.1;
    let s = settings;
    let time = state.time;
    let speed = if state.paused {
        0
    } else {
        (state.velocity * s.speed_scale) as u16
    };
    let [flags2, flags3, flags4, flags5, flags6] = state.lamps.bytes();
    let [current1, current2, current3] = state.hv_current.map(|c| s.current.output(c));
    let months = time
        .year
        .saturating_sub(1)
        .wrapping_mul(12)
        .wrapping_add(time.month.saturating_sub(1));
    let day_minutes = time.day.saturating_sub(1).wrapping_mul(1440);
    let minutes = day_minutes
        .wrapping_add(time.hour.wrapping_mul(60))
        .wrapping_add(time.minute);
    let milliseconds = time.second.wrapping_mul(1000).wrapping_add(time.millisecond);
    // in steps of 0.1 m, starting over after 429 thousand km
    let odometer = ((state.distance * 10000.0).max(0.0) as u64 & 0xFFFF_FFFF) as u32;

    let mut frame = Vec::with_capacity(OUTPUT_FRAME);
    frame.extend(PREAMBLE);
    frame.extend(speed.to_le_bytes());
    frame.extend([flags2, flags3, flags4, flags5, flags6 | u8::from(rear_cab) << 2]);
    for word in [
        s.brake_cylinder.output(state.brake_pressure * MPA),
        s.brake_pipe.output(state.pipe_pressure * MPA),
        s.tank.output(state.reservoir_pressure * MPA),
        s.line_voltage.output(state.hv_voltage),
        current1,
        current2,
        current3,
        months,
        minutes,
        milliseconds,
    ] {
        frame.extend(word.to_le_bytes());
    }
    frame.extend(odometer.to_le_bytes());
    frame.extend(s.battery_voltage.output(state.lv_voltage).to_le_bytes());
    frame.push(state.radio_channel);
    frame.extend(s.pantograph.output(state.pantograph_pressure * MPA).to_le_bytes());
    let mut full = [0; OUTPUT_FRAME];
    for (to, from) in full.iter_mut().zip(frame) {
        *to = from;
    }
    full
}

/// Finds the frames in what a desk sends.
#[derive(Clone, Debug, Default)]
struct Receiver {
    buffer: Vec<u8>,
    /// Whether the last frame began where the one before it ended.
    in_sync: bool,
}

impl Receiver {
    /// Takes in bytes and returns the frames they complete.
    ///
    /// After bytes which belong to no frame, the next frame found is left out, as in the C++: four bytes `EF` may stand
    /// within a frame too, and only their coming back at the right distance shows the beginning.
    fn receive(&mut self, bytes: &[u8]) -> Vec<Payload> {
        self.buffer.extend(bytes);
        let mut frames = Vec::new();
        let mut rest = self.buffer.as_slice();
        while rest.len() >= PREAMBLE.len() {
            if !rest.starts_with(&PREAMBLE) {
                self.in_sync = false;
                rest = &rest[1..];
                continue;
            }
            let Some((payload, after)) = rest[PREAMBLE.len()..].split_first_chunk::<PAYLOAD>() else {
                break;
            };
            if self.in_sync {
                frames.push(*payload);
            }
            self.in_sync = true;
            rest = after;
        }
        self.buffer = rest.to_vec();
        frames
    }
}

/// An open connection to a desk. Nothing here waits: reading gives what has come, writing leaves the bytes to be sent.
pub trait DeskPort {
    /// The bytes which came since the last call, none if there are none. An error means that the connection is lost.
    fn read(&mut self) -> io::Result<Vec<u8>>;
    /// Sends bytes.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Whether everything written has gone out.
    fn is_idle(&self) -> bool;
}

/// Something that opens connections, such as [`crate::SerialPorts`] or a test.
pub trait DeskPorts {
    /// Opens a port.
    fn open(&mut self, port: &str, baud: u32) -> io::Result<Box<dyn DeskPort>>;
}

/// What happened to the connection since the last poll, for the log and the window of the desk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeskNotice {
    /// The first frame came in.
    Connected { port: String },
    /// The port can't be opened or was lost. Told once, then tried again in silence every second.
    Failed { port: String, reason: String },
}

/// The pause between attempts to connect, in seconds.
const RETRY: f64 = 1.0;

/// The connection to a desk at work.
pub(crate) struct Desk {
    settings: DeskSettings,
    ports: Box<dyn DeskPorts>,
    port: Option<Box<dyn DeskPort>>,
    receiver: Receiver,
    since_poll: f64,
    since_attempt: f64,
    failure_told: bool,
    success_told: bool,
    /// Whether the desk has yet to answer the last frame.
    awaiting: bool,
    /// The last frame acted on. Switches act when they differ from it.
    last: Payload,
    rear_cab: bool,
    power: Option<f64>,
}

impl std::fmt::Debug for Desk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let connected = self.port.is_some();
        f.debug_struct("Desk")
            .field("settings", &self.settings)
            .field("connected", &connected)
            .finish()
    }
}

impl Desk {
    pub(crate) fn new(settings: DeskSettings, ports: Box<dyn DeskPorts>) -> Self {
        Self {
            settings,
            ports,
            port: None,
            receiver: Receiver::default(),
            since_poll: f64::INFINITY,
            since_attempt: f64::INFINITY,
            failure_told: false,
            success_told: false,
            awaiting: false,
            last: [0; PAYLOAD],
            rear_cab: false,
            power: None,
        }
    }

    pub(crate) fn is_connected(&self) -> bool {
        self.port.is_some() && self.success_told
    }

    /// The power the lever asks for, 0 to 1, with [`MasterLever::Percent`].
    pub(crate) fn power(&self) -> Option<f64> {
        self.power
    }

    /// Reads the levers and shows the state. Without a state (no vehicle) or while `listening` is false the levers do nothing;
    /// switches moved in the meantime act afterwards.
    pub(crate) fn poll(
        &mut self,
        real_dt: f64,
        listening: bool,
        state: Option<&DeskState>,
        cab: &CabState,
        out: &mut Vec<InputEvent>,
    ) -> Option<DeskNotice> {
        self.since_poll += real_dt;
        self.since_attempt += real_dt;
        if !self.settings.enabled || self.since_poll < self.settings.interval {
            return None;
        }
        self.since_poll = 0.0;
        let name = self.settings.port.clone();
        let result = self.exchange(listening, state, cab, out);
        match result {
            Ok(got_frame) => {
                if !got_frame || self.success_told {
                    return None;
                }
                self.success_told = true;
                self.failure_told = false;
                Some(DeskNotice::Connected { port: name })
            }
            Err(error) => {
                self.port = None;
                self.success_told = false;
                self.power = None;
                let reason = error.to_string();
                let told = std::mem::replace(&mut self.failure_told, true);
                (!told).then_some(DeskNotice::Failed { port: name, reason })
            }
        }
    }

    fn exchange(
        &mut self,
        listening: bool,
        state: Option<&DeskState>,
        cab: &CabState,
        out: &mut Vec<InputEvent>,
    ) -> io::Result<bool> {
        if self.port.is_none() {
            if self.since_attempt < RETRY {
                return Ok(false);
            }
            self.since_attempt = 0.0;
            self.port = Some(self.ports.open(&self.settings.port, self.settings.baud)?);
            self.awaiting = false;
            // the first frame of a new connection is taken if nothing stands before it
            self.receiver = Receiver {
                in_sync: true,
                ..Receiver::default()
            };
        }
        let Some(port) = &mut self.port else {
            return Ok(false);
        };
        let frames = self.receiver.receive(&port.read()?);
        if !frames.is_empty() {
            self.awaiting = false;
        }
        if let Some(state) = state {
            if state.cab > 0 {
                // going from a cab to the engine room doesn't change the lamp
                self.rear_cab = state.cab == 2;
            }
            if !self.awaiting && port.is_idle() {
                port.write(&output_frame(state, self.rear_cab, &self.settings))?;
                self.awaiting = true;
            }
        }
        if listening && state.is_some() {
            for frame in &frames {
                self.act(frame, cab, out);
            }
        }
        Ok(!frames.is_empty())
    }

    fn act(&mut self, frame: &Payload, cab: &CabState, out: &mut Vec<InputEvent>) {
        let is_on = |payload: &Payload, pin: u8| {
            payload
                .get(usize::from(pin / 8))
                .is_some_and(|byte| byte & (1 << (pin % 8)) != 0)
        };
        for (pin, binding) in &self.settings.pins {
            let on = is_on(frame, *pin);
            if on == is_on(&self.last, *pin) {
                continue;
            }
            let (command, phase) = match *binding {
                PinBinding::Toggle { on: closed, off } => (if on { closed } else { off }, Phase::Press),
                PinBinding::Impulse(command) => {
                    (Some(command), if on { Phase::Press } else { Phase::Release })
                }
                PinBinding::Change(command) => (Some(command), Phase::Press),
            };
            out.extend(command.map(|c| InputEvent::new(c, phase)));
        }
        self.levers(frame, cab, out);
        self.last = *frame;
    }

    /// The levers are sent with every frame, whether they moved or not, as in the C++: the vehicle may need several attempts
    /// to follow, and the desk always tells how things really stand.
    fn levers(&mut self, frame: &Payload, cab: &CabState, out: &mut Vec<InputEvent>) {
        let s = &self.settings;
        let [
            _,
            _,
            _,
            _,
            _,
            _,
            master,
            second,
            train0,
            train1,
            local0,
            local1,
            radio,
            dynamic,
            _,
            _,
        ] = *frame;
        let mut set = |command: Command, value: f64| out.push(InputEvent::value(command, [value, 0.0]));
        self.power = None;
        match s.master {
            MasterLever::Off => {}
            MasterLever::Position => set(Command::MasterControllerSet, f64::from(master)),
            MasterLever::Percent => {
                let power = f64::from(master) * 0.01;
                let last = f64::from(cab.master_positions);
                let position = if power > 0.01 {
                    1.0 + (last - 1.0) * power
                } else {
                    f64::from(master)
                };
                set(Command::MasterControllerSet, position);
                self.power = Some(power);
            }
        }
        if s.second_controller {
            set(Command::SecondControllerSet, f64::from(second.cast_signed()));
        }
        if let Some(range) = s.train_brake {
            let raw = u16::from_le_bytes([train0, train1]);
            set(Command::TrainBrakeSet, range.fraction(f64::from(raw)));
        }
        if let Some(range) = s.independent_brake {
            let raw = u16::from_le_bytes([local0, local1]);
            set(Command::IndependentBrakeSet, range.fraction(f64::from(raw)));
        }
        if s.radio_channel {
            set(Command::RadioChannelSet, f64::from(radio & 0xF));
        }
        if s.radio_volume {
            set(Command::RadioVolumeSet, f64::from(radio >> 4) / 15.0);
        }
        if let Some(range) = s.dynamic_brake {
            set(
                Command::DynamicBrakeControllerSet,
                range.fraction(f64::from(dynamic)),
            );
        }
    }

    /// Ends what the buttons of the desk started; those still held act again when the desk is listened to.
    pub(crate) fn let_go(&mut self, out: &mut Vec<InputEvent>) {
        self.power = None;
        for (pin, binding) in &self.settings.pins {
            let Some(byte) = self.last.get_mut(usize::from(pin / 8)) else {
                continue;
            };
            let mask = 1 << (pin % 8);
            if let PinBinding::Impulse(command) = binding
                && *byte & mask != 0
            {
                out.push(InputEvent::new(Action::from(*command), Phase::Release));
                *byte &= !mask;
            }
        }
    }
}

impl Drop for Desk {
    /// Darkens the desk.
    fn drop(&mut self) {
        if let Some(port) = &mut self.port {
            let mut frame = [0; OUTPUT_FRAME];
            for (to, from) in frame.iter_mut().zip(PREAMBLE) {
                *to = from;
            }
            // if that fails there is nobody left to tell
            let _lost = port.write(&frame);
        }
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
