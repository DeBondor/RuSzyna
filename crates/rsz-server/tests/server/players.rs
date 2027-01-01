// SPDX-License-Identifier: MPL-2.0
//! Who comes in and may do what, by the control port.

use rsz_net::bounded::List;
use rsz_net::client::{ClientEvent, ClientStage, Ended};
use rsz_net::content::PartKind;
use rsz_net::message::{Moderation, Refusal};
use rsz_server::control::ControlClient;
use rsz_sim::walker_of;

use crate::common::{Guest, TOKEN, config, engine, guest, order, start, until};

fn role_of(server: &rsz_server::RunningServer, number: u16) -> String {
    let list = order(server, "players");
    let line = list.lines().find(|line| line.contains(&format!("#{number} ")));
    let role = line.and_then(|line| line.split("role=").nth(1)?.split(' ').next());
    role.unwrap_or("nobody").to_owned()
}

#[test]
fn every_command_works_through_the_control_port() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(config(dir.path()));
    let address = server.control_addr.unwrap();
    assert!(address.ip().is_loopback());
    let put = format!("train put {}", engine("EXTRA-1", 60));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        assert!(
            ControlClient::connect(address, "not-the-token-0123456789")
                .await
                .is_err()
        );
        let mut control = ControlClient::connect(address, TOKEN).await.unwrap();
        for (line, answer) in [
            ("help", "radio-stop"),
            ("help kick", "disconnect"),
            ("status", "testowo_spacer.scn"),
            ("players", "0 player(s)"),
            ("requests", "0 wait"),
            ("bans", "0 ban(s)"),
            ("say Good evening", "said"),
            ("time 12:30", "12:30:00"),
            ("time speed 2", "2 times"),
            ("time", "speed=2"),
            ("time pause", "stands still"),
            ("time", "paused=true"),
            ("time resume", "goes on"),
            ("time speed 1", "1 times"),
            ("weather", "overcast="),
            ("weather overcast 1.2", "changes"),
            ("weather preset fair 10", "changes"),
            ("event te_a_wyjazd1", "launched te_a_wyjazd1"),
            ("train list", "tek4-007"),
            (&put, "placed 1: extra-1"),
            ("train move EXTRA-1 te_b_t3_3330 90", "moved"),
            ("lamp te_prz_rogatka1 1 on", "lamp 1 of te_prz_rogatka1 is on"),
            ("obstacle", "0 obstacle(s)"),
            (
                "obstacle put 10 0 20 node -1 0 none model 0 0 0 0 testowo/zuraw.t3d none endmodel",
                "put down #1",
            ),
            ("obstacle list", "#1 obstacle at 10.0 0.0 20.0"),
            ("obstacle remove 1", "taken away"),
            ("radio-stop EXTRA-1", "from 1 place"),
            ("radio-stop", "place(s)"),
            ("train remove EXTRA-1", "taken away"),
        ] {
            let reply = control.send(line).await.unwrap();
            assert!(reply.ok && reply.text.contains(answer), "{line}: {reply:?}");
        }
        for line in [
            "nothing",
            "kick Nobody",
            "event nothing_of_the_kind",
            "train remove EXTRA-1",
            "train put rubbish",
            "lamp nothing_of_the_kind 0 on",
            "obstacle put 0 0 0 rubbish",
            "obstacle remove 1",
            "load nothing",
            "unban a",
            "admit Nobody",
        ] {
            let reply = control.send(line).await.unwrap();
            assert!(!reply.ok && !reply.text.is_empty(), "{line}: {reply:?}");
        }
        // the clock holds from a step which is still to come, the same one for everybody
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let time = control.send("time").await.unwrap().text;
        assert!(time.contains("time 12:3"), "{time}");
        assert!(control.send("stop").await.unwrap().ok);
    });
    let summary = server.wait();
    assert_eq!(summary.reason, Some(rsz_server::StopReason::Requested));
}

#[test]
fn players_are_greeted_kicked_and_banned() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    let bans = config.session.bans_file.clone();
    let server = start(config);
    let mut alice = guest(&server, "Alice", None);
    let mut bob = guest(&server, "Bob", None);
    let bob_key = bob.client.key();
    until(5, "Bob is greeted", || {
        alice.step();
        bob.step();
        bob.heard
            .iter()
            .any(|text| text.contains("Bob") && text.contains("Testowo"))
    });
    // the person of the server is nowhere to be seen
    let server_person = bob.simulation().unwrap().folk().walker(walker_of(rsz_net::HOST));
    assert!(server_person.is_none_or(|walker| walker.position.y > 1000.0));

    order(&server, "say Welcome aboard");
    until(5, "the server is heard", || {
        bob.step();
        bob.heard.iter().any(|text| text == "Welcome aboard")
    });
    let list = order(&server, "players");
    assert!(
        list.contains("Alice") && list.contains("Bob") && !list.contains("127.0.0.1"),
        "{list}"
    );

    order(&server, "kick Bob testing");
    until(10, "Bob is out", || {
        bob.step();
        bob.is_out()
    });
    assert!(matches!(bob.ended, Some(Ended::Refused(Refusal::Kicked { .. }))));
    bob = guest(&server, "Bob", Some(bob_key));

    // a moderator who plays bans too, and that is kept as well
    order(&server, "role Alice moderator");
    let number = rsz_core::PlayerId(bob.number());
    until(5, "Alice may", || {
        alice.step();
        role_of(&server, alice.number()) == "Moderator"
    });
    alice.with_session(|session| {
        session.moderate(Moderation::Ban {
            player: number,
            reason: rsz_net::bounded::Line::tidy("SPAD"),
        });
    });
    until(10, "Bob is banned", || {
        alice.step();
        bob.step();
        bob.is_out()
    });
    assert_eq!(bob.ended, Some(Ended::Refused(Refusal::Banned)));
    until(5, "the ban is written down", || {
        std::fs::read_to_string(&bans).is_ok_and(|text| text.contains("SPAD"))
    });
    let mut again = Guest::join(&server.invitation, "Bobby", Some(bob_key));
    until(10, "Bob stays out", || {
        again.step();
        again.is_out()
    });
    assert_eq!(again.ended, Some(Ended::Refused(Refusal::Banned)));
    order(&server, "unban Bob");
    let back = guest(&server, "Bob", Some(bob_key));
    back.client.close();
    server.stop();
    assert!(!std::fs::read_to_string(&bans).unwrap().contains("SPAD"));
}

#[test]
fn a_role_goes_by_the_key_and_not_by_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    let key = [7; 32];
    // the public key of this secret one
    let public = *iroh::SecretKey::from_bytes(&key).public().as_bytes();
    let public = rsz_server::config::encode_hex_key(&public);
    let role = rsz_server::config::ConfigRole::Moderator;
    config.roles.by_key.insert(public.clone(), role);
    let server = start(config);
    // somebody else has taken the name before
    let mut impostor = guest(&server, "Boss", None);
    let mut boss = guest(&server, "Boss", Some(key));
    impostor.step();
    boss.step();
    assert_eq!(role_of(&server, impostor.number()), "Driver");
    assert_eq!(role_of(&server, boss.number()), "Moderator");
    // where the operator gets the key from
    assert!(order(&server, "players").contains(&format!("key={public}")));
    // another role lasts while the server runs, whether they go and come again or not
    for given in ["Driver", "Moderator"] {
        let number = boss.number();
        order(&server, &format!("role {number} {}", given.to_lowercase()));
        assert_eq!(role_of(&server, number), given);
        boss.client.close();
        until(5, "they have left", || {
            impostor.step();
            role_of(&server, number) == "nobody"
        });
        boss = guest(&server, "Boss", Some(key));
        assert_eq!(role_of(&server, boss.number()), given);
    }
    server.stop();
}

#[test]
fn who_is_asked_about_waits_for_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    config.session.ask_to_join = true;
    config.session.default_role = rsz_server::config::ConfigRole::Passenger;
    let server = start(config);
    let mut one = Guest::join(&server.invitation, "One", None);
    let mut two = Guest::join(&server.invitation, "Two", None);
    until(10, "both wait", || {
        one.step();
        two.step();
        order(&server, "requests").contains("2 wait")
    });
    assert!(!one.is_playing() && !two.is_playing());
    order(&server, "admit one");
    order(&server, "deny Two");
    until(20, "one is in and the other isn't", || {
        one.step();
        two.step();
        one.is_playing() && two.is_out()
    });
    assert_eq!(two.ended, Some(Ended::Refused(Refusal::Declined)));
    assert_eq!(role_of(&server, one.number()), "Passenger");
    assert!(order(&server, "requests").contains("0 wait"));
    server.stop();
}

#[test]
fn a_role_is_kept_by_who_comes_back_before_the_world_was_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    let key = [8; 32];
    let public = *iroh::SecretKey::from_bytes(&key).public().as_bytes();
    let role = rsz_server::config::ConfigRole::Dispatcher;
    config
        .roles
        .by_key
        .insert(rsz_server::config::encode_hex_key(&public), role);
    let server = start(config);
    // let in, and then their game hangs while it reads the scenery: nobody says goodbye, and the line of the game which hangs lives on
    let broken = Guest::join(&server.invitation, "Late", Some(key));
    until(10, "they are let in", || {
        broken.client.lock().stage() == ClientStage::Loading
    });
    let first = broken.number();
    assert_eq!(role_of(&server, first), "Dispatcher");
    let back = guest(&server, "Late", Some(key));
    assert_eq!(role_of(&server, back.number()), "Dispatcher");
    // the one which hangs doesn't come in again by itself and push the other out
    // nobody can rely on the word of the host coming through: without it, it takes its line for broken after 15 s and is sent away then
    until(40, "the first game is told that it is over", || {
        broken.client.lock().stage() == ClientStage::Ended
    });
    assert_eq!(role_of(&server, back.number()), "Dispatcher");
    server.stop();
}

#[test]
fn players_need_the_same_files() {
    let dir = tempfile::tempdir().unwrap();
    let server = start(config(dir.path()));
    let wrong = Guest::join(&server.invitation, "Other", None);
    let mut refusal = None;
    until(10, "somebody with other files is told why not", || {
        let mut session = wrong.client.lock();
        while let Some(event) = session.next_event() {
            match event {
                ClientEvent::Welcome(welcome) => {
                    let mut own = welcome.content.clone();
                    assert!(own.parts.iter().any(|part| part.kind == PartKind::Scenery));
                    let mut parts = own.parts.into_vec();
                    let changed = parts
                        .iter_mut()
                        .find(|part| part.kind == PartKind::Vehicles)
                        .expect("the vehicles count");
                    changed.hash[0] ^= 1;
                    own.parts = List::first(parts);
                    session.ready(own);
                }
                ClientEvent::Ended(why) => refusal = Some(why),
                _ => {}
            }
        }
        refusal.is_some()
    });
    let Some(Ended::Refused(Refusal::Content(differences))) = refusal else {
        panic!("{refusal:?}");
    };
    assert_eq!(differences.count, 1);
    // who has the same comes in
    assert!(guest(&server, "Same", None).is_playing());
    server.stop();
    // and on a server which doesn't ask for it everybody does
    let mut lax = config(dir.path());
    lax.session.same_files = false;
    let server = start(lax);
    let other = guest(&server, "Other", None);
    let wanted = other.client.lock().welcome().unwrap().content.clone();
    assert!(wanted.parts.is_empty());
    server.stop();
}
