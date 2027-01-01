// SPDX-License-Identifier: MPL-2.0
//! Somebody walks against the barrier of a level crossing in the whole game: it stops them while it is down and lets them by while it is up.
//! Without a graphics card the test passes with a word.

use std::time::{Duration, Instant};

use rsz_app::content::Wish;
use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::play::Play;
use rsz_app::world::Act;
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::DVec3;
use rsz_input::{InputConfig, Key};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_sim::Action;
use rsz_sim::load::Content;

const FRAME: f64 = 1.0 / 30.0;
const SEED: u64 = 1;

struct Fixture {
    game: Game,
    target: Offscreen,
}

impl Fixture {
    fn go_on(&mut self, seconds: f64) {
        for _ in 0..(seconds / FRAME).round() as u32 {
            self.game.frame(&self.target.target(), FRAME, &[]);
        }
    }

    fn play(&mut self) -> &mut Play {
        self.game.play().expect("it is played")
    }

    fn feet(&mut self) -> DVec3 {
        self.play().scene().player.expect("somebody plays").feet
    }

    /// The middle of the boom of the barrier at a place, if it is down, and its way.
    fn boom(&mut self, gate: DVec3) -> Option<(DVec3, DVec3)> {
        let scene = std::sync::Arc::clone(self.play().scene());
        let (_, chunk) = scene
            .things
            .iter()
            .find(|(_, chunk)| chunk.origin().distance(gate) < 0.01)?;
        let corners = chunk
            .mesh()
            .triangles()
            .iter()
            .flat_map(|triangle| triangle.corners());
        let level = |corner: DVec3| DVec3::new(corner.x, 0.0, corner.z);
        let of_boom =
            corners.filter(|corner| (0.8..1.5).contains(&corner.y) && level(*corner).length() > 1.5);
        let tip = level(of_boom.max_by(|a, b| a.length().total_cmp(&b.length()))?);
        Some((gate + 0.6 * tip, tip.normalize()))
    }

    /// How far past the boom somebody gets who walks at it from 1.2 m before it \[m\].
    fn walked_past(&mut self, (middle, along): (DVec3, DVec3)) -> f64 {
        let ahead = DVec3::new(along.z, 0.0, -along.x);
        self.play()
            .go_to(middle - 1.2 * ahead + DVec3::Y * 0.3, ahead.x.atan2(ahead.z));
        self.go_on(1.0);
        self.game.event(Event::Key(Key::W, true));
        self.go_on(2.5);
        self.game.event(Event::Key(Key::W, false));
        (self.feet() - middle).dot(ahead)
    }
}

fn begin() -> Option<Fixture> {
    let gpu = Gpu::headless(&GpuOptions::default())
        .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
        .ok()?;
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Low;
    let setup = Setup {
        settings,
        settings_dir: None,
        lent: Vec::new(),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: None,
        pictures: None,
        system_language: Some("en_GB".into()),
        sound: false,
        threaded: false,
    };
    let world = own_world().expect("our own world");
    let begin = Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish: Wish {
            scenery: OWN_SCENERY.into(),
            seed: SEED,
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            on_foot: true,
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
    assert_eq!(game.progress(), Some(Progress::Playing), "{:?}", game.fault());
    Some(Fixture { game, target })
}

#[test]
fn a_barrier_stops_the_player_only_while_it_is_down() {
    let Some(mut fixture) = begin() else {
        return;
    };
    // the numbers of the events and the place of the barrier, as the game has them
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let wish = rsz_sim::load::Wish {
        scenery: OWN_SCENERY.into(),
        seed: SEED,
        ..rsz_sim::load::Wish::default()
    };
    let content = Content::load(files, &wish, &rsz_sim::load::Watch::new()).expect("it can be read");
    let model = content.model_names["te_prz_rogatka1"];
    let gate = content.places.models[model.index()].transform.w_axis.truncate();
    let launch = |fixture: &mut Fixture, name: &str| {
        let event = content.program.event(name).expect("it is there");
        fixture.play().act(Act::Do {
            action: Box::new(Action::Event(event)),
            afar: true,
        });
        // it waits up to 7 s and takes 10 s to turn
        fixture.go_on(19.0);
    };
    fixture.play().go_to(gate + DVec3::new(6.0, 0.5, 0.0), 0.0);
    launch(&mut fixture, "te_prz_ramie1_dol");
    let down = fixture.boom(gate).expect("it is down");
    let past = fixture.walked_past(down);
    assert!(past < 0.0, "{past} m past the boom");
    launch(&mut fixture, "te_prz_ramie1_gora");
    assert_eq!(fixture.boom(gate), None, "it is up again");
    let past = fixture.walked_past(down);
    assert!(past > 0.8, "{past} m past the boom");
}
