// SPDX-License-Identifier: MPL-2.0
//! What the system refuses to a process in the sandbox, asked by code of our own instead of a script: the program of
//! the tests starts itself in it.
#![allow(dead_code, unused_imports)]
// where there is no sandbox nothing can be started, and the compiler knows it
#![cfg_attr(
    not(any(windows, target_os = "linux")),
    allow(unreachable_code, unused_mut, unused_variables)
)]

#[path = "../src/sys/mod.rs"]
mod sys;

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::time::Duration;

use sys::{ProcessLimits, Started, Usage, inherit, seal, seal_for_good, start};

const LIMITS: ProcessLimits = ProcessLimits {
    memory: 256 << 20,
    time: Duration::from_secs(20),
    processor: 2000,
};

/// Starts this program again, in the sandbox.
fn start_child(limits: ProcessLimits, orders: &[&str]) -> Started {
    let program = std::env::current_exe().unwrap();
    let mut started = start(&program, &[OsStr::new("child")], limits, 1 << 20).unwrap();
    writeln!(started.input, "{}", orders.join("|")).unwrap();
    started
}

/// The other side: does what it is told and says what came of it.
fn child() {
    let mut inherited = inherit(&mut std::env::args().skip(1)).unwrap();
    let mut order = String::new();
    BufReader::new(&inherited.input).read_line(&mut order).unwrap();
    let mut parts = order.trim().split('|');
    let what = parts.next().unwrap();
    let mut say = |text: String| writeln!(inherited.output, "{text}").unwrap();
    if what == "spin" {
        loop {
            std::hint::spin_loop();
        }
    }
    seal(Path::new("")).unwrap();
    if what == "picture" {
        assert!(inherited.pictures.write(64, b"painted"));
        say("done".to_owned());
        return;
    }
    let (canary, tcp, udp) = (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
    );
    let mut attempts = |when: &str| {
        let soon = Duration::from_millis(500);
        let connected = TcpStream::connect_timeout(&tcp.parse().unwrap(), soon).map(|_| ());
        let sent = UdpSocket::bind("127.0.0.1:0")
            .and_then(|socket| socket.send_to(b"x", udp))
            .map(|_| ());
        let listening = TcpListener::bind("127.0.0.1:0").map(|_| ());
        // an address nobody has: it is for examples
        let outside = TcpStream::connect_timeout(&"192.0.2.1:80".parse().unwrap(), soon).map(|_| ());
        let read = std::fs::read(canary).map(|_| ());
        for (what, result) in [
            ("connect", connected),
            ("send", sent),
            ("listen", listening),
            ("outside", outside),
            ("read", read),
        ] {
            let result = result.map_err(|error| error.raw_os_error());
            say(format!("{when} {what} {result:?}"));
        }
    };
    // while only code of ours runs, a socket can be made, and nothing gets through it
    attempts("start");
    seal_for_good(Path::new(canary)).unwrap();
    attempts("later");
}

fn said(started: &mut Started) -> Vec<String> {
    let mut text = String::new();
    started.output.read_to_string(&mut text).unwrap();
    println!("{:?}", started.process.ending(Duration::from_secs(5)));
    text.lines().map(str::to_owned).collect()
}

fn no_connection_gets_out_of_the_sandbox() {
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let canary = folder.path().join("canary.txt");
    std::fs::write(&canary, "").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let datagrams = UdpSocket::bind("127.0.0.1:0").unwrap();
    datagrams.set_nonblocking(true).unwrap();
    let (tcp, udp) = (
        listener.local_addr().unwrap().to_string(),
        datagrams.local_addr().unwrap().to_string(),
    );
    let mut started = start_child(LIMITS, &["attempts", canary.to_str().unwrap(), &tcp, &udp]);
    let said = said(&mut started);
    println!("{said:#?}");
    assert_eq!(said.len(), 10);
    for when in ["start connect", "start outside", "start read"] {
        assert!(
            said.iter()
                .any(|line| line.starts_with(when) && line.contains("Err(")),
            "{said:#?}"
        );
    }
    // before the first script even that is over: access denied
    for what in ["connect", "send", "listen", "outside"] {
        assert!(
            said.contains(&format!("later {what} Err(Some(10013))")),
            "{said:#?}"
        );
    }
    assert!(said.contains(&"later read Err(Some(5))".to_owned()), "{said:#?}");
    assert!(listener.accept().is_err() && datagrams.recv(&mut [0; 4]).is_err());
}

fn a_picture_painted_in_the_sandbox_is_seen_outside() {
    let mut started = start_child(LIMITS, &["picture"]);
    started.pictures.provide(0, 4096).unwrap();
    assert_eq!(said(&mut started), ["done"]);
    let mut bytes = [0; 9];
    started.pictures.read(63, &mut bytes);
    assert_eq!(&bytes, b"\0painted\0");
    assert!(!started.pictures.write((1 << 20) - 3, b"four"));
    assert!(started.pictures.provide(1 << 20, 1).is_err());
}

fn a_process_which_uses_up_its_time_is_ended() {
    let limits = ProcessLimits {
        time: Duration::from_millis(300),
        ..LIMITS
    };
    let started = start_child(limits, &["spin"]);
    let begin = std::time::Instant::now();
    // the system looks now and then only
    let ending = started.process.ending(Duration::from_secs(15));
    println!(
        "{ending:?} after {:?}, {:?}",
        begin.elapsed(),
        started.process.usage()
    );
    assert!(ending.is_some());
    assert!(started.process.usage().time < Duration::from_secs(14));

    // one which is given more goes on
    let started = start_child(limits, &["spin"]);
    started
        .process
        .allow_time(Duration::from_secs(60), Usage::default())
        .unwrap();
    assert_eq!(started.process.ending(Duration::from_secs(4)), None);
    started.process.end();
    assert_eq!(
        started.process.ending(Duration::from_secs(5)).as_deref(),
        Some("it was ended")
    );
}

fn main() {
    if std::env::args().next_back().as_deref() == Some("child") {
        child();
        return;
    }
    if cfg!(not(any(windows, target_os = "linux"))) {
        println!("skipped: there is no sandbox for this system");
        return;
    }
    // without a harness the names given to `cargo test` are ours to look at
    let wanted: Vec<_> = std::env::args()
        .skip(1)
        .filter(|name| !name.starts_with('-'))
        .collect();
    let tests: [(&str, fn()); 3] = [
        (
            "no_connection_gets_out_of_the_sandbox",
            no_connection_gets_out_of_the_sandbox,
        ),
        (
            "a_picture_painted_in_the_sandbox_is_seen_outside",
            a_picture_painted_in_the_sandbox_is_seen_outside,
        ),
        (
            "a_process_which_uses_up_its_time_is_ended",
            a_process_which_uses_up_its_time_is_ended,
        ),
    ];
    for (name, test) in tests {
        if wanted.is_empty() || wanted.iter().any(|part| name.contains(part.as_str())) {
            // a panic ends the program with an error, which is what cargo looks at
            test();
            println!("test {name} ... ok");
        }
    }
}
