// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sound_variants.cpp
#![allow(clippy::float_cmp)] // the numbers are those of the text

use proptest::prelude::*;
use rsz_text::{Diagnostics, NoFiles};

use super::*;

const SINGLE: Form = Form {
    multipart: false,
    range: false,
    amplitude: false,
    frequency: false,
};
const WHOLE: Form = Form {
    multipart: true,
    range: true,
    amplitude: true,
    frequency: true,
};

/// The sound, the word after it and the faults.
fn read_over(text: &str, form: Form, device: SoundDef) -> (SoundDef, String, Vec<String>) {
    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "test.mmd", text, &diagnostics);
    let sound = read(&mut reader, form, device);
    let next = reader
        .token()
        .map(|token| token.text.to_owned())
        .unwrap_or_default();
    drop(reader);
    (
        sound,
        next,
        diagnostics
            .list()
            .into_iter()
            .map(|fault| fault.message)
            .collect(),
    )
}

fn read_sound(text: &str) -> (SoundDef, String, Vec<String>) {
    read_over(text, SINGLE, SoundDef::default())
}

/// A sound without faults, after which nothing of the text is lost.
fn good(text: &str) -> SoundDef {
    let (sound, next, faults) = read_sound(&format!("{text} next:"));
    assert_eq!(
        (next.as_str(), faults.as_slice()),
        ("next:", [].as_slice()),
        "{text}"
    );
    sound
}

fn one(name: &str) -> Option<Choice> {
    Some(Choice::One(name.to_owned()))
}

/// Draws the last one of each set.
struct Last;

impl RandomSource for Last {
    fn below(&mut self, count: usize) -> usize {
        count - 1
    }
}

#[test]
fn a_sound_without_its_brace_is_told_where_it_begins() {
    let faults_of = |text: &str| {
        let mut files = rsz_text::MemoryFiles::default();
        files.insert("curve.inc", "\ncurve: {\n sound0: a.wav }.wav\n");
        let diagnostics = Diagnostics::default();
        let mut reader = Reader::from_text(&files, "", "test.mmd", text, &diagnostics);
        reader.token();
        read(&mut reader, SINGLE, SoundDef::default());
        let faults = diagnostics.list().into_iter();
        let errors = faults.filter(|fault| fault.severity == Severity::Error);
        errors
            .map(|fault| (fault.at.to_string(), fault.included_from.len()))
            .collect::<Vec<_>>()
    };
    let text = "curve: {\n sound0: a.wav }.wav 100\nendsounds\n";
    assert_eq!(faults_of(text), [("test.mmd:1".into(), 0)]);
    let text = "\ninclude curve.inc end\nendsounds\n";
    assert_eq!(faults_of(text), [("curve.inc:2".into(), 1)]);
    let inside = "a: { soundmain: a.wav\n inside: {\n soundmain: b.wav }.wav\n";
    assert_eq!(
        faults_of(inside),
        [("test.mmd:2".into(), 0), ("test.mmd:1".into(), 0)]
    );
}

#[test]
fn a_line_has_as_much_as_the_device_wants() {
    assert_eq!(good("Horn\\Low.wav"), SoundDef::single("horn/low.wav"));
    let (sound, next, faults) = read_over(
        "a.wav, b.wav, c.wav 30 0.5 0.1 2 0.2 next:",
        WHOLE,
        SoundDef::default(),
    );
    assert_eq!(
        (sound.begin, sound.main, sound.end),
        (one("a.wav"), one("b.wav"), one("c.wav"))
    );
    assert_eq!(sound.range, Some(30.0));
    assert_eq!((sound.amplitude.factor, sound.amplitude.offset), (0.5, 0.1));
    assert_eq!((sound.frequency.factor, sound.frequency.offset), (2.0, 0.2));
    assert_eq!((next.as_str(), faults.len()), ("next:", 0));
}

#[test]
fn numbers_after_the_end_of_the_text_stay_as_the_device_has_them() {
    let device = SoundDef {
        range: Some(9.0),
        ..SoundDef::default()
    };
    let (sound, _, _) = read_over("a.wav b.wav c.wav", WHOLE, device.clone());
    assert_eq!((sound.range, sound.amplitude.factor), (Some(9.0), 1.0));
    // but a word is a 0
    let (sound, _, faults) = read_over("a.wav b.wav c.wav far", WHOLE, device);
    assert_eq!((sound.range, faults.len()), (Some(0.0), 1));
}

#[test]
fn the_same_recording_for_all_the_parts_is_no_beginning() {
    let (sound, _, _) = read_over("a.wav a.wav a.wav 1 1 0 1 0", WHOLE, SoundDef::default());
    assert!(!sound.has_bookends() && !sound.is_empty());
}

#[test]
fn a_block_gives_the_parts_and_the_numbers() {
    let sound = good(
        "{ soundbegin: a.wav soundmain: b.wav soundend: c.wav placement: Engine range: -1 offset: [1, 2, 3]
           amplitudefactor: 0.5 amplitudeoffset: 0.1 frequencyfactor: 2 frequencyoffset: 0.2
           pitchvariation: 3 startoffset: 0.5 soundproofing: [ 0.25, 1, 0, -1, 4, 0.81 ] }",
    );
    assert_eq!(
        (sound.begin, sound.main, sound.end),
        (one("a.wav"), one("b.wav"), one("c.wav"))
    );
    assert_eq!(
        (sound.placement, sound.range),
        (Some(Placement::Engine), Some(-1.0))
    );
    assert_eq!(sound.offset, Some([1.0, 2.0, 3.0]));
    assert_eq!((sound.amplitude.factor, sound.amplitude.offset), (0.5, 0.1));
    assert_eq!((sound.frequency.factor, sound.frequency.offset), (2.0, 0.2));
    assert_eq!(
        (sound.pitch_variation, sound.start_offset),
        (Some(1.0), Some(0.5))
    );
    // shares of the power
    assert_eq!(sound.soundproofing, Some([0.5, 1.0, 0.0, -1.0, 1.0, 0.9]));
}

#[test]
fn recordings_are_sorted_by_their_values() {
    let sound = good(
        "{ sound50: half.wav sound0: idle.wav sound100: full.wav pitch50: 1.1 pitch0: -2 crossfade: 250 }",
    );
    let chunks: Vec<_> = sound
        .chunks
        .iter()
        .map(|chunk| (chunk.threshold, chunk.pitch))
        .collect();
    assert_eq!(chunks, [(0, 1.0), (50, 1.1), (100, 1.0)]);
    assert_eq!(sound.crossfade, 100);
    assert_eq!(sound.files(), ["idle.wav", "half.wav", "full.wav"]);

    let (sound, _, faults) =
        read_sound("{ pitch3: 2 sound3: a.wav sound-: b.wav sound-3: c.wav loudness: 3 }");
    assert_eq!(
        sound
            .chunks
            .iter()
            .map(|chunk| chunk.threshold)
            .collect::<Vec<_>>(),
        [-3, 3]
    );
    assert_eq!(faults.len(), 3, "{faults:?}");
}

#[test]
fn the_number_of_a_key_is_that_of_its_first_digits() {
    let numbers = [
        "sound12:",
        "sound-3:",
        "sound05x:",
        "sound:",
        "sound-:",
        "sound1-2:",
        "sound99999999999:",
    ]
    .map(numbered_key);
    let [none, bad] = [KeyNumber::None, KeyNumber::Bad];
    assert_eq!(
        numbers,
        [
            KeyNumber::Number(12),
            KeyNumber::Number(-3),
            KeyNumber::Number(5),
            none,
            bad,
            KeyNumber::Number(1),
            bad
        ]
    );
}

#[test]
fn a_set_draws_one_of_its_names() {
    let sound = good("{ soundmain: [ a.wav, [ b.wav c.wav ] ] }");
    let main = sound.main.unwrap();
    assert_eq!(main.names(), ["a.wav", "b.wav", "c.wav"]);
    assert_eq!(main.pick(&mut Last), Some("c.wav"));
    assert_eq!(Choice::Any(Vec::new()).pick(&mut Last), None);
    assert_eq!(good("{ soundset: a|b|c }").files(), ["a", "b", "c"]);
}

#[test]
fn a_set_without_an_end_is_a_fault() {
    let (_, _, faults) = read_sound("{ soundmain: [ a.wav, b.wav");
    assert_eq!(faults.len(), 2, "{faults:?}");
}

#[test]
fn the_inside_variant_goes_up_to_its_end_and_the_definition_goes_on_after_it() {
    let sound =
        good("{ soundmain: out.wav inside: { soundmain: \"Cab Engine.wav\" soundend: Stop.WAV } range: 50 }");
    assert_eq!(sound.range, Some(50.0));
    let inside = sound.inside.unwrap();
    // quoted names keep their case and spaces
    assert_eq!(
        (inside.main, inside.end),
        (one("Cab Engine.wav"), one("stop.wav"))
    );
    assert_eq!((inside.range, inside.placement), (None, None));
}

#[test]
fn a_block_inside_of_the_variant_doesnt_end_it() {
    let (sound, next, _) = read_sound("{ soundmain: a inside: { a: { b: c } soundmain: e } range: 3 } next:");
    assert_eq!(sound.inside.unwrap().main, one("e"));
    assert_eq!((sound.range, next.as_str()), (Some(3.0), "next:"));
}

#[test]
fn anything_else_than_a_block_in_place_of_the_variant_gives_nothing() {
    let (sound, _, faults) = read_sound("{ soundmain: a inside: engine_cab.wav range: 50 }");
    assert_eq!((sound.inside, sound.range, faults.len()), (None, Some(50.0), 1));
}

#[test]
fn a_variant_cut_off_by_the_end_of_the_text_is_closed() {
    let (sound, _, faults) = read_sound("{ soundmain: a inside: { soundmain: engine_cab.wav");
    assert_eq!(sound.inside.unwrap().main, one("engine_cab.wav"));
    // both the blocks have the same fault in the same line
    assert_eq!(faults.len(), 1);
}

#[test]
fn a_variant_has_to_be_of_the_kind_of_its_sound() {
    for (text, count) in [
        ("{ soundmain: a inside: { sound0: b } }", 1),
        ("{ soundmain: a inside: { range: 3 } }", 1),
        (
            "{ soundmain: a inside: { soundmain: b } inside: { soundmain: c } }",
            1,
        ),
        (
            "{ soundmain: a inside: { soundmain: b inside: { x: { } soundmain: c } } }",
            1,
        ),
    ] {
        let (sound, _, faults) = read_sound(text);
        assert_eq!(faults.len(), count, "{text} {faults:?}");
        assert_eq!(sound.inside.is_some(), text.contains("soundmain: b"), "{text}");
    }
}

#[test]
fn variants_nested_without_an_end_do_no_harm() {
    let (sound, ..) = read_sound(&format!("{{ {}", "inside: { ".repeat(200_000)));
    assert!(sound.inside.is_none());
    read_sound(&format!("{{ soundmain: {}", "[ ".repeat(200_000)));
}

proptest! {
    #[test]
    fn garbage_does_no_harm(text in "([a-z{}\\[\\]:,0-9 .-]|sound|soundmain: |inside: |pitch1|range: |soundproofing: |nan|1e99){0,60}") {
        read_over(&text, WHOLE, SoundDef::default());
        read_sound(&text);
    }
}
