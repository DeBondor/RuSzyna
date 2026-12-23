// SPDX-License-Identifier: MPL-2.0
//! Tests of head tracking.

use super::*;
use proptest::prelude::*;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

const DT: f64 = 1.0 / 60.0;

/// Follows at once and exactly, apart from what a test changes.
fn exact() -> HeadSettings {
    HeadSettings {
        enabled: true,
        smoothing: 0.0,
        movement_dead_zone: 0.0,
        rotation_dead_zone: 0.0,
        ..HeadSettings::default()
    }
}

fn yaw(degrees: f64) -> HeadPose {
    HeadPose {
        yaw: degrees.to_radians(),
        ..HeadPose::default()
    }
}

/// The yaw in degrees after the pose has been there for a second.
fn settled(tracker: &mut HeadTracker, pose: HeadPose) -> f64 {
    let mut out = HeadPose::default();
    for _ in 0..60 {
        out = tracker.update(DT, Some(pose));
    }
    out.yaw.to_degrees()
}

fn assert_near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

#[test]
fn the_dead_zone_the_scale_and_the_limits_work_in_this_order() {
    let mut tracker = HeadTracker::new(HeadSettings {
        rotation_dead_zone: 2.0,
        rotation_scale: [3.0, 1.0, 1.0],
        rotation_limit: [60.0, 80.0, 45.0],
        ..exact()
    });
    for (raw, view) in [
        (1.9, 0.0),
        (-2.0, 0.0),
        (3.0, 3.0),
        (-12.0, -30.0),
        (50.0, 60.0),
        (-50.0, -60.0),
    ] {
        assert_near(settled(&mut tracker, yaw(raw)), view);
    }
    let mut tracker = HeadTracker::new(HeadSettings {
        movement_dead_zone: 0.01,
        movement_scale: [-1.0, 1.0, 1.0],
        movement_limit: [0.5, 0.1, 0.5],
        ..exact()
    });
    let pose = HeadPose {
        offset: DVec3::new(0.21, 0.3, -0.005),
        ..HeadPose::default()
    };
    settled(&mut tracker, pose);
    let out = tracker.update(DT, Some(pose)).offset;
    assert_near(out.x, -0.2);
    assert_near(out.y, 0.1);
    assert_near(out.z, 0.0);
}

#[test]
fn smoothing_does_not_depend_on_the_pictures_in_a_second() {
    let after = |pictures: u32| {
        let mut tracker = HeadTracker::new(HeadSettings {
            smoothing: 0.1,
            ..exact()
        });
        settled(&mut tracker, yaw(0.0));
        let mut out = HeadPose::default();
        for _ in 0..pictures {
            out = tracker.update(0.1 / f64::from(pictures), Some(yaw(30.0)));
        }
        out.yaw.to_degrees()
    };
    assert_near(after(3), after(30));
    assert_near(after(1), 30.0 * (1.0 - (-1.0f64).exp()));
}

#[test]
fn the_view_goes_to_the_middle_when_packets_stop_and_comes_back_without_a_jump() {
    let mut tracker = HeadTracker::new(exact());
    assert_near(settled(&mut tracker, yaw(40.0)), 40.0);
    // a gap shorter than the timeout changes nothing
    for _ in 0..25 {
        assert_near(tracker.update(DT, None).yaw.to_degrees(), 40.0);
    }
    assert!(tracker.is_tracking());
    let mut last = 40.0;
    let mut step = |tracker: &mut HeadTracker, news: Option<HeadPose>| {
        let now = tracker.update(DT, news).yaw.to_degrees();
        assert!((now - last).abs() < 2.0, "from {last} to {now}");
        last = now;
        now
    };
    for _ in 0..60 {
        step(&mut tracker, None);
    }
    assert!(!tracker.is_tracking());
    assert_near(step(&mut tracker, None), 0.0);
    // the head was turned meanwhile
    for _ in 0..60 {
        step(&mut tracker, Some(yaw(-40.0)));
    }
    assert!(tracker.is_tracking());
    assert_near(step(&mut tracker, Some(yaw(-40.0))), -40.0);
}

#[test]
fn the_middle_is_where_the_player_wants_it() {
    let mut tracker = HeadTracker::new(exact());
    settled(&mut tracker, yaw(170.0));
    tracker.recenter();
    assert_near(settled(&mut tracker, yaw(170.0)), 0.0);
    // on across the half turn
    assert_near(settled(&mut tracker, yaw(-175.0)), 15.0);
}

#[test]
fn nonsense_counts_as_silence() {
    let mut tracker = HeadTracker::new(exact());
    settled(&mut tracker, yaw(10.0));
    assert_near(tracker.update(DT, Some(yaw(f64::NAN))).yaw.to_degrees(), 10.0);
    assert_near(tracker.update(f64::NAN, None).yaw.to_degrees(), 10.0);
}

#[test]
fn a_joystick_is_found_by_its_name() {
    let axes = HeadAxes {
        device: "vJoy Device".into(),
        movement: [None, Some(PadAxis(1)), Some(PadAxis(7))],
        rotation: [Some(PadAxis(3)), None, None],
    };
    let mut pad = PadState {
        name: "vJoy".into(),
        axes: [(PadAxis(1), 0.25), (PadAxis(3), -0.5)].into(),
        ..PadState::default()
    };
    assert_eq!(axes.read(&[pad.clone()]), None);
    pad.name = "vJoy Device".into();
    let expected = HeadPose {
        offset: DVec3::new(0.0, 0.25, 0.0),
        yaw: -0.5,
        ..HeadPose::default()
    };
    assert_eq!(axes.read(&[PadState::default(), pad]), Some(expected));
}

#[test]
fn turning_left_and_up_looks_there() {
    let ahead = DVec3::NEG_Z;
    let left = yaw(90.0).rotation() * ahead;
    assert!((left - DVec3::NEG_X).length() < 1e-12, "{left}");
    let up = HeadPose {
        pitch: PI / 2.0,
        ..HeadPose::default()
    };
    assert!((up.rotation() * ahead - DVec3::Y).length() < 1e-12);
    let leaning = HeadPose {
        roll: PI / 2.0,
        ..HeadPose::default()
    };
    // the top of the head goes to the left
    assert!((leaning.rotation() * DVec3::Y - DVec3::NEG_X).length() < 1e-12);
}

fn listening(port: u16) -> HeadSettings {
    HeadSettings {
        source: HeadSource::OpenTrack {
            port,
            from_network: false,
        },
        ..exact()
    }
}

#[test]
fn opentrack_moves_the_view() {
    let mut tracking = HeadTracking::new(listening(0));
    assert_eq!(tracking.fault(), None);
    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let to = (Ipv4Addr::LOCALHOST, tracking.port().unwrap());
    let datagram = |yaw: f64| -> Vec<u8> {
        let numbers = [1.0, 2.0, 3.0, yaw, 0.0, 0.0];
        numbers.into_iter().flat_map(f64::to_le_bytes).collect()
    };
    let start = Instant::now();
    let mut pose = HeadPose::default();
    while (pose.yaw.to_degrees() - 20.0).abs() > 1e-9 {
        assert!(start.elapsed() < Duration::from_secs(10), "{pose:?}");
        // the newest counts, and rubbish does no harm
        sender.send_to(&datagram(-90.0), to).unwrap();
        sender.send_to(&datagram(20.0), to).unwrap();
        sender.send_to(&[7; 1000], to).unwrap();
        sender.send_to(b"hello", to).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        pose = tracking.poll(DT, &[]);
    }
    assert!(tracking.is_tracking());
    assert!((pose.offset - DVec3::new(0.01, 0.02, 0.03)).length() < 1e-9);
}

#[test]
fn a_port_in_use_is_told_and_tried_again() {
    let taken = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut tracking = HeadTracking::new(listening(port));
    assert!(tracking.fault().is_some_and(|f| f.contains(&port.to_string())));
    drop(taken);
    tracking.poll(1.0, &[]);
    assert!(tracking.fault().is_some());
    tracking.poll(RETRY, &[]);
    assert_eq!((tracking.fault(), tracking.port()), (None, Some(port)));
    // the same port again, with other settings
    tracking.set_settings(HeadSettings {
        source: HeadSource::OpenTrack {
            port,
            from_network: false,
        },
        smoothing: 0.2,
        ..exact()
    });
    assert_eq!(tracking.port(), Some(port));
    tracking.set_settings(HeadSettings::default());
    assert_eq!(tracking.port(), None);
    assert_eq!(tracking.poll(DT, &[]), HeadPose::default());
}

proptest! {
    #[test]
    fn the_view_stays_within_the_limits(
        news in proptest::collection::vec((proptest::option::of(proptest::array::uniform6(-20.0..20.0f64)), 0.0..1.0f64), 0..60),
    ) {
        let settings = HeadSettings::default();
        let mut tracker = HeadTracker::new(settings.clone());
        for (pose, dt) in news {
            let out = tracker.update(dt, pose.map(HeadPose::from_array)).to_array();
            for (value, limit) in out.iter().zip(settings.movement_limit) {
                prop_assert!(value.abs() <= limit + 1e-12);
            }
            for (value, limit) in out.iter().skip(3).zip(settings.rotation_limit) {
                prop_assert!(value.abs() <= limit.to_radians() + 1e-12);
            }
        }
    }
}
