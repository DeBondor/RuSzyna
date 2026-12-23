// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp
//! The weather as a report.

use std::fmt::Write;

use super::{FEET, KNOTS};
use crate::clouds::Genus;
use crate::conditions::{Conditions, Precipitation};
use crate::num::min;
use crate::psychrometry::{self, Falling};

/// A report of the conditions in the METAR form, for the player, for the memory cells of a scenery and for a log.
/// `air_temperature` \[degrees C\] is the one of now, which tells the snow from the rain.
pub fn write(conditions: &Conditions, air_temperature: f32) -> String {
    let mut report = String::new();
    wind(&mut report, conditions);
    let fogged = conditions.groundfog_thickness > 0.0;
    let visibility = if fogged {
        conditions.groundfog_visibility
    } else {
        conditions.visibility
    };
    if visibility >= 10000.0 {
        report.push_str("9999");
    } else {
        add(
            &mut report,
            format_args!("{:0>4}", ((visibility / 50.0).round() * 50.0) as i32),
        );
    }
    if conditions.precipitation_intensity > 0.0 && conditions.precipitation != Precipitation::None {
        precipitation(&mut report, conditions, air_temperature);
    }
    if fogged {
        report.push_str(match conditions {
            c if c.groundfog_thickness < 30.0 => " MIFG",
            c if c.groundfog_visibility < 1000.0 => " FG",
            _ => " BR",
        });
    } else if conditions.visibility < 5000.0 {
        report.push_str(" BR");
    }
    clouds(&mut report, conditions);
    temperature(&mut report, conditions);
    report
}

fn add(report: &mut String, text: std::fmt::Arguments) {
    // writing to a string can't fail
    let _ = report.write_fmt(text);
}

/// The wind at the ground: the described one, or the one the clouds go with, slowed down.
fn wind(report: &mut String, conditions: &Conditions) {
    let (direction, speed) = if conditions.wind.described {
        (conditions.wind.direction, conditions.wind.speed)
    } else {
        (conditions.cloud_wind_direction, conditions.cloud_wind_speed / 1.5)
    };
    let knots = (speed / KNOTS).round() as i32;
    let gust = (conditions.wind.gust / KNOTS).round() as i32;
    let tens = ((direction / 10.0).round() * 10.0) as i32 % 360;
    add(report, format_args!("{tens:0>3}{:0>2}", knots.min(99)));
    if conditions.wind.described && gust >= knots.saturating_add(5) {
        add(report, format_args!("G{:0>2}", gust.min(99)));
    }
    report.push_str("KT ");
}

/// What falls: light, moderate (no mark) or heavy.
fn precipitation(report: &mut String, conditions: &Conditions, air_temperature: f32) {
    let mark = match conditions.precipitation_intensity {
        light if light < 0.4 => "-",
        heavy if heavy > 0.8 => "+",
        _ => "",
    };
    let rain = match conditions.precipitation {
        Precipitation::Automatic => None,
        kind => Some(kind == Precipitation::Rain),
    };
    let wet_bulb = conditions.dew_point.map(|dew_point| {
        psychrometry::wet_bulb(
            air_temperature,
            psychrometry::relative_humidity(air_temperature, dew_point),
        )
    });
    let kind = match psychrometry::falling_kind(air_temperature, wet_bulb, rain) {
        Falling::FreezingRain => "FZRA",
        Falling::WetSnow => "RASN",
        Falling::Snow => "SN",
        Falling::Rain | Falling::Nothing => "RA",
    };
    add(report, format_args!(" {mark}{kind}"));
}

/// The layers of the clouds; "no significant clouds" without them.
fn clouds(report: &mut String, conditions: &Conditions) {
    let mut any = false;
    for layer in conditions.clouds.iter().filter(|layer| layer.coverage >= 0.03) {
        let amount = match layer.coverage {
            few if few <= 0.25 => "FEW",
            scattered if scattered <= 0.5 => "SCT",
            broken if broken < 0.95 => "BKN",
            _ => "OVC",
        };
        let height = ((layer.base / FEET / 100.0).round() as i32).clamp(0, 999);
        add(report, format_args!(" {amount}{height:0>3}"));
        report.push_str(match layer.genus {
            Genus::Cumulonimbus => "CB",
            Genus::ToweringCumulus => "TCU",
            _ => "",
        });
        any = true;
    }
    if !any {
        report.push_str(" NSC");
    }
}

fn temperature(report: &mut String, conditions: &Conditions) {
    let Some(temperature) = conditions.temperature else {
        return;
    };
    let degrees = |report: &mut String, value: f32| {
        let value = value.round() as i32;
        add(
            report,
            format_args!("{}{:0>2}", if value < 0 { "M" } else { "" }, value.unsigned_abs()),
        );
    };
    report.push(' ');
    degrees(report, temperature);
    report.push('/');
    if let Some(dew_point) = conditions.dew_point {
        degrees(report, min(dew_point, temperature));
    }
}
