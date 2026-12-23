// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_signalling_ie1.cpp

use super::*;

const LINE: SpeedLimit = SpeedLimit::Line;
const STOP: Intent = Intent {
    kind: IntentKind::Stop,
    speed: LINE,
    left_track: false,
    absolute: false,
    hump: None,
};
const SHUNT: Intent = Intent {
    kind: IntentKind::Shunting,
    ..STOP
};

fn kmh(speed: i32) -> SpeedLimit {
    SpeedLimit::Kmh(speed)
}

fn main_head(lamps: &str, stripes: &str) -> Head {
    Head {
        stripes: stripes.to_owned(),
        ..Head::new(SignalKind::Main, lamps)
    }
}

fn disc(kind: SignalKind, lamps: &str, arms: u8) -> Head {
    Head {
        arms,
        ..Head::new(kind, lamps)
    }
}

fn shown(name: &str, head: &Head) -> Indication {
    PolishSignals.interpret(&Aspect::named(name), head)
}

fn proceeding(speed: SpeedLimit) -> Indication {
    Indication {
        train: Authority::Proceed,
        speed: Some(speed),
        ..Indication::default()
    }
}

fn composed(asked: Intent, next: Option<Indication>, head: &Head) -> String {
    let aspect = PolishSignals.compose(&asked, next.as_ref(), head);
    aspect.map_or("none".to_owned(), |aspect| aspect.name.to_string())
}

fn repeated(told: Indication, head: &Head) -> String {
    PolishSignals.repeat(&told, head).name.to_string()
}

/// The lamps as the lights event of a template writes them.
fn lamps(name: &str, head: &Head) -> Vec<i32> {
    let lit = PolishSignals.lamps_of(&Aspect::named(name), head);
    lit.lamps.into_iter().map(|state| state as i32).collect()
}

fn stripes(name: &str, head: &Head) -> Vec<LampState> {
    PolishSignals.lamps_of(&Aspect::named(name), head).stripes
}

#[test]
fn the_lights_give_a_speed_and_tell_of_the_next_signal() {
    let head = main_head("zpcpb", "p");
    let (full, hundred, forty, stop) = (
        Expectation::LineSpeed,
        Expectation::Speed(100),
        Expectation::Speed(40),
        Expectation::Stop,
    );
    for (name, speed, ahead) in [
        ("S2", LINE, full),
        ("S3", LINE, hundred),
        ("S4", LINE, forty),
        ("S5", LINE, stop),
        ("S10", kmh(40), full),
        ("S11", kmh(40), hundred),
        ("S12", kmh(40), forty),
        ("S13", kmh(40), stop),
        ("S10a", kmh(60), full),
        ("S11a", kmh(60), hundred),
        ("S12a", kmh(60), forty),
        ("S13a", kmh(60), stop),
    ] {
        let scope = if speed == LINE {
            Scope::UntilNextSignal
        } else {
            Scope::UntilSwitchesCleared
        };
        let expected = Indication {
            ahead,
            scope,
            shunting: Shunting::Forbidden,
            ..proceeding(speed)
        };
        assert_eq!(shown(name, &head), expected, "{name}");
    }
}

#[test]
fn the_green_stripe_gives_a_hundred() {
    let head = main_head("zpcpb", "z");
    let s6 = Indication {
        scope: Scope::UntilSwitchesCleared,
        shunting: Shunting::Forbidden,
        ahead: Expectation::LineSpeed,
        ..proceeding(kmh(100))
    };
    assert_eq!(shown("S6", &head), s6);
    assert_eq!(shown("S7", &head).ahead, Expectation::Speed(100));
    assert_eq!(shown("S8", &head).ahead, Expectation::Speed(40));
    assert_eq!(shown("S9", &head).ahead, Expectation::Stop);
    // it can't show S10a, and a doubtful signal is a stop
    assert_eq!(shown("S10a", &head).train, Authority::Stop);
}

#[test]
fn stop_and_the_substitute_signal() {
    let head = main_head("zpcpb", "");
    let stop = shown("S1", &head);
    assert_eq!(
        (stop.train, stop.shunting),
        (Authority::Stop, Shunting::Forbidden)
    );
    let substitute = shown("Sz", &head);
    assert_eq!(
        (substitute.train, substitute.speed),
        (Authority::OnSight, Some(kmh(40)))
    );
    assert_eq!(substitute.scope, Scope::UntilNextSignal);
    let mut exit = Head {
        exit: true,
        ..head.clone()
    };
    assert_eq!(shown("Sz", &exit).scope, Scope::UntilSwitchesCleared);
    exit.exit_to_automatic_block = true;
    assert_eq!(shown("Sz", &exit).scope, Scope::UntilSignalPassedAtProceed);
    // W24 is lit with Sz
    let left = Head {
        left_track_indicator: true,
        ..head.clone()
    };
    let asked = Intent {
        kind: IntentKind::Substitute,
        left_track: true,
        ..STOP
    };
    let aspect = PolishSignals.compose(&asked, None, &left).unwrap();
    assert!(aspect.left_track && PolishSignals.interpret(&aspect, &left).left_track);
    // a dark or a doubtful signal is a stop
    assert_eq!(PolishSignals.dark(&head).train, Authority::Stop);
    assert_eq!(shown("S99", &head).train, Authority::Stop);
    let cancelled = Head {
        cancelled: true,
        ..head
    };
    assert_eq!(PolishSignals.dark(&cancelled).train, Authority::None);
    assert_eq!(shown("S2", &cancelled).train, Authority::None);
}

#[test]
fn a_block_at_stop_is_passed_on_sight() {
    let mut block = Head::new(SignalKind::Block, "zpc");
    let expected = Indication {
        train: Authority::StopThenOnSight,
        speed: Some(kmh(40)),
        scope: Scope::UntilSignalPassedAtProceed,
        shunting: Shunting::Forbidden,
        ..Indication::default()
    };
    assert_eq!(shown("S1", &block), expected);
    assert_eq!(PolishSignals.dark(&block), expected);
    block.freight_may_pass_at_stop = true;
    assert!(shown("S1", &block).freight_may_pass_at_stop);
    // no stop at the last one when it is dark
    block.last_automatic = true;
    let dark = PolishSignals.dark(&block);
    assert_eq!((dark.train, dark.ahead), (Authority::OnSight, Expectation::Stop));
    assert_eq!(shown("S1", &block).train, Authority::StopThenOnSight);
}

#[test]
fn a_blinking_green_of_the_automatic_block_tells_of_two_free_blocks() {
    let mut block = Head::new(SignalKind::Block, "zpc");
    assert_eq!(shown("S3", &block).ahead, Expectation::BlocksFree(2));
    block.last_automatic = true;
    assert_eq!(shown("S3", &block).ahead, Expectation::Speed(100));
    let main = main_head("zpc", "");
    assert_eq!(shown("S3", &main).ahead, Expectation::Speed(100));
}

#[test]
fn the_aspect_follows_the_route_and_the_next_signal() {
    let orange = main_head("zpcpb", "p");
    let green = main_head("zpcpb", "z");
    let next = [
        proceeding(LINE),
        proceeding(kmh(100)),
        proceeding(kmh(60)),
        Indication::default(),
    ];
    for (speed, head, names) in [
        (LINE, &orange, ["S2", "S3", "S4", "S5"]),
        (kmh(100), &green, ["S6", "S7", "S8", "S9"]),
        (kmh(60), &orange, ["S10a", "S11a", "S12a", "S13a"]),
        (kmh(40), &orange, ["S10", "S11", "S12", "S13"]),
    ] {
        let shown = next.map(|next| composed(Intent::proceed(speed), Some(next), head));
        assert_eq!(shown, names);
    }
    // with the next signal not known one which depends on it announces the stop
    let forty = Intent::proceed(kmh(40));
    assert_eq!(composed(forty, None, &orange), "S13");
    let independent = Head {
        dependent_on_next: false,
        ..orange.clone()
    };
    assert_eq!(composed(forty, None, &independent), "S10");
    // a next signal at Sz counts as one at stop
    let substitute = Indication {
        train: Authority::OnSight,
        ..Indication::default()
    };
    assert_eq!(composed(Intent::proceed(LINE), Some(substitute), &orange), "S5");
}

#[test]
fn a_head_without_the_aspect_shows_one_which_allows_less() {
    let mut head = main_head("zcpb", "");
    for (speed, next, name) in [
        (40, Indication::default(), "S1"),
        (40, proceeding(kmh(40)), "S1"),
        (40, proceeding(kmh(100)), "S11"),
        (100, proceeding(LINE), "S10"),
        (60, proceeding(LINE), "S10"),
    ] {
        assert_eq!(composed(Intent::proceed(kmh(speed)), Some(next), &head), name);
    }
    assert_eq!(composed(SHUNT, None, &head), "none");
    let substitute = Intent {
        kind: IntentKind::Substitute,
        ..STOP
    };
    assert_eq!(composed(substitute, None, &head), "Sz");
    assert_eq!(composed(substitute, None, &main_head("zpc", "")), "none");
    head.shunting = true;
    assert_eq!(composed(SHUNT, None, &head), "Ms2");
}

#[test]
fn a_speed_indicator_lets_the_train_go_faster() {
    let head = Head {
        speed_indicators: vec![50, 60, 70, 80, 90],
        left_track_indicator: true,
        ..main_head("zpcpb", "")
    };
    let compose = |asked: Intent| {
        PolishSignals
            .compose(&asked, Some(&proceeding(LINE)), &head)
            .unwrap()
    };
    let aspect = compose(Intent {
        left_track: true,
        ..Intent::proceed(kmh(80))
    });
    assert_eq!((&*aspect.name, aspect.speed_indicator), ("S10", Some(80)));
    let told = PolishSignals.interpret(&aspect, &head);
    assert!(aspect.left_track && told.left_track);
    assert_eq!(told.speed, Some(kmh(80)));
    assert_eq!(compose(Intent::proceed(kmh(85))).speed_indicator, Some(80));
    assert_eq!(compose(Intent::proceed(kmh(40))).speed_indicator, None);
}

#[test]
fn the_signal_before_announces_the_aspect_and_not_its_indicator() {
    let lit = Head {
        speed_indicators: vec![100],
        ..main_head("zpcpb", "")
    };
    let asked = Intent::proceed(kmh(100));
    let aspect = PolishSignals
        .compose(&asked, Some(&proceeding(LINE)), &lit)
        .unwrap();
    assert_eq!((&*aspect.name, aspect.speed_indicator), ("S10", Some(100)));
    let raised = PolishSignals.interpret(&aspect, &lit);
    assert_eq!((raised.speed, raised.announced), (Some(kmh(100)), Some(kmh(40))));
    let before = main_head("zpcpb", "");
    assert_eq!(composed(Intent::proceed(LINE), Some(raised), &before), "S4");
    assert_eq!(repeated(raised, &Head::new(SignalKind::Distant, "zp")), "Os4");
    // a plate raises every aspect of a lower speed and leaves the others
    let plate = Head {
        speed_plate: Some(50),
        ..main_head("zpcpb", "p")
    };
    let speeds = |name| (shown(name, &plate).speed, shown(name, &plate).announced);
    assert_eq!(speeds("S10"), (Some(kmh(50)), Some(kmh(40))));
    assert_eq!(speeds("S10a"), (Some(kmh(60)), None));
    assert_eq!(speeds("S2"), (Some(LINE), None));
}

#[test]
fn four_aspects_show_a_blinking_green_before_the_orange() {
    let mut block = Head {
        four_aspect_block: true,
        ..Head::new(SignalKind::Block, "zpc")
    };
    let at_s5 = shown("S5", &block);
    let go = Intent::proceed(LINE);
    assert_eq!(composed(go, Some(at_s5), &block), "S3");
    assert_eq!(composed(go, Some(Indication::default()), &block), "S5");
    assert_eq!(composed(go, Some(shown("S3", &block)), &block), "S2");
    block.four_aspect_block = false;
    assert_eq!(composed(go, Some(at_s5), &block), "S2");
}

#[test]
fn discs_and_repeaters_tell_of_their_signal() {
    let disc = Head::new(SignalKind::Distant, "zp");
    let head = main_head("zpcpb", "z");
    assert_eq!(repeated(Indication::default(), &disc), "Os1");
    for (name, repeats) in [("S2", "Os2"), ("S6", "Os3"), ("S10", "Os4"), ("Sz", "Os1")] {
        assert_eq!(repeated(shown(name, &head), &disc), repeats);
    }
    let repeater = Head::new(SignalKind::Repeater, "zpb");
    assert_eq!(repeated(shown("S2", &head), &repeater), "Sp2");
    assert_eq!(repeated(shown("S10", &head), &repeater), "Sp4");
    let os4 = shown("Os4", &disc);
    assert_eq!(
        (os4.train, os4.speed, os4.ahead),
        (Authority::Proceed, None, Expectation::Speed(40))
    );
    assert_eq!(PolishSignals.dark(&disc).ahead, Expectation::Stop);
}

#[test]
fn shunting_discs_and_the_shunting_signal_of_a_main_one() {
    let disc = Head::new(SignalKind::Shunting, "nb");
    let told = shown("Ms1", &disc);
    assert_eq!(
        (told.train, told.shunting),
        (Authority::None, Shunting::Forbidden)
    );
    assert_eq!(shown("Ms2", &disc).shunting, Shunting::Permitted);
    assert_eq!(composed(STOP, None, &disc), "Ms1");
    assert_eq!(composed(Intent::proceed(LINE), None, &disc), "none");
    let main = Head {
        shunting: true,
        ..main_head("zpcpb", "")
    };
    // the trains still stop at it
    let told = shown("Ms2", &main);
    assert_eq!(
        (told.train, told.shunting),
        (Authority::Stop, Shunting::Permitted)
    );
}

#[test]
fn semaphores() {
    let one = disc(SignalKind::Main, "", 1);
    let two = Head {
        entry: true,
        ..disc(SignalKind::Main, "", 2)
    };
    assert_eq!(composed(STOP, None, &one), "Sr1");
    let stop = Some(Indication::default());
    assert_eq!(composed(Intent::proceed(LINE), stop, &one), "Sr2");
    // one arm can't give 40 km/h
    assert_eq!(composed(Intent::proceed(kmh(40)), None, &one), "Sr1");
    assert_eq!(composed(Intent::proceed(kmh(40)), None, &two), "Sr3");
    assert_eq!(shown("Sr2", &one).ahead, Expectation::Unknown);
    let sr3 = shown("Sr3", &two);
    assert_eq!((sr3.scope, sr3.speed), (Scope::WholeRoute, Some(kmh(40))));
}

#[test]
fn the_lamps_are_those_the_templates_light() {
    let five = main_head("zpcpb", "");
    for (name, lit) in [
        ("S1", [0, 0, 1, 0, 0]),
        ("S2", [1, 0, 0, 0, 0]),
        ("S3", [2, 0, 0, 0, 0]),
        ("S4", [0, 2, 0, 0, 0]),
        ("S5", [0, 1, 0, 0, 0]),
        ("S10", [1, 0, 0, 1, 0]),
        ("S11", [2, 0, 0, 1, 0]),
        ("S12", [0, 2, 0, 1, 0]),
        ("S13", [0, 1, 0, 1, 0]),
        ("Sz", [0, 0, 1, 0, 2]),
    ] {
        assert_eq!(lamps(name, &five), lit, "{name}");
    }
    // one orange lamp is the upper and the lower one
    let four = main_head("zcpb", "");
    assert_eq!(lamps("S4", &four), [0, 0, 2, 0]);
    assert_eq!(lamps("S11", &four), [2, 0, 1, 0]);
    assert_eq!(lamps("S13", &four), [0, 0, 0, 0]);
    // a place without a lamp isn't counted
    assert_eq!(lamps("S10", &main_head("xzcpb", "")), [1, 0, 1, 0]);
    let striped = Head {
        shunting: true,
        ..main_head("zpcpb", "z")
    };
    assert_eq!(lamps("S6", &striped), [1, 0, 0, 1, 0]);
    assert_eq!(lamps("Ms2", &striped), [0, 0, 0, 0, 1]);
    assert_eq!(stripes("S6", &striped), [LampState::On]);
    assert_eq!(stripes("S10", &striped), [LampState::Off]);
    let both = main_head("zpcpb", "zp");
    assert_eq!(stripes("S6", &both), [LampState::On, LampState::Off]);
    assert_eq!(stripes("S10a", &both), [LampState::Off, LampState::On]);
    assert_eq!(stripes("S10", &both), [LampState::Off, LampState::Off]);
    // the lower green alone, and the white lamp of a substitute signal alone
    assert_eq!(lamps("S2", &main_head("zcz", "")), [0, 0, 1]);
    assert_eq!(lamps("Sz", &main_head("b", "")), [2]);
}

#[test]
fn the_absolute_stop_before_a_tunnel() {
    let tunnel = Head::new(SignalKind::Block, "zcpc");
    let absolute = Intent {
        absolute: true,
        ..STOP
    };
    assert_eq!(composed(absolute, None, &tunnel), "S1a");
    assert_eq!(composed(STOP, None, &tunnel), "S1");
    assert_eq!(lamps("S1", &tunnel), [0, 1, 0, 0]);
    assert_eq!(lamps("S1a", &tunnel), [0, 1, 0, 2]);
    let told = shown("S1a", &tunnel);
    assert_eq!(
        (told.train, told.freight_may_pass_at_stop),
        (Authority::Stop, false)
    );
    assert_eq!(shown("S1", &tunnel).train, Authority::StopThenOnSight);
    // with one red lamp it stays at S1
    let plain = Head::new(SignalKind::Block, "zcp");
    assert_eq!(composed(absolute, None, &plain), "S1");
    assert!(!PolishSignals.can_show("S1a", &main_head("zcpc", "")));
}

#[test]
fn the_old_aspects_are_read_and_never_composed() {
    let greens = main_head("zcz", "");
    let told = shown("S-odw1", &greens);
    assert_eq!(
        (told.train, told.speed, told.ahead),
        (Authority::Proceed, Some(kmh(40)), Expectation::Proceed)
    );
    assert_eq!(lamps("S-odw1", &greens), [1, 0, 1]);
    assert!(!PolishSignals.can_show("S-odw1", &main_head("zcp", "")));
    let old = main_head("pcz", "");
    let told = shown("S-odw2", &old);
    assert_eq!((told.speed, told.ahead), (Some(LINE), Expectation::Speed(40)));
    let disc = Head::new(SignalKind::Distant, "pz");
    assert_eq!(shown("Os-odw", &disc).ahead, Expectation::Speed(40));
    let repeater = Head::new(SignalKind::Repeater, "pbz");
    assert_eq!(shown("Sp-odw", &repeater).ahead, Expectation::Speed(40));
    let next = proceeding(kmh(40));
    assert_eq!(composed(Intent::proceed(LINE), Some(next), &old), "S4");
    assert_eq!(repeated(next, &repeater), "Sp4");
}

#[test]
fn a_signal_not_interlocked_with_the_next_one_is_silent_of_it() {
    let mut head = main_head("zpcpb", "");
    assert_eq!(shown("S2", &head).ahead, Expectation::LineSpeed);
    head.dependent_on_next = false;
    assert_eq!(shown("S2", &head).ahead, Expectation::Unknown);
    assert_eq!(shown("S10", &head).ahead, Expectation::Unknown);
    assert_eq!(shown("S5", &head).ahead, Expectation::Stop);
    // one before a signal which tells nothing announces the stop
    let silent = Indication {
        train: Authority::None,
        ..Indication::default()
    };
    let before = main_head("zpcpb", "");
    assert_eq!(composed(Intent::proceed(LINE), Some(silent), &before), "S5");
    head.short_block = true;
    head.short_block_after_next = true;
    let told = shown("S5", &head);
    assert!(told.short_block && told.short_block_after_next);
}

#[test]
fn shaped_warning_discs() {
    let two = disc(SignalKind::Distant, "", 1);
    let three = disc(SignalKind::Distant, "", 2);
    let fixed = disc(SignalKind::Distant, "", 0);
    let stop = Indication::default();
    assert_eq!(repeated(stop, &two), "Od1");
    assert_eq!(repeated(proceeding(LINE), &two), "Od2");
    assert_eq!(shown("Od2", &two).ahead, Expectation::Speed(40));
    assert_eq!(repeated(stop, &three), "Ot1");
    assert_eq!(repeated(proceeding(LINE), &three), "Ot2");
    assert_eq!(repeated(proceeding(kmh(40)), &three), "Ot3");
    assert!(!PolishSignals.can_show("Od1", &three) && !PolishSignals.can_show("Os1", &two));
    assert_eq!(repeated(proceeding(LINE), &fixed), "On");
    assert_eq!(shown("On", &fixed).ahead, Expectation::Stop);
    assert!(!PolishSignals.can_show("On", &Head::new(SignalKind::Distant, "zp")));
}

#[test]
fn the_warning_disc_of_a_level_crossing() {
    let disc = Head::new(SignalKind::Crossing, "bbpp");
    assert_eq!(lamps("Osp1", &disc), [0, 0, 1, 1]);
    assert_eq!(lamps("Osp2", &disc), [1, 1, 0, 0]);
    assert_eq!(shown("Osp1", &disc).crossing_speed, Some(20));
    assert_eq!(shown("Osp2", &disc).crossing_speed, None);
    let dark = PolishSignals.dark(&disc);
    assert_eq!((dark.train, dark.crossing_speed), (Authority::Proceed, Some(20)));
    let go = Intent::proceed(LINE);
    assert_eq!(composed(go, None, &disc), "Osp2");
    assert_eq!(composed(STOP, None, &disc), "Osp1");
    assert_eq!(composed(go, None, &Head::new(SignalKind::Crossing, "pp")), "Osp1");
}

#[test]
fn shaped_shunting_and_blocking_discs() {
    let shaped = disc(SignalKind::Shunting, "", 1);
    let lit = Head::new(SignalKind::Shunting, "nb");
    let fixed = disc(SignalKind::Shunting, "", 0);
    assert_eq!(composed(SHUNT, None, &shaped), "M2");
    assert_eq!(composed(STOP, None, &shaped), "M1");
    let told = shown("M2", &shaped);
    assert_eq!(
        (told.train, told.shunting),
        (Authority::None, Shunting::Permitted)
    );
    for (name, head) in [("M1", &shaped), ("Ms2", &shaped), ("M2", &lit)] {
        assert_eq!(shown(name, head).shunting, Shunting::Forbidden, "{name}");
    }
    assert_eq!(composed(SHUNT, None, &fixed), "none");
    assert_eq!(composed(SHUNT, None, &lit), "Ms2");

    let blocking = disc(SignalKind::Blocking, "", 1);
    assert_eq!(composed(SHUNT, None, &blocking), "Z2");
    assert_eq!(composed(STOP, None, &blocking), "Z1");
    let told = |name| {
        let told = shown(name, &blocking);
        (told.train, told.shunting)
    };
    assert_eq!(told("Z1"), (Authority::Stop, Shunting::Forbidden));
    assert_eq!(told("Z2"), (Authority::None, Shunting::Permitted));
    // before a buffer stop it can't move
    let buffer_stop = disc(SignalKind::Blocking, "", 0);
    assert_eq!(composed(SHUNT, None, &buffer_stop), "none");
    assert_eq!(shown("Z2", &buffer_stop).train, Authority::Stop);
    assert_eq!(PolishSignals.dark(&blocking).train, Authority::Stop);
}

#[test]
fn the_disc_at_a_hump() {
    let lit = disc(SignalKind::Hump, "", 0);
    let shaped = disc(SignalKind::Hump, "", 1);
    let bid = |bids, head| {
        let asked = Intent {
            hump: Some(bids),
            ..SHUNT
        };
        composed(asked, None, head)
    };
    for (bids, name, on_shaped, speed) in [
        (Hump::PushSlowly, "Rt2", "Rt2", Some(3)),
        (Hump::PushModerately, "Rt3", "Rt3", Some(5)),
        (Hump::PullBack, "Rt4", "none", None),
        (Hump::CloseUp, "Rt5", "none", Some(15)),
    ] {
        assert_eq!(
            (bid(bids, &lit), bid(bids, &shaped)),
            (name.into(), on_shaped.into())
        );
        let told = shown(name, &lit);
        assert_eq!((told.hump, told.shunting_speed), (Some(bids), speed));
        assert_eq!(told.shunting, Shunting::Permitted);
    }
    // Rt4 of a shaped disc is doubtful
    let told = shown("Rt4", &shaped);
    assert_eq!(
        (told.hump, told.shunting),
        (Some(Hump::PushForbidden), Shunting::Forbidden)
    );
    assert_eq!(composed(STOP, None, &lit), "Rt1");
    assert_eq!(shown("Rt1", &lit).hump, Some(Hump::PushForbidden));
    assert_eq!(PolishSignals.dark(&lit).hump, Some(Hump::PushForbidden));
    assert_eq!(composed(SHUNT, None, &lit), "none");
}

#[test]
fn letters_of_other_systems_are_no_lamps() {
    let head = main_head("zółc?", "ż");
    assert_eq!(lamps("S1", &head).len(), 5);
    assert_eq!(lamps("S1", &head), [0, 0, 0, 1, 0]);
    assert_eq!(stripes("S1", &head), [LampState::Off]);
}
