// SPDX-License-Identifier: MPL-2.0
//! Turns the keyboard, the mouse, gamepads, joysticks and home-built desks into what the player wants to do.
//!
//! An [`Action`] is a [`Command`] of the simulator, as MaSzyna has them, or a [`PlayerAction`] of a player with a body. What a
//! key means depends on the [`Context`]: at the controls D moves the reverser, on foot it steps to the right. The bindings are
//! in an [`InputConfig`], which reads and writes TOML and takes over the files of MaSzyna.
//!
//! [`Input`] puts the devices together. The application tells it what the window reports and polls it once for each picture:
//!
//! ```
//! use rsz_input::{CabState, Command, Context, Input, InputConfig, Key, Tick};
//!
//! let (config, warnings) = InputConfig::from_toml("driving.keys.batterytoggle = 'ctrl+b'");
//! assert!(warnings.is_empty());
//! let mut input = Input::new(config);
//! input.set_context(Context::Driving);
//! input.key(Key::from_code("ControlLeft").unwrap(), true); // the name winit gives the key
//! input.key(Key::B, true);
//! let tick = Tick { dt: 0.016, real_dt: 0.016 };
//! let events = input.poll(tick, &[], &CabState::default(), None);
//! assert_eq!(events[0].action, Command::BatteryToggle.into());
//! ```
//!
//! Nothing here opens a file, a window or a device by itself. Gamepads come from a [`PadSource`] ([`GilrsPads`]) and desks are
//! reached through [`DeskPorts`] ([`SerialPorts`]) and [`CardPorts`] ([`UsbCards`]), so tests do without either. The network is used only by [`HeadTracking`],
//! which listens to this computer alone unless told otherwise, and by [`MotionPlatform`], which sends to the address the player
//! typed. Both are off until the player switches them on.

mod action;
mod axis;
mod bindings;
mod cab;
mod cab_controls;
mod capture;
mod card_link;
mod command;
mod command_text;
mod config;
mod defaults;
mod desk;
mod detent;
mod device_ini;
mod drag;
mod event;
mod gamepad;
mod head;
mod include;
mod input;
mod key;
mod key_mapper;
mod keyboard;
mod keyboard_file;
mod keyboard_ini;
mod layout;
mod lock_lamps;
mod motion;
mod motion_link;
mod mouse;
mod movement;
mod opentrack;
#[cfg(feature = "devices")]
mod pads;
mod pokeys;
mod programs;
mod scroll;
#[cfg(feature = "devices")]
mod serial;
mod text;
#[cfg(feature = "devices")]
mod usb_card;
mod warning;
mod wheel;
pub mod xr;

pub use action::{Action, Context, PlayerAction};
pub use axis::{AxisSettings, Calibration, CalibrationRecorder, Curve, DEFAULT_DEAD_ZONE, Param};
pub use bindings::{BindError, Conflict, ConflictKind, KeyMap, OnConflict, Overlap, overlaps};
pub use cab::{CabState, UniversalControl};
pub use cab_controls::{cab_control, cab_control_names};
pub use capture::{Captured, KeyCapture, PadCapture, PadControl};
pub use command::{Command, CommandInfo, Group, Mode, Response, Target};
pub use config::{InputConfig, MouseSettings, UpdateError};
pub use defaults::{MASZYNA_KEYS, default_keys, default_pad};
pub use desk::{
    DeskNotice, DeskPort, DeskPorts, DeskSettings, DeskState, DeskTime, GaugeScale, Lamps, MasterLever,
    OUTPUT_FRAME, PinBinding, Range,
};
pub use detent::{KeyDetent, LAP_POSITION, MouseDetent};
pub use device_ini::{
    read_card_settings, read_desk_settings, read_gamepad_ini, read_head_settings, read_motion_settings,
    read_mouse_ini, read_uart_ini,
};
pub use drag::{DragDirection, toggled};
pub use event::{ContinuousCommands, InputEvent, Phase};
pub use gamepad::{
    AxisBinding, AxisLayer, ButtonBinding, PadAxis, PadButton, PadConfig, PadMap, PadSource, PadState,
};
pub use head::{HeadAxes, HeadPose, HeadSettings, HeadSource, HeadTracker, HeadTracking};
pub use include::IniFile;
pub use input::{Input, Tick};
pub use key::{Chord, Key, Modifiers, UnknownKey};
pub use key_mapper::{Answer, KeyChange, KeyMapper, KeyRow, Mapped};
pub use keyboard_file::{KeyboardFile, KeyboardFileError};
pub use keyboard_ini::{IniBinding, KeyboardIni};
pub use layout::KeyLayout;
pub use lock_lamps::LockLamps;
pub use motion::{
    MOTION_PACKET, MotionCalculator, MotionFault, MotionPacket, MotionProtocol, MotionSettings, MotionState,
};
pub use motion_link::{MotionError, MotionLink, MotionPlatform, MotionStatus};
pub use mouse::{MouseButton, PickRequest};
pub use opentrack::{OPENTRACK_PORT, OpenTrack, decode_opentrack};
#[cfg(feature = "devices")]
pub use pads::{GilrsPads, PadError};
pub use pokeys::{
    CARD_LEVERS, CARD_NEEDLES, Card, CardOutput, CardPacket, CardPort, CardPorts, CardSettings, Factors,
};
pub use programs::{PROGRAMS_PORT, ProgramSettings};
#[cfg(feature = "devices")]
pub use serial::{BAUD_RATES, SerialPorts};
pub use text::{Language, Text};
#[cfg(feature = "devices")]
pub use usb_card::UsbCards;
pub use warning::Warning;
pub use wheel::steps_of;
