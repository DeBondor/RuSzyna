// SPDX-License-Identifier: MPL-2.0
#![allow(clippy::float_cmp)] // the numbers are those of the text

use proptest::prelude::*;
use rsz_text::MemoryFiles;

use super::*;
use crate::fiz::{Category, EngineKind};
use crate::sound::{Choice, Placement, SoundDef};

/// An engine of round figures: 20 m long, 3 m wide, 4 m high, with 1000 kW and up to 99 km/h.
fn engine() -> FizDef {
    let mut fiz = FizDef::default();
    fiz.body.category = Category::Train;
    (fiz.body.length, fiz.body.width, fiz.body.height) = (20.0, 3.0, 4.0);
    (fiz.body.power, fiz.body.max_speed) = (1000.0, 99.0);
    fiz.engine.max_revolutions = 100.0;
    fiz
}

fn read_with(fiz: &FizDef, text: &str) -> (Mmd, Vec<String>) {
    let mut files = MemoryFiles::default();
    files.insert("dynamic/fox/fox.mmd", text);
    let vehicle = Vehicle {
        name: "engine 1",
        type_name: "fox",
        skin: "Red",
        fiz,
    };
    let diagnostics = Diagnostics::default();
    let mmd = read_mmd(&files, "dynamic/fox/", &vehicle, None, &diagnostics).unwrap();
    (
        mmd,
        diagnostics
            .list()
            .into_iter()
            .map(|fault| fault.message)
            .collect(),
    )
}

/// The vehicle of a text without faults.
fn good(fiz: &FizDef, text: &str) -> Mmd {
    let (mmd, faults) = read_with(fiz, text);
    assert!(faults.is_empty(), "{text}: {faults:?}");
    mmd
}

fn models(fiz: &FizDef, text: &str) -> Models {
    good(
        fiz,
        &format!("models: fox.t3d animations: 4 2 0 0 2 2 0 2 2 2 {text} endmodels"),
    )
    .models
}

/// Everything with something which moves, so that this isn't told as a fault.
const MODELS: &str = "models: fox.t3d animations: 4 -1 endmodels";

fn sounds(fiz: &FizDef, text: &str) -> Sounds {
    good(fiz, &format!("{MODELS} {text}")).sounds
}

fn close(value: f32, expected: f64) -> bool {
    (f64::from(value) - expected).abs() < 1e-6 * (1.0 + expected.abs())
}

#[test]
fn the_names_of_the_vehicle_go_into_the_file() {
    let mmd = good(
        &engine(),
        "models: (p2)_(p3).t3d animations: 4 -1 brakemode: (p1) endmodels",
    );
    assert_eq!(
        (mmd.models.main.as_str(), mmd.models.brake_mode.as_deref()),
        ("fox_red.t3d", Some("engine 1"))
    );
    assert_eq!(mmd.folder, "dynamic/fox/");
}

#[test]
fn faults_have_the_whole_name_of_the_file_and_the_line() {
    let mut files = MemoryFiles::default();
    files.insert(
        "dynamic/fox/fox.mmd",
        "sounds:\ncompressor: a.wav b.wav c.wav 30\ninclude more.inc end\n\n",
    );
    files.insert("dynamic/fox/more.inc", "\nodd: 1");
    let vehicle = Vehicle {
        name: "a",
        type_name: "fox",
        skin: "none",
        fiz: &engine(),
    };
    let diagnostics = Diagnostics::default();
    read_mmd(&files, "dynamic/fox/", &vehicle, None, &diagnostics).unwrap();
    let faults: Vec<String> = diagnostics.list().iter().map(ToString::to_string).collect();
    assert_eq!(
        faults,
        [
            "dynamic/fox/more.inc:2: warning: `odd:` means nothing in `sounds:`; passed over (included from dynamic/fox/fox.mmd:3)",
            "dynamic/fox/fox.mmd:5: warning: expected `endsounds`, but the text ends here",
            "dynamic/fox/fox.mmd:5: error: the file has no `models:`",
        ]
    );
}

#[test]
fn a_name_goes_into_the_file_as_it_is() {
    let mut files = MemoryFiles::default();
    files.insert("fox.mmd", "models: (p3)(p1).t3d animations: 4 -1 endmodels");
    let vehicle = Vehicle {
        name: "",
        type_name: "fox",
        skin: "a set\\red end",
        fiz: &engine(),
    };
    let mmd = read_mmd(&files, "", &vehicle, None, &Diagnostics::default()).unwrap();
    assert_eq!(mmd.models.main, "a set/red endnone.t3d");
}

#[test]
fn a_file_which_isnt_there_is_an_error() {
    let vehicle = Vehicle {
        name: "a",
        type_name: "b",
        skin: "none",
        fiz: &FizDef::default(),
    };
    assert!(
        read_mmd(
            &MemoryFiles::default(),
            "",
            &vehicle,
            None,
            &Diagnostics::default()
        )
        .is_err()
    );
}

#[test]
fn a_vehicle_without_models_or_with_nothing_which_moves_is_told() {
    assert_eq!(read_with(&engine(), "sounds: endsounds").1.len(), 1);
    assert_eq!(read_with(&engine(), "models: a.t3d endmodels").1.len(), 1);
    let (_, faults) = read_with(
        &engine(),
        "nonsense 1 2 models: a.t3d animations: 1 -1 odd 4 endmodels more",
    );
    assert_eq!(faults.len(), 3, "{faults:?}");
}

#[test]
fn the_models_and_the_parts_which_move() {
    let models = models(
        &engine(),
        "lowpolyinterior: \\Inside.t3d coupleradapter: ad.t3d 0.5 1.06 loadmode: lm
         attachments: { a.t3d [ b.t3d c.t3d ] } loads: { coal: coal_heap.t3d other coal: second.t3d }
         animwheelprefix: Axle animdoorprefix: Door animstepprefix: Step animmirrorprefix: Mirror animwiperprefix: Wiper",
    );
    let counts = &models.animations;
    assert_eq!(
        (
            counts.wheels,
            counts.doors,
            counts.bogies,
            counts.pantographs,
            counts.wipers
        ),
        (4, 2, 2, 2, 2)
    );
    assert_eq!(models.interior.as_deref(), Some("inside.t3d"));
    let adapter = models.coupler_adapter.as_ref().unwrap();
    assert_eq!(
        (adapter.model.as_str(), adapter.length, adapter.height),
        ("ad.t3d", 0.5, 1.06)
    );
    assert_eq!(
        models
            .attachments
            .iter()
            .flat_map(Choice::names)
            .collect::<Vec<_>>(),
        ["a.t3d", "b.t3d", "c.t3d"]
    );
    let prefixes = [&models.wheels, &models.doors, &models.door_steps, &models.mirrors]
        .map(|name| name.as_deref().unwrap());
    assert_eq!(prefixes, ["Axle", "Door", "Step", "Mirror"]);
    assert_eq!(models.wipers[1].blade.as_deref(), Some("Wiper2_p3"));

    let names = |load: &str| {
        let choices = models.load_models("fox", load);
        choices
            .iter()
            .flat_map(Choice::names)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(names("coal"), ["coal_heap.t3d", "fox_coal", "coal"]);
    assert_eq!(names(""), ["fox_none", "none"]);
}

#[test]
fn a_model_with_a_hash_has_many_skins() {
    let mmd = good(&engine(), "models: \\sub\\fox.t3d# animations: 4 -1 endmodels");
    assert_eq!(
        (mmd.models.main.as_str(), mmd.models.many_skins),
        ("sub/fox.t3d", true)
    );
}

#[test]
fn a_list_of_wipers_names_their_parts() {
    let models = models(&engine(), "animwipers: a|b|c d||e");
    let parts = |wiper: &Wiper| {
        [&wiper.arm, &wiper.second_arm, &wiper.blade].map(|part| part.clone().unwrap_or_default())
    };
    assert_eq!(
        models.wipers.iter().map(parts).collect::<Vec<_>>(),
        [["a", "b", "c"], ["d", "", "e"]]
    );
}

#[test]
fn too_many_parts_are_too_many() {
    let (mmd, faults) = read_with(
        &engine(),
        "models: a.t3d animations: 2000000000 -1 animwheelprefix: w endmodels",
    );
    assert!(mmd.models.wheel_kinds.len() < 10_000);
    assert_eq!(faults.len(), 1);
}

#[test]
fn wheels_have_the_diameters_of_their_axles() {
    use WheelKind::{Driving, Leading, Trailing};
    let mut fiz = engine();
    (
        fiz.wheels.diameter,
        fiz.wheels.leading_diameter,
        fiz.wheels.trailing_diameter,
    ) = (1.0, 1.0, 1.0);
    let mut kinds = |arrangement: &str| {
        fiz.wheels.axle_arrangement = arrangement.to_owned();
        models(&fiz, "animwheelprefix: w").wheel_kinds
    };
    // all are the same as long as the diameters are
    assert_eq!(kinds("1C1"), [Driving; 4]);
    fiz.wheels.leading_diameter = fiz.wheels.diameter * 0.5;
    let mut kinds = |arrangement: &str| {
        fiz.wheels.axle_arrangement = arrangement.to_owned();
        models(&fiz, "animwheelprefix: w").wheel_kinds
    };
    // the first letter is left out, as in the original
    assert_eq!(kinds("01B1"), [Leading, Driving, Driving, Trailing]);
    assert_eq!(kinds("1B1"), [Driving, Driving, Trailing, Driving]);
}

#[test]
fn pantographs_are_turned_the_right_way_round() {
    let models = models(
        &engine(),
        "animpantrd1prefix: d1 animpantrg2prefix: g2 animpantslprefix: sl pantfactors: -3.5 3.5 0.6 0.2",
    );
    let pantographs = &models.pantographs;
    assert_eq!(
        (
            pantographs.lower_arms[0].as_deref(),
            pantographs.upper_arms[1].as_deref()
        ),
        (Some("d1"), Some("g2"))
    );
    let factors = pantographs.factors.as_ref().unwrap();
    assert_eq!((factors.places, factors.shoe_heights), ([3.5, -3.5], [0.2, 0.2]));

    let (mmd, faults) = read_with(
        &engine(),
        "models: a.t3d animations: 0 0 0 0 0 1 -1 animpantclipprefix: p endmodels",
    );
    assert_eq!((mmd.models.pantographs.clips, faults.len()), (None, 1));
}

#[test]
fn a_pendulum_and_a_lever_have_their_figures() {
    let models = models(
        &engine(),
        "animpendulumprefix: P pendulumamplitude: 2.5 animslottedlever: Lever 2 0.5 0.1 0.2 90 pistonfactors: 1 2 3",
    );
    assert_eq!(
        (models.pendulums.as_deref(), models.pendulum_amplitude),
        (Some("p"), 2.5)
    );
    let lever = &models.slotted_levers[0];
    assert_eq!(
        (lever.name.as_str(), lever.axle, lever.pin),
        ("Lever", 1, [0.1, 0.2])
    );
    assert!(lever.crank[0].abs() < 1e-9 && (lever.crank[1] - 0.5).abs() < 1e-9);
    assert!(models.steam_pistons);
}

#[test]
fn a_steam_locomotive_has_rods_a_fire_and_sounds() {
    let text = "animpistonprefix: Tlok animconrodprefix: korbowod animreturnprefix: mimosrod animexplinkprefix: jarzmo \
                animcouplingrodprefix: wiazar steamfire: Ogien";
    let models = models(&engine(), text);
    let rods = &models.steam_rods;
    let names = [
        &rods.pistons,
        &rods.connecting,
        &rods.eccentric,
        &rods.links,
        &rods.coupling,
        &models.fire,
    ];
    assert_eq!(
        names.map(|name| name.as_deref().expect("it is named").to_lowercase()),
        ["tlok", "korbowod", "mimosrod", "jarzmo", "wiazar", "ogien"]
    );
    let sounds = sounds(
        &engine(),
        "sounds: steambeat: beat.wav 200 0.5 0.1 steamblast: blast.wav 200 0.5 0.1 steamsafetyvalves: valves.wav 200 0.5 0.1 steamblower: blower.wav 200 0.5 0.1 \
         steamcocks: cocks.wav 200 0.5 0.1 steaminjectors: injectors.wav 200 0.5 0.1 endsounds",
    );
    for slot in [
        SoundSlot::SteamBeat,
        SoundSlot::SteamBlast,
        SoundSlot::SteamSafetyValves,
        SoundSlot::SteamBlower,
        SoundSlot::SteamCocks,
        SoundSlot::SteamInjectors,
    ] {
        assert!(sounds.get(slot).is_some(), "{slot:?}");
    }
}

#[test]
fn locations_give_doors_mirrors_motors_and_bogies() {
    let mmd = good(
        &engine(),
        &format!(
            "{MODELS} locations: doors: -5 both 5 left end mirrors: -9 end tractionmotors: -6 6 end bogies: 7 end endlocations"
        ),
    );
    let places = &mmd.locations;
    let doors: Vec<_> = places.doors.iter().map(|door| (door.side, door.place)).collect();
    assert_eq!(
        doors,
        [
            (Side::Left, [1.5, 2.0, 5.0]),
            (Side::Right, [-1.5, 2.0, 5.0]),
            (Side::Left, [1.5, 2.0, -5.0])
        ]
    );
    assert_eq!(places.speakers, [[0.0, 3.0, 5.0], [0.0, 3.0, -5.0]]);
    assert_eq!(
        places
            .mirrors
            .iter()
            .map(|mirror| (mirror.side, mirror.is_front))
            .collect::<Vec<_>>(),
        [(Side::Left, true), (Side::Right, true)]
    );
    assert_eq!(
        (places.motors.as_slice(), places.bogies.as_slice()),
        ([6.0, -6.0].as_slice(), [-7.0].as_slice())
    );
}

#[test]
fn a_door_on_no_side_and_places_without_an_end_are_told() {
    let (mmd, faults) = read_with(
        &engine(),
        &format!("{MODELS} locations: doors: 5 up end bogies: 1 2"),
    );
    assert!(mmd.locations.doors.is_empty());
    assert_eq!(mmd.locations.bogies, [-1.0, -2.0]);
    assert_eq!(faults.len(), 3, "{faults:?}");
}

#[test]
fn a_sound_is_heard_at_each_place_of_its_device() {
    let text = "locations: doors: -5 both end tractionmotors: -6 6 end endlocations
        sounds: tractionmotor: { soundmain: m.wav offset: 1 2 3 } dooropen: o.wav compressor: a.wav b.wav c.wav 30 endsounds
        internaldata: bufferclamp: b.wav";
    let sounds = sounds(&engine(), text);
    let places = |slot| sounds.get(slot).unwrap().places.clone();
    assert_eq!(
        places(SoundSlot::TractionMotor),
        Places::At(vec![[1.0, 2.0, 6.0], [1.0, 2.0, -6.0]])
    );
    assert_eq!(
        places(SoundSlot::DoorOpen),
        Places::At(vec![[1.5, 2.0, 5.0], [-1.5, 2.0, 5.0]])
    );
    assert_eq!(places(SoundSlot::Compressor), Places::At(vec![[0.0, 2.0, 0.0]]));
    assert_eq!(
        places(SoundSlot::BufferClash),
        Places::At(vec![[0.0, 1.0, 10.0], [0.0, 1.0, -10.0]])
    );
    let compressor = &sounds.get(SoundSlot::Compressor).unwrap().sound;
    assert_eq!(
        (compressor.range, compressor.placement),
        (Some(30.0), Some(Placement::Engine))
    );
}

#[test]
fn a_motor_without_a_place_is_where_its_sound_says() {
    let sounds = sounds(
        &engine(),
        "sounds: tractionmotor: { soundmain: m.wav offset: 1 2 3 } endsounds",
    );
    assert_eq!(
        sounds.get(SoundSlot::TractionMotor).unwrap().places,
        Places::At(vec![[1.0, 2.0, 3.0]])
    );
}

#[test]
fn a_sound_with_nowhere_to_come_from_is_left_out() {
    let (mmd, faults) = read_with(
        &engine(),
        &format!("{MODELS} sounds: dooropen: a.wav pantographup: b.wav endsounds"),
    );
    assert!(
        mmd.sounds.get(SoundSlot::DoorOpen).is_none() && mmd.sounds.get(SoundSlot::PantographUp).is_none()
    );
    assert_eq!(faults.len(), 2, "{faults:?}");

    let text = "models: a.t3d animations: 0 0 0 0 0 2 -1 pantfactors: 3 -3 0.1 0.1 endmodels sounds: pantographup: b.wav endsounds";
    let mmd = good(&engine(), text);
    assert_eq!(
        mmd.sounds.get(SoundSlot::PantographUp).unwrap().places,
        Places::Pantographs(2)
    );
}

#[test]
fn volumes_and_pitches_are_taken_to_the_units_of_the_simulation() {
    let mut fiz = engine();
    fiz.engine.kind = EngineKind::ElectricSeriesMotor;
    fiz.series.fan_max_revolutions = 50.0;
    let text = "sounds: engine: e.wav 30 9000 0.1 2 0.2 ventilator: v.wav 30 5 0 10 0 outernoise: { soundmain: n.wav amplitudefactor: 50 }
        brake: b.wav 30 11 0.5 endsounds internaldata: slipperysound: s.wav 25 0";
    let sounds = sounds(&fiz, text);
    let sound = |slot| &sounds.get(slot).unwrap().sound;
    // by the highest revolutions a minute and thrice the power
    let engine = sound(SoundSlot::Engine);
    assert!(close(engine.amplitude.factor, 1.0) && close(engine.frequency.factor, 2.0));
    assert!(close(engine.amplitude.offset, 0.1));
    let fan = sound(SoundSlot::Ventilator);
    assert!(close(fan.amplitude.factor, 0.1) && close(fan.frequency.factor, 0.2));
    // by the top speed and one
    let noise = sound(SoundSlot::RunningNoise);
    assert!(
        close(noise.amplitude.factor, 0.5) && close(noise.frequency.factor, 0.01) && noise.chunk_range == 99
    );
    assert!(close(sound(SoundSlot::WheelSlip).amplitude.factor, 0.25));
    // an old way to write a threshold
    let squeal = &sound(SoundSlot::BrakeSqueal).amplitude;
    assert_eq!((squeal.factor, squeal.offset), (1.0, 0.0));

    fiz.engine.kind = EngineKind::DieselEngine;
    let sounds = self::sounds(&fiz, "sounds: engine: e.wav 30 9000 0.1 2 0.2 endsounds");
    assert_eq!(
        sounds.get(SoundSlot::Engine).unwrap().sound.amplitude.factor,
        9000.0
    );
}

#[test]
fn a_vehicle_without_power_has_no_engine_to_hear() {
    let mut fiz = engine();
    fiz.body.power = 0.0;
    let (mmd, faults) = read_with(
        &fiz,
        &format!("{MODELS} sounds: engine: e.wav 30 1 0 1 0 sand: a b c 30 endsounds"),
    );
    assert!(mmd.sounds.get(SoundSlot::Engine).is_none());
    assert_eq!(
        mmd.sounds.get(SoundSlot::Sand).unwrap().sound.main,
        Some(Choice::One("b".to_owned()))
    );
    assert_eq!(faults.len(), 1, "{faults:?}");
}

#[test]
fn rail_vehicles_have_some_sounds_without_asking() {
    let main = |sounds: &Sounds, slot| sounds.get(slot).and_then(|device| device.sound.main.clone());
    let own = sounds(&engine(), "internaldata: bufferclamp: mine.wav");
    assert_eq!(
        main(&own, SoundSlot::BufferClash),
        Some(Choice::One("mine.wav".to_owned()))
    );
    assert_eq!(
        main(&own, SoundSlot::Curve),
        Some(Choice::One("curve".to_owned()))
    );
    assert!(main(&own, SoundSlot::MotorParallel).is_some());
    let mut fiz = engine();
    fiz.body.power = 0.0;
    assert!(main(&sounds(&fiz, ""), SoundSlot::MotorParallel).is_none());
    fiz.body.category = Category::Road;
    assert!(sounds(&fiz, "").devices.is_empty());
}

#[test]
fn the_clatter_goes_from_the_front_wheel_on() {
    let clatter = sounds(
        &engine(),
        "sounds: wheel_clatter: 60 8 { sound0: a sound50: b } -8 c.wav end endsounds",
    )
    .wheel_clatter;
    assert_eq!(
        clatter.iter().map(|wheel| wheel.along).collect::<Vec<_>>(),
        [8.0, -8.0]
    );
    assert_eq!(
        (clatter[1].sound.chunks.len(), clatter[1].sound.range),
        (2, Some(60.0))
    );
    assert_eq!(clatter[0].sound.offset, Some([0.0, 0.0, 8.0]));
}

#[test]
fn announcements_share_their_soundproofing() {
    let text = "sounds: announcements: { chime: c.wav stop: { soundmain: s.wav soundproofing: 1 1 1 1 1 1 } soundproofing: 0 0.25 1 1 1 1 } endsounds";
    let announcements = sounds(&engine(), text).announcements;
    let of = |sound: &Option<SoundDef>| sound.as_ref().unwrap().soundproofing.unwrap();
    assert_eq!(
        (of(&announcements.chime)[1], of(&announcements.current)[1]),
        (0.5, 1.0)
    );
    assert!(announcements.next.is_none());
}

#[test]
fn the_figures_of_internaldata() {
    let internal = good(
        &engine(),
        &format!(
            "{MODELS} internaldata: cab1model: Cab.t3d cab2model: cab.t3d jointcabs: yes driver1pos: 1 2 3 driver1sitpos: 1 1 1
             driver2pos: 1 1 1.005 mechspring: 1 2 3 4 5 6 7 8 enginespring: 1 60 2 120 3 huntingspring: 1 2 3 4
             soundproofing: 0.25 -1 1 1 1 1  1 1 1 1 1 1  1 1 1 1 1 1  1 1 1 1 1 1  1 1 1 1 1 0
             cablight: 0 0 0 255 51 0 0 0 0"
        ),
    )
    .internal;
    assert!(internal.joint_cabs && internal.single_desk);
    assert_eq!(internal.cab_models.front.as_deref(), Some("cab.t3d"));
    assert_eq!(internal.drivers.front.seat(), Some([1.0; 3]));
    let shaking = &internal.shaking;
    assert_eq!(
        (shaking.stiffness, shaking.damping, shaking.jolt_limit),
        (1.0, 2.0, 6.0)
    );
    assert_eq!(
        (shaking.jolt_scale, shaking.angle_scale),
        ([3.0, 4.0, 5.0], [7.0, 0.0, 8.0])
    );
    assert_eq!(
        (
            shaking.engine.begin,
            shaking.engine.end,
            shaking.engine.end_factor
        ),
        (1.0, 2.0, 3.0)
    );
    assert_eq!((shaking.hunting.begin, shaking.hunting.end), (3.0, 4.0));
    let proofing = &internal.soundproofing;
    assert_eq!(
        (proofing.internal[0], proofing.internal[1], proofing.custom[5]),
        (0.5, Soundproofing::default().internal[1], 0.0)
    );
    assert_eq!(internal.interior_light, [1.0, 0.2, 0.0]);
}

#[test]
fn a_vehicle_without_a_spring_has_that_of_the_original() {
    // `ShakeSpring.Init( 125.0 )` in TDynamicObject::Init
    let shaking = good(&engine(), MODELS).internal.shaking;
    assert_eq!((shaking.stiffness, shaking.damping), (125.0, 0.002));
}

#[test]
fn a_vehicle_can_be_saved_and_read_back() {
    let mmd = good(
        &engine(),
        &format!(
            "{MODELS} sounds: curve: a.wav 30 endsounds internaldata: cab1definition: 0 0 0 1 1 1 mainctrl: a rot 1 0 0"
        ),
    );
    let text = serde_json::to_string(&mmd).unwrap();
    let back: Mmd = serde_json::from_str(&text).unwrap();
    assert_eq!(back, mmd);
}

proptest! {
    #[test]
    fn garbage_does_no_harm(
        words in prop::collection::vec(
            prop_oneof![
                "[a-z0-9{}:.\\[\\]-]{0,8}",
                prop::sample::select(vec![
                    "models:", "endmodels", "animations:", "animwheelprefix:", "animwipers:", "animdoor:", "pantfactors:", "loads:",
                    "attachments:", "sounds:", "endsounds", "engine:", "wheel_clatter:", "announcements:", "locations:", "doors:",
                    "both", "end", "endlocations", "internaldata:", "cab1definition:", "soundproofing:", "enginespring:", "{", "}",
                    "[", "]", "0", "1", "-1", "99999999999", "1e40", "nan", "include", "(p1)", "inside:", "soundmain:",
                ]).prop_map(str::to_owned),
            ],
            0..80,
        )
    ) {
        read_with(&engine(), &words.join(" "));
    }
}

#[test]
fn a_ladder_program_is_beside_the_vehicle_or_from_the_folder_of_the_game() {
    let ladder = |name: &str| {
        read_with(
            &engine(),
            &format!("internaldata:\nladderprogram: {name}\njointcabs: 1"),
        )
    };
    let (mmd, faults) = ladder("control.lad");
    assert_eq!(mmd.internal.ladder.as_deref(), Some("dynamic/fox/control.lad"));
    assert!(
        mmd.internal.joint_cabs,
        "the reading goes on after it: {faults:?}"
    );
    let (mmd, _) = ladder("scripts/control.lad");
    assert_eq!(mmd.internal.ladder.as_deref(), Some("scripts/control.lad"));
    let (mmd, faults) = ladder("../../../control.lad");
    assert_eq!(mmd.internal.ladder, None);
    assert!(faults.iter().any(|fault| fault.contains("outside")), "{faults:?}");
}
