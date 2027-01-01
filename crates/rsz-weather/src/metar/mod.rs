// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp
//! Weather reports of airports (METAR): read into [`Conditions`] and written from them.
//!
//! ```
//! use rsz_weather::{metar, Conditions};
//!
//! let mut weather = Conditions::default();
//! assert!(metar::read("EPKK 191200Z 27010G20KT 4000 -SN BKN012 OVC030 M02/M04 Q1009", true, &mut weather));
//! assert_eq!(weather.temperature, Some(-2.0));
//! assert_eq!(metar::write(&weather, -2.0), "27010G20KT 4000 -SN BR BKN012 OVC030 M02/M04");
//! ```

mod write;

pub use write::write;

use crate::clouds::{CloudLayer, Genus};
use crate::conditions::{Conditions, Precipitation};
use crate::num::{clamp, max, min};

/// A foot \[m\].
const FEET: f32 = 0.3048;
/// A knot \[m/s\].
const KNOTS: f32 = 0.514_444;
/// An inch of mercury \[hPa\].
const INCH_OF_MERCURY: f32 = 33.8639;
/// A statute mile \[m\].
const MILE: f32 = 1609.34;

/// The words of a text: spaces, commas, semicolons and equals signs part them, since the text of a memory cell set by an event
/// can't hold spaces.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_ascii_whitespace() || matches!(c, '\u{b}' | ';' | '=' | ','))
        .filter(|w| !w.is_empty())
}

/// A whole number of up to 9 digits.
fn whole(text: &str) -> Option<u32> {
    (!text.is_empty() && text.len() <= 9 && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())?
}

fn whole_f32(text: &str) -> Option<f32> {
    whole(text).map(|n| n as f32)
}

/// The share of the sky a word of a report means.
pub(crate) fn coverage_from_amount(amount: &str) -> Option<f32> {
    match amount {
        "FEW" => Some(1.5 / 8.0),
        "SCT" => Some(3.5 / 8.0),
        "BKN" => Some(6.0 / 8.0),
        "OVC" => Some(1.0),
        _ => None,
    }
}

struct Layer<'a> {
    coverage: f32,
    base: f32,
    kind: &'a str,
}

/// What the groups of a report said, before it is put into the weather.
#[derive(Default)]
struct Reading<'a> {
    understood: bool,
    clouds_given: bool,
    layers: Vec<Layer<'a>>,
    visibility: Option<f32>,
    fog: bool,
    shallow_fog: bool,
    patchy_fog: bool,
    mist: bool,
    haze: bool,
    showers: bool,
    thunder: bool,
    vertical_visibility: Option<f32>,
    /// What falls. `None`: nothing does.
    falls: Option<Precipitation>,
    intensity: f32,
    /// \[hPa\]
    pressure: Option<f32>,
}

/// Reads a weather report (the body of it: the station and the time may be there or not) into `conditions`. What the report
/// does not mention is left as it was, apart from the clouds, which are replaced when it has any cloud group or says there are
/// none, and from what falls, the fog and the haze, which a report always tells about by not mentioning them.
///
/// `full`: the wind group is the wind at the ground, and the dew point is taken. Without it (the weather section of a scenery
/// written before there was a wind at the ground) the wind group only moves the clouds, and the snow is told from the rain by
/// the temperature of the air alone.
///
/// Returns false, with `conditions` as they were, when nothing in it was understood.
pub fn read(report: &str, full: bool, conditions: &mut Conditions) -> bool {
    // underscores may stand for the spaces too, as in the text of a memory cell
    let report = report.to_ascii_uppercase().replace('_', " ");
    let tokens: Vec<&str> = words(&report).collect();
    let mut reading = Reading::default();
    for (index, token) in tokens.iter().copied().enumerate() {
        if matches!(token, "TEMPO" | "BECMG" | "RMK" | "NOSIG" | "TREND") {
            break; // forecasts and remarks
        }
        let known = matches!(token, "METAR" | "SPECI" | "AUTO" | "COR" | "NIL")
            || wind_group(token, full, conditions, &mut reading)
            || is_range(token)
            || pressure_group(token, &mut reading)
            || is_station_or_time(token, index)
            || visibility_group(&tokens, index, &mut reading)
            || cloud_group(token, &mut reading)
            || temperature_group(token, full, conditions, &mut reading);
        if !known {
            present_weather(token, &mut reading);
        }
    }
    if !reading.understood {
        return false;
    }
    apply_air(&reading, conditions);
    conditions.pressure = reading.pressure.or(conditions.pressure);
    if reading.clouds_given || reading.vertical_visibility.is_some() {
        conditions.clouds = report_clouds(&reading);
    }
    conditions.normalize();
    true
}

/// The wind: dddssKT, dddssGggKT, VRBssKT, in MPS or KMH too.
fn wind_group(token: &str, full: bool, conditions: &mut Conditions, reading: &mut Reading) -> bool {
    let (body, scale) = if let Some(body) = token.strip_suffix("KT") {
        (body, KNOTS)
    } else if let Some(body) = token.strip_suffix("MPS") {
        (body, 1.0)
    } else if let Some(body) = token.strip_suffix("KMH") {
        (body, 1.0 / 3.6)
    } else {
        return false;
    };
    let Some((direction, speeds)) = (body.len() >= 5).then(|| body.split_at_checked(3)).flatten() else {
        return false;
    };
    let (speed, gust) = speeds.split_once('G').unwrap_or((speeds, ""));
    let heading = whole_f32(direction);
    let Some(speed) = whole_f32(speed).filter(|_| heading.is_some() || direction == "VRB") else {
        return false;
    };
    let speed = speed * scale;
    let gust = whole_f32(gust).map_or(0.0, |gust| gust * scale);
    if full {
        // a variable wind keeps its direction; the wind at the clouds is stronger
        conditions.describe_wind(heading.unwrap_or(conditions.wind.direction), speed, gust);
    } else {
        if let Some(heading) = heading {
            conditions.cloud_wind_direction = heading;
        }
        conditions.cloud_wind_speed = max(speed * 1.5, 2.0);
    }
    reading.understood = true;
    true
}

/// The range of a variable wind, the range of vision along a runway.
fn is_range(token: &str) -> bool {
    let bytes = token.as_bytes();
    match bytes {
        [_, _, _, b'V', _, _, _] => token
            .split_once('V')
            .is_some_and(|(from, to)| whole(from).is_some() && whole(to).is_some()),
        [b'R', _, ..] => token.contains('/'),
        _ => false,
    }
}

/// The pressure at the level of the sea, Q1013 in hPa or A2992 in hundredths of an inch of mercury. One no air has is passed over.
/// It alone makes no weather: a text with nothing else isn't a report.
fn pressure_group(token: &str, reading: &mut Reading) -> bool {
    let scale = match token.as_bytes() {
        [b'Q', _, _, _, _] => 1.0,
        [b'A', _, _, _, _] => INCH_OF_MERCURY / 100.0,
        _ => return false,
    };
    let Some(number) = token.get(1..).and_then(whole_f32) else {
        return false;
    };
    let pressure = number * scale;
    if Conditions::PRESSURES.contains(&pressure) {
        reading.pressure = Some(pressure);
    }
    true
}

fn is_station_or_time(token: &str, index: usize) -> bool {
    (index == 0 && token.len() == 4 && token.bytes().all(|b| b.is_ascii_alphabetic()))
        || (token.len() == 7 && token.strip_suffix('Z').and_then(whole).is_some())
}

/// The visibility: CAVOK, metres, the lowest one in a direction, statute miles.
fn visibility_group(tokens: &[&str], index: usize, reading: &mut Reading) -> bool {
    let Some(&token) = tokens.get(index) else {
        return false;
    };
    if token == "CAVOK" {
        reading.visibility = Some(15000.0);
        reading.clouds_given = true;
        reading.understood = true;
        return true;
    }
    // in metres, 9999 being 10 km or more
    if let Some(value) = whole_f32(token).filter(|_| token.len() == 4) {
        reading.visibility = Some(if value >= 9999.0 {
            15000.0
        } else {
            max(value, 50.0)
        });
        reading.understood = true;
        return true;
    }
    if let Some((metres, direction)) = token.split_at_checked(4)
        && whole(metres).is_some()
        && !direction.is_empty()
        && direction.bytes().all(|b| b"NESW".contains(&b))
    {
        return true; // the lowest visibility in a direction
    }
    if let Some(body) = token.strip_suffix("SM") {
        statute_miles(
            body,
            index
                .checked_sub(1)
                .and_then(|before| tokens.get(before))
                .copied(),
            reading,
        );
        return true;
    }
    if let Some(miles) = whole_f32(token).filter(|_| token.len() <= 2)
        && tokens.get(index + 1).is_some_and(|next| next.ends_with("SM"))
    {
        // whole miles before a fraction, added by the fraction
        reading.visibility = Some(miles * MILE);
        return true;
    }
    false
}

/// Statute miles: P6SM, 10SM, 1/2SM, 1 1/2SM.
fn statute_miles(body: &str, before: Option<&str>, reading: &mut Reading) {
    let body = body.strip_prefix(['P', 'M']).unwrap_or(body);
    let mut miles = -1.0;
    if let Some((numerator, denominator)) = body.split_once('/') {
        if let (Some(numerator), Some(denominator)) = (whole_f32(numerator), whole_f32(denominator))
            && denominator > 0.0
        {
            miles = numerator / denominator;
        }
        if let Some(visibility) = reading.visibility
            && before.is_some_and(|before| before.len() <= 2 && whole(before).is_some())
        {
            miles += visibility / MILE;
        }
    } else if let Some(whole) = whole_f32(body) {
        miles = whole;
    }
    if miles >= 0.0 {
        reading.visibility = Some(max(miles * MILE, 50.0));
        reading.understood = true;
    }
}

/// The clouds: none, a layer, the vertical visibility.
fn cloud_group<'a>(token: &'a str, reading: &mut Reading<'a>) -> bool {
    if matches!(token, "SKC" | "CLR" | "NSC" | "NCD") {
        reading.clouds_given = true;
        reading.understood = true;
        return true;
    }
    if token.len() >= 6
        && let Some((amount, rest)) = token.split_at_checked(3)
        && let Some(coverage) = coverage_from_amount(amount)
    {
        reading.clouds_given = true;
        reading.understood = true;
        if let Some((height, kind)) = rest.split_at_checked(3)
            && let Some(height) = whole_f32(height)
        {
            reading.layers.push(Layer {
                coverage,
                base: height * 100.0 * FEET,
                kind,
            });
        }
        return true;
    }
    if let Some(height) = token.strip_prefix("VV").filter(|_| token.len() == 5) {
        if let Some(height) = whole_f32(height) {
            reading.vertical_visibility = Some(height * 100.0 * FEET);
        }
        reading.understood = true;
        return true;
    }
    false
}

/// The temperature or the dew point of a report: up to two digits, M before them below zero.
fn degrees(text: &str) -> Option<f32> {
    let (text, sign) = text.strip_prefix('M').map_or((text, 1.0), |rest| (rest, -1.0));
    whole_f32(text)
        .filter(|_| text.len() <= 2)
        .map(|value| value * sign)
}

fn temperature_group(token: &str, full: bool, conditions: &mut Conditions, reading: &mut Reading) -> bool {
    let Some((temperature, dew_point)) = token.split_once('/') else {
        return false;
    };
    let Some(temperature) = degrees(temperature) else {
        return false;
    };
    conditions.set_temperature(temperature);
    if full && let Some(dew_point) = degrees(dew_point) {
        conditions.dew_point = Some(dew_point);
    }
    reading.understood = true;
    true
}

/// The present weather: the intensity, the descriptors, the phenomena, each of two letters.
fn present_weather(token: &str, reading: &mut Reading) {
    // in the vicinity only
    if token.starts_with("VC") {
        return;
    }
    let (strength, body) = if let Some(rest) = token.strip_prefix('-') {
        (0.3, rest)
    } else if let Some(rest) = token.strip_prefix('+') {
        (1.0, rest)
    } else {
        (0.6, token)
    };
    let (mut recognized, mut shallow, mut patches) = (false, false, false);
    for code in body.as_bytes().as_chunks::<2>().0 {
        recognized = true;
        match code {
            b"MI" => shallow = true,
            b"BC" | b"PR" => patches = true,
            b"SH" => reading.showers = true,
            b"TS" => (reading.thunder, reading.showers) = (true, true),
            b"FZ" | b"DR" | b"BL" => {}
            b"RA" | b"DZ" | b"UP" => {
                if reading.falls != Some(Precipitation::Snow) {
                    reading.falls = Some(Precipitation::Rain);
                }
                reading.intensity = max(
                    reading.intensity,
                    strength * if code == b"DZ" { 0.4 } else { 1.0 },
                );
            }
            b"SN" | b"SG" | b"IC" => {
                reading.falls = Some(Precipitation::Snow);
                reading.intensity = max(reading.intensity, strength);
            }
            // hail and ice pellets fall in a summer storm as well (MaSzyna #1367): with the rain or the snow of the same report they
            // are that, alone the temperature tells
            b"GR" | b"GS" | b"PL" => {
                reading.falls = reading.falls.or(Some(Precipitation::Automatic));
                reading.intensity = max(reading.intensity, strength);
            }
            b"FG" => {
                reading.fog = true;
                reading.shallow_fog |= shallow;
                reading.patchy_fog |= patches;
            }
            b"BR" => reading.mist = true,
            b"HZ" | b"FU" | b"DU" | b"SA" | b"VA" => reading.haze = true,
            _ => {
                recognized = false;
                break;
            }
        }
    }
    reading.understood |= recognized;
}

/// The visibility, the fog and the haze, and what falls.
fn apply_air(reading: &Reading, conditions: &mut Conditions) {
    if let Some(visibility) = reading.visibility {
        conditions.visibility = visibility;
    }
    conditions.groundfog_thickness = 0.0;
    if reading.fog || reading.vertical_visibility.is_some() {
        // the visibility reported is the one in the fog; above it the air is clearer
        let in_fog = reading.visibility.unwrap_or(500.0);
        conditions.groundfog_visibility = in_fog;
        conditions.groundfog_thickness = match reading.vertical_visibility {
            Some(height) => max(height, 30.0),
            None if reading.shallow_fog => 8.0,
            None => 120.0,
        };
        conditions.visibility = max(in_fog * 6.0, 4000.0);
        conditions.fog_noise = match (reading.patchy_fog, reading.shallow_fog) {
            (true, _) => 0.8,
            (_, true) => 0.5,
            _ => 0.3,
        };
    } else if reading.mist || reading.haze {
        (conditions.haze_height, conditions.fog_noise) =
            if reading.mist { (300.0, 0.4) } else { (1200.0, 0.2) };
    } else {
        conditions.haze_height = 800.0;
    }
    (conditions.precipitation, conditions.precipitation_intensity) = match reading.falls {
        Some(falls) => (falls, clamp(reading.intensity, 0.1, 1.0)),
        None => (Precipitation::None, 0.0),
    };
}

/// The genus of a layer of a report, which names only the convective ones: the others are told by the height, the amount and
/// what falls.
fn report_genus(layer: &Layer, precipitation: bool, showers: bool) -> Genus {
    let (base, coverage) = (layer.base, layer.coverage);
    match layer.kind {
        "CB" => Genus::Cumulonimbus,
        "TCU" => Genus::ToweringCumulus,
        _ if base < 2000.0 => {
            if coverage >= 0.99 {
                match (precipitation, base < 600.0) {
                    (true, _) => Genus::Nimbostratus,
                    (_, true) => Genus::Stratus,
                    _ => Genus::Stratocumulus,
                }
            } else if coverage > 0.5 && !showers {
                if base < 400.0 {
                    Genus::Stratus
                } else {
                    Genus::Stratocumulus
                }
            } else {
                Genus::Cumulus
            }
        }
        _ if base < 6000.0 => {
            if coverage > 0.5 {
                Genus::Altostratus
            } else {
                Genus::Altocumulus
            }
        }
        _ if coverage > 0.5 => Genus::Cirrostratus,
        _ => Genus::Cirrus,
    }
}

fn report_clouds(reading: &Reading) -> Vec<CloudLayer> {
    let precipitating = reading.falls.is_some();
    let mut clouds = Vec::new();
    for (index, layer) in reading.layers.iter().enumerate() {
        let genus = report_genus(layer, precipitating && index == 0, reading.showers);
        let mut cloud = CloudLayer::typical(genus, layer.coverage, layer.base);
        // a layer doesn't reach into the next one reported above it, apart from the towers
        if let Some(next) = reading.layers.get(index + 1)
            && !matches!(genus, Genus::Cumulonimbus | Genus::ToweringCumulus)
        {
            cloud.top = max(cloud.base + 100.0, min(cloud.top, next.base - 100.0));
        }
        clouds.push(cloud);
    }
    if reading.thunder && clouds.iter().all(|cloud| cloud.genus != Genus::Cumulonimbus) {
        clouds.push(CloudLayer::typical(Genus::Cumulonimbus, 0.3, 900.0));
    }
    clouds
}

#[cfg(test)]
pub(crate) mod tests;
