// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/properties.h, physics/steam/properties.cpp
//! Water and steam: IAPWS-IF97, regions 1, 2 and 4, tabulated once on a grid of ln p (0.2..25 bar, 400 nodes) by
//! superheat (0..330 K every 5 K) and read by linear and bilinear interpolation.
//!
//! The grid and the interpolation are those of the reference model the engine was worked out with, so that both give the
//! same figures. Units: Pa absolute, K, m^3/kg, J/kg, J/(kg K), kg/s.

use serde::{Deserialize, Serialize};

use crate::if97;
use crate::math::Math;

/// A bar, Pa.
pub const BAR: f64 = 1.0e5;
/// The at (kG/cm^2) of the drawings, Pa.
pub const TECHNICAL_ATMOSPHERE: f64 = 0.980665e5;
/// 0 degrees Celsius, K.
pub const KELVIN: f64 = 273.15;
/// Gravity as this model takes it, m/s^2. The rest of the workspace uses `rsz_core::GRAVITY`.
pub(crate) const GRAVITY: f64 = 9.80665;
/// W/(m^2 K^4).
pub(crate) const STEFAN_BOLTZMANN: f64 = 5.670374e-8;

const PRESSURE_NODES: usize = 400;
const SUPERHEAT_NODES: usize = 67;
const PRESSURE_MIN: f64 = 0.2e5;
const PRESSURE_MAX: f64 = 25.0e5;
const SUPERHEAT_STEP: f64 = 5.0;
const SUPERHEAT_MAX: f64 = SUPERHEAT_STEP * (SUPERHEAT_NODES - 1) as f64;
/// The end of region 2.
const TEMPERATURE_MAX: f64 = 1073.0;

/// Boiling water (liquid) and dry saturated steam (vapour) of one pressure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saturated {
    /// The boiling point.
    pub temperature: f64,
    /// The specific volume of the water.
    pub liquid_volume: f64,
    /// The specific volume of the steam.
    pub vapour_volume: f64,
    /// The internal energy of the water.
    pub liquid_energy: f64,
    /// The internal energy of the steam.
    pub vapour_energy: f64,
    /// The enthalpy of the water.
    pub liquid_enthalpy: f64,
    /// The enthalpy of the steam.
    pub vapour_enthalpy: f64,
    /// The entropy of the water.
    pub liquid_entropy: f64,
    /// The entropy of the steam.
    pub vapour_entropy: f64,
}

/// Superheated steam of one pressure and temperature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Superheated {
    /// Specific volume.
    pub volume: f64,
    /// Enthalpy.
    pub enthalpy: f64,
    /// Entropy.
    pub entropy: f64,
    /// Heat capacity at constant pressure.
    pub heat_capacity: f64,
    /// Internal energy.
    pub energy: f64,
}

/// A fluid in equilibrium: wet steam is a mixture of one pressure and temperature, of the given dryness.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fluid {
    /// Pa absolute.
    pub pressure: f64,
    /// K.
    pub temperature: f64,
    /// The share of steam by mass, 1 for superheated steam.
    pub dryness: f64,
    /// J/kg.
    pub enthalpy: f64,
}

type Column = [f64; PRESSURE_NODES];

/// The tables: the saturation line by the pressure, superheated steam by the pressure and the superheat.
///
/// They take a few milliseconds to build and 0.9 MB to keep, so one set is shared by all the locomotives.
#[derive(Clone, Debug)]
pub struct SteamTables {
    log_pressure: Column,
    temperature: Column,
    liquid_volume: Column,
    vapour_volume: Column,
    liquid_energy: Column,
    vapour_energy: Column,
    liquid_enthalpy: Column,
    vapour_enthalpy: Column,
    liquid_entropy: Column,
    vapour_entropy: Column,
    /// Rising with the pressure, to find the pressure of a given volume of saturated steam.
    vapour_log_density: Column,
    volume: Vec<f64>,
    enthalpy: Vec<f64>,
    entropy: Vec<f64>,
    heat_capacity: Vec<f64>,
}

/// Where a value falls between the nodes of a table: the lower node and how far towards the next one, 0..1.
#[derive(Clone, Copy)]
struct Node {
    index: usize,
    weight: f64,
}

/// Wet steam of the given volume at a pressure: its dryness, and how far its energy is from the one sought.
struct Mixture {
    excess: f64,
    dryness: f64,
    temperature: f64,
}

fn superheat_node(superheat: f64) -> Node {
    let position = superheat.clamp(0.0, SUPERHEAT_MAX) / SUPERHEAT_STEP;
    let index = (position as usize).min(SUPERHEAT_NODES - 2);
    Node {
        index,
        weight: position - index as f64,
    }
}

fn along(column: &Column, node: Node) -> f64 {
    column[node.index] * (1.0 - node.weight) + column[node.index + 1] * node.weight
}

fn bilinear(table: &[f64], row: Node, column: Node) -> f64 {
    let cell = row.index * SUPERHEAT_NODES + column.index;
    table[cell] * (1.0 - row.weight) * (1.0 - column.weight)
        + table[cell + SUPERHEAT_NODES] * row.weight * (1.0 - column.weight)
        + table[cell + 1] * (1.0 - row.weight) * column.weight
        + table[cell + SUPERHEAT_NODES + 1] * row.weight * column.weight
}

/// y of x on a line through the points of rising `xs`, held at its ends.
fn interpolate(xs: &Column, ys: &Column, x: f64) -> f64 {
    if x <= xs[0] {
        return ys[0];
    }
    if x >= xs[PRESSURE_NODES - 1] {
        return ys[PRESSURE_NODES - 1];
    }
    let upper = xs.partition_point(|&node| node <= x).clamp(1, PRESSURE_NODES - 1);
    let weight = (x - xs[upper - 1]) / (xs[upper] - xs[upper - 1]);
    ys[upper - 1] + weight * (ys[upper] - ys[upper - 1])
}

impl Default for SteamTables {
    fn default() -> Self {
        Self::new()
    }
}

impl SteamTables {
    /// Works the tables out from the equations.
    pub fn new() -> Self {
        const NONE: Column = [0.0; PRESSURE_NODES];
        let cells = PRESSURE_NODES * SUPERHEAT_NODES;
        let mut tables = Self {
            log_pressure: NONE,
            temperature: NONE,
            liquid_volume: NONE,
            vapour_volume: NONE,
            liquid_energy: NONE,
            vapour_energy: NONE,
            liquid_enthalpy: NONE,
            vapour_enthalpy: NONE,
            liquid_entropy: NONE,
            vapour_entropy: NONE,
            vapour_log_density: NONE,
            volume: Vec::with_capacity(cells),
            enthalpy: Vec::with_capacity(cells),
            entropy: Vec::with_capacity(cells),
            heat_capacity: Vec::with_capacity(cells),
        };
        let first = PRESSURE_MIN.logarithm();
        let last = PRESSURE_MAX.logarithm();
        for row in 0..PRESSURE_NODES {
            tables.log_pressure[row] = first + (last - first) * row as f64 / (PRESSURE_NODES - 1) as f64;
            let pressure = tables.log_pressure[row].exponential();
            tables.fill_saturation(row, pressure);
            tables.push_superheated(row, pressure);
        }
        tables
    }

    fn fill_saturation(&mut self, row: usize, pressure: f64) {
        let boiling = if97::saturation_temperature(pressure);
        let water = if97::water(boiling, pressure);
        let vapour = if97::steam(boiling, pressure);
        self.temperature[row] = boiling;
        self.liquid_volume[row] = water.volume;
        self.vapour_volume[row] = vapour.volume;
        self.liquid_enthalpy[row] = water.enthalpy;
        self.vapour_enthalpy[row] = vapour.enthalpy;
        self.liquid_energy[row] = water.enthalpy - pressure * water.volume;
        self.vapour_energy[row] = vapour.enthalpy - pressure * vapour.volume;
        self.liquid_entropy[row] = water.entropy;
        self.vapour_entropy[row] = vapour.entropy;
        self.vapour_log_density[row] = -vapour.volume.logarithm();
    }

    fn push_superheated(&mut self, row: usize, pressure: f64) {
        for column in 0..SUPERHEAT_NODES {
            let superheat = SUPERHEAT_STEP * column as f64;
            let steam = if97::steam((self.temperature[row] + superheat).min(TEMPERATURE_MAX), pressure);
            self.volume.push(steam.volume);
            self.enthalpy.push(steam.enthalpy);
            self.entropy.push(steam.entropy);
            self.heat_capacity.push(steam.heat_capacity);
        }
    }

    fn pressure_node(&self, pressure: f64) -> Node {
        let front = self.log_pressure[0];
        let back = self.log_pressure[PRESSURE_NODES - 1];
        let position = (pressure.clamp(PRESSURE_MIN, PRESSURE_MAX).logarithm() - front) / (back - front)
            * (PRESSURE_NODES - 1) as f64;
        let index = (position as usize).min(PRESSURE_NODES - 2);
        Node {
            index,
            weight: position - index as f64,
        }
    }

    /// The saturation line at the given pressure.
    pub fn saturation(&self, pressure: f64) -> Saturated {
        let node = self.pressure_node(pressure);
        Saturated {
            temperature: along(&self.temperature, node),
            liquid_volume: along(&self.liquid_volume, node),
            vapour_volume: along(&self.vapour_volume, node),
            liquid_energy: along(&self.liquid_energy, node),
            vapour_energy: along(&self.vapour_energy, node),
            liquid_enthalpy: along(&self.liquid_enthalpy, node),
            vapour_enthalpy: along(&self.vapour_enthalpy, node),
            liquid_entropy: along(&self.liquid_entropy, node),
            vapour_entropy: along(&self.vapour_entropy, node),
        }
    }

    /// The boiling point at the given pressure.
    pub fn saturation_temperature(&self, pressure: f64) -> f64 {
        along(&self.temperature, self.pressure_node(pressure))
    }

    /// The pressure water boils at at the given temperature.
    pub fn saturation_pressure(&self, temperature: f64) -> f64 {
        interpolate(&self.temperature, &self.log_pressure, temperature).exponential()
    }

    /// Superheated steam of the given pressure and temperature; at or under saturation it is dry saturated steam.
    pub fn superheated_steam(&self, pressure: f64, temperature: f64) -> Superheated {
        self.superheated_by(pressure, temperature - self.saturation_temperature(pressure))
    }

    fn superheated_by(&self, pressure: f64, superheat: f64) -> Superheated {
        let row = self.pressure_node(pressure);
        let column = superheat_node(superheat);
        let volume = bilinear(&self.volume, row, column);
        let enthalpy = bilinear(&self.enthalpy, row, column);
        Superheated {
            volume,
            enthalpy,
            entropy: bilinear(&self.entropy, row, column),
            heat_capacity: bilinear(&self.heat_capacity, row, column),
            energy: enthalpy - pressure * volume,
        }
    }

    /// The equilibrium state of the given specific internal energy and specific volume. `guess` is the pressure to start
    /// the search for superheated steam from.
    pub fn state_from_energy_and_volume(&self, energy: f64, volume: f64, guess: Option<f64>) -> Fluid {
        // the energy of saturated steam of this very volume tells superheated steam from wet at once
        let saturated_log = interpolate(&self.vapour_log_density, &self.log_pressure, -volume.logarithm());
        let saturated_energy = interpolate(&self.log_pressure, &self.vapour_energy, saturated_log);
        let within_tables = volume > self.vapour_volume[PRESSURE_NODES - 1] && volume < self.vapour_volume[0];
        if energy >= saturated_energy && within_tables {
            return self.superheated_from(
                energy,
                volume,
                guess.unwrap_or_else(|| saturated_log.exponential()),
            );
        }
        self.wet_from(energy, volume).unwrap_or_else(|| {
            let start = guess.unwrap_or_else(|| (461.5 * 500.0 / volume).clamp(PRESSURE_MIN, PRESSURE_MAX));
            self.superheated_from(energy, volume, start)
        })
    }

    /// How far superheated steam of the pressure and superheat is from the volume and energy sought.
    /// The node is the one of the pressure.
    fn superheated_residuals(
        &self,
        (pressure, row): (f64, Node),
        superheat: f64,
        energy: f64,
        volume: f64,
    ) -> (f64, f64) {
        let column = superheat_node(superheat);
        let found = bilinear(&self.volume, row, column);
        let found_energy = bilinear(&self.enthalpy, row, column) - pressure * found;
        (found / volume - 1.0, (found_energy - energy) / 1.0e5)
    }

    /// Superheated steam of the given energy and volume: Newton's method on the logarithm of the pressure and the
    /// superheat.
    fn superheated_from(&self, energy: f64, volume: f64, guess: f64) -> Fluid {
        const ITERATIONS: usize = 40;
        const PRESSURE_PROBE: f64 = 0.001;
        const SUPERHEAT_PROBE: f64 = 0.5;
        let mut pressure = guess;
        let mut superheat = 50.0;
        for _ in 0..ITERATIONS {
            let row = (pressure, self.pressure_node(pressure));
            let here = self.superheated_residuals(row, superheat, energy, volume);
            if here.0.abs() < 1.0e-9 && here.1.abs() < 1.0e-7 {
                break;
            }
            let probe = pressure * (1.0 + PRESSURE_PROBE);
            let by_pressure =
                self.superheated_residuals((probe, self.pressure_node(probe)), superheat, energy, volume);
            let by_superheat = self.superheated_residuals(row, superheat + SUPERHEAT_PROBE, energy, volume);
            // the Jacobian, and the step solving it
            let a = (by_pressure.0 - here.0) / PRESSURE_PROBE;
            let b = (by_superheat.0 - here.0) / SUPERHEAT_PROBE;
            let c = (by_pressure.1 - here.1) / PRESSURE_PROBE;
            let d = (by_superheat.1 - here.1) / SUPERHEAT_PROBE;
            let determinant = a * d - b * c;
            let pressure_step = (here.0 * d - b * here.1) / determinant;
            let superheat_step = (a * here.1 - here.0 * c) / determinant;
            // off the edge of the tables nothing changes with the pressure, and nothing is divided by nothing: the C++
            // goes on from there with no number in its state for good, this holds to the edge
            if pressure_step.is_nan() || superheat_step.is_nan() {
                break;
            }
            pressure = (pressure * (-pressure_step.clamp(-0.5, 0.5)).exponential())
                .clamp(PRESSURE_MIN, PRESSURE_MAX);
            superheat = (superheat - superheat_step).clamp(0.0, SUPERHEAT_MAX);
        }
        Fluid {
            pressure,
            temperature: self.saturation_temperature(pressure) + superheat,
            dryness: 1.0,
            enthalpy: energy + pressure * volume,
        }
    }

    fn mixture_at(&self, log_pressure: f64, energy: f64, volume: f64) -> Mixture {
        let line = self.saturation(log_pressure.exponential());
        let dryness = (volume - line.liquid_volume) / (line.vapour_volume - line.liquid_volume);
        Mixture {
            excess: line.liquid_energy + dryness * (line.vapour_energy - line.liquid_energy) - energy,
            dryness,
            temperature: line.temperature,
        }
    }

    /// Wet steam of the given energy and volume, found by bisection on the logarithm of the pressure, the energy of the
    /// mixture rising with it. None where there is none.
    fn wet_from(&self, energy: f64, volume: f64) -> Option<Fluid> {
        const BISECTIONS: usize = 48;
        let mut low = self.log_pressure[0];
        let mut high = self.log_pressure[PRESSURE_NODES - 1];
        let mut at_low = self.mixture_at(low, energy, volume).excess;
        if at_low * self.mixture_at(high, energy, volume).excess >= 0.0 {
            return None;
        }
        for _ in 0..BISECTIONS {
            let middle = 0.5 * (low + high);
            let excess = self.mixture_at(middle, energy, volume).excess;
            if (excess > 0.0) == (at_low > 0.0) {
                low = middle;
                at_low = excess;
            } else {
                high = middle;
            }
        }
        let found = self.mixture_at(0.5 * (low + high), energy, volume);
        if found.dryness < 0.0 || found.dryness > 1.0 {
            return None;
        }
        let pressure = (0.5 * (low + high)).exponential();
        Some(Fluid {
            pressure,
            temperature: found.temperature,
            dryness: found.dryness,
            enthalpy: energy + pressure * volume,
        })
    }
}

/// The isentropic exponent: wet steam after Zeuner, superheated 1.30.
pub fn isentropic_exponent(dryness: f64) -> f64 {
    if dryness >= 1.0 {
        1.30
    } else {
        1.035 + 0.1 * dryness
    }
}

/// An opening steam flows through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orifice {
    /// m^2.
    pub area: f64,
    /// The discharge coefficient.
    pub discharge: f64,
}

/// The steam upstream of an orifice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Upstream {
    /// Pa absolute.
    pub pressure: f64,
    /// m^3/kg.
    pub volume: f64,
    /// The share of steam by mass.
    pub dryness: f64,
}

/// The flow through the orifice down to the given pressure, kg/s: isentropic (de Saint-Venant and Wantzel), choked under
/// the critical pressure ratio; none against the pressure.
pub fn orifice_flow(orifice: Orifice, upstream: Upstream, downstream: f64) -> f64 {
    if orifice.area <= 0.0 || upstream.pressure <= downstream {
        return 0.0;
    }
    let exponent = isentropic_exponent(upstream.dryness);
    let critical = (2.0 / (exponent + 1.0)).to_power(exponent / (exponent - 1.0));
    let ratio = (downstream / upstream.pressure).max(critical);
    let outflow = (2.0 * exponent / (exponent - 1.0)
        * (ratio.to_power(2.0 / exponent) - ratio.to_power((exponent + 1.0) / exponent)))
    .max(0.0)
    .sqrt();
    orifice.discharge * orifice.area * outflow * (upstream.pressure / upstream.volume).sqrt()
}
