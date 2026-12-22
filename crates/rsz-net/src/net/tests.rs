// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::bounded::Line;
use crate::client::{ClientEvent, ClientStage};
use crate::content::Manifest;
use crate::fleet::tests::vehicle;
use crate::host::{HostConfig, HostEvent};
use crate::message::{ClientMessage, Hello};
use crate::session::CloseReason;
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
