// SPDX-License-Identifier: MPL-2.0
//! End-to-end tests of the graphics driver crash guard in the running game and launcher.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_app::content::Wish;
use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::screens::{Ask, Menu, pause, settings};
use rsz_app::shell::guard::{CardGuard, DriverInfo, driver_id};
use rsz_app::shell::start::BUILD;
use rsz_app::ui::canvas::Rect;
use rsz_app::ui::{Id, NavKey, Ui, UiInput};
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::Vec2;
use rsz_input::InputConfig;
use rsz_launcher_core::date::Date;
use rsz_launcher_core::diagnosis::{Repair, Subject, diagnose, repair_files};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::{DriverGuard as DiskGuard, SafeMode};
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_launcher_core::system::{Card, Hardware};
use rsz_launcher_core::text::Language;
use rsz_render::capture::Offscreen;
use rsz_render::{DriverGuard, Gpu, GpuOptions};
use rsz_vfs::UserDir;

/// One GPU test at a time.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stand-in guard backed by the real on-disk `DriverGuard` that simulates a silent process death when `doomed` is prepared.
#[derive(Debug)]
struct DyingGuard {
    logs: UserDir,
    driver: String,
    doomed: &'static str,
    inner: Mutex<Option<DiskGuard>>,
    died: Mutex<Vec<String>>,
}

impl DyingGuard {
    fn new(logs: UserDir, driver: String, doomed: &'static str) -> Arc<Self> {
        let guard = DiskGuard::open(logs.clone(), &driver).expect("open guard");
        Arc::new(Self {
            logs,
            driver,
            doomed,
            inner: Mutex::new(Some(guard)),
            died: Mutex::new(Vec::new()),
        })
    }
}

impl DriverGuard for DyingGuard {
    fn run(&self, key: &str, make: &mut dyn FnMut()) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(guard) = inner.as_mut() else {
            return false;
        };
        if guard.is_crashed(key) {
            return false;
        }
        if key.starts_with(self.doomed) {
            // simulate a silent crash inside the driver: the attempt file stays on disk and preparation aborts
            let _ = self.logs.write(
                "driver_attempt.txt",
                format!("{}\t{key}\n", self.driver).as_bytes(),
            );
            self.died
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(key.to_owned());
            panic!("simulated driver crash on {key}");
        }
        matches!(
            guard.run(key, make),
            Ok(rsz_launcher_core::run::Outcome::Made(()))
        )
    }
}

fn begin_testowo() -> Begin {
    let world = own_world().expect("content/testowo, which is not in the repository");
    let wish = Wish {
        scenery: OWN_SCENERY.to_owned(),
        simulated: true,
        ..Wish::default()
    };
    Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish,
        maker: Box::new(RunningMaker::default()),
        live_weather: false,
    }
}

fn setup_high(folders: &Folders) -> Setup {
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::High;
    Setup {
        settings,
        settings_dir: Some(folders.settings.clone()),
        lent: Vec::new(),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: Some(folders.cache.clone()),
        pictures: None,
        system_language: Some("en".into()),
        sound: false,
        threaded: false,
    }
}

fn load_to_play(game: &mut Game, target: &Offscreen) {
    let started = std::time::Instant::now();
    while game.progress() == Some(Progress::Loading) {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
        assert!(started.elapsed().as_secs() < 120, "loading took too long");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(game.progress(), Some(Progress::Playing), "{:?}", game.fault());
}

#[test]
fn stand_in_guard_dies_in_one_effect_and_next_start_runs_without_it() {
    let _turn = turn();
    let probe = match Gpu::headless(&GpuOptions::default()) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("no graphics card for guard test: {error}");
            return;
        }
    };
    let info = probe.adapter.get_info();
    let driver_info = DriverInfo::of(&info);
    let os_driver = Some("1.0.0");
    let driver = driver_id(&driver_info, os_driver, BUILD);
    drop(probe);

    let home = tempfile::tempdir().expect("temp home");
    let folders = Folders::at(home.path()).expect("folders");
    let logs = folders.logs().expect("logs");

    // Two starts that "die" while preparing sky volume: first marks it suspect, second records the crash.
    for run in 0..2 {
        let dying = DyingGuard::new(logs.clone(), driver.clone(), "sky volume ");
        let options = GpuOptions {
            guard: Some(Arc::clone(&dying) as Arc<dyn DriverGuard>),
            ..GpuOptions::default()
        };
        let gpu = Gpu::headless(&options).expect("headless gpu");
        let setup = setup_high(&folders);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            Game::new(&gpu, setup, begin_testowo())
        }));
        assert!(
            outcome.is_err(),
            "run {run} should simulate a crash in sky volume"
        );
        let died = dying.died.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(
            died.iter().any(|key| key.starts_with("sky volume ")),
            "run {run}: {died:?}"
        );
    }

    // Third start with the real CardGuard: sky volume is left out, the game loads and plays cleanly.
    let guard = CardGuard::new(Some(logs.clone()), BUILD);
    let options = GpuOptions {
        guard: Some(Arc::clone(&guard) as Arc<dyn DriverGuard>),
        ..GpuOptions::default()
    };
    let gpu = Gpu::headless(&options).expect("headless gpu");
    guard.bind_with(&driver_info, os_driver);
    let mut game = Game::new(&gpu, setup_high(&folders), begin_testowo()).expect("game starts");
    game.set_guard(Arc::clone(&guard));
    assert!(
        game.left_out().contains(&"sky volume"),
        "expected sky volume left out, got {:?}",
        game.left_out()
    );

    let target = Offscreen::new(&gpu, 320, 180);
    load_to_play(&mut game, &target);
    for _ in 0..5 {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
    }
    let image = target.read(&gpu).expect("read rendered frame");
    assert!(
        image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 0 || px[1] > 0 || px[2] > 0),
        "frame should not be completely black"
    );

    // The launcher diagnosis reports the left-out effect by its human name in both languages, with one-press repair.
    let hardware = Hardware {
        cards: vec![Card {
            name: info.name.clone(),
            vendor: info.vendor,
            device: info.device,
            driver: os_driver.map(str::to_owned),
            ..Card::default()
        }],
        ..Hardware::default()
    };
    let subject = Subject {
        folders: &folders,
        game: None,
        store: None,
        program: None,
        hardware: &hardware,
        today: Date::parse("2026-12-25").expect("date"),
    };
    let diagnosis = diagnose(&subject).expect("diagnose");
    let finding = diagnosis
        .findings
        .iter()
        .find(|f| f.notice.message.key == "diagnosis.driver_crashes")
        .expect("diagnosis should report driver crash");
    assert!(
        finding.notice.message.en.contains("Clouds and fog in depth"),
        "{}",
        finding.notice.message.en
    );
    assert!(
        finding.notice.message.pl.contains("Chmury i mgła z głębią"),
        "{}",
        finding.notice.message.pl
    );
    assert_eq!(
        finding.repair.as_ref().map(|r| &r.repair),
        Some(&Repair::ForgetDriverCrashes)
    );

    // One press in the game (Pause or Settings button returns Ask::RetryEffects) brings the effect back at once.
    let mut ui = Ui::default();
    ui.set_look(Language::English, 1.0, 0.7);
    ui.begin(Vec2::new(1280.0, 720.0), UiInput::default(), 0.016);
    let _ = pause::show(
        &mut ui,
        "Testowo",
        &["15:33".to_owned()],
        pause::More {
            left_out: game.left_out(),
            ..pause::More::default()
        },
    );
    ui.end();
    ui.focus(Id::of("guard.retry"));
    ui.begin(
        Vec2::new(1280.0, 720.0),
        UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        },
        0.016,
    );
    let asked = pause::show(
        &mut ui,
        "Testowo",
        &["15:33".to_owned()],
        pause::More {
            left_out: game.left_out(),
            ..pause::More::default()
        },
    );
    ui.end();
    assert_eq!(asked, Some(Ask::RetryEffects));

    // Also verify Settings screen exposes the same one-press button when effects are left out.
    let mut s_ui = Ui::default();
    let mut s_state = settings::State::default();
    let sections = settings::all_sections(game.settings(), &[]);
    let room = Rect::new(228.0, 100.0, 484.0, 580.0);
    s_ui.begin(Vec2::new(1280.0, 720.0), UiInput::default(), 0.016);
    let _ = settings::show(
        &mut s_ui,
        room,
        &mut s_state,
        game.settings(),
        &sections,
        game.left_out(),
    );
    s_ui.end();
    s_ui.focus(Id::of("guard.retry"));
    s_ui.begin(
        Vec2::new(1280.0, 720.0),
        UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        },
        0.016,
    );
    let asked = settings::show(
        &mut s_ui,
        room,
        &mut s_state,
        game.settings(),
        &sections,
        game.left_out(),
    );
    s_ui.end();
    assert_eq!(asked, Some(Ask::RetryEffects));

    // Carrying out RetryEffects clears the on-disk record and restores the effect immediately.
    game.retry_effects();
    assert!(
        game.left_out().is_empty(),
        "left_out should be empty after retry: {:?}",
        game.left_out()
    );
    for _ in 0..3 {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
    }
    let after = diagnose(&subject).expect("diagnose after retry");
    assert!(
        !after
            .findings
            .iter()
            .any(|f| f.notice.message.key == "diagnosis.driver_crashes")
    );

    // Repair from the launcher works too.
    logs.write(
        "driver_crashes.txt",
        format!("{driver}\tparticles 0123456789abcdef\n").as_bytes(),
    )
    .expect("write crash");
    repair_files(&Repair::ForgetDriverCrashes, &folders).expect("repair");
    assert!(
        !diagnose(&subject)
            .expect("diagnose after launcher repair")
            .findings
            .iter()
            .any(|f| f.notice.message.key == "diagnosis.driver_crashes")
    );
    let _ = Menu::Settings;
}

#[test]
fn windscreen_water_crash_in_cab_is_reported_and_restored() {
    let _turn = turn();
    let probe = match Gpu::headless(&GpuOptions::default()) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("no graphics card for windscreen guard test: {error}");
            return;
        }
    };
    let info = probe.adapter.get_info();
    let driver_info = DriverInfo::of(&info);
    let os_driver = Some("1.0.0");
    let driver = driver_id(&driver_info, os_driver, BUILD);
    drop(probe);

    /// Fails only on the second distinct `"windscreen "` key (Water::new inside Windscreen::prepare).
    #[derive(Debug)]
    struct CabWaterCrash {
        logs: UserDir,
        driver: String,
        inner: Mutex<DiskGuard>,
        seen_set: Mutex<Option<String>>,
        water_key: Mutex<Option<String>>,
    }

    impl DriverGuard for CabWaterCrash {
        fn run(&self, key: &str, make: &mut dyn FnMut()) -> bool {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if inner.is_crashed(key) {
                return false;
            }
            if key.starts_with("windscreen ") {
                let mut seen = self.seen_set.lock().unwrap_or_else(PoisonError::into_inner);
                if seen.is_none() {
                    *seen = Some(key.to_owned());
                } else if seen.as_deref() != Some(key) {
                    let _ = self.logs.write(
                        "driver_attempt.txt",
                        format!("{}\t{key}\n", self.driver).as_bytes(),
                    );
                    *self.water_key.lock().unwrap_or_else(PoisonError::into_inner) = Some(key.to_owned());
                    panic!("simulated driver crash on windscreen water {key}");
                }
            }
            matches!(
                inner.run(key, make),
                Ok(rsz_launcher_core::run::Outcome::Made(()))
            )
        }
    }

    let begin_cab = || {
        let world = own_world().expect("content/testowo");
        let wish = Wish {
            scenery: OWN_SCENERY.to_owned(),
            simulated: true,
            ..Wish::default()
        };
        Begin {
            files: Box::new(move || mount(&world, None, None, false)),
            wish,
            maker: Box::new(RunningMaker {
                vehicle: Some("tek4-007".into()),
                ..RunningMaker::default()
            }),
            live_weather: false,
        }
    };

    let home = tempfile::tempdir().expect("temp home");
    let folders = Folders::at(home.path()).expect("folders");
    let logs = folders.logs().expect("logs");

    for run in 0..2 {
        let crash = Arc::new(CabWaterCrash {
            logs: logs.clone(),
            driver: driver.clone(),
            inner: Mutex::new(DiskGuard::open(logs.clone(), &driver).expect("open")),
            seen_set: Mutex::new(None),
            water_key: Mutex::new(None),
        });
        let options = GpuOptions {
            guard: Some(Arc::clone(&crash) as Arc<dyn DriverGuard>),
            ..GpuOptions::default()
        };
        let gpu = Gpu::headless(&options).expect("headless gpu");
        let target = Offscreen::new(&gpu, 256, 144);
        let setup = setup_high(&folders);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut game = Game::new(&gpu, setup, begin_cab()).expect("game");
            load_to_play(&mut game, &target);
            for _ in 0..30 {
                game.frame(&target.target(), 1.0 / 60.0, &[]);
            }
        }));
        assert!(result.is_err(), "run {run} should die inside windscreen water");
        assert!(
            crash
                .water_key
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some(),
            "run {run} should record the water key"
        );
    }

    // Third start with the real CardGuard: cab loads without crashing, reports windscreen left out, and one press restores it.
    let guard = CardGuard::new(Some(logs.clone()), BUILD);
    let options = GpuOptions {
        guard: Some(Arc::clone(&guard) as Arc<dyn DriverGuard>),
        ..GpuOptions::default()
    };
    let gpu = Gpu::headless(&options).expect("headless gpu");
    guard.bind_with(&driver_info, os_driver);
    let mut game = Game::new(&gpu, setup_high(&folders), begin_cab()).expect("game");
    game.set_guard(Arc::clone(&guard));
    let target = Offscreen::new(&gpu, 256, 144);
    load_to_play(&mut game, &target);
    for _ in 0..30 {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
    }
    assert!(
        game.left_out().contains(&"windscreen"),
        "expected windscreen left out after cab draw, got {:?}",
        game.left_out()
    );
    game.retry_effects();
    for _ in 0..5 {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
    }
    assert!(
        game.left_out().is_empty(),
        "expected windscreen restored after retry, got {:?}",
        game.left_out()
    );
}
