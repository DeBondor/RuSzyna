// SPDX-License-Identifier: MPL-2.0
//! The controllers and the sheet, with the stand-in for a headset and without a graphics card.

use rsz_input::Command;
use rsz_xr::{
    ControllerSpec, MockHeadset, PoseScript, PoseSpec, RuntimeState, ScriptFrame, SessionEvent, SessionState,
};

use super::*;

const FRAME: f64 = 1.0 / 90.0;

fn frame(right: ControllerSpec) -> ScriptFrame {
    ScriptFrame {
        controllers: [ControllerSpec::default(), right],
        ..ScriptFrame::default()
    }
}

fn hand(aim: PoseSpec) -> ControllerSpec {
    ControllerSpec {
        connected: true,
        aim,
        ..ControllerSpec::default()
    }
}

fn worn(frames: Vec<ScriptFrame>) -> Worn {
    Worn::new(Box::new(MockHeadset::new(PoseScript {
        system_name: "made up".into(),
        eye_sizes: [(64, 64); 2],
        fov: Default::default(),
        hidden_area: [None, None],
        period_ns: 11_111_111,
        hold_last: true,
        frames,
    })))
}

fn mock(worn: &mut Worn) -> &mut MockHeadset {
    let any: &mut dyn std::any::Any = worn.headset();
    any.downcast_mut().expect("the stand-in")
}

/// A step where every ray meets `met`. What was asked for comes with it.
fn step(worn: &mut Worn, aims: Aims, met: &Met) -> (Did, Vec<bool>) {
    worn.begin().expect("a frame");
    let mut asked = Vec::new();
    let did = worn.follow(FRAME, aims, &|at| at.x < 640.0, &mut |_, touches| {
        asked.push(touches);
        met.clone()
    });
    worn.end().expect("its end");
    (did, asked)
}

fn commands(did: &Did) -> Vec<(Action, Phase)> {
    did.events
        .iter()
        .map(|event| (event.action, event.phase))
        .collect()
}

const HORN: Action = Action::Command(Command::HornHighActivate);

#[test]
fn a_control_is_pressed_in_the_same_frame_and_let_go_with_the_button() {
    let up = hand(PoseSpec::default());
    let down = ControllerSpec { primary: true, ..up };
    let mut worn = worn(vec![frame(up), frame(down), frame(down), frame(up)]);
    let horn = Met::Control("horn_bt".into());
    assert!(step(&mut worn, Aims::World, &horn).0.events.is_empty());
    let (did, asked) = step(&mut worn, Aims::World, &horn);
    assert_eq!((commands(&did), asked), (vec![(HORN, Phase::Press)], vec![true]));
    assert!(!did.clicks && did.press.is_none());
    let (did, asked) = step(&mut worn, Aims::World, &horn);
    assert!(asked.is_empty() && did.events.iter().all(|event| event.phase != Phase::Press));
    let (did, _) = step(&mut worn, Aims::World, &horn);
    assert_eq!(commands(&did), [(HORN, Phase::Release)]);
    // the hand felt both
    assert_eq!(mock(&mut worn).haptics_log().len(), 2);
}

#[test]
fn a_headset_which_is_taken_off_or_lost_lets_go_of_the_horn() {
    for is_lost in [false, true] {
        let up = hand(PoseSpec::default());
        let down = ControllerSpec { primary: true, ..up };
        let mut worn = worn(vec![frame(up), frame(down)]);
        let horn = Met::Control("horn_bt".into());
        step(&mut worn, Aims::World, &horn);
        assert_eq!(step(&mut worn, Aims::World, &horn).0.events.len(), 1);
        let did = if is_lost {
            mock(&mut worn).lose_session();
            worn.begin().expect_err("it is lost");
            worn.take_off()
        } else {
            mock(&mut worn).happen(SessionEvent::State(RuntimeState::Focused));
            mock(&mut worn).happen(SessionEvent::Presence(false));
            step(&mut worn, Aims::World, &horn).0
        };
        assert_eq!(commands(&did), [(HORN, Phase::Release)], "lost: {is_lost}");
        assert!(!worn.shows() && worn.glass().is_none());
    }
}

#[test]
fn on_a_page_the_button_presses_the_page_and_nothing_in_the_cab() {
    let up = hand(PoseSpec::default());
    let down = ControllerSpec { primary: true, ..up };
    let back = ControllerSpec {
        secondary: true,
        ..up
    };
    let rolls = ControllerSpec {
        thumbstick: [0.0, -1.0],
        ..up
    };
    let frames = [up, down, down, up, back, rolls].map(frame).to_vec();
    let mut worn = worn(frames);
    let horn = Met::Control("horn_bt".into());
    let did: Vec<Did> = (0..6)
        .map(|_| {
            let (did, asked) = step(&mut worn, Aims::Page, &horn);
            assert!(asked.is_empty() && did.events.is_empty());
            did
        })
        .collect();
    let presses: Vec<_> = did.iter().map(|did| did.press).collect();
    assert_eq!(presses, [None, Some(true), None, Some(false), None, None]);
    assert!(did[4].back && !did[3].back);
    assert!(did[5].wheel < 0.0, "down the page");
    let at = worn.pointer().expect("it points at the sheet");
    assert!((at.x - 640.0).abs() < 1.0, "{at}");
    assert_eq!(worn.headset().seat_height(), 0.0);
    // the button which closed the page is still held: the cab takes it for no press
    mock(&mut worn).show_frame(frame(down)).expect("a frame");
    step(&mut worn, Aims::Page, &horn);
    let (did, asked) = step(&mut worn, Aims::World, &horn);
    assert!(asked.is_empty() && did.events.is_empty());
    assert_eq!(did.press, Some(false));
}

/// The left half is covered by a window.
#[test]
fn beside_a_window_the_cab_still_has_its_controls() {
    let turned = |yaw_deg| {
        hand(PoseSpec {
            yaw_deg,
            ..PoseSpec::default()
        })
    };
    let horn = Met::Control("horn_bt".into());
    for (yaw, is_window) in [(12.0, true), (-12.0, false)] {
        let up = turned(yaw);
        let down = ControllerSpec { primary: true, ..up };
        let mut worn = worn(vec![frame(up), frame(down)]);
        step(&mut worn, Aims::Windows, &horn);
        let (did, asked) = step(&mut worn, Aims::Windows, &horn);
        assert_eq!(did.press.is_some(), is_window);
        assert_eq!(
            (asked.len(), did.events.len()),
            if is_window { (0, 0) } else { (1, 1) }
        );
    }
}

#[test]
fn a_press_over_nothing_is_a_click_of_who_is_on_foot() {
    let up = hand(PoseSpec::default());
    for (primary, secondary) in [(true, false), (false, true)] {
        let down = ControllerSpec {
            primary,
            secondary,
            ..up
        };
        let mut worn = worn(vec![frame(up), frame(down)]);
        step(&mut worn, Aims::World, &Met::Nothing);
        let (did, _) = step(&mut worn, Aims::World, &Met::Nothing);
        assert_eq!(did.clicks, primary);
        assert!(did.events.is_empty());
    }
}

#[test]
fn the_middle_of_the_view_follows_the_head_when_it_is_put_on_and_when_asked() {
    let head = |position, yaw_deg| PoseSpec {
        position,
        yaw_deg,
        pitch_deg: 10.0,
        ..PoseSpec::default()
    };
    let sits = |head, recenter| ScriptFrame {
        head,
        ..frame(ControllerSpec {
            recenter,
            ..hand(PoseSpec::default())
        })
    };
    let (first, other) = (head([0.3, 1.1, -0.2], 70.0), head([0.1, 1.4, 0.2], -30.0));
    let mut worn = worn(vec![
        sits(first, false),
        sits(first, false),
        sits(other, true),
        sits(other, false),
    ]);
    step(&mut worn, Aims::World, &Met::Nothing);
    let place = |worn: &mut Worn| {
        worn.begin().expect("a frame");
        let head = worn.frame.expect("it").head;
        worn.end().expect("its end");
        let ahead = head.rotation * DVec3::NEG_Z;
        (head.position.length(), ahead.x.abs(), ahead.y)
    };
    let (away, aside, up) = place(&mut worn);
    assert!(away < 1e-9 && aside < 1e-9, "it was put on here: {away} {aside}");
    assert!(
        (up - 10_f64.to_radians().sin()).abs() < 1e-9,
        "the horizon stays level"
    );
    let (did, _) = step(&mut worn, Aims::World, &Met::Nothing);
    assert!(did.recentres && did.events.is_empty());
    worn.recentre();
    let (away, aside, _) = place(&mut worn);
    assert!(away < 1e-9 && aside < 1e-9, "{away} {aside}");
}

#[test]
fn the_stick_raises_the_seat_and_the_height_is_told_once() {
    let rest = hand(PoseSpec::default());
    let raises = ControllerSpec {
        thumbstick: [0.0, 1.0],
        ..rest
    };
    let mut frames = vec![frame(raises); 90];
    frames.push(frame(rest));
    let mut worn = worn(frames);
    for _ in 0..90 {
        assert!(step(&mut worn, Aims::World, &Met::Nothing).0.height.is_none());
    }
    let (did, _) = step(&mut worn, Aims::World, &Met::Nothing);
    let height = did.height.expect("it is to be kept");
    assert!((height - RAISING).abs() < 1e-6, "{height} m in a second");
    assert!((worn.sheet().centre.y - Sheet::before(0.0, height).centre.y).abs() < 1e-9);
    assert!(step(&mut worn, Aims::World, &Met::Nothing).0.height.is_none());
}

#[test]
fn a_page_opens_where_the_head_is_turned_to() {
    let mut worn = worn(vec![ScriptFrame::default()]);
    step(&mut worn, Aims::World, &Met::Nothing);
    let turned = ScriptFrame {
        head: PoseSpec {
            yaw_deg: 90.0,
            ..PoseSpec::default()
        },
        ..ScriptFrame::default()
    };
    mock(&mut worn).show_frame(turned).expect("a frame");
    step(&mut worn, Aims::Page, &Met::Nothing);
    let to_the_left = Sheet::before(std::f64::consts::FRAC_PI_2, 0.0);
    assert!(worn.sheet().centre.distance(to_the_left.centre) < 1e-9);
    // and it stays there, whatever the head does
    mock(&mut worn)
        .show_frame(ScriptFrame::default())
        .expect("a frame");
    step(&mut worn, Aims::Page, &Met::Nothing);
    assert!(worn.sheet().centre.distance(to_the_left.centre) < 1e-9);
    step(&mut worn, Aims::World, &Met::Nothing);
    assert_eq!(worn.sheet(), Sheet::before(0.0, 0.0));
}

#[test]
fn a_session_which_was_closed_is_an_error_and_its_frame_is_ended() {
    let mut worn = worn(vec![ScriptFrame {
        state: SessionState::Exiting,
        ..ScriptFrame::default()
    }]);
    worn.begin().expect_err("it is over");
    assert_eq!(mock(&mut worn).submitted_frames().len(), 1);
}

#[test]
fn the_mouse_of_the_window_is_at_the_same_share_of_the_sheet() {
    assert_eq!(
        in_sheet(Vec2::new(960.0, 540.0), (1920, 1080)),
        Vec2::new(640.0, 400.0)
    );
    assert!(in_sheet(Vec2::ONE, (0, 0)).is_finite());
}
