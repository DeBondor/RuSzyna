// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp (LoadFIZ_BuffCoupl)
//! The couplers of a definition in the shapes of `rsz_dynamics`.

use rsz_core::End;
use rsz_dynamics::collision::{BufferCategory, EndDefinition, buffer_curve};
use rsz_dynamics::coupler::{CouplerType, EndOverrides, EndParameters, Rating, strength_scatter};
use rsz_vehicle_def::fiz::{self, Coupler, CouplerKind};
use serde::{Deserialize, Serialize};

/// The coupler and the buffers of an end.
///
/// The couplings it takes, its cable and its kind are in the `.fiz` part of the definition.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CouplerDefinition {
    /// The rated springs and forces, in SI units.
    pub rating: Rating,
    /// What the definition gives besides.
    pub overrides: EndOverrides,
    /// How the end crushes past its buffers.
    pub crush: EndDefinition,
}

/// The kind of a coupler as `rsz_dynamics` calls it.
pub fn coupler_type(kind: CouplerKind) -> CouplerType {
    match kind {
        CouplerKind::None => CouplerType::None,
        CouplerKind::Articulated => CouplerType::Articulated,
        CouplerKind::Bare => CouplerType::Bare,
        CouplerKind::Chain => CouplerType::Chain,
        CouplerKind::Screw => CouplerType::Screw,
        CouplerKind::Automatic => CouplerType::Automatic,
    }
}

fn buffer_category(category: fiz::BufferCategory) -> BufferCategory {
    match category {
        fiz::BufferCategory::A => BufferCategory::A,
        fiz::BufferCategory::B => BufferCategory::B,
        fiz::BufferCategory::C => BufferCategory::C,
        fiz::BufferCategory::L => BufferCategory::L,
        fiz::BufferCategory::Passenger => BufferCategory::Passenger,
    }
}

impl CouplerDefinition {
    /// The coupler of an end of a definition.
    pub fn new(coupler: &Coupler) -> Self {
        let given = &coupler.given;
        let crush = &coupler.crush;
        Self {
            rating: Rating {
                kind: coupler_type(coupler.kind),
                buffer_stiffness: coupler.buffer_stiffness,
                buffer_travel: coupler.buffer_travel,
                buffer_force: coupler.buffer_force,
                draw_stiffness: coupler.draw_stiffness,
                draw_travel: coupler.draw_travel,
                draw_force: coupler.draw_force,
                beta: coupler.beta,
            },
            overrides: EndOverrides {
                slack: given.slack,
                buffers_progression: given.buffers_progression,
                draw_gear_progression: given.draw_gear_progression,
                buffers_unloading: given.buffers_unloading,
                draw_gear_unloading: given.draw_gear_unloading,
                yield_force: given.yield_force,
                breaking_elongation: given.breaking_elongation,
                link_stiffness: given.link_stiffness,
                crush_force: given.crush_force,
                solid_restitution: given.solid_restitution,
            },
            crush: EndDefinition {
                peak: crush.peak,
                plateau: crush.plateau,
                onset: crush.onset,
                densify: crush.densify,
                hardening: crush.hardening,
                ceiling: crush.ceiling,
                limit: crush.limit,
                crash_zone: crush.crash_zone,
                anticlimber: crush.anticlimber,
                buffer_height: crush.buffer_height,
                buffers: crush.buffers.map(buffer_category),
            },
        }
    }

    /// The end of one vehicle for the physical model: each coupling as made is a little stronger than its rated force, by
    /// the name of the vehicle and the end.
    pub fn parameters(&self, vehicle: &str, end: End) -> EndParameters {
        let mut parameters = EndParameters::from_rating(&self.rating, &self.overrides);
        let has_buffers = !matches!(
            self.rating.kind,
            CouplerType::None | CouplerType::Bare | CouplerType::Articulated
        );
        if let Some(category) = self.crush.buffers.filter(|_| has_buffers) {
            parameters.buffers = buffer_curve(category, parameters.buffers.progression);
        }
        parameters.link = parameters.link.scaled(strength_scatter(vehicle, end));
        parameters
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::wagon;

    #[test]
    fn each_coupling_is_a_little_stronger_than_rated() {
        let definition = CouplerDefinition::new(&wagon().couplers[End::Front]);
        let front = definition.parameters("wagon 1", End::Front);
        let rear = definition.parameters("wagon 1", End::Rear);
        for link in [front.link, rear.link] {
            assert!((850.0e3..=1.2 * 850.0e3).contains(&link.ultimate), "{link:?}");
        }
        assert_ne!(front.link, rear.link);
        assert_eq!(front, definition.parameters("wagon 1", End::Front));
    }

    #[test]
    fn buffers_of_a_category_replace_the_springs() {
        let mut coupler = wagon().couplers[End::Front].clone();
        coupler.crush.buffers = Some(fiz::BufferCategory::C);
        let definition = CouplerDefinition::new(&coupler);
        let parameters = definition.parameters("wagon", End::Front);
        assert_eq!(
            parameters.buffers,
            buffer_curve(BufferCategory::C, parameters.buffers.progression)
        );
        coupler.kind = CouplerKind::Bare;
        let bare = CouplerDefinition::new(&coupler).parameters("wagon", End::Front);
        assert_eq!(bare.buffers.stiffness, coupler.buffer_stiffness);
    }
}
