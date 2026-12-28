// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::bounded::Line;
use crate::client::{ClientEvent, ClientStage};
use crate::content::Manifest;
use crate::fleet::tests::vehicle;
use crate::host::{HostConfig, HostEvent};
use crate::message::{ClientMessage, Hello};
use crate::session::{CloseReason, ConnId};
use iroh::{EndpointAddr, EndpointId, TransportAddr};
use rsz_core::VehicleId;

fn here() -> NetConfig {
    NetConfig {
        reach: Reach::Localhost,
        ..NetConfig::default()
    }
}

fn serve(host: &Host) {
    let mut session = host.lock();
    while let Some(event) = session.next_event() {
        match event {
            HostEvent::WorldWanted => {
                session.begin_world();
                session.finish_world(vec![1; 100_000]);
            }
            HostEvent::TrainWanted { vehicle, .. } => {
                session.grant_train(&[vehicle], None, vec![2; 100]);
            }
            _ => {}
        }
    }
}

fn follow(client: &Client) -> Vec<ClientEvent> {
    let mut session = client.lock();
    let mut events = Vec::new();
    while let Some(event) = session.next_event() {
        if let ClientEvent::Welcome(_) = event {
            session.ready(Manifest::default());
        }
        events.push(event);
    }
    events
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "it didn't come to this: {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn play(host: &Host, name: &str) -> Client {
    let client = Client::join(JoinConfig {
        net: here(),
        ..JoinConfig::new(host.invitation(), name)
    })
    .unwrap();
    wait("they play", || {
        serve(host);
        follow(&client);
        client.lock().stage() == ClientStage::Playing
    });
    client
}

#[test]
fn a_broken_line_is_made_again() {
    let host = Host::open(HostConfig::default(), here()).unwrap();
    host.lock().set_fleet(vec![vehicle(0), vehicle(1)]);
    let client = play(&host, "Lost");
    let player = client.lock().player();
    client.lock().take_train(VehicleId(1));
    let mut events = Vec::new();
    for round in 1..=3 {
        wait("the train is theirs", || {
            serve(&host);
            events.extend(follow(&client));
            client.lock().is_own(VehicleId(1))
        });
        let connection = {
            let current = client.current.lock().unwrap();
            current.line.as_ref().unwrap().connection().clone()
        };
        connection.close(VarInt::from_u32(CloseReason::Lost.code()), b"");
        wait("it's noticed", || {
            events.extend(follow(&client));
            events
                .iter()
                .filter(|event| **event == ClientEvent::ConnectionLost)
                .count()
                == round
        });
    }
    wait("they are back", || {
        serve(&host);
        events.extend(follow(&client));
        client.lock().stage() == ClientStage::Playing && client.lock().is_own(VehicleId(1))
    });
    let returns = events
        .iter()
        .filter(|event| matches!(event, ClientEvent::Returned { kept: true, .. }))
        .count();
    assert_eq!(returns, 3);
    assert_eq!(client.lock().player(), player);
    assert_eq!(host.lock().players().len(), 2);
}

#[test]
fn nobody_keeps_the_others_out() {
    let host = Host::open(HostConfig::default(), here()).unwrap();
    host.lock().set_fleet(vec![vehicle(0)]);
    let id = EndpointId::from_bytes(SecretKey::from_bytes(&host.key()).public().as_bytes()).unwrap();
    let address = EndpointAddr::from_parts(id, host.addresses().into_iter().map(TransportAddr::Ip));
    let runtime = runtime("strangers").unwrap();
    let hello = ClientMessage::Hello(Hello {
        build: Line::default(),
        name: Line::tidy("Stranger"),
        password: None,
        resume: None,
    })
    .encode();
    let framed = |length: u32, bytes: &[u8]| [&length.to_le_bytes(), bytes].concat();
    let openings = [
        // announces 4 GB
        framed(u32::MAX, &[0; 100]),
        // a hello which is none, half of one, nothing at all, and a right one with rubbish after it
        framed(50, &[7; 50]),
        framed(5000, &hello),
        Vec::new(),
        [framed(hello.len() as u32, &hello), framed(9, &[255; 9])].concat(),
    ];
    let strangers = runtime.block_on(async {
        let mut kept = Vec::new();
        for number in 0..30 {
            let endpoint = endpoint(&here(), SecretKey::generate(), false).await.unwrap();
            let connection = endpoint.connect(address.clone(), ALPN).await.unwrap();
            let opening = &openings[number % openings.len()];
            if !opening.is_empty() {
                let (mut send, receive) = connection.open_bi().await.unwrap();
                let _ = send.write_all(opening).await;
                let _ = connection.send_datagram(vec![9; 500].into());
                kept.push((Some((send, receive)), connection, endpoint));
            } else {
                kept.push((None, connection, endpoint));
            }
        }
        kept
    });
    let client = play(&host, "Guest");
    // the two of them, and nobody else for long
    wait("the strangers are gone", || {
        serve(&host);
        host.lock().players().len() == 2
    });
    assert_eq!(client.lock().stage(), ClientStage::Playing);
    // all but those who say nothing: they have some seconds
    wait("the lines of the strangers are closed", || {
        strangers
            .iter()
            .filter(|(_, connection, _)| connection.close_reason().is_some())
            .count()
            >= 24
    });
    drop(client);
    runtime.shutdown_background();
}

/// Connects straight to a host, with windows of so many bytes: the other side can't send more than that before it's read.
async fn stranger(address: &EndpointAddr, window: u32) -> (Endpoint, iroh::endpoint::Connection) {
    let narrow = QuicTransportConfig::builder()
        .max_idle_timeout(IdleTimeout::try_from(SILENCE).ok())
        .keep_alive_interval(KEEP_ALIVE)
        .stream_receive_window(VarInt::from_u32(window))
        .receive_window(VarInt::from_u32(window))
        .build();
    let endpoint = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .unwrap()
        .relay_mode(RelayMode::Disabled)
        .clear_address_lookup()
        .transport_config(narrow)
        .bind()
        .await
        .unwrap();
    let connection = endpoint.connect(address.clone(), ALPN).await.unwrap();
    (endpoint, connection)
}

fn address_of(host: &Host) -> EndpointAddr {
    let id = EndpointId::from_bytes(SecretKey::from_bytes(&host.key()).public().as_bytes()).unwrap();
    EndpointAddr::from_parts(id, host.addresses().into_iter().map(TransportAddr::Ip))
}

/// Somebody is turned away and reads nothing of it: the last words can't go out, and the line is closed all the same.
#[test]
fn who_reads_nothing_is_closed_all_the_same() {
    let config = HostConfig {
        password: Some("semafor".into()),
        ..HostConfig::default()
    };
    let host = Host::open(config, here()).unwrap();
    let hello = ClientMessage::Hello(Hello {
        build: Line::default(),
        name: Line::tidy("Stranger"),
        password: None,
        resume: None,
    })
    .encode();
    let hello = [&(hello.len() as u32).to_le_bytes()[..], &hello].concat();
    let runtime = runtime("strangers").unwrap();
    let address = address_of(&host);
    let (kept, since) = runtime.block_on(async {
        let (endpoint, connection) = stranger(&address, 4).await;
        let (mut send, receive) = connection.open_bi().await.unwrap();
        send.write_all(&hello).await.unwrap();
        ((endpoint, connection, send, receive), Instant::now())
    });
    wait("the line is closed", || kept.1.close_reason().is_some());
    let took = since.elapsed();
    assert!(took > LAST_WORDS, "they had time to read it: {took:?}");
    assert!(took < CLOSED_WITHIN + Duration::from_secs(5), "{took:?}");
    let reason = kept.1.close_reason();
    let Some(iroh::endpoint::ConnectionError::ApplicationClosed(close)) = reason else {
        panic!("{reason:?}")
    };
    assert_eq!(
        CloseReason::from_code(close.error_code.into_inner()),
        CloseReason::Refused
    );
    runtime.shutdown_background();
}

/// Lines which are only there for their last words make room for those who come.
#[test]
fn there_is_an_end_to_the_lines() {
    use std::collections::HashMap;
    let runtime = runtime("lines").unwrap();
    runtime.block_on(async {
        let key = SecretKey::generate();
        let host = endpoint(&here(), key.clone(), true).await.unwrap();
        let ways = host.bound_sockets().into_iter().map(TransportAddr::Ip);
        let address = EndpointAddr::from_parts(key.public(), ways);
        let (mut lines, mut others) = (HashMap::new(), Vec::new());
        for number in 0..3 {
            let accept = async {
                let connection = host.accept().await.unwrap().await.unwrap();
                let (send, receive) = connection.accept_bi().await.unwrap();
                (connection, send, receive)
            };
            let connect = async {
                let (endpoint, connection) = stranger(&address, 4).await;
                let (mut send, receive) = connection.open_bi().await.unwrap();
                send.write_all(b"x").await.unwrap();
                (endpoint, connection, send, receive)
            };
            let ((connection, send, receive), other) = tokio::join!(accept, connect);
            others.push((receive, other));
            lines.insert(ConnId(number), line::Line::new(connection, send));
        }
        assert!(host::make_room(&mut lines, 4));
        assert!(!host::make_room(&mut lines, 3), "all three are in use");
        for number in [2, 1] {
            lines[&ConnId(number)].send_message(vec![0; 1000]);
            lines[&ConnId(number)].close(CloseReason::Refused);
        }
        assert!(host::make_room(&mut lines, 3));
        let mut left: Vec<u64> = lines.keys().map(|conn| conn.0).collect();
        left.sort();
        assert_eq!(left, [0, 2]);
        let closed = tokio::time::timeout(Duration::from_secs(2), others[1].1.1.closed());
        assert!(closed.await.is_ok(), "at once, and not after its last words");
        assert!(others[0].1.1.close_reason().is_none());
    });
    runtime.shutdown_background();
}

/// A class of a school comes in at the same moment from one address, while somebody there has connections which say nothing.
#[test]
fn many_come_in_at_once_from_one_address() {
    const MANY: usize = 20;
    let config = HostConfig {
        players: 32,
        ..HostConfig::default()
    };
    let host = Host::open(config, here()).unwrap();
    host.lock().set_fleet(vec![vehicle(0)]);
    let address = address_of(&host);
    let runtime = runtime("silent").unwrap();
    let silent = runtime.block_on(async {
        let mut kept = Vec::new();
        for _ in 0..12 {
            kept.push(stranger(&address, 1024).await);
        }
        kept
    });
    // only so many of them may wait
    let open = || {
        let still = silent.iter().filter(|(_, one)| one.close_reason().is_none());
        still.count()
    };
    wait("the oldest ones go", || open() <= 8);
    let clients: Vec<Client> = (0..MANY)
        .map(|number| {
            let config = JoinConfig::new(host.invitation(), &format!("Pupil {number}"));
            Client::join(JoinConfig {
                net: here(),
                ..config
            })
            .unwrap()
        })
        .collect();
    wait("all of them play", || {
        serve(&host);
        clients.iter().for_each(|client| drop(follow(client)));
        let playing = clients
            .iter()
            .filter(|client| client.lock().stage() == ClientStage::Playing);
        playing.count() == MANY
    });
    assert_eq!(host.lock().players().len(), MANY + 1);
    drop(clients);
    runtime.shutdown_background();
}
