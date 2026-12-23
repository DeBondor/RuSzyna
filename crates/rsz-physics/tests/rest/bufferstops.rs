// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_bufferstop_vehicle_characterisation.cpp
//! A vehicle running into the buffer stop at the end of its track. The numbers of the real vehicles are those the original
//! gives.

use std::fmt::Write as _;

use rsz_core::End;
use rsz_dynamics::bufferstop::{Definition, Installation, StopKind, StopOutcome, StopState};
use rsz_physics::collisions::buffer_stop_contact;
use rsz_physics::collisions::state::TrackEndState;
use rsz_physics::settings::{BufferStops, CollisionModel};
use rsz_physics::types::Damage;
use rsz_physics::{Event, Settings};

use crate::common::{self, told};
use crate::train::{Text, Train, real};

const KMH: f64 = 1.0 / 3.6;
const DT: f64 = 0.01;

fn settings(buffer_stops: BufferStops, collisions: CollisionModel) -> Settings {
    Settings {
        buffer_stops,
        collisions,
        ..Settings::default()
    }
}

fn marked() -> Settings {
    settings(BufferStops::Marked, CollisionModel::Physical)
}

fn stop_of(kind: StopKind) -> Box<Installation> {
    Box::new(Installation {
        stop: Definition::preset(kind),
        now: StopState::default(),
        track: "stub".to_owned(),
        end: 0,
        source: String::new(),
    })
}

fn contact(train: &mut Train, end: End) -> &mut TrackEndState {
    &mut train.vehicle_mut(0).state.track_ends[end]
}

fn stand_before(train: &mut Train, end: End, kind: StopKind) {
    contact(train, end).installation = Some(stop_of(kind));
}

/// The vehicle, the hit and the stop, as the original's test writes them.
fn state_text(train: &Train, end: End) -> String {
    let state = train.state(0);
    let contact = &state.track_ends[end];
    let stop = &contact.installation.as_ref().unwrap().now;
    let coupler = &state.couplers[end];
    let mut text = format!(
        "v {:.3}, touching {}, reported {}, speed {:.1}, worst {}, crushed {:.3}, pending ",
        state.body.velocity,
        contact.touching,
        contact.reported,
        contact.speed,
        contact.worst.name(),
        contact.vehicle_crush,
    );
    match &contact.pending {
        Some(notice) => {
            let (track, outcome) = (&notice.track, notice.outcome.name());
            write!(text, "{track}|{outcome}|{:.1}", notice.velocity).unwrap();
        }
        None => text += "-",
    }
    write!(
        text,
        "; stop: absorber {:.3}, slid {:.3}, crush {:.3}, demolished {}, overrun {}, climbed {}, peak {:.0} kN; end: crush {:.3}, \
         broken {}, derailed {}",
        stop.absorber,
        stop.slid,
        stop.crush,
        stop.demolished,
        stop.overrun,
        stop.climbed,
        stop.peak_force / 1000.0,
        coupler.crush,
        coupler.broken,
        state.body.damage.has(Damage::DERAILED),
    )
    .unwrap();
    text
}

/// The end of the vehicle runs into its stop from the gap at the speed towards it \[m/s\], as the frames step it: the hit taken, the
/// vehicle moved by its velocity. Until it is off the rails or off the stop again, for 20 s at most. Returns the state in the
/// step the hit was told in, and the one after.
fn run_into(train: &mut Train, end: End, speed: f64, mut gap: f64) -> (String, String) {
    let direction = end.sign();
    let state = &mut train.vehicle_mut(0).state;
    state.body.velocity = direction * speed;
    state.body.moved = 0.0;
    let mut reported = String::new();
    for _ in 0..2000 {
        contact(train, end).gap = gap;
        train.turn(0, |turn| buffer_stop_contact(turn, DT));
        let velocity = train.state(0).body.velocity;
        if reported.is_empty() && contact(train, end).reported {
            reported = state_text(train, end);
        }
        gap -= direction * velocity * DT;
        let off_the_stop = contact(train, end).pending.is_some() && direction * velocity <= 0.0 && gap > 0.2;
        if off_the_stop || train.state(0).body.damage.has(Damage::DERAILED) {
            break;
        }
    }
    // once more, off the rails or off the stop
    contact(train, end).gap = gap;
    train.turn(0, |turn| buffer_stop_contact(turn, DT));
    (reported, state_text(train, end))
}

/// A vehicle of the installation into a stop, and what comes of it in the step it is told in and after.
fn a_hit(
    settings: Settings,
    (vehicle, load): (&str, f32),
    (kind, end): (StopKind, End),
    (speed, gap): (f64, f64),
    [reported, after]: [&str; 2],
    messages: &[&str],
) {
    let Some(definition) = real(vehicle) else {
        eprintln!("SKIPPED: RSZ_MASZYNA_DIR isn't set");
        return;
    };
    let mut train = Train::with(settings);
    train.add(definition, 0, Default::default(), 0.0);
    if load > 0.0 {
        common::load(&mut train, 0, "coal", load);
    }
    stand_before(&mut train, end, kind);
    train.rig.fleet.take_events();
    let hit = run_into(&mut train, end, speed * KMH, gap);
    assert_eq!(hit.0, reported);
    assert_eq!(hit.1, after);
    assert_eq!(told(&mut train.rig), messages);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_locomotive_shunting_into_a_rigid_stop_is_held_and_bounces_off() {
    a_hit(
        marked(),
        ("4e_v1/4e", 0.0),
        (StopKind::Rigid, End::Front),
        (3.0, 0.05),
        [
            "v -0.028, touching true, reported true, speed 3.0, worst held, crushed 0.000, pending stub|held|3.0; stop: absorber 0.000, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 719 kN; end: crush 0.000, broken false, derailed false",
            "v -0.474, touching false, reported false, speed 3.0, worst none, crushed 0.000, pending stub|held|3.0; stop: absorber 0.000, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 719 kN; end: crush 0.000, broken false, derailed false",
        ],
        &["physics.bufferstop.held"],
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_loaded_wagon_backing_into_a_rigid_stop_rides_up_it_and_derails() {
    a_hit(
        marked(),
        ("430w_v2/430w", 59.5),
        (StopKind::Rigid, End::Rear),
        (14.0, 0.05),
        [
            "v -0.000, touching true, reported true, speed 14.0, worst rode_up, crushed 0.000, pending stub|rode_up|14.0; stop: absorber 0.000, slid 0.000, crush 0.350, demolished false, overrun false, climbed true, peak 1500 kN; end: crush 0.000, broken false, derailed true",
            "v -0.000, touching true, reported true, speed 14.0, worst rode_up, crushed 0.000, pending stub|rode_up|14.0; stop: absorber 0.000, slid 0.000, crush 0.350, demolished false, overrun false, climbed true, peak 1500 kN; end: crush 0.000, broken false, derailed true",
        ],
        &["physics.bufferstop.rode_up"],
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_locomotive_at_speed_wrecks_a_rigid_stop_and_derails() {
    a_hit(
        marked(),
        ("4e_v1/4e", 0.0),
        (StopKind::Rigid, End::Front),
        (40.0, 0.05),
        [
            "v 10.073, touching true, reported true, speed 40.0, worst demolished, crushed 0.000, pending stub|demolished|40.0; stop: absorber 0.000, slid 0.000, crush 0.600, demolished true, overrun false, climbed true, peak 1500 kN; end: crush 0.000, broken false, derailed true",
            "v 10.073, touching true, reported true, speed 40.0, worst demolished, crushed 0.000, pending stub|demolished|40.0; stop: absorber 0.000, slid 0.000, crush 0.600, demolished true, overrun false, climbed true, peak 1500 kN; end: crush 0.000, broken false, derailed true",
        ],
        &["physics.bufferstop.demolished"],
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_wagon_too_fast_for_a_hydraulic_stop_crushes_its_end_on_it() {
    // the front end at 35 km/h, the coupler lost, the wagon thrown back
    a_hit(
        marked(),
        ("430w_v2/430w", 0.0),
        (StopKind::Hydraulic, End::Front),
        (35.0, 0.02),
        [
            "v -0.407, touching true, reported true, speed 35.0, worst held, crushed 0.253, pending stub|held|35.0; stop: absorber 0.600, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 3000 kN; end: crush 0.253, broken true, derailed false",
            "v -1.251, touching false, reported false, speed 35.0, worst none, crushed 0.000, pending stub|held|35.0; stop: absorber 0.000, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 3000 kN; end: crush 0.253, broken true, derailed false",
        ],
        &[
            "physics.bufferstop.crushed",
            "physics.couplers.broke",
            "physics.bufferstop.held",
        ],
    );
    // the rear end at 60 km/h, the stop wrecked as well
    let wrecked = "v -6.253, touching true, reported true, speed 60.0, worst demolished, crushed 0.457, pending stub|demolished|60.0; stop: absorber 0.600, slid 0.000, crush 0.400, demolished true, overrun false, climbed true, peak 3000 kN; end: crush 0.457, broken true, derailed true";
    a_hit(
        marked(),
        ("430w_v2/430w", 0.0),
        (StopKind::Hydraulic, End::Rear),
        (60.0, 0.02),
        [wrecked, wrecked],
        &[
            "physics.bufferstop.crushed",
            "physics.couplers.broke",
            "physics.bufferstop.demolished",
        ],
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_stops_with_a_stage_before_the_frame() {
    let automatic = || settings(BufferStops::Automatic, CollisionModel::Physical);
    // a buffered one holds a wagon
    a_hit(
        automatic(),
        ("430w_v2/430w", 0.0),
        (StopKind::Buffered, End::Front),
        (5.0, 0.02),
        [
            "v -0.106, touching true, reported true, speed 5.0, worst held, crushed 0.000, pending stub|held|5.0; stop: absorber 0.000, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 387 kN; end: crush 0.000, broken false, derailed false",
            "v -0.727, touching false, reported false, speed 5.0, worst none, crushed 0.000, pending stub|held|5.0; stop: absorber 0.000, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 387 kN; end: crush 0.000, broken false, derailed false",
        ],
        &["physics.bufferstop.held"],
    );
    // a hydraulic one takes a locomotive within its stroke
    a_hit(
        automatic(),
        ("4e_v1/4e", 0.0),
        (StopKind::Hydraulic, End::Rear),
        (8.0, 0.02),
        [
            "v 0.038, touching true, reported true, speed 8.0, worst held, crushed 0.000, pending stub|held|8.0; stop: absorber 0.374, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 560 kN; end: crush 0.000, broken false, derailed false",
            "v 0.380, touching false, reported false, speed 8.0, worst none, crushed 0.000, pending stub|held|8.0; stop: absorber 0.000, slid 0.000, crush 0.000, demolished false, overrun false, climbed false, peak 560 kN; end: crush 0.000, broken false, derailed false",
        ],
        &["physics.bufferstop.held"],
    );
    // a sliding one is overrun by a locomotive too fast for it
    let overrun = "v 2.818, touching true, reported true, speed 25.0, worst overrun, crushed 0.000, pending stub|overrun|25.0; stop: absorber 0.000, slid 8.000, crush 0.000, demolished false, overrun true, climbed false, peak 240 kN; end: crush 0.000, broken false, derailed false";
    a_hit(
        automatic(),
        ("4e_v1/4e", 0.0),
        (StopKind::Friction, End::Front),
        (25.0, 0.02),
        [overrun, overrun],
        &["physics.bufferstop.overrun"],
    );
}

/// The wagon of the original's tests before a stop at its front end.
fn wagon_before(kind: StopKind, settings: Settings) -> Train {
    let mut train = Train::with(settings);
    train.add(Text::wagon().read(), 0, Default::default(), 0.0);
    stand_before(&mut train, End::Front, kind);
    train.rig.fleet.take_events();
    train
}

#[test]
fn off_the_stop_the_hit_is_forgotten_and_at_it_the_stop_recovers() {
    let under_way = || {
        let mut train = wagon_before(StopKind::Hydraulic, marked());
        let contact = contact(&mut train, End::Front);
        contact.touching = true;
        contact.reported = true;
        contact.worst = StopOutcome::Damaged;
        contact.vehicle_crush = 0.2;
        let now = &mut contact.installation.as_mut().unwrap().now;
        now.absorber = 0.3;
        now.absorbed = 1000.0;
        now.sliding = true;
        train
    };
    let act = |train: &mut Train, gap: f64, moved: f64| {
        contact(train, End::Front).gap = gap;
        train.vehicle_mut(0).state.body.moved = moved;
        train.turn(0, |turn| buffer_stop_contact(turn, DT));
        assert_eq!(told(&mut train.rig), [""; 0]);
    };
    // within the margin the stop recovers, the hit stays
    let mut train = under_way();
    act(&mut train, 0.05, 0.0);
    let there = contact(&mut train, End::Front).clone();
    let now = there.installation.unwrap().now;
    assert!(there.touching && there.reported);
    assert_eq!((there.worst, there.vehicle_crush), (StopOutcome::Damaged, 0.2));
    assert_eq!((now.absorber, now.absorbed, now.sliding), (0.0, 0.0, false));
    // past the margin the hit is forgotten too: the move of the vehicle since the start of the frame takes it off the stop
    let mut train = under_way();
    act(&mut train, 0.05, -0.2);
    let there = contact(&mut train, End::Front).clone();
    assert!(!there.touching && !there.reported);
    assert_eq!((there.worst, there.vehicle_crush), (StopOutcome::None, 0.0));
    // a stop which holds nothing any more is left as it is
    let mut train = under_way();
    contact(&mut train, End::Front)
        .installation
        .as_mut()
        .unwrap()
        .now
        .demolished = true;
    train.vehicle_mut(0).state.body.velocity = 2.0;
    act(&mut train, -0.5, 0.0);
    let there = contact(&mut train, End::Front).clone();
    let now = there.installation.unwrap().now;
    assert!(there.touching && there.reported);
    assert_eq!((now.absorber, now.absorbed, now.sliding), (0.3, 1000.0, true));
    assert_eq!(train.state(0).body.velocity, 2.0);
}

#[test]
fn the_monitor_tells_what_the_hit_would_be_once_and_changes_nothing() {
    let mut train = wagon_before(
        StopKind::Rigid,
        settings(BufferStops::Marked, CollisionModel::Monitor),
    );
    let mut at = |velocity: f64| {
        contact(&mut train, End::Front).gap = -0.01;
        train.vehicle_mut(0).state.body.velocity = velocity;
        train.turn(0, |turn| buffer_stop_contact(turn, DT));
        assert_eq!(train.state(0).body.velocity, velocity);
        told(&mut train.rig)
    };
    // away from the stop it presses on there is nothing to tell
    assert_eq!(at(-1.0), [""; 0]);
    assert_eq!(at(60.0 * KMH), ["physics.bufferstop.monitor_demolished"]);
    assert_eq!(at(60.0 * KMH), [""; 0]);
    let there = contact(&mut train, End::Front);
    assert!(there.reported && !there.touching && there.pending.is_none());
    assert_eq!(there.installation.as_ref().unwrap().now, StopState::default());
}

#[test]
fn nothing_is_done_without_the_stops_with_the_old_collisions_or_off_the_rails() {
    let left_alone = |mut train: Train| {
        contact(&mut train, End::Front).gap = -0.05;
        train.vehicle_mut(0).state.body.velocity = 5.0;
        let before = train.state(0).clone();
        train.turn(0, |turn| buffer_stop_contact(turn, DT));
        assert_eq!(*train.state(0), before);
    };
    left_alone(wagon_before(
        StopKind::Rigid,
        settings(BufferStops::Off, CollisionModel::Physical),
    ));
    left_alone(wagon_before(
        StopKind::Rigid,
        settings(BufferStops::Marked, CollisionModel::Old),
    ));
    // not a rail vehicle
    let mut car = Train::with(marked());
    let definition = Text::wagon().set("Param.", "Category", "road").read();
    car.add(definition, 0, Default::default(), 0.0);
    stand_before(&mut car, End::Front, StopKind::Rigid);
    left_alone(car);
    let mut derailed = wagon_before(StopKind::Rigid, marked());
    derailed.vehicle_mut(0).state.body.damage.insert(Damage::DERAILED);
    left_alone(derailed);
}

#[test]
fn a_wagon_rolls_down_the_line_into_the_stop_of_its_track() {
    // the whole way through the fleet: the stop lent and given back, the vehicle carried on by the rig
    let mut train = Train::with(marked());
    train.add(Text::wagon().read(), 0, Default::default(), 6.0);
    train
        .rig
        .fleet
        .set_buffer_stops(vec![*stop_of(StopKind::Buffered)]);
    let end = 13.4 + 2.0;
    let id = train.ids[0];
    for _ in 0..500 {
        let gap = end - train.rig.position(id) - 13.4;
        train.rig.fleet.set_track_end(id, End::Front, Some((0, gap)));
        train.step();
    }
    assert!(train.speed(0) < 0.0, "{}", train.speed(0));
    let stop = &train.rig.fleet.buffer_stops()[0];
    assert!(stop.now.is_touched() && !stop.now.is_spent());
    let events = train.rig.fleet.take_events();
    let notices: Vec<_> = events
        .into_iter()
        .filter_map(|told| match told.event {
            Event::BufferStop { end, notice } => Some((told.vehicle, end, notice.cell_text())),
            _ => None,
        })
        .collect();
    assert_eq!(notices, [(id, End::Front, "test0 held stub".to_owned())]);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(48))]

    /// Whatever gap and number of a stop the world gives, the vehicle goes on.
    #[test]
    fn no_place_of_a_stop_stops_the_program(
        gap in proptest::prelude::any::<f64>(),
        near in -5.0..5.0_f64,
        index in 0..3_usize,
        speed in -200.0..200.0_f64,
    ) {
        let mut train = Train::with(marked());
        train.add(Text::wagon().read(), 0, Default::default(), speed);
        train.rig.fleet.set_buffer_stops(vec![*stop_of(StopKind::Buffered)]);
        let id = train.ids[0];
        for gap in [near, gap, near] {
            train.rig.fleet.set_track_end(id, End::Front, Some((index, gap)));
            train.step();
        }
        proptest::prop_assert!(train.speed(0).is_finite());
    }
}
