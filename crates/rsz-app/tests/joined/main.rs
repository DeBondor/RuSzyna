// SPDX-License-Identifier: MPL-2.0
//! What a scenery and its player choose comes to the whole game: the weather and the clock of now, the pause at the beginning, the screens
//! a scenery does without, its climates, the debug mode, the other cab, the arcs for the sound and the language of the recordings. On a small
//! line made up here. Without a card they pass with a word.

mod line;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use line::{ALONG, Begun};
use rsz_app::content::Wish;
use rsz_app::screens::Menu;
use rsz_app::world::scene::Scene;
use rsz_app::world::works::{StripScene, Works};
use rsz_app::world::{Act, WorldSound};
use rsz_audio::Audio;
use rsz_core::Frame;
use rsz_core::glam::DVec3;
use rsz_input::{Command, Key};
use rsz_render::particles::Struck;
use rsz_weather::georeference::Origin;
use rsz_weather::{Choice, Date};

/// One game at a time, or they fight for the card.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

const TODAY: Date = Date {
    year: 2026,
    month: 12,
    day: 24,
};
const NOW: f64 = 72_345.0;
const REPORT: &str = r#"{"current":{"temperature_2m":-9.0,"relative_humidity_2m":80,"dew_point_2m":-12.0,"weather_code":3,
    "cloud_cover":100,"cloud_cover_low":100,"cloud_cover_mid":0,"cloud_cover_high":0,"wind_speed_10m":6.0,
    "wind_direction_10m":270,"wind_gusts_10m":9.0,"visibility":6000,"snow_depth":0.0}}"#;

/// The weather of now, from a service which notes what it is asked and is nowhere but here.
fn live() -> (Begun, Arc<Mutex<Vec<String>>>) {
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let notes = Arc::clone(&asked);
    let begun = Begun {
        wish: Wish {
            weather: Some(Choice::Live),
            now: Some((TODAY, NOW)),
            ..Wish::default()
        },
        service: Some(Arc::new(move |address: &str| {
            notes.lock().expect("nobody failed").push(address.to_owned());
            Ok(REPORT.to_owned())
        })),
        ..Begun::default()
    };
    (begun, asked)
}

#[test]
fn nobody_is_asked_for_the_weather_before_the_player_agreed() {
    let _turn = turn();
    let (begun, asked) = live();
    let Some(mut drive) = begun.play() else { return };
    let temperature = drive.scene().weather.temperature;
    drive.frames(90);
    // the question is closed without an answer
    drive.keys(&[Key::Escape]);
    drive.frames(90);
    assert!(!drive.play().pace().paused);
    assert!(asked.lock().expect("nobody failed").is_empty());
    assert!(!drive.game.settings().general.live_weather);
    let weather = drive.scene().weather.clone();
    assert!(
        (weather.temperature - temperature).abs() < 0.5,
        "it is the scenery's own"
    );
    // the clock is that of now from the beginning
    assert_eq!(weather.date, TODAY);
    assert!(
        (NOW..NOW + 60.0).contains(&weather.seconds),
        "{}",
        weather.seconds
    );
}

#[test]
fn the_weather_of_now_is_that_of_the_train_and_its_clock_is_not_moved() {
    let _turn = turn();
    let (begun, asked) = live();
    let begun = Begun {
        settings: |settings| settings.general.live_weather = true,
        ..begun
    };
    let Some(mut drive) = begun.play() else { return };
    drive.until("the report never comes", |drive| {
        drive.scene().weather.temperature < -8.0
    });
    let asked = asked.lock().expect("nobody failed").clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let origin = Origin {
        east: 571_000.0,
        north: 244_000.0,
    };
    let address = |place: DVec3| {
        let place = origin.place(place);
        format!("latitude={:.2}&longitude={:.2}", place.latitude, place.longitude)
    };
    let (train, zero) = (address(DVec3::new(0.0, 0.0, ALONG)), address(DVec3::ZERO));
    assert_ne!(train, zero);
    assert!(asked[0].contains(&train), "{} isn't at {train}", asked[0]);

    // neither the panel nor the speed of the time takes the clock away from now
    drive.play().act(Act::Weather(rsz_weather::Command::Clock {
        date: TODAY,
        seconds: 0.0,
    }));
    drive.game.set_speed(20.0);
    drive.frames(30);
    assert_eq!(drive.play().pace().speed, 1.0);
    let seconds = drive.scene().weather.seconds;
    assert!((NOW..NOW + 120.0).contains(&seconds), "{seconds}");
}

#[test]
fn a_player_may_let_the_clock_go_its_own_way_with_the_weather_of_now() {
    let _turn = turn();
    let (begun, _) = live();
    let begun = Begun {
        settings: |settings| {
            settings.general.live_weather = true;
            settings.general.live_weather_clock = false;
        },
        ..begun
    };
    let Some(mut drive) = begun.play() else { return };
    let set = |seconds| Act::Weather(rsz_weather::Command::Clock { date: TODAY, seconds });
    drive.play().act(set(3600.0));
    drive.game.set_speed(20.0);
    drive.frames(30);
    assert_eq!(drive.play().pace().speed, 20.0);
    let seconds = drive.scene().weather.seconds;
    assert!((3600.0..3800.0).contains(&seconds), "{seconds}");
    // and takes it back while the game runs
    drive.game.set_entry("general.live_weather_clock", &true.into());
    drive.play().act(set(7200.0));
    drive.frames(30);
    assert_eq!(drive.play().pace().speed, 1.0);
    assert!(drive.scene().weather.seconds < 7000.0);
}

#[test]
fn a_jump_of_the_clock_is_a_cut_however_it_comes() {
    let _turn = turn();
    let Some(mut drive) = Begun::default().play() else {
        return;
    };
    drive.command(Command::DebugToggle);
    drive.frames(30);
    let before = drive.cuts();
    drive.frames(60);
    assert_eq!(drive.cuts(), before, "the time goes on without one");
    let seconds = drive.scene().weather.seconds;
    drive.command(Command::TimeJumpLarge);
    assert!(drive.scene().weather.seconds > seconds + 600.0);
    assert_eq!(drive.cuts(), before + 1);
    drive.play().act(Act::Weather(rsz_weather::Command::Clock {
        date: TODAY,
        seconds: NOW,
    }));
    drive.frames(10);
    assert_eq!(drive.cuts(), before + 2);
    // midnight is none
    drive.play().act(Act::Weather(rsz_weather::Command::Clock {
        date: TODAY,
        seconds: 86_399.5,
    }));
    drive.frames(10);
    let before = drive.cuts();
    drive.until("the day never ends", |drive| drive.scene().weather.seconds < 60.0);
    drive.frames(5);
    assert_eq!(drive.cuts(), before);
}

#[test]
fn the_key_of_the_debug_mode_switches_it_and_its_window() {
    let _turn = turn();
    let Some(mut drive) = Begun::default().play() else {
        return;
    };
    drive.frames(30);
    let seconds = drive.scene().weather.seconds;
    drive.command(Command::TimeJumpLarge);
    assert!(drive.scene().weather.seconds < seconds + 60.0, "the mode is off");
    let keys = [Key::LeftCtrl, Key::LeftShift, Key::F12];
    for on in [true, false] {
        drive.keys(&keys);
        drive.until("the window doesn't follow the key", |drive| {
            drive.scene().facts.debug.is_some() == on
        });
        let seconds = drive.scene().weather.seconds;
        drive.command(Command::TimeJumpLarge);
        let jumped = drive.scene().weather.seconds > seconds + 600.0;
        assert_eq!(jumped, on);
    }
}

#[test]
fn a_scenery_may_wait_for_its_player() {
    let _turn = turn();
    let begun = |more, threaded| Begun {
        more,
        threaded,
        ..Begun::default()
    };
    const WAITS: &str = "config pause yes endconfig";
    // pictures which are to come out the same have nobody to go on
    for (more, threaded, waits) in [(WAITS, true, true), ("", true, false), (WAITS, false, false)] {
        let Some(mut drive) = begun(more, threaded).play() else {
            return;
        };
        drive.frames(20);
        assert_eq!(drive.play().pace().paused, waits, "{more} {threaded}");
        if waits {
            let moment = drive.scene().moment;
            std::thread::sleep(std::time::Duration::from_millis(300));
            drive.frames(5);
            assert!(drive.scene().moment - moment < 0.1, "it stands still");
            drive.keys(&[Key::Escape]);
            drive.until("it doesn't go on", |drive| !drive.play().pace().paused);
            drive.until("the time stands", |drive| drive.scene().moment > moment + 0.2);
        }
    }
}

#[test]
fn a_scenery_does_without_the_screens_it_says() {
    let _turn = turn();
    for (more, draws) in [("", true), ("config luascreens.enabled no endconfig", false)] {
        let Some(mut drive) = Begun {
            more,
            ..Begun::default()
        }
        .play() else {
            return;
        };
        drive.command(Command::BatteryEnable);
        let begun = std::time::Instant::now();
        // long enough for the one which draws, as it is told at once when it does
        while begun.elapsed().as_secs_f64() < 5.0 && drive.play().displays().work().pictures == 0 {
            drive.frames(2);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(drive.play().displays().work().pictures > 0, draws, "{more}");
    }
}

#[test]
fn the_climates_of_a_scenery_make_its_weather() {
    let _turn = turn();
    let begun = Begun {
        files: &[(
            "climate/stations.txt",
            "station Tutaj 50.0 20.0 200\nmonth 6 28 34 40 1 0 0 0 0 0 0 0\n",
        )],
        wish: Wish {
            weather: Some(Choice::Climate),
            date: Some(Date {
                year: 2026,
                month: 6,
                day: 20,
            }),
            time: Some((14, 0)),
            ..Wish::default()
        },
        ..Begun::default()
    };
    let Some(mut drive) = begun.play() else { return };
    let temperature = drive.scene().weather.temperature;
    // no station of our own list has such a June
    assert!(temperature > 28.0, "{temperature}");
}

#[test]
fn who_changes_the_cab_by_a_key_sits_in_it() {
    let _turn = turn();
    let Some(mut drive) = Begun::default().play() else {
        return;
    };
    drive.frames(30);
    let place = |scene: &Scene| {
        let player = scene.player.expect("they are there");
        assert!(matches!(player.frame, Frame::Vehicle(_)));
        (player.feet.z, player.eyes.position.z, player.avatar.sit)
    };
    let first = place(&drive.scene());
    assert!(first.0 > 3.0 && first.2 > 0.5, "{first:?}");
    for (command, side) in [
        (Command::CabChangeBackward, -1.0),
        (Command::CabChangeForward, 1.0),
    ] {
        drive.command(command);
        drive.frames(60);
        let scene = drive.scene();
        let (feet, eyes, sits) = place(&scene);
        assert!(
            feet * side > 3.0 && eyes * side > 3.0 && sits > 0.5,
            "{feet} {eyes} {sits}"
        );
        assert!(scene.driving.is_some(), "the desk is theirs");
        let camera = drive.play().shot().position;
        let engine = scene.vehicles[0].motion.pose;
        assert!(engine.to_local(camera).z * side > 3.0, "the camera stayed behind");
    }
}

/// Notes the arcs it is told of.
struct Listens(Arc<Mutex<Vec<Struck>>>);

impl WorldSound for Listens {
    fn update(&mut self, _audio: &mut Audio, _scene: &Scene, _dt: f64) {}

    fn arcs(&mut self, _audio: &mut Audio, struck: &[Struck]) {
        self.0.lock().expect("nobody failed").extend_from_slice(struck);
    }
}

#[test]
fn the_sound_is_told_of_the_arcs_of_the_pictures() {
    let _turn = turn();
    let heard: Arc<Mutex<Vec<Struck>>> = Arc::default();
    let begun = Begun {
        change: |scene| {
            // drawn off the wire under load ten times a second
            let on = ((scene.time * 10.0) as u64).is_multiple_of(2);
            for vehicle in &mut scene.vehicles {
                let strip = StripScene {
                    place: DVec3::new(0.0, 5.6, 4.0),
                    touching: on,
                    current: 800.0,
                    wire: Some((1, None)),
                    arc: 0.0,
                };
                vehicle.works = Arc::new(Works {
                    strips: vec![strip],
                    ..Works::clone(&vehicle.works)
                });
            }
        },
        sound: Some(Box::new(Listens(Arc::clone(&heard)))),
        ..Begun::default()
    };
    let Some(mut drive) = begun.play() else { return };
    let mut drawn = 0;
    for _ in 0..240 {
        drive.frames(1);
        drawn += drive.play().stage.effects().smoke().struck().len();
    }
    let engine = drive.scene().vehicles[0].id;
    let heard = heard.lock().expect("nobody failed");
    assert!(drawn > 0, "drawn off under load an arc strikes");
    assert!(
        heard.len() >= drawn && heard.len() <= drawn + 20,
        "{} of {drawn}",
        heard.len()
    );
    assert!(heard.iter().all(|arc| arc.id == u64::from(engine.0) << 4));
}

#[test]
fn the_recordings_are_in_the_language_of_the_player() {
    let _turn = turn();
    let Some(mut drive) = Begun::default().play() else {
        return;
    };
    let language = |drive: &mut line::Drive| {
        let sound = drive.game.sound().expect("there is sound");
        sound.audio.bank().language().to_string()
    };
    assert_eq!(language(&mut drive), "en");
    drive.game.open(Menu::Pause);
    drive.game.set_entry("general.language", &"pl".into());
    drive.frames(2);
    assert_eq!(language(&mut drive), "pl");
}
