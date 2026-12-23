// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Button.h, vehicle/Button.cpp
//! A lamp of a cab: a submodel for each of its two states, and a sound for each change.

use rsz_vehicle_def::cab::{Button, Lamp as Kind};

use crate::gauge::{Movement, Pose};
use crate::parts::CabParts;

/// A lamp.
#[derive(Clone, Debug, PartialEq)]
pub struct Lamp {
    /// What it shows.
    pub shows: Kind,
    is_lit: bool,
    lit: Option<String>,
    dark: Option<String>,
    sound_on: bool,
    sound_off: bool,
}

impl Lamp {
    /// A lamp the cab hasn't got. Its state is kept all the same: others go by it.
    pub fn missing(shows: Kind) -> Self {
        Self {
            shows,
            is_lit: false,
            lit: None,
            dark: None,
            sound_on: false,
            sound_off: false,
        }
    }

    /// A lamp of a definition.
    pub fn new(shows: Kind, definition: &Button, parts: &CabParts) -> Self {
        let find = |state: &str| {
            Some(format!("{}{state}", definition.submodel)).filter(|name| parts.has_for_lamp(name))
        };
        Self {
            lit: find("_on"),
            dark: find("_off"),
            sound_on: definition
                .sound_on
                .as_ref()
                .is_some_and(|sound| !sound.is_empty()),
            sound_off: definition
                .sound_off
                .as_ref()
                .is_some_and(|sound| !sound.is_empty()),
            ..Self::missing(shows)
        }
    }

    /// Whether any of its submodels is there.
    pub fn is_present(&self) -> bool {
        self.lit.is_some() || self.dark.is_some()
    }

    /// Whether it is lit.
    pub fn is_lit(&self) -> bool {
        self.is_lit
    }

    /// The submodel which is seen while it is lit, for the light it gives.
    pub fn lit_submodel(&self) -> Option<&str> {
        self.lit.as_deref()
    }

    /// The submodel its sounds come from.
    pub fn submodel(&self) -> Option<&str> {
        self.lit.as_deref().or(self.dark.as_deref())
    }

    /// Lights it or puts it out. Returns whether the change is heard.
    pub fn turn(&mut self, lit: bool) -> bool {
        let changed = self.is_lit != lit;
        self.is_lit = lit;
        changed && if lit { self.sound_on } else { self.sound_off }
    }

    /// Which of its submodels is seen.
    pub fn poses(&self) -> impl Iterator<Item = Pose<'_>> {
        let states = [(&self.lit, self.is_lit), (&self.dark, !self.is_lit)];
        states.into_iter().filter_map(|(submodel, visible)| {
            submodel.as_deref().map(|submodel| Pose {
                submodel,
                movement: Movement::None,
                visible: Some(visible),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::sound::SoundDef;

    use super::*;

    #[test]
    fn a_lamp_shows_one_of_its_submodels_and_clicks() {
        let definition = Button {
            submodel: "red".to_owned(),
            sound_on: Some(SoundDef::single("click")),
            sound_off: None,
        };
        let parts = CabParts::of_names(["red_on", "red_off"]);
        let mut lamp = Lamp::new(Kind::Radio, &definition, &parts);
        assert!(lamp.is_present() && !lamp.is_lit());
        assert!(lamp.turn(true));
        assert!(!lamp.turn(true));
        let seen: Vec<_> = lamp.poses().map(|pose| (pose.submodel, pose.visible)).collect();
        assert_eq!(seen, [("red_on", Some(true)), ("red_off", Some(false))]);
        // no sound for that one
        assert!(!lamp.turn(false));

        let missing = Lamp::new(Kind::Radio, &definition, &CabParts::default());
        assert!(!missing.is_present() && missing.poses().count() == 0);
    }
}
