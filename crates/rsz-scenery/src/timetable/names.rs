// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/stationnames.cpp
//! Names of stations. A timetable and the W4 boards of a scenery name a station each in its own file, and don't have to
//! spell it the same way: with or without the Polish letters, in another case, with a space or an underscore.

use serde::{Deserialize, Serialize};

/// What the text of a stop point begins with; the name of the station follows.
pub const STOP_POINT: &str = "PassengerStopPoint:";

/// The name of a station in its two forms.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StationName {
    /// Without the marks of the Polish letters. Events, scripts and the files of announcements go by it.
    pub ascii: String,
    /// As the file spells it, for [`station_caption`].
    pub written: String,
}

impl StationName {
    pub(super) fn new(written: impl Into<String>) -> Self {
        let written = written.into();
        Self {
            ascii: station_ascii(&written),
            written,
        }
    }
}

/// The name without the marks of the Polish letters. Letters of other languages stay.
pub fn station_ascii(name: &str) -> String {
    let plain = |letter| match letter {
        'ą' => 'a',
        'ć' => 'c',
        'ę' => 'e',
        'ł' => 'l',
        'ń' => 'n',
        'ó' => 'o',
        'ś' => 's',
        'ź' | 'ż' => 'z',
        'Ą' => 'A',
        'Ć' => 'C',
        'Ę' => 'E',
        'Ł' => 'L',
        'Ń' => 'N',
        'Ó' => 'O',
        'Ś' => 'S',
        'Ź' | 'Ż' => 'Z',
        other => other,
    };
    name.chars().map(plain).collect()
}

/// What two spellings of the name of one station have in common.
pub fn station_key(name: &str) -> String {
    station_ascii(name).to_ascii_lowercase().replace(' ', "_")
}

/// Whether the two are spellings of the name of one station.
pub fn same_station(left: &str, right: &str) -> bool {
    station_key(left) == station_key(right)
}

/// Whether the text of a W4 board, as an event or a memory cell holds it, is for the station.
pub fn stop_point_is_for(text: &str, station: &str) -> bool {
    text.strip_prefix(STOP_POINT)
        .is_some_and(|name| same_station(name, station))
}

/// The station of the text of a W4 board as written, up to the `#` which only makes the text differ from others. Empty
/// for another text.
pub fn stop_point_station(text: &str) -> &str {
    let name = text.strip_prefix(STOP_POINT).unwrap_or_default();
    let name = name.split_once('#').map_or(name, |(name, _)| name);
    name.trim_end_matches([' ', '\t'])
}

/// The name for the player: with its letters, and spaces for underscores.
pub fn station_caption(written: &str) -> String {
    let shown = |letter: char| {
        if letter < ' ' || letter == '_' {
            ' '
        } else {
            letter
        }
    };
    written.chars().map(shown).collect()
}
