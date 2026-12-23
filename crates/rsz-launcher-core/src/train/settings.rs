// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp
//! What a scenery writes behind the coupling of a vehicle after a dot: the settings of its brake, the state of its wheels, a
//! cold start. Parts are parted by dots, as in `3.BPF.WF20`.

use serde::{Deserialize, Serialize};

/// Which setting of the brake a vehicle begins with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeSetting {
    /// Goods: slow.
    G,
    /// Passenger: quick.
    P,
    /// Rapid.
    R,
    /// Rapid with the magnetic rail brake.
    Mg,
}

impl BrakeSetting {
    /// The bits a vehicle has it by: see [`Facts::brake_settings`](crate::library::Facts::brake_settings).
    pub fn bits(self) -> u8 {
        match self {
            Self::G => 1,
            Self::P => 2,
            Self::R => 4,
            Self::Mg => 4 + 8,
        }
    }

    /// All of them.
    pub const ALL: [Self; 4] = [Self::G, Self::P, Self::R, Self::Mg];
}

/// Which mass the brake is set for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadSetting {
    /// Empty.
    Empty,
    /// The first of two settings for a loaded vehicle; one with a single setting stays at empty.
    PartlyLoaded,
    /// Loaded.
    Loaded,
}

/// Whether the brake works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrakeState {
    /// It works.
    #[default]
    Working,
    /// It is cut off.
    CutOff,
    /// It is cut off with air still in it, as for a trial of the emergency brake.
    CutOffFilled,
    /// It works, but has no air yet.
    Empty,
    /// The whole vehicle has no air: also the main pipe and the pantographs.
    NoAir,
}

/// What a vehicle is prepared with. What this program doesn't know is kept as it was written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CarSettings {
    /// The setting of the brake. Without one the vehicle takes its own.
    pub brake: Option<BrakeSetting>,
    /// Which mass the brake is set for. Without one the vehicle goes by its load.
    pub load: Option<LoadSetting>,
    /// Whether the brake works.
    pub state: BrakeState,
    /// The brake may be off or worn by lot: one vehicle in ten is cut off.
    pub sometimes_cut_off: bool,
    /// The brake is in a poor state by lot: one in five is cut off, others brake weaker.
    pub worn: bool,
    /// The size of the flats on the wheels, mm.
    pub flats: u32,
    /// A size up to which it is drawn by lot, and added.
    pub random_flats: u32,
    /// How often there are flats at all, per cent.
    pub flats_chance: Option<u32>,
    /// How often the bogies hunt, per cent.
    pub hunting: u32,
    /// The engine and the oil are as cold as the air.
    pub cold: bool,
    /// It is prepared for being hauled dead: brakes let go, battery off, and nobody drives it.
    pub hauled: bool,
    /// The most of a load, in place of what the definition says.
    pub max_load: Option<u32>,
    /// Parts of the text this program doesn't know.
    pub others: Vec<String>,
}

impl CarSettings {
    /// Reads the text after the dot. Nothing in it is an error: the game passes over what it doesn't know, too.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for part in text.split('.').filter(|part| !part.is_empty()) {
            let upper = part.to_ascii_uppercase();
            let known = match upper.as_bytes() {
                b"H" => {
                    settings.hauled = true;
                    true
                }
                [b'B', ..] => settings.read_brake(&upper),
                [b'W', _, _, ..] => settings.read_wheels(&upper),
                [b'T', rest @ ..] if !rest.is_empty() => {
                    settings.cold |= rest.contains(&b'A');
                    rest == b"A"
                }
                [b'L', rest @ ..] if !rest.is_empty() && rest.iter().all(u8::is_ascii_digit) => {
                    settings.max_load = upper.get(1..).and_then(|number| number.parse().ok());
                    settings.max_load.is_some()
                }
                _ => false,
            };
            if !known {
                settings.others.push(part.to_owned());
            }
        }
        settings
    }

    /// Whether every sign of the part is known. If not, the whole part stays as it is and sets nothing here.
    fn read_brake(&mut self, part: &str) -> bool {
        let signs = part.get(1..).unwrap_or_default().replace("<>", "o");
        if !signs.chars().all(|sign| "GPRMTHFN0EQ1Xo".contains(sign)) {
            return false;
        }
        // the original goes through them in this order, whatever their order in the text is, so the last one counts
        for (sign, setting) in [
            ('G', BrakeSetting::G),
            ('P', BrakeSetting::P),
            ('R', BrakeSetting::R),
            ('M', BrakeSetting::Mg),
        ] {
            if signs.contains(sign) {
                self.brake = Some(setting);
            }
        }
        for (sign, state) in [
            ('o', BrakeState::CutOffFilled),
            ('0', BrakeState::CutOff),
            ('E', BrakeState::Empty),
            ('Q', BrakeState::NoAir),
        ] {
            if signs.contains(sign) {
                self.state = state;
            }
        }
        for (sign, load) in [
            ('T', LoadSetting::Empty),
            ('H', LoadSetting::PartlyLoaded),
            ('F', LoadSetting::Loaded),
        ] {
            if signs.contains(sign) {
                self.load = Some(load);
            }
        }
        self.sometimes_cut_off |= signs.contains('1');
        self.worn |= signs.contains('X');
        true
    }

    fn read_wheels(&mut self, part: &str) -> bool {
        let mut read = Self::default();
        let mut rest = part.get(1..).unwrap_or_default();
        while let Some(sign) = rest.chars().next() {
            let digits = rest.get(sign.len_utf8()..).unwrap_or_default();
            let end = digits
                .find(|letter: char| !letter.is_ascii_digit())
                .unwrap_or(digits.len());
            let number: u32 = digits
                .get(..end)
                .and_then(|digits| digits.parse().ok())
                .unwrap_or(0);
            match sign {
                'F' => read.flats = number,
                'R' => read.random_flats = number,
                'P' => read.flats_chance = Some(number),
                'H' => read.hunting = number,
                _ => return false,
            }
            rest = digits.get(end..).unwrap_or_default();
        }
        self.flats = read.flats;
        self.random_flats = read.random_flats;
        self.flats_chance = read.flats_chance;
        self.hunting = read.hunting;
        true
    }

    /// The text for a scenery, without the dot before it; empty when nothing is set.
    pub fn text(&self) -> String {
        let mut brake = String::new();
        brake.push_str(self.brake.map_or("", |setting| match setting {
            BrakeSetting::G => "G",
            BrakeSetting::P => "P",
            BrakeSetting::R => "R",
            BrakeSetting::Mg => "M",
        }));
        brake.push_str(match self.load {
            None => "",
            Some(LoadSetting::Empty) => "T",
            Some(LoadSetting::PartlyLoaded) => "H",
            Some(LoadSetting::Loaded) => "F",
        });
        brake.push_str(match self.state {
            BrakeState::Working => "",
            BrakeState::CutOff => "0",
            BrakeState::CutOffFilled => "<>",
            BrakeState::Empty => "E",
            BrakeState::NoAir => "Q",
        });
        if self.sometimes_cut_off {
            brake.push('1');
        }
        if self.worn {
            brake.push('X');
        }
        let mut wheels = String::new();
        for (sign, number) in [('F', self.flats), ('R', self.random_flats), ('H', self.hunting)] {
            if number > 0 {
                wheels.push_str(&format!("{sign}{number}"));
            }
        }
        if let Some(chance) = self.flats_chance {
            wheels.push_str(&format!("P{chance}"));
        }
        let mut parts = Vec::new();
        if !brake.is_empty() {
            parts.push(format!("B{brake}"));
        }
        if !wheels.is_empty() {
            parts.push(format!("W{wheels}"));
        }
        if self.cold {
            parts.push("TA".to_owned());
        }
        if self.hauled {
            parts.push("H".to_owned());
        }
        parts.extend(self.max_load.map(|load| format!("L{load}")));
        parts.extend(self.others.iter().cloned());
        parts.join(".")
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn as_the_sceneries_write_them() {
        let settings = CarSettings::parse("bpf1.WF25R10P50H10.TA.h.L60.xyz");
        assert_eq!(
            (settings.brake, settings.load),
            (Some(BrakeSetting::P), Some(LoadSetting::Loaded))
        );
        assert!(settings.sometimes_cut_off && settings.cold && !settings.worn);
        assert_eq!(
            (
                settings.flats,
                settings.random_flats,
                settings.flats_chance,
                settings.hunting
            ),
            (25, 10, Some(50), 10)
        );
        assert_eq!(
            (settings.max_load, settings.others.clone()),
            (Some(60), vec!["xyz".to_owned()])
        );
        assert_eq!(settings.text(), "BPF1.WF25R10H10P50.TA.H.L60.xyz");
        // the rapid setting with the magnetic brake, and what is off
        assert_eq!(CarSettings::parse("BRM").brake, Some(BrakeSetting::Mg));
        assert_eq!(CarSettings::parse("BPQ").state, BrakeState::NoAir);
        assert_eq!(CarSettings::parse("B<>").state, BrakeState::CutOffFilled);
        assert_eq!(CarSettings::default().text(), "");
    }

    #[test]
    fn what_isnt_known_stays() {
        for text in ["BPZ", "WX5", "TB", "L", "ab", "WF"] {
            let settings = CarSettings::parse(text);
            assert_eq!(settings.text(), text, "{settings:?}");
        }
    }

    proptest! {
        #[test]
        fn written_and_read_again_it_is_the_same(text in "[A-Za-z0-9.<>ą]{0,30}") {
            let settings = CarSettings::parse(&text);
            prop_assert_eq!(CarSettings::parse(&settings.text()), settings);
        }
    }
}
