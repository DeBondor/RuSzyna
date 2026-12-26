// SPDX-License-Identifier: MPL-2.0
//! The loudspeakers of stations among the sounds of a scenery.
//!
//! The original hears a sound with a range of -1 everywhere: `sound_source::play_definition` (audio/sound.cpp) looks how far it is only
//! `if( m_range != -1 )`, and nothing makes it weaker on the way. Authors gave that range to nearly all that is said, for most of it comes
//! by radio, and to 41 announcements of stations as well, so whoever rode somewhere else heard those as if they stood on the platform.
//!
//! So an announcement is told by three things, which all have to hold:
//! - it has the range -1, and a place in the scenery;
//! - its name or its file says so: `zapow` (zapowiedz: an announcement) or `megafon` anywhere, or `meg_` at the beginning of the name;
//! - the event which plays it gives no channel. What is sent by radio goes by its own rule and is heard as before.
//!
//! It is heard as far as [`STATION`] says, weaker the farther away, and through the walls of a vehicle. All else with the range -1 stays
//! heard everywhere: what a shunter or the staff of a scenario says without a channel, whistles, thunder.

use rsz_core::glam::DVec3;

/// How far a loudspeaker of a station is heard \[m\]: what the authors of the stations of Całkowo and Bałtyk gave theirs, the length of a
/// platform to both sides.
pub const STATION: f64 = 500.0;

/// Whether the name of a sound or its file is that of an announcement.
pub fn is_announcement(name: Option<&str>, file: &str) -> bool {
    let name = name.unwrap_or_default().to_lowercase();
    let file = file.to_lowercase();
    let says_so = |text: &str| text.contains("zapow") || text.contains("megafon");
    says_so(&name) || says_so(&file) || name.starts_with("meg_")
}

/// How far a sound of the scenery is heard which an event plays without a channel \[m\], for the range its author gave.
pub fn range(name: Option<&str>, file: &str, position: DVec3, own: f64) -> f64 {
    if own == -1.0 && position != DVec3::ZERO && is_announcement(name, file) {
        STATION
    } else {
        own
    }
}

/// How far from it the text of a sound of the scenery is shown \[m\]. An announcement is not to be read farther away than [`STATION`],
/// even where its author gave a longer range: beyond that it is hardly heard.
pub fn reads(name: Option<&str>, file: &str, position: DVec3, own: f64) -> f64 {
    let range = range(name, file, position, own);
    if range > STATION && is_announcement(name, file) {
        STATION
    } else {
        range
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: DVec3 = DVec3::new(-32.0, -1.0, -1200.0);

    #[test]
    fn announcements_of_a_station_are_heard_around_it() {
        for (name, file) in [
            ("meg_tur1", "radiotelefon/wrzosy/ic8310_turow_koniec.wav"),
            ("Wolica_Megafon", "radiotelefon/x.wav"),
            ("zmiana", "radiotelefon\\ZAPOWIEDZ_zmiany.wav"),
        ] {
            assert_eq!(range(Some(name), file, PLACE, -1.0), STATION, "{name}");
        }
        assert_eq!(range(None, "a/zapowiedz2.wav", PLACE, -1.0), STATION);
    }

    #[test]
    fn all_else_is_heard_as_the_author_wished() {
        // what the staff says, and a name which only has the letters in it
        assert_eq!(
            range(Some("omega_meg_1"), "radiotelefon/663_gotow.wav", PLACE, -1.0),
            -1.0
        );
        // an announcement with a range, one of the surroundings, and one without a place
        let file = "radiotelefon/zapowiedz2.wav";
        assert_eq!(range(None, file, PLACE, 1200.0), 1200.0);
        assert_eq!(reads(None, file, PLACE, 1200.0), STATION);
        assert_eq!(reads(None, "sirene.wav", PLACE, 1200.0), 1200.0);
        assert_eq!(range(None, file, PLACE, -800.0), -800.0);
        assert_eq!(range(None, file, DVec3::ZERO, -1.0), -1.0);
    }
}
