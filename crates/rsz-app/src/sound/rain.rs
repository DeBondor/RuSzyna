// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationenvironment.cpp (m_rainsound), application/application.cpp (data/sound_overrides.txt)
//! The recordings which take the place of the sounds of the game: the player's `data/sound_overrides.txt`, and the rain of the
//! installation.

use rsz_audio::{Audio, Bus, Reading, SoundDef, SourceSetup, TextTokens, TokenSource};
use rsz_vfs::Vfs;

use super::voice::Voice;

/// The file with the sounds the player prefers.
const OVERRIDES: &str = "data/sound_overrides.txt";
/// The name of the rain in it, and that of the rain without it.
const RAIN: (&str, &str) = (concat!("weather", ".rainsound:"), "rain-sound-loop");
/// The most of the file which is read.
const LONGEST: u64 = 1 << 20;

/// The sound of a name in the file: a block in braces or the name of a recording.
pub fn find(text: &str, name: &str, warnings: &mut Vec<String>) -> Option<SoundDef> {
    let mut tokens = TextTokens::new(OVERRIDES, text);
    while let Some(key) = tokens.next_token(true, "\n\r\t ;") {
        if key == name {
            return Some(SoundDef::read(&mut tokens, Reading::default(), warnings));
        }
    }
    None
}

/// The recording of the rain of these files. Nothing if they have none: then the game has its own.
pub fn rain(audio: &mut Audio, files: &Vfs) -> Option<Voice> {
    let mut warnings = Vec::new();
    let text = files
        .find(OVERRIDES)
        .and_then(|file| file.read_limited(LONGEST).ok());
    let own = text.and_then(|bytes| find(&rsz_text::decode(&bytes), RAIN.0, &mut warnings));
    for warning in warnings {
        tracing::warn!("sound: {warning}");
    }
    let mut usual = || {
        let is_there = audio.bank().find_file(RAIN.1, None).is_some();
        is_there.then(|| SoundDef::single(RAIN.1))
    };
    let sound = match own {
        Some(own) => own,
        None => usual()?,
    };
    let setup = SourceSetup {
        range: -1.0,
        bus: Some(Bus::Ambient),
        ..SourceSetup::default()
    };
    Voice::of_definition(audio, &sound, setup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_chooses_the_rain() {
        let text = format!(
            "other: some.wav\n{} {{ sound0: light.wav sound70: heavy.wav }}",
            RAIN.0
        );
        let mut warnings = Vec::new();
        let rain = find(&text, RAIN.0, &mut warnings).expect("the rain");
        assert_eq!(rain.files(), ["light.wav", "heavy.wav"]);
        assert_eq!(
            find(&text, "other:", &mut warnings).expect("it").files(),
            ["some.wav"]
        );
        assert!(find("", RAIN.0, &mut warnings).is_none());
        assert_eq!(warnings, Vec::<String>::new());
    }
}
