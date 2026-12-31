// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_diagnostic_server.cpp
//! Tests for DiagnosticServer: ported MaSzyna cases plus hostile-socket, auth, rate, and proptest checks.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use rsz_diagnostics::{DiagnosticRequest, DiagnosticServer, Limits, ServerConfig, generate_token, hold_of};

fn wait_for(server: &DiagnosticServer, count: usize) -> Vec<DiagnosticRequest> {
    let mut received = Vec::new();
    let until = Instant::now() + Duration::from_secs(5);
    while received.len() < count && Instant::now() < until {
        received.extend(server.take());
        if received.len() < count {
            thread::sleep(Duration::from_millis(5));
        }
    }
    received
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to loopback server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("write timeout");
    stream
}

fn read_line(stream: &TcpStream) -> String {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read reply line");
    line
}

// --- Ported from tests/unit/test_diagnostic_server.cpp ---

#[test]
fn lines_in_order_replies_to_their_sender_on_loopback_only() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    assert_ne!(server.port(), 0);

    let mut first = connect(server.port());
    let mut second = connect(server.port());

    first.write_all(b"state\r\nmouse 10 20\n").expect("write first");
    let of_first = wait_for(&server, 2);
    assert_eq!(of_first.len(), 2);
    assert_eq!(of_first[0].line, "state");
    assert_eq!(of_first[1].line, "mouse 10 20");

    second.write_all(b"screenshot\n").expect("write second");
    let of_second = wait_for(&server, 1);
    assert_eq!(of_second.len(), 1);
    assert_eq!(of_second[0].line, "screenshot");

    of_second[0].responder.send("two");
    of_first[0].responder.send("one");
    assert_eq!(read_line(&first), "one\n");
    assert_eq!(read_line(&second), "two\n");
}

#[test]
fn line_too_long_ends_its_connection_server_takes_next() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    {
        let mut socket = connect(server.port());
        let big = vec![b'x'; 100 * 1024];
        let _ = socket.write_all(&big);
    }
    let mut socket = connect(server.port());
    socket.write_all(b"state\n").expect("write state");

    let received = wait_for(&server, 2);
    assert_eq!(received.len(), 2);
    let closed_first = received[0].closed;
    let line = if closed_first { &received[1] } else { &received[0] };
    assert!(if closed_first {
        received[0].closed
    } else {
        received[1].closed
    });
    assert!(!line.closed);
    assert_eq!(line.line, "state");
}

#[test]
fn connection_closed_by_tool_is_handed_out_as_closed_after_its_lines() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    {
        let mut socket = connect(server.port());
        socket
            .write_all(b"command independentbrakeincrease 0 0 press\n")
            .expect("write");
    }
    let received = wait_for(&server, 2);
    assert_eq!(received.len(), 2);
    assert_eq!(received[0].line, "command independentbrakeincrease 0 0 press");
    assert!(!received[0].closed);
    assert!(received[1].closed);
}

#[test]
fn hold_of_what_line_holds_and_releases() {
    let key = hold_of("press shift").expect("key hold");
    assert_eq!(key.what, "key shift");
    assert_eq!(key.release, "release shift");
    assert!(key.pressed);

    let button = hold_of("button left release").expect("button release");
    assert_eq!(button.what, "button left");
    assert!(!button.pressed);

    let bare = hold_of("button right").expect("bare button");
    assert!(bare.pressed);
    assert_eq!(bare.release, "button right release");

    let command = hold_of("command trainbrakeset 0.5 0 press").expect("command hold");
    assert_eq!(command.what, "command trainbrakeset");
    assert_eq!(command.release, "command trainbrakeset 0.5 0 release");
    assert!(command.pressed);

    assert!(hold_of("tap alt").is_none());
    assert!(hold_of("mouse 10 20").is_none());
    assert!(hold_of("command batteryenable 0 0 tap").is_none());
    assert!(hold_of("command batteryenable").is_none());
}

#[test]
fn connection_speaking_http_is_closed_before_any_line() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut socket = connect(server.port());
    let _ = socket.write_all(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\nquit\n");
    let received = wait_for(&server, 1);
    assert_eq!(received.len(), 1);
    assert!(received[0].closed);
}

#[test]
fn each_connection_has_its_own_number() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut first = connect(server.port());
    first.write_all(b"state\n").expect("write first");
    let of_first = wait_for(&server, 1);

    let mut second = connect(server.port());
    second.write_all(b"state\n").expect("write second");
    let of_second = wait_for(&server, 1);

    assert_eq!(of_first.len(), 1);
    assert_eq!(of_second.len(), 1);
    assert_ne!(of_first[0].connection, of_second[0].connection);
}

#[test]
fn later_line_ending_as_http_is_ordinary_line() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut socket = connect(server.port());
    socket.write_all(b"state\ntext GET / HTTP/1.1\n").expect("write");
    let received = wait_for(&server, 2);
    assert_eq!(received.len(), 2);
    assert!(!received[1].closed);
    assert_eq!(received[1].line, "text GET / HTTP/1.1");
}

// --- Additional security, auth, rate limit, and hostile socket tests ---

#[test]
fn token_authentication_rejects_wrong_and_unauthenticated_clients() {
    let token = generate_token();
    assert_eq!(token.len(), 32);
    let server = DiagnosticServer::bind(ServerConfig::new(0, Some(token.clone()))).expect("bind");

    // Unauthenticated command is rejected and never reaches inbox.
    {
        let mut bad = connect(server.port());
        bad.write_all(b"state\n").expect("write");
        let reply = read_line(&bad);
        assert!(reply.contains("unauthorized"), "got: {reply}");
    }

    // Wrong token is rejected and never reaches inbox.
    {
        let mut bad = connect(server.port());
        bad.write_all(b"auth definitely-wrong\nstate\n").expect("write");
        let reply = read_line(&bad);
        assert!(reply.contains("unauthorized"), "got: {reply}");
    }

    // Valid token authenticates and lets commands through.
    let mut good = connect(server.port());
    good.write_all(format!("auth {token}\nstate\n").as_bytes())
        .expect("write auth + state");
    let auth_reply = read_line(&good);
    assert_eq!(auth_reply, "{\"ok\":true}\n");

    let received = wait_for(&server, 1);
    let non_closed: Vec<_> = received.into_iter().filter(|r| !r.closed).collect();
    assert_eq!(non_closed.len(), 1);
    assert_eq!(non_closed[0].line, "state");
    non_closed[0].responder.send("{\"ok\":true}");
    assert_eq!(read_line(&good), "{\"ok\":true}\n");
}

#[test]
fn rate_limit_throttles_flood_without_blocking_other_clients() {
    let mut config = ServerConfig::new(0, None);
    config.limits = Limits {
        max_requests_per_second: 1,
        burst: 2,
        ..Limits::default()
    };
    let server = DiagnosticServer::bind(config).expect("bind");

    let mut flooder = connect(server.port());
    flooder
        .write_all(b"state\nstate\nstate\nstate\n")
        .expect("write flood");

    // First two pass into inbox; remaining two get immediate rate-limit errors.
    let received = wait_for(&server, 2);
    assert_eq!(received.len(), 2);
    for req in &received {
        req.responder.send("{\"ok\":true}");
    }

    let mut reader = BufReader::new(flooder);
    let mut replies = Vec::new();
    for _ in 0..4 {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read reply");
        replies.push(line);
    }
    // in the order of the lines, though the refusals were ready first
    let refused: Vec<bool> = replies
        .iter()
        .map(|r| r.contains("rate limit exceeded"))
        .collect();
    assert_eq!(refused, [false, false, true, true], "replies: {replies:?}");

    // Another client has its own bucket and is unaffected.
    let mut other = connect(server.port());
    other.write_all(b"state\n").expect("write other");
    let other_reqs = wait_for(&server, 1);
    assert_eq!(other_reqs.len(), 1);
    other_reqs[0].responder.send("{\"ok\":true}");
    assert_eq!(read_line(&other), "{\"ok\":true}\n");
}

#[test]
fn max_connections_cap_drops_excess_and_accepts_again_after_close() {
    let mut config = ServerConfig::new(0, None);
    config.limits.max_connections = 2;
    let server = DiagnosticServer::bind(config).expect("bind");

    let mut c1 = connect(server.port());
    let mut c2 = connect(server.port());
    c1.write_all(b"state\n").expect("c1");
    c2.write_all(b"state\n").expect("c2");
    let active = wait_for(&server, 2);
    assert_eq!(active.len(), 2);

    // Third client should be closed by the server.
    let mut c3 = connect(server.port());
    let _ = c3.write_all(b"state\n");
    match c3.read(&mut [0u8; 16]) {
        Ok(read) => assert_eq!(read, 0, "an excess client is told nothing"),
        // a reset is an end as well; running out of time would mean that it was let in
        Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset, "{error}"),
    }

    drop(c1);
    let _ = wait_for(&server, 1); // closed notice for c1

    let mut c4 = connect(server.port());
    c4.write_all(b"state\n").expect("c4");
    let after = wait_for(&server, 1);
    assert!(after.iter().any(|r| !r.closed && r.line == "state"));
}

fn with_limits(limits: Limits) -> DiagnosticServer {
    let mut config = ServerConfig::new(0, None);
    config.limits = limits;
    DiagnosticServer::bind(config).expect("bind")
}

#[test]
fn a_tool_which_closed_its_sending_side_still_gets_its_replies() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut socket = connect(server.port());
    socket.write_all(b"state\nvehicle\n").expect("write");
    socket.shutdown(Shutdown::Write).expect("shutdown");
    let received = wait_for(&server, 3);
    assert_eq!(received.len(), 3);
    assert!(received[2].closed);
    received[0].responder.send("one");
    received[1].responder.send("two");
    let mut all = String::new();
    socket.read_to_string(&mut all).expect("read to the end");
    assert_eq!(all, "one\ntwo\n");
    // it's told of as closed once
    assert!(server.take().is_empty());
}

#[test]
fn replies_come_in_the_order_of_the_lines() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut socket = connect(server.port());
    socket.write_all(b"a\nb\nc\n").expect("write");
    let received = wait_for(&server, 3);
    for request in received.iter().rev() {
        request.responder.send(request.line.as_str());
        request.responder.send("a second reply is none");
    }
    let mut reader = BufReader::new(&socket);
    let mut lines = String::new();
    for _ in 0..3 {
        reader.read_line(&mut lines).expect("read");
    }
    assert_eq!(lines, "a\nb\nc\n");
}

#[test]
fn the_last_replies_go_out_when_the_server_ends() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut socket = connect(server.port());
    socket.write_all(b"quit\n").expect("write");
    let received = wait_for(&server, 1);
    received[0].responder.send("{\"ok\":true}");
    drop(server);
    assert_eq!(read_line(&socket), "{\"ok\":true}\n");
}

#[test]
fn a_reply_too_long_becomes_an_error_and_a_slow_reader_is_dropped() {
    let server = with_limits(Limits {
        max_outgoing_bytes: 1000,
        ..Limits::default()
    });
    let mut socket = connect(server.port());
    socket.write_all(b"state\n").expect("write");
    wait_for(&server, 1)[0].responder.send("x".repeat(1000));
    assert!(read_line(&socket).contains("too long"));

    // the first is never answered, so the replies to the others wait here, more of them than may
    socket.write_all(b"a\nb\nc\n").expect("write");
    let received = wait_for(&server, 3);
    assert_eq!(received.len(), 3);
    received[1].responder.send("y".repeat(600));
    received[2].responder.send("y".repeat(600));
    let end = wait_for(&server, 1);
    assert_eq!(end.len(), 1);
    assert!(end[0].closed);
}

#[test]
fn a_line_which_is_no_utf8_is_answered_and_the_next_one_is_read() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut socket = connect(server.port());
    socket.write_all(b"type za\xbf\nstate\r\r\n").expect("write");
    assert!(read_line(&socket).contains("UTF-8"));
    let received = wait_for(&server, 1);
    assert_eq!(received[0].line, "state");
}

#[test]
fn the_longest_line_is_that_of_the_original() {
    // 64 KiB with the line break
    for (letters, passes) in [(64 * 1024 - 1, true), (64 * 1024, false)] {
        let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
        let mut socket = connect(server.port());
        let mut line = vec![b'x'; letters];
        line.push(b'\n');
        let _ = socket.write_all(&line);
        let received = wait_for(&server, 1);
        assert_eq!(received.len(), 1);
        assert_eq!(!received[0].closed, passes);
        assert_eq!(received[0].line.len(), if passes { letters } else { 0 });
    }
}

#[test]
fn a_line_without_an_end_is_not_collected() {
    let server = with_limits(Limits {
        max_line_bytes: 100,
        ..Limits::default()
    });
    // the first one never ends though its tool stays, the second one ends just too late
    for text in ["x".repeat(100), "x".repeat(100) + "\n"] {
        let mut socket = connect(server.port());
        socket.write_all(text.as_bytes()).expect("write");
        let received = wait_for(&server, 1);
        assert_eq!(received.len(), 1);
        assert!(received[0].closed);
    }
}

#[test]
fn who_never_gives_the_token_makes_room() {
    let mut config = ServerConfig::new(0, Some("tok".to_owned()));
    config.limits.max_connections = 2;
    config.limits.auth_timeout = Duration::from_millis(200);
    let server = DiagnosticServer::bind(config).expect("bind");
    let mut silent = [connect(server.port()), connect(server.port())];
    let _ = silent[0].write_all(b"half a line");
    for socket in &mut silent {
        let mut rest = Vec::new();
        // closed by the server; with something unread the system may call it a reset
        let _ = socket.read_to_end(&mut rest);
        assert!(rest.is_empty());
    }
    let mut good = connect(server.port());
    good.write_all(b"auth tok\n").expect("write");
    assert_eq!(read_line(&good), "{\"ok\":true}\n");
    // and one who gave it may be silent for longer
    thread::sleep(Duration::from_millis(300));
    good.write_all(b"state\n").expect("write");
    assert!(wait_for(&server, 3).iter().any(|request| request.line == "state"));
}

#[test]
fn connections_while_the_game_loads_do_not_pile_up() {
    let server = with_limits(Limits {
        max_pending_requests: 4,
        ..Limits::default()
    });
    let mut holder = connect(server.port());
    holder.write_all(b"press shift\n").expect("write");
    thread::sleep(Duration::from_millis(50));
    for _ in 0..40 {
        drop(connect(server.port()));
    }
    thread::sleep(Duration::from_millis(100));
    drop(holder);
    thread::sleep(Duration::from_millis(100));
    let received = server.take();
    // the end of the one who may hold something is always told
    assert_eq!(received.len(), 5);
    assert!(received[4].closed);
    assert_eq!(received[4].connection, received[0].connection);
}

#[test]
fn a_flood_neither_starves_others_nor_keeps_the_server_from_ending() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, None)).expect("bind");
    let mut flooder = connect(server.port());
    let flood = thread::spawn(move || {
        let lines = b"state\n".repeat(1000);
        while flooder.write_all(&lines).is_ok() {}
    });
    let mut other = connect(server.port());
    other.write_all(b"vehicle\n").expect("write");
    let until = Instant::now() + Duration::from_secs(5);
    let mut heard = false;
    while !heard && Instant::now() < until {
        heard = server.take().iter().any(|request| request.line == "vehicle");
        thread::sleep(Duration::from_millis(1));
    }
    assert!(heard);
    let begun = Instant::now();
    drop(server);
    assert!(begun.elapsed() < Duration::from_secs(2));
    flood.join().expect("flood");
}

#[test]
fn a_token_is_the_whole_token() {
    let server = DiagnosticServer::bind(ServerConfig::new(0, Some("secret".to_owned()))).expect("bind");
    for line in [
        "auth",
        "auth ",
        "auth secre",
        "auth secrets",
        "auth Secret",
        "auth secret\0",
        "authsecret",
        "secret",
        "quit",
    ] {
        let mut socket = connect(server.port());
        socket
            .write_all(format!("{line}\nquit\n").as_bytes())
            .expect("write");
        assert_eq!(read_line(&socket), "{\"error\":\"unauthorized\"}\n", "{line}");
    }
    thread::sleep(Duration::from_millis(50));
    assert!(server.take().iter().all(|request| request.closed));
    // nobody can give an empty one
    let server = DiagnosticServer::bind(ServerConfig::new(0, Some(String::new()))).expect("bind");
    let mut socket = connect(server.port());
    socket.write_all(b"auth \n").expect("write");
    assert!(read_line(&socket).contains("unauthorized"));
}

#[test]
fn only_so_many_lines_wait_for_the_game() {
    let server = with_limits(Limits {
        max_pending_requests: 3,
        ..Limits::default()
    });
    let mut socket = connect(server.port());
    socket.write_all(b"a\nb\nc\nd\n").expect("write");
    thread::sleep(Duration::from_millis(100));
    let received = server.take();
    assert_eq!(received.len(), 3);
    for request in &received {
        request.responder.send(request.line.as_str());
    }
    let mut lines = String::new();
    let mut reader = BufReader::new(&socket);
    for _ in 0..4 {
        reader.read_line(&mut lines).expect("read");
    }
    assert_eq!(lines, "a\nb\nc\n{\"error\":\"server busy\"}\n");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn hostile_garbage_bytes_never_crash_server(payload in prop::collection::vec(any::<u8>(), 0..4096)) {
        let mut config = ServerConfig::new(0, Some("tok".to_owned()));
        config.limits.max_line_bytes = 512;
        let server = DiagnosticServer::bind(config).expect("bind");

        {
            let mut hostile = connect(server.port());
            let _ = hostile.write_all(&payload);
        }
        // Drain anything produced by the hostile connection.
        thread::sleep(Duration::from_millis(10));
        let _ = server.take();

        // Server must still accept and answer a legitimate authenticated client.
        let mut healthy = connect(server.port());
        healthy.write_all(b"auth tok\nstate\n").expect("healthy write");
        assert_eq!(read_line(&healthy), "{\"ok\":true}\n");
        let reqs = wait_for(&server, 1);
        let state_req = reqs.into_iter().find(|r| !r.closed && r.line == "state");
        prop_assert!(state_req.is_some());
        state_req.unwrap().responder.send("{\"ok\":true}");
        prop_assert_eq!(read_line(&healthy), "{\"ok\":true}\n");
    }
}
