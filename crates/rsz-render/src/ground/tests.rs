// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn the_buffer_has_the_layout_of_the_shader() {
    let module = crate::shaders::parsed(&crate::shaders::SURFACE, true);
    let (_, found) = module
        .types
        .iter()
        .find(|(_, ty)| ty.name.as_deref() == Some("GroundData"))
        .expect("the struct is there");
    let naga::TypeInner::Struct { members, span } = &found.inner else {
        panic!("not a struct")
    };
    assert_eq!(*span as usize, size_of::<GroundData>());
    let names: Vec<&str> = members
        .iter()
        .filter_map(|member| member.name.as_deref())
        .collect();
    let ours = [
        "origin",
        "map",
        "snow",
        "drift",
        "wind",
        "plaster",
        "water",
        "marks",
        "marks_more",
        "lakes",
        "flags",
    ];
    assert_eq!(names, ours);
}

#[test]
fn who_says_nothing_gets_the_plain_cover() {
    let weather = Weather {
        snow_cover: 1.0,
        wetness: 0.5,
        ..Weather::default()
    };
    assert_eq!(cover_of(&GroundInput::default(), &weather), None);
    let only_water = GroundInput {
        water: Some(SurfaceWater {
            film: 0.2,
            ..SurfaceWater::default()
        }),
        ..GroundInput::default()
    };
    let (snow, water) = cover_of(&only_water, &weather).expect("water was given");
    assert!((snow.depth - 0.12).abs() < 1e-6, "the snow goes by the weather");
    assert_eq!((water.film, water.standing), (0.2, Some(0.2)));
}

#[test]
fn nonsense_is_brought_into_range() {
    let input = GroundInput {
        snow: Some(Snow {
            depth: f32::INFINITY,
            wetness: f32::NAN,
            drift_wind: Vec2::NAN,
            brought: -3.0,
            fresh: 9.0,
            ..Snow::default()
        }),
        water: Some(SurfaceWater {
            film: f32::NAN,
            standing: Some(7.0),
            ice: -1.0,
        }),
        ..GroundInput::default()
    };
    let (snow, water) = cover_of(&input, &Weather::default()).expect("something was given");
    assert_eq!(
        (snow.depth, snow.wetness, snow.brought, snow.fresh),
        (0.0, 0.0, 0.0, 1.0)
    );
    assert_eq!(snow.drift_wind, Vec2::ZERO);
    assert_eq!((water.film, water.standing, water.ice), (0.0, Some(1.0), 0.0));

    let settings = GroundSettings {
        map_size: 7,
        map_texel: f32::NAN,
        marks_size: 1 << 20,
        marks_texel: 0.0,
        marks_relief: 1000,
        ..GroundSettings::default()
    }
    .checked();
    assert_eq!((settings.map_size, settings.map_texel), (128, 0.5));
    assert_eq!((settings.marks_size, settings.marks_relief), (4096, 32));
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        let level = GroundSettings::of(quality);
        assert_eq!(level.clone().checked(), level, "{quality:?} is in range");
    }
}
