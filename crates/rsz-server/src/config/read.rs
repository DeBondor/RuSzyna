// SPDX-License-Identifier: MPL-2.0
//! Reads times, days, keys and the weather as somebody writes them.

use rsz_weather::{Choice, Date, Kind};

/// Parses `HH:MM` into `(hour, minute)`.
pub fn parse_hm(text: &str) -> Option<(u8, u8)> {
    let (h, m) = text.trim().split_once(':')?;
    let hour: u8 = h.parse().ok()?;
    let minute: u8 = m.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// Parses `HH:MM` or `HH:MM:SS` into seconds since midnight.
pub fn parse_hms_seconds(text: &str) -> Option<f64> {
    let mut parts = text.trim().split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    let second: f64 = match parts.next() {
        Some(sec) => sec.parse().ok()?,
        None => 0.0,
    };
    if parts.next().is_some()
        || hour >= 24
        || minute >= 60
        || !second.is_finite()
        || !(0.0..60.0).contains(&second)
    {
        return None;
    }
    Some(f64::from(hour * 3600 + minute * 60) + second)
}

/// Parses `YYYY-MM-DD` into a validated [`Date`].
pub fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Date::new(year, month, day)
}

/// Interprets a weather configuration string into a [`Choice`].
pub fn parse_weather_choice(text: &str) -> Choice {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("scenery") || trimmed.is_empty() {
        Choice::Scenery
    } else if trimmed.eq_ignore_ascii_case("climate") || trimmed.eq_ignore_ascii_case("random") {
        Choice::Climate
    } else if let Some(kind) = Kind::from_name(trimmed) {
        Choice::Preset(Some(kind))
    } else {
        Choice::Manual(trimmed.split_whitespace().map(str::to_owned).collect())
    }
}

/// Parses a 64-character hex string into a 32-byte key.
pub fn parse_hex_key(text: &str) -> Option<[u8; 32]> {
    let trimmed = text.trim();
    if trimmed.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (slot, chunk) in out.iter_mut().zip(trimmed.as_bytes().chunks_exact(2)) {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

/// Encodes 32 bytes as lowercase hex.
pub fn encode_hex_key(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
