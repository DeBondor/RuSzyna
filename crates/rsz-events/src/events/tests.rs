// SPDX-License-Identifier: MPL-2.0
//! The queue, and what calls the events from outside.

use super::*;
use crate::testing::{Yard, link, start, step, step_to};
use crate::world::{Effect, TrainFacts};

const LOG: &str = "node -1 0 log memcell 0 0 0 - 0 0 none endmemcell ";
const TRAIN: VehicleId = VehicleId(7);

/// Events which write their names into the log, given with their delays.
fn writers(events: &[(&str, &str)]) -> String {
    let event =
        |(name, delay): &(&str, &str)| format!("event {name} updatevalues {delay} log {name} * * endevent ");
    LOG.to_owned() + &events.iter().map(event).collect::<String>()
}

fn launch(events: &mut Events, world: &mut Yard, names: &[&str]) {
    for name in names {
        events.launch_named(world, name, None);
    }
}

#[test]
fn events_run_by_their_time_and_then_by_the_order_they_came_in() {
    let mut events = start(&writers(&[("a", "2"), ("b", "1"), ("c", "2"), ("d", "0")]));
    let mut world = Yard::default();
    launch(&mut events, &mut world, &["a", "b", "c", "d"]);
    step(&mut events, &mut world, 10.0);
    assert_eq!(world.texts_of("log"), ["d", "b", "a", "c"]);
}

#[test]
fn an_event_runs_once_its_time_is_past() {
    let mut events = start(&writers(&[("a", "1")]));
    let mut world = Yard::default();
    launch(&mut events, &mut world, &["a"]);
    step(&mut events, &mut world, 1.0);
    assert!(world.cells.is_empty());
    step(&mut events, &mut world, 1.01);
    assert_eq!(world.texts_of("log"), ["a"]);
}

#[test]
fn an_event_waits_once_and_the_loss_is_told_once() {
    let mut events = start(&writers(&[("a", "1")]));
    let mut world = Yard::default();
    assert!(events.launch_named(&mut world, "a", Some(TRAIN)));
    // the same vehicle again is nothing to tell of
    assert!(!events.launch_named(&mut world, "a", Some(TRAIN)));
    assert!(world.lost.is_empty());
    assert!(!events.launch_named(&mut world, "a", Some(VehicleId(8))));
    assert!(!events.launch_named(&mut world, "a", None));
    assert_eq!(world.lost, [(Some(VehicleId(8)), Some(TRAIN))]);
    step(&mut events, &mut world, 2.0);
    assert_eq!(world.launched, [(0, Some(TRAIN))]);
    // it can be set off again
    assert!(events.launch_named(&mut world, "a", None));
    assert!(!events.launch_named(&mut world, "nothing", None));
}

#[test]
fn who_looks_at_the_queue_sees_what_runs_next_and_for_whom() {
    let text =
        writers(&[("late", "9"), ("soon", "2")]) + "event broken updatevalues 1 nowhere x * * endevent";
    let (mut events, mut world) = (start(&text), Yard::default());
    assert_eq!(events.state().queue().count(), 0);
    assert!(events.launch_named(&mut world, "late", Some(TRAIN)));
    assert!(events.launch_named(&mut world, "soon", None));
    let program = events.program();
    let seen: Vec<_> = events
        .state()
        .queue()
        .map(|run| {
            (
                program.event_name(run.event).unwrap().to_string(),
                run.time,
                run.activator,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("soon".to_owned(), 2.0, None),
            ("late".to_owned(), 9.0, Some(TRAIN))
        ]
    );
    assert!(program.is_ignored(program.event("broken").unwrap()));
    assert!(!program.is_ignored(program.event("soon").unwrap()) && !program.is_ignored(EventId(99)));
}

#[test]
fn a_random_delay_is_added_to_the_delay() {
    let text = LOG.to_owned() + "event a updatevalues 2 log a * * randomdelay 3 endevent";
    let (mut events, mut world) = (start(&text), Yard::default());
    let id = events.program().event("a").unwrap();
    let mut times = Vec::new();
    for _ in 0..200 {
        events.launch(&mut world, id, None);
        let now = events.state().moment.now;
        times.push(events.queued_time(id).unwrap() - now);
        step(&mut events, &mut world, now + 10.0);
    }
    let within = |from: f64, to: f64| times.iter().filter(|time| (from..to).contains(*time)).count();
    assert_eq!(within(2.0 - 1e-9, 5.0), 200);
    assert!(within(2.0, 3.0) > 30 && within(4.0, 5.0) > 30);
    // the same seed draws the same
    let mut again = start(&text);
    again.launch(&mut world, id, None);
    assert_eq!(again.queued_time(id), Some(times[0]));
}

#[test]
fn some_events_run_by_themselves_at_the_start() {
    let mut events = start(&writers(&[
        ("a", "-3"),
        ("onstart_b", "1"),
        ("c", "0"),
        ("d", "-1"),
    ]));
    let mut world = Yard::default();
    step_to(&mut events, &mut world, 5.0);
    assert_eq!(world.texts_of("log"), ["onstart_b", "d", "a"]);
    // and later like any other, after the same time
    launch(&mut events, &mut world, &["a"]);
    step_to(&mut events, &mut world, 7.9);
    assert_eq!(world.cells.len(), 3);
    step_to(&mut events, &mut world, 8.2);
    assert_eq!(world.cells.len(), 4);
}

#[test]
fn joined_events_of_one_name_run_one_after_another_for_the_same_vehicle() {
    let text = LOG.to_owned()
        + "event a updatevalues 5 log one * * endevent
           event a updatevalues 9 log two * * endevent
           event a updatevalues 1 log three * * endevent
           event b updatevalues 5 log other * * endevent";
    let options = crate::Options {
        join_repeated_names: true,
        ..crate::Options::default()
    };
    let (mut events, mut world) = (Events::new(Arc::new(link(&text, options)), 1), Yard::default());
    events.launch_named(&mut world, "a", Some(TRAIN));
    launch(&mut events, &mut world, &["b"]);
    // one of them waiting on its own leaves its place for the one among the others
    events.launch(&mut world, EventId(2), None);
    step(&mut events, &mut world, 0.5);
    assert!(world.cells.is_empty());
    step(&mut events, &mut world, 5.2);
    // the third had the time to run before
    assert_eq!(world.texts_of("log"), ["three", "one", "two", "three", "other"]);
    let by = Some(TRAIN);
    assert_eq!(world.launched, [(2, None), (0, by), (1, by), (2, by), (3, None)]);
    launch(&mut events, &mut world, &["a"]);
    events.launch(&mut world, EventId(1), None);
    step(&mut events, &mut world, 20.0);
    assert_eq!(world.texts_of("log")[5..], ["one", "two", "three"]);
}

#[test]
fn a_repeated_name_which_is_not_joined_does_nothing_when_it_is_called() {
    let text = LOG.to_owned()
        + "event a updatevalues 5 log one * * endevent
           event a updatevalues 1 log two * * endevent
           event a updatevalues -2 log three * * endevent
           event onstart_b updatevalues 3 log four * * endevent
           event onstart_b updatevalues 9 log five * * endevent
           event c addvalues 0 log six * * endevent
           event c updatevalues 4 log seven * * endevent";
    let (mut events, mut world) = (start(&text), Yard::default());
    launch(&mut events, &mut world, &["a", "c"]);
    step_to(&mut events, &mut world, 10.0);
    // one runs by its own delay; the first with "onstart" was in the queue before it was known to be repeated, and brings
    // the second along; an addition passes the call on
    assert_eq!(world.texts_of("log"), ["three", "five", "seven"]);
    // the first with "onstart" stays among those which wait
    assert!(!events.launch_named(&mut world, "onstart_b", None));
}

#[test]
fn an_addition_without_a_delay_runs_at_once_and_is_never_lost() {
    let text =
        LOG.to_owned() + "event a addvalues 0 log x 1 * endevent event b addvalues 1 log y 1 * endevent";
    let (mut events, mut world) = (start(&text), Yard::default());
    launch(&mut events, &mut world, &["a", "a", "a", "b", "b"]);
    let log = events.program().cell("log").unwrap();
    assert_eq!(events.cell(log), Some(&Contents::new("-xxx", [3.0, 0.0])));
    step(&mut events, &mut world, 2.0);
    assert_eq!(events.cell(log), Some(&Contents::new("-xxxy", [4.0, 0.0])));
}

#[test]
fn an_event_may_go_by_the_departure() {
    let text = LOG.to_owned() + "event a updatevalues 0 log a * * departuredelay -10 endevent";
    let (mut events, mut world) = (start(&text), Yard::default());
    let id = events.program().event("a").unwrap();
    world.departure = 60.0;
    // with nobody in charge there is no departure
    events.launch(&mut world, id, Some(TRAIN));
    assert_eq!(events.queued_time(id), Some(0.0));
    step(&mut events, &mut world, 1.0);
    world.in_charge.insert(TRAIN, VehicleId(1));
    events.launch(&mut world, id, Some(TRAIN));
    assert_eq!(events.queued_time(id), Some(51.0));
    step(&mut events, &mut world, 52.0);
    // long past: it runs in this step, and not before the start of the simulation
    world.departure = -1000.0;
    events.launch(&mut world, id, Some(TRAIN));
    assert_eq!(events.queued_time(id), Some(0.0));
}

#[test]
fn a_multiple_sets_itself_off_only_after_some_seconds() {
    let of = |delay: &str| {
        let text = LOG.to_owned()
            + &format!(
                "event w updatevalues 0 log w * * endevent event m multiple {delay} none w m endevent"
            );
        let (mut events, mut world) = (start(&text), Yard::default());
        launch(&mut events, &mut world, &["m"]);
        step_to(&mut events, &mut world, 30.0);
        world.cells.len()
    };
    assert_eq!(of("4.9"), 1);
    assert_eq!(of("5"), 5);
}

#[test]
fn events_which_set_each_other_off_without_end_are_stopped() {
    let text = "event a multiple 0 none b departuredelay -10 endevent
        event b multiple 0 none a departuredelay -10 endevent";
    let (mut events, mut world) = (start(text), Yard::default());
    world.in_charge.insert(TRAIN, TRAIN);
    events.launch_named(&mut world, "a", Some(TRAIN));
    // without a departure in the past every round waits for the next step
    world.departure = 10.0;
    step(&mut events, &mut world, 1.0);
    world.departure = -10.0;
    assert!(!world.gave_up);
    step(&mut events, &mut world, 2.0);
    step(&mut events, &mut world, 3.0);
    assert!(world.gave_up);
    assert!(world.launched.len() <= 200_002);
}

const TOWN: &str = "node -1 0 log memcell 0 0 0 - 0 0 none endmemcell
    node -1 0 gate model 0 0 0 0 gate.t3d none endmodel
    node -1 0 t track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0 isolated s endtrack
    event tick multiple 5 none tick maybe down else log1 tick condition probability 0.5 endevent
    event onstart_tick multiple 0 none tick endevent
    event maybe updatevalues 1 log maybe * * randomdelay 3 endevent
    event log1 addvalues 0 log a 1 * endevent
    event down animation 0 gate rotate arm 0 0 90 7 endevent
    event s:busy updatevalues 3 log busy * * endevent
    node -1 0 every eventlauncher 0 0 0 -1 none -7 log1 end";

#[test]
fn a_state_goes_on_as_the_run_it_was_taken_from() {
    let program = Arc::new(link(TOWN, crate::Options::default()));
    let (mut first, mut world) = (Events::new(Arc::clone(&program), 5), Yard::default());
    let observer = [Observer::default()];
    let run = |events: &mut Events, world: &mut Yard, from: u32, to: u32| {
        for index in from..to {
            let now = f64::from(index) * 0.1;
            let moment = Moment {
                now,
                dt: 0.1,
                ..Moment::default()
            };
            events.begin_step(world, moment);
            if index == 1290 {
                events.count_axles(world, TrackId(0), 4, TRAIN);
            }
            events.finish_step(world, &observer);
        }
    };
    run(&mut first, &mut world, 1, 1300);
    let bytes = postcard::to_allocvec(first.state()).unwrap();
    assert!(bytes.len() < 500, "{}", bytes.len());
    let state: State = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(&state, first.state());
    let (mut second, mut other) = (Events::from_state(program, state).unwrap(), Yard::default());
    world.effects.clear();
    world.cells.clear();
    world.launched.clear();
    run(&mut first, &mut world, 1300, 3000);
    run(&mut second, &mut other, 1300, 3000);
    assert_eq!(first.state(), second.state());
    assert_eq!((&world.cells, &world.effects), (&other.cells, &other.effects));
    assert_eq!(world.launched, other.launched);
    assert_eq!(
        world
            .texts_of("log")
            .iter()
            .filter(|text| **text == "busy")
            .count(),
        1
    );
    assert!(world.launched.len() > 60);
}

#[test]
fn a_wrong_state_is_refused() {
    let program = Arc::new(link(TOWN, crate::Options::default()));
    let other = Events::new(Arc::new(link(LOG, crate::Options::default())), 1);
    let taken = |state: State| Events::from_state(Arc::clone(&program), state).map(drop);
    assert_eq!(taken(other.state().clone()), Err(Mismatch::OtherScenery));
    let good = Events::new(Arc::clone(&program), 1).state().clone();
    assert_eq!(taken(good.clone()), Ok(()));
    let spoil = |spoil: fn(&mut State)| {
        let mut state = good.clone();
        spoil(&mut state);
        taken(state)
    };
    for spoiled in [
        spoil(|state| state.posted.push(EventId(1000))),
        spoil(|state| state.queue[0].time = f64::NAN),
        spoil(|state| state.queue[0].event = EventId(99)),
        spoil(|state| state.moment.now = f64::INFINITY),
        spoil(|state| _ = state.axles.insert(crate::SectionId(5), 1)),
        spoil(|state| _ = state.cells.insert(MemCellId(77), Cell::default())),
    ] {
        assert_eq!(spoiled, Err(Mismatch::Damaged));
    }
}

#[test]
fn a_driver_takes_the_command_of_a_cell_once() {
    let text = LOG.to_owned()
        + "node -1 0 c memcell 1 2 3 Timetable:x 1 2 none endmemcell
           event read getvalues 0 c endevent
           event c:sent updatevalues 0 log sent * * endevent
           event again updatevalues 0 c Timetable:y * * endevent
           event signal updatevalues 0 c SetVelocity 40 0 endevent";
    let (mut events, mut world) = (start(&text), Yard::default());
    let (cell, read) = (
        events.program().cell("c").unwrap(),
        events.program().event("read").unwrap(),
    );
    let sign = events.sign(read).unwrap();
    assert_eq!((&**sign.command, sign.values), ("Timetable:x", [1.0, 2.0]));
    assert_eq!(
        (sign.position, sign.cell, sign.to_take),
        (DVec3::new(1.0, 2.0, 3.0), Some(cell), true)
    );
    for _ in 0..2 {
        let taken = events.take_command(&mut world, cell).unwrap();
        assert_eq!(taken, Contents::new("Timetable:x", [1.0, 2.0]));
        assert!(!events.sign(read).unwrap().to_take);
        let next = events.state().moment.now + 1.0;
        step(&mut events, &mut world, next);
    }
    assert_eq!(world.texts_of("log"), ["sent"]);
    launch(&mut events, &mut world, &["again"]);
    step(&mut events, &mut world, 5.0);
    assert!(events.sign(read).unwrap().to_take);
    // a signal is read ahead and never taken
    launch(&mut events, &mut world, &["signal"]);
    step(&mut events, &mut world, 6.0);
    assert!(!events.sign(read).unwrap().to_take);
    assert_eq!(events.take_command(&mut world, MemCellId(99)), None);
}

#[test]
fn a_sign_has_a_command_of_its_own() {
    let mut events =
        start(&(LOG.to_owned() + "event w putvalues 0 none 5 6 7 PointVelocity 500 40 endevent"));
    let sign = events.sign(EventId(0)).unwrap();
    assert_eq!((&**sign.command, sign.values), ("PointVelocity", [500.0, 40.0]));
    assert_eq!((sign.position, sign.cell), (DVec3::new(5.0, 6.0, 7.0), None));
    assert_eq!(events.sign(EventId(1)), None);
    // it never runs
    assert!(!events.launch(&mut Yard::default(), EventId(0), None));
    assert!(!events.launch(&mut Yard::default(), EventId(1), None));
}

#[test]
fn what_happens_is_put_into_a_cell_and_sets_an_event_off() {
    let text = LOG.to_owned()
        + "node -1 0 __simulation.derailment memcell 0 0 0 - 0 0 none endmemcell
           event __simulation.derailment copyvalues 0 log __simulation.derailment 7 endevent";
    let (mut events, mut world) = (start(&text), Yard::default());
    let what = Contents::new("wagon", [3.0, 80.0]);
    events.announce(&mut world, "__simulation.derailment", &what, Some(TRAIN));
    events.announce(&mut world, "wagon:derailed", &what, Some(TRAIN));
    step(&mut events, &mut world, 1.0);
    assert_eq!(world.cells, [("log".to_owned(), what)]);
}

#[test]
fn a_vehicle_put_on_a_track_sets_off_only_what_runs_at_the_start() {
    let text = writers(&[("early", "-1"), ("late", "-5"), ("now", "0")])
        + "node -1 0 t track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0
           eventall0 late eventall1 early eventall1 now event1 late endtrack";
    let (mut events, mut world) = (start(&text), Yard::default());
    step_to(&mut events, &mut world, 6.0);
    world.launched.clear();
    let (track, start, most) = (TrackId(0), Passage::ByStart, Some(-1.0));
    events.launch_of_track(&mut world, track, start, false, TRAIN, most);
    step_to(&mut events, &mut world, 12.0);
    assert_eq!(world.launched, [(0, Some(TRAIN))]);
    events.launch_of_track(&mut world, track, start, false, TRAIN, None);
    events.launch_of_track(&mut world, track, start, true, TRAIN, None);
    step_to(&mut events, &mut world, 18.0);
    let launched: Vec<u32> = world.launched.iter().map(|launch| launch.0).collect();
    assert_eq!(launched, [0, 2, 0, 1]);
}

#[test]
fn values_from_outside_leave_the_rest_of_a_cell() {
    let mut events = start(LOG);
    let cell = events.program().cell("log").unwrap();
    assert!(events.write_cell(cell, None, [Some(4.0), None]));
    assert_eq!(events.cell(cell), Some(&Contents::new("-", [4.0, 0.0])));
    assert_eq!(events.state().changed_cells(), 1);
    // back to what the scenery gave it, there is nothing to keep
    events.write_cell(cell, None, [Some(0.0), None]);
    assert_eq!(events.state().changed_cells(), 0);
    assert!(!events.write_cell(MemCellId(50), None, [None; 2]));
    assert_eq!(world_effects(&mut events), []);
}

fn world_effects(events: &mut Events) -> Vec<Effect> {
    let mut world = Yard {
        train: None::<TrainFacts>,
        ..Yard::default()
    };
    step(events, &mut world, 1.0);
    world.effects
}
