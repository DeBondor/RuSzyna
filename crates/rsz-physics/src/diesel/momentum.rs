// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (dizel_Momentum, engineMoment, clutchedMoment, slippingMoment, heldMoment)
//! The moment of a diesel engine which drives the wheels, through its clutches to the gearbox, and the revolutions the
//! engine has after it.

use std::f64::consts::PI;

use rsz_vehicle_def::fiz::Diesel;

use super::state::{DieselEngine, TorqueConverterState};
use super::{converter, engine, retarder};
use crate::controllers::rows::motor;
use crate::electrics::main_switch::main_switch_scope;
use crate::fleet::Turn;
use crate::numbers::{interpolate, max, min, safe_clamp, square};

/// `sign(x)`: 0 for 0, unlike that of `f64`.
pub(super) fn sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// The moment of the engine and those its clutches hold \[N m\] (`ClutchMoments`).
#[derive(Clone, Copy, Debug)]
struct Moments {
    /// Of the engine, less what it takes to turn it.
    engine: f64,
    /// The main clutch, of the gearbox.
    clutch: f64,
    /// The lock-up clutch of the torque converter.
    lockup: f64,
    /// What the torque converter gives.
    hydraulic: f64,
}

/// The moment of the engine \[N m\] at its revolutions \[1/s\] and its fill, by its table or the parabola without one, less
/// what it takes to turn it (`engineMoment`).
fn engine_moment(engine: &Diesel, revolutions: f64, fill: f64) -> f64 {
    let curve = engine.moment_curve.points();
    let full = if curve.len() > 1 {
        interpolate(curve, revolutions)
    } else {
        engine.max_moment
            - (engine.max_moment - engine.max_revolutions_moment)
                * square(
                    (revolutions - engine.max_moment_revolutions)
                        / (engine.max_moment_revolutions - engine.max_revolutions),
                )
    };
    full * fill - engine.standing_moment
}

/// The shafts the clutches join (the arguments of `clutchedMoment`).
struct Shafts<'a> {
    /// Of the engine.
    engine: &'a mut DieselEngine,
    converter: &'a mut TorqueConverterState,
    /// The moment of inertia of the shaft of the engine.
    inertia: f64,
    /// The revolutions of the shaft of the gearbox \[1/s\].
    gearbox: f64,
    dt: f64,
}

/// The clutches slip: the moment they pass on, and the revolutions of the engine after the step (`slippingMoment`).
fn slipping(shafts: &mut Shafts<'_>, moments: Moments, revolutions: f64) -> (f64, f64) {
    let gearbox = shafts.gearbox;
    let slip = revolutions - shafts.engine.previous_revolutions;
    shafts.engine.clutch_slip = slip;
    let way = sign(slip);
    let (left, passed_on);
    if moments.clutch > moments.lockup {
        if moments.clutch > moments.lockup + moments.hydraulic.abs() {
            shafts.converter.revolutions_out = gearbox;
            passed_on = moments.lockup + moments.hydraulic.abs() * way;
            left = moments.engine - (moments.lockup + shafts.converter.torque_in.abs()) * way;
        } else {
            // the slip is shared, so that the converter catches up
            shafts.converter.revolutions_out =
                revolutions - (gearbox - revolutions) * (moments.clutch - moments.lockup) / moments.hydraulic;
            passed_on = moments.clutch * way;
            left = moments.engine - passed_on;
        }
    } else {
        shafts.converter.revolutions_out = revolutions;
        passed_on = moments.clutch * way;
        left = moments.engine - passed_on;
    }
    let acceleration = left / shafts.inertia;
    let mut after = revolutions + acceleration * shafts.dt;
    if (after - gearbox) * slip < 0.0 && moments.clutch > 0.1 {
        // the slip went through zero: it slipped and has stopped
        after = gearbox;
    }
    if after * revolutions <= 0.0 && acceleration * revolutions < 0.0 {
        // the engine stops, it doesn't turn back
        after = 0.0;
    }
    (passed_on, after)
}

/// The moment the clutches pass on to the gearbox, and the revolutions of the engine after the step (`clutchedMoment`).
fn clutched(shafts: &mut Shafts<'_>, moments: Moments, revolutions: f64) -> (f64, f64) {
    let held = min(moments.clutch, moments.lockup + shafts.converter.torque_in.abs());
    let apart = (shafts.engine.previous_revolutions - revolutions).abs() > 0.1;
    if moments.engine.abs() > held || apart {
        return slipping(shafts, moments, revolutions);
    }
    // the clutches hold: the whole moment goes on, the engine follows the gearbox as far as they make it (`heldMoment`)
    shafts.engine.clutch_slip = 0.0;
    let low = revolutions - (held - moments.engine) / shafts.inertia * shafts.dt;
    let high = revolutions + (held + moments.engine) / shafts.inertia * shafts.dt;
    (moments.engine, safe_clamp(shafts.gearbox, low, high))
}

/// The moment the engine gives the gearbox \[N m\] at a fill, with the shaft of the gearbox at its revolutions \[1/s\]; its
/// own revolutions, the fuel it burns and the torque converter go a step on (`dizel_Momentum`).
pub(super) fn momentum(turn: &mut Turn<'_, '_>, fill: f64, shaft: f64, dt: f64) -> f64 {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let config = &definition.fiz.diesel;
    let before = state.traction.revolutions;

    let mut gearbox = shaft * f64::from(state.cab.active);
    if motor(definition, state.controllers.second_actual).m_isat < 0.001 || state.controllers.direction == 0 {
        // in neutral, or with no way to go: the shaft of the gearbox turns along
        gearbox = before;
    }
    let converter_state = &mut state.diesel.converter;
    converter_state.revolutions_in = before;
    converter_state.revolutions_out = state.diesel.engine.previous_revolutions;

    let mut moment;
    if before > 0.0 {
        moment = engine_moment(config, before, fill);
        state.traction.motor_moment = moment;
        let engine = &mut state.diesel.engine;
        engine.fuel_flow = config.fuel_consumption * before * fill;
        engine.fuel_used += engine.fuel_flow * dt / 3600.0;
        if let Some(retarder) = retarder::at(definition, 2) {
            moment -= retarder::moment(definition, retarder, state, before, dt);
        }
    } else {
        moment = -config.standing_moment;
    }
    if before < config.min_revolutions / 10.0 && state.traction.crank_angle < 0.5 * PI {
        // held back at low revolutions
        moment -= config.standing_moment;
    }
    if state.diesel.engine.spinning_up {
        // the starter
        moment += config.standing_moment / (0.3 + max(0.0, before / config.min_revolutions));
    }
    state.diesel.engine.torque = moment;

    converter::check_fill(definition, state, dt);

    let clutch = config.clutch_max_force
        * state.diesel.engine.clutch_pressure
        * config.clutch_diameter
        * config.clutch_friction;
    let (lockup, hydraulic) = if let Some(converter) = &config.torque_converter {
        let converter_state = &mut state.diesel.converter;
        converter::torques(converter, config.converter_curve.points(), converter_state);
        (
            converter.lockup_torque * converter_state.lockup_rate,
            converter_state.torque_out,
        )
    } else {
        // no converter gives no moment, and the shafts are joined for good
        (1.0 + clutch * 2.0, 0.0)
    };

    let mut shafts = Shafts {
        engine: &mut state.diesel.engine,
        converter: &mut state.diesel.converter,
        inertia: config.shaft_inertia,
        gearbox,
        dt,
    };
    let moments = Moments {
        engine: moment,
        clutch,
        lockup,
        hydraulic,
    };
    let (mut passed_on, after) = clutched(&mut shafts, moments, before);
    state.traction.revolutions = after;
    if let Some(retarder) = retarder::at(definition, 1) {
        let output = state.diesel.converter.revolutions_out;
        passed_on -= retarder::moment(definition, retarder, state, output, dt);
    }

    let stalled = after <= 0.0 && !state.diesel.engine.spinning_up;
    let running = state.traction.main.line_breaker.closed;
    if stalled {
        // an engine stalling stops those started together with it, once. One already stopped, or not started at all, has
        // nothing to stop: it stays quiet, rather than stop the engines started on their own every step
        if running {
            let scope = main_switch_scope(definition);
            engine::stop(turn, scope);
        }
        turn.state_mut().traction.revolutions = 0.0;
    }
    turn.state_mut().diesel.engine.previous_revolutions = gearbox;
    passed_on
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f64 = 0.05;

    fn run(moments: Moments, engine: f64, gearbox: f64, previous: f64) -> (f64, f64, DieselEngine) {
        let mut state = DieselEngine {
            previous_revolutions: previous,
            ..DieselEngine::default()
        };
        let mut converter = TorqueConverterState::default();
        let mut shafts = Shafts {
            engine: &mut state,
            converter: &mut converter,
            inertia: 10.0,
            gearbox,
            dt: STEP,
        };
        let (passed_on, after) = clutched(&mut shafts, moments, engine);
        (passed_on, after, state)
    }

    #[test]
    fn the_moment_follows_the_parabola_without_a_table() {
        let mut engine = Diesel {
            max_moment: 1000.0,
            max_moment_revolutions: 20.0,
            max_revolutions_moment: 800.0,
            max_revolutions: 30.0,
            standing_moment: 100.0,
            ..Diesel::default()
        };
        assert_eq!(engine_moment(&engine, 20.0, 1.0), 900.0);
        assert_eq!(engine_moment(&engine, 30.0, 1.0), 700.0);
        assert_eq!(engine_moment(&engine, 25.0, 0.5), 375.0);
        assert_eq!(engine_moment(&engine, 25.0, 0.0), -100.0);
        // one point is no table yet
        engine.moment_curve.insert(10.0, 500.0);
        assert_eq!(engine_moment(&engine, 20.0, 1.0), 900.0);
        engine.moment_curve.insert(20.0, 700.0);
        assert_eq!(engine_moment(&engine, 15.0, 1.0), 500.0);
    }

    #[test]
    fn a_clutch_which_holds_passes_the_whole_moment_on() {
        let moments = Moments {
            engine: 300.0,
            clutch: 1000.0,
            lockup: 2001.0,
            hydraulic: 0.0,
        };
        let (passed_on, after, state) = run(moments, 20.0, 20.0, 20.0);
        assert_eq!((passed_on, after, state.clutch_slip), (300.0, 20.0, 0.0));
        // the gearbox runs away from the engine: it follows as far as the clutch pulls, (1000 + 300) / 10 * 0.05
        let (_, after, _) = run(moments, 20.0, 40.0, 20.0);
        assert!((after - 26.5).abs() < 1e-12);
    }

    #[test]
    fn a_clutch_which_slips_passes_on_what_it_holds() {
        let moments = Moments {
            engine: 300.0,
            clutch: 100.0,
            lockup: 201.0,
            hydraulic: 0.0,
        };
        let (passed_on, after, state) = run(moments, 20.0, 5.0, 5.0);
        assert_eq!(passed_on, 100.0);
        assert_eq!(state.clutch_slip, 15.0);
        assert!((after - 21.0).abs() < 1e-12);
        // the gearbox drives the engine
        let (passed_on, after, _) = run(moments, 5.0, 20.0, 20.0);
        assert_eq!(passed_on, -100.0);
        assert!((after - 7.0).abs() < 1e-12);
    }

    #[test]
    fn an_engine_held_back_stops_and_doesnt_turn_back() {
        let moments = Moments {
            engine: -5000.0,
            clutch: 0.0,
            lockup: 1.0,
            hydraulic: 0.0,
        };
        let (_, after, _) = run(moments, 3.0, 3.0, 3.0);
        assert_eq!(after, 0.0);
    }
}
