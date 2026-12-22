// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_ladder_logic.cpp
//! The programmable controller: the cases of the original, and what the port adds.

use rsz_script::ladder::{Controller, ElementKind, Fault, LoadError, MAX_ELEMENTS, Problem};

struct Plc(Controller);

impl Plc {
    fn new(program: &str) -> Self {
        let mut controller = Controller::default();
        assert_eq!(controller.load(program), Ok(vec![]));
        Self(controller)
    }

    fn set(&mut self, name: &str, value: i32) {
        let element = self.0.element(name);
        self.0.set_input(element, value);
    }

    fn out(&mut self, name: &str) -> i32 {
        let element = self.0.element(name);
        self.0.output(element)
    }

    /// Runs the program, a tenth of a second for every cycle: one step of the timers.
    fn cycles(&mut self, count: usize) {
        for _ in 0..count {
            self.0.update(0.1);
        }
    }

    /// A cycle with the element on, then one with it off.
    fn pulse(&mut self, name: &str) {
        self.set(name, 1);
        self.cycles(1);
        self.set(name, 0);
        self.cycles(1);
    }
}

#[test]
fn a_program_is_an_operation_a_line_run_with_every_update() {
    let mut plc = Plc::new("ld start\nout lamp\n");
    plc.set("start", 1);
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 1);
    plc.set("start", 0);
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 0);
}

#[test]
fn without_a_program_nothing_runs() {
    let mut plc = Plc(Controller::default());
    plc.set("lamp", 1);
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 1);
}

#[test]
fn any_case_tabs_comments_and_empty_lines() {
    let mut plc = Plc::new(
        "\u{feff}// the lamp follows the button\r\n\r\nLD\tStart\r\n  // a word\r\n  OUT   Lamp // done\r\n\
         /* ld nothing\nout lamp */\r\n",
    );
    plc.set("start", 1);
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 1);
    // looked up as they are given: this one is another element
    assert_ne!(plc.0.element("Start"), plc.0.element("start"));
}

#[test]
fn a_program_with_no_line_is_not_loaded() {
    let mut controller = Controller::default();
    assert_eq!(controller.load(""), Err(LoadError::Empty));
    assert_eq!(
        controller.load("// nothing but a comment\n"),
        Err(LoadError::Empty)
    );
    assert_eq!(controller.load("end\n"), Ok(vec![]));
    let unknown = Fault {
        line: 1,
        problem: Problem::UnknownCommand("blink".into()),
    };
    assert_eq!(controller.load("blink lamp\n"), Ok(vec![unknown]));
}

#[test]
fn a_failed_load_leaves_no_program() {
    let mut plc = Plc::new("ld start\nout lamp\n");
    plc.set("start", 1);
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 1);
    assert!(plc.0.load("ld start\nout lamp\nld door-open\n").is_err());
    // nothing drives the lamp any more
    plc.set("start", 0);
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 1);
}

#[test]
fn an_unknown_command_is_passed_over_and_end_does_not_end() {
    let mut plc = Plc(Controller::default());
    let faults = plc.0.load("ld a\nblink y\nout y\nend\nld b\nout z\n").unwrap();
    assert_eq!(faults.iter().map(|fault| fault.line).collect::<Vec<_>>(), [2]);
    plc.set("a", 1);
    plc.set("b", 1);
    plc.cycles(1);
    assert_eq!((plc.out("y"), plc.out("z")), (1, 1));
}

#[test]
fn another_program_keeps_the_elements_and_their_states() {
    let mut plc = Plc::new("ld a\nout b\n");
    plc.set("a", 1);
    plc.cycles(1);
    let b = plc.0.element("b");
    assert_eq!(plc.0.load("ld b\nout d\n"), Ok(vec![]));
    assert_eq!(plc.0.find("b"), Some(b));
    plc.cycles(1);
    assert_eq!(plc.out("d"), 1);
    // nothing drives b any more, it stays as the first program left it
    plc.set("a", 0);
    plc.cycles(1);
    assert_eq!((plc.out("b"), plc.out("d")), (1, 1));
}

#[test]
fn an_element_is_made_on_its_first_use() {
    let mut controller = Controller::default();
    assert_eq!(controller.find("a"), None);
    let first = controller.element("a");
    assert_ne!(controller.element("b"), first);
    assert_eq!(controller.element("a"), first);
    assert_eq!(controller.output(first), 0);
    controller.set_input(first, 5);
    assert_eq!(controller.output(first), 5);
    // the kind asked for doesn't change an element which is there
    assert_eq!(controller.element_of_kind("a", ElementKind::Counter), first);
    assert_eq!(controller.output(first), 5);
}

#[test]
fn a_new_timer_passes_its_input_on_and_a_new_counter_is_done() {
    let mut controller = Controller::default();
    let timer = controller.element_of_kind("delay", ElementKind::Timer);
    assert_eq!(controller.output(timer), 0);
    controller.set_input(timer, 3);
    assert_eq!(controller.output(timer), 3);
    let counter = controller.element_of_kind("laps", ElementKind::Counter);
    assert_eq!(controller.output(counter), 1);
    controller.set_input(counter, 0);
    assert_eq!(controller.output(counter), 1);
}

#[test]
fn the_kind_is_told_by_the_letters_before_the_number() {
    let mut plc = Plc::new(
        "ld x\nout c1\nout c\nout counter.laps\nout cab1\nout count\nout t1 k200\nout ton2 k200\n\
         out timer.delay k200\nout t k200\nout temp k200\n",
    );
    let all = |plc: &mut Plc, names: &[&str], value| {
        for name in names {
            assert_eq!(plc.out(name), value, "{name}");
        }
    };
    let timers = ["t1", "ton2", "timer.delay", "t"];
    // before the first cycle: a counter has no limit yet and is done, the others are off
    all(&mut plc, &["c1", "c", "counter.laps"], 1);
    all(&mut plc, &["cab1", "count", "temp"], 0);
    all(&mut plc, &timers, 0);
    // a variable is on at once and a timer waits for its time
    plc.set("x", 1);
    plc.cycles(1);
    all(&mut plc, &["cab1", "count", "temp"], 1);
    all(&mut plc, &timers, 0);
    plc.cycles(2);
    all(&mut plc, &timers, 1);
}

#[test]
fn faults_name_the_line_and_what_was_expected() {
    let error = |program: &str| Controller::default().load(program).unwrap_err();
    // the hyphen is taken for the start of the number of the element, and isn't one
    let hyphen = LoadError::BadNumber {
        line: 2,
        word: "door-open".into(),
    };
    assert_eq!(error("ld a\nld door-open\nout lamp\n"), hyphen);
    let long = LoadError::BadNumber {
        line: 1,
        word: "k40000".into(),
    };
    assert_eq!(error("out t1 k40000"), long);
    assert_eq!(
        error("ld a99999999999"),
        LoadError::BadNumber {
            line: 1,
            word: "a99999999999".into()
        }
    );
    let missing = LoadError::NoElement {
        line: 3,
        command: "out".into(),
    };
    assert_eq!(error("/* a\n*/ ld a\nout"), missing);
    let many: String = (0..=MAX_ELEMENTS).map(|n| format!("ld a{n}\n")).collect();
    assert_eq!(error(&many), LoadError::TooManyElements(MAX_ELEMENTS + 1));
    assert_eq!(error(&" ".repeat(2 << 20)), LoadError::TooLong);
}

#[test]
fn and_or_and_their_inverted_forms() {
    let mut plc = Plc::new(
        "ld a\nand b\nout both\nld a\nor b\nout either\nldi a\nout nota\nld a\nani b\nout aonly\nld a\nori b\n\
         out aornotb\n",
    );
    for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        plc.set("a", a);
        plc.set("b", b);
        plc.cycles(1);
        assert_eq!(plc.out("both"), a & b);
        assert_eq!(plc.out("either"), a | b);
        assert_eq!(plc.out("nota"), 1 - a);
        assert_eq!(plc.out("aonly"), a & (1 - b));
        assert_eq!(plc.out("aornotb"), a | (1 - b));
    }
}

#[test]
fn blocks_are_combined() {
    // the elements can't be named a, b, c and d: c alone is the name of a counter
    let mut plc =
        Plc::new("ld p\nand q\nld r\nand s\norb\nout anypair\nld p\nor q\nld r\nor s\nanb\nout bothsides\n");
    for bits in 0..16 {
        let [p, q, r, s] = [0, 1, 2, 3].map(|bit| (bits >> bit) & 1);
        for (name, value) in [("p", p), ("q", q), ("r", r), ("s", s)] {
            plc.set(name, value);
        }
        plc.cycles(1);
        assert_eq!(plc.out("anypair"), (p & q) | (r & s), "{bits}");
        assert_eq!(plc.out("bothsides"), (p | q) & (r | s), "{bits}");
    }
}

#[test]
fn a_rung_drives_every_out_and_the_next_ld_starts_another() {
    let mut plc = Plc::new("ld a\nout x\nout y\nld b\nout z\n");
    plc.set("a", 1);
    plc.cycles(1);
    assert_eq!((plc.out("x"), plc.out("y"), plc.out("z")), (1, 1, 0));
}

#[test]
fn set_and_rst_latch() {
    let mut plc = Plc::new("ld start\nset run\nld stop\nrst run\nld run\nout lamp\n");
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 0);
    plc.pulse("start");
    plc.cycles(3);
    assert_eq!(plc.out("lamp"), 1);
    plc.pulse("stop");
    assert_eq!(plc.out("lamp"), 0);
    // with both on, the one later in the program has the last word
    plc.set("start", 1);
    plc.set("stop", 1);
    plc.cycles(1);
    assert_eq!(plc.out("lamp"), 0);
}

#[test]
fn an_element_holds_itself_on() {
    let mut plc = Plc::new("ld start\nor run\nani stop\nout run\n");
    plc.pulse("start");
    plc.cycles(3);
    assert_eq!(plc.out("run"), 1);
    plc.pulse("stop");
    assert_eq!(plc.out("run"), 0);
}

#[test]
fn the_states_are_numbers() {
    let mut plc =
        Plc::new("ld a\nout same\nld a\nand b\nout both\nld a\nor b\nout either\nldi a\nout nota\n");
    plc.set("a", 2);
    plc.set("b", 1);
    plc.cycles(1);
    assert_eq!((plc.out("same"), plc.out("both")), (2, 0));
    assert_eq!((plc.out("either"), plc.out("nota")), (3, 0));
}

#[test]
fn an_operation_with_nothing_to_work_on_is_passed_over_and_told_once() {
    let mut plc =
        Plc::new("and a\nani a\nor a\nori a\nanb\norb\nout y\nset y\nrst y\nld b\nanb\norb\nout z\n");
    plc.set("a", 1);
    plc.set("b", 1);
    plc.set("y", 7);
    plc.cycles(3);
    assert_eq!((plc.out("y"), plc.out("z")), (7, 1));
    let faults = plc.0.take_faults();
    let lines: Vec<_> = faults.iter().map(|fault| fault.line).collect();
    assert_eq!(lines, [1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12]);
    assert_eq!(faults[0].problem, Problem::NothingLoaded("and"));
    assert_eq!(faults[10].problem, Problem::OneBlock("orb"));
    plc.cycles(1);
    assert_eq!(plc.0.take_faults(), []);
}

#[test]
fn a_timer_is_on_once_its_input_was_on_for_its_time() {
    let mut plc = Plc::new("ld start\nout t1 k300\nld t1\nout lamp\n");
    for _ in 0..2 {
        plc.set("start", 1);
        // the first cycle switches it on, the three after it count 300 ms
        plc.cycles(3);
        assert_eq!(plc.out("lamp"), 0);
        plc.cycles(1);
        assert_eq!(plc.out("lamp"), 1);
        plc.cycles(10);
        assert_eq!(plc.out("lamp"), 1);
        // it goes off with its input, in the same cycle
        plc.set("start", 0);
        plc.cycles(1);
        assert_eq!(plc.out("lamp"), 0);
    }
}

#[test]
fn the_time_is_the_number_of_the_parameter() {
    // a semicolon parts the words of an operation like a space does
    let mut plc = Plc::new(
        "ld start\nout t1 200\nout t2\nout t3;k200\nld t1\nout slow\nld t2\nout fast\nld t3\nout third\n",
    );
    plc.set("start", 1);
    for expected in [(0, 1, 0), (0, 1, 0), (1, 1, 1)] {
        plc.cycles(1);
        assert_eq!((plc.out("slow"), plc.out("fast"), plc.out("third")), expected);
    }
}

#[test]
fn a_timer_passes_the_state_of_its_input_on() {
    let mut plc = Plc::new("ld start\nout t1 k100\nld t1\nout lamp\n");
    plc.set("start", 5);
    plc.cycles(2);
    assert_eq!(plc.out("lamp"), 5);
}

#[test]
fn the_timers_go_in_steps_however_long_the_updates_are() {
    let mut plc = Plc::new("ld start\nout t1 k100\nld t1\nout lamp\n");
    plc.set("start", 1);
    for expected in [0, 0, 1] {
        plc.0.update(0.04);
        assert_eq!(plc.out("lamp"), expected);
    }
    // the longest time there is, in one long update
    let mut plc = Plc::new("ld start\nout t1 k32767\nld t1\nout lamp\n");
    plc.set("start", 1);
    plc.0.update(0.1);
    plc.0.update(32.7);
    assert_eq!(plc.out("lamp"), 0);
    plc.0.update(1e9);
    assert_eq!(plc.out("lamp"), 1);
}

#[test]
fn a_counter_is_done_once_its_input_went_on_as_many_times() {
    let mut plc = Plc::new("ld pulse\nout c1 k3\nld c1\nout done\nld clear\nrst c1\n");
    plc.cycles(1);
    assert_eq!(plc.out("done"), 0);
    plc.pulse("pulse");
    plc.pulse("pulse");
    assert_eq!(plc.out("done"), 0);
    // an input held on counts once
    plc.set("pulse", 1);
    plc.cycles(5);
    assert_eq!(plc.out("done"), 1);
    plc.set("pulse", 0);
    plc.cycles(1);
    plc.pulse("pulse");
    assert_eq!(plc.out("done"), 1);
    // rst starts the count again
    plc.set("clear", 1);
    plc.cycles(2);
    plc.set("clear", 0);
    plc.cycles(1);
    assert_eq!(plc.out("done"), 0);
    plc.pulse("pulse");
    plc.pulse("pulse");
    assert_eq!(plc.out("done"), 0);
    plc.pulse("pulse");
    assert_eq!(plc.out("done"), 1);
}

#[test]
fn set_on_a_counter_makes_it_done_for_as_long_as_it_is_held() {
    let mut plc = Plc::new("ld pulse\nout c1 k2\nld force\nset c1\nld c1\nout done\n");
    plc.cycles(1);
    assert_eq!(plc.out("done"), 0);
    plc.set("force", 1);
    plc.cycles(4);
    assert_eq!(plc.out("done"), 1);
    // the out of the next cycle puts the limit of the program back
    plc.set("force", 0);
    plc.cycles(1);
    assert_eq!(plc.out("done"), 0);
}

proptest::proptest! {
    #[test]
    fn garbage_is_no_harm(text in "\\PC{0,200}", dt: f64) {
        let mut controller = Controller::default();
        let _ = controller.load(&text);
        controller.update(dt);
    }

    #[test]
    fn neither_are_words_of_programs_in_any_order(
        words in proptest::collection::vec(
            proptest::sample::select(vec![
                "ld", "ldi", "and", "ani", "anb", "or", "ori", "orb", "out", "set", "rst", "end", "a", "t1",
                "c1", "k-300", "k2", "\n", "\n", "\n", " ", ";", "//", "/*", "*/", "-",
            ]),
            0..120,
        ),
        dt in 0.0..50.0,
    ) {
        let mut controller = Controller::default();
        if controller.load(&words.join(" ")).is_ok() {
            for _ in 0..5 {
                controller.update(dt);
            }
        }
    }
}
