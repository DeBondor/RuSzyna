// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/properties.cpp
//! IAPWS-IF97, the Revised Release of 2007: the equations of water (region 1), of steam (region 2) and of the
//! saturation line (region 4). They are slow, so only the tables of `properties` are made from them.

use crate::math::Math;

/// The specific gas constant of water, J/(kg K).
const GAS_CONSTANT: f64 = 461.526;
const MEGAPASCAL: f64 = 1.0e6;

/// The Gibbs energy of water: the exponents and the coefficient of each term (table 2).
const REGION1: [(i32, i32, f64); 34] = [
    (0, -2, 1.4632971213167e-01),
    (0, -1, -8.4548187169114e-01),
    (0, 0, -3.7563603672040e+00),
    (0, 1, 3.3855169168385e+00),
    (0, 2, -9.5791963387872e-01),
    (0, 3, 1.5772038513228e-01),
    (0, 4, -1.6616417199501e-02),
    (0, 5, 8.1214629983568e-04),
    (1, -9, 2.8319080123804e-04),
    (1, -7, -6.0706301565874e-04),
    (1, -1, -1.8990068218419e-02),
    (1, 0, -3.2529748770505e-02),
    (1, 1, -2.1841717175414e-02),
    (1, 3, -5.2838357969930e-05),
    (2, -3, -4.7184321073267e-04),
    (2, 0, -3.0001780793026e-04),
    (2, 1, 4.7661393906987e-05),
    (2, 3, -4.4141845330846e-06),
    (2, 17, -7.2694996297594e-16),
    (3, -4, -3.1679644845054e-05),
    (3, 0, -2.8270797985312e-06),
    (3, 6, -8.5205128120103e-10),
    (4, -5, -2.2425281908000e-06),
    (4, -2, -6.5171222895601e-07),
    (4, 10, -1.4341729937924e-13),
    (5, -8, -4.0516996860117e-07),
    (8, -11, -1.2734301741641e-09),
    (8, -6, -1.7424871230634e-10),
    (21, -29, -6.8762131295531e-19),
    (23, -31, 1.4478307828521e-20),
    (29, -38, 2.6335781662795e-23),
    (30, -39, -1.1947622640071e-23),
    (31, -40, 1.8228094581404e-24),
    (32, -41, -9.3537087292458e-26),
];

/// The Gibbs energy of steam, the ideal gas part: the exponent and the coefficient of each term (table 10).
const REGION2_IDEAL: [(i32, f64); 9] = [
    (0, -9.6927686500217e+00),
    (1, 1.0086655968018e+01),
    (-5, -5.6087911283020e-03),
    (-4, 7.1452738081455e-02),
    (-3, -4.0710498223928e-01),
    (-2, 1.4240819171444e+00),
    (-1, -4.3839511319450e+00),
    (2, -2.8408632460772e-01),
    (3, 2.1268463753307e-02),
];

/// The Gibbs energy of steam, the residual part: the exponents and the coefficient of each term (table 11).
const REGION2: [(usize, usize, f64); 43] = [
    (1, 0, -1.7731742473213e-03),
    (1, 1, -1.7834862292358e-02),
    (1, 2, -4.5996013696365e-02),
    (1, 3, -5.7581259083432e-02),
    (1, 6, -5.0325278727930e-02),
    (2, 1, -3.3032641670203e-05),
    (2, 2, -1.8948987516315e-04),
    (2, 4, -3.9392777243355e-03),
    (2, 7, -4.3797295650573e-02),
    (2, 36, -2.6674547914087e-05),
    (3, 0, 2.0481737692309e-08),
    (3, 1, 4.3870667284435e-07),
    (3, 3, -3.2277677238570e-05),
    (3, 6, -1.5033924542148e-03),
    (3, 35, -4.0668253562649e-02),
    (4, 1, -7.8847309559367e-10),
    (4, 2, 1.2790717852285e-08),
    (4, 3, 4.8225372718507e-07),
    (5, 7, 2.2922076337661e-06),
    (6, 3, -1.6714766451061e-11),
    (6, 16, -2.1171472321355e-03),
    (6, 35, -2.3895741934104e+01),
    (7, 0, -5.9059564324270e-18),
    (7, 11, -1.2621808899101e-06),
    (7, 25, -3.8946842435739e-02),
    (8, 8, 1.1256211360459e-11),
    (8, 36, -8.2311340897998e+00),
    (9, 13, 1.9809712802088e-08),
    (10, 4, 1.0406965210174e-19),
    (10, 10, -1.0234747095929e-13),
    (10, 14, -1.0018179379511e-09),
    (16, 29, -8.0882908646985e-11),
    (16, 50, 1.0693031879409e-01),
    (18, 57, -3.3662250574171e-01),
    (20, 20, 8.9185845355421e-25),
    (20, 35, 3.0629316876232e-13),
    (20, 48, -4.2002467698208e-06),
    (21, 21, -5.9056029685639e-26),
    (22, 53, 3.7826947613457e-06),
    (23, 39, -1.2768608934681e-15),
    (24, 26, 7.3087610595061e-29),
    (24, 40, 5.5414715350778e-17),
    (24, 58, -9.4369707241210e-07),
];

/// The coefficients of the saturation line, counted from 1 as in the release (table 34).
const REGION4: [f64; 11] = [
    0.0,
    0.11670521452767e4,
    -0.72421316703206e6,
    -0.17073846940092e2,
    0.12020824702470e5,
    -0.32325550322333e7,
    0.14915108613530e2,
    -0.48232657361591e4,
    0.40511340542057e6,
    -0.23855557567849e0,
    0.65017534844798e3,
];

/// What the tables keep of a point: m^3/kg, J/kg, J/(kg K), J/(kg K).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Point {
    pub volume: f64,
    pub enthalpy: f64,
    pub entropy: f64,
    pub heat_capacity: f64,
}

/// A whole power of a number, by the `pow` of the C library: `powi` rounds differently.
fn power(base: f64, exponent: i32) -> f64 {
    base.to_power(f64::from(exponent))
}

/// The powers 0..COUNT-1 of a number.
fn powers<const COUNT: usize>(base: f64) -> [f64; COUNT] {
    let mut result = [1.0; COUNT];
    for index in 1..COUNT {
        result[index] = result[index - 1] * base;
    }
    result
}

/// Region 4: the saturation temperature of the pressure, equation 31.
pub(crate) fn saturation_temperature(pressure: f64) -> f64 {
    let n = &REGION4;
    let beta = (pressure / MEGAPASCAL).to_power(0.25);
    let e = beta * beta + n[3] * beta + n[6];
    let f = n[1] * beta * beta + n[4] * beta + n[7];
    let g = n[2] * beta * beta + n[5] * beta + n[8];
    let d = 2.0 * g / (-f - (f * f - 4.0 * e * g).sqrt());
    (n[10] + d - ((n[10] + d) * (n[10] + d) - 4.0 * (n[9] + n[10] * d)).sqrt()) / 2.0
}

/// Region 1, water: equation 7 and its derivatives.
pub(crate) fn water(temperature: f64, pressure: f64) -> Point {
    let tau = 1386.0 / temperature - 1.222;
    let pi = 7.1 - pressure / 16.53e6;
    let (mut g, mut gp, mut gt, mut gtt) = (0.0, 0.0, 0.0, 0.0);
    for &(i, j, n) in &REGION1 {
        g += n * power(pi, i) * power(tau, j);
        gp -= n * f64::from(i) * power(pi, i - 1) * power(tau, j);
        gt += n * f64::from(j) * power(pi, i) * power(tau, j - 1);
        gtt += n * f64::from(j) * f64::from(j - 1) * power(pi, i) * power(tau, j - 2);
    }
    let reduced_temperature = 1386.0 / temperature;
    Point {
        volume: gp * GAS_CONSTANT * temperature / 16.53e6,
        enthalpy: reduced_temperature * gt * GAS_CONSTANT * temperature,
        entropy: GAS_CONSTANT * (reduced_temperature * gt - g),
        heat_capacity: -GAS_CONSTANT * reduced_temperature * reduced_temperature * gtt,
    }
}

/// The Gibbs energy of region 2 and the derivatives the tables need.
struct Gibbs {
    g: f64,
    gp: f64,
    gt: f64,
    gtt: f64,
}

/// The ideal gas part, equation 16.
fn steam_ideal(tau: f64, pi: f64) -> Gibbs {
    let mut ideal = Gibbs {
        g: pi.logarithm(),
        gp: 1.0 / pi,
        gt: 0.0,
        gtt: 0.0,
    };
    for &(j, n) in &REGION2_IDEAL {
        ideal.g += n * power(tau, j);
        ideal.gt += n * f64::from(j) * power(tau, j - 1);
        ideal.gtt += n * f64::from(j) * f64::from(j - 1) * power(tau, j - 2);
    }
    ideal
}

/// The residual part, equation 17. A power of an exponent under zero is only ever multiplied by zero.
fn steam_residual(tau: f64, pi: f64) -> Gibbs {
    let pis: [f64; 25] = powers(pi);
    let taus: [f64; 59] = powers(tau - 0.5);
    let mut residual = Gibbs {
        g: 0.0,
        gp: 0.0,
        gt: 0.0,
        gtt: 0.0,
    };
    for &(i, j, n) in &REGION2 {
        let tau1 = if j >= 1 { taus[j - 1] } else { 0.0 };
        let tau2 = if j >= 2 { taus[j - 2] } else { 0.0 };
        let exponent = j as f64;
        residual.g += n * pis[i] * taus[j];
        residual.gp += n * i as f64 * pis[i - 1] * taus[j];
        residual.gt += n * exponent * pis[i] * tau1;
        residual.gtt += n * exponent * (exponent - 1.0) * pis[i] * tau2;
    }
    residual
}

/// Region 2, steam: equation 15 and its derivatives.
pub(crate) fn steam(temperature: f64, pressure: f64) -> Point {
    let tau = 540.0 / temperature;
    let pi = pressure / MEGAPASCAL;
    let ideal = steam_ideal(tau, pi);
    let residual = steam_residual(tau, pi);
    let gt = ideal.gt + residual.gt;
    Point {
        volume: pi * (ideal.gp + residual.gp) * GAS_CONSTANT * temperature / pressure,
        enthalpy: tau * gt * GAS_CONSTANT * temperature,
        entropy: GAS_CONSTANT * (tau * gt - (ideal.g + residual.g)),
        heat_capacity: -GAS_CONSTANT * tau * tau * (ideal.gtt + residual.gtt),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(value: f64, reference: f64) {
        assert!(
            (value / reference - 1.0).abs() < 1.0e-8,
            "{value} is not {reference}"
        );
    }

    // the values for checking a program, tables 5, 15 and 35 of the release
    #[test]
    fn the_equations_give_the_figures_of_the_release() {
        let cold = water(300.0, 3.0e6);
        close(cold.volume, 0.100215168e-2);
        close(cold.enthalpy, 0.115331273e6);
        close(cold.entropy, 0.392294792e3);
        close(cold.heat_capacity, 0.417301218e4);
        let hot = water(500.0, 3.0e6);
        close(hot.volume, 0.120241800e-2);
        close(hot.enthalpy, 0.975542239e6);
        let thin = steam(300.0, 0.0035e6);
        close(thin.volume, 0.394913866e2);
        close(thin.enthalpy, 0.254991145e7);
        close(thin.entropy, 0.852238967e4);
        close(thin.heat_capacity, 0.191300162e4);
        let dense = steam(700.0, 30.0e6);
        close(dense.volume, 0.542946619e-2);
        close(dense.enthalpy, 0.263149474e7);
        close(saturation_temperature(0.1e6), 0.372755919e3);
        close(saturation_temperature(1.0e6), 0.453035632e3);
        close(saturation_temperature(10.0e6), 0.584149488e3);
    }
}
