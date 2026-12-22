// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_st43.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};

/// A motor of about 200 kW.
fn motor() -> SeriesMotor {
    SeriesMotor {
        flux_saturation: 4.0,
        flux_knee: 400.0,
        flux_slope: 0.001,
        armature_reaction: 0.05,
        resistance: 0.05,
        idle_loss: 4000.0,
        load_loss: 2000.0,
        rated_speed: 700.0,
        rated_current: 600.0,
        ..SeriesMotor::default()
    }
}

#[test]
fn the_windings_take_as_long_to_warm_with_the_blowers_off_but_cool_slower() {
    let motor = motor();
    // from the air's temperature the heat alone warms them, the same with the blowers or without
    let blown = motor.heat(20.0, 820.0, 1.0, 20.0, true, 1.0) - 20.0;
    let still = motor.heat(20.0, 820.0, 1.0, 20.0, false, 1.0) - 20.0;
    assert!(blown > 0.0);
    approx(still, blown);
    // warm and carrying nothing, they give their heat away at a quarter of the rate
    let cooled = 120.0 - motor.heat(120.0, 0.0, 1.0, 20.0, true, 1.0);
    let kept = 120.0 - motor.heat(120.0, 0.0, 1.0, 20.0, false, 1.0);
    approx(kept, STILL_AIR_COOLING * cooled);
}

#[test]
fn the_flux_turns_with_the_current_and_its_slope_is_its_derivative() {
    let tanh = motor();
    let froelich = SeriesMotor {
        flux_saturation: 0.0,
        froelich: Some(Froelich {
            slope: 0.012,
            bend: 0.002,
        }),
        flux_residual: 0.1,
        ..motor()
    };
    for motor in [tanh, froelich] {
        assert!(motor.is_defined());
        for current in [50.0, 300.0, 900.0] {
            for share in [1.0, 0.4] {
                assert_eq!(motor.flux(-current, share), -motor.flux(current, share));
                let slope = (motor.flux(current + 0.01, share) - motor.flux(current - 0.01, share)) / 0.02;
                approx_eps(motor.flux_slope_at(current, share), slope, 1e-6);
                assert_eq!(
                    motor.flux_slope_at(-current, share),
                    motor.flux_slope_at(current, share)
                );
            }
            let slope = (motor.field_flux(current + 0.01) - motor.field_flux(current - 0.01)) / 0.02;
            approx_eps(motor.field_flux_slope(current), slope, 1e-6);
            // the shunted field gives less
            assert!(motor.flux(current, 0.4) < motor.flux(current, 1.0));
        }
        // no current under 0 in the field, the residual flux is there without one
        assert_eq!(motor.field_flux(-5.0), motor.flux_residual);
    }
    assert!(!SeriesMotor::default().is_defined());
    // a curve of no slope counts as not given
    let none = SeriesMotor {
        froelich: Some(Froelich {
            slope: 0.0,
            bend: 1.0,
        }),
        ..motor()
    };
    assert_eq!(none.flux(500.0, 1.0), motor().flux(500.0, 1.0));
}

#[test]
fn the_resistance_with_the_temperature_and_the_stage() {
    let motor = motor();
    approx(motor.resistance(1.0, 135.0), 0.05);
    approx(motor.resistance(1.0, 20.0), 0.05 * 255.0 / 370.0);
    approx(motor.resistance(0.5, 135.0), 0.05 * (0.55 + 0.45 * 0.5));
    approx(
        motor.armature_resistance(80.0) + motor.field_resistance(80.0),
        motor.resistance(1.0, 80.0),
    );
    approx(motor.brush_drop(500.0), 2.0);
    assert_eq!(motor.brush_drop(-500.0), -motor.brush_drop(500.0));
}

#[test]
fn the_losses_at_the_rating_and_the_moment_on_the_shaft() {
    let motor = motor();
    let omega = 700.0 * PI / 30.0;
    approx(motor.losses(omega, 600.0, 1.0), 4000.0 + 2000.0);
    approx(
        motor.moment(600.0, omega, 1.0),
        motor.flux(600.0, 1.0) * 600.0 - 6000.0 / omega,
    );
    // no power lost at a standstill, and against the turning either way
    assert_eq!(motor.losses(0.0, 600.0, 1.0), 0.0);
    assert_eq!(
        motor.loss_moment(-omega, 600.0, 1.0),
        -motor.loss_moment(omega, 600.0, 1.0)
    );
}

#[test]
fn at_the_rated_current_the_windings_settle_near_the_rated_rise() {
    let motor = SeriesMotor {
        load_loss: 0.0,
        ..motor()
    };
    let mut temperature = 20.0;
    for _ in 0..100_000 {
        temperature = motor.heat(temperature, 600.0, 1.0, 20.0, true, 1.0);
    }
    approx_eps(temperature, 135.0, 1e-3);
    // a winding by itself: the rated heat holds it at the rated rise
    let mut winding = WindingHeat {
        heat: 9000.0,
        rated_heat: 9000.0,
        rise: 100.0,
        dt: 1.0,
        ..WindingHeat::default()
    };
    for _ in 0..100_000 {
        winding.temperature = motor.heat_winding(&winding);
    }
    approx_eps(winding.temperature, 120.0, 1e-3);
    // one without a rated heat keeps its temperature
    winding.rated_heat = 0.0;
    assert_eq!(motor.heat_winding(&winding), winding.temperature);
}
