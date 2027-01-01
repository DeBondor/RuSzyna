// SPDX-License-Identifier: MPL-2.0
//! The whole game while nobody sees it: the window is folded up or covered, or its graphics card is lost. It is played alone and as the host
//! of a session on this computer. Without a card the tests pass with a word.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rsz_app::content::Wish;
use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::screens::Menu;
use rsz_app::session::lead::LeadWish;
use rsz_app::session::saving::Shelf;
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::DVec3;
use rsz_input::{InputConfig, Key};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::Reach;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::saves::{SaveKind, Saves};
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};

const FRAME: f64 = 1.0 / 60.0;
/// The window which isn't seen draws so seldom.
const HIDDEN: f64 = 0.1;

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Fixture {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
    folders: Folders,
    /// The longest a frame took which nobody sees.
    longest: Duration,
    _home: tempfile::TempDir,
}

/// On foot in our own world. `hosts`: others may come in. `pauses`: the player wants the time to stand while another program is in front.
fn begin(hosts: bool, pauses: bool) -> Option<Fixture> {
    begin_with(None, hosts, false, |settings| {
        settings.interface.pause_in_background = pauses
    })
}

/// `vehicle`: they sit in the cab of this one.
fn begin_with(
    vehicle: Option<&str>,
    hosts: bool,
    sound: bool,
    wish: impl FnOnce(&mut Settings),
) -> Option<Fixture> {
    let gpu = Gpu::headless(&GpuOptions::default())
        .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
        .ok()?;
    let home = tempfile::tempdir().expect("a folder");
    let folders = Folders::at(home.path()).expect("the folders of a player");
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Low;
    wish(&mut settings);
    let setup = Setup {
        settings,
        settings_dir: Some(folders.settings.clone()),
        lent: Vec::new(),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: Some(folders.cache.clone()),
        pictures: None,
        system_language: Some("en_GB".into()),
        sound,
        threaded: false,
    };
    let lead = hosts.then(|| LeadWish {
        name: "Host".into(),
        reach: Reach::Localhost,
        ..LeadWish::default()
    });
    let world = own_world().expect("our own world");
    let begin = Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish: Wish {
            scenery: OWN_SCENERY.into(),
            seed: 1,
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            on_foot: vehicle.is_none(),
            vehicle: vehicle.map(str::to_owned),
            lead,
            shelf: Shelf::of(Some(&folders), None),
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let mut game = Game::new(&gpu, setup, begin).expect("a game");
    let target = Offscreen::new(&gpu, 320, 180);
    let start = Instant::now();
    while game.progress() == Some(Progress::Loading) {
        game.frame(&target.target(), FRAME, &[]);
        std::thread::sleep(Duration::from_millis(2));
        assert!(start.elapsed().as_secs() < 300, "the loading never ends");
    }
    let fault = game.fault().cloned();
    assert_eq!(game.progress(), Some(Progress::Playing), "{fault:?}");
    let mut fixture = Fixture {
        gpu,
        game,
        target,
        folders,
        longest: Duration::ZERO,
        _home: home,
    };
    fixture.frames(30);
    assert_eq!(fixture.is_shared(), hosts);
    Some(fixture)
}

impl Fixture {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), FRAME, &[]);
        }
    }

    fn unseen(&mut self, seconds: f64) {
        for _ in 0..(seconds / HIDDEN).round() as u32 {
            let start = Instant::now();
            self.game.frame_unseen(HIDDEN, &[]);
            self.longest = self.longest.max(start.elapsed());
        }
    }

    fn without_card(&mut self, seconds: f64) {
        for _ in 0..(seconds / HIDDEN).round() as u32 {
            self.game.frame_without_card(HIDDEN, &[]);
        }
    }

    fn is_shared(&mut self) -> bool {
        self.game.play().expect("it is played").scene().session.is_some()
    }

    /// The time of the world and where the player stands.
    fn now(&mut self) -> (f64, DVec3) {
        let scene = self.game.play().expect("it is played").scene();
        (scene.time, scene.player.expect("somebody plays").feet)
    }
}

/// Somebody walks and folds the window up with the key held.
#[test]
fn a_window_folded_up_lets_go_of_the_keys_and_the_world_goes_on() {
    let _turn = turn();
    for hosts in [false, true] {
        let Some(mut fixture) = begin(hosts, false) else {
            return;
        };
        let (_, start) = fixture.now();
        fixture.game.event(Event::Key(Key::W, true));
        fixture.frames(60);
        let (before, walked) = fixture.now();
        assert!(walked.distance(start) > 0.5, "they walk: {start} to {walked}");
        let pictures = fixture.game.pictures();
        fixture.game.event(Event::Focus(false));
        // a step or two until they stand
        fixture.unseen(1.0);
        let (_, stands) = fixture.now();
        fixture.unseen(9.0);
        let (after, there) = fixture.now();
        assert!(
            there.distance(stands) < 0.05,
            "nobody holds the key any more: {stands} to {there}"
        );
        assert!(
            (after - before - 10.0).abs() < 0.3,
            "{} s of the world in 10 s",
            after - before
        );
        assert_eq!(fixture.game.pictures(), pictures, "nothing is drawn");
        println!(
            "hosts {hosts}: the longest frame nobody saw took {:?}",
            fixture.longest
        );
        fixture.game.event(Event::Focus(true));
        fixture.frames(5);
        assert_eq!(fixture.game.pictures(), pictures + 5);
    }
}

/// The driver blows the horn and folds the window up: nobody may hear it for ever.
#[test]
fn a_control_which_is_held_is_let_go_with_the_window() {
    let _turn = turn();
    let Some(mut fixture) = begin_with(Some("TEK4-007"), false, false, |_| {}) else {
        return;
    };
    let sounds = |fixture: &mut Fixture| {
        let scene = fixture.game.play().expect("it is played").scene();
        let own = scene
            .vehicles
            .iter()
            .find(|own| own.name.eq_ignore_ascii_case("TEK4-007"));
        own.expect("the vehicle").works.horn
    };
    assert!(!sounds(&mut fixture));
    fixture.game.event(Event::Key(Key::A, true));
    fixture.frames(20);
    assert!(sounds(&mut fixture), "the horn sounds while its key is held");
    fixture.game.event(Event::Focus(false));
    fixture.unseen(1.0);
    assert!(!sounds(&mut fixture), "nobody holds the key any more");
}

/// "The game stops when another program is in front. Not in a common session."
#[test]
fn the_pause_in_the_background_stops_the_world_of_who_plays_alone_and_never_a_session() {
    let _turn = turn();
    for hosts in [false, true] {
        let Some(mut fixture) = begin(hosts, true) else {
            return;
        };
        // with the map open the time goes, too
        for map in [false, true] {
            if map {
                fixture.game.open(Menu::Map);
                fixture.frames(5);
            }
            fixture.game.event(Event::Focus(false));
            fixture.unseen(0.2);
            let (before, _) = fixture.now();
            fixture.unseen(5.0);
            let (after, _) = fixture.now();
            let paused = fixture.game.play().expect("it is played").pace().paused;
            assert_eq!(
                paused, !hosts,
                "map {map}: a session has no pause and no menu of it"
            );
            let went = after - before;
            assert!(
                if hosts {
                    (went - 5.0).abs() < 0.3
                } else {
                    went == 0.0
                },
                "hosts {hosts}, map {map}: {went} s of the world in 5 s"
            );
            fixture.game.event(Event::Focus(true));
            fixture.frames(5);
            let paused = fixture.game.play().expect("it is played").pace().paused;
            assert!(!paused, "map {map}: it goes on when the player is back");
        }
        if !hosts {
            // a pause the player made stays
            fixture.game.open(Menu::Pause);
            fixture.frames(2);
            for focused in [false, true] {
                fixture.game.event(Event::Focus(focused));
                fixture.unseen(0.2);
                assert!(fixture.game.play().expect("it is played").pace().paused);
            }
        }
    }
}

/// What was asked for is still sent to the card, or it would all wait until there is a picture again.
#[test]
fn the_card_gets_what_it_was_given_though_nothing_is_drawn() {
    let _turn = turn();
    let Some(mut fixture) = begin(false, false) else {
        return;
    };
    let start = Instant::now();
    fixture.game.renderer().resources.model("made for the test");
    let id = fixture.game.renderer().resources.model("made for the test");
    let corner = rsz_render::mesh::MeshVertex::default();
    let mut model = rsz_render::PreparedModel::default();
    let plain = Default::default();
    let material = fixture.game.renderer().resources.material(plain);
    model.add_mesh(&[corner; 3], &[0, 1, 2], material);
    fixture.game.renderer().resources.supply_model(id, model);
    assert!(fixture.game.renderer().resources.holdings().busy);
    while fixture.game.renderer().resources.holdings().busy {
        fixture.unseen(HIDDEN);
        std::thread::sleep(Duration::from_millis(2));
        assert!(start.elapsed().as_secs() < 20, "it waits for a picture");
    }
}

/// Nobody drives a train blind, but a session belongs to the others as well.
#[test]
fn without_a_card_the_world_waits_unless_others_are_in_it() {
    let _turn = turn();
    for hosts in [false, true] {
        let Some(mut fixture) = begin(hosts, false) else {
            return;
        };
        fixture.game.event(Event::Key(Key::W, true));
        fixture.frames(5);
        fixture.without_card(0.2);
        let (before, _) = fixture.now();
        fixture.without_card(5.0);
        let (after, _) = fixture.now();
        let went = after - before;
        assert!(
            if hosts {
                (went - 5.0).abs() < 0.3
            } else {
                went == 0.0
            },
            "hosts {hosts}: {went} s of the world in 5 s"
        );
        // another one takes its place, and all goes on
        let gpu = Gpu::headless(&GpuOptions::default()).expect("there was one before");
        fixture.game.rebuild(&gpu);
        fixture.target = Offscreen::new(&gpu, 320, 180);
        fixture.gpu = gpu;
        fixture.frames(60);
        let (later, _) = fixture.now();
        assert!((later - after - 1.0).abs() < 0.2, "{} s in 1 s", later - after);
        let image = fixture.target.read(&fixture.gpu).expect("a picture");
        let first = &image.rgba.as_chunks::<4>().0[0];
        assert!(
            image.rgba.as_chunks::<4>().0.iter().any(|texel| texel != first),
            "something is drawn"
        );
    }
}

/// The card is gone for good: the drive is there to go on with.
#[test]
fn a_drive_is_saved_before_the_game_gives_up() {
    let _turn = turn();
    let Some(mut fixture) = begin(false, false) else {
        return;
    };
    fixture.without_card(1.0);
    fixture.game.rescue();
    let saves = Saves::open(fixture.folders.saves().expect("the saved drives"));
    let listed = saves.list().expect("a list");
    assert_eq!(listed.len(), 1);
    assert!(listed[0].fault.is_none());
    assert_eq!(listed[0].header.kind, SaveKind::Automatic);
}

/// Who wants no sound in the background has none, also while the window is folded up.
#[test]
fn the_sound_in_the_background_is_as_the_player_wants_it() {
    let _turn = turn();
    for in_background in [true, false] {
        let wish = |settings: &mut Settings| settings.sound.in_background = in_background;
        let Some(mut fixture) = begin_with(None, false, true, wish) else {
            return;
        };
        // how loud half a second is, with a picture or without one
        let loud = |fixture: &mut Fixture, seen: bool| {
            let mut loudest = 0.0_f32;
            for _ in 0..5 {
                if seen {
                    fixture.frames(6);
                } else {
                    fixture.unseen(HIDDEN);
                }
                // a tenth of a second for both ears
                let mut samples = [0.0; 9600];
                let sound = fixture.game.sound().expect("there is sound");
                sound.audio.render(&mut samples);
                loudest = samples
                    .iter()
                    .fold(loudest, |most, sample| most.max(sample.abs()));
            }
            loudest
        };
        loud(&mut fixture, true);
        let before = loud(&mut fixture, true);
        fixture.game.event(Event::Focus(false));
        loud(&mut fixture, false);
        let folded = loud(&mut fixture, false);
        println!("sound in the background {in_background}: {before} before, {folded} folded up");
        assert!(before > 1e-3, "one hears something outside: {before}");
        assert_eq!(folded > 1e-4, in_background, "{folded}");
    }
}
