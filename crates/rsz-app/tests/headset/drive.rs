// SPDX-License-Identifier: MPL-2.0
//! What the player sees and does with it.

use rsz_app::screens::Menu;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::Key;
use rsz_launcher_core::settings::Settings;
use rsz_texture::Image;
use rsz_xr::{ControllerSpec, Eye, Hand, PoseSpec, RuntimeState, SessionEvent};

use crate::world::*;

const NO_HAND: ControllerSpec = ControllerSpec {
    connected: false,
    aim: HEAD,
    primary: false,
    secondary: false,
    recenter: false,
    squeeze: 0.0,
    thumbstick: [0.0, 0.0],
};

/// Where both eyes should have the button, by the poses which were handed in with the pictures.
fn wanted(fixture: &mut Fixture) -> [Vec2; 2] {
    let pose = fixture.vehicle().motion.pose;
    let seat = fixture.game.play().expect("it is played").seat();
    let frame = *fixture.mock().submitted_frames().last().expect("a frame");
    assert!(frame.rendered);
    frame
        .eyes
        .map(|eye| place_in(&eye.camera(&seat, 0.05), pose.to_parent(BUTTON)))
}

fn same(one: &Image, other: &Image) -> bool {
    one.rgba == other.rgba
}

#[test]
fn poses_go_in_and_two_pictures_come_out() {
    let _turn = turn();
    let Some(mut fixture) = begin(|_| {}) else { return };
    fixture.put_on(script());
    fixture.hold(HEAD, NO_HAND, 10);
    let heads = [
        ("ahead", HEAD),
        (
            "aside",
            PoseSpec {
                position: [0.12, 1.25, -0.2],
                yaw_deg: 14.0,
                pitch_deg: -9.0,
                roll_deg: 8.0,
                ..HEAD
            },
        ),
    ];
    for (name, head) in heads {
        fixture.hold(head, NO_HAND, 3);
        let wanted = wanted(&mut fixture);
        let pictures = Eye::BOTH.map(|eye| fixture.eye(eye, name));
        for (picture, wanted) in pictures.iter().zip(wanted) {
            let (at, count) = red(picture);
            assert!(count > 60, "{name}: the button is seen, by {count} pixels");
            assert!(at.distance(wanted) < 1.5, "{name}: {at} in place of {wanted}");
        }
        // the eyes are 64 mm apart, and the button is 0.8 m away or less
        let apart = red(&pictures[0]).0.x - red(&pictures[1]).0.x;
        let centred = (50_f32.to_radians().tan() - 40_f32.to_radians().tan()) / 2.03 * SIDE as f32;
        assert!(apart - centred > 10.0, "{name}: {apart} and {centred}");
        // the corner the lens hides, and the same one of the other eye
        for (picture, outer) in pictures.iter().zip([4, SIDE as usize - 5]) {
            assert_eq!(pixel(picture, outer, 4), [0, 0, 0]);
            let inner = SIDE as usize - 1 - outer;
            assert_ne!(pixel(picture, inner, 4), [0, 0, 0], "{name}: the sky");
        }
    }
    // the window has the middle of the left eye, across all of it
    let window = fixture.shown("aside");
    let (left, _) = red(&fixture.eye(Eye::Left, "aside"));
    let (at, count) = red(&window);
    let scale = WINDOW.0 as f32 / SIDE as f32;
    let middle = rsz_core::glam::Vec2::new(WINDOW.0 as f32, WINDOW.1 as f32) * 0.5;
    let wanted = (left - SIDE as f32 * 0.5) * scale + middle;
    assert!(
        count > 20 && at.distance(wanted) < 2.0,
        "{at} in place of {wanted}"
    );
}

#[test]
fn a_controller_sounds_the_horn_by_its_button_in_the_cab() {
    let _turn = turn();
    let Some(mut fixture) = begin(|_| {}) else { return };
    fixture.put_on(script());
    fixture.hold(HEAD, NO_HAND, 5);
    let aims = hand_at(button());
    let holds = ControllerSpec {
        primary: true,
        ..aims
    };
    fixture.hold(HEAD, aims, 10);
    assert!(!fixture.horn());
    fixture.hold(HEAD, holds, 20);
    fixture.eye(Eye::Left, "horn");
    assert!(fixture.horn(), "it sounds while the button is held");
    fixture.hold(HEAD, aims, 20);
    assert!(!fixture.horn());
    let felt: Vec<Hand> = fixture
        .mock()
        .haptics_log()
        .iter()
        .map(|(hand, _)| *hand)
        .collect();
    assert_eq!(felt, [Hand::Right; 2], "pressed and let go");

    // beside the button there is nothing
    let beside = hand_at(button() + DVec3::new(0.2, 0.0, 0.0));
    fixture.hold(HEAD, beside, 5);
    fixture.hold(
        HEAD,
        ControllerSpec {
            primary: true,
            ..beside
        },
        20,
    );
    assert!(!fixture.horn());
    assert_eq!(fixture.mock().haptics_log().len(), 2);
}

#[test]
fn taken_off_the_game_goes_on_in_the_window_and_put_on_again_in_the_eyes() {
    let _turn = turn();
    let Some(mut fixture) = begin(|_| {}) else { return };
    fixture.put_on(script());
    fixture.mock().happen(SessionEvent::State(RuntimeState::Focused));
    let aims = hand_at(button());
    fixture.hold(HEAD, aims, 5);
    fixture.hold(
        HEAD,
        ControllerSpec {
            primary: true,
            ..aims
        },
        20,
    );
    assert!(fixture.horn() && fixture.game.is_worn());

    fixture.mock().happen(SessionEvent::Presence(false));
    let (last, before) = (fixture.eye(Eye::Left, "taken off"), fixture.time());
    fixture.frames(60);
    assert!(!fixture.horn(), "nobody holds the button any more");
    assert!(!fixture.game.is_worn());
    assert!((fixture.time() - before - 1.0).abs() < 0.05, "the world goes on");
    assert!(
        same(&last, &fixture.eye(Eye::Left, "taken off")),
        "nothing is drawn for it"
    );
    let frames = fixture.mock().submitted_frames();
    assert!(
        frames.iter().rev().take(60).all(|frame| !frame.rendered),
        "yet each frame is ended"
    );
    // the window has a picture of its own, with the button where the flat camera sees it
    let (at, count) = red(&fixture.shown("taken off"));
    let middle = WINDOW.0 as f32 * 0.5;
    assert!(count > 5 && (at.x - middle).abs() < 2.0, "{at}");

    fixture.mock().happen(SessionEvent::Presence(true));
    // the hand is away for the picture: its ray and the name of the button would cover the red
    fixture.hold(HEAD, NO_HAND, 10);
    assert!(fixture.game.is_worn());
    let wanted = wanted(&mut fixture);
    let (at, _) = red(&fixture.eye(Eye::Left, "put on"));
    assert!(at.distance(wanted[0]) < 1.5, "{at} in place of {}", wanted[0]);
    fixture.hold(HEAD, aims, 10);
    fixture.hold(
        HEAD,
        ControllerSpec {
            primary: true,
            ..aims
        },
        20,
    );
    assert!(fixture.horn(), "and the hand works again");
}

#[test]
fn a_session_lost_in_the_middle_of_a_drive_leaves_the_drive_alone() {
    let _turn = turn();
    let Some(mut fixture) = begin(|_| {}) else { return };
    fixture.put_on(script());
    let aims = hand_at(button());
    fixture.hold(HEAD, aims, 5);
    fixture.hold(
        HEAD,
        ControllerSpec {
            primary: true,
            ..aims
        },
        20,
    );
    assert!(fixture.horn());
    let before = fixture.time();
    fixture.mock().lose_session();
    fixture.frames(60);
    assert!(fixture.game.headset().is_none() && !fixture.game.is_worn());
    assert!(!fixture.horn(), "what was held is let go");
    assert!((fixture.time() - before - 1.0).abs() < 0.05, "the world goes on");
    let (at, count) = red(&fixture.shown("lost"));
    assert!(count > 5, "the window has the cab");
    // the mouse points again, and not the hand which was on the button to the last
    for (at, sounds) in [(at, true), (at + Vec2::new(60.0, 0.0), false)] {
        fixture.game.event(rsz_app::game::Event::Pointer(at));
        fixture.frames(5);
        fixture
            .game
            .event(rsz_app::game::Event::Key(Key::MouseLeft, true));
        fixture.frames(20);
        assert_eq!(fixture.horn(), sounds, "the mouse at {at}");
        fixture
            .game
            .event(rsz_app::game::Event::Key(Key::MouseLeft, false));
        fixture.frames(20);
        assert!(!fixture.horn());
    }
    // and it is driven on by the keyboard
    fixture.game.event(rsz_app::game::Event::Key(Key::A, true));
    fixture.frames(20);
    assert!(fixture.horn());
}

#[test]
fn the_middle_of_the_view_is_set_by_the_controller_and_by_the_key() {
    let _turn = turn();
    let Some(mut fixture) = begin(|_| {}) else { return };
    fixture.put_on(script());
    fixture.hold(HEAD, NO_HAND, 3);
    let middle = red(&fixture.eye(Eye::Left, "centred")).0;
    // one sits down elsewhere, a little turned
    let other = PoseSpec {
        position: [0.1, 1.1, 0.15],
        yaw_deg: -15.0,
        ..HEAD
    };
    fixture.hold(other, NO_HAND, 3);
    let moved = red(&fixture.eye(Eye::Left, "moved")).0;
    assert!(moved.distance(middle) > 30.0, "{moved} {middle}");
    let asks = ControllerSpec {
        recenter: true,
        ..hand_at(button())
    };
    fixture.hold(other, asks, 1);
    fixture.hold(other, NO_HAND, 3);
    let back = red(&fixture.eye(Eye::Left, "centred again")).0;
    assert!(back.distance(middle) < 1.5, "{back} {middle}");
    // the key does the same
    fixture.hold(HEAD, NO_HAND, 3);
    assert!(red(&fixture.eye(Eye::Left, "moved back")).0.distance(middle) > 30.0);
    let map = rsz_input::InputConfig::default();
    let keys = map.keys(rsz_input::Context::Driving);
    let chord = *keys
        .chords(rsz_input::PlayerAction::RecenterHead)
        .first()
        .expect("there is a key for it");
    if let Some(modifier) = chord.modifiers.ctrl.then_some(Key::LeftCtrl) {
        fixture.game.event(rsz_app::game::Event::Key(modifier, true));
    }
    fixture.press(chord.key);
    fixture.frames(3);
    let back = red(&fixture.eye(Eye::Left, "by the key")).0;
    assert!(back.distance(middle) < 1.5, "{back} {middle}");
}

#[test]
fn a_page_of_the_game_stands_in_the_room_and_the_controller_leaves_it() {
    let _turn = turn();
    let Some(mut fixture) = begin(|_| {}) else { return };
    fixture.put_on(script());
    let aims = hand_at(button());
    fixture.hold(HEAD, aims, 5);
    let open = fixture.eye(Eye::Right, "no page");
    fixture.game.open(Menu::Pause);
    fixture.frames(20);
    let page = fixture.eye(Eye::Right, "page");
    assert!(!same(&open, &page));
    let paused = |fixture: &mut Fixture| fixture.game.play().expect("it is played").pace().paused;
    assert!(paused(&mut fixture));
    // the first button of the page goes on with the game. The ray comes down along the sheet, and the trigger is pressed at every step
    let mut went_on = false;
    'page: for aside in [-0.55, -0.4, -0.25, 0.0] {
        for step in 0..24 {
            let place = DVec3::new(aside, 0.3 - f64::from(step) * 0.03, -1.25);
            let aims = hand_at(place);
            fixture.hold(HEAD, aims, 2);
            fixture.hold(
                HEAD,
                ControllerSpec {
                    primary: true,
                    ..aims
                },
                2,
            );
            fixture.hold(HEAD, aims, 2);
            assert!(!fixture.horn(), "the cab is behind the page");
            if !paused(&mut fixture) {
                went_on = true;
                break 'page;
            }
        }
    }
    assert!(went_on, "no button of the page was found");
    // and the other button leaves it, too
    fixture.game.open(Menu::Pause);
    fixture.hold(HEAD, aims, 3);
    assert!(paused(&mut fixture));
    fixture.hold(
        HEAD,
        ControllerSpec {
            secondary: true,
            ..aims
        },
        3,
    );
    assert!(!paused(&mut fixture));
}

#[test]
fn the_height_of_the_seat_is_kept_for_the_next_game() {
    let _turn = turn();
    let Some(mut fixture) = begin(|settings| settings.graphics.headset_height = 0.1) else {
        return;
    };
    fixture.put_on(script());
    fixture.hold(HEAD, NO_HAND, 3);
    let low = red(&fixture.eye(Eye::Left, "low")).0;
    let raises = ControllerSpec {
        thumbstick: [0.0, 1.0],
        ..hand_at(button())
    };
    fixture.hold(HEAD, raises, 30);
    fixture.hold(HEAD, NO_HAND, 3);
    let high = red(&fixture.eye(Eye::Left, "high")).0;
    assert!(high.y - low.y > 15.0, "from higher up it is lower: {low} {high}");
    let kept = Settings::load(&fixture.folders.settings)
        .expect("they were saved")
        .0
        .graphics
        .headset_height;
    assert!((kept - 0.225).abs() < 0.011, "{kept}");
}

#[test]
fn while_all_is_loaded_the_headset_has_the_page_of_it() {
    let _turn = turn();
    let Some(mut fixture) = load(|_| {}) else { return };
    fixture.put_on(script());
    let mut seen = false;
    for _ in 0..200 {
        fixture.frames(1);
        if fixture.game.progress() != Some(rsz_app::game::Progress::Loading) {
            break;
        }
        let eye = fixture.eye(Eye::Left, "loading");
        seen |= eye.rgba.as_chunks::<4>().0.iter().any(|texel| texel[0] > 60);
    }
    assert!(seen, "the page stands in the dark");
    fixture.wait();
    fixture.frames(10);
    assert!(red(&fixture.eye(Eye::Left, "loaded")).1 > 60);
}

#[test]
fn without_a_headset_the_player_is_told_and_plays_in_the_window() {
    let _turn = turn();
    let Some(mut plain) = begin(|_| {}) else { return };
    plain.frames(5);
    let usual = plain.shown("plain");
    plain.frames(60 * 15);
    let later = plain.shown("plain later");
    drop(plain);
    let Some(mut fixture) = begin(|settings| settings.graphics.headset = true) else {
        return;
    };
    let empty = tempfile::tempdir().expect("a folder");
    let none = rsz_xr::HeadsetSystem::find_in_dir(empty.path()).expect_err("no loader is here");
    fixture.game.tell_of_headset(rsz_app::xr::start::why(&none));
    fixture.frames(5);
    let told = fixture.shown("told");
    assert!(fixture.game.headset().is_none());
    assert!(!same(&usual, &told), "the word is in the window");
    // it goes by, and the picture is to the bit the one of every game
    fixture.frames(60 * 15);
    assert!(
        same(&later, &fixture.shown("told long ago")),
        "not the picture of a game which never looked for a headset"
    );
}
