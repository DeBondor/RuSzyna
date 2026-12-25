// SPDX-License-Identifier: MPL-2.0
//! Cab and interior shake in a running world: at rest, at ~80 km/h over joints, in a coach, with the setting off,
//! with head tracking, and with mouse picking in the cab.

use std::sync::Arc;

use rsz_app::camera::{CameraMan, Moves, View};
use rsz_app::content::files::{mount, own_world};
use rsz_app::content::footing::{ModelGrid, build, cell_of, chunk_id};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::world::runner::{Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::{Scene, VehicleScene, VehicleShake};
use rsz_app::world::{Act, Start, WorldMaker};
use rsz_core::Frame;
use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_input::{Command, HeadPose, InputEvent, Phase};

const ENGINE: &str = "TEK4-007";
const COACH: &str = "TWP2-011";

fn runner(scenery: &str, vehicle: &str) -> (Arc<Content>, Runner) {
    let game = own_world().expect("our own world");
    let files = mount(&game, None, None, false).expect("its files");
    let wish = Wish {
        scenery: scenery.into(),
        seed: 1,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
    let maker = RunningMaker {
        vehicle: Some(vehicle.to_owned()),
        ..RunningMaker::default()
    };
    let made = Box::new(maker)
        .make(&content, &Watch::default())
        .expect("a world");
    let start = made.start;
    let mut runner = Runner::new(made.world, start);
    let around = match start {
        Start::OnFoot { position, .. } => position,
        Start::As(state) => state.position,
        Start::Cab(id, _) => runner.scene().vehicle(id).expect("it").motion.pose.position,
    };
    let grid = ModelGrid::new(&content.places.models);
    let middle = cell_of(around);
    for x in -1..=1 {
        for z in -1..=1 {
            let cell = (middle.0 + x, middle.1 + z);
            runner.order(Order::Ground(chunk_id(cell), build(&content, &grid, cell).chunk));
        }
    }
    let mut known = Vec::new();
    let scene = Arc::clone(runner.scene());
    let near = |vehicle: &&VehicleScene| vehicle.motion.pose.position.distance(around) < 120.0;
    for vehicle in scene.vehicles.iter().filter(near) {
        let kind = &vehicle.kind;
        if known.iter().any(|other| Arc::ptr_eq(other, kind)) {
            continue;
        }
        known.push(Arc::clone(kind));
        let form = rsz_app::stage::trains::form(&content, kind, None);
        runner.order(Order::Form(Arc::clone(kind), Arc::new(form)));
    }
    (content, runner)
}

fn go(runner: &mut Runner, seconds: f64) {
    let mut scenes = Vec::new();
    for _ in 0..(seconds * 20.0).round() as u32 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
    }
}

fn key(runner: &mut Runner, command: Command, phase: Phase) {
    runner.order(Order::Act(Act::Input(InputEvent::new(command, phase))));
}

fn vehicle<'s>(scene: &'s Scene, name: &str) -> &'s VehicleScene {
    scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("vehicle {name} not found"))
}

/// Follows the cab assistant until moving, then notches up until `target_kmh`.
fn accelerate_to(runner: &mut Runner, target_kmh: f64) -> f64 {
    let mut held: Option<Command> = None;
    let mut started = false;
    for _ in 0..800 {
        let panel = runner.scene().driving.clone().expect("the panel of a driver");
        if panel.speed >= target_kmh {
            if let Some(command) = held {
                key(runner, command, Phase::Release);
            }
            return panel.speed;
        }
        if panel.speed >= 15.0 {
            started = true;
        }
        if !started {
            let command = panel.advice.as_ref().and_then(|advice| advice.command);
            let wanted = command.filter(|(_, hold)| *hold).map(|(command, _)| command);
            if held != wanted {
                if let Some(command) = held {
                    key(runner, command, Phase::Release);
                }
                if let Some(command) = wanted {
                    key(runner, command, Phase::Press);
                }
                held = wanted;
            }
            if let Some((command, false)) = command {
                key(runner, command, Phase::Press);
                go(runner, 0.05);
                key(runner, command, Phase::Release);
            }
            go(runner, 0.25);
        } else {
            if let Some(command) = held.take() {
                key(runner, command, Phase::Release);
            }
            // pace notches smoothly with speed so the overload relay never trips (TEK4 has 25 notches)
            let target_notch = ((panel.speed / 3.0) as i32 + 4).clamp(1, 25);
            if panel.throttle[0] < target_notch {
                key(runner, Command::MasterControllerIncrease, Phase::Press);
                go(runner, 0.05);
                key(runner, Command::MasterControllerIncrease, Phase::Release);
            }
            key(runner, Command::AlerterAcknowledge, Phase::Press);
            go(runner, 0.05);
            key(runner, Command::AlerterAcknowledge, Phase::Release);
            go(runner, 0.3);
        }
    }
    runner.scene().driving.as_ref().map_or(0.0, |panel| panel.speed)
}

#[test]
fn running_world_cab_shake_at_rest_at_speed_in_coach_and_when_off() {
    let (_, mut runner) = runner("testowo_jazda.scn", ENGINE);
    assert!(!runner.is_waiting(), "seated in the cab");

    let mut cam_on = CameraMan::default();
    let mut cam_off = CameraMan::default();
    cam_off.set_cab_shake(0.0);

    // 1. At rest: zero camera movement and zero tilt.
    go(&mut runner, 2.0);
    {
        let scene = Arc::clone(runner.scene());
        let own = vehicle(&scene, ENGINE);
        assert_eq!(own.shake, VehicleShake::default());
        let s_on = cam_on.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.05, &|_, _| {
            f64::INFINITY
        });
        let s_off = cam_off.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.05, &|_, _| {
            f64::INFINITY
        });
        assert_eq!(s_on.position, s_off.position);
        assert_eq!(s_on.rotation, s_off.rotation);
    }

    // 2. Drive to ~80 km/h over the 25 m rail joints of Testowo.
    let reached = accelerate_to(&mut runner, 78.0);
    assert!(
        reached >= 75.0,
        "expected train near 80 km/h, reached {reached:.1} km/h"
    );

    let mut max_disp = 0.0_f64;
    let mut max_angle = 0.0_f64;
    let mut peak_scene: Option<Arc<Scene>> = None;
    let mut scenes = Vec::new();
    for _ in 0..80 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
        let scene = Arc::clone(runner.scene());
        let s_on = cam_on.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.05, &|_, _| {
            f64::INFINITY
        });
        let s_off = cam_off.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.05, &|_, _| {
            f64::INFINITY
        });
        let disp = s_on.position.distance(s_off.position);
        let angle = s_on.rotation.angle_between(s_off.rotation);
        if disp > max_disp {
            max_disp = disp;
            peak_scene = Some(Arc::clone(&scene));
        }
        max_angle = max_angle.max(angle);

        // With setting at 0, camera matches a completely unshaken scene identically.
        let mut unshaken = Scene::clone(&scene);
        for v in &mut unshaken.vehicles {
            v.shake = VehicleShake::default();
        }
        let mut ref_cam = CameraMan::default();
        let s_ref = ref_cam.shoot(&unshaken, &Moves::default(), DVec2::ZERO, false, 0.05, &|_, _| {
            f64::INFINITY
        });
        assert_eq!(s_off.position, s_ref.position);
        assert_eq!(s_off.rotation, s_ref.rotation);
    }
    println!("at {reached:.1} km/h: {max_disp:.4} m, {max_angle:.4} rad");
    assert!(
        max_disp > 0.005 && max_disp < 0.1,
        "cab shake displacement out of C++ range: {max_disp} m"
    );
    assert!(
        max_angle > 0.001 && max_angle < 0.05,
        "cab shake angle out of C++ range: {max_angle} rad"
    );

    // 3. External views never shake even at the peak shaken frame.
    let shaken_scene = peak_scene.expect("captured a shaken scene");
    let mut unshaken_scene = Scene::clone(&shaken_scene);
    for v in &mut unshaken_scene.vehicles {
        v.shake = VehicleShake::default();
    }
    for view in [
        View::Front,
        View::Rear,
        View::Bogie,
        View::Orbit,
        View::Above,
        View::Coupling,
        View::Trackside,
        View::Free,
    ] {
        let mut a = CameraMan::default();
        let mut b = CameraMan::default();
        a.set_view(view);
        b.set_view(view);
        let sa = a.shoot(
            &shaken_scene,
            &Moves::default(),
            DVec2::ZERO,
            false,
            0.05,
            &|_, _| f64::INFINITY,
        );
        let sb = b.shoot(
            &unshaken_scene,
            &Moves::default(),
            DVec2::ZERO,
            false,
            0.05,
            &|_, _| f64::INFINITY,
        );
        assert_eq!(sa.position, sb.position, "external view {view:?} moved");
        assert_eq!(sa.rotation, sb.rotation, "external view {view:?} rotated");
    }

    // 4. Head tracking composes cleanly with cab shake, and at cab_shake = 0 only head tracking moves the eye.
    let head = HeadPose {
        offset: DVec3::new(0.08, 0.04, -0.03),
        yaw: 0.15,
        pitch: -0.05,
        roll: 0.02,
        ..HeadPose::default()
    };
    let head_rot = DQuat::from_mat3(&head.rotation());
    let shot_on = cam_on.shoot(
        &shaken_scene,
        &Moves::default(),
        DVec2::ZERO,
        false,
        0.05,
        &|_, _| f64::INFINITY,
    );
    let shot_off = cam_off.shoot(
        &shaken_scene,
        &Moves::default(),
        DVec2::ZERO,
        false,
        0.05,
        &|_, _| f64::INFINITY,
    );
    let tracked_on_pos = shot_on.position + shot_on.rotation * head.offset;
    let tracked_off_pos = shot_off.position + shot_off.rotation * head.offset;
    let tracked_on_rot = shot_on.rotation * head_rot;
    let tracked_off_rot = shot_off.rotation * head_rot;
    assert!(tracked_on_pos.distance(tracked_off_pos) > 0.0005);
    assert!(tracked_on_rot.angle_between(tracked_off_rot) > 0.0001);
    // With cab_shake = 0, tracked pose equals pure head tracking over the unshaken cab.
    let base_ref = cam_on.shoot(
        &unshaken_scene,
        &Moves::default(),
        DVec2::ZERO,
        false,
        0.05,
        &|_, _| f64::INFINITY,
    );
    assert_eq!(
        tracked_off_pos,
        base_ref.position + base_ref.rotation * head.offset
    );
    assert_eq!(tracked_off_rot, base_ref.rotation * head_rot);

    // 5. Standing inside the coach TWP2-011 while the train rolls also feels shake, and setting 0 disables it.
    let coach_id = vehicle(&shaken_scene, COACH).id;
    runner.order(Order::Place {
        frame: Frame::Vehicle(coach_id),
        position: DVec3::new(0.0, 1.3, 0.0),
        yaw: 0.0,
    });
    go(&mut runner, 0.2);
    let mut coach_disp = 0.0_f64;
    for _ in 0..60 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
        let scene = Arc::clone(runner.scene());
        assert_eq!(
            scene.player.expect("player").frame,
            Frame::Vehicle(coach_id),
            "standing inside the coach"
        );
        let s_on = cam_on.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.05, &|_, _| {
            f64::INFINITY
        });
        let s_off = cam_off.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.05, &|_, _| {
            f64::INFINITY
        });
        coach_disp = coach_disp.max(s_on.position.distance(s_off.position));
    }
    println!("in the coach: {coach_disp:.4} m");
    assert!(
        coach_disp > 0.005 && coach_disp < 0.1,
        "coach passenger shake displacement out of range: {coach_disp} m"
    );
}

#[test]
fn mouse_picking_in_cab_hits_controls_where_the_shaken_eye_sees_them() {
    use rsz_app::game::{Begin, Game, Progress, Setup};
    use rsz_app::world::Thing;
    use rsz_input::InputConfig;
    use rsz_launcher_core::folders::Folders;
    use rsz_launcher_core::run::SafeMode;
    use rsz_launcher_core::settings::{Quality, Settings};
    use rsz_render::capture::Offscreen;
    use rsz_render::{Gpu, GpuOptions};

    let Ok(gpu) = Gpu::headless(&GpuOptions::default()) else {
        eprintln!("no headless GPU, skipping cab picking check");
        return;
    };
    let home = tempfile::tempdir().expect("tempdir");
    let folders = Folders::at(home.path()).expect("folders");
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Medium;
    let setup = Setup {
        settings,
        settings_dir: Some(folders.settings.clone()),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: Some(folders.cache.clone()),
        pictures: Some(folders.data.clone()),
        system_language: Some("en_GB".into()),
        sound: false,
        threaded: false,
    };
    let world = own_world().expect("our own world");
    let begin = Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish: Wish {
            scenery: "testowo_jazda.scn".into(),
            seed: 1,
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            vehicle: Some(ENGINE.to_owned()),
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let mut game = Game::new(&gpu, setup, begin).expect("game");
    let target = Offscreen::new(&gpu, 640, 360);
    while game.progress() == Some(Progress::Loading) {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(game.progress(), Some(Progress::Playing));
    for _ in 0..400 {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
        let waiting = game.play().map_or(0, |play| play.stage.progress().1);
        let busy = game.renderer().resources.holdings().busy;
        if waiting == 0 && !busy {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    let play = game.play().expect("playing");
    let base_scene = Arc::clone(play.scene());
    let own = vehicle(&base_scene, ENGINE);

    // Find a control in the cab that the unshaken eye can pick cleanly.
    let candidates = [
        "mainctrl_bt",
        "dirkey_bt",
        "brake_bt",
        "localbrake_bt",
        "horn_bt",
        "pantfront_bt",
        "battery_bt",
    ];
    let mut found: Option<(String, DVec3)> = None;
    for name in candidates {
        if let Some(corners) = play.stage.control_box(own, name) {
            let center = corners.iter().copied().sum::<DVec3>() / 8.0;
            found = Some((name.to_owned(), center));
            break;
        }
    }
    // Fall back to scanning rays across the desk if none of the known names matched.
    let (control_name, hit_point) = found.unwrap_or_else(|| {
        let eye = play.shot().position;
        let rot = play.shot().rotation;
        for iy in -12..=4 {
            for ix in -12..=12 {
                let ray = (rot * DVec3::new(f64::from(ix) * 0.06, f64::from(iy) * 0.06, -1.0)).normalize();
                if let Some(picked) = play.stage.pick(&base_scene, eye, ray, Some(own.id))
                    && let Thing::Control(_, name) = picked.thing
                {
                    return (name.to_string(), picked.point);
                }
            }
        }
        panic!("no pickable control found in TEK4-007 cab");
    });

    // Apply a strong cab shake (both offset and roll/pitch) to a copy of the scene.
    let mut shaken = Scene::clone(&base_scene);
    for v in &mut shaken.vehicles {
        if v.id == own.id {
            v.shake = VehicleShake {
                offset: DVec3::new(0.03, -0.02, 0.015),
                roll: 0.06,
                pitch: 0.04,
            };
        }
    }
    let mut cam = CameraMan::default();
    let shot = cam.shoot(&shaken, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
        f64::INFINITY
    });
    assert_ne!(shot.position, play.shot().position);

    // Project the hit point through the shaken camera (where the player sees it) and reconstruct the ray.
    let local_view = shot.rotation.inverse() * (hit_point - shot.position);
    assert!(local_view.z < 0.0, "control should be in front of the shaken eye");
    let ray = (shot.rotation * local_view).normalize();
    let picked = play
        .stage
        .pick(&shaken, shot.position, ray, shot.inside)
        .expect("shaken ray should hit the control");
    assert_eq!(
        picked.thing,
        Thing::Control(own.id, control_name.into()),
        "mouse ray through shaken camera must hit the seen control"
    );
}
