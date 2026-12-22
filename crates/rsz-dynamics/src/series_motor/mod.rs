// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/seriesmotor.h
//! A series-wound traction motor of a diesel-electric by its own physics rather than by a row of a table, as the GDTM 533F of
//! the ST43 (J. Gronowicz, H. Obremski, "Lokomotywy spalinowe serii ST43", ch. 3.3, fig. 3-11).
//!
//! The flux by the current of its field, which the shunting of a stage takes a share of and the reaction of the armature
//! weakens; the resistance of its circuit by the stage and the temperature of the windings; the losses of its iron, bearings
//! and commutation taken off the moment. The temperature of the windings follows the heat of the current. The motor has no
//! state of its own: the circuit it works in keeps the currents and the temperatures.

use crate::num::max;
use rsz_core::math;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// The temperature coefficient of copper: the resistance goes with 235 + t.
pub const COPPER_ZERO: f64 = 235.0;
/// The current over which the brushes drop their whole voltage, A.
pub const BRUSH_CURRENT: f64 = 5.0;
/// The exponent of the losses of the iron by the speed.
pub const IRON_LOSS_EXPONENT: f64 = 1.3;
/// How much worse the windings cool with the blowers off.
pub const STILL_AIR_COOLING: f64 = 0.25;
/// The share of the additional losses which heats the windings.
pub const LOAD_LOSS_HEAT: f64 = 0.5;
/// The temperature a winding is taken to have at the continuous rating is its rise over the air of this one, degrees C.
pub const RATING_AMBIENT: f64 = 20.0;
/// The angular speed over which the losses turn the other way with the motor, rad/s.
const REVERSAL_SPEED: f64 = 0.5;

/// The curve of Froelich: the flux linkage by the current of the field F is `slope * F / (1 + bend * F) + flux_slope * F`,
/// as the TC 32,44a/14 of the SM41 is identified (the measurements of COBiRTK, 1966).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Froelich {
    /// V s / A.
    pub slope: f64,
    /// 1 / A.
    pub bend: f64,
}

/// A motor as built, `TractionMotor:` of the vehicle definition.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeriesMotor {
    /// The flux linkage \[V s / rad\] by the current of the field F is `flux_saturation * tanh(F / flux_knee) + flux_slope * F`,
    /// V s.
    pub flux_saturation: f64,
    /// A.
    pub flux_knee: f64,
    /// V s / A.
    pub flux_slope: f64,
    /// The share of the armature's current its reaction takes off the field.
    pub armature_reaction: f64,
    /// Of the circuit of the motor at `resistance_temperature`, ohm.
    pub resistance: f64,
    /// degrees C.
    pub resistance_temperature: f64,
    /// Of the field winding in that resistance: the part the shunting bypasses.
    pub field_share: f64,
    /// V.
    pub brush_drop: f64,
    /// Of the iron, the bearings and the air at the rated speed and current, the full field, W.
    pub idle_loss: f64,
    /// Of the iron in them.
    pub iron_loss_share: f64,
    /// The additional losses at the rated current, W.
    pub load_loss: f64,
    /// Of the continuous rating, rpm.
    pub rated_speed: f64,
    /// Of the continuous rating, A.
    pub rated_current: f64,
    /// Of the circuit of the motor, H.
    pub inductance: f64,
    /// Of the windings at the rated current, the blowers running, K.
    pub temperature_rise: f64,
    /// Of the windings with the blowers running, s.
    pub thermal_time: f64,
    /// In place of the tanh curve of the flux.
    pub froelich: Option<Froelich>,
    /// The flux linkage left with no current in the field, V s.
    pub flux_residual: f64,
    /// Of the field winding at the rated current, where its temperature is kept apart from that of the armature; `None`, that
    /// of the windings, K.
    pub field_temperature_rise: Option<f64>,
}

impl Default for SeriesMotor {
    fn default() -> Self {
        Self {
            flux_saturation: 0.0,
            flux_knee: 1.0,
            flux_slope: 0.0,
            armature_reaction: 0.0,
            resistance: 0.0,
            resistance_temperature: 135.0,
            field_share: 0.45,
            brush_drop: 2.0,
            idle_loss: 0.0,
            iron_loss_share: 0.5,
            load_loss: 0.0,
            rated_speed: 1.0,
            rated_current: 1.0,
            inductance: 0.006,
            temperature_rise: 115.0,
            thermal_time: 3000.0,
            froelich: None,
            flux_residual: 0.0,
            field_temperature_rise: None,
        }
    }
}

/// A winding heated by its own current alone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindingHeat {
    /// Of the winding now, degrees C.
    pub temperature: f64,
    /// Of its current now, W.
    pub heat: f64,
    /// Of the rated current with the winding at its temperature of the continuous rating, W.
    pub rated_heat: f64,
    /// Of its temperature at the continuous rating, K.
    pub rise: f64,
    /// degrees C.
    pub ambient: f64,
    /// How well it is cooled, of the blowers of the continuous rating.
    pub cooling: f64,
    /// s.
    pub dt: f64,
}

impl Default for WindingHeat {
    fn default() -> Self {
        Self {
            temperature: 20.0,
            heat: 0.0,
            rated_heat: 0.0,
            rise: 1.0,
            ambient: 20.0,
            cooling: 1.0,
            dt: 0.0,
        }
    }
}

impl SeriesMotor {
    /// The definition gives a motor at all.
    pub fn is_defined(&self) -> bool {
        (self.flux_saturation > 0.0 || self.active_froelich().is_some()) && self.resistance > 0.0
    }

    /// The curve of Froelich, unless its slope is 0 or less: that counts as not given.
    fn active_froelich(&self) -> Option<Froelich> {
        self.froelich.filter(|curve| curve.slope > 0.0)
    }

    /// The flux linkage \[V s / rad\] the current of the field \[A\], not under 0, adds to the residual one.
    fn flux_rise(&self, field: f64) -> f64 {
        if let Some(Froelich { slope, bend }) = self.active_froelich() {
            return slope * field / (1.0 + bend * field) + self.flux_slope * field;
        }
        self.flux_saturation * math::tanh(field / self.flux_knee) + self.flux_slope * field
    }

    fn flux_rise_slope(&self, field: f64) -> f64 {
        if let Some(Froelich { slope, bend }) = self.active_froelich() {
            let bend = 1.0 + bend * field;
            return slope / (bend * bend) + self.flux_slope;
        }
        let cosh = math::cosh(field / self.flux_knee);
        self.flux_saturation / self.flux_knee / (cosh * cosh) + self.flux_slope
    }

    /// The flux linkage \[V s / rad\] at the current \[A\], the stage of shunting leaving `field_share` of it to the field. The
    /// field turns round with the current, and the electromotive force with it.
    pub fn flux(&self, current: f64, field_share: f64) -> f64 {
        let field = max(field_share - self.armature_reaction, 0.0) * current.abs();
        self.flux_rise(field).copysign(current)
    }

    /// Its slope by the current \[V s / rad / A\], the same either way of the current.
    pub fn flux_slope_at(&self, current: f64, field_share: f64) -> f64 {
        let share = max(field_share - self.armature_reaction, 0.0);
        share * self.flux_rise_slope(share * current.abs())
    }

    /// The flux linkage \[V s / rad\] of the field carrying the current given \[A\], not under 0, whatever the armature carries:
    /// for the motors whose fields and armatures carry different currents. The residual flux is there with no current as well.
    pub fn field_flux(&self, field_current: f64) -> f64 {
        self.flux_rise(max(field_current, 0.0)) + self.flux_residual
    }

    /// Its slope by the current of the field, V s / rad / A.
    pub fn field_flux_slope(&self, field_current: f64) -> f64 {
        self.flux_rise_slope(max(field_current, 0.0))
    }

    /// The resistance of the armature with its interpoles \[ohm\] at its temperature \[degrees C\].
    pub fn armature_resistance(&self, temperature: f64) -> f64 {
        self.resistance * (1.0 - self.field_share) * (COPPER_ZERO + temperature)
            / (COPPER_ZERO + self.resistance_temperature)
    }

    /// The one of the field winding.
    pub fn field_resistance(&self, temperature: f64) -> f64 {
        self.resistance * self.field_share * (COPPER_ZERO + temperature)
            / (COPPER_ZERO + self.resistance_temperature)
    }

    /// The resistance of the circuit of the motor \[ohm\] with `field_share` of the current in its field, at the temperature
    /// \[degrees C\].
    pub fn resistance(&self, field_share: f64, temperature: f64) -> f64 {
        self.resistance
            * (1.0 - self.field_share + self.field_share * field_share)
            * (COPPER_ZERO + temperature)
            / (COPPER_ZERO + self.resistance_temperature)
    }

    /// The drop on the brushes \[V\], with the sign of the current.
    pub fn brush_drop(&self, current: f64) -> f64 {
        self.brush_drop * math::tanh(current / BRUSH_CURRENT)
    }

    /// The losses \[W\] at the angular speed \[rad/s\]: of the bearings and the air, which go with the speed; of the iron, with
    /// the speed and the square of the flux, so that the weakened field of a fast run loses little; and the additional ones of
    /// the load, with the speed too, so that the load takes a moment off the shaft at any speed and no power at standstill.
    pub fn losses(&self, omega: f64, current: f64, field_share: f64) -> f64 {
        self.loss_moment(omega.abs(), current, field_share) * omega.abs()
    }

    /// The moment the losses take \[N m\], against the turning: as dry friction, through 0 with the direction of the turning.
    pub fn loss_moment(&self, omega: f64, current: f64, field_share: f64) -> f64 {
        let speed = omega.abs() / self.rated_omega();
        let flux = self.flux(current, field_share) / self.flux(self.rated_current, 1.0);
        let mechanical = self.idle_loss * (1.0 - self.iron_loss_share);
        let iron =
            self.idle_loss * self.iron_loss_share * math::pow(speed, IRON_LOSS_EXPONENT - 1.0) * flux * flux;
        (mechanical + iron + self.load_loss_at_rated_speed(current)) / self.rated_omega()
            * math::tanh(omega / REVERSAL_SPEED)
    }

    /// The moment on the shaft \[N m\] at the current \[A\] and the angular speed \[rad/s\].
    pub fn moment(&self, current: f64, omega: f64, field_share: f64) -> f64 {
        self.flux(current, field_share) * current - self.loss_moment(omega, current, field_share)
    }

    /// The temperature of the windings \[degrees C\] a step of `dt` \[s\] later, carrying the current at the stage given in the
    /// air of the ambient temperature.
    pub fn heat(
        &self,
        temperature: f64,
        current: f64,
        field_share: f64,
        ambient: f64,
        blowers_on: bool,
        dt: f64,
    ) -> f64 {
        let heat = current * current * self.resistance(field_share, temperature)
            + LOAD_LOSS_HEAT * self.load_loss_at_rated_speed(current);
        let rated_cooling = self.rated_current * self.rated_current * self.resistance / self.temperature_rise;
        let cooling = rated_cooling * if blowers_on { 1.0 } else { STILL_AIR_COOLING };
        // the heat capacity of the windings is that of the thermal time with the blowers running: without them the time gets
        // longer
        temperature + (heat - cooling * (temperature - ambient)) / (rated_cooling * self.thermal_time) * dt
    }

    /// The temperature of a winding heated by its own current alone \[degrees C\] a step later.
    pub fn heat_winding(&self, input: &WindingHeat) -> f64 {
        let rated_cooling = input.rated_heat / input.rise;
        if rated_cooling <= 0.0 || self.thermal_time <= 0.0 {
            return input.temperature;
        }
        input.temperature
            + (input.heat - rated_cooling * input.cooling * (input.temperature - input.ambient))
                / (rated_cooling * self.thermal_time)
                * input.dt
    }

    fn rated_omega(&self) -> f64 {
        self.rated_speed * PI / 30.0
    }

    /// The additional losses of the load at the rated speed, W.
    fn load_loss_at_rated_speed(&self, current: f64) -> f64 {
        let load = current.abs() / self.rated_current;
        self.load_loss * load * load * load
    }
}

#[cfg(test)]
mod tests;
