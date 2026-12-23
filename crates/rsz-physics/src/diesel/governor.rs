// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselgovernor.h, physics/components/dieselgovernor.cpp
//! The revolutions of a diesel-electric's engine from the balance of its moments and its governor
//! (`DieselTorqueModel=Yes`), as the Woodward PGEV of the SM31 (S. Węclewski, "Lokomotywy spalinowe serii SM31", ch. 3.4,
//! p. 141).
//!
//! `J dw/dt = M - Pel / (GeneratorEff w) - Paux / w`. The moment `M` of the engine is what the rack burns, at most what the
//! air of the turbocharger burns, less its friction: `DieselFullLoad:` gives them by the revolutions, the boost following
//! the fuel the engine burns. Without the table the moment at full load is the same at all revolutions. A governor with an
//! integral part moves the rack through its servo; one with a droop (`GovernorDroop`, S. Bolewski, "Lokomotywy spalinowe
//! serii SM40 i SM41", WKiŁ 1968, p. 114-116) lets the rack fall from its stop to none as the revolutions rise.
//!
//! [`EngineMap`] is the engine as its definition has it, for everybody who asks what it gives: the main circuits do too.
//! What the governor keeps is in [`GovernorState`].

use rsz_vehicle_def::fiz::{FillStep, FullLoadPoint, Governor, PartLoadPoint};

use super::numbers::{clamp, lerp, max, min};
use super::state::GovernorState;
use crate::types::TWO_PI;

/// The share of the greatest power of `WWList:` the engine's own needs take at the greatest revolutions, without
/// `AuxiliaryPower`.
pub const AUXILIARY_SHARE: f64 = 0.15;
/// Without `DieselFullLoad:`, how much more than the top of `WWList:` the engine gives at full load, the reserve of its
/// rack.
pub const FULL_LOAD_RESERVE: f64 = 1.1;
/// The share of `CompressorShaftPower` a pumping compressor takes against no pressure.
pub const COMPRESSOR_LEAST_LOAD: f64 = 0.6;
/// The longest step of the integration \[s\].
pub const MAX_STEP: f64 = 0.005;

/// The most steps a call is cut into, for a length of the step which isn't one.
const MOST_STEPS: f64 = 100_000.0;
/// How near the rack giving a moment is looked for.
const RACK_BISECTIONS: usize = 40;

/// The angular speed \[rad/s\] of revolutions \[1/s\].
fn angular(revolutions: f64) -> f64 {
    TWO_PI * revolutions
}

/// A column of a table by the revolutions: linear between its rows, held past its ends.
fn column<Row>(table: &[Row], rpm: f64, rpm_of: impl Fn(&Row) -> f64, value: impl Fn(&Row) -> f64) -> f64 {
    let (Some(first), Some(last)) = (table.first(), table.last()) else {
        return 0.0;
    };
    if rpm <= rpm_of(first) {
        return value(first);
    }
    let Some(place) = table.iter().position(|row| rpm_of(row) >= rpm) else {
        return value(last);
    };
    let next = &table[place];
    let previous = &table[place.saturating_sub(1)];
    let span = rpm_of(next) - rpm_of(previous);
    if span > 0.0 {
        lerp(value(previous), value(next), (rpm - rpm_of(previous)) / span)
    } else {
        value(next)
    }
}

/// The engine by its definition and its rating: the moments, the fuel, the own needs.
#[derive(Clone, Copy, Debug)]
pub struct EngineMap<'a> {
    governor: &'a Governor,
    /// The greatest revolutions of `WWList:` \[1/min\].
    max_rpm: f64,
    /// The greatest power of its generator \[kW\].
    max_generator_power: f64,
}

impl<'a> EngineMap<'a> {
    /// The engine with its rating as the state has it. Before the first step of the governor there is none, and the
    /// engine gives nothing.
    pub fn new(governor: &'a Governor, state: &GovernorState) -> Self {
        Self {
            governor,
            max_rpm: state.max_rpm,
            max_generator_power: state.max_generator_power,
        }
    }

    /// The definition.
    pub fn definition(&self) -> &'a Governor {
        self.governor
    }

    /// The power the engine's own needs take at the revolutions \[W\].
    pub fn auxiliary_power(&self, rpm: f64) -> f64 {
        if self.max_rpm <= 0.0 {
            return 0.0;
        }
        let given = self.governor.auxiliary_power;
        let top = if given >= 0.0 {
            given
        } else {
            AUXILIARY_SHARE * self.max_generator_power
        };
        let speed = max(rpm, 0.0) / self.max_rpm;
        1000.0 * top * max(rpm, 0.0) / self.max_rpm
            + 1000.0
                * (self.governor.auxiliary_cubic_power * speed * speed * speed
                    + self.governor.auxiliary_quadratic_power * speed * speed)
    }

    fn full_load(&self, rpm: f64, value: impl Fn(&FullLoadPoint) -> f64) -> f64 {
        column(&self.governor.full_load, rpm, |point| point.rpm, value)
    }

    /// The net moment of the engine at full fuel \[N m\].
    pub fn fuel_moment(&self, rpm: f64) -> f64 {
        if !self.governor.full_load.is_empty() {
            return self.full_load(rpm, |point| point.fuel_moment);
        }
        if self.max_rpm <= 0.0 {
            return 0.0;
        }
        // the same moment at all revolutions
        let power = FULL_LOAD_RESERVE
            * (1000.0 * self.max_generator_power / self.governor.generator_efficiency
                + self.auxiliary_power(self.max_rpm));
        power / angular(self.max_rpm / 60.0)
    }

    /// The moment of the friction of the engine \[N m\], none without `DieselFullLoad:`.
    pub fn friction_moment(&self, rpm: f64) -> f64 {
        self.full_load(rpm, |point| point.friction)
    }

    /// The net moment the air of the engine burns at the boost, 0 to 1 \[N m\].
    pub fn air_moment(&self, rpm: f64, boost: f64) -> f64 {
        if self.governor.full_load.is_empty() {
            // no table: the air never limits
            return self.fuel_moment(rpm);
        }
        // the air burns the more the denser it is: the indicated moment goes with the pressure of the boost
        let friction = self.friction_moment(rpm);
        (self.full_load(rpm, |point| point.air_moment) + friction)
            * (1.0 + self.governor.boost_ratio * clamp(boost, 0.0, 1.0))
            - friction
    }

    /// The power of the engine at full load, the boost settled \[W\].
    pub fn full_load_power(&self, rpm: f64) -> f64 {
        self.fuel_moment(rpm) * angular(max(rpm, 0.0) / 60.0)
    }

    fn has_part_load(&self) -> bool {
        !self.governor.part_load.is_empty() && !self.governor.part_fills.is_empty()
    }

    fn part_load(&self, rpm: f64, value: impl Fn(&PartLoadPoint) -> f64) -> f64 {
        column(&self.governor.part_load, rpm, |point| point.rpm, value)
    }

    /// The net moment at a fill of `DieselPartLoad:` \[N m\].
    fn part_moment(&self, fill: usize, rpm: f64) -> f64 {
        self.part_load(rpm, |point| point.moments.get(fill).copied().unwrap_or_default())
    }

    /// The fuel for the work at a fill of it, or at the full one \[g/kWh\].
    fn part_consumption(&self, fill: usize, rpm: f64) -> f64 {
        self.part_load(rpm, |point| {
            point.consumption.get(fill).copied().unwrap_or_default()
        })
    }

    /// The moment the engine gives at the rack, the revolutions and the boost \[N m\].
    fn moment_at(&self, rack: f64, rpm: f64, boost: f64) -> f64 {
        // the rack sets the fuel, which first overcomes the friction
        let friction = self.friction_moment(rpm);
        if self.has_part_load() {
            // by the fills of DieselPartLoad: from the friction with no fuel through each of them to the full load
            let fills = &self.governor.part_fills;
            let upper = fills.iter().take_while(|fill| **fill < rack).count();
            let (from, moment_from) = match upper.checked_sub(1) {
                Some(under) => (fills[under], self.part_moment(under, rpm)),
                None => (0.0, -friction),
            };
            let (to, moment_to) = match fills.get(upper) {
                Some(over) => (*over, self.part_moment(upper, rpm)),
                None => (1.0, self.fuel_moment(rpm)),
            };
            return min(
                moment_from + (moment_to - moment_from) * (rack - from) / (to - from),
                self.air_moment(rpm, boost),
            );
        }
        min(
            rack * (self.fuel_moment(rpm) + friction),
            self.air_moment(rpm, boost) + friction,
        ) - friction
    }

    /// The net moment of the engine at the rack and the revolutions, the boost settled \[N m\].
    pub fn moment(&self, rack: f64, rpm: f64) -> f64 {
        self.moment_at(rack, rpm, 1.0)
    }

    /// The rack giving the moment \[N m\] at the revolutions.
    pub fn rack_for(&self, net_moment: f64, rpm: f64) -> f64 {
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..RACK_BISECTIONS {
            let middle = 0.5 * (low + high);
            if self.moment(middle, rpm) < net_moment {
                low = middle;
            } else {
                high = middle;
            }
        }
        0.5 * (low + high)
    }

    /// The rack holding the revolutions \[1/s\] with the load of the generator \[kW\].
    pub fn steady_rack(&self, revolutions: f64, load: f64) -> f64 {
        let rpm = 60.0 * revolutions;
        let omega = angular(revolutions);
        let full = self.fuel_moment(rpm) + self.friction_moment(rpm);
        if full <= 0.0 || omega <= 0.0 {
            return 0.0;
        }
        let needed = (1000.0 * max(load, 0.0) / self.governor.generator_efficiency
            + self.auxiliary_power(rpm))
            / omega
            + self.friction_moment(rpm);
        if !self.governor.part_load.is_empty() {
            return self.rack_for(needed - self.friction_moment(rpm), rpm);
        }
        clamp(needed / full, 0.0, 1.0)
    }

    /// `DieselPartLoad:` gives the fuel the engine burns.
    pub fn has_fuel_map(&self) -> bool {
        self.has_part_load()
            && self
                .governor
                .part_load
                .first()
                .and_then(|point| point.consumption.get(self.governor.part_fills.len()))
                .is_some_and(|consumption| *consumption > 0.0)
    }

    /// The fuel the engine burns at the rack and the revolutions \[kg/h\], none without the map.
    pub fn fuel_rate(&self, rack: f64, rpm: f64) -> f64 {
        if !self.has_fuel_map() || rack <= 0.0 || rpm <= 0.0 {
            return 0.0;
        }
        let fills = &self.governor.part_fills;
        let omega = angular(rpm / 60.0);
        // at and over the least fill of the map: the fuel for the work, between the fills of the map
        let mapped = |fill: f64| {
            let upper = 1 + fills.iter().skip(1).take_while(|known| **known < fill).count();
            let from = fills.get(upper - 1).copied().unwrap_or_default();
            let to = fills.get(upper).copied().unwrap_or(1.0);
            let consumption = lerp(
                self.part_consumption(upper - 1, rpm),
                self.part_consumption(upper, rpm),
                clamp((fill - from) / (to - from), 0.0, 1.0),
            );
            1.0e-6 * consumption * max(self.moment(fill, rpm), 0.0) * omega
        };
        let least = fills.first().copied().unwrap_or_default();
        if rack >= least {
            return mapped(min(rack, 1.0));
        }
        // under it the map has nothing: the fuel goes with the indicated moment, none where the map gives the least fill none
        let friction = self.friction_moment(rpm);
        let least_indicated = self.moment(least, rpm) + friction;
        if least_indicated <= 0.0 {
            return 0.0;
        }
        mapped(least) * max(self.moment(rack, rpm) + friction, 0.0) / least_indicated
    }

    /// A step of the starter turning the engine \[s\]: the revolutions after it \[1/s\].
    pub fn crank(&self, revolutions: f64, dt: f64) -> f64 {
        let target = self.governor.cranking_rpm / 60.0;
        if revolutions >= target || dt <= 0.0 {
            return revolutions;
        }
        // implicit, steady with any step
        revolutions + (target - revolutions) * dt / (self.governor.cranking_time + dt)
    }

    /// The error of the revolutions \[1/s\] against the rated ones.
    fn relative_error(&self, error: f64) -> f64 {
        if self.max_rpm > 0.0 {
            error / (self.max_rpm / 60.0)
        } else {
            0.0
        }
    }

    /// The power of the fuel burnt at full load at the greatest revolutions \[W\]: that which gives the whole boost.
    fn rated_power(&self) -> f64 {
        (self.fuel_moment(self.max_rpm) + self.friction_moment(self.max_rpm)) * angular(self.max_rpm / 60.0)
    }
}

/// The governor has a droop and steps of the fill, which act only with the governor itself (`HasFillSteps`).
pub fn has_fill_steps(governor: &Governor) -> bool {
    governor.enabled && governor.droop > 0.0 && !governor.fill_steps.is_empty()
}

/// What the position of the controller sets a governor with steps of the fill to; past the last one, that (`StepOf`).
pub fn step_of(governor: &Governor, position: i32) -> FillStep {
    let last = governor.fill_steps.len().saturating_sub(1);
    let index = usize::try_from(position).unwrap_or(0).min(last);
    governor.fill_steps.get(index).cloned().unwrap_or_default()
}

/// What a step of the governor goes by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GovernorInput {
    /// The revolutions set, ramped \[1/s\].
    pub set_revolutions: f64,
    /// The revolutions of the engine now \[1/s\].
    pub revolutions: f64,
    /// The electric power the generator gives \[kW\].
    pub load: f64,
    /// The step \[s\].
    pub dt: f64,
    /// With a droop: the stop of the rack.
    pub rack_limit: f64,
}

/// The rack of the governor with an integral part a step later.
fn move_rack(map: &EngineMap<'_>, state: &mut GovernorState, set: f64, revolutions: f64, step: f64) {
    let governor = map.governor;
    let error = map.relative_error(set - revolutions);
    let command = governor.gain * error + state.integral;
    // no winding up of the integral against the ends of the rack
    if (command > 0.0 && command < 1.0) || (command >= 1.0 && error < 0.0) || (command <= 0.0 && error > 0.0)
    {
        state.integral += governor.gain / governor.integral_time * error * step;
    }
    state.rack += (clamp(command, 0.0, 1.0) - state.rack) * min(step / governor.rack_time, 1.0);
}

/// The rack of the governor with a droop a step later.
fn droop_rack(
    governor: &Governor,
    state: &mut GovernorState,
    set: f64,
    revolutions: f64,
    limit: f64,
    step: f64,
) {
    // the governor feels the revolutions only once they have changed by half its dead band
    let slack = 0.5 * governor.dead_band * set;
    state.integral = clamp(state.integral, revolutions - slack, revolutions + slack);
    let command = if set > 0.0 {
        clamp(
            (set - state.integral) / (governor.droop * set),
            0.0,
            clamp(limit, 0.0, 1.0),
        )
    } else {
        0.0
    };
    state.rack += (command - state.rack) * min(step / max(governor.rack_time, 1e-6), 1.0);
}

impl GovernorState {
    /// The rating the power at full load goes by is known (`HasRating`).
    pub fn has_rating(&self) -> bool {
        self.max_rpm > 0.0
    }

    /// The greatest revolutions of `WWList:` \[1/min\] and the greatest power of its generator \[kW\] (`SetRating`).
    pub fn set_rating(&mut self, max_rpm: f64, max_generator_power: f64) {
        self.max_rpm = max_rpm;
        self.max_generator_power = max_generator_power;
    }

    /// While the starter turns the engine, the fuel already on: the revolutions set going up \[1/s\], the governor moves its
    /// rack after them; it takes over from there when the engine fires (`Prime`).
    pub fn prime(&mut self, governor: &Governor, set_revolutions: f64, revolutions: f64, dt: f64) {
        self.set_revolutions = set_revolutions;
        if dt <= 0.0 {
            return;
        }
        if governor.droop > 0.0 {
            self.integral = revolutions;
            droop_rack(governor, self, set_revolutions, revolutions, 1.0, dt);
        } else {
            move_rack(
                &EngineMap::new(governor, self),
                self,
                set_revolutions,
                revolutions,
                dt,
            );
        }
        self.primed = true;
    }

    /// The governor takes over at the revolutions \[1/s\] with the load \[kW\], its rack where it holds them; the revolutions
    /// set are those given, or without them those of the engine (`Engage`).
    pub fn engage(
        &mut self,
        governor: &Governor,
        revolutions: f64,
        load: f64,
        set_revolutions: Option<f64>,
    ) {
        let map = EngineMap::new(governor, self);
        self.engaged = true;
        self.set_revolutions = set_revolutions.filter(|set| *set >= 0.0).unwrap_or(revolutions);
        if !self.primed {
            // at once where it holds the engine
            self.rack = map.steady_rack(revolutions, load);
            self.integral = self.rack;
        }
        if governor.droop > 0.0 {
            self.integral = revolutions;
        }
        self.primed = false;
        // the boost of the fuel the engine burns at it
        let rated = map.rated_power();
        let rpm = 60.0 * revolutions;
        let burnt = self.rack * (map.fuel_moment(rpm) + map.friction_moment(rpm)) * angular(revolutions);
        self.boost = if rated > 0.0 {
            clamp(burnt / rated, 0.0, 1.0)
        } else {
            0.0
        };
    }

    /// The engine stopped or starting: the revolutions by the ramp again (`Disengage`). The rating stays.
    pub fn disengage(&mut self) {
        *self = Self {
            max_rpm: self.max_rpm,
            max_generator_power: self.max_generator_power,
            ..Self::default()
        };
    }

    /// A step: the revolutions of the engine after it \[1/s\] (`Update`).
    pub fn update(&mut self, governor: &Governor, input: &GovernorInput) -> f64 {
        self.set_revolutions = input.set_revolutions;
        let mut revolutions = input.revolutions;
        if input.dt <= 0.0 || !input.dt.is_finite() {
            return revolutions;
        }
        let map = EngineMap::new(governor, self);
        let steps = min((input.dt / MAX_STEP).ceil(), MOST_STEPS);
        let step = input.dt / steps;
        let load_power = 1000.0 * max(input.load, 0.0) / governor.generator_efficiency;
        // the fuel the engine burns at full load at its greatest revolutions, the indicated power
        let rated_power = map.rated_power();
        for _ in 0..steps as u32 {
            if governor.droop > 0.0 {
                droop_rack(
                    governor,
                    self,
                    input.set_revolutions,
                    revolutions,
                    input.rack_limit,
                    step,
                );
            } else {
                move_rack(&map, self, input.set_revolutions, revolutions, step);
            }
            let rpm = 60.0 * revolutions;
            let omega = angular(revolutions);
            let moment = map.moment_at(self.rack, rpm, self.boost);
            // the turbocharger follows the fuel the engine burns, that at full fuel at the greatest revolutions giving its
            // full boost
            if rated_power > 0.0 {
                let fuel = clamp(
                    (moment + map.friction_moment(rpm)) * omega / rated_power,
                    0.0,
                    1.0,
                );
                self.boost += (fuel - self.boost)
                    * if governor.turbo_time > 0.0 {
                        step / (governor.turbo_time + step)
                    } else {
                        1.0
                    };
            }
            self.shaft_power = 0.001 * moment * omega;
            let balance = if omega > 0.0 {
                moment - (load_power + map.auxiliary_power(rpm)) / omega
            } else {
                0.0
            };
            revolutions = max(
                revolutions + balance / (governor.inertia * TWO_PI) * step,
                0.0,
            );
        }
        revolutions
    }
}
