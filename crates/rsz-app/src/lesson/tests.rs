// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_driving_lesson.cpp

use super::*;

fn pass(progress: &mut Progress, met: &[bool], seconds: f64) {
    for _ in 0..(seconds / 0.05).ceil() as u32 {
        progress.update(met, 0.05);
    }
}

const STEP: f64 = Progress::SETTLES + Progress::TICKS + 0.2;

#[test]
fn the_file_beside_the_scenery() {
    assert_eq!(file_name("scenery/lekcja.scn"), "scenery/lekcja.lesson.json");
    assert_eq!(
        file_name("scenery/v1.2/lekcja"),
        "scenery/v1.2/lekcja.lesson.json"
    );
    assert_eq!(file_name("lekcja.scn"), "lekcja.lesson.json");
}

#[test]
fn a_step_with_all_it_can_have() {
    let text = "\u{feff}{
    // a comment of the author: \"steps\"
    \"steps\": [
        { \"text\": { \"pl\": \"Załącz // baterię\", \"en\": \"Switch the \\\"battery\\\" on\" }, \"command\": \"batterytoggle\",
          \"control\": \"battery_sw:\", \"cover\": \"universal0:\", \"view\": [0.1, 0.2, -0.3], \"done\": { \"hint\": \"batteryon\" } },
        { \"text\": { \"en\": \"Wait for 5 bar\" }, /* the needle */ \"control\": \"pipepress:\", \"parts\": [\"needle\", \"glass\"],
          \"done\": { \"measure\": \"brakepipe\", \"min\": 4.8, \"max\": 5.5 }, \"once\": true }
    ] }";
    let lesson = parse(text).expect("a lesson");
    let [battery, pipe] = &lesson.steps[..] else {
        panic!("{lesson:?}")
    };
    let words = message(&battery.texts);
    assert_eq!(
        (&*words.pl, &*words.en),
        ("Załącz // baterię", "Switch the \"battery\" on")
    );
    assert_eq!(
        message(&pipe.texts).pl,
        "Wait for 5 bar",
        "there is no Polish one"
    );
    assert_eq!(
        (&*battery.command, &*battery.control, &*battery.cover),
        ("batterytoggle", "battery_sw:", "universal0:")
    );
    assert_eq!(battery.view, Some(DVec3::new(0.1, 0.2, -0.3)));
    assert_eq!(battery.done, Condition::Hint("batteryon".into(), 0.0));
    assert!(!battery.once && battery.parts.is_empty());
    assert_eq!(pipe.parts, ["needle", "glass"]);
    assert!(pipe.once && pipe.view.is_none() && pipe.command.is_empty() && lesson.ending.is_empty());
    let range = Condition::Measure {
        name: "brakepipe".into(),
        least: Some(4.8),
        most: Some(5.5),
    };
    assert_eq!(pipe.done, range);
}

#[test]
fn the_text_of_the_end_has_the_keys_of_the_player() {
    let key = |name: &str| {
        if name == "brake" {
            "B".to_owned()
        } else {
            format!("<{name}>")
        }
    };
    assert_eq!(
        with_keys("Stop: {brake} and {power}.", key),
        "Stop: B and <power>."
    );
    assert_eq!(with_keys("no key", key), "no key");
    assert_eq!(with_keys("{brake}", key), "B");
    assert_eq!(with_keys("a } b { c", key), "a } b { c");
}

#[test]
fn the_author_is_told_what_is_wrong() {
    let fault = |text: &str| parse(text).expect_err(text);
    assert_eq!(fault("{}"), "no steps");
    assert_eq!(fault(r#"{ "steps": [] }"#), "no steps");
    let step = |inside: &str| fault(&format!(r#"{{ "steps": [ {{ {inside} }} ] }}"#));
    assert_eq!(step(r#""done": { "hint": "batteryon" }"#), "step 1: no text");
    assert_eq!(
        step(r#""text": { "en": "A" }"#),
        r#"step 1: "done" needs either "hint" or "measure""#
    );
    let measure = step(r#""text": { "en": "A" }, "done": { "measure": "voltage" }"#);
    assert_eq!(measure, r#"step 1: "measure" needs "min" or "max""#);
    let view = step(r#""text": { "en": "A" }, "view": [1, 2], "done": { "hint": "batteryon" }"#);
    assert_eq!(view, r#"step 1: "view" needs three numbers"#);
    assert!(step(r#""text": { "en": 5 }, "done": { "hint": "batteryon" }"#).starts_with("step 1: "));
    assert!(!fault("{ \"steps\": [").is_empty());
}

#[test]
fn what_is_done_already_is_passed_over_at_the_start() {
    let mut lesson = Progress::new(vec![false; 3]);
    lesson.update(&[true, true, false], 0.05);
    assert_eq!((lesson.current(), lesson.is_ticked()), (2, false));
}

#[test]
fn a_step_done_is_ticked_then_the_next_one_comes() {
    let mut lesson = Progress::new(vec![false; 2]);
    pass(&mut lesson, &[false, false], 5.0);
    assert_eq!(lesson.current(), 0);
    pass(&mut lesson, &[true, false], Progress::SETTLES + 0.1);
    assert_eq!((lesson.current(), lesson.is_ticked()), (0, true));
    pass(&mut lesson, &[true, false], Progress::TICKS + 0.1);
    assert_eq!((lesson.current(), lesson.is_finished()), (1, false));
    pass(&mut lesson, &[true, true], STEP);
    assert!(lesson.is_finished());
    // the end is the end, whatever comes undone later
    pass(&mut lesson, &[false, false], 5.0);
    assert!(lesson.is_finished());
}

#[test]
fn a_flicker_does_not_move_it() {
    let mut lesson = Progress::new(vec![false; 2]);
    pass(&mut lesson, &[false, false], 1.0);
    for _ in 0..20 {
        pass(&mut lesson, &[true, false], 0.1);
        pass(&mut lesson, &[false, false], 0.1);
    }
    assert_eq!((lesson.current(), lesson.is_ticked()), (0, false));
}

#[test]
fn it_goes_back_to_a_step_which_came_undone() {
    let mut lesson = Progress::new(vec![false; 3]);
    lesson.update(&[true, true, false], 0.05);
    pass(&mut lesson, &[true, false, false], Progress::UNDONE * 0.5);
    assert_eq!(lesson.current(), 2);
    pass(&mut lesson, &[true, false, false], Progress::UNDONE);
    assert_eq!(lesson.current(), 1);
    pass(&mut lesson, &[true, true, false], STEP);
    assert_eq!(lesson.current(), 2);
}

#[test]
fn a_step_of_a_single_time_stays_done() {
    let mut lesson = Progress::new(vec![true, false]);
    lesson.update(&[false, false], 0.05);
    pass(&mut lesson, &[true, false], STEP);
    assert_eq!(lesson.current(), 1);
    pass(&mut lesson, &[false, false], 5.0);
    assert_eq!(lesson.current(), 1);
}
