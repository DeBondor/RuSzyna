// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/atp.h, physics/components/atpunit.h,
// physics/components/atp.h, physics/components/atp.cpp
//! The automatic train protection (ATP) on board a vehicle: the units of the systems it carries, each reading the points of
//! its system along the track, and what such a point tells the vehicle whose antenna runs over it.

use std::collections::BTreeMap;

use rsz_core::End;
use serde::{Deserialize, Serialize};

use crate::config::{ConfigFault, Keys};
use crate::etcs::{DriverRequest, EtcsConfig, EtcsLevel, EtcsMessage, EtcsOnboard, TrainData};

/// The systems of the train protection. A point is read only by a vehicle which carries its system. A new system gets its
/// value here, a content in [`TelegramContent`], and its unit on board in [`Atp`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AtpSystem {
    /// The Polish SHP: a track resonator sets off the cab signal, which the driver acknowledges.
    #[default]
    Shp,
    /// The European train control system: its balise groups give the movement authority in level 1, the levels to change to.
    Etcs,
}

impl AtpSystem {
    /// The name of the system in the scenery files (`trackpoint ... system <name>`), lower case.
    pub fn name(self) -> &'static str {
        match self {
            Self::Shp => "shp",
            Self::Etcs => "etcs",
        }
    }

    /// The system of the name, as the scenery files give it, in any case.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Shp, Self::Etcs]
            .into_iter()
            .find(|system| system.name().eq_ignore_ascii_case(name))
    }
}

/// What the memory cell of a point holds at the moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellContent {
    /// What the points are switched by.
    pub text: String,
    /// The first number, of a use of the scenery.
    pub value1: f64,
    /// The second number.
    pub value2: f64,
}

impl CellContent {
    /// The text switches the point off, whatever its system: `off` or `hide`, in any case.
    pub fn switches_off(&self) -> bool {
        self.text.eq_ignore_ascii_case("off") || self.hides()
    }

    /// The text switches the point off and takes its model out of view: `hide`, in any case.
    pub fn hides(&self) -> bool {
        self.text.eq_ignore_ascii_case("hide")
    }
}

/// What a point tells within its system.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum TelegramContent {
    /// A resonator tells nothing beyond being there.
    #[default]
    Shp,
    /// What a balise group tells the train, worked out by the track as the train runs over it.
    Etcs(Box<EtcsMessage>),
}

/// What a point along the track tells the vehicle whose antenna runs over it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Telegram {
    /// What it tells, by which system.
    pub content: TelegramContent,
    /// The name of the point, for the log.
    pub point: String,
    /// What the point is within its system; empty for a system of points of a single kind (SHP).
    pub kind: String,
    /// The signal the point belongs to, the one it stands before; empty for none.
    pub signal: String,
    /// The static data written into the point.
    pub data: BTreeMap<String, String>,
    /// The memory cell of a point the scenery switches (a signal ahead of it, a level crossing).
    pub cell: Option<CellContent>,
    /// The antenna ran over the point towards the end of the path of its track, against it otherwise.
    pub along: bool,
}

impl Telegram {
    /// The telegram of a point with the content and nothing else.
    pub fn new(content: TelegramContent) -> Self {
        Self {
            content,
            point: String::new(),
            kind: String::new(),
            signal: String::new(),
            data: BTreeMap::new(),
            cell: None,
            along: true,
        }
    }

    /// The telegram of an SHP resonator.
    pub fn shp() -> Self {
        Self::new(TelegramContent::Shp)
    }

    /// The telegram of a balise group of the ETCS.
    pub fn etcs(message: EtcsMessage) -> Self {
        Self::new(TelegramContent::Etcs(Box::new(message)))
    }

    /// The system the point belongs to.
    pub fn system(&self) -> AtpSystem {
        match self.content {
            TelegramContent::Shp => AtpSystem::Shp,
            TelegramContent::Etcs(_) => AtpSystem::Etcs,
        }
    }
}

/// What a unit asks of the vehicle while it protects the train.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtpDemand {
    /// The brake pipe vented, as the alerter does.
    pub emergency_brake: bool,
    /// A full service application of the train brake.
    pub service_brake: bool,
    /// No traction force; the electric brake stays.
    pub traction_cut_off: bool,
    /// The order of a track condition to a vehicle whose train interface carries it out: a powerless section.
    pub lower_pantographs: bool,
}

/// What the vehicle tells the units each step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AtpInputs {
    /// \[km/h\], whichever way.
    pub velocity: f64,
    /// The low voltage the equipment runs on is there.
    pub powered: bool,
    /// The cab driven from.
    pub cab: Option<End>,
    /// \[m\] in the step, positive the way the cab driven from faces.
    pub moved: f64,
    /// \[bar\] the pressure of the brake pipe.
    pub brake_pipe: f64,
    /// A person drives from the cab of this vehicle and works its DMI. The ETCS on standby holds the train only then: not when
    /// the AI drives, which doesn't work the DMI, nor in the far cab of a unit, which takes the activation of the cab driven
    /// from.
    pub person_driving: bool,
}

/// The systems the vehicle carries, of the `Security:` section of its definition.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AtpConfig {
    /// The cab signal of the security system: `AwareSystem=CabSignal`.
    pub shp: bool,
    /// `AtpSystems=ETCSL1`.
    pub etcs_level1: bool,
    /// `AtpSystems=ETCSL2`.
    pub etcs_level2: bool,
    /// The place of the antenna: \[m\] from the end of the vehicle at the cab driven from, inwards.
    pub antenna_location: f64,
    /// `EtcsTractionCutOff` \[s\]: from the command of the brake to the traction gone.
    pub traction_cut_off: f64,
    /// `EtcsTrainInterface=Yes`: the vehicle lowers the pantographs over the powerless sections the ETCS orders it to, and
    /// raises them again after. A neutral section is the driver's whatever this is.
    pub etcs_train_interface: bool,
    /// \[km/h\] of the vehicle; 0 where it isn't known.
    pub max_speed: f64,
}

impl Default for AtpConfig {
    fn default() -> Self {
        Self {
            shp: false,
            etcs_level1: false,
            etcs_level2: false,
            antenna_location: 0.0,
            traction_cut_off: 1.0,
            etcs_train_interface: false,
            max_speed: 0.0,
        }
    }
}

impl AtpConfig {
    /// The configuration of the keys of the `Security:` section, given by a lookup of their values. SHP, the antenna and the
    /// highest speed come from elsewhere: see [`crate::ProtectionConfig::from_keys`].
    pub fn from_keys<'a>(lookup: impl Fn(&str) -> Option<&'a str>) -> (Self, Vec<ConfigFault>) {
        let mut keys = Keys::new(lookup);
        let default = Self::default();
        let systems = keys.text("AtpSystems").to_ascii_lowercase();
        let config = Self {
            etcs_level1: systems.contains("etcsl1"),
            etcs_level2: systems.contains("etcsl2"),
            traction_cut_off: keys.number("EtcsTractionCutOff", default.traction_cut_off),
            etcs_train_interface: keys.flag("EtcsTrainInterface", false),
            ..default
        };
        (config, keys.faults)
    }

    /// The vehicle carries a level of the ETCS.
    pub fn has_etcs(&self) -> bool {
        self.etcs_level1 || self.etcs_level2
    }

    fn etcs(&self) -> EtcsConfig {
        let default = EtcsConfig::default();
        EtcsConfig {
            level1: self.etcs_level1,
            level2: self.etcs_level2,
            national_system: self.shp,
            traction_cut_off: self.traction_cut_off,
            max_speed: if self.max_speed > 0.0 {
                self.max_speed
            } else {
                default.max_speed
            },
            train_interface: self.etcs_train_interface,
            antenna: self.antenna_location,
        }
    }
}

/// SHP: a track resonator sets off the cab signal. The lamp, the buzzer, the acknowledgement and the emergency braking which
/// follows without it are the cab signal of the security system, set off when the unit reports a resonator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ShpUnit {
    cab_signal: bool,
}

/// The train protection of the vehicle: the units it carries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Atp {
    config: AtpConfig,
    shp: ShpUnit,
    etcs: EtcsOnboard,
    demand: AtpDemand,
}

impl Atp {
    /// The units of the systems given, powered off.
    pub fn new(config: AtpConfig) -> Self {
        Self {
            config,
            etcs: EtcsOnboard::new(config.etcs()),
            ..Self::default()
        }
    }

    /// The systems the vehicle carries.
    pub fn config(&self) -> &AtpConfig {
        &self.config
    }

    /// The vehicle carries a system of the train protection: it reads the points along the track.
    pub fn is_equipped(&self) -> bool {
        self.config.shp || self.config.has_etcs()
    }

    /// The vehicle carries the system.
    pub fn has(&self, system: AtpSystem) -> bool {
        match system {
            AtpSystem::Shp => self.config.shp,
            AtpSystem::Etcs => self.config.has_etcs(),
        }
    }

    /// A point run over, handed to the unit of its system. Returns whether a unit acts on it: not on a point switched off by
    /// its cell, as a balise group of a temporary restriction no longer in force.
    pub fn read(&mut self, telegram: &Telegram) -> bool {
        if telegram.cell.as_ref().is_some_and(CellContent::switches_off) || !self.has(telegram.system()) {
            return false;
        }
        match &telegram.content {
            TelegramContent::Shp => {
                self.shp.cab_signal = true;
                true
            }
            TelegramContent::Etcs(message) => self.etcs.read(message),
        }
    }

    /// A step of the units, `dt` \[s\] long: what they ask of the vehicle is kept until the next one.
    pub fn update(&mut self, inputs: &AtpInputs, dt: f64) -> AtpDemand {
        // the cab signal of SHP brakes through the security system
        self.demand = if self.config.has_etcs() {
            self.etcs.update(inputs, dt)
        } else {
            AtpDemand::default()
        };
        self.demand
    }

    /// What the units ask of the vehicle.
    pub fn demand(&self) -> &AtpDemand {
        &self.demand
    }

    /// SHP acts: the vehicle has no ETCS, or its ETCS runs SHP as its national system or doesn't supervise the train.
    pub fn shp_active(&self) -> bool {
        self.config.shp && (!self.config.has_etcs() || self.etcs.national_system_active())
    }

    /// SHP: a resonator was read since the last call, while it acts. One read while SHP is left out is forgotten.
    pub fn take_cab_signal(&mut self) -> bool {
        std::mem::take(&mut self.shp.cab_signal) && self.shp_active()
    }

    /// The ETCS on board, of a vehicle which carries it.
    pub fn etcs(&self) -> Option<&EtcsOnboard> {
        self.config.has_etcs().then_some(&self.etcs)
    }

    /// What the DMI of the ETCS hands over.
    pub fn etcs_request(&mut self, request: DriverRequest) {
        if self.config.has_etcs() {
            self.etcs.request(request);
        }
    }

    /// A message of the radio block centre. Returns whether the ETCS takes it.
    pub fn etcs_radio(&mut self, message: &EtcsMessage) -> bool {
        self.config.has_etcs() && self.etcs.radio(message)
    }

    /// A mission of the ETCS started directly: see [`EtcsOnboard::start_directly`].
    pub fn etcs_start_directly(&mut self, level: EtcsLevel, train: TrainData) {
        if self.config.has_etcs() {
            self.etcs.start_directly(level, train);
        }
    }
}
