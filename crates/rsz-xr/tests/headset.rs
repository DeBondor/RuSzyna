// SPDX-License-Identifier: MPL-2.0
//! Integration tests for `rsz-xr`: no-loader discovery, pose-file playback, cab controller input,
//! session loss, headset removal, and two-eye stereo rendering with `rsz-render`.
//!
//! No test ever loads a system OpenXR loader or starts a real headset runtime.

use glam::{DMat4, DQuat, DVec3, Vec3};
use rsz_core::Pose;
use rsz_input::xr::{Hand, XrButton, XrInput};
use rsz_input::{Action, Command, Phase, PlayerAction};
use rsz_render::frame::Instance;
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::mesh::{MeshVertex, PreparedModel};
use rsz_render::{Frame, Gpu, GpuOptions, PreparedTexture, Quality, Renderer, Settings};
use rsz_xr::{
    Availability, Eye, HapticPulse, Headset, MockHeadset, OpenXrHeadset, PoseScript, SessionState,
    UnavailableReason, XrError, pointer_ray_mesh, probe_in_dir,
};

#[test]
fn no_loader_found_in_empty_directory() {
    let empty = tempfile::tempdir().expect("tempdir");
    let avail = probe_in_dir(empty.path());
    assert!(
        matches!(
            avail,
            Availability::Unavailable(UnavailableReason::LoaderNotFound { .. })
        ),
        "expected LoaderNotFound, got {avail:?}"
    );

    if let Ok(gpu) = Gpu::headless(&GpuOptions::default()) {
        let opened = OpenXrHeadset::open_from_dir(&gpu, empty.path());
        assert!(matches!(opened, Err(UnavailableReason::LoaderNotFound { .. })));
    }
}

#[test]
fn pose_file_playback_recenter_seat_height_controllers_taken_off_and_lost() {
    let dir = tempfile::tempdir().expect("tempdir");
    let script_path = dir.path().join("cab_session.json");
    let json = r#"{
        "system_name": "Cab Simulator Test HMD",
        "eye_sizes": [[1280, 1280], [1280, 1280]],
        "fov": [
            {"left_deg": -52.0, "right_deg": 44.0, "down_deg": -48.0, "up_deg": 46.0},
            {"left_deg": -44.0, "right_deg": 52.0, "down_deg": -48.0, "up_deg": 46.0}
        ],
        "hidden_area": [
            {"vertices": [[-1.0, -1.0], [-0.8, -1.0], [-1.0, -0.8]], "indices": [0, 1, 2]},
            {"vertices": [[1.0, -1.0], [1.0, -0.8], [0.8, -1.0]], "indices": [0, 1, 2]}
        ],
        "period_ns": 11111111,
        "frames": [
            {
                "display_time_ns": 1000000000,
                "state": "focused",
                "head": {"position": [0.3, 1.2, -0.2], "yaw_deg": 90.0, "pitch_deg": 10.0},
                "ipd": 0.064,
                "controllers": [
                    {"connected": false},
                    {
                        "connected": true,
                        "aim": {"position": [0.4, 0.9, -0.5], "yaw_deg": 90.0},
                        "primary": true,
                        "secondary": false
                    }
                ]
            },
            {
                "display_time_ns": 1011111111,
                "state": "focused",
                "head": {"position": [0.3, 1.2, -0.2], "yaw_deg": 90.0, "pitch_deg": 10.0},
                "ipd": 0.064,
                "controllers": [
                    {"connected": false},
                    {
                        "connected": true,
                        "aim": {"position": [0.4, 0.9, -0.5], "yaw_deg": 90.0},
                        "primary": false,
                        "secondary": false,
                        "recenter": true
                    }
                ]
            },
            {
                "display_time_ns": 1022222222,
                "state": "taken_off",
                "head": {"position": [0.3, 1.2, -0.2], "yaw_deg": 90.0, "pitch_deg": 10.0},
                "ipd": 0.064,
                "controllers": [
                    {"connected": false},
                    {
                        "connected": true,
                        "aim": {"position": [0.4, 0.9, -0.5], "yaw_deg": 90.0},
                        "primary": true
                    }
                ]
            },
            {
                "display_time_ns": 1033333333,
                "state": "lost"
            }
        ]
    }"#;
    std::fs::write(&script_path, json).expect("write pose script");

    let mut hmd = MockHeadset::from_file(&script_path).expect("load pose script");
    assert_eq!(hmd.eye_info(Eye::Left).size, (1280, 1280));
    assert_eq!(hmd.hidden_area_mesh(Eye::Left).unwrap().triangle_count(), 1);
    assert_eq!(hmd.hidden_area_mesh(Eye::Right).unwrap().triangle_count(), 1);

    let mut xr_input = XrInput::new();

    // Frame 0: focused, right primary pressed over mainctrl:.
    let f0 = hmd.begin_frame().expect("frame 0");
    assert!(f0.should_render);
    assert_eq!(f0.state, SessionState::Focused);
    assert!((f0.eyes[0].pose.position.distance(f0.eyes[1].pose.position) - 0.064).abs() < 1e-6);
    assert!(f0.eyes[0].fov.left < f0.eyes[1].fov.left);

    let events0 = xr_input.update(0.011, f0.controllers);
    assert!(events0.is_empty());
    let pick = xr_input.take_pick_request().expect("pick request");
    assert_eq!((pick.hand, pick.button), (Hand::Right, XrButton::Primary));
    xr_input.picked(pick, Some("mainctrl:"));
    for (hand, cue) in xr_input.take_haptics() {
        hmd.vibrate(hand, HapticPulse::from(cue)).expect("vibrate");
    }
    assert_eq!(hmd.haptics_log().len(), 1);
    hmd.end_frame().expect("end frame 0");

    // Recenter and raise seat by 0.12 m.
    hmd.recenter();
    hmd.adjust_seat_height(0.12);
    assert!((hmd.seat_height() - 0.12).abs() < 1e-9);

    // Frame 1: head is now at (0, 0.12, 0) facing forward (-Z horizontal) with +10 deg pitch kept;
    // primary released and recenter button pressed.
    let f1 = hmd.begin_frame().expect("frame 1");
    assert!((f1.head.position - DVec3::new(0.0, 0.12, 0.0)).length() < 1e-6);
    let fwd = f1.head.rotation * DVec3::NEG_Z;
    assert!(fwd.x.abs() < 1e-6, "yaw must be cancelled: {fwd:?}");
    assert!((fwd.y - 10_f64.to_radians().sin()).abs() < 1e-6);

    let events1 = xr_input.update(0.011, f1.controllers);
    assert!(
        events1.iter().any(
            |e| e.action == Action::Command(Command::MasterControllerIncrease) && e.phase == Phase::Press
        )
    );
    assert!(
        events1
            .iter()
            .any(|e| e.action == Action::Command(Command::MasterControllerIncrease)
                && e.phase == Phase::Release)
    );
    assert!(
        events1
            .iter()
            .any(|e| e.action == Action::Player(PlayerAction::RecenterHead) && e.phase == Phase::Press)
    );
    hmd.end_frame().expect("end frame 1");

    // Frame 2: headset taken off -> should_render is false, buttons suppressed.
    let f2 = hmd.begin_frame().expect("frame 2");
    assert_eq!(f2.state, SessionState::TakenOff);
    assert!(!f2.should_render);
    assert!(!f2.controllers[1].primary);
    hmd.end_frame().expect("end frame 2");
    assert!(!hmd.submitted_frames()[2].rendered);

    // Frame 3: session lost -> returns XrError::SessionLost.
    let f3 = hmd.begin_frame();
    assert!(matches!(f3, Err(XrError::SessionLost(_))));
    assert!(hmd.state().is_lost());
}

#[test]
fn two_eye_stereo_render_with_rsz_render() {
    let Ok(gpu) = Gpu::headless(&GpuOptions::default()) else {
        // No graphics adapter on this runner; skip cleanly like rsz-render tests do.
        return;
    };

    let json = r#"{
        "system_name": "Stereo Render Test HMD",
        "eye_sizes": [[128, 128], [128, 128]],
        "fov": [
            {"left_deg": -45.0, "right_deg": 40.0, "down_deg": -42.0, "up_deg": 42.0},
            {"left_deg": -40.0, "right_deg": 45.0, "down_deg": -42.0, "up_deg": 42.0}
        ],
        "frames": [
            {
                "head": {"position": [0.0, 0.0, 0.0]},
                "ipd": 0.07
            }
        ]
    }"#;
    let script = PoseScript::parse(json).expect("valid script");
    let mut hmd = MockHeadset::with_gpu(script, &gpu);

    let mut renderer = Renderer::new(&gpu, Settings::of(Quality::Low));
    let tex = renderer.resources.texture("cab_bar", Role::Diffuse);
    renderer
        .resources
        .supply_texture(tex, PreparedTexture::plain([230, 50, 40, 255]));
    let mat = renderer.resources.material(MaterialDesc::of_texture(tex));

    // Place a tall red panel close in front so IPD produces clear stereo parallax between eyes.
    let corner = |x, y| MeshVertex {
        position: Vec3::new(x, y, 0.0),
        normal: Vec3::Z,
        ..MeshVertex::default()
    };
    let mut model = PreparedModel::default();
    model.add_mesh(
        &[
            corner(-0.15, -0.5),
            corner(0.15, -0.5),
            corner(0.15, 0.5),
            corner(-0.15, 0.5),
        ],
        &[0, 1, 2, 0, 2, 3],
        mat,
    );
    let model_id = renderer.resources.model("stereo_panel");
    renderer.resources.supply_model(model_id, model);

    // Also verify the pointer ray mesh builds cleanly into a PreparedModel.
    let ray_geo = pointer_ray_mesh();
    let ray_verts: Vec<MeshVertex> = ray_geo
        .positions
        .iter()
        .map(|&p| MeshVertex {
            position: Vec3::from_array(p),
            normal: Vec3::Y,
            ..MeshVertex::default()
        })
        .collect();
    let mut ray_model = PreparedModel::default();
    ray_model.add_mesh(&ray_verts, &ray_geo.indices, mat);
    let ray_id = renderer.resources.model("vr_pointer");
    renderer.resources.supply_model(ray_id, ray_model);

    let seat = Pose {
        position: DVec3::new(0.0, 1.5, 0.0),
        rotation: DQuat::IDENTITY,
    };
    let instances = [Instance::new(
        1,
        model_id,
        DMat4::from_translation(DVec3::new(0.0, 1.5, -1.2)),
    )];

    let frame_info = hmd.begin_frame().expect("begin frame");
    assert!(frame_info.should_render);
    let [left_cam, right_cam] = frame_info.eye_cameras(&seat, 0.05);
    let targets = hmd
        .acquire_targets()
        .expect("acquire targets")
        .expect("targets present");

    let left_frame = Frame {
        camera: left_cam,
        instances: &instances,
        cut: true,
        ..Frame::default()
    };
    let right_view = targets.right_extra_view(1, right_cam, true);
    let stats = renderer.render_views(&left_frame, &targets.target(Eye::Left), &[right_view]);
    assert_eq!(stats.counts.seen, 1);
    renderer.settle();
    hmd.end_frame().expect("end frame");

    assert_eq!(hmd.submitted_frames().len(), 1);
    assert!(hmd.submitted_frames()[0].rendered);

    // Read both rendered eye textures back and verify stereo parallax produced distinct images.
    let left_px = rsz_render::capture::read_texture(&gpu, hmd.eye_texture(Eye::Left).unwrap(), 4)
        .expect("read left eye");
    let right_px = rsz_render::capture::read_texture(&gpu, hmd.eye_texture(Eye::Right).unwrap(), 4)
        .expect("read right eye");
    assert_eq!(left_px.len(), 128 * 128 * 4);
    assert_ne!(
        left_px, right_px,
        "left and right stereo eyes must differ due to IPD and asymmetric FOV"
    );
}
