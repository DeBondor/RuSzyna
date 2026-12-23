// SPDX-License-Identifier: MPL-2.0
//! What is the same in the shaders and here.

use super::*;
use crate::shaders::{SURFACE, parsed};

/// Bytes of a structure of a program.
pub(super) fn struct_size(program: &Program, name: &str) -> usize {
    let module = parsed(program, true);
    let found = module
        .types
        .iter()
        .find(|(_, ty)| ty.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no structure {name}"));
    match found.1.inner {
        naga::TypeInner::Struct { span, .. } => span as usize,
        _ => panic!("{name} is no structure"),
    }
}

#[test]
fn the_numbers_for_models_are_those_of_the_shader() {
    assert_eq!(struct_size(&SURFACE, "NatureData"), size_of::<NatureData>());
}

#[test]
fn higher_levels_do_not_do_less() {
    let levels = [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra].map(NatureSettings::of);
    assert!(!levels[0].grass && levels[1].grass);
    for pair in levels.windows(2) {
        assert!(pair[0].grass_reach <= pair[1].grass_reach);
        assert!(pair[0].grass_density <= pair[1].grass_density);
        assert!(pair[0].grass_blades <= pair[1].grass_blades);
        assert!(pair[0].terrain_detail <= pair[1].terrain_detail);
        assert!(pair[0].layer_side <= pair[1].layer_side);
    }
    for level in levels {
        assert_eq!(level.clone().checked(), level, "the levels are in range");
    }
    let broken = NatureSettings {
        grass_distance: f32::NAN,
        grass_density: -1.0,
        layer_side: 1000,
        grass_blades: u32::MAX,
        ..NatureSettings::default()
    }
    .checked();
    assert_eq!(
        (
            broken.grass_distance,
            broken.grass_density,
            broken.layer_side,
            broken.grass_blades
        ),
        (60.0, 0.0, 1024, 1_000_000)
    );
}

/// The features the shader tells apart are those of the materials.
#[test]
fn the_bits_of_the_materials_are_those_of_the_shader() {
    use crate::material::Features;
    let text = crate::shaders::wgsl!("nature/surface");
    for (name, feature) in [("SWAYS", Features::SWAYS), ("PASSES", Features::PASSES)] {
        assert!(
            text.contains(&format!("const {name} = {}u;", feature.0)),
            "{name}"
        );
    }
}
