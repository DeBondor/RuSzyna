// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.h, world/catenary_tensioner.cpp
//! What the catalogue of the tensioning devices has (`traction_tensioners.txt`): the tables of the assembly, the weights, the pulleys, the
//! levers and the devices.

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;

/// A table of the assembly: how far the moving pulley is from the pole, and how high the weights hang, by the temperature and the way to
/// the place the wires are held fast at.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Its name.
    pub name: String,
    /// The axis of the pulleys over the rail head, metres.
    pub height: f64,
    /// The length of the rod of the weights it was made for, metres.
    pub rod: f64,
    /// Degrees, rising.
    pub temperatures: Vec<f64>,
    /// Metres, rising.
    pub distances: Vec<f64>,
    /// The pulley from the face of the pole, metres: by the distance, then the temperature.
    pub b: Vec<Vec<f64>>,
    /// The bottom of the weights over the rail head.
    pub s: Vec<Vec<f64>>,
    /// The formula is used and not the rows.
    pub formula: bool,
    /// The pulley and the weights at the temperature the third one is, and how much the wires stretch for a degree.
    pub nominal: [f64; 4],
}

impl Default for Table {
    fn default() -> Self {
        Self {
            name: String::new(),
            height: 6.70,
            rod: 2.00,
            temperatures: Vec::new(),
            distances: Vec::new(),
            b: Vec::new(),
            s: Vec::new(),
            formula: false,
            nominal: [1.75, 2.25, 10.0, 17e-6],
        }
    }
}

/// Where a value is in a rising row: the number before it, the share of the way to the next, and whether it is inside.
fn bracket(values: &[f64], value: f64) -> (usize, f64, bool) {
    let [first, .., last] = values else {
        return (0, 0.0, values.first() == Some(&value));
    };
    let held = value.max(*first).min(*last);
    let mut index = 0;
    while index + 2 < values.len() && held > values[index + 1] {
        index += 1;
    }
    let span = values[index + 1] - values[index];
    let share = if span > 0.0 {
        (held - values[index]) / span
    } else {
        0.0
    };
    (index, share, held.to_bits() == value.to_bits())
}

impl Table {
    /// The pulley and the weights by the formula, whether the table goes by it or not.
    pub fn by_formula(&self, temperature: f64, distance: f64) -> [f64; 2] {
        let [b, s, at, alpha] = self.nominal;
        let shift = distance * alpha * (temperature - at);
        [b - shift, s - 4.0 * shift]
    }

    /// The pulley and the weights, and whether that is inside of the table: else it is its edge.
    pub fn look_up(&self, temperature: f64, distance: f64) -> ([f64; 2], bool) {
        if self.formula {
            return (self.by_formula(temperature, distance), true);
        }
        if self.temperatures.is_empty() || self.distances.is_empty() {
            return ([0.0; 2], false);
        }
        let (row, down, inside) = bracket(&self.distances, distance);
        let (column, across, warm) = bracket(&self.temperatures, temperature);
        let value = |table: &[Vec<f64>]| {
            let at = |row: usize, column: usize| {
                let row = &table[row.min(table.len() - 1)];
                row[column.min(row.len() - 1)]
            };
            let top = at(row, column) * (1.0 - across) + at(row, column + 1) * across;
            let bottom = at(row + 1, column) * (1.0 - across) + at(row + 1, column + 1) * across;
            top * (1.0 - down) + bottom * down
        };
        ([value(&self.b), value(&self.s)], inside && warm)
    }
}

/// A kind of weight.
#[derive(Clone, Debug, PartialEq)]
pub struct Weight {
    /// Its name.
    pub name: String,
    /// Metres.
    pub height: f64,
    /// Kilograms.
    pub mass: f64,
    /// Each in the stack is turned by this much more than the one under it, degrees.
    pub turn: f64,
    /// How the name of its model begins; the number of the colour comes after it. Empty: the model is named as it is.
    pub model: String,
    /// What is added to the number of the colour.
    pub offset: i32,
}

/// The number of a colour of weights in the names of their models, 1 to 4. 0: not known.
pub fn colour(name: &str) -> i32 {
    match name {
        "zolty" | "1" => 1,
        "szary" | "2" => 2,
        "zolty_pedzel" | "3" => 3,
        "szary_brzydki" | "4" => 4,
        _ => 0,
    }
}

/// A kind of pulley.
#[derive(Clone, Debug, PartialEq)]
pub struct Pulley {
    /// Its name.
    pub name: String,
    /// At the bottom of the groove, metres.
    pub diameter: f64,
    /// Metres.
    pub width: f64,
    /// How many grooves it has.
    pub grooves: i32,
    /// The sheave of the second groove, where it is a model of its own. Both turn by the rope which passed over them.
    pub sheave: String,
}

/// A hole of a lever: along it from the first one, and to the side.
pub type Hole = [f64; 2];

/// A kind of lever.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lever {
    /// Its name.
    pub name: String,
    /// By their names.
    pub holes: BTreeMap<String, Hole>,
}

/// A part of a chain. `~` before the name: it is the other way round.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    /// The part.
    pub name: String,
    /// Metres.
    pub length: f64,
    /// Degrees about the axis of the chain.
    pub roll: f64,
}

impl Link {
    pub(super) fn new(name: &str, length: f64) -> Self {
        Self {
            name: name.to_owned(),
            length,
            roll: 0.0,
        }
    }
}

/// What a device has for a type of line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setting {
    /// The number of the type.
    pub code: i32,
    /// The weights from the bottom, and how many of each.
    pub stack: Vec<(String, u32)>,
    /// The holes of the lever: of the messenger, the contact wires and the axis.
    pub holes: [String; 3],
    /// Those of a second lever the contact wires of the first one pull. Empty: there is none.
    pub second: [String; 3],
    /// The rod, when it isn't that of the device.
    pub rod: String,
    /// The end clamp of the messenger, when it isn't that of the device.
    pub clamp: String,
    /// Its length. 0: as that of the device.
    pub clamp_length: f64,
}

/// What holds a device to some poles: a pair of a front and a back, with bolts through the pole.
#[derive(Clone, Debug, PartialEq)]
pub struct Brackets {
    /// How the names of these poles begin.
    pub poles: Vec<String>,
    /// The hole before the face, and under the zero, metres.
    pub hole: [f64; 2],
    /// The length of the bolts, metres.
    pub bolt: f64,
    /// The front and the back of the upper one; empty: without.
    pub top: [String; 2],
    /// Those of the lower one.
    pub bottom: [String; 2],
}

/// The old guide of the weights (card 23-0454): rings which stand still, with rods in them.
#[derive(Clone, Debug, PartialEq)]
pub struct OldGuide {
    /// The ring.
    pub ring: String,
    /// The rod.
    pub rod: String,
    /// From the axis of the weights to the point the ring is held at, metres.
    pub mount: f64,
    /// The heights of the rings over the rail head.
    pub rings: Vec<f64>,
    /// The middle of a rod in the axes of the ring.
    pub rod_at: DVec3,
    /// Where the first rod is about the axis of the weights, degrees.
    pub turn: f64,
    /// How many there are.
    pub rods: u32,
}

/// A frame the guides of two devices on a pole are held by.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The part.
    pub part: String,
    /// From the face to the axis of the guides, metres.
    pub length: f64,
    /// The guide to the left, metres.
    pub y: f64,
    /// The weights from the guide: -1 at the pole, 1 away from it.
    pub side: f64,
    /// This device puts the frames up.
    pub owner: bool,
}

/// The guide of the weights.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    /// The part.
    pub part: String,
    /// Metres.
    pub length: f64,
    /// From its axis to what holds it, metres.
    pub mount: f64,
    /// Its bottom over the rail head.
    pub bottom: f64,
}

/// The ring on the weights which slides on the guide.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// The part.
    pub part: String,
    /// From the axis of the weights to the guide, metres.
    pub arm: f64,
    /// Degrees about that axis: 0 with the guide towards the pole.
    pub turn: f64,
    /// Over the bottom of the weights, metres; less than 0: on top of them.
    pub at: f64,
}

/// What catches the moving pulley: two arms on either side.
#[derive(Clone, Debug, PartialEq)]
pub struct Safety {
    /// The arms at the fixed pulley and at the moving one.
    pub arms: [String; 2],
    /// The length between the holes of an arm, metres.
    pub length: f64,
    /// The bar between the arms of pulleys in a row, and its length. Empty: without one.
    pub bar: (String, f64),
}

/// Pulleys in a row: a small one behind the large one, on both sides.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    /// The small one.
    pub pulley: String,
    /// Between the axes, metres.
    pub spacing: f64,
    /// From the axis of the large fixed one to where the rope is held, metres.
    pub dead_end: f64,
    /// What holds the fixed ones; `~` before it: the other way round.
    pub holder: String,
}

/// What shares the tension of two wires side by side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Equalizer {
    /// The part.
    pub link: Link,
    /// Between the wires behind it, metres.
    pub spread: f64,
    /// Its holes are along Z of the model and not along Y.
    pub along_z: bool,
}

/// Which wires a device holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Holds {
    /// All of them.
    #[default]
    All,
    /// The messenger.
    Messenger,
    /// The contact wires.
    Contact,
}

/// Chains of a device, from the pole to the wires.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chains {
    /// From the face of the pole to the axis of the fixed pulley.
    pub mount: Vec<Link>,
    /// From the axis of the moving pulley to that of the lever.
    pub holder: Vec<Link>,
    /// From the rope down to the rod.
    pub hanger: Vec<Link>,
    /// From the lever to the clamp of the messenger.
    pub messenger: Vec<Link>,
    /// To the equalizer or the clamp of the contact wire.
    pub contact: Vec<Link>,
    /// From the first lever to the second.
    pub cascade: Vec<Link>,
    /// From the second lever to the clamp of the second messenger.
    pub messenger2: Vec<Link>,
    /// Behind an equalizer, for each wire.
    pub messenger_each: Vec<Link>,
    /// The same for the contact wires.
    pub contact_each: Vec<Link>,
    /// With the insulators of old lines.
    pub messenger_old: Vec<Link>,
    /// The same for the contact wires.
    pub contact_old: Vec<Link>,
}

/// A device.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceCard {
    /// The number of its card, as `0461`.
    pub name: String,
    /// Its table.
    pub table: String,
    /// Its pulley, the large one.
    pub pulley: String,
    /// Its lever.
    pub lever: String,
    /// The second one, where it isn't the same.
    pub lever2: String,
    /// The rod of the weights.
    pub rod: String,
    /// How thick the rope is, metres.
    pub rope_diameter: f64,
    /// The eye at its ends, and the length of this; empty: without.
    pub rope_eye: (String, f64),
    /// What is beside the eye at the rod.
    pub rope_spacer: (String, f64),
    /// The chains.
    pub chains: Chains,
    /// It has no weights.
    pub fixed: bool,
    /// Under the beam of a portal: the clamp, its eye from the zero, and the shackle in it.
    pub beam: (String, f64, Link),
    /// Pulleys in a row, if they are.
    pub series: Option<Series>,
    /// Which wires it holds.
    pub only: Holds,
    /// It is two others: for the messenger and for the contact wires.
    pub split: Option<[String; 2]>,
    /// The frame of the guides.
    pub frame: Option<Frame>,
    /// Of two messengers.
    pub messenger_equalizer: Equalizer,
    /// Of the contact wires.
    pub equalizer: Equalizer,
    /// The end clamps: of the messenger, of the contact wires, and of old contact wires.
    pub clamps: [Link; 3],
    /// What catches the pulley.
    pub safety: Option<Safety>,
    /// The same for pulleys in a row.
    pub safety_series: Option<Safety>,
    /// The arms from the middle of the pulley to the side, metres.
    pub safety_offset: f64,
    /// The guide.
    pub guide: Option<Guide>,
    /// The ring.
    pub ring: Option<Ring>,
    /// What holds it, by the pole.
    pub brackets: Vec<Brackets>,
    /// The old guide.
    pub old_guide: Option<OldGuide>,
    /// What holds the old rings: the upper and the lower one.
    pub ring_brackets: Vec<Brackets>,
    /// The brackets over and under the joint, metres, and the pulley over it.
    pub pivot: [f64; 3],
    /// By the type of the line.
    pub settings: Vec<Setting>,
}

impl Default for DeviceCard {
    fn default() -> Self {
        let equalizer = Equalizer {
            spread: 0.08,
            ..Equalizer::default()
        };
        Self {
            name: String::new(),
            table: String::new(),
            pulley: String::new(),
            lever: String::new(),
            lever2: String::new(),
            rod: String::new(),
            rope_diameter: 0.010,
            rope_eye: Default::default(),
            rope_spacer: Default::default(),
            chains: Chains::default(),
            fixed: false,
            beam: ("4590-02".to_owned(), 0.385, Link::new("4720-01", 0.10)),
            series: None,
            only: Holds::All,
            split: None,
            frame: None,
            messenger_equalizer: equalizer.clone(),
            equalizer,
            clamps: Default::default(),
            safety: None,
            safety_series: None,
            safety_offset: 0.06,
            guide: None,
            ring: None,
            brackets: Vec::new(),
            old_guide: None,
            ring_brackets: Vec::new(),
            pivot: [0.0; 3],
            settings: Vec::new(),
        }
    }
}

/// Those for a pole: the longest beginning of its name wins, of two the first.
fn for_pole<'a>(sets: &'a [Brackets], pole: &str) -> Option<&'a Brackets> {
    let mut best: Option<(&Brackets, usize)> = None;
    for set in sets {
        for start in set.poles.iter().filter(|start| pole.starts_with(&***start)) {
            if best.is_none_or(|(_, length)| start.len() > length) {
                best = Some((set, start.len()));
            }
        }
    }
    best.map(|(set, _)| set)
}

impl DeviceCard {
    /// What it has for a type of line.
    pub fn setting(&self, code: i32) -> Option<&Setting> {
        self.settings.iter().find(|setting| setting.code == code)
    }

    /// What holds it to a pole.
    pub fn brackets_for(&self, pole: &str) -> Option<&Brackets> {
        for_pole(&self.brackets, pole)
    }

    /// What holds the old rings to a pole.
    pub fn ring_brackets_for(&self, pole: &str) -> Option<&Brackets> {
        for_pole(&self.ring_brackets, pole)
    }
}

/// The catalogue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices {
    /// The tables.
    pub tables: Vec<Table>,
    /// The weights.
    pub weights: Vec<Weight>,
    /// The pulleys.
    pub pulleys: Vec<Pulley>,
    /// The levers.
    pub levers: Vec<Lever>,
    /// The devices.
    pub devices: Vec<DeviceCard>,
    /// How long some parts are, metres.
    pub lengths: BTreeMap<String, f64>,
    /// The types of lines which take what another has: by the symbol, its number.
    pub networks: BTreeMap<String, i32>,
}

impl Devices {
    /// A table.
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|table| table.name == name)
    }

    /// A weight.
    pub fn weight(&self, name: &str) -> Option<&Weight> {
        self.weights.iter().find(|weight| weight.name == name)
    }

    /// A pulley.
    pub fn pulley(&self, name: &str) -> Option<&Pulley> {
        self.pulleys.iter().find(|pulley| pulley.name == name)
    }

    /// A lever.
    pub fn lever(&self, name: &str) -> Option<&Lever> {
        self.levers.iter().find(|lever| lever.name == name)
    }

    /// A device.
    pub fn device(&self, name: &str) -> Option<&DeviceCard> {
        self.devices.iter().find(|device| device.name == name)
    }

    /// The number a type of line goes by here.
    pub fn code_for(&self, symbol: &str, code: i32) -> i32 {
        self.networks.get(symbol).copied().unwrap_or(code)
    }

    /// Another device where this one has nothing for a type of line: first one of the same card, then any of the same kind.
    pub fn for_type(&self, device: &DeviceCard, name: &str, code: i32) -> Option<&DeviceCard> {
        let card = |name: &str| name.split('-').next().unwrap_or_default().to_owned();
        let fits = |other: &&DeviceCard| {
            other.fixed == device.fixed && other.only == device.only && other.setting(code).is_some()
        };
        let all = || self.devices.iter().filter(fits);
        all()
            .find(|other| card(&other.name) == card(name))
            .or_else(|| all().next())
    }

    /// Makes devices for the messenger alone and for the contact wires alone, on poles of their own, out of those with one stack of
    /// weights: `<card>-m` and `<card>-c`.
    pub(in crate::catenary) fn add_halves(&mut self) {
        let wholes: Vec<_> = (self.devices.iter())
            .filter(|device| {
                !device.fixed
                    && device.split.is_none()
                    && device.only == Holds::All
                    && !device.name.contains('-')
            })
            .cloned()
            .collect();
        for whole in &wholes {
            self.add_half(whole, Holds::Messenger);
            self.add_half(whole, Holds::Contact);
        }
    }

    fn add_half(&mut self, whole: &DeviceCard, only: Holds) {
        let mut half = whole.clone();
        half.name
            .push_str(if only == Holds::Messenger { "-m" } else { "-c" });
        half.only = only;
        if self.device(&half.name).is_some() {
            return;
        }
        half.settings = half_settings(whole, self.lever(&whole.lever), only);
        // what the two of a split device have for types of lines the whole one doesn't know
        let mut variants: Vec<DeviceCard> = Vec::new();
        let ring = |device: &DeviceCard| device.ring.as_ref().map(|ring| ring.part.clone());
        for split in &self.devices {
            if split.only != only || split.fixed || split.frame.is_none() || ring(split) != ring(whole) {
                continue;
            }
            let add = |into: &mut DeviceCard| {
                for setting in &split.settings {
                    if into.setting(setting.code).is_none() {
                        let mut setting = setting.clone();
                        if setting.rod.is_empty() {
                            setting.rod.clone_from(&split.rod);
                        }
                        into.settings.push(setting);
                    }
                }
            };
            if split.messenger_equalizer.link.name.is_empty() {
                add(&mut half);
                continue;
            }
            // two messengers: a device of its own, which is chosen by itself
            let mut variant = half.clone();
            variant
                .name
                .push_str(split.name.rfind('-').map_or("", |at| &split.name[at..]));
            variant.settings.clear();
            variant.chains.messenger.clone_from(&split.chains.messenger);
            variant
                .chains
                .messenger_each
                .clone_from(&split.chains.messenger_each);
            variant.messenger_equalizer = split.messenger_equalizer.clone();
            add(&mut variant);
            variants.push(variant);
        }
        self.devices.push(half);
        self.devices.extend(variants);
    }
}

/// Leaves a share of the weights: those on top go.
fn cut_stack(stack: &mut Vec<(String, u32)>, share: f64) {
    let total: u32 = stack.iter().map(|(_, count)| count).sum();
    let mut surplus = total.saturating_sub((share * f64::from(total)).round().max(0.0) as u32);
    while surplus > 0
        && let Some((_, count)) = stack.last_mut()
    {
        let taken = surplus.min(*count);
        *count -= taken;
        surplus -= taken;
        if *count == 0 {
            stack.pop();
        }
    }
}

/// The settings of a half: the weights shared between the messenger and the contact wires, by the arms of the lever.
fn half_settings(whole: &DeviceCard, lever: Option<&Lever>, only: Holds) -> Vec<Setting> {
    let Some(lever) = lever else { return Vec::new() };
    let mut settings = Vec::new();
    for setting in whole
        .settings
        .iter()
        .filter(|setting| setting.second[2].is_empty())
    {
        let arm = |hole: usize| {
            let places = lever
                .holes
                .get(&setting.holes[hole])
                .zip(lever.holes.get(&setting.holes[2]));
            places.map_or(0.0, |(hole, axis)| (hole[0] - axis[0]).abs())
        };
        let (messenger, contact) = (arm(0), arm(1));
        if messenger + contact < 1e-9 {
            continue;
        }
        let mut setting = setting.clone();
        let own = if only == Holds::Messenger {
            contact
        } else {
            messenger
        };
        cut_stack(&mut setting.stack, own / (messenger + contact));
        settings.push(setting);
    }
    settings
}
