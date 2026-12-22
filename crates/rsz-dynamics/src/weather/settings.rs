// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/weatherphysics.h
//! What the weather does in the physics, as eu07.ini sets it (`physics.weather.*`).

use serde::{Deserialize, Serialize};

/// The settings of the weather in the physics.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Off (the default), the rain and the snow change the adhesion as they did before (0.85 and 0.75), and none of the rest
    /// works; on, each of them as it is set.
    pub enabled: bool,
    /// The state of the heads of the rails.
    pub adhesion: bool,
    /// The water and the ice on the brakes.
    pub brakes: bool,
    /// The wind in the drag.
    pub wind: bool,
    /// The drag by the density of the air at its temperature.
    pub air_density: bool,
    /// The ice on the wires breaking the contact of the pantographs.
    pub pantographs: bool,
    /// The wind blowing the wires aside: drawn so, and the pantographs meet them so (and lose them).
    pub wire_wind: bool,
    /// And their shadows blown aside with them.
    pub wire_shadows: bool,
    /// The breaks of the contact under a current strike an arc: its flash, its light and its crackle.
    pub arcs: bool,
    /// The glaze on the wires (gołoledź).
    pub glaze: bool,
    /// The hard rime on them (szadź twarda).
    pub rime_hard: bool,
    /// The soft rime and the hoarfrost (szadź miękka, sadź, szron).
    pub rime_soft: bool,
    /// The sleeve of wet snow.
    pub wet_snow: bool,

    /// The adhesion of a rail wet through, a share of the dry clean one.
    pub wet: f32,
    /// Of a little water on the dirt of a dry spell (the first drizzle, the dew), over the wet.
    pub emulsion: f32,
    /// Of glaze or frost on the head.
    pub ice: f32,
    /// Of snow on the head, 2 cm or more.
    pub snow: f32,
    /// Of the leaves crushed on the head, dry.
    pub leaves_dry: f32,
    /// And wet.
    pub leaves_wet: f32,
    /// The least all of it together gives.
    pub minimum: f32,
    /// How many leaves fall in the autumn, 0..2.
    pub leaves: f32,
    /// A rail cleaned by the wheels gets back what the weather lays on it over about this time, s.
    pub pass_recovery: f32,
    /// The sand gives at least this share of the dry rail.
    pub sand: f32,

    /// The friction of cast iron blocks wet, a share of the dry one.
    pub brake_wet_cast_iron: f32,
    /// Of composite ones wet.
    pub brake_wet_composite: f32,
    /// Of the pads of a disc wet.
    pub brake_wet_disc: f32,
    /// Of cast iron blocks iced.
    pub brake_ice_cast_iron: f32,
    /// Of composite ones iced.
    pub brake_ice_composite: f32,
    /// Of the pads of a disc iced.
    pub brake_ice_disc: f32,

    /// The drag grows with the angle of the wind across the vehicle: 1 + `wind_yaw` sin^2 of it.
    pub wind_yaw: f32,

    /// How often the ice on the wires breaks the contact, a scale of the rate.
    pub wire_ice_breaks: f32,
    /// The length of a break at 1 mm of ice, s.
    pub break_time: f32,
    /// The share of the breaks a pantograph gets behind another one on the same wire (the first one scrapes the ice off).
    pub trailing_share: f32,

    /// The tension of a contact wire, N.
    pub wire_tension: f32,
    /// Its diameter, m.
    pub wire_diameter: f32,

    /// How much the glaze breaks the contact: it is hard and smooth and holds the strip off the wire.
    pub break_glaze: f32,
    /// The hard rime, scraped off, a share of the glaze.
    pub break_rime_hard: f32,
    /// The soft rime crumbles.
    pub break_rime_soft: f32,
    /// The wet snow slides.
    pub break_wet_snow: f32,
    /// How bright the arcs are, 1 as measured.
    pub arc_brightness: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            adhesion: true,
            brakes: true,
            wind: true,
            air_density: true,
            pantographs: true,
            wire_wind: true,
            wire_shadows: true,
            arcs: true,
            glaze: true,
            rime_hard: true,
            rime_soft: true,
            wet_snow: true,
            wet: 0.75,
            emulsion: 0.6,
            ice: 0.3,
            snow: 0.5,
            leaves_dry: 0.5,
            leaves_wet: 0.25,
            minimum: 0.12,
            leaves: 1.0,
            pass_recovery: 600.0,
            sand: 0.8,
            brake_wet_cast_iron: 0.7,
            brake_wet_composite: 0.85,
            brake_wet_disc: 0.92,
            brake_ice_cast_iron: 0.6,
            brake_ice_composite: 0.45,
            brake_ice_disc: 0.5,
            wind_yaw: 1.5,
            wire_ice_breaks: 1.0,
            break_time: 0.08,
            trailing_share: 0.3,
            wire_tension: 10000.0,
            wire_diameter: 0.012,
            break_glaze: 1.0,
            break_rime_hard: 0.6,
            break_rime_soft: 0.25,
            break_wet_snow: 0.5,
            arc_brightness: 1.0,
        }
    }
}

/// A switch of the settings.
#[derive(Clone, Copy, Debug)]
pub struct Switch {
    /// Its key in eu07.ini.
    pub key: &'static str,
    /// Reads it.
    pub get: fn(&Settings) -> bool,
    /// Sets it.
    pub set: fn(&mut Settings, bool),
}

/// A number of the settings and its range.
#[derive(Clone, Copy, Debug)]
pub struct Number {
    /// Its key in eu07.ini.
    pub key: &'static str,
    /// The least it's held to.
    pub minimum: f32,
    /// The most.
    pub maximum: f32,
    /// The digits it's written with.
    pub decimals: usize,
    /// Reads it.
    pub get: fn(&Settings) -> f32,
    /// Sets it, as given: [`Settings::set_number`] holds it within the range.
    pub set: fn(&mut Settings, f32),
}

macro_rules! switches {
    ($($key:literal => $field:ident),* $(,)?) => {
        &[$(Switch { key: $key, get: |s| s.$field, set: |s, value| s.$field = value }),*]
    };
}

macro_rules! numbers {
    ($($key:literal => $field:ident, $minimum:literal..$maximum:literal, $decimals:literal);* $(;)?) => {
        &[$(Number {
            key: $key,
            minimum: $minimum,
            maximum: $maximum,
            decimals: $decimals,
            get: |s| s.$field,
            set: |s, value| s.$field = value,
        }),*]
    };
}

/// The switches of eu07.ini, in the order the settings show them.
pub const SWITCHES: &[Switch] = switches! {
    "physics.weather" => enabled,
    "physics.weather.adhesion" => adhesion,
    "physics.weather.brakes" => brakes,
    "physics.weather.wind" => wind,
    "physics.weather.airdensity" => air_density,
    "physics.weather.pantographs" => pantographs,
    "physics.weather.wirewind" => wire_wind,
    "physics.weather.wireshadows" => wire_shadows,
    "physics.weather.arcs" => arcs,
    "physics.weather.glaze" => glaze,
    "physics.weather.rimehard" => rime_hard,
    "physics.weather.rimesoft" => rime_soft,
    "physics.weather.wetsnow" => wet_snow,
};

/// The numbers of eu07.ini, in the order the settings show them.
pub const NUMBERS: &[Number] = numbers! {
    "physics.weather.wet" => wet, 0.3..1.0, 2;
    "physics.weather.emulsion" => emulsion, 0.3..1.0, 2;
    "physics.weather.ice" => ice, 0.1..1.0, 2;
    "physics.weather.snow" => snow, 0.1..1.0, 2;
    "physics.weather.leavesdry" => leaves_dry, 0.1..1.0, 2;
    "physics.weather.leaveswet" => leaves_wet, 0.05..1.0, 2;
    "physics.weather.minimum" => minimum, 0.05..0.5, 2;
    "physics.weather.leaves" => leaves, 0.0..2.0, 2;
    "physics.weather.passrecovery" => pass_recovery, 30.0..7200.0, 0;
    "physics.weather.sand" => sand, 0.0..1.0, 2;
    "physics.weather.brakewetcastiron" => brake_wet_cast_iron, 0.3..1.0, 2;
    "physics.weather.brakewetcomposite" => brake_wet_composite, 0.3..1.0, 2;
    "physics.weather.brakewetdisc" => brake_wet_disc, 0.3..1.0, 2;
    "physics.weather.brakeicecastiron" => brake_ice_cast_iron, 0.2..1.0, 2;
    "physics.weather.brakeicecomposite" => brake_ice_composite, 0.2..1.0, 2;
    "physics.weather.brakeicedisc" => brake_ice_disc, 0.2..1.0, 2;
    "physics.weather.windyaw" => wind_yaw, 0.0..4.0, 2;
    "physics.weather.wireicebreaks" => wire_ice_breaks, 0.0..4.0, 2;
    "physics.weather.breaktime" => break_time, 0.01..0.5, 3;
    "physics.weather.trailingshare" => trailing_share, 0.0..1.0, 2;
    "physics.weather.wiretension" => wire_tension, 3000.0..30000.0, 0;
    "physics.weather.wirediameter" => wire_diameter, 0.008..0.02, 4;
    "physics.weather.breakglaze" => break_glaze, 0.0..2.0, 2;
    "physics.weather.breakrimehard" => break_rime_hard, 0.0..2.0, 2;
    "physics.weather.breakrimesoft" => break_rime_soft, 0.0..2.0, 2;
    "physics.weather.breakwetsnow" => break_wet_snow, 0.0..2.0, 2;
    "physics.weather.arcbrightness" => arc_brightness, 0.0..4.0, 2;
};

impl Settings {
    /// Sets the switch of the key; false for a key that isn't one.
    pub fn set_switch(&mut self, key: &str, value: bool) -> bool {
        let Some(switch) = SWITCHES.iter().find(|switch| switch.key == key) else {
            return false;
        };
        (switch.set)(self, value);
        true
    }

    /// Sets the number of the key, held within its range; false for a key that isn't one, or a value that isn't a number.
    pub fn set_number(&mut self, key: &str, value: f32) -> bool {
        let Some(number) = NUMBERS.iter().find(|number| number.key == key) else {
            return false;
        };
        if value.is_nan() {
            return false;
        }
        (number.set)(self, value.clamp(number.minimum, number.maximum));
        true
    }

    /// The wind blows the wires of the catenary aside: the weather in the physics with its wind on the wires. Without it the
    /// spans are drawn, and met by the pantographs and the AI, where they hang still.
    pub fn wires_sway(&self) -> bool {
        self.enabled && self.wire_wind
    }
}
