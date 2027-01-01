// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_cab_definitions.cpp, tests/unit/test_gauge_scale.cpp, tests/unit/test_gauge_duplicates.cpp, tests/unit/test_gauge_load_characterisation.cpp
#![allow(clippy::float_cmp)] // the numbers are those of the text

use proptest::prelude::*;
use rsz_text::{Diagnostics, MemoryFiles, NoFiles};

use super::*;
use crate::mmd::{Vehicle, read_mmd};
use crate::sound::{Choice, SoundDef};

fn near(value: f32, expected: f32) -> bool {
    (value - expected).abs() <= 1e-5 * (1.0 + expected.abs())
}

// the cabs a vehicle has

fn cabs(middle: bool, front: bool, rear: bool) -> Cabs {
    let cab = |has: bool| has.then(CabDef::default);
    Cabs {
        middle: cab(middle),
        front: cab(front),
        rear: cab(rear),
    }
}

/// The cabs of the first of the files, with its faults.
fn read_files(files: &[(&str, &str)], fiz: &FizDef) -> (Cabs, Vec<String>) {
    let mut memory = MemoryFiles::default();
    for (name, text) in files {
        memory.insert(name, text);
    }
    let diagnostics = Diagnostics::default();
    let type_name = files[0].0.strip_suffix(".mmd").unwrap();
    let vehicle = Vehicle {
        name: "v",
        type_name,
        skin: "none",
        fiz,
    };
    let mmd = read_mmd(&memory, "", &vehicle, None, &diagnostics).unwrap();
    (
        mmd.cabs,
        diagnostics
            .list()
            .into_iter()
            .map(|fault| fault.message)
            .collect(),
    )
}

fn read_cabs(text: &str) -> (Cabs, Vec<String>) {
    let text = format!("models: m.t3d animations: 1 -1 endmodels internaldata: {text}");
    read_files(&[("test.mmd", &text)], &FizDef::default())
}

/// The front cab of these controls, without faults.
fn front(text: &str) -> CabDef {
    let (cabs, faults) = read_cabs(&format!("cab1definition: -1 0 0 1 2 3 {text}"));
    assert!(faults.is_empty(), "{text}: {faults:?}");
    cabs.front.unwrap()
}

#[test]
fn the_numbers_of_the_physics_name_the_cabs() {
    assert_eq!(
        [1, 0, -1].map(|number| CabPlace::from_number(number).index()),
        [1, 0, 2]
    );
    for number in [-1, 0, 1] {
        assert_eq!(CabPlace::from_number(number).number(), number);
    }
    let one = cabs(false, true, false);
    assert!(one.get(CabPlace::Front).is_some());
    assert!(one.get(CabPlace::Rear).is_none() && one.get(CabPlace::Middle).is_none());
}

#[test]
fn cabs_are_found_in_the_file_and_in_its_includes() {
    let has = |files: &[(&str, &str)]| {
        let (cabs, _) = read_files(files, &FizDef::default());
        [CabPlace::Front, CabPlace::Middle, CabPlace::Rear].map(|place| cabs.get(place).is_some())
    };
    let single = "internaldata:\nsounds: none\ncab1definition:\ncab1model: cab.t3d\ncomponents:\nend\n";
    assert_eq!(has(&[("single.mmd", single)]), [true, false, false]);
    let both = "cab1definition:\ncab1model: a.t3d\ncab2definition:\ncab2model: b.t3d\ncab0definition:\ncab0model: none\n";
    assert_eq!(has(&[("double.mmd", both)]), [true, true, true]);
    assert_eq!(has(&[("nocab.mmd", "internaldata:\nsounds: none\n")]), [false; 3]);
    let included = [
        ("included.mmd", "include cab.inc end\n"),
        ("cab.inc", "cab2definition:\ncab2model: b.t3d\n"),
    ];
    assert_eq!(has(&included), [false, false, true]);
}

#[test]
fn a_change_of_the_cab_goes_to_the_next_one_there_is() {
    use CabPlace::{Front, Middle, Rear};
    let steps = |cabs: &Cabs, wanted: &[(CabPlace, i32, i32)]| {
        for (from, direction, step) in wanted {
            assert_eq!(cabs.change_step(*from, *direction), *step, "{from:?} {direction}");
        }
    };
    let all = cabs(true, true, true);
    steps(
        &all,
        &[
            (Front, -1, -1),
            (Middle, -1, -1),
            (Rear, 1, 1),
            (Middle, 1, 1),
            (Rear, -1, -1),
            (Front, 1, 1),
        ],
    );
    let one = cabs(false, true, false);
    steps(
        &one,
        &[
            (Front, -1, 0),
            (Front, 1, 1),
            (Rear, 1, 2),
            (Middle, 1, 1),
            (Middle, -1, 0),
        ],
    );
    steps(&cabs(false, true, true), &[(Front, -1, -2), (Rear, 1, 2)]);
    steps(
        &cabs(false, false, false),
        &[(Front, -1, 0), (Middle, 1, 0), (Rear, -1, -1)],
    );
}

#[test]
fn another_cab_stands_in_for_one_the_vehicle_hasnt() {
    use CabPlace::{Front, Middle, Rear};
    for place in CabPlace::ALL {
        assert_eq!(cabs(true, true, true).fallback(place), Some(place));
    }
    let one = cabs(false, true, false);
    assert_eq!(
        (one.fallback(Rear), one.fallback(Middle)),
        (Some(Front), Some(Front))
    );
    assert_eq!(cabs(false, true, true).fallback(Middle), Some(Front));
    assert_eq!(cabs(false, false, true).fallback(Front), Some(Rear));
    assert_eq!(cabs(true, false, false).fallback(Front), Some(Middle));
    assert_eq!(cabs(false, false, false).fallback(Front), None);
}

// what is in a cab

#[test]
fn a_cab_has_its_room_and_the_places_of_the_driver() {
    let cab = front("driver1angle: 90 -45 driver1pos: 1 2 3 driver1sitpos: 4 5 6 cab1model: Cab\\Desk.t3d");
    assert_eq!(cab.room, [[-1.0, 0.0, 0.0], [1.0, 2.0, 3.0]]);
    let [pitch, yaw] = cab.view_angle.unwrap();
    assert!(near(pitch, -45_f32.to_radians()) && near(yaw, 90_f32.to_radians()));
    assert_eq!(
        (cab.standing, cab.sitting),
        (Some([1.0, 2.0, 3.0]), Some([4.0, 5.0, 6.0]))
    );
    assert_eq!(cab.model, CabModel::File("cab/desk.t3d".to_owned()));

    let cab = front("driver1pos: 1 2 3 cab1model: none");
    assert_eq!(cab.sitting, Some([1.0, 2.0, 3.0]));
    assert_eq!(cab.model, CabModel::Vehicle);

    let (cabs, _) = read_cabs("cab1definition: cablight: 1 2 3 4 5 6 7 8 9 -1 0 0 1 2 3 driver2pos: 1 2 3");
    let cab = cabs.front.unwrap();
    assert_eq!((cab.room[0], cab.standing), ([-1.0, 0.0, 0.0], None));
}

#[test]
fn the_places_of_the_driver_go_in_any_order() {
    let [angle, position, sitting] = [
        "driver1angle: 90 -45",
        "driver1pos: 1.5 -2 3.25",
        "driver1sitpos: 1 2.5 -3",
    ];
    for [one, two, three] in [
        [angle, position, sitting],
        [angle, sitting, position],
        [position, angle, sitting],
        [position, sitting, angle],
        [sitting, angle, position],
        [sitting, position, angle],
    ] {
        let cab = front(&format!("{one} {two} {three} cab1model: cab.t3d"));
        let [pitch, yaw] = cab.view_angle.unwrap();
        assert!(near(pitch, -45_f32.to_radians()) && near(yaw, 90_f32.to_radians()));
        assert_eq!(cab.standing, Some([1.5, -2.0, 3.25]));
        assert_eq!(cab.sitting, Some([1.0, 2.5, -3.0]));
        assert_eq!(cab.model, CabModel::File("cab.t3d".to_owned()));
    }
    // the sitting one alone leaves the other as it is
    let cab = front(&format!("{sitting} cab1model: cab.t3d"));
    assert_eq!((cab.standing, cab.sitting), (None, Some([1.0, 2.5, -3.0])));
    // and at the end of the file
    let cab = front(&format!("{angle} {position}"));
    assert!(cab.view_angle.is_some() && cab.sitting == cab.standing && cab.standing.is_some());
}

#[test]
fn the_controls_of_a_later_cab_belong_to_the_earlier_one_too() {
    let text =
        "cab1definition: 0 0 0 0 0 0 mainctrl: a rot 1 0 0 cab2definition: 0 0 0 0 0 0 scndctrl: b rot 1 0 0";
    let (cabs, faults) = read_cabs(text);
    assert!(faults.is_empty(), "{faults:?}");
    let places = |cab: Option<CabDef>| {
        cab.unwrap()
            .controls
            .iter()
            .map(|control| control.cab)
            .collect::<Vec<_>>()
    };
    assert_eq!(places(cabs.front), [CabPlace::Front, CabPlace::Rear]);
    assert_eq!(places(cabs.rear), [CabPlace::Rear]);
}

#[test]
fn unknown_words_are_told_once_for_a_run() {
    let (cabs, faults) =
        read_cabs("cab1definition: 0 0 0 0 0 0 nonsense: 1 2 3 mainctrl: a rot 1 0 0 other: 4");
    assert_eq!(faults.len(), 2, "{faults:?}");
    assert_eq!(cabs.front.unwrap().controls.len(), 1);
}

#[test]
fn figures_of_the_drive_and_pressures_of_the_unit_have_their_places() {
    let cab = front("eimscreen: 1 2 a rot 1 0 0 brakes: 2 1 b rot 1 0 0 brakes: 0 9 c rot 1 0 0");
    let shows: Vec<_> = cab.controls.iter().map(|control| control.shows).collect();
    let pressure = |vehicle, place| Shows::UnitPressure { vehicle, place };
    assert_eq!(
        shows,
        [Shows::Drive { row: 1, column: 2 }, pressure(1, 1), pressure(0, 3)]
    );
    // the scale of a pressure is for a tenth of the units of the simulation
    let scales: Vec<_> = cab.controls.iter().map(|control| control.gauge.scale).collect();
    assert_eq!(scales, [1.0, 0.1, 0.1]);

    let (cabs, faults) =
        read_cabs("cab1definition: 0 0 0 0 0 0 eimscreen: 1 10 a rot 1 0 0 mainctrl: a rot 1 0 0");
    assert_eq!((faults.len(), cabs.front.unwrap().controls.len()), (1, 1));
}

#[test]
fn a_new_model_of_the_cab_forgets_the_controls_before_it() {
    let (cabs, faults) =
        read_cabs("cab1definition: 0 0 0 0 0 0 mainctrl: a rot 1 0 0 cab1model: c.t3d scndctrl: b rot 1 0 0");
    let cab = cabs.front.unwrap();
    assert_eq!((faults.len(), cab.controls.len()), (1, 1));
    assert!(cab.control(Control::MainCtrl).is_empty());
}

#[test]
fn a_clock_a_receiver_and_the_screens_are_kept() {
    let cab =
        front("clock: analog fmradio: wooden fmradiospeaker: sp pyscreenupdatetime: 250 pyscreen: scr tacho");
    assert!(cab.has_clock);
    assert_eq!(
        (cab.fm_radio, cab.fm_radio_speaker.as_deref()),
        (Some(FmRadio::Wooden), Some("sp"))
    );
    assert_eq!((cab.screen_interval, cab.screens.len()), (Some(250), 1));
    assert!(
        cab.screens[0].screen.script.starts_with("tacho"),
        "{:?}",
        cab.screens[0]
    );
}

// a control

/// A gauge of a definition, the word after it, and how many faults there were.
fn gauge_by(text: &str, multiplier: f32) -> (Gauge, String, usize) {
    let diagnostics = Diagnostics::default();
    let mut reader = Reader::from_text(&NoFiles, "", "test.mmd", text, &diagnostics);
    let gauge = Gauge::read(&mut reader, multiplier);
    let next = reader
        .token()
        .map(|token| token.text.to_owned())
        .unwrap_or_default();
    drop(reader);
    (gauge, next, diagnostics.len())
}

fn gauge(text: &str) -> Gauge {
    let (gauge, next, faults) = gauge_by(&format!("{text} next"), 1.0);
    assert_eq!((next.as_str(), faults), ("next", 0), "{text}");
    gauge
}

fn main_of(sound: Option<&SoundDef>) -> String {
    match sound.and_then(|sound| sound.main.as_ref()) {
        Some(Choice::One(name)) => name.clone(),
        other => format!("{other:?}"),
    }
}

#[test]
fn a_control_in_a_line() {
    let lever = gauge("Lever ROT 0.5 0.1 2");
    assert_eq!((lever.submodel.as_str(), lever.motion), ("lever", Motion::Rotate));
    assert_eq!(
        (lever.scale, lever.offset, lever.friction, lever.end),
        (0.5, 0.1, 2.0, None)
    );
    let lever = gauge("lever movvar 0.5 0.1 0.2 3 -0.75");
    assert_eq!((lever.motion, lever.end), (Motion::Move, Some((3.0, -0.75))));
    assert_eq!(gauge("arm wip 0.125 0 0").motion, Motion::Wiper);
    assert_eq!(gauge("digits dgt 1000 7 0").motion, Motion::Digits);

    let (lever, _, faults) = gauge_by("lever odd 1 0 0 next", 1.0);
    assert_eq!((lever.motion, faults), (Motion::None, 1));
    let (lever, ..) = gauge_by("lever rotvar 0.5 0.1 0 4 0.75", 0.1);
    assert!(near(lever.scale, 0.05) && near(lever.end.unwrap().1, 0.075) && lever.end.unwrap().0 == 4.0);
}

#[test]
fn a_control_in_a_block() {
    for (word, kind) in [
        ("toggle", ControlType::Toggle),
        ("push", ControlType::Push),
        ("impulse", ControlType::Push),
        ("return", ControlType::Push),
        ("delayed", ControlType::PushDelayed),
        ("pushtoggle", ControlType::PushToggle),
    ] {
        assert_eq!(
            gauge(&format!("{{ lever movvar 0.5 0.1 0 4 0.75 type: {word}; }}")).control_type,
            Some(kind)
        );
    }
    assert_eq!(gauge("{ lever rot 0.5 0.1 0 }").control_type, None);
    assert_eq!(
        gauge("{ lever rot 0.5 0.1 0 drag: yes drag: no }").drag,
        Drag::None
    );
    assert_eq!(gauge("{ lever rot 0.5 0.1 0 drag: left }").drag, Drag::Left);
    let (lever, _, faults) = gauge_by("{ lever rot 0.5 0.1 0 type: whatever drag: sideways }", 1.0);
    assert_eq!(
        (lever.control_type, lever.drag, faults),
        (Some(ControlType::Toggle), Drag::None, 2)
    );
    // the case of the name is kept in a block
    assert_eq!(gauge("{ Lever rot 0.5 0.1 0 }").submodel, "Lever");
    let (_, _, faults) = gauge_by("{ lever rot 0.5 0.1 0", 1.0);
    assert_eq!(faults, 1);
}

#[test]
fn a_control_has_sounds_for_changes_and_for_values() {
    let lever = gauge(
        "{ lever rot 0.5 0.1 0 soundinc: up.ogg sounddec: down.ogg soundon: on.ogg soundoff: off.ogg
           sound1: first.ogg sound1: second.ogg sound05x: five.ogg sound-1: under.ogg }",
    );
    let changes = [
        &lever.sound_increase,
        &lever.sound_decrease,
        &lever.sound_on,
        &lever.sound_off,
    ];
    assert_eq!(
        changes.map(|sound| main_of(sound.as_ref())),
        ["up.ogg", "down.ogg", "on.ogg", "off.ogg"]
    );
    let values: Vec<_> = lever
        .sound_values
        .iter()
        .map(|(value, sound)| (*value, main_of(Some(sound))))
        .collect();
    assert_eq!(
        values,
        [
            (-1, "under.ogg".into()),
            (1, "first.ogg".into()),
            (5, "five.ogg".into())
        ]
    );
    let up = lever.sound_increase.unwrap();
    assert_eq!(
        (up.placement, up.range),
        (Some(crate::sound::Placement::Internal), Some(7.5))
    );
}

#[test]
fn the_soundproofing_of_a_control_is_for_the_sounds_without_their_own() {
    let lever = gauge(
        "{ lever rot 0.5 0.1 0 soundproofing: [0.1 0.2 0.3 0.4 0.5 0.6] soundinc: up.ogg
           sound3: { soundmain: three.ogg soundproofing: [1 1 1 1 1 0.25] } }",
    );
    assert_eq!(
        lever.sound_increase.unwrap().soundproofing,
        Some([0.1, 0.2, 0.3, 0.4, 0.5, 0.6])
    );
    assert_eq!(
        lever.sound_values[&3].soundproofing,
        Some([1.0, 1.0, 1.0, 1.0, 1.0, 0.5])
    );
}

#[test]
fn only_these_words_mark_a_duplicate() {
    let is_duplicate = |word: &str| gauge(&format!("{{ low mov 2 0 0 duplicate: {word} }}")).is_duplicate;
    assert_eq!(["yes", "true", "1"].map(is_duplicate), [true; 3]);
    assert_eq!(["no", "false", "0"].map(is_duplicate), [false; 3]);
}

#[test]
fn a_duplicate_is_added_and_anything_else_takes_the_place() {
    let submodels = |text: &str| {
        let cab = front(text);
        cab.control(Control::MainCtrl)
            .iter()
            .map(|gauge| gauge.submodel.clone())
            .collect::<Vec<_>>()
    };
    let copy = "mainctrl: { b rot 1 0 0 duplicate: yes }";
    assert_eq!(submodels(&format!("mainctrl: a rot 1 0 0 {copy}")), ["a", "b"]);
    assert_eq!(
        submodels(&format!("mainctrl: a rot 1 0 0 {copy} mainctrl: c rot 1 0 0")),
        ["c"]
    );
    assert_eq!(submodels(copy), ["b"]);
}

// the scale of a control

fn table(text: &str) -> (Vec<(f32, f32)>, usize) {
    let (gauge, _, faults) = gauge_by(&format!("{{ lever rot 1 0 0 scaletable: {text} }}"), 1.0);
    (gauge.scale_table, faults)
}

#[test]
fn a_table_is_read_with_or_without_commas_the_brackets_touching_the_numbers_or_not() {
    for text in [
        "[ 0 0, 1 0.5, 2 0.6 ]",
        "[0 0 1 0.5 2 0.6]",
        "[ 0 0,1 0.5,2 0.6]",
        "[ 2 0.6, 0 0, 1 0.5 ]",
    ] {
        assert_eq!(
            table(text),
            (vec![(0.0, 0.0), (1.0, 0.5), (2.0, 0.6)], 0),
            "{text}"
        );
    }
}

#[test]
fn a_table_leaves_the_rest_of_the_block_to_be_read() {
    let lever = gauge("{ lever rot 1 0 0 scaletable: [ 0 0, 1 0.5 ] soundinc: x.wav }");
    assert_eq!(
        (
            lever.scale_table.len(),
            main_of(lever.sound_increase.as_ref()).as_str()
        ),
        (2, "x.wav")
    );
}

#[test]
fn a_table_without_its_bracket_stops_at_the_end_of_the_block() {
    let (lever, next, faults) = gauge_by("{ lever rot 1 0 0 scaletable: [ 0 0, 1 0.5 } next", 1.0);
    assert_eq!((lever.scale_table.len(), next.as_str(), faults), (2, "next", 1));
}

#[test]
fn a_table_with_half_a_pair_or_a_word_is_malformed() {
    assert_eq!(table("[ 0 0, 1 ]").1, 1);
    assert_eq!(table("[ 0 0, 1 x ]"), (Vec::new(), 1));
    assert_eq!(table("[ 1 1 ]"), (Vec::new(), 1));
}

#[test]
fn a_gauge_shows_what_its_table_gives() {
    let lever = Gauge {
        scale_table: table("[ 0 0, 1 -0.05, 2 -0.07, 4 -0.08 ]").0,
        ..Gauge::default()
    };
    for (value, shown) in [
        (0.0, 0.0),
        (1.0, -0.05),
        (0.5, -0.025),
        (3.0, -0.075),
        (4.0, -0.08),
        (-1.0, 0.0),
        (9.0, -0.08),
    ] {
        assert!(near(lever.shown(value), shown), "{value} {}", lever.shown(value));
    }
}

#[test]
fn two_points_of_the_same_value_make_a_step() {
    let lever = Gauge {
        scale_table: table("[ 0 0, 1 0.1, 1 0.5, 2 0.6 ]").0,
        ..Gauge::default()
    };
    for (value, shown) in [(0.99, 0.099), (1.0, 0.5), (1.5, 0.55)] {
        assert!(near(lever.shown(value), shown), "{value} {}", lever.shown(value));
    }
}

#[test]
fn a_gauge_without_a_table_shows_by_its_scale() {
    assert!(near(gauge("a rot 0.5 0.1 0").shown(3.0), 1.6));
    let lever = gauge("a rotvar 0.5 0.1 0 4 0.75");
    assert!(near(lever.shown(0.0), 0.1) && near(lever.shown(4.0), 3.1) && near(lever.shown(2.0), 1.35));
    // past the end the scale stays
    assert!(near(lever.shown(8.0), 6.1));
}

// a lamp

#[test]
fn a_lamp_has_a_submodel_and_sounds() {
    let read = |text: &str| {
        let diagnostics = Diagnostics::default();
        let button = Button::read(&mut Reader::from_text(
            &NoFiles,
            "",
            "test.mmd",
            text,
            &diagnostics,
        ));
        (button, diagnostics.len())
    };
    assert_eq!(
        read("Lamp"),
        (
            Button {
                submodel: "lamp".to_owned(),
                ..Button::default()
            },
            0
        )
    );
    let (lamp, faults) = read("{ lamp soundinc: on.wav sounddec: off.wav }");
    assert_eq!(
        (
            main_of(lamp.sound_on.as_ref()).as_str(),
            main_of(lamp.sound_off.as_ref()).as_str()
        ),
        ("on.wav", "off.wav")
    );
    assert_eq!(faults, 0);
}

proptest! {
    #[test]
    fn garbage_does_no_harm(
        words in prop::collection::vec(
            prop_oneof![
                "[a-z0-9{}:.-]{0,8}",
                prop::sample::select(vec![
                    "cab1definition:", "cab0definition:", "cab1model:", "mainctrl:", "brakes:", "eimscreen:", "pyscreen:", "luascreen:",
                    "{", "}", "[", "]", "rot", "rotvar", "scaletable:", "soundinc:", "sound1:", "0", "1", "-1", "nan", "1e40", "clock:",
                ]).prop_map(str::to_owned),
            ],
            0..60,
        )
    ) {
        read_cabs(&format!("cab1definition: {}", words.join(" ")));
    }
}

#[test]
fn the_eyes_of_the_driver_stay_in_the_room() {
    let mut cab = CabDef {
        room: [[-1.67, 1.5, 5.45], [1.67, 1.5, 6.4]],
        sitting: Some([-0.83, 3.0, 4.78]),
        ..CabDef::default()
    };
    // as the ET41 has it: 67 cm behind the back wall
    assert_eq!(cab.eyes(), Some([-0.83, 3.0, 5.45]));
    cab.sitting = Some([2.0, 9.0, 6.0]);
    assert_eq!(cab.eyes(), Some([1.67, 3.3, 6.0]));
    cab.sitting = None;
    assert_eq!(cab.eyes(), None);
    cab.standing = Some([0.0, 3.0, 6.0]);
    assert_eq!(cab.eyes(), Some([0.0, 3.0, 6.0]));
    // reversed: the second corner counts
    cab.room = [[1.0, 1.5, 11.0], [-1.0, 1.5, 10.0]];
    assert_eq!(cab.eyes(), Some([-1.0, 3.0, 10.0]));
    // no room is given
    cab.room = [[0.0; 3]; 2];
    assert_eq!(cab.eyes(), Some([0.0, 3.0, 6.0]));
}
