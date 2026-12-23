// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp (init_sections), vehicle/dynamic/animations.cpp (toggle_lights, set_cab_lights), vehicle/dynamic/load.cpp (update_load_sections), vehicle/dynamic/visual.cpp
//! The sections of the simple interior: how each is lit, and the people in it.
//!
//! The load model of a coach has a submodel for each section with a child for each group of people; as the coach fills, more of
//! them show, in a shuffled order, the corridors last.

use rsz_core::Rng;
use rsz_model::{Model, SubmodelId};
use rsz_physics::VehicleState;
use serde::{Deserialize, Serialize};

/// The most sections of a kind.
const MOST_SECTIONS: usize = 256;
/// The most pieces of a load a section is given.
const MOST_CHUNKS: usize = 1024;

/// What a section is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SectionKind {
    /// A cab: 1 the front one, 2 the rear one, 0 the middle one. Its light is that of the cab.
    Cab(u8),
    /// A corridor, always lit with the others.
    Corridor,
    /// A compartment: one in four has its light down.
    Compartment,
    /// Load on the outside, in the model of the vehicle itself.
    Outside,
}

/// A section.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// The name of its submodel, and of the one with its load.
    pub name: String,
    /// Which one it is: in the simple interior, for the load outside in the model of the vehicle.
    pub submodel: SubmodelId,
    /// What it is.
    pub kind: SectionKind,
    /// The submodel of the load model it is filled with, and its pieces.
    pub load: Option<(SubmodelId, usize)>,
}

/// The sections of a vehicle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Interior {
    sections: Vec<Section>,
    /// Which section each next piece of the load shows in.
    order: Vec<u16>,
}

/// The lights of the sections.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SectionLights {
    levels: Vec<f32>,
    /// They are on.
    pub on: bool,
}

impl Interior {
    /// Finds the sections in the simple interior and in the model of the vehicle.
    pub fn find(interior: Option<&Model>, main: Option<&Model>) -> Self {
        let mut found = Self::default();
        if let Some(interior) = interior {
            for cab in 0..3 {
                let name = format!("cab{cab}");
                if let Some(submodel) = interior.find(&name) {
                    found.sections.push(Section {
                        name,
                        submodel,
                        kind: SectionKind::Cab(cab),
                        load: None,
                    });
                }
            }
            for (prefix, kind) in [
                ("corridor", SectionKind::Corridor),
                ("korytarz", SectionKind::Corridor),
                ("compartment", SectionKind::Compartment),
                ("przedzial", SectionKind::Compartment),
            ] {
                found.series(interior, prefix, kind);
            }
        }
        if let Some(main) = main {
            found.series(main, "external_load", SectionKind::Outside);
        }
        found
    }

    /// Those named `<prefix>N`, or `<prefix>0N` under 10, from 0 or 1 on without a gap.
    fn series(&mut self, model: &Model, prefix: &str, kind: SectionKind) {
        for number in 0..MOST_SECTIONS {
            let plain = format!("{prefix}{number}");
            let found = model.find(&plain).map(|submodel| (plain, submodel)).or_else(|| {
                let padded = format!("{prefix}0{number}");
                let submodel = if number < 10 { model.find(&padded) } else { None };
                submodel.map(|submodel| (padded, submodel))
            });
            if let Some((name, submodel)) = found {
                self.sections.push(Section {
                    name,
                    submodel,
                    kind,
                    load: None,
                });
            } else if number >= 1 {
                break;
            }
        }
    }

    /// The sections.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Another model of the load, or none: finds its pieces in each section and shuffles them.
    pub fn set_load(&mut self, load: Option<&Model>, dice: &mut Rng) {
        self.order.clear();
        for (index, section) in self.sections.iter_mut().enumerate() {
            section.load = load.and_then(|model| {
                let submodel = model.find(&section.name)?;
                Some((submodel, model.get(submodel)?.children().len().min(MOST_CHUNKS)))
            });
            let pieces = section.load.map_or(0, |(_, pieces)| pieces);
            self.order.extend(std::iter::repeat_n(index as u16, pieces));
        }
        for last in (1..self.order.len()).rev() {
            let other = (dice.next_u64() % (last as u64 + 1)) as usize;
            self.order.swap(last, other);
        }
        let sections = &self.sections;
        // stable: the compartments keep their shuffled order, and so do the others after them
        self.order
            .sort_by_key(|index| sections[usize::from(*index)].kind != SectionKind::Compartment);
    }

    /// How many pieces of its load each section shows: the first ones of its submodel.
    pub fn pieces_shown(&self, state: &VehicleState) -> Vec<usize> {
        let load = &state.load;
        let share = if load.capacity == 0.0 {
            0.0
        } else {
            f64::from(load.amount / load.capacity)
        };
        let shown = (share * self.order.len() as f64 - f64::from(0.001_f32)).ceil();
        let mut pieces = vec![0; self.sections.len()];
        for index in self.order.iter().take(shown.max(0.0) as usize) {
            pieces[usize::from(*index)] += 1;
        }
        pieces
    }
}

impl SectionLights {
    /// Switches the lights of the sections, but not of the cabs.
    fn toggle(&mut self, interior: &Interior, dice: &mut Rng) {
        self.on = !self.on;
        self.levels.resize(interior.sections.len(), 0.0);
        for (level, section) in self.levels.iter_mut().zip(&interior.sections) {
            *level = match (section.kind, self.on) {
                (SectionKind::Cab(_), _) => *level,
                (SectionKind::Outside, true) => *level,
                (_, false) => 0.0,
                (SectionKind::Corridor, true) => 0.75,
                (SectionKind::Compartment, true) => {
                    if dice.unit() < 0.75 {
                        0.75
                    } else {
                        0.10
                    }
                }
            };
        }
    }

    /// Follows the switch of the compartment lights. Without anybody to drive the train the lights go off.
    pub fn follow(&mut self, interior: &Interior, state: &VehicleState, driven: bool, dice: &mut Rng) {
        let wanted = driven && state.electrics.lights.compartments.active;
        if self.on != wanted {
            self.toggle(interior, dice);
        }
    }

    /// The light of a cab as the crew set it.
    pub fn set_cab(&mut self, interior: &Interior, cab: u8, level: f32) {
        self.levels.resize(interior.sections.len(), 0.0);
        for (own, section) in self.levels.iter_mut().zip(&interior.sections) {
            if section.kind == SectionKind::Cab(cab) {
                *own = level;
            }
        }
    }

    /// How strongly each section is lit now.
    pub fn levels<'s>(
        &'s self,
        interior: &'s Interior,
        state: &'s VehicleState,
    ) -> impl Iterator<Item = f32> {
        let compartments = state.electrics.lights.compartment_intensity;
        interior.sections.iter().enumerate().map(move |(index, section)| {
            let level = self.levels.get(index).copied().unwrap_or_default();
            if matches!(section.kind, SectionKind::Cab(_)) {
                level
            } else {
                level * compartments
            }
        })
    }
}

/// Whether the simple model of a cab (0 the middle one, 1 the front one, 2 the rear one) shows: not from inside the detailed
/// one. `riding` is the number of the cab the camera is in, of this vehicle; `joint` is whether one detailed model has all cabs.
pub fn is_cab_shown(cab: u8, riding: Option<u8>, joint: bool) -> bool {
    riding.is_none_or(|riding| !joint && riding != cab)
}

#[cfg(test)]
mod tests {
    use rsz_model::{Kind, Submodel};
    use rsz_physics::rig::Rig;

    use super::*;

    fn model(names: &[(&str, usize)]) -> Model {
        let mut model = Model::default();
        for (name, children) in names {
            let top = model.add(None, Submodel::new(*name, Kind::Group));
            for _ in 0..*children {
                model.add(Some(top), Submodel::new("", Kind::Group));
            }
        }
        model
    }

    fn coach() -> Interior {
        let names = [
            "cab1",
            "cab2",
            "corridor01",
            "compartment0",
            "compartment1",
            "compartment02",
            "compartment4",
        ];
        let interior = model(&names.map(|name| (name, 0)));
        Interior::find(Some(&interior), Some(&model(&[("external_load0", 0)])))
    }

    fn state(change: impl FnOnce(&mut VehicleState)) -> VehicleState {
        let mut rig = Rig::new();
        let id = rig.wagon("coach");
        let mut state = rig.state(id).clone();
        change(&mut state);
        state
    }

    #[test]
    fn sections_are_numbered_from_0_or_1_without_a_gap() {
        let interior = coach();
        let names: Vec<_> = interior
            .sections()
            .iter()
            .map(|section| section.name.as_str())
            .collect();
        let expected = [
            "cab1",
            "cab2",
            "corridor01",
            "compartment0",
            "compartment1",
            "compartment02",
            "external_load0",
        ];
        assert_eq!(names, expected);
        assert_eq!(Interior::find(None, None), Interior::default());
    }

    #[test]
    fn people_fill_the_compartments_before_the_corridor() {
        let mut interior = coach();
        let load = model(&[
            ("corridor01", 2),
            ("compartment0", 3),
            ("compartment1", 5),
            ("other", 7),
        ]);
        interior.set_load(Some(&load), &mut Rng::named(3, "coach"));
        let shown = |amount| {
            interior.pieces_shown(&state(|state| {
                state.load.capacity = 100.0;
                state.load.amount = amount;
            }))
        };
        assert_eq!(shown(0.0), [0; 7]);
        assert_eq!(shown(1.0).iter().sum::<usize>(), 1);
        assert_eq!(shown(80.0), [0, 0, 0, 3, 5, 0, 0]);
        assert_eq!(shown(100.0), [0, 0, 2, 3, 5, 0, 0]);
        // some of each before all of any: the pieces are shuffled
        let half = shown(40.0);
        assert!(half[3] > 0 && half[4] > 0, "{half:?}");
        interior.set_load(None, &mut Rng::named(3, "coach"));
        assert_eq!(
            interior.pieces_shown(&state(|state| state.load.amount = 5.0)),
            [0; 7]
        );
    }

    #[test]
    fn the_lights_follow_the_switch_while_somebody_drives() {
        let interior = coach();
        let mut lights = SectionLights::default();
        let mut dice = Rng::named(3, "lights");
        let on = state(|state| {
            state.electrics.lights.compartments.active = true;
            state.electrics.lights.compartment_intensity = 0.5;
        });
        lights.set_cab(&interior, 1, 0.4);
        lights.follow(&interior, &on, false, &mut dice);
        assert!(!lights.on);
        lights.follow(&interior, &on, true, &mut dice);
        let levels: Vec<_> = lights.levels(&interior, &on).collect();
        assert_eq!(
            (levels[0], levels[1], levels[2], levels[6]),
            (0.4, 0.0, 0.375, 0.0)
        );
        assert!(
            levels[3..6].iter().all(|level| [0.375, 0.05].contains(level)),
            "{levels:?}"
        );
        let mut dim = 0;
        for _ in 0..1000 {
            lights.toggle(&interior, &mut dice);
            dim += lights.levels.iter().filter(|level| **level == 0.10).count();
        }
        // a quarter of three compartments, on in every other round
        assert!((300..450).contains(&dim), "{dim}");
        lights.follow(&interior, &on, false, &mut dice);
        assert_eq!(
            lights.levels(&interior, &on).collect::<Vec<_>>(),
            [0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn the_simple_cab_hides_from_whoever_is_in_the_detailed_one() {
        assert!(is_cab_shown(1, None, true));
        assert!(!is_cab_shown(1, Some(1), false) && is_cab_shown(2, Some(1), false));
        assert!(!is_cab_shown(2, Some(1), true));
    }
}
