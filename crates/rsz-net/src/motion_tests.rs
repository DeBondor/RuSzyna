// SPDX-License-Identifier: MPL-2.0
use super::*;
use rsz_core::{Rng, TrackId, VehicleId, WalkerId};

fn report(time: f64, travelled: f64, speed: f64, acceleration: f64) -> TrainMotion {
    TrainMotion {
        train: VehicleId(1),
        time,
        track: TrackId(1),
        along: 0.0,
        reversed: false,
        run: 0,
        travelled,
        position: DVec3::new(travelled, 0.0, 0.0),
        speed,
        acceleration,
    }
}

/// A drive: speeds up to 25 m/s, goes on, brakes to a stop, stands, goes back.
fn drive(time: f64) -> TrainMotion {
    let steps = [
        (5.0, 0.0),
        (25.0, 1.0),
        (20.0, 0.0),
        (25.0, -1.0),
        (5.0, 0.0),
        (10.0, -0.5),
        (1e9, 0.0),
    ];
    let (mut place, mut speed, mut left) = (0.0, 0.0, time.max(0.0));
    for (length, acceleration) in steps {
        let passed = left.min(length);
        place += speed * passed + 0.5 * acceleration * passed * passed;
        speed += acceleration * passed;
        left -= passed;
        if left <= 0.0 {
            return report(time, place, speed, acceleration);
        }
    }
    report(time, place, speed, 0.0)
}

struct Seen {
    /// The error against the drive at the moment shown, and at this moment: 95 % and the worst, m.
    right: (f64, f64),
    present: (f64, f64),
    /// The largest leap beyond what the speed explains, m.
    leap: f64,
    delay: f64,
}

/// Shows the drive over a line with this delay, loss and doubling; frames of 15 to 55 ms.
fn watch(playout: Playout, way: (f64, f64), loss: f64) -> Seen {
    let mut line = Rng::named(11, "line");
    let mut buffer = TrainBuffer::new(playout);
    let mut underway: Vec<(f64, TrainMotion)> = Vec::new();
    let (mut told, mut now, mut last): (f64, f64, Option<ShownTrain>) = (0.0, 0.0, None);
    let (mut right, mut present, mut leap, mut delay) = (Vec::new(), Vec::new(), 0.0_f64, 0.0_f64);
    while now < 90.0 {
        let frame = line.range(0.015, 0.055);
        now += frame;
        while told < now {
            if line.unit() >= loss {
                underway.push((told + line.range(way.0, way.1), drive(told)));
                if line.unit() < 0.1 {
                    underway.push((told + line.range(way.0, way.1), drive(told)));
                }
            }
            told += 0.1;
        }
        underway.retain(|(comes, report)| {
            if *comes <= now {
                buffer.add(*report, *comes);
            }
            *comes > now
        });
        buffer.advance(now);
        let Some(shown) = buffer.shown() else { continue };
        assert!((shown.anchor.travelled + shown.from_anchor - shown.travelled).abs() < 1e-9);
        if now > 3.0 {
            right.push((shown.travelled - drive(now - shown.delay).travelled).abs());
            present.push((shown.travelled - drive(now).travelled).abs());
            delay = delay.max(shown.delay);
            if let Some(last) = last {
                let explained = 0.5 * (last.speed + shown.speed) * frame;
                leap = leap.max((shown.travelled - last.travelled - explained).abs());
            }
        }
        last = Some(shown);
    }
    let rank = |mut errors: Vec<f64>| {
        errors.sort_by(f64::total_cmp);
        (errors[errors.len() * 95 / 100], *errors.last().unwrap())
    };
    Seen {
        right: rank(right),
        present: rank(present),
        leap,
        delay,
    }
}

#[test]
fn the_past_is_shown_as_it_was() {
    let seen = watch(Playout::default(), (0.01, 0.04), 0.0);
    assert!(seen.right.0 < 0.01 && seen.right.1 < 0.1, "{:?}", seen.right);
    assert!(seen.leap < 0.02, "{}", seen.leap);
    assert!((0.1..0.17).contains(&seen.delay), "{}", seen.delay);
}

#[test]
fn a_bad_line_costs_delay_and_not_smoothness() {
    let seen = watch(Playout::default(), (0.05, 0.15), 0.1);
    assert!(seen.right.0 < 0.03 && seen.right.1 < 0.6, "{:?}", seen.right);
    assert!(seen.leap < 0.03, "{}", seen.leap);
    assert!((0.2..0.5).contains(&seen.delay), "{}", seen.delay);
}

#[test]
fn the_present_is_shown_for_those_who_need_it() {
    let seen = watch(Playout::Present, (0.01, 0.04), 0.05);
    assert_eq!(seen.delay, 0.0);
    assert!(
        seen.present.0 < 0.06 && seen.present.1 < 0.6,
        "{:?}",
        seen.present
    );
    assert!(seen.leap < 0.03, "{}", seen.leap);
    // in the past everything is behind by the delay times the speed
    let past = watch(Playout::default(), (0.01, 0.04), 0.05);
    assert!(past.present.0 > 2.0);
}

#[test]
fn without_news_it_goes_on_and_then_stops() {
    let mut buffer = TrainBuffer::new(Playout::Present);
    buffer.add(report(0.0, 0.0, 20.0, 0.0), 0.0);
    let mut last = 0.0;
    for step in 0..4000 {
        let now = f64::from(step) * 0.01;
        buffer.advance(now);
        let shown = buffer.shown().unwrap();
        assert!(shown.travelled >= last - 1e-9);
        last = shown.travelled;
        if (now - 2.0).abs() < 1e-9 {
            assert!((shown.travelled - 40.0).abs() < 1e-6 && (shown.guessed - 2.0).abs() < 1e-9);
        }
    }
    // 60 m in three seconds, and 80 m of slowing down by 2.5 m/s2
    assert!((last - 140.0).abs() < 0.1, "{last}");
    assert_eq!(buffer.shown().unwrap().speed, 0.0);
    // one which brakes stops where it would, and doesn't turn round
    let mut buffer = TrainBuffer::new(Playout::Present);
    buffer.add(report(0.0, 0.0, 2.0, -1.0), 0.0);
    for step in 0..500 {
        buffer.advance(f64::from(step) * 0.01);
    }
    let shown = buffer.shown().unwrap();
    assert!((shown.travelled - 2.0).abs() < 1e-9 && shown.speed == 0.0);
}

#[test]
fn a_big_error_is_a_jump_and_a_small_one_is_not() {
    for (error, jumps) in [(2.0, false), (500.0, true)] {
        let mut buffer = TrainBuffer::new(Playout::Present);
        buffer.add(report(0.0, 0.0, 10.0, 0.0), 0.0);
        buffer.advance(0.0);
        buffer.advance(0.5);
        let before = buffer.shown().unwrap().travelled;
        buffer.add(report(0.5, 5.0 + error, 10.0, 0.0), 0.5);
        buffer.advance(0.5);
        assert_eq!(buffer.take_jump(), jumps);
        assert!(!buffer.take_jump());
        let after = buffer.shown().unwrap().travelled;
        assert!(
            (after - before - if jumps { error } else { 0.0 }).abs() < 0.05,
            "{before} {after}"
        );
        for step in 0..300 {
            buffer.advance(0.5 + f64::from(step) * 0.01);
        }
        let shown = buffer.shown().unwrap();
        assert!((shown.travelled - (5.0 + error + 29.9)).abs() < 0.01, "{shown:?}");
    }
}

#[test]
fn another_run_begins_anew() {
    let mut buffer = TrainBuffer::new(Playout::Present);
    buffer.add(report(1.0, 700.0, 0.0, 0.0), 1.0);
    buffer.advance(1.0);
    buffer.add(
        TrainMotion {
            run: 1,
            ..report(1.5, 0.0, 0.0, 0.0)
        },
        1.5,
    );
    buffer.advance(1.5);
    assert_eq!(buffer.shown().unwrap().travelled, 0.0);
    assert!(buffer.take_jump());
    // a late one of the run before is of no interest, neither is one which came already
    assert!(!buffer.add(report(1.2, 700.0, 0.0, 0.0), 1.6));
    assert!(!buffer.add(
        TrainMotion {
            run: 1,
            ..report(1.5, 0.0, 0.0, 0.0)
        },
        1.6
    ));
    assert_eq!(buffer.latest().unwrap().run, 1);
}

#[test]
fn a_pause_stands_and_goes_on() {
    let mut buffer = TrainBuffer::new(Playout::default());
    for step in 0..50 {
        let now = f64::from(step) * 0.1;
        buffer.add(report(now - 0.05, 20.0 * (now - 0.05), 20.0, 0.0), now);
        buffer.advance(now);
    }
    let before = buffer.shown().unwrap();
    // the pause is known a moment late: the time of the world goes back a little and stands
    for _ in 0..100 {
        buffer.advance(4.85);
    }
    let shown = buffer.shown().unwrap();
    assert!(
        (shown.travelled - before.travelled).abs() < 1.5,
        "{before:?} {shown:?}"
    );
    assert!(!buffer.take_jump());
}

#[test]
fn any_reports_are_shown_somewhere() {
    let mut random = Rng::named(1, "any");
    let mut buffer = TrainBuffer::new(Playout::default());
    let mut now = 0.0;
    for _ in 0..20_000 {
        now += random.range(-0.5, 0.6);
        let one = report(
            now + random.range(-3.0, 3.0),
            random.range(-1e6, 1e6),
            random.range(-200.0, 200.0),
            random.range(-50.0, 50.0),
        );
        buffer.add(
            TrainMotion {
                run: random.next_u64().is_multiple_of(8).into(),
                ..one
            },
            now,
        );
        buffer.advance(now);
        let shown = buffer.shown().unwrap();
        assert!(shown.travelled.is_finite() && shown.speed.is_finite() && shown.position.is_finite());
    }
    assert!(buffer.reports.len() <= KEPT);
}

fn step_of(time: f64, frame: Frame, position: DVec3, yaw: f64) -> WalkerMotion {
    WalkerMotion {
        walker: WalkerId(1),
        time,
        frame,
        position,
        yaw,
        pitch: 0.0,
        posture: 0,
        action: 0,
    }
}

#[test]
fn a_person_walks_smoothly_and_changes_the_frame() {
    let mut line = Rng::named(2, "line");
    let mut buffer = WalkerBuffer::new(Playout::default());
    let wagon = Frame::Vehicle(VehicleId(3));
    // walks at 1.5 m/s along a platform, and from the fifth second on in the wagon
    let walk = |time: f64| {
        let frame = if time < 5.0 { Frame::World } else { wagon };
        step_of(time, frame, DVec3::new(1.5 * time, 0.0, 0.0), 0.0)
    };
    let mut underway: Vec<(f64, WalkerMotion)> = (0..200)
        .map(|i| f64::from(i) * 0.05)
        .filter_map(|time| {
            let comes = time + line.range(0.02, 0.06);
            (line.unit() > 0.05).then(|| (comes, walk(time)))
        })
        .collect();
    let mut last: Option<ShownWalker> = None;
    for frame in 0..600 {
        let now = f64::from(frame) / 60.0;
        underway.retain(|(comes, one)| {
            if *comes <= now {
                buffer.add(*one, *comes);
            }
            *comes > now
        });
        buffer.advance(now);
        let Some(shown) = buffer.shown() else { continue };
        if let Some(last) = last.filter(|_| now > 0.5) {
            let step = shown.position.x - last.position.x;
            assert!((-0.02..0.08).contains(&step), "{step} at {now}");
        }
        if now > 5.3 {
            assert_eq!(shown.frame, wagon);
            assert!((shown.velocity.x - 1.5).abs() < 0.1);
        }
        last = Some(shown);
    }
}

#[test]
fn a_person_turns_the_short_way() {
    let mut buffer = WalkerBuffer::new(Playout::Past {
        least: 0.1,
        most: 0.1,
    });
    buffer.add(step_of(0.0, Frame::World, DVec3::ZERO, 0.1), 0.0);
    buffer.add(
        step_of(0.2, Frame::World, DVec3::ZERO, std::f64::consts::TAU - 0.1),
        0.0,
    );
    buffer.advance(0.2);
    let yaw = buffer.shown().unwrap().yaw;
    assert!(yaw.abs() < 1e-9, "{yaw}");
}

#[test]
fn a_train_which_hit_something_stops_at_once() {
    let mut buffer = TrainBuffer::new(Playout::Present);
    let mut now = 0.0;
    let mut frame = |buffer: &mut TrainBuffer, report: Option<TrainMotion>| {
        now += 0.02;
        if let Some(report) = report {
            buffer.add(report, now);
        }
        buffer.advance(now);
        buffer.shown().unwrap()
    };
    for step in 0..50 {
        let time = f64::from(step) * 0.02;
        frame(&mut buffer, Some(report(time, 20.0 * time, 20.0, 0.0)));
    }
    // it stands since 0.98 s, and the news of it takes 0.2 s
    for _ in 0..10 {
        frame(&mut buffer, None);
    }
    let shown = frame(&mut buffer, Some(report(1.0, 19.6, 0.0, 0.0)));
    assert!(
        (3.0..5.0).contains(&(shown.travelled - 19.6)),
        "{}",
        shown.travelled
    );
    // it goes back to where it stands, quickly, slower and slower, and not beyond
    let (mut last, mut seconds) = (shown, 0.0);
    while (last.travelled - 19.6).abs() > 0.006 {
        let shown = frame(&mut buffer, None);
        assert!(shown.travelled <= last.travelled && shown.travelled >= 19.6);
        assert!(shown.speed <= 0.0 && shown.speed >= last.speed.min(-14.0));
        last = shown;
        seconds += 0.02;
        assert!(seconds < 2.5);
    }
    let shown = (0..5).map(|_| frame(&mut buffer, None)).last().unwrap();
    assert_eq!(shown.speed, 0.0);
    // hard braking isn't a hit
    let mut buffer = TrainBuffer::new(Playout::Present);
    buffer.add(report(0.0, 0.0, 20.0, 0.0), 0.0);
    buffer.advance(0.5);
    buffer.add(report(0.5, 9.6, 18.5, -3.0), 0.5);
    buffer.advance(0.52);
    assert!(buffer.shown().unwrap().speed > 15.0);
}

#[test]
fn a_moment_right_at_a_report_is_nothing_special() {
    // shown at the moment of a report exactly, as with frames and reports of one beat, when the report after it comes
    let mut buffer = TrainBuffer::new(Playout::Past {
        least: 0.0,
        most: 0.5,
    });
    let (first, second) = (report(0.0, 0.0, 20.0, 0.0), report(0.125, 2.5, 20.0, 0.0));
    assert_eq!(between(&first, &second, 0.0).speed, 20.0);
    buffer.add(first, 0.0);
    // the delay is 0.1 s at first
    buffer.advance(0.1);
    assert_eq!(buffer.time, 0.0);
    buffer.add(second, 0.1);
    let delay = buffer.delay.delay;
    buffer.advance(0.12);
    let shown = buffer.shown().unwrap();
    assert!((shown.speed - 20.0).abs() < 1.0, "{}", shown.speed);
    assert!(
        (shown.travelled - 20.0 * (0.12 - delay)).abs() < 0.02,
        "{}",
        shown.travelled
    );
}

#[test]
fn a_train_which_has_stopped_between_two_reports_stood_before_the_second() {
    // braked at 1 m/s2 from 0.14 m/s: it stands after 0.14 s, and the next report is of 0.24 s
    let (first, second) = (report(0.0, 5.0, 0.14, -1.0), report(0.24, 5.0098, 0.0, 0.0));
    for step in 0..=24 {
        let time = f64::from(step) * 0.01;
        let braked = time.min(0.14);
        let shown = between(&first, &second, time);
        assert!(
            (shown.place - (5.0 + 0.14 * braked - 0.5 * braked * braked)).abs() < 1e-6,
            "{time}: {shown:?}"
        );
        assert!((shown.speed - (0.14 - braked)).abs() < 1e-6, "{time}: {shown:?}");
    }
    // one which braked later than that isn't said to have stood
    let second = report(0.24, 5.03, 0.0, 0.0);
    assert!(between(&first, &second, 0.2).speed > 0.01);
}

#[test]
fn the_delay_changes_without_a_jolt() {
    let mut buffer = TrainBuffer::new(Playout::Past {
        least: 0.06,
        most: 0.5,
    });
    // at 8 m/s, told ten times in a second; after five seconds the news takes 0.3 s longer
    let (mut told, mut last, mut most) = (0, None::<f64>, 0.0_f64);
    for frame in 0..1000 {
        let now = f64::from(frame) * 0.02;
        let late = if now < 5.0 { 0.05 } else { 0.35 };
        while f64::from(told) * 0.1 + late <= now {
            let time = f64::from(told) * 0.1;
            buffer.add(report(time, 8.0 * time, 8.0, 0.0), now);
            told += 1;
        }
        buffer.advance(now);
        if let Some(shown) = buffer.shown().filter(|_| now > 1.0)
            && let Some(last) = last.replace(shown.speed)
        {
            most = most.max((shown.speed - last).abs());
        }
    }
    let delay = buffer.shown().expect("it is shown").delay;
    assert!(delay > 0.35, "{delay}");
    // 1 m/s2
    assert!(most < 0.02, "{most} m/s from one frame to the next");
}
