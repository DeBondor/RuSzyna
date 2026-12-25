// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/setup.cpp, vehicle/cab/cab.cpp, vehicle/cabdefinitions.cpp
//! The cabs of a vehicle: `cab1definition:` (the front one), `cab2definition:` (the rear one) and `cab0definition:` (the
//! engine room) of the `.mmd`.

mod gauge;
mod labels;
pub(crate) mod sounds;
#[cfg(test)]
mod tests;

use rsz_text::{Reader, Severity};

pub use gauge::{Button, ControlType, Drag, Gauge, Motion};
pub use labels::{Control, Lamp};
pub use sounds::{CabSound, CabSounds, SoundSource};

use crate::fiz::{FizDef, SourceKind};
use crate::macros::{data, words};
use crate::mmd::internal::point;
use crate::mmd::is_of_the_vehicle;
use crate::mmd::walk::{Stray, number, value, word};
use crate::screens::{Language, Screen, read_python_screen, read_script_screen};

words! {
    /// A cab of a vehicle.
    pub enum CabPlace {
        /// The front one.
        Front,
        /// The engine room between the cabs.
        Middle,
        /// The rear one.
        Rear,
    }

    /// How a broadcast receiver sounds.
    pub enum FmRadio {
        /// As a small one of plastic.
        Cheap,
        /// As one in a wooden case.
        Wooden "wooden",
    }
}

data! {
    /// Something for each of the cabs.
    pub struct Cabs {
        /// The front one.
        pub front: Option<CabDef>,
        /// The engine room.
        pub middle: Option<CabDef>,
        /// The rear one.
        pub rear: Option<CabDef>,
    }

    /// A cab.
    ///
    /// The original reads each cab from its keyword to the end of the file, or to `cab0definition:`. So the front cab has the
    /// controls of the rear one after its own. They work when both have the same model; otherwise the submodels aren't there.
    /// They are all kept here, with the cab each stands under.
    pub struct CabDef {
        /// The corners of the room the driver can walk in: left, up, forward [m].
        pub room: [[f32; 3]; 2],
        /// Where the driver looks at first: up and to the left [rad].
        pub view_angle: Option<[f32; 2]>,
        /// Where the driver stands [m].
        pub standing: Option<[f32; 3]>,
        /// Where the driver sits [m].
        pub sitting: Option<[f32; 3]>,
        /// The model.
        pub model: CabModel,
        /// The controls and the indicators, in their order.
        pub controls: Vec<ControlDef>,
        /// The lamps, in their order.
        pub lamps: Vec<LampDef>,
        /// The screens.
        pub screens: Vec<ScreenDef>,
        /// The time between two pictures of the screens of Python which don't have their own [ms].
        pub screen_interval: Option<i32>,
        /// The hands of a clock turn: the submodels `ClockShand`, `ClockMhand` and `ClockHhand`.
        pub has_clock: bool,
        /// The kind of the broadcast receiver; there is one also if any of its controls is.
        pub fm_radio: Option<FmRadio>,
        /// The submodel of its loudspeaker.
        pub fm_radio_speaker: Option<String>,
    }

    /// A control or an indicator of a cab.
    pub struct ControlDef {
        /// What it is.
        pub shows: Shows = Shows::Control(Control::MainCtrl),
        /// How it is made.
        pub gauge: Gauge,
        /// The cab it stands under in the file.
        pub cab: CabPlace,
    }

    /// A lamp of a cab.
    pub struct LampDef {
        /// What it shows.
        pub lamp: Lamp = Lamp::Radio,
        /// How it is made.
        pub button: Button,
        /// The cab it stands under in the file.
        pub cab: CabPlace,
    }

    /// A screen of a cab.
    pub struct ScreenDef {
        /// How it is drawn.
        pub screen: Screen,
        /// The cab it stands under in the file.
        pub cab: CabPlace,
    }
}

/// What a gauge of a cab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shows {
    /// The state of the device its key names.
    Control(Control),
    /// `eimscreen:`, a figure of the asynchronous drive from the table the screens get.
    Drive {
        /// The row: 0 is the train, the others are the vehicles.
        row: u8,
        /// The figure in the row.
        column: u8,
    },
    /// `brakes:`, a pressure in a vehicle of the unit.
    UnitPressure {
        /// The vehicle, from 0.
        vehicle: u8,
        /// The pressure: 0 the brake cylinders, 1 the brake pipe, 2 the main pipe, 3 the control reservoir.
        place: u8,
    },
}

/// The model of a cab.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CabModel {
    /// None of its own: the one which was shown before stays.
    #[default]
    Unchanged,
    /// The controls are in the model of the vehicle.
    Vehicle,
    /// This file, from the folder of the vehicle.
    File(String),
}

/// Something for each of the cabs.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ByCab<T> {
    /// That of the front one.
    pub front: T,
    /// That of the engine room.
    pub middle: T,
    /// That of the rear one.
    pub rear: T,
}

impl CabPlace {
    /// All of them, in the order in which the original looks for a cab to be in.
    pub const ALL: [Self; 3] = [Self::Front, Self::Rear, Self::Middle];

    /// The number of the cab in the physics and the scripts: 1, 0 or -1.
    pub fn number(self) -> i32 {
        match self {
            Self::Front => 1,
            Self::Middle => 0,
            Self::Rear => -1,
        }
    }

    /// The cab with that number; the engine room for any other one.
    pub fn from_number(number: i32) -> Self {
        match number {
            1 => Self::Front,
            -1 => Self::Rear,
            _ => Self::Middle,
        }
    }

    /// The number of the cab in the keys of the `.mmd`: 1, 0 or 2.
    pub fn index(self) -> usize {
        match self {
            Self::Front => 1,
            Self::Middle => 0,
            Self::Rear => 2,
        }
    }

    /// The cab whose definition the keyword begins.
    pub(crate) fn from_definition(token: &str) -> Option<Self> {
        Some(match token {
            "cab0definition:" => Self::Middle,
            "cab1definition:" => Self::Front,
            "cab2definition:" => Self::Rear,
            _ => return None,
        })
    }
}

impl Cabs {
    /// The cab, if the vehicle has it.
    pub fn get(&self, place: CabPlace) -> Option<&CabDef> {
        match place {
            CabPlace::Front => self.front.as_ref(),
            CabPlace::Middle => self.middle.as_ref(),
            CabPlace::Rear => self.rear.as_ref(),
        }
    }

    pub(crate) fn slot(&mut self, place: CabPlace) -> &mut Option<CabDef> {
        match place {
            CabPlace::Front => &mut self.front,
            CabPlace::Middle => &mut self.middle,
            CabPlace::Rear => &mut self.rear,
        }
    }

    /// How far to go from a cab in a direction (1 forward, -1 backward), in cabs: 0 where there is no cab to go to, 2 past
    /// an engine room the vehicle hasn't, and 1 out of the end of the vehicle, where the change fails.
    pub fn change_step(&self, from: CabPlace, direction: i32) -> i32 {
        let direction = direction.signum();
        let mut target = from.number() + direction;
        if target.abs() > 1 {
            return direction;
        }
        if target == 0 && self.middle.is_none() {
            target += direction;
        }
        if target.abs() > 1 || self.get(CabPlace::from_number(target)).is_none() {
            return 0;
        }
        target - from.number()
    }

    /// The cab to be in when that one is wanted: itself if the vehicle has it, or else the front, the rear or the middle one.
    pub fn fallback(&self, wanted: CabPlace) -> Option<CabPlace> {
        std::iter::once(wanted)
            .chain(CabPlace::ALL)
            .find(|place| self.get(*place).is_some())
    }
}

impl CabDef {
    /// Where the eyes of the driver are, who sits, or stands if there is no seat. They stay in the room as in the original
    /// (`TTrain::clamp_inside`), which some files need: their seat is behind the back wall. Where the corners are reversed the second one counts.
    pub fn eyes(&self) -> Option<[f32; 3]> {
        let place = self.sitting.or(self.standing)?;
        let [low, high] = self.room;
        if low == high {
            return Some(place);
        }
        // the heights of the room are those of the floor, the eyes are over it
        let (low, high) = ([low[0], low[1] + 0.5, low[2]], [high[0], high[1] + 1.8, high[2]]);
        Some(std::array::from_fn(|axis| {
            place[axis].max(low[axis]).min(high[axis])
        }))
    }

    /// The definitions of the control which count: the last one and its duplicates after it, or all of them where there can be
    /// more than one.
    pub fn control(&self, control: Control) -> Vec<&Gauge> {
        let mut found = Vec::new();
        for definition in self
            .controls
            .iter()
            .filter(|definition| definition.shows == Shows::Control(control))
        {
            if control.is_single() && !definition.gauge.is_duplicate {
                found.clear();
            }
            found.push(&definition.gauge);
        }
        found
    }

    /// The definitions of the lamp which count, as for [`CabDef::control`].
    pub fn lamp(&self, lamp: Lamp) -> Vec<&Button> {
        let mut found: Vec<_> = self
            .lamps
            .iter()
            .filter(|known| known.lamp == lamp)
            .map(|known| &known.button)
            .collect();
        if lamp.is_single() {
            found.drain(..found.len().saturating_sub(1));
        }
        found
    }
}

/// Reads the cab from a reader at the start of the file. `None` if the vehicle hasn't got it.
pub(crate) fn read(mut reader: Reader, place: CabPlace, folder: &str, fiz: &FizDef) -> Option<CabDef> {
    let keyword = format!("cab{}definition:", place.index());
    loop {
        if reader.token()?.text == keyword {
            break;
        }
    }
    let mut loading = CabReader {
        cab: CabDef::default(),
        place,
        under: place,
        folder,
        fiz,
        stray: Stray::default(),
    };
    loading.place(&mut reader);
    while let Some(token) = word(&mut reader).filter(|token| token != "cab0definition:") {
        loading.entry(&mut reader, &token);
    }
    Some(loading.cab)
}

struct CabReader<'c> {
    cab: CabDef,
    place: CabPlace,
    /// The cab whose definition is being read.
    under: CabPlace,
    folder: &'c str,
    fiz: &'c FizDef,
    stray: Stray,
}

impl CabReader<'_> {
    /// The room and the place of the driver, which come first and in this order.
    fn place(&mut self, reader: &mut Reader) {
        if word(reader).is_some_and(|token| token == "cablight:") {
            // three colours nothing is lit with
            for _ in 0..9 {
                number::<f32>(reader, "a colour of the light of the cab");
            }
        } else {
            reader.put_back();
        }
        let cab = &mut self.cab;
        cab.room = [(); 2].map(|()| [(); 3].map(|()| number(reader, "a corner of the cab")));
        let index = self.place.index();
        for (key, step) in [("angle:", 0), ("pos:", 1), ("sitpos:", 2)] {
            if reader
                .peek()
                .is_none_or(|token| token.text != format!("driver{index}{key}"))
            {
                continue;
            }
            reader.token();
            match step {
                0 => {
                    let yaw: f32 = number(reader, "the yaw of the view");
                    let pitch: f32 = number(reader, "the pitch of the view");
                    cab.view_angle = Some([pitch.to_radians(), yaw.to_radians()]);
                }
                1 => {
                    cab.standing = Some(point(reader));
                    cab.sitting = cab.standing;
                }
                _ => cab.sitting = Some(point(reader)),
            }
        }
    }

    fn entry(&mut self, reader: &mut Reader, token: &str) {
        if let Some(cab) = CabPlace::from_definition(token) {
            self.under = cab;
            // its room and places are read already, or will be
            self.stray.quiet();
            return;
        }
        if self.model(reader, token)
            || self.gauge(reader, token)
            || self.lamp(reader, token)
            || self.other(reader, token)
        {
            self.stray.end();
            return;
        }
        // each cab tells of its own; the sounds and what else belongs to the vehicle are read elsewhere
        if is_of_the_vehicle(token) {
            self.stray.quiet();
        } else if self.under == self.place {
            self.stray.pass(reader, token, "the definition of a cab");
        }
    }

    fn model(&mut self, reader: &mut Reader, token: &str) -> bool {
        if token != format!("cab{}model:", self.place.index()) {
            return false;
        }
        let name = value(reader, "the model of the cab, or none").replace('\\', "/");
        if name != "none" {
            self.cab.model = CabModel::File(name.trim_start_matches('/').to_owned());
        } else if self.place == CabPlace::Front {
            self.cab.model = CabModel::Vehicle;
        }
        if !(self.cab.controls.is_empty() && self.cab.lamps.is_empty()) {
            reader.report(
                Severity::Warning,
                format!("the controls and the lamps before `{token}` don't count"),
            );
            self.cab.controls.clear();
            self.cab.lamps.clear();
        }
        true
    }

    fn gauge(&mut self, reader: &mut Reader, token: &str) -> bool {
        let shows = match token {
            "eimscreen:" => {
                let [row, column] =
                    [(); 2].map(|()| number::<i32>(reader, "a place in the table of the drive"));
                match (u8::try_from(row), u8::try_from(column)) {
                    (Ok(row @ 0..=8), Ok(column @ 0..=9)) => Shows::Drive { row, column },
                    _ => {
                        let fault = format!(
                            "eimscreen: {row} {column}: the table has rows 0 to 8 and columns 0 to 9; left out"
                        );
                        reader.report(Severity::Error, fault);
                        Gauge::read(reader, 1.0);
                        return true;
                    }
                }
            }
            "brakes:" => {
                let vehicle: i32 = number(reader, "the number of the vehicle");
                let place: i32 = number(reader, "the pressure to show");
                Shows::UnitPressure {
                    vehicle: u8::try_from(vehicle.clamp(1, 20) - 1).unwrap_or_default(),
                    place: u8::try_from(place.clamp(0, 3)).unwrap_or_default(),
                }
            }
            "heatingvoltage:" if self.fiz.power.heating.kind != SourceKind::Generator => {
                reader.report(
                    Severity::Info,
                    "`heatingvoltage:` is left out, for the train isn't heated by a generator",
                );
                self.stray.quiet();
                return true;
            }
            _ => match Control::from_key(token) {
                Some(control) => Shows::Control(control),
                None => return false,
            },
        };
        let is_pressure = match shows {
            Shows::Control(control) => control.is_pressure(),
            Shows::Drive { .. } => false,
            Shows::UnitPressure { .. } => true,
        };
        let gauge = Gauge::read(reader, if is_pressure { 0.1 } else { 1.0 });
        self.cab.controls.push(ControlDef {
            shows,
            gauge,
            cab: self.under,
        });
        true
    }

    fn lamp(&mut self, reader: &mut Reader, token: &str) -> bool {
        let Some(lamp) = Lamp::from_key(token) else {
            return false;
        };
        let button = Button::read(reader);
        self.cab.lamps.push(LampDef {
            lamp,
            button,
            cab: self.under,
        });
        true
    }

    fn other(&mut self, reader: &mut Reader, token: &str) -> bool {
        match token {
            "pyscreen:" => {
                let mut screen = read_python_screen(reader);
                if !screen.script.is_empty() && !screen.script.contains('/') {
                    screen.script = format!("{}{}", self.folder, screen.script);
                }
                self.cab.screens.push(ScreenDef {
                    screen,
                    cab: self.under,
                });
            }
            "luascreen:" => self.script_screen(reader, Language::Lua),
            "wasmscreen:" => self.script_screen(reader, Language::Wasm),
            "pyscreenupdatetime:" => {
                self.cab.screen_interval = Some(number(reader, "the time between two pictures"));
            }
            "clock:" => {
                self.cab.has_clock |= value(reader, "the kind of the clock: analog") == "analog";
            }
            "fmradio:" => {
                let is_wooden = value(reader, "the kind of the receiver") == "wooden";
                self.cab.fm_radio = Some(if is_wooden {
                    FmRadio::Wooden
                } else {
                    FmRadio::Cheap
                });
            }
            "fmradiospeaker:" => {
                self.cab.fm_radio_speaker = Some(value(reader, "the submodel of the loudspeaker"));
            }
            _ => return false,
        }
        true
    }

    fn script_screen(&mut self, reader: &mut Reader, language: Language) {
        if let Some(screen) = read_script_screen(reader, language, self.folder) {
            self.cab.screens.push(ScreenDef {
                screen,
                cab: self.under,
            });
        }
    }
}
