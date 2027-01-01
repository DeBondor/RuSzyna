// SPDX-License-Identifier: MPL-2.0
//! What goes from the sound to the world and back: the texts of what the devices say, the lamp of the radio, the arcs the pictures
//! have, the list of the stations. With our own train, whose sounds are made in code, and no device open.

use rsz_audio::{Bus, LiveSetup, SourceSetup, Speaker};
use rsz_launcher_core::text::Language;

use super::*;
use crate::sound::Details;
use rsz_render::particles::Struck;

/// The driver of our own locomotive, at the machine which moves it.
fn alone(overlay: &Path) -> Play {
    let files = mount(&own_world().expect("our own world"), Some(overlay), None, false).expect("its files");
    let mut play = Play::new(files, "testowo_jazda.scn", &["TEK4-007"], Driver::Host);
    play.listeners[0].truncate(1);
    play.listeners[1].clear();
    play
}

/// The arcs which sound now, with their volumes and pitches.
fn arcs(play: &Play) -> Vec<[f32; 2]> {
    let listener = &play.listeners[0][0];
    let heard = listener.world.heard(&listener.sound.audio).into_iter();
    let arcs = heard.filter(|own| own.source.ends_with(SoundSlot::PantographArc.key()));
    arcs.map(|own| own.level).collect()
}

fn captions(play: &mut Play) -> Vec<String> {
    let simulation = &play.simulation;
    play.listeners[0][0].noises.take_captions(simulation)
}

#[test]
fn a_device_with_a_text_is_read_in_the_language_of_the_player() {
    let folder = tempfile::tempdir().expect("a folder");
    let write = |name: &str, text: &str| {
        let path = folder.path().join("sounds/testowo").join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("it");
        std::fs::write(path, text).expect("a file");
    };
    write("przelacznik-pl.txt", "[0][10]Pstryk");
    write("przelacznik-en.txt", "[0][10]Click");
    let mut play = alone(folder.path());
    play.go(BEGIN, 1.0);
    captions(&mut play);
    for (language, text) in [(Language::Polish, "Pstryk"), (Language::English, "Click")] {
        let details = Details {
            language,
            ..Details::default()
        };
        play.listeners[0][0].sound.set_details(&details);
        play.go(BEGIN, 0.5);
        assert_eq!(captions(&mut play), Vec::<String>::new(), "nothing is touched");
        play.press(Command::BatteryToggle, 0.1);
        play.go(BEGIN, 0.5);
        let said = captions(&mut play);
        assert!(!said.is_empty() && said.iter().all(|own| own == text), "{said:?}");
    }
}

#[test]
fn the_lamp_of_the_radio_is_lit_while_another_player_speaks() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut play = alone(folder.path());
    let speaks = |play: &Play| {
        let ear = play.listeners[0][0].ears.get().expect("somebody listens");
        (ear.radio_speaks, play.simulation.desks().is_radio_speaking)
    };
    play.go(BEGIN, 0.1);
    assert_eq!(speaks(&play), (false, false));
    // as the voices of the session are played
    let setup = SourceSetup {
        range: -1.0,
        bus: Some(Bus::Radio),
        speaker: Some(Speaker::RadioPhone),
        ..SourceSetup::default()
    };
    let audio = &mut play.listeners[0][0].sound.audio;
    let (source, _feed) = audio.add_live(LiveSetup::default(), setup);
    play.go(BEGIN, 0.1);
    assert_eq!(speaks(&play), (true, true));
    play.listeners[0][0].sound.audio.remove(source);
    play.go(BEGIN, 0.1);
    assert_eq!(speaks(&play), (false, false));
}

#[test]
fn an_arc_the_pictures_have_is_heard_once_with_a_pitch_of_its_own() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut play = alone(folder.path());
    // the sources are made one after another
    play.go(BEGIN, 2.0);
    let vehicle = play.lead;
    let mut pitches = Vec::new();
    for strength in [0.0, 0.5, 1.0, 1.0, 1.0] {
        let listener = &mut play.listeners[0][0];
        let struck = Struck {
            id: u64::from(vehicle.0) << 4,
            strength,
        };
        listener.world.arcs(&mut listener.sound.audio, &[struck]);
        let all = arcs(&play);
        let [[gain, pitch]] = all[..] else {
            panic!("one pantograph of the two: {all:?}")
        };
        assert!((gain - (0.4 + 0.6 * strength)).abs() < 1e-6, "{gain}");
        assert!((0.85..=1.15).contains(&pitch), "{pitch}");
        pitches.push(pitch);
        play.go(BEGIN, 3.0);
        assert_eq!(arcs(&play), Vec::<[f32; 2]>::new(), "it is over");
    }
    pitches.dedup();
    assert_eq!(pitches.len(), 5, "{pitches:?}");

    // the same arc told by the simulation too isn't heard twice; one told by the simulation alone is
    let of_simulation = [Happening::Sign(vehicle, Sign::Arc(0, 1.0))];
    let hear = |play: &mut Play| {
        let mut scene = Play::scene(&play.content, &mut play.kinds, &play.simulation);
        play.advance();
        play.advance();
        let simulation = &mut play.simulation;
        play.listeners[0][0].hear(simulation, &of_simulation, &mut scene, BEGIN);
        arcs(play).len()
    };
    assert_eq!(hear(&mut play), 0);
    let mut play = alone(folder.path());
    play.go(BEGIN, 2.0);
    assert_eq!(hear(&mut play), 1);
    let [_, pitch] = arcs(&play)[0];
    assert!(pitch != 1.0 && (0.85..=1.15).contains(&pitch), "{pitch}");
}

/// The wagons whose accelerators were heard at each machine, each time once.
fn gulps(play: &Play, heard: &mut [BTreeMap<u64, VehicleId>; 2]) {
    for (listeners, heard) in play.listeners.iter().zip(heard) {
        let Some(scene) = listeners[0].noises.scene() else {
            continue;
        };
        for own in scene.happened.iter() {
            if let Noise::Device {
                vehicle,
                slot: SoundSlot::BrakeAccelerator,
                ..
            } = own.noise
            {
                heard.insert(own.number, vehicle);
            }
        }
    }
}

#[test]
fn the_accelerators_of_the_wagons_gulp_once_at_each_machine() {
    let train = ["TEK4-007", "TWP2-011", "TWP2-012"];
    let mut play = Play::new(own_files(), "testowo_jazda.scn", &train, Driver::Host);
    play.go(BEGIN, 1.0);
    assert!(play.obey("ready", 240.0, 5.0), "it doesn't move");
    let mut heard: [BTreeMap<u64, VehicleId>; 2] = Default::default();
    play.press(Command::TrainBrakeFullService, 0.2);
    for _ in 0..200 {
        play.go("brake", 0.1);
        gulps(&play, &mut heard);
    }
    let [here, there] = heard.map(|heard| {
        let mut all: Vec<VehicleId> = heard.into_values().collect();
        all.sort();
        all
    });
    let mut once = here.clone();
    once.dedup();
    assert_eq!(once, here, "a braking is one gulp");
    // the locomotive has none
    assert!(here.len() >= 2 && !here.contains(&play.lead), "{here:?}");
    assert_eq!(here, there);
}

#[test]
fn the_list_of_the_stations_is_the_one_of_the_player() {
    let folder = tempfile::tempdir().expect("a folder");
    let elsewhere = tempfile::tempdir().expect("another");
    // nobody answers at that port of this computer
    let write = |path: &Path, frequency: &str| {
        let list = format!("Nobody; http://127.0.0.1:9/nothing; {frequency}\n");
        std::fs::write(path, list).expect("the list");
    };
    write(&folder.path().join("fmradio.txt"), "94.2");
    write(&folder.path().join("mine.txt"), "101.5");
    let far = elsewhere.path().join("far.txt");
    write(&far, "88.8");
    let mut play = alone(folder.path());
    let mut details = Details::default();
    let mut first = |details: &Details| {
        play.listeners[0][0].sound.set_details(details);
        play.go(BEGIN, 0.04);
        let ear = play.listeners[0][0].ears.get().expect("somebody listens");
        ear.first_station
    };
    assert_eq!(first(&details), Some(94.2));
    details.receiver.stations = "mine.txt".into();
    assert_eq!(first(&details), Some(101.5));
    details.receiver.stations = far.to_string_lossy().into();
    assert_eq!(first(&details), Some(88.8));
    details.receiver.stations = "none.txt".into();
    assert_eq!(first(&details), None);
    details.receiver.stations = "mine.txt".into();
    details.receiver.enabled = false;
    assert_eq!(first(&details), None, "a set which is not used isn't tuned");
}
