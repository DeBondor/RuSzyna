// SPDX-License-Identifier: MPL-2.0
//! Keys which once ended nowhere, in the whole game without its window: each is pressed as a player does, and what it is for has to
//! happen. Without a graphics card the tests pass with a word.

use rsz_app::camera::View;
use rsz_app::content::Wish;
use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::DVec3;
use rsz_input::{InputConfig, Key, KeyLayout};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;

struct Seat {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
}

impl Seat {
    /// At the controls of our own locomotive.
    fn take(layout: KeyLayout) -> Option<Self> {
        let gpu = Gpu::headless(&GpuOptions::default())
            .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
            .ok()?;
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::Low;
        let mut keys = InputConfig::default();
        keys.set_layout(layout);
        let setup = Setup {
            settings,
            settings_dir: None,
            keys,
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
                time: Some((10, 5)),
                simulated: true,
                ..Wish::default()
            },
            maker: Box::new(RunningMaker {
                vehicle: Some("TEK4-007".into()),
                ..RunningMaker::default()
            }),
            live_weather: false,
        };
        let game = Game::new(&gpu, setup, begin).expect("a game");
        let mut seat = Self {
            game,
            target: Offscreen::new(&gpu, 640, 360),
            gpu,
        };
        let start = std::time::Instant::now();
        while seat.game.progress() == Some(Progress::Loading) {
            seat.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 240, "the loading never ends");
        }
        assert_eq!(
            seat.game.progress(),
            Some(Progress::Playing),
            "{:?}",
            seat.game.fault()
        );
        seat.frames(30);
        assert!(seat.game.play().expect("it goes on").scene().drives, "one drives");
        Some(seat)
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), 1.0 / 60.0, &[]);
        }
    }

    fn hold(&mut self, keys: &[Key], frames: u32) {
        keys.iter()
            .for_each(|key| self.game.event(Event::Key(*key, true)));
        self.frames(frames);
        keys.iter()
            .rev()
            .for_each(|key| self.game.event(Event::Key(*key, false)));
        self.frames(2);
    }

    /// What is seen, without the interface. `RSZ_APP_PICTURES` names a folder which gets it.
    fn picture(&mut self, name: &str) -> Image {
        self.frames(1);
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("the picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            let png = image.to_png().expect("a png");
            std::fs::write(
                std::path::Path::new(&folder).join(format!("unread-{name}.png")),
                png,
            )
            .expect("a file");
        }
        image
    }

    /// The camera in the frame of the vehicle one sits in.
    fn eye(&mut self) -> DVec3 {
        let play = self.game.play().expect("it goes on");
        let shot = *play.shot();
        let id = play
            .scene()
            .cab
            .is_some()
            .then_some(shot.inside)
            .flatten()
            .or(shot.follows);
        let vehicle = play.scene().vehicle(id.expect("a vehicle")).expect("it is there");
        vehicle.motion.pose.to_local(shot.position)
    }

    fn view(&mut self) -> View {
        self.game.play().expect("it goes on").camera.view()
    }
}

/// The share of the pixels of two pictures which differ clearly.
fn change(one: &Image, other: &Image) -> f64 {
    let pairs = one
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(other.rgba.as_chunks::<4>().0);
    let differ = pairs.filter(|(one, other)| (0..3).any(|part| one[part].abs_diff(other[part]) > 24));
    differ.count() as f64 / f64::from(one.width * one.height)
}

#[test]
fn the_keys_of_the_camera_move_the_head_at_the_controls() {
    for (layout, up, down) in [
        (KeyLayout::Standard, Key::PageUp, Key::PageDown),
        (KeyLayout::Laptop, Key::BracketRight, Key::BracketLeft),
    ] {
        let Some(mut seat) = Seat::take(layout) else {
            return;
        };
        assert_eq!(seat.view(), View::Eyes);
        let start = seat.eye();
        let calm = seat.picture("calm");
        let low = seat.picture("low");
        seat.hold(&[up], 12);
        let high = seat.eye();
        let seen = seat.picture("high");
        let (calm, seen) = (change(&calm, &low), change(&low, &seen));
        assert!(
            seen > 0.1 && seen > 5.0 * calm,
            "{layout:?}: {calm} at rest, {seen} moved"
        );
        assert!(high.y - start.y > 0.1, "{layout:?}: {start} to {high}");
        seat.frames(30);
        assert!(seat.eye().distance(high) < 0.01, "it stays there");
        seat.hold(&[down], 12);
        assert!(high.y - seat.eye().y > 0.1, "{layout:?}: and down again");
        let before = seat.eye();
        seat.hold(&[Key::Left], 12);
        let aside = seat.eye();
        assert!(
            before.distance(aside) > 0.1 && (before.y - aside.y).abs() < 0.02,
            "{layout:?}: {before} to {aside}"
        );
        // nobody leaves the cab this way
        seat.hold(&[Key::Down], 600);
        let far = seat.eye();
        assert!(far.distance(start) < 4.0, "{layout:?}: {far}");
    }
}

#[test]
fn outside_the_same_keys_move_the_camera_up_and_the_wheel_magnifies() {
    let Some(mut seat) = Seat::take(KeyLayout::Standard) else {
        return;
    };
    let zoom = |seat: &mut Seat| seat.game.play().expect("it goes on").camera.zoom();
    let far = seat.picture("far");
    seat.game.event(Event::Key(Key::LeftCtrl, true));
    for _ in 0..3 {
        seat.game.event(Event::Wheel(1.0));
        seat.frames(1);
    }
    seat.frames(30);
    let near = zoom(&mut seat);
    assert!(near > 1.5, "{near}");
    let seen = change(&far, &seat.picture("near"));
    assert!(seen > 0.1, "{seen}");
    for _ in 0..3 {
        seat.game.event(Event::Wheel(-1.0));
        seat.frames(1);
    }
    seat.game.event(Event::Key(Key::LeftCtrl, false));
    seat.frames(30);
    assert!(zoom(&mut seat) < 1.01);

    seat.game.play().expect("it goes on").camera.set_view(View::Front);
    seat.frames(5);
    let start = seat.eye();
    seat.hold(&[Key::PageUp], 30);
    let high = seat.eye();
    assert!(high.y - start.y > 0.2, "{start} to {high}");
    seat.hold(&[Key::PageUp, Key::LeftShift], 30);
    assert!(
        seat.eye().y - high.y > 1.5 * (high.y - start.y),
        "quicker with Shift"
    );
}
