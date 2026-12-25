// SPDX-License-Identifier: MPL-2.0
//! Gamepads, joysticks, desks, head tracking and motion platforms, for a screen on which the player sees what is connected and
//! changes what it does. What the devices are and do is the business of `rsz-input`; the settings are in its `keys.toml`.
//!
//! Looking at what is connected opens no serial port and sends nothing anywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use rsz_input::{
    Action, AxisBinding, BAUD_RATES, ButtonBinding, Context, GilrsPads, HeadSource, InputConfig,
    MotionProtocol, PadAxis, PadButton, PadCapture, PadConfig, PadControl, PadMap, PadSource, PadState,
    Param, SerialPorts,
};
use serde::{Deserialize, Serialize};

use crate::settings::keys::{Place, name};
use crate::text::{Level, Message, Notice, Result, say};

/// How often a pad is looked at while a button is waited for.
const LOOK: Duration = Duration::from_millis(15);
/// Nobody presses anything for so long: the waiting ends by itself.
const PATIENCE: Duration = Duration::from_secs(20);
const LONGEST_NAME: usize = 200;

/// Where the devices come from. Tests and pictures bring their own, so that they open none.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum DeviceSource {
    /// Those of this computer.
    #[default]
    Computer,
    /// These ones: gamepads by name, and the names of serial ports.
    Given {
        /// The gamepads.
        pads: Vec<PadState>,
        /// The serial ports.
        ports: Vec<String>,
    },
}

impl DeviceSource {
    fn open(&self) -> Result<Box<dyn PadSource>, Notice> {
        match self {
            Self::Given { pads, .. } => Ok(Box::new(Still(pads.clone()))),
            Self::Computer => match GilrsPads::new() {
                Ok(pads) => Ok(Box::new(pads)),
                Err(error) => Err(Notice {
                    level: Level::Warning,
                    message: say!("devices.no_pads", reason = error.to_string()),
                }),
            },
        }
    }

    fn ports(&self) -> Vec<String> {
        match self {
            Self::Given { ports, .. } => ports.clone(),
            Self::Computer => SerialPorts::names().unwrap_or_default(),
        }
    }
}

struct Still(Vec<PadState>);

impl PadSource for Still {
    fn pads(&mut self) -> Vec<PadState> {
        self.0.clone()
    }
}

/// Something a button or an axis can do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadAction {
    /// What to choose it by.
    pub action: String,
    /// What it is called.
    pub name: Message,
}

/// A button with what it does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadButtonRow {
    /// What to change it by, as `south`.
    pub button: String,
    /// What it is called.
    pub name: Message,
    /// What it does. Nothing for one without use.
    pub action: Option<PadAction>,
    /// It gives the axes another meaning while it is held.
    pub shift: bool,
    /// It isn't as it was at first.
    pub changed: bool,
}

/// An axis with what it does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PadAxisRow {
    /// What to change it by, as `left_y`.
    pub axis: String,
    /// What it is called.
    pub name: Message,
    /// The button which has to be held for it.
    pub with: Option<Message>,
    /// What it does, in words.
    pub does: Message,
    /// It is turned around.
    pub inverted: bool,
    /// How far it has to move to count, 0 to 1.
    pub dead_zone: f64,
}

/// A gamepad, a joystick, or the settings for all which have none of their own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PadView {
    /// As the device calls itself. Nothing for the settings of all others.
    pub device: Option<String>,
    /// It is there now.
    pub connected: bool,
    /// It has settings of its own.
    pub own: bool,
    /// Its buttons.
    pub buttons: Vec<PadButtonRow>,
    /// Its axes.
    pub axes: Vec<PadAxisRow>,
}

/// A home-built desk on a serial port.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskView {
    /// The game opens it.
    pub enabled: bool,
    /// Its port, as `COM3`.
    pub port: String,
    /// The rate of its port.
    pub baud: u32,
    /// How many of its switches do something.
    pub switches: usize,
    /// The ports of this computer.
    pub ports: Vec<String>,
    /// The rates to choose from.
    pub bauds: Vec<u32>,
}

/// Head tracking.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadView {
    /// The head moves the view.
    pub enabled: bool,
    /// The port it is heard on. Nothing when a joystick stands for the head.
    pub port: Option<u16>,
    /// Other computers and phones are heard, too.
    pub from_network: bool,
    /// The world is seen as through a window.
    pub window: bool,
}

/// A motion platform.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionView {
    /// The game sends to it.
    pub enabled: bool,
    /// The address of its program.
    pub address: String,
    /// The port of its program.
    pub port: u16,
    /// By TCP and not by UDP.
    pub tcp: bool,
}

/// All devices, for a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DevicesView {
    /// Whether these are the meanings at the controls or on foot.
    pub place: Place,
    /// The gamepads which are there, then those which were, then the settings for all others.
    pub pads: Vec<PadView>,
    /// What a button can do.
    pub actions: Vec<PadAction>,
    /// The desk.
    pub desk: DeskView,
    /// Head tracking.
    pub head: HeadView,
    /// The motion platform.
    pub motion: MotionView,
    /// What the player should know.
    pub notices: Vec<Notice>,
}

/// A change of a device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeviceChange {
    /// Another meaning for a button. Whoever changes a device gives it settings of its own.
    Button {
        /// The device, or nothing for all without settings of their own.
        #[serde(default)]
        device: Option<String>,
        /// The button, as `south` or `button17`.
        button: String,
        /// What it is to do; nothing for no use.
        #[serde(default)]
        action: Option<String>,
        /// It gives the axes another meaning while it is held, and does nothing else.
        #[serde(default)]
        shift: bool,
    },
    /// How an axis is read.
    Axis {
        /// The device, or nothing for all without settings of their own.
        #[serde(default)]
        device: Option<String>,
        /// The axis, as `left_y`.
        axis: String,
        /// Turns it around.
        #[serde(default)]
        inverted: Option<bool>,
        /// How far it has to move to count, 0 to 0.9.
        #[serde(default)]
        dead_zone: Option<f64>,
    },
    /// Forgets the settings of a device.
    ResetPad {
        /// The device, or nothing for all without settings of their own.
        #[serde(default)]
        device: Option<String>,
    },
    /// Changes the desk. What is left out stays.
    Desk {
        /// Open it in the game.
        #[serde(default)]
        enabled: Option<bool>,
        /// The port.
        #[serde(default)]
        port: Option<String>,
        /// The rate.
        #[serde(default)]
        baud: Option<u32>,
    },
    /// Changes head tracking. What is left out stays.
    Head {
        /// The head moves the view.
        #[serde(default)]
        enabled: Option<bool>,
        /// The port to hear OpenTrack on.
        #[serde(default)]
        port: Option<u16>,
        /// The world is seen as through a window.
        #[serde(default)]
        window: Option<bool>,
    },
    /// Changes the motion platform. What is left out stays.
    Motion {
        /// Send to it.
        #[serde(default)]
        enabled: Option<bool>,
        /// The address of its program.
        #[serde(default)]
        address: Option<String>,
        /// The port of its program.
        #[serde(default)]
        port: Option<u16>,
    },
}

/// What was moved while a button was waited for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadPress {
    /// The device.
    pub device: String,
    /// The button, or nothing for an axis.
    pub button: Option<String>,
    /// The axis, or nothing for a button.
    pub axis: Option<String>,
    /// What it is called.
    pub name: Message,
}

fn button_name(button: PadButton) -> Message {
    let key = match button {
        PadButton::SOUTH => "pad.south",
        PadButton::EAST => "pad.east",
        PadButton::WEST => "pad.west",
        PadButton::NORTH => "pad.north",
        PadButton::LEFT_BUMPER => "pad.left_bumper",
        PadButton::RIGHT_BUMPER => "pad.right_bumper",
        PadButton::BACK => "pad.back",
        PadButton::START => "pad.start",
        PadButton::LEFT_THUMB => "pad.left_thumb",
        PadButton::RIGHT_THUMB => "pad.right_thumb",
        PadButton::DPAD_UP => "pad.dpad_up",
        PadButton::DPAD_RIGHT => "pad.dpad_right",
        PadButton::DPAD_DOWN => "pad.dpad_down",
        PadButton::DPAD_LEFT => "pad.dpad_left",
        PadButton::GUIDE => "pad.guide",
        // as the makers of joysticks count them
        PadButton(number) => return say!("pad.button", number = u32::from(number) + 1),
    };
    say!(key)
}

fn axis_name(axis: PadAxis) -> Message {
    let key = match axis {
        PadAxis::LEFT_X => "pad.left_x",
        PadAxis::LEFT_Y => "pad.left_y",
        PadAxis::RIGHT_X => "pad.right_x",
        PadAxis::RIGHT_Y => "pad.right_y",
        PadAxis::LEFT_TRIGGER => "pad.left_trigger",
        PadAxis::RIGHT_TRIGGER => "pad.right_trigger",
        PadAxis(number) => return say!("pad.axis", number = u32::from(number) + 1),
    };
    say!(key)
}

fn pad_action(action: Action) -> PadAction {
    PadAction {
        action: action.name().to_owned(),
        name: name(action),
    }
}

/// Whether a button can give the action there.
fn fits_button(action: Action, context: Context) -> bool {
    let map = PadMap {
        buttons: [(PadButton::SOUTH, ButtonBinding::Action(action))].into(),
        ..PadMap::default()
    };
    map.faults(context).is_empty()
}

fn axis_does(binding: &AxisBinding) -> Message {
    match binding {
        AxisBinding::Value { action, param, .. } => {
            let side = match param {
                Param::First => say!("pad.sideways"),
                Param::Second => say!("pad.along"),
            };
            say!("pad.value", action = name(*action), side = side)
        }
        AxisBinding::Pair { positive, negative } => {
            let one = |action: &Option<Action>| action.map_or_else(|| say!("pad.no_use"), name);
            say!("pad.pair", positive = one(positive), negative = one(negative))
        }
    }
}

fn pad_view(
    device: Option<&str>,
    state: Option<&PadState>,
    config: &PadConfig,
    own: bool,
    context: Context,
) -> PadView {
    let (map, usual) = (config.map(context), rsz_input::default_pad(context));
    // a device doesn't say which buttons it has, so those of a usual pad are always there: one without use has to stay in the list, or it
    // could never get another
    let mut buttons: BTreeSet<PadButton> = map.buttons.keys().copied().collect();
    buttons.extend((PadButton::SOUTH.0..=PadButton::GUIDE.0).map(PadButton));
    let mut axes: BTreeSet<PadAxis> = map.axes.keys().copied().collect();
    axes.extend(state.into_iter().flat_map(|state| state.axes.keys()));
    buttons.extend(state.into_iter().flat_map(|state| state.buttons.iter().copied()));
    let buttons = buttons.into_iter().map(|button| {
        let binding = map.buttons.get(&button);
        PadButtonRow {
            button: button.name(),
            name: button_name(button),
            action: match binding {
                Some(ButtonBinding::Action(action)) => Some(pad_action(*action)),
                _ => None,
            },
            shift: binding == Some(&ButtonBinding::Mode),
            changed: binding != usual.buttons.get(&button),
        }
    });
    let rows = axes.into_iter().flat_map(|axis| {
        let read = config.axes.get(&axis).cloned().unwrap_or_default();
        let row = |with: Option<PadButton>, does| PadAxisRow {
            axis: axis.name(),
            name: axis_name(axis),
            with: with.map(button_name),
            does,
            inverted: read.inverted,
            dead_zone: read.dead_zone,
        };
        match map.axes.get(&axis).filter(|layers| !layers.is_empty()) {
            Some(layers) => (layers.iter())
                .map(|(with, binding)| row(*with, axis_does(binding)))
                .collect(),
            None => vec![row(None, say!("pad.no_use"))],
        }
    });
    PadView {
        device: device.map(str::to_owned),
        connected: state.is_some(),
        own,
        buttons: buttons.collect(),
        axes: rows.collect(),
    }
}

/// The settings which are for exactly this device, and not only for one whose name holds the other.
fn own_settings<'c>(config: &'c InputConfig, device: Option<&str>) -> Option<&'c PadConfig> {
    let same = |pad: &&PadConfig| match (&pad.device, device) {
        (None, None) => true,
        (Some(one), Some(other)) => one.to_lowercase() == other.to_lowercase(),
        _ => false,
    };
    config.pads.iter().find(same)
}

/// What is connected, and what it does.
pub fn devices(config: &InputConfig, source: &DeviceSource, place: Place) -> DevicesView {
    let context = Context::from(place);
    let mut notices = Vec::new();
    let states = match source.open() {
        Ok(mut pads) => pads.pads(),
        Err(notice) => {
            notices.push(notice);
            Vec::new()
        }
    };
    let usual = PadConfig::default();
    let mut shown: BTreeSet<String> = BTreeSet::new();
    let mut pads = Vec::new();
    for state in &states {
        // two of a kind have the same settings
        if shown.insert(state.name.to_lowercase()) {
            let own = own_settings(config, Some(&state.name)).is_some();
            let used = PadConfig::for_device(&config.pads, &state.name).unwrap_or(&usual);
            pads.push(pad_view(Some(&state.name), Some(state), used, own, context));
        }
    }
    for pad in &config.pads {
        if let Some(device) = &pad.device
            && shown.insert(device.to_lowercase())
        {
            pads.push(pad_view(Some(device), None, pad, true, context));
        }
    }
    let rest = own_settings(config, None);
    pads.push(pad_view(
        None,
        None,
        rest.unwrap_or(&usual),
        rest.is_some(),
        context,
    ));

    // in the order of the groups, as the keys are listed: those of the scenery would stand first by their names
    let mut actions: Vec<Action> = Action::all()
        .filter(|action| fits_button(*action, context) && !action.is_for_debugging())
        .collect();
    actions.sort_by_key(|action| action.group());
    let actions = actions.into_iter().map(pad_action).collect();
    let (desk, head, motion) = (&config.desk, &config.head, &config.motion);
    if let Err(fault) = motion.check()
        && motion.enabled
    {
        notices.push(Notice {
            level: Level::Warning,
            message: say!("devices.motion", reason = fault.to_string()),
        });
    }
    let ports = source.ports();
    if desk.enabled && !ports.iter().any(|port| port.eq_ignore_ascii_case(&desk.port)) {
        notices.push(Notice {
            level: Level::Warning,
            message: say!("devices.no_port", port = &desk.port),
        });
    }
    DevicesView {
        place,
        pads,
        actions,
        desk: DeskView {
            enabled: desk.enabled,
            port: desk.port.clone(),
            baud: desk.baud,
            switches: desk.pins.len(),
            ports,
            bauds: BAUD_RATES.to_vec(),
        },
        head: HeadView {
            enabled: head.enabled,
            port: match head.source {
                HeadSource::OpenTrack { port, .. } => Some(port),
                HeadSource::Joystick(_) => None,
            },
            from_network: matches!(
                head.source,
                HeadSource::OpenTrack {
                    from_network: true,
                    ..
                }
            ),
            window: head.window,
        },
        motion: MotionView {
            enabled: motion.enabled,
            address: motion.address.clone(),
            port: motion.port,
            tcp: motion.protocol == MotionProtocol::Tcp,
        },
        notices,
    }
}

/// The settings of a device to be changed. The first change gives it its own, which begin as what counted for it till then.
fn settings_of<'c>(config: &'c mut InputConfig, device: &Option<String>) -> &'c mut PadConfig {
    let device = device
        .as_deref()
        .map(|name| name.trim().chars().take(LONGEST_NAME).collect::<String>());
    let same = |pad: &PadConfig| match (&pad.device, &device) {
        (Some(one), Some(other)) => one.to_lowercase() == other.to_lowercase(),
        (one, other) => one.is_none() && other.is_none(),
    };
    let place = config.pads.iter().position(same).unwrap_or_else(|| {
        let from = PadConfig::for_device(&config.pads, device.as_deref().unwrap_or_default());
        let own = PadConfig {
            device,
            ..from.cloned().unwrap_or_default()
        };
        // before the others: the first one which fits counts, and this name is the most exact
        config.pads.insert(0, own);
        0
    });
    &mut config.pads[place]
}

/// Changes a device. `place` is where the new meaning of a button holds.
pub fn change(config: &mut InputConfig, place: Place, change: &DeviceChange) -> Result<()> {
    let context = Context::from(place);
    match change {
        DeviceChange::Button {
            device,
            button,
            action,
            shift,
        } => {
            let known =
                PadButton::from_name(button).ok_or_else(|| say!("devices.no_control", name = button))?;
            let binding = match action {
                _ if *shift => Some(ButtonBinding::Mode),
                None => None,
                Some(wanted) => {
                    let action =
                        Action::from_name(wanted).ok_or_else(|| say!("keys.no_action", action = wanted))?;
                    if !fits_button(action, context) {
                        return Err(say!("devices.not_here", action = name(action)).into());
                    }
                    Some(ButtonBinding::Action(action))
                }
            };
            let pad = settings_of(config, device);
            let map = match context {
                Context::Driving => &mut pad.driving,
                Context::Walking => &mut pad.walking,
            };
            match binding {
                Some(binding) => map.buttons.insert(known, binding),
                None => map.buttons.remove(&known),
            };
        }
        DeviceChange::Axis {
            device,
            axis,
            inverted,
            dead_zone,
        } => {
            let known = PadAxis::from_name(axis).ok_or_else(|| say!("devices.no_control", name = axis))?;
            let read = settings_of(config, device).axes.entry(known).or_default();
            read.inverted = inverted.unwrap_or(read.inverted);
            if let Some(zone) = dead_zone.filter(|zone| zone.is_finite()) {
                read.dead_zone = zone.clamp(0.0, 0.9);
            }
        }
        DeviceChange::ResetPad { device } => {
            let same = |pad: &PadConfig| match (&pad.device, device) {
                (Some(one), Some(other)) => one.to_lowercase() == other.to_lowercase(),
                (one, other) => one.is_none() && other.is_none(),
            };
            config.pads.retain(|pad| !same(pad));
        }
        DeviceChange::Desk { enabled, port, baud } => {
            let desk = &mut config.desk;
            if let Some(port) = port {
                port.trim().clone_into(&mut desk.port);
            }
            if let Some(baud) = baud {
                if !BAUD_RATES.contains(baud) {
                    return Err(say!("devices.no_baud", baud = *baud).into());
                }
                desk.baud = *baud;
            }
            desk.enabled = enabled.unwrap_or(desk.enabled);
            if desk.enabled && desk.port.is_empty() {
                return Err(say!("devices.choose_port").into());
            }
        }
        DeviceChange::Head {
            enabled,
            port,
            window,
        } => {
            let head = &mut config.head;
            head.enabled = enabled.unwrap_or(head.enabled);
            head.window = window.unwrap_or(head.window);
            if let Some(port) = port.filter(|port| *port != 0) {
                let from_network = matches!(
                    head.source,
                    HeadSource::OpenTrack {
                        from_network: true,
                        ..
                    }
                );
                head.source = HeadSource::OpenTrack { port, from_network };
            }
        }
        DeviceChange::Motion {
            enabled,
            address,
            port,
        } => {
            let mut motion = config.motion.clone();
            if let Some(address) = address {
                address.trim().clone_into(&mut motion.address);
            }
            motion.port = port.unwrap_or(motion.port);
            motion.enabled = enabled.unwrap_or(motion.enabled);
            if motion.enabled {
                (motion.check()).map_err(|fault| say!("devices.motion", reason = fault.to_string()))?;
            }
            config.motion = motion;
        }
    }
    Ok(())
}

/// Waits until a button is pressed or an axis moved. `None` when `go_on` says no, or nobody does anything for a while.
pub fn wait_for_press(source: &DeviceSource, go_on: &mut dyn FnMut() -> bool) -> Result<Option<PadPress>> {
    let mut pads = source.open().map_err(|notice| notice.message)?;
    let mut capture = PadCapture::new(&pads.pads());
    let since = std::time::Instant::now();
    while go_on() && since.elapsed() < PATIENCE {
        let now = pads.pads();
        if let Some(press) = pressed(&mut capture, &now) {
            return Ok(Some(press));
        }
        std::thread::sleep(LOOK);
    }
    Ok(None)
}

fn pressed(capture: &mut PadCapture, now: &[PadState]) -> Option<PadPress> {
    let (id, control) = capture.poll(now)?;
    let device = now.iter().find(|pad| pad.id == id)?.name.clone();
    Some(match control {
        PadControl::Button(button) => PadPress {
            device,
            button: Some(button.name()),
            axis: None,
            name: button_name(button),
        },
        PadControl::Axis(axis) => PadPress {
            device,
            button: None,
            axis: Some(axis.name()),
            name: axis_name(axis),
        },
    })
}

/// A gamepad at rest with the usual sticks, for those who bring their own.
pub fn invented_pad(id: u32, name: &str) -> PadState {
    let axes = (PadAxis::LEFT_X.0..=PadAxis::RIGHT_Y.0).map(|axis| (PadAxis(axis), 0.0));
    PadState {
        id,
        name: name.to_owned(),
        buttons: BTreeSet::new(),
        axes: axes.collect::<BTreeMap<_, _>>(),
    }
}

#[cfg(test)]
mod tests;
