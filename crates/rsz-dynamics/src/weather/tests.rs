// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_weatherphysics.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};
use proptest::prelude::*;

fn weather() -> Settings {
    Settings::default()
}

#[test]
fn a_dry_clean_rail_keeps_all_of_its_adhesion() {
    assert_eq!(adhesion_factor(&weather(), &Railhead::default(), 0.0, None), 1.0);
}

#[test]
fn a_little_water_on_the_dirt_is_worse_than_the_washed_rail() {
    // the states of the rail the original runs its weather to: ten minutes of a drizzle on two days of dirt, an hour of rain
    let state = |water, dirt| Railhead {
        water,
        dirt,
        ..Railhead::default()
    };
    let drizzle = adhesion_factor(&weather(), &state(0.2, 0.85), 0.0, None);
    let washed = adhesion_factor(&weather(), &state(0.95, 0.05), 0.0, None);
    assert!(drizzle < washed);
    approx_eps(washed, f64::from(weather().wet), 0.05);
    assert!(drizzle < 0.55);
    // and the ice on it
    let frozen = Railhead {
        ice: 0.95,
        ..Railhead::default()
    };
    assert!(adhesion_factor(&weather(), &frozen, 0.0, None) < 0.35);
}

#[test]
fn the_wheels_going_over_a_rail_clean_it_for_the_ones_behind_them() {
    let leaves = Railhead {
        leaves: 1.0,
        water: 1.0,
        ..Railhead::default()
    };
    let factor = |since| adhesion_factor(&weather(), &leaves, 0.0, since);
    let (untouched, just, hour) = (factor(None), factor(Some(1.0)), factor(Some(3600.0)));
    assert!(untouched < 0.25);
    assert!(just > untouched * 2.0);
    assert!(hour < just);
    approx_eps(hour, untouched, 0.05);
}

#[test]
fn snow_on_the_head_of_the_rail_takes_the_adhesion_down_the_least_is_kept() {
    let snow = adhesion_factor(&weather(), &Railhead::default(), 0.05, None);
    approx(snow, f64::from(weather().snow));
    let worst = Railhead {
        water: 1.0,
        dirt: 1.0,
        ice: 1.0,
        leaves: 1.0,
    };
    approx(
        adhesion_factor(&weather(), &worst, 0.05, None),
        f64::from(weather().minimum),
    );
}

#[test]
fn the_sand_gives_back_a_share_of_the_dry_rail_on_a_slippery_one_on_a_dry_one_as_before() {
    assert_eq!(sanded(&weather(), 0.15, 0.15, 1.25), 1.25);
    let leaves = sanded(&weather(), 0.03, 0.15, 1.25);
    approx(0.03 * leaves, 0.15 * f64::from(weather().sand));
    assert_eq!(sanded(&weather(), 0.0, 0.15, 1.25), 1.25);
}

#[test]
fn the_rain_wets_the_brakes_the_braking_dries_them_the_snow_ices_them_in_a_frost() {
    let mut brakes = BrakeState::default();
    let rainy = BrakeWeather {
        rain: 1.0,
        snow: 0.0,
        temperature: 10.0,
    };
    for _ in 0..600 {
        brakes.update(&rainy, 25.0, 0.0, 40000.0, 1.0);
    }
    assert!(brakes.water > 0.9);
    let wet = brakes.friction_factor(&weather(), BrakeMaterial::CastIron);
    approx_eps(wet, f64::from(weather().brake_wet_cast_iron), 0.05);
    // a few seconds of a full braking of a 40 t wagon at 70 km/h dry them
    for _ in 0..3 {
        brakes.update(&rainy, 20.0, 40000.0 * 20.0, 40000.0, 1.0);
    }
    assert!(brakes.water < 0.1);

    let mut frozen = BrakeState::default();
    let snowy = BrakeWeather {
        rain: 0.0,
        snow: 1.0,
        temperature: -8.0,
    };
    for _ in 0..1800 {
        frozen.update(&snowy, 30.0, 0.0, 40000.0, 1.0);
    }
    assert!(frozen.ice > 0.7);
    assert!(frozen.friction_factor(&weather(), BrakeMaterial::Composite) < 0.6);
}

#[test]
fn the_drag_of_the_calm_air_at_15_degrees_and_what_the_wind_changes() {
    const DRAG: f64 = 3.0;
    let yaw = f64::from(weather().wind_yaw);
    let force = |velocity, along, across| aerodynamic_force(DRAG, velocity, along, across, 1.0, yaw);
    let calm = force(20.0, 0.0, 0.0);
    approx(calm, -DRAG * 400.0);
    // a head wind holds back, a following one pushes a vehicle at a stand
    assert!(force(20.0, -10.0, 0.0) < calm);
    assert!(force(0.0, 15.0, 0.0) > 0.0);
    // the wind across adds to it
    assert!(force(20.0, 0.0, 10.0) < calm);
    // the cold air is denser
    assert!(air_density(-15.0) > 1.1);
    approx(air_density(15.0), 1.0);
}

#[test]
fn the_ice_on_the_wires_breaks_the_contact_more_at_speed_less_behind_another_pantograph() {
    let rate = |ice, speed, leading| break_rate(&weather(), ice, 0.0, speed, leading);
    assert_eq!(rate(0.0, 30.0, true), 0.0);
    let fast = rate(0.003, 30.0, true);
    assert!(fast > rate(0.003, 10.0, true) * 3.0);
    approx(
        rate(0.003, 30.0, false),
        fast * f64::from(weather().trailing_share),
    );
    approx(
        break_length(&weather(), 0.004, 0.5),
        f64::from(weather().break_time) * 2.0,
    );
}

#[test]
fn a_gale_blows_a_span_of_the_catenary_off_the_strip_of_a_pantograph_a_breeze_doesnt() {
    // a span of 65 m square across the wind, a wire of 12 mm at 10 kN
    let sway = |wind, ice| wire_sway(&weather(), 65.0, wind, ice, 1.0);
    assert!(sway(10.0, 0.0) < 0.05);
    approx_eps(sway(20.0, 0.0), 0.186, 0.05);
    let gale = sway(30.0, 0.0);
    approx_eps(gale, 0.419, 0.05);
    // with the stagger of 0.3 m the gale takes the wire past half the strip of an AKP-4E (0.635 m)
    assert!(gale + 0.3 > 0.635);
    // towards where the wind blows, more with the ice on the wire
    approx(sway(-30.0, 0.0), -gale);
    assert!(sway(30.0, 0.005) > gale * 1.5);
    // none at the supports, all of it in the middle
    assert_eq!([0.0, 0.5, 1.0].map(sway_profile), [0.0, 1.0, 0.0]);
}

#[test]
fn the_glaze_breaks_the_contact_most_the_soft_rime_least_an_arc_needs_a_current() {
    let glaze = WireIce {
        glaze: 0.002,
        ..WireIce::default()
    };
    let soft = WireIce {
        rime_soft: 0.002,
        ..WireIce::default()
    };
    let (glaze, soft) = (contact_ice(&weather(), &glaze), contact_ice(&weather(), &soft));
    approx(glaze, 0.002);
    approx(soft, 0.002 * f64::from(weather().break_rime_soft));
    let rate = |ice| break_rate(&weather(), ice, 0.0, 25.0, true);
    assert!(rate(soft) < rate(glaze));
    assert_eq!(arc_strength(0.0), 0.0);
    assert_eq!(arc_strength(-800.0), 1.0);
    assert!((0.3..0.7).contains(&arc_strength(300.0)));
}

#[test]
fn off_by_default_the_friction_of_the_track_is_the_one_of_before() {
    assert!(!weather().enabled);
    assert!(!weather().wires_sway());
    // the product in single precision
    assert_eq!(
        plain_friction(0.15, 1.1, 0.85),
        f64::from(0.15_f32 * 1.1_f32 * 0.85_f32)
    );
}

#[test]
fn the_settings_by_their_keys() {
    let mut settings = weather();
    assert!(settings.set_switch("physics.weather", true));
    assert!(settings.wires_sway());
    assert!(settings.set_switch("physics.weather.wirewind", false));
    assert!(!settings.wires_sway());
    assert!(!settings.set_switch("physics.weather.nothing", true));
    assert!(settings.set_number("physics.weather.wet", 0.5));
    assert_eq!(settings.wet, 0.5);
    // held within the range
    assert!(settings.set_number("physics.weather.minimum", -4.0));
    assert_eq!(settings.minimum, 0.05);
    assert!(!settings.set_number("physics.weather.wet", f32::NAN));
    assert!(!settings.set_number("physics.weather", 1.0));
    // each key sets a number of its own, and every default lies within its range
    for number in NUMBERS {
        let value = (number.get)(&weather());
        assert!(
            (number.minimum..=number.maximum).contains(&value),
            "{}",
            number.key
        );
        let mut changed = weather();
        let other = if value == number.minimum {
            number.maximum
        } else {
            number.minimum
        };
        assert!(changed.set_number(number.key, other));
        assert_eq!((number.get)(&changed), other);
        assert!(changed.set_number(number.key, value));
        assert_eq!(changed, weather());
    }
    for switch in SWITCHES {
        let mut changed = weather();
        let value = (switch.get)(&changed);
        assert!(changed.set_switch(switch.key, !value));
        assert_eq!((switch.get)(&changed), !value);
        assert!(changed.set_switch(switch.key, value));
        assert_eq!(changed, weather());
    }
}

proptest! {
    #[test]
    fn the_adhesion_and_the_brakes_stay_within_their_shares(
        water: f32, dirt: f32, ice: f32, leaves: f32, snow in 0.0_f64..2.0, since in proptest::option::of(-10.0_f64..1e5),
        steps in proptest::collection::vec((0.0_f64..1.0, 0.0_f64..1.0, -30.0_f64..40.0, 0.0_f64..60.0, 0.0_f64..5e6), 1..30),
    ) {
        let rail = Railhead { water, dirt, ice, leaves };
        let factor = adhesion_factor(&weather(), &rail, snow, since);
        prop_assert!((f64::from(weather().minimum)..=1.0).contains(&factor));
        let mut brakes = BrakeState::default();
        for (rain, snow, temperature, speed, power) in steps {
            brakes.update(&BrakeWeather { rain, snow, temperature }, speed, power, 4e4, 1.0);
            prop_assert!((0.0..=1.0).contains(&brakes.water) && (0.0..=1.0).contains(&brakes.ice));
        }
    }
}
