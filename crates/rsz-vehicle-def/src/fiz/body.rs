// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/vehicle.h
//! The sections `Param.`, `Load:`, `Dimensions:`, `Wheels:`, `Polach:` and `Headlights:`.

use rsz_text::{Message, Severity, leading_f64, leading_i64};

use super::FizDef;
use super::line::{At, Line};
use crate::macros::{Words, data, words};

words! {
    /// What the vehicle moves on.
    pub enum Category {
        /// The category isn't given, or isn't known.
        Unknown,
        /// On rails.
        Train "train",
        /// On the road.
        Road "road",
        /// On the road and on rails.
        Unimog "unimog",
        /// On water.
        Ship "ship",
        // the comma belongs to the word in the original; without it no aeroplane is known
        /// In the air.
        Airplane "airplane,",
    }

    /// Vehicles whose circuits or controls the physics treats apart, `Type` of `Param.`.
    pub enum TrainKind {
        /// Nothing special.
        Generic,
        /// A vehicle driven like a diesel one, whatever its engine is.
        PseudoDiesel "pseudodiesel",
        /// An electric multiple unit.
        Emu "ezt",
        /// A diesel multiple unit.
        Dmu "dmu",
        /// The SN61 railcar.
        Sn61 "sn61",
        /// The ET22 locomotive.
        Et22 "et22",
        /// The ET40 locomotive.
        Et40 "et40",
        /// The ET41 locomotive.
        Et41 "et41",
        /// The ET42 locomotive.
        Et42 "et42",
        /// The EP05 locomotive.
        Ep05 "ep05",
        /// The Skoda locomotives of the classes 181 and 182.
        Skoda181 "181" "182",
    }
}

impl Category {
    /// The bit the original knows the category by; tracks and scripts use it. 0 for an unknown one.
    pub fn flag(self) -> i32 {
        match self {
            Self::Unknown => 0,
            Self::Train => 1,
            Self::Road => 2,
            Self::Unimog => 3,
            Self::Ship => 4,
            Self::Airplane => 8,
        }
    }
}

data! {
    /// The vehicle as a body: its mass, size and what it is.
    pub struct Body {
        /// What the vehicle moves on.
        pub category: Category = Category::Train,
        /// A road vehicle of the public transport, which stops in the bays for the buses. Not given: told by its passengers,
        /// [`FizDef::is_public_transport`].
        pub public_transport: Option<bool>,
        /// A vehicle the physics treats apart.
        pub kind: TrainKind,
        /// The mass of the empty vehicle [kg].
        pub empty_mass: f64,
        /// The mass which stands for the turning parts [kg].
        pub rotating_mass: f64,
        /// That mass counts in the weight too, as in the older original; the newer one has a key against it.
        pub rotating_mass_weighs: bool = true,
        /// The top speed [km/h]. -1 without the section.
        pub max_speed: f64 = -1.0,
        /// The power of the engine [kW]; 0 for a vehicle which is only pulled.
        pub power: f64,
        /// The sand the boxes hold [kg].
        pub sand_capacity: f64,
        /// Slipping wheels of an induction drive get sand by themselves; the newer original has a key against it.
        pub sands_by_slip: bool = true,
        /// The power the lights take [kW].
        pub light_power: f64,
        /// The length over the buffers [m].
        pub length: f64,
        /// The height [m].
        pub height: f64,
        /// The width [m].
        pub width: f64,
        /// The height of the centre of gravity of the empty vehicle over the rail [m]; -1 if it isn't given.
        pub centre_of_gravity: f64 = -1.0,
        /// The drag coefficient.
        pub drag: f64,
        /// The height of the floor over the rail, where the load starts [m].
        pub floor: f32 = 0.96,
    }

    /// The wheels and the running gear.
    pub struct Wheels {
        /// The diameter of the driving wheels [m].
        pub diameter: f32 = 1.0,
        /// The diameter of the leading wheels [m].
        pub leading_diameter: f32 = 0.9,
        /// The diameter of the trailing wheels [m].
        pub trailing_diameter: f32 = 0.9,
        /// The track gauge [m].
        pub gauge: f32 = 1.435,
        /// The moment of inertia of all the axles together [kg m2].
        pub inertia: f64,
        /// The arrangement of the axles, `Bo'Bo'`: letters count driving axles, digits idle ones.
        pub axle_arrangement: String,
        /// How many axles are driven.
        pub powered_axles: i32,
        /// How many axles there are.
        pub axles: i32,
        /// The wheels turn on roller bearings.
        pub roller_bearings: bool = true,
        /// The distance between the axles of a bogie [m].
        pub bogie_axle_distance: f64,
        /// The distance between the pivots of the bogies [m].
        pub bogie_distance: f64,
        /// The least radius of a curve the vehicle can take [m].
        pub min_curve_radius: f64,
        /// The adhesion of each wheelset by the law of Polach.
        pub polach: Polach,
    }

    /// The parameters of the law of Polach on one kind of rail.
    pub struct PolachRail {
        /// The friction coefficient at no slip.
        pub mu0: f64 = 0.55,
        /// The reduction of the gradient of the tangential stress in the area of adhesion.
        pub adhesion_reduction: f64 = 1.0,
        /// The same reduction in the area of slip.
        pub slip_reduction: f64 = 0.4,
        /// The ratio of the friction at an infinite slip velocity to `mu0`.
        pub infinite_slip_ratio: f64 = 0.4,
        /// How fast the friction falls with the slip velocity [s/m].
        pub slip_velocity_decay: f64 = 0.6,
    }

    /// The adhesion of each wheelset by the law of Polach, and the geometry the transfer of the load goes by.
    pub struct Polach {
        /// Whether the adhesion goes by it; without it the vehicle has one adhesion for all its wheels.
        pub enabled: bool,
        /// The dry rail.
        pub dry: PolachRail,
        /// The wet rail.
        pub wet: PolachRail = PolachRail {
            mu0: 0.30,
            adhesion_reduction: 0.30,
            slip_reduction: 0.10,
            infinite_slip_ratio: 0.40,
            slip_velocity_decay: 0.20,
        },
        /// What the sand adds to `mu0`.
        pub sand_mu0: f64 = 0.10,
        /// The height of the coupler over the rail [m].
        pub coupler_height: f64 = 1.06,
        /// The height of the bogie pivots over the rail [m]; 0 stands for the radius of the wheels.
        pub pivot_height: f64,
        /// The distance between the bogie pivots [m]; 0 stands for [`Wheels::bogie_distance`].
        pub pivot_base: f64,
        /// The distance between the outer wheelsets of a bogie [m]; 0 stands for [`Wheels::bogie_axle_distance`].
        pub bogie_base: f64,
        /// `mu0` falls with the speed as `a + b / (c + v)`, `v` in km/h, taken relative to its value at a stand. This is `a`.
        pub speed_a: f64,
        /// `b` of the formula at `speed_a`; without it the friction does not fall.
        pub speed_b: f64,
        /// `c` of the formula at `speed_a` [km/h].
        pub speed_c: f64 = 1.0,
    }

    /// The colour and the brightness of the headlights.
    pub struct Headlights {
        /// The red part of the colour, 0 to 255.
        pub red: i32 = 255,
        /// The green part of the colour, 0 to 255.
        pub green: i32 = 255,
        /// The blue part of the colour, 0 to 255.
        pub blue: i32 = 255,
        // the defaults are floats in the original, widened to doubles
        /// The factor of the dimmed headlights.
        pub dimmed: f64 = f64::from(0.6_f32),
        /// The factor of the headlights as they are.
        pub normal: f64 = 1.0,
        /// The factor of the dimmed high beam.
        pub high_beam_dimmed: f64 = 2.5,
        /// The factor of the high beam.
        pub high_beam: f64 = f64::from(2.8_f32),
    }

    /// A kind of load the vehicle takes.
    pub struct AcceptedLoad {
        /// Its name, in lower case.
        pub name: String,
        /// How far the bottom of the load may be moved from the floor when the vehicle is empty [m].
        pub min_offset: f32,
    }

    /// What the vehicle can be loaded with.
    pub struct Load {
        /// The kinds it takes.
        pub accepted: Vec<AcceptedLoad>,
        /// The most of it, in the units of `quantity`.
        pub max: f32,
        /// The unit the load is counted in; empty for tonnes.
        pub quantity: String,
        /// How many times over `max` it may be loaded.
        pub overload_factor: f64,
        /// How fast it is loaded [units/s].
        pub loading_speed: f32,
        /// How fast it is unloaded [units/s].
        pub unloading_speed: f32,
    }
}

/// How many driving axles the arrangement has: each letter counts for its place in the alphabet.
fn powered_axles(arrangement: &str) -> i32 {
    let sum: usize = arrangement
        .bytes()
        .filter(u8::is_ascii_uppercase)
        .map(|letter| usize::from(letter - b'A') + 1)
        .sum();
    i32::try_from(sum).unwrap_or(i32::MAX)
}

/// How many idle axles the arrangement has: each digit counts for itself.
fn idle_axles(arrangement: &str) -> i32 {
    let sum: usize = arrangement
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|digit| usize::from(digit - b'0'))
        .sum();
    i32::try_from(sum).unwrap_or(i32::MAX)
}

impl FizDef {
    /// A bus: a road vehicle which says so, or without a word takes as many passengers as one (`IsPublicTransport`).
    pub fn is_public_transport(&self) -> bool {
        /// A car or a van takes fewer.
        const FEWEST_PASSENGERS: f32 = 15.0;
        if self.body.category != Category::Road {
            return false;
        }
        self.body.public_transport.unwrap_or_else(|| {
            let takes_people = |load: &AcceptedLoad| load.name.to_ascii_lowercase().starts_with("passenger");
            self.load.max >= FEWEST_PASSENGERS && self.load.accepted.iter().any(takes_people)
        })
    }
}

pub(super) fn param(def: &mut FizDef, line: &Line) {
    let body = &mut def.body;
    body.empty_mass = line.or("M", 0.0);
    body.rotating_mass = line.or("Mred", 0.0);
    line.set(&mut body.rotating_mass_weighs, "MredWeight");
    body.max_speed = line.or("Vmax", 0.0);
    body.power = line.or("PWR", 0.0);
    body.sand_capacity = line.or("SandCap", 0.0);
    line.set(&mut body.sands_by_slip, "AutoSand");
    def.heating.power = line.or("HeatingP", 0.0);
    body.light_power = line.or("LightP", 0.0);

    let category = line.text("Category").unwrap_or("none");
    body.category = Category::from_word(category).unwrap_or_default();
    if body.category == Category::Unknown {
        line.at().error(format!(
            "Param. Category={category}: expected one of train, road, unimog, ship"
        ));
    }
    body.public_transport = line.get("PublicTransport");
    // the numbers of the types the original once had are common, and mean nothing there either
    let kind = line.text("Type").map(str::to_ascii_lowercase).unwrap_or_default();
    body.kind = TrainKind::from_word(&kind).unwrap_or_default();
    if body.kind == TrainKind::Generic && !kind.is_empty() && kind != "none" {
        let message = Message::new(
            "vehicle.type-untreated",
            "Param. Type={kind} has no special treatment",
        )
        .with("kind", &kind);
        line.at().tell(Severity::Info, message);
    }
    if body.kind == TrainKind::Emu {
        def.series.min_current_low = 1;
        def.series.min_current_high = 2;
        def.series.min_current = 1;
    }
}

/// A number at the start of an entry of a list, or the default with an error.
pub(super) fn listed_f64(text: &str, default: f64, key: &str, at: &At) -> f64 {
    leading_f64(text).map(|(value, _)| value).unwrap_or_else(|| {
        at.error(format!("{key}: `{text}` isn't a number, {default} used instead"));
        default
    })
}

/// A whole number at the start of an entry of a list, or the default with an error.
pub(super) fn listed_i32(text: &str, default: i32, key: &str, at: &At) -> i32 {
    leading_i64(text)
        .and_then(|(value, _)| i32::try_from(value).ok())
        .unwrap_or_else(|| {
            at.error(format!("{key}: `{text}` isn't a number, {default} used instead"));
            default
        })
}

pub(super) fn load(def: &mut FizDef, line: &Line) {
    let load = &mut def.load;
    let accepted = line.list("LoadAccepted", ',');
    if accepted.is_empty() {
        let keys = [
            "LoadMinOffset",
            "MaxLoad",
            "LoadQ",
            "OverLoadFactor",
            "LoadSpeed",
            "UnLoadSpeed",
        ];
        line.unused(&keys, "there is no LoadAccepted");
        return;
    }
    let mut offsets = line.list("LoadMinOffset", ',').into_iter();
    let mut min_offset = 0.0;
    for name in accepted {
        // the last offset given holds for the rest of the loads
        if let Some(offset) = offsets.next() {
            min_offset = listed_f64(offset, f64::from(min_offset), "LoadMinOffset", line.at()) as f32;
        }
        load.accepted.push(AcceptedLoad {
            name: name.to_lowercase(),
            min_offset,
        });
    }
    line.set(&mut load.max, "MaxLoad");
    line.set(&mut load.quantity, "LoadQ");
    line.set(&mut load.overload_factor, "OverLoadFactor");
    line.set(&mut load.loading_speed, "LoadSpeed");
    line.set(&mut load.unloading_speed, "UnLoadSpeed");
}

pub(super) fn headlights(def: &mut FizDef, line: &Line) {
    let lights = &mut def.lights.headlights;
    line.set(&mut lights.red, "LampRed");
    line.set(&mut lights.green, "LampGreen");
    line.set(&mut lights.blue, "LampBlue");
    line.set(&mut lights.dimmed, "DimmedMultiplier");
    line.set(&mut lights.normal, "NormalMultiplier");
    line.set(&mut lights.high_beam_dimmed, "HighbeamDimmedMultiplier");
    line.set(&mut lights.high_beam, "HighBeamMultiplier");
}

pub(super) fn dimensions(def: &mut FizDef, line: &Line) {
    let body = &mut def.body;
    line.set(&mut body.length, "L");
    line.set(&mut body.height, "H");
    line.set(&mut body.width, "W");
    line.set(&mut body.centre_of_gravity, "CoGH");
    body.drag = line.or("Cx", 0.3);
    // a flat wagon is as high as its floor; for others 0 is what older definitions count on
    body.floor = if body.height <= 2.0 {
        body.height as f32
    } else {
        0.0
    };
    line.set(&mut body.floor, "Floor");
}

pub(super) fn wheels(def: &mut FizDef, line: &Line) {
    let wheels = &mut def.wheels;
    line.set(&mut wheels.diameter, "D");
    wheels.leading_diameter = line.or("Dl", wheels.diameter);
    wheels.trailing_diameter = line.or("Dt", wheels.diameter);
    line.set(&mut wheels.gauge, "Tw");
    line.set(&mut wheels.inertia, "AIM");
    line.set(&mut wheels.axle_arrangement, "Axle");
    wheels.powered_axles = powered_axles(&wheels.axle_arrangement);
    wheels.axles = wheels
        .powered_axles
        .saturating_add(idle_axles(&wheels.axle_arrangement));
    wheels.roller_bearings = line.text("BearingType") == Some("Roll");
    wheels.polach.enabled = line.text("AdhesionModel") == Some("Polach");
    line.set(&mut wheels.bogie_axle_distance, "Ad");
    line.set(&mut wheels.bogie_distance, "Bd");
    line.set(&mut wheels.min_curve_radius, "Rmin");

    if wheels.inertia <= 0.0 {
        // an approximation made for the original
        let k = 472.0;
        wheels.inertia = k / 4.0 * f64::from(wheels.diameter).powf(4.0) * f64::from(wheels.axles);
        def.body.rotating_mass = k * f64::from(wheels.diameter).powf(2.0) * f64::from(wheels.axles);
        // without axles or wheels: the acceleration of the wheels is divided by it
        if wheels.inertia <= 0.0 {
            wheels.inertia = 1.0;
        }
    }
}

pub(super) fn polach(def: &mut FizDef, line: &Line) {
    let config = &mut def.wheels.polach;
    line.set(&mut config.dry.mu0, "DryMu0");
    line.set(&mut config.dry.adhesion_reduction, "DryKA");
    line.set(&mut config.dry.slip_reduction, "DryKS");
    line.set(&mut config.dry.infinite_slip_ratio, "DryA");
    line.set(&mut config.dry.slip_velocity_decay, "DryB");
    line.set(&mut config.wet.mu0, "WetMu0");
    line.set(&mut config.wet.adhesion_reduction, "WetKA");
    line.set(&mut config.wet.slip_reduction, "WetKS");
    line.set(&mut config.wet.infinite_slip_ratio, "WetA");
    line.set(&mut config.wet.slip_velocity_decay, "WetB");
    line.set(&mut config.sand_mu0, "SandMu0Add");
    line.set(&mut config.coupler_height, "CouplerHeight");
    line.set(&mut config.pivot_height, "PivotHeight");
    line.set(&mut config.pivot_base, "PivotBase");
    line.set(&mut config.bogie_base, "BogieBase");
    line.not_negative(&mut config.speed_a, "SpeedMuA");
    line.not_negative(&mut config.speed_b, "SpeedMuB");
    line.positive(&mut config.speed_c, "SpeedMuC");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The case of `test_fiz.cpp`.
    #[test]
    fn a_bus_is_told_by_its_word_or_without_it_by_the_passengers_it_takes() {
        let is_bus = |param: &str, load: &str| {
            let text = format!("Param. {param} M=10000 Vmax=80\nLoad: {load}\n");
            crate::fiz::read_fiz_text(
                &rsz_text::NoFiles,
                "",
                "bus.fiz",
                &text,
                &rsz_text::Diagnostics::default(),
            )
            .is_public_transport()
        };
        let many = "LoadAccepted=Passengers MaxLoad=90";
        let few = "LoadAccepted=Passengers MaxLoad=4";
        assert!(is_bus("Category=road", many));
        assert!(!is_bus("Category=road PublicTransport=No", many));
        assert!(!is_bus("Category=road", few));
        assert!(!is_bus("Category=road", "LoadAccepted=Coal MaxLoad=90"));
        // a minibus which says so
        assert!(is_bus("Category=road PublicTransport=Yes", few));
        // a rail vehicle never is one
        assert!(!is_bus("Category=train PublicTransport=Yes", many));
    }

    #[test]
    fn axles_are_counted_from_the_arrangement() {
        assert_eq!((powered_axles("Bo'Bo'"), idle_axles("Bo'Bo'")), (4, 0));
        assert_eq!((powered_axles("1'D1'"), idle_axles("1'D1'")), (4, 2));
        assert_eq!((powered_axles("2'2'"), idle_axles("2'2'")), (0, 4));
        assert_eq!((powered_axles("Co'Co'"), idle_axles("0-0")), (6, 0));
    }
}
