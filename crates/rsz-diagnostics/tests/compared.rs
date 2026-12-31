// SPDX-License-Identifier: MPL-2.0
//! What the channel does as application/diagnosticchannel.cpp and application/scriptedinput.cpp do, and what a hostile tool can't.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::thread;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use rsz_diagnostics::{
    ChannelConfig, CompareOp, DiagnosticChannel, InputScript, MouseButton, Request, ScreenshotOutcome,
    parse_key, parse_request,
};
use rsz_input::{Command, Key};
use serde_json::{Value, json};

mod common;
use common::{ActionLog, FakeSubject, connect, send_and_pump};

fn open() -> (DiagnosticChannel, FakeSubject) {
    let channel = DiagnosticChannel::open(ChannelConfig::new(0, None)).expect("open");
    (channel, FakeSubject::new())
}

/// Pumps until something is so.
fn pump_until(
    channel: &mut DiagnosticChannel,
    subject: &mut FakeSubject,
    is_so: impl Fn(&DiagnosticChannel, &FakeSubject) -> bool,
) {
    let until = Instant::now() + Duration::from_secs(5);
    while !is_so(channel, subject) {
        assert!(Instant::now() < until, "it never came");
        channel.pump(subject);
        thread::sleep(Duration::from_millis(2));
    }
}

fn keys(subject: &FakeSubject) -> Vec<(Key, bool)> {
    let keys = subject.actions.iter().filter_map(|action| match action {
        ActionLog::Key(key, pressed, _) => Some((*key, *pressed)),
        _ => None,
    });
    keys.collect()
}

#[test]
fn what_a_lost_tool_held_is_let_go_in_the_order_of_the_original() {
    let (mut channel, mut subject) = open();
    subject.state.picking = true;
    let mut tool = connect(channel.port());
    for line in [
        "press shift",
        "command trainbrakeset 0.5 0 press",
        "button left",
        "press a",
        "command batteryenable 0 0 press",
        // let go by the tool itself
        "press b",
        "release b",
    ] {
        assert_eq!(
            send_and_pump(&mut channel, &mut subject, &mut tool, line)["ok"],
            true
        );
    }
    subject.actions.clear();
    drop(tool);
    pump_until(&mut channel, &mut subject, |_, subject| {
        !subject.actions.is_empty()
    });
    // sorted by what is held; commands go to the simulation at once, input after all requests of the frame
    let mut released = subject.actions.iter().map(|action| match action {
        ActionLog::Command(command, first, _, false) => format!("{command:?} {first}"),
        ActionLog::MouseButton(MouseButton::Left, false, modifiers) => format!("left {}", modifiers.shift),
        ActionLog::Key(key, false, modifiers) => format!("{key:?} {}", modifiers.shift),
        other => panic!("{other:?}"),
    });
    let expected = [
        format!("{:?} 0", Command::BatteryEnable),
        format!("{:?} 0.5", Command::TrainBrakeSet),
        "left true".to_owned(),
        "A true".to_owned(),
        "LeftShift false".to_owned(),
    ];
    assert!(released.by_ref().eq(expected), "{:?}", subject.actions);
}

#[test]
fn two_mouse_commands_in_one_frame_switch_the_picking_mode_on_once() {
    let (mut channel, mut subject) = open();
    let mut tool = connect(channel.port());
    tool.write_all(b"mouse 10 20\nbutton left\n").expect("write");
    // both are there before the first frame
    thread::sleep(Duration::from_millis(200));
    channel.pump(&mut subject);
    assert_eq!(
        keys(&subject),
        [
            (Key::LeftShift, true),
            (Key::LeftAlt, true),
            (Key::LeftAlt, false),
            (Key::LeftShift, false)
        ]
    );
    assert!(subject.state.picking);
    assert!(matches!(
        subject.actions.last(),
        Some(ActionLog::MouseButton(MouseButton::Left, true, _))
    ));
    assert!(
        subject
            .actions
            .contains(&ActionLog::WriteLog("SELFTEST mouse 10 20".to_owned()))
    );
}

#[test]
fn a_game_with_a_call_for_the_picking_mode_gets_no_keys_for_it() {
    let (mut channel, mut subject) = open();
    subject.picks_by_itself = true;
    let mut tool = connect(channel.port());
    send_and_pump(&mut channel, &mut subject, &mut tool, "wheel 1");
    assert!(subject.state.picking);
    assert_eq!(keys(&subject), []);

    // outside the cab nobody asks for it
    subject.state.picking = false;
    subject.state.mode = Some("menu".to_owned());
    send_and_pump(&mut channel, &mut subject, &mut tool, "wheel 1");
    assert!(!subject.state.picking);
}

#[test]
fn a_wait_for_frames_lasts_so_many_frames_and_never_for_good() {
    let (mut channel, mut subject) = open();
    let mut tool = connect(channel.port());
    tool.write_all(b"wait frames 3\n").expect("write");
    pump_until(&mut channel, &mut subject, |channel, _| {
        channel.pending_waiters() == 1
    });
    for left in [1, 1, 0] {
        channel.pump(&mut subject);
        assert_eq!(channel.pending_waiters(), left);
    }
    let mut reader = BufReader::new(tool.try_clone().expect("clone"));
    let mut line = String::new();
    reader.read_line(&mut line).expect("read");
    assert_eq!(line, "{\"matched\":true,\"ok\":true}\n");

    tool.write_all(b"wait frames 6000\n").expect("write");
    pump_until(&mut channel, &mut subject, |channel, _| {
        channel.pending_waiters() == 1
    });
    channel.pump_at(&mut subject, Instant::now() + Duration::from_secs(61));
    assert_eq!(channel.pending_waiters(), 0);
    line.clear();
    reader.read_line(&mut line).expect("read");
    assert!(line.contains("timed out"));
}

#[test]
fn a_wait_ends_with_its_connection_and_there_are_only_so_many() {
    let (mut channel, mut subject) = open();
    let mut tool = connect(channel.port());
    tool.write_all("wait picking == true 60\n".repeat(17).as_bytes())
        .expect("write");
    pump_until(&mut channel, &mut subject, |channel, _| {
        channel.pending_waiters() == 16
    });
    tool.shutdown(Shutdown::Write).expect("shutdown");
    pump_until(&mut channel, &mut subject, |channel, _| {
        channel.pending_waiters() == 0
    });
    let mut all = String::new();
    tool.read_to_string(&mut all).expect("read");
    let told: Vec<&str> = all.lines().collect();
    assert_eq!(told.len(), 17);
    assert!(
        told[..16]
            .iter()
            .all(|line| line.contains("closed during the wait"))
    );
    assert!(told[16].contains("too many pending waits"));
}

#[test]
fn a_tool_names_no_file_for_a_screenshot() {
    let (mut channel, mut subject) = open();
    let mut tool = connect(channel.port());
    let line = "screenshot ../../../Windows/evil.png";
    assert_eq!(
        send_and_pump(&mut channel, &mut subject, &mut tool, line),
        json!({ "ok": true })
    );
    assert_eq!(subject.actions, [ActionLog::Screenshot(true)]);
    subject.screenshot_error = Some("no folder for screenshots".to_owned());
    let refused = send_and_pump(&mut channel, &mut subject, &mut tool, "screenshot");
    assert_eq!(refused, json!({ "error": "no folder for screenshots" }));
    // RFC 4648, section 10
    subject.screenshot_error = None;
    for (bytes, text) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foobar", "Zm9vYmFy"),
    ] {
        subject.screenshot_mode = ScreenshotOutcome::Png(bytes.into());
        let shot = send_and_pump(&mut channel, &mut subject, &mut tool, "screenshot");
        assert_eq!(shot["png_base64"], text);
    }
}

#[test]
fn the_errors_are_those_of_the_original() {
    let (mut channel, mut subject) = open();
    let mut tool = connect(channel.port());
    subject.state.mode = Some("menu".to_owned());
    for (line, error) in [
        ("dance", "unknown command dance"),
        ("camera 1 2", "camera takes x y z"),
        ("camera 1 2 3", "camera works in the driver mode only"),
        ("command nope", "unknown simulation command nope"),
        (
            "command nope 1 x",
            "command takes numbers as its parameters, not 1 x",
        ),
        (
            "command batteryenable 0 0 hold",
            "command takes tap, press or release, not hold",
        ),
    ] {
        let reply = send_and_pump(&mut channel, &mut subject, &mut tool, line);
        assert_eq!(reply, json!({ "error": error }), "{line}");
    }
    assert_eq!(subject.actions, []);
}

#[test]
fn every_key_of_the_original_has_its_name() {
    let names = "0 1 2 3 4 5 6 7 8 9 - = a b c d e f g h i j k l m n o p q r s t u v w x y z backspace [ ] \\ ; ' enter , . / \
        space pause insert delete home end num_/ num_* num_- num_7 num_8 num_9 num_+ num_4 num_5 num_6 num_1 num_2 num_3 \
        num_enter num_0 num_. f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12 tab esc left right up down page_up page_down";
    for name in names.split_whitespace() {
        let key = parse_key(name).unwrap_or_else(|| panic!("no key {name}"));
        assert_eq!(key.name(), name);
    }
    for (name, key) in [
        ("ctrl", Key::LeftCtrl),
        ("shift", Key::LeftShift),
        ("alt", Key::LeftAlt),
        ("del", Key::Delete),
        ("`", Key::Backquote),
        ("A", Key::A),
        ("F5", Key::F5),
        ("f24", Key::F24),
    ] {
        assert_eq!(parse_key(name), Some(key), "{name}");
    }
    for name in ["", "f0", "f25", "f999", "mouse_left", "wheel_up", "\u{105}"] {
        assert_eq!(parse_key(name), None, "{name}");
    }
}

#[test]
fn a_word_is_compared_with_a_word_also_if_it_looks_like_a_number() {
    let number = json!(4024);
    assert!(CompareOp::Eq.matches(&json!("4024"), &number));
    assert!(CompareOp::Contains.matches(&json!("EU07-4024"), &number));
    assert!(CompareOp::Ne.matches(&json!("4025"), &number));
    assert!(!CompareOp::Eq.matches(&json!(4025), &number));
    assert!(!CompareOp::Lt.matches(&json!("1"), &number));
}

#[test]
fn a_script_says_what_was_wrong_and_goes_on() {
    let mut subject = FakeSubject::new();
    subject.state.mode = Some("menu".to_owned());
    let lines = "press nokey\ndance\nmouse 1\ncamera 1 2 3\nwait 1 for the doors\nleave\n";
    let mut script = InputScript::parse(lines).expect("parse");
    script.step(&mut subject);
    let told: Vec<&str> = subject.logs[3..].iter().map(String::as_str).collect();
    assert_eq!(
        told,
        [
            "SELFTEST press: unknown key nokey",
            "SELFTEST unknown command dance",
            "SELFTEST mouse: mouse takes x y",
            "SELFTEST camera failed: camera works in the driver mode only",
        ]
    );
    subject.actions.clear();
    script.step(&mut subject);
    assert_eq!(subject.actions, []);
    script.step(&mut subject);
    assert!(subject.actions.contains(&ActionLog::MouseEnter(false)));
    assert!(script.is_finished());
}

#[test]
fn a_script_file_has_a_limit_and_is_text() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("long.txt");
    std::fs::write(&path, "ą".repeat(600_000)).expect("write");
    let error = InputScript::from_file(&path).expect_err("too large");
    assert!(error.to_string().contains("too large"), "{error}");
    std::fs::write(&path, b"log za\xbf").expect("write");
    assert!(InputScript::from_file(&path).is_err());
    assert!(InputScript::parse(&"leave\n".repeat(10_001)).is_err());
}

#[test]
fn a_request_can_not_ask_for_too_much() {
    let wait = |line: &str| match parse_request(line) {
        Ok(Request::Wait(condition)) => Some(condition.timeout),
        _ => None,
    };
    assert_eq!(wait("wait mode == driver"), Some(Duration::from_secs(10)));
    assert_eq!(wait("wait mode == driver 1e300"), Some(Duration::from_secs(60)));
    for refused in ["-1", "nan", "inf"] {
        assert_eq!(wait(&format!("wait mode == driver {refused}")), None);
    }
    assert!(parse_request("wait frames 6000").is_ok());
    assert!(parse_request("wait frames 6001").is_err());
    let Ok(Request::Log { lines, .. }) = parse_request("log 99999999") else {
        panic!("no log");
    };
    assert_eq!(lines, 1000);
    for line in [
        "mouse nan 1",
        "wheel inf",
        "camera 1 2 1e999",
        "command batteryenable nan",
    ] {
        assert!(parse_request(line).is_err(), "{line}");
    }
    assert_eq!(parse_request("softcursor 2"), Ok(Request::SoftCursor(true)));
    assert_eq!(parse_request("softcursor 0"), Ok(Request::SoftCursor(false)));
}

fn hostile_line() -> impl Strategy<Value = String> {
    let word = prop::sample::select(vec![
        "state",
        "vehicle",
        "simulation",
        "frame_times",
        "value",
        "log",
        "screenshot",
        "mouse",
        "leave",
        "button",
        "wheel",
        "press",
        "release",
        "tap",
        "type",
        "softcursor",
        "command",
        "camera",
        "wait",
        "auth",
        "quit",
        "",
    ]);
    let rest = prop_oneof![
        "\\PC{0,40}",
        "(left|shift|frames|picking|batteryenable|mode) ?(==|<|press|release|0)? ?[-0-9.einfa]{0,12} ?[-0-9a-z]{0,6} ?(press|release)?",
        "[-0-9.eE]{0,30} [-0-9.eE]{0,30} [-0-9.eE]{0,30}",
    ];
    (word, rest).prop_map(|(word, rest)| format!("{word} {rest}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn whatever_a_tool_with_the_token_sends_each_line_has_one_answer(
        lines in prop::collection::vec(hostile_line(), 1..30),
    ) {
        let mut config = ChannelConfig::new(0, Some("tok".to_owned()));
        config.server.limits.max_requests_per_second = 0;
        let mut channel = DiagnosticChannel::open(config).expect("open");
        let mut subject = FakeSubject::new();
        let mut tool = connect(channel.port());
        let text = format!("auth tok\n{}\nvalue window.width\n", lines.join("\n"));
        tool.write_all(text.as_bytes()).expect("write");
        tool.shutdown(Shutdown::Write).expect("shutdown");
        let reading = thread::spawn(move || {
            let mut all = String::new();
            tool.read_to_string(&mut all).map(|_| all)
        });
        // every wait is over by the next frame
        let mut now = Instant::now();
        let until = now + Duration::from_secs(5);
        while !reading.is_finished() && Instant::now() < until {
            channel.pump_at(&mut subject, now);
            now += Duration::from_secs(100);
            thread::sleep(Duration::from_millis(1));
        }
        let all = reading.join().expect("reading").expect("read");
        let answers: Vec<Value> = all
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        prop_assert_eq!(answers.len(), lines.len() + 2);
        prop_assert_eq!(&answers[answers.len() - 1]["value"], &json!(1280));
        for (line, answer) in lines.iter().zip(&answers[1..]) {
            let is_right = parse_request(line).is_ok();
            prop_assert!(is_right || answer.get("error").is_some(), "{}: {}", line, answer);
        }
    }
}
