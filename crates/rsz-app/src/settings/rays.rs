// SPDX-License-Identifier: MPL-2.0
//! Reflections by ray tracing, as the game sees them: whether the card can, and which things are vehicles.

use rsz_core::VehicleId;
use rsz_launcher_core::settings::Section;
use rsz_launcher_core::text::Message;
use rsz_render::{Ids, RayInput, RaySupport};

use crate::stage::ids;
use crate::text::say;

/// Says beside the setting why it does nothing, when the card can't.
pub fn explain(sections: &mut [Section], support: RaySupport) {
    let why = match support {
        RaySupport::NotAsked | RaySupport::There => return,
        RaySupport::NoRays => say("rays.none"),
        RaySupport::FewTextures => say("rays.few"),
        RaySupport::Refused => say("rays.refused"),
    };
    let setting = sections
        .iter_mut()
        .flat_map(|section| &mut section.settings)
        .find(|setting| setting.id == "graphics.ray_tracing");
    if let Some(setting) = setting {
        let help = &setting.help;
        setting.help = Message {
            key: help.key.clone(),
            pl: format!("{} {}", why.pl, help.pl),
            en: format!("{} {}", why.en, help.en),
        };
    }
}

/// Which things are vehicles, and the one the camera is in: seen from its own seat a cab would only mirror itself, and the original leaves
/// it out as well.
pub fn input(inside: Option<VehicleId>) -> RayInput {
    /// The parts of one vehicle have numbers up to this.
    const PARTS: u64 = 0x3ff;
    RayInput {
        vehicles: Some(Ids {
            first: ids::VEHICLE,
            last: ids::PERSON - 1,
        }),
        left_out: inside.map(|vehicle| {
            let first = ids::VEHICLE | u64::from(vehicle.0) << 10;
            Ids {
                first,
                last: first | PARTS,
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::settings::{self, Settings};

    use super::*;

    fn help(support: RaySupport) -> Message {
        let mut sections = settings::sections(&Settings::default());
        explain(&mut sections, support);
        let mut all = sections.into_iter().flat_map(|section| section.settings);
        all.find(|setting| setting.id == "graphics.ray_tracing")
            .expect("the setting is there")
            .help
    }

    #[test]
    fn the_setting_says_why_it_does_nothing() {
        let usual = help(RaySupport::There);
        assert_eq!(help(RaySupport::NotAsked), usual);
        for lacking in [RaySupport::NoRays, RaySupport::FewTextures, RaySupport::Refused] {
            let told = help(lacking);
            assert!(told.en.starts_with("Not available"), "{}", told.en);
            assert!(told.pl.starts_with("Niedostępne"), "{}", told.pl);
            assert!(told.en.ends_with(&usual.en) && told.pl.ends_with(&usual.pl));
        }
    }

    #[test]
    fn the_vehicle_one_sits_in_is_left_out_with_all_its_parts_and_no_other() {
        let outside = input(None);
        assert_eq!(outside.left_out, None);
        let own = input(Some(VehicleId(7))).left_out.expect("one is left out");
        let part = |vehicle: u64, number: u64| ids::VEHICLE | vehicle << 10 | number;
        assert_eq!((own.first, own.last), (part(7, 0), part(8, 0) - 1));
        let vehicles = outside.vehicles.expect("vehicles are told apart");
        assert!(vehicles.first <= own.first && own.last <= vehicles.last);
        assert!(vehicles.last < ids::PERSON && ids::OBJECT < vehicles.first);
    }
}
