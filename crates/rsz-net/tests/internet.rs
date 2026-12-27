// SPDX-License-Identifier: MPL-2.0
//! A session of two who can't reach each other straight, over the public relays and the public directory: what no test in memory shows.

use rsz_net::content::Manifest;
use rsz_net::{Client, ClientStage, Host, HostConfig, HostEvent, JoinConfig, NetConfig};
use rsz_net::{Invitation, client::ClientEvent, net::Listing};
use std::time::{Duration, Instant};

fn wait(seconds: u64, what: &str, mut done: impl FnMut() -> bool) -> f64 {
    let begin = Instant::now();
    while !done() {
        assert!(
            begin.elapsed() < Duration::from_secs(seconds),
            "{what}: not within {seconds} s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    begin.elapsed().as_secs_f64()
}

#[test]
#[ignore = "goes over the public relays"]
fn a_guest_without_a_straight_way_comes_in_and_stays() {
    let filter = tracing_subscriber::EnvFilter::from_default_env();
    tracing_subscriber::fmt().with_env_filter(filter).init();
    // a relay of our own to be tried before it's built in: RSZ_RELAY=https://relay.example.org/
    let own = std::env::var("RSZ_RELAY").ok();
    let net = NetConfig {
        relays: own.map_or_else(|| NetConfig::default().relays, |relay| vec![relay]),
        ..NetConfig::default()
    };
    let host = Host::open(HostConfig::default(), net.clone()).unwrap();
    wait(30, "the code is listed", || host.listing() == Listing::Listed);
    // the nearest relay is looked for meanwhile, and goes into the note
    std::thread::sleep(Duration::from_secs(8));
    let mut state = vec![0; 400_000];
    let mut number = 1_u64;
    for byte in &mut state {
        number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        *byte = (number >> 56) as u8;
    }
    let serve = |host: &Host| {
        let mut session = host.lock();
        while let Some(event) = session.next_event() {
            if event == HostEvent::WorldWanted {
                assert!(session.begin_world());
                session.finish_world(state.clone());
            }
        }
    };
    for (way, invitation) in [
        ("code", Invitation::Code(host.code().unwrap())),
        ("link", host.invitation()),
    ] {
        let config = JoinConfig {
            net: NetConfig {
                only_relayed: true,
                ..net.clone()
            },
            ..JoinConfig::new(invitation, "Guest")
        };
        let client = Client::join(config).unwrap();
        let mut lost = 0;
        let mut follow = |client: &Client| {
            let mut session = client.lock();
            while let Some(event) = session.next_event() {
                match event {
                    ClientEvent::Welcome(_) => session.ready(Manifest::default()),
                    ClientEvent::ConnectionLost => lost += 1,
                    ClientEvent::Ended(why) => panic!("{way}: {why:?}"),
                    _ => {}
                }
            }
        };
        let mut longest = 0.0_f64;
        let mut step = |longest: &mut f64| {
            serve(&host);
            follow(&client);
            *longest = longest.max(client.lock().silence().unwrap_or(0.0));
        };
        let took = wait(60, "the guest plays", || {
            step(&mut longest);
            client.lock().stage() == ClientStage::Playing
        });
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(8) {
            step(&mut longest);
            std::thread::sleep(Duration::from_millis(10));
        }
        let traffic = host.traffic();
        println!("{way}: in after {took:.1} s, longest silence {longest:.2} s, {traffic:?}");
        assert!(!traffic[0].direct);
        assert_eq!(lost, 0);
        assert!(longest < 2.0, "{longest} s");
        // the public relays let 400 KB through in 12 s, and ours is there to do better
        assert!(net.relays.is_empty() || took < 6.0, "{took} s");
        client.close();
        wait(10, "the guest is gone", || {
            serve(&host);
            host.traffic().is_empty()
        });
    }
    host.close();
}
