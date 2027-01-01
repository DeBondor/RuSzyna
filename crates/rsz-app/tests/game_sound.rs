// SPDX-License-Identifier: MPL-2.0
//! The whole game with its sound, without a window and without a device: what a player would hear. Without a card it passes with a
//! word. `RSZ_APP_SOUNDS` names a folder which gets the sound as a file, to be listened to.

use std::path::Path;
use std::time::Instant;

use rsz_app::camera::View;
use rsz_app::content::Wish;
use rsz_app::content::files::{mount, own_world};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::world::Act;
use rsz_app::world::running::RunningMaker;
use rsz_input::{Action, Command, InputConfig, InputEvent, Phase, PlayerAction};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings, SoundOutput};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};

const RATE: u32 = 48_000;
const PICTURE: f64 = 1.0 / 60.0;

struct Heard {
    game: Game,
    target: Offscreen,
    sound: Vec<i16>,
    /// The longest that a picture took with its sound, seconds.
    worst: f64,
}

impl Heard {
    fn pictures(&mut self, seconds: f64) {
        for _ in 0..(seconds / PICTURE).round() as u32 {
            let begun = Instant::now();
            self.game.frame(&self.target.target(), PICTURE, &[]);
            self.worst = self.worst.max(begun.elapsed().as_secs_f64());
            let Some(sound) = self.game.sound() else { return };
            let mut frames = [0.0; 1600];
            sound.audio.render(&mut frames);
            let samples = frames
                .iter()
                .map(|sample| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16);
            self.sound.extend(samples);
        }
    }

    fn key(&mut self, command: Command, phase: Phase) {
        let play = self.game.play().expect("somebody plays");
        play.act(Act::Input(InputEvent::new(command, phase)));
    }

    /// The body of the player does something, and so many seconds go by.
    fn player(&mut self, action: PlayerAction, value: f64, seconds: f64) {
        let play = self.game.play().expect("somebody plays");
        let mut event = InputEvent::new(Command::HornLowActivate, Phase::Press);
        (event.action, event.value) = (Action::Player(action), [0.0, value]);
        play.input(&event);
        self.pictures(seconds);
    }

    fn scene(&mut self) -> std::sync::Arc<rsz_app::world::scene::Scene> {
        std::sync::Arc::clone(self.game.play().expect("somebody plays").scene())
    }

    /// Follows the assistant for so many seconds, or until the train goes 15 km/h. What it says to hold is held.
    fn obey(&mut self, seconds: f64) {
        let mut held: Option<Command> = None;
        for _ in 0..(seconds * 4.0) as u32 {
            let panel = self.scene().driving.clone();
            let speed = panel.as_ref().map_or(0.0, |panel| panel.speed);
            let command = panel
                .and_then(|panel| panel.advice.clone())
                .and_then(|advice| advice.command);
            let wanted = command.filter(|(_, hold)| *hold).map(|(command, _)| command);
            if held != wanted {
                if let Some(command) = held {
                    self.key(command, Phase::Release);
                }
                if let Some(command) = wanted {
                    self.key(command, Phase::Press);
                }
                held = wanted;
            }
            if let Some((command, false)) = command {
                self.key(command, Phase::Press);
                self.pictures(0.05);
                self.key(command, Phase::Release);
            }
            self.pictures(0.25);
            if speed >= 15.0 {
                break;
            }
        }
        if let Some(command) = held {
            self.key(command, Phase::Release);
        }
    }

    fn peak(&self, from: usize) -> i32 {
        let samples = self.sound.get(from..).unwrap_or_default();
        samples
            .iter()
            .map(|sample| i32::from(*sample).abs())
            .max()
            .unwrap_or(0)
    }
}

fn play(world: &Path, scenery: &str, vehicle: &str, seconds: f64) -> Option<Heard> {
    let gpu = match Gpu::headless(&GpuOptions::default()) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("nobody plays: {error}");
            return None;
        }
    };
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Low;
    settings.sound.output = SoundOutput::Headphones;
    let setup = Setup {
        settings,
        settings_dir: None,
        lent: Vec::new(),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: None,
        pictures: None,
        system_language: Some("pl_PL".into()),
        sound: true,
        threaded: false,
    };
    let folder = world.to_owned();
    let begin = Begin {
        files: Box::new(move || mount(&folder, None, None, false)),
        wish: Wish {
            scenery: scenery.into(),
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            vehicle: Some(vehicle.into()),
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let game = Game::new(&gpu, setup, begin).expect("a game");
    let target = Offscreen::new(&gpu, 320, 180);
    let mut heard = Heard {
        game,
        target,
        sound: Vec::new(),
        worst: 0.0,
    };
    let begun = Instant::now();
    while heard.game.progress() == Some(Progress::Loading) {
        heard.game.frame(&heard.target.target(), PICTURE, &[]);
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert!(begun.elapsed().as_secs() < 300, "the loading never ends");
    }
    assert_eq!(
        heard.game.progress(),
        Some(Progress::Playing),
        "{:?}",
        heard.game.fault()
    );
    heard.pictures(1.0);
    heard.worst = 0.0;
    heard.obey(seconds);
    // up from the seat, and a few steps about in the cab while it runs
    let before = heard.sound.len();
    heard.player(PlayerAction::Use, 0.0, 1.5);
    let stands = heard.scene().player.is_some_and(|player| player.avatar.sit < 0.5);
    for turn in 0..8 {
        let way = if turn % 2 == 0 { -1.0 } else { 1.0 };
        heard.player(PlayerAction::Walk, way, 0.8);
        let feet = heard.scene().player.map(|player| player.feet);
        println!("the feet are at {feet:.2?}");
        heard.player(PlayerAction::Walk, 0.0, 0.3);
    }
    let panel = heard.scene().driving.clone();
    println!("the train goes {:?} km/h", panel.map(|panel| panel.speed));
    println!(
        "walked about in the cab: {stands}, from {:.1} s on",
        before as f64 / 96_000.0
    );
    let driven = heard.sound.len();
    heard.key(Command::HornLowActivate, Phase::Press);
    heard.pictures(1.0);
    heard.key(Command::HornLowActivate, Phase::Release);
    let play = heard.game.play().expect("somebody plays");
    play.camera.set_view(View::Orbit);
    heard.pictures(4.0);
    println!(
        "{scenery}: the loudest sample {} on the way and {} with the horn, the longest picture {:.1} ms, {:?}",
        heard.peak(0),
        heard.peak(driven),
        heard.worst * 1000.0,
        heard.game.sound().map(|sound| sound.audio.meters())
    );
    if let Some(folder) = std::env::var_os("RSZ_APP_SOUNDS") {
        let name = format!("{}_{vehicle}.wav", scenery.trim_end_matches(".scn"));
        let path = Path::new(&folder).join(name);
        std::fs::write(&path, rsz_audio::encode_wav(&heard.sound, 2, RATE)).expect("the file");
        println!("written: {}", path.display());
    }
    Some(heard)
}

#[test]
fn testowo_is_heard_in_the_game() {
    let world = own_world().expect("our own world");
    let Some(mut heard) = play(&world, "testowo_jazda.scn", "TEK4-007", 20.0) else {
        return;
    };
    assert!(heard.peak(0) > 1000, "{}", heard.peak(0));
    let scene = std::sync::Arc::clone(heard.game.play().expect("somebody plays").scene());
    let noises = scene.noises.as_ref().expect("somebody listens");
    assert!(noises.cabs.first().is_some_and(|cab| cab.own) && !noises.vehicles.is_empty());
}

#[test]
#[ignore = "needs the game in RSZ_MASZYNA_DIR"]
fn an_installation_is_heard_in_the_game() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    for (scenery, vehicle) in [("td.scn", "EP07-424"), ("zwierzyniec_sm42.scn", "6DG-1204")] {
        if let Some(heard) = play(Path::new(&game), scenery, vehicle, 90.0) {
            assert!(heard.peak(0) > 1000, "{scenery}: {}", heard.peak(0));
        }
    }
}
