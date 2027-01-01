// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp
//! The section `models:`: the models of the vehicle and the names of the submodels which move.

use std::collections::BTreeMap;

use rsz_text::{Breaks, Reader, Severity};

use super::doors::{self, DoorWing};
use super::walk::{Stray, ends_before, file, number, value, value_cased, word};
use crate::fiz::FizDef;
use crate::macros::{data, words};
use crate::sound::Choice;

/// More of one kind of a moving part than any vehicle has.
const MAX_PARTS: i32 = 1000;

words! {
    /// Which of the diameters of the `.fiz` a wheelset has.
    pub enum WheelKind {
        /// That of the driving wheels.
        Driving,
        /// That of the leading wheels.
        Leading,
        /// That of the trailing wheels.
        Trailing,
    }
}

data! {
    /// The models of a vehicle. The names of the files are from its folder, with an ending or without; the submodels which come in
    /// numbers are given by what their names begin with, and the number from 1 on follows it.
    pub struct Models {
        /// The model.
        pub main: String,
        /// The skin is a set of up to four textures, `<skin>,1` to `<skin>,4`.
        pub many_skins: bool,
        /// The simple interior seen from outside.
        pub interior: Option<String>,
        /// How many parts of each kind move.
        pub animations: Animations,
        /// The adapter put on the coupler for a coupler of another kind.
        pub coupler_adapter: Option<CouplerAdapter>,
        /// Other models fastened to the vehicle.
        pub attachments: Vec<Choice>,
        /// The models of the loads which don't follow the rule of [`Models::load_models`].
        pub loads: BTreeMap<String, Choice>,
        /// The submodel of the lever which sets the brake.
        pub brake_mode: Option<String>,
        /// The submodel of the lever which sets the load.
        pub load_mode: Option<String>,
        /// The wheelsets.
        pub wheels: Option<String>,
        /// The diameter of each of the wheelsets.
        pub wheel_kinds: Vec<WheelKind>,
        /// The pantographs.
        pub pantographs: Pantographs,
        /// The bogies or arms which swing with the wheels, up to 4.
        pub pendulums: Option<String>,
        /// How far they swing [deg].
        pub pendulum_amplitude: f64,
        /// The levers driven by a pin on a rod between the wheels.
        pub slotted_levers: Vec<SlottedLever>,
        /// The vehicle has pistons, which make its engine one of steam.
        pub steam_pistons: bool,
        /// The rods of a steam engine.
        pub steam_rods: SteamRods,
        /// The fire of a steam locomotive, in any of its models.
        pub fire: Option<String>,
        /// The door wings: the odd ones on the left, the even ones on the right.
        pub doors: Option<String>,
        /// The door wings which move in their own way.
        pub door_wings: Vec<DoorWing>,
        /// The steps of the doors.
        pub door_steps: Option<String>,
        /// The mirrors.
        pub mirrors: Option<String>,
        /// The parts of each of the wipers.
        pub wipers: Vec<Wiper>,
    }

    /// How many parts of each kind move, from `animations:`.
    pub struct Animations {
        /// The wheelsets.
        pub wheels: i32,
        /// The door wings.
        pub doors: i32,
        /// The levers.
        pub levers: i32,
        /// The buffers.
        pub buffers: i32,
        /// The bogies.
        pub bogies: i32,
        /// The pantographs.
        pub pantographs: i32,
        /// The parts of a steam engine.
        pub steam: i32,
        /// The steps of the doors.
        pub door_steps: i32,
        /// The mirrors.
        pub mirrors: i32,
        /// The wipers.
        pub wipers: i32,
    }

    /// The submodels of the rods of a steam engine, by what their names begin with: 1 on the left and 2 on the right.
    pub struct SteamRods {
        /// The pistons with their crossheads.
        pub pistons: Option<String>,
        /// The connecting rods, each below its piston.
        pub connecting: Option<String>,
        /// The links of the valve gear.
        pub links: Option<String>,
        /// The eccentric rods, from the return crank to the link, each below its link.
        pub eccentric: Option<String>,
        /// The rods which couple the wheels.
        pub coupling: Option<String>,
    }

    /// An adapter on a coupler.
    pub struct CouplerAdapter {
        /// The model.
        pub model: String,
        /// How much longer the coupler is with it [m].
        pub length: f32,
        /// Its height over the rail [m].
        pub height: f32,
    }

    /// The submodels of the pantographs.
    pub struct Pantographs {
        /// The lower arms: the first ones and the second ones.
        pub lower_arms: [Option<String>; 2],
        /// The upper arms: the first ones and the second ones.
        pub upper_arms: [Option<String>; 2],
        /// The part which touches the line.
        pub shoes: Option<String>,
        /// The animations of the model which show them from folded to raised, in place of the arms.
        pub clips: Option<String>,
        /// Their place and size where the model doesn't tell.
        pub factors: Option<PantographFactors>,
    }

    /// The figures of `pantfactors:`, of the odd pantographs and of the even ones.
    pub struct PantographFactors {
        /// The place along the vehicle [m].
        pub places: [f64; 2],
        /// The height of the shoe itself [m].
        pub shoe_heights: [f64; 2],
    }

    /// A lever with a slot, turned by a pin on the coupling rod, as the drive of a speedometer.
    pub struct SlottedLever {
        /// The submodel.
        pub name: String,
        /// The wheelset which drives it; 0 is the first one.
        pub axle: i32,
        /// The crank with the wheels at 0 degrees, in the plane of the lever: up and forward [m].
        pub crank: [f64; 2],
        /// The pin from the axis of the lever: up and forward [m].
        pub pin: [f64; 2],
    }

    /// The submodels of a wiper.
    pub struct Wiper {
        /// The arm.
        pub arm: Option<String>,
        /// The second arm.
        pub second_arm: Option<String>,
        /// The blade, which is kept from turning.
        pub blade: Option<String>,
    }
}

impl Models {
    /// Where to look for the model of a load of the vehicle of that type, from its folder: the first which is there counts.
    pub fn load_models(&self, type_name: &str, load: &str) -> Vec<Choice> {
        let load = if load.is_empty() { "none" } else { load };
        let own = self.loads.get(load).cloned();
        own.into_iter()
            .chain([format!("{type_name}_{load}"), load.to_owned()].map(Choice::One))
            .collect()
    }
}

/// Reads the section after its keyword. The second of what it gives is how many pantographs have a sound of their own.
pub(super) fn read(reader: &mut Reader, fiz: &FizDef, models: &mut Models) -> usize {
    let name = value(reader, "the name of the model").replace('\\', "/");
    models.many_skins = name.ends_with('#');
    models.main = name
        .strip_suffix('#')
        .unwrap_or(&name)
        .trim_start_matches('/')
        .to_owned();
    let mut section = Section {
        fiz,
        models,
        stray: Stray::default(),
        counted: false,
        sounding: 0,
    };
    loop {
        let Some(token) = word(reader) else {
            ends_before(reader, "endmodels");
            break;
        };
        if token == "endmodels" {
            break;
        }
        section.entry(reader, &token);
    }
    section.sounding
}

struct Section<'s> {
    fiz: &'s FizDef,
    models: &'s mut Models,
    stray: Stray,
    /// `animations:` was read with something in it.
    counted: bool,
    sounding: usize,
}

impl Section<'_> {
    fn entry(&mut self, reader: &mut Reader, token: &str) {
        // a known key ends a run of unknown words, and may begin one itself
        let before = std::mem::take(&mut self.stray);
        let is_known = self.general(reader, token)
            || self.pantograph(reader, token)
            || self.linkage(reader, token)
            || self.body(reader, token);
        if !is_known {
            self.stray = before;
            self.stray.pass(reader, token, "`models:`");
        }
    }

    fn general(&mut self, reader: &mut Reader, token: &str) -> bool {
        let models = &mut *self.models;
        match token {
            "animations:" => {
                if self.counted {
                    // the numbers are passed over one by one
                    reader.report(Severity::Warning, "only the first `animations:` counts");
                    self.stray.quiet();
                    return true;
                }
                models.animations = animations(reader);
                self.counted = models.animations != Animations::default();
                if reader.peek().is_some_and(|token| token.text == "-1") {
                    // the end of a list with all the kinds
                    reader.token();
                }
            }
            "lowpolyinterior:" => models.interior = Some(file(reader, "the model of the interior")),
            "coupleradapter:" => {
                models.coupler_adapter = Some(CouplerAdapter {
                    model: file(reader, "the model of the coupler adapter"),
                    length: number(reader, "the length of the coupler adapter"),
                    height: number(reader, "the height of the coupler adapter"),
                });
            }
            "attachments:" => {
                while let Some(model) = Choice::read(reader, &Breaks::WORDS) {
                    match &model {
                        Choice::One(name) if name == "}" => break,
                        Choice::One(name) if name == "{" => {}
                        _ => models.attachments.push(model),
                    }
                }
            }
            "loads:" => {
                while let Some(key) = word(reader).filter(|key| key != "}") {
                    // anything else is passed over
                    if let Some(load) = key.strip_suffix(':')
                        && let Some(model) = Choice::read(reader, &Breaks::WORDS)
                    {
                        models.loads.entry(load.to_owned()).or_insert(model);
                    }
                }
            }
            "brakemode:" => models.brake_mode = Some(value(reader, "the submodel of the lever")),
            "loadmode:" => models.load_mode = Some(value(reader, "the submodel of the lever")),
            _ => return false,
        }
        true
    }

    fn pantograph(&mut self, reader: &mut Reader, token: &str) -> bool {
        let what = "the submodels of the pantographs";
        let pantographs = &mut self.models.pantographs;
        let count = self.models.animations.pantographs;
        match token {
            // an old key whose value means nothing any more
            "animpantprefix:" => self.stray.quiet(),
            "animpantrd1prefix:" => pantographs.lower_arms[0] = Some(value(reader, what)),
            "animpantrd2prefix:" => pantographs.lower_arms[1] = Some(value(reader, what)),
            "animpantrg1prefix:" => pantographs.upper_arms[0] = Some(value(reader, what)),
            "animpantrg2prefix:" => pantographs.upper_arms[1] = Some(value(reader, what)),
            "animpantslprefix:" => pantographs.shoes = Some(value(reader, what)),
            "animpantclipprefix:" => {
                let clips = value(reader, "the animations of the pantographs");
                let has_heights =
                    |collector: &crate::fiz::CurrentCollector| collector.max_height > collector.min_height;
                if count <= 0 {
                    let fault = "animpantclipprefix: needs the pantographs in the `animations:` before it";
                    reader.report(Severity::Error, fault);
                } else if !self.fiz.power.engine.collector().is_some_and(has_heights) {
                    let fault =
                        "animpantclipprefix: needs a current collector with MaxH above MinH in the .fiz";
                    reader.report(Severity::Error, fault);
                } else {
                    pantographs.clips = Some(clips);
                }
            }
            "pantfactors:" => {
                let mut factors = PantographFactors {
                    places: [(); 2].map(|()| number(reader, "the place of a pantograph")),
                    shoe_heights: [(); 2].map(|()| number(reader, "the height of a shoe")),
                };
                if factors.shoe_heights[0] > 0.5 {
                    // too much for a shoe
                    factors.shoe_heights[0] = factors.shoe_heights[1];
                }
                if factors.places[0] < 0.0 && factors.places[1] > 0.0 {
                    // the first one is in the front
                    factors.places = factors.places.map(|place| -place);
                }
                pantographs.factors = Some(factors);
                self.sounding = usize::try_from(count).unwrap_or_default();
            }
            _ => return false,
        }
        true
    }

    fn linkage(&mut self, reader: &mut Reader, token: &str) -> bool {
        let steam = "the submodels of the steam engine";
        let rods = &mut self.models.steam_rods;
        match token {
            // the original reads these and moves nothing by them
            "animpistonprefix:" => rods.pistons = Some(value_cased(reader, steam)),
            "animconrodprefix:" => rods.connecting = Some(value_cased(reader, steam)),
            "animreturnprefix:" => rods.eccentric = Some(value_cased(reader, steam)),
            "animexplinkprefix:" => rods.links = Some(value_cased(reader, steam)),
            // these two are ours
            "animcouplingrodprefix:" => rods.coupling = Some(value_cased(reader, steam)),
            "steamfire:" => self.models.fire = Some(value_cased(reader, "the submodel of the fire")),
            "pistonfactors:" => {
                self.models.steam_pistons = true;
                // its numbers mean nothing any more
                self.stray.quiet();
            }
            "animpendulumprefix:" => {
                self.models.pendulums = Some(value(reader, "the submodels of the pendulums"));
                // the word after it is lost in the original, whatever it is
                let next = value(reader, "`pendulumamplitude:`");
                if next == "pendulumamplitude:" {
                    self.models.pendulum_amplitude = number(reader, "the amplitude of the pendulums");
                } else {
                    let fault = format!(
                        "expected `pendulumamplitude:` after `animpendulumprefix:`, found `{next}`, which is lost"
                    );
                    reader.report(Severity::Error, fault);
                }
            }
            "animslottedlever:" => {
                let name = value_cased(reader, "the submodel of the lever");
                let axle: i32 = number(reader, "the number of the axle");
                let radius: f64 = number(reader, "the radius of the crank");
                let pin = [(); 2].map(|()| number(reader, "the place of the pin"));
                let angle: f64 = number::<f64>(reader, "the angle of the crank").to_radians();
                self.models.slotted_levers.push(SlottedLever {
                    name,
                    axle: axle.saturating_sub(1).max(0),
                    crank: [radius * angle.cos(), radius * angle.sin()],
                    pin,
                });
            }
            _ => return false,
        }
        true
    }

    fn body(&mut self, reader: &mut Reader, token: &str) -> bool {
        let models = &mut *self.models;
        match token {
            "animwheelprefix:" => {
                models.wheels = Some(value_cased(reader, "the submodels of the wheels"));
                models.wheel_kinds = wheel_kinds(self.fiz, models.animations.wheels);
            }
            "animdoorprefix:" => models.doors = Some(value_cased(reader, "the submodels of the doors")),
            "animdoor:" => {
                doors::read_into(
                    reader,
                    &self.fiz.doors,
                    models.animations.doors,
                    &mut models.door_wings,
                );
            }
            "animstepprefix:" => models.door_steps = Some(value_cased(reader, "the submodels of the steps")),
            "animmirrorprefix:" => models.mirrors = Some(value_cased(reader, "the submodels of the mirrors")),
            "animwiperprefix:" => {
                let prefix = value_cased(reader, "the submodels of the wipers");
                let part = |wiper: i32, part: i32| Some(format!("{prefix}{wiper}_p{part}"));
                models.wipers = (1..=models.animations.wipers)
                    .map(|wiper| Wiper {
                        arm: part(wiper, 1),
                        second_arm: part(wiper, 2),
                        blade: part(wiper, 3),
                    })
                    .collect();
            }
            "animwipers:" => {
                models.wipers = (0..models.animations.wipers)
                    .map_while(|_| reader.text("the submodels of a wiper"))
                    .map(|names| {
                        let mut names = names
                            .split('|')
                            .map(|name| (!name.is_empty()).then(|| name.to_owned()));
                        let mut next = || names.next().flatten();
                        Wiper {
                            arm: next(),
                            second_arm: next(),
                            blade: next(),
                        }
                    })
                    .collect();
            }
            _ => return false,
        }
        true
    }
}

/// The numbers up to one under 0, or as many as there are kinds.
fn animations(reader: &mut Reader) -> Animations {
    let mut counts = Animations::default();
    for (count, what) in [
        (&mut counts.wheels, "wheelsets"),
        (&mut counts.doors, "door wings"),
        (&mut counts.levers, "levers"),
        (&mut counts.buffers, "buffers"),
        (&mut counts.bogies, "bogies"),
        (&mut counts.pantographs, "pantographs"),
        (&mut counts.steam, "parts of a steam engine"),
        (&mut counts.door_steps, "door steps"),
        (&mut counts.mirrors, "mirrors"),
        (&mut counts.wipers, "wipers"),
    ] {
        let number: i32 = number(reader, &format!("the number of the {what}"));
        if number < 0 {
            break;
        }
        if number > MAX_PARTS {
            reader.report(
                Severity::Error,
                format!("{number} {what} are too many; taken as {MAX_PARTS}"),
            );
        }
        *count = number.min(MAX_PARTS);
    }
    counts
}

/// Which of the diameters each of the wheelsets has, by the arrangement of the axles: the idle ones before the first driving
/// one are leading, those after it trailing. The original leaves the first letter of the arrangement out, counting letters
/// from 1; the content was made to look right with that, so it stays.
fn wheel_kinds(fiz: &FizDef, count: i32) -> Vec<WheelKind> {
    let count = usize::try_from(count).unwrap_or_default();
    let mut kinds = Vec::new();
    let wheels = &fiz.wheels;
    #[allow(clippy::float_cmp)] // the same number of the file
    if wheels.leading_diameter != wheels.diameter || wheels.trailing_diameter != wheels.diameter {
        let mut idle = WheelKind::Leading;
        for letter in wheels.axle_arrangement.bytes().skip(1) {
            let (kind, wheelsets) = match letter {
                b'A'..=b'J' => (WheelKind::Driving, letter - b'A' + 1),
                b'1'..=b'9' => (idle, letter - b'0'),
                _ => continue,
            };
            if kind == WheelKind::Driving {
                idle = WheelKind::Trailing;
            }
            kinds.extend(std::iter::repeat_n(kind, usize::from(wheelsets)));
        }
    }
    kinds.resize(count, WheelKind::Driving);
    kinds
}
