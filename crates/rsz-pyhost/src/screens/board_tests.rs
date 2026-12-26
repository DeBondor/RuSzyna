// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::pictures::Pictures;
use crate::sys::SharedMemory;
use crate::values::Value;

const STEP: Duration = Duration::from_millis(200);

fn request(script: &str, owner: &str, priority: f32) -> ScreenRequest {
    ScreenRequest {
        script: script.to_owned(),
        parameters: Values::default(),
        owner: owner.to_owned(),
        refresh: Refresh::Every(STEP),
        priority,
    }
}

fn picture() -> Picture {
    Picture::new(
        Arc::new(Pictures::new(SharedMemory::private(1 << 17).unwrap()))
            .take(2, 2)
            .unwrap(),
    )
}

fn drawn(commands: &[&str]) -> Outcome {
    Outcome::Drawn {
        picture: picture(),
        commands: commands.iter().map(|&text| text.to_owned()).collect(),
    }
}

fn failed(loading: bool) -> Outcome {
    Outcome::Failed {
        loading,
        reason: "KeyError: 'x'".to_owned(),
    }
}

fn nothing() -> Arc<Values> {
    Arc::default()
}

/// Asks for a picture and gives what comes of it.
fn round(board: &mut Board, id: ScreenId, outcome: Outcome, now: Instant) {
    board.submit(id, nothing(), now).unwrap();
    let job = board.pick(0, now).unwrap();
    assert_eq!(job.screen, id);
    board.finish(id, outcome, Duration::from_millis(10), now);
}

#[test]
fn a_screen_is_due_once_in_its_interval_and_never_while_it_is_worked_on() {
    let mut board = Board::new(1, 8);
    let start = Instant::now();
    let id = board.add(request("a", "", 1.0));
    assert_eq!(board.due(start), [id]);
    board.submit(id, nothing(), start);
    assert!(board.due(start + STEP * 5).is_empty());
    board.pick(0, start).unwrap();
    assert!(board.due(start + STEP * 5).is_empty());
    board.finish(id, drawn(&[]), Duration::from_millis(7), start + STEP / 2);
    assert!(board.due(start + STEP / 2).is_empty());
    assert_eq!(board.due(start + STEP), [id]);
    assert_eq!(board.state(id), Some(ScreenState::Live));
    assert_eq!(board.take_pictures().len(), 1);
    assert_eq!(board.take_pictures().len(), 0);
    assert!(board.picture(id).is_some());
}

#[test]
fn only_those_which_matter_most_are_drawn() {
    let mut board = Board::new(1, 2);
    let now = Instant::now();
    let ids: Vec<_> = [1.0, 3.0, 2.0, 0.0]
        .iter()
        .map(|&priority| board.add(request("a", "", priority)))
        .collect();
    assert_eq!(board.due(now), [ids[1], ids[2]]);
    // a screen which has just been drawn keeps its place: the others don't slip in between
    round(&mut board, ids[1], drawn(&[]), now);
    assert_eq!(board.due(now), [ids[2]]);
    board.set_priority(ids[3], 9.0);
    board.set_priority(ids[2], f32::NAN);
    assert_eq!(board.due(now), [ids[3]]);
}

#[test]
fn nobody_waits_for_ever() {
    let mut board = Board::new(1, 8);
    let start = Instant::now();
    let (much, little) = (board.add(request("a", "", 4.0)), board.add(request("b", "", 1.0)));
    board.submit(little, nothing(), start);
    board.submit(much, nothing(), start);
    assert_eq!(board.pick(0, start).unwrap().screen, much);
    let later = start + STEP * 5;
    board.submit(much, nothing(), later);
    assert_eq!(board.pick(0, later).unwrap().screen, little);
}

#[test]
fn a_picture_drawn_once_is_enough() {
    let mut board = Board::new(1, 1);
    let now = Instant::now();
    let sign = board.add(ScreenRequest {
        refresh: Refresh::Once,
        ..request("sign", "", 5.0)
    });
    let screen = board.add(request("a", "", 1.0));
    assert_eq!(board.due(now), [sign]);
    round(&mut board, sign, drawn(&[]), now);
    // and it takes no place any more
    assert_eq!(board.due(now + STEP * 100), [screen]);

    assert_eq!(Refresh::of_interval(None, STEP), Refresh::Every(STEP));
    assert_eq!(
        Refresh::of_interval(Some(500), STEP),
        Refresh::Every(Duration::from_millis(500))
    );
    assert_eq!(Refresh::of_interval(Some(0), STEP), Refresh::Once);
    assert_eq!(Refresh::of_interval(Some(-1), STEP), Refresh::Once);
}

#[test]
fn values_come_in_the_order_of_the_original_with_the_points_touched() {
    let mut board = Board::new(1, 8);
    let now = Instant::now();
    let mut parameters = Values::default();
    parameters.set("tex", "red");
    parameters.set("name", "of the parameters");
    let id = board.add(ScreenRequest {
        parameters,
        ..request("a", "", 1.0)
    });
    board.touch(id, [0.25, 0.5]);
    let mut state = Values::default();
    state.set("name", "ep09-001");
    let state = Arc::new(state);
    board.submit(id, Arc::clone(&state), now);
    // a later order takes the place of one which nobody has begun, not that of its points
    board.touch(id, [0.75, 0.5]);
    board.submit(id, Arc::clone(&state), now);
    let values = board.pick(0, now).unwrap().values;
    assert_eq!(values.get("tex"), Some(&Value::from("red")));
    assert_eq!(values.get("name"), Some(&Value::from("ep09-001")));
    assert_eq!(
        values.get("touches"),
        Some(&Value::Points(vec![[0.25, 0.5], [0.75, 0.5]]))
    );
    board.submit(id, state, now);
    assert_eq!(
        board.pick(0, now).unwrap().values.get("touches"),
        Some(&Value::Points(Vec::new()))
    );
}

#[test]
fn a_script_which_fails_is_asked_less_often_and_keeps_its_picture() {
    let mut board = Board::new(1, 8);
    let now = Instant::now();
    let id = board.add(request("a", "", 1.0));
    round(&mut board, id, drawn(&[]), now);
    for _ in 0..2 {
        round(&mut board, id, failed(false), now);
        assert_eq!(board.due(now + STEP), [id]);
    }
    assert_eq!(
        board.state(id),
        Some(ScreenState::Failing("KeyError: 'x'".to_owned()))
    );
    assert!(board.picture(id).is_some());
    round(&mut board, id, failed(false), now);
    assert!(board.due(now + STEP).is_empty());
    assert_eq!(board.due(now + PAUSE), [id]);
    // the same fault is told once
    assert_eq!(board.take_log().len(), 1);
    round(&mut board, id, drawn(&[]), now);
    assert_eq!(board.state(id), Some(ScreenState::Live));
    assert_eq!(board.due(now + STEP), [id]);
}

#[test]
fn a_script_which_does_not_load_is_not_tried_again() {
    let mut board = Board::new(1, 8);
    let now = Instant::now();
    let id = board.add(request("a", "", 1.0));
    round(&mut board, id, failed(true), now);
    assert!(matches!(
        board.state(id),
        Some(ScreenState::Dark(Darkness {
            cause: Cause::Script,
            ..
        }))
    ));
    assert!(board.due(now + PAUSE).is_empty());
    assert_eq!(board.submit(id, nothing(), now), None);
    board.retry();
    assert_eq!(board.due(now + PAUSE), [id]);

    let once = board.add(ScreenRequest {
        refresh: Refresh::Once,
        ..request("b", "", 1.0)
    });
    for _ in 0..PATIENCE {
        assert!(!matches!(board.state(once), Some(ScreenState::Dark(_))));
        round(&mut board, once, failed(false), now);
    }
    assert!(matches!(board.state(once), Some(ScreenState::Dark(_))));
}

#[test]
fn a_script_which_takes_the_process_with_it_twice_is_off() {
    let lost = || Outcome::Lost(Darkness::new(Cause::Hang, "too long"));
    let mut board = Board::new(1, 8);
    let now = Instant::now();
    let id = board.add(request("a", "", 1.0));
    round(&mut board, id, lost(), now);
    assert_eq!(board.state(id), Some(ScreenState::Failing("too long".to_owned())));
    // long ago isn't held against it
    let later = now + FORGIVEN + STEP;
    round(&mut board, id, lost(), later);
    assert_eq!(board.state(id), Some(ScreenState::Failing("too long".to_owned())));
    round(&mut board, id, lost(), later);
    assert_eq!(
        board.state(id),
        Some(ScreenState::Dark(Darkness::new(Cause::Hang, "too long")))
    );
}

#[test]
fn screens_of_one_script_and_owner_share_a_renderer_and_the_others_are_spread() {
    let mut board = Board::new(2, 8);
    let now = Instant::now();
    let ids = [("a", "one"), ("a", "one"), ("a", "two"), ("b", "one")]
        .map(|(script, owner)| board.add(request(script, owner, 1.0)));
    for id in ids {
        board.submit(id, nothing(), now);
    }
    let mut jobs = Vec::new();
    for host in 0..2 {
        while let Some(job) = board.pick(host, now) {
            jobs.push((job.screen, job.renderer, host));
        }
    }
    let of = |id: ScreenId| jobs.iter().find(|job| job.0 == id).unwrap();
    assert_eq!(of(ids[0]).1, of(ids[1]).1);
    assert_ne!(of(ids[0]).1, of(ids[2]).1);
    assert_ne!(of(ids[0]).2, of(ids[2]).2);

    let host = of(ids[0]).2;
    board.remove(ids[0]);
    assert!(board.take_forgotten(host).is_empty());
    board.remove(ids[1]);
    assert_eq!(board.take_forgotten(host), [of(ids[1]).1]);
    board.finish(ids[1], drawn(&["x"]), STEP, now);
    assert!(board.take_commands().is_empty());
}

#[test]
fn a_host_which_gave_up_darkens_its_screens_until_the_next_try() {
    let mut board = Board::new(1, 8);
    let now = Instant::now();
    let id = board.add(request("a", "", 1.0));
    board.submit(id, nothing(), now);
    board.give_up(0, Darkness::new(Cause::Sandbox, "no job"));
    assert!(matches!(
        board.state(id),
        Some(ScreenState::Dark(Darkness {
            cause: Cause::Sandbox,
            ..
        }))
    ));
    assert!(board.due(now + STEP).is_empty());
    assert!(board.pick(0, now).is_none());
    assert!(board.has_given_up(0));
    board.retry();
    assert_eq!(board.state(id), Some(ScreenState::Waiting));
    assert_eq!(board.due(now + STEP), [id]);
}

#[test]
fn commands_are_taken_apart_as_in_the_original() {
    let mut board = Board::new(1, 8);
    let id = board.add(request("a", "", 1.0));
    round(
        &mut board,
        id,
        drawn(&["lightsset;3;-4", "radiocall", "speedset;x", ";1;2", "a;1;2;3"]),
        Instant::now(),
    );
    let commands: Vec<_> = board
        .take_commands()
        .into_iter()
        .map(|command| (command.name, command.parameters))
        .collect();
    let expected = [
        ("lightsset", [3, -4]),
        ("radiocall", [0, 0]),
        ("speedset", [0, 0]),
        ("a", [1, 0]),
    ];
    assert_eq!(
        commands,
        expected.map(|(name, parameters)| (name.to_owned(), parameters))
    );
    let many = vec!["x"; MOST_COMMANDS + 5];
    round(&mut board, id, drawn(&many), Instant::now());
    assert_eq!(board.take_commands().len(), MOST_COMMANDS);
}

#[test]
fn a_flood_of_lines_pushes_the_old_ones_out() {
    let mut board = Board::new(1, 8);
    for number in 0..MOST_LINES + 3 {
        board.log(LogLine {
            script: String::new(),
            fault: false,
            text: number.to_string(),
        });
    }
    let lines = board.take_log();
    assert_eq!((lines.len(), lines[0].text.as_str()), (MOST_LINES, "3"));
}

#[test]
fn the_screens_of_a_cab_stay_together_and_others_go_where_there_is_least_to_do() {
    let mut board = Board::new(3, 8);
    let host = |board: &Board, id: ScreenId| board.screens[&id.0].host;
    let cab: Vec<ScreenId> = ["a", "b", "c"]
        .map(|script| board.add(request(script, "ep09", 1.0)))
        .to_vec();
    assert!(cab.iter().all(|&id| host(&board, id) == host(&board, cab[0])));
    let signs = ["d", "e"].map(|script| board.add(request(script, "", 1.0)));
    assert!(signs.iter().all(|&id| host(&board, id) != host(&board, cab[0])));
    assert_ne!(host(&board, signs[0]), host(&board, signs[1]));
    let mut board = Board::new(2, 8);
    board.give_up(0, Darkness::new(Cause::Host, "it doesn't start"));
    for script in ["a", "b", "c"] {
        let id = board.add(request(script, "", 1.0));
        assert_eq!(host(&board, id), 1);
    }
}

#[test]
fn a_screen_struck_off_while_it_is_drawn_stays_off() {
    let mut board = Board::new(1, 8);
    let now = Instant::now();
    let (greedy, good) = (
        board.add(request("greedy", "", 1.0)),
        board.add(request("good", "", 0.5)),
    );
    for id in [good, greedy] {
        board.submit(id, nothing(), now).unwrap();
    }
    for id in [greedy, good] {
        assert_eq!(board.pick(0, now).unwrap().screen, id);
        board.strike(greedy, Darkness::new(Cause::Crash, "too much memory"), now);
        board.finish(id, drawn(&[]), Duration::from_millis(5), now);
    }
    assert!(matches!(board.state(greedy), Some(ScreenState::Dark(_))));
    assert_eq!(board.state(good), Some(ScreenState::Live));
    assert!(board.picture(greedy).is_some(), "it keeps the picture it had");
}

#[test]
fn a_script_which_was_too_slow_is_tried_again_after_a_while() {
    let mut board = Board::new(1, 10);
    let begin = Instant::now();
    let late = |cause| Outcome::Lost(Darkness::new(cause, "no picture in 4 s"));
    let hung = board.add(request("scripts/slow", "vehicle", 1.0));
    let crashed = board.add(request("scripts/crash", "vehicle", 1.0));
    for _ in 0..2 {
        round(&mut board, hung, late(Cause::Hang), begin);
        round(&mut board, crashed, late(Cause::Crash), begin);
    }
    let is_dark = |board: &Board, id| matches!(board.state(id), Some(ScreenState::Dark(_)));
    assert!(is_dark(&board, hung) && is_dark(&board, crashed));
    let due = |board: &mut Board, now| {
        board.try_late_ones(now);
        board.due(now)
    };
    let later = begin + TRIED_AGAIN / 2;
    assert_eq!(due(&mut board, later), []);
    let later = begin + TRIED_AGAIN + Duration::from_secs(1);
    assert_eq!(due(&mut board, later), [hung], "a crash isn't forgiven");
    // once more too late, and it is off for as long again
    round(&mut board, hung, late(Cause::Hang), later);
    assert!(is_dark(&board, hung));
    assert_eq!(due(&mut board, later + TRIED_AGAIN / 2), []);
    let later = later + TRIED_AGAIN + Duration::from_secs(1);
    assert_eq!(due(&mut board, later), [hung]);
    round(&mut board, hung, drawn(&[]), later);
    assert!(!is_dark(&board, hung));
}
