// SPDX-License-Identifier: MPL-2.0
//! Tests for DiagnosticChannel, Subject, non-blocking waits, InputScript, and protocol proptests.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use rsz_diagnostics::{
    ChannelConfig, DiagnosticChannel, InputScript, MouseButton, ScreenshotOutcome, hold_of, parse_key,
    parse_request,
};
use rsz_input::{Command, Key};
use serde_json::Value;

mod common;
use common::{ActionLog, FakeSubject, connect, read_line_with_pump, send_and_pump};

#[test]
fn full_protocol_roundtrip_over_channel() {
    let mut channel =
        DiagnosticChannel::open(ChannelConfig::new(0, Some("secret".to_owned()))).expect("open");
    let mut subject = FakeSubject::new();
    subject.state.camera = [f64::NAN, 3.0, f64::INFINITY];

    let mut client = connect(channel.port());
    client.write_all(b"auth secret\n").expect("auth");
    let mut reader = BufReader::new(client.try_clone().expect("clone"));
    let mut auth_reply = String::new();
    reader.read_line(&mut auth_reply).expect("auth reply");
    assert_eq!(auth_reply, "{\"ok\":true}\n");

    // state sanitizes NaN/Inf and returns window/camera/simulation/vehicle/frame_times
    let state = send_and_pump(&mut channel, &mut subject, &mut client, "state");
    assert_eq!(state["window"], serde_json::json!([1280, 720]));
    assert_eq!(state["camera"], serde_json::json!([0.0, 3.0, 0.0]));
    assert_eq!(state["vehicle"]["name"], "EP07-1001");
    assert_eq!(state["simulation"]["scenery"], "testowo");
    assert_eq!(state["frame_times"]["fps"], 60.0);

    // dedicated queries
    let veh = send_and_pump(&mut channel, &mut subject, &mut client, "vehicle");
    assert_eq!(veh["vehicle"]["line_voltage"], 3000.0);
    let sim = send_and_pump(&mut channel, &mut subject, &mut client, "simulation");
    assert_eq!(sim["simulation"]["vehicle_count"], 3);
    let times = send_and_pump(&mut channel, &mut subject, &mut client, "frame_times");
    assert_eq!(times["frame_times"]["passes"][0]["name"], "shadows");
    let val = send_and_pump(
        &mut channel,
        &mut subject,
        &mut client,
        "value vehicle.brake_pipe_bar",
    );
    assert_eq!(val["value"], 5.0);
    let missing = send_and_pump(&mut channel, &mut subject, &mut client, "value nope.key");
    assert!(missing.get("error").is_some());

    // log query with filter
    let log_all = send_and_pump(&mut channel, &mut subject, &mut client, "log 10");
    assert_eq!(log_all["lines"].as_array().unwrap().len(), 3);
    let log_warn = send_and_pump(&mut channel, &mut subject, &mut client, "log 10 warn");
    assert_eq!(log_warn["lines"].as_array().unwrap().len(), 1);
    assert!(log_warn["lines"][0].as_str().unwrap().contains("brake pressure"));

    // screenshot variants: Saved and Png
    subject.screenshot_mode = ScreenshotOutcome::Saved(PathBuf::from("C:/shots/test.png"));
    let shot_saved = send_and_pump(&mut channel, &mut subject, &mut client, "screenshot");
    assert_eq!(shot_saved["path"], "C:/shots/test.png");
    subject.screenshot_mode = ScreenshotOutcome::Png(vec![1, 2, 3, 4]);
    let shot_png = send_and_pump(&mut channel, &mut subject, &mut client, "screenshot");
    assert_eq!(shot_png["png_base64"], "AQIDBA==");

    // mouse in driver mode auto-enables picking (Shift+Alt), then moves
    assert!(!subject.state.picking);
    let moved = send_and_pump(&mut channel, &mut subject, &mut client, "mouse 320 240");
    assert_eq!(moved["ok"], true);
    assert!(subject.state.picking);
    assert_eq!(subject.state.cursor, [320, 240]);
    assert!(channel.holds_mouse());

    // button, wheel, key, type, softcursor, leave
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "button right press")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "button right release")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "wheel -2.5")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "tap f5")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "type zażółć gęślą")["ok"],
        true
    );
    assert!(
        subject
            .actions
            .contains(&ActionLog::TypeText("zażółć gęślą".to_owned()))
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "softcursor 1")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "leave")["ok"],
        true
    );

    // simulation command + camera + quit
    assert_eq!(
        send_and_pump(
            &mut channel,
            &mut subject,
            &mut client,
            "command mastercontrollerincrease 1 0 tap"
        )["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "camera 100 5.5 -20")["ok"],
        true
    );
    assert_eq!(subject.state.camera, [100.0, 5.5, -20.0]);

    subject.state.mode = Some("menu".to_owned());
    let cam_err = send_and_pump(&mut channel, &mut subject, &mut client, "camera 0 0 0");
    assert!(cam_err["error"].as_str().unwrap().contains("driver mode"));

    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "quit")["ok"],
        true
    );
    assert!(subject.quit_called);
}

#[test]
fn lost_client_releases_only_its_own_holds_not_second_clients() {
    let mut channel = DiagnosticChannel::open(ChannelConfig::new(0, None)).expect("open");
    let mut subject = FakeSubject::new();
    subject.state.picking = true;

    let mut c1 = connect(channel.port());
    let mut c2 = connect(channel.port());

    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut c1, "press shift")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut c1, "button left press")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(
            &mut channel,
            &mut subject,
            &mut c1,
            "command independentbrakeincrease 0 0 press"
        )["ok"],
        true
    );
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut c2, "press ctrl")["ok"],
        true
    );
    assert_eq!(
        send_and_pump(
            &mut channel,
            &mut subject,
            &mut c2,
            "command trainbrakeincrease 0 0 press"
        )["ok"],
        true
    );

    subject.actions.clear();
    drop(c1);

    // Pump until disconnect releases propagate.
    let until = Instant::now() + Duration::from_secs(2);
    while subject.actions.len() < 3 && Instant::now() < until {
        channel.pump(&mut subject);
        thread::sleep(Duration::from_millis(5));
    }

    assert!(
        subject
            .actions
            .iter()
            .any(|a| matches!(a, ActionLog::Key(Key::LeftShift, false, _)))
    );
    assert!(
        subject
            .actions
            .iter()
            .any(|a| matches!(a, ActionLog::MouseButton(MouseButton::Left, false, _)))
    );
    assert!(subject.actions.iter().any(|a| matches!(
        a,
        ActionLog::Command(Command::IndependentBrakeIncrease, _, _, false)
    )));
    // Client 2's ctrl and trainbrake must NOT have been released!
    assert!(
        !subject
            .actions
            .iter()
            .any(|a| matches!(a, ActionLog::Key(Key::LeftCtrl, false, _)))
    );
    assert!(
        !subject
            .actions
            .iter()
            .any(|a| matches!(a, ActionLog::Command(Command::TrainBrakeIncrease, _, _, false)))
    );
}

#[test]
fn wait_condition_never_blocks_frame_and_resolves_when_met() {
    let mut channel = DiagnosticChannel::open(ChannelConfig::new(0, None)).expect("open");
    let mut subject = FakeSubject::new();

    let mut waiter = connect(channel.port());
    let mut other = connect(channel.port());

    waiter
        .write_all(b"wait vehicle.speed_kmh >= 50 5\n")
        .expect("write wait");

    // Pump a few frames until the waiter is registered.
    let until = Instant::now() + Duration::from_secs(2);
    while channel.pending_waiters() == 0 && Instant::now() < until {
        let t0 = Instant::now();
        channel.pump(&mut subject);
        assert!(t0.elapsed() < Duration::from_millis(100), "pump must not block");
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(channel.pending_waiters(), 1);

    // Other client is answered immediately while waiter is still pending!
    let state = send_and_pump(&mut channel, &mut subject, &mut other, "state");
    assert_eq!(state["window"], serde_json::json!([1280, 720]));
    assert_eq!(channel.pending_waiters(), 1);

    // Advance speed to meet the condition.
    subject.state.vehicle.as_mut().unwrap().speed_kmh = 52.5;
    let reply = read_line_with_pump(&mut channel, &mut subject, &waiter);
    let parsed: Value = serde_json::from_str(&reply).expect("json");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["matched"], true);
    assert_eq!(parsed["value"], 52.5);
    assert_eq!(channel.pending_waiters(), 0);
}

#[test]
fn wait_frames_and_wait_timeout() {
    let mut channel = DiagnosticChannel::open(ChannelConfig::new(0, None)).expect("open");
    let mut subject = FakeSubject::new();
    let mut client = connect(channel.port());

    // wait frames 3
    client.write_all(b"wait frames 3\n").expect("write");
    let reply = read_line_with_pump(&mut channel, &mut subject, &client);
    let parsed: Value = serde_json::from_str(&reply).expect("json");
    assert_eq!(parsed["matched"], true);

    // wait timeout (0.05 s)
    client
        .write_all(b"wait vehicle.speed_kmh >= 999 0.05\n")
        .expect("write");
    let reply = read_line_with_pump(&mut channel, &mut subject, &client);
    let parsed: Value = serde_json::from_str(&reply).expect("json");
    assert_eq!(parsed["error"], "wait timed out");
}

#[test]
fn mouse_hold_expires_after_five_seconds() {
    let mut channel = DiagnosticChannel::open(ChannelConfig::new(0, None)).expect("open");
    let mut subject = FakeSubject::new();
    subject.state.picking = true;
    let mut client = connect(channel.port());

    let t0 = Instant::now();
    client.write_all(b"mouse 10 20\n").expect("write");
    let until = Instant::now() + Duration::from_secs(2);
    while !channel.holds_mouse_at(t0) && Instant::now() < until {
        channel.pump_at(&mut subject, t0);
        thread::sleep(Duration::from_millis(2));
    }
    assert!(channel.holds_mouse_at(t0 + Duration::from_secs(4)));
    assert!(!channel.holds_mouse_at(t0 + Duration::from_secs(6)));
}

#[test]
fn auto_picking_keeps_shift_held_if_client_holds_shift() {
    let mut channel = DiagnosticChannel::open(ChannelConfig::new(0, None)).expect("open");
    let mut subject = FakeSubject::new();
    let mut client = connect(channel.port());

    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "press shift")["ok"],
        true
    );
    subject.actions.clear();

    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut client, "mouse 50 60")["ok"],
        true
    );
    assert!(subject.state.picking);
    // Shift must NOT have been released by auto-picking.
    assert!(
        !subject
            .actions
            .iter()
            .any(|a| matches!(a, ActionLog::Key(Key::LeftShift, false, _)))
    );
}

#[test]
fn scripted_input_file_format_and_timing() {
    let script_text = "\
# Self-test script comment\r\n\
\r\n\
log starting test\r\n\
mouse 100 200\r\n\
button left press\r\n\
wait 2\r\n\
button left release\r\n\
press ctrl\r\n\
tap c\r\n\
release ctrl\r\n\
type hello ąę\r\n\
screenshot\r\n\
quit\r\n\
";
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("selftest.txt");
    std::fs::write(&path, script_text).expect("write script");

    let mut script = InputScript::from_file(&path).expect("load script");
    assert_eq!(script.len(), 11);
    let mut subject = FakeSubject::new();

    // Frame 1: log, mouse, button left press, wait 2
    script.step(&mut subject);
    assert!(script.is_driving());
    assert!(
        subject
            .actions
            .contains(&ActionLog::WriteLog("SELFTEST starting test".to_owned()))
    );
    assert!(subject.actions.contains(&ActionLog::MouseMove(100.0, 200.0)));
    assert!(!subject.quit_called);

    // Frames 2 & 3: waiting 2 frames
    subject.actions.clear();
    script.step(&mut subject);
    assert!(subject.actions.is_empty());
    script.step(&mut subject);
    assert!(subject.actions.is_empty());

    // Frame 4: button release, ctrl+c, type, screenshot (sets wait = 3)
    script.step(&mut subject);
    assert!(subject.actions.contains(&ActionLog::Screenshot(false)));
    assert!(
        subject
            .actions
            .contains(&ActionLog::TypeText("hello ąę".to_owned()))
    );
    assert!(subject.actions.iter().any(|a| {
        matches!(
            a,
            ActionLog::Key(Key::C, true, mods) if mods.ctrl && !mods.shift
        )
    }));

    // 3 screenshot wait frames
    for _ in 0..3 {
        subject.actions.clear();
        script.step(&mut subject);
        assert!(subject.actions.is_empty());
    }

    // First encounter with quit logs "SELFTEST done" and waits 30 frames.
    script.step(&mut subject);
    assert!(!subject.quit_called);
    assert!(
        subject
            .actions
            .contains(&ActionLog::WriteLog("SELFTEST done".to_owned()))
    );

    for _ in 0..30 {
        script.step(&mut subject);
        assert!(!subject.quit_called);
    }

    // 31st frame after quit calls subject.quit().
    script.step(&mut subject);
    assert!(subject.quit_called);
    assert!(script.is_finished());
}

proptest! {
    #[test]
    fn protocol_and_script_parsers_never_panic_on_garbage(text in "\\PC{0,256}") {
        let _ = parse_request(&text);
        let _ = hold_of(&text);
        let _ = parse_key(&text);
        let _ = InputScript::parse(&text);
    }
}
